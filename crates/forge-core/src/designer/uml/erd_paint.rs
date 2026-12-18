//! How the Data Diagram draws ([`DiagramKind::Erd`](super::diagram::DiagramKind)):
//! the Bindings Designer's look ([`super::links`]: rounded boxes with a
//! soft shadow, a colored header with the component's palette glyph)
//! for a data module's tables, views and queries, one row per column with
//! its keys (a gold key for the primary key, a blue link for a foreign
//! key), its name and its type at the right, dimmed; and the foreign keys
//! as smooth curves from the referencing column to the referenced one,
//! with crow's feet: many (and zero or more) at the referencing side, one
//! (or zero or one, when the column may be null) at the referenced side.
//! A query's lines to the tables it reads are dashed.  Hairlines are one
//! device pixel at any DPI; everything else scales with the zoom.

use ccl::graphics::{Canvas, PenStyle, PointF, TextMetrics, bezier_points, round_rect_path};
use ccl::types::*;

use super::links::{self, LinkPaint, blend, circle, ellipsize, fill, outline, stroke};
use super::scene::{CPAD, Edge, EdgeKind, Node, NodeKind, Scene};
use super::view::colors;

/// The text size (points, at zoom 1).
pub const FONT_SIZE: i32 = 9;
pub const HEADER_H: i32 = 32;
pub const ROW_PAD: i32 = 8;
pub const SIDE_PAD: i32 = 12;
/// The keys' column at the left of the rows: a slot for the primary key's
/// key, one for the foreign key's link.
pub const ICON_W: i32 = 30;
/// Between a column's name and its type.
pub const TYPE_GAP: i32 = 20;
pub const RADIUS: f64 = 7.0;
pub const MIN_W: i32 = 180;
pub const MAX_W: i32 = 400;
/// The smallest text size (points) a table name is drawn at when zoomed far out, and the width
/// (pixels) a box needs to show any of it.
pub const MIN_NAME_SIZE: i32 = 7;
const MIN_NAME_ROOM: i32 = 24;
/// What a nullable column's type is followed by.
pub const NULLABLE: &str = "?";

fn font(size: i32) -> Font {
    links::font(size)
}

/// A text shortened to a width: (text, width, font size, style, dpi).
type EllipsizedKey = (String, i32, i32, u8, i32);

thread_local! {
    /// Measured and shortened texts, by (text, width, font size, style, dpi):
    /// painting asks the same questions every frame of a drag.
    static ELLIPSIZED: std::cell::RefCell<std::collections::HashMap<EllipsizedKey, String>> = Default::default();
    static WIDTHS: std::cell::RefCell<std::collections::HashMap<(String, i32, u8, i32), i32>> = Default::default();
}

fn style_key(f: &Font) -> u8 {
    [
        FontStyle::Bold,
        FontStyle::Italic,
        FontStyle::Underline,
        FontStyle::StrikeOut,
    ]
    .iter()
    .enumerate()
    .fold(0u8, |a, (i, st)| a | ((f.style.contains(*st) as u8) << i))
}

/// [`links::ellipsize`], remembered.
fn ell(c: &dyn Canvas, text: &str, width: i32, f: &Font) -> String {
    let key = (
        text.to_string(),
        width,
        f.size,
        style_key(f),
        c.pixels_per_inch(),
    );
    if let Some(v) = ELLIPSIZED.with(|m| m.borrow().get(&key).cloned()) {
        return v;
    }
    let v = ellipsize(c, text, width, f);
    ELLIPSIZED.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 40_000 {
            m.clear();
        }
        m.insert(key, v.clone());
    });
    v
}

/// `c.text_width`, remembered.
fn twc(c: &dyn Canvas, text: &str, f: &Font) -> i32 {
    let key = (text.to_string(), f.size, style_key(f), c.pixels_per_inch());
    if let Some(v) = WIDTHS.with(|m| m.borrow().get(&key).copied()) {
        return v;
    }
    let v = c.text_width(text, f);
    WIDTHS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 40_000 {
            m.clear();
        }
        m.insert(key, v);
    });
    v
}

/// The small word at the right of a header (`VIEW`, `QUERY`, `MISSING`).
pub fn badge(n: &Node) -> Option<&'static str> {
    if n.alert {
        return Some("MISSING");
    }
    match n.kind {
        NodeKind::View => Some("VIEW"),
        NodeKind::Query => Some("QUERY"),
        _ => None,
    }
}

/// Sizes a box of the Data Diagram from its text (and sets its row and
/// header heights for [`Node::compartment_boxes`]).
pub fn measure(n: &mut Node, m: &dyn TextMetrics) {
    let f = font(FONT_SIZE);
    let fb = f.clone().with_style(FontStyle::Bold);
    let fi = f.clone().with_style(FontStyle::Italic);
    let fs = font(FONT_SIZE - 1);
    let fbadge = font(FONT_SIZE - 2).with_style(FontStyle::Bold);
    n.header_h = HEADER_H;
    n.row_h = m.text_height(&f) + ROW_PAD;
    let sub = n.tags.as_deref().unwrap_or("");
    let mut w = 2 * SIDE_PAD
        + 22
        + m.text_width(&n.title, &fb)
        + if sub.is_empty() {
            0
        } else {
            8 + m.text_width(sub, &fs)
        };
    if let Some(b) = badge(n) {
        w += 10 + m.text_width(b, &fbadge) + 12;
    }
    for c in &n.compartments {
        for r in c {
            let name = m.text_width(&r.text, if r.italic { &fi } else { &f });
            let detail = r
                .detail
                .as_deref()
                .map_or(0, |d| TYPE_GAP + m.text_width(d, &fs));
            let null = if r.column.is_some_and(|c| c.nullable) {
                2 + m.text_width(NULLABLE, &fs)
            } else {
                0
            };
            w = w.max(2 * SIDE_PAD + ICON_W + name + detail + null);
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

/// The header color of a box by its kind (`alert`: gone from the
/// database).
pub fn header_color(kind: NodeKind, alert: bool) -> Color {
    ccl::styles::adapt(if alert {
        Color::Rgb(252, 230, 230)
    } else {
        match kind {
            NodeKind::View => Color::Rgb(220, 243, 236),
            NodeKind::Query => Color::Rgb(238, 232, 252),
            _ => Color::Rgb(225, 236, 252),
        }
    })
}

/// The accent of a box's kind (its header's line, its badge).
pub fn kind_accent(kind: NodeKind, alert: bool) -> Color {
    ccl::styles::adapt(if alert {
        colors::ALERT
    } else {
        match kind {
            NodeKind::View => Color::Rgb(22, 140, 112),
            NodeKind::Query => Color::Rgb(124, 84, 204),
            _ => Color::Rgb(46, 110, 206),
        }
    })
}

/// The primary key's gold.
pub fn key_color() -> Color {
    ccl::styles::adapt(Color::Rgb(206, 150, 18))
}

/// The foreign key's blue.
pub fn link_color() -> Color {
    ccl::styles::adapt(Color::Rgb(52, 116, 214))
}

/// The color of a line.
pub fn edge_color(e: &Edge) -> Color {
    if e.alert {
        return ccl::styles::adapt(colors::ALERT);
    }
    ccl::styles::adapt(match e.kind {
        EdgeKind::Reads => Color::Rgb(140, 108, 210),
        _ => Color::Rgb(96, 112, 140),
    })
}

/// A key `s` pixels long centered at `(cx, cy)`, lying down: a ring (with
/// its hole in `back`), a shaft and two teeth.
fn key_glyph(c: &mut dyn Canvas, cx: f64, cy: f64, s: f64, color: Color, back: Color) {
    let bow = (cx - s * 0.27, cy);
    let r = s * 0.25;
    let t = s * 0.14;
    stroke(c, &[(bow.0 + r * 0.6, cy), (cx + s * 0.5, cy)], t, color);
    stroke(
        c,
        &[(cx + s * 0.42, cy), (cx + s * 0.42, cy + s * 0.24)],
        t,
        color,
    );
    stroke(
        c,
        &[(cx + s * 0.22, cy), (cx + s * 0.22, cy + s * 0.18)],
        t,
        color,
    );
    fill(c, circle(bow, r), color);
    fill(c, circle(bow, r * 0.42), back);
}

/// A capsule's outline: center, half length, radius, direction.
fn capsule(cx: f64, cy: f64, half: f64, r: f64, ux: f64, uy: f64) -> Vec<PointF> {
    let (nx, ny) = (-uy, ux);
    let mut pts = Vec::new();
    let steps = 10;
    for (sx, sy, from) in [
        (cx + ux * half, cy + uy * half, -std::f64::consts::FRAC_PI_2),
        (cx - ux * half, cy - uy * half, std::f64::consts::FRAC_PI_2),
    ] {
        for i in 0..=steps {
            let a = from + std::f64::consts::PI * i as f64 / steps as f64;
            // Around the end: along the normal, through the axis' direction.
            let (ca, sa) = (a.cos(), a.sin());
            pts.push((sx + (ux * ca - nx * sa) * r, sy + (uy * ca - ny * sa) * r));
        }
    }
    pts.push(pts[0]);
    pts
}

/// A chain link `s` pixels across centered at `(cx, cy)`: two capsules
/// hooked into each other on the diagonal.
fn link_glyph(c: &mut dyn Canvas, cx: f64, cy: f64, s: f64, color: Color) {
    let (ux, uy) = (
        std::f64::consts::FRAC_1_SQRT_2,
        -std::f64::consts::FRAC_1_SQRT_2,
    );
    let w = (s * 0.13).max(0.9);
    let off = s * 0.17;
    for k in [-1.0, 1.0] {
        stroke(
            c,
            &capsule(
                cx + ux * off * k,
                cy + uy * off * k,
                s * 0.17,
                s * 0.16,
                ux,
                uy,
            ),
            w,
            color,
        );
    }
}

/// The unit vector from `a` to `b` and its normal.
fn unit(a: PointF, b: PointF) -> (PointF, PointF) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
    ((dx / l, dy / l), (-dy / l, dx / l))
}

/// A small open circle at `p`: filled with `back`, ringed with `color`.
fn ring(c: &mut dyn Canvas, p: PointF, r: f64, w: f64, color: Color, back: Color) {
    fill(c, circle(p, r + w / 2.0), color);
    fill(c, circle(p, (r - w / 2.0).max(0.5)), back);
}

/// How a line's end markers are drawn: at zoom `z`, `w` wide, in
/// `color`, rings filled with `back`.
#[derive(Clone, Copy)]
struct MarkerPen {
    z: f64,
    w: f64,
    color: Color,
    back: Color,
}

/// The many end at `p` (on the box), the line leaving along `u` (`n` its
/// normal): a crow's foot, and a ring before it (zero or more).
fn crow_foot(c: &mut dyn Canvas, p: PointF, u: PointF, n: PointF, pen: MarkerPen) {
    let MarkerPen { z, w, color, back } = pen;
    let len = 11.0 * z;
    let spread = 5.5 * z;
    let j = (p.0 + u.0 * len, p.1 + u.1 * len);
    for k in [-1.0, 0.0, 1.0] {
        stroke(
            c,
            &[j, (p.0 + n.0 * spread * k, p.1 + n.1 * spread * k)],
            w,
            color,
        );
    }
    ring(
        c,
        (p.0 + u.0 * (len + 5.0 * z), p.1 + u.1 * (len + 5.0 * z)),
        3.2 * z,
        w,
        color,
        back,
    );
}

/// The one end at `p`: two bars (exactly one), or a bar and a ring (zero
/// or one: the referencing columns may be null).
fn one_end(c: &mut dyn Canvas, p: PointF, u: PointF, n: PointF, optional: bool, pen: MarkerPen) {
    let MarkerPen { z, w, color, back } = pen;
    let half = 5.5 * z;
    let bar = |c: &mut dyn Canvas, at: f64| {
        let m = (p.0 + u.0 * at, p.1 + u.1 * at);
        stroke(
            c,
            &[
                (m.0 + n.0 * half, m.1 + n.1 * half),
                (m.0 - n.0 * half, m.1 - n.1 * half),
            ],
            w,
            color,
        );
    };
    bar(c, 6.0 * z);
    if optional {
        ring(
            c,
            (p.0 + u.0 * 14.0 * z, p.1 + u.1 * 14.0 * z),
            3.2 * z,
            w,
            color,
            back,
        );
    } else {
        bar(c, 10.5 * z);
    }
}

/// Whether line `e` is the one hovered or selected, or ends at the
/// hovered row.
fn rows_of(e: &Edge) -> impl Iterator<Item = (usize, (usize, usize))> + '_ {
    let from = e
        .from_rows
        .iter()
        .map(move |r| (e.from, *r))
        .chain(e.from_row.map(|r| (e.from, r)));
    let to = e
        .to_rows
        .iter()
        .map(move |r| (e.to, *r))
        .chain(e.to_row.map(|r| (e.to, r)));
    from.chain(to)
}

/// The stretches of the polyline `pts` whose segments come near `vr`
/// (a segment's box meets it): each a run of consecutive points.
fn view_runs(pts: &[PointF], vr: Rect) -> Vec<Vec<PointF>> {
    let (l, t, r, b) = (
        vr.left as f64,
        vr.top as f64,
        vr.right as f64,
        vr.bottom as f64,
    );
    let mut out: Vec<Vec<PointF>> = Vec::new();
    let mut cur: Vec<PointF> = Vec::new();
    for w in pts.windows(2) {
        let (a, q) = (w[0], w[1]);
        let seen = a.0.max(q.0) >= l && a.0.min(q.0) <= r && a.1.max(q.1) >= t && a.1.min(q.1) <= b;
        if seen {
            if cur.is_empty() {
                cur.push(a);
            }
            cur.push(q);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    for run in &mut out {
        *run = simplify(run, 0.2);
    }
    out
}

/// `pts` without the points that lie within `tol` pixels of the line
/// between their neighbors kept (Douglas-Peucker): a flat stretch of a
/// curve becomes one segment.
fn simplify(pts: &[PointF], tol: f64) -> Vec<PointF> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut far, mut at) = (0.0, 0);
        for i in a + 1..b {
            let d = super::scene::seg_dist(pts[i], pts[a], pts[b]);
            if d > far {
                far = d;
                at = i;
            }
        }
        if far > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    pts.iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(p, _)| *p)
        .collect()
}

/// Whether the cubic Bezier `p` may come within `vr` (conservative: it
/// stays inside its control points' box, so a miss is certain).
fn curve_meets(p: [PointF; 4], vr: Rect, depth: u32) -> bool {
    let (l, t, r, b) = (
        vr.left as f64,
        vr.top as f64,
        vr.right as f64,
        vr.bottom as f64,
    );
    let (lx, hx) = (
        p.iter().map(|q| q.0).fold(f64::MAX, f64::min),
        p.iter().map(|q| q.0).fold(f64::MIN, f64::max),
    );
    let (ly, hy) = (
        p.iter().map(|q| q.1).fold(f64::MAX, f64::min),
        p.iter().map(|q| q.1).fold(f64::MIN, f64::max),
    );
    if hx < l || lx > r || hy < t || ly > b {
        return false;
    }
    // Inside the view entirely, or small enough to call it a hit.
    if depth >= 12 || (hx - lx).max(hy - ly) < 24.0 || (lx >= l && hx <= r && ly >= t && hy <= b) {
        return true;
    }
    let mid = |a: PointF, c: PointF| ((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0);
    let (ab, bc, cd) = (mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3]));
    let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
    let m = mid(abc, bcd);
    curve_meets([p[0], ab, abc, m], vr, depth + 1) || curve_meets([m, bcd, cd, p[3]], vr, depth + 1)
}

/// Draws a Data Diagram scene: `z` the zoom, `scroll` the diagram point
/// at the canvas's top-left, `selected` boxes, `hover` a box and its row,
/// and the view's hovered and selected line.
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
    let fbadge = font((fsize - 2).max(4)).with_style(FontStyle::Bold);
    let back = ccl::styles::adapt(colors::BACK);
    let card = ccl::styles::adapt(Color::Rgb(255, 255, 255));
    let border = ccl::styles::adapt(Color::Rgb(188, 196, 210));
    let text = ccl::styles::adapt(colors::TEXT);
    let dim = ccl::styles::adapt(colors::DIM);
    let accent = ccl::styles::adapt(colors::ACCENT);
    let alert = ccl::styles::adapt(colors::ALERT);
    let visible = |r: Rect| !r.intersect(&view.inflate(60, 60)).is_empty();

    // Which lines stand out: the hovered and the selected one, those of
    // the hovered or selected box, those ending at the hovered row.
    let hover_row = hover.and_then(|(i, r)| r.map(|r| (i, r)));
    let near = |i: usize| selected.contains(&i) || hover.is_some_and(|h| h.0 == i);
    let at_row = |e: &Edge| hover_row.is_some_and(|h| rows_of(e).any(|r| r == h));
    let mut lit: Vec<(usize, (usize, usize))> = Vec::new();
    for (k, e) in s.edges.iter().enumerate() {
        if extra.hover_edge == Some(k) || extra.selected_edge == Some(k) || at_row(e) {
            lit.extend(rows_of(e));
        }
    }

    // Lines under the boxes; the ones standing out last, over the others.
    let hots: Vec<bool> = s
        .edges
        .iter()
        .enumerate()
        .map(|(k, e)| {
            extra.selected_edge == Some(k)
                || extra.hover_edge == Some(k)
                || near(e.from)
                || near(e.to)
                || at_row(e)
        })
        .collect();
    let hot = |k: usize| hots[k];
    let vr = view.inflate(60, 60);
    let in_view = |a: PointF| {
        a.0 >= vr.left as f64
            && a.0 <= vr.right as f64
            && a.1 >= vr.top as f64
            && a.1 <= vr.bottom as f64
    };
    for (k, e) in s
        .edges
        .iter()
        .enumerate()
        .filter(|(k, _)| !hots[*k])
        .chain(s.edges.iter().enumerate().filter(|(k, _)| hots[*k]))
    {
        let Some(cv) = s.link_curve(e) else { continue };
        let p: [PointF; 4] = [
            tf(cv[0].0, cv[0].1),
            tf(cv[1].0, cv[1].1),
            tf(cv[2].0, cv[2].1),
            tf(cv[3].0, cv[3].1),
        ];
        // Most lines are long and far from the view: the curve is halved
        // until its control box misses the view or is small.
        if !curve_meets(p, vr, 0) {
            continue;
        }
        let sel = extra.selected_edge == Some(k);
        let is_hot = hot(k);
        let base = edge_color(e);
        let color = if sel || (is_hot && !e.alert) {
            accent
        } else {
            base
        };
        let reads = e.kind == EdgeKind::Reads;
        let width = (if sel {
            2.4
        } else if is_hot {
            1.9
        } else if reads {
            1.1
        } else {
            1.3
        }) * z.max(0.6);
        if z < 0.35 && !sel {
            // Too small for markers and widths: a plain hairline, from the
            // curve's ends and its middle.
            let mid = (
                (p[0].0 + 3.0 * p[1].0 + 3.0 * p[2].0 + p[3].0) / 8.0,
                (p[0].1 + 3.0 * p[1].1 + 3.0 * p[2].1 + p[3].1) / 8.0,
            );
            let q = |a: PointF| Point::new(a.0.round() as i32, a.1.round() as i32);
            c.polyline(
                &[q(p[0]), q(p[1]), q(mid), q(p[2]), q(p[3])],
                color,
                PenStyle::Solid,
            );
            continue;
        }
        let pts = bezier_points(p[0], p[1], p[2], p[3]);
        // Only the stretches near the view are stroked: a long line across
        // a big diagram would otherwise cost its whole length.
        let runs = view_runs(&pts, vr);
        let (end0, end3) = (in_view(p[0]), in_view(p[3]));
        if runs.is_empty() && !end0 && !end3 {
            continue;
        }
        if sel {
            // A soft halo under a selected line.
            for run in &runs {
                stroke(c, run, width + 5.0 * z.max(0.6), blend(accent, back, 0.82));
            }
        }
        if reads {
            let on = (5.0 * z).max(3.0);
            let off = (4.0 * z).max(2.0);
            // The dashes keep their phase from the line's start.
            for run in ccl::graphics::dash_runs(&pts, false, Some(&[on, off])) {
                if run.iter().any(|&q| in_view(q)) {
                    stroke(c, &run, width, color);
                }
            }
            // An arrowhead at the table read.
            let head = (8.0 * z).max(5.0);
            links::arrowhead(c, p[2], p[3], head, head * 0.85, color);
            continue;
        }
        for run in &runs {
            stroke(c, run, width, color);
        }
        // The ends' markers: their own width, a little finer than a hot line.
        let mw = (if is_hot || sel { 1.6 } else { 1.25 }) * z.max(0.6);
        let (u0, n0) = unit(p[0], p[1]);
        let (u3, n3) = unit(p[3], p[2]);
        if z >= 0.35 {
            let pen = MarkerPen {
                z,
                w: mw,
                color,
                back,
            };
            if end0 {
                crow_foot(c, p[0], u0, n0, pen);
            }
            if end3 {
                one_end(
                    c,
                    p[3],
                    u3,
                    n3,
                    e.multiplicity.as_deref() == Some("0..1"),
                    pen,
                );
            }
            // Pin names: always when the line stands out, else at a readable zoom.
            if (is_hot || sel || z >= 0.85) && (e.from_pin.is_some() || e.to_pin.is_some()) {
                let fp = font(((8.0 * z).round() as i32).max(6));
                for (pin, at, u) in [(&e.from_pin, p[0], u0), (&e.to_pin, p[3], u3)] {
                    let Some(name) = pin else { continue };
                    if !in_view(at) {
                        continue;
                    }
                    let (tw, th) = (c.text_width(name, &fp), c.text_height(&fp));
                    // Beside the line's end, outside the box (left of a line that leaves leftwards).
                    let x = if u.0 < 0.0 {
                        at.0 - tw as f64 - 6.0 * z
                    } else {
                        at.0 + 6.0 * z
                    };
                    let r = Rect::new(
                        x.round() as i32 - 2,
                        (at.1 - th as f64 - 2.0 * z).round() as i32,
                        x.round() as i32 + tw + 2,
                        (at.1 - 2.0 * z).round() as i32 + 1,
                    );
                    fill(
                        c,
                        round_rect_path(
                            r.left as f64,
                            r.top as f64,
                            r.right as f64,
                            r.bottom as f64,
                            3.0,
                            3.0,
                        ),
                        blend(card, back, 0.9),
                    );
                    c.text_out(
                        Point::new(r.left + 2, r.top),
                        name,
                        &fp,
                        if is_hot || sel { accent } else { dim },
                    );
                }
            }
        }
    }

    // The boxes.
    let rad = RADIUS * z;
    let mut glyphs: Vec<(String, ccl::graphics::Image)> = Vec::new();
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
        // A soft shadow: a few rings, lighter outwards.
        let rings: &[(f64, f64)] = if z >= 0.6 {
            &[(3.0, 0.93), (2.0, 0.86), (1.0, 0.78)]
        } else if z >= 0.35 {
            &[(1.5, 0.86)]
        } else {
            &[]
        };
        for &(k, a) in rings {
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
        if z < 0.3 {
            // Too small to read: a flat card with its colored header.
            let hh = (n.header_h as f64 * z).round().max(2.0) as i32;
            c.fill_rect(
                Rect::new(
                    r.left + 1,
                    r.top + 1,
                    r.right - 1,
                    (r.top + hh).min(r.bottom - 1),
                ),
                header_color(n.kind, n.alert),
            );
            outline(
                c,
                round_rect_path(
                    l + hair / 2.0,
                    t + hair / 2.0,
                    rr - hair / 2.0,
                    b - hair / 2.0,
                    rad,
                    rad,
                ),
                if sel { 2.0 * hair.max(0.5) + 0.5 } else { hair },
                if sel { accent } else { border },
            );
            // The name at the smallest readable size: in the header when that is tall enough, else
            // just under it; a box too small for even that is named by the hover tooltip.
            let fmin = font(MIN_NAME_SIZE).with_style(FontStyle::Bold);
            let th = c.text_height(&fmin);
            let room = r.width() - 6;
            let top = if hh >= th { r.top } else { r.top + hh + 1 };
            if room >= MIN_NAME_ROOM && top + th < r.bottom {
                let title = ell(c, &n.title, room, &fmin);
                c.text_rect(
                    Rect::new(r.left + 3, top, r.right - 3, top + th),
                    &title,
                    &fmin,
                    if n.alert { alert } else { text },
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
            continue;
        }
        // The header: the kind's color, its top corners rounded.
        let hh = (n.header_h as f64 * z).round();
        let hc = header_color(n.kind, n.alert);
        let ka = kind_accent(n.kind, n.alert);
        let mut head = round_rect_path(l, t, rr, t + hh + rad, rad, rad);
        head.retain(|p| p.1 <= t + hh + 0.01);
        head.push((l, t + hh));
        head.push((rr, t + hh));
        fill(c, head, hc);
        stroke(
            c,
            &[(l + 0.5, t + hh), (rr - 0.5, t + hh)],
            hair,
            blend(ka, hc, 0.55),
        );
        // Glyph, table name, the dataset's name, the badge.
        let gx = r.left + zi(SIDE_PAD - 3);
        let mut x = gx;
        if z >= 0.55 {
            let st = n.stereotype.as_deref().unwrap_or("");
            let gi = match glyphs.iter().position(|(k, _)| k == st) {
                Some(gi) => gi,
                None => {
                    let g = ccl::glyphs::class_glyph(st);
                    let g = ccl::styles::adapt_image(&g)
                        .map(|g| (*g).clone())
                        .unwrap_or(g);
                    glyphs.push((st.to_string(), g));
                    glyphs.len() - 1
                }
            };
            let g = &glyphs[gi].1;
            let gs = (16.0 * z).round() as i32;
            let gy = r.top + ((hh as i32) - gs) / 2;
            if (z - 1.0).abs() < 0.01 {
                c.draw_image(Point::new(gx, gy), g);
            } else {
                c.draw_image_ex(
                    Rect::new(gx, gy, gx + gs, gy + gs),
                    g,
                    Rect::new(0, 0, g.width, g.height),
                    255,
                    ccl::graphics::ImageFilter::Bilinear,
                );
            }
            x += gs + zi(6);
        }
        let mut right = r.right - zi(SIDE_PAD - 3);
        if let Some(word) = badge(n).filter(|_| z >= 0.45) {
            let (bw, bh) = (
                twc(c, word, &fbadge) as f64 + 10.0 * z,
                c.text_height(&fbadge) as f64 + 3.0 * z,
            );
            let bl = right as f64 - bw;
            let bt = t + (hh - bh) / 2.0;
            fill(
                c,
                round_rect_path(bl, bt, bl + bw, bt + bh, bh / 2.0, bh / 2.0),
                blend(ka, hc, 0.84),
            );
            c.text_rect(
                Rect::new(
                    bl.round() as i32,
                    bt.round() as i32,
                    (bl + bw).round() as i32,
                    (bt + bh).round() as i32,
                ),
                word,
                &fbadge,
                blend(ka, text, 0.3),
                Alignment::Center,
                TextLayout::Center,
            );
            right = bl.round() as i32 - zi(8);
        }
        let avail = right - x;
        let title = ell(c, &n.title, avail, &fb);
        let tw = twc(c, &title, &fb);
        c.text_rect(
            Rect::new(x, r.top, x + tw + 2, r.top + hh as i32),
            &title,
            &fb,
            if n.alert { alert } else { text },
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if let Some(sub) = n.tags.as_deref() {
            let rest = avail - tw - zi(8);
            if rest > zi(24) {
                let sub = ell(c, sub, rest, &fs);
                c.text_rect(
                    Rect::new(x + tw + zi(8), r.top + zi(1), right, r.top + hh as i32),
                    &sub,
                    &fs,
                    dim,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        // Rows.
        for (ci, (top, _h)) in n.compartment_boxes().into_iter().enumerate() {
            for (ri, row) in n.compartments[ci].iter().enumerate() {
                let ry = r.top + zi(top + CPAD + ri as i32 * n.row_h);
                let rh = zi(n.row_h);
                if ry + rh < view.top - 8 || ry > view.bottom + 8 {
                    continue;
                }
                let is_lit = lit.contains(&(i, (ci, ri)));
                let hovered = hover == Some((i, Some((ci, ri))));
                let band = Rect::new(r.left + 1, ry, r.right - 1, ry + rh);
                if is_lit || (hovered && row.port.is_some()) {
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
                        blend(accent, card, if is_lit { 0.86 } else { 0.93 }),
                    );
                }
                let col = row.column.unwrap_or_default();
                let color = if col.missing {
                    alert
                } else if row.dim {
                    dim
                } else {
                    text
                };
                let cy = ry as f64 + rh as f64 / 2.0;
                let slot = r.left as f64 + SIDE_PAD as f64 * z;
                if z >= 0.45 {
                    let bg = if is_lit {
                        blend(accent, card, 0.86)
                    } else if hovered && row.port.is_some() {
                        blend(accent, card, 0.93)
                    } else {
                        card
                    };
                    if col.pk {
                        key_glyph(
                            c,
                            slot + 6.0 * z,
                            cy,
                            12.0 * z,
                            if col.missing { alert } else { key_color() },
                            bg,
                        );
                    }
                    if col.fk {
                        link_glyph(
                            c,
                            slot + 21.0 * z,
                            cy,
                            12.0 * z,
                            if col.missing { alert } else { link_color() },
                        );
                    }
                }
                if fsize < 5 {
                    // Text this small is not readable: a bar the length of
                    // the name stands for it, and the layout work is skipped.
                    let w = ((row.text.chars().count() as f64 * fsize as f64 * 0.55) as i32)
                        .min(r.right - zi(SIDE_PAD) - (r.left + zi(SIDE_PAD + ICON_W)));
                    let bh = (rh / 3).max(1);
                    c.fill_rect(
                        Rect::new(
                            r.left + zi(SIDE_PAD + ICON_W),
                            ry + (rh - bh) / 2,
                            r.left + zi(SIDE_PAD + ICON_W) + w.max(1),
                            ry + (rh - bh) / 2 + bh,
                        ),
                        blend(color, card, 0.55),
                    );
                    continue;
                }
                let mut font = f.clone();
                if row.italic {
                    font = font.with_style(FontStyle::Italic);
                }
                let tx = r.left + zi(SIDE_PAD + ICON_W);
                let mut tr = r.right - zi(SIDE_PAD);
                // The type at the right (a nullable column's with its mark).
                if let Some(d) = row.detail.as_deref() {
                    if col.nullable {
                        let qw = twc(c, NULLABLE, &fs);
                        c.text_rect(
                            Rect::new(tr - qw, ry, tr, ry + rh),
                            NULLABLE,
                            &fs,
                            if col.missing {
                                alert
                            } else {
                                blend(accent, card, 0.25)
                            },
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                        tr -= qw + zi(2);
                    }
                    let room = (tr - tx - twc(c, &row.text, &font) - zi(TYPE_GAP)).max(zi(30));
                    let d = ell(c, d, room, &fs);
                    let dw = twc(c, &d, &fs);
                    c.text_rect(
                        Rect::new(tr - dw, ry, tr, ry + rh),
                        &d,
                        &fs,
                        if col.missing {
                            blend(alert, card, 0.2)
                        } else {
                            dim
                        },
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    tr -= dw + zi(TYPE_GAP);
                }
                let label = ell(c, &row.text, (tr - tx).max(zi(20)), &font);
                c.text_rect(
                    Rect::new(tx, ry, tr.max(tx + zi(20)), ry + rh),
                    &label,
                    &font,
                    color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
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
        } else if n.alert {
            outline(c, path, hair * 1.5, blend(alert, border, 0.3));
        } else if hover.is_some_and(|h| h.0 == i) {
            outline(c, path, hair * 1.5, blend(accent, border, 0.45));
        } else {
            outline(c, path, hair, border);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::{ColumnMarks, Node, Row};
    use super::*;
    use ccl::graphics::{MonospaceMetrics, RecordingCanvas};
    use std::time::Duration;

    /// The CPU time of the calling thread.  The paint is single-threaded work: its CPU time is
    /// what it costs, while the wall time also counts the waits for a core on a loaded machine.
    /// (The wall time where there is no such clock.)
    fn thread_cpu() -> Duration {
        #[cfg(unix)]
        {
            let mut ts = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: `ts` is a valid place for the result; the clock exists on every Unix we build for.
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
            Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
        }
        #[cfg(not(unix))]
        {
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            START.get_or_init(std::time::Instant::now).elapsed()
        }
    }

    /// Milliseconds of this thread's CPU time since `start` (a [`thread_cpu`] reading).
    fn cpu_ms_since(start: Duration) -> f64 {
        (thread_cpu() - start).as_secs_f64() * 1000.0
    }

    /// 300 tables of 8 columns in a 20-wide grid, 600 foreign keys.
    fn big_scene() -> Scene {
        let m = MonospaceMetrics {
            cell: Size::new(7, 15),
        };
        let mut s = Scene {
            kind: crate::designer::uml::diagram::DiagramKind::Erd,
            nodes: Vec::new(),
            edges: Vec::new(),
            groups: Vec::new(),
            compact: false,
            ..Default::default()
        };
        for i in 0..300 {
            let rows: Vec<Row> = (0..8)
                .map(|r| {
                    let mut row = Row::plain(format!("column_{r}_of_table_{i}"));
                    row.detail = Some("varchar(60)".into());
                    row.port = Some(format!("c{r}"));
                    row.column = Some(ColumnMarks {
                        pk: r == 0,
                        fk: r == 3,
                        nullable: r % 2 == 1,
                        missing: false,
                    });
                    row
                })
                .collect();
            let mut n = Node {
                key: format!("t{i}"),
                kind: NodeKind::Table,
                title: format!("table_{i}"),
                stereotype: Some("table".into()),
                template: None,
                tags: Some("dbo".into()),
                compartments: vec![rows],
                group: String::new(),
                at: None,
                pos: Point::new((i % 20) * 480, (i / 20) * 320),
                size: Size::new(0, 0),
                alert: false,
                header_h: 0,
                row_h: 0,
                focus: false,
            };
            measure(&mut n, &m);
            s.nodes.push(n);
        }
        for k in 0..600usize {
            let (a, b) = (k % 300, (k * 7 + 13) % 300);
            let mut e = Edge::new(a, b, EdgeKind::ForeignKey);
            e.from_row = Some((0, 3));
            e.to_row = Some((0, 0));
            s.edges.push(e);
        }
        s
    }

    fn frame(s: &Scene, z: f64, scroll: Point, sel: &[usize]) -> usize {
        let mut c = RecordingCanvas::new();
        paint(
            &mut c,
            s,
            z,
            scroll,
            sel,
            None,
            Rect::new(0, 0, 1400, 900),
            &LinkPaint::default(),
        );
        c.ops.len()
    }

    /// Upper bounds on the draw calls of one frame of [`big_scene`] at zoom
    /// 1.0, 0.5 and 0.2.
    const OPS_MAX: [usize; 3] = [1800, 3100, 4300];

    /// Benchmark-style: the cost of a drag step (move a box, repaint, hit
    /// test) on a big diagram stays bounded; the numbers print with
    /// `--nocapture`.  The cost is the thread's CPU time, so other work on
    /// the machine does not count.
    #[test]
    fn drag_steps_on_a_big_diagram_are_cheap() {
        let mut s = big_scene();
        let _ = frame(&s, 1.0, Point::new(0, 0), &[]);
        let steps = 20;
        // Times: generous (2.5x and more over what was measured, since CI
        // machines vary), yet below what the unculled painter took
        // (release 97 / 142 ms, debug 178 / 279 ms at zoom 1.0 / 0.5).
        let (b1, b2, b3) = if cfg!(debug_assertions) {
            (120.0, 150.0, 150.0)
        } else {
            (45.0, 60.0, 60.0)
        };
        let bounds = [b1, b2, b3];
        let mut worst = [f64::MAX; 3];
        let mut ops_at = [0usize; 3];
        for (zi, z) in [1.0, 0.5, 0.2].into_iter().enumerate() {
            // Other tests running at once still slow the CPU a little (shared caches and cores):
            // the best of up to three runs is what the code costs, and a quiet machine stops
            // after the first.
            for _ in 0..3 {
                let t = thread_cpu();
                for k in 0..steps {
                    s.nodes[42].pos = Point::new(42 % 20 * 480 + k * 8, 2 * 320 + k * 8);
                    let ops = frame(&s, z, Point::new(0, 0), &[42]);
                    assert!(ops > 0);
                    ops_at[zi] = ops;
                }
                worst[zi] = worst[zi].min(cpu_ms_since(t) / steps as f64);
                if worst[zi] < bounds[zi] {
                    break;
                }
            }
        }
        // Where the time goes: the boxes alone, the lines alone.
        let mut parts = [0f64; 2];
        for (pi, keep_edges) in [false, true].into_iter().enumerate() {
            let mut p = big_scene();
            if keep_edges {
                p.nodes
                    .iter_mut()
                    .for_each(|n| n.pos = Point::new(-100000, -100000));
                for (k, n) in p.nodes.iter_mut().enumerate().take(300) {
                    n.pos = Point::new((k % 20) as i32 * 480, (k / 20) as i32 * 320);
                }
            } else {
                p.edges.clear();
            }
            let t = thread_cpu();
            for _ in 0..steps {
                let _ = frame(&p, 1.0, Point::new(0, 0), &[42]);
            }
            parts[pi] = cpu_ms_since(t) / steps as f64;
        }
        eprintln!(
            "BENCH z1.0 boxes only={:.2} ms, boxes+lines={:.2} ms",
            parts[0], parts[1]
        );
        let mut hit_ms = f64::MAX;
        for _ in 0..3 {
            let t = thread_cpu();
            let mut hits = 0;
            for k in 0..200 {
                hits += s
                    .link_at(Point::new(100 + k * 37 % 3000, 100 + k * 53 % 2000), 5.0)
                    .is_some() as usize;
            }
            let _ = hits;
            hit_ms = hit_ms.min(cpu_ms_since(t) / 200.0);
            if hit_ms < 20.0 {
                break;
            }
        }
        eprintln!(
            "BENCH paint ms/frame: z1.0={:.2} z0.5={:.2} z0.2={:.2}; link_at ms/call={:.3}",
            worst[0], worst[1], worst[2], hit_ms
        );
        eprintln!(
            "BENCH ops/frame: z1.0={} z0.5={} z0.2={}",
            ops_at[0], ops_at[1], ops_at[2]
        );
        // The draw-call counts do not depend on the machine: lines far from
        // the view must not be drawn (measured: 1192 / 2080 / 2880).
        assert!(
            ops_at[0] < OPS_MAX[0] && ops_at[1] < OPS_MAX[1] && ops_at[2] < OPS_MAX[2],
            "draw calls per frame {ops_at:?}"
        );
        assert!(
            worst[0] < b1 && worst[1] < b2 && worst[2] < b3,
            "a repaint step took {worst:?} ms"
        );
        assert!(hit_ms < 20.0, "a hover hit-test took {hit_ms:.2} ms");
    }

    #[test]
    fn far_lines_are_culled_and_near_ones_clipped() {
        let vr = Rect::new(0, 0, 100, 100);
        // A long S-curve far away, and one through the view.
        assert!(!curve_meets(
            [
                (1000.0, 1000.0),
                (2000.0, 1000.0),
                (2000.0, 3000.0),
                (3000.0, 3000.0)
            ],
            vr,
            0
        ));
        assert!(curve_meets(
            [(-500.0, 50.0), (0.0, 50.0), (100.0, 50.0), (600.0, 50.0)],
            vr,
            0
        ));
        // Its control box meets the view, the curve itself does not.
        assert!(!curve_meets(
            [
                (-300.0, 400.0),
                (400.0, 400.0),
                (400.0, 400.0),
                (400.0, -300.0)
            ],
            vr,
            0
        ));
        let pts: Vec<PointF> = (0..=10).map(|i| (i as f64 * 100.0 - 450.0, 50.0)).collect();
        let runs = view_runs(&pts, vr);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].len() <= 4, "{:?}", runs[0]);
        assert!(view_runs(&[(500.0, 500.0), (900.0, 900.0)], vr).is_empty());
    }

    #[test]
    fn capsules_close_and_glyphs_draw() {
        let p = capsule(0.0, 0.0, 2.0, 1.0, 1.0, 0.0);
        assert_eq!(p.first(), p.last());
        let xs: Vec<f64> = p.iter().map(|q| q.0).collect();
        assert!(
            (xs.iter().cloned().fold(f64::MIN, f64::max) - 3.0).abs() < 1e-6,
            "{xs:?}"
        );
        let mut c = RecordingCanvas::new();
        key_glyph(
            &mut c,
            10.0,
            10.0,
            12.0,
            Color::Rgb(0, 0, 0),
            Color::Rgb(255, 255, 255),
        );
        // Three strokes (shaft and two teeth) and two circles (bow and its hole), all path fills.
        assert_eq!(c.ops.len(), 5, "{:?}", c.ops);
        assert!(c.ops.iter().all(|o| o.starts_with("path ")), "{:?}", c.ops);
        link_glyph(&mut c, 10.0, 10.0, 12.0, Color::Rgb(0, 0, 0));
        // Two linked capsules, each one stroke.
        assert_eq!(c.ops.len(), 7, "{:?}", c.ops);
    }
}
