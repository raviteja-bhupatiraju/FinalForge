//! The graph as a file: SVG (any platform; the text is measured by the
//! metrics it is given) and PNG (drawn by CCL's bitmap canvas, whose text is
//! the platform's).  Both paint the scene through [`scene::paint`], the
//! way the control does, so a file looks like the window.

use std::fmt::Write as _;

use crate::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics};
use crate::types::*;

use super::model::*;
use super::scene::{self, Dims, PaintOpts, Palette, Scene};

/// The margin round an exported graph.
const MARGIN: i32 = 24;

/// A canvas that writes SVG elements; text is measured by `metrics`.
pub struct SvgCanvas<'a> {
    pub out: String,
    metrics: &'a dyn TextMetrics,
    origin: Point,
    clip: Option<Rect>,
    clips: usize,
    in_clip: bool,
}

fn rgb(c: Color) -> String {
    let (r, g, b) = c.to_rgb_default();
    format!("#{r:02x}{g:02x}{b:02x}")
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
            clips: 0,
            in_clip: false,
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
    /// Ends the open clip group; the SVG is complete after this.
    pub fn finish(&mut self) {
        if self.in_clip {
            self.out.push_str("</g>\n");
            self.in_clip = false;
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
            "<path d=\"{}\" fill=\"{}\" fill-rule=\"{rule}\"/>",
            d.trim_end(),
            rgb(color)
        );
    }
    fn set_antialias(&mut self, _on: bool) -> bool {
        true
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
        let family = if font.name.is_empty() || font.name == "default" {
            "Segoe UI, Helvetica, Arial, sans-serif".to_string()
        } else {
            esc(&font.name)
        };
        let _ = writeln!(
            self.out,
            "<text x=\"{x}\" y=\"{:.1}\" font-family=\"{family}\" font-size=\"{size:.1}\" fill=\"{}\"{style}>{}</text>",
            y as f64 + size * 1.06,
            rgb(color),
            esc(text)
        );
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        if self.in_clip {
            self.out.push_str("</g>\n");
            self.in_clip = false;
        }
        if let Some(r) = r {
            self.clips += 1;
            let _ = writeln!(
                self.out,
                "<clipPath id=\"c{0}\"><rect x=\"{1}\" y=\"{2}\" width=\"{3}\" height=\"{4}\"/></clipPath><g clip-path=\"url(#c{0})\">",
                self.clips,
                r.left,
                r.top,
                r.width().max(0),
                r.height().max(0)
            );
            self.in_clip = true;
        }
        std::mem::replace(&mut self.clip, r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// What an export draws: the graph and how.
pub struct ExportSource<'a> {
    pub nodes: &'a [&'a GraphNode],
    pub edges: &'a [&'a GraphEdge],
    pub scene: &'a Scene,
    pub font: &'a Font,
    pub palette: Palette,
}

fn extent(scene: &Scene) -> Rect {
    scene.bounds().unwrap_or(Rect::new(0, 0, 0, 0))
}

fn paint_all(c: &mut dyn Canvas, s: &ExportSource, zoom: f64, w: i32, h: i32, b: Rect) {
    let dims = Dims::new(c, s.font);
    let o = PaintOpts {
        zoom,
        pan: (
            (MARGIN - b.left) as f64 * zoom,
            (MARGIN - b.top) as f64 * zoom,
        ),
        palette: s.palette,
        selected: &[],
        selected_edge: None,
        hot_node: None,
        hot_edge: None,
        area: Rect::new(0, 0, w, h),
        background: true,
        grid: 0,
    };
    scene::paint(c, s.nodes, s.edges, s.scene, &dims, s.font, &o);
}

/// The graph as an SVG document at its own size; `metrics` measures the text
/// (the scene was built by the same).
pub fn to_svg(s: &ExportSource, metrics: &dyn TextMetrics) -> String {
    let b = extent(s.scene);
    let (w, h) = (b.width() + 2 * MARGIN, b.height() + 2 * MARGIN);
    let mut c = SvgCanvas::new(metrics);
    paint_all(&mut c, s, 1.0, w, h, b);
    c.finish();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n{}</svg>\n",
        c.out
    )
}

/// The graph as PNG bytes, drawn at `scale` times its size (2: crisp on a
/// high DPI screen).  The boxes are measured by the bitmap canvas's own
/// text metrics, so it builds the scene itself from the nodes and edges.
pub fn to_png(
    nodes: &[&GraphNode],
    edges: &[&GraphEdge],
    font: &Font,
    routing: GraphRouting,
    palette: Palette,
    scale: f64,
) -> Result<Vec<u8>, String> {
    let scale = scale.clamp(0.25, 8.0);
    // Measure with a small bitmap first: the text metrics are the canvas's.
    let mut probe = crate::graphics::Image::new(1, 1);
    let scn = {
        let c = crate::bitmap::BitmapCanvas::new(&mut probe);
        scene::build(nodes, edges, &c, font, routing, &|_| (0, 0))
    };
    let b = extent(&scn);
    let (w, h) = (
        ((b.width() + 2 * MARGIN) as f64 * scale).ceil() as i32,
        ((b.height() + 2 * MARGIN) as f64 * scale).ceil() as i32,
    );
    if w <= 0 || h <= 0 || (w as i64 * h as i64) > 200_000_000 {
        return Err(format!("the picture would be {w} x {h} pixels"));
    }
    let mut img = crate::graphics::Image::filled(w, h, crate::bitmap::argb(palette.back));
    {
        let mut c = crate::bitmap::BitmapCanvas::new(&mut img);
        let src = ExportSource {
            nodes,
            edges,
            scene: &scn,
            font,
            palette,
        };
        paint_all(&mut c, &src, scale, w, h, b);
    }
    crate::picture::encode(&img, crate::picture::ImageFormat::Png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::MonospaceMetrics;

    fn graph() -> (Vec<GraphNode>, Vec<GraphEdge>) {
        let a = GraphNode::new("a", "Shape")
            .at(0, 0)
            .with_row(GraphRow::new("area() -> f64"));
        let b = GraphNode::new("b", "Circle <T>")
            .at(0, 140)
            .with_row(GraphRow::new("r: f64"));
        (
            vec![a, b],
            vec![
                GraphEdge::new("b", "a", GraphEdgeKind::Realization).with_label("impl"),
                GraphEdge::new("a", "b", GraphEdgeKind::Composition),
            ],
        )
    }

    #[test]
    fn svg_has_the_boxes_the_edges_and_escaped_text() {
        let (nodes, edges) = graph();
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let e: Vec<&GraphEdge> = edges.iter().collect();
        let m = MonospaceMetrics {
            cell: Size::new(7, 15),
        };
        let font = Font::default();
        let sc = scene::build(&n, &e, &m, &font, GraphRouting::Orthogonal, &|_| (0, 0));
        let svg = to_svg(
            &ExportSource {
                nodes: &n,
                edges: &e,
                scene: &sc,
                font: &font,
                palette: Palette::light(),
            },
            &m,
        );
        assert!(
            svg.starts_with("<?xml") && svg.trim_end().ends_with("</svg>"),
            "{svg}"
        );
        assert!(
            svg.contains(">Shape</text>")
                && svg.contains(">Circle &lt;T&gt;</text>")
                && svg.contains(">area() -&gt; f64</text>"),
            "{svg}"
        );
        assert!(svg.contains("font-weight=\"bold\""));
        assert!(
            svg.contains("stroke-dasharray"),
            "the realization is dashed"
        );
        assert!(
            svg.contains("<polyline") && svg.contains("<path"),
            "lines and heads"
        );
        assert!(
            svg.contains("<clipPath"),
            "the rows are clipped to their box"
        );
        assert_eq!(
            svg.matches("<g clip-path").count(),
            svg.matches("</g>").count(),
            "groups are closed"
        );
        // The viewBox covers the graph and its margin.
        let b = sc.bounds().unwrap();
        assert!(svg.contains(&format!("width=\"{}\"", b.width() + 2 * MARGIN)));
    }

    #[test]
    fn png_is_a_png_of_the_right_size() {
        let (nodes, edges) = graph();
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let e: Vec<&GraphEdge> = edges.iter().collect();
        let bytes = to_png(
            &n,
            &e,
            &Font::default(),
            GraphRouting::Orthogonal,
            Palette::light(),
            1.0,
        )
        .unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let double = to_png(
            &n,
            &e,
            &Font::default(),
            GraphRouting::Orthogonal,
            Palette::light(),
            2.0,
        )
        .unwrap();
        let wh = |b: &[u8]| {
            (
                u32::from_be_bytes(b[16..20].try_into().unwrap()),
                u32::from_be_bytes(b[20..24].try_into().unwrap()),
            )
        };
        let (w1, h1) = wh(&bytes);
        let (w2, h2) = wh(&double);
        assert!(w1 > 48 && h1 > 48);
        assert!(
            (w2 as i64 - 2 * w1 as i64).abs() <= 2 && (h2 as i64 - 2 * h1 as i64).abs() <= 2,
            "{w1}x{h1} {w2}x{h2}"
        );
    }

    #[test]
    fn an_empty_graph_exports_a_blank_page() {
        let m = MonospaceMetrics {
            cell: Size::new(7, 15),
        };
        let font = Font::default();
        let sc = scene::build(&[], &[], &m, &font, GraphRouting::Orthogonal, &|_| (0, 0));
        let svg = to_svg(
            &ExportSource {
                nodes: &[],
                edges: &[],
                scene: &sc,
                font: &font,
                palette: Palette::light(),
            },
            &m,
        );
        assert!(svg.contains("width=\"48\""));
    }
}
