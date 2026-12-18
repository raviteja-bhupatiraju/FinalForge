//! Modern window chrome on Win32: a form's `Backdrop`, `TitleBarTheme`,
//! `Corners`, `CaptionColor` and `BorderColor` through
//! `DwmSetWindowAttribute`, and the painting that lets a system backdrop
//! show through the client area.
//!
//! Linked only when a program sets one of those properties: the window
//! procedure, `create_handle` and `sync_control` reach the code here
//! through [`HOOKS`], set by [`install`] (from the property setters).
//!
//! # Windows versions
//!
//! * Corners, caption, caption text and border colors (attributes 33 to
//!   36): Windows 11 (build 22000).  Earlier systems refuse them and keep
//!   their frame.
//! * `DWMWA_SYSTEMBACKDROP_TYPE` (38): Windows 11 22H2 (build 22621).  On
//!   21H2 Mica (and Mica Alt) use the older `DWMWA_MICA_EFFECT` (1029);
//!   Acrylic needs 22H2.  Elsewhere, and in high contrast mode, the form
//!   stays solid.
//!
//! # Backdrops and GDI
//!
//! A system backdrop shows through the client area where the window's
//! pixels are transparent, which needs the frame extended over the whole
//! client area (`DwmExtendFrameIntoClientArea`) and pixels with a correct
//! alpha channel.  GDI writes alpha 0 everywhere, so the windows of a form
//! with a backdrop paint differently:
//!
//! * CCL-painted windows (the form, panels, labels, custom controls) are
//!   painted twice, once over black and once over white, wherever their
//!   color comes from the form (`ParentColor` up to the form); the two
//!   pictures give each pixel's coverage, so text and antialiased edges
//!   blend with the material, and the background is fully transparent.
//!   Controls with a color of their own paint once, opaque.
//! * Native controls are painted through `WM_PRINTCLIENT` the same way
//!   (push buttons, check boxes and radio buttons over the material;
//!   edits, lists, combo boxes opaque), their non-client frame made
//!   opaque, and they are repainted after input that Windows draws
//!   directly (typing, selecting).

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

use super::*;
use crate::forms::{Backdrop, TitleBarTheme, WindowCorners};

/// The hooks the window procedures call (set by [`install`]).
pub(super) struct Hooks {
    /// A top-level form was made or its chrome properties changed.
    pub sync_form: fn(&App, ComponentId, HWND),
    /// `WM_PAINT` of a CCL window: `true` when painted here.
    pub paint: fn(HWND, ComponentId) -> bool,
    /// A native control's message first.
    pub native: unsafe fn(HWND, ComponentId, UINT, WPARAM, LPARAM) -> Option<LRESULT>,
    /// A native control's message after it was handled.
    pub native_after: unsafe fn(HWND, UINT, WPARAM),
    /// `WM_CTLCOLOR*` for native child `child`.
    pub ctl_color: fn(HDC, ComponentId) -> Option<LRESULT>,
    /// A window is going away.
    pub forget: fn(HWND),
}

pub(super) static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// Turns the chrome support on (idempotent; the form property setters
/// call it).
pub(crate) fn install() {
    if HOOKS
        .set(Hooks {
            sync_form,
            paint,
            native,
            native_after,
            ctl_color,
            forget,
        })
        .is_ok()
    {
        unsafe {
            BufferedPaintInit();
        }
    }
}

const DWMWA_USE_IMMERSIVE_DARK_MODE: DWORD = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: DWORD = 33;
const DWMWA_BORDER_COLOR: DWORD = 34;
const DWMWA_CAPTION_COLOR: DWORD = 35;
const DWMWA_TEXT_COLOR: DWORD = 36;
const DWMWA_SYSTEMBACKDROP_TYPE: DWORD = 38;
const DWMWA_MICA_EFFECT: DWORD = 1029;
/// `DWMWA_COLOR_DEFAULT` / `DWMWA_COLOR_NONE`.
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
const COLOR_NONE: u32 = 0xFFFF_FFFE;
const GA_ROOT: UINT = 2;
const WM_NCPAINT: UINT = 0x0085;
const WM_PRINTCLIENT: UINT = 0x0318;
const PRF_CLIENT: LPARAM = 0x4;
const PRF_ERASEBKGND: LPARAM = 0x8;
const BPBF_TOPDOWNDIB: i32 = 2;
const MK_LBUTTON: WPARAM = 0x1;
const SWP_FRAMECHANGED_: UINT = 0x0020;
const RDW_FRAME_: UINT = 0x0400;

#[repr(C)]
struct Margins {
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: HWND,
        attr: DWORD,
        value: *const std::ffi::c_void,
        size: DWORD,
    ) -> i32;
    fn DwmExtendFrameIntoClientArea(hwnd: HWND, margins: *const Margins) -> i32;
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    fn BufferedPaintInit() -> i32;
    fn BeginBufferedPaint(
        target: HDC,
        rc: *const RECT,
        format: i32,
        params: *const std::ffi::c_void,
        out: *mut HDC,
    ) -> isize;
    fn EndBufferedPaint(pb: isize, update: BOOL) -> i32;
    fn GetBufferedPaintBits(pb: isize, bits: *mut *mut u32, row: *mut i32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowDC(hwnd: HWND) -> HDC;
    fn GetWindow(hwnd: HWND, cmd: UINT) -> HWND;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn ExcludeClipRect(hdc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
}

/// What was last asked of the DWM for a window (the attributes are only
/// set when they change; tests read it through [`applied`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppliedChrome {
    /// `DWMWA_USE_IMMERSIVE_DARK_MODE` (`None`: left to the style).
    pub dark: Option<bool>,
    /// `DWMWA_WINDOW_CORNER_PREFERENCE` (0: default).
    pub corners: u32,
    /// `DWMWA_CAPTION_COLOR`, `DWMWA_TEXT_COLOR`, `DWMWA_BORDER_COLOR`
    /// as `COLORREF`s (`0xFFFFFFFF`: default).
    pub caption: u32,
    pub text: u32,
    pub border: u32,
    /// `DWMWA_SYSTEMBACKDROP_TYPE` (0: auto/none asked).
    pub backdrop: u32,
    /// Whether the client area lets the backdrop show through.
    pub glass: bool,
}

impl AppliedChrome {
    const DEFAULT: AppliedChrome = AppliedChrome {
        dark: None,
        corners: 0,
        caption: COLOR_DEFAULT,
        text: COLOR_DEFAULT,
        border: COLOR_DEFAULT,
        backdrop: 0,
        glass: false,
    };
}

thread_local! {
    static APPLIED: RefCell<HashMap<usize, AppliedChrome>> = RefCell::new(HashMap::new());
    /// The top-level windows painting for a backdrop.
    static GLASS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// While a native control paints over black or white: the color
    /// `WM_CTLCOLOR*` gives controls over the material.
    static MATTE: Cell<Option<COLORREF>> = const { Cell::new(None) };
    /// Metrics with grayscale fonts, by DPI, for CCL windows over the
    /// material.
    static GREYSCALE: RefCell<Vec<Rc<GdiMetrics>>> = const { RefCell::new(Vec::new()) };
}

/// The metrics `hwnd` paints with over the material: its own, with
/// grayscale antialiased text.  ClearType gives each pixel three
/// coverages; the two mattes can keep only the smallest, so at 100 % a
/// stem one pixel wide never reaches full coverage and text over the
/// backdrop comes out faint.
fn greyscale_metrics_for(hwnd: HWND) -> Rc<GdiMetrics> {
    let dpi = metrics_for(hwnd).dpi;
    GREYSCALE.with(|g| {
        let mut g = g.borrow_mut();
        if let Some(m) = g.iter().find(|m| m.dpi == dpi) {
            return m.clone();
        }
        let m = Rc::new(GdiMetrics::greyscale(dpi));
        g.push(m.clone());
        m
    })
}

/// What the chrome code last set on window `hwnd` (`None`: nothing yet).
pub fn applied(hwnd: usize) -> Option<AppliedChrome> {
    APPLIED.with_borrow(|m| m.get(&hwnd).copied())
}

/// Whether window `hwnd` (a top-level form) paints for a backdrop.
pub fn is_glass(hwnd: usize) -> bool {
    GLASS.with_borrow(|g| g.contains(&hwnd))
}

fn forget(hwnd: HWND) {
    APPLIED.with_borrow_mut(|m| m.remove(&(hwnd as usize)));
    GLASS.with_borrow_mut(|g| g.retain(|h| *h != hwnd as usize));
}

fn set_attr(hwnd: HWND, attr: DWORD, v: u32) -> bool {
    // SAFETY: a DWORD value of its size.
    unsafe { DwmSetWindowAttribute(hwnd, attr, (&v as *const u32).cast(), 4) == 0 }
}

fn chrome_colorref(c: Color) -> u32 {
    match c {
        Color::System(SystemColor::Default) => COLOR_DEFAULT,
        Color::System(SystemColor::None) => COLOR_NONE,
        c => colorref(c),
    }
}

/// The DWM's view of form `id`'s properties.
fn wanted(app: &App, id: ComponentId) -> AppliedChrome {
    let Some(f) = app.form(id) else {
        return AppliedChrome::DEFAULT;
    };
    let fb = f.form();
    let hc = app.high_contrast();
    let dark = match fb.title_bar_theme() {
        TitleBarTheme::Default => None,
        TitleBarTheme::System => Some(app.dark_mode()),
        TitleBarTheme::Light => Some(false),
        TitleBarTheme::Dark => Some(true),
    };
    let corners = match fb.corners() {
        WindowCorners::Default => 0,
        WindowCorners::Square => 1,
        WindowCorners::Round => 2,
        WindowCorners::RoundSmall => 3,
    };
    // High contrast: the system's frame colors.
    let (caption, border) = if hc {
        (COLOR_DEFAULT, COLOR_DEFAULT)
    } else {
        (
            chrome_colorref(fb.caption_color()),
            chrome_colorref(fb.border_color()),
        )
    };
    let text = if caption >= COLOR_NONE {
        COLOR_DEFAULT
    } else {
        let (r, g, b) = (
            caption & 0xFF,
            (caption >> 8) & 0xFF,
            (caption >> 16) & 0xFF,
        );
        // Rec. 601 luma: black text on light captions, white on dark.
        if r * 299 + g * 587 + b * 114 > 150_000 {
            0x0000_0000
        } else {
            0x00FF_FFFF
        }
    };
    let backdrop = if hc {
        0
    } else {
        match fb.backdrop() {
            Backdrop::None | Backdrop::Auto => 0,
            Backdrop::Mica => 2,
            Backdrop::Acrylic => 3,
            Backdrop::MicaAlt => 4,
        }
    };
    let build = super::theme::build_number();
    let glass = backdrop != 0 && (build >= 22621 || (build >= 22000 && backdrop != 3));
    AppliedChrome {
        dark,
        corners,
        caption,
        text,
        border,
        backdrop,
        glass,
    }
}

fn sync_form(app: &App, id: ComponentId, hwnd: HWND) {
    let want = wanted(app, id);
    let had = applied(hwnd as usize).unwrap_or(AppliedChrome::DEFAULT);
    if want == had {
        return;
    }
    let build = super::theme::build_number();
    if want.dark != had.dark {
        // Back to the style's choice when the property returns to default.
        let d = want.dark.unwrap_or_else(super::theme::dark);
        set_attr(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, d as u32);
    }
    if want.corners != had.corners {
        set_attr(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, want.corners);
    }
    if want.caption != had.caption {
        set_attr(hwnd, DWMWA_CAPTION_COLOR, want.caption);
    }
    if want.text != had.text {
        set_attr(hwnd, DWMWA_TEXT_COLOR, want.text);
    }
    if want.border != had.border {
        set_attr(hwnd, DWMWA_BORDER_COLOR, want.border);
    }
    if want.backdrop != had.backdrop {
        if build >= 22621 {
            set_attr(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, want.backdrop);
        } else if build >= 22000 {
            set_attr(
                hwnd,
                DWMWA_MICA_EFFECT,
                matches!(want.backdrop, 2 | 4) as u32,
            );
        }
    }
    if want.glass != had.glass {
        let m = if want.glass {
            Margins {
                left: -1,
                right: -1,
                top: -1,
                bottom: -1,
            }
        } else {
            Margins {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            }
        };
        unsafe {
            DwmExtendFrameIntoClientArea(hwnd, &m);
        }
        GLASS.with_borrow_mut(|g| {
            g.retain(|h| *h != hwnd as usize);
            if want.glass {
                g.push(hwnd as usize);
            }
        });
    }
    APPLIED.with_borrow_mut(|m| m.insert(hwnd as usize, want));
    unsafe {
        // The frame takes the new colors; the client area repaints for (or
        // without) the backdrop.
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED_,
        );
        if want.glass != had.glass {
            RedrawWindow(
                hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME_,
            );
        }
    }
}

/// The top-level window of `hwnd` when it paints for a backdrop.
pub(super) fn glass_root(hwnd: HWND) -> Option<HWND> {
    if GLASS.with_borrow(Vec::is_empty) {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    is_glass(root as usize).then_some(root)
}

/// Whether control `id` shows the form's background: its color comes
/// from a form (through `ParentColor`) whose own color is the default.
pub(crate) fn shows_material(app: &App, id: ComponentId) -> bool {
    let mut cur = id;
    for _ in 0..64 {
        let Some(c) = app.control(cur) else {
            return false;
        };
        match c.ctl().parent() {
            None => {
                return c.as_form().is_some()
                    && matches!(
                        c.ctl().color(),
                        Color::System(
                            SystemColor::Default | SystemColor::Form | SystemColor::BtnFace
                        )
                    );
            }
            Some(p) if c.ctl().parent_color => cur = p,
            Some(_) => return false,
        }
    }
    false
}

/// A 32-bit top-down DIB section selected into a memory DC.
struct Dib {
    dc: HDC,
    bmp: HGDIOBJ,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Dib> {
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
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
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
            Some(Dib {
                dc,
                bmp,
                old,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }
    #[allow(clippy::mut_from_ref)]
    fn pixels(&self) -> &mut [u32] {
        unsafe {
            GdiFlush();
        }
        // SAFETY: the section holds w * h pixels while it lives.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
    fn fill(&self, c: COLORREF) {
        let r = RECT {
            left: 0,
            top: 0,
            right: self.w,
            bottom: self.h,
        };
        unsafe {
            FillRect(self.dc, &r, brush_for(c));
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

/// Premultiplied BGRA from a picture over black (`dark`, written in
/// place) and, for controls over the material, the same over white.
fn combine(dark: &mut [u32], light: Option<&[u32]>) {
    match light {
        None => {
            for p in dark.iter_mut() {
                *p |= 0xFF00_0000;
            }
        }
        Some(light) => {
            for (d, l) in dark.iter_mut().zip(light) {
                let (b0, g0, r0) = (*d & 0xFF, (*d >> 8) & 0xFF, (*d >> 16) & 0xFF);
                let (b1, g1, r1) = (*l & 0xFF, (*l >> 8) & 0xFF, (*l >> 16) & 0xFF);
                // What the white shows through is what is transparent.
                let through = b1
                    .saturating_sub(b0)
                    .max(g1.saturating_sub(g0))
                    .max(r1.saturating_sub(r0));
                let a = 255 - through.min(255);
                *d = a << 24 | r0.min(a) << 16 | g0.min(a) << 8 | b0.min(a);
            }
        }
    }
}

/// Copies premultiplied pixels to `hdc` at `rc` (client coordinates),
/// alpha included (buffered paint keeps it, `BitBlt` would not).
fn present(hdc: HDC, rc: &RECT, px: &[u32]) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    unsafe {
        let mut mem: HDC = std::ptr::null_mut();
        let pb = BeginBufferedPaint(hdc, rc, BPBF_TOPDOWNDIB, std::ptr::null(), &mut mem);
        if pb == 0 {
            return;
        }
        let mut bits: *mut u32 = std::ptr::null_mut();
        let mut row = 0i32;
        if GetBufferedPaintBits(pb, &mut bits, &mut row) == 0 && !bits.is_null() {
            for y in 0..h as usize {
                let dst = std::slice::from_raw_parts_mut(bits.add(y * row as usize), w as usize);
                dst.copy_from_slice(&px[y * w as usize..(y + 1) * w as usize]);
            }
        }
        EndBufferedPaint(pb, 1);
    }
}

/// The premultiplied pixels of CCL window `hwnd` (control `id`) on a form
/// with a backdrop, for `clip` (client coordinates); `None` when the
/// application cannot paint now.
fn render_ccl(hwnd: HWND, id: ComponentId, clip: &RECT) -> Option<Vec<u32>> {
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    let (cw, ch) = (clip.right - clip.left, clip.bottom - clip.top);
    let material = with_app(|app| shows_material(app, id))?;
    let dark = Dib::new(cw, ch)?;
    let light = if material {
        Some(Dib::new(cw, ch)?)
    } else {
        None
    };
    let m = if material {
        greyscale_metrics_for(hwnd)
    } else {
        metrics_for(hwnd)
    };
    let full = Rect::new(
        0,
        0,
        m.logical_len(rc.right.max(1)),
        m.logical_len(rc.bottom.max(1)),
    );
    let pass = |dib: &Dib, matte: Option<Color>| {
        with_app(|app| {
            let _end = EndPaintGuard;
            let (Some(c), Some(mut info)) = (app.control(id), app.paint_info(id)) else {
                return false;
            };
            if let Some(mc) = matte {
                info.color = mc;
            }
            unsafe {
                SetViewportOrgEx(dib.dc, -clip.left, -clip.top, std::ptr::null_mut());
            }
            // SAFETY: the DIB's DC lives until the end of this paint.
            let mut canvas = unsafe { GdiCanvas::new(dib.dc, &m) };
            canvas.fill_rect(full, info.color);
            c.paint_with_app(app, &mut canvas, &info);
            true
        })
        .unwrap_or(false)
    };
    if !(pass(&dark, material.then_some(Color::BLACK))
        && light.as_ref().is_none_or(|l| pass(l, Some(Color::WHITE))))
    {
        return None;
    }
    let mut px = dark.pixels().to_vec();
    combine(&mut px, light.as_ref().map(|l| &*l.pixels()));
    Some(px)
}

/// `WM_PAINT` of a CCL window on a form with a backdrop.
fn paint(hwnd: HWND, id: ComponentId) -> bool {
    if glass_root(hwnd).is_none() {
        return false;
    }
    let mut scope = PaintScope {
        hwnd,
        ps: unsafe { std::mem::zeroed() },
    };
    let hdc = unsafe { BeginPaint(hwnd, &mut scope.ps) };
    if hdc.is_null() {
        return true;
    }
    let mut clip = RECT::default();
    unsafe {
        if GetClipBox(hdc, &mut clip) == NULLREGION
            || clip.right <= clip.left
            || clip.bottom <= clip.top
        {
            return true;
        }
    }
    match render_ccl(hwnd, id, &clip) {
        Some(px) => present(hdc, &clip, &px),
        None => STATE.with(|s| s.borrow_mut().needs_paint.push(id)),
    }
    true
}

/// Whether native control `id` is see-through where it does not paint
/// (buttons over the material) rather than opaque (edits, lists).
fn native_over_material(app: &App, id: ComponentId) -> bool {
    let kind = app.control(id).map(|c| c.native_kind());
    matches!(
        kind,
        Some(NativeKind::Button | NativeKind::CheckBox | NativeKind::RadioButton)
    ) && shows_material(app, id)
}

/// Paints native window `hwnd` into `dib` through `WM_PRINTCLIENT` over
/// `back`: the matte for controls over the material (and what
/// `WM_CTLCOLOR*` gives them), else the control's own background (which
/// edits do not erase when printed).
unsafe fn print_native(hwnd: HWND, dib: &Dib, back: COLORREF, matte: bool) {
    unsafe {
        dib.fill(back);
        let before = MATTE.replace(matte.then_some(back));
        SendMessageW(
            hwnd,
            WM_PRINTCLIENT,
            dib.dc as WPARAM,
            PRF_CLIENT | PRF_ERASEBKGND,
        );
        MATTE.set(before);
    }
}

/// The premultiplied pixels of native window `hwnd`'s client area.
unsafe fn render_native(hwnd: HWND, id: ComponentId) -> Option<(i32, i32, Vec<u32>)> {
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right.max(1), rc.bottom.max(1));
        let (see_through, back) = with_app(|app| {
            (
                native_over_material(app, id),
                colorref(app.effective_color(id)),
            )
        })?;
        let dark = Dib::new(w, h)?;
        print_native(
            hwnd,
            &dark,
            if see_through { 0x000000 } else { back },
            see_through,
        );
        let light = if see_through {
            Some(Dib::new(w, h)?)
        } else {
            None
        };
        if let Some(l) = &light {
            print_native(hwnd, l, 0xFFFFFF, true);
        }
        let mut px = dark.pixels().to_vec();
        combine(&mut px, light.as_ref().map(|l| &*l.pixels()));
        Some((w, h, px))
    }
}

unsafe fn native(hwnd: HWND, id: ComponentId, msg: UINT, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !matches!(msg, WM_PAINT | WM_NCPAINT) {
        return None;
    }
    glass_root(hwnd)?;
    unsafe {
        if msg == WM_NCPAINT {
            let r = DefSubclassProc(hwnd, msg, w, l);
            opaque_frame(hwnd);
            return Some(r);
        }
        let mut scope = PaintScope {
            hwnd,
            ps: std::mem::zeroed(),
        };
        let hdc = BeginPaint(hwnd, &mut scope.ps);
        if hdc.is_null() {
            return Some(0);
        }
        if let Some((w, h, px)) = render_native(hwnd, id) {
            present(
                hdc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                &px,
            );
        }
        Some(0)
    }
}

/// What form `form`'s client area holds for the DWM when it has a
/// backdrop: every window's premultiplied pixels, as the paint code above
/// writes them, put together (width, height, pixels top-down).  For
/// tests and pictures; `None` when the form has no window or no backdrop.
pub fn snapshot(app: &App, form: ComponentId) -> Option<(i32, i32, Vec<u32>)> {
    let root = hwnd_of(form)?;
    if !is_glass(root as usize) {
        return None;
    }
    let _guard = AppGuard::set(app);
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(root, &mut rc);
    }
    let (w, h) = (rc.right, rc.bottom);
    let mut out = vec![0u32; (w * h).max(0) as usize];
    unsafe {
        snapshot_window(
            root,
            root,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            &mut out,
            w,
            h,
        );
    }
    Some((w, h, out))
}

/// Puts window `hwnd` and its children (bottom to top) into `out` (the
/// root's client area), clipped to `clip` (root client coordinates).
unsafe fn snapshot_window(root: HWND, hwnd: HWND, clip: &RECT, out: &mut [u32], w: i32, h: i32) {
    const GW_HWNDLAST: UINT = 1;
    const GW_HWNDPREV: UINT = 3;
    const GW_CHILD: UINT = 5;
    unsafe {
        let mut org = POINT { x: 0, y: 0 };
        MapWindowPoints(hwnd, root, (&mut org as *mut POINT).cast(), 1);
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc);
        let mine = RECT {
            left: org.x.max(clip.left),
            top: org.y.max(clip.top),
            right: (org.x + rc.right).min(clip.right),
            bottom: (org.y + rc.bottom).min(clip.bottom),
        };
        let native = with_app(|app| {
            app.control(id_of(hwnd)?)
                .map(|c| is_native_kind(c.native_kind()))
        })
        .flatten();
        if hwnd != root && native == Some(true) {
            // The frame (border, scroll bars), opaque.
            let mut wr = RECT::default();
            GetWindowRect(hwnd, &mut wr);
            let mut wo = POINT {
                x: wr.left,
                y: wr.top,
            };
            ScreenToClient(root, &mut wo);
            let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
            let wdc = GetWindowDC(hwnd);
            if !wdc.is_null() {
                if let Some(px) = frame_pixels(hwnd, wdc, ww, wh) {
                    blit(out, (w, h), &px, (ww, wh), (wo.x, wo.y), clip);
                }
                ReleaseDC(hwnd, wdc);
            }
        }
        let px = match (id_of(hwnd), native) {
            (Some(id), Some(true)) => render_native(hwnd, id).map(|(_, _, px)| px),
            (Some(id), _) => render_ccl(
                hwnd,
                id,
                &RECT {
                    left: 0,
                    top: 0,
                    right: rc.right,
                    bottom: rc.bottom,
                },
            ),
            _ => None,
        };
        if let Some(px) = px {
            blit(
                out,
                (w, h),
                &px,
                (rc.right, rc.bottom),
                (org.x, org.y),
                &mine,
            );
        }
        let mut child = GetWindow(hwnd, GW_CHILD);
        if !child.is_null() {
            child = GetWindow(child, GW_HWNDLAST);
        }
        while !child.is_null() {
            if IsWindowVisible(child) != 0 {
                snapshot_window(root, child, &mine, out, w, h);
            }
            child = GetWindow(child, GW_HWNDPREV);
        }
    }
}

/// Copies `src` (`ss` = width, height) to `dst` (`ds`) at `at`, within
/// `clip`.
fn blit(dst: &mut [u32], ds: (i32, i32), src: &[u32], ss: (i32, i32), at: (i32, i32), clip: &RECT) {
    let (l, t) = (at.0.max(clip.left).max(0), at.1.max(clip.top).max(0));
    let (r, b) = (
        (at.0 + ss.0).min(clip.right).min(ds.0),
        (at.1 + ss.1).min(clip.bottom).min(ds.1),
    );
    for y in t..b {
        for x in l..r {
            dst[(y * ds.0 + x) as usize] = src[((y - at.1) * ss.0 + (x - at.0)) as usize];
        }
    }
}

/// Makes a native control's non-client frame (its border, scroll bars)
/// opaque: painted again into a buffer whose alpha is set.
unsafe fn opaque_frame(hwnd: HWND) {
    unsafe {
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        GetClientRect(hwnd, &mut cr);
        MapWindowPoints(hwnd, std::ptr::null_mut(), (&mut cr as *mut RECT).cast(), 2);
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        let inner = RECT {
            left: cr.left - wr.left,
            top: cr.top - wr.top,
            right: cr.right - wr.left,
            bottom: cr.bottom - wr.top,
        };
        if (inner.left, inner.top, inner.right, inner.bottom) == (0, 0, w, h) {
            return;
        }
        let hdc = GetWindowDC(hwnd);
        if hdc.is_null() {
            return;
        }
        ExcludeClipRect(hdc, inner.left, inner.top, inner.right, inner.bottom);
        let all = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        // What the frame painting (the theme's, a dark style's) left, read
        // back and written again opaque.
        if let Some(px) = frame_pixels(hwnd, hdc, w, h) {
            present(hdc, &all, &px);
        }
        ReleaseDC(hwnd, hdc);
    }
}

/// Window `hwnd`'s pixels as painted (`hdc`: its window DC), opaque.
unsafe fn frame_pixels(_hwnd: HWND, hdc: HDC, w: i32, h: i32) -> Option<Vec<u32>> {
    let dib = Dib::new(w, h)?;
    unsafe {
        BitBlt(dib.dc, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    }
    let mut px = dib.pixels().to_vec();
    combine(&mut px, None);
    Some(px)
}

/// After a message a native control may have answered by drawing
/// directly (GDI, alpha 0): its picture is redone through `WM_PAINT`.
unsafe fn native_after(hwnd: HWND, msg: UINT, w: WPARAM) {
    const WM_SETTEXT: UINT = 0x000C;
    const WM_ENABLE: UINT = 0x000A;
    const WM_CUT: UINT = 0x0300;
    const WM_UNDO: UINT = 0x0304;
    const WM_MOUSELEAVE_: UINT = 0x02A3;
    // EM_SCROLL, EM_LINESCROLL, EM_SCROLLCARET, EM_SETSEL, EM_REPLACESEL,
    // EM_UNDO, EM_SETREADONLY: the edit messages that draw.
    const EM_DRAWING: [UINT; 7] = [0x00B5, 0x00B6, 0x00B7, 0x00B1, 0x00C2, 0x00C7, 0x00CF];
    const LB_SETSEL_: UINT = 0x0185;
    const LB_SETCURSEL_: UINT = 0x0186;
    const CB_SETCURSEL_: UINT = 0x014E;
    const BM_SETCHECK_: UINT = 0x00F1;
    const BM_SETSTATE: UINT = 0x00F3;
    let draws = match msg {
        WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK
        | WM_SETFOCUS | WM_KILLFOCUS | WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL | WM_TIMER => true,
        WM_SETTEXT | WM_ENABLE | WM_MOUSELEAVE_ | LB_SETSEL_ | LB_SETCURSEL_ | CB_SETCURSEL_
        | BM_SETCHECK_ | BM_SETSTATE => true,
        WM_CUT..=WM_UNDO => true,
        _ if EM_DRAWING.contains(&msg) => true,
        WM_MOUSEMOVE => w & MK_LBUTTON != 0,
        _ => false,
    };
    if draws && glass_root(hwnd).is_some() {
        unsafe {
            RedrawWindow(
                hwnd,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW,
            );
        }
    }
}

/// The black or white control `id` is being painted on, while a native
/// control over the material paints for a backdrop.
pub(super) fn matte_for(id: ComponentId) -> Option<COLORREF> {
    let matte = MATTE.get()?;
    with_app(|app| shows_material(app, id))
        .unwrap_or(false)
        .then_some(matte)
}

/// `WM_CTLCOLOR*` while a native control over the material paints over
/// black or white: that color.
fn ctl_color(hdc: HDC, child: ComponentId) -> Option<LRESULT> {
    let matte = MATTE.get()?;
    if !with_app(|app| shows_material(app, child)).unwrap_or(false) {
        return None;
    }
    let fg = with_app(|app| {
        let f = app.effective_font(child).color;
        if !app.is_enabled(child) {
            Color::GRAY_TEXT
        } else if f == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            f
        }
    })
    .unwrap_or(Color::WINDOW_TEXT);
    unsafe {
        SetBkColor(hdc, matte);
        SetTextColor(hdc, colorref(fg));
    }
    Some(brush_for(matte) as LRESULT)
}

#[cfg(test)]
mod tests {
    use super::combine;

    #[test]
    fn two_mattes_give_coverage_and_premultiplied_colour() {
        // Background (black over black, white over white): transparent.
        // Opaque blue: the same in both.  Half-covered black text: black
        // over black, gray over white.  Half-covered white text: gray over
        // black, white over white.
        let mut dark = vec![0x000000, 0x0000FF, 0x000000, 0x808080];
        let light = vec![0xFFFFFF, 0x0000FF, 0x7F7F7F, 0xFFFFFF];
        combine(&mut dark, Some(&light));
        assert_eq!(dark, [0x0000_0000, 0xFF00_00FF, 0x8000_0000, 0x8080_8080]);
        // An opaque control: alpha 255 everywhere.
        let mut solid = vec![0x00123456];
        combine(&mut solid, None);
        assert_eq!(solid, [0xFF12_3456]);
    }
}
