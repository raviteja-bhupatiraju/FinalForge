//! The Qt 6 widgetset: for Linux, macOS and Windows (until a Cocoa one exists, the macOS one).
//!
//! Mapping, in LCL terms (the same as the GTK widgetset's):
//!
//! * a top-level form → a `QMainWindow` holding its menu bar and a client
//!   surface where its controls go;
//! * `Button`, `CheckBox`, `RadioButton`, `Edit`, `Memo`, `ListBox`,
//!   `ComboBox` and `ProgressBar` → the matching Qt widgets;
//! * everything else (panels, labels, grids, custom controls, embedded
//!   forms) → a surface (a `QWidget` whose `paintEvent` calls back here) on
//!   which the control paints itself with a [`canvas::QtCanvas`].
//!
//! Mouse input goes to the application from the top-level form's client, in
//! its coordinates, and the application hit tests (so the form designer works
//! the same).  Keys are seen first at the application (Qt's event filter): a
//! native widget gets the ones its control wants.  Menus, message boxes, file
//! and color dialogs, the clipboard and tray icons are Qt's.
//!
//! Qt is C++ with no C ABI, so a thin shim (`shim/ccl_qt.h` is its contract,
//! `shim/ccl_qt.cpp` its source, built with CMake against Qt 6) is loaded at
//! run time ([`runtime`], [`ffi`]) exactly as GTK is: a program built with the
//! `qt` feature runs where Qt 6 and the shim are, and nothing links Qt.
//!
//! Qt scales for HiDPI itself: coordinates here are Qt's device independent
//! pixels, which are CCL's logical pixels, and the DPI CCL is told stays 96
//! (the canvas reports the real pixel density for choosing among image
//! sizes).  `docs/widgetset-porting.md` describes the design for new backends.

#![allow(clippy::missing_safety_doc)]

pub mod canvas;
pub mod ffi;
pub mod keys;
pub mod runtime;
#[cfg(test)]
mod tests;
pub(crate) mod theme;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

/// Whether `img`'s pixel buffer covers its width and height (it is passed to C by those).
pub(crate) fn image_valid(img: &Image) -> bool {
    img.width > 0
        && img.height > 0
        && img.pixels.len() >= (img.width as usize).saturating_mul(img.height as usize)
}

use self::canvas::{QtCanvas, QtMetrics};
use self::ffi::*;
use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, EditCommand, MarkStyle, NativeHandle, NativeKind, OverlayMark};
use crate::extctrls::ProgressBar;
use crate::graphics::{Canvas, Image, TextMetrics};
use crate::messages::{Message, UserArgs};
use crate::stdctrls::{
    CheckBox, CheckBoxState, ComboBox, ComboBoxStyle, Edit, ListBox, Memo, RadioButton,
};
use crate::types::*;
use crate::widgetset::{FileDialogParams, InputEvent, ScreenInfo, Widgetset};

/// What stands for a control in Qt.
#[derive(Clone)]
struct Native {
    /// What sits in the parent (the widget; the `QMainWindow` of a top-level form).
    outer: P,
    /// Where child controls go (null for leaves): the client of a form, a surface itself.
    fixed: P,
    kind: NativeKind,
    top: bool,
    /// The items last put into a list / combo box (shared: `native()` clones the record on every lookup).
    list_items: Rc<Vec<String>>,
    /// A form's menu as last built (it is only rebuilt when it changed).
    menu_signature: Rc<String>,
}

#[derive(Default)]
struct State {
    natives: HashMap<ComponentId, Native>,
    /// Every Qt widget that stands for a control.
    widget_ids: HashMap<usize, ComponentId>,
    events: Vec<InputEvent>,
    /// Set while the widgetset changes widgets itself: their signals are not the user's.
    syncing: bool,
    /// A popup menu is running: the item chosen.
    popup: bool,
    marks: HashMap<ComponentId, Vec<usize>>,
    mark_colors: HashMap<usize, OverlayMark>,
    mark_placed: HashMap<usize, (i32, i32, i32, i32)>,
    hint_text: String,
    hint_window: usize,
    drag_window: usize,
    drag_image: Option<Image>,
    trays: HashMap<usize, ComponentId>,
    metrics: Option<Rc<QtMetrics>>,
    /// The bounds a top-level form had in the normal state.
    normal_bounds: HashMap<ComponentId, Rect>,
    /// The cursor last set on each client (the pointer moves a lot).
    cursors: HashMap<usize, i32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static APP: Cell<*const App> = const { Cell::new(std::ptr::null()) };
}

static GUI_THREAD: OnceLock<std::thread::ThreadId> = OnceLock::new();

/// Whether this is the thread Qt was started on, with Qt up.
pub(crate) fn on_gui_thread() -> bool {
    GUI_THREAD.get() == Some(&std::thread::current().id())
}

fn with_app<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    let p = APP.with(|a| a.get());
    // SAFETY: set only while a call holding `&App` runs, on this thread.
    (!p.is_null()).then(|| f(unsafe { &*p }))
}

struct AppGuard(*const App);
impl AppGuard {
    fn set(app: &App) -> AppGuard {
        let old = APP.with(|a| a.replace(app as *const App));
        AppGuard(old)
    }
}
impl Drop for AppGuard {
    fn drop(&mut self) {
        APP.with(|a| a.set(self.0));
    }
}

fn push(ev: InputEvent) {
    // `CCL_QT_TRACE=1` prints what Qt reports.
    static TRACE: OnceLock<bool> = OnceLock::new();
    if *TRACE.get_or_init(|| std::env::var_os("CCL_QT_TRACE").is_some()) {
        eprintln!("qt: {ev:?}");
    }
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
fn metrics() -> Rc<QtMetrics> {
    STATE.with(|s| {
        s.borrow_mut()
            .metrics
            .get_or_insert_with(|| Rc::new(QtMetrics::new()))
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

/// `Qt` filter syntax from CCL's (`Text files (*.txt)|*.txt;*.md|All|*.*`):
/// `Text files (*.txt *.md);;All (*)`.
pub fn qt_filter(filter: &str) -> String {
    let parts: Vec<&str> = filter.split('|').collect();
    let mut out = Vec::new();
    for pair in parts.chunks(2) {
        if pair.len() < 2 {
            continue;
        }
        let pats: Vec<&str> = pair[1]
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| if p == "*.*" { "*" } else { p })
            .collect();
        // The description may already end with its patterns in brackets: Qt shows its own.
        let desc = pair[0].trim_end();
        let desc = match (desc.ends_with(')'), desc.rfind('(')) {
            (true, Some(i)) => desc[..i].trim_end(),
            _ => desc,
        };
        out.push(format!("{desc} ({})", pats.join(" ")));
    }
    out.join(";;")
}

// ---------------------------------------------------------------------------
// Events from the shim
// ---------------------------------------------------------------------------

/// The pointer events: the form, its client and the position.
fn pointer(ev: &CclEvent) -> Option<(ComponentId, Point)> {
    Some((id_of(ev.window)?, Point::new(ev.c, ev.d)))
}

fn on_mouse(ev: &CclEvent) {
    let Some((form, pos)) = pointer(ev) else {
        return;
    };
    let shift = keys::shift_of(ev.b, ev.data);
    match ev.kind {
        ev::MOUSE_DOWN => push(InputEvent::MouseDown {
            form,
            button: keys::mouse_button(ev.a),
            shift,
            pos,
        }),
        ev::MOUSE_DBL => {
            // Qt sends the double click instead of the second press.
            push(InputEvent::MouseDown {
                form,
                button: keys::mouse_button(ev.a),
                shift,
                pos,
            });
            push(InputEvent::DblClick { form, pos });
        }
        ev::MOUSE_UP => push(InputEvent::MouseUp {
            form,
            button: keys::mouse_button(ev.a),
            shift,
            pos,
        }),
        _ => {
            push(InputEvent::MouseMove { form, shift, pos });
            // The cursor of the control the application sees there (or the one capturing the mouse).
            let cursor = with_app(|app| {
                let target = match app.screen.capture {
                    Some(c) if app.exists(c) => Some(c),
                    _ => app.control_at_pos(form, pos).map(|(c, _)| c),
                }?;
                app.control(target).map(|c| c.ctl().cursor())
            })
            .flatten();
            if let Some(c) = cursor {
                let shape = keys::cursor_shape(c).unwrap_or(-1);
                let changed = STATE.with(|s| s.borrow_mut().cursors.insert(ev.obj as usize, shape))
                    != Some(shape);
                if changed {
                    unsafe { (api().ccl_widget_set_cursor)(ev.obj, shape) };
                }
            }
        }
    }
}

fn on_key(ev: &CclEvent) -> bool {
    let down = ev.kind == ev::KEY_DOWN;
    let mut shift = keys::shift_of(ev.b, 0);
    for b in [ShiftKey::Left, ShiftKey::Middle, ShiftKey::Right] {
        shift.exclude(b);
    }
    let text = unsafe { from_c(ev.text) };
    let ch = text.chars().next().filter(|c| !c.is_control());
    let Some(key) = keys::virtual_key(ev.a, ev.b) else {
        // Not a key CCL names: a character, maybe, for a custom control (natives type it themselves).
        if !down {
            return false;
        }
        let focused = with_app(|app| app.focused()).flatten();
        if focused
            .and_then(native)
            .is_some_and(|n| is_native_kind(n.kind))
            || ev.b & (keys::MOD_CTRL | keys::MOD_ALT) != 0
        {
            return false;
        }
        return match ch {
            Some(c) => {
                push(InputEvent::KeyPress(c));
                true
            }
            None => false,
        };
    };
    if !down {
        push(InputEvent::KeyUp { key, shift });
        return false;
    }
    let focused = with_app(|app| app.focused()).flatten();
    let native_focus = focused.and_then(native).filter(|n| is_native_kind(n.kind));
    if let (Some(f), Some(_)) = (focused, &native_focus) {
        let wants = with_app(|app| app.control(f).is_some_and(|c| c.wants_key(key, shift)))
            .unwrap_or(false);
        if wants {
            return false;
        }
        push(InputEvent::KeyDown { key, shift });
        return matches!(
            key,
            VirtualKey::TAB | VirtualKey::RETURN | VirtualKey::ESCAPE
        );
    }
    push(InputEvent::KeyDown { key, shift });
    // Alt opens the menu bar (Qt's mnemonics).
    if shift.contains(ShiftKey::Alt) && !shift.contains(ShiftKey::Ctrl) {
        return false;
    }
    if !shift.contains(ShiftKey::Ctrl)
        && !shift.contains(ShiftKey::Alt)
        && let Some(c) = ch
    {
        push(InputEvent::KeyPress(c));
    }
    true
}

fn on_move(ev: &CclEvent) {
    let Some(id) = id_of(ev.obj) else { return };
    let a = api();
    let menu_h = unsafe { (a.ccl_window_menubar_height)(ev.obj) };
    let bounds = Rect::bounds(ev.a, ev.b, ev.c, (ev.d - menu_h).max(0));
    let state = unsafe { (a.ccl_window_state)(ev.obj) };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        // Only the latest position counts (see the Win32 widgetset).
        s.events
            .retain(|e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == id));
        s.events.push(InputEvent::WindowMoved { form: id, bounds });
        if state == 0 {
            s.normal_bounds.insert(id, bounds);
        }
    });
}

fn on_state(ev: &CclEvent) {
    let Some(id) = id_of(ev.obj) else { return };
    let state = match ev.a {
        3 => WindowState::FullScreen,
        1 => WindowState::Minimized,
        2 => WindowState::Maximized,
        _ => WindowState::Normal,
    };
    let restored = STATE
        .with(|s| s.borrow().normal_bounds.get(&id).copied())
        .unwrap_or_default();
    STATE.with(|s| {
        s.borrow_mut()
            .events
            .retain(|e| !matches!(e, InputEvent::WindowStateChanged { form, .. } if *form == id))
    });
    push(InputEvent::WindowStateChanged {
        form: id,
        state,
        restored,
    });
}

fn on_rows_changed(list: P) {
    let Some(id) = id_of(list) else { return };
    let a = api();
    let n = native(id).map_or(0, |n| n.list_items.len());
    let mut buf = vec![0 as c_int; n.max(1)];
    let count = unsafe { (a.ccl_list_selected)(list, buf.as_mut_ptr(), buf.len() as c_int) }.max(0)
        as usize;
    let selected: Vec<i32> = buf[..count.min(buf.len())].to_vec();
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
}

/// The edit's native selection against the control's model.
fn report_selection(id: ComponentId) {
    if syncing() {
        return;
    }
    let Some(n) = native(id).filter(|n| matches!(n.kind, NativeKind::Edit | NativeKind::Memo))
    else {
        return;
    };
    let (mut s, mut e) = (0, 0);
    unsafe { (api().ccl_edit_get_selection)(n.outer, &mut s, &mut e) };
    let (a, b) = (s.min(e).max(0) as usize, s.max(e).max(0) as usize);
    let model = with_app(|app| {
        app.get::<Edit>(id)
            .map(|e| e.ed.selection())
            .or_else(|| app.get::<Memo>(id).map(|m| m.ed.selection()))
    })
    .flatten();
    if model.is_some_and(|m| m != (a, b)) {
        let args = UserArgs {
            id: crate::stdctrls::EDIT_NATIVE_SELECTION,
            wparam: a as i64,
            lparam: (b - a) as i64,
            result: 0,
        };
        push(InputEvent::Message(id, Message::User(args)));
    }
}

fn dispatch(ev: &CclEvent) -> i32 {
    match ev.kind {
        ev::MOUSE_DOWN | ev::MOUSE_UP | ev::MOUSE_MOVE | ev::MOUSE_DBL => on_mouse(ev),
        ev::WHEEL => {
            if let Some((form, pos)) = pointer(ev)
                && ev.a != 0
                && let Some((t, local)) = with_app(|app| app.control_at_pos(form, pos)).flatten()
            {
                let shift = keys::shift_of(ev.b, ev.data);
                push(InputEvent::Message(
                    t,
                    Message::MouseWheel(crate::messages::MouseWheelArgs {
                        shift,
                        delta: ev.a,
                        pos: local,
                        handled: false,
                    }),
                ));
            }
        }
        ev::LEAVE => {
            // Only when the pointer leaves the form's client altogether.
            if let Some((form, pos)) = pointer(ev) {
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
            }
        }
        ev::KEY_DOWN | ev::KEY_UP => return i32::from(on_key(ev)),
        ev::CLOSE => {
            if let Some(id) = id_of(ev.obj) {
                push(InputEvent::CloseRequest(id));
            }
        }
        ev::MOVE => on_move(ev),
        ev::STATE => on_state(ev),
        ev::ACTIVATE => {
            if let Some(id) = id_of(ev.obj) {
                push(InputEvent::Activated(id));
            }
        }
        ev::FOCUS_IN => {
            if let Some(id) = id_of(ev.obj) {
                if native(id).is_some_and(|n| n.top) {
                    push(InputEvent::Activated(id));
                } else {
                    push(InputEvent::FocusChanged(Some(id)));
                }
            }
        }
        ev::CLICK => {
            if !syncing()
                && let Some(id) = id_of(ev.obj)
            {
                push(InputEvent::Message(id, Message::Click));
            }
        }
        ev::TEXT => {
            if !syncing()
                && let Some(id) = id_of(ev.obj)
            {
                push(InputEvent::Message(
                    id,
                    Message::NativeTextChanged(unsafe { from_c(ev.text) }),
                ));
            }
        }
        ev::SELECT => {
            if !syncing()
                && let Some(id) = id_of(ev.obj)
                && ev.a >= 0
            {
                push(InputEvent::Message(
                    id,
                    Message::NativeSelectionChanged(ev.a),
                ));
            }
        }
        ev::SELECT_MULTI => {
            if !syncing() {
                on_rows_changed(ev.obj);
            }
        }
        ev::LIST_DBL => {
            if let Some(id) = id_of(ev.obj) {
                push(InputEvent::Message(id, Message::DblClick));
            }
        }
        ev::MENU => {
            if !syncing() && !STATE.with(|s| s.borrow().popup) {
                push(InputEvent::MenuClick(ComponentId::from_bits(
                    ev.data as u64,
                )));
            }
        }
        ev::TRAY => {
            if let Some(id) = STATE.with(|s| s.borrow().trays.get(&(ev.obj as usize)).copied()) {
                use crate::trayicon::TrayEvent;
                push(InputEvent::Tray(
                    id,
                    match ev.a {
                        0 => TrayEvent::Click,
                        1 => TrayEvent::DblClick,
                        2 => TrayEvent::Menu(Point::new(ev.c, ev.d)),
                        _ => TrayEvent::BalloonClick,
                    },
                ));
            }
        }
        ev::DROP_FILES => {
            if let Some((form, pos)) = pointer(ev) {
                let files: Vec<String> = unsafe { from_c(ev.text) }
                    .lines()
                    .map(str::to_string)
                    .collect();
                push(InputEvent::DropFiles { form, files, pos });
            }
        }
        ev::APP_ACTIVE => push(InputEvent::AppActivate(ev.a != 0)),
        ev::THEME => push(InputEvent::SettingChange("Theme".into())),
        ev::TEXT_INPUT => {
            let focused = with_app(|app| app.focused()).flatten();
            if !focused
                .and_then(native)
                .is_some_and(|n| is_native_kind(n.kind))
            {
                for c in unsafe { from_c(ev.text) }
                    .chars()
                    .filter(|c| !c.is_control())
                {
                    push(InputEvent::KeyPress(c));
                }
            }
        }
        ev::SELECTION => {
            if let Some(id) = id_of(ev.obj) {
                report_selection(id);
            }
        }
        ev::DESTROYED => STATE.with(|s| {
            let mut s = s.borrow_mut();
            let key = ev.obj as usize;
            if let Some(id) = s.widget_ids.remove(&key)
                && s.natives.get(&id).is_some_and(|n| n.outer == ev.obj)
            {
                s.natives.remove(&id);
            }
            s.mark_colors.remove(&key);
            s.mark_placed.remove(&key);
            s.cursors.remove(&key);
            for v in s.marks.values_mut() {
                v.retain(|m| *m != key);
            }
            if s.hint_window == key {
                s.hint_window = 0;
            }
            if s.drag_window == key {
                s.drag_window = 0;
            }
        }),
        ev::QUERY_DESIGN => return i32::from(id_of(ev.obj).is_some_and(is_designing)),
        ev::END_SESSION => push(InputEvent::QueryEndSession),
        _ => {}
    }
    0
}

unsafe extern "C" fn on_event(_user: *mut c_void, ev: *const CclEvent) -> c_int {
    // SAFETY: the shim passes a live event.
    let ev = unsafe { &*ev };
    crate::fault::callback(Default::default, || dispatch(ev))
}

unsafe extern "C" fn on_paint(
    _user: *mut c_void,
    widget: P,
    painter: P,
    w: c_int,
    h: c_int,
    _cx: c_int,
    _cy: c_int,
    _cw: c_int,
    _ch: c_int,
) {
    crate::fault::callback(Default::default, || {
        let m = metrics();
        let key = widget as usize;
        let (mark, hint, drag) = STATE.with(|s| {
            let s = s.borrow();
            (
                s.mark_colors.get(&key).cloned(),
                s.hint_window == key,
                s.drag_window == key,
            )
        });
        // SAFETY: the painter of this paint event.
        let mut canvas = unsafe { QtCanvas::new(painter, &m) };
        if let Some(mark) = mark {
            OverlayMark {
                rect: Rect::new(0, 0, w, h),
                ..mark
            }
            .paint(&mut canvas);
            return;
        }
        if hint {
            let text = STATE.with(|s| s.borrow().hint_text.clone());
            let r = Rect::new(0, 0, w, h);
            if crate::styles::tokens::chrome() {
                // The styled tooltip (the same drawing as GTK's).
                let t = crate::styles::tokens::current();
                let hint = crate::richhint::Hint::parse(&text);
                let font = Font::default();
                let lay = hint.layout(&*m, &font, &t);
                hint.paint(&mut canvas, r, &font, &t, &lay);
                return;
            }
            canvas.fill_rect(r, Color::System(SystemColor::InfoBk));
            canvas.frame_rect(r, Color::Rgb(118, 118, 118));
            canvas.text_out(
                Point::new(5, 3),
                &text,
                &Font::default(),
                Color::System(SystemColor::InfoText),
            );
            return;
        }
        if drag {
            if let Some(img) = STATE.with(|s| s.borrow().drag_image.clone()) {
                canvas.draw_image(Point::new(0, 0), &img);
            }
            return;
        }
        let Some(id) = id_of(widget) else { return };
        with_app(|app| {
            let (Some(c), Some(info)) = (app.control(id), app.paint_info(id)) else {
                return;
            };
            canvas.fill_rect(Rect::new(0, 0, w, h), info.color);
            c.paint_with_app(app, &mut canvas, &info);
            crate::styles::end_paint();
        });
    })
}

// ---------------------------------------------------------------------------
// The widgetset
// ---------------------------------------------------------------------------

/// The Qt widgetset.
pub struct QtWidgetset {
    metrics: Rc<QtMetrics>,
    /// Each tray icon component's `QSystemTrayIcon`.
    tray_icons: HashMap<ComponentId, P>,
    /// Modal forms.
    modal: Vec<ComponentId>,
}

impl QtWidgetset {
    /// The Qt widgetset, or why Qt could not start (the shim or Qt 6 was not
    /// found, or there is no display).
    pub fn new() -> Result<QtWidgetset, String> {
        // Qt aborts when it cannot reach a display: look first.
        if let Some(why) = theme::display_problem() {
            return Err(why);
        }
        let api = try_api().map_err(str::to_string)?;
        let mut err = [0 as std::ffi::c_char; 256];
        let name = cstr("ccl");
        if unsafe { (api.ccl_qt_init)(name.as_ptr(), err.as_mut_ptr(), err.len() as c_int) } != 0 {
            return Err(unsafe { from_c(err.as_ptr()) });
        }
        let _ = GUI_THREAD.set(std::thread::current().id());
        if !on_gui_thread() {
            return Err("Qt was started on another thread".into());
        }
        unsafe { (api.ccl_qt_set_callbacks)(on_event, on_paint, std::ptr::null_mut()) };
        Ok(QtWidgetset {
            metrics: metrics(),
            tray_icons: HashMap::new(),
            modal: Vec::new(),
        })
    }

    /// Qt's version ("6.8.3") and platform plugin ("xcb"), when it runs.
    pub fn version(&self) -> String {
        let (mut v, mut p) = ([0 as std::ffi::c_char; 64], [0 as std::ffi::c_char; 64]);
        unsafe {
            (api().ccl_qt_version)(v.as_mut_ptr(), 64);
            (api().ccl_qt_platform)(p.as_mut_ptr(), 64);
            format!("{} ({})", from_c(v.as_ptr()), from_c(p.as_ptr()))
        }
    }

    fn register(w: P, id: ComponentId) {
        STATE.with(|s| s.borrow_mut().widget_ids.insert(w as usize, id));
    }

    /// Where a child control sits in its parent: its bounds from the parent's client origin.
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

    /// `id`'s effective font on widget `w`; a font without a size or name leaves the theme's.
    fn native_font(&self, app: &App, id: ComponentId, w: P) {
        let font = app.effective_font(id);
        let f = if font.size <= 0 && canvas::family_of(&font).is_empty() && font.style.is_empty() {
            std::ptr::null_mut()
        } else {
            self.metrics.font(&font)
        };
        unsafe { (api().ccl_widget_set_font)(w, f) };
    }

    fn build_menu(app: &App, container: ComponentId, bar: Option<P>, menu: P) {
        let a = api();
        for item in app.menu_items(container) {
            let Some(m) = app.get::<crate::menus::MenuItem>(item) else {
                continue;
            };
            if !m.visible() {
                continue;
            }
            unsafe {
                if m.is_separator() {
                    if bar.is_none() {
                        (a.ccl_menu_add_separator)(menu);
                    }
                    continue;
                }
                // A key shown but not bound (an editor's key, on a menu of the IDE) comes after a tab in the caption.
                let (text, shown_key) = match m.caption().split_once('\t') {
                    Some((text, key)) => (
                        text,
                        crate::types::ShortCut::parse(key.trim()).filter(|k| k.key.is_some()),
                    ),
                    None => (m.caption(), None),
                };
                let t = cstr(text);
                if m.count() > 0 {
                    let sub = match bar {
                        Some(win) => {
                            (a.ccl_menubar_add_menu)(win, t.as_ptr(), c_int::from(m.enabled()))
                        }
                        None => {
                            (a.ccl_menu_add_submenu)(menu, t.as_ptr(), c_int::from(m.enabled()))
                        }
                    };
                    Self::build_menu(app, item, None, sub);
                    continue;
                }
                let sc = if m.shortcut().key.is_none() {
                    shown_key.unwrap_or_default()
                } else {
                    m.shortcut()
                };
                let sct = cstr(&keys::shortcut_text(&sc));
                let mut flags = 0;
                if m.enabled() {
                    flags |= 1;
                }
                if m.checked() || m.radio_item() {
                    flags |= 2;
                }
                if m.checked() {
                    flags |= 4;
                }
                if m.radio_item() {
                    flags |= 8;
                }
                let img = app.menu_item_image(item);
                let (px, iw, ih) = img
                    .filter(|i| image_valid(i))
                    .map_or((std::ptr::null(), 0, 0), |i| {
                        (i.pixels.as_ptr(), i.width, i.height)
                    });
                match bar {
                    // A menu bar entry with no menu under it: a menu of its own with the one item.
                    Some(win) => {
                        let sub =
                            (a.ccl_menubar_add_menu)(win, t.as_ptr(), c_int::from(m.enabled()));
                        let empty = cstr("");
                        (a.ccl_menu_add_action)(
                            sub,
                            t.as_ptr(),
                            empty.as_ptr(),
                            item.to_bits() as i64,
                            flags,
                            px,
                            iw,
                            ih,
                        );
                    }
                    None => {
                        (a.ccl_menu_add_action)(
                            menu,
                            t.as_ptr(),
                            sct.as_ptr(),
                            item.to_bits() as i64,
                            flags,
                            px,
                            iw,
                            ih,
                        );
                    }
                }
            }
        }
    }

    /// What identifies the menu's state: when it is the same, the native menu stays.
    fn menu_signature(app: &App, container: ComponentId, out: &mut String) {
        for item in app.menu_items(container) {
            let Some(m) = app.get::<crate::menus::MenuItem>(item) else {
                continue;
            };
            use std::fmt::Write;
            let _ = write!(
                out,
                "[{}|{:?}|{}{}{}{}{}|{:?}|{}",
                item.to_bits(),
                m.caption(),
                u8::from(m.visible()),
                u8::from(m.enabled()),
                u8::from(m.checked()),
                u8::from(m.radio_item()),
                u8::from(m.is_separator()),
                m.shortcut(),
                app.menu_item_image(item).map_or(0, |i| i.pixels.len())
            );
            Self::menu_signature(app, item, out);
            out.push(']');
        }
    }

    fn rebuild_form_menu(&mut self, app: &App, form: ComponentId) {
        let Some(mut n) = native(form) else { return };
        let menu = app.form(form).and_then(|f| f.form().shown_menu());
        let mut sig = String::new();
        if let Some(menu) = menu {
            Self::menu_signature(app, menu, &mut sig);
        }
        if *n.menu_signature == sig {
            return;
        }
        let a = api();
        unsafe {
            (a.ccl_menubar_clear)(n.outer);
            if let Some(menu) = menu {
                Self::build_menu(app, menu, Some(n.outer), std::ptr::null_mut());
            }
            // The window keeps the client's size: the menu bar is added to its height.
            if let Some(c) = app.control(form) {
                let b = c.ctl().bounds();
                let menu_h = (a.ccl_window_menubar_height)(n.outer);
                (a.ccl_window_set_frame)(
                    n.outer,
                    0,
                    0,
                    0,
                    b.width().max(1),
                    (b.height() + menu_h).max(1),
                );
            }
        }
        n.menu_signature = Rc::new(sig);
        STATE.with(|s| s.borrow_mut().natives.insert(form, n));
    }

    /// The window of the form `id` (or of the form a control is on).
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

    /// Puts the children of `parent` in CCL's z-order (the last on top), the overlay marks above all.
    fn restack(&self, app: &App, parent: ComponentId) {
        let Some(pc) = app.control(parent) else {
            return;
        };
        for ch in pc.ctl().children() {
            if let Some(n) = native(*ch) {
                unsafe { (api().ccl_widget_raise)(n.outer) };
            }
        }
        self.raise_marks(parent);
    }

    fn raise_marks(&self, parent: ComponentId) {
        let Some(p) = native(parent).filter(|p| !p.fixed.is_null()) else {
            return;
        };
        let _ = p;
        let marks: Vec<usize> =
            STATE.with(|s| s.borrow().marks.values().flatten().copied().collect());
        for m in marks {
            unsafe { (api().ccl_widget_raise)(m as P) };
        }
    }

    fn popup_window(&self) -> P {
        unsafe { (api().ccl_popup_new)() }
    }

    fn sync_list(&self, app: &App, id: ComponentId, mut n: Native) -> Native {
        let a = api();
        let Some(l) = app.get::<ListBox>(id) else {
            return n;
        };
        let items = l.items().as_slice();
        unsafe {
            (a.ccl_list_set_multi)(n.outer, c_int::from(l.multi_select));
            if n.list_items.as_slice() != items {
                (a.ccl_list_clear)(n.outer);
                for item in items {
                    let t = cstr(item);
                    (a.ccl_list_append)(n.outer, t.as_ptr());
                }
                n.list_items = Rc::new(items.to_vec());
            }
            if l.multi_select {
                for i in 0..items.len() {
                    let on = (a.ccl_list_is_selected)(n.outer, i as c_int) != 0;
                    if on != l.selected(i) {
                        (a.ccl_list_set_selected)(n.outer, i as c_int, c_int::from(l.selected(i)));
                    }
                }
            } else {
                (a.ccl_list_set_current)(n.outer, l.item_index());
            }
        }
        n
    }

    /// Edits' extras after the general sync (alignment, a selection set by the program).
    fn sync_edit(&self, app: &App, id: ComponentId, n: &Native) {
        let a = api();
        let text = |s: &str| cstr(s);
        unsafe {
            if let Some(e) = app.get::<Edit>(id) {
                let align = match e.alignment {
                    Alignment::LeftJustify => 0,
                    Alignment::Center => 1,
                    Alignment::RightJustify => 2,
                };
                let c = app
                    .control(id)
                    .map(|c| c.ctl().text().to_string())
                    .unwrap_or_default();
                (a.ccl_edit_set)(
                    n.outer,
                    text(&c).as_ptr(),
                    c_int::from(e.read_only),
                    e.max_length.max(0),
                    e.password_char.map_or(0, |p| p as u32),
                    text(&e.text_hint).as_ptr(),
                    align,
                );
                if e.sel_dirty.replace(false) {
                    (a.ccl_edit_select)(n.outer, e.ed.anchor as c_int, e.ed.caret as c_int);
                }
            } else if let Some(m) = app.get::<Memo>(id) {
                use crate::stdctrls::ScrollStyle as S;
                let bars = m.scroll_bars;
                let policy = |on: bool, auto: bool| {
                    if on {
                        1
                    } else if auto {
                        0
                    } else {
                        2
                    }
                };
                let h = policy(
                    matches!(bars, S::Horizontal | S::Both),
                    matches!(bars, S::AutoHorizontal | S::AutoBoth),
                );
                let v = policy(
                    matches!(bars, S::Vertical | S::Both),
                    matches!(bars, S::AutoVertical | S::AutoBoth),
                );
                let align = match m.alignment {
                    Alignment::LeftJustify => 0,
                    Alignment::Center => 1,
                    Alignment::RightJustify => 2,
                };
                (a.ccl_memo_set)(
                    n.outer,
                    text(&m.lines().as_slice().join("\n")).as_ptr(),
                    c_int::from(m.read_only),
                    c_int::from(m.word_wrap),
                    h,
                    v,
                    align,
                );
                if m.sel_dirty.replace(false) {
                    (a.ccl_edit_select)(n.outer, m.ed.anchor as c_int, m.ed.caret as c_int);
                }
            }
        }
    }
}

impl Widgetset for QtWidgetset {
    fn name(&self) -> &'static str {
        "qt"
    }

    fn init(&mut self) -> ScreenInfo {
        let mut o = [0 as c_int; 12];
        let ok = unsafe { (api().ccl_screen_info)(0, o.as_mut_ptr()) } != 0;
        if let Some(c) = theme::accent_color() {
            let (r, g, b) = c.to_rgb_default();
            crate::types::set_accent_rgb(Some(keys::pack_rgb(r, g, b)));
        }
        let (w, h) = if ok {
            (o[2].max(640), o[3].max(480))
        } else {
            (1024, 768)
        };
        ScreenInfo {
            width: w,
            height: h,
            pixels_per_inch: 96,
        }
    }

    fn work_areas(&self) -> Vec<Rect> {
        theme::screens().into_iter().map(|s| s.work).collect()
    }

    fn monitors(&self) -> Vec<crate::screen::MonitorInfo> {
        theme::screens()
            .into_iter()
            .enumerate()
            .map(|(i, s)| crate::screen::MonitorInfo {
                index: i,
                bounds: s.bounds,
                work_area: s.work,
                primary: s.primary,
                pixels_per_inch: 96,
            })
            .collect()
    }

    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>) {
        let _g = AppGuard::set(app);
        unsafe { (api().ccl_qt_process)() };
        #[cfg(feature = "accessibility")]
        theme::flush_accessibility(app);
        STATE.with(|s| out.append(&mut s.borrow_mut().events));
    }

    fn wait_event(&mut self, app: &App, timeout: Option<Duration>) {
        let _g = AppGuard::set(app);
        if STATE.with(|s| !s.borrow().events.is_empty()) {
            return;
        }
        let ms = timeout.map_or(-1, |t| t.as_millis().clamp(1, i32::MAX as u128) as c_int);
        unsafe { (api().ccl_qt_wait)(ms) };
    }

    fn terminate(&mut self) {
        unsafe { (api().ccl_qt_shutdown)() };
    }

    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let wake = api().ccl_qt_wake;
        // SAFETY: ccl_qt_wake is thread safe.
        Some(std::sync::Arc::new(move || unsafe { wake() }))
    }

    fn set_app_title(&mut self, title: &str) {
        let t = cstr(title);
        unsafe { (api().ccl_app_set_name)(t.as_ptr()) };
    }

    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let a = api();
        let c = app.control(id).unwrap();
        let parent = c.ctl().parent();
        let is_top_form = c.as_form().is_some() && parent.is_none();
        let kind = c.native_kind();
        let null = std::ptr::null_mut();
        let mut n = Native {
            outer: null,
            fixed: null,
            kind,
            top: is_top_form,
            list_items: Rc::default(),
            menu_signature: Rc::new("\u{1}".into()),
        };
        unsafe {
            if is_top_form {
                let w = (a.ccl_window_new)();
                let client = (a.ccl_window_client)(w);
                Self::register(w, id);
                Self::register(client, id);
                let t = cstr(c.ctl().text());
                (a.ccl_widget_set_text)(w, t.as_ptr());
                let b = c.ctl().bounds();
                let form = c.as_form();
                let bs = form.map(|f| f.form().border_style());
                let resizable = bs.is_none_or(|s| {
                    matches!(s, FormBorderStyle::Sizeable | FormBorderStyle::SizeToolWin)
                });
                let decorated = bs != Some(FormBorderStyle::None);
                let tool = matches!(
                    bs,
                    Some(FormBorderStyle::ToolWindow | FormBorderStyle::SizeToolWin)
                );
                let on_top = form.is_some_and(|f| f.form().form_style() == FormStyle::StayOnTop);
                let default_pos = form.is_some_and(|f| {
                    matches!(
                        f.form().position(),
                        Position::Default | Position::DefaultPosOnly
                    )
                });
                (a.ccl_window_set_frame)(
                    w,
                    c_int::from(!default_pos),
                    b.left,
                    b.top,
                    b.width().max(1),
                    b.height().max(1),
                );
                (a.ccl_window_set_flags)(
                    w,
                    c_int::from(resizable),
                    c_int::from(decorated),
                    c_int::from(on_top),
                    c_int::from(tool),
                );
                n.outer = w;
                n.fixed = client;
            } else {
                let r = Self::child_rect(app, id);
                let pw = parent.and_then(native).map_or(null, |p| p.fixed);
                let w = match kind {
                    NativeKind::Button => (a.ccl_native_new)(kind::BUTTON, pw, 0),
                    NativeKind::CheckBox => (a.ccl_native_new)(kind::CHECK, pw, 0),
                    NativeKind::RadioButton => (a.ccl_native_new)(kind::RADIO, pw, 0),
                    NativeKind::Edit => (a.ccl_native_new)(kind::EDIT, pw, 0),
                    NativeKind::Memo => (a.ccl_native_new)(kind::MEMO, pw, 0),
                    NativeKind::ListBox => (a.ccl_native_new)(kind::LIST, pw, 0),
                    NativeKind::ComboBox => {
                        let list_only = app
                            .get::<ComboBox>(id)
                            .is_some_and(|cb| cb.style == ComboBoxStyle::DropDownList);
                        let w = (a.ccl_native_new)(
                            kind::COMBO,
                            pw,
                            if list_only { 0 } else { kind::F_EDITABLE },
                        );
                        let e = (a.ccl_combo_line_edit)(w);
                        if !e.is_null() {
                            Self::register(e, id);
                        }
                        w
                    }
                    NativeKind::ProgressBar => {
                        let vertical = app.get::<ProgressBar>(id).is_some_and(|p| {
                            p.orientation == crate::extctrls::ProgressBarOrientation::Vertical
                        });
                        (a.ccl_native_new)(
                            kind::PROGRESS,
                            pw,
                            if vertical { kind::F_VERTICAL } else { 0 },
                        )
                    }
                    // Only the keyboard: a zero-sized surface.
                    NativeKind::Overlay => (a.ccl_surface_new)(pw, 0),
                    #[cfg(feature = "accessibility")]
                    _ if app.get::<crate::comctrls::ListView>(id).is_some() => {
                        (a.ccl_surface_new)(pw, kind::F_ACCESSIBLE_LIST)
                    }
                    _ => (a.ccl_surface_new)(pw, 0),
                };
                Self::register(w, id);
                n.outer = w;
                if !is_native_kind(kind) {
                    n.fixed = w;
                }
                let (cw, ch) = if kind == NativeKind::Overlay {
                    (1, 1)
                } else {
                    (r.width().max(1), r.height().max(1))
                };
                (a.ccl_widget_set_geometry)(w, r.left, r.top, cw, ch);
            }
        }
        let handle = NativeHandle(n.outer as u64);
        STATE.with(|s| s.borrow_mut().natives.insert(id, n));
        #[cfg(feature = "accessibility")]
        theme::mark_accessible(id);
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
        let a = api();
        if let Some(marks) = STATE.with(|s| s.borrow_mut().marks.remove(&id)) {
            for m in marks {
                unsafe { (a.ccl_widget_destroy)(m as P) };
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    s.mark_colors.remove(&m);
                    s.mark_placed.remove(&m);
                });
            }
        }
        // A widget that died with its parent is gone from the table already.
        let Some(n) = STATE.with(|s| s.borrow_mut().natives.remove(&id)) else {
            return;
        };
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.widget_ids.retain(|_, v| *v != id);
        });
        unsafe { (a.ccl_widget_destroy)(n.outer) };
    }

    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        let Some(c) = app.control(id) else { return };
        let Some(mut n) = native(id) else { return };
        #[cfg(feature = "accessibility")]
        if app.get::<crate::comctrls::ListView>(id).is_some() {
            theme::mark_accessible(id);
        }
        let a = api();
        let kind = n.kind;
        quietly(|| unsafe {
            if dirty.contains(Dirty::CONTENT) && n.top {
                self.rebuild_form_menu(app, id);
                n = native(id).unwrap_or(n.clone());
                if let Some(f) = app.form(id) {
                    let bs = f.form().border_style();
                    let resizable =
                        matches!(bs, FormBorderStyle::Sizeable | FormBorderStyle::SizeToolWin);
                    let tool = matches!(
                        bs,
                        FormBorderStyle::ToolWindow | FormBorderStyle::SizeToolWin
                    );
                    (a.ccl_window_set_flags)(
                        n.outer,
                        c_int::from(resizable),
                        c_int::from(bs != FormBorderStyle::None),
                        c_int::from(f.form().form_style() == FormStyle::StayOnTop),
                        c_int::from(tool),
                    );
                    if let Some(img) = f.form().icon().filter(|i| image_valid(i)) {
                        (a.ccl_window_set_icon)(
                            n.outer,
                            img.pixels.as_ptr(),
                            img.width,
                            img.height,
                        );
                    }
                }
            }
            if dirty.contains(Dirty::BOUNDS) {
                if n.top {
                    let b = c.ctl().bounds();
                    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
                    (a.ccl_window_get_frame)(n.outer, &mut x, &mut y, &mut w, &mut h);
                    let menu_h = (a.ccl_window_menubar_height)(n.outer);
                    let size_differs = (w, h) != (b.width(), b.height() + menu_h);
                    let moved = (x, y) != (b.left, b.top);
                    if size_differs || moved {
                        (a.ccl_window_set_frame)(
                            n.outer,
                            c_int::from(moved),
                            b.left,
                            b.top,
                            b.width().max(1),
                            (b.height() + menu_h).max(1),
                        );
                    }
                } else if kind != NativeKind::Overlay {
                    let r = Self::child_rect(app, id);
                    (a.ccl_widget_set_geometry)(
                        n.outer,
                        r.left,
                        r.top,
                        r.width().max(1),
                        r.height().max(1),
                    );
                }
            }
            if dirty.contains(Dirty::TEXT) {
                let t = cstr(c.ctl().text());
                match kind {
                    _ if n.top => (a.ccl_widget_set_text)(n.outer, t.as_ptr()),
                    NativeKind::Button
                    | NativeKind::CheckBox
                    | NativeKind::RadioButton
                    | NativeKind::Edit => (a.ccl_widget_set_text)(n.outer, t.as_ptr()),
                    _ => {}
                }
            }
            if dirty.contains(Dirty::ENABLED) {
                (a.ccl_widget_set_enabled)(n.outer, c_int::from(app.is_enabled(id)));
            }
            if dirty.contains(Dirty::CONTENT) {
                match kind {
                    NativeKind::CheckBox => {
                        let st = app
                            .get::<CheckBox>(id)
                            .map_or(CheckBoxState::Unchecked, |b| b.state());
                        (a.ccl_check_set)(
                            n.outer,
                            match st {
                                CheckBoxState::Checked => 1,
                                CheckBoxState::Grayed => 2,
                                _ => 0,
                            },
                        );
                    }
                    NativeKind::RadioButton => {
                        let on = app.get::<RadioButton>(id).is_some_and(|r| r.checked());
                        (a.ccl_radio_set)(n.outer, c_int::from(on));
                    }
                    NativeKind::ListBox => {
                        n = self.sync_list(app, id, n.clone());
                    }
                    NativeKind::ComboBox => {
                        if let Some(cb) = app.get::<ComboBox>(id) {
                            let items = cb.items().as_slice();
                            if n.list_items.as_slice() != items {
                                (a.ccl_combo_clear)(n.outer);
                                for item in items {
                                    let t = cstr(item);
                                    (a.ccl_combo_append)(n.outer, t.as_ptr());
                                }
                                n.list_items = Rc::new(items.to_vec());
                            }
                            if (a.ccl_combo_current)(n.outer) != cb.item_index() {
                                (a.ccl_combo_set_current)(n.outer, cb.item_index());
                            }
                            let text = if cb.item_index() < 0 {
                                cb.text().to_string()
                            } else {
                                items
                                    .get(cb.item_index() as usize)
                                    .cloned()
                                    .unwrap_or_default()
                            };
                            (a.ccl_combo_set_edit)(
                                n.outer,
                                cstr(&text).as_ptr(),
                                c_int::from(cb.read_only),
                                cb.max_length.max(0),
                                cstr(cb.text_hint()).as_ptr(),
                            );
                            if cb.sel_pending.replace(false) {
                                (a.ccl_combo_select_text)(
                                    n.outer,
                                    cb.sel_start() as c_int,
                                    cb.sel_length() as c_int,
                                );
                            }
                        }
                    }
                    NativeKind::ProgressBar => {
                        if let Some(p) = app.get::<ProgressBar>(id) {
                            let marquee = p.style == crate::extctrls::ProgressBarStyle::Marquee
                                && p.state != crate::extctrls::ProgressBarState::Paused;
                            (a.ccl_progress_set)(
                                n.outer,
                                p.min(),
                                p.max(),
                                p.position(),
                                c_int::from(marquee),
                            );
                        }
                    }
                    _ => {}
                }
            }
            if matches!(kind, NativeKind::Edit | NativeKind::Memo)
                && dirty.contains(Dirty::CONTENT | Dirty::PAINT)
            {
                self.sync_edit(app, id, &n);
            }
            if dirty.contains(Dirty::VISIBLE) {
                let visible = c.ctl().visible();
                if n.top {
                    if visible {
                        let st = app
                            .form(id)
                            .map_or(WindowState::Normal, |f| f.form().window_state());
                        (a.ccl_window_show)(
                            n.outer,
                            match st {
                                WindowState::Minimized => 1,
                                WindowState::Maximized => 2,
                                WindowState::FullScreen => 3,
                                WindowState::Normal => 0,
                            },
                        );
                    } else {
                        (a.ccl_window_hide)(n.outer);
                    }
                } else {
                    (a.ccl_widget_set_visible)(n.outer, c_int::from(visible));
                }
            }
            // Qt knows nothing of CCL's fonts: a native control takes the font CCL would paint with.
            if dirty.contains(Dirty::FONT) && is_native_kind(kind) {
                self.native_font(app, id, n.outer);
            }
            if dirty.contains(Dirty::PAINT | Dirty::COLOR | Dirty::FONT) && !is_native_kind(kind) {
                (a.ccl_widget_update)(if n.top { n.fixed } else { n.outer });
            }
            if dirty.contains(Dirty::ZORDER) {
                if n.top {
                    self.restack(app, id);
                } else if let Some(p) = c.ctl().parent() {
                    self.restack(app, p);
                }
            }
            if dirty.contains(Dirty::CURSOR) && !is_native_kind(kind) {
                let w = if n.top { n.fixed } else { n.outer };
                (a.ccl_widget_set_cursor)(w, keys::cursor_shape(c.ctl().cursor()).unwrap_or(-1));
                STATE.with(|s| s.borrow_mut().cursors.remove(&(w as usize)));
            }
        });
        STATE.with(|s| {
            if let Some(slot) = s.borrow_mut().natives.get_mut(&id) {
                slot.list_items = n.list_items;
            }
        });
    }

    fn set_overlay(&mut self, app: &App, overlay: ComponentId, marks: &[OverlayMark]) {
        let a = api();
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
        // A dashed line is its dashes.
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
        let mut changed = false;
        unsafe {
            while have.len() < marks.len() {
                changed = true;
                let w = (a.ccl_surface_new)(p.fixed, kind::F_MOUSE_TRANSPARENT);
                STATE.with(|s| s.borrow_mut().mark_placed.remove(&(w as usize)));
                have.push(w as usize);
            }
            for (i, w) in have.iter().enumerate() {
                let wp = *w as P;
                match marks.get(i) {
                    Some(m) => {
                        let r = m.rect.offset(b.left + origin.x, b.top + origin.y);
                        let before =
                            STATE.with(|s| s.borrow_mut().mark_colors.insert(*w, m.clone()));
                        let placed = (r.left, r.top, r.width().max(1), r.height().max(1));
                        let moved = STATE.with(|s| s.borrow_mut().mark_placed.insert(*w, placed))
                            != Some(placed);
                        if moved {
                            changed = true;
                            (a.ccl_widget_set_geometry)(wp, placed.0, placed.1, placed.2, placed.3);
                        }
                        (a.ccl_widget_set_visible)(wp, 1);
                        // An unchanged mark is not redrawn: this runs on every sync pass.
                        if before.as_ref() != Some(m) {
                            changed = true;
                            (a.ccl_widget_update)(wp);
                        }
                    }
                    None => (a.ccl_widget_set_visible)(wp, 0),
                }
            }
        }
        STATE.with(|s| s.borrow_mut().marks.insert(overlay, have));
        if changed {
            self.raise_marks(parent);
        }
    }

    fn show_hint(&mut self, app: &App, text: Option<&str>, form: ComponentId, pos: Point) {
        let a = api();
        let hint = STATE.with(|s| s.borrow().hint_window) as P;
        unsafe {
            let Some(text) = text else {
                if !hint.is_null() {
                    (a.ccl_widget_set_visible)(hint, 0);
                }
                return;
            };
            let hint = if hint.is_null() {
                let h = self.popup_window();
                STATE.with(|s| s.borrow_mut().hint_window = h as usize);
                h
            } else {
                hint
            };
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
            let (mut ox, mut oy) = (0, 0);
            (a.ccl_window_client_origin)(n.outer, &mut ox, &mut oy);
            let (w, h) = (size.cx + 10, size.cy + 6);
            let (mut x, mut y) = (ox + pos.x, oy + pos.y);
            // Beside the owner, never over it or the list it opens (see `crate::hintplace::place`).
            let areas = self.work_areas();
            if let Some(r) = areas
                .iter()
                .find(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                .or(areas.first())
            {
                let anchor = app.hint_anchor(pos).offset(ox, oy);
                let p = crate::hintplace::place(
                    &anchor,
                    Size::new(w, h),
                    *r,
                    crate::hintplace::GAP,
                    crate::hintplace::POINTER_HEIGHT,
                );
                (x, y) = (p.left, p.top);
            } else {
                y += 20;
            }
            (a.ccl_widget_set_geometry)(hint, x, y, w, h);
            (a.ccl_widget_set_visible)(hint, 1);
            (a.ccl_widget_update)(hint);
        }
    }

    fn client_origin(&self, _app: &App, id: ComponentId) -> Option<Point> {
        let n = native(id).filter(|n| !n.fixed.is_null())?;
        let (mut x, mut y) = (0, 0);
        unsafe { (api().ccl_widget_to_global)(n.fixed, 0, 0, &mut x, &mut y) };
        Some(Point::new(x, y))
    }

    fn show_drag_image(&mut self, _app: &App, image: Option<&Image>) {
        let a = api();
        let drag = STATE.with(|s| s.borrow().drag_window) as P;
        unsafe {
            let Some(image) = image else {
                if !drag.is_null() {
                    (a.ccl_widget_set_visible)(drag, 0);
                }
                STATE.with(|s| s.borrow_mut().drag_image = None);
                return;
            };
            let drag = if drag.is_null() {
                let d = self.popup_window();
                STATE.with(|s| s.borrow_mut().drag_window = d as usize);
                d
            } else {
                drag
            };
            let (mut x, mut y) = (0, 0);
            (a.ccl_cursor_pos)(&mut x, &mut y);
            STATE.with(|s| s.borrow_mut().drag_image = Some(image.clone()));
            (a.ccl_widget_set_geometry)(
                drag,
                x + 12,
                y + 16,
                image.width.max(1),
                image.height.max(1),
            );
            (a.ccl_widget_set_visible)(drag, 1);
            (a.ccl_widget_update)(drag);
        }
    }

    fn paint(&mut self, app: &App) {
        let _g = AppGuard::set(app);
        unsafe { (api().ccl_qt_process)() };
    }

    fn metrics(&self) -> &dyn TextMetrics {
        self.metrics.as_ref()
    }

    fn set_focus(&mut self, _app: &App, id: ComponentId) {
        if let Some(n) = native(id) {
            let w = if n.top { n.fixed } else { n.outer };
            unsafe { (api().ccl_widget_set_focus)(w) };
        }
    }

    fn begin_modal(&mut self, app: &App, form: ComponentId) {
        let w = Self::window_of(app, form);
        if w.is_null() {
            return;
        }
        let owner = app
            .main_form()
            .filter(|m| *m != form)
            .map_or(std::ptr::null_mut(), |m| Self::window_of(app, m));
        unsafe { (api().ccl_window_set_modal)(w, owner, 1) };
        self.modal.push(form);
    }

    fn end_modal(&mut self, app: &App, form: ComponentId) {
        let w = Self::window_of(app, form);
        if !w.is_null() {
            unsafe { (api().ccl_window_set_modal)(w, std::ptr::null_mut(), 0) };
        }
        self.modal.retain(|f| *f != form);
    }

    /// With the application at hand the box has the active form as its parent (XPLAT-10).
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
        let parent = with_app(Self::active_window).unwrap_or(std::ptr::null_mut());
        let icon = match dlg_type {
            MsgDlgType::Information => 0,
            MsgDlgType::Warning => 1,
            MsgDlgType::Error => 2,
            MsgDlgType::Confirmation => 3,
            MsgDlgType::Custom => 4,
        };
        let set: Vec<MsgDlgBtn> = buttons.iter().collect();
        let set = if set.is_empty() {
            vec![MsgDlgBtn::Ok]
        } else {
            set
        };
        let labels: Vec<std::ffi::CString> =
            set.iter().map(|b| cstr(theme::button_label(*b))).collect();
        let ptrs: Vec<*const std::ffi::c_char> = labels.iter().map(|l| l.as_ptr()).collect();
        let def = default
            .and_then(|d| set.iter().position(|b| *b == d))
            .map_or(-1, |i| i as c_int);
        let esc = theme::escape_index(&set) as c_int;
        let (t, m) = (cstr(caption), cstr(message));
        let r = unsafe {
            (api().ccl_msgbox)(
                parent,
                t.as_ptr(),
                m.as_ptr(),
                icon,
                ptrs.as_ptr(),
                ptrs.len() as c_int,
                def,
                esc,
            )
        };
        usize::try_from(r)
            .ok()
            .and_then(|i| set.get(i))
            .map_or(ModalResult::Cancel, |b| b.modal_result())
    }

    fn file_dialog(&mut self, app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        let _g = AppGuard::set(app);
        let parent = Self::active_window(app);
        let title = cstr(if params.title.is_empty() {
            if params.save { "Save" } else { "Open" }
        } else {
            &params.title
        });
        let dir = cstr(&params.initial_dir);
        let file = cstr(&params.file_name);
        let filters = cstr(&qt_filter(&params.filter));
        let mut index = params.filter_index.max(1) - 1;
        let r = unsafe {
            (api().ccl_file_dialog)(
                parent,
                c_int::from(params.save),
                c_int::from(params.multi_select && !params.save),
                title.as_ptr(),
                dir.as_ptr(),
                file.as_ptr(),
                filters.as_ptr(),
                &mut index,
                c_int::from(params.overwrite_prompt),
                c_int::from(params.must_exist),
            )
        };
        let text = unsafe { take_c(r) }?;
        let mut names: Vec<String> = text.lines().map(str::to_string).collect();
        if params.save
            && !params.default_ext.is_empty()
            && let Some(typed) = names.first().cloned()
            && std::path::Path::new(typed.as_str()).extension().is_none()
        {
            // Qt confirmed the name as typed, not the one with the extension (XPLAT-06).
            let replace = crate::widgetset::appended_name_needs_confirmation(
                &typed,
                &params.default_ext,
                params.overwrite_prompt,
                |n| std::path::Path::new(n).exists(),
            );
            names[0] = format!("{typed}.{}", params.default_ext.trim_start_matches('.'));
            if let Some(existing) = replace {
                let answer = self.prompt_user(
                    "Save",
                    &format!("{existing} already exists.\nDo you want to replace it?"),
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
        (!names.is_empty()).then_some(names)
    }

    fn color_dialog(&mut self, app: &App, initial: Color) -> Option<Color> {
        let _g = AppGuard::set(app);
        let mut out = 0u32;
        let ok = unsafe {
            (api().ccl_color_dialog)(Self::active_window(app), canvas::rgb_of(initial), &mut out)
        } != 0;
        ok.then(|| {
            let (r, g, b) = keys::unpack_rgb(out);
            Color::Rgb(r, g, b)
        })
    }

    fn select_directory(&mut self, app: &App, title: &str, initial: &str) -> Option<String> {
        let params = crate::folder_picker::FolderDialogParams::new(title, initial);
        self.select_folder(app, &params)?.into_iter().next()
    }

    /// QFileDialog (directories only) with a sidebar of home, desktop, documents, the application's places and the
    /// purpose's recent folders; the path can be typed in its name field.
    fn select_folder(
        &mut self,
        app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        let _g = AppGuard::set(app);
        let start = crate::folder_picker::start_folder(params).unwrap_or_default();
        let places: Vec<String> = crate::folder_picker::side_places(params)
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let (t, i, p) = (
            cstr(if params.title.is_empty() {
                "Select Folder"
            } else {
                &params.title
            }),
            cstr(&start.to_string_lossy()),
            cstr(&places.join("\n")),
        );
        unsafe {
            take_c((api().ccl_dir_dialog)(
                Self::active_window(app),
                t.as_ptr(),
                i.as_ptr(),
                p.as_ptr(),
            ))
        }
        .map(|d| vec![d])
    }

    fn clipboard_text(&mut self) -> Option<String> {
        Some(unsafe { take_c((api().ccl_clip_text)()) }.unwrap_or_default())
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        let t = cstr(text);
        unsafe { (api().ccl_clip_set_text)(t.as_ptr()) };
        true
    }

    fn clipboard_formats(&mut self) -> Option<Vec<String>> {
        Some(
            unsafe { take_c((api().ccl_clip_formats)()) }
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect(),
        )
    }

    fn clipboard_has(&mut self, format: &str) -> Option<bool> {
        self.clipboard_formats()
            .map(|f| f.iter().any(|x| x == format))
    }

    fn clipboard_get(&mut self, format: &str) -> Option<Vec<u8>> {
        let f = cstr(format);
        let mut len = 0 as c_int;
        unsafe {
            let p = (api().ccl_clip_get)(f.as_ptr(), &mut len);
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p, len.max(0) as usize).to_vec();
            (api().ccl_free)(p as P);
            Some(v)
        }
    }

    fn clipboard_set(&mut self, items: &[(String, Vec<u8>)]) -> bool {
        let names: Vec<std::ffi::CString> = items.iter().map(|(n, _)| cstr(n)).collect();
        let np: Vec<*const std::ffi::c_char> = names.iter().map(|n| n.as_ptr()).collect();
        let dp: Vec<*const u8> = items.iter().map(|(_, d)| d.as_ptr()).collect();
        let Ok(lens) = items
            .iter()
            .map(|(_, d)| c_int::try_from(d.len()))
            .collect::<Result<Vec<c_int>, _>>()
        else {
            return false;
        };
        let Ok(count) = c_int::try_from(items.len()) else {
            return false;
        };
        unsafe { (api().ccl_clip_set)(np.as_ptr(), dp.as_ptr(), lens.as_ptr(), count) };
        true
    }

    fn clipboard_sequence(&mut self) -> Option<u64> {
        Some(unsafe { (api().ccl_clip_sequence)() })
    }

    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let win = Self::window_of(app, form);
        let (mut x, mut y) = (pos.x, pos.y);
        if !win.is_null() {
            let (mut ox, mut oy) = (0, 0);
            unsafe { (api().ccl_window_client_origin)(win, &mut ox, &mut oy) };
            x += ox;
            y += oy;
        }
        self.show_popup_menu_at(app, menu, Point::new(x, y))
    }

    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let _g = AppGuard::set(app);
        let a = api();
        unsafe {
            let m = (a.ccl_menu_new)();
            Self::build_menu(app, menu, None, m);
            STATE.with(|s| s.borrow_mut().popup = true);
            let mut id = 0i64;
            let chosen = (a.ccl_menu_exec)(m, pos.x, pos.y, &mut id) != 0;
            STATE.with(|s| s.borrow_mut().popup = false);
            (a.ccl_menu_destroy)(m);
            chosen.then(|| ComponentId::from_bits(id as u64))
        }
    }

    fn close_popup_menu(&mut self) {
        unsafe { (api().ccl_menu_close_active)() };
    }

    fn tray_icon(
        &mut self,
        _app: &App,
        id: ComponentId,
        state: Option<&crate::trayicon::TrayIconState>,
    ) {
        let a = api();
        unsafe {
            let Some(state) = state else {
                if let Some(icon) = self.tray_icons.remove(&id) {
                    STATE.with(|s| s.borrow_mut().trays.remove(&(icon as usize)));
                    (a.ccl_tray_destroy)(icon);
                }
                return;
            };
            if (a.ccl_tray_available)() == 0 {
                return;
            }
            let icon = *self.tray_icons.entry(id).or_insert_with(|| {
                let i = (a.ccl_tray_new)();
                STATE.with(|s| s.borrow_mut().trays.insert(i as usize, id));
                i
            });
            let tip = cstr(&state.hint);
            let (px, w, h) = state
                .icon
                .as_ref()
                .filter(|i| image_valid(i))
                .map_or((std::ptr::null(), 0, 0), |i| {
                    (i.pixels.as_ptr(), i.width, i.height)
                });
            (a.ccl_tray_set)(icon, px, w, h, tip.as_ptr(), 1);
        }
    }

    fn tray_balloon(
        &mut self,
        _app: &App,
        id: ComponentId,
        title: &str,
        text: &str,
        flags: crate::trayicon::BalloonFlags,
        timeout_ms: u32,
    ) {
        use crate::trayicon::BalloonFlags as B;
        if let Some(icon) = self.tray_icons.get(&id) {
            let (t, x) = (cstr(title), cstr(text));
            let ic = match flags {
                B::Info => 1,
                B::Warning => 2,
                B::Error => 3,
                _ => 0,
            };
            unsafe {
                (api().ccl_tray_message)(
                    *icon,
                    t.as_ptr(),
                    x.as_ptr(),
                    ic,
                    timeout_ms.min(i32::MAX as u32) as c_int,
                )
            };
        }
    }

    fn native_window(&self, id: ComponentId) -> Option<usize> {
        native(id).map(|n| unsafe { (api().ccl_widget_win_id)(n.outer) } as usize)
    }

    #[cfg(feature = "accessibility")]
    fn notify_accessibility(
        &mut self,
        _app: &App,
        id: ComponentId,
        _event: &crate::access::AccessibilityEvent,
    ) {
        theme::mark_accessible(id);
    }

    #[cfg(feature = "i18n")]
    fn set_bidi_mode(&mut self, _app: &App, id: ComponentId, mode: crate::ctlext::BiDiMode) {
        if let Some(n) = native(id) {
            unsafe {
                (api().ccl_widget_set_rtl)(
                    n.outer,
                    c_int::from(mode != crate::ctlext::BiDiMode::LeftToRight),
                )
            };
        }
    }

    fn set_screen_cursor(&mut self, _app: &App, cursor: Option<Cursor>) {
        let shape = cursor.map_or(-1, |c| keys::cursor_shape(c).unwrap_or(0));
        unsafe { (api().ccl_override_cursor)(shape) };
    }

    fn set_cursor_image(&mut self, cursor: Cursor, image: Option<&Image>, hot_spot: Point) {
        let Some(shape) = keys::cursor_shape(cursor).filter(|s| *s >= 100) else {
            return;
        };
        let (px, w, h) = image
            .filter(|i| image_valid(i))
            .map_or((std::ptr::null(), 0, 0), |i| {
                (i.pixels.as_ptr(), i.width, i.height)
            });
        unsafe { (api().ccl_cursor_custom)(shape, px, w, h, hot_spot.x, hot_spot.y) };
    }

    fn cursor_pos(&self) -> Option<Point> {
        let (mut x, mut y) = (0, 0);
        unsafe { (api().ccl_cursor_pos)(&mut x, &mut y) };
        Some(Point::new(x, y))
    }

    fn set_cursor_pos(&mut self, p: Point) -> bool {
        unsafe { (api().ccl_set_cursor_pos)(p.x, p.y) };
        true
    }

    fn key_pressed(&self, key: VirtualKey) -> Option<bool> {
        let (mods, buttons) = unsafe {
            (
                (api().ccl_keyboard_modifiers)(),
                (api().ccl_mouse_buttons)(),
            )
        };
        match key.0 {
            0x10 => Some(mods & keys::MOD_SHIFT != 0),
            0x11 => Some(mods & keys::MOD_CTRL != 0),
            0x12 => Some(mods & keys::MOD_ALT != 0),
            0x5B => Some(mods & keys::MOD_META != 0),
            0x01 => Some(buttons & keys::BTN_LEFT != 0),
            0x02 => Some(buttons & keys::BTN_RIGHT != 0),
            0x04 => Some(buttons & keys::BTN_MIDDLE != 0),
            _ => None,
        }
    }

    fn font_names(&self) -> Vec<String> {
        let mut v: Vec<String> = unsafe { take_c((api().ccl_font_families)()) }
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        v.sort();
        v.dedup();
        v
    }

    fn system_metric(&self, metric: crate::utils::SystemMetric) -> Option<i32> {
        theme::system_metric(metric)
    }

    fn bring_to_front(&mut self, app: &App, form: ComponentId) {
        let w = Self::window_of(app, form);
        if !w.is_null() {
            unsafe { (api().ccl_window_to_front)(w) };
        }
    }

    fn set_app_icon(&mut self, _app: &App, icon: Option<&Image>) {
        let (px, w, h) = icon
            .filter(|i| image_valid(i))
            .map_or((std::ptr::null(), 0, 0), |i| {
                (i.pixels.as_ptr(), i.width, i.height)
            });
        unsafe { (api().ccl_app_set_icon)(px, w, h) };
    }

    // Theme settings: delegations to `theme`.
    fn dark_mode(&self) -> Option<bool> {
        theme::dark_mode()
    }
    fn accent_color(&self) -> Option<Color> {
        theme::accent_color()
    }

    // Edits.
    fn edit_command(&mut self, _app: &App, id: ComponentId, cmd: EditCommand) -> Option<bool> {
        let n = native(id).filter(|n| matches!(n.kind, NativeKind::Edit | NativeKind::Memo))?;
        let code = match cmd {
            EditCommand::Cut => 0,
            EditCommand::Copy => 1,
            EditCommand::Paste => 2,
            EditCommand::Delete => 3,
            EditCommand::SelectAll => 4,
            // The control's own model keeps the history.
            EditCommand::Undo | EditCommand::Redo => return None,
        };
        let (mut s, mut e) = (0, 0);
        unsafe { (api().ccl_edit_get_selection)(n.outer, &mut s, &mut e) };
        if matches!(
            cmd,
            EditCommand::Copy | EditCommand::Cut | EditCommand::Delete
        ) && s == e
        {
            return Some(false);
        }
        Some(unsafe { (api().ccl_edit_command)(n.outer, code) } != 0)
    }

    fn edit_selection(&mut self, _app: &App, id: ComponentId) -> Option<(usize, usize)> {
        let n = native(id).filter(|n| matches!(n.kind, NativeKind::Edit | NativeKind::Memo))?;
        let (mut s, mut e) = (0, 0);
        unsafe { (api().ccl_edit_get_selection)(n.outer, &mut s, &mut e) };
        let (a, b) = (s.min(e).max(0) as usize, s.max(e).max(0) as usize);
        Some((a, b - a))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
