//! The GTK 3 widgetset: for Linux, and for Windows too.
//!
//! Mapping, in LCL terms:
//!
//! * a top-level form → a `GtkWindow` holding its menu bar and a client
//!   `GtkFixed` with a window of its own, where its controls go;
//! * `Button`, `CheckBox`, `RadioButton`, `Edit`, `Memo`, `ListBox`,
//!   `ComboBox` and `ProgressBar` → the matching GTK widgets;
//! * everything else (panels, labels, grids, custom controls, embedded
//!   forms) → a `GtkFixed` with its own window whose `draw` paints the
//!   control on a cairo canvas ([`canvas::CairoCanvas`]).
//!
//! Mouse input goes to the application as in the Win32 widgetset: from the
//! top-level form's client, in its coordinates, and the application hit
//! tests (so the form designer works the same).  Keys are seen first at
//! the window: a native widget gets the ones its control wants.  Menus,
//! message boxes, file and color dialogs, the clipboard and tray icons are
//! GTK's.
//!
//! The GTK libraries are loaded at run time ([`runtime`]), so a program
//! built with the `gtk` feature runs where GTK 3 is: on Linux the system's,
//! on Windows a runtime folder used where it is, never installed.

#![allow(clippy::missing_safety_doc)]

pub mod canvas;
pub mod ffi;
pub mod runtime;

// Wave 1: a package's native code is a module of its own here
// (`mod edits;` under its line); this file only gets one-line calls
// to it at the dispatch points (create_handle, sync_control, the
// message loop).
// package A (graphics):
// package B (edits):
mod edits;
// package C (lists):
mod lists;
// package D (containers):
mod scrollbox;
// package E (buttons, indicators):
mod indicators;
// package F (framework):
mod shell;
// package G (data):
// package H (dialogs, services):
// .NET gap packages (N6: task bar progress):
#[cfg(feature = "taskbar")]
mod taskbar;
// N7 (screen readers):
#[cfg(feature = "accessibility")]
mod access;
#[cfg(test)]
mod tests;
// W2-S + N4 (styles, dark mode, theme settings):
pub(crate) mod theme;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::rc::Rc;
use std::time::Duration;

use self::canvas::{CairoCanvas, PangoMetrics};
use self::ffi::*;
use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, MarkStyle, NativeHandle, NativeKind, OverlayMark};
use crate::extctrls::ProgressBar;
use crate::graphics::{Canvas, Image, TextMetrics};
use crate::messages::{Message, UserArgs};
use crate::stdctrls::{
    CheckBox, CheckBoxState, ComboBox, ComboBoxStyle, Edit, ListBox, Memo, RadioButton,
};
use crate::types::*;
use crate::widgetset::{FileDialogParams, InputEvent, ScreenInfo, Widgetset};

/// What stands for a control in GTK.
#[derive(Clone)]
struct Native {
    /// What sits in the parent (a scrolled window around a list; the
    /// `GtkWindow` of a top-level form).
    outer: P,
    /// The widget itself (the list, the text view, the entry).
    inner: P,
    /// Where child controls go (`null` for leaves).
    fixed: P,
    kind: NativeKind,
    top: bool,
    /// A top-level form's box (menu bar, client) and menu bar.
    vbox: P,
    menubar: P,
    /// A radio button's hidden partner: activating it unchecks the button.
    radio_partner: P,
    #[cfg(feature = "accessibility")]
    accessible_list: P,
    /// The items last put into a list / combo box (shared: `native()`
    /// clones the record on every lookup).
    list_items: Rc<Vec<String>>,
}

#[derive(Default)]
struct State {
    natives: HashMap<ComponentId, Native>,
    /// Every GTK widget that stands for a control (outer and inner).
    widget_ids: HashMap<usize, ComponentId>,
    events: Vec<InputEvent>,
    /// Set while the widgetset changes widgets itself: their signals are
    /// not the user's.
    syncing: bool,
    menu_items: HashMap<usize, ComponentId>,
    /// A popup menu is running: the item chosen, and whether it closed.
    popup: Option<(Option<ComponentId>, bool)>,
    timeout_fired: bool,
    /// Each overlay's mark widgets and the color each shows.
    marks: HashMap<ComponentId, Vec<(usize, Color)>>,
    scrollbar_parents: HashSet<ComponentId>,
    /// What each mark widget draws (its rectangle at its own origin).
    mark_colors: HashMap<usize, OverlayMark>,
    /// Where each mark widget was last put (left, top, width, height): GTK queues a resize on every
    /// move and size request, so an unchanged placement is not sent again.
    mark_placed: HashMap<usize, (i32, i32, i32, i32)>,
    hint_text: String,
    drag_image: Option<Image>,
    trays: HashMap<usize, ComponentId>,
    metrics: Option<Rc<PangoMetrics>>,
    /// The bounds a top-level form had in the normal state.
    normal_bounds: HashMap<ComponentId, Rect>,
    /// The input method context the painted controls type through (0: not made yet) (XPLAT-01).
    im: usize,
    /// `Screen.Cursor` while one is set: it overrides each control's own (XPLAT-08).
    screen_cursor: Option<Cursor>,
    /// What each form's menu bar was built from (XPLAT-09).
    menu_sig: HashMap<ComponentId, u64>,
    /// The `GtkWindow` of the form that was activated last (0: none): the parent of message boxes, which are
    /// asked for between event rounds when no `App` is at hand (XPLAT-10).
    active_top: usize,
    /// The window the input method context was last given as its client (0: none) (XPLAT-01).
    im_client: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static APP: Cell<*const App> = const { Cell::new(std::ptr::null()) };
}

fn with_app<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    let p = APP.with(|a| a.get());
    // SAFETY: set only while a call holding `&App` runs, on this thread.
    (!p.is_null()).then(|| f(unsafe { &*p }))
}

/// Holds the app pointer for a call and restores the previous one on drop (calls can nest).
struct AppGuard(*const App);
impl AppGuard {
    fn set(app: &App) -> AppGuard {
        AppGuard(APP.with(|a| a.replace(app as *const App)))
    }
}
impl Drop for AppGuard {
    fn drop(&mut self) {
        APP.with(|a| a.set(self.0));
    }
}

fn push(ev: InputEvent) {
    STATE.with(|s| s.borrow_mut().events.push(ev));
}
fn id_of(w: P) -> Option<ComponentId> {
    STATE.with(|s| s.borrow().widget_ids.get(&(w as usize)).copied())
}
fn native(id: ComponentId) -> Option<Native> {
    STATE.with(|s| s.borrow().natives.get(&id).cloned())
}
fn syncing() -> bool {
    STATE.with(|s| s.borrow().syncing)
}
fn metrics() -> Rc<PangoMetrics> {
    STATE.with(|s| {
        s.borrow_mut()
            .metrics
            .get_or_insert_with(|| Rc::new(PangoMetrics::new()))
            .clone()
    })
}

/// Runs `f` with native signals marked as the widgetset's own.
fn quietly<R>(f: impl FnOnce() -> R) -> R {
    let was = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().syncing, true));
    let r = f();
    STATE.with(|s| s.borrow_mut().syncing = was);
    r
}

fn is_native_kind(kind: NativeKind) -> bool {
    matches!(
        kind,
        NativeKind::Button
            | NativeKind::CheckBox
            | NativeKind::RadioButton
            | NativeKind::Edit
            | NativeKind::Memo
            | NativeKind::ListBox
            | NativeKind::ComboBox
            | NativeKind::ProgressBar
    )
}

/// CCL's `&` mnemonics as GTK's `_` (a literal `_` doubled).
fn mnemonic(caption: &str) -> String {
    let mut out = String::new();
    let mut chars = caption.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' if chars.peek() == Some(&'&') => {
                out.push('&');
                chars.next();
            }
            '&' => out.push('_'),
            '_' => out.push_str("__"),
            c => out.push(c),
        }
    }
    out
}

/// GDK modifier state as CCL's.
fn shift_of(state: c_uint) -> ShiftState {
    let mut s = ShiftState::empty();
    for (mask, key) in [
        (GDK_SHIFT_MASK, ShiftKey::Shift),
        (GDK_CONTROL_MASK, ShiftKey::Ctrl),
        (GDK_MOD1_MASK, ShiftKey::Alt),
        (GDK_SUPER_MASK, ShiftKey::Meta),
        (GDK_BUTTON1_MASK, ShiftKey::Left),
        (GDK_BUTTON2_MASK, ShiftKey::Middle),
        (GDK_BUTTON3_MASK, ShiftKey::Right),
    ] {
        if state & mask != 0 {
            s.include(key);
        }
    }
    s
}

/// A GDK key value as the virtual key CCL (and Windows) names it.
pub fn virtual_key(keyval: c_uint) -> Option<VirtualKey> {
    let vk = match keyval {
        0x61..=0x7a => keyval - 0x20,
        0x41..=0x5a | 0x30..=0x39 => keyval,
        0x20 => 0x20,
        0xffbe..=0xffd5 => 0x70 + (keyval - 0xffbe),
        0xff0d | 0xff8d => 0x0D,
        0xff1b => 0x1B,
        0xff09 | 0xfe20 => 0x09,
        0xff08 => 0x08,
        0xffff | 0xff9f => 0x2E,
        0xff63 | 0xff9e => 0x2D,
        0xff50 | 0xff95 => 0x24,
        0xff57 | 0xff9c => 0x23,
        0xff51 | 0xff96 => 0x25,
        0xff52 | 0xff97 => 0x26,
        0xff53 | 0xff98 => 0x27,
        0xff54 | 0xff99 => 0x28,
        0xff55 | 0xff9a => 0x21,
        0xff56 | 0xff9b => 0x22,
        0xffe1 | 0xffe2 => 0x10,
        0xffe3 | 0xffe4 => 0x11,
        0xffe9 | 0xffea => 0x12,
        0xffeb | 0xffec => 0x5B,
        0xff67 => 0x5D,
        0xffb0..=0xffb9 => 0x60 + (keyval - 0xffb0),
        0xffaa => 0x6A,
        0xffab => 0x6B,
        0xffad => 0x6D,
        0xffae => 0x6E,
        0xffaf => 0x6F,
        0x2d | 0x5f => 0xBD,
        0x3d | 0x2b => 0xBB,
        0x2c | 0x3c => 0xBC,
        0x2e | 0x3e => 0xBE,
        0x2f | 0x3f => 0xBF,
        0x3b | 0x3a => 0xBA,
        0x27 | 0x22 => 0xDE,
        0x5b | 0x7b => 0xDB,
        0x5c | 0x7c => 0xDC,
        0x5d | 0x7d => 0xDD,
        0x60 | 0x7e => 0xC0,
        _ => return None,
    };
    Some(VirtualKey(vk as u16))
}

/// The GDK key value of a virtual key (menu shortcut labels).
fn keyval_of(key: VirtualKey) -> c_uint {
    let k = c_uint::from(key.0);
    match k {
        0x41..=0x5a => k + 0x20,
        0x30..=0x39 | 0x20 => k,
        0x70..=0x87 => 0xffbe + (k - 0x70),
        0x0D => 0xff0d,
        0x1B => 0xff1b,
        0x09 => 0xff09,
        0x08 => 0xff08,
        0x2E => 0xffff,
        0x2D => 0xff63,
        0x24 => 0xff50,
        0x23 => 0xff57,
        0x25 => 0xff51,
        0x26 => 0xff52,
        0x27 => 0xff53,
        0x28 => 0xff54,
        0x21 => 0xff55,
        0x22 => 0xff56,
        0xBD => 0x2d,
        0xBB => 0x3d,
        0xBC => 0x2c,
        0xBE => 0x2e,
        0xBF => 0x2f,
        _ => 0,
    }
}

/// The top-level form whose client holds widget `w`, and the client's
/// GDK window.
fn form_of_widget(w: P) -> Option<(ComponentId, P)> {
    let api = api();
    let top = unsafe { (api.gtk_widget_get_toplevel)(w) };
    let form = id_of(top)?;
    let n = native(form)?;
    Some((form, unsafe { (api.gtk_widget_get_window)(n.fixed) }))
}

/// An event's position in the client of the form `w` is in.
fn form_position(w: P, event: P) -> Option<(ComponentId, Point)> {
    let api = api();
    let (form, client) = form_of_widget(w)?;
    // The event's place in its own window, that window's place on the
    // screen, and the client's: what the root coordinates say, without
    // trusting them (a synthesized event's are the pointer's).
    let (mut x, mut y) = (0.0, 0.0);
    let (mut ex, mut ey, mut ox, mut oy) = (0, 0, 0, 0);
    unsafe {
        (api.gdk_event_get_coords)(event, &mut x, &mut y);
        let window = (api.gdk_event_get_window)(event);
        if !window.is_null() {
            (api.gdk_window_get_origin)(window, &mut ex, &mut ey);
        }
        if !client.is_null() {
            (api.gdk_window_get_origin)(client, &mut ox, &mut oy);
        }
    }
    Some((
        form,
        Point::new(ex + x.floor() as i32 - ox, ey + y.floor() as i32 - oy),
    ))
}

fn event_state(event: P) -> c_uint {
    let mut s = 0;
    unsafe {
        (api().gdk_event_get_state)(event, &mut s);
    }
    s
}

fn mouse_button(event: P) -> MouseButton {
    let mut b = 1;
    unsafe {
        (api().gdk_event_get_button)(event, &mut b);
    }
    match b {
        2 => MouseButton::Middle,
        3 => MouseButton::Right,
        _ => MouseButton::Left,
    }
}

/// Whether the control behind `id` is being designed: its widget does not
/// react to the mouse, the designer does.
fn is_designing(id: ComponentId) -> bool {
    with_app(|app| {
        let mut cur = Some(id);
        for _ in 0..8 {
            let Some(c) = cur.and_then(|i| app.get_dyn(i)) else {
                return false;
            };
            if c.base().is_designing() {
                return true;
            }
            cur = c.owner();
        }
        false
    })
    .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Signal handlers
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_button_press(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some((form, pos)) = form_position(w, event) else {
            return 0;
        };
        let ty = unsafe { (api().gdk_event_get_event_type)(event) };
        if ty == GDK_3BUTTON_PRESS {
            return 1;
        }
        let button = mouse_button(event);
        if ty == GDK_2BUTTON_PRESS {
            push(InputEvent::DblClick { form, pos });
            return 1;
        }
        push(InputEvent::MouseDown {
            form,
            button,
            shift: shift_of(event_state(event)),
            pos,
        });
        1
    })
}

unsafe extern "C" fn on_button_release(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some((form, pos)) = form_position(w, event) else {
            return 0;
        };
        push(InputEvent::MouseUp {
            form,
            button: mouse_button(event),
            shift: shift_of(event_state(event)),
            pos,
        });
        1
    })
}

unsafe extern "C" fn on_motion(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some((form, pos)) = form_position(w, event) else {
            return 0;
        };
        push(InputEvent::MouseMove {
            form,
            shift: shift_of(event_state(event)),
            pos,
        });
        // The cursor of the control the application sees there (or the one
        // capturing the mouse): the designer decides the shape over a form.
        let cursor = with_app(|app| {
            let target = match app.screen.capture {
                Some(c) if app.exists(c) => Some(c),
                _ => app.control_at_pos(form, pos).map(|(c, _)| c),
            }?;
            app.control(target).map(|c| c.ctl().cursor())
        })
        .flatten();
        let screen_cursor = STATE.with(|s| s.borrow().screen_cursor);
        if let Some(c) = screen_cursor.or(cursor) {
            let window = unsafe { (api().gdk_event_get_window)(event) };
            set_cursor(window, c);
        }
        1
    })
}

unsafe extern "C" fn on_leave(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        // Only when the pointer leaves the form's client altogether.
        let Some((form, pos)) = form_position(w, event) else {
            return 0;
        };
        let size = with_app(|app| {
            app.control(form)
                .map(|c| (c.ctl().width(), c.ctl().height()))
        })
        .flatten()
        .unwrap_or((0, 0));
        if pos.x < 0 || pos.y < 0 || pos.x >= size.0 || pos.y >= size.1 {
            push(InputEvent::MouseMove {
                form,
                shift: ShiftState::empty(),
                pos: Point::new(-100_000, -100_000),
            });
        }
        0
    })
}

unsafe extern "C" fn on_scroll(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some((form, pos)) = form_position(w, event) else {
            return 0;
        };
        let api = api();
        let mut dir = 0;
        let delta = unsafe {
            if (api.gdk_event_get_scroll_direction)(event, &mut dir) != 0 {
                match dir {
                    GDK_SCROLL_UP => 120,
                    GDK_SCROLL_DOWN => -120,
                    _ => 0,
                }
            } else {
                let (mut dx, mut dy) = (0.0, 0.0);
                (api.gdk_event_get_scroll_deltas)(event, &mut dx, &mut dy);
                (-dy * 120.0) as i32
            }
        };
        if delta == 0 {
            return 1;
        }
        let target = with_app(|app| app.control_at_pos(form, pos)).flatten();
        if let Some((t, local)) = target {
            let shift = shift_of(event_state(event));
            push(InputEvent::Message(
                t,
                Message::MouseWheel(crate::messages::MouseWheelArgs {
                    shift,
                    delta,
                    pos: local,
                    handled: false,
                }),
            ));
        }
        1
    })
}

/// A native widget's mouse press: its own, unless it is being designed.
unsafe extern "C" fn on_native_press(w: P, event: P, data: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        if is_designing(id) {
            return unsafe { on_button_press(w, event, data) };
        }
        // The widget handles the press itself (a combo box opens its list): CCL only dismisses the hint.
        push(InputEvent::NativePress);
        0
    })
}
unsafe extern "C" fn on_native_release(w: P, event: P, data: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        if is_designing(id) {
            return unsafe { on_button_release(w, event, data) };
        }
        0
    })
}
unsafe extern "C" fn on_native_motion(w: P, event: P, data: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        if is_designing(id) {
            return unsafe { on_motion(w, event, data) };
        }
        0
    })
}

unsafe extern "C" fn on_focus_in(w: P, _event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        if let Some(id) = id_of(w) {
            let top = native(id).is_some_and(|n| n.top);
            if top {
                if let Some(n) = native(id) {
                    STATE.with(|s| s.borrow_mut().active_top = n.outer as usize);
                }
                let im = STATE.with(|s| s.borrow().im) as P;
                if !im.is_null() {
                    unsafe { (api().gtk_im_context_focus_in)(im) };
                }
                push(InputEvent::Activated(id));
            } else {
                push(InputEvent::FocusChanged(Some(id)));
            }
        }
        0
    })
}

/// The input method context for the controls CCL paints itself, made on first use, set to the window of `w`
/// (null when GTK has none) (XPLAT-01).
fn im_context(w: P) -> P {
    let api = api();
    let mut ctx = STATE.with(|s| s.borrow().im) as P;
    if ctx.is_null() {
        ctx = unsafe { (api.gtk_im_multicontext_new)() };
        if ctx.is_null() {
            return ctx;
        }
        unsafe {
            connect(ctx, "commit", on_im_commit as GCallback);
            // The pre-edit text is shown by the input method itself (in its candidate window): CCL's
            // controls only take committed text.
            (api.gtk_im_context_set_use_preedit)(ctx, 0);
            (api.gtk_im_context_focus_in)(ctx);
        }
        STATE.with(|s| s.borrow_mut().im = ctx as usize);
    }
    unsafe { (api.gtk_im_context_set_client_window)(ctx, (api.gtk_widget_get_window)(w)) };
    STATE.with(|s| s.borrow_mut().im_client = w as usize);
    ctx
}

/// `CclFixed`: the GtkFixed of every CCL control that is no native widget, as large as CCL says and no
/// larger.  A plain GtkFixed asks for at least its children's extent, so a child reaching past its
/// parent's edge (the Data Diagram's toolbar hint) made the parent, and every GtkFixed round it, wider
/// than its bounds, over its neighbors (the document area over the right dock).  Its size is its size
/// request only (GTK adds that to the zero below), and its window clips such a child, as Win32 does.
/// 0 when GTK would not make the type (a plain GtkFixed is used then).
fn ccl_fixed_type() -> GType {
    static TYPE: std::sync::OnceLock<GType> = std::sync::OnceLock::new();
    *TYPE.get_or_init(|| {
        let api = api();
        unsafe {
            let parent = (api.gtk_fixed_get_type)();
            let mut q = GTypeQuery {
                type_: 0,
                type_name: std::ptr::null(),
                class_size: 0,
                instance_size: 0,
            };
            (api.g_type_query)(parent, &mut q);
            if (q.class_size as usize) < WIDGET_CLASS_GET_PREFERRED_WIDTH + size_of::<usize>() {
                return 0;
            }
            let name = cstr("CclFixed");
            (api.g_type_register_static_simple)(
                parent,
                name.as_ptr(),
                q.class_size,
                ccl_fixed_class_init as GCallback,
                q.instance_size,
                std::ptr::null(),
                0,
            )
        }
    })
}

type PreferredSize = unsafe extern "C" fn(P, *mut c_int, *mut c_int);

unsafe extern "C" fn ccl_fixed_class_init(class: P, _data: P) {
    let f: PreferredSize = ccl_fixed_preferred_size;
    unsafe {
        let base = class.cast::<u8>();
        for at in [
            WIDGET_CLASS_GET_PREFERRED_WIDTH,
            WIDGET_CLASS_GET_PREFERRED_HEIGHT,
        ] {
            base.add(at).cast::<PreferredSize>().write(f);
        }
    }
}

/// Nothing of the children: the size request alone decides.
unsafe extern "C" fn ccl_fixed_preferred_size(_w: P, min: *mut c_int, natural: *mut c_int) {
    for p in [min, natural] {
        if !p.is_null() {
            unsafe { p.write(0) };
        }
    }
}

thread_local! {
    /// The control and caret rectangle the input method was last told about.
    static IM_AT: Cell<Option<(ComponentId, Rect)>> = const { Cell::new(None) };
}

/// Tells the input method where the focused painted control's caret is, so its candidate window
/// opens there (XPLAT-01). Only a change reaches GTK.
fn follow_im_caret(app: &App) {
    let im = STATE.with(|s| s.borrow().im) as P;
    let client = STATE.with(|s| s.borrow().im_client) as P;
    if im.is_null() || client.is_null() {
        return;
    }
    let Some(id) = app.focused() else { return };
    let Some(n) = native(id).filter(|n| !is_native_kind(n.kind) && !n.inner.is_null()) else {
        return;
    };
    let Some(r) = app.control(id).and_then(|c| c.text_input_rect()) else {
        return;
    };
    if IM_AT.with(|a| a.get()) == Some((id, r)) {
        return;
    }
    IM_AT.with(|a| a.set(Some((id, r))));
    let (mut x, mut y) = (0, 0);
    let ok = unsafe {
        (api().gtk_widget_translate_coordinates)(n.inner, client, r.left, r.top, &mut x, &mut y)
    };
    if ok == 0 {
        return;
    }
    let area = GdkRectangle {
        x,
        y,
        width: r.width().max(1),
        height: r.height().max(1),
    };
    unsafe { (api().gtk_im_context_set_cursor_location)(im, &area) };
}

thread_local! {
    /// What this program put on the clipboard (format, data), for `on_clipboard_get`.
    static CLIP_ITEMS: RefCell<Vec<(String, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
    /// Counts the changes of the clipboard's owner that were seen.
    static CLIP_SEQUENCE: Cell<u64> = const { Cell::new(1) };
    static CLIP_WATCHED: Cell<bool> = const { Cell::new(false) };
}

fn clipboard() -> P {
    let api = api();
    let atom = cstr("CLIPBOARD");
    unsafe { (api.gtk_clipboard_get)((api.gdk_atom_intern)(atom.as_ptr(), 0)) }
}

/// Counts the owner changes of the clipboard, for `clipboard_sequence`.
fn watch_clipboard(cb: P) {
    if cb.is_null() || CLIP_WATCHED.with(|w| w.replace(true)) {
        return;
    }
    unsafe { connect(cb, "owner-change", on_clipboard_owner as GCallback) };
}

unsafe extern "C" fn on_clipboard_owner(_cb: P, _event: P, _: P) {
    CLIP_SEQUENCE.with(|s| s.set(s.get() + 1));
}

/// Somebody asks for what this program put on the clipboard.
unsafe extern "C" fn on_clipboard_get(_cb: P, sel: P, info: c_uint, _: P) {
    crate::fault::callback(Default::default, || {
        CLIP_ITEMS.with(|c| {
            let c = c.borrow();
            if let Some((_, data)) = c.get(info as usize) {
                let target = unsafe { (api().gtk_selection_data_get_target)(sel) };
                unsafe {
                    (api().gtk_selection_data_set)(
                        sel,
                        target,
                        8,
                        data.as_ptr(),
                        data.len() as c_int,
                    )
                };
            }
        })
    })
}

/// Another program took the clipboard.
unsafe extern "C" fn on_clipboard_clear(_cb: P, _: P) {
    crate::fault::callback(Default::default, || {
        CLIP_ITEMS.with(|c| c.borrow_mut().clear())
    })
}

/// The CCL name of a clipboard target (`text/plain` for the text targets); `None` for the
/// protocol's own targets (`TARGETS`, `TIMESTAMP`...).
fn clipboard_format_name(target: &str) -> Option<String> {
    match target {
        "UTF8_STRING" | "STRING" | "TEXT" | "COMPOUND_TEXT" => Some("text/plain".to_string()),
        t if t.starts_with("text/plain") => Some("text/plain".to_string()),
        t if t.contains('/') => Some(t.to_string()),
        _ => None,
    }
}

/// What the input method typed (a composed or dead-key character, a Chinese or Japanese word).
unsafe extern "C" fn on_im_commit(_ctx: P, text: *const c_char, _: P) {
    crate::fault::callback(Default::default, || {
        for c in unsafe { from_c(text) }.chars().filter(|c| !c.is_control()) {
            push(InputEvent::KeyPress(c));
        }
    })
}

/// Whether the key event is for the input method: a painted control has the focus and no shortcut modifier is down.
fn im_wanted(state: c_uint) -> bool {
    if state & (GDK_CONTROL_MASK | GDK_MOD1_MASK) != 0 {
        return false;
    }
    let focused = with_app(|app| app.focused()).flatten();
    !focused
        .and_then(native)
        .is_some_and(|n| is_native_kind(n.kind))
}

unsafe extern "C" fn on_key_press(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let api = api();
        let mut keyval = 0;
        unsafe {
            (api.gdk_event_get_keyval)(event, &mut keyval);
        }
        let state = event_state(event);
        let mut shift = shift_of(state);
        for b in [ShiftKey::Left, ShiftKey::Middle, ShiftKey::Right] {
            shift.exclude(b);
        }
        // Dead keys, compose and input methods first (XPLAT-01): a character they commit arrives as a
        // KeyPress through `on_im_commit`; only the key's own KeyDown is pushed here.
        let mut down_pushed = false;
        if im_wanted(state) {
            let ctx = im_context(w);
            if !ctx.is_null() {
                let printable = char::from_u32(unsafe { (api.gdk_keyval_to_unicode)(keyval) })
                    .is_some_and(|c| c != '\0' && !c.is_control());
                if printable && let Some(key) = virtual_key(keyval) {
                    push(InputEvent::KeyDown { key, shift });
                    down_pushed = true;
                }
                if unsafe { (api.gtk_im_context_filter_keypress)(ctx, event) } != 0 {
                    return 1;
                }
            }
        }
        let Some(key) = virtual_key(keyval) else {
            // Not a key CCL names: a character, maybe.
            return unsafe { key_char(w, keyval, state) };
        };
        // A native widget gets the keys its control wants.
        let focused = with_app(|app| app.focused()).flatten();
        let native_focus = focused.and_then(native).filter(|n| is_native_kind(n.kind));
        if let (Some(f), Some(_)) = (focused, &native_focus) {
            let wants = with_app(|app| app.control(f).is_some_and(|c| c.wants_key(key, shift)))
                .unwrap_or(false);
            if wants {
                return 0;
            }
            push(InputEvent::KeyDown { key, shift });
            return i32::from(matches!(
                key,
                VirtualKey::TAB | VirtualKey::RETURN | VirtualKey::ESCAPE
            ));
        }
        if !down_pushed {
            push(InputEvent::KeyDown { key, shift });
        }
        // Alt opens the menu bar (GTK's mnemonics).
        if shift.contains(ShiftKey::Alt) && !shift.contains(ShiftKey::Ctrl) {
            return 0;
        }
        if !shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt) {
            let ch = unsafe { (api.gdk_keyval_to_unicode)(keyval) };
            if let Some(c) = char::from_u32(ch).filter(|c| *c != '\0' && !c.is_control()) {
                push(InputEvent::KeyPress(c));
            }
        }
        1
    })
}

/// A key press CCL has no virtual key for: a character for a custom
/// control (natives type it themselves).
unsafe fn key_char(_w: P, keyval: c_uint, state: c_uint) -> gboolean {
    let focused = with_app(|app| app.focused()).flatten();
    if focused
        .and_then(native)
        .is_some_and(|n| is_native_kind(n.kind))
    {
        return 0;
    }
    if state & (GDK_CONTROL_MASK | GDK_MOD1_MASK) != 0 {
        return 0;
    }
    let ch = unsafe { (api().gdk_keyval_to_unicode)(keyval) };
    match char::from_u32(ch).filter(|c| *c != '\0' && !c.is_control()) {
        Some(c) => {
            push(InputEvent::KeyPress(c));
            1
        }
        None => 0,
    }
}

unsafe extern "C" fn on_key_release(w: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let mut keyval = 0;
        unsafe {
            (api().gdk_event_get_keyval)(event, &mut keyval);
        }
        // Input methods want the releases too (XPLAT-01).
        if im_wanted(event_state(event)) {
            let ctx = im_context(w);
            if !ctx.is_null() && unsafe { (api().gtk_im_context_filter_keypress)(ctx, event) } != 0
            {
                return 1;
            }
        }
        if let Some(key) = virtual_key(keyval) {
            push(InputEvent::KeyUp {
                key,
                shift: shift_of(event_state(event)),
            });
        }
        0
    })
}

unsafe extern "C" fn on_delete(w: P, _event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        if let Some(id) = id_of(w) {
            push(InputEvent::CloseRequest(id));
        }
        1
    })
}

/// A form takes (`AllowDropFiles`) or stops taking files dragged from the desktop (`text/uri-list`).
/// Only copies and links are accepted: a move would have the source delete what it handed over.
unsafe fn set_file_drop(w: P, on: bool) {
    let api = api();
    unsafe {
        if on {
            let target = cstr("text/uri-list");
            let entry = GtkTargetEntry {
                target: target.as_ptr(),
                flags: 0,
                info: 0,
            };
            (api.gtk_drag_dest_set)(w, GTK_DEST_DEFAULT_ALL, &entry, 1, GDK_ACTION_COPY_LINK);
        } else {
            (api.gtk_drag_dest_unset)(w);
        }
    }
}

/// `drag-data-received` of a form: the dropped URIs go to the application as [`InputEvent::DropFiles`].
unsafe extern "C" fn on_drag_data(
    w: P,
    _context: P,
    x: c_int,
    y: c_int,
    data: P,
    _info: c_uint,
    _time: c_uint,
    _: P,
) {
    crate::fault::callback(Default::default, || {
        if data.is_null() {
            return;
        }
        let api = api();
        let mut text = String::new();
        unsafe {
            let uris = (api.gtk_selection_data_get_uris)(data);
            if !uris.is_null() {
                let mut i = 0;
                while !(*uris.add(i)).is_null() {
                    text.push_str(&from_c(*uris.add(i)));
                    text.push('\n');
                    i += 1;
                }
                (api.g_strfreev)(uris);
            } else {
                // A source that sends the list as plain data.
                let len = (api.gtk_selection_data_get_length)(data);
                let raw = (api.gtk_selection_data_get_data)(data);
                if len > 0 && !raw.is_null() {
                    text = String::from_utf8_lossy(std::slice::from_raw_parts(raw, len as usize))
                        .into_owned();
                }
            }
        }
        deliver_drop(w, x, y, &text);
    })
}

/// Hands a dropped `text/uri-list` (`x`, `y` in the window `w`) to the application.
fn deliver_drop(w: P, x: i32, y: i32, uri_list: &str) {
    let Some(form) = id_of(w) else { return };
    let files = crate::fileuri::paths_from_uri_list(uri_list);
    if files.is_empty() {
        return;
    }
    // The form's client area starts below the menu bar: the position is in client coordinates.
    let (mut cx, mut cy) = (x, y);
    if let Some(n) = native(form).filter(|n| !n.fixed.is_null()) {
        unsafe {
            (api().gtk_widget_translate_coordinates)(w, n.fixed, x, y, &mut cx, &mut cy);
        }
    }
    push(InputEvent::DropFiles {
        form,
        files,
        pos: Point::new(cx, cy),
    });
}

/// The form's client scrolled window keeps still: the wheel is CCL's
/// (the client heard it first).
unsafe extern "C" fn on_scroll_swallow(_w: P, _event: P, _: P) -> gboolean {
    1
}

unsafe extern "C" fn on_configure(w: P, _event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        let Some(n) = native(id) else { return 0 };
        let api = api();
        let (mut x, mut y, mut cw, mut ch) = (0, 0, 0, 0);
        unsafe {
            (api.gtk_window_get_position)(w, &mut x, &mut y);
            (api.gtk_window_get_size)(w, &mut cw, &mut ch);
        }
        let menu_h = menubar_height(&n);
        let bounds = Rect::bounds(x, y, cw, (ch - menu_h).max(0));
        // Only the latest position counts (see the Win32 widgetset).
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.events
                .retain(|e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == id));
            s.events.push(InputEvent::WindowMoved { form: id, bounds });
            let window = unsafe { (api.gtk_widget_get_window)(w) };
            let st = if window.is_null() {
                0
            } else {
                unsafe { (api.gdk_window_get_state)(window) }
            };
            if st
                & (GDK_WINDOW_STATE_MAXIMIZED
                    | GDK_WINDOW_STATE_ICONIFIED
                    | GDK_WINDOW_STATE_FULLSCREEN)
                == 0
            {
                s.normal_bounds.insert(id, bounds);
            }
        });
        0
    })
}

unsafe extern "C" fn on_window_state(w: P, _event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        let api = api();
        let window = unsafe { (api.gtk_widget_get_window)(w) };
        if window.is_null() {
            return 0;
        }
        let st = unsafe { (api.gdk_window_get_state)(window) };
        let state = if st & GDK_WINDOW_STATE_FULLSCREEN != 0 {
            WindowState::FullScreen
        } else if st & GDK_WINDOW_STATE_ICONIFIED != 0 {
            WindowState::Minimized
        } else if st & GDK_WINDOW_STATE_MAXIMIZED != 0 {
            WindowState::Maximized
        } else {
            WindowState::Normal
        };
        let restored = STATE
            .with(|s| s.borrow().normal_bounds.get(&id).copied())
            .unwrap_or_default();
        STATE.with(|s| {
            s.borrow_mut().events.retain(
                |e| !matches!(e, InputEvent::WindowStateChanged { form, .. } if *form == id),
            )
        });
        push(InputEvent::WindowStateChanged {
            form: id,
            state,
            restored,
        });
        0
    })
}

unsafe extern "C" fn on_draw(w: P, cr: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let Some(id) = id_of(w) else { return 0 };
        let m = metrics();
        with_app(|app| {
            let (Some(c), Some(info)) = (app.control(id), app.paint_info(id)) else {
                return;
            };
            // SAFETY: GTK's cairo context for this draw.
            let mut canvas = unsafe { CairoCanvas::new(cr, &m) };
            let (cw, ch) = unsafe {
                (
                    (api().gtk_widget_get_allocated_width)(w),
                    (api().gtk_widget_get_allocated_height)(w),
                )
            };
            canvas.fill_rect(Rect::new(0, 0, cw, ch), info.color);
            c.paint_with_app(app, &mut canvas, &info);
            crate::styles::end_paint();
        });
        // The children are drawn after (the fixed's own handler).
        0
    })
}

unsafe extern "C" fn on_mark_draw(w: P, cr: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let mark = STATE
            .with(|s| s.borrow().mark_colors.get(&(w as usize)).cloned())
            .unwrap_or_else(|| OverlayMark::fill(Rect::default(), Color::BLACK));
        let m = metrics();
        let mut canvas = unsafe { CairoCanvas::new(cr, &m) };
        let (cw, ch) = unsafe {
            (
                (api().gtk_widget_get_allocated_width)(w),
                (api().gtk_widget_get_allocated_height)(w),
            )
        };
        OverlayMark {
            rect: Rect::new(0, 0, cw, ch),
            ..mark
        }
        .paint(&mut canvas);
        1
    })
}

unsafe extern "C" fn on_mark_realize(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        // Marks never take the mouse: it goes to what is below.
        let api = api();
        unsafe {
            let region = (api.cairo_region_create)();
            (api.gdk_window_input_shape_combine_region)(
                (api.gtk_widget_get_window)(w),
                region,
                0,
                0,
            );
            (api.cairo_region_destroy)(region);
        }
    })
}

unsafe extern "C" fn on_hint_draw(w: P, cr: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let text = STATE.with(|s| s.borrow().hint_text.clone());
        let m = metrics();
        let mut c = unsafe { CairoCanvas::new(cr, &m) };
        let (cw, ch) = unsafe {
            (
                (api().gtk_widget_get_allocated_width)(w),
                (api().gtk_widget_get_allocated_height)(w),
            )
        };
        let r = Rect::new(0, 0, cw, ch);
        if crate::styles::tokens::chrome() {
            let t = crate::styles::tokens::current();
            let hint = crate::richhint::Hint::parse(&text);
            let font = Font::default();
            let lay = hint.layout(&*m, &font, &t);
            hint.paint(&mut c, r, &font, &t, &lay);
            return 1;
        }
        c.fill_rect(r, Color::System(SystemColor::InfoBk));
        c.frame_rect(r, Color::Rgb(118, 118, 118));
        c.text_out(
            Point::new(5, 3),
            &text,
            &Font::default(),
            Color::System(SystemColor::InfoText),
        );
        1
    })
}

unsafe extern "C" fn on_drag_draw(_w: P, cr: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let img = STATE.with(|s| s.borrow().drag_image.clone());
        if let Some(img) = img {
            let m = metrics();
            let mut c = unsafe { CairoCanvas::new(cr, &m) };
            c.draw_image(Point::new(0, 0), &img);
        }
        1
    })
}

unsafe extern "C" fn on_destroy(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        // The input method must not keep a window that is going away (XPLAT-01).
        let (im, client) = STATE.with(|s| {
            let s = s.borrow();
            (s.im as P, s.im_client)
        });
        if !im.is_null() && client == w as usize {
            unsafe { (api().gtk_im_context_reset)(im) };
            unsafe { (api().gtk_im_context_set_client_window)(im, std::ptr::null_mut()) };
            STATE.with(|s| s.borrow_mut().im_client = 0);
        }
        // XPLAT-12: a widget that dies with its parent takes its other registrations and its
        // hidden radio partner with it.
        let partner = STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.active_top == w as usize {
                s.active_top = 0;
            }
            let mut partner = std::ptr::null_mut();
            if let Some(id) = s.widget_ids.remove(&(w as usize))
                && s.natives.get(&id).is_some_and(|n| n.outer == w)
                && let Some(n) = s.natives.remove(&id)
            {
                partner = n.radio_partner;
                s.widget_ids.retain(|_, v| *v != id);
                s.menu_items.retain(|_, v| *v != id);
                s.menu_sig.remove(&id);
            }
            partner
        });
        if !partner.is_null() {
            unsafe { (api().g_object_unref)(partner) };
        }
    })
}

/// A mark widget is owned only by its GtkFixed: when the parent is destroyed GTK frees the mark,
/// so forget it here, or `marks`/`mark_colors`/`mark_placed` would keep a dangling pointer.
unsafe extern "C" fn on_mark_destroy(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let key = w as usize;
            s.mark_colors.remove(&key);
            s.mark_placed.remove(&key);
            for v in s.marks.values_mut() {
                v.retain(|(m, _)| *m != key);
            }
        });
    })
}

unsafe extern "C" fn on_clicked(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        if let Some(id) = id_of(w) {
            push(InputEvent::Message(id, Message::Click));
        }
    })
}

unsafe extern "C" fn on_toggled(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let Some(id) = id_of(w) else { return };
        // A radio button reports being checked, not being unchecked by its
        // partner.
        let kind = native(id).map(|n| n.kind);
        if kind == Some(NativeKind::RadioButton)
            && unsafe { (api().gtk_toggle_button_get_active)(w) } == 0
        {
            return;
        }
        push(InputEvent::Message(id, Message::Click));
    })
}

unsafe extern "C" fn on_entry_changed(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        if let Some(id) = id_of(w) {
            let text = unsafe { from_c((api().gtk_entry_get_text)(w)) };
            push(InputEvent::Message(id, Message::NativeTextChanged(text)));
        }
    })
}

unsafe extern "C" fn on_buffer_changed(buffer: P, data: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let id = ComponentId::from_bits(data as u64);
        let api = api();
        let text = unsafe {
            let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
            (api.gtk_text_buffer_get_start_iter)(buffer, &mut a);
            (api.gtk_text_buffer_get_end_iter)(buffer, &mut b);
            take_c((api.gtk_text_buffer_get_text)(buffer, &a, &b, 1))
        };
        push(InputEvent::Message(id, Message::NativeTextChanged(text)));
    })
}

unsafe extern "C" fn on_row_selected(list: P, row: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let Some(id) = id_of(list) else { return };
        let index = if row.is_null() {
            -1
        } else {
            unsafe { (api().gtk_list_box_row_get_index)(row) }
        };
        push(InputEvent::Message(
            id,
            Message::NativeSelectionChanged(index),
        ));
    })
}

unsafe extern "C" fn on_rows_changed(list: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let Some(id) = id_of(list) else { return };
        let api = api();
        let selected: Vec<i32> = unsafe {
            let list = (api.gtk_list_box_get_selected_rows)(list);
            let rows = list_items(list);
            (api.g_list_free)(list);
            rows.iter()
                .map(|r| (api.gtk_list_box_row_get_index)(*r))
                .collect()
        };
        let n = native(id).map_or(0, |n| n.list_items.len());
        let model = with_app(|app| {
            app.get::<ListBox>(id)
                .map(|l| (0..n).map(|i| l.selected(i)).collect::<Vec<_>>())
        })
        .flatten()
        .unwrap_or_default();
        for i in 0..n {
            let on = selected.contains(&(i as i32));
            if model.get(i) != Some(&on) {
                let args = UserArgs {
                    id: crate::stdctrls::LB_NATIVE_SET_SELECTED,
                    wparam: i as i64,
                    lparam: on as i64,
                    result: 0,
                };
                push(InputEvent::Message(id, Message::User(args)));
            }
        }
        if let Some(last) = selected.last() {
            push(InputEvent::Message(
                id,
                Message::NativeSelectionChanged(*last),
            ));
        }
    })
}

unsafe extern "C" fn on_row_activated(list: P, _row: P, _: P) {
    crate::fault::callback(Default::default, || {
        if let Some(id) = id_of(list) {
            push(InputEvent::Message(id, Message::DblClick));
        }
    })
}

/// A combo box's list opened or closed: GTK handles the press inside the widget, so CCL never sees it; the hint
/// of the box is dismissed here.
unsafe extern "C" fn on_combo_popup(_w: P, _pspec: P, _: P) {
    crate::fault::callback(Default::default, || push(InputEvent::NativePress))
}

unsafe extern "C" fn on_combo_changed(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let Some(id) = id_of(w) else { return };
        let api = api();
        let active = unsafe { (api.gtk_combo_box_get_active)(w) };
        if active >= 0 {
            push(InputEvent::Message(
                id,
                Message::NativeSelectionChanged(active),
            ));
        } else if let Some(entry) = Some(combo_entry(w)).filter(|e| !e.is_null()) {
            let text = unsafe { from_c((api.gtk_entry_get_text)(entry)) };
            push(InputEvent::Message(id, Message::NativeTextChanged(text)));
        }
    })
}

unsafe extern "C" fn on_menu_activate(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        if syncing() {
            return;
        }
        let Some(item) = STATE.with(|s| s.borrow().menu_items.get(&(w as usize)).copied()) else {
            return;
        };
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            match &mut s.popup {
                Some((chosen, _)) => *chosen = Some(item),
                None => s.events.push(InputEvent::MenuClick(item)),
            }
        });
    })
}

unsafe extern "C" fn on_menu_item_destroy(w: P, _: P) {
    crate::fault::callback(Default::default, || {
        STATE.with(|s| s.borrow_mut().menu_items.remove(&(w as usize)));
    })
}

/// Wakes the popup's wait loop a few times a second (it blocks in GTK's
/// loop until some event arrives), and stops itself when the popup is over.
unsafe extern "C" fn on_popup_tick(_: P) -> gboolean {
    STATE.with(|s| s.borrow().popup.as_ref().is_some_and(|p| !p.1)) as gboolean
}

unsafe extern "C" fn on_popup_deactivate(_w: P, _: P) {
    crate::fault::callback(Default::default, || {
        STATE.with(|s| {
            if let Some((_, done)) = &mut s.borrow_mut().popup {
                *done = true;
            }
        });
    })
}

unsafe extern "C" fn on_timeout(_: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        STATE.with(|s| s.borrow_mut().timeout_fired = true);
        0
    })
}

unsafe extern "C" fn on_tray_activate(icon: P, _: P) {
    crate::fault::callback(Default::default, || {
        if let Some(id) = STATE.with(|s| s.borrow().trays.get(&(icon as usize)).copied()) {
            push(InputEvent::Tray(id, crate::trayicon::TrayEvent::Click));
        }
    })
}

unsafe extern "C" fn on_tray_press(icon: P, event: P, _: P) -> gboolean {
    crate::fault::callback(Default::default, || {
        let ty = unsafe { (api().gdk_event_get_event_type)(event) };
        if ty == GDK_2BUTTON_PRESS
            && let Some(id) = STATE.with(|s| s.borrow().trays.get(&(icon as usize)).copied())
        {
            push(InputEvent::Tray(id, crate::trayicon::TrayEvent::DblClick));
            return 1;
        }
        0
    })
}

unsafe extern "C" fn on_tray_menu(icon: P, _button: c_uint, _time: c_uint, _: P) {
    crate::fault::callback(Default::default, || {
        let Some(id) = STATE.with(|s| s.borrow().trays.get(&(icon as usize)).copied()) else {
            return;
        };
        let (x, y) = pointer_position();
        push(InputEvent::Tray(
            id,
            crate::trayicon::TrayEvent::Menu(Point::new(x, y)),
        ));
    })
}

/// A synthetic right-button press on the root window at (`x`, `y`): the event a popup menu opened
/// from the application's own event handling is shown for.  Free it with `gdk_event_free`.
fn trigger_event(root: P, x: i32, y: i32) -> P {
    let api = api();
    unsafe {
        let e = (api.gdk_event_new)(GDK_BUTTON_PRESS);
        if e.is_null() || root.is_null() {
            return e;
        }
        let raw = e as *mut GdkEventButtonRaw;
        (*raw).window = (api.g_object_ref)(root);
        (*raw).send_event = 1;
        (*raw).button = 3;
        (*raw).x = x as f64;
        (*raw).y = y as f64;
        (*raw).x_root = x as f64;
        (*raw).y_root = y as f64;
        let seat = (api.gdk_display_get_default_seat)((api.gdk_display_get_default)());
        if !seat.is_null() {
            (api.gdk_event_set_device)(e, (api.gdk_seat_get_pointer)(seat));
        }
        e
    }
}

fn pointer_position() -> (i32, i32) {
    let api = api();
    let (mut x, mut y) = (0, 0);
    unsafe {
        let seat = (api.gdk_display_get_default_seat)((api.gdk_display_get_default)());
        if !seat.is_null() {
            (api.gdk_device_get_position)(
                (api.gdk_seat_get_pointer)(seat),
                std::ptr::null_mut(),
                &mut x,
                &mut y,
            );
        }
    }
    (x, y)
}

fn set_cursor(window: P, c: Cursor) {
    if window.is_null() {
        return;
    }
    let name = match c {
        Cursor::Default => None,
        Cursor::Arrow => Some("default"),
        Cursor::Cross => Some("crosshair"),
        Cursor::IBeam => Some("text"),
        Cursor::HourGlass => Some("wait"),
        Cursor::HandPoint => Some("pointer"),
        Cursor::No => Some("not-allowed"),
        Cursor::SizeAll => Some("move"),
        Cursor::SizeNESW => Some("nesw-resize"),
        Cursor::SizeNS | Cursor::VSplit => Some("ns-resize"),
        Cursor::SizeNWSE => Some("nwse-resize"),
        Cursor::SizeWE | Cursor::HSplit => Some("ew-resize"),
        Cursor::Drag => Some("grabbing"),
        _ => shell::cursor_name(c),
    };
    thread_local! {
        /// The cursors made, by name (kept: `on_motion` sets one on every move).
        static CURSORS: RefCell<HashMap<&'static str, usize>> = RefCell::new(HashMap::new());
    }
    let api = api();
    unsafe {
        let cursor = match name {
            Some(n) => CURSORS.with(|c| {
                *c.borrow_mut().entry(n).or_insert_with(|| {
                    let s = cstr(n);
                    (api.gdk_cursor_new_from_name)((api.gdk_display_get_default)(), s.as_ptr())
                        as usize
                })
            }) as P,
            None => std::ptr::null_mut(),
        };
        (api.gdk_window_set_cursor)(window, cursor);
    }
}

/// A combo box's entry; null for a list-only one (its child is a cell
/// view, and GTK's entry functions refuse it).
pub(super) fn combo_entry(combo: P) -> P {
    let api = api();
    unsafe {
        if (api.gtk_combo_box_get_has_entry)(combo) != 0 {
            (api.gtk_bin_get_child)(combo)
        } else {
            std::ptr::null_mut()
        }
    }
}

/// `id`'s effective font on the GTK widget `w` (`gtk_widget_override_font`: the
/// children inherit it); a font without a size leaves the theme's.
fn native_font(app: &App, id: ComponentId, w: P) {
    let font = app.effective_font(id);
    let api = api();
    unsafe {
        if font.size <= 0 && font.name.is_empty() {
            (api.gtk_widget_override_font)(w, std::ptr::null_mut());
            return;
        }
        let d = (api.pango_font_description_new)();
        if !font.name.is_empty() && !font.name.eq_ignore_ascii_case("default") {
            let f = cstr(&font.name);
            (api.pango_font_description_set_family)(d, f.as_ptr());
        }
        if font.size > 0 {
            (api.pango_font_description_set_size)(d, font.size * PANGO_SCALE);
        }
        if font.style.contains(FontStyle::Bold) {
            (api.pango_font_description_set_weight)(d, PANGO_WEIGHT_BOLD);
        }
        if font.style.contains(FontStyle::Italic) {
            (api.pango_font_description_set_style)(d, PANGO_STYLE_ITALIC);
        }
        (api.gtk_widget_override_font)(w, d);
        (api.pango_font_description_free)(d);
    }
}

fn menubar_height(n: &Native) -> i32 {
    if n.menubar.is_null() {
        return 0;
    }
    let (mut min, mut nat) = (0, 0);
    unsafe {
        (api().gtk_widget_get_preferred_height)(n.menubar, &mut min, &mut nat);
    }
    min.max(nat)
}

/// Widgets are no smaller than their theme wants unless told: CCL's sizes
/// are the designer's, so the minimums go.
const CSS: &str = "
.ccl entry, .ccl button, .ccl combobox button, .ccl combobox entry, .ccl spinbutton {
  min-height: 0; min-width: 0; padding-top: 0; padding-bottom: 0;
}
.ccl button { padding-left: 4px; padding-right: 4px; }
.ccl entry { padding-left: 4px; padding-right: 4px; }
.ccl check, .ccl radio { margin: 0 4px 0 0; }
.ccl progressbar trough, .ccl progressbar progress { min-height: 0; min-width: 0; }
.ccl list row { padding: 0 2px; min-height: 0; }
";

// ---------------------------------------------------------------------------
// The widgetset
// ---------------------------------------------------------------------------

/// The GTK widgetset.
pub struct GtkWidgetset {
    metrics: Rc<PangoMetrics>,
    hint_window: P,
    drag_window: P,
    /// Each tray icon component's `GtkStatusIcon`.
    tray_icons: HashMap<ComponentId, P>,
    /// Modal forms and the forms they disabled.
    modal: Vec<ComponentId>,
    quit: bool,
}

impl GtkWidgetset {
    /// The GTK widgetset, or why GTK could not start (its libraries were
    /// not found, or there is no display).
    pub fn new() -> Result<GtkWidgetset, String> {
        let api = try_api().map_err(str::to_string)?;
        // On a Wayland session with XWayland, window positions only work through X11 (XPLAT-04).
        if runtime::default_backend().is_some() {
            let list = cstr("x11,*");
            unsafe { (api.gdk_set_allowed_backends)(list.as_ptr()) };
        }
        if unsafe { (api.gtk_init_check)(std::ptr::null_mut(), std::ptr::null_mut()) } == 0 {
            return Err("GTK could not open a display".into());
        }
        unsafe {
            let provider = (api.gtk_css_provider_new)();
            let css = cstr(CSS);
            (api.gtk_css_provider_load_from_data)(provider, css.as_ptr(), -1, std::ptr::null_mut());
            (api.gtk_style_context_add_provider_for_screen)(
                (api.gdk_screen_get_default)(),
                provider,
                GTK_STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Ok(GtkWidgetset {
            metrics: metrics(),
            hint_window: std::ptr::null_mut(),
            drag_window: std::ptr::null_mut(),
            tray_icons: HashMap::new(),
            modal: Vec::new(),
            quit: false,
        })
    }

    /// GTK's minor version (3.x).
    pub fn gtk_minor_version() -> Option<u32> {
        try_api()
            .ok()
            .map(|api| unsafe { (api.gtk_get_minor_version)() })
    }

    fn register(&self, w: P, id: ComponentId) {
        STATE.with(|s| s.borrow_mut().widget_ids.insert(w as usize, id));
    }

    /// A container CCL paints: a `GtkFixed` with a window of its own.
    fn new_fixed(&self, id: ComponentId) -> P {
        let api = api();
        unsafe {
            let f = match ccl_fixed_type() {
                0 => (api.gtk_fixed_new)(),
                t => (api.g_object_new_with_properties)(
                    t,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ),
            };
            (api.gtk_widget_set_has_window)(f, 1);
            (api.gtk_widget_add_events)(
                f,
                GDK_POINTER_MOTION_MASK
                    | GDK_BUTTON_PRESS_MASK
                    | GDK_BUTTON_RELEASE_MASK
                    | GDK_SCROLL_MASK
                    | GDK_SMOOTH_SCROLL_MASK
                    | GDK_LEAVE_NOTIFY_MASK
                    | GDK_FOCUS_CHANGE_MASK
                    | GDK_KEY_PRESS_MASK,
            );
            (api.gtk_widget_set_can_focus)(f, 1);
            connect(f, "draw", on_draw as GCallback);
            connect(f, "focus-in-event", on_focus_in as GCallback);
            self.register(f, id);
            f
        }
    }

    /// Mouse handlers of a form's client (where every unhandled press,
    /// move and release ends up).
    fn hook_mouse(w: P) {
        unsafe {
            connect(w, "button-press-event", on_button_press as GCallback);
            connect(w, "button-release-event", on_button_release as GCallback);
            connect(w, "motion-notify-event", on_motion as GCallback);
            connect(w, "scroll-event", on_scroll as GCallback);
            connect(w, "leave-notify-event", on_leave as GCallback);
        }
    }

    /// A native widget's handlers: the designer's mouse, and focus.
    fn hook_native(&self, w: P, id: ComponentId) {
        self.register(w, id);
        unsafe {
            (api().gtk_widget_add_events)(
                w,
                GDK_POINTER_MOTION_MASK | GDK_BUTTON_PRESS_MASK | GDK_BUTTON_RELEASE_MASK,
            );
            connect(w, "button-press-event", on_native_press as GCallback);
            connect(w, "button-release-event", on_native_release as GCallback);
            connect(w, "motion-notify-event", on_native_motion as GCallback);
            connect(w, "focus-in-event", on_focus_in as GCallback);
        }
    }

    /// Where a child control sits in its parent: its bounds from the
    /// parent's client origin.
    fn child_rect(app: &App, id: ComponentId) -> Rect {
        let Some(c) = app.control(id) else {
            return Rect::default();
        };
        let b = c.ctl().bounds();
        let o = c
            .ctl()
            .parent()
            .and_then(|p| app.control(p))
            .map(|p| p.client_origin())
            .unwrap_or_default();
        b.offset(o.x, o.y)
    }

    /// Runs popup `menu` next to `at` (root coordinates) until it closes: at its top-left
    /// corner, or as a drop-down that opens below it, never over it, and gets the height
    /// there is (GTK then scrolls it) instead of being moved up.
    fn run_menu(
        app: &App,
        menu: ComponentId,
        at: GdkRectangle,
        drop_down: bool,
    ) -> Option<ComponentId> {
        let _g = AppGuard::set(app);
        let api = api();
        unsafe {
            let m = (api.gtk_menu_new)();
            Self::build_menu(app, menu, m);
            (api.gtk_widget_show_all)(m);
            connect(m, "deactivate", on_popup_deactivate as GCallback);
            STATE.with(|s| s.borrow_mut().popup = Some((None, false)));
            // A rectangle on the root window, without a trigger event: the application asks for
            // a menu from its own event handling, not from inside a GTK event
            // (`gtk_menu_popup_at_pointer` then shows nothing, and the loop below never ended).
            let root = (api.gdk_screen_get_root_window)((api.gdk_screen_get_default)());
            // GTK wants a trigger event (without one it warns "no trigger event for menu popup" and
            // has no device to grab): a button press made here stands for it.
            let trigger = trigger_event(root, at.x, at.y);
            let rect_anchor = if drop_down {
                // GTK's default hints flip a menu too tall for the room below, or slide it up.
                theme::set_int_property(m, "anchor-hints", GDK_ANCHOR_DROP_DOWN);
                GDK_GRAVITY_SOUTH_WEST
            } else {
                GDK_GRAVITY_NORTH_WEST
            };
            (api.gtk_menu_popup_at_rect)(
                m,
                root,
                &at,
                rect_anchor,
                GDK_GRAVITY_NORTH_WEST,
                trigger,
            );
            // The menu runs in GTK's loop until it closes.  It can never hang
            // the application: a menu that did not show within a second, or
            // that was closed without GTK saying so, ends the wait.
            let started = std::time::Instant::now();
            let mut was_mapped = false;
            (api.g_timeout_add)(100, on_popup_tick as GCallback, std::ptr::null_mut());
            while !STATE.with(|s| s.borrow().popup.as_ref().is_none_or(|p| p.1)) {
                (api.gtk_main_iteration_do)(1);
                let mapped = (api.gtk_widget_get_mapped)(m) != 0;
                was_mapped |= mapped;
                if (was_mapped && !mapped)
                    || (!was_mapped && started.elapsed() > std::time::Duration::from_secs(1))
                {
                    break;
                }
            }
            if (api.gtk_widget_get_mapped)(m) != 0 {
                (api.gtk_menu_popdown)(m);
            }
            while (api.gtk_events_pending)() != 0 {
                (api.gtk_main_iteration_do)(0);
            }
            let chosen = STATE
                .with(|s| s.borrow_mut().popup.take())
                .and_then(|p| p.0);
            (api.gtk_widget_destroy)(m);
            if !trigger.is_null() {
                (api.gdk_event_free)(trigger);
            }
            chosen
        }
    }

    fn build_menu(app: &App, container: ComponentId, shell: P) {
        let api = api();
        for item in app.menu_items(container) {
            let Some(m) = app.get::<crate::menus::MenuItem>(item) else {
                continue;
            };
            if !m.visible() {
                continue;
            }
            unsafe {
                let w = if m.is_separator() {
                    (api.gtk_separator_menu_item_new)()
                } else {
                    // A key shown but not bound (an editor's key, on a menu of the IDE) comes
                    // after a tab in the caption: shown in the accelerator column like a bound one.
                    let (text, shown_key) = match m.caption().split_once('\t') {
                        Some((text, key)) => (
                            text,
                            crate::types::ShortCut::parse(key.trim()).filter(|k| k.key.is_some()),
                        ),
                        None => (m.caption(), None),
                    };
                    let label = cstr(&mnemonic(text));
                    let picture = app.menu_item_image(item);
                    let w = if m.checked() || m.radio_item() {
                        (api.gtk_check_menu_item_new_with_mnemonic)(label.as_ptr())
                    } else if let Some(img) = picture {
                        let w = (api.gtk_image_menu_item_new_with_mnemonic)(label.as_ptr());
                        let pb = canvas::pixbuf(img);
                        (api.gtk_image_menu_item_set_image)(w, (api.gtk_image_new_from_pixbuf)(pb));
                        if !pb.is_null() {
                            (api.g_object_unref)(pb);
                        }
                        (api.gtk_image_menu_item_set_always_show_image)(w, 1);
                        w
                    } else {
                        (api.gtk_menu_item_new_with_mnemonic)(label.as_ptr())
                    };
                    if m.checked() || m.radio_item() {
                        quietly(|| {
                            (api.gtk_check_menu_item_set_draw_as_radio)(
                                w,
                                i32::from(m.radio_item()),
                            );
                            (api.gtk_check_menu_item_set_active)(w, i32::from(m.checked()));
                        });
                    }
                    (api.gtk_widget_set_sensitive)(w, i32::from(m.enabled()));
                    if m.count() > 0 {
                        let sub = (api.gtk_menu_new)();
                        Self::build_menu(app, item, sub);
                        (api.gtk_menu_item_set_submenu)(w, sub);
                    } else {
                        let sc = if m.shortcut().key.is_none() {
                            shown_key.unwrap_or_default()
                        } else {
                            m.shortcut()
                        };
                        if let Some(key) = sc.key {
                            let label = (api.gtk_bin_get_child)(w);
                            let mut mods = 0;
                            if sc.shift.contains(ShiftKey::Shift) {
                                mods |= GDK_SHIFT_MASK;
                            }
                            if sc.shift.contains(ShiftKey::Ctrl) {
                                mods |= GDK_CONTROL_MASK;
                            }
                            if sc.shift.contains(ShiftKey::Alt) {
                                mods |= GDK_MOD1_MASK;
                            }
                            if !label.is_null() {
                                (api.gtk_accel_label_set_accel)(label, keyval_of(key), mods);
                            }
                        }
                        STATE.with(|s| s.borrow_mut().menu_items.insert(w as usize, item));
                        connect(w, "activate", on_menu_activate as GCallback);
                        connect(w, "destroy", on_menu_item_destroy as GCallback);
                    }
                    w
                };
                (api.gtk_menu_shell_append)(shell, w);
            }
        }
    }

    fn rebuild_form_menu(&mut self, app: &App, form: ComponentId) {
        let Some(mut n) = native(form) else { return };
        let api = api();
        let menu = app.form(form).and_then(|f| f.form().shown_menu());
        // Nothing the menu bar shows changed: leave it (a rebuild closes an open menu) (XPLAT-09).
        let sig = menu.map(|m| menu_signature(app, m, form));
        if let Some(sig) = sig
            && !n.menubar.is_null()
            && STATE.with(|s| s.borrow().menu_sig.get(&form) == Some(&sig))
        {
            return;
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            match sig {
                Some(sig) => s.menu_sig.insert(form, sig),
                None => s.menu_sig.remove(&form),
            };
        });
        unsafe {
            if !n.menubar.is_null() {
                (api.gtk_widget_destroy)(n.menubar);
                n.menubar = std::ptr::null_mut();
            }
            if let Some(menu) = menu {
                let bar = (api.gtk_menu_bar_new)();
                Self::build_menu(app, menu, bar);
                (api.gtk_box_pack_start)(n.vbox, bar, 0, 0, 0);
                (api.gtk_box_reorder_child)(n.vbox, bar, 0);
                native_font(app, form, bar);
                (api.gtk_widget_show_all)(bar);
                n.menubar = bar;
            }
        }
        STATE.with(|s| s.borrow_mut().natives.insert(form, n));
    }

    /// The `GtkWindow` of the form `id` (or of the form a control is on).
    fn window_of(app: &App, id: ComponentId) -> P {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if let Some(n) = native(c).filter(|n| n.top) {
                return n.outer;
            }
            cur = app.control(c).and_then(|x| x.ctl().parent());
        }
        std::ptr::null_mut()
    }

    fn active_window(app: &App) -> P {
        app.screen
            .active_form()
            .map_or(std::ptr::null_mut(), |f| Self::window_of(app, f))
    }

    /// Puts the children of `parent` in CCL's z-order (the last on top),
    /// the overlay marks above all.
    fn restack(&self, app: &App, parent: ComponentId) {
        let (Some(p), Some(pc)) = (native(parent), app.control(parent)) else {
            return;
        };
        if p.fixed.is_null() {
            return;
        }
        let api = api();
        let wanted: Vec<P> = pc
            .ctl()
            .children()
            .iter()
            .filter_map(|ch| native(*ch).map(|n| n.outer))
            .collect();
        let current: Vec<P> = unsafe {
            let list = (api.gtk_container_get_children)(p.fixed);
            let items = list_items(list);
            (api.g_list_free)(list);
            items
        };
        let in_order: Vec<P> = current.into_iter().filter(|w| wanted.contains(w)).collect();
        if in_order == wanted {
            // Already stacked correctly: re-parenting would drop the GTK focus.
            self.raise_marks(parent);
            return;
        }
        for ch in pc.ctl().children() {
            let Some(n) = native(*ch) else { continue };
            let r = Self::child_rect(app, *ch);
            unsafe {
                (api.g_object_ref)(n.outer);
                (api.gtk_container_remove)(p.fixed, n.outer);
                (api.gtk_fixed_put)(p.fixed, n.outer, r.left, r.top);
                (api.g_object_unref)(n.outer);
            }
        }
        self.raise_marks(parent);
        // Re-parenting clears the GTK focus without telling CCL; restore it.
        if let Some(f) = app.focused()
            && let Some(n) = native(f)
        {
            let w = if n.top { n.fixed } else { n.inner };
            unsafe { (api.gtk_widget_grab_focus)(w) };
        }
    }

    fn raise_marks(&self, parent: ComponentId) {
        let Some(p) = native(parent) else { return };
        let api = api();
        let marks: Vec<usize> = STATE.with(|s| {
            s.borrow()
                .marks
                .values()
                .flatten()
                .map(|(w, _)| *w)
                .collect()
        });
        unsafe {
            let list = (api.gtk_container_get_children)(p.fixed);
            let children = list_items(list);
            (api.g_list_free)(list);
            let is_mark = |w: &P| marks.contains(&(*w as usize));
            if let Some(first) = children.iter().position(is_mark)
                && children[first..].iter().any(|w| !is_mark(w))
            {
                // GTK paints in child-list order, independently of GDK window stacking.
                for w in children.into_iter().filter(is_mark) {
                    let placed = STATE.with(|s| s.borrow().mark_placed.get(&(w as usize)).copied());
                    if let Some((x, y, _, _)) = placed {
                        // Keep the widget alive while transferring its parent reference.
                        (api.g_object_ref)(w);
                        (api.gtk_container_remove)(p.fixed, w);
                        (api.gtk_fixed_put)(p.fixed, w, x, y);
                        (api.g_object_unref)(w);
                    }
                }
            }
        }
        for m in marks {
            unsafe {
                let w = m as P;
                if (api.gtk_widget_get_parent)(w) == p.fixed {
                    let win = (api.gtk_widget_get_window)(w);
                    if !win.is_null() {
                        (api.gdk_window_raise)(win);
                    }
                }
            }
        }
    }

    fn popup_window(&self, draw: GCallback) -> P {
        let api = api();
        unsafe {
            let w = (api.gtk_window_new)(GTK_WINDOW_POPUP);
            (api.gtk_window_set_type_hint)(w, GDK_WINDOW_TYPE_HINT_TOOLTIP);
            (api.gtk_window_set_accept_focus)(w, 0);
            (api.gtk_widget_set_app_paintable)(w, 1);
            let visual = (api.gdk_screen_get_rgba_visual)((api.gdk_screen_get_default)());
            if !visual.is_null() {
                (api.gtk_widget_set_visual)(w, visual);
            }
            connect(w, "draw", draw);
            // Hints and drag images never take the mouse: it goes to what is below.
            connect(w, "realize", on_mark_realize as GCallback);
            w
        }
    }

    fn sync_list(&self, app: &App, id: ComponentId, mut n: Native) -> Native {
        let api = api();
        let Some(l) = app.get::<ListBox>(id) else {
            return n;
        };
        let items = l.items().as_slice();
        unsafe {
            quietly(|| {
                (api.gtk_list_box_set_selection_mode)(
                    n.inner,
                    if l.multi_select {
                        GTK_SELECTION_MULTIPLE
                    } else {
                        GTK_SELECTION_SINGLE
                    },
                );
                if n.list_items.as_slice() != items {
                    let keep = if n.list_items.len() <= items.len()
                        && items.starts_with(n.list_items.as_slice())
                    {
                        n.list_items.len()
                    } else {
                        let children = (api.gtk_container_get_children)(n.inner);
                        for row in list_items(children) {
                            (api.gtk_widget_destroy)(row);
                        }
                        (api.g_list_free)(children);
                        0
                    };
                    for item in &items[keep..] {
                        let t = cstr(item);
                        let label = (api.gtk_label_new)(t.as_ptr());
                        (api.gtk_label_set_xalign)(label, 0.0);
                        (api.gtk_widget_show)(label);
                        (api.gtk_list_box_insert)(n.inner, label, -1);
                    }
                    n.list_items = Rc::new(items.to_vec());
                }
                if l.multi_select {
                    for i in 0..items.len() {
                        let row = (api.gtk_list_box_get_row_at_index)(n.inner, i as c_int);
                        if row.is_null() {
                            continue;
                        }
                        let on = (api.gtk_list_box_row_is_selected)(row) != 0;
                        if on != l.selected(i) {
                            if l.selected(i) {
                                (api.gtk_list_box_select_row)(n.inner, row);
                            } else {
                                (api.gtk_list_box_unselect_row)(n.inner, row);
                            }
                        }
                    }
                } else {
                    let i = l.item_index();
                    let row = if i >= 0 {
                        (api.gtk_list_box_get_row_at_index)(n.inner, i)
                    } else {
                        std::ptr::null_mut()
                    };
                    if row.is_null() {
                        (api.gtk_list_box_unselect_all)(n.inner);
                    } else if (api.gtk_list_box_row_is_selected)(row) == 0 {
                        (api.gtk_list_box_select_row)(n.inner, row);
                    }
                }
            });
        }
        n
    }
}

impl Widgetset for GtkWidgetset {
    fn name(&self) -> &'static str {
        "gtk"
    }

    fn init(&mut self) -> ScreenInfo {
        let api = api();
        let mut r = GdkRectangle::default();
        unsafe {
            let d = (api.gdk_display_get_default)();
            let m = (api.gdk_display_get_monitor)(d, 0);
            if !m.is_null() {
                (api.gdk_monitor_get_geometry)(m, &mut r);
            }
        }
        // `clAccent`: the theme's selection color.
        if let Some(c) = theme::accent_color() {
            let (r, g, b) = c.to_rgb_default();
            crate::types::set_accent_rgb(Some(
                u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
            ));
        }
        ScreenInfo {
            width: r.width.max(640),
            height: r.height.max(480),
            pixels_per_inch: 96,
        }
    }

    fn work_areas(&self) -> Vec<Rect> {
        let api = api();
        let mut out = Vec::new();
        unsafe {
            let d = (api.gdk_display_get_default)();
            for i in 0..(api.gdk_display_get_n_monitors)(d) {
                let m = (api.gdk_display_get_monitor)(d, i);
                let mut r = GdkRectangle::default();
                (api.gdk_monitor_get_workarea)(m, &mut r);
                let rect = Rect::bounds(r.x, r.y, r.width, r.height);
                if (api.gdk_monitor_is_primary)(m) != 0 {
                    out.insert(0, rect);
                } else {
                    out.push(rect);
                }
            }
        }
        out
    }

    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>) {
        let _g = AppGuard::set(app);
        let api = api();
        unsafe {
            while (api.gtk_events_pending)() != 0 {
                (api.gtk_main_iteration_do)(0);
            }
        }
        #[cfg(feature = "accessibility")]
        access::flush(app);
        follow_im_caret(app);
        STATE.with(|s| out.append(&mut s.borrow_mut().events));
    }

    fn wait_event(&mut self, app: &App, timeout: Option<Duration>) {
        let _g = AppGuard::set(app);
        let api = api();
        unsafe {
            if (api.gtk_events_pending)() != 0 {
                return;
            }
            let source = timeout.map(|t| {
                STATE.with(|s| s.borrow_mut().timeout_fired = false);
                (api.g_timeout_add)(
                    t.as_millis().clamp(1, u32::MAX as u128) as c_uint,
                    on_timeout as GCallback,
                    std::ptr::null_mut(),
                )
            });
            (api.gtk_main_iteration_do)(1);
            if let Some(id) = source
                && !STATE.with(|s| s.borrow().timeout_fired)
            {
                (api.g_source_remove)(id);
            }
        }
    }

    fn terminate(&mut self) {
        self.quit = true;
        // What was copied stays on the clipboard after the program ends.
        let api = api();
        unsafe {
            let atom = cstr("CLIPBOARD");
            (api.gtk_clipboard_store)((api.gtk_clipboard_get)((api.gdk_atom_intern)(
                atom.as_ptr(),
                0,
            )));
        }
    }

    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let wake = api().g_main_context_wakeup;
        // SAFETY: g_main_context_wakeup is thread safe.
        Some(std::sync::Arc::new(move || unsafe {
            wake(std::ptr::null_mut())
        }))
    }

    fn set_app_title(&mut self, title: &str) {
        let t = cstr(title);
        unsafe { (api().g_set_application_name)(t.as_ptr()) };
    }

    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let api = api();
        let c = app.control(id).unwrap();
        let parent = c.ctl().parent();
        let is_top_form = c.as_form().is_some() && parent.is_none();
        let kind = c.native_kind();
        let null = std::ptr::null_mut();
        let mut n = Native {
            outer: null,
            inner: null,
            fixed: null,
            kind,
            top: is_top_form,
            vbox: null,
            menubar: null,
            radio_partner: null,
            #[cfg(feature = "accessibility")]
            accessible_list: null,
            list_items: Rc::default(),
        };
        unsafe {
            if is_top_form {
                let w = (api.gtk_window_new)(GTK_WINDOW_TOPLEVEL);
                (api.gtk_style_context_add_class)(
                    (api.gtk_widget_get_style_context)(w),
                    cstr("ccl").as_ptr(),
                );
                let vbox = (api.gtk_box_new)(GTK_ORIENTATION_VERTICAL, 0);
                let fixed = self.new_fixed(id);
                Self::hook_mouse(fixed);
                // The client in a scrolled window that never scrolls: a
                // GtkFixed asks for its children's extent, and a child GTK
                // will not make as small as CCL says (a button's label, an
                // entry's frame) would make the window that much larger;
                // CCL lays the larger client out again, anchored children
                // move out, and the window grew without end.  The scrolled
                // window's size does not follow its child (an overflowing
                // child is clipped instead).
                let client =
                    (api.gtk_scrolled_window_new)(std::ptr::null_mut(), std::ptr::null_mut());
                (api.gtk_scrolled_window_set_policy)(
                    client,
                    GTK_POLICY_EXTERNAL,
                    GTK_POLICY_EXTERNAL,
                );
                (api.gtk_scrolled_window_set_shadow_type)(client, GTK_SHADOW_NONE);
                connect(client, "scroll-event", on_scroll_swallow as GCallback);
                (api.gtk_container_add)(client, fixed);
                let viewport = (api.gtk_bin_get_child)(client);
                if !viewport.is_null() && viewport != fixed {
                    (api.gtk_viewport_set_shadow_type)(viewport, GTK_SHADOW_NONE);
                    (api.gtk_widget_show)(viewport);
                }
                (api.gtk_box_pack_start)(vbox, client, 1, 1, 0);
                (api.gtk_container_add)(w, vbox);
                (api.gtk_widget_show)(vbox);
                (api.gtk_widget_show)(client);
                (api.gtk_widget_show)(fixed);
                (api.gtk_widget_add_events)(
                    w,
                    GDK_KEY_PRESS_MASK
                        | GDK_KEY_RELEASE_MASK
                        | GDK_STRUCTURE_MASK
                        | GDK_FOCUS_CHANGE_MASK,
                );
                connect(w, "delete-event", on_delete as GCallback);
                connect(w, "configure-event", on_configure as GCallback);
                connect(w, "window-state-event", on_window_state as GCallback);
                connect(w, "key-press-event", on_key_press as GCallback);
                connect(w, "key-release-event", on_key_release as GCallback);
                connect(w, "focus-in-event", on_focus_in as GCallback);
                connect(w, "destroy", on_destroy as GCallback);
                connect(w, "drag-data-received", on_drag_data as GCallback);
                if c.as_form().is_some_and(|f| f.form().allow_drop_files()) {
                    set_file_drop(w, true);
                }
                self.register(w, id);
                let t = cstr(c.ctl().text());
                (api.gtk_window_set_title)(w, t.as_ptr());
                let b = c.ctl().bounds();
                (api.gtk_window_set_default_size)(w, b.width().max(1), b.height().max(1));
                let default_pos = c.as_form().is_some_and(|f| {
                    matches!(
                        f.form().position(),
                        Position::Default | Position::DefaultPosOnly
                    )
                });
                if !default_pos {
                    (api.gtk_window_move)(w, b.left, b.top);
                }
                let resizable = c.as_form().is_none_or(|f| {
                    matches!(
                        f.form().border_style(),
                        FormBorderStyle::Sizeable | FormBorderStyle::SizeToolWin
                    )
                });
                (api.gtk_window_set_resizable)(w, i32::from(resizable));
                (api.gtk_window_set_decorated)(
                    w,
                    i32::from(
                        c.as_form()
                            .is_none_or(|f| f.form().border_style() != FormBorderStyle::None),
                    ),
                );
                if c.as_form()
                    .is_some_and(|f| f.form().form_style() == FormStyle::StayOnTop)
                {
                    (api.gtk_window_set_keep_above)(w, 1);
                }
                n.outer = w;
                n.inner = w;
                n.fixed = fixed;
                n.vbox = vbox;
            } else {
                let r = Self::child_rect(app, id);
                match kind {
                    NativeKind::Button => {
                        let b = (api.gtk_button_new)();
                        (api.gtk_button_set_use_underline)(b, 1);
                        connect(b, "clicked", on_clicked as GCallback);
                        self.hook_native(b, id);
                        n.outer = b;
                        n.inner = b;
                    }
                    NativeKind::CheckBox => {
                        let b = (api.gtk_check_button_new)();
                        (api.gtk_button_set_use_underline)(b, 1);
                        connect(b, "toggled", on_toggled as GCallback);
                        self.hook_native(b, id);
                        n.outer = b;
                        n.inner = b;
                    }
                    NativeKind::RadioButton => {
                        let b = (api.gtk_radio_button_new)(std::ptr::null_mut());
                        (api.gtk_button_set_use_underline)(b, 1);
                        let partner = (api.gtk_radio_button_new_from_widget)(b);
                        (api.g_object_ref_sink)(partner);
                        quietly(|| (api.gtk_toggle_button_set_active)(partner, 1));
                        connect(b, "toggled", on_toggled as GCallback);
                        self.hook_native(b, id);
                        n.outer = b;
                        n.inner = b;
                        n.radio_partner = partner;
                    }
                    NativeKind::Edit => {
                        let e = (api.gtk_entry_new)();
                        (api.gtk_entry_set_width_chars)(e, 1);
                        connect(e, "changed", on_entry_changed as GCallback);
                        self.hook_native(e, id);
                        n.outer = e;
                        n.inner = e;
                    }
                    NativeKind::Memo => {
                        let s = (api.gtk_scrolled_window_new)(
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                        );
                        (api.gtk_scrolled_window_set_shadow_type)(s, GTK_SHADOW_IN);
                        let v = (api.gtk_text_view_new)();
                        (api.gtk_container_add)(s, v);
                        (api.gtk_widget_show)(v);
                        connect_data(
                            (api.gtk_text_view_get_buffer)(v),
                            "changed",
                            on_buffer_changed as GCallback,
                            id,
                        );
                        self.hook_native(v, id);
                        self.register(s, id);
                        n.outer = s;
                        n.inner = v;
                    }
                    NativeKind::ListBox => {
                        let s = (api.gtk_scrolled_window_new)(
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                        );
                        // The viewport round the rows (and the room below them) takes the palette's window color (theme.rs).
                        (api.gtk_style_context_add_class)(
                            (api.gtk_widget_get_style_context)(s),
                            cstr("ccl-list").as_ptr(),
                        );
                        (api.gtk_scrolled_window_set_shadow_type)(s, GTK_SHADOW_IN);
                        (api.gtk_scrolled_window_set_policy)(
                            s,
                            GTK_POLICY_AUTOMATIC,
                            GTK_POLICY_AUTOMATIC,
                        );
                        let l = (api.gtk_list_box_new)();
                        (api.gtk_list_box_set_activate_on_single_click)(l, 0);
                        (api.gtk_container_add)(s, l);
                        (api.gtk_widget_show)(l);
                        connect(l, "row-selected", on_row_selected as GCallback);
                        connect(l, "selected-rows-changed", on_rows_changed as GCallback);
                        connect(l, "row-activated", on_row_activated as GCallback);
                        self.hook_native(l, id);
                        self.register(s, id);
                        n.outer = s;
                        n.inner = l;
                    }
                    NativeKind::ComboBox => {
                        let list_only = app
                            .get::<ComboBox>(id)
                            .is_some_and(|cb| cb.style == ComboBoxStyle::DropDownList);
                        let cb = if list_only {
                            (api.gtk_combo_box_text_new)()
                        } else {
                            (api.gtk_combo_box_text_new_with_entry)()
                        };
                        connect(cb, "changed", on_combo_changed as GCallback);
                        connect(cb, "notify::popup-shown", on_combo_popup as GCallback);
                        self.hook_native(cb, id);
                        // A list-only combo's child is a cell view, not an entry.
                        let entry = if list_only {
                            std::ptr::null_mut()
                        } else {
                            (api.gtk_bin_get_child)(cb)
                        };
                        if !entry.is_null() {
                            (api.gtk_entry_set_width_chars)(entry, 1);
                            self.register(entry, id);
                        }
                        n.outer = cb;
                        n.inner = cb;
                    }
                    NativeKind::ProgressBar => {
                        let p = (api.gtk_progress_bar_new)();
                        let vertical = app.get::<ProgressBar>(id).is_some_and(|p| {
                            p.orientation == crate::extctrls::ProgressBarOrientation::Vertical
                        });
                        if vertical {
                            (api.gtk_orientable_set_orientation)(p, GTK_ORIENTATION_VERTICAL);
                            (api.gtk_progress_bar_set_inverted)(p, 1);
                        }
                        self.hook_native(p, id);
                        n.outer = p;
                        n.inner = p;
                    }
                    NativeKind::Overlay => {
                        // Only the keyboard: a zero-sized fixed.
                        let f = self.new_fixed(id);
                        n.outer = f;
                        n.inner = f;
                    }
                    NativeKind::ScrollBox => {
                        // Its children are meant to reach past it: a GtkFixed asks for its
                        // children's extent, and as a plain fixed it grew to the size of
                        // them over its neighbors (the Start page as tall as its text,
                        // over the status bar).  In a scrolled window that never scrolls
                        // an overflowing child is clipped instead (as the form's client).
                        let f = self.new_fixed(id);
                        Self::hook_mouse(f);
                        let sw = (api.gtk_scrolled_window_new)(
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                        );
                        (api.gtk_scrolled_window_set_policy)(
                            sw,
                            GTK_POLICY_EXTERNAL,
                            GTK_POLICY_EXTERNAL,
                        );
                        (api.gtk_scrolled_window_set_shadow_type)(sw, GTK_SHADOW_NONE);
                        connect(sw, "scroll-event", on_scroll_swallow as GCallback);
                        (api.gtk_container_add)(sw, f);
                        let viewport = (api.gtk_bin_get_child)(sw);
                        if !viewport.is_null() && viewport != f {
                            (api.gtk_viewport_set_shadow_type)(viewport, GTK_SHADOW_NONE);
                            (api.gtk_widget_show)(viewport);
                        }
                        (api.gtk_widget_show)(f);
                        n.outer = sw;
                        n.inner = f;
                        n.fixed = f;
                    }
                    #[cfg(feature = "accessibility")]
                    _ if app.get::<crate::comctrls::ListView>(id).is_some() => {
                        let surface = self.new_fixed(id);
                        let (overlay, list) = access::list_overlay(surface);
                        self.register(list, id);
                        self.register(overlay, id);
                        n.outer = overlay;
                        n.inner = surface;
                        n.fixed = surface;
                        n.accessible_list = list;
                    }
                    _ => {
                        let f = self.new_fixed(id);
                        n.outer = f;
                        n.inner = f;
                        n.fixed = f;
                        // An embedded form takes the mouse like a top one when
                        // it is shown on its own (the designer's form is in
                        // the IDE's window, whose client hears it).
                    }
                }
                if !n.inner.is_null() && n.inner != n.outer {
                    self.register(n.inner, id);
                }
                connect(n.outer, "destroy", on_destroy as GCallback);
                let (w, h) = if kind == NativeKind::Overlay {
                    (1, 1)
                } else {
                    (r.width().max(1), r.height().max(1))
                };
                (api.gtk_widget_set_size_request)(n.outer, w, h);
                if let Some(p) = parent.and_then(native).filter(|p| !p.fixed.is_null()) {
                    (api.gtk_fixed_put)(p.fixed, n.outer, r.left, r.top);
                }
            }
        }
        let handle = NativeHandle(n.outer as u64);
        STATE.with(|s| s.borrow_mut().natives.insert(id, n));
        #[cfg(feature = "accessibility")]
        access::mark(id);
        #[cfg(feature = "i18n")]
        if crate::i18n::is_right_to_left(app, id) {
            self.set_bidi_mode(app, id, crate::i18n::bidi_mode_of(app, id));
        }
        if !is_top_form && let Some(p) = parent {
            self.raise_marks(p);
        }
        handle
    }

    fn destroy_handle(&mut self, _app: &App, id: ComponentId, _handle: NativeHandle) {
        edits::forget(id);
        let api = api();
        if let Some(marks) = STATE.with(|s| s.borrow_mut().marks.remove(&id)) {
            for (m, _) in marks {
                unsafe { (api.gtk_widget_destroy)(m as P) };
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.mark_colors.remove(&m);
                    s.mark_placed.remove(&m);
                });
            }
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.widget_ids.retain(|_, v| *v != id);
            s.menu_items.retain(|_, v| *v != id);
            s.menu_sig.remove(&id);
        });
        // A widget that died with its parent is gone from the table already.
        let Some(n) = STATE.with(|s| s.borrow_mut().natives.remove(&id)) else {
            return;
        };
        unsafe {
            if !n.radio_partner.is_null() {
                (api.g_object_unref)(n.radio_partner);
            }
            (api.gtk_widget_destroy)(n.outer);
        }
    }

    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        let Some(c) = app.control(id) else { return };
        let Some(mut n) = native(id) else { return };
        let api = api();
        #[cfg(feature = "accessibility")]
        if !n.accessible_list.is_null() {
            access::mark(id);
        }
        let kind = n.kind;
        quietly(|| unsafe {
            if dirty.contains(Dirty::CONTENT) && n.top {
                self.rebuild_form_menu(app, id);
                n = native(id).unwrap_or(n.clone());
                if let Some(f) = app.form(id) {
                    (api.gtk_window_set_keep_above)(
                        n.outer,
                        i32::from(f.form().form_style() == FormStyle::StayOnTop),
                    );
                    set_file_drop(n.outer, f.form().allow_drop_files());
                    // `TitleBarTheme`: the theme's dark or light variant
                    // (application-wide in GTK; a style, when set, decides).
                    let tb = f.form().title_bar_theme();
                    if tb != crate::forms::TitleBarTheme::Default
                        && crate::styles::StyleManager::active_style().is_none()
                    {
                        theme::prefer_dark(match tb {
                            crate::forms::TitleBarTheme::Dark => true,
                            crate::forms::TitleBarTheme::System => {
                                theme::dark_mode().unwrap_or(false)
                            }
                            _ => false,
                        });
                    }
                    if let Some(img) = f.form().icon() {
                        let pb = canvas::pixbuf(img);
                        (api.gtk_window_set_icon)(n.outer, pb);
                        if !pb.is_null() {
                            (api.g_object_unref)(pb);
                        }
                    }
                }
            }
            if dirty.contains(Dirty::BOUNDS) {
                if n.top {
                    let b = c.ctl().bounds();
                    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                    (api.gtk_window_get_position)(n.outer, &mut x, &mut y);
                    (api.gtk_window_get_size)(n.outer, &mut w, &mut h);
                    let menu_h = menubar_height(&n);
                    if (x, y) != (b.left, b.top) {
                        (api.gtk_window_move)(n.outer, b.left, b.top);
                    }
                    if (w, h) != (b.width(), b.height() + menu_h) {
                        (api.gtk_window_resize)(
                            n.outer,
                            b.width().max(1),
                            (b.height() + menu_h).max(1),
                        );
                    }
                } else if kind != NativeKind::Overlay {
                    let r = Self::child_rect(app, id);
                    (api.gtk_widget_set_size_request)(n.outer, r.width().max(1), r.height().max(1));
                    if let Some(p) = c
                        .ctl()
                        .parent()
                        .and_then(native)
                        .filter(|p| !p.fixed.is_null())
                    {
                        (api.gtk_fixed_move)(p.fixed, n.outer, r.left, r.top);
                    }
                }
            }
            if dirty.contains(Dirty::TEXT) {
                let text = c.ctl().text().to_string();
                match kind {
                    _ if n.top => {
                        let t = cstr(&text);
                        (api.gtk_window_set_title)(n.outer, t.as_ptr());
                    }
                    NativeKind::Button | NativeKind::CheckBox | NativeKind::RadioButton => {
                        let t = cstr(&mnemonic(&text));
                        (api.gtk_button_set_label)(n.inner, t.as_ptr());
                    }
                    NativeKind::Edit if from_c((api.gtk_entry_get_text)(n.inner)) != text => {
                        let t = cstr(&text);
                        (api.gtk_entry_set_text)(n.inner, t.as_ptr());
                    }
                    _ => {}
                }
            }
            if dirty.contains(Dirty::ENABLED) {
                (api.gtk_widget_set_sensitive)(n.outer, i32::from(app.is_enabled(id)));
            }
            if dirty.contains(Dirty::CONTENT) {
                match kind {
                    NativeKind::CheckBox => {
                        let st = app
                            .get::<CheckBox>(id)
                            .map_or(CheckBoxState::Unchecked, |b| b.state());
                        (api.gtk_toggle_button_set_inconsistent)(
                            n.inner,
                            i32::from(st == CheckBoxState::Grayed),
                        );
                        if ((api.gtk_toggle_button_get_active)(n.inner) != 0)
                            != (st == CheckBoxState::Checked)
                        {
                            (api.gtk_toggle_button_set_active)(
                                n.inner,
                                i32::from(st == CheckBoxState::Checked),
                            );
                        }
                    }
                    NativeKind::RadioButton => {
                        let on = app.get::<RadioButton>(id).is_some_and(|r| r.checked());
                        if ((api.gtk_toggle_button_get_active)(n.inner) != 0) != on {
                            (api.gtk_toggle_button_set_active)(
                                if on { n.inner } else { n.radio_partner },
                                1,
                            );
                        }
                    }
                    NativeKind::ListBox => {
                        n = self.sync_list(app, id, n.clone());
                    }
                    NativeKind::ComboBox => {
                        if let Some(cb) = app.get::<ComboBox>(id) {
                            let items = cb.items().as_slice();
                            if n.list_items.as_slice() != items {
                                (api.gtk_combo_box_text_remove_all)(n.inner);
                                for item in items {
                                    let t = cstr(item);
                                    (api.gtk_combo_box_text_append_text)(n.inner, t.as_ptr());
                                }
                                n.list_items = Rc::new(items.to_vec());
                            }
                            if (api.gtk_combo_box_get_active)(n.inner) != cb.item_index() {
                                (api.gtk_combo_box_set_active)(n.inner, cb.item_index());
                            }
                            let entry = combo_entry(n.inner);
                            if cb.item_index() < 0
                                && !entry.is_null()
                                && from_c((api.gtk_entry_get_text)(entry)) != cb.text()
                            {
                                let t = cstr(cb.text());
                                (api.gtk_entry_set_text)(entry, t.as_ptr());
                            }
                        }
                    }
                    NativeKind::ProgressBar => {
                        if let Some(p) = app.get::<ProgressBar>(id) {
                            let span = (p.max() - p.min()).max(1);
                            (api.gtk_progress_bar_set_fraction)(
                                n.inner,
                                f64::from((p.position() - p.min()).clamp(0, span))
                                    / f64::from(span),
                            );
                        }
                    }
                    NativeKind::Edit => {
                        if let Some(e) = app.get::<Edit>(id) {
                            if from_c((api.gtk_entry_get_text)(n.inner)) != c.ctl().text() {
                                let t = cstr(c.ctl().text());
                                (api.gtk_entry_set_text)(n.inner, t.as_ptr());
                            }
                            (api.gtk_editable_set_editable)(n.inner, i32::from(!e.read_only));
                            (api.gtk_entry_set_max_length)(n.inner, e.max_length.max(0));
                            (api.gtk_entry_set_visibility)(
                                n.inner,
                                i32::from(e.password_char.is_none()),
                            );
                            if let Some(pc) = e.password_char {
                                (api.gtk_entry_set_invisible_char)(n.inner, pc as u32);
                            }
                            let hint = cstr(&e.text_hint);
                            (api.gtk_entry_set_placeholder_text)(n.inner, hint.as_ptr());
                        }
                    }
                    NativeKind::Memo => {
                        if let Some(m) = app.get::<Memo>(id) {
                            let text = m.lines().as_slice().join("\n");
                            let buffer = (api.gtk_text_view_get_buffer)(n.inner);
                            let (mut a, mut b) = (GtkTextIter::default(), GtkTextIter::default());
                            (api.gtk_text_buffer_get_start_iter)(buffer, &mut a);
                            (api.gtk_text_buffer_get_end_iter)(buffer, &mut b);
                            if take_c((api.gtk_text_buffer_get_text)(buffer, &a, &b, 1)) != text {
                                let t = cstr(&text);
                                (api.gtk_text_buffer_set_text)(buffer, t.as_ptr(), -1);
                            }
                            (api.gtk_text_view_set_editable)(n.inner, i32::from(!m.read_only));
                            (api.gtk_text_view_set_wrap_mode)(
                                n.inner,
                                if m.word_wrap {
                                    GTK_WRAP_WORD_CHAR
                                } else {
                                    GTK_WRAP_NONE
                                },
                            );
                            let bars = m.scroll_bars;
                            let policy = |on: bool, auto: bool| {
                                if on {
                                    GTK_POLICY_ALWAYS
                                } else if auto {
                                    GTK_POLICY_AUTOMATIC
                                } else {
                                    GTK_POLICY_NEVER
                                }
                            };
                            use crate::stdctrls::ScrollStyle as S;
                            let h = policy(
                                matches!(bars, S::Horizontal | S::Both),
                                matches!(bars, S::AutoHorizontal | S::AutoBoth),
                            );
                            let v = policy(
                                matches!(bars, S::Vertical | S::Both),
                                matches!(bars, S::AutoVertical | S::AutoBoth),
                            );
                            (api.gtk_scrolled_window_set_policy)(
                                n.outer,
                                if m.word_wrap { GTK_POLICY_NEVER } else { h },
                                v,
                            );
                        }
                    }
                    _ => {}
                }
            }
            edits::sync(app, id, &n, dirty);
            lists::sync(app, id, &n, dirty);
            indicators::sync(app, id, &n, dirty);
            if dirty.contains(Dirty::VISIBLE) {
                let visible = c.ctl().visible();
                if n.top {
                    if visible {
                        (api.gtk_widget_show)(n.outer);
                        match app
                            .form(id)
                            .map_or(WindowState::Normal, |f| f.form().window_state())
                        {
                            WindowState::Minimized => (api.gtk_window_iconify)(n.outer),
                            WindowState::Maximized => (api.gtk_window_maximize)(n.outer),
                            WindowState::FullScreen => (api.gtk_window_fullscreen)(n.outer),
                            WindowState::Normal => {}
                        }
                    } else {
                        (api.gtk_widget_hide)(n.outer);
                    }
                } else if visible {
                    (api.gtk_widget_show)(n.outer);
                } else {
                    (api.gtk_widget_hide)(n.outer);
                }
            }
            // GTK widgets know nothing of CCL's fonts: a native control and a form's menu bar take the
            // font CCL would paint with (UI size, the form's font).
            if dirty.contains(Dirty::FONT) {
                if is_native_kind(kind) && !n.outer.is_null() {
                    native_font(app, id, n.outer);
                }
                if n.top && !n.menubar.is_null() {
                    native_font(app, id, n.menubar);
                }
            }
            if dirty.contains(Dirty::PAINT | Dirty::COLOR | Dirty::FONT) && !is_native_kind(kind) {
                (api.gtk_widget_queue_draw)(if n.top { n.fixed } else { n.outer });
            }
            if dirty.contains(Dirty::ZORDER) {
                if n.top {
                    self.restack(app, id);
                } else if let Some(p) = c.ctl().parent() {
                    self.restack(app, p);
                }
            }
            if dirty.contains(Dirty::CURSOR) && !is_native_kind(kind) {
                let window = (api.gtk_widget_get_window)(if n.top { n.fixed } else { n.outer });
                set_cursor(window, c.ctl().cursor());
            }
        });
        STATE.with(|s| {
            if let Some(slot) = s.borrow_mut().natives.get_mut(&id) {
                slot.list_items = n.list_items;
            }
        });
        if kind == NativeKind::ScrollBox {
            self.set_overlay(app, id, &scrollbox::marks(app, id));
        }
        if dirty.contains(Dirty::BOUNDS | Dirty::VISIBLE | Dirty::CONTENT | Dirty::ZORDER)
            && let Some(parent) = scrollbox::overlay_parent(app, id)
        {
            STATE.with(|s| s.borrow_mut().scrollbar_parents.insert(parent));
        }
    }

    fn set_overlay(&mut self, app: &App, overlay: ComponentId, marks: &[OverlayMark]) {
        let api = api();
        let Some(c) = app.control(overlay) else {
            return;
        };
        let Some(parent) = c.ctl().parent() else {
            return;
        };
        let Some(p) = native(parent).filter(|p| !p.fixed.is_null()) else {
            return;
        };
        let origin = app
            .control(parent)
            .map(|x| x.client_origin())
            .unwrap_or_default();
        let b = c.ctl().bounds();
        // A dashed line is its dashes (a widget is not transparent).
        let mut split = Vec::new();
        for m in marks {
            match m.style {
                MarkStyle::Dashed => m.dashes(4, |d| split.push(OverlayMark::fill(d, m.color))),
                _ => split.push(m.clone()),
            }
        }
        let marks = &split[..];
        let mut have = STATE
            .with(|s| s.borrow_mut().marks.remove(&overlay))
            .unwrap_or_default();
        // Marks die with their parent (a new design host).
        have.retain(|(w, _)| unsafe { (api.gtk_widget_get_parent)(*w as P) == p.fixed });
        let mut changed = false;
        unsafe {
            while have.len() < marks.len() {
                changed = true;
                let w = (api.gtk_drawing_area_new)();
                connect(w, "draw", on_mark_draw as GCallback);
                connect(w, "realize", on_mark_realize as GCallback);
                connect(w, "destroy", on_mark_destroy as GCallback);
                (api.gtk_fixed_put)(p.fixed, w, 0, 0);
                STATE.with(|s| s.borrow_mut().mark_placed.remove(&(w as usize)));
                have.push((w as usize, Color::BLACK));
            }
            for (i, (w, color)) in have.iter_mut().enumerate() {
                let wp = *w as P;
                match marks.get(i) {
                    Some(m) => {
                        let r = m.rect.offset(b.left + origin.x, b.top + origin.y);
                        *color = m.color;
                        let before =
                            STATE.with(|s| s.borrow_mut().mark_colors.insert(*w, m.clone()));
                        let placed = (r.left, r.top, r.width().max(1), r.height().max(1));
                        let moved = STATE.with(|s| s.borrow_mut().mark_placed.insert(*w, placed))
                            != Some(placed);
                        if moved {
                            changed = true;
                            (api.gtk_widget_set_size_request)(wp, placed.2, placed.3);
                            (api.gtk_fixed_move)(p.fixed, wp, r.left, r.top);
                        }
                        (api.gtk_widget_show)(wp);
                        // An unchanged mark is not redrawn: this runs on every sync pass, and a redraw
                        // each time kept the event loop busy (a design view burned 60-85% of a core idle).
                        if before.as_ref() != Some(m) {
                            changed = true;
                            (api.gtk_widget_queue_draw)(wp);
                        }
                    }
                    None => (api.gtk_widget_hide)(wp),
                }
            }
        }
        STATE.with(|s| s.borrow_mut().marks.insert(overlay, have));
        // Raising restacks the X windows, which exposes the form again: doing it on every sync pass
        // made a design view repaint endlessly.  Only when a mark appeared, moved or changed.
        if changed {
            self.raise_marks(parent);
        }
    }

    fn show_hint(&mut self, app: &App, text: Option<&str>, form: ComponentId, pos: Point) {
        let api = api();
        unsafe {
            let Some(text) = text else {
                if !self.hint_window.is_null() {
                    (api.gtk_widget_hide)(self.hint_window);
                }
                return;
            };
            if self.hint_window.is_null() {
                self.hint_window = self.popup_window(on_hint_draw as GCallback);
            }
            STATE.with(|s| s.borrow_mut().hint_text = text.to_string());
            let size = if crate::styles::tokens::chrome() {
                let t = crate::styles::tokens::current();
                let l =
                    crate::richhint::Hint::parse(text).layout(&*self.metrics, &Font::default(), &t);
                Size::new(l.size.cx - 10, l.size.cy - 6)
            } else {
                self.metrics.text_extent(text, &Font::default())
            };
            let Some(n) = native(form) else { return };
            let client = (api.gtk_widget_get_window)(n.fixed);
            let (mut ox, mut oy) = (0, 0);
            if !client.is_null() {
                (api.gdk_window_get_origin)(client, &mut ox, &mut oy);
            }
            let (w, h) = (size.cx + 10, size.cy + 6);
            let (mut x, mut y) = (ox + pos.x, oy + pos.y);
            // Beside the owner, never over it or the list it opens (see `crate::hintplace::place`).
            let areas = self.work_areas();
            if let Some(a) = areas
                .iter()
                .find(|a| x >= a.left && x < a.right && y >= a.top && y < a.bottom)
                .or(areas.first())
            {
                let anchor = app.hint_anchor(pos).offset(ox, oy);
                let r = crate::hintplace::place(
                    &anchor,
                    Size::new(w, h),
                    *a,
                    crate::hintplace::GAP,
                    crate::hintplace::POINTER_HEIGHT,
                );
                (x, y) = (r.left, r.top);
            } else {
                y += 20;
            }
            (api.gtk_window_resize)(self.hint_window, w, h);
            (api.gtk_window_move)(self.hint_window, x, y);
            (api.gtk_widget_show)(self.hint_window);
            (api.gtk_widget_queue_draw)(self.hint_window);
        }
    }

    fn client_origin(&self, _app: &App, id: ComponentId) -> Option<Point> {
        // The form's client area starts below the title bar and the menu bar: the top-left of the
        // window that holds the controls, in root coordinates.
        let n = native(id)?;
        if n.fixed.is_null() {
            return None;
        }
        let api = api();
        unsafe {
            let w = (api.gtk_widget_get_window)(n.fixed);
            if w.is_null() {
                return None;
            }
            let (mut x, mut y) = (0, 0);
            (api.gdk_window_get_origin)(w, &mut x, &mut y);
            Some(Point::new(x, y))
        }
    }

    fn show_drag_image(&mut self, _app: &App, image: Option<&Image>) {
        let api = api();
        unsafe {
            let Some(image) = image else {
                if !self.drag_window.is_null() {
                    (api.gtk_widget_hide)(self.drag_window);
                }
                STATE.with(|s| s.borrow_mut().drag_image = None);
                return;
            };
            if self.drag_window.is_null() {
                self.drag_window = self.popup_window(on_drag_draw as GCallback);
            }
            let (x, y) = pointer_position();
            STATE.with(|s| s.borrow_mut().drag_image = Some(image.clone()));
            (api.gtk_window_resize)(self.drag_window, image.width.max(1), image.height.max(1));
            (api.gtk_window_move)(self.drag_window, x + 12, y + 16);
            (api.gtk_widget_show)(self.drag_window);
            (api.gtk_widget_queue_draw)(self.drag_window);
        }
    }

    fn paint(&mut self, app: &App) {
        let _g = AppGuard::set(app);
        let api = api();
        unsafe {
            while (api.gtk_events_pending)() != 0 {
                (api.gtk_main_iteration_do)(0);
            }
        }
        let parents = STATE.with(|s| std::mem::take(&mut s.borrow_mut().scrollbar_parents));
        for parent in parents {
            self.raise_marks(parent);
        }
    }

    fn metrics(&self) -> &dyn TextMetrics {
        self.metrics.as_ref()
    }

    fn bring_to_front(&mut self, app: &App, form: ComponentId) {
        let w = Self::window_of(app, form);
        if !w.is_null() && unsafe { (api().gtk_widget_get_visible)(w) } != 0 {
            unsafe { (api().gtk_window_present)(w) };
        }
    }

    fn set_screen_cursor(&mut self, _app: &App, cursor: Option<Cursor>) {
        STATE.with(|s| s.borrow_mut().screen_cursor = cursor);
        let c = cursor.unwrap_or(Cursor::Default);
        let windows: Vec<(P, P)> = STATE.with(|s| {
            s.borrow()
                .natives
                .values()
                .filter(|n| n.top)
                .map(|n| (n.outer, n.fixed))
                .collect()
        });
        let api = api();
        for (outer, fixed) in windows {
            for w in [outer, fixed] {
                if !w.is_null() {
                    set_cursor(unsafe { (api.gtk_widget_get_window)(w) }, c);
                }
            }
        }
    }

    fn key_pressed(&self, key: VirtualKey) -> Option<bool> {
        let mask = match key.0 {
            0x10 => GDK_SHIFT_MASK,
            0x11 => GDK_CONTROL_MASK,
            0x12 => GDK_MOD1_MASK,
            _ => return None,
        };
        let api = api();
        let state = unsafe {
            let keymap = (api.gdk_keymap_get_for_display)((api.gdk_display_get_default)());
            if keymap.is_null() {
                return None;
            }
            (api.gdk_keymap_get_modifier_state)(keymap)
        };
        Some(state & mask != 0)
    }

    fn cursor_pos(&self) -> Option<Point> {
        let (x, y) = pointer_position();
        Some(Point::new(x, y))
    }

    fn set_app_icon(&mut self, _app: &App, icon: Option<&Image>) {
        let Some(img) = icon else { return };
        unsafe {
            let pb = canvas::pixbuf(img);
            if !pb.is_null() {
                (api().gtk_window_set_default_icon)(pb);
                (api().g_object_unref)(pb);
            }
        }
    }

    fn close_popup_menu(&mut self) {
        STATE.with(|s| {
            if let Some((_, done)) = &mut s.borrow_mut().popup {
                *done = true;
            }
        });
    }

    fn font_names(&self) -> Vec<String> {
        installed_font_families()
    }

    fn set_focus(&mut self, _app: &App, id: ComponentId) {
        // A half-made composition does not follow the focus to another control (XPLAT-01).
        let im = STATE.with(|s| s.borrow().im) as P;
        if !im.is_null() {
            unsafe { (api().gtk_im_context_reset)(im) };
        }
        if let Some(n) = native(id) {
            let w = if n.top { n.fixed } else { n.inner };
            unsafe { (api().gtk_widget_grab_focus)(w) };
        }
    }

    fn begin_modal(&mut self, app: &App, form: ComponentId) {
        let api = api();
        let w = Self::window_of(app, form);
        if w.is_null() {
            return;
        }
        let owner = self
            .modal
            .iter()
            .rev()
            .copied()
            .find(|m| *m != form)
            .or_else(|| app.main_form().filter(|m| *m != form))
            .map_or(std::ptr::null_mut(), |m| Self::window_of(app, m));
        unsafe {
            if !owner.is_null() {
                (api.gtk_window_set_transient_for)(w, owner);
            }
            (api.gtk_window_set_modal)(w, 1);
        }
        self.modal.push(form);
    }

    fn end_modal(&mut self, app: &App, form: ComponentId) {
        let w = Self::window_of(app, form);
        if !w.is_null() {
            unsafe { (api().gtk_window_set_modal)(w, 0) };
        }
        self.modal.retain(|f| *f != form);
    }

    /// With the application at hand the box is transient for the active form and the forms behind it
    /// keep painting while it runs (`on_draw` needs the application) (XPLAT-10).
    fn prompt_user_for(
        &mut self,
        app: &App,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        let _g = AppGuard::set(app);
        self.prompt_user(caption, message, dlg_type, buttons, default)
    }

    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        let api = api();
        // Without an `App` at hand: the form activated last, else any top-level form (XPLAT-10).
        let parent = with_app(Self::active_window)
            .filter(|p| !p.is_null())
            .unwrap_or_else(|| {
                STATE.with(|s| {
                    let s = s.borrow();
                    let known = |w: usize| {
                        s.widget_ids.get(&w).is_some_and(|id| {
                            s.natives.get(id).is_some_and(|n| n.outer as usize == w)
                        })
                    };
                    if s.active_top != 0 && known(s.active_top) {
                        s.active_top as P
                    } else {
                        s.natives
                            .values()
                            .find(|n| n.top)
                            .map_or(std::ptr::null_mut(), |n| n.outer)
                    }
                })
            });
        let kind = match dlg_type {
            MsgDlgType::Warning => GTK_MESSAGE_WARNING,
            MsgDlgType::Error => GTK_MESSAGE_ERROR,
            MsgDlgType::Information => GTK_MESSAGE_INFO,
            MsgDlgType::Confirmation => GTK_MESSAGE_QUESTION,
            MsgDlgType::Custom => GTK_MESSAGE_OTHER,
        };
        let set: Vec<MsgDlgBtn> = buttons.iter().collect();
        let set = if set.is_empty() {
            vec![MsgDlgBtn::Ok]
        } else {
            set
        };
        let fmt = cstr("%s");
        let msg = cstr(message);
        unsafe {
            let d = (api.gtk_message_dialog_new)(
                parent,
                GTK_DIALOG_MODAL | GTK_DIALOG_DESTROY_WITH_PARENT,
                kind,
                GTK_BUTTONS_NONE,
                fmt.as_ptr(),
                msg.as_ptr(),
            );
            let t = cstr(caption);
            (api.gtk_window_set_title)(d, t.as_ptr());
            for (i, b) in set.iter().enumerate() {
                let label = match b {
                    MsgDlgBtn::Yes => "_Yes",
                    MsgDlgBtn::No => "_No",
                    MsgDlgBtn::Ok => "_OK",
                    MsgDlgBtn::Cancel => "_Cancel",
                    MsgDlgBtn::Abort => "_Abort",
                    MsgDlgBtn::Retry => "_Retry",
                    MsgDlgBtn::Ignore => "_Ignore",
                    _ => "_Close",
                };
                let l = cstr(label);
                (api.gtk_dialog_add_button)(d, l.as_ptr(), i as c_int);
            }
            if let Some(i) = default.and_then(|d| set.iter().position(|b| *b == d)) {
                (api.gtk_dialog_set_default_response)(d, i as c_int);
            }
            let r = (api.gtk_dialog_run)(d);
            (api.gtk_widget_destroy)(d);
            match usize::try_from(r).ok().and_then(|i| set.get(i)) {
                Some(b) => b.modal_result(),
                // Closed with Escape or the window's close button.
                None => {
                    if set.contains(&MsgDlgBtn::Cancel) {
                        ModalResult::Cancel
                    } else {
                        set.last().map_or(ModalResult::Cancel, |b| b.modal_result())
                    }
                }
            }
        }
    }

    fn file_dialog(&mut self, app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        let _g = AppGuard::set(app);
        let api = api();
        let parent = Self::active_window(app);
        let title = cstr(if params.title.is_empty() {
            if params.save { "Save" } else { "Open" }
        } else {
            &params.title
        });
        let (accept, cancel) = (
            cstr(if params.save { "_Save" } else { "_Open" }),
            cstr("_Cancel"),
        );
        unsafe {
            let d = (api.gtk_file_chooser_native_new)(
                title.as_ptr(),
                parent,
                if params.save {
                    GTK_FILE_CHOOSER_ACTION_SAVE
                } else {
                    GTK_FILE_CHOOSER_ACTION_OPEN
                },
                accept.as_ptr(),
                cancel.as_ptr(),
            );
            let parts: Vec<&str> = params.filter.split('|').collect();
            for (i, pair) in parts.chunks(2).enumerate() {
                if pair.len() < 2 {
                    continue;
                }
                let f = (api.gtk_file_filter_new)();
                let name = cstr(pair[0]);
                (api.gtk_file_filter_set_name)(f, name.as_ptr());
                for pat in pair[1].split(';').filter(|p| !p.trim().is_empty()) {
                    let p = cstr(gtk_pattern(pat));
                    (api.gtk_file_filter_add_pattern)(f, p.as_ptr());
                }
                (api.gtk_file_chooser_add_filter)(d, f);
                if i as i32 + 1 == params.filter_index.max(1) {
                    (api.gtk_file_chooser_set_filter)(d, f);
                }
            }
            (api.gtk_file_chooser_set_select_multiple)(
                d,
                i32::from(params.multi_select && !params.save),
            );
            (api.gtk_file_chooser_set_do_overwrite_confirmation)(
                d,
                i32::from(params.overwrite_prompt),
            );
            if !params.initial_dir.is_empty() {
                let dir = cstr(&params.initial_dir);
                (api.gtk_file_chooser_set_current_folder)(d, dir.as_ptr());
            }
            if !params.file_name.is_empty() {
                let f = cstr(&params.file_name);
                if params.save {
                    let name = std::path::Path::new(&params.file_name)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let n = cstr(&name);
                    (api.gtk_file_chooser_set_current_name)(d, n.as_ptr());
                } else {
                    (api.gtk_file_chooser_set_filename)(d, f.as_ptr());
                }
            }
            let r = (api.gtk_native_dialog_run)(d);
            let out = (r == GTK_RESPONSE_ACCEPT)
                .then(|| {
                    if params.multi_select && !params.save {
                        let list = (api.gtk_file_chooser_get_filenames)(d);
                        let names = list_items(list)
                            .into_iter()
                            .map(|p| take_c(p as *mut c_char))
                            .collect::<Vec<_>>();
                        (api.g_slist_free)(list);
                        Some(names)
                    } else {
                        let mut name = take_c((api.gtk_file_chooser_get_filename)(d));
                        if params.save
                            && !params.default_ext.is_empty()
                            && std::path::Path::new(&name).extension().is_none()
                        {
                            // The chooser confirmed the name as typed; the name with the extension is new to it
                            // (XPLAT-06).
                            let replace = crate::widgetset::appended_name_needs_confirmation(
                                &name,
                                &params.default_ext,
                                params.overwrite_prompt,
                                |n| std::path::Path::new(n).exists(),
                            );
                            name = format!("{name}.{}", params.default_ext.trim_start_matches('.'));
                            if let Some(existing) = replace {
                                let answer = self.prompt_user(
                                    "Save",
                                    &format!(
                                        "{existing} already exists.\nDo you want to replace it?"
                                    ),
                                    MsgDlgType::Warning,
                                    MsgDlgButtons::empty()
                                        .with(MsgDlgBtn::Yes)
                                        .with(MsgDlgBtn::No),
                                    Some(MsgDlgBtn::No),
                                );
                                if answer != ModalResult::Yes {
                                    return None;
                                }
                            }
                        }
                        Some(vec![name])
                    }
                })
                .flatten();
            (api.g_object_unref)(d);
            out
        }
    }

    fn color_dialog(&mut self, app: &App, initial: Color) -> Option<Color> {
        let _g = AppGuard::set(app);
        let api = api();
        let parent = Self::active_window(app);
        let (r, g, b) = canvas::rgb(initial);
        unsafe {
            let d = (api.gtk_color_chooser_dialog_new)(std::ptr::null(), parent);
            (api.gtk_color_chooser_set_use_alpha)(d, 0);
            (api.gtk_color_chooser_set_rgba)(
                d,
                &GdkRGBA {
                    red: r,
                    green: g,
                    blue: b,
                    alpha: 1.0,
                },
            );
            let resp = (api.gtk_dialog_run)(d);
            let mut c = GdkRGBA::default();
            (api.gtk_color_chooser_get_rgba)(d, &mut c);
            (api.gtk_widget_destroy)(d);
            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            (resp == GTK_RESPONSE_OK).then(|| Color::Rgb(byte(c.red), byte(c.green), byte(c.blue)))
        }
    }

    fn select_directory(&mut self, app: &App, title: &str, initial: &str) -> Option<String> {
        let params = crate::folder_picker::FolderDialogParams::new(title, initial);
        self.select_folder(app, &params)?.into_iter().next()
    }

    /// GtkFileChooserNative: its sidebar has the places, bookmarks and recent files and Ctrl+L types a path; the
    /// application's places and the purpose's recent folders are added as shortcuts.
    fn select_folder(
        &mut self,
        app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        let _g = AppGuard::set(app);
        let api = api();
        let parent = Self::active_window(app);
        let (t, accept, cancel) = (
            cstr(if params.title.is_empty() {
                "Select Folder"
            } else {
                &params.title
            }),
            cstr("_Select"),
            cstr("_Cancel"),
        );
        unsafe {
            let d = (api.gtk_file_chooser_native_new)(
                t.as_ptr(),
                parent,
                GTK_FILE_CHOOSER_ACTION_SELECT_FOLDER,
                accept.as_ptr(),
                cancel.as_ptr(),
            );
            // Without a folder GTK opens on "Recent", where nothing can be selected.
            if let Some(start) = crate::folder_picker::start_folder(params) {
                let i = cstr(&start.to_string_lossy());
                (api.gtk_file_chooser_set_current_folder)(d, i.as_ptr());
            }
            for place in crate::folder_picker::side_places(params) {
                let p = cstr(&place.to_string_lossy());
                (api.gtk_file_chooser_add_shortcut_folder)(d, p.as_ptr(), std::ptr::null_mut());
            }
            if params.multi {
                (api.gtk_file_chooser_set_select_multiple)(d, 1);
            }
            let r = (api.gtk_native_dialog_run)(d);
            let out = (r == GTK_RESPONSE_ACCEPT).then(|| {
                let list = (api.gtk_file_chooser_get_filenames)(d);
                let names = list_items(list)
                    .into_iter()
                    .map(|p| take_c(p as *mut c_char))
                    .collect::<Vec<_>>();
                (api.g_slist_free)(list);
                names
            });
            (api.g_object_unref)(d);
            out
        }
    }

    fn clipboard_text(&mut self) -> Option<String> {
        let api = api();
        unsafe {
            let atom = cstr("CLIPBOARD");
            let cb = (api.gtk_clipboard_get)((api.gdk_atom_intern)(atom.as_ptr(), 0));
            Some(take_c((api.gtk_clipboard_wait_for_text)(cb)))
        }
    }

    fn clipboard_formats(&mut self) -> Option<Vec<String>> {
        let api = api();
        let cb = clipboard();
        watch_clipboard(cb);
        let (mut atoms, mut n): (*mut P, c_int) = (std::ptr::null_mut(), 0);
        if unsafe { (api.gtk_clipboard_wait_for_targets)(cb, &mut atoms, &mut n) } == 0 {
            return Some(Vec::new());
        }
        let mut out: Vec<String> = Vec::new();
        for i in 0..n.max(0) as usize {
            let name = unsafe { take_c((api.gdk_atom_name)(*atoms.add(i))) };
            let name = match clipboard_format_name(&name) {
                Some(f) => f,
                None => continue,
            };
            if !out.contains(&name) {
                out.push(name);
            }
        }
        unsafe { (api.g_free)(atoms as P) };
        // Text first: it is what most callers ask for.
        out.sort_by_key(|f| f != "text/plain");
        Some(out)
    }

    fn clipboard_has(&mut self, format: &str) -> Option<bool> {
        self.clipboard_formats()
            .map(|f| f.iter().any(|x| x == format))
    }

    fn clipboard_get(&mut self, format: &str) -> Option<Vec<u8>> {
        let api = api();
        let cb = clipboard();
        if format == "text/plain" {
            let p = unsafe { (api.gtk_clipboard_wait_for_text)(cb) };
            if p.is_null() {
                return None;
            }
            return Some(unsafe { take_c(p) }.into_bytes());
        }
        let name = cstr(format);
        unsafe {
            let sd =
                (api.gtk_clipboard_wait_for_contents)(cb, (api.gdk_atom_intern)(name.as_ptr(), 0));
            if sd.is_null() {
                return None;
            }
            let len = (api.gtk_selection_data_get_length)(sd);
            let p = (api.gtk_selection_data_get_data)(sd);
            let v = (len >= 0 && !p.is_null())
                .then(|| std::slice::from_raw_parts(p, len as usize).to_vec());
            (api.gtk_selection_data_free)(sd);
            v
        }
    }

    fn clipboard_set(&mut self, items: &[(String, Vec<u8>)]) -> bool {
        let api = api();
        let cb = clipboard();
        watch_clipboard(cb);
        // Every format is offered under its own name; text also under the names programs ask for it by.
        let mut offered: Vec<(String, usize)> = Vec::new();
        for (i, (name, _)) in items.iter().enumerate() {
            if name == "text/plain" {
                for t in ["UTF8_STRING", "text/plain;charset=utf-8", "text/plain"] {
                    offered.push((t.to_string(), i));
                }
            } else {
                offered.push((name.clone(), i));
            }
        }
        if offered.is_empty() {
            return false;
        }
        let names: Vec<std::ffi::CString> = offered.iter().map(|(n, _)| cstr(n)).collect();
        let targets: Vec<GtkTargetEntry> = names
            .iter()
            .zip(&offered)
            .map(|(n, (_, i))| GtkTargetEntry {
                target: n.as_ptr(),
                flags: 0,
                info: *i as c_uint,
            })
            .collect();
        CLIP_ITEMS.with(|c| *c.borrow_mut() = items.to_vec());
        let ok = unsafe {
            (api.gtk_clipboard_set_with_data)(
                cb,
                targets.as_ptr(),
                targets.len() as c_uint,
                on_clipboard_get,
                on_clipboard_clear,
                std::ptr::null_mut(),
            )
        };
        ok != 0
    }

    fn clipboard_sequence(&mut self) -> Option<u64> {
        watch_clipboard(clipboard());
        Some(CLIP_SEQUENCE.with(|s| s.get()))
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        let api = api();
        unsafe {
            let atom = cstr("CLIPBOARD");
            let cb = (api.gtk_clipboard_get)((api.gdk_atom_intern)(atom.as_ptr(), 0));
            let t = cstr(text);
            (api.gtk_clipboard_set_text)(cb, t.as_ptr(), -1);
        }
        true
    }

    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        // XPLAT-11: the position is the form's client position; the screen's is the popup's.
        let screen = match self.client_origin(app, form) {
            Some(o) => Point::new(o.x + pos.x, o.y + pos.y),
            None => Point::default(),
        };
        self.show_popup_menu_at(app, menu, screen)
    }

    fn show_drop_down_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        anchor: Rect,
    ) -> Option<ComponentId> {
        let o = self.client_origin(app, form).unwrap_or_default();
        let at = GdkRectangle {
            x: o.x + anchor.left,
            y: o.y + anchor.top,
            width: anchor.width().max(1),
            height: anchor.height().max(1),
        };
        Self::run_menu(app, menu, at, true)
    }

    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        // The origin (0, 0) means "at the pointer" (XPLAT-11).
        let (x, y) = if pos == Point::default() {
            pointer_position()
        } else {
            (pos.x, pos.y)
        };
        let at = GdkRectangle {
            x,
            y,
            width: 1,
            height: 1,
        };
        Self::run_menu(app, menu, at, false)
    }

    fn tray_icon(
        &mut self,
        _app: &App,
        id: ComponentId,
        state: Option<&crate::trayicon::TrayIconState>,
    ) {
        let api = api();
        unsafe {
            let Some(state) = state else {
                if let Some(icon) = self.tray_icons.remove(&id) {
                    (api.gtk_status_icon_set_visible)(icon, 0);
                    STATE.with(|s| s.borrow_mut().trays.remove(&(icon as usize)));
                    (api.g_object_unref)(icon);
                }
                return;
            };
            let icon = *self.tray_icons.entry(id).or_insert_with(|| {
                let i = (api.gtk_status_icon_new)();
                connect(i, "activate", on_tray_activate as GCallback);
                connect(i, "button-press-event", on_tray_press as GCallback);
                connect(i, "popup-menu", on_tray_menu as GCallback);
                STATE.with(|s| s.borrow_mut().trays.insert(i as usize, id));
                i
            });
            match &state.icon {
                Some(img) => {
                    let pb = canvas::pixbuf(img);
                    (api.gtk_status_icon_set_from_pixbuf)(icon, pb);
                    if !pb.is_null() {
                        (api.g_object_unref)(pb);
                    }
                }
                None => {
                    let n = cstr("application-x-executable");
                    (api.gtk_status_icon_set_from_icon_name)(icon, n.as_ptr());
                }
            }
            let tip = cstr(&state.hint);
            (api.gtk_status_icon_set_tooltip_text)(icon, tip.as_ptr());
            (api.gtk_status_icon_set_visible)(icon, 1);
        }
    }

    fn tray_balloon(
        &mut self,
        _app: &App,
        _id: ComponentId,
        title: &str,
        text: &str,
        _flags: crate::trayicon::BalloonFlags,
        timeout_ms: u32,
    ) {
        // GTK 3 has no balloons; the desktop's notifications show it.
        if cfg!(unix)
            && let Ok(mut child) = std::process::Command::new("notify-send")
                .args(notify_args(timeout_ms, title, text))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        {
            std::thread::spawn(move || child.wait());
        }
    }

    #[cfg(feature = "accessibility")]
    fn notify_accessibility(
        &mut self,
        _app: &App,
        id: ComponentId,
        _event: &crate::access::AccessibilityEvent,
    ) {
        access::mark(id);
    }
    // .NET gap packages (N6):
    #[cfg(feature = "taskbar")]
    fn set_taskbar_progress(
        &mut self,
        app: &App,
        form: ComponentId,
        progress: crate::taskbar::TaskbarProgress,
    ) {
        taskbar::set_progress(Self::window_of(app, form), progress);
    }
    // N9 (right to left): the widget itself; GTK mirrors its insides
    // (CCL places the children of containers itself).
    #[cfg(feature = "i18n")]
    fn set_bidi_mode(&mut self, _app: &App, id: ComponentId, mode: crate::ctlext::BiDiMode) {
        if let Some(n) = native(id) {
            let w = if n.inner.is_null() { n.outer } else { n.inner };
            if !w.is_null() {
                // GTK_TEXT_DIR_LTR = 1, GTK_TEXT_DIR_RTL = 2.
                let dir = if mode == crate::ctlext::BiDiMode::LeftToRight {
                    1
                } else {
                    2
                };
                unsafe { (api().gtk_widget_set_direction)(w, dir) };
            }
        }
    }

    // W2-S + N4 (theme settings): delegations to `theme`.
    fn dark_mode(&self) -> Option<bool> {
        theme::dark_mode()
    }
    fn accent_color(&self) -> Option<Color> {
        theme::accent_color()
    }
    fn high_contrast(&self) -> Option<bool> {
        theme::high_contrast()
    }
    fn text_scale_factor(&self) -> Option<f64> {
        theme::text_scale_factor()
    }
    fn system_metric(&self, metric: crate::utils::SystemMetric) -> Option<i32> {
        theme::system_metric(metric)
    }

    // package B (edits):
    fn edit_command(
        &mut self,
        _app: &App,
        id: ComponentId,
        cmd: crate::controls::EditCommand,
    ) -> Option<bool> {
        edits::command(id, cmd)
    }
    fn edit_selection(&mut self, _app: &App, id: ComponentId) -> Option<(usize, usize)> {
        edits::selection(id)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `connect` with the control's id as the signal's data (signals of
/// objects that are not the control's widget: a text buffer).
/// The installed font families, sorted, made once (settings pages ask often) (XPLAT-07).
pub fn installed_font_families() -> Vec<String> {
    thread_local! {
        static FAMILIES: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }
    FAMILIES.with(|f| {
        f.borrow_mut()
            .get_or_insert_with(|| {
                let Ok(api) = try_api() else {
                    return Vec::new();
                };
                let mut names = Vec::new();
                unsafe {
                    let map = (api.pango_cairo_font_map_get_default)();
                    let mut families: *mut P = std::ptr::null_mut();
                    let mut n = 0;
                    if !map.is_null() {
                        (api.pango_font_map_list_families)(map, &mut families, &mut n);
                    }
                    if !families.is_null() {
                        for i in 0..n.max(0) as usize {
                            let name = from_c((api.pango_font_family_get_name)(*families.add(i)));
                            if !name.is_empty() {
                                names.push(name);
                            }
                        }
                        // The families belong to the map; only the array is ours.
                        (api.g_free)(families as P);
                    }
                }
                names.sort_by_key(|n| n.to_lowercase());
                names.dedup();
                names
            })
            .clone()
    })
}

/// What a form's menu bar shows, as one number: the items (caption, state, shortcut, image, children) and the
/// font.  Equal numbers mean the bar need not be built again (XPLAT-09).
pub fn menu_signature(app: &App, menu: ComponentId, form: ComponentId) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(app: &App, container: ComponentId, h: &mut std::collections::hash_map::DefaultHasher) {
        container.to_bits().hash(h);
        for item in app.menu_items(container) {
            item.to_bits().hash(h);
            let Some(m) = app.get::<crate::menus::MenuItem>(item) else {
                continue;
            };
            m.visible().hash(h);
            m.caption().hash(h);
            m.enabled().hash(h);
            m.checked().hash(h);
            m.radio_item().hash(h);
            m.is_separator().hash(h);
            format!("{:?}", m.shortcut()).hash(h);
            m.count().hash(h);
            app.menu_item_image(item).is_some().hash(h);
            if m.count() > 0 {
                walk(app, item, h);
            }
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}", app.effective_font(form)).hash(&mut h);
    walk(app, menu, &mut h);
    h.finish()
}

/// A file filter pattern for GTK: CCL (Windows) filters say `*.*` for "everything", which GTK takes literally
/// (names with a dot); `*` is everything (XPLAT-05).
pub fn gtk_pattern(p: &str) -> &str {
    let p = p.trim();
    if p == "*.*" { "*" } else { p }
}

unsafe fn connect_data(instance: P, signal: &str, f: GCallback, id: ComponentId) {
    let s = cstr(signal);
    unsafe {
        (api().g_signal_connect_data)(
            instance,
            s.as_ptr(),
            f,
            id.to_bits() as usize as *mut c_void,
            std::ptr::null_mut(),
            0,
        )
    };
}

/// XPLAT-26: `notify-send` arguments; `--` keeps a title like `-draft.txt` from being read as an option.
fn notify_args(timeout_ms: u32, title: &str, text: &str) -> Vec<String> {
    vec![
        "-t".to_string(),
        timeout_ms.to_string(),
        "--".to_string(),
        title.to_string(),
        text.to_string(),
    ]
}

#[cfg(test)]
mod xplat26_tests {
    #[test]
    fn xplat_26_notify_args_put_dashes_before_the_title() {
        let a = super::notify_args(5, "-draft.txt", "x");
        let i = a.iter().position(|s| s == "-draft.txt").unwrap();
        assert_eq!(a[i - 1], "--");
    }
}
