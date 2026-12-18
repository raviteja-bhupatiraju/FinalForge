//! A GDI implementation of `Canvas`.
//!
//! CCL coordinates are logical pixels at 96 DPI (what `.rfm` files and the
//! layout code use).  On a scaled display (150 %, 200 % ...) the process is
//! DPI aware and this canvas maps every edge to device pixels, creates fonts
//! at the real DPI and reports text sizes back in logical pixels, so text
//! and lines are sharp instead of a stretched 96 DPI bitmap.
//!
//! Plain GDI draws curves and slanted edges aliased (each pixel in or
//! out), which shows as steps on ellipses, pies and diagonals, more so on
//! a scaled display.  So paths, ellipses, polygons and slanted lines are
//! antialiased here: how much of each device pixel they cover is computed
//! ([`crate::graphics::path_coverage`]) and blended with `AlphaBlend`, at
//! the real device size.  Axis-aligned rectangles and lines stay whole
//! device pixels.  `set_antialias(false)` gives the GDI edges back.

use std::collections::HashMap;

use super::ffi::*;
use crate::graphics::{
    Canvas, FillRule, FontMetrics, Image, ImageFilter, Pen, PenEndCap, PenJoinStyle, PenPattern,
    PenStyle, PointF, Region, TextMetrics, ellipse_path, path_coverage, stroke_outline,
};
use crate::types::*;

/// Resolves a `Color` to a `COLORREF`: system colors from the active
/// style (`ccl::styles`), else from the system palette.  Not inlined: it
/// is called from every drawing primitive.
#[inline(never)]
pub fn colorref(c: Color) -> COLORREF {
    match c {
        Color::Rgb(r, g, b) => rgb(r, g, b),
        Color::System(SystemColor::Default | SystemColor::None) => colorref(Color::BTN_FACE),
        Color::System(s) => match crate::styles::sys_rgb(s) {
            Some(v) => (v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16) & 0xFF,
            None if s == SystemColor::Accent => {
                let v = crate::types::accent_rgb();
                (v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16) & 0xFF
            }
            None => unsafe { GetSysColor(s.sys_index()) },
        },
    }
}

/// A font's attributes besides its name.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FontKey {
    size: i32,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

/// Caches `HFONT`s by logical font.
pub struct FontCache {
    /// By face name (looked up by `&str`: no allocation for a font already
    /// made, which is nearly every text measurement), then attributes.
    fonts: HashMap<String, Vec<(FontKey, usize)>>,
    /// `CLEARTYPE_QUALITY` on screen, `ANTIALIASED_QUALITY` for text drawn
    /// into bitmaps (gray edges, no color fringes).
    quality: u32,
}

impl Default for FontCache {
    fn default() -> Self {
        FontCache {
            fonts: HashMap::new(),
            quality: CLEARTYPE_QUALITY,
        }
    }
}

/// A font rotated by `angle` tenths of a degree, for the caller to delete.
fn rotated_font(font: &Font, dpi: i32, angle: i32, quality: u32) -> HFONT {
    let face = if font.name == "default" || font.name.is_empty() {
        "Segoe UI"
    } else {
        font.name.as_str()
    };
    let st = |s: FontStyle| font.style.contains(s) as u32;
    unsafe {
        CreateFontW(
            crate::dpi::font_height(font.size, dpi),
            0,
            angle,
            angle,
            if font.style.contains(FontStyle::Bold) {
                FW_BOLD
            } else {
                FW_NORMAL
            },
            st(FontStyle::Italic),
            st(FontStyle::Underline),
            st(FontStyle::StrikeOut),
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            quality,
            DEFAULT_PITCH,
            wide(face).as_ptr(),
        )
    }
}

impl FontCache {
    pub fn get(&mut self, font: &Font, dpi: i32) -> HFONT {
        let key = FontKey {
            size: font.size,
            bold: font.style.contains(FontStyle::Bold),
            italic: font.style.contains(FontStyle::Italic),
            underline: font.style.contains(FontStyle::Underline),
            strike: font.style.contains(FontStyle::StrikeOut),
        };
        if let Some(&(_, h)) = self
            .fonts
            .get(font.name.as_str())
            .and_then(|v| v.iter().find(|(k, _)| *k == key))
        {
            return h as HFONT;
        }
        let face = if font.name == "default" || font.name.is_empty() {
            "Segoe UI"
        } else {
            font.name.as_str()
        };
        let height = crate::dpi::font_height(font.size, dpi);
        let h = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                if key.bold { FW_BOLD } else { FW_NORMAL },
                key.italic as u32,
                key.underline as u32,
                key.strike as u32,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                self.quality,
                DEFAULT_PITCH,
                wide(face).as_ptr(),
            )
        };
        if h.is_null() {
            // WIN32-16: never cache a failure; the stock font is not ours to delete.
            return unsafe { GetStockObject(DEFAULT_GUI_FONT) } as HFONT;
        }
        self.fonts
            .entry(font.name.clone())
            .or_default()
            .push((key, h as usize));
        h
    }
}

impl Drop for FontCache {
    fn drop(&mut self) {
        for (_, h) in self.fonts.drain().flat_map(|(_, v)| v) {
            unsafe {
                DeleteObject(h as HGDIOBJ);
            }
        }
    }
}

/// Text measurement on a screen DC, and the logical/device pixel mapping.
pub struct GdiMetrics {
    hdc: HDC,
    pub fonts: std::cell::RefCell<FontCache>,
    pub dpi: i32,
    /// Device pixels per logical (96 DPI) pixel.
    pub scale: f64,
}

impl GdiMetrics {
    /// At the system DPI (the screen DC's).
    pub fn new() -> Self {
        Self::with_dpi(0)
    }
    /// At `dpi` (a window's, per monitor); 0: the system DPI.
    pub fn with_dpi(dpi: i32) -> Self {
        let hdc = unsafe { GetDC(std::ptr::null_mut()) };
        let dpi = if dpi > 0 {
            dpi
        } else {
            unsafe { GetDeviceCaps(hdc, LOGPIXELSY) }
        }
        .max(72);
        GdiMetrics {
            hdc,
            fonts: std::cell::RefCell::new(FontCache::default()),
            dpi,
            scale: (dpi as f64 / 96.0).max(1.0),
        }
    }
    /// At `dpi`, with grayscale antialiased fonts: for text whose
    /// coverage becomes an alpha channel (over a system backdrop), which
    /// ClearType's three coverages per pixel cannot give.
    pub fn greyscale(dpi: i32) -> Self {
        let m = Self::with_dpi(dpi);
        m.fonts.borrow_mut().quality = ANTIALIASED_QUALITY;
        m
    }
    pub fn font(&self, f: &Font) -> HFONT {
        self.fonts.borrow_mut().get(f, self.dpi)
    }
    /// A logical coordinate in device pixels.
    pub fn dev(&self, v: i32) -> i32 {
        (v as f64 * self.scale).round() as i32
    }
    /// A device coordinate in logical pixels.
    pub fn logical(&self, v: i32) -> i32 {
        (v as f64 / self.scale).round() as i32
    }
    /// A device length in logical pixels, rounded up (text must fit).
    pub fn logical_len(&self, v: i32) -> i32 {
        (v as f64 / self.scale - 0.01).ceil().max(0.0) as i32
    }
    /// A logical rectangle in device pixels.  Each edge is mapped on its
    /// own, so rectangles that touch still touch.
    pub fn dev_rect(&self, r: Rect) -> Rect {
        Rect::new(
            self.dev(r.left),
            self.dev(r.top),
            self.dev(r.right),
            self.dev(r.bottom),
        )
    }
    /// A device rectangle in logical pixels.
    pub fn logical_rect(&self, r: Rect) -> Rect {
        Rect::new(
            self.logical(r.left),
            self.logical(r.top),
            self.logical(r.right),
            self.logical(r.bottom),
        )
    }
}

impl Default for GdiMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for GdiMetrics {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(std::ptr::null_mut(), self.hdc);
        }
    }
}

impl TextMetrics for GdiMetrics {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let s = measure(self.hdc, self.font(font), text);
        Size::new(self.logical_len(s.cx), self.logical_len(s.cy))
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let tm = text_metrics(self.hdc, self.font(font));
        scale_metrics(&tm, |v| self.logical_len(v))
    }
}

/// `GetTextMetrics` of `font` on `hdc`.
fn text_metrics(hdc: HDC, font: HFONT) -> TEXTMETRICW {
    let mut tm = TEXTMETRICW::default();
    unsafe {
        let old = SelectObject(hdc, font);
        GetTextMetricsW(hdc, &mut tm);
        SelectObject(hdc, old);
    }
    tm
}

fn scale_metrics(tm: &TEXTMETRICW, f: impl Fn(i32) -> i32) -> FontMetrics {
    FontMetrics {
        height: f(tm.tmHeight),
        ascent: f(tm.tmAscent),
        descent: f(tm.tmDescent),
        internal_leading: f(tm.tmInternalLeading),
        average_char_width: f(tm.tmAveCharWidth),
    }
}

fn measure(hdc: HDC, font: HFONT, text: &str) -> Size {
    let w = wide_raw(if text.is_empty() { " " } else { text });
    let mut size = SIZE::default();
    unsafe {
        let old = SelectObject(hdc, font);
        GetTextExtentPoint32W(hdc, w.as_ptr(), w.len() as i32, &mut size);
        SelectObject(hdc, old);
    }
    Size::new(if text.is_empty() { 0 } else { size.cx }, size.cy)
}

/// `Canvas` over an `HDC` obtained from `BeginPaint`.  It takes logical
/// coordinates and draws in device pixels (see the module docs).
pub struct GdiCanvas<'a> {
    hdc: HDC,
    metrics: &'a GdiMetrics,
    origin: Point,
    clip: Option<Rect>,
    /// What `clip` is kept inside of (see `Canvas::set_clip_limit`), in surface space.
    limit: Option<Rect>,
    /// The clip region the DC came with (what is to be repainted), which
    /// `set_clip` narrows but never widens.
    base_clip: Option<HRGN>,
    saved: i32,
    /// Solid brushes by color, kept for the length of the paint.
    brushes: HashMap<COLORREF, usize>,
    /// A clip region (with origin (0, 0)), instead of `clip`.
    region: Option<Region>,
    /// Smooth (antialiased) curves and slanted edges.
    antialias: bool,
}

impl<'a> GdiCanvas<'a> {
    /// # Safety
    /// `hdc` must be a valid device context for the duration of the canvas.
    pub unsafe fn new(hdc: HDC, metrics: &'a GdiMetrics) -> Self {
        unsafe {
            let saved = SaveDC(hdc);
            let rgn = CreateRectRgn(0, 0, 0, 0);
            let base_clip = if GetClipRgn(hdc, rgn) == 1 {
                Some(rgn)
            } else {
                DeleteObject(rgn);
                None
            };
            GdiCanvas {
                hdc,
                metrics,
                origin: Point::default(),
                clip: None,
                limit: None,
                base_clip,
                saved,
                brushes: HashMap::new(),
                region: None,
                antialias: true,
            }
        }
    }
    /// A logical rectangle (relative to the origin) in device pixels.
    fn rect(&self, r: Rect) -> RECT {
        let d = self
            .metrics
            .dev_rect(r.offset(self.origin.x, self.origin.y));
        RECT {
            left: d.left,
            top: d.top,
            right: d.right,
            bottom: d.bottom,
        }
    }
    fn brush(&mut self, color: COLORREF) -> HBRUSH {
        *self
            .brushes
            .entry(color)
            .or_insert_with(|| unsafe { CreateSolidBrush(color) as usize }) as HBRUSH
    }
    fn fill_device(&mut self, rc: RECT, color: COLORREF) {
        if rc.right <= rc.left || rc.bottom <= rc.top {
            return;
        }
        let brush = self.brush(color);
        unsafe {
            FillRect(self.hdc, &rc, brush);
        }
    }
    fn apply_clip(&self) {
        unsafe {
            SelectClipRgn(self.hdc, self.base_clip.unwrap_or(std::ptr::null_mut()));
            let eff = match (self.clip, self.limit) {
                (Some(c), Some(l)) => Some(c.intersect(&l)),
                (c, l) => c.or(l),
            };
            if let Some(c) = eff {
                let d = self.metrics.dev_rect(c);
                IntersectClipRect(self.hdc, d.left, d.top, d.right, d.bottom);
            }
            if let Some(g) = &self.region {
                let all = CreateRectRgn(0, 0, 0, 0);
                for r in g.rects() {
                    let d = self.metrics.dev_rect(*r);
                    let one = CreateRectRgn(d.left, d.top, d.right, d.bottom);
                    CombineRgn(all, all, one, RGN_OR);
                    DeleteObject(one);
                }
                // A DC's clip region is in device units; the back buffer
                // has a viewport origin.
                let mut org = POINT { x: 0, y: 0 };
                LPtoDP(self.hdc, &mut org, 1);
                OffsetRgn(all, org.x, org.y);
                ExtSelectClipRgn(self.hdc, all, RGN_AND);
                DeleteObject(all);
            }
        }
    }
    /// Fills `path` (device coordinates) antialiased: how much of each
    /// pixel it covers, in `color`, blended over what is there.
    fn fill_device_aa(&mut self, path: &[Vec<PointF>], color: COLORREF, rule: FillRule) {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in path.iter().flatten() {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // Only the part that can be seen (GetClipBox: SIMPLEREGION or
        // COMPLEXREGION).
        let mut clip = RECT::default();
        let mut area = Rect::new(
            x0.floor() as i32,
            y0.floor() as i32,
            x1.ceil() as i32,
            y1.ceil() as i32,
        );
        if unsafe { GetClipBox(self.hdc, &mut clip) } > 1 {
            area = area.intersect(&Rect::new(clip.left, clip.top, clip.right, clip.bottom));
        }
        if area.width() <= 0
            || area.height() <= 0
            || area.width() as i64 * area.height() as i64 > 1 << 26
        {
            return;
        }
        // Eight sample rows per pixel row, exact across.
        let cov = path_coverage(path, rule, area, 8);
        if cov.iter().all(|a| *a == 0) {
            return;
        }
        let rgb = (color & 0xFF) << 16 | (color & 0xFF00) | (color >> 16) & 0xFF;
        let mut img = Image::new(area.width(), area.height());
        for (p, a) in img.pixels.iter_mut().zip(&cov) {
            *p = (*a as u32) << 24 | rgb;
        }
        self.alpha_blit(
            RECT {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            },
            &img,
            255,
        );
    }
    /// A logical path (relative to the origin) in device coordinates.
    fn dev_path(&self, path: &[Vec<PointF>]) -> Vec<Vec<PointF>> {
        let (s, o) = (self.metrics.scale, self.origin);
        path.iter()
            .filter(|p| p.len() > 2)
            .map(|p| {
                p.iter()
                    .map(|&(x, y)| ((x + o.x as f64) * s, (y + o.y as f64) * s))
                    .collect()
            })
            .collect()
    }
    /// A one (logical) pixel line through `pts`, antialiased; its ends
    /// reach the far edges of the end pixels, as a GDI line's do.
    fn stroke_aa(&mut self, pts: &[PointF], color: Color) {
        let pen = Pen {
            color,
            width: 1,
            style: PenPattern::Solid,
            end_cap: PenEndCap::Square,
            join_style: PenJoinStyle::Miter,
        };
        let outline = stroke_outline(pts, false, &pen);
        let dev = self.dev_path(&outline);
        self.fill_device_aa(&dev, colorref(color), FillRule::NonZero);
    }
    /// The ellipse in the logical box `l, t, r, b` in device coordinates,
    /// about one point per device pixel of its outline.
    fn dev_ellipse(&self, l: f64, t: f64, r: f64, b: f64) -> Vec<PointF> {
        let (s, o) = (self.metrics.scale, self.origin);
        let (cx, cy) = (
            ((l + r) / 2.0 + o.x as f64) * s,
            ((t + b) / 2.0 + o.y as f64) * s,
        );
        let (rx, ry) = ((r - l) / 2.0 * s, (b - t) / 2.0 * s);
        let n = ((rx + ry) * std::f64::consts::PI).clamp(16.0, 2048.0) as usize;
        (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                (cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect()
    }
    /// Draws `img` (already at device size) with its alpha at device
    /// rectangle `rc`, times `opacity`.
    fn alpha_blit(&mut self, rc: RECT, img: &Image, opacity: u8) {
        let (w, h) = (img.width, img.height);
        if w <= 0 || h <= 0 || opacity == 0 {
            return;
        }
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
                self.hdc,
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
            for (d, p) in out.iter_mut().zip(&img.pixels) {
                let a = p >> 24;
                let pm = |c: u32| (c & 0xFF) * a / 255;
                *d = (a << 24) | (pm(p >> 16) << 16) | (pm(p >> 8) << 8) | pm(*p);
            }
            let mem = CreateCompatibleDC(self.hdc);
            let old = SelectObject(mem, bmp);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA,
            };
            AlphaBlend(
                self.hdc,
                rc.left,
                rc.top,
                rc.right - rc.left,
                rc.bottom - rc.top,
                mem,
                0,
                0,
                w,
                h,
                blend,
            );
            SelectObject(mem, old);
            DeleteDC(mem);
            DeleteObject(bmp);
        }
    }
}

impl Drop for GdiCanvas<'_> {
    fn drop(&mut self) {
        unsafe {
            RestoreDC(self.hdc, self.saved);
            if let Some(r) = self.base_clip.take() {
                DeleteObject(r);
            }
            for (_, b) in self.brushes.drain() {
                DeleteObject(b as HGDIOBJ);
            }
        }
    }
}

impl TextMetrics for GdiCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let s = measure(self.hdc, self.metrics.font(font), text);
        Size::new(
            self.metrics.logical_len(s.cx),
            self.metrics.logical_len(s.cy),
        )
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let tm = text_metrics(self.hdc, self.metrics.font(font));
        scale_metrics(&tm, |v| self.metrics.logical_len(v))
    }
}

/// Lengths (on, off) in logical pixels of the dashed and dotted pens.
fn dash_pattern(style: PenStyle) -> Option<(i32, i32)> {
    match style {
        PenStyle::Dash => Some((4, 2)),
        PenStyle::Dot => Some((1, 1)),
        _ => None,
    }
}

impl Canvas for GdiCanvas<'_> {
    fn pixels_per_inch(&self) -> i32 {
        self.metrics.dpi
    }
    // Not inlined into the default methods that call it (set_pixel,
    // fill_ellipse).
    #[inline(never)]
    fn fill_rect(&mut self, r: Rect, color: Color) {
        let rc = self.rect(r);
        self.fill_device(rc, colorref(color));
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        // Four edges of one thickness (whole device pixels, see
        // `widgetsets::hairline`): at 125-175 % rounding each edge of a
        // one-pixel logical rectangle on its own made some sides twice as
        // thick as others.
        let c = colorref(color);
        let r = r.offset(self.origin.x, self.origin.y);
        for d in crate::widgetsets::hairline::frame_rects(self.metrics.scale, r) {
            self.fill_device(
                RECT {
                    left: d.left,
                    top: d.top,
                    right: d.right,
                    bottom: d.bottom,
                },
                c,
            );
        }
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear {
            return;
        }
        let c = colorref(color);
        if from.x == to.x || from.y == to.y {
            // Axis-aligned (nearly every line): whole logical pixels, so the
            // line is as thick as a frame and ends where it should.
            let horizontal = from.y == to.y;
            let (a, b) = if horizontal {
                (from.x.min(to.x), from.x.max(to.x))
            } else {
                (from.y.min(to.y), from.y.max(to.y))
            };
            let (on, off) = dash_pattern(style).unwrap_or((b - a + 1, 0));
            let mut p = a;
            while p <= b {
                let end = (p + on).min(b + 1);
                let seg = if horizontal {
                    Rect::new(p, from.y, end, from.y + 1)
                } else {
                    Rect::new(from.x, p, from.x + 1, end)
                };
                let rc = self.rect(seg);
                self.fill_device(rc, c);
                p = end + off;
            }
            return;
        }
        if self.antialias && style == PenStyle::Solid {
            let c = |p: Point| (p.x as f64 + 0.5, p.y as f64 + 0.5);
            self.stroke_aa(&[c(from), c(to)], color);
            return;
        }
        let ps = match style {
            PenStyle::Dash => PS_DASH,
            PenStyle::Dot => PS_DOT,
            _ => PS_SOLID,
        };
        // GDI only draws one-pixel pens dashed; wide pens are solid.
        let m = self.metrics;
        let width = if ps == PS_SOLID { m.dev(1).max(1) } else { 1 };
        let (x0, y0) = (m.dev(from.x + self.origin.x), m.dev(from.y + self.origin.y));
        let (x1, y1) = (m.dev(to.x + self.origin.x), m.dev(to.y + self.origin.y));
        unsafe {
            let pen = CreatePen(ps, width, c);
            let old = SelectObject(self.hdc, pen);
            MoveToEx(self.hdc, x0, y0, std::ptr::null_mut());
            LineTo(self.hdc, x1, y1);
            // LineTo excludes the last pixel; include it.
            LineTo(self.hdc, x1 + (x1 - x0).signum(), y1 + (y1 - y0).signum());
            SelectObject(self.hdc, old);
            DeleteObject(pen);
        }
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        let w = wide_raw(text);
        let m = self.metrics;
        unsafe {
            let old = SelectObject(self.hdc, m.font(font));
            SetBkMode(self.hdc, TRANSPARENT);
            SetTextColor(self.hdc, colorref(color));
            TextOutW(
                self.hdc,
                m.dev(pos.x + self.origin.x),
                m.dev(pos.y + self.origin.y),
                w.as_ptr(),
                w.len() as i32,
            );
            SelectObject(self.hdc, old);
        }
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        // Pixel art is upscaled with Scale2x smoothing (2x, 4x) so its
        // diagonals stay smooth, then drawn in device pixels with its
        // alpha channel.
        let m = self.metrics;
        // An icon: rendered for the device pixels it covers.
        if img.encoded.is_some() {
            let rc = self.rect(Rect::bounds(pos.x, pos.y, img.width, img.height));
            if let Some(v) =
                crate::graphics::vector_image(img, rc.right - rc.left, rc.bottom - rc.top)
            {
                self.alpha_blit(rc, &v, 255);
                return;
            }
        }
        // At 100 % the image is drawn as it is (no copy on every paint).
        let factor = m.scale.round().max(1.0) as i32;
        let upscaled;
        let scaled = if factor <= 1 {
            img
        } else {
            upscaled = upscale(img, factor);
            &upscaled
        };
        let rc = self.rect(Rect::bounds(pos.x, pos.y, img.width, img.height));
        // The device size; it differs from `scaled` at 150 % and the like.
        let (dw, dh) = (rc.right - rc.left, rc.bottom - rc.top);
        if dw <= 0 || dh <= 0 {
            return;
        }
        if (dw, dh) == (scaled.width, scaled.height) {
            self.alpha_blit(rc, scaled, 255);
        } else {
            // Averaged: nearest-neighbor doubles some pixels and not others
            // at 125 % and the like (uneven strokes).
            let fitted = crate::graphics::resample(
                scaled,
                Rect::new(0, 0, scaled.width, scaled.height),
                dw,
                dh,
                ImageFilter::Box,
            );
            self.alpha_blit(rc, &fitted, 255);
        }
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        let rc = self.rect(dest);
        let (dw, dh) = (rc.right - rc.left, rc.bottom - rc.top);
        if dw <= 0 || dh <= 0 {
            return;
        }
        if src == Rect::new(0, 0, img.width, img.height)
            && let Some(v) = crate::graphics::vector_image(img, dw, dh)
        {
            self.alpha_blit(rc, &v, opacity);
            return;
        }
        // Resampled to device pixels: sharp on scaled displays.
        if src == Rect::new(0, 0, img.width, img.height) && (dw, dh) == (img.width, img.height) {
            self.alpha_blit(rc, img, opacity);
        } else {
            let fitted = crate::graphics::resample(img, src, dw, dh, filter);
            self.alpha_blit(rc, &fitted, opacity);
        }
    }
    fn polyline(&mut self, pts: &[Point], color: Color, style: PenStyle) {
        let slanted = pts.windows(2).any(|w| w[0].x != w[1].x && w[0].y != w[1].y);
        if self.antialias && slanted && style == PenStyle::Solid {
            // One outline, so that the joins are not blended twice.
            let f: Vec<PointF> = pts
                .iter()
                .map(|p| (p.x as f64 + 0.5, p.y as f64 + 0.5))
                .collect();
            self.stroke_aa(&f, color);
            return;
        }
        for w in pts.windows(2) {
            self.line(w[0], w[1], color, style);
        }
    }
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        if self.antialias && style == PenStyle::Solid {
            self.stroke_aa(pts, color);
            return;
        }
        let ip: Vec<Point> = pts
            .iter()
            .map(|p| Point::new(p.0.floor() as i32, p.1.floor() as i32))
            .collect();
        self.polyline(&ip, color, style);
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        let f: Vec<PointF> = pts.iter().map(|p| (p.x as f64, p.y as f64)).collect();
        self.fill_path(&[f], color, FillRule::EvenOdd);
    }
    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        if !self.antialias {
            self.fill_path(&[ellipse_path(l, t, rr, b)], color, FillRule::NonZero);
            return;
        }
        let e = self.dev_ellipse(l, t, rr, b);
        self.fill_device_aa(&[e], colorref(color), FillRule::NonZero);
    }
    fn ellipse(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        if !self.antialias {
            let mut p = ellipse_path(l + 0.5, t + 0.5, rr - 0.5, b - 0.5);
            p.push(p[0]);
            self.polyline_f(&p, color, PenStyle::Solid);
            return;
        }
        // A ring one logical pixel wide: the ellipse less the one inside it.
        let outer = self.dev_ellipse(l, t, rr, b);
        let inner = if r.width() > 2 && r.height() > 2 {
            self.dev_ellipse(l + 1.0, t + 1.0, rr - 1.0, b - 1.0)
        } else {
            Vec::new()
        };
        self.fill_device_aa(&[outer, inner], colorref(color), FillRule::EvenOdd);
    }
    fn set_antialias(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.antialias, on)
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        if let [p] = path
            && let [a, b, c, d] = p[..]
            && [a, b, c, d]
                .iter()
                .all(|q| q.0.fract() == 0.0 && q.1.fract() == 0.0)
            && ((a.1 == b.1 && b.0 == c.0 && c.1 == d.1 && d.0 == a.0)
                || (a.0 == b.0 && b.1 == c.1 && c.0 == d.0 && d.1 == a.1))
        {
            // A rectangle on whole pixels: whole device pixels, as fill_rect.
            let r = Rect::new(
                a.0.min(c.0) as i32,
                a.1.min(c.1) as i32,
                a.0.max(c.0) as i32,
                a.1.max(c.1) as i32,
            );
            self.fill_rect(r, color);
            return;
        }
        if self.antialias {
            let dev = self.dev_path(path);
            if !dev.is_empty() {
                self.fill_device_aa(&dev, colorref(color), rule);
            }
            return;
        }
        let (s, o) = (self.metrics.scale, self.origin);
        let mut pts = Vec::new();
        let mut counts = Vec::new();
        for poly in path.iter().filter(|p| p.len() > 2) {
            pts.extend(poly.iter().map(|&(x, y)| POINT {
                x: ((x + o.x as f64) * s).round() as i32,
                y: ((y + o.y as f64) * s).round() as i32,
            }));
            counts.push(poly.len() as i32);
        }
        if counts.is_empty() {
            return;
        }
        let brush = self.brush(colorref(color));
        unsafe {
            let old_brush = SelectObject(self.hdc, brush);
            let old_pen = SelectObject(self.hdc, GetStockObject(NULL_PEN));
            let old_mode = SetPolyFillMode(
                self.hdc,
                if rule == FillRule::NonZero {
                    WINDING
                } else {
                    ALTERNATE
                },
            );
            PolyPolygon(self.hdc, pts.as_ptr(), counts.as_ptr(), counts.len() as i32);
            SetPolyFillMode(self.hdc, old_mode);
            SelectObject(self.hdc, old_pen);
            SelectObject(self.hdc, old_brush);
        }
    }
    fn pixel(&self, p: Point) -> Option<Color> {
        let m = self.metrics;
        let c = unsafe {
            GetPixel(
                self.hdc,
                m.dev(p.x + self.origin.x),
                m.dev(p.y + self.origin.y),
            )
        };
        (c != CLR_INVALID).then_some(Color::Rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8))
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        if angle == 0 {
            self.text_out(pos, text, font, color);
            return;
        }
        let w = wide_raw(text);
        let m = self.metrics;
        unsafe {
            let f = rotated_font(font, m.dpi, angle, CLEARTYPE_QUALITY);
            let old = SelectObject(self.hdc, f);
            SetBkMode(self.hdc, TRANSPARENT);
            SetTextColor(self.hdc, colorref(color));
            TextOutW(
                self.hdc,
                m.dev(pos.x + self.origin.x),
                m.dev(pos.y + self.origin.y),
                w.as_ptr(),
                w.len() as i32,
            );
            SelectObject(self.hdc, old);
            DeleteObject(f);
        }
    }
    fn set_clip_region(&mut self, rgn: Option<&Region>) {
        self.clip = None;
        self.region = rgn.map(|g| {
            let mut g = g.clone();
            g.offset(self.origin.x, self.origin.y);
            g
        });
        self.apply_clip();
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let o = self.origin;
        let old = std::mem::replace(&mut self.clip, r.map(|r| r.offset(o.x, o.y)));
        self.region = None;
        self.apply_clip();
        old.map(|c| c.offset(-o.x, -o.y))
    }
    fn set_clip_limit(&mut self, limit: Option<Rect>) -> Option<Rect> {
        let prev = std::mem::replace(&mut self.limit, limit);
        self.apply_clip();
        prev
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
    /// One fill with a pattern of the background and a dot, which costs
    /// what a plain fill does.  The pattern needs the step to be whole
    /// device pixels (it is at 100%, 125%, 150%, ... for a grid of 8).
    fn dot_grid(&mut self, area: Rect, step: Size, color: Color, back: Color) {
        let scale = self.metrics.dev(1000) as f64 / 1000.0;
        let (sx, sy) = (step.cx as f64 * scale, step.cy as f64 * scale);
        let whole = |v: f64| (v - v.round()).abs() < 1e-6 && (2.0..=64.0).contains(&v);
        if !whole(sx) || !whole(sy) {
            // Dot by dot, those that will be seen.
            let vis = self.visible_rect().map_or(area, |v| v.intersect(&area));
            let first = |from: i32, step: i32| {
                if from <= step {
                    step
                } else {
                    (from + step - 1) / step * step
                }
            };
            let mut y = first(vis.top, step.cy);
            while y < vis.bottom {
                let mut x = first(vis.left, step.cx);
                while x < vis.right {
                    self.fill_rect(Rect::bounds(x, y, 1, 1), color);
                    x += step.cx;
                }
                y += step.cy;
            }
            return;
        }
        let (w, h) = (sx.round() as i32, sy.round() as i32);
        let r = self.rect(Rect::new(
            area.left.max(step.cx),
            area.top.max(step.cy),
            area.right,
            area.bottom,
        ));
        if r.right <= r.left || r.bottom <= r.top {
            return;
        }
        // 32-bit pixels, BGR: the dot (as large as a logical pixel) at the
        // top left, the background elsewhere.
        let bgr = |c: COLORREF| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF;
        let (fg, bg) = (bgr(colorref(color)), bgr(colorref(back)));
        let dot = self.metrics.dev(1).max(1).min(w - 1).min(h - 1);
        let pixels: Vec<u32> = (0..h)
            .flat_map(|y| (0..w).map(move |x| if x < dot && y < dot { fg } else { bg }))
            .collect();
        // The first dot is at (step, step) of the area's origin.
        let mut org = POINT {
            x: self.metrics.dev(self.origin.x),
            y: self.metrics.dev(self.origin.y),
        };
        unsafe {
            let bmp = CreateBitmap(w, h, 1, 32, pixels.as_ptr().cast());
            let brush = CreatePatternBrush(bmp);
            LPtoDP(self.hdc, &mut org, 1);
            SetBrushOrgEx(
                self.hdc,
                org.x.rem_euclid(w),
                org.y.rem_euclid(h),
                std::ptr::null_mut(),
            );
            FillRect(self.hdc, &r, brush);
            DeleteObject(brush as HGDIOBJ);
            DeleteObject(bmp);
        }
    }
    fn visible_rect(&self) -> Option<Rect> {
        let mut rc = RECT::default();
        unsafe {
            GetClipBox(self.hdc, &mut rc);
        }
        // Rounded outwards, so a partly visible pixel counts.
        let m = self.metrics;
        let r = Rect::new(
            m.logical(rc.left) - 1,
            m.logical(rc.top) - 1,
            m.logical(rc.right) + 1,
            m.logical(rc.bottom) + 1,
        );
        Some(r.offset(-self.origin.x, -self.origin.y))
    }
}

/// `img` scaled by a whole `factor`: Scale2x (EPX) for each doubling, which
/// rounds the steps of pixel art instead of making them blocky, and plain
/// pixel repetition for other factors.
pub fn upscale(img: &Image, factor: i32) -> Image {
    match factor {
        f if f <= 1 => img.clone(),
        f if f % 2 == 0 => upscale(&scale2x(img), f / 2),
        f => {
            let mut out = Image::new(img.width * f, img.height * f);
            for y in 0..out.height {
                for x in 0..out.width {
                    out.pixels[(y * out.width + x) as usize] = img.pixel(x / f, y / f);
                }
            }
            out
        }
    }
}

fn scale2x(img: &Image) -> Image {
    let (w, h) = (img.width, img.height);
    let mut out = Image::new(w * 2, h * 2);
    if w <= 0 || h <= 0 {
        return out;
    }
    let at = |x: i32, y: i32| img.pixel(x.clamp(0, w - 1), y.clamp(0, h - 1));
    let ow = out.width;
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            let (up, right, left, down) = (at(x, y - 1), at(x + 1, y), at(x - 1, y), at(x, y + 1));
            let (mut e0, mut e1, mut e2, mut e3) = (p, p, p, p);
            if right != left && up != down {
                if left == up {
                    e0 = up;
                }
                if up == right {
                    e1 = right;
                }
                if down == left {
                    e2 = left;
                }
                if right == down {
                    e3 = down;
                }
            }
            out.pixels[((2 * y) * ow + 2 * x) as usize] = e0;
            out.pixels[((2 * y) * ow + 2 * x + 1) as usize] = e1;
            out.pixels[((2 * y + 1) * ow + 2 * x) as usize] = e2;
            out.pixels[((2 * y + 1) * ow + 2 * x + 1) as usize] = e3;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Text on bitmaps (96 DPI, grayscale antialiased)
// ---------------------------------------------------------------------------

thread_local! {
    /// A memory DC and the fonts of text drawn into bitmaps.
    static BITMAP_TEXT: std::cell::RefCell<Option<(HDC, FontCache)>> = const { std::cell::RefCell::new(None) };
}

fn with_bitmap_dc<R>(f: impl FnOnce(HDC, &mut FontCache) -> R) -> R {
    BITMAP_TEXT.with(|b| {
        let mut b = b.borrow_mut();
        let (dc, cache) = b.get_or_insert_with(|| {
            (
                unsafe { CreateCompatibleDC(std::ptr::null_mut()) },
                FontCache {
                    fonts: HashMap::new(),
                    quality: ANTIALIASED_QUALITY,
                },
            )
        });
        f(*dc, cache)
    })
}

/// The size of `text` in `font` at 96 DPI (bitmap pixels).
pub fn text_extent_96(text: &str, font: &Font) -> Size {
    with_bitmap_dc(|dc, cache| measure(dc, cache.get(font, 96), text))
}

/// `GetTextMetrics` at 96 DPI.
pub fn font_metrics_96(font: &Font) -> FontMetrics {
    with_bitmap_dc(|dc, cache| scale_metrics(&text_metrics(dc, cache.get(font, 96)), |v| v))
}

/// `text` rendered by GDI as coverage, rotated by `angle` tenths of a
/// degree about its top-left corner.
pub fn text_mask(text: &str, font: &Font, angle: i32) -> Option<crate::bitmap::TextMask> {
    with_bitmap_dc(|dc, cache| {
        let size = measure(dc, cache.get(font, 96), text);
        if size.cx <= 0 || size.cy <= 0 {
            return None;
        }
        // The rotated text's bounds, about its reference point (0, 0).
        let a = (angle as f64 / 10.0).to_radians();
        let (sin, cos) = (a.sin(), a.cos());
        let rot = |x: f64, y: f64| (x * cos + y * sin, -x * sin + y * cos);
        let corners = [
            rot(0.0, 0.0),
            rot(size.cx as f64, 0.0),
            rot(0.0, size.cy as f64),
            rot(size.cx as f64, size.cy as f64),
        ];
        let minx = corners.iter().map(|c| c.0).fold(f64::MAX, f64::min).floor() as i32 - 1;
        let miny = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min).floor() as i32 - 1;
        let maxx = corners.iter().map(|c| c.0).fold(f64::MIN, f64::max).ceil() as i32 + 1;
        let maxy = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max).ceil() as i32 + 1;
        let (w, h) = (maxx - minx, maxy - miny);
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 1 << 26 {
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
        let wtext = wide_raw(text);
        unsafe {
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
                return None;
            }
            let old_bmp = SelectObject(dc, bmp);
            let rotated = (angle != 0).then(|| rotated_font(font, 96, angle, ANTIALIASED_QUALITY));
            let old_font = SelectObject(dc, rotated.unwrap_or_else(|| cache.get(font, 96)));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, rgb(255, 255, 255));
            TextOutW(dc, -minx, -miny, wtext.as_ptr(), wtext.len() as i32);
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let coverage = px
                .iter()
                .map(|p| ((p >> 16) & 0xFF).max((p >> 8) & 0xFF).max(p & 0xFF) as u8)
                .collect();
            SelectObject(dc, old_font);
            if let Some(f) = rotated {
                DeleteObject(f);
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            Some(crate::bitmap::TextMask {
                width: w,
                height: h,
                coverage,
                origin: Point::new(-minx, -miny),
            })
        }
    })
}

// ---------------------------------------------------------------------------
// Image decoding with WIC
// ---------------------------------------------------------------------------

const CLSID_WIC_FACTORY: GUID = GUID(
    0xcaca_f262,
    0x9370,
    0x4615,
    [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a],
);
const IID_WIC_FACTORY: GUID = GUID(
    0xec5e_c8a9,
    0xc395,
    0x4314,
    [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
);
const WIC_32BPP_BGRA: GUID = GUID(
    0x6fdd_c324,
    0x4e03,
    0x4bfe,
    [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x0f],
);

/// A COM object, released when dropped.
struct Com(*mut std::ffi::c_void);

impl Com {
    /// Method `index` of the object's vtable.
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        unsafe {
            let vtbl = *(self.0 as *const *const usize);
            std::mem::transmute_copy(&*vtbl.add(index))
        }
    }
    /// Calls a method returning an `HRESULT` that produces an object.
    unsafe fn make(
        &self,
        index: usize,
        call: impl FnOnce(*mut std::ffi::c_void, usize, *mut *mut std::ffi::c_void) -> i32,
    ) -> Option<Com> {
        let mut out = std::ptr::null_mut();
        let hr = call(self.0, unsafe { self.method::<usize>(index) }, &mut out);
        (hr >= 0 && !out.is_null()).then_some(Com(out))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
                    self.method(2);
                release(self.0);
            }
        }
    }
}

type Obj = *mut std::ffi::c_void;

/// `PROPVARIANT` (only the small integer kinds are read).
#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    value: [u64; 2],
}

/// A WIC metadata value (`/grctlext/Delay`, ...) as a number.
unsafe fn metadata(reader: &Com, name: &str) -> Option<u32> {
    let get: unsafe extern "system" fn(Obj, *const u16, *mut PropVariant) -> i32 =
        unsafe { reader.method(5) };
    let mut pv = PropVariant {
        vt: 0,
        reserved: [0; 3],
        value: [0; 2],
    };
    let w = wide(name);
    let hr = unsafe { get(reader.0, w.as_ptr(), &mut pv) };
    let v = match pv.vt {
        16 | 17 => Some(pv.value[0] as u8 as u32), // VT_I1, VT_UI1
        2 | 18 => Some(pv.value[0] as u16 as u32), // VT_I2, VT_UI2
        3 | 19 => Some(pv.value[0] as u32),        // VT_I4, VT_UI4
        11 => Some((pv.value[0] as u16 != 0) as u32),
        _ => None,
    };
    unsafe { PropVariantClear((&mut pv as *mut PropVariant).cast()) };
    if hr < 0 { None } else { v }
}

/// Decodes `bytes` with WIC: each frame as BGRA, with the frame's metadata
/// reader.
fn wic_frames(
    bytes: &[u8],
    all: bool,
    mut each: impl FnMut(Image, Option<&Com>),
) -> Option<(u32, u32)> {
    if bytes.len() > u32::MAX as usize {
        return None;
    }
    // Declared first: every interface below is released before it drops.
    let _com = ComInit::new();
    unsafe {
        let mut f: Obj = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_WIC_FACTORY,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_WIC_FACTORY,
            &mut f,
        ) < 0
            || f.is_null()
        {
            return None;
        }
        let factory = Com(f);
        // IWICImagingFactory::CreateStream, IWICStream::InitializeFromMemory.
        let stream = factory.make(14, |o, m, out| {
            std::mem::transmute::<usize, unsafe extern "system" fn(Obj, *mut Obj) -> i32>(m)(o, out)
        })?;
        let init: unsafe extern "system" fn(Obj, *const u8, u32) -> i32 = stream.method(16);
        if init(stream.0, bytes.as_ptr(), bytes.len() as u32) < 0 {
            return None;
        }
        // CreateDecoderFromStream(stream, vendor, WICDecodeMetadataCacheOnDemand).
        let decoder = factory.make(4, |o, m, out| {
            std::mem::transmute::<
                usize,
                unsafe extern "system" fn(Obj, Obj, *const GUID, u32, *mut Obj) -> i32,
            >(m)(o, stream.0, std::ptr::null(), 0, out)
        })?;
        let mut count = 0u32;
        let get_count: unsafe extern "system" fn(Obj, *mut u32) -> i32 = decoder.method(12);
        get_count(decoder.0, &mut count);
        // The logical screen of an animation.
        let screen = decoder
            .make(8, |o, m, out| {
                std::mem::transmute::<usize, unsafe extern "system" fn(Obj, *mut Obj) -> i32>(m)(
                    o, out,
                )
            })
            .and_then(|r| {
                Some((
                    metadata(&r, "/logscrdesc/Width")?,
                    metadata(&r, "/logscrdesc/Height")?,
                ))
            });
        for i in 0..if all { count } else { count.min(1) } {
            let Some(frame) = decoder.make(13, |o, m, out| {
                std::mem::transmute::<usize, unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32>(
                    m,
                )(o, i, out)
            }) else {
                break;
            };
            let Some(conv) = factory.make(10, |o, m, out| {
                std::mem::transmute::<usize, unsafe extern "system" fn(Obj, *mut Obj) -> i32>(m)(
                    o, out,
                )
            }) else {
                break;
            };
            let initialize: unsafe extern "system" fn(
                Obj,
                Obj,
                *const GUID,
                u32,
                Obj,
                f64,
                u32,
            ) -> i32 = conv.method(8);
            if initialize(
                conv.0,
                frame.0,
                &WIC_32BPP_BGRA,
                0,
                std::ptr::null_mut(),
                0.0,
                0,
            ) < 0
            {
                break;
            }
            let (mut w, mut h) = (0u32, 0u32);
            let get_size: unsafe extern "system" fn(Obj, *mut u32, *mut u32) -> i32 =
                conv.method(3);
            get_size(conv.0, &mut w, &mut h);
            if w == 0 || h == 0 || w as u64 * h as u64 > 1 << 28 {
                break;
            }
            let mut buf = vec![0u32; (w * h) as usize];
            let copy: unsafe extern "system" fn(Obj, *const RECT, u32, u32, *mut u8) -> i32 =
                conv.method(7);
            if copy(
                conv.0,
                std::ptr::null(),
                w * 4,
                w * h * 4,
                buf.as_mut_ptr().cast(),
            ) < 0
            {
                break;
            }
            // BGRA in memory is 0xAARRGGBB as a little-endian u32.
            let img = Image {
                width: w as i32,
                height: h as i32,
                pixels: buf,
                encoded: None,
            };
            let meta = frame.make(8, |o, m, out| {
                std::mem::transmute::<usize, unsafe extern "system" fn(Obj, *mut Obj) -> i32>(m)(
                    o, out,
                )
            });
            each(img, meta.as_ref());
        }
        Some(screen.unwrap_or((0, 0)))
    }
}

/// A decoder for [`crate::picture::register_decoder`]: any format WIC
/// reads (PNG, JPEG, GIF, BMP, ICO, TIFF; WebP and HEIF with the system's
/// codecs).
pub fn wic_decode(bytes: &[u8], format: crate::picture::ImageFormat) -> Option<Image> {
    if format == crate::picture::ImageFormat::Svg {
        return None;
    }
    let mut first = None;
    wic_frames(bytes, false, |img, _| first = Some(img))?;
    first
}

/// The frames of an animated GIF, composed as a viewer shows them.
pub fn wic_decode_frames(
    bytes: &[u8],
    format: crate::picture::ImageFormat,
) -> Option<Vec<crate::picture::Frame>> {
    if format != crate::picture::ImageFormat::Gif {
        return None;
    }
    const MAX_BYTES: u64 = 256 << 20;
    let mut parts = Vec::new();
    let mut part_bytes = 0u64;
    let mut too_big = false;
    let screen = wic_frames(bytes, true, |img, meta| {
        part_bytes += img.width as u64 * img.height as u64 * 4;
        if too_big || part_bytes > MAX_BYTES {
            too_big = true;
            return;
        }
        let num = |name: &str| meta.and_then(|m| unsafe { metadata(m, name) });
        let at = Point::new(
            num("/imgdesc/Left").unwrap_or(0) as i32,
            num("/imgdesc/Top").unwrap_or(0) as i32,
        );
        parts.push((
            img,
            at,
            num("/grctlext/Delay").unwrap_or(10),
            num("/grctlext/Disposal").unwrap_or(0),
        ));
    })?;
    if too_big {
        return None;
    }
    let (sw, sh) = if screen.0 > 0 && screen.1 > 0 {
        (screen.0 as i64, screen.1 as i64)
    } else {
        parts
            .first()
            .map_or((0, 0), |p| (p.0.width as i64, p.0.height as i64))
    };
    // The composed canvas is cloned once per frame: bound both its size and
    // the total of all output frames.
    if sw * sh > 1 << 28 || sw * sh * 4 * parts.len() as i64 > MAX_BYTES as i64 {
        return None;
    }
    let (sw, sh) = (sw as i32, sh as i32);
    let mut canvas = Image::new(sw, sh);
    let mut out = Vec::new();
    for (img, at, delay, disposal) in parts {
        let before = canvas.clone();
        canvas.blend(at, &img, 255);
        out.push(crate::picture::Frame {
            image: canvas.clone(),
            delay_ms: (delay * 10).max(20),
        });
        match disposal {
            2 => {
                for y in at.y..at.y + img.height {
                    for x in at.x..at.x + img.width {
                        canvas.set_pixel(x, y, 0);
                    }
                }
            }
            3 => canvas = before,
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale2x_keeps_flat_areas_and_rounds_steps() {
        let mut img = Image::new(2, 2);
        // A diagonal: black top-left and bottom-right.
        img.pixels = vec![0xFF00_0000, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFF00_0000];
        let out = upscale(&img, 2);
        assert_eq!((out.width, out.height), (4, 4));
        let flat = upscale(&Image::filled(1, 1, 0xFF12_3456), 4);
        assert!(flat.pixels.iter().all(|p| *p == 0xFF12_3456));
        let tripled = upscale(&img, 3);
        assert_eq!(
            (tripled.width, tripled.pixels[0], tripled.pixels[3]),
            (6, 0xFF00_0000, 0xFFFF_FFFF)
        );
    }
}
