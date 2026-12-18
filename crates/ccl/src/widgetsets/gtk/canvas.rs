//! A cairo implementation of `Canvas`, with text by Pango.
//!
//! GTK works in logical pixels (it scales for HiDPI itself), which are
//! CCL's, so coordinates pass through unchanged; Pango renders at 96 DPI to
//! match them.  Lines and frames are drawn on pixel centers, so they are
//! sharp.

use std::cell::RefCell;
use std::collections::HashMap;

use super::ffi::*;
use crate::graphics::{
    Canvas, FillRule, FontMetrics, Image, ImageFilter, PenStyle, PointF, Region, TextMetrics,
};
use crate::types::*;

/// The family used when a font names none.
pub fn default_family() -> &'static str {
    if cfg!(windows) { "Segoe UI" } else { "Sans" }
}

/// The point size used when a font says 0.
pub const DEFAULT_SIZE: i32 = 9;

/// The colors of the system palette: the active style's (`ccl::styles`),
/// else a light theme's (GTK has no such palette).
pub fn rgb(c: Color) -> (f64, f64, f64) {
    let c = if matches!(c, Color::System(SystemColor::Default | SystemColor::None)) {
        Color::BTN_FACE
    } else {
        c
    };
    let (r, g, b) = c.to_rgb_default();
    (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    )
}

/// A font's attributes besides its name.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FontKey {
    size: i32,
    bold: bool,
    italic: bool,
}

/// Pango font descriptions and the attributes of underlined or struck
/// out text, made once per font.
#[derive(Default)]
struct FontCache {
    /// By family name (looked up by `&str`: no allocation for a font already
    /// made, which is nearly every text measurement), then attributes.
    fonts: HashMap<String, Vec<(FontKey, usize)>>,
}

impl FontCache {
    fn get(&mut self, font: &Font) -> P {
        let default_size = crate::styles::tokens::ui_font_pt().unwrap_or(DEFAULT_SIZE);
        let key = FontKey {
            size: if font.size > 0 {
                font.size
            } else {
                -default_size
            },
            bold: font.style.contains(FontStyle::Bold),
            italic: font.style.contains(FontStyle::Italic),
        };
        if let Some(&(_, d)) = self
            .fonts
            .get(font.name.as_str())
            .and_then(|v| v.iter().find(|(k, _)| *k == key))
        {
            return d as P;
        }
        let api = api();
        let d = unsafe {
            let d = (api.pango_font_description_new)();
            let family = if font.name.is_empty() || font.name.eq_ignore_ascii_case("default") {
                default_family()
            } else {
                &font.name
            };
            let f = cstr(family);
            (api.pango_font_description_set_family)(d, f.as_ptr());
            let size = if font.size > 0 {
                font.size
            } else {
                default_size
            };
            (api.pango_font_description_set_size)(d, size * PANGO_SCALE);
            if font.style.contains(FontStyle::Bold) {
                (api.pango_font_description_set_weight)(d, PANGO_WEIGHT_BOLD);
            }
            if font.style.contains(FontStyle::Italic) {
                (api.pango_font_description_set_style)(d, PANGO_STYLE_ITALIC);
            }
            d as usize
        };
        self.fonts
            .entry(font.name.clone())
            .or_default()
            .push((key, d));
        d as P
    }
}

/// Sets `text` in `font` on `layout`.
unsafe fn prepare(layout: P, text: &str, font: &Font, cache: &RefCell<FontCache>) {
    let api = api();
    let t = cstr(text);
    unsafe {
        (api.pango_layout_set_text)(layout, t.as_ptr(), -1);
        (api.pango_layout_set_font_description)(layout, cache.borrow_mut().get(font));
        if font.style.contains(FontStyle::Underline) || font.style.contains(FontStyle::StrikeOut) {
            let attrs = (api.pango_attr_list_new)();
            if font.style.contains(FontStyle::Underline) {
                (api.pango_attr_list_insert)(
                    attrs,
                    (api.pango_attr_underline_new)(PANGO_UNDERLINE_SINGLE),
                );
            }
            if font.style.contains(FontStyle::StrikeOut) {
                (api.pango_attr_list_insert)(attrs, (api.pango_attr_strikethrough_new)(1));
            }
            (api.pango_layout_set_attributes)(layout, attrs);
            (api.pango_attr_list_unref)(attrs);
        }
    }
}

/// Text measurement without a paint context: a Pango context at 96 DPI.
pub struct PangoMetrics {
    ctx: P,
    fonts: RefCell<FontCache>,
}

impl PangoMetrics {
    pub fn new() -> Self {
        let api = api();
        let ctx = unsafe {
            (api.pango_font_map_create_context)((api.pango_cairo_font_map_get_default)())
        };
        unsafe { (api.pango_cairo_context_set_resolution)(ctx, 96.0) };
        PangoMetrics {
            ctx,
            fonts: RefCell::new(FontCache::default()),
        }
    }
}

impl Drop for PangoMetrics {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { (api().g_object_unref)(self.ctx) };
        }
    }
}

impl Default for PangoMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl TextMetrics for PangoMetrics {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let api = api();
        unsafe {
            let layout = (api.pango_layout_new)(self.ctx);
            prepare(
                layout,
                if text.is_empty() { " " } else { text },
                font,
                &self.fonts,
            );
            let (mut w, mut h) = (0, 0);
            (api.pango_layout_get_pixel_size)(layout, &mut w, &mut h);
            (api.g_object_unref)(layout);
            Size::new(if text.is_empty() { 0 } else { w }, h)
        }
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let api = api();
        unsafe {
            let layout = (api.pango_layout_new)(self.ctx);
            prepare(layout, "Wg", font, &self.fonts);
            let (mut w, mut h) = (0, 0);
            (api.pango_layout_get_pixel_size)(layout, &mut w, &mut h);
            let ascent = ((api.pango_layout_get_baseline)(layout) + PANGO_SCALE / 2) / PANGO_SCALE;
            (api.g_object_unref)(layout);
            FontMetrics {
                height: h,
                ascent,
                descent: h - ascent,
                internal_leading: h / 8,
                average_char_width: self.text_width("x", font),
            }
        }
    }
}

/// A canvas over a cairo context (a widget's `draw`).
pub struct CairoCanvas<'a> {
    cr: P,
    metrics: &'a PangoMetrics,
    origin: Point,
    /// The clip with origin (0, 0).
    clip: Option<Rect>,
    /// What `clip` is kept inside of (see `Canvas::set_clip_limit`).
    limit: Option<Rect>,
    region: Option<Region>,
    antialias: bool,
    ligatures: bool,
}

impl<'a> CairoCanvas<'a> {
    /// # Safety
    /// `cr` is a live cairo context for the canvas's lifetime.
    pub unsafe fn new(cr: P, metrics: &'a PangoMetrics) -> Self {
        unsafe {
            (api().cairo_save)(cr);
            (api().cairo_set_antialias)(cr, 1); // CAIRO_ANTIALIAS_NONE for crisp boxes
        }
        CairoCanvas {
            cr,
            metrics,
            origin: Point::default(),
            clip: None,
            limit: None,
            region: None,
            antialias: false,
            ligatures: true,
        }
    }

    /// Back to the widget's own clip, then ours.
    fn apply_clip(&self) {
        let api = api();
        unsafe {
            (api.cairo_restore)(self.cr);
            (api.cairo_save)(self.cr);
            (api.cairo_set_antialias)(self.cr, CAIRO_ANTIALIAS_NONE);
            let eff = match (self.clip, self.limit) {
                (Some(c), Some(l)) => Some(c.intersect(&l)),
                (c, l) => c.or(l),
            };
            if let Some(r) = eff {
                (api.cairo_rectangle)(
                    self.cr,
                    f64::from(r.left),
                    f64::from(r.top),
                    f64::from(r.width().max(0)),
                    f64::from(r.height().max(0)),
                );
                (api.cairo_clip)(self.cr);
            }
            if let Some(g) = &self.region {
                (api.cairo_new_path)(self.cr);
                for r in g.rects() {
                    (api.cairo_rectangle)(
                        self.cr,
                        f64::from(r.left),
                        f64::from(r.top),
                        f64::from(r.width()),
                        f64::from(r.height()),
                    );
                }
                (api.cairo_clip)(self.cr);
            }
        }
    }

    fn source(&self, c: Color) {
        let (r, g, b) = rgb(c);
        unsafe { (api().cairo_set_source_rgb)(self.cr, r, g, b) };
    }
}

impl Drop for CairoCanvas<'_> {
    fn drop(&mut self) {
        unsafe { (api().cairo_restore)(self.cr) };
    }
}

impl TextMetrics for CairoCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.metrics.text_extent(text, font)
    }
}

impl Canvas for CairoCanvas<'_> {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let o = self.origin;
        self.source(color);
        unsafe {
            (api().cairo_rectangle)(
                self.cr,
                f64::from(r.left + o.x),
                f64::from(r.top + o.y),
                f64::from(r.width()),
                f64::from(r.height()),
            );
            (api().cairo_fill)(self.cr);
        }
    }

    /// All the dots in one path and one fill (a fill per dot made a form's
    /// grid thousands of cairo operations a paint).
    fn dot_grid(&mut self, area: Rect, step: Size, color: Color, _back: Color) {
        if step.cx <= 0 || step.cy <= 0 {
            return;
        }
        let vis = self.visible_rect().map_or(area, |v| v.intersect(&area));
        let first = |from: i32, step: i32| {
            if from <= step {
                step
            } else {
                (from + step - 1) / step * step
            }
        };
        let o = self.origin;
        let api = api();
        self.source(color);
        unsafe {
            (api.cairo_new_path)(self.cr);
            let mut y = first(vis.top, step.cy);
            while y < vis.bottom {
                let mut x = first(vis.left, step.cx);
                while x < vis.right {
                    (api.cairo_rectangle)(
                        self.cr,
                        f64::from(x + o.x),
                        f64::from(y + o.y),
                        1.0,
                        1.0,
                    );
                    x += step.cx;
                }
                y += step.cy;
            }
            (api.cairo_fill)(self.cr);
        }
    }

    fn frame_rect(&mut self, r: Rect, color: Color) {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let o = self.origin;
        self.source(color);
        unsafe {
            (api().cairo_set_line_width)(self.cr, 1.0);
            (api().cairo_set_dash)(self.cr, std::ptr::null(), 0, 0.0);
            (api().cairo_rectangle)(
                self.cr,
                f64::from(r.left + o.x) + 0.5,
                f64::from(r.top + o.y) + 0.5,
                f64::from(r.width() - 1),
                f64::from(r.height() - 1),
            );
            (api().cairo_stroke)(self.cr);
        }
    }

    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear {
            return;
        }
        let o = self.origin;
        self.source(color);
        let dashes: &[f64] = match style {
            PenStyle::Dash => &[4.0, 2.0],
            PenStyle::Dot => &[1.0, 1.0],
            _ => &[],
        };
        unsafe {
            (api().cairo_set_line_width)(self.cr, 1.0);
            (api().cairo_set_dash)(self.cr, dashes.as_ptr(), dashes.len() as i32, 0.0);
            // GDI's lines leave out their last pixel; so do these.
            let (x0, y0, x1, y1) = (
                f64::from(from.x + o.x) + 0.5,
                f64::from(from.y + o.y) + 0.5,
                f64::from(to.x + o.x) + 0.5,
                f64::from(to.y + o.y) + 0.5,
            );
            let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
            let (ex, ey) = if len > 0.0 {
                (x1 - (x1 - x0) / len * 0.5, y1 - (y1 - y0) / len * 0.5)
            } else {
                (x1, y1)
            };
            (api().cairo_move_to)(self.cr, x0, y0);
            (api().cairo_line_to)(self.cr, ex, ey);
            (api().cairo_stroke)(self.cr);
            if len == 0.0 {
                (api().cairo_rectangle)(self.cr, x0 - 0.5, y0 - 0.5, 1.0, 1.0);
                (api().cairo_fill)(self.cr);
            }
        }
    }

    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        if text.is_empty() {
            return;
        }
        let api = api();
        let o = self.origin;
        let c = if font.color != Color::DEFAULT && color == Color::DEFAULT {
            font.color
        } else {
            color
        };
        self.source(if c == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            c
        });
        unsafe {
            (api.cairo_set_antialias)(self.cr, 0);
            let layout = (api.pango_cairo_create_layout)(self.cr);
            (api.pango_cairo_context_set_resolution)((api.pango_layout_get_context)(layout), 96.0);
            (api.pango_layout_context_changed)(layout);
            prepare(layout, text, font, &self.metrics.fonts);
            if !self.ligatures
                && !font.style.contains(FontStyle::Underline)
                && !font.style.contains(FontStyle::StrikeOut)
            {
                let attrs = (api.pango_attr_list_new)();
                (api.pango_attr_list_insert)(
                    attrs,
                    (api.pango_attr_font_features_new)(c"liga=0,clig=0,calt=0".as_ptr()),
                );
                (api.pango_layout_set_attributes)(layout, attrs);
                (api.pango_attr_list_unref)(attrs);
            }
            (api.cairo_move_to)(self.cr, f64::from(pos.x + o.x), f64::from(pos.y + o.y));
            (api.pango_cairo_show_layout)(self.cr, layout);
            (api.g_object_unref)(layout);
            (api.cairo_set_antialias)(self.cr, 1);
        }
    }

    fn set_ligatures(&mut self, on: bool) {
        self.ligatures = on;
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

    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let api = api();
        let o = self.origin;
        self.source(color);
        unsafe {
            (api.cairo_set_antialias)(
                self.cr,
                if self.antialias {
                    CAIRO_ANTIALIAS_DEFAULT
                } else {
                    CAIRO_ANTIALIAS_NONE
                },
            );
            (api.cairo_new_path)(self.cr);
            for poly in path.iter().filter(|p| p.len() > 2) {
                (api.cairo_move_to)(
                    self.cr,
                    poly[0].0 + f64::from(o.x),
                    poly[0].1 + f64::from(o.y),
                );
                for p in &poly[1..] {
                    (api.cairo_line_to)(self.cr, p.0 + f64::from(o.x), p.1 + f64::from(o.y));
                }
                (api.cairo_close_path)(self.cr);
            }
            (api.cairo_set_fill_rule)(
                self.cr,
                if rule == FillRule::NonZero {
                    CAIRO_FILL_RULE_WINDING
                } else {
                    CAIRO_FILL_RULE_EVEN_ODD
                },
            );
            (api.cairo_fill)(self.cr);
            (api.cairo_set_antialias)(self.cr, CAIRO_ANTIALIAS_NONE);
        }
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
        // An icon: rendered at twice the size (sharp on a HiDPI screen,
        // smooth on others) in the colors of now.
        if src == Rect::new(0, 0, img.width, img.height)
            && img.encoded.is_some()
            && let Some(v) = crate::graphics::vector_image(img, dest.width() * 2, dest.height() * 2)
        {
            // (The rendering is plain pixels: no second turn here.)
            return self.draw_image_ex(
                dest,
                &v,
                Rect::new(0, 0, v.width, v.height),
                opacity,
                ImageFilter::Box,
            );
        }
        let api = api();
        let o = self.origin;
        unsafe {
            let s = image_surface(img);
            if s.is_null() {
                return;
            }
            (api.cairo_save)(self.cr);
            (api.cairo_rectangle)(
                self.cr,
                f64::from(dest.left + o.x),
                f64::from(dest.top + o.y),
                f64::from(dest.width()),
                f64::from(dest.height()),
            );
            (api.cairo_clip)(self.cr);
            (api.cairo_translate)(
                self.cr,
                f64::from(dest.left + o.x),
                f64::from(dest.top + o.y),
            );
            (api.cairo_scale)(
                self.cr,
                f64::from(dest.width()) / f64::from(src.width()),
                f64::from(dest.height()) / f64::from(src.height()),
            );
            (api.cairo_set_source_surface)(self.cr, s, -f64::from(src.left), -f64::from(src.top));
            let f = match filter {
                ImageFilter::Nearest => CAIRO_FILTER_NEAREST,
                ImageFilter::Bilinear => CAIRO_FILTER_BILINEAR,
                ImageFilter::Box => CAIRO_FILTER_GOOD,
            };
            (api.cairo_pattern_set_filter)((api.cairo_get_source)(self.cr), f);
            (api.cairo_paint_with_alpha)(self.cr, f64::from(opacity) / 255.0);
            (api.cairo_restore)(self.cr);
            (api.cairo_surface_destroy)(s);
        }
    }

    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        if angle == 0 || text.is_empty() {
            self.text_out(pos, text, font, color);
            return;
        }
        let api = api();
        let o = self.origin;
        self.source(if color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            color
        });
        unsafe {
            (api.cairo_save)(self.cr);
            (api.cairo_translate)(self.cr, f64::from(pos.x + o.x), f64::from(pos.y + o.y));
            (api.cairo_rotate)(self.cr, -(f64::from(angle) / 10.0).to_radians());
            let layout = (api.pango_cairo_create_layout)(self.cr);
            (api.pango_cairo_context_set_resolution)((api.pango_layout_get_context)(layout), 96.0);
            (api.pango_layout_context_changed)(layout);
            prepare(layout, text, font, &self.metrics.fonts);
            (api.cairo_move_to)(self.cr, 0.0, 0.0);
            (api.pango_cairo_show_layout)(self.cr, layout);
            (api.g_object_unref)(layout);
            (api.cairo_restore)(self.cr);
        }
    }

    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }

    fn origin(&self) -> Point {
        self.origin
    }

    fn draw_image(&mut self, pos: Point, img: &Image) {
        if img.width <= 0 || img.height <= 0 {
            return;
        }
        if img.encoded.is_some() && crate::graphics::has_vector_source(img) {
            let full = Rect::new(0, 0, img.width, img.height);
            return self.draw_image_ex(
                Rect::bounds(pos.x, pos.y, img.width, img.height),
                img,
                full,
                255,
                ImageFilter::Box,
            );
        }
        let o = self.origin;
        unsafe {
            let s = image_surface(img);
            if s.is_null() {
                return;
            }
            (api().cairo_set_source_surface)(
                self.cr,
                s,
                f64::from(pos.x + o.x),
                f64::from(pos.y + o.y),
            );
            (api().cairo_paint)(self.cr);
            (api().cairo_surface_destroy)(s);
        }
    }
}

/// A cairo image surface holding `img` (premultiplied ARGB), for the
/// caller to destroy (null when cairo could not create it).
pub unsafe fn image_surface(img: &Image) -> P {
    let api = api();
    unsafe {
        let s = (api.cairo_image_surface_create)(CAIRO_FORMAT_ARGB32, img.width, img.height);
        // CAIRO_STATUS_SUCCESS is 0; cairo returns an error surface, never null.
        if (api.cairo_surface_status)(s) != 0 {
            (api.cairo_surface_destroy)(s);
            return std::ptr::null_mut();
        }
        (api.cairo_surface_flush)(s);
        let data = (api.cairo_image_surface_get_data)(s);
        if data.is_null() {
            (api.cairo_surface_destroy)(s);
            return std::ptr::null_mut();
        }
        let stride = (api.cairo_image_surface_get_stride)(s) as usize;
        for y in 0..img.height as usize {
            let row = std::slice::from_raw_parts_mut(
                data.add(y * stride) as *mut u32,
                img.width as usize,
            );
            for (x, px) in row.iter_mut().enumerate() {
                let p = img.pixel(x as i32, y as i32);
                let a = p >> 24;
                let pm = |c: u32| ((c & 0xFF) * a / 255) & 0xFF;
                *px = (a << 24) | (pm(p >> 16) << 16) | (pm(p >> 8) << 8) | pm(p);
            }
        }
        (api.cairo_surface_mark_dirty)(s);
        s
    }
}

thread_local! {
    /// Text measurement for bitmaps, when GTK can be loaded.
    static BITMAP_METRICS: Option<PangoMetrics> = try_api().ok().map(|_| PangoMetrics::new());
}

/// The size of `text` in `font` at 96 DPI, when GTK is available.
pub fn text_extent_96(text: &str, font: &Font) -> Option<Size> {
    BITMAP_METRICS.with(|m| m.as_ref().map(|m| m.text_extent(text, font)))
}

/// `text` rendered by Pango as coverage, rotated by `angle` tenths of a
/// degree about its top-left corner (`None` without GTK).
pub fn text_mask(text: &str, font: &Font, angle: i32) -> Option<crate::bitmap::TextMask> {
    let size = text_extent_96(text, font)?;
    let api = try_api().ok()?;
    let a = (f64::from(angle) / 10.0).to_radians();
    let (sin, cos) = (a.sin(), a.cos());
    let rot = |x: f64, y: f64| (x * cos + y * sin, -x * sin + y * cos);
    let corners = [
        rot(0.0, 0.0),
        rot(f64::from(size.cx), 0.0),
        rot(0.0, f64::from(size.cy)),
        rot(f64::from(size.cx), f64::from(size.cy)),
    ];
    let minx = corners.iter().map(|c| c.0).fold(f64::MAX, f64::min).floor() as i32 - 1;
    let miny = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min).floor() as i32 - 1;
    let maxx = corners.iter().map(|c| c.0).fold(f64::MIN, f64::max).ceil() as i32 + 1;
    let maxy = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max).ceil() as i32 + 1;
    let (w, h) = (maxx - minx, maxy - miny);
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 1 << 26 {
        return None;
    }
    unsafe {
        let s = (api.cairo_image_surface_create)(CAIRO_FORMAT_ARGB32, w, h);
        if (api.cairo_surface_status)(s) != 0 {
            (api.cairo_surface_destroy)(s);
            return None;
        }
        let cr = (api.cairo_create)(s);
        (api.cairo_set_source_rgb)(cr, 1.0, 1.0, 1.0);
        (api.cairo_translate)(cr, f64::from(-minx), f64::from(-miny));
        (api.cairo_rotate)(cr, -a);
        let layout = (api.pango_cairo_create_layout)(cr);
        (api.pango_cairo_context_set_resolution)((api.pango_layout_get_context)(layout), 96.0);
        (api.pango_layout_context_changed)(layout);
        BITMAP_METRICS.with(|m| m.as_ref().map(|m| prepare(layout, text, font, &m.fonts)));
        (api.cairo_move_to)(cr, 0.0, 0.0);
        (api.pango_cairo_show_layout)(cr, layout);
        (api.g_object_unref)(layout);
        (api.cairo_destroy)(cr);
        (api.cairo_surface_flush)(s);
        let data = (api.cairo_image_surface_get_data)(s);
        if data.is_null() {
            (api.cairo_surface_destroy)(s);
            return None;
        }
        let stride = (api.cairo_image_surface_get_stride)(s) as usize;
        let mut coverage = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts(data.add(y * stride) as *const u32, w as usize);
            coverage.extend(row.iter().map(|p| (p >> 24) as u8));
        }
        (api.cairo_surface_destroy)(s);
        Some(crate::bitmap::TextMask {
            width: w,
            height: h,
            coverage,
            origin: Point::new(-minx, -miny),
        })
    }
}

/// A decoder for [`crate::picture::register_decoder`]: whatever
/// gdk-pixbuf's loaders read (PNG, JPEG, GIF, BMP, ICO, TIFF, and SVG or
/// WebP where their loaders are installed), when GTK can be loaded.
pub fn pixbuf_decode(bytes: &[u8], _format: crate::picture::ImageFormat) -> Option<Image> {
    let api = try_api().ok()?;
    unsafe {
        let loader = (api.gdk_pixbuf_loader_new)();
        let mut err: P = std::ptr::null_mut();
        let ok = (api.gdk_pixbuf_loader_write)(loader, bytes.as_ptr(), bytes.len(), &mut err) != 0;
        let mut err2: P = std::ptr::null_mut();
        let closed = (api.gdk_pixbuf_loader_close)(loader, &mut err2) != 0;
        let pb = (api.gdk_pixbuf_loader_get_pixbuf)(loader);
        let out = (ok && closed && !pb.is_null()).then(|| {
            let (w, h) = (
                (api.gdk_pixbuf_get_width)(pb),
                (api.gdk_pixbuf_get_height)(pb),
            );
            let n = (api.gdk_pixbuf_get_n_channels)(pb) as usize;
            let alpha = (api.gdk_pixbuf_get_has_alpha)(pb) != 0;
            let stride = (api.gdk_pixbuf_get_rowstride)(pb) as usize;
            let data = (api.gdk_pixbuf_get_pixels)(pb);
            let mut img = Image::new(w, h);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let p = data.add(y * stride + x * n);
                    let a = if alpha { u32::from(*p.add(3)) } else { 255 };
                    img.pixels[y * w as usize + x] = a << 24
                        | u32::from(*p) << 16
                        | u32::from(*p.add(1)) << 8
                        | u32::from(*p.add(2));
                }
            }
            img
        });
        (api.g_object_unref)(loader);
        for e in [err, err2] {
            if !e.is_null() {
                (api.g_error_free)(e);
            }
        }
        out
    }
}

/// A `GdkPixbuf` of `img` (window and tray icons), for the caller to unref.
pub unsafe fn pixbuf(img: &Image) -> P {
    let api = api();
    unsafe {
        let pb = (api.gdk_pixbuf_new)(
            GDK_COLORSPACE_RGB,
            1,
            8,
            img.width.max(1),
            img.height.max(1),
        );
        // NULL when the pixels cannot be allocated.
        if pb.is_null() {
            return pb;
        }
        let data = (api.gdk_pixbuf_get_pixels)(pb);
        let stride = (api.gdk_pixbuf_get_rowstride)(pb) as usize;
        for y in 0..img.height as usize {
            for x in 0..img.width as usize {
                let p = img.pixel(x as i32, y as i32);
                let at = data.add(y * stride + x * 4);
                *at = (p >> 16) as u8;
                *at.add(1) = (p >> 8) as u8;
                *at.add(2) = p as u8;
                *at.add(3) = (p >> 24) as u8;
            }
        }
        pb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The designer's grid in one path is the same pixels as a fill per
    /// dot, and cheaper (skipped without cairo and pango).
    #[test]
    #[ignore = "external: cairo and pango"]
    fn the_dot_grid_in_one_fill_matches_a_fill_per_dot() {
        let api = try_api().expect("cairo and pango");
        let (w, h) = (1200, 1000);
        let metrics = PangoMetrics::new();
        let render = |batched: bool| -> (Vec<u8>, std::time::Duration) {
            unsafe {
                let s = (api.cairo_image_surface_create)(CAIRO_FORMAT_ARGB32, w, h);
                let cr = (api.cairo_create)(s);
                let mut c = CairoCanvas::new(cr, &metrics);
                c.fill_rect(Rect::bounds(0, 0, w, h), Color::WHITE);
                c.set_origin(Point::new(3, 5));
                let t = std::time::Instant::now();
                let area = Rect::bounds(0, 0, w - 10, h - 10);
                let step = Size::new(8, 8);
                if batched {
                    c.dot_grid(area, step, Color::Rgb(120, 120, 120), Color::WHITE);
                } else {
                    let mut y = step.cy;
                    while y < area.bottom {
                        let mut x = step.cx;
                        while x < area.right {
                            c.fill_rect(Rect::bounds(x, y, 1, 1), Color::Rgb(120, 120, 120));
                            x += step.cx;
                        }
                        y += step.cy;
                    }
                }
                let spent = t.elapsed();
                drop(c);
                (api.cairo_surface_flush)(s);
                let stride = (api.cairo_image_surface_get_stride)(s) as usize;
                let data = std::slice::from_raw_parts(
                    (api.cairo_image_surface_get_data)(s),
                    stride * h as usize,
                )
                .to_vec();
                (api.cairo_destroy)(cr);
                (api.cairo_surface_destroy)(s);
                (data, spent)
            }
        };
        let (one, t_one) = render(false);
        let (batch, t_batch) = render(true);
        eprintln!("dot grid on cairo: a fill per dot {t_one:?}, one path {t_batch:?}");
        assert!(one == batch, "the same pixels");
    }
}
