//! A `QPainter` implementation of `Canvas` (through the shim), with text
//! measured by `QFontMetrics`.
//!
//! Qt works in device independent pixels (it scales for HiDPI itself), which
//! are CCL's logical pixels, so coordinates pass through unchanged; a point
//! size is turned into pixels at 96 DPI (as the Pango and GDI canvases do).
//! Lines and frames are drawn on whole pixels (no antialiasing) so they are
//! sharp; paths are smoothed only when asked.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_int;

use super::ffi::*;
use super::keys::pack_rgb;
use crate::graphics::{
    Canvas, FillRule, FontMetrics, Image, ImageFilter, PenStyle, PointF, Region, TextMetrics,
};
use crate::types::*;

/// The colors of the system palette (the active style's, else the
/// platform's), as `0xRRGGBB`.
pub fn rgb_of(c: Color) -> u32 {
    let c = if matches!(c, Color::System(SystemColor::Default | SystemColor::None)) {
        Color::BTN_FACE
    } else {
        c
    };
    let (r, g, b) = c.to_rgb_default();
    pack_rgb(r, g, b)
}

/// The pixel size of a point size at 96 DPI (`0`: the application's font).
pub fn pixel_size(points: i32) -> i32 {
    if points <= 0 {
        0
    } else {
        (f64::from(points) * 96.0 / 72.0).round() as i32
    }
}

/// `CCL_FONT_*` flags of a font's style.
pub fn font_flags(font: &Font) -> i32 {
    let mut f = 0;
    for (s, bit) in [
        (FontStyle::Bold, 1),
        (FontStyle::Italic, 2),
        (FontStyle::Underline, 4),
        (FontStyle::StrikeOut, 8),
    ] {
        if font.style.contains(s) {
            f |= bit;
        }
    }
    f
}

/// The family to ask the shim for (`""`: the application's).
pub fn family_of(font: &Font) -> &str {
    if font.name.is_empty() || font.name.eq_ignore_ascii_case("default") {
        ""
    } else {
        &font.name
    }
}

/// Shim font handles by family, then (pixel size, flags).
type FontCache = HashMap<String, Vec<((i32, i32), usize)>>;

/// The shim's font objects and text measurement, without a paint context.
#[derive(Default)]
pub struct QtMetrics {
    /// By family, then (pixel size, flags): looked up by `&str`, so a font
    /// already made costs no allocation (nearly every text measurement).
    fonts: RefCell<FontCache>,
}

impl QtMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    /// The shim's font for `font` (cached).
    pub fn font(&self, font: &Font) -> P {
        let family = family_of(font);
        let key = (pixel_size(font.size), font_flags(font));
        let mut fonts = self.fonts.borrow_mut();
        if let Some(&(_, h)) = fonts
            .get(family)
            .and_then(|v| v.iter().find(|(k, _)| *k == key))
        {
            return h as P;
        }
        let f = cstr(family);
        let h = unsafe { (api().ccl_font_get)(f.as_ptr(), key.0, key.1) as usize };
        fonts.entry(family.to_string()).or_default().push((key, h));
        h as P
    }
}

impl TextMetrics for QtMetrics {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let f = self.font(font);
        let t = cstr(if text.is_empty() { " " } else { text });
        let (mut w, mut h) = (0 as c_int, 0 as c_int);
        unsafe { (api().ccl_font_extent)(f, t.as_ptr(), &mut w, &mut h) };
        Size::new(if text.is_empty() { 0 } else { w }, h)
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let f = self.font(font);
        let (mut h, mut a, mut avg) = (0 as c_int, 0 as c_int, 0 as c_int);
        unsafe { (api().ccl_font_metrics)(f, &mut h, &mut a, &mut avg) };
        FontMetrics {
            height: h,
            ascent: a,
            descent: h - a,
            internal_leading: h / 8,
            average_char_width: avg,
        }
    }
}

/// A canvas over the `QPainter` of a surface's paint event.
pub struct QtCanvas<'a> {
    p: P,
    metrics: &'a QtMetrics,
    origin: Point,
    /// The clip with origin (0, 0).
    clip: Option<Rect>,
    /// What `clip` is kept inside of (see `Canvas::set_clip_limit`).
    limit: Option<Rect>,
    region: Option<Region>,
    antialias: bool,
    ppi: i32,
}

impl<'a> QtCanvas<'a> {
    /// # Safety
    /// `painter` is the live `QPainter` of the paint callback.
    pub unsafe fn new(painter: P, metrics: &'a QtMetrics) -> Self {
        let ratio = unsafe { (api().ccl_p_pixel_ratio)(painter) };
        QtCanvas {
            p: painter,
            metrics,
            origin: Point::default(),
            clip: None,
            limit: None,
            region: None,
            antialias: false,
            ppi: (96.0 * ratio).round().max(96.0) as i32,
        }
    }

    fn apply_clip(&self) {
        let api = api();
        unsafe {
            if let Some(g) = &self.region {
                let flat: Vec<c_int> = g
                    .rects()
                    .iter()
                    .flat_map(|r| [r.left, r.top, r.width(), r.height()])
                    .collect();
                (api.ccl_p_clip_rects)(self.p, flat.as_ptr(), g.rects().len() as c_int);
            } else if let Some(r) = match (self.clip, self.limit) {
                (Some(c), Some(l)) => Some(c.intersect(&l)),
                (c, l) => c.or(l),
            } {
                (api.ccl_p_clip_rect)(self.p, r.left, r.top, r.width().max(0), r.height().max(0));
            } else {
                (api.ccl_p_clip_none)(self.p);
            }
        }
    }
}

impl TextMetrics for QtCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.metrics.text_extent(text, font)
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        self.metrics.font_metrics(font)
    }
}

impl Canvas for QtCanvas<'_> {
    fn pixels_per_inch(&self) -> i32 {
        self.ppi
    }

    fn fill_rect(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let o = self.origin;
        unsafe {
            (api().ccl_p_fill_rect)(
                self.p,
                r.left + o.x,
                r.top + o.y,
                r.width(),
                r.height(),
                rgb_of(color),
            )
        };
    }

    fn frame_rect(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let o = self.origin;
        unsafe {
            (api().ccl_p_frame_rect)(
                self.p,
                r.left + o.x,
                r.top + o.y,
                r.width(),
                r.height(),
                rgb_of(color),
            )
        };
    }

    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        let dash = match style {
            PenStyle::Clear => return,
            PenStyle::Solid => 0,
            PenStyle::Dash => 1,
            PenStyle::Dot => 2,
        };
        let o = self.origin;
        unsafe {
            (api().ccl_p_line)(
                self.p,
                from.x + o.x,
                from.y + o.y,
                to.x + o.x,
                to.y + o.y,
                rgb_of(color),
                dash,
            )
        };
    }

    fn dot_grid(&mut self, area: Rect, step: Size, color: Color, _back: Color) {
        if step.cx <= 0 || step.cy <= 0 {
            return;
        }
        let o = self.origin;
        unsafe {
            (api().ccl_p_dots)(
                self.p,
                area.left,
                area.top,
                area.width(),
                area.height(),
                step.cx,
                step.cy,
                o.x,
                o.y,
                rgb_of(color),
            )
        };
    }

    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.text_out_rotated(pos, text, font, color, 0);
    }

    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        if text.is_empty() {
            return;
        }
        let o = self.origin;
        let c = if font.color != Color::DEFAULT && color == Color::DEFAULT {
            font.color
        } else {
            color
        };
        let c = if c == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            c
        };
        let f = self.metrics.font(font);
        let t = cstr(text);
        unsafe {
            (api().ccl_p_text)(
                self.p,
                pos.x + o.x,
                pos.y + o.y,
                t.as_ptr(),
                f,
                rgb_of(c),
                angle,
            )
        };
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

    fn set_clip_region(&mut self, rgn: Option<&Region>) {
        self.clip = None;
        self.region = rgn.map(|g| {
            let mut g = g.clone();
            g.offset(self.origin.x, self.origin.y);
            g
        });
        self.apply_clip();
    }

    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }

    fn origin(&self) -> Point {
        self.origin
    }

    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let o = self.origin;
        let contours: Vec<&Vec<PointF>> = path.iter().filter(|p| p.len() > 2).collect();
        if contours.is_empty() {
            return;
        }
        let pts: Vec<f64> = contours
            .iter()
            .flat_map(|c| {
                c.iter()
                    .flat_map(|p| [p.0 + f64::from(o.x), p.1 + f64::from(o.y)])
            })
            .collect();
        let counts: Vec<c_int> = contours.iter().map(|c| c.len() as c_int).collect();
        unsafe {
            (api().ccl_p_fill_path)(
                self.p,
                pts.as_ptr(),
                counts.as_ptr(),
                counts.len() as c_int,
                rgb_of(color),
                c_int::from(rule == FillRule::EvenOdd),
                c_int::from(self.antialias),
            )
        };
    }

    fn set_antialias(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.antialias, on)
    }

    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        if img.width <= 0
            || img.height <= 0
            || src.width() <= 0
            || src.height() <= 0
            || dest.is_empty()
        {
            return;
        }
        // An icon: rendered at twice the size (sharp on a HiDPI screen) in the colors of now.
        if src == Rect::new(0, 0, img.width, img.height)
            && img.encoded.is_some()
            && let Some(v) = crate::graphics::vector_image(img, dest.width() * 2, dest.height() * 2)
        {
            return self.draw_image_ex(
                dest,
                &v,
                Rect::new(0, 0, v.width, v.height),
                opacity,
                ImageFilter::Box,
            );
        }
        if !super::image_valid(img) {
            return;
        }
        let o = self.origin;
        let f = match filter {
            ImageFilter::Nearest => 0,
            ImageFilter::Bilinear => 1,
            ImageFilter::Box => 2,
        };
        unsafe {
            (api().ccl_p_image)(
                self.p,
                dest.left + o.x,
                dest.top + o.y,
                dest.width(),
                dest.height(),
                img.pixels.as_ptr(),
                img.width,
                img.height,
                src.left,
                src.top,
                src.width(),
                src.height(),
                c_int::from(opacity),
                f,
            )
        };
    }

    fn draw_image(&mut self, pos: Point, img: &Image) {
        if img.width <= 0 || img.height <= 0 {
            return;
        }
        let full = Rect::new(0, 0, img.width, img.height);
        let filter = if img.encoded.is_some() && crate::graphics::has_vector_source(img) {
            ImageFilter::Box
        } else {
            ImageFilter::Nearest
        };
        self.draw_image_ex(
            Rect::bounds(pos.x, pos.y, img.width, img.height),
            img,
            full,
            255,
            filter,
        );
    }
}

thread_local! {
    /// Text measurement for bitmaps (on the GUI thread, once Qt is up).
    static BITMAP_METRICS: QtMetrics = QtMetrics::new();
}

/// The size of `text` in `font` at 96 DPI, when the Qt widgetset runs (and this is its thread).
pub fn text_extent_96(text: &str, font: &Font) -> Option<Size> {
    super::on_gui_thread().then(|| BITMAP_METRICS.with(|m| m.text_extent(text, font)))
}

/// `text` rendered by Qt as coverage, rotated by `angle` tenths of a degree
/// about its top-left corner (`None` when the Qt widgetset does not run).
pub fn text_mask(text: &str, font: &Font, angle: i32) -> Option<crate::bitmap::TextMask> {
    if !super::on_gui_thread() {
        return None;
    }
    let f = BITMAP_METRICS.with(|m| m.font(font));
    let t = cstr(text);
    let (mut w, mut h, mut ox, mut oy) = (0 as c_int, 0 as c_int, 0 as c_int, 0 as c_int);
    unsafe {
        let p = (api().ccl_text_mask)(f, t.as_ptr(), angle, &mut w, &mut h, &mut ox, &mut oy);
        if p.is_null() {
            return None;
        }
        let coverage = std::slice::from_raw_parts(p, (w * h) as usize).to_vec();
        (api().ccl_free)(p as P);
        Some(crate::bitmap::TextMask {
            width: w,
            height: h,
            coverage,
            origin: Point::new(ox, oy),
        })
    }
}

/// A decoder for [`crate::picture::register_decoder`]: whatever Qt's image
/// plugins read, when the Qt widgetset runs.
pub fn qt_decode(bytes: &[u8], _format: crate::picture::ImageFormat) -> Option<Image> {
    if !super::on_gui_thread() {
        return None;
    }
    let Ok(len) = c_int::try_from(bytes.len()) else {
        return None;
    };
    let (mut w, mut h) = (0 as c_int, 0 as c_int);
    unsafe {
        let p = (api().ccl_decode_image)(bytes.as_ptr(), len, &mut w, &mut h);
        if p.is_null() {
            return None;
        }
        let mut img = Image::new(w, h);
        img.pixels
            .copy_from_slice(std::slice::from_raw_parts(p, (w * h) as usize));
        (api().ccl_free)(p as P);
        Some(img)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_sizes_become_pixels_at_96_dpi() {
        assert_eq!(pixel_size(0), 0);
        assert_eq!(pixel_size(9), 12);
        assert_eq!(pixel_size(10), 13);
        assert_eq!(pixel_size(12), 16);
    }

    #[test]
    fn font_styles_become_flags() {
        let f = Font::default()
            .with_style(FontStyle::Bold)
            .with_style(FontStyle::Underline);
        assert_eq!(font_flags(&f), 5);
        assert_eq!(font_flags(&Font::default()), 0);
    }

    #[test]
    fn the_default_family_is_the_applications() {
        assert_eq!(family_of(&Font::default()), "");
        assert_eq!(
            family_of(&Font {
                name: "Courier New".into(),
                ..Font::default()
            }),
            "Courier New"
        );
    }

    #[test]
    fn colours_resolve_to_rgb() {
        assert_eq!(rgb_of(Color::Rgb(1, 2, 3)), 0x010203);
        assert_eq!(
            rgb_of(Color::System(SystemColor::Default)),
            rgb_of(Color::BTN_FACE)
        );
    }
}
