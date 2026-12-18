//! The Skia canvas: CCL's `Canvas` over a `skia_safe::Canvas`, and the font
//! cache that measures text the way the canvas draws it.
//!
//! Coordinates are logical pixels (1 logical pixel = 1/96 inch on a desktop,
//! 1 dp on Android); the surface is in device pixels, and the canvas scales
//! by `scale` once, so the controls never see the device resolution.

use std::cell::RefCell;
use std::collections::HashMap;

use skia_safe as sk;
use unicode_segmentation::UnicodeSegmentation;

use super::platform;
use crate::graphics::{
    Canvas, FillRule, FontMetrics, Image, ImageFilter, PenStyle, PointF, Region, TextMetrics,
};
use crate::types::{Color, Font, FontStyle, Point, Rect, Size, SystemColor};

/// Family names CCL programs ask for, and the generic family each stands for.
fn generic_family(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    match n.as_str() {
        "" | "default" | "ms sans serif" | "tahoma" | "segoe ui" | "arial" | "helvetica"
        | "verdana" | "sans-serif" | "sans serif" | "system-ui" => Some("sans-serif"),
        "courier new" | "courier" | "consolas" | "lucida console" | "monospace"
        | "cascadia code" | "cascadia mono" | "menlo" | "dejavu sans mono" => Some("monospace"),
        "times new roman" | "times" | "georgia" | "serif" | "cambria" => Some("serif"),
        _ => None,
    }
}

/// The RGBA of `c` (system colors resolve through the active style).
pub fn sk_color(c: Color) -> sk::Color {
    let c = if matches!(c, Color::System(SystemColor::Default | SystemColor::None)) {
        Color::BTN_FACE
    } else {
        c
    };
    let (r, g, b) = c.to_rgb_default();
    sk::Color::from_rgb(r, g, b)
}

/// Whether `c` draws nothing (`clNone`).
fn is_none(c: Color) -> bool {
    matches!(c, Color::System(SystemColor::None))
}

/// The pixel size of a font: points at 96 PPI, or `default_px` for size 0.
fn pixel_size(points: i32, default_px: f32) -> f32 {
    if points <= 0 {
        default_px
    } else {
        points as f32 * 96.0 / 72.0
    }
}

/// Whether `font` has what it takes to draw `c`.
fn drawable(font: &sk::Font, c: char) -> bool {
    c.is_control() || font.unichar_to_glyph(c as i32) != 0
}

/// A character that only says how its neighbors are drawn: the zero-width
/// (non-)joiners and the variation selectors.
fn is_joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// A resolved font: Skia's, plus the integer metrics CCL controls lay out with.
#[derive(Clone)]
pub struct SkFont {
    pub font: sk::Font,
    pub ascent: i32,
    pub descent: i32,
    pub underline: bool,
    pub strike: bool,
    pub style: sk::FontStyle,
}

/// Resolved fonts by family, then (size in 1/64 px, style flags).
type FontCache = HashMap<String, Vec<((u32, u8), SkFont)>>;

/// Fonts by (family, pixel size, style flags); measures text without a canvas.
pub struct SkiaMetrics {
    mgr: sk::FontMgr,
    /// By family as the control names it, then (size in 1/64 px, flags): looked up by `&str`, so a font already
    /// resolved costs no allocation (nearly every measurement).
    cache: RefCell<FontCache>,
    fallback: RefCell<HashMap<(char, u8), Option<sk::Typeface>>>,
    /// The size of "size 0" fonts, in logical pixels.
    default_px: RefCell<f32>,
    /// The user's text size factor (Settings > Display > Font size): every font is this much larger.
    text_scale: RefCell<f32>,
}

/// How glyphs are smoothed: grayscale on a phone (its screen rotates and the system draws gray text), LCD
/// elsewhere.
fn text_edging() -> sk::font::Edging {
    if cfg!(target_os = "android") {
        sk::font::Edging::AntiAlias
    } else {
        sk::font::Edging::SubpixelAntiAlias
    }
}

impl SkiaMetrics {
    pub fn new(default_px: f32) -> Self {
        SkiaMetrics {
            mgr: sk::FontMgr::default(),
            cache: RefCell::new(HashMap::new()),
            fallback: RefCell::new(HashMap::new()),
            default_px: RefCell::new(default_px),
            text_scale: RefCell::new(1.0),
        }
    }

    pub fn set_default_px(&self, px: f32) {
        if (*self.default_px.borrow() - px).abs() > f32::EPSILON {
            *self.default_px.borrow_mut() = px;
            self.cache.borrow_mut().clear();
        }
    }

    /// Makes every font `scale` times as large (the system's text size setting); 1.0 normal.
    pub fn set_text_scale(&self, scale: f32) {
        let scale = scale.clamp(0.5, 3.0);
        if (*self.text_scale.borrow() - scale).abs() > 0.001 {
            *self.text_scale.borrow_mut() = scale;
            self.cache.borrow_mut().clear();
        }
    }

    pub fn text_scale(&self) -> f32 {
        *self.text_scale.borrow()
    }

    pub fn default_px(&self) -> f32 {
        *self.default_px.borrow()
    }

    /// The installed font families, sorted.
    pub fn family_names(&self) -> Vec<String> {
        let mut v: Vec<String> = (0..self.mgr.count_families())
            .map(|i| self.mgr.family_name(i))
            .collect();
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }

    fn style_of(font: &Font) -> (sk::FontStyle, u8) {
        let bold = font.style.contains(FontStyle::Bold);
        let italic = font.style.contains(FontStyle::Italic);
        let fs = match (bold, italic) {
            (false, false) => sk::FontStyle::normal(),
            (true, false) => sk::FontStyle::bold(),
            (false, true) => sk::FontStyle::italic(),
            (true, true) => sk::FontStyle::bold_italic(),
        };
        (fs, bold as u8 | (italic as u8) << 1)
    }

    fn typeface(&self, name: &str, style: sk::FontStyle) -> sk::Typeface {
        self.try_typeface(name, style)
            .expect("Skia found no font at all")
    }

    /// XPLAT-23: the default font, or `None` on a system without any font.
    pub fn has_fonts(&self) -> bool {
        self.try_typeface("", sk::FontStyle::normal()).is_some()
    }

    fn try_typeface(&self, name: &str, style: sk::FontStyle) -> Option<sk::Typeface> {
        let try_family = |n: &str| self.mgr.match_family_style(n, style);
        if !name.is_empty()
            && !name.eq_ignore_ascii_case("default")
            && let Some(t) = try_family(name)
        {
            return Some(t);
        }
        // Windows' own default first; the generic names are what Android and
        // fontconfig systems answer to.
        let generic = generic_family(name).unwrap_or("sans-serif");
        if generic == "sans-serif" && (name.is_empty() || name.eq_ignore_ascii_case("default")) {
            for n in [
                "Segoe UI",
                "Roboto",
                "Helvetica Neue",
                "Noto Sans",
                "DejaVu Sans",
            ] {
                if let Some(t) = try_family(n) {
                    return Some(t);
                }
            }
        }
        if generic == "monospace" {
            for n in [
                "Consolas",
                "Roboto Mono",
                "DejaVu Sans Mono",
                "Menlo",
                "monospace",
            ] {
                if let Some(t) = try_family(n) {
                    return Some(t);
                }
            }
        }
        try_family(generic)
            .or_else(|| self.mgr.legacy_make_typeface(None, style))
            .or_else(|| self.mgr.match_family_style("", style))
    }

    /// The resolved font for `font`.
    pub fn get(&self, font: &Font) -> SkFont {
        let px = pixel_size(font.size, self.default_px()) * self.text_scale();
        let (style, flags) = Self::style_of(font);
        let flags = flags
            | (font.style.contains(FontStyle::Underline) as u8) << 2
            | (font.style.contains(FontStyle::StrikeOut) as u8) << 3;
        let key = ((px * 64.0) as u32, flags);
        if let Some((_, f)) = self
            .cache
            .borrow()
            .get(font.name.as_str())
            .and_then(|v| v.iter().find(|(k, _)| *k == key))
        {
            return f.clone();
        }
        let tf = self.typeface(&font.name, style);
        let mut f = sk::Font::from_typeface(tf, px);
        f.set_subpixel(true);
        f.set_linear_metrics(true);
        f.set_hinting(sk::FontHinting::None);
        f.set_edging(text_edging());
        let (_, m) = f.metrics();
        let ascent = (-m.ascent).ceil() as i32;
        let descent = m.descent.ceil() as i32;
        let r = SkFont {
            font: f,
            ascent,
            descent,
            underline: flags & 4 != 0,
            strike: flags & 8 != 0,
            style,
        };
        self.cache
            .borrow_mut()
            .entry(font.name.clone())
            .or_default()
            .push((key, r.clone()));
        r
    }

    /// The runs of `text` each drawable with one font: `font` where it has
    /// the glyphs, a fallback family where it has not (symbols, other scripts,
    /// emoji).  What the user sees as one character (a letter and its accents,
    /// an emoji of several) is not split between fonts unless none has it all.
    pub fn runs(&self, text: &str, font: &SkFont) -> Vec<(String, sk::Font)> {
        if text.is_ascii() || text.chars().all(|c| drawable(&font.font, c)) {
            return vec![(text.to_string(), font.font.clone())];
        }
        let mut out: Vec<(String, sk::Font)> = Vec::new();
        let mut push = |part: &str, f: sk::Font| {
            // A joiner or selector the font does not know would draw a box.
            let shown = part.chars().filter(|c| !is_joiner(*c) || drawable(&f, *c));
            match out.last_mut() {
                Some((run, last)) if last.typeface().unique_id() == f.typeface().unique_id() => {
                    run.extend(shown);
                }
                _ => out.push((shown.collect(), f)),
            }
        };
        for cluster in text.graphemes(true) {
            if let Some(f) = self.cluster_font(cluster, font) {
                push(cluster, f);
                continue;
            }
            for (i, ch) in cluster.char_indices() {
                let f = self.char_font(ch, font);
                push(&cluster[i..i + ch.len_utf8()], f);
            }
        }
        out
    }

    /// The font with every glyph of `cluster`: `font`, or the fallback of one
    /// of its characters.
    fn cluster_font(&self, cluster: &str, font: &SkFont) -> Option<sk::Font> {
        let covers = |f: &sk::Font| cluster.chars().all(|c| is_joiner(c) || drawable(f, c));
        if covers(&font.font) {
            return Some(font.font.clone());
        }
        cluster
            .chars()
            .filter(|c| !is_joiner(*c) && !drawable(&font.font, *c))
            .map(|c| self.fallback_font(c, font))
            .find(covers)
    }

    fn char_font(&self, ch: char, font: &SkFont) -> sk::Font {
        if is_joiner(ch) || drawable(&font.font, ch) {
            font.font.clone()
        } else {
            self.fallback_font(ch, font)
        }
    }

    fn fallback_font(&self, ch: char, font: &SkFont) -> sk::Font {
        let style_key = (*font.style.weight() / 100) as u8
            | if font.style.slant() != sk::font_style::Slant::Upright {
                0x80
            } else {
                0
            };
        let tf = {
            let mut cache = self.fallback.borrow_mut();
            cache
                .entry((ch, style_key))
                .or_insert_with(|| {
                    self.mgr
                        .match_family_style_character("", font.style, &[], ch as i32)
                })
                .clone()
        };
        match tf {
            Some(tf) => {
                let mut f = sk::Font::from_typeface(tf, font.font.size());
                f.set_subpixel(true);
                f.set_linear_metrics(true);
                f.set_hinting(sk::FontHinting::None);
                f.set_edging(text_edging());
                f
            }
            None => font.font.clone(),
        }
    }

    fn width(&self, text: &str, font: &SkFont) -> f32 {
        // ASCII is one run in the font itself (see `runs`): measured without copying the text.
        if text.is_ascii() {
            return font.font.measure_str(text, None).0;
        }
        self.runs(text, font)
            .iter()
            .map(|(t, f)| f.measure_str(t, None).0)
            .sum()
    }
}

impl TextMetrics for SkiaMetrics {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        let f = self.get(font);
        let w = if text.is_empty() {
            0.0
        } else {
            self.width(text, &f)
        };
        Size::new(w.ceil() as i32, f.ascent + f.descent)
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        let f = self.get(font);
        let (_, m) = f.font.metrics();
        let avg = if m.avg_char_width > 0.0 {
            m.avg_char_width.round() as i32
        } else {
            self.width("x", &f).round() as i32
        };
        FontMetrics {
            height: f.ascent + f.descent,
            ascent: f.ascent,
            descent: f.descent,
            internal_leading: ((f.ascent + f.descent) as f32 - f.font.size())
                .max(0.0)
                .round() as i32,
            average_char_width: avg,
        }
    }
}

/// `TCanvas` over Skia.
pub struct SkiaCanvas<'a> {
    canvas: &'a sk::Canvas,
    metrics: &'a SkiaMetrics,
    scale: f32,
    /// The `save` count to go back to before applying the clip again.
    base: usize,
    origin: Point,
    /// The clip in the surface's logical space (`None`: the whole surface).
    clip: Option<Rect>,
    /// What `clip` is kept inside of (see `Canvas::set_clip_limit`), in the same space.
    limit: Option<Rect>,
    region: Option<Region>,
    extent: Size,
    antialias: bool,
    ppi: i32,
}

impl<'a> SkiaCanvas<'a> {
    /// A canvas over `canvas`, whose surface is `extent` logical pixels at `scale` device pixels each.
    pub fn new(canvas: &'a sk::Canvas, metrics: &'a SkiaMetrics, extent: Size, scale: f32) -> Self {
        let base = canvas.save();
        canvas.scale((scale, scale));
        let ppi = (96.0 * scale).round().max(96.0) as i32;
        let mut c = SkiaCanvas {
            canvas,
            metrics,
            scale,
            base,
            origin: Point::default(),
            clip: None,
            limit: None,
            region: None,
            extent,
            antialias: false,
            ppi,
        };
        c.apply();
        c
    }

    /// The clip rectangle in force: `clip` inside `limit`.
    fn effective_clip(&self) -> Option<Rect> {
        match (self.clip, self.limit) {
            (Some(c), Some(l)) => Some(c.intersect(&l)),
            (c, l) => c.or(l),
        }
    }

    /// Re-applies clip and origin to Skia's state.
    fn apply(&mut self) {
        self.canvas.restore_to_count(self.base);
        self.canvas.save();
        self.canvas.scale((self.scale, self.scale));
        if let Some(g) = &self.region {
            let mut b = sk::PathBuilder::new();
            for r in g.rects() {
                b.add_rect(rect_f(*r), None, None);
            }
            self.canvas
                .clip_path(&b.detach(), sk::ClipOp::Intersect, false);
        }
        if let Some(r) = self.effective_clip() {
            self.canvas
                .clip_rect(rect_f(r), sk::ClipOp::Intersect, false);
        }
        self.canvas
            .translate((self.origin.x as f32, self.origin.y as f32));
    }

    fn paint(&self, color: Color, aa: bool) -> sk::Paint {
        let mut p = sk::Paint::default();
        p.set_color(sk_color(color));
        p.set_anti_alias(aa);
        p
    }

    fn draw_text_runs(&self, pos: Point, text: &str, font: &Font, color: Color, angle_tenths: i32) {
        if text.is_empty() || is_none(color) {
            return;
        }
        let f = self.metrics.get(font);
        let mut p = self.paint(color, true);
        p.set_style(sk::PaintStyle::Fill);
        self.canvas.save();
        if angle_tenths != 0 {
            self.canvas.translate((pos.x as f32, pos.y as f32));
            self.canvas.rotate(-(angle_tenths as f32) / 10.0, None);
            self.canvas.translate((-(pos.x as f32), -(pos.y as f32)));
        }
        let mut x = pos.x as f32;
        // The baseline sits on a whole device pixel: the same glyph is the same pixels wherever it scrolls to.
        let baseline = platform::snap((pos.y + f.ascent + self.origin.y) as f32, self.scale)
            - self.origin.y as f32;
        for (t, fnt) in self.metrics.runs(text, &f) {
            self.canvas.draw_str(&t, (x, baseline), &fnt, &p);
            x += fnt.measure_str(&t, None).0;
        }
        let thick = (f.font.size() / 14.0).max(1.0);
        if f.underline {
            let y = baseline + (f.descent as f32 / 2.0).max(1.0);
            self.canvas.draw_rect(
                sk::Rect::from_xywh(pos.x as f32, y, x - pos.x as f32, thick),
                &p,
            );
        }
        if f.strike {
            let y = baseline - f.ascent as f32 * 0.32;
            self.canvas.draw_rect(
                sk::Rect::from_xywh(pos.x as f32, y, x - pos.x as f32, thick),
                &p,
            );
        }
        self.canvas.restore();
    }
}

fn rect_f(r: Rect) -> sk::Rect {
    sk::Rect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
}

impl TextMetrics for SkiaCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.metrics.text_extent(text, font)
    }
    fn font_metrics(&self, font: &Font) -> FontMetrics {
        self.metrics.font_metrics(font)
    }
}

impl Canvas for SkiaCanvas<'_> {
    fn frame_thickness(&self) -> Size {
        Size::new(2, 2)
    }
    fn pixels_per_inch(&self) -> i32 {
        self.ppi
    }
    fn fill_rect(&mut self, r: Rect, color: Color) {
        if r.is_empty() || is_none(color) {
            return;
        }
        let p = self.paint(color, false);
        self.canvas.draw_rect(rect_f(r), &p);
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        if r.is_empty() || is_none(color) {
            return;
        }
        let p = self.paint(color, false);
        // The four edges are whole device pixels and the same width wherever the frame is: on a 2.625 density
        // a 1 dp line is 3 px, never 2 here and 3 there (that shimmers when the content scrolls).
        let s = self.scale;
        let hair = platform::hairline_px(s) / s;
        let (ox, oy) = (self.origin.x as f32, self.origin.y as f32);
        let sx = |v: i32| platform::snap(v as f32 + ox, s) - ox;
        let sy = |v: i32| platform::snap(v as f32 + oy, s) - oy;
        let (l, t, rr, b) = (sx(r.left), sy(r.top), sx(r.right), sy(r.bottom));
        let (w, h) = (rr - l, b - t);
        self.canvas
            .draw_rect(sk::Rect::from_xywh(l, t, w, hair), &p);
        self.canvas
            .draw_rect(sk::Rect::from_xywh(l, b - hair, w, hair), &p);
        if h > 2.0 * hair {
            self.canvas
                .draw_rect(sk::Rect::from_xywh(l, t + hair, hair, h - 2.0 * hair), &p);
            self.canvas.draw_rect(
                sk::Rect::from_xywh(rr - hair, t + hair, hair, h - 2.0 * hair),
                &p,
            );
        }
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear || is_none(color) {
            return;
        }
        let mut p = self.paint(color, false);
        p.set_style(sk::PaintStyle::Stroke);
        p.set_stroke_width(1.0);
        match style {
            PenStyle::Dash => {
                p.set_path_effect(sk::PathEffect::dash(&[3.0, 1.0], 0.0));
            }
            PenStyle::Dot => {
                p.set_path_effect(sk::PathEffect::dash(&[1.0, 1.0], 0.0));
            }
            _ => {}
        }
        // A horizontal or vertical line is a rectangle of whole device pixels (a 1 dp hairline is always the same
        // number of pixels, whatever the density and scroll position).
        if style == PenStyle::Solid && (from.x == to.x || from.y == to.y) {
            let s = self.scale;
            let hair = platform::hairline_px(s) / s;
            let (ox, oy) = (self.origin.x as f32, self.origin.y as f32);
            let sx = |v: f32| platform::snap(v + ox, s) - ox;
            let sy = |v: f32| platform::snap(v + oy, s) - oy;
            let (x0, x1) = (from.x.min(to.x) as f32, from.x.max(to.x) as f32 + 1.0);
            let (y0, y1) = (from.y.min(to.y) as f32, from.y.max(to.y) as f32 + 1.0);
            let mut fp = self.paint(color, false);
            fp.set_style(sk::PaintStyle::Fill);
            let rect = if from.y == to.y {
                sk::Rect::new(sx(x0), sy(y0), sx(x1), sy(y0) + hair)
            } else {
                sk::Rect::new(sx(x0), sy(y0), sx(x0) + hair, sy(y1))
            };
            self.canvas.draw_rect(rect, &fp);
            return;
        }
        // GDI lines run through pixel centers, and include the last pixel.
        let (dx, dy) = (
            (to.x - from.x).signum() as f32 * 0.5,
            (to.y - from.y).signum() as f32 * 0.5,
        );
        self.canvas.draw_line(
            (from.x as f32 + 0.5, from.y as f32 + 0.5),
            (to.x as f32 + 0.5 + dx, to.y as f32 + 0.5 + dy),
            &p,
        );
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.draw_text_runs(pos, text, font, color, 0);
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        self.draw_text_runs(pos, text, font, color, angle);
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let prev = self.clip.map(|c| c.offset(-self.origin.x, -self.origin.y));
        self.clip = r.map(|r| r.offset(self.origin.x, self.origin.y));
        self.region = None;
        self.apply();
        prev
    }
    fn set_clip_limit(&mut self, limit: Option<Rect>) -> Option<Rect> {
        let prev = std::mem::replace(&mut self.limit, limit);
        self.apply();
        prev
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        let prev = self.origin;
        if prev != origin {
            self.origin = origin;
            self.apply();
        }
        prev
    }
    fn origin(&self) -> Point {
        self.origin
    }
    fn visible_rect(&self) -> Option<Rect> {
        let whole = Rect::new(0, 0, self.extent.cx, self.extent.cy);
        let v = self.effective_clip().map_or(whole, |c| c.intersect(&whole));
        Some(v.offset(-self.origin.x, -self.origin.y))
    }
    fn polyline(&mut self, pts: &[Point], color: Color, style: PenStyle) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], color, style);
        }
    }
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        if pts.len() < 2 || style == PenStyle::Clear || is_none(color) {
            return;
        }
        let mut b = sk::PathBuilder::new();
        b.move_to((pts[0].0 as f32, pts[0].1 as f32));
        for p in &pts[1..] {
            b.line_to((p.0 as f32, p.1 as f32));
        }
        let path = b.detach();
        let mut p = self.paint(color, true);
        p.set_style(sk::PaintStyle::Stroke);
        p.set_stroke_width(1.0);
        match style {
            PenStyle::Dash => {
                p.set_path_effect(sk::PathEffect::dash(&[3.0, 1.0], 0.0));
            }
            PenStyle::Dot => {
                p.set_path_effect(sk::PathEffect::dash(&[1.0, 1.0], 0.0));
            }
            _ => {}
        }
        self.canvas.draw_path(&path, &p);
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 || is_none(color) {
            return;
        }
        let mut b = sk::PathBuilder::new_with_fill_type(sk::PathFillType::EvenOdd);
        b.move_to((pts[0].x as f32, pts[0].y as f32));
        for p in &pts[1..] {
            b.line_to((p.x as f32, p.y as f32));
        }
        b.close();
        let path = b.detach();
        let p = self.paint(color, self.antialias);
        self.canvas.draw_path(&path, &p);
    }
    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        if r.is_empty() || is_none(color) {
            return;
        }
        let p = self.paint(color, true);
        self.canvas.draw_oval(rect_f(r), &p);
    }
    fn ellipse(&mut self, r: Rect, color: Color) {
        if r.is_empty() || is_none(color) {
            return;
        }
        let mut p = self.paint(color, true);
        p.set_style(sk::PaintStyle::Stroke);
        p.set_stroke_width(1.0);
        self.canvas.draw_oval(rect_f(r).with_inset((0.5, 0.5)), &p);
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        if let Some(i) = sk_image(img) {
            let mut p = sk::Paint::default();
            p.set_anti_alias(false);
            self.canvas.draw_image_with_sampling_options(
                &i,
                (pos.x as f32, pos.y as f32),
                sk::SamplingOptions::default(),
                Some(&p),
            );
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
        let Some(i) = sk_image(img) else { return };
        let sampling = match filter {
            ImageFilter::Nearest => {
                sk::SamplingOptions::new(sk::FilterMode::Nearest, sk::MipmapMode::None)
            }
            ImageFilter::Bilinear => {
                sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::None)
            }
            _ => sk::SamplingOptions::new(sk::FilterMode::Linear, sk::MipmapMode::Linear),
        };
        let mut p = sk::Paint::default();
        p.set_anti_alias(true);
        p.set_alpha(opacity);
        self.canvas.draw_image_rect_with_sampling_options(
            &i,
            Some((&rect_f(src), sk::canvas::SrcRectConstraint::Fast)),
            rect_f(dest),
            sampling,
            &p,
        );
    }
    fn fill_path(&mut self, contours: &[Vec<PointF>], color: Color, rule: FillRule) {
        if is_none(color) {
            return;
        }
        let mut b = sk::PathBuilder::new_with_fill_type(match rule {
            FillRule::EvenOdd => sk::PathFillType::EvenOdd,
            FillRule::NonZero => sk::PathFillType::Winding,
        });
        for c in contours {
            let Some(first) = c.first() else { continue };
            b.move_to((first.0 as f32, first.1 as f32));
            for p in &c[1..] {
                b.line_to((p.0 as f32, p.1 as f32));
            }
            b.close();
        }
        let path = b.detach();
        let p = self.paint(color, self.antialias);
        self.canvas.draw_path(&path, &p);
    }
    fn set_antialias(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.antialias, on)
    }
    fn set_clip_region(&mut self, rgn: Option<&Region>) {
        match rgn {
            Some(g) => {
                let mut moved = Region::new();
                for r in g.rects() {
                    moved.union_rect(r.offset(self.origin.x, self.origin.y));
                }
                self.region = Some(moved);
                self.clip = None;
                self.apply();
            }
            None => {
                self.region = None;
                self.clip = None;
                self.apply();
            }
        }
    }
}

impl Drop for SkiaCanvas<'_> {
    fn drop(&mut self) {
        self.canvas.restore_to_count(self.base);
    }
}

/// A CCL image (not premultiplied `0xAARRGGBB`) as a Skia image.
pub fn sk_image(img: &Image) -> Option<sk::Image> {
    if img.width <= 0 || img.height <= 0 || img.pixels.len() < (img.width * img.height) as usize {
        return None;
    }
    let info = sk::ImageInfo::new(
        (img.width, img.height),
        sk::ColorType::BGRA8888,
        sk::AlphaType::Unpremul,
        None,
    );
    let mut bytes = Vec::with_capacity(img.pixels.len() * 4);
    for px in &img.pixels {
        bytes.extend_from_slice(&px.to_le_bytes());
    }
    sk::images::raster_from_data(&info, sk::Data::new_copy(&bytes), img.width as usize * 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        Font {
            size: 12,
            ..Font::default()
        }
    }

    /// A character the default font lacks and another one has.
    fn foreign(m: &SkiaMetrics, f: &SkFont) -> char {
        ['\u{1F469}', '\u{4E2D}', '\u{0905}', '\u{2603}']
            .into_iter()
            .find(|c| !drawable(&f.font, *c) && drawable(&m.fallback_font(*c, f), *c))
            .expect("the tests need an emoji, Chinese or Hindi font")
    }

    #[test]
    fn a_cluster_is_drawn_with_one_font() {
        let m = SkiaMetrics::new(12.0);
        let f = m.get(&font());
        let c = foreign(&m, &f);
        // Two joined by a ZWJ, a variation selector, then plain text.
        let text = format!("a{c}\u{200D}{c}\u{FE0F}b");
        let runs = m.runs(&text, &f);
        let parts: Vec<&str> = runs
            .iter()
            .map(|(t, _)| t.trim_matches(is_joiner))
            .collect();
        assert_eq!(parts.len(), 3, "{runs:?}");
        assert_eq!((parts[0], parts[2]), ("a", "b"));
        assert!(
            parts[1].starts_with(c) && parts[1].ends_with(c),
            "{parts:?}"
        );
        for (t, f) in &runs {
            assert!(t.chars().all(|c| drawable(f, c)), "{t:?} draws a box");
        }
        // A keycap: the digit goes with its mark to the font that has both.
        let keycap = "1\u{FE0F}\u{20E3}";
        let one = m
            .cluster_font(keycap, &f)
            .expect("the tests need an emoji font");
        let runs = m.runs(keycap, &f);
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].1.typeface().unique_id(), one.typeface().unique_id());
        // Text the font has all of is one run, as it was.
        assert_eq!(m.runs("na\u{EF}ve", &f).len(), 1);
    }

    #[test]
    fn text_is_as_wide_as_it_is_drawn() {
        let m = SkiaMetrics::new(12.0);
        let mut underlined = font();
        underlined.style.include(FontStyle::Underline);
        let c = foreign(&m, &m.get(&underlined));
        let text = format!("a{c}\u{200D}{c}\u{FE0F} e\u{301}b");
        let size = m.text_extent(&text, &underlined);
        let mut surface = sk::surfaces::raster_n32_premul((400, 60)).unwrap();
        surface.canvas().clear(sk::Color::WHITE);
        {
            let canvas = surface.canvas();
            let mut sc = SkiaCanvas::new(canvas, &m, Size::new(400, 60), 1.0);
            sc.text_out(Point::new(10, 10), &text, &underlined, Color::Rgb(0, 0, 0));
        }
        // The underline runs from the start of the text to its end.
        let pixels = surface.image_snapshot();
        let pixmap = pixels.peek_pixels().unwrap();
        let inked = |x: i32| (10..60).any(|y| pixmap.get_color((x, y)) != sk::Color::WHITE);
        let right = (0..400).rev().find(|x| inked(*x)).unwrap() + 1;
        assert!(
            (right - 10 - size.cx).abs() <= 1,
            "drawn {} wide, measured {}",
            right - 10,
            size.cx
        );
    }
}
