//! Package B: the native `EDIT` of an `Edit` / `Memo`: styles a live
//! window takes (`CharCase`, `NumbersOnly`), creation styles (`Alignment`,
//! `HideSelection`), the selection both ways, the clipboard commands, and
//! Ctrl+Z / Ctrl+Y sent to the control's own multi-level undo.

use super::*;
use crate::controls::EditCommand;
use crate::lineedit::EditCharCase;
use crate::stdctrls::EDIT_NATIVE_SELECTION;

const EM_GETSEL: u32 = 0x00B0;
const WM_CUT: u32 = 0x0300;
const WM_COPY: u32 = 0x0301;
const WM_PASTE: u32 = 0x0302;
const WM_CLEAR: u32 = 0x0303;
const ES_CENTER: u32 = 0x0001;
const ES_RIGHT: u32 = 0x0002;
const ES_UPPERCASE: u32 = 0x0008;
const ES_LOWERCASE: u32 = 0x0010;
const ES_NOHIDESEL: u32 = 0x0100;
const ES_NUMBER: u32 = 0x2000;
const MK_LBUTTON: usize = 0x0001;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClassNameW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
}

/// Whether `hwnd` is an `EDIT` window.
fn is_edit_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 8];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    n == 4 && String::from_utf16_lossy(&buf[..4]).eq_ignore_ascii_case("edit")
}

fn align_style(a: Alignment) -> u32 {
    match a {
        Alignment::LeftJustify => 0,
        Alignment::Center => ES_CENTER,
        Alignment::RightJustify => ES_RIGHT,
    }
}

/// The styles a live edit takes (`SetWindowLong`).
fn live_style(e: &Edit) -> u32 {
    let case = match e.char_case {
        EditCharCase::Normal => 0,
        EditCharCase::UpperCase => ES_UPPERCASE,
        EditCharCase::LowerCase => ES_LOWERCASE,
    };
    case | if e.numbers_only { ES_NUMBER } else { 0 }
}

/// Styles added when the edit or memo is made.
pub(super) fn create_style(app: &App, id: ComponentId) -> u32 {
    if let Some(e) = app.get::<Edit>(id) {
        align_style(e.alignment) | live_style(e) | if e.hide_selection { 0 } else { ES_NOHIDESEL }
    } else if let Some(m) = app.get::<Memo>(id) {
        align_style(m.alignment) | if m.hide_selection { 0 } else { ES_NOHIDESEL }
    } else {
        0
    }
}

/// A model char index (line breaks one char) in the native text (UTF-16,
/// `\r\n`).
fn to_native(text: &str, index: usize) -> usize {
    let mut n = 0;
    let mut chars = 0;
    for c in text.chars() {
        if chars >= index {
            break;
        }
        n += c.len_utf16();
        if c != '\r' {
            chars += 1;
        }
    }
    n
}

/// A native UTF-16 offset as a model char index.
fn from_native(text: &str, offset: usize) -> usize {
    let mut n = 0;
    let mut chars = 0;
    for c in text.chars() {
        if n >= offset {
            break;
        }
        n += c.len_utf16();
        if c != '\r' {
            chars += 1;
        }
    }
    chars
}

fn native_selection(hwnd: HWND) -> (usize, usize) {
    let (mut a, mut b) = (0u32, 0u32);
    unsafe {
        SendMessageW(
            hwnd,
            EM_GETSEL,
            &mut a as *mut u32 as WPARAM,
            &mut b as *mut u32 as LPARAM,
        )
    };
    let text = window_text(hwnd);
    let (a, b) = (
        from_native(&text, a as usize),
        from_native(&text, b as usize),
    );
    (a.min(b), a.max(b))
}

/// The model's selection of edit or memo `id`.
fn model_selection(app: &App, id: ComponentId) -> Option<(usize, usize)> {
    app.get::<Edit>(id)
        .map(|e| e.ed.selection())
        .or_else(|| app.get::<Memo>(id).map(|m| m.ed.selection()))
}

/// Tells the control where the user put the selection, if it moved.
fn report(hwnd: HWND, id: ComponentId) {
    let (a, b) = native_selection(hwnd);
    if with_app(|app| model_selection(app, id))
        .flatten()
        .is_some_and(|m| m != (a, b))
    {
        let args = UserArgs {
            id: EDIT_NATIVE_SELECTION,
            wparam: a as i64,
            lparam: (b - a) as i64,
            result: 0,
        };
        push(InputEvent::Message(id, Message::User(args)));
    }
}

/// After the general `CONTENT` sync: the live styles and a selection set
/// by the program.
pub(super) fn sync(app: &App, id: ComponentId, hwnd: HWND, dirty: Dirty) {
    if !dirty.contains(Dirty::CONTENT) {
        return;
    }
    let (sel, anchor_caret) = if let Some(e) = app.get::<Edit>(id) {
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let want = (style & !(ES_UPPERCASE | ES_LOWERCASE | ES_NUMBER)) | live_style(e);
            if want != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, want as i32 as isize);
            }
        }
        (e.sel_dirty.replace(false), (e.ed.anchor, e.ed.caret))
    } else if let Some(m) = app.get::<Memo>(id) {
        (m.sel_dirty.replace(false), (m.ed.anchor, m.ed.caret))
    } else {
        return;
    };
    if sel {
        let text = window_text(hwnd);
        let (a, c) = (
            to_native(&text, anchor_caret.0),
            to_native(&text, anchor_caret.1),
        );
        unsafe { SendMessageW(hwnd, EM_SETSEL, a, c as LPARAM) };
    }
}

/// Messages to an edit or memo before the general handling: `Some` when
/// handled here.
pub(super) fn subclass(hwnd: HWND, id: ComponentId, msg: UINT, w: WPARAM) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_KEYDOWN | WM_CHAR | WM_KEYUP | WM_LBUTTONUP | WM_MOUSEMOVE
    ) {
        return None;
    }
    if !with_app(|app| app.get::<Edit>(id).is_some() || app.get::<Memo>(id).is_some())
        .unwrap_or(false)
    {
        return None;
    }
    match msg {
        WM_KEYDOWN => {
            // Undo and redo are the control's (many steps; the EDIT
            // class has one).
            let shift = shift_state();
            let ctrl = shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt);
            if ctrl && (w == b'Z' as usize || w == b'Y' as usize) {
                push(InputEvent::KeyDown {
                    key: VirtualKey(w as u16),
                    shift,
                });
                return Some(0);
            }
            None
        }
        // Ctrl+Z / Ctrl+Y as characters: the EDIT class would undo too.
        WM_CHAR if w == 0x1A || w == 0x19 => Some(0),
        WM_KEYUP | WM_LBUTTONUP => {
            report(hwnd, id);
            None
        }
        WM_MOUSEMOVE if w & MK_LBUTTON != 0 => {
            report(hwnd, id);
            None
        }
        _ => None,
    }
}

/// [`Widgetset::edit_command`] on a native edit or memo.
/// (The control is taken out of the application while this runs.)
pub(super) fn command(id: ComponentId, cmd: EditCommand) -> Option<bool> {
    let hwnd = hwnd_of(id).filter(|h| is_edit_window(*h))?;
    let (a, b) = native_selection(hwnd);
    let msg = match cmd {
        EditCommand::Copy if a < b => WM_COPY,
        EditCommand::Cut if a < b => WM_CUT,
        EditCommand::Delete if a < b => WM_CLEAR,
        EditCommand::Paste => WM_PASTE,
        EditCommand::SelectAll => {
            unsafe { SendMessageW(hwnd, EM_SETSEL, 0, -1) };
            report(hwnd, id);
            return Some(true);
        }
        EditCommand::Undo | EditCommand::Redo => return None,
        _ => return Some(false),
    };
    unsafe { SendMessageW(hwnd, msg, 0, 0) };
    Some(true)
}

/// [`Widgetset::edit_selection`] of a native edit or memo.
pub(super) fn selection(id: ComponentId) -> Option<(usize, usize)> {
    let (a, b) = native_selection(hwnd_of(id).filter(|h| is_edit_window(*h))?);
    Some((a, b - a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_skip_carriage_returns_and_count_utf16() {
        let t = "ab\r\nc\u{1F600}d";
        assert_eq!(to_native(t, 3), 4);
        assert_eq!(from_native(t, 4), 3);
        assert_eq!(to_native(t, 5), 7);
        assert_eq!(from_native(t, 7), 5);
    }
}
