//! The graph as it is drawn: the boxes' rectangles, the edges' routes, and
//! the painting of both on any [`Canvas`] (the screen, a bitmap, an SVG
//! file), at any zoom.  The control and the exports share it, so that a
//! file looks like the window.

use std::collections::HashMap;

use crate::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics};
use crate::types::*;

use super::layout::{GROUP_PAD, GROUP_TITLE};
use super::model::*;
use super::route;

// ---------------------------------------------------------------------------
// Measures
// ---------------------------------------------------------------------------

/// The text measures a box's rows are laid out by (at zoom 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dims {
    /// A line of text.
    pub th: i32,
    /// A row.
    pub row: i32,
    /// Space left and right of the text.
    pub pad: i32,
    /// The size of a cell on a character grid (everything is then a whole number of cells).
    pub cell: Option<Size>,
}

/// A rule between rows.
const RULE_H: i32 = 7;

impl Dims {
    pub fn new(m: &dyn TextMetrics, font: &Font) -> Dims {
        if let Some(cell) = m.character_cell().filter(|_| m.whole_cells()) {
            return Dims {
                th: cell.cy,
                row: cell.cy,
                pad: cell.cx,
                cell: Some(cell),
            };
        }
        let th = m.text_height(font).max(6);
        Dims {
            th,
            row: th + 4,
            pad: 8,
            cell: None,
        }
    }
    fn banded(node: &GraphNode) -> bool {
        node.header_color != Color::DEFAULT || !node.subtitle.is_empty()
    }
    /// The height of the title part.
    pub fn header(&self, node: &GraphNode) -> i32 {
        let lines = if node.subtitle.is_empty() { 1 } else { 2 };
        if self.cell.is_some() {
            // The border's row, then the title.
            return (lines + 1) * self.th;
        }
        if Self::banded(node) {
            lines * self.th + 8
        } else {
            self.th + 6
        }
    }
    pub fn row_height(&self, row: &GraphRow) -> i32 {
        if row.separator {
            if self.cell.is_some() { self.th } else { RULE_H }
        } else {
            self.row
        }
    }
    /// The top of row `i` below the top of the node.
    pub fn row_top(&self, node: &GraphNode, i: usize) -> i32 {
        self.header(node)
            + node
                .rows
                .iter()
                .take(i)
                .map(|r| self.row_height(r))
                .sum::<i32>()
    }
    /// The size of `node`: its own where set, else what its text needs.
    pub fn size(&self, node: &GraphNode, m: &dyn TextMetrics, font: &Font) -> Size {
        if node.fixed_size() {
            return Size::new(node.width, node.height);
        }
        let mut bold = font.clone();
        bold.style.include(FontStyle::Bold);
        let w = if node.width > 0 {
            node.width
        } else {
            let mut w = m.text_width(node.label(), &bold) + 2 * self.pad;
            if !node.badge.is_empty() {
                w += m.text_width(&node.badge, &bold) + 12;
            }
            w = w.max(m.text_width(&node.subtitle, font) + 2 * self.pad);
            for r in &node.rows {
                let detail = if r.detail.is_empty() {
                    0
                } else {
                    m.text_width(&r.detail, font) + 16
                };
                w = w.max(m.text_width(&r.text, font) + detail + 2 * self.pad);
            }
            match self.cell {
                Some(c) => (w.max(6 * c.cx) + c.cx - 1) / c.cx * c.cx,
                None => w.max(60),
            }
        };
        let h = if node.height > 0 {
            node.height
        } else if let Some(c) = self.cell {
            self.row_top(node, node.rows.len()) + c.cy
        } else {
            self.row_top(node, node.rows.len()) + if node.rows.is_empty() { 0 } else { 4 }
        };
        Size::new(w, h)
    }
}

// ---------------------------------------------------------------------------
// The scene
// ---------------------------------------------------------------------------

/// An edge's path.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub from: usize,
    pub to: usize,
    pub pts: Vec<PointF>,
}

/// Where everything is, in graph coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// Each node's rectangle (`None`: hidden).
    pub rects: Vec<Option<Rect>>,
    /// Each edge's route (`None`: an end is missing or hidden).
    pub routes: Vec<Option<Route>>,
    /// The frame of each group (name, rectangle), in node order of first
    /// appearance.
    pub groups: Vec<(String, Rect)>,
}

impl Scene {
    /// Everything: boxes, group frames and routes.
    pub fn bounds(&self) -> Option<Rect> {
        let mut all: Vec<Rect> = self.rects.iter().flatten().copied().collect();
        all.extend(self.groups.iter().map(|g| g.1));
        all.extend(self.routes.iter().flatten().map(|r| route::bounds(&r.pts)));
        let first = *all.first()?;
        Some(all.iter().fold(first, |a, b| {
            Rect::new(
                a.left.min(b.left),
                a.top.min(b.top),
                a.right.max(b.right),
                a.bottom.max(b.bottom),
            )
        }))
    }
    /// Only the boxes.
    pub fn node_bounds(&self) -> Option<Rect> {
        let mut it = self.rects.iter().flatten();
        let first = *it.next()?;
        Some(it.fold(first, |a, b| {
            Rect::new(
                a.left.min(b.left),
                a.top.min(b.top),
                a.right.max(b.right),
                a.bottom.max(b.bottom),
            )
        }))
    }
}

/// Builds the scene.  `offset(i)` moves node `i` (a drag in progress).
pub fn build(
    nodes: &[&GraphNode],
    edges: &[&GraphEdge],
    m: &dyn TextMetrics,
    font: &Font,
    routing: GraphRouting,
    offset: &dyn Fn(usize) -> (i32, i32),
) -> Scene {
    let dims = Dims::new(m, font);
    let rects: Vec<Option<Rect>> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if !n.visible {
                return None;
            }
            let s = dims.size(n, m, font);
            let (dx, dy) = offset(i);
            Some(Rect::bounds(n.x + dx, n.y + dy, s.cx, s.cy))
        })
        .collect();
    let mut ids: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        if !n.id.is_empty() {
            ids.entry(n.id.as_str()).or_insert(i);
        }
    }
    let obstacles: Vec<Rect> = rects.iter().flatten().copied().collect();
    let routes = edges
        .iter()
        .map(|e| {
            let a = *ids.get(e.from.as_str())?;
            let b = *ids.get(e.to.as_str())?;
            let (ra, rb) = (rects[a]?, rects[b]?);
            let pts = if a == b {
                route::self_loop(ra, 24)
            } else {
                let row_y = |n: &GraphNode, r: Rect, port: &str| {
                    n.port_row(port)
                        .map(|i| r.top + dims.row_top(n, i) + dims.row_height(&n.rows[i]) / 2)
                };
                let (x, y) = route::anchors(
                    ra,
                    rb,
                    row_y(nodes[a], ra, &e.from_port),
                    row_y(nodes[b], rb, &e.to_port),
                );
                match routing {
                    GraphRouting::Orthogonal => route::orthogonal(x, y, &obstacles, 14),
                    GraphRouting::Straight => route::straight(x, y),
                    GraphRouting::Curved => route::curved(x, y),
                }
            };
            Some(Route {
                from: a,
                to: b,
                pts,
            })
        })
        .collect();
    let mut groups: Vec<(String, Rect)> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let (Some(r), false) = (rects[i], n.group.is_empty()) else {
            continue;
        };
        match groups.iter_mut().find(|g| g.0 == n.group) {
            Some(g) => {
                g.1 = Rect::new(
                    g.1.left.min(r.left),
                    g.1.top.min(r.top),
                    g.1.right.max(r.right),
                    g.1.bottom.max(r.bottom),
                )
            }
            None => groups.push((n.group.clone(), r)),
        }
    }
    for g in &mut groups {
        g.1 = Rect::new(
            g.1.left - GROUP_PAD,
            g.1.top - GROUP_PAD - GROUP_TITLE,
            g.1.right + GROUP_PAD,
            g.1.bottom + GROUP_PAD,
        );
    }
    Scene {
        rects,
        routes,
        groups,
    }
}

// ---------------------------------------------------------------------------
// Hit testing (graph coordinates)
// ---------------------------------------------------------------------------

/// The topmost (last) node at a point.
pub fn node_at(scene: &Scene, x: f64, y: f64) -> Option<usize> {
    let (px, py) = (x.floor() as i32, y.floor() as i32);
    scene
        .rects
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| {
            r.is_some_and(|r| px >= r.left && px < r.right && py >= r.top && py < r.bottom)
        })
        .map(|(i, _)| i)
}

/// The row of node `i` at graph y.
pub fn row_at(scene: &Scene, nodes: &[&GraphNode], dims: &Dims, i: usize, y: f64) -> Option<usize> {
    let r = scene.rects.get(i).copied().flatten()?;
    let n = nodes.get(i)?;
    let rel = y.floor() as i32 - r.top;
    (0..n.rows.len()).find(|k| {
        let top = dims.row_top(n, *k);
        rel >= top && rel < top + dims.row_height(&n.rows[*k])
    })
}

/// The edge nearest a point, within `tol` graph units.
pub fn edge_at(scene: &Scene, x: f64, y: f64, tol: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, r) in scene.routes.iter().enumerate() {
        let Some(r) = r else { continue };
        let b = route::bounds(&r.pts).inflate(tol.ceil() as i32 + 1, tol.ceil() as i32 + 1);
        if (x as i32) < b.left
            || (x as i32) > b.right
            || (y as i32) < b.top
            || (y as i32) > b.bottom
        {
            continue;
        }
        let d = route::distance(&r.pts, (x, y));
        if d <= tol && best.is_none_or(|b| d < b.0) {
            best = Some((d, i));
        }
    }
    best.map(|b| b.1)
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

/// The colors of a graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub back: Color,
    pub card: Color,
    pub border: Color,
    pub text: Color,
    pub dim: Color,
    pub line: Color,
    pub accent: Color,
    pub grid: Color,
    pub group_back: Color,
}

impl Palette {
    /// The style's: light, dark or high contrast.
    pub fn themed() -> Palette {
        use crate::graphics::themed_color as t;
        let (w, wt) = (Color::WINDOW, Color::WINDOW_TEXT);
        let hc = crate::visuals::hc();
        Palette {
            back: t(Color::Rgb(246, 246, 243), w, wt, 0.03),
            card: t(Color::Rgb(255, 255, 255), w, wt, 0.07),
            border: t(Color::Rgb(150, 150, 146), w, wt, 0.45),
            text: wt,
            dim: if hc {
                wt
            } else {
                t(Color::Rgb(105, 105, 100), w, wt, 0.62)
            },
            line: t(Color::Rgb(130, 130, 130), w, wt, 0.55),
            accent: if hc { Color::HIGHLIGHT } else { Color::ACCENT },
            grid: t(Color::Rgb(232, 232, 228), w, wt, 0.1),
            group_back: t(Color::Rgb(238, 240, 244), w, wt, 0.05),
        }
    }
    /// Fixed light colors, for files.
    pub fn light() -> Palette {
        Palette {
            back: Color::Rgb(255, 255, 255),
            card: Color::Rgb(255, 255, 255),
            border: Color::Rgb(150, 150, 146),
            text: Color::Rgb(30, 30, 30),
            dim: Color::Rgb(105, 105, 100),
            line: Color::Rgb(110, 110, 110),
            accent: Color::Rgb(30, 90, 220),
            grid: Color::Rgb(232, 232, 228),
            group_back: Color::Rgb(238, 240, 244),
        }
    }
}

/// How to draw: the view, what is selected, where to.
pub struct PaintOpts<'a> {
    /// Screen = graph * zoom + pan.
    pub zoom: f64,
    pub pan: (f64, f64),
    pub palette: Palette,
    pub selected: &'a [usize],
    pub selected_edge: Option<usize>,
    pub hot_node: Option<usize>,
    pub hot_edge: Option<usize>,
    /// The part of the canvas to draw (boxes outside it are skipped).
    pub area: Rect,
    /// Fill `area` with the background (else the caller did).
    pub background: bool,
    /// Dots every this many graph units (0: none).
    pub grid: i32,
}

fn luma(c: Color) -> u32 {
    let (r, g, b) = c.to_rgb_default();
    (299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000
}

/// Black or white text for a background.
fn contrast(back: Color) -> Color {
    if luma(back) > 140 {
        Color::Rgb(30, 30, 30)
    } else {
        Color::WHITE
    }
}

fn scaled_font(font: &Font, zoom: f64) -> Font {
    let base = if font.size <= 0 { 9 } else { font.size };
    let mut f = font.clone();
    f.size = ((base as f64 * zoom).round() as i32).max(1);
    f
}

fn to_screen(o: &PaintOpts, r: Rect) -> Rect {
    let f = |v: i32, p: f64| (v as f64 * o.zoom + p).round() as i32;
    Rect::new(
        f(r.left, o.pan.0),
        f(r.top, o.pan.1),
        f(r.right, o.pan.0),
        f(r.bottom, o.pan.1),
    )
}

fn pt(o: &PaintOpts, p: PointF) -> PointF {
    (p.0 * o.zoom + o.pan.0, p.1 * o.zoom + o.pan.1)
}

/// The size in points below which text is not drawn.
const TINY: i32 = 5;

pub fn paint(
    c: &mut dyn Canvas,
    nodes: &[&GraphNode],
    edges: &[&GraphEdge],
    scene: &Scene,
    dims: &Dims,
    font: &Font,
    o: &PaintOpts,
) {
    let pal = &o.palette;
    if o.background {
        c.fill_rect(o.area, pal.back);
    }
    if o.grid > 0 && !c.whole_cells() {
        let step = (o.grid as f64 * o.zoom).round() as i32;
        if step >= 6 {
            // Dots on the graph's multiples, so that they move with the pan.
            let first = |pan: f64, from: i32| {
                from + (pan - from as f64).rem_euclid(step as f64).round() as i32
            };
            let (x0, y0) = (first(o.pan.0, o.area.left), first(o.pan.1, o.area.top));
            let mut y = y0;
            while y < o.area.bottom {
                let mut x = x0;
                while x < o.area.right {
                    c.fill_rect(Rect::bounds(x, y, 1, 1), pal.grid);
                    x += step;
                }
                y += step;
            }
        }
    }
    let normal = scaled_font(font, o.zoom);
    let mut bold = normal.clone();
    bold.style.include(FontStyle::Bold);
    let tiny = normal.size < TINY;
    let fonts = NodeFonts {
        normal: &normal,
        bold: &bold,
        tiny,
    };

    // Group frames.
    for (name, r) in &scene.groups {
        let s = to_screen(o, *r);
        if s.right < o.area.left
            || s.left > o.area.right
            || s.bottom < o.area.top
            || s.top > o.area.bottom
        {
            continue;
        }
        c.fill_rect(s, pal.group_back);
        c.frame_rect(s, pal.border);
        if !tiny {
            let title = Rect::new(
                s.left + 6,
                s.top,
                s.right - 4,
                s.top + (GROUP_TITLE as f64 * o.zoom).round() as i32,
            );
            c.text_rect(
                title,
                name,
                &bold,
                pal.dim,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
    }

    // Edges under the boxes.
    let aa = c.set_antialias(true);
    for (i, r) in scene.routes.iter().enumerate() {
        let (Some(r), Some(e)) = (r, edges.get(i)) else {
            continue;
        };
        let pts: Vec<PointF> = r.pts.iter().map(|p| pt(o, *p)).collect();
        let b = route::bounds(&pts).inflate(24, 24);
        if b.right < o.area.left
            || b.left > o.area.right
            || b.bottom < o.area.top
            || b.top > o.area.bottom
        {
            continue;
        }
        paint_edge(c, e, &pts, o, i, &normal, tiny);
    }
    c.set_antialias(aa);

    // Boxes.
    for (i, n) in nodes.iter().enumerate() {
        let Some(r) = scene.rects.get(i).copied().flatten() else {
            continue;
        };
        let s = to_screen(o, r);
        if s.right < o.area.left
            || s.left > o.area.right
            || s.bottom < o.area.top
            || s.top > o.area.bottom
        {
            continue;
        }
        paint_node(c, n, s, dims, o, &fonts, i);
    }
}

/// The zoomed fonts of the boxes; `tiny`: too small to read, so no text.
struct NodeFonts<'f> {
    normal: &'f Font,
    bold: &'f Font,
    tiny: bool,
}

fn paint_node(
    c: &mut dyn Canvas,
    n: &GraphNode,
    s: Rect,
    dims: &Dims,
    o: &PaintOpts,
    fonts: &NodeFonts,
    index: usize,
) {
    let NodeFonts { normal, bold, tiny } = *fonts;
    let (selected, hot) = (o.selected.contains(&index), o.hot_node == Some(index));
    let pal = &o.palette;
    let z = o.zoom;
    let fill = if n.fill == Color::DEFAULT {
        pal.card
    } else {
        n.fill
    };
    let text = if n.text_color != Color::DEFAULT {
        n.text_color
    } else if n.fill != Color::DEFAULT {
        contrast(fill)
    } else {
        pal.text
    };
    let dim = if n.fill != Color::DEFAULT {
        crate::graphics::blend_colors(text, fill, 0.4)
    } else {
        pal.dim
    };
    c.fill_rect(s, fill);
    let header_h = (dims.header(n) as f64 * z).round() as i32;
    let banded = n.header_color != Color::DEFAULT || !n.subtitle.is_empty();
    let head_text = if n.header_color != Color::DEFAULT {
        contrast(n.header_color)
    } else {
        text
    };
    if banded {
        let band = if n.header_color == Color::DEFAULT {
            crate::graphics::blend_colors(fill, pal.border, 0.18)
        } else {
            n.header_color
        };
        c.fill_rect(
            Rect::new(s.left, s.top, s.right, (s.top + header_h).min(s.bottom)),
            band,
        );
    }
    let border = if selected {
        pal.accent
    } else if hot {
        crate::graphics::blend_colors(n.border_or(pal.border), pal.accent, 0.5)
    } else {
        n.border_or(pal.border)
    };
    // A thin line is a cell's width on a grid: stronger than a pixel border.
    let border = if dims.cell.is_some() && !selected {
        crate::graphics::blend_colors(border, text, 0.35)
    } else {
        border
    };
    if dims.cell.is_none() || selected || hot {
        c.frame_rect(s, border);
    }
    if selected && dims.cell.is_none() {
        c.frame_rect(s.inflate(-1, -1), border);
    }
    if tiny {
        return;
    }
    let state = crate::graphics::save_state(c);
    crate::graphics::intersect_clip_rect(c, s);
    let pad = (dims.pad as f64 * z).round() as i32;
    let badge_w = if n.badge.is_empty() {
        0
    } else {
        c.text_width(&n.badge, bold) + (8.0 * z).round() as i32
    };
    // Title (and subtitle) in the header.
    let line_h = (dims.th as f64 * z).round() as i32;
    let mut y = s.top
        + if dims.cell.is_some() {
            dims.th
        } else if banded {
            (4.0 * z).round() as i32
        } else {
            (3.0 * z).round() as i32
        };
    if !n.subtitle.is_empty() {
        c.text_out(
            Point::new(s.left + pad, y),
            &n.subtitle,
            normal,
            if n.header_color != Color::DEFAULT {
                head_text
            } else {
                dim
            },
        );
        y += line_h;
    }
    let title = fit_text(c, n.label(), bold, (s.width() - 2 * pad - badge_w).max(8));
    c.text_out(Point::new(s.left + pad, y), &title, bold, head_text);
    if banded && !n.rows.is_empty() && dims.cell.is_none() {
        c.fill_rect(
            Rect::new(s.left, s.top + header_h - 1, s.right, s.top + header_h),
            border,
        );
    }
    // Rows.
    let mut italic = normal.clone();
    italic.style.include(FontStyle::Italic);
    let mut bold_italic = bold.clone();
    bold_italic.style.include(FontStyle::Italic);
    for (k, row) in n.rows.iter().enumerate() {
        let top = s.top + (dims.row_top(n, k) as f64 * z).round() as i32;
        let h = (dims.row_height(row) as f64 * z).round() as i32;
        if top > s.bottom {
            break;
        }
        if row.separator {
            c.fill_rect(
                Rect::new(s.left, top + h / 2, s.right, top + h / 2 + 1),
                border,
            );
            continue;
        }
        let f = match (row.bold, row.italic) {
            (true, true) => &bold_italic,
            (true, false) => bold,
            (false, true) => &italic,
            _ => normal,
        };
        let color = if row.dim { dim } else { text };
        let mut right = s.right - pad;
        if !row.detail.is_empty() {
            let dw = c.text_width(&row.detail, normal);
            c.text_out(
                Point::new((right - dw).max(s.left + pad), top + (h - line_h) / 2),
                &row.detail,
                normal,
                dim,
            );
            right -= dw + (10.0 * z).round() as i32;
        }
        let t = fit_text(c, &row.text, f, (right - s.left - pad).max(8));
        c.text_out(
            Point::new(s.left + pad, top + (h - line_h) / 2),
            &t,
            f,
            color,
        );
    }
    crate::graphics::restore_state(c, state);
    // The badge, over the corner.
    if !n.badge.is_empty() {
        let bh = ((dims.th + 2) as f64 * z).round() as i32;
        let b = Rect::bounds(
            s.right - badge_w - (4.0 * z).round() as i32,
            s.top + (3.0 * z).round() as i32,
            badge_w,
            bh,
        );
        let back = if n.badge_color == Color::DEFAULT {
            Color::Rgb(200, 40, 40)
        } else {
            n.badge_color
        };
        c.fill_rect(b, back);
        c.text_rect(
            b,
            &n.badge,
            bold,
            contrast(back),
            Alignment::Center,
            TextLayout::Center,
        );
    }
}

impl GraphNode {
    fn border_or(&self, default: Color) -> Color {
        if self.border == Color::DEFAULT {
            default
        } else {
            self.border
        }
    }
}

/// `text` cut with an ellipsis to fit `width`.
fn fit_text(c: &dyn Canvas, text: &str, font: &Font, width: i32) -> String {
    if c.text_width(text, font) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "\u{2026}";
        if c.text_width(&s, font) <= width {
            return s;
        }
    }
    "\u{2026}".into()
}

fn paint_edge(
    c: &mut dyn Canvas,
    e: &GraphEdge,
    pts: &[PointF],
    o: &PaintOpts,
    index: usize,
    font: &Font,
    tiny: bool,
) {
    let pal = &o.palette;
    let selected = o.selected_edge == Some(index);
    let hot = o.hot_edge == Some(index);
    let color = if selected {
        pal.accent
    } else if e.color != Color::DEFAULT {
        e.color
    } else if hot {
        crate::graphics::blend_colors(pal.line, pal.accent, 0.6)
    } else {
        pal.line
    };
    let z = o.zoom;
    if c.character_cell().is_some() && c.whole_cells() {
        paint_edge_cells(c, e, pts, color, selected, pal, font);
        return;
    }
    if selected {
        let pen = crate::graphics::Pen {
            color,
            width: 2,
            style: crate::graphics::PenPattern::Solid,
            end_cap: crate::graphics::PenEndCap::Flat,
            join_style: crate::graphics::PenJoinStyle::Round,
        };
        c.fill_path(
            &crate::graphics::stroke_outline(pts, false, &pen),
            color,
            FillRule::NonZero,
        );
    } else {
        c.polyline_f(
            pts,
            color,
            if e.is_dashed() {
                PenStyle::Dash
            } else {
                PenStyle::Solid
            },
        );
    }
    if pts.len() >= 2 {
        let (back, size) = (pal.back, z.max(0.4));
        head(
            c,
            e.source_head(),
            pts[0],
            route::start_direction(pts),
            size,
            color,
            back,
        );
        head(
            c,
            e.target_head(),
            pts[pts.len() - 1],
            route::end_direction(pts),
            size,
            color,
            back,
        );
    }
    if tiny {
        return;
    }
    // Labels: the middle one on a patch of the background, so that the line
    // does not run through the text.
    if !e.label.is_empty() {
        let (mid, _) = route::point_at(pts, 0.5);
        let ts = c.text_extent(&e.label, font);
        let r = Rect::bounds(
            mid.0.round() as i32 - ts.cx / 2 - 2,
            mid.1.round() as i32 - ts.cy / 2,
            ts.cx + 4,
            ts.cy,
        );
        c.fill_rect(r, pal.back);
        c.text_out(Point::new(r.left + 2, r.top), &e.label, font, pal.dim);
    }
    for (label, at_start) in [(&e.source_label, true), (&e.target_label, false)] {
        if label.is_empty() {
            continue;
        }
        let ts = c.text_extent(label, font);
        let (p, d) = if at_start {
            (pts[0], route::start_direction(pts))
        } else {
            (pts[pts.len() - 1], route::end_direction(pts))
        };
        // Beside the line, a little way from the box.
        let back_off = 14.0 * z.max(0.5);
        let side = 8.0 * z.max(0.5);
        let (px, py) = (
            p.0 - d.0 * back_off - d.1 * side,
            p.1 - d.1 * back_off + d.0 * side,
        );
        c.text_out(
            Point::new(px.round() as i32 - ts.cx / 2, py.round() as i32 - ts.cy / 2),
            label,
            font,
            pal.dim,
        );
    }
}

/// An edge on a character grid: the route through the centers of its cells (box drawing, joined where it turns), an
/// arrow glyph in the last cell before the box, and the label on a patch of the background.
fn paint_edge_cells(
    c: &mut dyn Canvas,
    e: &GraphEdge,
    pts: &[PointF],
    color: Color,
    selected: bool,
    pal: &Palette,
    font: &Font,
) {
    let Some(cell) = c.character_cell() else {
        return;
    };
    if pts.len() < 2 {
        return;
    }
    let (cx, cy) = (cell.cx as f64, cell.cy as f64);
    let snap = |p: PointF| -> PointF {
        (
            (p.0 / cx).floor() * cx + cx / 2.0,
            (p.1 / cy).floor() * cy + cy / 2.0,
        )
    };
    let mut route: Vec<PointF> = pts.iter().map(|p| snap(*p)).collect();
    let (sd, ed) = (route::start_direction(pts), route::end_direction(pts));
    // A box's left or top edge is the first cell of the box: its edge cell is the one before.
    let outside = |p: PointF, d: (f64, f64)| -> PointF {
        (
            if d.0 > 0.1 { p.0 - cx } else { p.0 },
            if d.1 > 0.1 { p.1 - cy } else { p.1 },
        )
    };
    let last_i = route.len() - 1;
    route[0] = outside(route[0], sd);
    route[last_i] = outside(route[last_i], ed);
    route.dedup();
    let last_i = route.len() - 1;
    let tip = route[last_i];
    // The cells the route runs through (across, then down, where it is not on an axis), and the line character each
    // needs: its neighbors' directions are its box-drawing mask.
    let to_cell = |p: PointF| ((p.0 / cx).floor() as i32, (p.1 / cy).floor() as i32);
    let mut run: Vec<(i32, i32)> = vec![to_cell(route[0])];
    for w in route.windows(2) {
        let (a, b) = (to_cell(w[0]), to_cell(w[1]));
        let (mut x, mut y) = a;
        while x != b.0 {
            x += (b.0 - x).signum();
            run.push((x, y));
        }
        while y != b.1 {
            y += (b.1 - y).signum();
            run.push((x, y));
        }
    }
    run.dedup();
    const LINE: [&str; 16] = [
        " ", "╵", "╷", "│", "╴", "┘", "┐", "┤", "╶", "└", "┌", "├", "─", "┴", "┬", "┼",
    ];
    const DASHED: [&str; 16] = [
        " ", "╵", "╷", "╎", "╴", "┘", "┐", "┤", "╶", "└", "┌", "├", "╌", "┴", "┬", "┼",
    ];
    let toward = |from: (i32, i32), to: (i32, i32)| -> usize {
        match ((to.0 - from.0).signum(), (to.1 - from.1).signum()) {
            (0, -1) => 1,
            (0, 1) => 2,
            (-1, 0) => 4,
            (1, 0) => 8,
            _ => 0,
        }
    };
    let n = run.len();
    for i in 0..n {
        let mut mask = 0;
        if i > 0 {
            mask |= toward(run[i], run[i - 1]);
        }
        if i + 1 < n {
            mask |= toward(run[i], run[i + 1]);
        }
        // An end has one neighbor: the line runs straight through its cell.
        mask |= match mask {
            1 => 2,
            2 => 1,
            4 => 8,
            8 => 4,
            _ => 0,
        };
        let g = if e.is_dashed() {
            DASHED[mask]
        } else {
            LINE[mask]
        };
        c.text_out(
            Point::new(run[i].0 * cell.cx, run[i].1 * cell.cy),
            g,
            font,
            color,
        );
    }
    let glyph = |kind: GraphArrow, d: (f64, f64)| -> Option<&'static str> {
        let horizontal = d.0.abs() >= d.1.abs();
        match kind {
            GraphArrow::Default | GraphArrow::None | GraphArrow::Bar | GraphArrow::Crow => None,
            GraphArrow::Arrow | GraphArrow::Filled => Some(
                match (horizontal, if horizontal { d.0 } else { d.1 } > 0.0) {
                    (true, true) => "▶",
                    (true, false) => "◀",
                    (false, true) => "▼",
                    (false, false) => "▲",
                },
            ),
            GraphArrow::Triangle => Some(
                match (horizontal, if horizontal { d.0 } else { d.1 } > 0.0) {
                    (true, true) => "▷",
                    (true, false) => "◁",
                    (false, true) => "▽",
                    (false, false) => "△",
                },
            ),
            GraphArrow::Diamond => Some("◇"),
            GraphArrow::DiamondFilled => Some("◆"),
        }
    };
    let font = font.clone();
    let place = |c: &mut dyn Canvas, at: PointF, g: &str| {
        let (col, row) = ((at.0 / cx).floor() as i32, (at.1 / cy).floor() as i32);
        c.text_out(Point::new(col * cell.cx, row * cell.cy), g, &font, color);
    };
    if let Some(g) = glyph(e.target_head(), ed) {
        place(c, tip, g);
    }
    if let Some(g) = glyph(e.source_head(), (-sd.0, -sd.1)) {
        place(c, route[0], g);
    }
    if !e.label.is_empty() {
        let (mid, _) = route::point_at(pts, 0.5);
        let (col, row) = ((mid.0 / cx).floor() as i32, (mid.1 / cy).floor() as i32);
        let w = e.label.chars().count() as i32;
        let r = Rect::bounds(
            (col - w / 2) * cell.cx - cell.cx,
            row * cell.cy,
            (w + 2) * cell.cx,
            cell.cy,
        );
        c.fill_rect(r, pal.back);
        c.text_out(
            Point::new(r.left + cell.cx, r.top),
            &e.label,
            &font,
            if selected { color } else { pal.dim },
        );
    }
}

/// An arrowhead of `kind` with its tip at `tip`, `dir` the direction the
/// line runs towards the box (unit length).
fn head(
    c: &mut dyn Canvas,
    kind: GraphArrow,
    tip: PointF,
    dir: (f64, f64),
    k: f64,
    color: Color,
    back: Color,
) {
    let perp = (-dir.1, dir.0);
    let at = |along: f64, across: f64| -> PointF {
        (
            tip.0 - dir.0 * along * k + perp.0 * across * k,
            tip.1 - dir.1 * along * k + perp.1 * across * k,
        )
    };
    match kind {
        GraphArrow::Default | GraphArrow::None => {}
        GraphArrow::Arrow => c.polyline_f(
            &[at(10.0, 5.0), tip, at(10.0, -5.0)],
            color,
            PenStyle::Solid,
        ),
        GraphArrow::Filled => c.fill_path(
            &[vec![tip, at(11.0, 5.0), at(11.0, -5.0)]],
            color,
            FillRule::NonZero,
        ),
        GraphArrow::Triangle => {
            let tri = vec![tip, at(12.0, 6.0), at(12.0, -6.0)];
            c.fill_path(std::slice::from_ref(&tri), back, FillRule::NonZero);
            c.polyline_f(&[tri[0], tri[1], tri[2], tri[0]], color, PenStyle::Solid);
        }
        GraphArrow::Diamond | GraphArrow::DiamondFilled => {
            let d = vec![tip, at(7.0, 5.0), at(14.0, 0.0), at(7.0, -5.0)];
            c.fill_path(
                std::slice::from_ref(&d),
                if kind == GraphArrow::Diamond {
                    back
                } else {
                    color
                },
                FillRule::NonZero,
            );
            c.polyline_f(&[d[0], d[1], d[2], d[3], d[0]], color, PenStyle::Solid);
        }
        GraphArrow::Crow => {
            let base = at(10.0, 0.0);
            for across in [6.0, 0.0, -6.0] {
                c.polyline_f(&[base, at(0.0, across)], color, PenStyle::Solid);
            }
        }
        GraphArrow::Bar => {
            for along in [5.0, 9.0] {
                c.polyline_f(&[at(along, 5.0), at(along, -5.0)], color, PenStyle::Solid);
            }
        }
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{MonospaceMetrics, RecordingCanvas};

    fn metrics() -> MonospaceMetrics {
        MonospaceMetrics {
            cell: Size::new(7, 14),
        }
    }

    fn sample() -> (Vec<GraphNode>, Vec<GraphEdge>) {
        let a = GraphNode::new("a", "Customer")
            .at(0, 0)
            .with_row(GraphRow::new("id").with_detail("INTEGER").with_port("id"))
            .with_row(GraphRow::new("name"));
        let b = GraphNode::new("b", "Order")
            .at(0, 200)
            .with_row(GraphRow::new("customer_id").with_port("cust"));
        let c = GraphNode::new("c", "Hidden").at(300, 0);
        let mut c = c;
        c.visible = false;
        (
            vec![a, b, c],
            vec![
                GraphEdge::new("a", "b", GraphEdgeKind::ForeignKey),
                GraphEdge::new("a", "c", GraphEdgeKind::Association),
                GraphEdge::new("a", "zzz", GraphEdgeKind::Association),
            ],
        )
    }

    fn built(nodes: &[GraphNode], edges: &[GraphEdge]) -> Scene {
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let e: Vec<&GraphEdge> = edges.iter().collect();
        build(
            &n,
            &e,
            &metrics(),
            &Font::default(),
            GraphRouting::Orthogonal,
            &|_| (0, 0),
        )
    }

    #[test]
    fn sizes_follow_the_text_unless_set() {
        let (nodes, _) = sample();
        let d = Dims::new(&metrics(), &Font::default());
        let s = d.size(&nodes[0], &metrics(), &Font::default());
        // "Customer" (8 chars) is narrower than "id" + "INTEGER" + gaps.
        assert_eq!(s.cx, (2 + 7) * 7 + 16 + 2 * 8);
        assert_eq!(s.cy, d.header(&nodes[0]) + 2 * d.row + 4);
        let fixed = GraphNode::new("x", "x").sized(232, 64);
        assert_eq!(
            d.size(&fixed, &metrics(), &Font::default()),
            Size::new(232, 64)
        );
        let half = GraphNode::new("x", "x").sized(300, 0);
        assert_eq!(d.size(&half, &metrics(), &Font::default()).cx, 300);
    }

    #[test]
    fn the_scene_routes_visible_edges_and_skips_the_rest() {
        let (nodes, edges) = sample();
        let sc = built(&nodes, &edges);
        assert!(sc.rects[0].is_some() && sc.rects[2].is_none());
        assert!(sc.routes[0].is_some(), "a to b");
        assert!(sc.routes[1].is_none(), "to a hidden node");
        assert!(sc.routes[2].is_none(), "to a node that is not there");
        let r = sc.routes[0].as_ref().unwrap();
        let (ra, rb) = (sc.rects[0].unwrap(), sc.rects[1].unwrap());
        assert_eq!(
            r.pts[0],
            (((ra.left + ra.right) / 2) as f64, ra.bottom as f64)
        );
        assert_eq!(
            *r.pts.last().unwrap(),
            (((rb.left + rb.right) / 2) as f64, rb.top as f64)
        );
    }

    #[test]
    fn a_port_pins_the_edge_to_its_row() {
        let (nodes, mut edges) = sample();
        edges[0].from_port = "id".into();
        edges[0].to_port = "cust".into();
        let sc = built(&nodes, &edges);
        let d = Dims::new(&metrics(), &Font::default());
        let r = sc.routes[0].as_ref().unwrap();
        let ra = sc.rects[0].unwrap();
        assert_eq!(
            r.pts[0].1,
            (ra.top + d.row_top(&nodes[0], 0) + d.row / 2) as f64,
            "level with the id row"
        );
        assert!(r.pts[0].0 == ra.left as f64 || r.pts[0].0 == ra.right as f64);
    }

    #[test]
    fn offsets_move_a_node_and_its_edges() {
        let (nodes, edges) = sample();
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let e: Vec<&GraphEdge> = edges.iter().collect();
        let moved = build(
            &n,
            &e,
            &metrics(),
            &Font::default(),
            GraphRouting::Orthogonal,
            &|i| if i == 1 { (400, 0) } else { (0, 0) },
        );
        assert_eq!(moved.rects[1].unwrap().left, 400);
        assert_eq!(moved.rects[0], built(&nodes, &edges).rects[0]);
        assert_ne!(moved.routes[0], built(&nodes, &edges).routes[0]);
    }

    #[test]
    fn hit_testing_finds_nodes_rows_and_edges() {
        let (nodes, edges) = sample();
        let sc = built(&nodes, &edges);
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let d = Dims::new(&metrics(), &Font::default());
        let r = sc.rects[0].unwrap();
        assert_eq!(node_at(&sc, 5.0, 5.0), Some(0));
        assert_eq!(node_at(&sc, -5.0, 5.0), None);
        assert_eq!(
            node_at(&sc, (r.right) as f64, 5.0),
            None,
            "the right edge is outside"
        );
        let y = (r.top + d.row_top(&nodes[0], 1) + 2) as f64;
        assert_eq!(row_at(&sc, &n, &d, 0, y), Some(1));
        assert_eq!(row_at(&sc, &n, &d, 0, 3.0), None, "the title");
        let route = &sc.routes[0].as_ref().unwrap().pts;
        let mid = route::point_at(route, 0.5).0;
        assert_eq!(edge_at(&sc, mid.0 + 2.0, mid.1, 4.0), Some(0));
        assert_eq!(edge_at(&sc, mid.0 + 60.0, mid.1 - 30.0, 4.0), None);
    }

    #[test]
    fn groups_get_a_frame_round_their_members() {
        let (mut nodes, edges) = sample();
        nodes[0].group = "Sales".into();
        nodes[1].group = "Sales".into();
        let sc = built(&nodes, &edges);
        assert_eq!(sc.groups.len(), 1);
        let (name, g) = &sc.groups[0];
        assert_eq!(name, "Sales");
        for r in sc.rects.iter().take(2).flatten() {
            assert!(g.left < r.left && g.right > r.right && g.top < r.top && g.bottom > r.bottom);
        }
        assert!(sc.bounds().unwrap().top <= g.top);
    }

    #[test]
    fn painting_draws_text_and_marks_the_selection() {
        let (nodes, edges) = sample();
        let sc = built(&nodes, &edges);
        let n: Vec<&GraphNode> = nodes.iter().collect();
        let e: Vec<&GraphEdge> = edges.iter().collect();
        let d = Dims::new(&metrics(), &Font::default());
        let paint_with = |selected: &[usize]| {
            let mut rec = RecordingCanvas::new();
            let o = PaintOpts {
                zoom: 1.0,
                pan: (10.0, 10.0),
                palette: Palette::light(),
                selected,
                selected_edge: None,
                hot_node: None,
                hot_edge: None,
                area: Rect::new(0, 0, 800, 600),
                background: true,
                grid: 0,
            };
            paint(&mut rec, &n, &e, &sc, &d, &Font::default(), &o);
            rec.ops
        };
        let plain = paint_with(&[]);
        assert!(
            plain
                .iter()
                .any(|o| o.starts_with("text") && o.contains("\"Customer\"")),
            "{plain:?}"
        );
        assert!(plain.iter().any(|o| o.contains("\"INTEGER\"")));
        assert!(!plain.iter().any(|o| o.contains("Hidden")));
        let picked = paint_with(&[0]);
        let accent = Palette::light().accent.to_rfm();
        assert!(
            !plain
                .iter()
                .any(|o| o.starts_with("frame") && o.ends_with(&accent))
        );
        assert!(
            picked
                .iter()
                .any(|o| o.starts_with("frame") && o.ends_with(&accent)),
            "{picked:?}"
        );
        // Too small to read: boxes without text.
        let mut rec = RecordingCanvas::new();
        let o = PaintOpts {
            zoom: 0.2,
            pan: (0.0, 0.0),
            palette: Palette::light(),
            selected: &[],
            selected_edge: None,
            hot_node: None,
            hot_edge: None,
            area: Rect::new(0, 0, 800, 600),
            background: true,
            grid: 0,
        };
        paint(&mut rec, &n, &e, &sc, &d, &Font::default(), &o);
        assert!(!rec.ops.iter().any(|o| o.starts_with("text")));
    }

    #[test]
    fn heads_for_each_kind_draw_something() {
        for kind in [
            GraphArrow::Arrow,
            GraphArrow::Filled,
            GraphArrow::Triangle,
            GraphArrow::Diamond,
            GraphArrow::DiamondFilled,
            GraphArrow::Crow,
            GraphArrow::Bar,
        ] {
            let mut rec = RecordingCanvas::new();
            head(
                &mut rec,
                kind,
                (10.0, 10.0),
                (1.0, 0.0),
                1.0,
                Color::BLACK,
                Color::WHITE,
            );
            assert!(!rec.ops.is_empty(), "{kind:?}");
        }
        let mut rec = RecordingCanvas::new();
        head(
            &mut rec,
            GraphArrow::None,
            (0.0, 0.0),
            (1.0, 0.0),
            1.0,
            Color::BLACK,
            Color::WHITE,
        );
        assert!(rec.ops.is_empty());
    }
}
