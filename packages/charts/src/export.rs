//! Export: PNG at any DPI, SVG with text as text, the clipboard, PDF
//! through the print layer.

use std::fmt::Write as _;
use std::path::Path;

use ccl::app::App;
use ccl::bitmap::Bitmap;
use ccl::controls::{Control, PaintInfo};
use ccl::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics};
use ccl::types::*;

use crate::chart::Chart;
use crate::layout::Metrics;

/// A canvas that writes SVG.  Measuring text is left to the canvas the
/// layout would use on screen (`tm`), so what the chart lays out for the
/// screen is what the file shows.
pub struct SvgCanvas<'a> {
    tm: &'a dyn TextMetrics,
    w: i32,
    h: i32,
    body: String,
    defs: String,
    clips: usize,
    clip: Option<Rect>,
    open_group: bool,
    origin: Point,
    /// Font size factor (the export scale).
    fs: f64,
}

fn hex(c: Color) -> String {
    let (r, g, b) = c.to_rgb_default();
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn n(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl<'a> SvgCanvas<'a> {
    pub fn new(tm: &'a dyn TextMetrics, w: i32, h: i32) -> Self {
        SvgCanvas {
            tm,
            w,
            h,
            body: String::new(),
            defs: String::new(),
            clips: 0,
            clip: None,
            open_group: false,
            origin: Point::default(),
            fs: 1.0,
        }
    }
    /// The finished document.
    pub fn finish(mut self) -> String {
        if self.open_group {
            self.body.push_str("</g>\n");
        }
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n<defs>\n{defs}</defs>\n{body}</svg>\n",
            w = self.w,
            h = self.h,
            defs = self.defs,
            body = self.body
        )
    }
    fn pt(&self, p: Point) -> (i32, i32) {
        (p.x + self.origin.x, p.y + self.origin.y)
    }
    fn font_attrs(&self, font: &Font) -> String {
        let px = if font.size == 0 {
            12.0
        } else {
            font.size as f64 * 96.0 / 72.0
        };
        let mut s = format!(
            "font-family=\"{}\" font-size=\"{}\"",
            if font.name == "default" || font.name.is_empty() {
                "Segoe UI, Helvetica, Arial, sans-serif".to_string()
            } else {
                format!("{}, sans-serif", esc(&font.name))
            },
            n(px)
        );
        if font.style.contains(FontStyle::Bold) {
            s.push_str(" font-weight=\"bold\"");
        }
        if font.style.contains(FontStyle::Italic) {
            s.push_str(" font-style=\"italic\"");
        }
        s
    }
    fn dash(style: PenStyle) -> &'static str {
        match style {
            PenStyle::Dash => " stroke-dasharray=\"6 4\"",
            PenStyle::Dot => " stroke-dasharray=\"1 3\"",
            _ => "",
        }
    }
}

impl TextMetrics for SvgCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.tm.text_extent(text, font)
    }
    fn character_cell(&self) -> Option<Size> {
        None
    }
}

impl Canvas for SvgCanvas<'_> {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        let (x, y) = self.pt(Point::new(r.left, r.top));
        let _ = writeln!(
            self.body,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            r.width(),
            r.height(),
            hex(color)
        );
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        let (x, y) = self.pt(Point::new(r.left, r.top));
        let _ = writeln!(
            self.body,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{}\"/>",
            n(x as f64 + 0.5),
            n(y as f64 + 0.5),
            r.width() - 1,
            r.height() - 1,
            hex(color)
        );
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear {
            return;
        }
        let (a, b) = (self.pt(from), self.pt(to));
        let _ = writeln!(
            self.body,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\"{}/>",
            n(a.0 as f64 + 0.5),
            n(a.1 as f64 + 0.5),
            n(b.0 as f64 + 0.5),
            n(b.1 as f64 + 0.5),
            hex(color),
            Self::dash(style)
        );
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        let (x, y) = self.pt(pos);
        let px = if font.size == 0 {
            12.0
        } else {
            font.size as f64 * 96.0 / 72.0
        };
        let _ = writeln!(
            self.body,
            "<text x=\"{x}\" y=\"{}\" {} fill=\"{}\" xml:space=\"preserve\">{}</text>",
            n(y as f64 + px * 0.8),
            self.font_attrs(font),
            hex(color),
            esc(text)
        );
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        let (x, y) = self.pt(pos);
        let px = if font.size == 0 {
            12.0
        } else {
            font.size as f64 * 96.0 / 72.0
        };
        let _ = writeln!(
            self.body,
            "<text transform=\"translate({x} {y}) rotate({})\" x=\"0\" y=\"{}\" {} fill=\"{}\" xml:space=\"preserve\">{}</text>",
            n(-(angle as f64) / 10.0),
            n(px * 0.8),
            self.font_attrs(font),
            hex(color),
            esc(text)
        );
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let old = self.clip;
        if self.open_group {
            self.body.push_str("</g>\n");
            self.open_group = false;
        }
        self.clip = r;
        if let Some(r) = r {
            let (x, y) = self.pt(Point::new(r.left, r.top));
            self.clips += 1;
            let _ = writeln!(
                self.defs,
                "<clipPath id=\"c{}\"><rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\"/></clipPath>",
                self.clips,
                r.width(),
                r.height()
            );
            let _ = writeln!(self.body, "<g clip-path=\"url(#c{})\">", self.clips);
            self.open_group = true;
        }
        old
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        if pts.len() < 2 || style == PenStyle::Clear {
            return;
        }
        let d: Vec<String> = pts
            .iter()
            .map(|p| {
                format!(
                    "{},{}",
                    n(p.0 + self.origin.x as f64),
                    n(p.1 + self.origin.y as f64)
                )
            })
            .collect();
        let _ = writeln!(
            self.body,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\"{}/>",
            d.join(" "),
            hex(color),
            Self::dash(style)
        );
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let d: Vec<String> = pts
            .iter()
            .map(|p| format!("{},{}", p.x + self.origin.x, p.y + self.origin.y))
            .collect();
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" fill=\"{}\"/>",
            d.join(" "),
            hex(color)
        );
    }
    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        let (x, y) = self.pt(Point::new(r.left, r.top));
        let _ = writeln!(
            self.body,
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\"/>",
            n(x as f64 + r.width() as f64 / 2.0),
            n(y as f64 + r.height() as f64 / 2.0),
            n(r.width() as f64 / 2.0),
            n(r.height() as f64 / 2.0),
            hex(color)
        );
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let mut d = String::new();
        for contour in path {
            for (i, p) in contour.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{} {}",
                    if i == 0 { "M" } else { "L" },
                    n(p.0 + self.origin.x as f64),
                    n(p.1 + self.origin.y as f64)
                );
            }
            d.push('Z');
        }
        if d.is_empty() {
            return;
        }
        let _ = writeln!(
            self.body,
            "<path d=\"{d}\" fill=\"{}\" fill-rule=\"{}\"/>",
            hex(color),
            if rule == FillRule::EvenOdd {
                "evenodd"
            } else {
                "nonzero"
            }
        );
    }
    fn set_antialias(&mut self, _on: bool) -> bool {
        true
    }
}

impl Chart {
    /// The chart as an image `dpi` dots per inch (96: as on screen) in
    /// `w` x `h` logical pixels (the control's size when 0).
    pub fn render_image(&self, w: i32, h: i32, dpi: u32, font: &Font) -> ccl::graphics::Image {
        let k = (dpi.max(24) as f64 / 96.0).max(0.25);
        let (w, h) = (
            if w > 0 { w } else { self.ctl.width() },
            if h > 0 { h } else { self.ctl.height() },
        );
        let (pw, ph) = (
            ((w as f64) * k).round() as i32,
            ((h as f64) * k).round() as i32,
        );
        let back = self.export_background();
        let mut bm = Bitmap::filled(pw.max(1), ph.max(1), back);
        {
            let mut c = bm.canvas();
            self.render(&mut c, pw, ph, Metrics { s: k, fs: k }, font, back, false);
        }
        bm.image
    }
    fn export_background(&self) -> Color {
        let b = self.ctl.color;
        let (r, g, bl) = b.to_rgb_default();
        Color::Rgb(r, g, bl)
    }
    /// The chart as PNG bytes.
    pub fn png_bytes(&self, w: i32, h: i32, dpi: u32) -> Vec<u8> {
        self.render_image(w, h, dpi, &self.ctl.font).save_png()
    }
    /// Writes a PNG file (`dpi` 96: screen size, 300: print).
    pub fn save_png(&self, path: impl AsRef<Path>, dpi: u32) -> Result<(), String> {
        std::fs::write(path, self.png_bytes(0, 0, dpi)).map_err(|e| e.to_string())
    }
    /// The chart as an SVG document, text as text.  `tm` measures the text
    /// (`app.metrics()`).
    pub fn svg(&self, tm: &dyn TextMetrics, w: i32, h: i32) -> String {
        let (w, h) = (
            if w > 0 { w } else { self.ctl.width() },
            if h > 0 { h } else { self.ctl.height() },
        );
        let mut c = SvgCanvas::new(tm, w, h);
        c.fs = 1.0;
        let back = self.export_background();
        self.render(
            &mut c,
            w,
            h,
            Metrics { s: 1.0, fs: 1.0 },
            &self.ctl.font,
            back,
            false,
        );
        c.finish()
    }
    pub fn save_svg(&self, app: &App, path: impl AsRef<Path>) -> Result<(), String> {
        std::fs::write(path, self.svg(app.metrics(), 0, 0)).map_err(|e| e.to_string())
    }
    /// Puts the chart on the clipboard as a PNG (twice the screen
    /// resolution), as SVG, and its data as text.
    pub fn copy_image_to_clipboard(&self, app: &mut App) {
        let png = self.png_bytes(0, 0, 192);
        let svg = self.svg(app.metrics(), 0, 0);
        let text = self.data_text();
        app.set_clipboard_data(&[
            ("image/png", &png),
            ("image/svg+xml", svg.as_bytes()),
            (ccl::clipboard::TEXT, text.as_bytes()),
        ]);
    }
    /// Prints the chart to a PDF file through the print layer (vector, text as text).
    pub fn save_pdf(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref().to_path_buf();
        ccl::printers::printer(|p| {
            p.title = "Chart".into();
            p.begin_doc();
        });
        ccl::printers::printer(|p| {
            let info = PaintInfo {
                color: Color::WHITE,
                font: self.ctl.font.clone(),
                enabled: true,
                focused: false,
                client: Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            };
            let c = p.canvas();
            c.set_origin(Point::new(48, 48));
            self.paint(c, &info);
        });
        ccl::printers::printer(|p| {
            p.set_output_file(Some(path));
            p.end_doc()
        })
    }
}
