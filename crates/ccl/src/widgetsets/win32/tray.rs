//! Tray icons: `Shell_NotifyIconW` with a hidden window that receives the
//! icons' mouse messages (and shows their menus), icons made from CCL
//! images, balloons, and the icons put back when Explorer restarts.

use std::collections::HashMap;

use super::*;
use crate::trayicon::{BalloonFlags, TrayEvent, TrayIconState};

/// The message the notification area sends the tray window.
const WM_TRAY: UINT = 0x8000 + 0x21; // WM_APP + 0x21
const WM_NULL: UINT = 0;

thread_local! {
    /// Icon id → tray icon component, for the window procedure.
    static TRAY_IDS: RefCell<HashMap<u32, ComponentId>> = RefCell::new(HashMap::new());
    /// `TaskbarCreated`: Explorer restarted and the icons must be added
    /// again.
    static TASKBAR_RESTARTED: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<UINT> = const { Cell::new(0) };
}

/// The icons shown, by component: the icon id, the handle and what it shows.
#[derive(Default)]
pub(super) struct Trays {
    window: usize,
    class: Vec<u16>,
    next_id: u32,
    icons: HashMap<ComponentId, (u32, usize, TrayIconState)>,
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    crate::fault::callback(
        || unsafe { DefWindowProcW(hwnd, msg, w, l) },
        || unsafe { tray_message(hwnd, msg, w, l) },
    )
}

unsafe fn tray_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_TRAY {
            let Some(id) = TRAY_IDS.with(|t| t.borrow().get(&(w as u32)).copied()) else {
                return 0;
            };
            let event = match l as UINT {
                WM_LBUTTONUP => Some(TrayEvent::Click),
                WM_LBUTTONDBLCLK => Some(TrayEvent::DblClick),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    let m = metrics();
                    Some(TrayEvent::Menu(Point::new(
                        m.logical(pt.x),
                        m.logical(pt.y),
                    )))
                }
                NIN_BALLOONUSERCLICK => Some(TrayEvent::BalloonClick),
                _ => None,
            };
            if let Some(e) = event {
                push(InputEvent::Tray(id, e));
            }
            return 0;
        }
        if msg != 0 && msg == TASKBAR_CREATED.with(|t| t.get()) {
            TASKBAR_RESTARTED.with(|t| t.set(true));
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

/// A 32-bit icon of `size` device pixels from `img` (averaging the pixels
/// it shrinks).
pub(super) unsafe fn make_icon(img: &Image, size: i32) -> HICON {
    // A buffer shorter than width * height would be read out of bounds.
    if size <= 0
        || img.width <= 0
        || img.height <= 0
        || img.pixels.len() < (img.width as usize).saturating_mul(img.height as usize)
    {
        return std::ptr::null_mut();
    }
    unsafe {
        let info = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let screen = GetDC(std::ptr::null_mut());
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(
            screen,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let out = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                out[(y * size + x) as usize] = average(img, x, y, size);
            }
        }
        let mask = CreateBitmap(size, size, 1, 1, std::ptr::null());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// Pixel `(x, y)` of `img` scaled to `size` squared: the average of the
/// source pixels it covers (alpha-weighted colors).
fn average(img: &Image, x: i32, y: i32, size: i32) -> u32 {
    if img.width <= 0 || img.height <= 0 {
        return 0;
    }
    let (x0, x1) = (
        x * img.width / size,
        ((x + 1) * img.width / size).max(x * img.width / size + 1),
    );
    let (y0, y1) = (
        y * img.height / size,
        ((y + 1) * img.height / size).max(y * img.height / size + 1),
    );
    let (mut a, mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for sy in y0..y1 {
        for sx in x0..x1 {
            let p = img.pixel(sx, sy);
            let pa = u64::from(p >> 24);
            a += pa;
            r += pa * u64::from((p >> 16) & 0xFF);
            g += pa * u64::from((p >> 8) & 0xFF);
            b += pa * u64::from(p & 0xFF);
            n += 1;
        }
    }
    if a == 0 {
        return 0;
    }
    ((a / n) as u32) << 24 | ((r / a) as u32) << 16 | ((g / a) as u32) << 8 | (b / a) as u32
}

/// `text` NUL-terminated into `dst`, cut at a character boundary (never
/// half a surrogate pair).
fn copy_into(dst: &mut [u16], text: &str) {
    let room = dst.len() - 1;
    let mut n = 0;
    for c in text.chars() {
        if n + c.len_utf16() > room {
            break;
        }
        n += c.encode_utf16(&mut dst[n..]).len();
    }
    dst[n] = 0;
}

impl Trays {
    fn window(&mut self, hinstance: HINSTANCE) -> HWND {
        if self.window != 0 {
            return self.window as HWND;
        }
        unsafe {
            self.class = wide("CCLTray");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(tray_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: self.class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            TASKBAR_CREATED
                .with(|t| t.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));
            // A hidden top-level window (a message-only one cannot own the
            // icons' menus).
            self.window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                self.class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            ) as usize;
        }
        self.window as HWND
    }

    fn data(&self, uid: u32) -> NOTIFYICONDATAW {
        // SAFETY: a plain C struct; all zeros is its empty value.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
        d.hWnd = self.window as HWND;
        d.uID = uid;
        d
    }

    fn icon_for(hinstance: HINSTANCE, state: &TrayIconState) -> (usize, bool) {
        unsafe {
            let size = GetSystemMetrics(SM_CXSMICON).max(16);
            if let Some(img) = &state.icon {
                let h = make_icon(img, size);
                if !h.is_null() {
                    return (h as usize, true);
                }
            }
            // The program's icon (resource 1), else the system's.
            let own = LoadImageW(
                hinstance,
                std::ptr::without_provenance::<u16>(1),
                IMAGE_ICON,
                size,
                size,
                0,
            );
            if !own.is_null() {
                return (own as usize, true);
            }
            (
                LoadIconW(std::ptr::null_mut(), IDI_APPLICATION as *const u16) as usize,
                false,
            )
        }
    }

    pub(super) fn set(
        &mut self,
        hinstance: HINSTANCE,
        id: ComponentId,
        state: Option<&TrayIconState>,
    ) {
        let Some(state) = state else {
            if let Some((uid, icon, _)) = self.icons.remove(&id) {
                let mut d = self.data(uid);
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &mut d);
                    if icon != 0 {
                        DestroyIcon(icon as HICON);
                    }
                }
                TRAY_IDS.with(|t| t.borrow_mut().remove(&uid));
            }
            return;
        };
        self.window(hinstance);
        let existing = self.icons.get(&id).map(|(uid, icon, _)| (*uid, *icon));
        let uid = existing.map_or_else(
            || {
                self.next_id += 1;
                self.next_id
            },
            |(u, _)| u,
        );
        let (icon, owned) = Self::icon_for(hinstance, state);
        let mut d = self.data(uid);
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = icon as HICON;
        copy_into(&mut d.szTip, &state.hint);
        unsafe {
            if existing.is_none() || Shell_NotifyIconW(NIM_MODIFY, &mut d) == 0 {
                Shell_NotifyIconW(NIM_ADD, &mut d);
            }
            if let Some((_, old)) = existing
                && old != 0
            {
                DestroyIcon(old as HICON);
            }
        }
        TRAY_IDS.with(|t| t.borrow_mut().insert(uid, id));
        self.icons
            .insert(id, (uid, if owned { icon } else { 0 }, state.clone()));
    }

    pub(super) fn balloon(
        &mut self,
        id: ComponentId,
        title: &str,
        text: &str,
        flags: BalloonFlags,
        timeout_ms: u32,
    ) {
        let Some((uid, _, _)) = self.icons.get(&id) else {
            return;
        };
        let mut d = self.data(*uid);
        d.uFlags = NIF_INFO;
        copy_into(&mut d.szInfo, text);
        copy_into(&mut d.szInfoTitle, title);
        d.uTimeoutOrVersion = timeout_ms;
        d.dwInfoFlags = match flags {
            BalloonFlags::None => 0,
            BalloonFlags::Info => 1,
            BalloonFlags::Warning => 2,
            BalloonFlags::Error => 3,
        };
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &mut d);
        }
    }

    /// After Explorer restarts: every icon again.
    pub(super) fn restore_if_needed(&mut self, hinstance: HINSTANCE) {
        if !TASKBAR_RESTARTED.with(|t| t.replace(false)) {
            return;
        }
        let shown: Vec<(ComponentId, TrayIconState)> = self
            .icons
            .iter()
            .map(|(id, (_, _, s))| (*id, s.clone()))
            .collect();
        for (id, s) in shown {
            if let Some((old_uid, icon, _)) = self.icons.remove(&id) {
                // The uid is reassigned below; drop the stale entry.
                TRAY_IDS.with(|t| t.borrow_mut().remove(&old_uid));
                if icon != 0 {
                    unsafe {
                        DestroyIcon(icon as HICON);
                    }
                }
            }
            self.set(hinstance, id, Some(&s));
        }
    }

    /// The tray window, to own a tray icon's menu.
    pub(super) fn menu_owner(&mut self, hinstance: HINSTANCE) -> HWND {
        self.window(hinstance)
    }

    pub(super) fn after_menu(&self) {
        unsafe {
            // So the menu closes when the user clicks elsewhere.
            PostMessageW(self.window as HWND, WM_NULL, 0, 0);
        }
    }
}

impl Drop for Trays {
    fn drop(&mut self) {
        for (_, (uid, icon, _)) in self.icons.drain() {
            let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
            d.hWnd = self.window as HWND;
            d.uID = uid;
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &mut d);
                if icon != 0 {
                    DestroyIcon(icon as HICON);
                }
            }
        }
    }
}
