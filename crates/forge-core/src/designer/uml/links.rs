//! How a diagram of links between members draws (the Bindings Designer,
//! [`DiagramKind::Bindings`](super::diagram::DiagramKind)): rounded boxes
//! with a soft shadow and a header colored by kind (a data source, a
//! binding source, a control) with the component's palette glyph, one row
//! per member, and smooth antialiased curves from row to row with
//! arrowheads by direction.  Hairlines are one device pixel at any DPI;
//! everything else scales with the zoom.
//!
//! The scene, its routing ([`Scene::link_curve`]) and hit testing are the
//! UML diagrams' ([`super::scene`]); only the look is different.

use ccl::graphics::{
    Canvas, FillRule, PointF, TextMetrics, bezier_points, fit_text, round_rect_path,
};
use ccl::types::*;

use super::scene::{CPAD, Edge, EdgeKind, Node, NodeKind, Row, Scene};
use super::view::colors;

/// The text size of a links diagram (points, at zoom 1).
pub const FONT_SIZE: i32 = 9;
/// The header's height and the rows' padding (zoom 1).
pub const HEADER_H: i32 = 30;
pub const ROW_PAD: i32 = 7;
pub const SIDE_PAD: i32 = 14;
pub const RADIUS: f64 = 7.0;
pub const MIN_W: i32 = 150;
pub const MAX_W: i32 = 320;
/// The text of the row that shows (or hides) the members not linked.
pub const MORE: char = '\u{2026}';

pub fn font(size: i32) -> Font {
    Font {
        name: "default".into(),
        size,
        ..Font::default()
    }
}

/// Sizes a box of a links diagram from its text (and sets its row and
/// header heights for [`Node::compartment_boxes`]).
pub fn measure(n: &mut Node, m: &dyn TextMetrics) {
    let f = font(FONT_SIZE);
    let fb = f.clone().with_style(FontStyle::Bold);
    let fs = font(FONT_SIZE - 1);
    n.header_h = HEADER_H;
    n.row_h = m.text_height(&f) + ROW_PAD;
    let class = n.stereotype.as_deref().unwrap_or("");
    let mut w = 2 * SIDE_PAD
        + 22
        + m.text_width(&n.title, &fb)
        + if class.is_empty() {
            0
        } else {
            8 + m.text_width(class, &fs)
        }
        + if box_state_of(n).is_some() {
            PILLS_W + 6
        } else {
            0
        };
    for c in &n.compartments {
        for r in c {
            w = w.max(2 * SIDE_PAD + 8 + m.text_width(&r.text, &f));
        }
    }
    let body: i32 = n
        .compartments
        .iter()
        .map(|c| {
            if c.is_empty() {
                super::scene::EMPTY_H
            } else {
                CPAD * 2 + c.len() as i32 * n.row_h
            }
        })
        .sum();
    n.size = Size::new(w.clamp(MIN_W, MAX_W), n.header_h + body + 2);
}

/// A row of a node, by node, compartment and row.
pub type RowRef = (usize, usize, usize);

/// What the view adds to a links diagram's drawing.
#[derive(Default)]
pub struct LinkPaint<'a> {
    pub selected_edge: Option<usize>,
    pub hover_edge: Option<usize>,
    /// A line being dragged out of a row: where from, the pointer
    /// (diagram coordinates), and the row it would end at.
    pub drag: Option<(RowRef, Point, Option<RowRef>)>,
    /// While dragging: whether a row can take the line (others are dimmed).
    pub valid: Option<&'a dyn Fn(RowRef) -> bool>,
    /// Washes out the boxes and lines not tied to the selection (nothing
    /// selected: nothing is dimmed).
    pub dim: bool,
    /// Class diagrams: boxes (by index) to wash out, with their lines.
    pub faded: Option<&'a [bool]>,
}

pub fn blend(a: Color, b: Color, t: f64) -> Color {
    let (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) = (a, b) else {
        return a;
    };
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
}

/// The header color of a box by its kind.
pub fn header_color(kind: NodeKind) -> Color {
    ccl::styles::adapt(match kind {
        NodeKind::Data => Color::Rgb(222, 242, 228),
        NodeKind::Source => Color::Rgb(253, 240, 214),
        _ => Color::Rgb(226, 236, 252),
    })
}

/// The accent of a box's kind (its header's top line, its ports).
pub fn kind_accent(kind: NodeKind) -> Color {
    ccl::styles::adapt(match kind {
        NodeKind::Data => Color::Rgb(46, 150, 86),
        NodeKind::Source => Color::Rgb(214, 140, 20),
        _ => Color::Rgb(52, 116, 214),
    })
}

/// The color of a line by its kind.
pub fn edge_color(e: &Edge) -> Color {
    if e.alert {
        return ccl::styles::adapt(colors::ALERT);
    }
    ccl::styles::adapt(match e.kind {
        EdgeKind::ListLink => Color::Rgb(140, 84, 200),
        EdgeKind::TemplateLink => Color::Rgb(18, 140, 150),
        _ => Color::Rgb(84, 104, 140),
    })
}

/// A stroke `width` wide (device-independent pixels, fractional) along
/// `pts`, antialiased: one quad per segment, a round dot at each joint,
/// filled together (non-zero), so overlaps are not blended twice.
pub fn stroke(c: &mut dyn Canvas, pts: &[PointF], width: f64, color: Color) {
    if pts.len() < 2 {
        return;
    }
    let hw = width / 2.0;
    let mut path: Vec<Vec<PointF>> = Vec::with_capacity(pts.len() * 2);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let (nx, ny) = (-dy / len * hw, dx / len * hw);
        path.push(vec![
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
        ]);
    }
    if width > 1.2 {
        for j in 1..pts.len() - 1 {
            // A joint that hardly turns leaves no gap to round.
            let (u, v) = (
                (pts[j].0 - pts[j - 1].0, pts[j].1 - pts[j - 1].1),
                (pts[j + 1].0 - pts[j].0, pts[j + 1].1 - pts[j].1),
            );
            let (lu, lv) = (
                (u.0 * u.0 + u.1 * u.1).sqrt(),
                (v.0 * v.0 + v.1 * v.1).sqrt(),
            );
            if lu > 1e-6 && lv > 1e-6 && (u.0 * v.0 + u.1 * v.1) / (lu * lv) > 0.995 && hw < 4.0 {
                continue;
            }
            path.push(octagon(pts[j], hw));
        }
    }
    // Same orientation for every piece (non-zero adds them up).
    for poly in &mut path {
        if signed_area(poly) < 0.0 {
            poly.reverse();
        }
    }
    let was = c.set_antialias(true);
    c.fill_path(&path, color, FillRule::NonZero);
    c.set_antialias(was);
}

fn signed_area(p: &[PointF]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        / 2.0
}

fn octagon(c: PointF, r: f64) -> Vec<PointF> {
    (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

pub fn circle(c: PointF, r: f64) -> Vec<PointF> {
    let n = 20;
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

pub fn fill(c: &mut dyn Canvas, path: Vec<PointF>, color: Color) {
    let was = c.set_antialias(true);
    c.fill_path(&[path], color, FillRule::NonZero);
    c.set_antialias(was);
}

/// A filled arrowhead with its tip at `tip`, pointing along `from`->`tip`.
pub fn arrowhead(
    c: &mut dyn Canvas,
    from: PointF,
    tip: PointF,
    len: f64,
    width: f64,
    color: Color,
) {
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / l, dy / l);
    let (nx, ny) = (-uy, ux);
    let (bx, by) = (tip.0 - ux * len, tip.1 - uy * len);
    let notch = (tip.0 - ux * len * 0.72, tip.1 - uy * len * 0.72);
    let w = width / 2.0;
    fill(
        c,
        vec![
            tip,
            (bx + nx * w, by + ny * w),
            notch,
            (bx - nx * w, by - ny * w),
        ],
        color,
    );
}

/// The point at `t` of a cubic Bezier.
pub fn bez(p: &[PointF; 4], t: f64) -> PointF {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0,
        a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1,
    )
}

/// Draws a links scene: `z` the zoom, `scroll` the diagram point at the
/// canvas's top-left, `selected` boxes, `hover` a box and its row.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    c: &mut dyn Canvas,
    s: &Scene,
    z: f64,
    scroll: Point,
    selected: &[usize],
    hover: Option<(usize, Option<(usize, usize)>)>,
    view: Rect,
    extra: &LinkPaint,
) {
    // One device pixel, in canvas pixels.
    let hair = 96.0 / c.pixels_per_inch().max(96) as f64;
    let tf = |x: f64, y: f64| -> PointF { (x * z - scroll.x as f64, y * z - scroll.y as f64) };
    let tp = |p: Point| {
        Point::new(
            (p.x as f64 * z).round() as i32 - scroll.x,
            (p.y as f64 * z).round() as i32 - scroll.y,
        )
    };
    let zi = |v: i32| ((v as f64) * z).round() as i32;
    let fsize = ((FONT_SIZE as f64) * z).round().max(4.0) as i32;
    let f = font(fsize);
    let fb = f.clone().with_style(FontStyle::Bold);
    let fs = font((fsize - 1).max(4));
    let back = ccl::styles::adapt(colors::BACK);
    let card = ccl::styles::adapt(Color::Rgb(255, 255, 255));
    let border = ccl::styles::adapt(Color::Rgb(188, 196, 210));
    let text = ccl::styles::adapt(colors::TEXT);
    let dim = ccl::styles::adapt(colors::DIM);
    let accent = ccl::styles::adapt(colors::ACCENT);
    let visible = |r: Rect| !r.intersect(&view.inflate(60, 60)).is_empty();

    // The rows the hovered or selected line ends at stand out.
    let mut lit: Vec<(usize, (usize, usize))> = Vec::new();
    for k in [extra.hover_edge, extra.selected_edge]
        .into_iter()
        .flatten()
    {
        if let Some(e) = s.edges.get(k) {
            lit.extend(e.from_row.map(|r| (e.from, r)));
            lit.extend(e.to_row.map(|r| (e.to, r)));
        }
    }
    let near = |i: usize| selected.contains(&i) || hover.is_some_and(|h| h.0 == i);
    let (related, edge_related) = relations(s, selected, extra);

    // Lines under the boxes.
    for (k, e) in s.edges.iter().enumerate() {
        let Some(cv) = s.link_curve(e) else { continue };
        let p: [PointF; 4] = [
            tf(cv[0].0, cv[0].1),
            tf(cv[1].0, cv[1].1),
            tf(cv[2].0, cv[2].1),
            tf(cv[3].0, cv[3].1),
        ];
        let (lo_x, hi_x) = (
            p.iter().map(|q| q.0).fold(f64::MAX, f64::min),
            p.iter().map(|q| q.0).fold(f64::MIN, f64::max),
        );
        let (lo_y, hi_y) = (
            p.iter().map(|q| q.1).fold(f64::MAX, f64::min),
            p.iter().map(|q| q.1).fold(f64::MIN, f64::max),
        );
        if !visible(Rect::new(
            lo_x as i32,
            lo_y as i32,
            hi_x as i32 + 1,
            hi_y as i32 + 1,
        )) {
            continue;
        }
        let sel = extra.selected_edge == Some(k);
        let hot = extra.hover_edge == Some(k) || near(e.from) || near(e.to);
        let base = edge_color(e);
        let color = if sel || (hot && !e.alert) {
            accent
        } else {
            base
        };
        let color = if edge_related[k] {
            color
        } else {
            blend(color, back, 0.74)
        };
        let width = (if sel {
            2.6
        } else if hot {
            1.9
        } else if edge_related[k] {
            1.3
        } else {
            1.0
        }) * z.max(0.6);
        let head = (9.0 * z).max(5.0);
        // The line stops where an arrowhead starts.
        let (start_head, end_head) = match e.kind {
            EdgeKind::TwoWay => (true, true),
            EdgeKind::ToSource => (true, false),
            _ => (false, true),
        };
        let mut q = p;
        let inset = |a: PointF, b: PointF, by: f64| -> PointF {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = (dx * dx + dy * dy).sqrt().max(1e-6);
            (a.0 + dx / l * by, a.1 + dy / l * by)
        };
        if start_head {
            q[0] = inset(p[0], p[1], head * 0.7);
        }
        if end_head {
            q[3] = inset(p[3], p[2], head * 0.7);
        }
        let pts = bezier_points(q[0], q[1], q[2], q[3]);
        if sel {
            // A soft halo under a selected line.
            stroke(c, &pts, width + 5.0 * z.max(0.6), blend(accent, back, 0.82));
        }
        let dashed = matches!(e.kind, EdgeKind::TemplateLink);
        if dashed {
            let on = (6.0 * z).max(3.0);
            let off = (4.0 * z).max(2.0);
            for run in ccl::graphics::dash_runs(&pts, false, Some(&[on, off])) {
                stroke(c, &run, width, color);
            }
        } else {
            stroke(c, &pts, width, color);
        }
        if end_head {
            arrowhead(c, p[2], p[3], head, head * 0.9, color);
        }
        if start_head {
            arrowhead(c, p[1], p[0], head, head * 0.9, color);
        }
        // A pill in the middle says what a list or template line is.
        let tag = match e.kind {
            EdgeKind::ListLink => Some("list"),
            EdgeKind::TemplateLink => Some("{ }"),
            _ => e.label.as_deref(),
        };
        if let Some(t) = tag.filter(|_| z >= 0.5) {
            let m = bez(&p, 0.5);
            let (tw, th) = (c.text_width(t, &fs) as f64, c.text_height(&fs) as f64);
            let (pw, ph) = (tw + 12.0 * z, th + 4.0 * z);
            let (l, tt) = (m.0 - pw / 2.0, m.1 - ph / 2.0);
            fill(
                c,
                round_rect_path(l, tt, l + pw, tt + ph, ph / 2.0, ph / 2.0),
                blend(color, card, 0.86),
            );
            outline(
                c,
                round_rect_path(l, tt, l + pw, tt + ph, ph / 2.0, ph / 2.0),
                hair,
                blend(color, card, 0.35),
            );
            c.text_out(
                Point::new(
                    (m.0 - tw / 2.0).round() as i32,
                    (m.1 - th / 2.0).round() as i32,
                ),
                t,
                &fs,
                color,
            );
        }
    }

    // The boxes.
    let rad = RADIUS * z;
    for (i, n) in s.nodes.iter().enumerate() {
        let r = Rect::new(
            tp(n.pos).x,
            tp(n.pos).y,
            tp(Point::new(n.pos.x + n.size.cx, 0)).x,
            tp(Point::new(0, n.pos.y + n.size.cy)).y,
        );
        if !visible(r) {
            continue;
        }
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        let sel = selected.contains(&i);
        // Boxes outside the selection's neighborhood fade towards the
        // background: every color below is blended, the glyph is see-through.
        let fade = !related[i];
        let wash = |col: Color| if fade { blend(col, back, 0.62) } else { col };
        let (card, text, dim, border, accent) = (
            wash(card),
            wash(text),
            wash(dim),
            wash(border),
            wash(accent),
        );
        // A soft shadow: a few rings, lighter outwards.
        for (k, a) in [(3.0, 0.93), (2.0, 0.86), (1.0, 0.78)]
            .into_iter()
            .filter(|_| !fade)
        {
            let d = k * z.max(0.5);
            fill(
                c,
                round_rect_path(
                    l - d * 0.5,
                    t + d * 0.4,
                    rr + d * 0.5,
                    b + d * 1.2,
                    rad + d,
                    rad + d,
                ),
                blend(ccl::styles::adapt(Color::Rgb(120, 130, 150)), back, a),
            );
        }
        fill(c, round_rect_path(l, t, rr, b, rad, rad), card);
        // The header: the kind's color, its top corners rounded.
        let hh = (n.header_h as f64 * z).round();
        let hc = wash(header_color(n.kind));
        let mut head = round_rect_path(l, t, rr, t + hh + rad, rad, rad);
        head.retain(|p| p.1 <= t + hh + 0.01);
        // The arcs run right to left: close along the header's bottom.
        head.push((l, t + hh));
        head.push((rr, t + hh));
        fill(c, head, hc);
        stroke(
            c,
            &[(l + 0.5, t + hh), (rr - 0.5, t + hh)],
            hair,
            blend(wash(kind_accent(n.kind)), hc, 0.55),
        );
        // Glyph, name and class.
        let gx = r.left + zi(SIDE_PAD - 4);
        let mut x = gx;
        if z >= 0.55 {
            let g = ccl::glyphs::class_glyph(n.stereotype.as_deref().unwrap_or(""));
            let g = ccl::styles::adapt_image(&g)
                .map(|g| (*g).clone())
                .unwrap_or(g);
            let gs = (16.0 * z).round() as i32;
            let gy = r.top + ((hh as i32) - gs) / 2;
            if (z - 1.0).abs() < 0.01 && !fade {
                c.draw_image(Point::new(gx, gy), &g);
            } else {
                c.draw_image_ex(
                    Rect::new(gx, gy, gx + gs, gy + gs),
                    &g,
                    Rect::new(0, 0, g.width, g.height),
                    if fade { 90 } else { 255 },
                    ccl::graphics::ImageFilter::Bilinear,
                );
            }
            x += gs + zi(6);
        }
        let pills = box_state_of(n).is_some() && z >= 0.5;
        let avail = r.right - zi(SIDE_PAD - 4) - x - if pills { zi(PILLS_W + 6) } else { 0 };
        let title = ellipsize(c, &n.title, avail, &fb);
        let tw = c.text_width(&title, &fb);
        c.text_rect(
            Rect::new(x, r.top, x + tw + 2, r.top + hh as i32),
            &title,
            &fb,
            text,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if let Some(cls) = n.stereotype.as_deref() {
            let rest = avail - tw - zi(8);
            if rest > zi(24) {
                let cls = ellipsize(c, cls, rest, &fs);
                c.text_rect(
                    Rect::new(
                        x + tw + zi(8),
                        r.top + zi(1),
                        r.right - zi(SIDE_PAD - 4),
                        r.top + hh as i32,
                    ),
                    &cls,
                    &fs,
                    dim,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        if pills {
            paint_pills(c, n, r, z, wash(kind_accent(n.kind)), border, hc);
        }
        // Rows.
        for (ci, (top, _h)) in n.compartment_boxes().into_iter().enumerate() {
            for (ri, row) in n.compartments[ci].iter().enumerate() {
                let ry = r.top + zi(top + CPAD + ri as i32 * n.row_h);
                let rh = zi(n.row_h);
                let me = (i, ci, ri);
                let is_lit = lit.contains(&(i, (ci, ri)));
                let hovered = hover == Some((i, Some((ci, ri))));
                let dragging = extra.drag.is_some();
                let ok = row.port.is_some() && extra.valid.is_none_or(|v| v(me));
                let snapped = extra.drag.as_ref().is_some_and(|d| d.2 == Some(me));
                let from = extra.drag.as_ref().is_some_and(|d| d.0 == me);
                let band = Rect::new(r.left + 1, ry, r.right - 1, ry + rh);
                if snapped || from {
                    fill(
                        c,
                        round_rect_path(
                            band.left as f64 + 3.0 * z,
                            band.top as f64,
                            band.right as f64 - 3.0 * z,
                            band.bottom as f64,
                            4.0 * z,
                            4.0 * z,
                        ),
                        blend(accent, card, 0.8),
                    );
                } else if is_lit
                    || (hovered && !dragging && (row.port.is_some() || row.text.starts_with(MORE)))
                {
                    fill(
                        c,
                        round_rect_path(
                            band.left as f64 + 3.0 * z,
                            band.top as f64,
                            band.right as f64 - 3.0 * z,
                            band.bottom as f64,
                            4.0 * z,
                            4.0 * z,
                        ),
                        blend(accent, card, if is_lit { 0.86 } else { 0.92 }),
                    );
                }
                let color = if dragging && !ok && !from {
                    blend(dim, card, 0.55)
                } else if row.dim {
                    dim
                } else {
                    text
                };
                let mut font = f.clone();
                if row.italic {
                    font = font.with_style(FontStyle::Italic);
                }
                if row.underline {
                    font = font.with_style(FontStyle::Bold);
                }
                let tx = r.left + zi(SIDE_PAD);
                let label = ellipsize(c, &row.text, r.right - tx - zi(SIDE_PAD), &font);
                c.text_rect(
                    Rect::new(tx, ry, r.right - zi(SIDE_PAD - 2), ry + rh),
                    &label,
                    &font,
                    color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                // Ports: small dots on both sides, filled where a line ends.
                if row.port.is_some() && z >= 0.45 {
                    let cy = ry as f64 + rh as f64 / 2.0;
                    let pr = 3.0 * z.max(0.7);
                    for (side_x, right) in [(l, false), (rr, true)] {
                        let linked = s.edges.iter().any(|e| {
                            let ends = s.link_ends(e);
                            (e.from == i
                                && e.from_row == Some((ci, ri))
                                && ends.is_some_and(|x| x.0.2 == right))
                                || (e.to == i
                                    && e.to_row == Some((ci, ri))
                                    && ends.is_some_and(|x| x.1.2 == right))
                        });
                        let show = linked || hovered || snapped || from || (dragging && ok);
                        if !show {
                            continue;
                        }
                        let ka = wash(kind_accent(n.kind));
                        if linked || snapped || from {
                            fill(c, circle((side_x, cy), pr + hair), card);
                            fill(
                                c,
                                circle((side_x, cy), pr),
                                if snapped || from || is_lit {
                                    accent
                                } else {
                                    ka
                                },
                            );
                        } else {
                            fill(c, circle((side_x, cy), pr), card);
                            let mut ring = circle((side_x, cy), pr);
                            ring.push(ring[0]);
                            stroke(c, &ring, (1.0 * z).max(hair), blend(ka, card, 0.25));
                        }
                    }
                }
            }
        }
        // The border: a hairline, the accent when selected.
        let path = round_rect_path(
            l + hair / 2.0,
            t + hair / 2.0,
            rr - hair / 2.0,
            b - hair / 2.0,
            rad,
            rad,
        );
        if sel {
            outline(
                c,
                round_rect_path(l - 1.0, t - 1.0, rr + 1.0, b + 1.0, rad + 1.0, rad + 1.0),
                2.0 * hair.max(0.5) + 0.5,
                accent,
            );
        } else if hover.is_some_and(|h| h.0 == i) {
            outline(c, path, hair * 1.5, blend(accent, border, 0.45));
        } else {
            outline(c, path, hair, border);
        }
    }

    // Badges at the border for lines that leave the view.
    for m in markers(s, z, scroll, view) {
        paint_marker(c, &m, accent, card, hair);
    }

    // The line being dragged out of a row.
    if let Some((from, cur, snap)) = extra.drag {
        let n = &s.nodes[from.0];
        let y = n.row_y(from.1, from.2) as f64;
        let end = match snap {
            Some(t) => {
                let m = &s.nodes[t.0];
                let left = m.pos.x as f64 >= (n.pos.x + n.size.cx / 2) as f64;
                (
                    (if left { m.pos.x } else { m.pos.x + m.size.cx }) as f64,
                    m.row_y(t.1, t.2) as f64,
                )
            }
            None => (cur.x as f64, cur.y as f64),
        };
        let right = end.0 >= (n.pos.x + n.size.cx / 2) as f64;
        let x0 = if right {
            (n.pos.x + n.size.cx) as f64
        } else {
            n.pos.x as f64
        };
        let reach = ((end.0 - x0).abs() / 2.0).max(30.0);
        let sgn = if right { 1.0 } else { -1.0 };
        let p = [
            tf(x0, y),
            tf(x0 + sgn * reach, y),
            tf(end.0 - sgn * reach, end.1),
            tf(end.0, end.1),
        ];
        let pts = bezier_points(p[0], p[1], p[2], p[3]);
        let w = 1.8 * z.max(0.6);
        if snap.is_some() {
            stroke(c, &pts, w, accent);
            arrowhead(c, p[2], p[3], 9.0 * z.max(0.6), 8.0 * z.max(0.6), accent);
        } else {
            for run in
                ccl::graphics::dash_runs(&pts, false, Some(&[6.0 * z.max(0.6), 4.0 * z.max(0.6)]))
            {
                stroke(c, &run, w, accent);
            }
            fill(c, circle(p[3], 3.5 * z.max(0.6)), accent);
        }
    }
}

/// Which boxes and lines belong to the selection (the selected boxes, the
/// line selected, and what touches them); everything when `extra.dim` is
/// off or nothing is selected.
fn relations(s: &Scene, selected: &[usize], extra: &LinkPaint) -> (Vec<bool>, Vec<bool>) {
    let on = extra.dim && (!selected.is_empty() || extra.selected_edge.is_some());
    let mut nodes = vec![!on; s.nodes.len()];
    let mut edges = vec![!on; s.edges.len()];
    if on {
        for &i in selected {
            if let Some(r) = nodes.get_mut(i) {
                *r = true;
            }
        }
        for (k, e) in s.edges.iter().enumerate() {
            if selected.contains(&e.from)
                || selected.contains(&e.to)
                || extra.selected_edge == Some(k)
            {
                edges[k] = true;
                nodes[e.from] = true;
                nodes[e.to] = true;
            }
        }
    }
    (nodes, edges)
}

/// A badge at the border of the view: lines go to box `node`, which is off
/// screen (a click scrolls there).
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub node: usize,
    /// In the view's pixels.
    pub rect: Rect,
    /// How many lines lead there.
    pub count: usize,
    /// The unit direction of the box from the view's center.
    pub dir: (f64, f64),
    pub label: String,
}

/// The height of a [`Marker`].
pub const MARKER_H: i32 = 22;
const MARKER_MAX: usize = 16;

/// The badges for the lines with one end in `view` and the other not, one
/// per box they lead to, kept apart along the border.
pub fn markers(s: &Scene, z: f64, scroll: Point, view: Rect) -> Vec<Marker> {
    let rect_of = |i: usize| {
        let n = &s.nodes[i];
        Rect::new(
            (n.pos.x as f64 * z).round() as i32 - scroll.x,
            (n.pos.y as f64 * z).round() as i32 - scroll.y,
            ((n.pos.x + n.size.cx) as f64 * z).round() as i32 - scroll.x,
            ((n.pos.y + n.size.cy) as f64 * z).round() as i32 - scroll.y,
        )
    };
    let on: Vec<bool> = (0..s.nodes.len())
        .map(|i| !rect_of(i).intersect(&view).is_empty())
        .collect();
    let mut out: Vec<Marker> = Vec::new();
    for e in &s.edges {
        let far = match (on[e.from], on[e.to]) {
            (true, false) => e.to,
            (false, true) => e.from,
            _ => continue,
        };
        match out.iter_mut().find(|m| m.node == far) {
            Some(m) => m.count += 1,
            None => out.push(Marker {
                node: far,
                rect: Rect::new(0, 0, 0, 0),
                count: 1,
                dir: (1.0, 0.0),
                label: s.nodes[far].title.clone(),
            }),
        }
    }
    let (vw, vh) = (view.width() as f64, view.height() as f64);
    let (cx, cy) = (view.left as f64 + vw / 2.0, view.top as f64 + vh / 2.0);
    let m = 6.0;
    let dist = |mk: &Marker| {
        let r = rect_of(mk.node);
        let (dx, dy) = (
            (r.left + r.right) as f64 / 2.0 - cx,
            (r.top + r.bottom) as f64 / 2.0 - cy,
        );
        dx * dx + dy * dy
    };
    out.sort_by(|a, b| {
        dist(a)
            .partial_cmp(&dist(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(MARKER_MAX);
    let mut placed: Vec<Rect> = Vec::new();
    for mk in &mut out {
        let r = rect_of(mk.node);
        let (dx, dy) = (
            (r.left + r.right) as f64 / 2.0 - cx,
            (r.top + r.bottom) as f64 / 2.0 - cy,
        );
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        mk.dir = (dx / len, dy / len);
        let w = marker_width(&mk.label, mk.count);
        let (hx, hy) = (
            (vw / 2.0 - w as f64 / 2.0 - m).max(1.0),
            (vh / 2.0 - MARKER_H as f64 / 2.0 - m).max(1.0),
        );
        let t = (hx / dx.abs().max(1e-6)).min(hy / dy.abs().max(1e-6));
        let (mx, my) = (cx + dx * t, cy + dy * t);
        let mut rect = Rect::new(
            (mx - w as f64 / 2.0).round() as i32,
            (my - MARKER_H as f64 / 2.0).round() as i32,
            (mx + w as f64 / 2.0).round() as i32,
            (my + MARKER_H as f64 / 2.0).round() as i32,
        );
        // Apart from the badges already there: slid down, else up.
        for _ in 0..24 {
            if !placed
                .iter()
                .any(|p| !p.intersect(&rect.inflate(0, 2)).is_empty())
            {
                break;
            }
            let step = MARKER_H + 3;
            let down = rect.offset(0, step);
            rect = if down.bottom <= view.bottom - 2 {
                down
            } else {
                rect.offset(0, -step)
            };
        }
        placed.push(rect);
        mk.rect = rect;
    }
    out
}

fn marker_width(label: &str, count: usize) -> i32 {
    40 + label.chars().count().min(16) as i32 * 7 + if count > 1 { 22 } else { 0 }
}

/// The box a click at `p` (view pixels) on a badge leads to.
pub fn marker_at(s: &Scene, z: f64, scroll: Point, view: Rect, p: Point) -> Option<usize> {
    markers(s, z, scroll, view)
        .into_iter()
        .find(|m| m.rect.contains(p))
        .map(|m| m.node)
}

fn paint_marker(c: &mut dyn Canvas, m: &Marker, accent: Color, card: Color, hair: f64) {
    let r = m.rect;
    let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
    let h = b - t;
    fill(
        c,
        round_rect_path(l, t, rr, b, h / 2.0, h / 2.0),
        blend(accent, card, 0.9),
    );
    outline(
        c,
        round_rect_path(
            l + hair / 2.0,
            t + hair / 2.0,
            rr - hair / 2.0,
            b - hair / 2.0,
            h / 2.0,
            h / 2.0,
        ),
        hair * 1.4,
        accent,
    );
    // An arrow towards the box.
    let (ux, uy) = m.dir;
    let (ax, ay) = (l + h / 2.0 + 1.0, t + h / 2.0);
    let tip = (ax + ux * 6.0, ay + uy * 6.0);
    let back = (ax - ux * 4.0, ay - uy * 4.0);
    let (nx, ny) = (-uy, ux);
    fill(
        c,
        vec![
            tip,
            (back.0 + nx * 5.0, back.1 + ny * 5.0),
            (back.0 - nx * 5.0, back.1 - ny * 5.0),
        ],
        accent,
    );
    let f = font(11);
    let label = if m.count > 1 {
        format!("{} \u{00D7}{}", m.label, m.count)
    } else {
        m.label.clone()
    };
    let x0 = r.left + r.height() + 2;
    let text = ellipsize(c, &label, r.right - x0 - 8, &f);
    c.text_rect(
        Rect::new(x0, r.top, r.right - 6, r.bottom),
        &text,
        &f,
        accent,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
}

/// A closed outline `width` wide along `path`.
pub fn outline(c: &mut dyn Canvas, mut path: Vec<PointF>, width: f64, color: Color) {
    if let Some(first) = path.first().copied() {
        path.push(first);
    }
    stroke(c, &path, width, color);
}

/// `text` cut to `width` pixels with an ellipsis when it does not fit.
pub fn ellipsize(c: &dyn Canvas, text: &str, width: i32, font: &Font) -> String {
    if c.text_width(text, font) <= width {
        return text.to_string();
    }
    let dots = '\u{2026}';
    let room = width - c.text_width("\u{2026}", font);
    let mut out = fit_text(c, text, room.max(0), font);
    while !out.is_empty() && c.text_width(&out, font) > room {
        out.pop();
    }
    format!("{}{dots}", out.trim_end())
}

// ---- the 3-state control of a box's header (collapsed / key / all) --------

/// A box that carries the 3-state control has this tag text
/// (`STATE_TAG` + the state's index 0..=2, "collapsed", "key", "all"): the
/// tag is otherwise unused by links diagrams.
pub const STATE_TAG: &str = "\u{1}box:";
/// The width and height of one pill, the gap between them (zoom 1).
pub const PILL_W: i32 = 12;
pub const PILL_H: i32 = 10;
pub const PILL_GAP: i32 = 4;
/// The width of the three pills.
pub const PILLS_W: i32 = 3 * PILL_W + 2 * PILL_GAP;

/// Gives `n` the 3-state control showing state `index` (0 collapsed, 1 key
/// properties, 2 all properties).
pub fn set_box_state(n: &mut Node, index: usize) {
    n.tags = Some(format!("{STATE_TAG}{}", index.min(2)));
}

/// The state index `n`'s control shows, `None` when it has no control.
pub fn box_state_of(n: &Node) -> Option<usize> {
    n.tags.as_deref()?.strip_prefix(STATE_TAG)?.parse().ok()
}

/// The three pills of box `n` (diagram coordinates), left to right.
pub fn pill_rects(n: &Node) -> Option<[Rect; 3]> {
    box_state_of(n)?;
    let right = n.pos.x + n.size.cx - 9;
    let top = n.pos.y + (n.header_h - PILL_H) / 2;
    let mut out = [Rect::new(0, 0, 0, 0); 3];
    for (k, r) in out.iter_mut().enumerate() {
        let left = right - PILLS_W + k as i32 * (PILL_W + PILL_GAP);
        *r = Rect::new(left, top, left + PILL_W, top + PILL_H);
    }
    Some(out)
}

/// The pill at diagram point `p`: the box and the state it stands for.  The pills are small, so the
/// hit area is generous: the whole height of the header, from a little left of the first pill to the
/// box's edge, split between the pills at the middle of each gap (the nearest pill wins).
pub fn pill_at(s: &Scene, p: Point) -> Option<(usize, usize)> {
    let i = s.node_at(p)?;
    let n = &s.nodes[i];
    let pills = pill_rects(n)?;
    if p.y < n.pos.y || p.y > n.pos.y + n.header_h {
        return None;
    }
    if p.x < pills[0].left - PILL_GAP - 2 || p.x >= n.pos.x + n.size.cx {
        return None;
    }
    // The pills are evenly spaced: the nearest center is the one.
    let pitch = PILL_W + PILL_GAP;
    let k = ((p.x - pills[0].left + pitch / 2).div_euclid(pitch)).clamp(0, 2) as usize;
    Some((i, k))
}

/// What a pill says when the pointer rests on it.
pub fn pill_tip(state: usize, current: usize) -> String {
    let what = [
        "Collapsed: the header only",
        "Key properties: the key ones and any that are bound",
        "All properties",
    ][state.min(2)];
    if state == current {
        format!("{what} (now; click to go on to the next)")
    } else {
        format!("Show {what}")
    }
}

/// Paints the pills of `n` whose box is at `r` (device pixels) at zoom `z`.
fn paint_pills(
    c: &mut dyn Canvas,
    n: &Node,
    r: Rect,
    z: f64,
    accent: Color,
    line: Color,
    header: Color,
) {
    let Some(current) = box_state_of(n) else {
        return;
    };
    let hair = 96.0 / c.pixels_per_inch().max(96) as f64;
    let zi = |v: i32| ((v as f64) * z).round() as i32;
    let right = r.right - zi(9);
    let top = r.top + zi((n.header_h - PILL_H) / 2);
    for k in 0..3 {
        let left = right - zi(PILLS_W) + zi(k as i32 * (PILL_W + PILL_GAP));
        let (l, t, rr, b) = (
            left as f64,
            top as f64,
            (left + zi(PILL_W)) as f64,
            (top + zi(PILL_H)) as f64,
        );
        let rad = (b - t) / 2.0;
        // A level meter: the pills up to the current state are filled.
        if k <= current {
            fill(
                c,
                round_rect_path(l, t, rr, b, rad, rad),
                if k == current {
                    accent
                } else {
                    blend(accent, header, 0.45)
                },
            );
        } else {
            fill(
                c,
                round_rect_path(l, t, rr, b, rad, rad),
                blend(line, header, 0.7),
            );
            outline(
                c,
                round_rect_path(l, t, rr, b, rad, rad),
                hair,
                blend(line, header, 0.25),
            );
        }
    }
}

/// What a row of a links box shows: `text`, linkable through `port`.
pub fn port_row(text: impl Into<String>, port: impl Into<String>, linked: bool) -> Row {
    let mut r = Row::plain(text);
    r.port = Some(port.into());
    r.dim = !linked;
    r
}

/// The row that shows the rest of a box's members (`more` of them), or
/// hides them again (`more == 0`).
pub fn more_row(more: usize) -> Row {
    let mut r = Row::plain(if more == 0 {
        format!("{MORE} linked only")
    } else {
        format!("{MORE} {more} more")
    });
    r.dim = true;
    r.italic = true;
    r
}

/// The row at the end of a box cut at its row limit: `hidden` rows are
/// left out (click to show them), or (`hidden == 0`, `shown_all`) the box
/// shows all of them (click to cut it again).
pub fn cap_row(hidden: usize, shown_all: usize) -> Row {
    let mut r = Row::plain(if hidden > 0 {
        format!("{MORE} +{hidden} more rows")
    } else {
        format!("{MORE} \u{2212}{shown_all} rows (show fewer)")
    });
    r.dim = true;
    r.italic = true;
    r
}

/// Whether `row` is a box's [`cap_row`].
pub fn is_cap_row(row: &Row) -> bool {
    row.port.is_none()
        && (row.text.starts_with(&format!("{MORE} +"))
            || row.text.starts_with(&format!("{MORE} \u{2212}")))
}

/// Whether `row` is a box's [`more_row`].
pub fn is_more_row(row: &Row) -> bool {
    row.port.is_none() && row.text.starts_with(MORE) && !is_cap_row(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::graphics::RecordingCanvas;

    #[test]
    fn strokes_are_filled_paths_with_one_orientation() {
        let mut c = RecordingCanvas::new();
        stroke(
            &mut c,
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)],
            2.0,
            Color::Rgb(0, 0, 0),
        );
        // Every polygon of the one recorded path fill runs the same way (positive area), so the
        // non-zero rule adds the pieces up instead of canceling them.
        let [op] = &c.ops[..] else {
            panic!("one path fill: {:?}", c.ops)
        };
        let polys = op.split_once('[').unwrap().1.split_once(']').unwrap().0;
        for poly in polys.split(" | ") {
            let pts: Vec<PointF> = poly
                .split(' ')
                .map(|p| {
                    let (x, y) = p.split_once(',').unwrap();
                    (x.parse().unwrap(), y.parse().unwrap())
                })
                .collect();
            assert!(signed_area(&pts) > 0.0, "{poly}");
        }
        assert!(signed_area(&octagon((0.0, 0.0), 1.0)) > 0.0);
    }
}
