//! Page transitions on Win32 (feature `animation`, see [`crate::transition`]).
//!
//! Native child windows cannot be faded or moved as pictures, so a page
//! transition works with pictures of them:
//!
//! 1. [`begin`] (before the switch is synced) prints the page area of the
//!    container into a bitmap (`WM_PRINTCLIENT` for the container,
//!    `WM_PRINT` with `PRF_CHILDREN` for each visible child window, so
//!    covered and off-screen windows print too), and puts an overlay child
//!    window over that area showing it: the old page stays on screen.
//! 2. The sync shows the new page under the overlay (the pages have
//!    `WS_CLIPSIBLINGS`; [`raise`] keeps the overlay on top when the
//!    children are restacked); right after it, [`after_sync`] prints the
//!    area again: the new page.
//! 3. A thread timer (about 60 frames a second) repaints the overlay with
//!    the two pictures composed ([`compose`]: `AlphaBlend` for a fade,
//!    offset blits for a slide, a `HALFTONE` stretch for a zoom) until the
//!    duration has passed; then the overlay goes and the real page, already
//!    painted under it, shows.  The overlay never takes the mouse
//!    (`HTTRANSPARENT`): the new page is usable at once.
//!
//! A second switch of the same container finishes the running transition
//! first; one asked again before the sync (several panels of a group
//! collapsing together) joins the pending one.  A resized container ends
//! its transition at once; a destroyed one takes the overlay with it.
//! Top-level windows (the CCL-drawn notifications) fade with their layered
//! alpha instead (and move a little for the slides).  Everything is in
//! device pixels of the real windows, so any DPI works.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use super::ffi::*;
use super::{AppGuard, hwnd_of, with_app};
use crate::animation::Easing;
use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::{Canvas, Image};
use crate::transition::{Transition, TransitionRequest, TransitionTarget};

#[link(name = "user32")]
unsafe extern "system" {
    fn SetTimer(
        hwnd: HWND,
        id: usize,
        ms: u32,
        proc_: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;
    fn SetLayeredWindowAttributes(hwnd: HWND, key: COLORREF, alpha: u8, flags: DWORD) -> BOOL;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn StretchBlt(
        dst: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        rop: DWORD,
    ) -> BOOL;
    fn SetStretchBltMode(hdc: HDC, mode: i32) -> i32;
}

const GW_HWNDNEXT: u32 = 2;
const GW_CHILD: u32 = 5;
/// `WM_PRINT`.
const WM_PRINT: u32 = 0x0317;
/// `WM_PRINTCLIENT`.
pub(crate) const WM_PRINTCLIENT: u32 = 0x0318;
const PRF_NONCLIENT: usize = 0x02;
const PRF_CLIENT: usize = 0x04;
const PRF_ERASEBKGND: usize = 0x08;
const PRF_CHILDREN: usize = 0x10;
const HALFTONE: i32 = 4;
const LWA_ALPHA: DWORD = 2;
/// The frame interval asked of the timer (Windows rounds it to its tick).
const FRAME_MS: u32 = 15;
/// How far a sliding window moves, in logical pixels.
const WINDOW_SLIDE: i32 = 24;
/// The longest a transition waits for the new picture (its container
/// busy) before it gives up and shows the page.
const PENDING_LIMIT: Duration = Duration::from_millis(500);

/// A 32-bit top-down DIB selected into a memory DC.
pub struct Shot {
    pub dc: HDC,
    bmp: HGDIOBJ,
    old: HGDIOBJ,
    pub w: i32,
    pub h: i32,
    bits: *mut u32,
}

impl Shot {
    pub fn new(w: i32, h: i32) -> Option<Shot> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            Some(Shot {
                dc,
                bmp,
                old,
                w,
                h,
                bits: bits.cast(),
            })
        }
    }
    /// The pixels as an opaque image.
    pub fn to_image(&self) -> Image {
        unsafe {
            GdiFlush();
            let px = std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize);
            let mut img = Image::new(self.w, self.h);
            for (d, s) in img.pixels.iter_mut().zip(px) {
                *d = s | 0xFF00_0000;
            }
            img
        }
    }
    /// A shot holding `img`.
    pub fn from_image(img: &Image) -> Option<Shot> {
        let s = Shot::new(img.width, img.height)?;
        unsafe {
            let px = std::slice::from_raw_parts_mut(s.bits, (s.w * s.h) as usize);
            px.copy_from_slice(&img.pixels);
        }
        Some(s)
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// The eased progress of `kind` at time fraction `t`.
pub fn eased(kind: Transition, t: f64) -> f64 {
    match kind {
        Transition::Fade => Easing::SineInOut.apply(t),
        _ => Easing::CubicOut.apply(t),
    }
}

/// Draws the frame of `kind` at eased progress `t` (0: all old, 1: all
/// new) into `dst` (`w` x `h` device pixels), from the pictures `old` and
/// `new` of that size.  `scratch` (as large) is used by the zoom.  Without
/// `new` (not printed yet) the old picture shows.
///
/// # Safety
/// The DCs must be valid memory DCs with bitmaps of at least `w` x `h`.
pub unsafe fn compose(
    dst: HDC,
    scratch: HDC,
    w: i32,
    h: i32,
    old: HDC,
    new: Option<HDC>,
    kind: Transition,
    t: f64,
) {
    let t = t.clamp(0.0, 1.0);
    unsafe {
        let Some(new) = new.filter(|_| t > 0.0) else {
            BitBlt(dst, 0, 0, w, h, old, 0, 0, SRCCOPY);
            return;
        };
        let alpha = |t: f64| BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: (t * 255.0).round() as u8,
            AlphaFormat: 0,
        };
        let dx = (w as f64 * t).round() as i32;
        let dy = (h as f64 * t).round() as i32;
        match kind {
            Transition::SlideLeft => {
                BitBlt(dst, 0, 0, w - dx, h, old, dx, 0, SRCCOPY);
                BitBlt(dst, w - dx, 0, dx, h, new, 0, 0, SRCCOPY);
            }
            Transition::SlideRight => {
                BitBlt(dst, dx, 0, w - dx, h, old, 0, 0, SRCCOPY);
                BitBlt(dst, 0, 0, dx, h, new, w - dx, 0, SRCCOPY);
            }
            Transition::SlideUp => {
                BitBlt(dst, 0, 0, w, h - dy, old, 0, dy, SRCCOPY);
                BitBlt(dst, 0, h - dy, w, dy, new, 0, 0, SRCCOPY);
            }
            Transition::SlideDown => {
                BitBlt(dst, 0, dy, w, h - dy, old, 0, 0, SRCCOPY);
                BitBlt(dst, 0, 0, w, dy, new, 0, h - dy, SRCCOPY);
            }
            Transition::Zoom => {
                // The new page grows from 92 % while it fades in: stretched
                // smoothly over a copy of the old one, then blended.
                let s = 0.92 + 0.08 * t;
                let (nw, nh) = ((w as f64 * s).round() as i32, (h as f64 * s).round() as i32);
                BitBlt(dst, 0, 0, w, h, old, 0, 0, SRCCOPY);
                BitBlt(scratch, 0, 0, w, h, old, 0, 0, SRCCOPY);
                SetStretchBltMode(scratch, HALFTONE);
                SetBrushOrgEx(scratch, 0, 0, std::ptr::null_mut());
                StretchBlt(
                    scratch,
                    (w - nw) / 2,
                    (h - nh) / 2,
                    nw,
                    nh,
                    new,
                    0,
                    0,
                    w,
                    h,
                    SRCCOPY,
                );
                AlphaBlend(dst, 0, 0, w, h, scratch, 0, 0, w, h, alpha(t));
            }
            Transition::Fade | Transition::None => {
                BitBlt(dst, 0, 0, w, h, old, 0, 0, SRCCOPY);
                AlphaBlend(dst, 0, 0, w, h, new, 0, 0, w, h, alpha(t));
            }
        }
    }
}

/// [`compose`] on images (same size): the frame as an image (for tests
/// and pictures of the transitions).
pub fn compose_images(old: &Image, new: &Image, kind: Transition, t: f64) -> Option<Image> {
    let (o, n) = (Shot::from_image(old)?, Shot::from_image(new)?);
    let (dst, scratch) = (
        Shot::new(old.width, old.height)?,
        Shot::new(old.width, old.height)?,
    );
    unsafe {
        compose(dst.dc, scratch.dc, o.w, o.h, o.dc, Some(n.dc), kind, t);
    }
    Some(dst.to_image())
}

/// What a running transition animates.
enum What {
    /// Pages: an overlay window in `parent` over `rect` (client
    /// coordinates of `parent`).
    Area {
        overlay: HWND,
        parent: HWND,
        rect: RECT,
        parent_size: (i32, i32),
        old: Shot,
        new: Option<Shot>,
        frame: Shot,
        scratch: Shot,
    },
    /// A top-level window fading in (`show`) or out; `hwnd` once it
    /// exists, `home` its place.
    Window {
        hwnd: HWND,
        show: bool,
        home: (i32, i32),
        slide: (i32, i32),
        alpha: u8,
    },
}

struct Run {
    container: ComponentId,
    kind: Transition,
    duration: Duration,
    /// When the animation started (`None`: waiting for the new picture,
    /// or for the window to show); `asked` when it was asked for.
    started: Option<Instant>,
    asked: Instant,
    what: What,
}

thread_local! {
    static RUNS: RefCell<Vec<Run>> = const { RefCell::new(Vec::new()) };
    static TIMER: Cell<usize> = const { Cell::new(0) };
    static CLASS: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

fn any_running() -> bool {
    RUNS.with(|r| r.try_borrow().is_ok_and(|r| !r.is_empty()))
}

/// The overlay window class, registered when first needed.
fn class() -> *const u16 {
    CLASS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_empty() {
            *c = "CCLTransition\0".encode_utf16().collect();
            unsafe {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(overlay_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: GetModuleHandleW(std::ptr::null()),
                    hIcon: std::ptr::null_mut(),
                    hCursor: std::ptr::null_mut(),
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: c.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                RegisterClassExW(&wc);
            }
        }
        c.as_ptr()
    })
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    crate::fault::callback(
        || unsafe { DefWindowProcW(hwnd, msg, w, l) },
        || unsafe { overlay_message(hwnd, msg, w, l) },
    )
}

unsafe fn overlay_message(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // The mouse goes to the page under it: usable at once.
            WM_NCHITTEST => HTTRANSPARENT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                paint_overlay(hwnd, hdc);
                EndPaint(hwnd, &ps);
                0
            }
            // Printed with its parent (a window picture shows the frame).
            WM_PRINTCLIENT => {
                paint_overlay(hwnd, w as HDC);
                0
            }
            // Gone with its container: forget the transition.
            WM_DESTROY => {
                let gone = RUNS.with(|r| {
                    let Ok(mut r) = r.try_borrow_mut() else {
                        return None;
                    };
                    let i = r.iter().position(
                        |run| matches!(run.what, What::Area { overlay, .. } if overlay == hwnd),
                    )?;
                    Some(r.remove(i))
                });
                drop(gone);
                DefWindowProcW(hwnd, msg, w, l)
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Paints the frame of overlay `hwnd` now into `hdc`.
unsafe fn paint_overlay(hwnd: HWND, hdc: HDC) {
    RUNS.with(|r| {
        let Ok(r) = r.try_borrow() else { return };
        let Some(run) = r
            .iter()
            .find(|run| matches!(run.what, What::Area { overlay, .. } if overlay == hwnd))
        else {
            return;
        };
        if let What::Area {
            old,
            new,
            frame,
            scratch,
            ..
        } = &run.what
        {
            let t = run.started.map_or(0.0, |s| {
                (s.elapsed().as_secs_f64() / run.duration.as_secs_f64().max(0.001)).min(1.0)
            });
            unsafe {
                compose(
                    frame.dc,
                    scratch.dc,
                    old.w,
                    old.h,
                    old.dc,
                    new.as_ref().map(|n| n.dc),
                    run.kind,
                    eased(run.kind, t),
                );
                BitBlt(hdc, 0, 0, old.w, old.h, frame.dc, 0, 0, SRCCOPY);
            }
        }
    });
}

/// `hwnd`'s rectangle in the client coordinates of `parent`.
unsafe fn rect_in(hwnd: HWND, parent: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r);
        MapWindowPoints(
            std::ptr::null_mut(),
            parent,
            (&mut r as *mut RECT).cast(),
            2,
        );
    }
    r
}

fn intersect(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

/// Prints `rect` of `parent`'s client area (its own paint, then its
/// visible child windows bottom to top, except `skip`) into a new shot
/// filled with `back` first.
unsafe fn capture(parent: HWND, rect: RECT, skip: HWND, back: COLORREF) -> Option<Shot> {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let shot = Shot::new(w, h)?;
    unsafe {
        let dc = shot.dc;
        let brush = CreateSolidBrush(back);
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            brush,
        );
        DeleteObject(brush);
        let saved = SaveDC(dc);
        SetViewportOrgEx(dc, -rect.left, -rect.top, std::ptr::null_mut());
        SendMessageW(
            parent,
            WM_PRINTCLIENT,
            dc as WPARAM,
            (PRF_CLIENT | PRF_ERASEBKGND) as LPARAM,
        );
        RestoreDC(dc, saved);
        let mut kids = Vec::new();
        let mut c = GetWindow(parent, GW_CHILD);
        while !c.is_null() && kids.len() < 4096 {
            kids.push(c);
            c = GetWindow(c, GW_HWNDNEXT);
        }
        for &k in kids.iter().rev() {
            if k == skip || GetWindowLongW(k, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                continue;
            }
            let r = rect_in(k, parent);
            let i = intersect(r, rect);
            if i.right <= i.left || i.bottom <= i.top {
                continue;
            }
            let saved = SaveDC(dc);
            SetViewportOrgEx(
                dc,
                r.left - rect.left,
                r.top - rect.top,
                std::ptr::null_mut(),
            );
            IntersectClipRect(dc, 0, 0, r.right - r.left, r.bottom - r.top);
            SendMessageW(
                k,
                WM_PRINT,
                dc as WPARAM,
                (PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN) as LPARAM,
            );
            RestoreDC(dc, saved);
        }
        GdiFlush();
    }
    Some(shot)
}

/// The background a capture starts from: `id`'s color.
fn back_color(app: &App, id: ComponentId) -> COLORREF {
    super::canvas::colorref(app.effective_color(id))
}

fn ensure_timer() {
    if TIMER.with(|t| t.get()) == 0 {
        let id = unsafe { SetTimer(std::ptr::null_mut(), 0, FRAME_MS, Some(timer_proc)) };
        TIMER.with(|t| t.set(id));
    }
}

fn stop_timer_if_idle() {
    if !any_running() {
        let id = TIMER.with(|t| t.replace(0));
        if id != 0 {
            unsafe {
                KillTimer(std::ptr::null_mut(), id);
            }
        }
    }
}

unsafe extern "system" fn timer_proc(_hwnd: HWND, _msg: u32, _id: usize, _time: u32) {
    crate::fault::callback(|| (), tick);
}

/// `begin_transition` of the Win32 widgetset.
pub(crate) fn begin(app: &App, req: &TransitionRequest) -> bool {
    let _g = AppGuard::set(app);
    match req.target {
        TransitionTarget::Pages { old, new } => begin_pages(app, req, old, new),
        TransitionTarget::ShowWindow => begin_window(req, true),
        TransitionTarget::HideWindow => begin_window(req, false),
    }
}

fn begin_pages(
    app: &App,
    req: &TransitionRequest,
    old: Option<ComponentId>,
    new: Option<ComponentId>,
) -> bool {
    // Asked again before the sync: the pending one covers it.
    let pending = RUNS.with(|r| {
        r.borrow()
            .iter()
            .any(|run| run.container == req.container && run.started.is_none())
    });
    if pending {
        return true;
    }
    finish(Some(req.container));
    let Some(parent) = hwnd_of(req.container) else {
        return false;
    };
    unsafe {
        if IsWindowVisible(parent) == 0 {
            return false;
        }
        let mut client = RECT::default();
        GetClientRect(parent, &mut client);
        let page = [old, new]
            .into_iter()
            .flatten()
            .filter_map(hwnd_of)
            .find(|h| IsWindowVisible(*h) != 0 || Some(*h) == new.and_then(hwnd_of));
        let rect = intersect(page.map_or(client, |h| rect_in(h, parent)), client);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        if w <= 0 || h <= 0 {
            return false;
        }
        let back = back_color(app, old.unwrap_or(req.container));
        let (Some(shot), Some(frame), Some(scratch)) = (
            capture(parent, rect, std::ptr::null_mut(), back),
            Shot::new(w, h),
            Shot::new(w, h),
        ) else {
            return false;
        };
        let overlay = CreateWindowExW(
            0,
            class(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS,
            rect.left,
            rect.top,
            w,
            h,
            parent,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        if overlay.is_null() {
            return false;
        }
        let now = Instant::now();
        RUNS.with(|r| {
            r.borrow_mut().push(Run {
                container: req.container,
                kind: req.kind,
                duration: Duration::from_millis(req.duration_ms.max(1) as u64),
                started: None,
                asked: now,
                what: What::Area {
                    overlay,
                    parent,
                    rect,
                    parent_size: (client.right, client.bottom),
                    old: shot,
                    new: None,
                    frame,
                    scratch,
                },
            })
        });
        // On top, showing the old page, before anything else paints.
        SetWindowPos(
            overlay,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        UpdateWindow(overlay);
    }
    ensure_timer();
    true
}

fn begin_window(req: &TransitionRequest, show: bool) -> bool {
    finish(Some(req.container));
    let hwnd = hwnd_of(req.container).unwrap_or(std::ptr::null_mut());
    unsafe {
        if show && !hwnd.is_null() && IsWindowVisible(hwnd) != 0 {
            return false;
        }
        if !show && (hwnd.is_null() || IsWindowVisible(hwnd) == 0) {
            return false;
        }
    }
    let m = super::metrics_for(hwnd);
    let d = m.dev(WINDOW_SLIDE);
    // Where it comes from (or goes to), relative to its place.
    let toward = match req.kind {
        Transition::SlideLeft => (d, 0),
        Transition::SlideRight => (-d, 0),
        Transition::SlideUp => (0, d),
        Transition::SlideDown => (0, -d),
        _ => (0, 0),
    };
    let slide = if show { toward } else { (-toward.0, -toward.1) };
    let now = Instant::now();
    let mut run = Run {
        container: req.container,
        kind: req.kind,
        duration: Duration::from_millis(req.duration_ms.max(1) as u64),
        started: None,
        asked: now,
        what: What::Window {
            hwnd: std::ptr::null_mut(),
            show,
            home: (0, 0),
            slide,
            alpha: 255,
        },
    };
    if !show {
        start_window(&mut run, hwnd);
    }
    RUNS.with(|r| r.borrow_mut().push(run));
    ensure_timer();
    true
}

/// The window of a window run exists (and is about to show, or shows).
fn start_window(run: &mut Run, h: HWND) {
    let What::Window {
        hwnd,
        show,
        home,
        alpha,
        ..
    } = &mut run.what
    else {
        return;
    };
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        *hwnd = h;
        *home = (r.left, r.top);
        *alpha = with_app(|app| {
            app.form(run.container)
                .map(|f| f.form())
                .filter(|f| f.alpha_blend())
                .map(|f| f.alpha_blend_value().clamp(0, 255) as u8)
        })
        .flatten()
        .unwrap_or(255);
        if *show {
            SetWindowLongW(
                h,
                GWL_EXSTYLE,
                (GetWindowLongW(h, GWL_EXSTYLE) as u32 | WS_EX_LAYERED) as i32,
            );
            SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA);
        }
    }
    run.started = Some(Instant::now());
    apply_window(run, 0.0);
}

/// Sets a window run's alpha and place for time fraction `t`.
fn apply_window(run: &Run, t: f64) {
    let What::Window {
        hwnd,
        show,
        home,
        slide,
        alpha,
    } = run.what
    else {
        return;
    };
    if hwnd.is_null() {
        return;
    }
    let e = eased(run.kind, t);
    let shown = if show { e } else { 1.0 - e };
    // Away from home: all the way at the start of a show, at the end of a
    // hide.
    let off = if show { 1.0 - e } else { e };
    unsafe {
        SetWindowLongW(
            hwnd,
            GWL_EXSTYLE,
            (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 | WS_EX_LAYERED) as i32,
        );
        SetLayeredWindowAttributes(hwnd, 0, (alpha as f64 * shown).round() as u8, LWA_ALPHA);
        if slide != (0, 0) {
            let (x, y) = (
                home.0 + (slide.0 as f64 * off).round() as i32,
                home.1 + (slide.1 as f64 * off).round() as i32,
            );
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Top-level form `id` is about to be shown (`ShowWindow` in the sync): a
/// pending fade-in starts transparent.
pub(crate) fn before_show(id: ComponentId, hwnd: HWND) {
    if !any_running() {
        return;
    }
    RUNS.with(|r| {
        let mut r = r.borrow_mut();
        if let Some(run) = r.iter_mut().find(|run| {
            run.container == id
                && run.started.is_none()
                && matches!(run.what, What::Window { show: true, .. })
        }) {
            start_window(run, hwnd);
        }
    });
}

/// After a sync pass: prints the new pages of pending transitions, and
/// puts the overlays and fading windows right again.
pub(crate) fn after_sync(app: &App) {
    if !any_running() {
        return;
    }
    RUNS.with(|r| {
        let mut r = r.borrow_mut();
        for run in r.iter_mut() {
            match &mut run.what {
                What::Area {
                    overlay,
                    parent,
                    rect,
                    new,
                    ..
                } => unsafe {
                    SetWindowPos(
                        *overlay,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    // The container's own paint needs it in the application.
                    if new.is_none() && app.control(run.container).is_some() {
                        *new = capture(*parent, *rect, *overlay, back_color(app, run.container));
                        run.started = Some(Instant::now());
                    }
                },
                What::Window { .. } => {
                    if run.started.is_some() {
                        let t = run.started.map_or(0.0, |s| {
                            s.elapsed().as_secs_f64() / run.duration.as_secs_f64().max(0.001)
                        });
                        apply_window(run, t.min(1.0));
                    }
                }
            }
        }
    });
}

/// Puts the overlays in `parent` above its other children again (after a
/// restack of the children).
pub(crate) fn raise(parent: HWND) {
    if !any_running() {
        return;
    }
    RUNS.with(|r| {
        for run in r.borrow().iter() {
            if let What::Area {
                overlay, parent: p, ..
            } = run.what
                && p == parent
            {
                unsafe {
                    SetWindowPos(
                        overlay,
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
    });
}

/// Control `id` was moved or resized: its transitions end.
pub(crate) fn bounds_changed(id: ComponentId) {
    if any_running()
        && RUNS.with(|r| {
            r.borrow()
                .iter()
                .any(|run| run.container == id && matches!(run.what, What::Area { .. }))
        })
    {
        finish(Some(id));
    }
}

/// One frame of every running transition.
fn tick() {
    with_app(after_sync);
    let mut done: Vec<Run> = Vec::new();
    let mut repaint: Vec<HWND> = Vec::new();
    RUNS.with(|r| {
        let Ok(mut r) = r.try_borrow_mut() else {
            return;
        };
        let mut i = 0;
        while i < r.len() {
            let run = &r[i];
            let t = run
                .started
                .map(|s| s.elapsed().as_secs_f64() / run.duration.as_secs_f64().max(0.001));
            let over = match (&run.what, t) {
                // Never got its new picture (or its window): give up.
                (_, None) => run.asked.elapsed() > PENDING_LIMIT,
                (
                    What::Area {
                        overlay,
                        parent,
                        parent_size,
                        ..
                    },
                    Some(t),
                ) => unsafe {
                    let mut c = RECT::default();
                    let gone = IsWindow(*parent) == 0
                        || IsWindow(*overlay) == 0
                        || GetClientRect(*parent, &mut c) == 0
                        || (c.right, c.bottom) != *parent_size;
                    if !gone && t < 1.0 {
                        repaint.push(*overlay);
                    }
                    gone || t >= 1.0
                },
                (What::Window { hwnd, .. }, Some(t)) => {
                    if unsafe { IsWindow(*hwnd) } == 0 {
                        true
                    } else {
                        apply_window(run, t.min(1.0));
                        t >= 1.0
                    }
                }
            };
            if over {
                done.push(r.remove(i));
            } else {
                i += 1;
            }
        }
    });
    for h in repaint {
        unsafe {
            InvalidateRect(h, std::ptr::null(), 0);
            UpdateWindow(h);
        }
    }
    end_runs(done);
    stop_timer_if_idle();
}

/// Takes the overlays of finished runs away (the real windows show).
fn end_runs(runs: Vec<Run>) {
    for run in runs {
        match run.what {
            What::Area { overlay, .. } => unsafe {
                if IsWindow(overlay) != 0 {
                    DestroyWindow(overlay);
                }
            },
            What::Window { hwnd, .. } => {
                // A shown window ends fully at its alpha and place; a hidden
                // one stays transparent until its owner hides it.
                if !hwnd.is_null() && unsafe { IsWindow(hwnd) } != 0 {
                    apply_window(&run, 1.0);
                }
            }
        }
    }
}

/// Ends the transitions of `container` (all: `None`) at once.
pub(crate) fn finish(container: Option<ComponentId>) {
    if !any_running() {
        return;
    }
    let done: Vec<Run> = RUNS.with(|r| {
        let mut r = r.borrow_mut();
        let (done, keep): (Vec<Run>, Vec<Run>) = std::mem::take(&mut *r)
            .into_iter()
            .partition(|run| container.is_none_or(|c| run.container == c));
        *r = keep;
        done
    });
    end_runs(done);
    stop_timer_if_idle();
}

/// Whether a transition of `container` runs.
pub(crate) fn active(container: ComponentId) -> bool {
    any_running()
        && RUNS.with(|r| {
            r.try_borrow()
                .is_ok_and(|r| r.iter().any(|run| run.container == container))
        })
}

/// The overlay window of `container`'s running page transition (an
/// `HWND`), for tests.
pub fn overlay_of(container: ComponentId) -> Option<usize> {
    RUNS.with(|r| {
        r.try_borrow().ok()?.iter().find_map(|run| match run.what {
            What::Area { overlay, .. } if run.container == container => Some(overlay as usize),
            _ => None,
        })
    })
}

/// The frame `container`'s running page transition shows at time
/// fraction `t` (0..=1), as an image; `None` without one (for tests and
/// pictures of a real transition).
pub fn frame_at(container: ComponentId, t: f64) -> Option<Image> {
    RUNS.with(|r| {
        let r = r.try_borrow().ok()?;
        let run = r.iter().find(|run| run.container == container)?;
        let What::Area { old, new, .. } = &run.what else {
            return None;
        };
        let (dst, scratch) = (Shot::new(old.w, old.h)?, Shot::new(old.w, old.h)?);
        unsafe {
            compose(
                dst.dc,
                scratch.dc,
                old.w,
                old.h,
                old.dc,
                new.as_ref().map(|n| n.dc),
                run.kind,
                eased(run.kind, t),
            );
        }
        Some(dst.to_image())
    })
}

/// A picture `lw` x `lh` logical pixels painted by `paint` on a GDI canvas
/// at `dpi` (for pictures of the transitions without windows).
pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Option<Image> {
    let m = super::canvas::GdiMetrics::with_dpi(dpi);
    let shot = Shot::new(m.dev(lw), m.dev(lh))?;
    {
        let mut c = unsafe { super::canvas::GdiCanvas::new(shot.dc, &m) };
        paint(&mut c);
    }
    Some(shot.to_image())
}
