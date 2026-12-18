//! The Win32 widgetset: real windows, native common controls, GDI painting
//! for custom-drawn controls, native menus and common dialogs.
//!
//! Mapping, in LCL terms:
//!
//! * forms → a registered `CCLForm` class (top level) or a `CCLCtrl` child
//!   when a form is embedded in another control (the designer does this);
//! * `NativeKind::Button/CheckBox/RadioButton/Edit/Memo/ListBox/ComboBox/
//!   ProgressBar` → the matching Windows class, subclassed so that focus and
//!   navigation keys reach the application;
//! * everything else (`Panel`, `GroupBox`, `Label`, `StringGrid`, custom
//!   controls) → a `CCLCtrl` window whose `WM_PAINT` calls
//!   `Control::paint` on a GDI canvas.
//!
//! Window procedures are free functions, so the component registry is made
//! reachable through a thread-local pointer that is only set while the
//! application is inside `poll_events`/`wait_event`/`paint` (where it holds
//! `&App`), and native events are queued in a thread-local list that
//! `poll_events` drains.

//!
//! The process is DPI aware: CCL works in logical (96 DPI) pixels and this
//! module maps them to device pixels wherever a coordinate crosses into
//! Windows (window rectangles, mouse positions, popups), see `GdiMetrics`.

#![allow(clippy::missing_safety_doc)]

pub mod canvas;
pub mod ffi;
mod tray;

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
// package E (buttons, indicators):
mod indicators;
// package F (framework):
mod shell;
// package G (data):
// package H (dialogs, services):
mod dialogs;
mod folderdlg;
mod ime;
mod modal;
// .NET gap hooks (N0):
#[cfg(feature = "taskbar")]
pub(crate) mod taskbar;
// N7 (screen readers):
#[cfg(feature = "accessibility")]
mod access;
// N9 (right to left):
#[cfg(feature = "i18n")]
mod bidi;
// W2-S + N4 (styles, dark mode, theme settings):
pub(crate) mod theme;
// Page transitions (overlay windows animating captured pages):
#[cfg(feature = "animation")]
pub mod transition;
// Modern window chrome (backdrops, title bar, corners, frame colors):
pub mod chrome;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use self::canvas::{GdiCanvas, GdiMetrics, colorref};
use self::ffi::*;
use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, MarkStyle, NativeHandle, NativeKind, OverlayMark};
use crate::extctrls::ProgressBar;
use crate::graphics::{Canvas, Image, TextMetrics};
use crate::messages::{Message, ScrollArgs, ScrollCode, UserArgs};
use crate::stdctrls::{
    CheckBox, CheckBoxState, ComboBox, ComboBoxStyle, Edit, ListBox, Memo, RadioButton, ScrollStyle,
};
use crate::types::*;
use crate::widgetset::{
    BarResize, FileDialogParams, InputEvent, ScreenInfo, Widgetset, bar_resize, is_menu_bar_hit,
    is_snapped, swallow_keymenu,
};
use crate::widgetsets::overlay_geom;

#[derive(Default)]
struct WinState {
    hwnd_to_id: HashMap<usize, ComponentId>,
    id_to_hwnd: HashMap<ComponentId, usize>,
    forms: HashMap<ComponentId, bool>, // id -> top-level
    events: Vec<InputEvent>,
    menu_ids: HashMap<u32, ComponentId>,
    brushes: HashMap<u32, usize>,
    needs_paint: Vec<ComponentId>,
    /// Text metrics and the logical/device mapping, one per DPI in use
    /// (kept: native controls hold their fonts).
    metrics: Vec<Rc<GdiMetrics>>,
    /// The DPI screen coordinates are mapped at: the last active form's
    /// (0: the system's).
    screen_dpi: i32,
    /// What each overlay mark window paints.
    mark_paint: HashMap<usize, MarkPaint>,
    /// Text of the hint window.
    hint_text: String,
    /// The DPI the hint window was sized at (its form's).
    hint_dpi: i32,
    /// The first half of a UTF-16 surrogate pair received by `WM_CHAR`.
    high_surrogate: Option<u16>,
    /// Whether each native combo box's list is dropped down, as last
    /// reported by `CBN_DROPDOWN` / `CBN_CLOSEUP` or set by a sync.
    dropped: HashMap<ComponentId, bool>,
}

/// What an overlay mark window paints: its color, and a label's text,
/// text color and point size.
#[derive(Clone, Default)]
struct MarkPaint {
    color: COLORREF,
    label: Option<(Vec<u16>, COLORREF, i32)>,
}

thread_local! {
    static STATE: RefCell<WinState> = RefCell::new(WinState::default());
    static APP: Cell<*const App> = const { Cell::new(std::ptr::null()) };
    /// The native control a `WM_MOUSEWHEEL` is being sent to, so the wheel
    /// it passes back to its parent is not sent to it again.
    static WHEEL_SENT_TO: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

fn with_app<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    let p = APP.with(|a| a.get());
    if p.is_null() {
        None
    } else {
        // SAFETY: the pointer is set only for the duration of a call that
        // holds `&App`, on this thread, and cleared before it returns.
        Some(f(unsafe { &*p }))
    }
}

/// Makes `&App` reachable from the window procedures while it lives; the
/// pointer it replaced (a nested call's caller's) comes back after.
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

/// A window `hwnd` is going away (`WM_NCDESTROY`): CCL forgets it at once,
/// so a later lookup never finds a dead window, nor another window that
/// Windows gives the same handle.
fn forget_window(hwnd: HWND) {
    STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else {
            return;
        };
        if let Some(id) = s.hwnd_to_id.remove(&(hwnd as usize))
            && s.id_to_hwnd.get(&id) == Some(&(hwnd as usize))
        {
            s.id_to_hwnd.remove(&id);
        }
        s.mark_paint.remove(&(hwnd as usize));
    });
    #[cfg(feature = "accessibility")]
    access::destroyed(hwnd);
}

/// What a window procedure answers for CCL after a panic, or when it is
/// nested too deeply: the default procedure, except that it never destroys
/// a window behind the application's back (`WM_CLOSE`).
unsafe fn default_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

fn id_of(hwnd: HWND) -> Option<ComponentId> {
    STATE.with(|s| s.borrow().hwnd_to_id.get(&(hwnd as usize)).copied())
}
fn hwnd_of(id: ComponentId) -> Option<HWND> {
    STATE.with(|s| s.borrow().id_to_hwnd.get(&id).map(|h| *h as HWND))
}
fn push(ev: InputEvent) {
    STATE.with(|s| s.borrow_mut().events.push(ev));
}
/// The metrics at `dpi` (0: the system DPI).
fn metrics_at(dpi: i32) -> Rc<GdiMetrics> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let dpi = if dpi > 0 {
            dpi
        } else {
            s.metrics.first().map_or(0, |m| m.dpi)
        };
        if let Some(m) = s.metrics.iter().find(|m| m.dpi == dpi || dpi == 0) {
            return m.clone();
        }
        let m = Rc::new(GdiMetrics::with_dpi(dpi));
        s.metrics.push(m.clone());
        m
    })
}

/// The metrics for screen coordinates (popups, the mouse pointer, the
/// monitors, a new form): at the DPI of the last active form, so they
/// agree with its position.  CCL coordinates are logical (see
/// [`crate::dpi`]).
#[inline(never)]
fn metrics() -> Rc<GdiMetrics> {
    metrics_at(STATE.with(|s| s.borrow().screen_dpi))
}

/// The metrics of `hwnd`'s monitor (`PerMonitorV2`: every form at its
/// own DPI; a child window has its form's).
#[inline(never)]
fn metrics_for(hwnd: HWND) -> Rc<GdiMetrics> {
    let dpi = if hwnd.is_null() {
        0
    } else {
        (unsafe { GetDpiForWindow(hwnd) }) as i32
    };
    if dpi > 0 { metrics_at(dpi) } else { metrics() }
}

/// A logical coordinate in device pixels (screen coordinates).
fn dev(v: i32) -> i32 {
    metrics().dev(v)
}

fn shift_state() -> ShiftState {
    let mut s = ShiftState::empty();
    unsafe {
        if GetKeyState(VK_SHIFT) < 0 {
            s.include(ShiftKey::Shift);
        }
        if GetKeyState(VK_CONTROL) < 0 {
            s.include(ShiftKey::Ctrl);
        }
        if GetKeyState(VK_MENU) < 0 {
            s.include(ShiftKey::Alt);
        }
        if GetKeyState(VK_LWIN) < 0 || GetKeyState(VK_RWIN) < 0 {
            s.include(ShiftKey::Meta);
        }
    }
    s
}

/// WIN32-07: the suggested file name made fit for the file dialog, which
/// refuses to open on an invalid one: `/` becomes `\`, `< > " | ? *` and
/// control characters go, and `:` stays only as the drive colon (index 1).
fn dialog_initial_name(s: &str) -> String {
    s.chars()
        .enumerate()
        .filter_map(|(i, c)| match c {
            '/' => Some('\\'),
            '<' | '>' | '"' | '|' | '?' | '*' => None,
            ':' if i != 1 => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// WIN32-09: the `MB_*` button flags (with the default button) of a button
/// set the native message box can show exactly, `None` for any other set.
fn mb_flags(buttons: MsgDlgButtons, default: Option<MsgDlgBtn>) -> Option<u32> {
    use MsgDlgBtn::*;
    let set: Vec<MsgDlgBtn> = buttons.iter().collect();
    let is = |want: &[MsgDlgBtn]| set.len() == want.len() && want.iter().all(|b| set.contains(b));
    // The buttons in the order the box shows them.
    let (base, order): (u32, &[MsgDlgBtn]) = if is(&[Ok]) || set.is_empty() {
        (MB_OK, &[Ok])
    } else if is(&[Ok, Cancel]) {
        (MB_OKCANCEL, &[Ok, Cancel])
    } else if is(&[Yes, No]) {
        (MB_YESNO, &[Yes, No])
    } else if is(&[Yes, No, Cancel]) {
        (MB_YESNOCANCEL, &[Yes, No, Cancel])
    } else if is(&[Retry, Cancel]) {
        (MB_RETRYCANCEL, &[Retry, Cancel])
    } else if is(&[Abort, Retry, Ignore]) {
        (MB_ABORTRETRYIGNORE, &[Abort, Retry, Ignore])
    } else {
        return None;
    };
    let def = match default.and_then(|d| order.iter().position(|b| *b == d)) {
        Some(1) => MB_DEFBUTTON2,
        Some(2) => MB_DEFBUTTON3,
        _ => 0,
    };
    Some(base | def)
}

/// WIN32-05: the form that owns modal form `form`: the previously active
/// form, else the previous modal form, else the main form; never `form`.
fn modal_owner<T: PartialEq + Copy>(
    form: T,
    active: Option<T>,
    previous_modal: Option<T>,
    main: Option<T>,
) -> Option<T> {
    [active, previous_modal, main]
        .into_iter()
        .flatten()
        .find(|f| *f != form)
}

/// WIN32-02: whether a key press is AltGr typing a character: right Alt
/// with the left Ctrl Windows adds for it, and a printable `WM_CHAR` already
/// queued for it.  On layouts without AltGr no `WM_CHAR` follows Ctrl+Alt,
/// so real Ctrl+Alt shortcuts stay shortcuts.
fn altgr_decision(rmenu: bool, lctrl: bool, pending_char: Option<u32>) -> bool {
    rmenu && lctrl && pending_char.is_some_and(|c| c >= 0x20)
}

/// [`altgr_decision`] for the `WM_KEYDOWN` being handled by `hwnd`:
/// `pump` runs `TranslateMessage` before dispatching, so the `WM_CHAR` of
/// this key is already in the queue.
unsafe fn altgr_types_char(hwnd: HWND) -> bool {
    unsafe {
        let rmenu = GetKeyState(VK_RMENU) < 0;
        let lctrl = GetKeyState(VK_LCONTROL) < 0;
        if !(rmenu && lctrl) {
            return false;
        }
        let mut msg: MSG = std::mem::zeroed();
        let pending = (PeekMessageW(&mut msg, hwnd, WM_CHAR, WM_CHAR, PM_NOREMOVE) != 0)
            .then_some(msg.wParam as u32);
        altgr_decision(rmenu, lctrl, pending)
    }
}

/// The modifiers of a key press: `shift_state` without the Ctrl+Alt that
/// AltGr typing reports.
unsafe fn key_shift_state(hwnd: HWND) -> ShiftState {
    let mut shift = shift_state();
    if unsafe { altgr_types_char(hwnd) } {
        shift.exclude(ShiftKey::Ctrl);
        shift.exclude(ShiftKey::Alt);
    }
    shift
}

/// The top-level CCL form window that contains `hwnd`, and `p` (device
/// pixels in `hwnd`) translated to its client coordinates in logical pixels.
/// (An embedded form, like the one in the
/// designer, is not a stop: the application hit-tests from the top, so an
/// overlay above the embedded form gets the mouse.)
fn form_relative(hwnd: HWND, p: Point) -> Option<(ComponentId, Point)> {
    let mut cur = hwnd;
    let mut pt = POINT { x: p.x, y: p.y };
    for _ in 0..64 {
        if let Some(id) = id_of(cur) {
            let is_form = STATE.with(|s| s.borrow().forms.get(&id).copied().unwrap_or(false));
            if is_form {
                unsafe {
                    MapWindowPoints(hwnd, cur, &mut pt, 1);
                }
                let m = metrics_for(cur);
                return Some((id, Point::new(m.logical(pt.x), m.logical(pt.y))));
            }
        }
        let parent = unsafe { GetParent(cur) };
        if parent.is_null() {
            return None;
        }
        cur = parent;
    }
    None
}

fn window_text(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; n as usize + 1];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), n + 1);
        from_wide(&buf)
    }
}

fn brush_for(color: COLORREF) -> HBRUSH {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        *s.brushes
            .entry(color)
            .or_insert_with(|| unsafe { CreateSolidBrush(color) as usize }) as HBRUSH
    })
}

fn mouse_button(msg: UINT) -> MouseButton {
    match msg {
        WM_RBUTTONDOWN | WM_RBUTTONUP => MouseButton::Right,
        WM_MBUTTONDOWN | WM_MBUTTONUP => MouseButton::Middle,
        _ => MouseButton::Left,
    }
}

thread_local! {
    /// WIN32-13: the mouse buttons currently held (bit 1 left, 2 right, 4 middle)
    /// and the last position seen with one down, to end a drag when capture is lost.
    static BUTTONS_DOWN: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static LAST_DOWN_POS: std::cell::Cell<LPARAM> = const { std::cell::Cell::new(0) };
}

fn button_bit(msg: UINT) -> u8 {
    match mouse_button(msg) {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        _ => 4,
    }
}

/// `ReleaseCapture` only when the last held button is up (WIN32-13).
fn release_capture_if_idle() {
    if BUTTONS_DOWN.with(|b| b.get()) == 0 {
        unsafe { ReleaseCapture() };
    }
}

/// `WM_CAPTURECHANGED` to another window while buttons are held: the
/// button-up goes elsewhere, so end the press ourselves (WIN32-13).
fn capture_lost(hwnd: HWND, new_capture: LPARAM) {
    if new_capture == hwnd as LPARAM {
        return;
    }
    let held = BUTTONS_DOWN.with(|b| b.replace(0));
    let l = LAST_DOWN_POS.with(|p| p.get());
    for (bit, up) in [(1, WM_LBUTTONUP), (2, WM_RBUTTONUP), (4, WM_MBUTTONUP)] {
        if held & bit != 0 {
            push_mouse(hwnd, up, l, false);
        }
    }
}

fn push_mouse(hwnd: HWND, msg: UINT, l: LPARAM, down: bool) {
    if down {
        BUTTONS_DOWN.with(|b| b.set(b.get() | button_bit(msg)));
        LAST_DOWN_POS.with(|p| p.set(l));
    } else {
        BUTTONS_DOWN.with(|b| b.set(b.get() & !button_bit(msg)));
    }
    let p = Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l));
    if let Some((form, pos)) = form_relative(hwnd, p) {
        let button = mouse_button(msg);
        let shift = shift_state();
        push(if down {
            InputEvent::MouseDown {
                form,
                button,
                shift,
                pos,
            }
        } else {
            InputEvent::MouseUp {
                form,
                button,
                shift,
                pos,
            }
        });
    }
}

/// Puts the application's palette back after a control painted
/// (`ccl::styles`: per-control palettes).
struct EndPaintGuard;
impl Drop for EndPaintGuard {
    fn drop(&mut self) {
        crate::styles::end_paint();
    }
}

/// `EndPaint` for a `BeginPaint`, also when the paint panics (else the
/// window stays invalid and asks again at once, forever).
struct PaintScope {
    hwnd: HWND,
    ps: PAINTSTRUCT,
}
impl Drop for PaintScope {
    fn drop(&mut self) {
        unsafe {
            EndPaint(self.hwnd, &self.ps);
        }
    }
}

fn paint_control(hwnd: HWND, id: ComponentId) {
    if let Some(h) = chrome::HOOKS.get()
        && (h.paint)(hwnd, id)
    {
        return;
    }
    let mut scope = PaintScope {
        hwnd,
        ps: unsafe { std::mem::zeroed() },
    };
    let hdc = unsafe { BeginPaint(hwnd, &mut scope.ps) };
    if hdc.is_null() {
        return;
    }
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    let (w, h) = (rc.right.max(1), rc.bottom.max(1));
    // Only what is invalid and not covered by children (`WS_CLIPCHILDREN`)
    // reaches the screen: a container under its children paints nothing,
    // and the bitmap is no larger than the part shown.
    let mut clip = RECT::default();
    if unsafe { GetClipBox(hdc, &mut clip) } == NULLREGION
        || clip.right <= clip.left
        || clip.bottom <= clip.top
    {
        return;
    }
    let (cw, ch) = (clip.right - clip.left, clip.bottom - clip.top);
    // Paint into a memory bitmap and copy it in one go, so the background
    // fill never shows on its own (no flicker).  Its origin is moved so the
    // control paints in its own coordinates, and it is clipped like the
    // window: covered pixels are not drawn at all.
    let buf = BackBuffer::take(hdc, cw, ch);
    // Out of GDI memory: the DC holds only its 1x1 default bitmap, whose
    // blit would show garbage. Leave the screen alone (dropping the buffer
    // frees what was made) and paint again later.
    if !buf.usable() {
        drop(buf);
        STATE.with(|s| s.borrow_mut().needs_paint.push(id));
        return;
    }
    let mem = buf.dc;
    unsafe {
        SetViewportOrgEx(mem, -clip.left, -clip.top, std::ptr::null_mut());
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if GetRandomRgn(hdc, rgn, SYSRGN) == 1 {
            let mut pt = POINT { x: 0, y: 0 };
            ClientToScreen(hwnd, &mut pt);
            OffsetRgn(rgn, -pt.x - clip.left, -pt.y - clip.top);
            SelectClipRgn(mem, rgn);
        }
        DeleteObject(rgn);
    }
    let painted = with_app(|app| {
        let _end = EndPaintGuard;
        if let (Some(c), Some(info)) = (app.control(id), app.paint_info(id)) {
            let m = metrics_for(hwnd);
            // SAFETY: `mem` is a valid memory DC until DeleteDC below.
            let mut canvas = unsafe { GdiCanvas::new(mem, &m) };
            canvas.fill_rect(
                Rect::new(0, 0, m.logical_len(w), m.logical_len(h)),
                info.color,
            );
            c.paint_with_app(app, &mut canvas, &info);
            true
        } else {
            false
        }
    });
    unsafe {
        if painted == Some(true) {
            BitBlt(
                hdc, clip.left, clip.top, cw, ch, mem, clip.left, clip.top, SRCCOPY,
            );
        }
        SelectClipRgn(mem, std::ptr::null_mut());
        SetViewportOrgEx(mem, 0, 0, std::ptr::null_mut());
    }
    buf.give_back();
    // Not painted: the application is out of reach, or the control is taken
    // (its own mouse handler is running and a sync inside it pumps the
    // paint).  BeginPaint already validated the area, so paint it again
    // once the control is back, or its old pixels stay as trails.
    if painted != Some(true) {
        STATE.with(|s| s.borrow_mut().needs_paint.push(id));
    }
}

/// The memory bitmap controls paint into, kept between paints (making
/// one the size of a window each time costs more than the painting).
struct BackBuffer {
    dc: HDC,
    bmp: HGDIOBJ,
    old: HGDIOBJ,
    size: (i32, i32),
}

thread_local! {
    static BACK_BUFFER: RefCell<Option<BackBuffer>> = const { RefCell::new(None) };
}

impl BackBuffer {
    /// The kept buffer when it is free and large enough, else a new one
    /// (it grows, never shrinks).
    fn take(hdc: HDC, w: i32, h: i32) -> BackBuffer {
        let kept = BACK_BUFFER.with(|b| b.borrow_mut().take());
        match kept {
            Some(b) if b.size.0 >= w && b.size.1 >= h => b,
            kept => {
                let size = kept
                    .as_ref()
                    .map_or((w, h), |b| (b.size.0.max(w), b.size.1.max(h)));
                drop(kept);
                unsafe {
                    let dc = CreateCompatibleDC(hdc);
                    let bmp = CreateCompatibleBitmap(hdc, size.0, size.1);
                    let old = if bmp.is_null() {
                        std::ptr::null_mut()
                    } else {
                        SelectObject(dc, bmp)
                    };
                    // Out of GDI memory: this paint draws nothing, and the
                    // next one tries again (size 0 is never large enough).
                    let size = if bmp.is_null() || dc.is_null() {
                        (0, 0)
                    } else {
                        size
                    };
                    BackBuffer { dc, bmp, old, size }
                }
            }
        }
    }
    /// Whether the bitmap was made (false when out of GDI memory).
    fn usable(&self) -> bool {
        !self.dc.is_null() && !self.bmp.is_null()
    }
    /// Kept for the next paint (a paint inside a paint made its own).
    fn give_back(self) {
        BACK_BUFFER.with(|b| {
            let mut b = b.borrow_mut();
            if b.is_none() {
                *b = Some(self);
            }
        });
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

fn cursor_handle(c: Cursor) -> Option<HCURSOR> {
    let idc = match c {
        Cursor::Default => return None,
        Cursor::Arrow | Cursor::Drag => IDC_ARROW,
        Cursor::Cross => IDC_CROSS,
        Cursor::IBeam => IDC_IBEAM,
        Cursor::HourGlass => IDC_WAIT,
        Cursor::HandPoint => IDC_HAND,
        Cursor::No => IDC_NO,
        Cursor::SizeAll => IDC_SIZEALL,
        Cursor::SizeNESW => IDC_SIZENESW,
        Cursor::SizeNS | Cursor::VSplit => IDC_SIZENS,
        Cursor::SizeNWSE => IDC_SIZENWSE,
        Cursor::SizeWE | Cursor::HSplit => IDC_SIZEWE,
        _ => return shell::cursor_handle(c),
    };
    Some(unsafe { LoadCursorW(std::ptr::null_mut(), idc as *const u16) })
}

// Keyboard cues (`WM_CHANGEUISTATE`): see `crate::visuals`.
const WM_CHANGEUISTATE: UINT = 0x0127;
const WM_UPDATEUISTATE: UINT = 0x0128;
const WM_QUERYUISTATE: UINT = 0x0129;
const UIS_CLEAR: usize = 2;
const UIS_INITIALIZE: usize = 3;
const UISF_HIDEFOCUS: usize = 1;

fn make_wparam(lo: usize, hi: usize) -> WPARAM {
    ((hi & 0xFFFF) << 16 | (lo & 0xFFFF)) as WPARAM
}

/// The nearest window at or above `hwnd` that belongs to a CCL control.
fn ccl_window_at(mut hwnd: HWND) -> Option<(ComponentId, HWND)> {
    for _ in 0..64 {
        if hwnd.is_null() {
            return None;
        }
        if let Some(id) = id_of(hwnd) {
            return Some((id, hwnd));
        }
        hwnd = unsafe { GetParent(hwnd) };
    }
    None
}

/// `WM_MOUSELEAVE`: tell the application where the mouse went, so hover
/// state (tool buttons, tabs, the designer) is cleared or moves on.
fn mouse_left(hwnd: HWND) {
    let Some((form, _)) = form_relative(hwnd, Point::new(0, 0)) else {
        return;
    };
    let mut pt = POINT::default();
    unsafe {
        GetCursorPos(&mut pt);
    }
    let under = unsafe { WindowFromPoint(pt) };
    if !under.is_null() && form_relative(under, Point::new(0, 0)).map(|f| f.0) == Some(form) {
        let mut cp = pt;
        unsafe {
            ScreenToClient(under, &mut cp);
        }
        if let Some((f, pos)) = form_relative(under, Point::new(cp.x, cp.y)) {
            push(InputEvent::MouseMove {
                form: f,
                shift: shift_state(),
                pos,
            });
        }
    } else {
        push(InputEvent::MouseMove {
            form,
            shift: shift_state(),
            pos: Point::new(-100_000, -100_000),
        });
    }
}

/// Whether the control behind `id` is being designed (`csDesigning`): its
/// window must not react to the mouse, the designer surface above it does.
fn is_designing(id: ComponentId) -> bool {
    with_app(|app| {
        // A part owned by a designed control (a spin edit's edit) is
        // designed too.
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

/// The cursor of the control the application sees under the mouse (or the
/// one capturing it), so overlays like the designer decide the shape.
fn logical_cursor(hwnd: HWND) -> Option<HCURSOR> {
    let mut pt = POINT::default();
    unsafe {
        GetCursorPos(&mut pt);
        ScreenToClient(hwnd, &mut pt);
    }
    let (form, pos) = form_relative(hwnd, Point::new(pt.x, pt.y))?;
    let cursor = with_app(|app| {
        let target = match app.screen.capture {
            Some(c) if app.exists(c) => Some(c),
            _ => app.control_at_pos(form, pos).map(|(c, _)| c),
        }?;
        app.control(target).map(|c| c.ctl().cursor())
    })
    .flatten()?;
    cursor_handle(cursor)
}

unsafe extern "system" fn mark_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    crate::fault::callback(
        || unsafe { DefWindowProcW(hwnd, msg, w, l) },
        || unsafe { mark_message(hwnd, msg, w, l) },
    )
}

unsafe fn mark_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCDESTROY => {
                forget_window(hwnd);
                DefWindowProcW(hwnd, msg, w, l)
            }
            // Marks never take the mouse; it goes to the window below.
            WM_NCHITTEST => HTTRANSPARENT,
            WM_ERASEBKGND => {
                let paint = STATE
                    .with(|s| s.borrow().mark_paint.get(&(hwnd as usize)).cloned())
                    .unwrap_or_default();
                let hdc = w as HDC;
                let mut rc = RECT::default();
                GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, brush_for(paint.color));
                if let Some((text, color, size)) = &paint.label {
                    // The UI font, regular, at the window's DPI (ClearType).
                    let font = metrics_for(hwnd).font(&OverlayMark::label_font(*size));
                    let old = SelectObject(hdc, font);
                    SetBkMode(hdc, TRANSPARENT);
                    SetTextColor(hdc, *color);
                    let mut ext = SIZE::default();
                    GetTextExtentPoint32W(hdc, text.as_ptr(), text.len() as i32, &mut ext);
                    TextOutW(
                        hdc,
                        (rc.right - ext.cx) / 2,
                        (rc.bottom - ext.cy) / 2,
                        text.as_ptr(),
                        text.len() as i32,
                    );
                    SelectObject(hdc, old);
                }
                1
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Puts the windows of `parent`'s children in CCL's z-order (the last
/// child is on top).  Overlay mark windows stay above them.
fn restack_children(app: &App, parent: Option<ComponentId>) {
    let Some(p) = parent else { return };
    let Some(pc) = app.control(p) else { return };
    let mut prev: HWND = HWND_TOP;
    let mut first = true;
    // Walk from the top down, inserting each window below the previous one.
    for ch in pc.ctl().children().iter().rev() {
        let Some(h) = hwnd_of(*ch) else { continue };
        unsafe {
            SetWindowPos(
                h,
                if first { HWND_TOP } else { prev },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        prev = h;
        first = false;
    }
    // Overlay marks above everything.
    let marks: Vec<HWND> =
        STATE.with(|s| s.borrow().mark_paint.keys().map(|k| *k as HWND).collect());
    let ph = hwnd_of(p);
    for m in marks {
        unsafe {
            if ph.is_some_and(|ph| GetParent(m) == ph) && IsWindowVisible(m) != 0 {
                SetWindowPos(
                    m,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
    // A transition's overlay above them all.
    #[cfg(feature = "animation")]
    if let Some(ph) = ph {
        transition::raise(ph);
    }
}

/// `WM_PRINTCLIENT` of a CCL-drawn control: paints it into `hdc` (at its
/// viewport origin, within its clip region), as `WM_PAINT` would.  Page
/// transitions print pages this way, also covered or hidden ones.
fn print_control(hwnd: HWND, id: ComponentId, hdc: HDC) {
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    with_app(|app| {
        let _end = EndPaintGuard;
        if let (Some(c), Some(mut info)) = (app.control(id), app.paint_info(id)) {
            // Behind a native control painting for a backdrop: the matte.
            if let Some(v) = chrome::matte_for(id) {
                info.color = Color::Rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8);
            }
            let m = metrics_for(hwnd);
            // SAFETY: `hdc` is the DC of the message, valid during it.
            let mut canvas = unsafe { GdiCanvas::new(hdc, &m) };
            canvas.fill_rect(
                Rect::new(
                    0,
                    0,
                    m.logical_len(rc.right.max(1)),
                    m.logical_len(rc.bottom.max(1)),
                ),
                info.color,
            );
            c.paint_with_app(app, &mut canvas, &info);
        }
    });
}

/// `TextHint` of an empty, unfocused edit, drawn in gray over the native
/// paint (the native cue banner needs a visual-styles manifest).
fn paint_text_hint(hwnd: HWND, id: ComponentId) {
    let hint = with_app(|app| {
        app.get::<crate::stdctrls::Edit>(id)
            .map(|e| e.text_hint.clone())
    })
    .flatten()
    .unwrap_or_default();
    if hint.is_empty() {
        return;
    }
    unsafe {
        if GetWindowTextLengthW(hwnd) > 0 || GetFocus() == hwnd {
            return;
        }
        let hdc = GetDC(hwnd);
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HGDIOBJ;
        let old = if font.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(hdc, font)
        };
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, colorref(Color::GRAY_TEXT));
        let w = wide_raw(&hint);
        let m = metrics_for(hwnd);
        TextOutW(hdc, m.dev(3), m.dev(2), w.as_ptr(), w.len() as i32);
        if !old.is_null() {
            SelectObject(hdc, old);
        }
        ReleaseDC(hwnd, hdc);
    }
}

unsafe extern "system" fn hint_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    crate::fault::callback(
        || unsafe { DefWindowProcW(hwnd, msg, w, l) },
        || unsafe { hint_message(hwnd, msg, w, l) },
    )
}

unsafe fn hint_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                GetClientRect(hwnd, &mut rc);
                let m = metrics_at(STATE.with(|s| s.borrow().hint_dpi));
                {
                    let mut c = GdiCanvas::new(hdc, &m);
                    let r = m.logical_rect(Rect::new(rc.left, rc.top, rc.right, rc.bottom));
                    let text = STATE.with(|s| s.borrow().hint_text.clone());
                    if crate::styles::tokens::chrome() {
                        // The styled tooltip (the same drawing as GTK's).
                        let t = crate::styles::tokens::current();
                        let hint = crate::richhint::Hint::parse(&text);
                        let font = Font::default();
                        let lay = hint.layout(&*m, &font, &t);
                        hint.paint(&mut c, r, &font, &t, &lay);
                    } else {
                        c.fill_rect(r, Color::System(SystemColor::InfoBk));
                        c.frame_rect(r, Color::Rgb(118, 118, 118));
                        c.text_out(
                            Point::new(5, 3),
                            &text,
                            &Font::default(),
                            Color::System(SystemColor::InfoText),
                        );
                    }
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Whether the system holds the window in a snap layout (Aero Snap): it reports itself as normal,
/// but sits elsewhere than its restore rectangle.
unsafe fn window_is_snapped(hwnd: HWND) -> bool {
    unsafe {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as UINT,
            ..Default::default()
        };
        let mut now = RECT::default();
        if GetWindowPlacement(hwnd, &mut wp) == 0
            || GetWindowRect(hwnd, &mut now) == 0
            || wp.showCmd != SW_SHOWNORMAL as UINT
        {
            return false;
        }
        let restore = workspace_to_screen(hwnd, wp.rcNormalPosition);
        is_snapped(
            [now.left, now.top, now.right, now.bottom],
            [restore.left, restore.top, restore.right, restore.bottom],
        )
    }
}

/// A placement rectangle (work-area coordinates unless the window is a tool window) in screen
/// coordinates.
unsafe fn workspace_to_screen(hwnd: HWND, r: RECT) -> RECT {
    unsafe {
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return r;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return r;
        }
        let (dx, dy) = (
            mi.rcWork.left - mi.rcMonitor.left,
            mi.rcWork.top - mi.rcMonitor.top,
        );
        RECT {
            left: r.left + dx,
            top: r.top + dy,
            right: r.right + dx,
            bottom: r.bottom + dy,
        }
    }
}

/// A maximized or minimized window: the rectangle it restores to changes by the bar's height, so
/// that its client area is the size it was.
unsafe fn adjust_restore_rect(hwnd: HWND, has_bar: bool) {
    unsafe {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as UINT,
            ..Default::default()
        };
        if GetWindowPlacement(hwnd, &mut wp) == 0 {
            return;
        }
        // The bar's height: the window with it is that much taller than without it.
        let mut frame = RECT::default();
        let m = metrics_for(hwnd);
        let (style, ex) = (
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
        );
        AdjustWindowRectExForDpi(&mut frame, style, 0, ex, m.dpi as UINT);
        let mut framed = RECT::default();
        AdjustWindowRectExForDpi(&mut framed, style, 1, ex, m.dpi as UINT);
        let bar = (framed.bottom - framed.top) - (frame.bottom - frame.top);
        wp.rcNormalPosition.bottom += if has_bar { bar } else { -bar };
        SetWindowPlacement(hwnd, &wp);
    }
}

/// The bounds a top-level window has when it is not maximized or
/// minimized, in the form's terms (logical pixels; window origin, client
/// size).
unsafe fn normal_bounds(hwnd: HWND) -> Rect {
    unsafe {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as UINT,
            ..Default::default()
        };
        GetWindowPlacement(hwnd, &mut wp);
        let mut r = wp.rcNormalPosition;
        // Workspace coordinates (relative to the work area, not the monitor)
        // unless it is a tool window.
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0 {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
                ..Default::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                let (dx, dy) = (
                    mi.rcWork.left - mi.rcMonitor.left,
                    mi.rcWork.top - mi.rcMonitor.top,
                );
                r = RECT {
                    left: r.left + dx,
                    top: r.top + dy,
                    right: r.right + dx,
                    bottom: r.bottom + dy,
                };
            }
        }
        // The frame around the client area, as the window is now styled.
        let mut frame = RECT::default();
        let m = metrics_for(hwnd);
        AdjustWindowRectExForDpi(
            &mut frame,
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            !GetMenu(hwnd).is_null() as BOOL,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            m.dpi as UINT,
        );
        let w = (r.right - r.left) - (frame.right - frame.left);
        let h = (r.bottom - r.top) - (frame.bottom - frame.top);
        Rect::bounds(
            m.logical(r.left),
            m.logical(r.top),
            m.logical(w.max(0)),
            m.logical(h.max(0)),
        )
    }
}

/// `WM_DPICHANGED` of form `id`: the window takes the rectangle Windows
/// suggests (its size from `WM_GETDPISCALEDSIZE`), and the application
/// syncs the form's controls at the new DPI ([`crate::dpi`]).
unsafe fn dpi_changed(hwnd: HWND, id: ComponentId, dpi: i32, r: &RECT) {
    unsafe {
        if GetForegroundWindow() == hwnd || STATE.with(|s| s.borrow().screen_dpi) == 0 {
            STATE.with(|s| s.borrow_mut().screen_dpi = dpi);
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        // After the WindowMoved the resize queued: the bounds are current.
        push(InputEvent::DpiChanged { form: id, ppi: dpi });
    }
}

/// `EnumDisplayMonitors` callback: collects (work area, is primary).
unsafe extern "system" fn monitor_proc(
    monitor: HMONITOR,
    _hdc: HDC,
    _r: *mut RECT,
    data: LPARAM,
) -> BOOL {
    crate::fault::callback(
        || 0,
        || unsafe {
            let out = &mut *(data as *mut Vec<(RECT, bool)>);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut mi) != 0 {
                out.push((mi.rcWork, mi.dwFlags & MONITORINFOF_PRIMARY != 0));
            }
            1
        },
    )
}

fn is_native_kind(kind: NativeKind) -> bool {
    !matches!(
        kind,
        NativeKind::Custom
            | NativeKind::Overlay
            | NativeKind::ScrollBox
            | NativeKind::Form
            | NativeKind::Panel
            | NativeKind::GroupBox
            | NativeKind::Label
    )
}

/// The window procedure of CCL's forms and controls: [`form_message`] in
/// the callback guard (a panic, or nesting too deep, gets the default
/// procedure instead; see [`crate::fault`]).
unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    // WIN32-04: native modal loops (size/move, menus, scroll bars) keep the
    // application running through a timer and these messages.
    let scroll_loop = modal::before(msg, w);
    let r = crate::fault::callback(
        || unsafe { default_proc(hwnd, msg, w, l) },
        || unsafe { form_message(hwnd, msg, w, l) },
    );
    modal::after(msg, scroll_loop);
    r
}

unsafe fn form_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            forget_window(hwnd);
            return DefWindowProcW(hwnd, msg, w, l);
        }
        let Some(id) = id_of(hwnd) else {
            return DefWindowProcW(hwnd, msg, w, l);
        };
        let is_top_form = STATE
            .with(|s| s.borrow().forms.get(&id).copied())
            .unwrap_or(false);
        if let Some(r) = shell::wnd_proc(hwnd, id, is_top_form, msg, w, l) {
            return r;
        }
        // A native control over a backdrop paints on black or white (before
        // a dark style's colors).
        if matches!(
            msg,
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN
        ) && let Some(h) = chrome::HOOKS.get()
            && let Some(cid) = id_of(l as HWND)
            && let Some(r) = (h.ctl_color)(w as HDC, cid)
        {
            return r;
        }
        if let Some(h) = theme::HOOKS.get()
            && let Some(r) = (h.wnd_proc)(hwnd, is_top_form, msg, w, l)
        {
            return r;
        }
        #[cfg(feature = "accessibility")]
        if let Some(r) = access::wnd_proc(hwnd, msg, w, l) {
            return r;
        }
        match msg {
            WM_PAINT => {
                paint_control(hwnd, id);
                0
            }
            // WM_PRINTCLIENT
            0x0318 => {
                print_control(hwnd, id, w as HDC);
                0
            }
            WM_ERASEBKGND => 1,
            WM_CLOSE => {
                // A disabled form is blocked by a modal dialog: a close
                // request that reaches it (taskbar thumbnail) must not
                // close it underneath the dialog.
                if IsWindowEnabled(hwnd) == 0 {
                    return 0;
                }
                push(InputEvent::CloseRequest(id));
                0
            }
            WM_SIZE | WM_MOVE if is_top_form => {
                if msg == WM_SIZE && (w == SIZE_MAXIMIZED || w == SIZE_RESTORED) {
                    let state = if w == SIZE_MAXIMIZED {
                        WindowState::Maximized
                    } else {
                        WindowState::Normal
                    };
                    // Every plain resize is a SIZE_RESTORED too: keep the latest.
                    STATE.with(|s| s.borrow_mut().events.retain(|e| !matches!(e, InputEvent::WindowStateChanged { form, .. } if *form == id)));
                    push(InputEvent::WindowStateChanged {
                        form: id,
                        state,
                        restored: normal_bounds(hwnd),
                    });
                }
                if !(msg == WM_SIZE && w == SIZE_MINIMIZED) {
                    let mut wr = RECT::default();
                    let mut cr = RECT::default();
                    GetWindowRect(hwnd, &mut wr);
                    GetClientRect(hwnd, &mut cr);
                    // Keep only the latest position: replaying stale ones makes
                    // sync move the window back, which queues them all again.
                    STATE.with(|s| {
                        s.borrow_mut().events.retain(
                            |e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == id),
                        )
                    });
                    let m = metrics_for(hwnd);
                    push(InputEvent::WindowMoved {
                        form: id,
                        bounds: Rect::bounds(
                            m.logical(wr.left),
                            m.logical(wr.top),
                            m.logical(cr.right),
                            m.logical(cr.bottom),
                        ),
                    });
                }
                0
            }
            // PerMonitorV2: the size the window wants at the new DPI (its
            // client area keeps its logical size), then the DPI change
            // itself, with the rectangle Windows suggests.
            WM_GETDPISCALEDSIZE if is_top_form => {
                let new = LOWORD(w) as i32;
                let old = GetDpiForWindow(hwnd) as i32;
                let mut cr = RECT::default();
                GetClientRect(hwnd, &mut cr);
                if new <= 0 || old <= 0 || l == 0 {
                    return 0;
                }
                let size = &mut *(l as *mut SIZE);
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: crate::dpi::mul_div(cr.right, new, old),
                    bottom: crate::dpi::mul_div(cr.bottom, new, old),
                };
                AdjustWindowRectExForDpi(
                    &mut r,
                    GetWindowLongW(hwnd, GWL_STYLE) as u32,
                    !GetMenu(hwnd).is_null() as BOOL,
                    GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
                    new as UINT,
                );
                size.cx = r.right - r.left;
                size.cy = r.bottom - r.top;
                1
            }
            WM_DPICHANGED if is_top_form && l != 0 => {
                dpi_changed(hwnd, id, LOWORD(w) as i32, &*(l as *const RECT));
                0
            }
            WM_ACTIVATE if is_top_form => {
                if LOWORD(w) as usize != WA_INACTIVE {
                    push(InputEvent::Activated(id));
                    // Screen coordinates follow the active form's DPI.
                    STATE.with(|s| s.borrow_mut().screen_dpi = GetDpiForWindow(hwnd) as i32);
                }
                DefWindowProcW(hwnd, msg, w, l)
            }
            WM_SETFOCUS => {
                if is_top_form {
                    // Give the keyboard back to the control the application
                    // considers focused.
                    if let Some(f) = with_app(|app| app.focused()).flatten()
                        && let Some(h) = hwnd_of(f)
                        && h != hwnd
                    {
                        SetFocus(h);
                    }
                } else {
                    push(InputEvent::FocusChanged(Some(id)));
                }
                0
            }
            WM_KILLFOCUS => {
                if !is_top_form && id_of(w as HWND).is_none() {
                    push(InputEvent::FocusChanged(None));
                }
                0
            }
            WM_COMMAND => {
                if l == 0 {
                    let mid = LOWORD(w);
                    if let Some(item) = STATE.with(|s| s.borrow().menu_ids.get(&mid).copied()) {
                        push(InputEvent::MenuClick(item));
                    }
                    return 0;
                }
                let child = l as HWND;
                let code = HIWORD(w);
                if let Some(cid) = id_of(child) {
                    let kind = with_app(|app| app.control(cid).map(|c| c.native_kind())).flatten();
                    match (kind, code) {
                        (
                            Some(
                                NativeKind::Button | NativeKind::CheckBox | NativeKind::RadioButton,
                            ),
                            BN_CLICKED,
                        ) => {
                            push(InputEvent::Message(cid, Message::Click));
                        }
                        (Some(NativeKind::Edit | NativeKind::Memo), EN_CHANGE) => {
                            push(InputEvent::Message(
                                cid,
                                Message::NativeTextChanged(window_text(child)),
                            ));
                        }
                        (Some(NativeKind::ListBox), LBN_SELCHANGE) => {
                            // LB_GETSELCOUNT fails on a single-selection list.
                            let n_sel = SendMessageW(child, LB_GETSELCOUNT, 0, 0);
                            if n_sel >= 0 {
                                // Multi-select: report every item whose state differs
                                // from the model, then the caret.
                                let n = SendMessageW(child, LB_GETCOUNT, 0, 0).max(0) as usize;
                                let mut items = vec![0i32; n_sel as usize];
                                let got = SendMessageW(
                                    child,
                                    LB_GETSELITEMS,
                                    n_sel as usize,
                                    items.as_mut_ptr() as LPARAM,
                                )
                                .max(0) as usize;
                                let mut native = vec![false; n];
                                for &i in &items[..got.min(items.len())] {
                                    if let Some(s) = native.get_mut(i as usize) {
                                        *s = true;
                                    }
                                }
                                let model = with_app(|app| {
                                    app.get::<ListBox>(cid)
                                        .map(|l| (0..n).map(|i| l.selected(i)).collect::<Vec<_>>())
                                })
                                .flatten();
                                for (i, on) in native.iter().enumerate() {
                                    if model.as_ref().and_then(|m| m.get(i)) != Some(on) {
                                        let args = UserArgs {
                                            id: crate::stdctrls::LB_NATIVE_SET_SELECTED,
                                            wparam: i as i64,
                                            lparam: *on as i64,
                                            result: 0,
                                        };
                                        push(InputEvent::Message(cid, Message::User(args)));
                                    }
                                }
                                let caret = SendMessageW(child, LB_GETCARETINDEX, 0, 0) as i32;
                                push(InputEvent::Message(
                                    cid,
                                    Message::NativeSelectionChanged(caret),
                                ));
                            } else {
                                let sel = SendMessageW(child, LB_GETCURSEL, 0, 0) as i32;
                                push(InputEvent::Message(
                                    cid,
                                    Message::NativeSelectionChanged(sel),
                                ));
                            }
                        }
                        (Some(NativeKind::ListBox), LBN_DBLCLK) => {
                            push(InputEvent::Message(cid, Message::DblClick))
                        }
                        (Some(NativeKind::ComboBox), CBN_SELCHANGE) => {
                            let sel = SendMessageW(child, CB_GETCURSEL, 0, 0) as i32;
                            push(InputEvent::Message(
                                cid,
                                Message::NativeSelectionChanged(sel),
                            ));
                        }
                        (Some(NativeKind::ComboBox), CBN_EDITCHANGE) => {
                            push(InputEvent::Message(
                                cid,
                                Message::NativeTextChanged(window_text(child)),
                            ));
                        }
                        (Some(NativeKind::ComboBox), CBN_DROPDOWN | CBN_CLOSEUP) => {
                            let open = code == CBN_DROPDOWN;
                            STATE.with(|s| s.borrow_mut().dropped.insert(cid, open));
                            let args = UserArgs {
                                id: crate::stdctrls::CB_NATIVE_DROPPED_DOWN,
                                wparam: open as i64,
                                lparam: 0,
                                result: 0,
                            };
                            push(InputEvent::Message(cid, Message::User(args)));
                        }
                        _ => {}
                    }
                }
                0
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                let hdc = w as HDC;
                let child = l as HWND;
                let Some(cid) = id_of(child) else {
                    return DefWindowProcW(hwnd, msg, w, l);
                };
                // The child's palette is selected for its colors only.
                let _end = EndPaintGuard;
                let colors = with_app(|app| {
                    crate::styles::select_for(app, cid);
                    (
                        app.effective_color(cid),
                        app.effective_font(cid).color,
                        app.is_enabled(cid),
                    )
                });
                match colors {
                    Some((bg, fg, enabled)) => {
                        let bg = colorref(bg);
                        SetBkColor(hdc, bg);
                        let fg = if !enabled {
                            Color::GRAY_TEXT
                        } else if fg == Color::DEFAULT {
                            Color::WINDOW_TEXT
                        } else {
                            fg
                        };
                        SetTextColor(hdc, colorref(fg));
                        brush_for(bg) as LRESULT
                    }
                    None => DefWindowProcW(hwnd, msg, w, l),
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                SetCapture(hwnd);
                push_mouse(hwnd, msg, l, true);
                0
            }
            WM_LBUTTONDBLCLK => {
                SetCapture(hwnd);
                push_mouse(hwnd, WM_LBUTTONDOWN, l, true);
                if let Some((form, pos)) =
                    form_relative(hwnd, Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l)))
                {
                    push(InputEvent::DblClick { form, pos });
                }
                0
            }
            // The class has CS_DBLCLKS: a quick second right or middle press
            // comes as a double click instead of a press.  It is a press (its
            // release follows as usual), else the button seems never pressed.
            WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK => {
                SetCapture(hwnd);
                push_mouse(
                    hwnd,
                    if msg == WM_RBUTTONDBLCLK {
                        WM_RBUTTONDOWN
                    } else {
                        WM_MBUTTONDOWN
                    },
                    l,
                    true,
                );
                0
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                push_mouse(hwnd, msg, l, false);
                release_capture_if_idle();
                0
            }
            WM_CAPTURECHANGED => {
                capture_lost(hwnd, l);
                0
            }
            WM_MOUSEMOVE => {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as DWORD,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                let p = Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l));
                if let Some((form, pos)) = form_relative(hwnd, p) {
                    push(InputEvent::MouseMove {
                        form,
                        shift: shift_state(),
                        pos,
                    });
                }
                0
            }
            WM_MOUSELEAVE => {
                mouse_left(hwnd);
                0
            }
            WM_HSCROLL | WM_VSCROLL if l == 0 => {
                let bar = if msg == WM_HSCROLL { SB_HORZ } else { SB_VERT };
                let code = match LOWORD(w) {
                    0 => Some(ScrollCode::LineUp),
                    1 => Some(ScrollCode::LineDown),
                    2 => Some(ScrollCode::PageUp),
                    3 => Some(ScrollCode::PageDown),
                    4 | 5 => {
                        let mut si = SCROLLINFO {
                            cbSize: std::mem::size_of::<SCROLLINFO>() as UINT,
                            fMask: SIF_TRACKPOS,
                            ..Default::default()
                        };
                        GetScrollInfo(hwnd, bar, &mut si);
                        Some(ScrollCode::Track(si.nTrackPos))
                    }
                    6 => Some(ScrollCode::Top),
                    7 => Some(ScrollCode::Bottom),
                    _ => None,
                };
                if let Some(code) = code {
                    push(InputEvent::Message(
                        id,
                        Message::Scroll(ScrollArgs {
                            horizontal: msg == WM_HSCROLL,
                            code,
                        }),
                    ));
                }
                0
            }
            WM_MOUSEWHEEL => {
                let delta = HIWORD(w) as u16 as i16 as i32;
                let mut pt = POINT {
                    x: GET_X_LPARAM(l),
                    y: GET_Y_LPARAM(l),
                };
                if let Some((mut target, mut th)) = ccl_window_at(WindowFromPoint(pt)) {
                    let kind =
                        with_app(|app| app.control(target).map(|c| c.native_kind())).flatten();
                    if kind.is_some_and(is_native_kind) && th != hwnd {
                        if WHEEL_SENT_TO.get() != th {
                            // A native list or edit under the mouse scrolls itself.
                            let before = WHEEL_SENT_TO.replace(th);
                            let r = SendMessageW(th, WM_MOUSEWHEEL, w, l);
                            WHEEL_SENT_TO.set(before);
                            return r;
                        }
                        // It had nothing to scroll and passed the wheel back to
                        // its parent (DefWindowProc): sending it again would
                        // recurse until the stack overflows.  The window it came
                        // back to takes it, and CCL hands it up to a control
                        // that scrolls.
                        if let Some(back) = ccl_window_at(hwnd) {
                            (target, th) = back;
                        }
                    }
                    ScreenToClient(th, &mut pt);
                    let m = metrics_for(th);
                    push(InputEvent::Message(
                        target,
                        Message::MouseWheel(crate::messages::MouseWheelArgs {
                            shift: shift_state(),
                            delta,
                            pos: Point::new(m.logical(pt.x), m.logical(pt.y)),
                            handled: false,
                        }),
                    ));
                }
                0
            }
            WM_SETCURSOR => {
                if LOWORD(l as usize) == HTCLIENT
                    && let Some(h) = logical_cursor(w as HWND)
                {
                    SetCursor(h);
                    return 1;
                }
                DefWindowProcW(hwnd, msg, w, l)
            }
            // A right click on the native menu bar (a title, or the empty part right of the last one:
            // `HTMENU`): the form's `OnMenuBarContext`.  Taken on the button's release, as a menu is.
            WM_NCRBUTTONDOWN | WM_NCRBUTTONUP if is_menu_bar_hit(w) => {
                if msg == WM_NCRBUTTONUP {
                    let mut pt = POINT {
                        x: GET_X_LPARAM(l),
                        y: GET_Y_LPARAM(l),
                    };
                    ScreenToClient(hwnd, &mut pt);
                    let m = metrics_for(hwnd);
                    push(InputEvent::MenuBarContext {
                        form: id,
                        pos: Point::new(m.logical(pt.x), m.logical(pt.y)),
                    });
                }
                0
            }
            WM_CONTEXTMENU => {
                // From a native child (or ourselves): a right click without a
                // preceding CCL mouse down; the application routes it to the
                // nearest PopupMenu.
                let mut pt = POINT {
                    x: GET_X_LPARAM(l),
                    y: GET_Y_LPARAM(l),
                };
                if pt.x == -1 && pt.y == -1 {
                    pt = POINT { x: 0, y: 0 };
                } else {
                    ScreenToClient(hwnd, &mut pt);
                }
                if let Some((form, pos)) = form_relative(hwnd, Point::new(pt.x, pt.y)) {
                    push(InputEvent::MouseUp {
                        form,
                        button: MouseButton::Right,
                        shift: shift_state(),
                        pos,
                    });
                }
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(InputEvent::KeyDown {
                    key: VirtualKey(w as u16),
                    shift: key_shift_state(hwnd),
                });
                if msg == WM_SYSKEYDOWN {
                    DefWindowProcW(hwnd, msg, w, l)
                } else {
                    0
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                push(InputEvent::KeyUp {
                    key: VirtualKey(w as u16),
                    shift: shift_state(),
                });
                DefWindowProcW(hwnd, msg, w, l)
            }
            // Alt + the letter of a control (a tab, a label, a button, a ribbon tab), not
            // of the menu: the application acts on WM_SYSKEYDOWN; the
            // system's menu search would only beep.
            WM_SYSCHAR if is_control_accelerator(w) => 0,
            // Alt alone, or Alt and a character, asks for the menu bar.  A form that shows none
            // (the ribbon replaces it) must not fall into the system's menu mode: the next
            // letter would beep.  The application shows the key tips on the key's release;
            // Alt+Space stays the system menu.
            WM_SYSCOMMAND
                if is_top_form
                    && w & 0xFFF0 == SC_KEYMENU
                    && form_shows_no_menu(id)
                    && swallow_keymenu(false, l as u32) =>
            {
                0
            }
            // The keyboard cues changed (Alt, Tab in a native control, a
            // mouse activation): the focused control's ring follows.
            WM_UPDATEUISTATE if is_top_form => {
                let r = DefWindowProcW(hwnd, msg, w, l);
                if HIWORD(w) as usize & UISF_HIDEFOCUS != 0
                    && let Some(f) = with_app(|app| app.focused()).flatten()
                {
                    InvalidateRect(hwnd_of(f).unwrap_or(hwnd), std::ptr::null(), 0);
                }
                r
            }
            WM_CHAR => {
                // Characters outside the BMP (emoji, ...) arrive as two
                // WM_CHARs, a high and a low surrogate.
                let unit = w as u32;
                let ch = if (0xD800..0xDC00).contains(&unit) {
                    STATE.with(|s| s.borrow_mut().high_surrogate = Some(unit as u16));
                    None
                } else if (0xDC00..0xE000).contains(&unit) {
                    let high = STATE.with(|s| s.borrow_mut().high_surrogate.take());
                    high.and_then(|h| char::decode_utf16([h, unit as u16]).next()?.ok())
                } else {
                    STATE.with(|s| s.borrow_mut().high_surrogate = None);
                    char::from_u32(unit)
                };
                if let Some(ch) = ch
                    && !ch.is_control()
                {
                    push(InputEvent::KeyPress(ch));
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Whether the form of a window has no menu bar showing.
fn form_shows_no_menu(id: ComponentId) -> bool {
    with_app(|app| {
        app.form(id)
            .is_some_and(|f| f.form().shown_menu().is_none())
    })
    .unwrap_or(false)
}

/// Whether the character of a WM_SYSCHAR is the accelerator of a control
/// of the form that has the keyboard.
fn is_control_accelerator(w: WPARAM) -> bool {
    char::from_u32(w as u32).is_some_and(|ch| {
        ch.is_ascii_alphanumeric() && with_app(|app| app.has_accelerator(ch)).unwrap_or(false)
    })
}

/// The subclass procedure of native controls: [`native_message`] in the
/// callback guard (see [`wnd_proc`]).
unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: UINT,
    w: WPARAM,
    l: LPARAM,
    _sid: usize,
    _data: usize,
) -> LRESULT {
    let r = crate::fault::callback(
        || unsafe { DefSubclassProc(hwnd, msg, w, l) },
        || unsafe { native_message(hwnd, msg, w, l) },
    );
    if let Some(h) = chrome::HOOKS.get() {
        unsafe { (h.native_after)(hwnd, msg, w) };
    }
    r
}

unsafe fn native_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY {
            // A subclass must be gone before its window (the window may
            // die with its parent, before `destroy_handle`).
            RemoveWindowSubclass(hwnd, Some(subclass_proc), 1);
            forget_window(hwnd);
            return DefSubclassProc(hwnd, msg, w, l);
        }
        let Some(id) = id_of(hwnd) else {
            return DefSubclassProc(hwnd, msg, w, l);
        };
        if let Some(h) = theme::HOOKS.get()
            && let Some(r) = (h.subclass)(hwnd, msg, w, l)
        {
            return r;
        }
        if let Some(h) = chrome::HOOKS.get()
            && let Some(r) = (h.native)(hwnd, id, msg, w, l)
        {
            return r;
        }
        if is_designing(id) {
            // In the form designer a native control is only a picture: the mouse
            // goes to the application, which hands it to the designer surface.
            match msg {
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                    SetCapture(hwnd);
                    push_mouse(hwnd, msg, l, true);
                    return 0;
                }
                WM_LBUTTONDBLCLK => {
                    SetCapture(hwnd);
                    push_mouse(hwnd, WM_LBUTTONDOWN, l, true);
                    if let Some((form, pos)) =
                        form_relative(hwnd, Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l)))
                    {
                        push(InputEvent::DblClick { form, pos });
                    }
                    return 0;
                }
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                    push_mouse(hwnd, msg, l, false);
                    release_capture_if_idle();
                    return 0;
                }
                WM_CAPTURECHANGED => {
                    capture_lost(hwnd, l);
                    return 0;
                }
                WM_MOUSEMOVE => {
                    if let Some((form, pos)) =
                        form_relative(hwnd, Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l)))
                    {
                        push(InputEvent::MouseMove {
                            form,
                            shift: shift_state(),
                            pos,
                        });
                    }
                    return 0;
                }
                WM_SETCURSOR => {
                    let h = logical_cursor(hwnd).unwrap_or_else(|| {
                        LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16)
                    });
                    SetCursor(h);
                    return 1;
                }
                WM_CONTEXTMENU | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK => return 0,
                _ => {}
            }
        }
        if let Some(r) = edits::subclass(hwnd, id, msg, w) {
            return r;
        }
        match msg {
            WM_SETFOCUS => {
                push(InputEvent::FocusChanged(Some(id)));
                InvalidateRect(hwnd, std::ptr::null(), 1);
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_KILLFOCUS => {
                if id_of(w as HWND).is_none() {
                    push(InputEvent::FocusChanged(None));
                }
                InvalidateRect(hwnd, std::ptr::null(), 1);
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_PAINT => {
                let r = DefSubclassProc(hwnd, msg, w, l);
                paint_text_hint(hwnd, id);
                r
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = VirtualKey(w as u16);
                let shift = key_shift_state(hwnd);
                // Ctrl+Tab, Ctrl+PgDn... in a page control switch pages
                // whatever the control wants (as in a property sheet).
                let page_key = with_app(|app| app.takes_page_key(id, key, shift)).unwrap_or(false);
                let wants = !page_key
                    && with_app(|app| app.control(id).is_some_and(|c| c.wants_key(key, shift)))
                        .unwrap_or(false);
                if wants {
                    // The classic EDIT control has no Ctrl+A.  Ctrl+Alt is
                    // AltGr, which types a character instead.
                    if key == VirtualKey(b'A' as u16)
                        && shift.contains(ShiftKey::Ctrl)
                        && !shift.contains(ShiftKey::Alt)
                    {
                        let kind =
                            with_app(|app| app.control(id).map(|c| c.native_kind())).flatten();
                        if matches!(kind, Some(NativeKind::Edit | NativeKind::Memo)) {
                            SendMessageW(hwnd, EM_SETSEL, 0, -1);
                            return 0;
                        }
                    }
                    return DefSubclassProc(hwnd, msg, w, l);
                }
                push(InputEvent::KeyDown { key, shift });
                if page_key
                    || matches!(
                        key,
                        VirtualKey::TAB | VirtualKey::RETURN | VirtualKey::ESCAPE
                    )
                {
                    return 0;
                }
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_KEYUP | WM_SYSKEYUP => {
                push(InputEvent::KeyUp {
                    key: VirtualKey(w as u16),
                    shift: shift_state(),
                });
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_MOUSEMOVE => {
                let p = Point::new(GET_X_LPARAM(l), GET_Y_LPARAM(l));
                if let Some((form, pos)) = form_relative(hwnd, p) {
                    push(InputEvent::MouseMove {
                        form,
                        shift: shift_state(),
                        pos,
                    });
                }
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_CHAR if w == 0x01 => 0, // Ctrl+A, handled at WM_KEYDOWN (no beep)
            WM_SYSCHAR if is_control_accelerator(w) => 0,
            WM_CHAR => {
                let key = match w as u32 {
                    0x09 => Some(VirtualKey::TAB),
                    0x0D => Some(VirtualKey::RETURN),
                    0x1B => Some(VirtualKey::ESCAPE),
                    _ => None,
                };
                if let Some(k) = key {
                    let wants = with_app(|app| {
                        app.control(id)
                            .is_some_and(|c| c.wants_key(k, shift_state()))
                    })
                    .unwrap_or(false);
                    if !wants {
                        return 0;
                    }
                }
                DefSubclassProc(hwnd, msg, w, l)
            }
            WM_CONTEXTMENU => {
                let has_popup = with_app(|app| {
                    let mut cur = Some(id);
                    while let Some(c) = cur {
                        let ctl = app.control(c)?;
                        if ctl.ctl().popup_menu.is_some() {
                            return Some(true);
                        }
                        cur = ctl.ctl().parent();
                    }
                    Some(false)
                })
                .flatten()
                .unwrap_or(false);
                if has_popup {
                    let mut pt = POINT {
                        x: GET_X_LPARAM(l),
                        y: GET_Y_LPARAM(l),
                    };
                    if pt.x == -1 && pt.y == -1 {
                        pt = POINT { x: 0, y: 0 };
                    } else {
                        ScreenToClient(hwnd, &mut pt);
                    }
                    if let Some((form, pos)) = form_relative(hwnd, Point::new(pt.x, pt.y)) {
                        push(InputEvent::MouseUp {
                            form,
                            button: MouseButton::Right,
                            shift: shift_state(),
                            pos,
                        });
                    }
                    return 0;
                }
                DefSubclassProc(hwnd, msg, w, l)
            }
            _ => DefSubclassProc(hwnd, msg, w, l),
        }
    }
}

/// The Win32 widgetset.
pub struct Win32Widgetset {
    hinstance: HINSTANCE,
    metrics: Rc<GdiMetrics>,
    form_class: Vec<u16>,
    ctrl_class: Vec<u16>,
    next_menu_id: u32,
    /// Each form's menu bar and the command ids its items took.
    form_menus: HashMap<ComponentId, (usize, Vec<u32>)>,
    /// WIN32-14: what each form's menu bar was built from (full and
    /// structure fingerprints, `App::menu_signature`) and its plain items
    /// with their command ids, to update `enabled`/`checked` in place.
    form_menu_sig: HashMap<ComponentId, (u64, u64)>,
    form_menu_leaves: HashMap<ComponentId, Vec<(ComponentId, u32)>>,
    /// The plain items `build_menu` makes, while a form menu is built.
    menu_leaves: Option<Vec<(ComponentId, u32)>>,
    /// Moves and resizes of the running sync round, applied together by `end_sync_round`.
    batch: Option<Vec<(usize, RECT, UINT)>>,
    /// The item pictures of each form's menu bar (freed with it).
    form_menu_bitmaps: HashMap<ComponentId, Vec<usize>>,
    /// The item pictures of the menu being built.
    menu_bitmaps: Vec<usize>,
    /// The DPI the menu being built is for (its form's).
    menu_dpi: i32,
    modal_disabled: Vec<(ComponentId, Vec<usize>)>,
    /// Modal forms that were given an owner window by `begin_modal`
    /// (reset by `end_modal`).
    modal_auto_owned: Vec<ComponentId>,
    quit: bool,
    classes_registered: bool,
    mark_class: Vec<u16>,
    hint_class: Vec<u16>,
    hint_window: usize,
    /// The layered drag image window and the image it shows.
    drag_window: usize,
    drag_image: Option<Image>,
    /// Per overlay: the marks shown, their offset, and the mark windows.
    overlays: HashMap<ComponentId, (Vec<OverlayMark>, (i32, i32), Vec<usize>)>,
    /// The items last put into each native list / combo box, so a
    /// selection change does not rebuild the list.
    list_items: HashMap<ComponentId, Vec<String>>,
    trays: tray::Trays,
    /// Each form's own icons (big, small) and the image they show.
    form_icons: HashMap<ComponentId, (usize, usize, Image)>,
    /// The DPI each form's window icons were made for.
    form_icon_dpi: HashMap<ComponentId, i32>,
}

impl Default for Win32Widgetset {
    fn default() -> Self {
        Self::new()
    }
}

impl Win32Widgetset {
    pub fn new() -> Self {
        // Before any window or screen DC: without it Windows draws the
        // whole application at 96 DPI and stretches it (blurry text).
        // PerMonitorV2 (Windows 10 1703+) by default, else the best the
        // system has; a manifest that sets the awareness wins (the calls
        // fail then).
        use crate::dpi::DpiAwareness;
        unsafe {
            match crate::dpi::dpi_awareness() {
                DpiAwareness::Unaware => {
                    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
                }
                a => {
                    let per_monitor = a == DpiAwareness::PerMonitor
                        && (SetProcessDpiAwarenessContext(
                            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                        ) != 0
                            || SetProcessDpiAwarenessContext(
                                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
                            ) != 0);
                    if !per_monitor
                        && SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE) == 0
                    {
                        SetProcessDPIAware();
                    }
                }
            }
        }
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        Win32Widgetset {
            hinstance,
            metrics: metrics(),
            form_class: wide("CCLForm"),
            ctrl_class: wide("CCLCtrl"),
            next_menu_id: 1000,
            form_menus: HashMap::new(),
            form_menu_sig: HashMap::new(),
            form_menu_leaves: HashMap::new(),
            menu_leaves: None,
            batch: None,
            form_menu_bitmaps: HashMap::new(),
            menu_bitmaps: Vec::new(),
            menu_dpi: 0,
            modal_disabled: Vec::new(),
            modal_auto_owned: Vec::new(),
            quit: false,
            classes_registered: false,
            mark_class: wide("CCLMark"),
            hint_class: wide("CCLHint"),
            hint_window: 0,
            drag_window: 0,
            drag_image: None,
            overlays: HashMap::new(),
            list_items: HashMap::new(),
            trays: tray::Trays::default(),
            form_icons: HashMap::new(),
            form_icon_dpi: HashMap::new(),
        }
    }

    fn register_classes(&mut self) {
        if self.classes_registered {
            return;
        }
        self.classes_registered = true;
        unsafe {
            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
            };
            InitCommonControlsEx(&icc);
            let cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16);
            // Forms show the program's icon: its icon resource 1, when the
            // executable has one (Final Forge does); the system's otherwise.
            let icon = |metric: i32| {
                let n = GetSystemMetrics(metric);
                // MAKEINTRESOURCE(1).
                LoadImageW(
                    self.hinstance,
                    std::ptr::without_provenance::<u16>(1),
                    IMAGE_ICON,
                    n,
                    n,
                    0,
                )
            };
            let (big, small) = (icon(SM_CXICON), icon(SM_CXSMICON));
            for (name, style, big, small) in [
                (&self.form_class, CS_DBLCLKS, big, small),
                (
                    &self.ctrl_class,
                    CS_DBLCLKS,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ),
            ] {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: self.hinstance,
                    hIcon: big,
                    hCursor: cursor,
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: name.as_ptr(),
                    hIconSm: small,
                };
                RegisterClassExW(&wc);
            }
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(mark_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: self.hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: self.mark_class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(hint_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: self.hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: cursor,
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: self.hint_class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
        }
    }

    fn show_message_box(
        &mut self,
        owner: HWND,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        // A set without a native equivalent never gets here through
        // `dialogs::prompt`; a direct caller gets plain OK.
        let mut flags = mb_flags(buttons, default).unwrap_or(MB_OK);
        flags |= match dlg_type {
            MsgDlgType::Warning => MB_ICONWARNING,
            MsgDlgType::Error => MB_ICONERROR,
            MsgDlgType::Information => MB_ICONINFORMATION,
            MsgDlgType::Confirmation => MB_ICONQUESTION,
            MsgDlgType::Custom => 0,
        };
        flags |= MB_SETFOREGROUND;
        let owner = if unsafe { owner.is_null() || IsWindow(owner) == 0 } {
            flags |= MB_TASKMODAL;
            std::ptr::null_mut()
        } else {
            owner
        };
        let r =
            unsafe { MessageBoxW(owner, wide(message).as_ptr(), wide(caption).as_ptr(), flags) };
        match r {
            IDOK => ModalResult::Ok,
            IDCANCEL => ModalResult::Cancel,
            IDABORT => ModalResult::Abort,
            IDRETRY => ModalResult::Retry,
            IDIGNORE => ModalResult::Ignore,
            IDYES => ModalResult::Yes,
            IDNO => ModalResult::No,
            _ => ModalResult::Cancel,
        }
    }

    /// Re-enables the windows `form`'s modal level disabled (each level
    /// re-enables only its own list) and drops the owner `begin_modal` set.
    /// Also called when the modal form is destroyed inside its loop
    /// (WIN32-06), where `end_modal` may never come.
    fn release_modal(&mut self, form: ComponentId) {
        if let Some(pos) = self.modal_disabled.iter().position(|(f, _)| *f == form) {
            let (_, handles) = self.modal_disabled.remove(pos);
            for h in handles {
                unsafe {
                    if IsWindow(h as HWND) != 0 {
                        EnableWindow(h as HWND, 1);
                    }
                }
            }
        }
        if let Some(pos) = self.modal_auto_owned.iter().position(|f| *f == form) {
            self.modal_auto_owned.remove(pos);
            if let Some(h) = hwnd_of(form) {
                unsafe {
                    if IsWindow(h) != 0 {
                        SetWindowLongPtrW(h, GWLP_HWNDPARENT, 0);
                    }
                }
            }
        }
    }

    /// Runs the Windows message pump once (all pending messages).
    fn pump(&mut self) {
        // WIN32-04: a nested round inside a native modal loop leaves the
        // messages to that loop.
        if modal::pump_suppressed() {
            return;
        }
        let _in_pump = modal::PumpGuard::enter(self as *mut Win32Widgetset);
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    self.quit = true;
                    push(InputEvent::Quit);
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn form_style(app: &App, id: ComponentId) -> (u32, u32) {
        let f = app
            .form(id)
            .map_or(FormBorderStyle::Sizeable, |f| f.form().border_style());
        match f {
            FormBorderStyle::None => (WS_POPUP, 0),
            FormBorderStyle::Single => (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0),
            FormBorderStyle::Sizeable => (WS_OVERLAPPEDWINDOW, 0),
            FormBorderStyle::Dialog => (WS_CAPTION | WS_SYSMENU, 0),
            FormBorderStyle::ToolWindow => (WS_CAPTION | WS_SYSMENU, WS_EX_TOOLWINDOW),
            FormBorderStyle::SizeToolWin => {
                (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME, WS_EX_TOOLWINDOW)
            }
        }
    }

    /// The window rectangle of top-level form `id` at the DPI of `m`.
    #[inline(never)]
    fn window_rect_for_form(app: &App, id: ComponentId, has_menu: bool, m: &GdiMetrics) -> RECT {
        let c = app.control(id).unwrap();
        let b = m.dev_rect(c.ctl().bounds());
        let (style, ex) = Self::form_style(app, id);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: b.width(),
            bottom: b.height(),
        };
        unsafe {
            AdjustWindowRectExForDpi(&mut r, style, has_menu as BOOL, ex, m.dpi as UINT);
        }
        RECT {
            left: b.left,
            top: b.top,
            right: b.left + (r.right - r.left),
            bottom: b.top + (r.bottom - r.top),
        }
    }

    /// Position of a child window: control bounds offset by the parent's
    /// client origin (logical pixels; `dev_rect` maps it for Windows).
    fn child_rect(app: &App, id: ComponentId) -> Rect {
        let c = app.control(id).unwrap();
        let b = c.ctl().bounds();
        let origin = c
            .ctl()
            .parent()
            .and_then(|p| app.control(p))
            .map(|p| {
                let o = p.client_origin();
                // A scroll box's border and scroll bars are non-client on
                // Win32: its client area starts after them.
                if p.native_kind() == NativeKind::ScrollBox {
                    let i = p.client_insets();
                    Point::new(o.x - i.left, o.y - i.top)
                } else {
                    o
                }
            })
            .unwrap_or_default();
        let mut r = b.offset(origin.x, origin.y);
        if c.native_kind() == NativeKind::ComboBox {
            // The combo box window includes its drop-down list.
            let rows = app
                .get::<ComboBox>(id)
                .map_or(8, |cb| cb.drop_down_count.max(1));
            r.bottom = r.top + b.height() + rows * 20;
        }
        r
    }

    /// A free command id for menu item `item`.  `WM_COMMAND` carries only
    /// 16 bits of it, so ids are reused, in 1000..=0xFFFF.
    fn alloc_menu_id(&mut self, item: ComponentId) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            // Every id taken (64,535 items in menus at once): 0, an item
            // that does nothing, rather than a search that never ends.
            for _ in 1000..=0xFFFF {
                let mid = self.next_menu_id;
                self.next_menu_id = if mid >= 0xFFFF { 1000 } else { mid + 1 };
                if let std::collections::hash_map::Entry::Vacant(e) = s.menu_ids.entry(mid) {
                    e.insert(item);
                    return mid;
                }
            }
            0
        })
    }

    /// Frees the command ids of a destroyed menu.

    /// The item of command `chosen` from a menu built with `ids` (0: none), after the menu's
    /// bitmaps and ids are freed.
    fn menu_chosen(&mut self, chosen: u32, ids: &[u32]) -> Option<ComponentId> {
        Self::free_menu_bitmaps(std::mem::take(&mut self.menu_bitmaps));
        let item = if chosen == 0 {
            None
        } else {
            STATE.with(|s| s.borrow().menu_ids.get(&chosen).copied())
        };
        Self::free_menu_ids(ids);
        item
    }

    fn free_menu_ids(ids: &[u32]) {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            for mid in ids {
                s.menu_ids.remove(mid);
            }
        });
    }

    /// Frees item pictures made by `build_menu`.
    fn free_menu_bitmaps(bitmaps: Vec<usize>) {
        for b in bitmaps {
            unsafe {
                DeleteObject(b as HGDIOBJ);
            }
        }
    }

    /// The picture of the item last appended to `menu`, if it has one: a
    /// 32-bit bitmap with alpha, which Windows draws beside the caption.
    fn set_menu_item_picture(&mut self, app: &App, item: ComponentId, menu: HMENU) {
        let Some(img) = app.menu_item_image(item) else {
            return;
        };
        let m = metrics_at(self.menu_dpi);
        let (w, h) = (m.dev(img.width).max(1), m.dev(img.height).max(1));
        // An icon: rendered for the menu's DPI.
        let vector = crate::graphics::vector_image(img, w, h);
        let img = vector.as_deref().unwrap_or(img);
        let info = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        unsafe {
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                std::ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                return;
            }
            let out = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            for y in 0..h {
                for x in 0..w {
                    // Scaled to the screen; premultiplied alpha.
                    let px = img.pixel(
                        (x as i64 * img.width as i64 / w as i64) as i32,
                        (y as i64 * img.height as i64 / h as i64) as i32,
                    );
                    let a = px >> 24;
                    let pm = |c: u32| ((c & 0xFF) * a / 255) & 0xFF;
                    out[(y * w + x) as usize] =
                        (a << 24) | (pm(px >> 16) << 16) | (pm(px >> 8) << 8) | pm(px);
                }
            }
            let mii = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_BITMAP,
                fType: 0,
                fState: 0,
                wID: 0,
                hSubMenu: std::ptr::null_mut(),
                hbmpChecked: std::ptr::null_mut(),
                hbmpUnchecked: std::ptr::null_mut(),
                dwItemData: 0,
                dwTypeData: std::ptr::null_mut(),
                cch: 0,
                hbmpItem: bmp,
            };
            SetMenuItemInfoW(menu, (GetMenuItemCount(menu) - 1).max(0) as u32, 1, &mii);
            self.menu_bitmaps.push(bmp as usize);
        }
    }

    /// Builds a menu; the command ids its items take are added to `ids`,
    /// the item pictures it makes to `menu_bitmaps`.
    fn build_menu(
        &mut self,
        app: &App,
        container: ComponentId,
        popup: bool,
        ids: &mut Vec<u32>,
    ) -> HMENU {
        let menu = unsafe {
            if popup {
                CreatePopupMenu()
            } else {
                CreateMenu()
            }
        };
        for item in app.menu_items(container) {
            let Some(m) = app.get::<crate::menus::MenuItem>(item) else {
                continue;
            };
            if !m.visible() {
                continue;
            }
            let mut flags = MF_STRING;
            if m.checked() {
                flags |= MF_CHECKED;
            }
            if !m.enabled() {
                flags |= MF_GRAYED;
            }
            unsafe {
                if m.is_separator() {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                } else if m.count() > 0 {
                    let sub = self.build_menu(app, item, true, ids);
                    AppendMenuW(
                        menu,
                        flags | MF_POPUP,
                        sub as usize,
                        wide(m.caption()).as_ptr(),
                    );
                    self.set_menu_item_picture(app, item, menu);
                } else {
                    let mid = self.alloc_menu_id(item);
                    ids.push(mid);
                    if let Some(l) = self.menu_leaves.as_mut() {
                        l.push((item, mid));
                    }
                    let sc = m.shortcut().to_string();
                    let text = if sc.is_empty() {
                        m.caption().to_string()
                    } else {
                        format!("{}\t{}", m.caption(), sc)
                    };
                    AppendMenuW(menu, flags, mid as usize, wide(&text).as_ptr());
                    self.set_menu_item_picture(app, item, menu);
                    // A checked radio item shows a bullet; the default item
                    // is bold.
                    if m.radio_item() && m.checked() {
                        CheckMenuRadioItem(menu, mid, mid, mid, 0);
                    }
                    if m.default() {
                        SetMenuDefaultItem(menu, mid, 0);
                    }
                }
            }
        }
        menu
    }

    fn rebuild_form_menu(&mut self, app: &App, form: ComponentId, hwnd: HWND) {
        let root = app.form(form).and_then(|f| f.form().shown_menu());
        let dpi = metrics_for(hwnd).dpi;
        let sig = root.map(|m| {
            (
                app.menu_signature(m, dpi, true),
                app.menu_signature(m, dpi, false),
            )
        });
        // Nothing changed, or only `enabled`/`checked` of plain items: the
        // menu bar stays (no flicker, no new bitmaps).
        if let (Some(root), Some(sig), Some(&built), Some(&old_sig)) = (
            root,
            sig,
            self.form_menus.get(&form).map(|(m, _)| m),
            self.form_menu_sig.get(&form),
        ) && unsafe { GetMenu(hwnd) } as usize == built
        {
            if old_sig == sig {
                return;
            }
            if old_sig.1 == sig.1 {
                let mut bar_changed = false;
                for (item, mid) in self.form_menu_leaves.get(&form).into_iter().flatten() {
                    let Some(m) = app.get::<crate::menus::MenuItem>(*item) else {
                        continue;
                    };
                    unsafe {
                        EnableMenuItem(
                            built as HMENU,
                            *mid,
                            MF_BYCOMMAND | if m.enabled() { 0 } else { MF_GRAYED },
                        );
                        CheckMenuItem(
                            built as HMENU,
                            *mid,
                            MF_BYCOMMAND | if m.checked() { MF_CHECKED } else { 0 },
                        );
                    }
                    bar_changed |= m.parent == Some(root);
                }
                self.form_menu_sig.insert(form, sig);
                if bar_changed {
                    unsafe {
                        DrawMenuBar(hwnd);
                    }
                }
                return;
            }
        }
        let had_bar = self.form_menus.contains_key(&form);
        if let Some((old, ids)) = self.form_menus.remove(&form) {
            unsafe {
                SetMenu(hwnd, std::ptr::null_mut());
                DestroyMenu(old as HMENU);
            }
            Self::free_menu_ids(&ids);
        }
        Self::free_menu_bitmaps(self.form_menu_bitmaps.remove(&form).unwrap_or_default());
        self.form_menu_sig.remove(&form);
        self.form_menu_leaves.remove(&form);
        if let Some(menu) = app.form(form).and_then(|f| f.form().shown_menu()) {
            let mut ids = Vec::new();
            self.menu_dpi = dpi;
            self.menu_leaves = Some(Vec::new());
            let h = self.build_menu(app, menu, false, &mut ids);
            let leaves = self.menu_leaves.take().unwrap_or_default();
            self.form_menu_leaves.insert(form, leaves);
            if let Some(sig) = sig {
                self.form_menu_sig.insert(form, sig);
            }
            self.form_menus.insert(form, (h as usize, ids));
            let bitmaps = std::mem::take(&mut self.menu_bitmaps);
            self.form_menu_bitmaps.insert(form, bitmaps);
            unsafe {
                SetMenu(hwnd, h);
            }
        }
        unsafe {
            DrawMenuBar(hwnd);
        }
        // Showing or hiding the bar (View > Appearance > Ribbon) keeps the client area's size.
        let has_bar = self.form_menus.contains_key(&form);
        let state = app
            .form(form)
            .map_or(WindowState::Normal, |f| f.form().window_state());
        if had_bar != has_bar {
            match bar_resize(state, unsafe { window_is_snapped(hwnd) }) {
                BarResize::Resize => {
                    let want = Self::window_rect_for_form(app, form, has_bar, &metrics_for(hwnd));
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            want.left,
                            want.top,
                            want.right - want.left,
                            want.bottom - want.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                BarResize::AdjustRestore => unsafe { adjust_restore_rect(hwnd, has_bar) },
                BarResize::Keep => {}
            }
        }
    }

    /// The form's `Icon` on its window (the class's, the program's, when
    /// it has none).
    fn sync_form_icon(&mut self, app: &App, id: ComponentId, hwnd: HWND) {
        let want = app.form(id).and_then(|f| f.form().icon().cloned());
        // The icon sizes follow the window's monitor (PerMonitorV2): made
        // again after a DPI change, else the title bar stretches them.
        let dpi = metrics_for(hwnd).dpi;
        let seen = self
            .form_icon_dpi
            .insert(id, dpi)
            .unwrap_or(self.metrics.dpi);
        let same = want.as_ref() == self.form_icons.get(&id).map(|(_, _, i)| i);
        if same && (seen == dpi || (want.is_none() && shell::has_app_icon())) {
            return;
        }
        unsafe {
            let (nb, ns) = (
                GetSystemMetricsForDpi(SM_CXICON, dpi as UINT),
                GetSystemMetricsForDpi(SM_CXSMICON, dpi as UINT),
            );
            let (big, small) = match &want {
                Some(img) => (
                    tray::make_icon(img, nb) as usize,
                    tray::make_icon(img, ns) as usize,
                ),
                // The program's icon (resource 1) at the right size: shared
                // handles, the system owns them.
                None if !shell::has_app_icon() => {
                    let own = |n: i32| {
                        LoadImageW(
                            self.hinstance,
                            std::ptr::without_provenance::<u16>(1),
                            IMAGE_ICON,
                            n,
                            n,
                            0x8000, /* LR_SHARED */
                        ) as usize
                    };
                    (own(nb), own(ns))
                }
                None => (0, 0),
            };
            SendMessageW(hwnd, WM_SETICON, 1, big as LPARAM);
            SendMessageW(hwnd, WM_SETICON, 0, small as LPARAM);
            if let Some((b, s, _)) = self.form_icons.remove(&id) {
                DestroyIcon(b as HICON);
                DestroyIcon(s as HICON);
            }
            if let Some(img) = want {
                self.form_icons.insert(id, (big, small, img));
            }
        }
    }

    fn apply_font(&self, app: &App, id: ComponentId, hwnd: HWND) {
        let font = app.effective_font(id);
        // At the DPI of the window: `WM_SETFONT` again after a DPI change.
        let h = metrics_for(hwnd).font(&font);
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, h as usize, 1);
        }
    }
}

impl Widgetset for Win32Widgetset {
    fn name(&self) -> &'static str {
        "win32"
    }

    fn init(&mut self) -> ScreenInfo {
        self.register_classes();
        unsafe {
            let m = &self.metrics;
            ScreenInfo {
                width: m.logical(GetSystemMetrics(SM_CXSCREEN)),
                height: m.logical(GetSystemMetrics(SM_CYSCREEN)),
                pixels_per_inch: m.dpi,
            }
        }
    }

    fn work_areas(&self) -> Vec<Rect> {
        let mut found: Vec<(RECT, bool)> = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(monitor_proc),
                &mut found as *mut _ as LPARAM,
            );
        }
        // Primary first; the order of the others is the system's.
        crate::utils::small_sort_by_key(&mut found, |(_, primary)| !*primary);
        // At the DPI of screen coordinates (poll_events keeps it current).
        let m = &self.metrics;
        found
            .into_iter()
            .map(|(r, _)| m.logical_rect(Rect::new(r.left, r.top, r.right, r.bottom)))
            .collect()
    }

    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>) {
        let _g = AppGuard::set(app);
        // WIN32-16: the brush cache has one entry per color ever asked for;
        // trim it here, outside every window procedure and paint (a brush
        // is only used for the length of one paint or WM_CTLCOLOR answer).
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.brushes.len() > 256 {
                for (_, h) in s.brushes.drain() {
                    unsafe { DeleteObject(h as HGDIOBJ) };
                }
            }
        });
        let pending: Vec<ComponentId> =
            STATE.with(|s| std::mem::take(&mut s.borrow_mut().needs_paint));
        for id in pending {
            if let Some(h) = hwnd_of(id) {
                unsafe {
                    InvalidateRect(h, std::ptr::null(), 0);
                }
            }
        }
        self.pump();
        // Text is measured at the DPI screen coordinates use (the active
        // form), which a DPI change may have moved.
        self.metrics = metrics();
        self.trays.restore_if_needed(self.hinstance);
        #[cfg(feature = "accessibility")]
        access::flush(app);
        STATE.with(|s| out.append(&mut s.borrow_mut().events));
    }

    fn wait_event(&mut self, app: &App, timeout: Option<Duration>) {
        let _g = AppGuard::set(app);
        let ms = timeout.map_or(INFINITE, |t| t.as_millis().min(u32::MAX as u128) as u32);
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, ms, QS_ALLINPUT);
        }
    }

    fn terminate(&mut self) {
        self.quit = true;
    }

    /// A thread message wakes `MsgWaitForMultipleObjects` (the pump drops
    /// it), so output streamed from a worker shows at once.
    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let thread = unsafe { GetCurrentThreadId() };
        Some(std::sync::Arc::new(move || unsafe {
            PostThreadMessageW(thread, 0x8000 + 0x3F, 0, 0); // WM_APP + 0x3F
        }))
    }

    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        self.register_classes();
        let c = app.control(id).unwrap();
        let parent = c.ctl().parent();
        let is_top_form = c.as_form().is_some() && parent.is_none();
        let kind = c.native_kind();
        let text = wide(c.ctl().text());
        let parent_hwnd = parent.and_then(hwnd_of).unwrap_or(std::ptr::null_mut());
        // A new form is placed at the DPI of the screen coordinates; a
        // child window has the DPI of its parent.
        let m0 = if is_top_form {
            metrics()
        } else {
            metrics_for(parent_hwnd)
        };
        let has_menu = c.as_form().and_then(|f| f.form().shown_menu()).is_some();
        let hwnd = unsafe {
            if is_top_form {
                let (style, ex) = Self::form_style(app, id);
                let r = Self::window_rect_for_form(app, id, has_menu, &m0);
                let use_default = c.as_form().is_some_and(|f| {
                    matches!(
                        f.form().position(),
                        Position::Default | Position::DefaultPosOnly
                    )
                });
                CreateWindowExW(
                    ex | WS_EX_CONTROLPARENT,
                    self.form_class.as_ptr(),
                    text.as_ptr(),
                    style | WS_CLIPCHILDREN,
                    if use_default { CW_USEDEFAULT } else { r.left },
                    if use_default { CW_USEDEFAULT } else { r.top },
                    r.right - r.left,
                    r.bottom - r.top,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    self.hinstance,
                    std::ptr::null(),
                )
            } else {
                // An overlay gets a zero-sized window: it only holds the
                // keyboard focus; its marks are separate windows.
                let r = if kind == NativeKind::Overlay {
                    Rect::default()
                } else {
                    m0.dev_rect(Self::child_rect(app, id))
                };
                let base = WS_CHILD | WS_CLIPSIBLINGS;
                let tab = if c.ctl().tab_stop() { WS_TABSTOP } else { 0 };
                let (class, style, ex): (Vec<u16>, u32, u32) = match kind {
                    NativeKind::Button => {
                        let def = app
                            .get::<crate::stdctrls::Button>(id)
                            .is_some_and(|b| b.default);
                        (
                            wide("BUTTON"),
                            if def { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON },
                            0,
                        )
                    }
                    NativeKind::CheckBox => {
                        let grayed = app.get::<CheckBox>(id).is_some_and(|b| b.allow_grayed);
                        (
                            wide("BUTTON"),
                            if grayed { BS_3STATE } else { BS_CHECKBOX },
                            0,
                        )
                    }
                    NativeKind::RadioButton => (wide("BUTTON"), BS_RADIOBUTTON, 0),
                    NativeKind::Edit => {
                        let e = app.get::<Edit>(id);
                        let mut s = ES_LEFT | ES_AUTOHSCROLL;
                        if e.is_some_and(|e| e.read_only) {
                            s |= ES_READONLY;
                        }
                        if e.is_some_and(|e| e.password_char.is_some()) {
                            s |= ES_PASSWORD;
                        }
                        (
                            wide("EDIT"),
                            s | edits::create_style(app, id),
                            WS_EX_CLIENTEDGE,
                        )
                    }
                    NativeKind::Memo => {
                        let m = app.get::<Memo>(id);
                        let mut s = ES_LEFT | ES_MULTILINE | ES_AUTOVSCROLL;
                        let bars = m.map_or(ScrollStyle::None, |m| m.scroll_bars);
                        if matches!(
                            bars,
                            ScrollStyle::Vertical
                                | ScrollStyle::Both
                                | ScrollStyle::AutoVertical
                                | ScrollStyle::AutoBoth
                        ) {
                            s |= WS_VSCROLL;
                        }
                        if m.is_some_and(|m| m.want_returns) {
                            s |= ES_WANTRETURN;
                        }
                        if m.is_some_and(|m| m.read_only) {
                            s |= ES_READONLY;
                        }
                        if m.is_some_and(|m| !m.word_wrap) {
                            s |= ES_AUTOHSCROLL;
                            if matches!(
                                bars,
                                ScrollStyle::Horizontal
                                    | ScrollStyle::Both
                                    | ScrollStyle::AutoHorizontal
                                    | ScrollStyle::AutoBoth
                            ) {
                                s |= WS_HSCROLL;
                            }
                        }
                        (
                            wide("EDIT"),
                            s | edits::create_style(app, id),
                            WS_EX_CLIENTEDGE,
                        )
                    }
                    NativeKind::ListBox => (
                        wide("LISTBOX"),
                        lists::listbox_style(app, id),
                        WS_EX_CLIENTEDGE,
                    ),
                    NativeKind::ComboBox => {
                        let style = match app.get::<ComboBox>(id).map(|c| c.style) {
                            Some(ComboBoxStyle::DropDownList) => CBS_DROPDOWNLIST,
                            Some(ComboBoxStyle::Simple) => CBS_SIMPLE,
                            _ => CBS_DROPDOWN,
                        };
                        (
                            wide("COMBOBOX"),
                            style | CBS_AUTOHSCROLL | CBS_HASSTRINGS | WS_VSCROLL,
                            0,
                        )
                    }
                    NativeKind::ProgressBar => {
                        let p = app.get::<ProgressBar>(id);
                        let vertical = p.is_some_and(|p| {
                            p.orientation == crate::extctrls::ProgressBarOrientation::Vertical
                        });
                        let smooth = p.is_some_and(|p| p.smooth);
                        (
                            wide("msctls_progress32"),
                            if smooth { PBS_SMOOTH } else { 0 }
                                | if vertical { PBS_VERTICAL } else { 0 },
                            0,
                        )
                    }
                    NativeKind::ScrollBox => (
                        self.ctrl_class.clone(),
                        WS_CLIPCHILDREN
                            | if c.ctl().border_style() == BorderStyle::Single {
                                WS_BORDER
                            } else {
                                0
                            },
                        0,
                    ),
                    // An embedded form (the designer's) is sunken; an MDI
                    // child's frame is CCL's own.
                    _ => (
                        self.ctrl_class.clone(),
                        WS_CLIPCHILDREN,
                        if c.as_form().is_some()
                            && parent
                                .and_then(|p| app.get::<crate::mdi::MdiFrame>(p))
                                .is_none()
                        {
                            WS_EX_CLIENTEDGE
                        } else {
                            0
                        },
                    ),
                };
                let style = style | indicators::create_style(app, id, kind);
                CreateWindowExW(
                    ex,
                    class.as_ptr(),
                    text.as_ptr(),
                    base | style | tab,
                    r.left,
                    r.top,
                    r.width(),
                    r.height(),
                    parent_hwnd,
                    std::ptr::null_mut(),
                    self.hinstance,
                    std::ptr::null(),
                )
            }
        };
        if hwnd.is_null() {
            // Out of window handles (the per-process quota) or a parent
            // that is gone: the control stays without a window, which
            // every lookup handles, instead of registering handle 0.
            eprintln!(
                "CCL: no window for {} (CreateWindowEx failed, error {})",
                app.debug_name(id),
                unsafe { GetLastError() }
            );
            return NativeHandle(0);
        }
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.hwnd_to_id.insert(hwnd as usize, id);
            s.id_to_hwnd.insert(id, hwnd as usize);
            if c.as_form().is_some() {
                s.forms.insert(id, is_top_form);
            }
        });
        if is_top_form {
            // PerMonitorV2: made on a monitor with another DPI, it takes
            // the size it has there; the application learns its DPI.
            let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
            if dpi > 0 && dpi != m0.dpi {
                let r = Self::window_rect_for_form(app, id, has_menu, &metrics_at(dpi));
                unsafe {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            push(InputEvent::DpiChanged {
                form: id,
                ppi: if dpi > 0 { dpi } else { m0.dpi },
            });
            // Focus rectangles hidden or shown by the last input (mouse:
            // hidden), as a dialog box starts.
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_CHANGEUISTATE,
                    make_wparam(UIS_INITIALIZE, UISF_HIDEFOCUS),
                    0,
                );
            }
        }
        if let Some(h) = theme::HOOKS.get() {
            (h.created)(app, id, hwnd, kind, is_top_form);
        }
        if is_top_form && let Some(h) = chrome::HOOKS.get() {
            (h.sync_form)(app, id, hwnd);
        }
        #[cfg(feature = "accessibility")]
        access::created(app, id, hwnd, kind, is_top_form);
        #[cfg(feature = "i18n")]
        bidi::created(app, id, hwnd, is_top_form);
        let native = !is_top_form && is_native_kind(kind);
        if native {
            unsafe {
                SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0);
            }
        }
        self.apply_font(app, id, hwnd);
        if !is_top_form {
            restack_children(app, parent);
        } else if app
            .form(id)
            .is_some_and(|f| f.form().form_style() == FormStyle::StayOnTop)
        {
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        NativeHandle(hwnd as u64)
    }

    fn destroy_handle(&mut self, _app: &App, id: ComponentId, handle: NativeHandle) {
        let hwnd = handle.0 as HWND;
        // WIN32-06: a modal form destroyed inside its loop must not leave
        // the other windows disabled.  (Before `STATE` forgets the window.)
        self.release_modal(id);
        if let Some(h) = chrome::HOOKS.get() {
            (h.forget)(hwnd);
        }
        if let Some((_, _, wins)) = self.overlays.remove(&id) {
            for w in wins {
                unsafe {
                    if IsWindow(w as HWND) != 0 {
                        DestroyWindow(w as HWND);
                    }
                }
                STATE.with(|s| s.borrow_mut().mark_paint.remove(&w));
            }
        }
        if let Some((m, ids)) = self.form_menus.remove(&id) {
            unsafe {
                SetMenu(hwnd, std::ptr::null_mut());
                DestroyMenu(m as HMENU);
            }
            Self::free_menu_ids(&ids);
        }
        Self::free_menu_bitmaps(self.form_menu_bitmaps.remove(&id).unwrap_or_default());
        self.form_menu_sig.remove(&id);
        self.form_menu_leaves.remove(&id);
        self.list_items.remove(&id);
        self.form_icon_dpi.remove(&id);
        if let Some((big, small, _)) = self.form_icons.remove(&id) {
            unsafe {
                DestroyIcon(big as HICON);
                DestroyIcon(small as HICON);
            }
        }
        // Whether `hwnd` is still this control's window: one destroyed with
        // its parent was forgotten (`WM_NCDESTROY`), and Windows may have
        // given its handle to a new window since, which must live on.
        let mine = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let mine = !hwnd.is_null() && s.hwnd_to_id.get(&(hwnd as usize)) == Some(&id);
            if mine {
                s.hwnd_to_id.remove(&(hwnd as usize));
            }
            if s.id_to_hwnd.get(&id) == Some(&(hwnd as usize)) {
                s.id_to_hwnd.remove(&id);
            }
            s.forms.remove(&id);
            s.menu_ids.retain(|_, v| *v != id);
            s.dropped.remove(&id);
            mine
        });
        // Only map work: also for a window that is already gone (destroyed
        // with its parent), whose adapter would otherwise stay.
        #[cfg(feature = "accessibility")]
        if mine {
            access::destroyed(hwnd);
        }
        unsafe {
            if mine && IsWindow(hwnd) != 0 {
                // A no-op for windows that were never subclassed.
                RemoveWindowSubclass(hwnd, Some(subclass_proc), 1);
                DestroyWindow(hwnd);
            }
        }
    }

    fn begin_sync_round(&mut self) {
        self.batch = Some(Vec::new());
    }

    /// Applies the round's moves and resizes with one `DeferWindowPos` batch
    /// per parent (parents before their children): each window is placed
    /// once, at its final size, and what the moves uncover is repainted
    /// once.  Windows already in place are left alone.
    fn end_sync_round(&mut self, _app: &App) {
        let Some(mut moves) = self.batch.take() else {
            return;
        };
        if moves.is_empty() {
            return;
        }
        unsafe {
            let depth = |h: HWND| {
                let mut d = 0;
                let mut p = GetParent(h);
                while !p.is_null() && d < 64 {
                    d += 1;
                    p = GetParent(p);
                }
                d
            };
            // The last request for a window wins.
            let mut seen = std::collections::HashSet::new();
            moves.reverse();
            moves.retain(|m| seen.insert(m.0));
            moves.reverse();
            moves.retain(|(h, r, _)| {
                let h = *h as HWND;
                if IsWindow(h) == 0 {
                    return false;
                }
                let mut cur = RECT::default();
                GetWindowRect(h, &mut cur);
                let parent = GetParent(h);
                if !parent.is_null() {
                    MapWindowPoints(
                        std::ptr::null_mut(),
                        parent,
                        (&mut cur as *mut RECT).cast(),
                        2,
                    );
                }
                (cur.left, cur.top, cur.right, cur.bottom) != (r.left, r.top, r.right, r.bottom)
            });
            moves.sort_by_key(|(h, _, _)| (depth(*h as HWND), GetParent(*h as HWND) as usize));
            let mut i = 0;
            while i < moves.len() {
                let parent = GetParent(moves[i].0 as HWND);
                let mut j = i;
                while j < moves.len() && GetParent(moves[j].0 as HWND) == parent {
                    j += 1;
                }
                let mut dwp = BeginDeferWindowPos((j - i) as i32);
                for (h, r, f) in &moves[i..j] {
                    if dwp == 0 {
                        break;
                    }
                    dwp = DeferWindowPos(
                        dwp,
                        *h as HWND,
                        std::ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        *f,
                    );
                }
                if dwp != 0 {
                    EndDeferWindowPos(dwp);
                } else {
                    // The batch was refused (it is dropped whole): one by one.
                    for (h, r, f) in &moves[i..j] {
                        SetWindowPos(
                            *h as HWND,
                            std::ptr::null_mut(),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            *f,
                        );
                    }
                }
                i = j;
            }
        }
    }

    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        let Some(c) = app.control(id) else { return };
        let Some(hwnd) = hwnd_of(id) else { return };
        let is_top_form = STATE
            .with(|s| s.borrow().forms.get(&id).copied())
            .unwrap_or(false);
        let kind = c.native_kind();
        unsafe {
            if dirty.contains(Dirty::CONTENT) && is_top_form {
                self.rebuild_form_menu(app, id, hwnd);
                self.sync_form_icon(app, id, hwnd);
                let on_top = app
                    .form(id)
                    .is_some_and(|f| f.form().form_style() == FormStyle::StayOnTop);
                if on_top != (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0) {
                    SetWindowPos(
                        hwnd,
                        if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                shell::sync_form(app, id, hwnd);
                if let Some(h) = chrome::HOOKS.get() {
                    (h.sync_form)(app, id, hwnd);
                }
            }
            if dirty.contains(Dirty::BOUNDS) {
                if is_top_form {
                    let has_menu = self.form_menus.contains_key(&id);
                    let want = Self::window_rect_for_form(app, id, has_menu, &metrics_for(hwnd));
                    let mut cur = RECT::default();
                    GetWindowRect(hwnd, &mut cur);
                    if cur.left != want.left
                        || cur.top != want.top
                        || cur.right - cur.left != want.right - want.left
                        || cur.bottom - cur.top != want.bottom - want.top
                    {
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            want.left,
                            want.top,
                            want.right - want.left,
                            want.bottom - want.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                } else if kind != NativeKind::Overlay {
                    // A container moving or resizing ends its transition.
                    #[cfg(feature = "animation")]
                    transition::bounds_changed(id);
                    let r = metrics_for(hwnd).dev_rect(Self::child_rect(app, id));
                    // A control dragged in the designer repaints where it
                    // lands: copying its old pixels would copy the overlay
                    // marks drawn over it too.
                    let designing = app.get_dyn(id).is_some_and(|d| d.base().is_designing());
                    let copy = if designing { SWP_NOCOPYBITS } else { 0 };
                    let mut old = RECT::default();
                    let parent = GetParent(hwnd);
                    if designing && !parent.is_null() {
                        GetWindowRect(hwnd, &mut old);
                        MapWindowPoints(
                            std::ptr::null_mut(),
                            parent,
                            (&mut old as *mut RECT).cast(),
                            2,
                        );
                    }
                    match self.batch.as_mut() {
                        Some(b) if !designing => b.push((
                            hwnd as usize,
                            RECT {
                                left: r.left,
                                top: r.top,
                                right: r.left + r.width(),
                                bottom: r.top + r.height(),
                            },
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        )),
                        _ => {
                            SetWindowPos(
                                hwnd,
                                std::ptr::null_mut(),
                                r.left,
                                r.top,
                                r.width(),
                                r.height(),
                                SWP_NOZORDER | SWP_NOACTIVATE | copy,
                            );
                        }
                    }
                    // During a drag, mouse moves keep coming and WM_PAINT
                    // waits behind them: the uncovered place and the
                    // control are painted now, or a trail stays until the
                    // drop.
                    if designing
                        && !parent.is_null()
                        && (old.left != r.left
                            || old.top != r.top
                            || old.right != r.right
                            || old.bottom != r.bottom)
                    {
                        RedrawWindow(
                            parent,
                            &old,
                            std::ptr::null_mut(),
                            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                        );
                        RedrawWindow(
                            hwnd,
                            std::ptr::null(),
                            std::ptr::null_mut(),
                            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                        );
                    }
                }
            }
            if dirty.contains(Dirty::TEXT) {
                let text = match kind {
                    NativeKind::Memo => app
                        .get::<Memo>(id)
                        .map(|m| m.lines().as_slice().join("\r\n"))
                        .unwrap_or_default(),
                    _ => c.ctl().text().to_string(),
                };
                if window_text(hwnd) != text {
                    SetWindowTextW(hwnd, wide(&text).as_ptr());
                }
            }
            if dirty.contains(Dirty::FONT) {
                self.apply_font(app, id, hwnd);
            }
            if dirty.contains(Dirty::ENABLED) {
                EnableWindow(hwnd, app.is_enabled(id) as BOOL);
            }
            if dirty.contains(Dirty::CONTENT) {
                // Button styles a live button can change.
                let button_style = match kind {
                    NativeKind::Button => Some(
                        if app
                            .get::<crate::stdctrls::Button>(id)
                            .is_some_and(|b| b.default)
                        {
                            BS_DEFPUSHBUTTON
                        } else {
                            BS_PUSHBUTTON
                        },
                    ),
                    NativeKind::CheckBox => {
                        Some(if app.get::<CheckBox>(id).is_some_and(|b| b.allow_grayed) {
                            BS_3STATE
                        } else {
                            BS_CHECKBOX
                        })
                    }
                    _ => None,
                };
                if let Some(bs) = button_style
                    && (GetWindowLongW(hwnd, GWL_STYLE) as u32) & 0xF != bs
                {
                    SendMessageW(hwnd, BM_SETSTYLE, bs as usize, 1);
                }
                match kind {
                    NativeKind::CheckBox => {
                        let st = app
                            .get::<CheckBox>(id)
                            .map_or(CheckBoxState::Unchecked, |b| b.state());
                        let v = match st {
                            CheckBoxState::Unchecked => BST_UNCHECKED,
                            CheckBoxState::Checked => BST_CHECKED,
                            CheckBoxState::Grayed => BST_INDETERMINATE,
                        };
                        SendMessageW(hwnd, BM_SETCHECK, v, 0);
                    }
                    NativeKind::RadioButton => {
                        let on = app.get::<RadioButton>(id).is_some_and(|r| r.checked());
                        SendMessageW(
                            hwnd,
                            BM_SETCHECK,
                            if on { BST_CHECKED } else { BST_UNCHECKED },
                            0,
                        );
                    }
                    NativeKind::ListBox => {
                        if let Some(l) = app.get::<ListBox>(id) {
                            // Only an item change rebuilds the list (which
                            // would lose its scroll position); a selection
                            // change only moves the selection.
                            let items = l.items().as_slice();
                            let old = self.list_items.get(&id);
                            if old.map(Vec::as_slice) != Some(items) {
                                // Lines appended to a log only add the new ones.
                                let keep = match old {
                                    Some(o) if o.len() <= items.len() && items.starts_with(o) => {
                                        o.len()
                                    }
                                    _ => {
                                        SendMessageW(hwnd, LB_RESETCONTENT, 0, 0);
                                        0
                                    }
                                };
                                for item in &items[keep..] {
                                    SendMessageW(
                                        hwnd,
                                        LB_ADDSTRING,
                                        0,
                                        wide(item).as_ptr() as LPARAM,
                                    );
                                }
                                // Only the new lines are copied.
                                if keep > 0
                                    && let Some(o) = self.list_items.get_mut(&id)
                                {
                                    o.extend_from_slice(&items[keep..]);
                                } else {
                                    self.list_items.insert(id, items.to_vec());
                                }
                            }
                            // `ItemHeight` 0 keeps the native font-based height.
                            let ih = metrics_for(hwnd).dev(l.item_height);
                            if l.item_height > 0
                                && SendMessageW(hwnd, LB_GETITEMHEIGHT, 0, 0) as i32 != ih
                            {
                                SendMessageW(hwnd, LB_SETITEMHEIGHT, 0, ih as LPARAM);
                                InvalidateRect(hwnd, std::ptr::null(), 1);
                            }
                            if l.multi_select {
                                for i in 0..l.count() {
                                    if (SendMessageW(hwnd, LB_GETSEL, i, 0) > 0) != l.selected(i) {
                                        SendMessageW(
                                            hwnd,
                                            LB_SETSEL,
                                            l.selected(i) as usize,
                                            i as LPARAM,
                                        );
                                    }
                                }
                            } else if SendMessageW(hwnd, LB_GETCURSEL, 0, 0) as i32
                                != l.item_index()
                            {
                                SendMessageW(hwnd, LB_SETCURSEL, l.item_index() as usize, 0);
                            }
                            if l.top_index_pending.replace(false) {
                                let mut top = l.top_index();
                                // The last item at the bottom, by the native list's own row height and client height.
                                if l.end_pending.replace(false) {
                                    let ih =
                                        (SendMessageW(hwnd, LB_GETITEMHEIGHT, 0, 0) as i32).max(1);
                                    let mut rc = RECT::default();
                                    GetClientRect(hwnd, &mut rc);
                                    top = (l.count() as i32 - ((rc.bottom - rc.top) / ih).max(1))
                                        .max(0);
                                }
                                SendMessageW(hwnd, LB_SETTOPINDEX, top as usize, 0);
                            }
                        }
                    }
                    NativeKind::ComboBox => {
                        if let Some(cb) = app.get::<ComboBox>(id) {
                            let items = cb.items().as_slice();
                            if self.list_items.get(&id).map(Vec::as_slice) != Some(items) {
                                SendMessageW(hwnd, CB_RESETCONTENT, 0, 0);
                                for item in items {
                                    SendMessageW(
                                        hwnd,
                                        CB_ADDSTRING,
                                        0,
                                        wide(item).as_ptr() as LPARAM,
                                    );
                                }
                                self.list_items.insert(id, items.to_vec());
                            }
                            if SendMessageW(hwnd, CB_GETCURSEL, 0, 0) as i32 != cb.item_index() {
                                SendMessageW(hwnd, CB_SETCURSEL, cb.item_index() as usize, 0);
                            }
                            if cb.item_index() < 0 && window_text(hwnd) != cb.text() {
                                SetWindowTextW(hwnd, wide(cb.text()).as_ptr());
                            }
                            // Compared with the last known native state, so a
                            // list the user opened is not closed again before
                            // the model has heard of it.
                            let dropped = STATE
                                .with(|s| s.borrow().dropped.get(&id).copied())
                                .unwrap_or(false);
                            if dropped != cb.dropped_down() {
                                STATE
                                    .with(|s| s.borrow_mut().dropped.insert(id, cb.dropped_down()));
                                SendMessageW(hwnd, CB_SHOWDROPDOWN, cb.dropped_down() as usize, 0);
                            }
                        }
                    }
                    NativeKind::ProgressBar => {
                        if let Some(p) = app.get::<ProgressBar>(id) {
                            SendMessageW(hwnd, PBM_SETRANGE32, p.min() as usize, p.max() as LPARAM);
                            SendMessageW(hwnd, PBM_SETPOS, p.position() as usize, 0);
                        }
                    }
                    NativeKind::Edit | NativeKind::Memo => {
                        let text = match kind {
                            NativeKind::Memo => app
                                .get::<Memo>(id)
                                .map(|m| m.lines().as_slice().join("\r\n"))
                                .unwrap_or_default(),
                            _ => c.ctl().text().to_string(),
                        };
                        if window_text(hwnd) != text {
                            SetWindowTextW(hwnd, wide(&text).as_ptr());
                        }
                        let props = match (app.get::<Edit>(id), app.get::<Memo>(id)) {
                            (Some(e), _) => Some((e.read_only, e.max_length, e.password_char)),
                            (_, Some(m)) => Some((m.read_only, m.max_length, None)),
                            _ => None,
                        };
                        if kind == NativeKind::Memo {
                            // ES_WANTRETURN is one of the few edit styles a
                            // live window takes.
                            let want = app.get::<Memo>(id).is_some_and(|m| m.want_returns);
                            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                            if (style & ES_WANTRETURN != 0) != want {
                                SetWindowLongPtrW(
                                    hwnd,
                                    GWL_STYLE,
                                    (if want {
                                        style | ES_WANTRETURN
                                    } else {
                                        style & !ES_WANTRETURN
                                    }) as i32 as isize,
                                );
                            }
                        }
                        if let Some((read_only, max_length, password)) = props {
                            SendMessageW(hwnd, EM_SETREADONLY, read_only as usize, 0);
                            SendMessageW(hwnd, EM_SETLIMITTEXT, max_length.max(0) as usize, 0);
                            if kind == NativeKind::Edit {
                                // UTF-16 only: a password char outside the BMP
                                // falls back to '*'.
                                let pw = password.map_or(0, |c| {
                                    if (c as u32) <= 0xFFFF {
                                        c as usize
                                    } else {
                                        '*' as usize
                                    }
                                });
                                if SendMessageW(hwnd, EM_GETPASSWORDCHAR, 0, 0) as usize != pw {
                                    SendMessageW(hwnd, EM_SETPASSWORDCHAR, pw, 0);
                                    InvalidateRect(hwnd, std::ptr::null(), 1);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            indicators::sync_control(app, id, hwnd, kind, dirty);
            edits::sync(app, id, hwnd, dirty);
            lists::sync(app, id, kind, hwnd, dirty);
            if dirty.contains(Dirty::VISIBLE) {
                let visible = c.ctl().visible();
                if is_top_form {
                    let state = app
                        .form(id)
                        .map_or(WindowState::Normal, |f| f.form().window_state());
                    let cmd = if !visible {
                        SW_HIDE
                    } else {
                        match state {
                            WindowState::Minimized => SW_SHOWMINIMIZED,
                            WindowState::Maximized | WindowState::FullScreen => SW_SHOWMAXIMIZED,
                            WindowState::Normal => SW_SHOWNORMAL,
                        }
                    };
                    // A window that fades in starts transparent.
                    #[cfg(feature = "animation")]
                    if visible {
                        transition::before_show(id, hwnd);
                    }
                    ShowWindow(hwnd, cmd);
                } else {
                    ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
                }
            }
            if dirty.contains(Dirty::PAINT | Dirty::COLOR | Dirty::FONT) {
                InvalidateRect(hwnd, std::ptr::null(), 1);
            }
            // A box that was just resized has not had its Size message yet,
            // so its range (and what it scrolls) still fits the old size:
            // bars decided now would flash on and off again.  The Size
            // message marks it for painting, and the next round of the sync
            // decides the bars from the settled range.
            let resizing = c.ctl().sized && dirty.contains(Dirty::BOUNDS);
            if kind == NativeKind::ScrollBox
                && !resizing
                && dirty.contains(Dirty::CONTENT | Dirty::BOUNDS | Dirty::PAINT)
            {
                let (h, v) = c.scroll_bars();
                // Showing or hiding a bar changes the frame, which repaints
                // everything inside: only when it really changes.
                let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                for (bar, info, flag) in [(SB_HORZ, h, WS_HSCROLL), (SB_VERT, v, WS_VSCROLL)] {
                    let shown = style & flag != 0;
                    match info {
                        Some(i) => {
                            let si = SCROLLINFO {
                                cbSize: std::mem::size_of::<SCROLLINFO>() as UINT,
                                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                                nMin: 0,
                                nMax: (i.range - 1).max(0),
                                nPage: i.page.max(0) as UINT,
                                nPos: i.position,
                                nTrackPos: 0,
                            };
                            if !shown {
                                ShowScrollBar(hwnd, bar, 1);
                            }
                            let mut cur = SCROLLINFO {
                                cbSize: si.cbSize,
                                fMask: si.fMask,
                                ..std::mem::zeroed()
                            };
                            GetScrollInfo(hwnd, bar, &mut cur);
                            if !shown
                                || (cur.nMax, cur.nPage, cur.nPos) != (si.nMax, si.nPage, si.nPos)
                            {
                                SetScrollInfo(hwnd, bar, &si, 1);
                            }
                        }
                        None if shown => {
                            ShowScrollBar(hwnd, bar, 0);
                        }
                        None => {}
                    }
                }
            }
            if dirty.contains(Dirty::ZORDER) {
                if is_top_form {
                    restack_children(app, Some(id));
                } else {
                    restack_children(app, c.ctl().parent());
                }
            }
            if dirty.contains(Dirty::CURSOR) {
                // Windows only asks for the cursor when the mouse moves; show a
                // changed cursor at once if the mouse is over this control.
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                if WindowFromPoint(pt) == hwnd {
                    let h = cursor_handle(c.ctl().cursor()).unwrap_or_else(|| {
                        LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16)
                    });
                    SetCursor(h);
                }
            }
        }
    }

    fn show_hint(&mut self, app: &App, text: Option<&str>, form: ComponentId, pos: Point) {
        unsafe {
            let Some(text) = text else {
                if self.hint_window != 0 {
                    ShowWindow(self.hint_window as HWND, SW_HIDE);
                }
                return;
            };
            if self.hint_window == 0 || IsWindow(self.hint_window as HWND) == 0 {
                self.hint_window = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    self.hint_class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    self.hinstance,
                    std::ptr::null(),
                ) as usize;
            }
            let Some(fh) = hwnd_of(form) else { return };
            STATE.with(|s| s.borrow_mut().hint_text = text.to_string());
            let m = metrics_for(fh);
            STATE.with(|s| s.borrow_mut().hint_dpi = m.dpi);
            let size = if crate::styles::tokens::chrome() {
                let t = crate::styles::tokens::current();
                let l = crate::richhint::Hint::parse(text).layout(&*m, &Font::default(), &t);
                Size::new(l.size.cx - 10, l.size.cy - 6)
            } else {
                m.text_extent(text, &Font::default())
            };
            let mut pt = POINT {
                x: m.dev(pos.x),
                y: m.dev(pos.y),
            };
            ClientToScreen(fh, &mut pt);
            let h = self.hint_window as HWND;
            let (w, ht) = (m.dev(size.cx + 10), m.dev(size.cy + 6));
            let (mut x, mut y) = (pt.x, pt.y + m.dev(20));
            // Beside the owner, never over it or the list it opens (see `hintplace::place`), in device pixels.
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
                ..Default::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(fh, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                let work = mi.rcWork;
                // Client origin on screen, in device pixels: the anchor's client coordinates scale and shift.
                let mut o = POINT::default();
                ClientToScreen(fh, &mut o);
                let anchor = app.hint_anchor(pos).map(|v| m.dev(v)).offset(o.x, o.y);
                let area = Rect::new(work.left, work.top, work.right, work.bottom);
                let r = crate::hintplace::place(
                    &anchor,
                    Size::new(w, ht),
                    area,
                    m.dev(crate::hintplace::GAP),
                    m.dev(crate::hintplace::POINTER_HEIGHT),
                );
                (x, y) = (r.left, r.top);
            }
            SetWindowPos(h, HWND_TOPMOST, x, y, w, ht, SWP_NOACTIVATE);
            InvalidateRect(h, std::ptr::null(), 1);
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }

    fn show_drag_image(&mut self, _app: &App, image: Option<&Image>) {
        unsafe {
            let Some(image) = image else {
                if self.drag_window != 0 {
                    ShowWindow(self.drag_window as HWND, SW_HIDE);
                }
                self.drag_image = None;
                return;
            };
            if self.drag_window == 0 || IsWindow(self.drag_window as HWND) == 0 {
                self.drag_window = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT,
                    self.hint_class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    self.hinstance,
                    std::ptr::null(),
                ) as usize;
                self.drag_image = None;
            }
            let hwnd = self.drag_window as HWND;
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            // Below and right of the pointer, like a dragged file's image.
            let pos = POINT {
                x: pt.x + dev(12),
                y: pt.y + dev(16),
            };
            if self.drag_image.as_ref() == Some(image) {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    pos.x,
                    pos.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                return;
            }
            // Scale to device pixels (Scale2x for the pixel art), then
            // premultiply for the per-pixel alpha of UpdateLayeredWindow.
            let m = metrics();
            let scaled = canvas::upscale(image, m.scale.round().max(1.0) as i32);
            let (w, h) = (m.dev(image.width).max(1), m.dev(image.height).max(1));
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                mem,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if !bmp.is_null() && !bits.is_null() {
                let out = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
                for y in 0..h {
                    for x in 0..w {
                        let px = scaled.pixel(
                            (x as i64 * scaled.width as i64 / w as i64) as i32,
                            (y as i64 * scaled.height as i64 / h as i64) as i32,
                        );
                        let a = px >> 24;
                        let pm = |c: u32| ((c & 0xFF) * a / 255) & 0xFF;
                        out[(y * w + x) as usize] =
                            (a << 24) | (pm(px >> 16) << 16) | (pm(px >> 8) << 8) | pm(px);
                    }
                }
                let old = SelectObject(mem, bmp);
                let size = SIZE { cx: w, cy: h };
                let src = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA,
                };
                UpdateLayeredWindow(hwnd, screen, &pos, &size, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
                DeleteObject(bmp);
            }
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                pos.x,
                pos.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.drag_image = Some(image.clone());
        }
    }

    fn set_overlay(&mut self, app: &App, overlay: ComponentId, marks: &[OverlayMark]) {
        let Some(c) = app.control(overlay) else {
            return;
        };
        let Some(parent) = c.ctl().parent() else {
            return;
        };
        let Some(phwnd) = hwnd_of(parent) else { return };
        let origin = app
            .control(parent)
            .map(|p| p.client_origin())
            .unwrap_or_default();
        let b = c.ctl().bounds();
        let offset = (b.left + origin.x, b.top + origin.y);
        let entry = self.overlays.entry(overlay).or_default();
        // Mark windows die with their parent (a new design host): then
        // every window is placed again.
        let had = entry.2.len();
        entry
            .2
            .retain(|w| unsafe { IsWindow(*w as HWND) != 0 && GetParent(*w as HWND) == phwnd });
        if entry.2.len() != had {
            entry.0.clear();
        }
        if entry.0.as_slice() == marks && entry.1 == offset && entry.2.len() >= marks.len() {
            return;
        }
        while entry.2.len() < marks.len() {
            let w = unsafe {
                CreateWindowExW(
                    0,
                    self.mark_class.as_ptr(),
                    std::ptr::null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    0,
                    0,
                    phwnd,
                    std::ptr::null_mut(),
                    self.hinstance,
                    std::ptr::null(),
                )
            };
            if w.is_null() {
                break;
            }
            entry.2.push(w as usize);
        }
        let m = metrics_for(phwnd);
        let prev = std::mem::take(&mut entry.0);
        let moved = entry.1 != offset;
        // Only the windows whose mark changed move or repaint (a mouse move
        // of a drag changes a few guides, not the handles), all in one
        // deferred batch: one repaint of what they uncover.
        let changed = (0..entry.2.len())
            .filter(|i| match marks.get(*i) {
                Some(mk) => moved || prev.get(*i) != Some(mk),
                None => *i < prev.len(),
            })
            .count();
        let mut dwp = unsafe { BeginDeferWindowPos(changed as i32) };
        let mut placed: Vec<(HWND, Rect, UINT)> = Vec::new();
        let place = |dwp: &mut isize,
                     placed: &mut Vec<(HWND, Rect, UINT)>,
                     hwnd: HWND,
                     r: Rect,
                     flags: UINT| unsafe {
            if *dwp != 0 {
                *dwp = DeferWindowPos(
                    *dwp,
                    hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.width(),
                    r.height(),
                    flags,
                );
                if *dwp != 0 {
                    placed.push((hwnd, r, flags));
                } else {
                    // The refused batch is dropped whole: redo the earlier
                    // moves one by one.
                    for (h, pr, pf) in placed.drain(..) {
                        SetWindowPos(h, HWND_TOP, pr.left, pr.top, pr.width(), pr.height(), pf);
                    }
                }
            }
            if *dwp == 0 {
                SetWindowPos(hwnd, HWND_TOP, r.left, r.top, r.width(), r.height(), flags);
            }
        };
        let shaped = |s: &MarkStyle| matches!(s, MarkStyle::Dashed | MarkStyle::Label { .. });
        // Where each mark that moves, changes or goes was: the parent is
        // repainted there once they have moved (a shaped window's region
        // is replaced before it moves, so the move alone can leave the
        // old pixels behind).
        let mut stale: Vec<RECT> = Vec::new();
        for (i, o) in prev.iter().enumerate() {
            if marks.get(i) != Some(o) || moved {
                let d = overlay_geom::stale_rect(
                    m.scale,
                    o.rect.offset(entry.1.0, entry.1.1),
                    &o.style,
                );
                stale.push(RECT {
                    left: d.left,
                    top: d.top,
                    right: d.right,
                    bottom: d.bottom,
                });
            }
        }
        for (i, w) in entry.2.iter().enumerate() {
            let hwnd = *w as HWND;
            let Some(mk) = marks.get(i) else {
                if i < prev.len() {
                    place(
                        &mut dwp,
                        &mut placed,
                        hwnd,
                        Rect::default(),
                        SWP_NOACTIVATE
                            | SWP_HIDEWINDOW
                            | SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOOWNERZORDER,
                    );
                }
                continue;
            };
            let old = prev.get(i);
            if !moved && old == Some(mk) {
                continue;
            }
            // One mapping for the window, its region and the repaint of what it leaves.
            let r = overlay_geom::footprint(m.scale, mk.rect.offset(offset.0, offset.1), &mk.style);
            // The new footprint's surroundings too when a mark that was there changed shape.
            if old.is_some() {
                let n = overlay_geom::stale_rect(
                    m.scale,
                    mk.rect.offset(offset.0, offset.1),
                    &mk.style,
                );
                stale.push(RECT {
                    left: n.left,
                    top: n.top,
                    right: n.right,
                    bottom: n.bottom,
                });
            }
            let label = match &mk.style {
                MarkStyle::Label {
                    text,
                    text_color,
                    size,
                } => Some((wide_raw(text), colorref(*text_color), *size)),
                _ => None,
            };
            STATE.with(|s| {
                s.borrow_mut().mark_paint.insert(
                    *w,
                    MarkPaint {
                        color: colorref(mk.color),
                        label,
                    },
                )
            });
            unsafe {
                match &mk.style {
                    MarkStyle::Label { .. } => {
                        // A little rounded, as a tooltip.
                        let k = m.dev(4);
                        SetWindowRgn(
                            hwnd,
                            CreateRoundRectRgn(0, 0, r.width() + 1, r.height() + 1, k, k),
                            0,
                        );
                    }
                    MarkStyle::Dashed => {
                        let dash = m.dev(4).max(1);
                        let rgn = CreateRectRgn(0, 0, 0, 0);
                        let (len, vertical) = if mk.is_vertical() {
                            (r.height(), true)
                        } else {
                            (r.width(), false)
                        };
                        let mut p = 0;
                        while p < len {
                            let e = (p + dash).min(len);
                            let one = if vertical {
                                CreateRectRgn(0, p, 1, e)
                            } else {
                                CreateRectRgn(p, 0, e, 1)
                            };
                            CombineRgn(rgn, rgn, one, RGN_OR);
                            DeleteObject(one);
                            p += 2 * dash;
                        }
                        SetWindowRgn(hwnd, rgn, 0);
                    }
                    _ if old.is_none_or(|o| shaped(&o.style)) => {
                        SetWindowRgn(hwnd, std::ptr::null_mut(), 0);
                    }
                    _ => {}
                }
                place(
                    &mut dwp,
                    &mut placed,
                    hwnd,
                    r,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
                InvalidateRect(hwnd, std::ptr::null(), 1);
            }
        }
        if dwp != 0 {
            unsafe {
                EndDeferWindowPos(dwp);
            }
        }
        // The children too (the designed form under a mark that shrank or
        // went): the parent alone leaves the pixels over the form.
        for r in &stale {
            unsafe {
                RedrawWindow(
                    phwnd,
                    r,
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }
        entry.0 = marks.to_vec();
        entry.1 = offset;
    }

    fn paint(&mut self, app: &App) {
        let _g = AppGuard::set(app);
        let pending: Vec<ComponentId> =
            STATE.with(|s| std::mem::take(&mut s.borrow_mut().needs_paint));
        for id in pending {
            if let Some(h) = hwnd_of(id) {
                unsafe {
                    InvalidateRect(h, std::ptr::null(), 0);
                }
            }
        }
        // The sync showed the new pages: their pictures for the transitions.
        #[cfg(feature = "animation")]
        transition::after_sync(app);
        // WIN32-12: the input method's windows follow the caret.
        ime::follow_caret(app);
        self.pump();
    }

    #[cfg(feature = "animation")]
    fn begin_transition(&mut self, app: &App, req: &crate::transition::TransitionRequest) -> bool {
        // Over a backdrop the overlay's GDI pictures would have no alpha:
        // the switch happens at once there.
        if chrome::HOOKS.get().is_some()
            && hwnd_of(req.container).is_some_and(|h| chrome::glass_root(h).is_some())
        {
            return false;
        }
        transition::begin(app, req)
    }
    #[cfg(feature = "animation")]
    fn transition_active(&self, container: ComponentId) -> bool {
        transition::active(container)
    }
    #[cfg(feature = "animation")]
    fn finish_transition(&mut self, _app: &App, container: Option<ComponentId>) {
        transition::finish(container);
    }

    fn metrics(&self) -> &dyn TextMetrics {
        self.metrics.as_ref()
    }

    fn set_focus(&mut self, _app: &App, id: ComponentId) {
        if let Some(h) = hwnd_of(id) {
            unsafe {
                SetFocus(h);
            }
        }
    }

    fn begin_modal(&mut self, app: &App, form: ComponentId) {
        // WIN32-04: this form's own loop needs the message pump.
        modal::lift_suppression();
        // WIN32-05: a modal form without an owner can end up behind the
        // main window it disables and gets a taskbar button of its own.
        let unowned = app
            .form(form)
            .is_some_and(|f| f.form().popup_mode() == crate::forms::PopupMode::None);
        if unowned && let Some(h) = hwnd_of(form) {
            let stack = app.modal_forms();
            let previous = stack.iter().rev().copied().find(|f| *f != form);
            let owner = modal_owner(form, app.screen.active_form(), previous, app.main_form())
                .and_then(hwnd_of)
                .filter(|o| *o != h);
            if let Some(o) = owner {
                unsafe {
                    if IsWindowVisible(o) != 0 {
                        SetWindowLongPtrW(h, GWLP_HWNDPARENT, o as isize);
                        self.modal_auto_owned.push(form);
                    }
                }
            }
        }
        let mut disabled = Vec::new();
        for f in app.screen.forms() {
            if *f == form {
                continue;
            }
            if let Some(h) = hwnd_of(*f) {
                unsafe {
                    if IsWindowVisible(h) != 0 && IsWindowEnabled(h) != 0 {
                        EnableWindow(h, 0);
                        disabled.push(h as usize);
                    }
                }
            }
        }
        self.modal_disabled.push((form, disabled));
    }

    fn end_modal(&mut self, _app: &App, form: ComponentId) {
        self.release_modal(form);
    }

    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        self.show_message_box(
            std::ptr::null_mut(),
            caption,
            message,
            dlg_type,
            buttons,
            default,
        )
    }

    fn prompt_user_for(
        &mut self,
        app: &App,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        // WIN32-09: the windows behind the box keep painting, and the box
        // is modal to the application even when it has no focus.
        let _g = AppGuard::set(app);
        let owner = app
            .modal_forms()
            .last()
            .copied()
            .and_then(hwnd_of)
            .or_else(|| app.screen.active_form().and_then(hwnd_of))
            .or_else(|| app.main_form().and_then(hwnd_of))
            .unwrap_or(std::ptr::null_mut());
        self.show_message_box(owner, caption, message, dlg_type, buttons, default)
    }

    fn can_prompt_natively(&self, buttons: MsgDlgButtons) -> bool {
        mb_flags(buttons, None).is_some()
    }

    fn set_session_end_blocker(&mut self, reason: Option<&str>) {
        shell::set_session_end_blocker(reason);
    }

    fn file_dialog(&mut self, app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        let _g = AppGuard::set(app);
        let filter: Vec<u16> = {
            let mut v: Vec<u16> = params
                .filter
                .split('|')
                .flat_map(|part| part.encode_utf16().chain(std::iter::once(0)))
                .collect();
            v.push(0);
            if params.filter.is_empty() {
                v = wide("All files (*.*)\0*.*\0");
                v.push(0);
            }
            v
        };
        let initial_name = dialog_initial_name(&params.file_name);
        let mut file = vec![0u16; 32768];
        for (i, u) in initial_name.encode_utf16().take(32000).enumerate() {
            file[i] = u;
        }
        let title = wide(&params.title);
        let dir = wide(&params.initial_dir);
        let ext = wide(&params.default_ext);
        let mut flags = OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
        if params.multi_select {
            flags |= OFN_ALLOWMULTISELECT;
        }
        if params.must_exist {
            flags |= OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;
        }
        if params.overwrite_prompt {
            flags |= OFN_OVERWRITEPROMPT;
        }
        let owner = app
            .screen
            .active_form()
            .and_then(hwnd_of)
            .unwrap_or(std::ptr::null_mut());
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            hInstance: std::ptr::null_mut(),
            lpstrFilter: filter.as_ptr(),
            lpstrCustomFilter: std::ptr::null_mut(),
            nMaxCustFilter: 0,
            nFilterIndex: params.filter_index.max(1) as u32,
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as u32,
            lpstrFileTitle: std::ptr::null_mut(),
            nMaxFileTitle: 0,
            lpstrInitialDir: if params.initial_dir.is_empty() {
                std::ptr::null()
            } else {
                dir.as_ptr()
            },
            lpstrTitle: if params.title.is_empty() {
                std::ptr::null()
            } else {
                title.as_ptr()
            },
            Flags: flags,
            nFileOffset: 0,
            nFileExtension: 0,
            lpstrDefExt: if params.default_ext.is_empty() {
                std::ptr::null()
            } else {
                ext.as_ptr()
            },
            lCustData: 0,
            lpfnHook: std::ptr::null(),
            lpTemplateName: std::ptr::null(),
            pvReserved: std::ptr::null_mut(),
            dwReserved: 0,
            FlagsEx: 0,
        };
        // The flag is documented as unreliable for Open dialogs: the
        // process working directory must not follow the browsing.
        let cwd = std::env::current_dir().ok();
        let run = |ofn: &mut OPENFILENAMEW| unsafe {
            if params.save {
                GetSaveFileNameW(ofn)
            } else {
                GetOpenFileNameW(ofn)
            }
        };
        let mut ok = run(&mut ofn);
        if ok == 0 {
            match unsafe { CommDlgExtendedError() } {
                // FNERR_INVALIDFILENAME: show the dialog with an empty name.
                0x3002 if !initial_name.is_empty() => {
                    file.iter_mut().for_each(|u| *u = 0);
                    ofn.lpstrFile = file.as_mut_ptr();
                    ok = run(&mut ofn);
                }
                // FNERR_BUFFERTOOSMALL: the first WCHAR is the size needed.
                0x3003 => {
                    let need = file[0] as usize + 1024;
                    file = vec![0u16; need.max(32768)];
                    ofn.lpstrFile = file.as_mut_ptr();
                    ofn.nMaxFile = file.len() as u32;
                    ok = run(&mut ofn);
                    if ok == 0 && unsafe { CommDlgExtendedError() } == 0x3003 {
                        unsafe {
                            MessageBoxW(
                                owner,
                                wide("Too many files were selected. Select fewer files and try again.")
                                    .as_ptr(),
                                title.as_ptr(),
                                MB_OK | MB_ICONWARNING,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(c) = cwd
            && std::env::current_dir().ok().as_ref() != Some(&c)
        {
            let _ = std::env::set_current_dir(c);
        }
        if ok == 0 {
            return None;
        }
        // Multi-select: "dir\0file1\0file2\0\0"; single: "path\0".
        let mut parts: Vec<String> = Vec::new();
        let mut start = 0;
        for (i, u) in file.iter().enumerate() {
            if *u == 0 {
                if i == start {
                    break;
                }
                parts.push(String::from_utf16_lossy(&file[start..i]));
                start = i + 1;
            }
        }
        if parts.len() <= 1 {
            return Some(parts);
        }
        let dir = parts.remove(0);
        Some(
            parts
                .into_iter()
                .map(|f| format!("{}\\{}", dir.trim_end_matches('\\'), f))
                .collect(),
        )
    }

    fn color_dialog(&mut self, app: &App, initial: Color) -> Option<Color> {
        let _g = AppGuard::set(app);
        let mut custom = [0xFFFFFFu32; 16];
        let owner = app
            .screen
            .active_form()
            .and_then(hwnd_of)
            .unwrap_or(std::ptr::null_mut());
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: owner,
            hInstance: std::ptr::null_mut(),
            rgbResult: colorref(initial),
            lpCustColors: custom.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            lCustData: 0,
            lpfnHook: std::ptr::null(),
            lpTemplateName: std::ptr::null(),
        };
        if unsafe { ChooseColorW(&mut cc) } == 0 {
            return None;
        }
        let v = cc.rgbResult;
        Some(Color::Rgb(
            (v & 0xFF) as u8,
            ((v >> 8) & 0xFF) as u8,
            ((v >> 16) & 0xFF) as u8,
        ))
    }

    /// The Common Item Dialog; the old tree dialog when it cannot be made.
    fn select_folder(
        &mut self,
        app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        match folderdlg::select_folder(app, params) {
            folderdlg::Shown::Chosen(paths) => Some(paths),
            folderdlg::Shown::Cancelled => None,
            folderdlg::Shown::Unavailable => self
                .select_directory(app, &params.title, &params.initial)
                .map(|d| vec![d]),
        }
    }

    /// The old tree dialog (`SHBrowseForFolder`).
    fn select_directory(&mut self, app: &App, title: &str, _initial: &str) -> Option<String> {
        let _g = AppGuard::set(app);
        let owner = app
            .screen
            .active_form()
            .and_then(hwnd_of)
            .unwrap_or(std::ptr::null_mut());
        let title = wide(title);
        let mut name = vec![0u16; 260];
        let mut bi = BROWSEINFOW {
            hwndOwner: owner,
            pidlRoot: std::ptr::null(),
            pszDisplayName: name.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            lpfn: std::ptr::null(),
            lParam: 0,
            iImage: 0,
        };
        // The new-style dialog needs COM (apartment threaded).
        let _com = ComInit::new();
        unsafe {
            let pidl = SHBrowseForFolderW(&mut bi);
            if pidl.is_null() {
                return None;
            }
            let mut path = vec![0u16; 1024];
            let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0;
            CoTaskMemFree(pidl);
            ok.then(|| from_wide(&path))
        }
    }

    fn clipboard_text(&mut self) -> Option<String> {
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return Some(String::new());
            }
            if !open_clipboard_retry() {
                return None;
            }
            let mut text = String::new();
            let h = GetClipboardData(CF_UNICODETEXT);
            if !h.is_null() {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    // Up to the NUL, but never past the block: another
                    // program may have put text without one.
                    let units = GlobalSize(h) / 2;
                    let mut n = 0;
                    while n < units && *p.add(n) != 0 {
                        n += 1;
                    }
                    text = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                    GlobalUnlock(h);
                }
            }
            CloseClipboard();
            Some(text.replace("\r\n", "\n"))
        }
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        let w: Vec<u16> = text
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            if !open_clipboard_retry() {
                return false;
            }
            if EmptyClipboard() == 0 {
                CloseClipboard();
                return false;
            }
            let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            let mut ok = false;
            if !mem.is_null() {
                let p = GlobalLock(mem) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(mem);
                    // The clipboard owns the memory once it is set.
                    ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
                }
                if !ok {
                    GlobalFree(mem);
                }
            }
            CloseClipboard();
            ok
        }
    }

    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let _g = AppGuard::set(app);
        let hwnd = hwnd_of(form)?;
        let mut ids = Vec::new();
        let m = metrics_for(hwnd);
        self.menu_dpi = m.dpi;
        let h = self.build_menu(app, menu, true, &mut ids);
        let mut pt = POINT {
            x: m.dev(pos.x),
            y: m.dev(pos.y),
        };
        let chosen = unsafe {
            ClientToScreen(hwnd, &mut pt);
            let id = TrackPopupMenu(
                h,
                TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            DestroyMenu(h);
            id as u32
        };
        self.menu_chosen(chosen, &ids)
    }

    fn show_drop_down_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        anchor: Rect,
    ) -> Option<ComponentId> {
        let _g = AppGuard::set(app);
        let hwnd = hwnd_of(form)?;
        let mut ids = Vec::new();
        let m = metrics_for(hwnd);
        self.menu_dpi = m.dpi;
        let h = self.build_menu(app, menu, true, &mut ids);
        let mut tl = POINT {
            x: m.dev(anchor.left),
            y: m.dev(anchor.top),
        };
        let mut br = POINT {
            x: m.dev(anchor.right),
            y: m.dev(anchor.bottom),
        };
        let chosen = unsafe {
            ClientToScreen(hwnd, &mut tl);
            ClientToScreen(hwnd, &mut br);
            // No taller than the room below the anchor (Windows then scrolls it), and kept off
            // the anchor: Windows moves a menu too tall for the room below up over it.
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
                ..Default::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                let info = MENUINFO {
                    cbSize: std::mem::size_of::<MENUINFO>() as DWORD,
                    fMask: MIM_MAXHEIGHT,
                    dwStyle: 0,
                    cyMax: (mi.rcWork.bottom - br.y).max(1) as UINT,
                    hbrBack: std::ptr::null_mut(),
                    dwContextHelpID: 0,
                    dwMenuData: 0,
                };
                SetMenuInfo(h, &info);
            }
            let params = TPMPARAMS {
                cbSize: std::mem::size_of::<TPMPARAMS>() as UINT,
                rcExclude: RECT {
                    left: tl.x,
                    top: tl.y,
                    right: br.x,
                    bottom: br.y,
                },
            };
            let id = TrackPopupMenuEx(
                h,
                TPM_LEFTALIGN | TPM_VERTICAL | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                tl.x,
                br.y,
                hwnd,
                &params,
            );
            DestroyMenu(h);
            id as u32
        };
        self.menu_chosen(chosen, &ids)
    }

    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let _g = AppGuard::set(app);
        let owner = self.trays.menu_owner(self.hinstance);
        let mut ids = Vec::new();
        self.menu_dpi = self.metrics.dpi;
        let h = self.build_menu(app, menu, true, &mut ids);
        let chosen = unsafe {
            // The owner must be in front, or the menu does not close when
            // the user clicks elsewhere.
            SetForegroundWindow(owner);
            let id = TrackPopupMenu(
                h,
                TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                dev(pos.x),
                dev(pos.y),
                0,
                owner,
                std::ptr::null(),
            );
            DestroyMenu(h);
            id as u32
        };
        Self::free_menu_bitmaps(std::mem::take(&mut self.menu_bitmaps));
        self.trays.after_menu();
        let item = if chosen == 0 {
            None
        } else {
            STATE.with(|s| s.borrow().menu_ids.get(&chosen).copied())
        };
        Self::free_menu_ids(&ids);
        item
    }

    fn tray_icon(
        &mut self,
        _app: &App,
        id: ComponentId,
        state: Option<&crate::trayicon::TrayIconState>,
    ) {
        self.trays.set(self.hinstance, id, state);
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
        self.trays.balloon(id, title, text, flags, timeout_ms);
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

    fn native_window(&self, id: ComponentId) -> Option<usize> {
        hwnd_of(id).map(|h| h as usize)
    }

    // N9 (localization):
    #[cfg(feature = "i18n")]
    fn set_bidi_mode(&mut self, app: &App, id: ComponentId, _mode: crate::ctlext::BiDiMode) {
        if let Some(h) = hwnd_of(id) {
            let (reading, scroll_left, layout) = crate::i18n::bidi::native_flags(app, id);
            let top = app
                .control(id)
                .is_some_and(|c| c.as_form().is_some() && c.ctl().parent().is_none());
            bidi::set(h, reading, scroll_left, layout && !top);
        }
    }

    // .NET gap hooks (N0):
    #[cfg(feature = "accessibility")]
    fn notify_accessibility(
        &mut self,
        _app: &App,
        id: ComponentId,
        _event: &crate::access::AccessibilityEvent,
    ) {
        access::mark(id);
    }
    #[cfg(feature = "taskbar")]
    fn set_taskbar_progress(
        &mut self,
        _app: &App,
        form: ComponentId,
        progress: crate::taskbar::TaskbarProgress,
    ) {
        if let Some(h) = hwnd_of(form) {
            taskbar::set_progress(h, progress);
        }
    }

    // package F (framework): delegations to `shell`.
    fn set_screen_cursor(&mut self, _app: &App, cursor: Option<Cursor>) {
        shell::set_screen_cursor(cursor)
    }
    fn set_cursor_image(&mut self, cursor: Cursor, image: Option<&Image>, hot_spot: Point) {
        shell::set_cursor_image(cursor, image, hot_spot)
    }
    fn cursor_pos(&self) -> Option<Point> {
        shell::cursor_pos()
    }
    fn set_cursor_pos(&mut self, p: Point) -> bool {
        shell::set_cursor_pos(p)
    }
    fn key_pressed(&self, key: VirtualKey) -> Option<bool> {
        shell::key_pressed(key)
    }
    fn client_origin(&self, _app: &App, id: ComponentId) -> Option<Point> {
        shell::client_origin(id)
    }
    fn monitors(&self) -> Vec<crate::screen::MonitorInfo> {
        shell::monitors()
    }
    fn font_names(&self) -> Vec<String> {
        shell::font_names()
    }
    fn system_metric(&self, metric: crate::utils::SystemMetric) -> Option<i32> {
        shell::system_metric(metric)
    }
    fn dark_mode(&self) -> Option<bool> {
        shell::dark_mode()
    }
    fn keyboard_cues(&self, form: ComponentId) -> Option<bool> {
        let h = hwnd_of(form)?;
        Some(unsafe { SendMessageW(h, WM_QUERYUISTATE, 0, 0) } as usize & UISF_HIDEFOCUS == 0)
    }
    fn show_keyboard_cues(&mut self, form: ComponentId) {
        if let Some(h) = hwnd_of(form) {
            unsafe {
                SendMessageW(
                    h,
                    WM_CHANGEUISTATE,
                    make_wparam(UIS_CLEAR, UISF_HIDEFOCUS),
                    0,
                );
            }
        }
    }
    fn bring_to_front(&mut self, _app: &App, form: ComponentId) {
        shell::bring_to_front(form)
    }
    fn set_app_icon(&mut self, app: &App, icon: Option<&Image>) {
        shell::set_app_icon(app, icon)
    }
    fn close_popup_menu(&mut self) {
        shell::close_popup_menu()
    }
    fn clipboard_has(&mut self, format: &str) -> Option<bool> {
        shell::clipboard_has(format)
    }
    fn clipboard_formats(&mut self) -> Option<Vec<String>> {
        shell::clipboard_formats()
    }
    fn clipboard_get(&mut self, format: &str) -> Option<Vec<u8>> {
        shell::clipboard_get(format)
    }
    fn clipboard_set(&mut self, items: &[(String, Vec<u8>)]) -> bool {
        shell::clipboard_set(items)
    }
    fn clipboard_sequence(&mut self) -> Option<u64> {
        shell::clipboard_sequence()
    }
    // package H (dialogs, services): delegations to `dialogs`.
    fn color_dialog_ex(
        &mut self,
        app: &App,
        params: &mut crate::dialogs::ColorDialogParams,
    ) -> Option<Color> {
        dialogs::color_dialog_ex(app, params)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Needed by the canvas module.
impl Win32Widgetset {
    pub fn hwnd(&self, id: ComponentId) -> Option<usize> {
        hwnd_of(id).map(|h| h as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_02_altgr_with_pending_char_is_plain_typing() {
        assert!(altgr_decision(true, true, Some('ę' as u32)));
    }

    #[test]
    fn win32_02_ctrl_alt_without_char_stays_shortcut() {
        assert!(!altgr_decision(true, true, None));
        assert!(!altgr_decision(false, true, Some('e' as u32)));
        assert!(!altgr_decision(true, false, Some('e' as u32)));
        // A control character is no typing.
        assert!(!altgr_decision(true, true, Some(0x05)));
    }

    #[test]
    fn win32_07_initial_name_drops_invalid_characters() {
        assert_eq!(dialog_initial_name("a b: c?"), "a b c");
        assert_eq!(dialog_initial_name("C:/x/<y>|z*.txt"), "C:\\x\\yz.txt");
        assert_eq!(dialog_initial_name("ok.ccl"), "ok.ccl");
        assert_eq!(dialog_initial_name("a\tb"), "ab");
    }

    #[test]
    fn win32_09_mb_flags_refuses_sets_without_native_equivalent() {
        use MsgDlgBtn::*;
        assert_eq!(mb_flags(MsgDlgButtons::of(&[Ok]), None), Some(MB_OK));
        assert_eq!(
            mb_flags(MsgDlgButtons::of(&[Yes, No, Cancel]), Some(Cancel)),
            Some(MB_YESNOCANCEL | MB_DEFBUTTON3)
        );
        assert_eq!(mb_flags(MsgDlgButtons::of(&[Abort]), None), None);
        assert_eq!(mb_flags(MsgDlgButtons::of(&[Yes, No, All]), None), None);
        assert_eq!(mb_flags(MsgDlgButtons::of(&[Close]), None), None);
    }

    #[test]
    fn win32_05_modal_owner_prefers_active_and_never_itself() {
        assert_eq!(modal_owner(1, Some(2), Some(3), Some(4)), Some(2));
        assert_eq!(modal_owner(1, Some(1), Some(3), Some(4)), Some(3));
        assert_eq!(modal_owner(1, None, None, Some(1)), None);
    }
}

/// WIN32-10: opens the clipboard, retrying briefly while another program
/// (clipboard manager, rdpclip) holds it. At most about 50 ms.
pub(super) unsafe fn open_clipboard_retry() -> bool {
    unsafe {
        for attempt in 0..10 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                return true;
            }
            if attempt < 9 {
                Sleep(5);
            }
        }
        false
    }
}
