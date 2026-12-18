//! Package B: the native `GtkEntry` of an `Edit` and `GtkTextView` of a
//! `Memo`: the selection both ways, the clipboard commands and the
//! alignment.  `CharCase` and `NumbersOnly` are applied by the control to
//! the text the entry reports.

use std::collections::HashSet;
use std::sync::OnceLock;

use super::*;
use crate::controls::EditCommand;
use crate::stdctrls::EDIT_NATIVE_SELECTION;

/// The GTK functions this module needs beyond `ffi::Api`.
struct EditApi {
    gtk_editable_get_selection_bounds: unsafe extern "C" fn(P, *mut c_int, *mut c_int) -> gboolean,
    gtk_editable_select_region: unsafe extern "C" fn(P, c_int, c_int),
    gtk_editable_cut_clipboard: unsafe extern "C" fn(P),
    gtk_editable_copy_clipboard: unsafe extern "C" fn(P),
    gtk_editable_paste_clipboard: unsafe extern "C" fn(P),
    gtk_editable_delete_selection: unsafe extern "C" fn(P),
    gtk_entry_set_alignment: unsafe extern "C" fn(P, f32),
    gtk_text_buffer_get_selection_bounds:
        unsafe extern "C" fn(P, *mut GtkTextIter, *mut GtkTextIter) -> gboolean,
    gtk_text_iter_get_offset: unsafe extern "C" fn(*const GtkTextIter) -> c_int,
    gtk_text_buffer_get_iter_at_offset: unsafe extern "C" fn(P, *mut GtkTextIter, c_int),
    gtk_text_buffer_select_range: unsafe extern "C" fn(P, *const GtkTextIter, *const GtkTextIter),
    gtk_text_buffer_cut_clipboard: unsafe extern "C" fn(P, P, gboolean),
    gtk_text_buffer_copy_clipboard: unsafe extern "C" fn(P, P),
    gtk_text_buffer_paste_clipboard: unsafe extern "C" fn(P, P, *const GtkTextIter, gboolean),
    gtk_text_buffer_delete_selection: unsafe extern "C" fn(P, gboolean, gboolean) -> gboolean,
    gtk_clipboard_get: unsafe extern "C" fn(P) -> P,
    gtk_text_view_set_justification: unsafe extern "C" fn(P, c_int),
    _libs: Vec<libloading::Library>,
}

static EDIT_API: OnceLock<Option<EditApi>> = OnceLock::new();

fn eapi() -> Option<&'static EditApi> {
    EDIT_API
        .get_or_init(|| {
            let libs = super::runtime::load_libraries().ok()?;
            unsafe fn get<T: Copy>(libs: &[libloading::Library], name: &str) -> Option<T> {
                libs.iter()
                    .find_map(|l| unsafe { l.get::<T>(name.as_bytes()) }.ok().map(|s| *s))
            }
            unsafe {
                Some(EditApi {
                    gtk_editable_get_selection_bounds: get(
                        &libs,
                        "gtk_editable_get_selection_bounds\0",
                    )?,
                    gtk_editable_select_region: get(&libs, "gtk_editable_select_region\0")?,
                    gtk_editable_cut_clipboard: get(&libs, "gtk_editable_cut_clipboard\0")?,
                    gtk_editable_copy_clipboard: get(&libs, "gtk_editable_copy_clipboard\0")?,
                    gtk_editable_paste_clipboard: get(&libs, "gtk_editable_paste_clipboard\0")?,
                    gtk_editable_delete_selection: get(&libs, "gtk_editable_delete_selection\0")?,
                    gtk_entry_set_alignment: get(&libs, "gtk_entry_set_alignment\0")?,
                    gtk_text_buffer_get_selection_bounds: get(
                        &libs,
                        "gtk_text_buffer_get_selection_bounds\0",
                    )?,
                    gtk_text_iter_get_offset: get(&libs, "gtk_text_iter_get_offset\0")?,
                    gtk_text_buffer_get_iter_at_offset: get(
                        &libs,
                        "gtk_text_buffer_get_iter_at_offset\0",
                    )?,
                    gtk_text_buffer_select_range: get(&libs, "gtk_text_buffer_select_range\0")?,
                    gtk_text_buffer_cut_clipboard: get(&libs, "gtk_text_buffer_cut_clipboard\0")?,
                    gtk_text_buffer_copy_clipboard: get(&libs, "gtk_text_buffer_copy_clipboard\0")?,
                    gtk_text_buffer_paste_clipboard: get(
                        &libs,
                        "gtk_text_buffer_paste_clipboard\0",
                    )?,
                    gtk_text_buffer_delete_selection: get(
                        &libs,
                        "gtk_text_buffer_delete_selection\0",
                    )?,
                    gtk_clipboard_get: get(&libs, "gtk_clipboard_get\0")?,
                    gtk_text_view_set_justification: get(
                        &libs,
                        "gtk_text_view_set_justification\0",
                    )?,
                    _libs: libs,
                })
            }
        })
        .as_ref()
}

/// `GDK_SELECTION_CLIPBOARD`.
const SELECTION_CLIPBOARD: usize = 69;

thread_local! {
    /// The edits whose selection signals are connected.
    static HOOKED: RefCell<HashSet<ComponentId>> = RefCell::new(HashSet::new());
}

/// The native selection (chars) of entry or text view `n`.
fn native_selection(n: &Native) -> Option<(usize, usize)> {
    let e = eapi()?;
    unsafe {
        match n.kind {
            NativeKind::Edit => {
                let (mut a, mut b) = (0, 0);
                (e.gtk_editable_get_selection_bounds)(n.inner, &mut a, &mut b);
                Some((a.min(b).max(0) as usize, a.max(b).max(0) as usize))
            }
            NativeKind::Memo => {
                let buffer = (api().gtk_text_view_get_buffer)(n.inner);
                let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
                (e.gtk_text_buffer_get_selection_bounds)(buffer, &mut a, &mut b);
                let (a, b) = (
                    (e.gtk_text_iter_get_offset)(&a),
                    (e.gtk_text_iter_get_offset)(&b),
                );
                Some((a.min(b).max(0) as usize, a.max(b).max(0) as usize))
            }
            _ => None,
        }
    }
}

fn report(id: ComponentId) {
    if syncing() {
        return;
    }
    let Some(n) = native(id) else { return };
    let Some((a, b)) = native_selection(&n) else {
        return;
    };
    let model = with_app(|app| {
        app.get::<Edit>(id)
            .map(|e| e.ed.selection())
            .or_else(|| app.get::<Memo>(id).map(|m| m.ed.selection()))
    })
    .flatten();
    if model.is_some_and(|m| m != (a, b)) {
        let args = UserArgs {
            id: EDIT_NATIVE_SELECTION,
            wparam: a as i64,
            lparam: (b - a) as i64,
            result: 0,
        };
        push(InputEvent::Message(id, Message::User(args)));
    }
}

unsafe extern "C" fn on_notify(_obj: P, _pspec: P, data: P) {
    crate::fault::callback(Default::default, || {
        report(ComponentId::from_bits(data as u64));
    })
}

unsafe extern "C" fn on_mark_set(_buffer: P, _iter: P, _mark: P, data: P) {
    crate::fault::callback(Default::default, || {
        report(ComponentId::from_bits(data as u64));
    })
}

/// After the general sync: selection signals (once), the alignment and a
/// selection set by the program.
pub(super) fn sync(app: &App, id: ComponentId, n: &Native, dirty: Dirty) {
    if !matches!(n.kind, NativeKind::Edit | NativeKind::Memo) {
        return;
    }
    let Some(e) = eapi() else { return };
    unsafe {
        if HOOKED.with(|h| h.borrow_mut().insert(id)) {
            if n.kind == NativeKind::Edit {
                connect_data(
                    n.inner,
                    "notify::cursor-position",
                    on_notify as GCallback,
                    id,
                );
                connect_data(
                    n.inner,
                    "notify::selection-bound",
                    on_notify as GCallback,
                    id,
                );
            } else {
                connect_data(
                    (api().gtk_text_view_get_buffer)(n.inner),
                    "mark-set",
                    on_mark_set as GCallback,
                    id,
                );
            }
        }
        if !dirty.contains(Dirty::CONTENT) && !dirty.contains(Dirty::PAINT) {
            return;
        }
        if let Some(ed) = app.get::<Edit>(id) {
            let x = match ed.alignment {
                Alignment::LeftJustify => 0.0,
                Alignment::Center => 0.5,
                Alignment::RightJustify => 1.0,
            };
            (e.gtk_entry_set_alignment)(n.inner, x);
            if ed.sel_dirty.replace(false) {
                (e.gtk_editable_select_region)(
                    n.inner,
                    ed.ed.anchor as c_int,
                    ed.ed.caret as c_int,
                );
            }
        } else if let Some(m) = app.get::<Memo>(id) {
            let j = match m.alignment {
                Alignment::LeftJustify => 0,
                Alignment::RightJustify => 1,
                Alignment::Center => 2,
            };
            (e.gtk_text_view_set_justification)(n.inner, j);
            if m.sel_dirty.replace(false) {
                let buffer = (api().gtk_text_view_get_buffer)(n.inner);
                let (mut a, mut c) = (GtkTextIter::default(), GtkTextIter::default());
                (e.gtk_text_buffer_get_iter_at_offset)(buffer, &mut a, m.ed.anchor as c_int);
                (e.gtk_text_buffer_get_iter_at_offset)(buffer, &mut c, m.ed.caret as c_int);
                (e.gtk_text_buffer_select_range)(buffer, &c, &a);
            }
        }
    }
}

/// [`Widgetset::edit_command`] on a native entry or text view.
pub(super) fn command(id: ComponentId, cmd: EditCommand) -> Option<bool> {
    let n = native(id).filter(|n| matches!(n.kind, NativeKind::Edit | NativeKind::Memo))?;
    let e = eapi()?;
    let (a, b) = native_selection(&n)?;
    if matches!(cmd, EditCommand::Undo | EditCommand::Redo) {
        return None;
    }
    if matches!(
        cmd,
        EditCommand::Copy | EditCommand::Cut | EditCommand::Delete
    ) && a == b
    {
        return Some(false);
    }
    unsafe {
        if n.kind == NativeKind::Edit {
            match cmd {
                EditCommand::Copy => (e.gtk_editable_copy_clipboard)(n.inner),
                EditCommand::Cut => (e.gtk_editable_cut_clipboard)(n.inner),
                EditCommand::Delete => (e.gtk_editable_delete_selection)(n.inner),
                EditCommand::Paste => (e.gtk_editable_paste_clipboard)(n.inner),
                _ => (e.gtk_editable_select_region)(n.inner, 0, -1),
            }
        } else {
            let buffer = (api().gtk_text_view_get_buffer)(n.inner);
            let clip = (e.gtk_clipboard_get)(SELECTION_CLIPBOARD as P);
            match cmd {
                EditCommand::Copy => (e.gtk_text_buffer_copy_clipboard)(buffer, clip),
                EditCommand::Cut => (e.gtk_text_buffer_cut_clipboard)(buffer, clip, 1),
                EditCommand::Delete => {
                    (e.gtk_text_buffer_delete_selection)(buffer, 1, 1);
                }
                EditCommand::Paste => {
                    (e.gtk_text_buffer_paste_clipboard)(buffer, clip, std::ptr::null(), 1)
                }
                _ => {
                    let (mut s, mut t) = (GtkTextIter::default(), GtkTextIter::default());
                    (api().gtk_text_buffer_get_start_iter)(buffer, &mut s);
                    (api().gtk_text_buffer_get_end_iter)(buffer, &mut t);
                    (e.gtk_text_buffer_select_range)(buffer, &s, &t);
                }
            }
        }
    }
    Some(true)
}

/// [`Widgetset::edit_selection`] of a native entry or text view.
pub(super) fn selection(id: ComponentId) -> Option<(usize, usize)> {
    let (a, b) = native_selection(&native(id)?)?;
    Some((a, b - a))
}

/// A destroyed edit's signals go with it.
pub(super) fn forget(id: ComponentId) {
    HOOKED.with(|h| h.borrow_mut().remove(&id));
}
