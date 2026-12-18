//! Package F's Win32 side: the global cursor and custom cursors, file
//! drop (`WM_DROPFILES`), application activation, setting and session
//! notifications, the horizontal wheel and the extra mouse buttons,
//! form window attributes (`BorderIcons`, `ShowInTaskBar`, `AlphaBlend`,
//! `TransparentColor`, `PopupParent`), monitors, fonts, system metrics,
//! dark mode, the mouse position and key state, and clipboard formats.
//!
//! `mod.rs` calls [`wnd_proc`] first in the form window procedure and
//! [`sync_form`] when a top-level form's content changes; the widgetset
//! methods delegate to the functions here.

#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::collections::HashMap;

use super::ffi::*;
use super::{
    ccl_window_at, form_relative, hwnd_of, metrics, metrics_for, push, shift_state, with_app,
};
use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::Image;
use crate::messages::{Message, MouseWheelArgs};
use crate::screen::MonitorInfo;
use crate::types::*;
use crate::utils::SystemMetric;
use crate::widgetset::InputEvent;

const WM_ACTIVATEAPP: u32 = 0x001C;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_DWMCOLORIZATIONCOLORCHANGED: UINT = 0x0320;
const WM_THEMECHANGED: u32 = 0x031A;
const WM_QUERYENDSESSION: u32 = 0x0011;
const WM_ENDSESSION: u32 = 0x0016;
const WM_DROPFILES: u32 = 0x0233;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const WM_XBUTTONDOWN: u32 = 0x020B;
const WM_XBUTTONUP: u32 = 0x020C;
const WM_MOUSEMOVE_: u32 = 0x0200;
const SIZE_MINIMIZED: usize = 1;
const SWP_FRAMECHANGED: u32 = 0x0020;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;
const WS_EX_TOOLWINDOW_: u32 = 0x0000_0080;
const WS_EX_CONTEXTHELP: u32 = 0x0000_0400;
const LWA_COLORKEY: u32 = 1;
const LWA_ALPHA: u32 = 2;
const CF_HDROP: u32 = 15;
const IDC_APPSTARTING: usize = 32650;
const IDC_HELP: usize = 32651;
const IDC_UPARROW: usize = 32516;
const IDC_NO_: usize = 32648;
const IDC_ARROW_: usize = 32512;
const IDC_WAIT_: usize = 32514;

#[repr(C)]
#[derive(Default)]
struct DropFilesHeader {
    p_files: u32,
    pt: POINT,
    f_nc: BOOL,
    f_wide: BOOL,
}

/// The start of `LOGFONTW`: the face name is at byte 28.
#[repr(C)]
struct LogFontW {
    _metrics: [i32; 5],
    _flags: [u8; 8],
    face_name: [u16; 32],
}

type FontEnumProc = Option<
    unsafe extern "system" fn(*const LogFontW, *const std::ffi::c_void, DWORD, LPARAM) -> i32,
>;

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragAcceptFiles(hwnd: HWND, accept: BOOL);
    fn DragQueryFileW(drop: HANDLE, index: u32, file: *mut u16, len: u32) -> u32;
    fn DragQueryPoint(drop: HANDLE, pt: *mut POINT) -> BOOL;
    fn DragFinish(drop: HANDLE);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetLayeredWindowAttributes(hwnd: HWND, key: COLORREF, alpha: u8, flags: DWORD) -> BOOL;
    fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;
    fn SetCursorPos(x: i32, y: i32) -> BOOL;
    fn GetIconInfo(icon: HICON, info: *mut ICONINFO) -> BOOL;
    fn EndMenu() -> BOOL;
    fn IsIconic(hwnd: HWND) -> BOOL;
    fn BringWindowToTop(hwnd: HWND) -> BOOL;
    fn GetDoubleClickTime() -> u32;
    fn GetCaretBlinkTime() -> u32;
    fn SystemParametersInfoW(
        action: u32,
        param: u32,
        pv: *mut std::ffi::c_void,
        win_ini: u32,
    ) -> BOOL;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn GetClipboardFormatNameW(format: u32, name: *mut u16, len: i32) -> i32;
    fn EnumClipboardFormats(format: u32) -> u32;
    fn GetClipboardSequenceNumber() -> DWORD;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn EnumFontFamiliesW(hdc: HDC, family: *const u16, proc_: FontEnumProc, l: LPARAM) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub_key: *const u16,
        value: *const u16,
        flags: DWORD,
        kind: *mut DWORD,
        data: *mut std::ffi::c_void,
        size: *mut DWORD,
    ) -> i32;
}

#[derive(Default)]
struct Shell {
    /// `Screen.Cursor` / the drag cursor.
    screen_cursor: Option<Cursor>,
    /// Cursors made from pictures (`Screen.Cursors[]`).
    cursors: HashMap<Cursor, usize>,
    /// `Application.Icon` (big, small).
    app_icon: Option<(usize, usize)>,
    /// The last broadcast pushed (setting changes reach every window).
    last_broadcast: Option<(u32, std::time::Instant)>,
    /// Why the session must not end now (`ShutdownBlockReasonCreate` text,
    /// NUL-terminated), set in advance by the application: the window
    /// procedure cannot ask `&mut App` while `WM_QUERYENDSESSION` waits.
    session_blocker: Option<Vec<u16>>,
}

/// The answer to `WM_QUERYENDSESSION`: 1 lets the session end, 0 vetoes it.
/// A clean application must never block a shutdown.
pub(super) fn query_end_answer(blocker_set: bool) -> isize {
    if blocker_set { 0 } else { 1 }
}

/// Sets (or clears) the reason that vetoes a session end.
pub(super) fn set_session_end_blocker(reason: Option<&str>) {
    SHELL.with(|s| {
        s.borrow_mut().session_blocker = reason.map(wide);
    });
}

thread_local! {
    static SHELL: RefCell<Shell> = RefCell::new(Shell::default());
}

fn logical(v: i32) -> i32 {
    metrics().logical(v)
}

fn is_main_form(id: ComponentId) -> bool {
    with_app(|app| app.main_form().is_none_or(|m| m == id)).unwrap_or(true)
}

/// A broadcast message every top-level window gets: pushed once.
fn first_broadcast(msg: u32) -> bool {
    SHELL.with(|s| {
        let mut s = s.borrow_mut();
        let now = std::time::Instant::now();
        let dup = s
            .last_broadcast
            .is_some_and(|(m, t)| m == msg && now.duration_since(t).as_millis() < 200);
        s.last_broadcast = Some((msg, now));
        !dup
    })
}

/// The form window procedure's first look at a message; `Some` handles it.
pub(super) unsafe fn wnd_proc(
    hwnd: HWND,
    id: ComponentId,
    is_top_form: bool,
    msg: UINT,
    w: WPARAM,
    l: LPARAM,
) -> Option<LRESULT> {
    unsafe {
        match msg {
            WM_SETCURSOR => {
                let c = SHELL.with(|s| s.borrow().screen_cursor)?;
                if LOWORD(l as usize) != HTCLIENT {
                    return None;
                }
                let h = super::cursor_handle(c)?;
                SetCursor(h);
                Some(1)
            }
            WM_ACTIVATEAPP if is_top_form && first_broadcast(msg | ((w != 0) as u32) << 16) => {
                push(InputEvent::AppActivate(w != 0));
                None
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED
                if is_top_form && first_broadcast(msg | ((w as u32 & 0xFFFF) << 16)) =>
            {
                // SPI_SETHIGHCONTRAST, SPI_SETWHEELSCROLLLINES,
                // SPI_SETDOUBLECLICKTIME: their own sections.
                let section = match (msg, w, l) {
                    (WM_DWMCOLORIZATIONCOLORCHANGED, _, _) => "Accent".to_string(),
                    (WM_SETTINGCHANGE, 0x43, _) => "HighContrast".to_string(),
                    (WM_SETTINGCHANGE, 0x69, _) => "WheelScrollLines".to_string(),
                    (WM_SETTINGCHANGE, 0x20, _) => "DoubleClickTime".to_string(),
                    _ if msg == WM_THEMECHANGED || l == 0 => "Theme".to_string(),
                    _ => from_wide(std::slice::from_raw_parts(
                        l as *const u16,
                        wide_len(l as *const u16),
                    )),
                };
                let section = if section == "ImmersiveColorSet" {
                    "Theme".to_string()
                } else {
                    section
                };
                push(InputEvent::SettingChange(section));
                None
            }
            WM_QUERYENDSESSION if is_top_form => {
                let blocker = SHELL.with(|s| s.borrow().session_blocker.clone());
                if let Some(reason) = &blocker {
                    ShutdownBlockReasonCreate(hwnd, reason.as_ptr());
                }
                if is_main_form(id) {
                    push(InputEvent::QueryEndSession);
                }
                Some(query_end_answer(blocker.is_some()))
            }
            WM_ENDSESSION if is_top_form => {
                if w == 0 {
                    // The session end was canceled.
                    ShutdownBlockReasonDestroy(hwnd);
                } else if is_main_form(id) {
                    push(InputEvent::EndSession);
                }
                Some(0)
            }
            WM_DROPFILES => {
                let drop = w as HANDLE;
                let n = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                let mut files = Vec::new();
                for i in 0..n {
                    let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1);
                    files.push(from_wide(&buf));
                }
                let mut pt = POINT::default();
                DragQueryPoint(drop, &mut pt);
                DragFinish(drop);
                if let Some((form, pos)) = form_relative(hwnd, Point::new(pt.x, pt.y)) {
                    push(InputEvent::DropFiles { form, files, pos });
                }
                Some(0)
            }
            WM_MOUSEHWHEEL => {
                let delta = HIWORD(w) as u16 as i16 as i32;
                let mut pt = POINT {
                    x: GET_X_LPARAM(l),
                    y: (l >> 16) as i16 as i32,
                };
                if let Some((target, th)) = ccl_window_at(WindowFromPoint(pt)) {
                    ScreenToClient(th, &mut pt);
                    // At the target window's DPI, as the vertical wheel's position is.
                    let m = metrics_for(th);
                    let args = MouseWheelArgs {
                        shift: shift_state(),
                        delta,
                        pos: Point::new(m.logical(pt.x), m.logical(pt.y)),
                        handled: false,
                    };
                    push(InputEvent::Message(target, Message::MouseWheelHorz(args)));
                }
                Some(0)
            }
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let button = if HIWORD(w) == 1 {
                    MouseButton::Extra1
                } else {
                    MouseButton::Extra2
                };
                let p = Point::new(GET_X_LPARAM(l), (l >> 16) as i16 as i32);
                if let Some((form, pos)) = form_relative(hwnd, p) {
                    let shift = shift_state();
                    push(if msg == WM_XBUTTONDOWN {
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
                Some(1)
            }
            WM_SIZE if is_top_form && w == SIZE_MINIMIZED => {
                push(InputEvent::WindowStateChanged {
                    form: id,
                    state: WindowState::Minimized,
                    restored: super::normal_bounds(hwnd),
                });
                None
            }
            _ => None,
        }
    }
}

fn wide_len(p: *const u16) -> usize {
    let mut n = 0;
    // SAFETY: a NUL-terminated string from the system, read up to its end.
    while unsafe { *p.add(n) } != 0 && n < 4096 {
        n += 1;
    }
    n
}

/// A top-level form's window attributes, after its menu and icon.
pub(super) unsafe fn sync_form(app: &App, id: ComponentId, hwnd: HWND) {
    let Some(f) = app.form(id) else { return };
    let fb = f.form();
    unsafe {
        // BorderIcons: only take away what the border style gives.
        let (base, base_ex) = super::Win32Widgetset::form_style(app, id);
        let icons = fb.border_icons();
        let boxes = WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let mut want = base & boxes;
        if !icons.contains(crate::forms::BorderIcon::SystemMenu) {
            want &= !boxes;
        }
        if !icons.contains(crate::forms::BorderIcon::Minimize) {
            want &= !WS_MINIMIZEBOX;
        }
        if !icons.contains(crate::forms::BorderIcon::Maximize) {
            want &= !WS_MAXIMIZEBOX;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let new_style = (style & !boxes) | want;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mut new_ex = ex & !(WS_EX_APPWINDOW | WS_EX_CONTEXTHELP | WS_EX_LAYERED);
        new_ex = (new_ex & !WS_EX_TOOLWINDOW_) | (base_ex & WS_EX_TOOLWINDOW_);
        if icons.contains(crate::forms::BorderIcon::Help)
            && want & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX) == 0
        {
            new_ex |= WS_EX_CONTEXTHELP;
        }
        match fb.show_in_task_bar() {
            crate::forms::ShowInTaskBar::Always => new_ex |= WS_EX_APPWINDOW,
            crate::forms::ShowInTaskBar::Never => new_ex |= WS_EX_TOOLWINDOW_,
            crate::forms::ShowInTaskBar::Default => {}
        }
        let layered = fb.alpha_blend() || fb.transparent_color();
        if layered {
            new_ex |= WS_EX_LAYERED;
        }
        if new_style != style || new_ex != ex {
            let visible = IsWindowVisible(hwnd) != 0;
            let taskbar = (new_ex ^ ex) & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW_) != 0;
            if visible && taskbar {
                ShowWindow(hwnd, 0);
            }
            SetWindowLongW(hwnd, GWL_STYLE, new_style as i32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex as i32);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if visible && taskbar {
                ShowWindow(hwnd, 8); // SW_SHOWNA
            }
        }
        if layered {
            let mut flags = 0;
            if fb.alpha_blend() {
                flags |= LWA_ALPHA;
            }
            if fb.transparent_color() {
                flags |= LWA_COLORKEY;
            }
            SetLayeredWindowAttributes(
                hwnd,
                super::canvas::colorref(fb.transparent_color_value()),
                fb.alpha_blend_value().clamp(0, 255) as u8,
                flags,
            );
        }
        // PopupParent / PopupMode: the owner window.
        let owner = match fb.popup_mode() {
            crate::forms::PopupMode::Explicit => fb.popup_parent().and_then(hwnd_of),
            crate::forms::PopupMode::Auto => app.main_form().filter(|m| *m != id).and_then(hwnd_of),
            crate::forms::PopupMode::None => None,
        };
        if fb.popup_mode() != crate::forms::PopupMode::None {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.map_or(0, |h| h as isize));
        }
        DragAcceptFiles(hwnd, fb.allow_drop_files() as BOOL);
        // `Application.Icon` on forms without their own.
        if fb.icon().is_none()
            && let Some((big, small)) = SHELL.with(|s| s.borrow().app_icon)
        {
            SendMessageW(hwnd, WM_SETICON, 1, big as LPARAM);
            SendMessageW(hwnd, WM_SETICON, 0, small as LPARAM);
        }
    }
}

/// The handle of a cursor shape the main mapping leaves out, or of one
/// with a picture of its own.
pub(super) fn cursor_handle(c: Cursor) -> Option<HCURSOR> {
    if let Some(h) = SHELL.with(|s| s.borrow().cursors.get(&c).copied()) {
        return Some(h as HCURSOR);
    }
    let idc = match c {
        Cursor::NoDrop => IDC_NO_,
        Cursor::AppStart => IDC_APPSTARTING,
        Cursor::Help => IDC_HELP,
        Cursor::UpArrow => IDC_UPARROW,
        Cursor::SqlWait => IDC_WAIT_,
        Cursor::Default => return None,
        _ => IDC_ARROW_,
    };
    Some(unsafe { LoadCursorW(std::ptr::null_mut(), idc as *const u16) })
}

pub(super) fn set_screen_cursor(c: Option<Cursor>) {
    SHELL.with(|s| s.borrow_mut().screen_cursor = c);
    unsafe {
        match c.and_then(cursor_handle) {
            Some(h) => {
                SetCursor(h);
            }
            None => {
                // The control under the mouse sets its own again.
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                let w = WindowFromPoint(pt);
                // WIN32-11: never send to a window of another thread or
                // process; it may be hung.
                if !w.is_null()
                    && GetWindowThreadProcessId(w, std::ptr::null_mut()) == GetCurrentThreadId()
                {
                    SendMessageW(
                        w,
                        WM_SETCURSOR,
                        w as WPARAM,
                        (HTCLIENT as isize) | ((WM_MOUSEMOVE_ as isize) << 16),
                    );
                }
            }
        }
    }
}

pub(super) fn set_cursor_image(c: Cursor, image: Option<&Image>, hot: Point) {
    let made = image.map(|img| unsafe {
        let size = metrics().dev(img.width.max(img.height).max(1));
        let icon = super::tray::make_icon(img, size);
        if icon.is_null() {
            return 0usize;
        }
        let mut ii = ICONINFO {
            fIcon: 0,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: std::ptr::null_mut(),
            hbmColor: std::ptr::null_mut(),
        };
        GetIconInfo(icon, &mut ii);
        ii.fIcon = 0;
        ii.xHotspot = metrics().dev(hot.x).max(0) as DWORD;
        ii.yHotspot = metrics().dev(hot.y).max(0) as DWORD;
        let cur = CreateIconIndirect(&ii);
        DeleteObject(ii.hbmMask);
        DeleteObject(ii.hbmColor);
        DestroyIcon(icon);
        cur as usize
    });
    if image.is_some() && made == Some(0) {
        // Icon or cursor creation failed: keep the previous cursor.
        return;
    }
    let old = SHELL.with(|s| {
        let mut s = s.borrow_mut();
        match made {
            Some(h) => s.cursors.insert(c, h),
            None => s.cursors.remove(&c),
        }
    });
    if let Some(o) = old {
        unsafe {
            DestroyIcon(o as HICON);
        }
    }
}

/// Whether `Application.Icon` is set.
pub(super) fn has_app_icon() -> bool {
    SHELL.with(|s| s.borrow().app_icon.is_some())
}

pub(super) fn set_app_icon(app: &App, icon: Option<&Image>) {
    let made = icon.map(|img| unsafe {
        (
            super::tray::make_icon(img, GetSystemMetrics(SM_CXICON)) as usize,
            super::tray::make_icon(img, GetSystemMetrics(SM_CXSMICON)) as usize,
        )
    });
    if let Some((b, s)) = made
        && (b == 0 || s == 0)
    {
        // Icon creation failed: keep the previous icon, store no null handle.
        unsafe {
            if b != 0 {
                DestroyIcon(b as HICON);
            }
            if s != 0 {
                DestroyIcon(s as HICON);
            }
        }
        return;
    }
    let old = SHELL.with(|s| std::mem::replace(&mut s.borrow_mut().app_icon, made));
    for f in app.top_level_forms() {
        if app.form(f).is_some_and(|x| x.form().icon().is_none())
            && let Some(h) = hwnd_of(f)
        {
            let (big, small) = made.unwrap_or((0, 0));
            unsafe {
                SendMessageW(h, WM_SETICON, 1, big as LPARAM);
                SendMessageW(h, WM_SETICON, 0, small as LPARAM);
            }
        }
    }
    if let Some((b, s)) = old {
        unsafe {
            DestroyIcon(b as HICON);
            DestroyIcon(s as HICON);
        }
    }
}

pub(super) fn cursor_pos() -> Option<Point> {
    let mut pt = POINT::default();
    (unsafe { GetCursorPos(&mut pt) } != 0).then(|| Point::new(logical(pt.x), logical(pt.y)))
}

pub(super) fn set_cursor_pos(p: Point) -> bool {
    let m = metrics();
    unsafe { SetCursorPos(m.dev(p.x), m.dev(p.y)) != 0 }
}

pub(super) fn key_pressed(key: VirtualKey) -> Option<bool> {
    Some(unsafe { GetKeyState(key.0 as i32) } < 0)
}

pub(super) fn client_origin(id: ComponentId) -> Option<Point> {
    let h = hwnd_of(id)?;
    let mut pt = POINT::default();
    unsafe {
        ClientToScreen(h, &mut pt);
    }
    // At the form's DPI, as its position is.
    let m = metrics_for(h);
    Some(Point::new(m.logical(pt.x), m.logical(pt.y)))
}

unsafe extern "system" fn monitor_info_proc(
    monitor: HMONITOR,
    _hdc: HDC,
    _r: *mut RECT,
    data: LPARAM,
) -> BOOL {
    crate::fault::callback(|| 0, || unsafe { monitor_info(monitor, data) })
}

unsafe fn monitor_info(monitor: HMONITOR, data: LPARAM) -> BOOL {
    unsafe {
        let out = &mut *(data as *mut Vec<(MONITORINFO, i32)>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as DWORD,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi) != 0 {
            // Its own DPI (PerMonitorV2; MDT_EFFECTIVE_DPI).
            let (mut x, mut y) = (0, 0);
            let dpi = if GetDpiForMonitor(monitor, 0, &mut x, &mut y) == 0 {
                y as i32
            } else {
                0
            };
            out.push((mi, dpi));
        }
        1
    }
}

pub(super) fn monitors() -> Vec<MonitorInfo> {
    let mut found: Vec<(MONITORINFO, i32)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(monitor_info_proc),
            &mut found as *mut _ as LPARAM,
        );
    }
    crate::utils::small_sort_by_key(&mut found, |m| m.0.dwFlags & MONITORINFOF_PRIMARY == 0);
    let m = metrics();
    let r = |r: RECT| m.logical_rect(Rect::new(r.left, r.top, r.right, r.bottom));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (x, dpi))| MonitorInfo {
            index: i,
            bounds: r(x.rcMonitor),
            work_area: r(x.rcWork),
            primary: x.dwFlags & MONITORINFOF_PRIMARY != 0,
            pixels_per_inch: if dpi > 0 { dpi } else { m.dpi },
        })
        .collect()
}

unsafe extern "system" fn font_proc(
    lf: *const LogFontW,
    _tm: *const std::ffi::c_void,
    _kind: DWORD,
    data: LPARAM,
) -> i32 {
    crate::fault::callback(|| 0, || unsafe { font_family(lf, data) })
}

unsafe fn font_family(lf: *const LogFontW, data: LPARAM) -> i32 {
    unsafe {
        let out = &mut *(data as *mut Vec<String>);
        let name = from_wide(&(*lf).face_name);
        // Vertical variants (`@Font`) are not separate families.
        if !name.starts_with('@') && !out.contains(&name) {
            out.push(name);
        }
        1
    }
}

pub(super) fn font_names() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesW(
            dc,
            std::ptr::null(),
            Some(font_proc),
            &mut out as *mut _ as LPARAM,
        );
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    out
}

pub(super) fn system_metric(m: SystemMetric) -> Option<i32> {
    unsafe {
        // At the DPI of the active form (PerMonitorV2: `GetSystemMetrics` is at the system DPI).
        let gm = metrics();
        let px = |i: i32| Some(gm.logical(GetSystemMetricsForDpi(i, gm.dpi as UINT)));
        match m {
            SystemMetric::ScrollBarWidth => px(2),
            SystemMetric::ScrollBarHeight => px(3),
            SystemMetric::CaptionHeight => px(4),
            SystemMetric::MenuHeight => px(15),
            SystemMetric::BorderWidth => px(5),
            SystemMetric::IconWidth => px(11),
            SystemMetric::SmallIconWidth => px(49),
            SystemMetric::CursorWidth => px(13),
            SystemMetric::DoubleClickWidth => px(36),
            SystemMetric::DragThreshold => px(68),
            SystemMetric::DoubleClickTime => Some(GetDoubleClickTime() as i32),
            SystemMetric::CaretBlinkTime => Some(GetCaretBlinkTime() as i32),
            SystemMetric::WheelScrollLines => {
                let mut v: u32 = 3;
                SystemParametersInfoW(0x68, 0, &mut v as *mut u32 as *mut std::ffi::c_void, 0);
                Some(v as i32)
            }
        }
    }
}

pub(super) fn dark_mode() -> Option<bool> {
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = wide("AppsUseLightTheme");
    let mut data: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as DWORD;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            0x10,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut std::ffi::c_void,
            &mut size,
        )
    };
    (r == 0).then_some(data == 0)
}

pub(super) fn bring_to_front(form: ComponentId) {
    let Some(h) = hwnd_of(form) else { return };
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, 9); // SW_RESTORE
        }
        BringWindowToTop(h);
        SetForegroundWindow(h);
    }
}

pub(super) fn close_popup_menu() {
    unsafe {
        EndMenu();
    }
}

// ---- clipboard formats ------------------------------------------------------

fn format_id(name: &str) -> u32 {
    match name {
        crate::clipboard::TEXT => CF_UNICODETEXT,
        crate::clipboard::FILES => CF_HDROP,
        crate::clipboard::HTML => unsafe { RegisterClipboardFormatW(wide("HTML Format").as_ptr()) },
        other => unsafe { RegisterClipboardFormatW(wide(other).as_ptr()) },
    }
}

fn format_name(id: u32) -> Option<String> {
    match id {
        CF_UNICODETEXT => Some(crate::clipboard::TEXT.to_string()),
        CF_HDROP => Some(crate::clipboard::FILES.to_string()),
        1 | 7 => None, // CF_TEXT, CF_OEMTEXT: the same text
        _ => {
            let mut buf = [0u16; 256];
            let n = unsafe { GetClipboardFormatNameW(id, buf.as_mut_ptr(), buf.len() as i32) };
            if n <= 0 {
                return None;
            }
            let name = from_wide(&buf);
            Some(if name == "HTML Format" {
                crate::clipboard::HTML.to_string()
            } else {
                name
            })
        }
    }
}

/// Runs `f` with the clipboard open.
fn with_clipboard<R>(f: impl FnOnce() -> R) -> Option<R> {
    unsafe {
        if !super::open_clipboard_retry() {
            return None;
        }
        let r = f();
        CloseClipboard();
        Some(r)
    }
}

pub(super) fn clipboard_has(format: &str) -> Option<bool> {
    let id = format_id(format);
    Some(unsafe { IsClipboardFormatAvailable(id) } != 0)
}

pub(super) fn clipboard_formats() -> Option<Vec<String>> {
    with_clipboard(|| {
        let mut out = Vec::new();
        let mut f = 0;
        loop {
            f = unsafe { EnumClipboardFormats(f) };
            if f == 0 {
                break;
            }
            if let Some(n) = format_name(f)
                && !out.contains(&n)
            {
                out.push(n);
            }
        }
        out
    })
}

/// `CF_HTML`: the fragment between `StartFragment` and `EndFragment`.
fn html_fragment(data: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(data);
    let num = |key: &str| {
        text.find(key).and_then(|i| {
            text[i + key.len()..]
                .lines()
                .next()?
                .trim()
                .parse::<usize>()
                .ok()
        })
    };
    match (num("StartFragment:"), num("EndFragment:")) {
        (Some(a), Some(b)) if a <= b && b <= data.len() => data[a..b].to_vec(),
        _ => data.to_vec(),
    }
}

/// Wraps an HTML fragment in a `CF_HTML` header.
fn html_header(fragment: &str) -> Vec<u8> {
    let pre = "<html><body>\r\n<!--StartFragment-->";
    let post = "<!--EndFragment-->\r\n</body></html>";
    let header_len = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
    let start_frag = header_len + pre.len();
    let end_frag = start_frag + fragment.len();
    let end_html = end_frag + post.len();
    format!("Version:0.9\r\nStartHTML:{header_len:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_frag:010}\r\nEndFragment:{end_frag:010}\r\n{pre}{fragment}{post}").into_bytes()
}

pub(super) fn clipboard_get(format: &str) -> Option<Vec<u8>> {
    let id = format_id(format);
    with_clipboard(|| unsafe {
        let h = GetClipboardData(id);
        if h.is_null() {
            return None;
        }
        if id == CF_HDROP {
            let n = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0);
            let mut lines = Vec::new();
            for i in 0..n {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(h, i, buf.as_mut_ptr(), len + 1);
                lines.push(from_wide(&buf));
            }
            return Some(lines.join("\n").into_bytes());
        }
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return None;
        }
        let size = GlobalSize(h);
        let bytes = if id == CF_UNICODETEXT {
            let units = std::slice::from_raw_parts(p as *const u16, size / 2);
            from_wide(units).into_bytes()
        } else {
            let raw = std::slice::from_raw_parts(p, size).to_vec();
            if format == crate::clipboard::HTML {
                let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
                html_fragment(&raw[..end])
            } else {
                raw
            }
        };
        GlobalUnlock(h);
        Some(bytes)
    })
    .flatten()
}

/// Copies `bytes` into a movable global block.
unsafe fn global(bytes: &[u8]) -> HANDLE {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        if h.is_null() {
            return h;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(h);
        h
    }
}

pub(super) fn clipboard_set(items: &[(String, Vec<u8>)]) -> bool {
    with_clipboard(|| unsafe {
        EmptyClipboard();
        let mut all_ok = true;
        for (format, data) in items {
            let id = format_id(format);
            if id == 0 {
                all_ok = false;
                continue;
            }
            let bytes: Vec<u8> = match format.as_str() {
                crate::clipboard::TEXT => wide(&String::from_utf8_lossy(data))
                    .iter()
                    .flat_map(|u| u.to_le_bytes())
                    .collect(),
                crate::clipboard::HTML => {
                    let mut b = html_header(&String::from_utf8_lossy(data));
                    b.push(0);
                    b
                }
                crate::clipboard::FILES => {
                    let header = DropFilesHeader {
                        p_files: std::mem::size_of::<DropFilesHeader>() as u32,
                        f_wide: 1,
                        ..Default::default()
                    };
                    let mut b = std::slice::from_raw_parts(
                        &header as *const DropFilesHeader as *const u8,
                        std::mem::size_of::<DropFilesHeader>(),
                    )
                    .to_vec();
                    for f in String::from_utf8_lossy(data)
                        .lines()
                        .filter(|l| !l.is_empty())
                    {
                        b.extend(wide(f).iter().flat_map(|u| u.to_le_bytes()));
                    }
                    b.extend([0, 0]);
                    b
                }
                _ => data.clone(),
            };
            let h = global(&bytes);
            if h.is_null() {
                all_ok = false;
            } else if SetClipboardData(id, h).is_null() {
                // The clipboard did not take ownership: free the block.
                GlobalFree(h);
                all_ok = false;
            }
        }
        all_ok
    })
    .unwrap_or(false)
}

pub(super) fn clipboard_sequence() -> Option<u64> {
    Some(unsafe { GetClipboardSequenceNumber() } as u64)
}

#[cfg(test)]
mod tests {
    use super::query_end_answer;

    #[test]
    fn win32_03_clean_application_does_not_block_session_end() {
        assert_eq!(query_end_answer(false), 1);
    }

    #[test]
    fn win32_03_blocker_vetoes_session_end() {
        assert_eq!(query_end_answer(true), 0);
    }
}
