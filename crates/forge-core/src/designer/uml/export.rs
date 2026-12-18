//! Diagrams as files: SVG (any platform) and PNG (Windows, drawn by GDI
//! like the view).  Both paint the scene through the view's own
//! [`paint_scene`](super::view::paint_scene), so the files look like the
//! screen.

use std::fmt::Write as _;

use ccl::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics};
use ccl::types::*;

use super::scene::Scene;
use super::view::{colors, paint_scene};

/// A canvas that writes SVG elements; text is measured by `metrics`.
pub struct SvgCanvas<'a> {
    pub out: String,
    metrics: &'a dyn TextMetrics,
    origin: Point,
    clip: Option<Rect>,
}

fn rgb(c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => "#000000".into(),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A font's size in CSS pixels (its points at 96 DPI).
fn px(f: &Font) -> f64 {
    let pt = if f.size <= 0 { 9 } else { f.size };
    pt as f64 * 96.0 / 72.0
}

impl<'a> SvgCanvas<'a> {
    pub fn new(metrics: &'a dyn TextMetrics) -> Self {
        SvgCanvas {
            out: String::new(),
            metrics,
            origin: Point::new(0, 0),
            clip: None,
        }
    }
    fn o(&self, p: Point) -> (i32, i32) {
        (p.x + self.origin.x, p.y + self.origin.y)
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
        self.metrics.text_extent(text, font)
    }
}

impl Canvas for SvgCanvas<'_> {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        let (x, y) = self.o(Point::new(r.left, r.top));
        let _ = writeln!(
            self.out,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            r.width().max(0),
            r.height().max(0),
            rgb(color)
        );
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        let (x, y) = self.o(Point::new(r.left, r.top));
        let _ = writeln!(
            self.out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{}\"/>",
            x as f64 + 0.5,
            y as f64 + 0.5,
            (r.width() - 1).max(0),
            (r.height() - 1).max(0),
            rgb(color)
        );
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear {
            return;
        }
        let (a, b) = (self.o(from), self.o(to));
        let _ = writeln!(
            self.out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\"{}/>",
            a.0 as f64 + 0.5,
            a.1 as f64 + 0.5,
            b.0 as f64 + 0.5,
            b.1 as f64 + 0.5,
            rgb(color),
            Self::dash(style)
        );
    }
    fn polyline(&mut self, pts: &[Point], color: Color, style: PenStyle) {
        let p: Vec<String> = pts
            .iter()
            .map(|p| self.o(*p))
            .map(|(x, y)| format!("{},{}", x as f64 + 0.5, y as f64 + 0.5))
            .collect();
        let _ = writeln!(
            self.out,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\"{}/>",
            p.join(" "),
            rgb(color),
            Self::dash(style)
        );
    }
    fn polyline_f(&mut self, pts: &[PointF], color: Color, style: PenStyle) {
        let (ox, oy) = (self.origin.x as f64, self.origin.y as f64);
        let p: Vec<String> = pts
            .iter()
            .map(|(x, y)| format!("{:.2},{:.2}", x + ox, y + oy))
            .collect();
        let _ = writeln!(
            self.out,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\"{}/>",
            p.join(" "),
            rgb(color),
            Self::dash(style)
        );
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        // Smooth shapes (the links diagrams' curves and rounded boxes).
        let (ox, oy) = (self.origin.x as f64, self.origin.y as f64);
        let mut d = String::new();
        for poly in path.iter().filter(|p| p.len() > 2) {
            for (i, (x, y)) in poly.iter().enumerate() {
                let _ = write!(
                    d,
                    "{}{:.2},{:.2} ",
                    if i == 0 { "M" } else { "L" },
                    x + ox,
                    y + oy
                );
            }
            d.push_str("Z ");
        }
        if d.is_empty() {
            return;
        }
        let rule = if rule == FillRule::NonZero {
            "nonzero"
        } else {
            "evenodd"
        };
        let _ = writeln!(
            self.out,
            "<path d=\"{}\" fill=\"{}\" fill-rule=\"{rule}\" shape-rendering=\"geometricPrecision\"/>",
            d.trim_end(),
            rgb(color)
        );
    }
    fn set_antialias(&mut self, _on: bool) -> bool {
        true
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        let p: Vec<String> = pts
            .iter()
            .map(|p| self.o(*p))
            .map(|(x, y)| format!("{},{}", x as f64 + 0.5, y as f64 + 0.5))
            .collect();
        let _ = writeln!(
            self.out,
            "<polygon points=\"{}\" fill=\"{}\"/>",
            p.join(" "),
            rgb(color)
        );
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        let (x, y) = self.o(pos);
        let size = px(font);
        let mut style = String::new();
        if font.style.contains(FontStyle::Bold) {
            style.push_str(" font-weight=\"bold\"");
        }
        if font.style.contains(FontStyle::Italic) {
            style.push_str(" font-style=\"italic\"");
        }
        if font.style.contains(FontStyle::Underline) {
            style.push_str(" text-decoration=\"underline\"");
        }
        let _ = writeln!(
            self.out,
            "<text x=\"{x}\" y=\"{:.1}\" font-size=\"{size:.1}\" fill=\"{}\"{style}>{}</text>",
            y as f64 + size * 1.06,
            rgb(color),
            esc(text)
        );
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        std::mem::replace(&mut self.clip, r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// The margin around an exported diagram.
const MARGIN: i32 = 24;

/// `scene` as an SVG document (at zoom 1).
pub fn to_svg(scene: &Scene, metrics: &dyn TextMetrics) -> String {
    let b = scene.bounds();
    let (w, h) = (b.width() + 2 * MARGIN, b.height() + 2 * MARGIN);
    let mut c = SvgCanvas::new(metrics);
    c.fill_rect(Rect::new(0, 0, w, h), colors::BACK);
    paint_scene(
        &mut c,
        scene,
        1.0,
        Point::new(b.left - MARGIN, b.top - MARGIN),
        &[],
        None,
        Rect::new(0, 0, w, h),
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"Segoe UI, Helvetica, Arial, sans-serif\" shape-rendering=\"crispEdges\">\n{}</svg>\n",
        c.out
    )
}

/// `scene` as PNG bytes, drawn by GDI (at zoom 1, in device pixels).
#[cfg(windows)]
pub fn to_png(scene: &Scene) -> Result<Vec<u8>, String> {
    let b = scene.bounds();
    let (lw, lh) = (b.width() + 2 * MARGIN, b.height() + 2 * MARGIN);
    render_png(lw, lh, None, |c| {
        c.fill_rect(Rect::new(0, 0, lw, lh), colors::BACK);
        paint_scene(
            c,
            scene,
            1.0,
            Point::new(b.left - MARGIN, b.top - MARGIN),
            &[],
            None,
            Rect::new(0, 0, lw, lh),
        );
    })
}

/// A picture `lw` x `lh` logical pixels drawn by `paint` on a GDI canvas
/// at `dpi` (`None`: the screen's), as PNG bytes: what a window at that
/// DPI shows, without a window.
#[cfg(windows)]
pub fn render_png(
    lw: i32,
    lh: i32,
    dpi: Option<i32>,
    paint: impl FnOnce(&mut dyn Canvas),
) -> Result<Vec<u8>, String> {
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;
    let metrics = match dpi {
        Some(d) => GdiMetrics::with_dpi(d),
        None => GdiMetrics::new(),
    };
    let (w, h) = (metrics.dev(lw), metrics.dev(lh));
    if w <= 0 || h <= 0 || (w as i64 * h as i64) > 200_000_000 {
        return Err(format!("the picture would be {w} x {h} pixels"));
    }
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(std::ptr::null_mut(), screen);
        if dc.is_null() {
            return Err("no memory device context".into());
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
            return Err("no bitmap for the picture".into());
        }
        let old = SelectObject(dc, bmp);
        {
            let mut c = GdiCanvas::new(dc, &metrics);
            paint(&mut c);
        }
        GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for p in px.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().map_err(|e| e.to_string())?;
            wr.write_image_data(&rgba).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

#[cfg(not(windows))]
pub fn to_png(_scene: &Scene) -> Result<Vec<u8>, String> {
    Err("PNG export draws with GDI and works on Windows; export SVG here".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::uml::diagram::{DiagramDoc, DiagramKind};
    use crate::model::Model;
    use crate::model::rust::parse_text;
    use ccl::graphics::MonospaceMetrics;

    #[test]
    fn svg_export_draws_the_boxes_and_edges() {
        let f = parse_text(
            "app",
            "pub trait T { fn f(&self); }\npub struct A<X> { b: Box<B>, x: X }\npub struct B;\nimpl<X> T for A<X> { fn f(&self) {} }\n",
        );
        let m = Model::resolve(&[&f]);
        let mut d = DiagramDoc::new(DiagramKind::Class, "app");
        for k in ["app::T", "app::A", "app::B"] {
            d.add(k);
        }
        let metrics = MonospaceMetrics {
            cell: Size::new(7, 15),
        };
        let s = super::super::scene::class_scene(&m, &d, &metrics);
        let svg = to_svg(&s, &metrics);
        assert!(svg.starts_with("<?xml") && svg.trim_end().ends_with("</svg>"));
        assert!(
            svg.contains(">\u{00AB}struct\u{00BB}</text>")
                && svg.contains(">A</text>")
                && svg.contains(">b: Box&lt;B&gt;</text>"),
            "{svg}"
        );
        assert!(
            svg.contains("stroke-dasharray"),
            "the realization is dashed"
        );
        assert!(svg.contains("<polygon"), "arrowheads and diamonds");
    }
}

/// Renders the class diagram files of a project to PNGs beside them, for
/// looking at the drawing at full size: `UML_SAMPLE=<project> cargo test
/// -p final-forge --lib render_sample_diagrams -- --ignored`.
#[cfg(all(test, windows))]
#[test]
#[ignore = "tool: writes PNG pictures of the diagrams of UML_SAMPLE"]
fn render_sample_diagrams() {
    use crate::model::rust::RustFrontend;
    let Ok(root) = std::env::var("UML_SAMPLE") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let files = crate::designer::workspace::project_files(&root);
    let pm = crate::model::ProjectModel::scan(&root, Box::new(RustFrontend), &files);
    let metrics = ccl::widgetsets::win32::canvas::GdiMetrics::new();
    for f in std::fs::read_dir(super::diagram::diagrams_dir(&root))
        .unwrap()
        .flatten()
    {
        let p = f.path();
        if p.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let doc = super::diagram::DiagramDoc::load(&p).unwrap();
        let s = match doc.kind {
            super::diagram::DiagramKind::Class => {
                super::scene::class_scene(&pm.model, &doc, &metrics)
            }
            super::diagram::DiagramKind::Modules => {
                super::scene::module_scene(&pm.model, &doc, &metrics)
            }
            super::diagram::DiagramKind::Calls
            | super::diagram::DiagramKind::Bindings
            | super::diagram::DiagramKind::Erd => continue,
        };
        std::fs::write(p.with_extension("png"), to_png(&s).unwrap()).unwrap();
        std::fs::write(p.with_extension("svg"), to_svg(&s, &metrics)).unwrap();
    }
}
