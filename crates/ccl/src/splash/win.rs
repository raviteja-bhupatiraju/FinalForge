//! The splash's Win32 window: borderless, topmost, no-activate, layered
//! (it fades), drawn in a memory bitmap on a thread of its own.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{Shared, SplashOptions, ease, percent};

use core::ffi::c_void;

use crate::widgetsets::win32::ffi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    CreateWindowExW, DefWindowProcW, DeleteDC, DeleteObject, DestroyIcon, DestroyWindow,
    DispatchMessageW, EndPaint, FillRect, GetClientRect, GetCurrentThreadId, GetLastError,
    GetMessageW, GetModuleHandleW, GetStockObject, InvalidateRect, IsWindowVisible, LoadCursorW,
    LoadImageW, MSG as Msg, PAINTSTRUCT as PaintStruct, PostQuitMessage, RECT as Rect,
    RegisterClassExW, SelectObject, SetBkMode, SetTextColor, ShowWindow, TranslateMessage,
    WNDCLASSEXW as WndClassExW,
};

type Handle = *mut c_void;
const NONE: Handle = std::ptr::null_mut();

// What the widgetset's bindings (`ffi`) do not declare, or declare privately: the signatures
// match the other declarations of these functions in the crate.
#[link(name = "user32")]
unsafe extern "system" {
    fn SetTimer(
        h: Handle,
        id: usize,
        ms: u32,
        proc_: Option<unsafe extern "system" fn(Handle, u32, usize, u32)>,
    ) -> usize;
    fn SetLayeredWindowAttributes(h: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    fn DrawIconEx(
        hdc: Handle,
        x: i32,
        y: i32,
        icon: Handle,
        cx: i32,
        cy: i32,
        step: u32,
        brush: Handle,
        flags: u32,
    ) -> i32;
    fn UnregisterClassW(class: *const u16, inst: Handle) -> i32;
    fn DrawTextW(hdc: Handle, text: *const u16, len: i32, r: *mut Rect, flags: u32) -> i32;
    fn EnumWindows(proc_: unsafe extern "system" fn(Handle, isize) -> i32, param: isize) -> i32;
    fn GetWindowThreadProcessId(h: Handle, pid: *mut u32) -> u32;
    fn GetClassNameW(h: Handle, buf: *mut u16, max: i32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: *mut c_void, win_ini: u32) -> i32;
    fn GetDpiForSystem() -> u32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn RoundRect(hdc: Handle, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> i32;
}
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
}

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x8;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const WS_EX_LAYERED: u32 = 0x8_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const SW_SHOWNOACTIVATE: i32 = 4;
const WM_DESTROY: u32 = 0x2;
const WM_PAINT: u32 = 0xF;
const WM_ERASEBKGND: u32 = 0x14;
const WM_TIMER: u32 = 0x113;
const SRCCOPY: u32 = 0x00CC_0020;
const TRANSPARENT: i32 = 1;
const NULL_PEN: i32 = 8;
const IMAGE_ICON: u32 = 1;
const DI_NORMAL: u32 = 3;
const LWA_ALPHA: u32 = 2;
const SPI_GETWORKAREA: u32 = 0x30;
const DT_RIGHT: u32 = 0x2;
const DT_VCENTER: u32 = 0x4;
const DT_SINGLELINE: u32 = 0x20;
const DT_NOPREFIX: u32 = 0x800;
const DT_END_ELLIPSIS: u32 = 0x8000;
const FF_CLEARTYPE: u32 = 5;
const TICK_MS: u32 = 16;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

/// A window class of the splash's own.
const CLASS: &str = "CCLSplash";

/// `0xRRGGBB` as a COLORREF (`0x00BBGGRR`).
const fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

/// What the window procedure keeps between messages (it runs on this thread only).
struct Local {
    shared: Arc<Shared>,
    options: SplashOptions,
    scale: f32,
    icon: Handle,
    fonts: [Handle; 4],
    shown: f32,
    shine: f32,
    began: Instant,
    /// When the start was over and the program's window not yet seen.
    waiting_since: Option<Instant>,
    /// The fade in progress (255: opaque).
    alpha: Option<i32>,
    own_thread: u32,
}

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The splash's thread: makes the window, runs its messages, ends with it.
pub(super) fn run(shared: Arc<Shared>, options: SplashOptions) {
    // The awareness the program asks for later, so the window is drawn at the screen's own
    // resolution and not stretched.
    crate::startup::set_dpi_awareness();
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WndClassExW {
            cbSize: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc_),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: NONE,
            hCursor: LoadCursorW(NONE, 32512 as *const u16),
            hbrBackground: NONE,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: NONE,
        };
        // A second splash in the process finds the class there already: that is no failure.
        if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            shared.active.store(false, Ordering::Relaxed);
            return;
        }
        let dpi = GetDpiForSystem().max(96);
        let scale = dpi as f32 / 96.0;
        let (w, h) = (
            (options.width as f32 * scale).round() as i32,
            (options.height as f32 * scale).round() as i32,
        );
        // The middle of the primary monitor's work area.
        let mut area = Rect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut Rect).cast(), 0);
        let (x, y) = (
            area.left + (area.right - area.left - w) / 2,
            area.top + (area.bottom - area.top - h) / 2,
        );
        let title = wide(&options.window_title);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            NONE,
            NONE,
            inst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            shared.active.store(false, Ordering::Relaxed);
            return;
        }
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        // The program's icon (a resource of the executable), at the size it is drawn.
        let icon_px = (72.0 * scale).round() as i32;
        let icon = options.icon_resource.map_or(NONE, |id| {
            LoadImageW(
                inst,
                id as usize as *const u16,
                IMAGE_ICON,
                icon_px,
                icon_px,
                0,
            )
        });
        let face = options.font_face.clone();
        let font = |pt: f32, weight: i32, face: &str| {
            let face = wide(face);
            CreateFontW(
                -((pt * dpi as f32 / 72.0).round() as i32),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                FF_CLEARTYPE,
                0,
                face.as_ptr(),
            )
        };
        let semibold = if face == "Segoe UI" {
            "Segoe UI Semibold".to_string()
        } else {
            face.clone()
        };
        let fonts = [
            font(30.0, 600, &semibold),
            font(11.5, 400, &face),
            font(10.5, 400, &face),
            font(9.0, 400, &face),
        ];
        let local = Local {
            shared: shared.clone(),
            options,
            scale,
            icon,
            fonts,
            shown: 0.0,
            shine: 0.0,
            began: Instant::now(),
            waiting_since: None,
            alpha: None,
            own_thread: GetCurrentThreadId(),
        };
        LOCAL.with(|l| *l.borrow_mut() = Some(local));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        SetTimer(hwnd, 1, TICK_MS, None);
        let mut msg = std::mem::zeroed::<Msg>();
        while GetMessageW(&mut msg, NONE, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        LOCAL.with(|l| {
            if let Some(local) = l.borrow_mut().take() {
                for f in local.fonts {
                    DeleteObject(f);
                }
                if !local.icon.is_null() {
                    DestroyIcon(local.icon);
                }
            }
        });
        UnregisterClassW(class.as_ptr(), inst);
    }
    shared.active.store(false, Ordering::Relaxed);
}

unsafe extern "system" fn proc_(hwnd: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            unsafe {
                let mut ps = std::mem::zeroed::<PaintStruct>();
                let hdc = BeginPaint(hwnd, &mut ps);
                LOCAL.with(|local| {
                    if let Some(local) = local.borrow().as_ref() {
                        paint(hwnd, hdc, local);
                    }
                });
                EndPaint(hwnd, &ps);
            }
            0
        }
        WM_TIMER => {
            LOCAL.with(|local| {
                if let Some(local) = local.borrow_mut().as_mut() {
                    tick(hwnd, local);
                }
            });
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

/// One step of the animation: the bar eases, the shine moves, the end is looked for.
fn tick(hwnd: Handle, local: &mut Local) {
    let goal = f32::from_bits(local.shared.goal.load(Ordering::Relaxed));
    local.shown = ease(local.shown, goal);
    local.shine = (local.shine + TICK_MS as f32 / 1400.0) % 1.4;
    if let Some(a) = local.alpha {
        // Fading out: about 190 ms.
        let a = a - 22;
        if a <= 0 {
            unsafe { DestroyWindow(hwnd) };
            return;
        }
        local.alpha = Some(a);
        unsafe { SetLayeredWindowAttributes(hwnd, 0, a as u8, LWA_ALPHA) };
    } else {
        let over = local.shared.close.load(Ordering::Relaxed)
            || local.began.elapsed() > local.options.timeout;
        let done = local.shared.finished.load(Ordering::Relaxed) && local.shown >= goal - 0.001;
        if done && local.waiting_since.is_none() {
            local.waiting_since = Some(Instant::now());
        }
        // Gone when the program's window is up (or, if it never comes, after three seconds).
        let window_up = local.waiting_since.is_some_and(|t| {
            t.elapsed() > Duration::from_millis(120)
                && (local.options.wait_for_class.is_empty()
                    || window_visible(&local.options.wait_for_class, local.own_thread)
                    || t.elapsed() > Duration::from_secs(3))
        });
        if over || window_up {
            local.alpha = Some(255);
        }
    }
    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
}

/// Whether a visible window of `class` of this process (not the splash's) is on the screen.
fn window_visible(class: &str, own_thread: u32) -> bool {
    struct Search {
        pid: u32,
        own_thread: u32,
        class: String,
        found: bool,
    }
    unsafe extern "system" fn each(hwnd: Handle, param: isize) -> i32 {
        let s = unsafe { &mut *(param as *mut Search) };
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == s.pid && thread != s.own_thread && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut name = [0u16; 64];
            let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), 64) }.max(0) as usize;
            if String::from_utf16_lossy(&name[..n]) == s.class {
                s.found = true;
                return 0;
            }
        }
        1
    }
    let mut s = Search {
        pid: unsafe { GetCurrentProcessId() },
        own_thread,
        class: class.to_string(),
        found: false,
    };
    unsafe { EnumWindows(each, &mut s as *mut Search as isize) };
    s.found
}

/// The splash, painted in a memory bitmap and copied over in one go (no flicker).
fn paint(hwnd: Handle, hdc: Handle, local: &Local) {
    unsafe {
        let mut rc = Rect::default();
        GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right, rc.bottom);
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp);
        draw(mem, w, h, local);
        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }
}

fn fill(hdc: Handle, r: Rect, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, &r, brush);
        DeleteObject(brush);
    }
}

/// A capsule (rounded on both ends) of `color`.
fn capsule(hdc: Handle, r: Rect, color: u32) {
    if r.right <= r.left {
        return;
    }
    unsafe {
        let brush = CreateSolidBrush(color);
        let (old_brush, old_pen) = (
            SelectObject(hdc, brush),
            SelectObject(hdc, GetStockObject(NULL_PEN)),
        );
        let d = r.bottom - r.top;
        RoundRect(hdc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(brush);
    }
}

fn text(hdc: Handle, font: Handle, color: u32, s: &str, mut r: Rect, flags: u32) {
    unsafe {
        let old = SelectObject(hdc, font);
        SetTextColor(hdc, color);
        let s = wide(s);
        DrawTextW(
            hdc,
            s.as_ptr(),
            -1,
            &mut r,
            flags | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER,
        );
        SelectObject(hdc, old);
    }
}

fn draw(hdc: Handle, w: i32, h: i32, local: &Local) {
    let px = |v: i32| (v as f32 * local.scale).round() as i32;
    let rect = |l: i32, t: i32, r: i32, b: i32| Rect {
        left: px(l),
        top: px(t),
        right: px(r),
        bottom: px(b),
    };
    // The layout is for the default 560 by 276; a splash of another size keeps its margins.
    let design_w = local.options.width;
    let c = &local.options.colors;
    let (background, border, track, accent, shine) = (
        colorref(c.background),
        colorref(c.border),
        colorref(c.track),
        colorref(c.accent),
        colorref(c.shine),
    );
    let (title_c, subtitle_c, status_c, faint_c) = (
        colorref(c.title),
        colorref(c.subtitle),
        colorref(c.status),
        colorref(c.faint),
    );
    unsafe { SetBkMode(hdc, TRANSPARENT) };
    fill(
        hdc,
        Rect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        },
        background,
    );
    // A one-pixel frame.
    let edge = 1.max(px(1) / 2);
    for r in [
        Rect {
            left: 0,
            top: 0,
            right: w,
            bottom: edge,
        },
        Rect {
            left: 0,
            top: h - edge,
            right: w,
            bottom: h,
        },
        Rect {
            left: 0,
            top: 0,
            right: edge,
            bottom: h,
        },
        Rect {
            left: w - edge,
            top: 0,
            right: w,
            bottom: h,
        },
    ] {
        fill(hdc, r, border);
    }
    // The mark and the name.
    if !local.icon.is_null() {
        unsafe {
            DrawIconEx(
                hdc,
                px(40),
                px(40),
                local.icon,
                px(72),
                px(72),
                0,
                NONE,
                DI_NORMAL,
            )
        };
    }
    let right = design_w - 40;
    let [title_font, subtitle_font, status_font, small_font] = local.fonts;
    text(
        hdc,
        title_font,
        title_c,
        &local.options.title,
        rect(132, 38, right, 92),
        0,
    );
    text(
        hdc,
        subtitle_font,
        subtitle_c,
        &local.options.subtitle,
        rect(133, 90, right, 116),
        0,
    );
    // What is going on, and how far.
    let words = local
        .shared
        .text
        .lock()
        .map(|t| t.clone())
        .unwrap_or_default();
    text(
        hdc,
        status_font,
        status_c,
        &words,
        rect(40, 178, right - 80, 204),
        DT_END_ELLIPSIS,
    );
    text(
        hdc,
        status_font,
        subtitle_c,
        &percent(local.shown),
        rect(right - 80, 178, right, 204),
        DT_RIGHT,
    );
    let bar = rect(40, 214, right, 218);
    capsule(hdc, bar, track);
    let filled = bar.left + ((bar.right - bar.left) as f32 * local.shown).round() as i32;
    let fill_rect = Rect {
        right: filled.max(bar.left),
        ..bar
    };
    capsule(hdc, fill_rect, accent);
    // A highlight that runs along the filled part: the start is alive even while it waits.
    let span = (fill_rect.right - fill_rect.left) as f32;
    if span > 24.0 * local.scale {
        let band = 56.0 * local.scale;
        let at = fill_rect.left as f32 - band + (span + band) * (local.shine / 1.4).clamp(0.0, 1.0);
        let (l, r) = (
            (at.max(fill_rect.left as f32)) as i32,
            ((at + band).min(fill_rect.right as f32)) as i32,
        );
        if r > l {
            capsule(
                hdc,
                Rect {
                    left: l,
                    right: r,
                    ..fill_rect
                },
                shine,
            );
        }
    }
    let mid = design_w / 2 - 40;
    text(
        hdc,
        small_font,
        faint_c,
        &local.options.footer_left,
        rect(40, 236, mid.max(240), 258),
        0,
    );
    // The right footer, at the right of the same line.
    text(
        hdc,
        small_font,
        faint_c,
        &local.options.footer_right,
        rect(mid.max(240), 236, right, 258),
        DT_RIGHT,
    );
}
