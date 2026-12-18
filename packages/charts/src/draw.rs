//! Drawing helpers on a `Canvas`: antialiased strokes of any width with
//! dashes, marker shapes, crisp grid lines.  All coordinates are device
//! pixels; a line or marker of one logical pixel is `scale` device pixels.

use std::cmp::Ordering;

use ccl::graphics::{Canvas, FillRule, PointF};
use ccl::types::*;

use crate::model::{LineStyle, MarkerShape};

/// A pen: color, width in device pixels and a dash pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f64,
    pub dash: Vec<f64>,
    pub round_caps: bool,
}

impl Stroke {
    pub fn solid(color: Color, width: f64) -> Stroke {
        Stroke {
            color,
            width,
            dash: Vec::new(),
            round_caps: false,
        }
    }
    /// A pen for a line style (`scale` device pixels per logical one).
    pub fn styled(color: Color, width: f64, style: LineStyle, scale: f64) -> Stroke {
        let w = width.max(0.5);
        let u = |a: f64| (a * scale).max(1.0);
        let dash = match style {
            LineStyle::Dash => vec![u(6.0), u(4.0)],
            LineStyle::Dot => vec![u(1.5), u(3.5)],
            LineStyle::DashDot => vec![u(7.0), u(3.0), u(1.5), u(3.0)],
            _ => Vec::new(),
        };
        Stroke {
            color,
            width: w,
            dash,
            round_caps: false,
        }
    }
}

fn orient(mut p: Vec<PointF>) -> Vec<PointF> {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u.0 * v.1 - v.0 * u.1;
    }
    if a < 0.0 {
        p.reverse();
    }
    p
}

/// A regular polygon approximating a circle of radius `r`.
pub fn circle(cx: f64, cy: f64, r: f64) -> Vec<PointF> {
    let n = ((r * 2.5) as usize).clamp(8, 48);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// The runs of `pts` that the dash pattern draws.
fn dash_runs(pts: &[PointF], dash: &[f64]) -> Vec<Vec<PointF>> {
    if dash.len() < 2
        || dash
            .iter()
            .any(|d| d.partial_cmp(&0.0) != Some(Ordering::Greater))
    {
        return vec![pts.to_vec()];
    }
    let mut out = Vec::new();
    let mut cur: Vec<PointF> = Vec::new();
    let mut k = 0usize;
    let mut left = dash[0];
    let mut on = true;
    if let Some(p) = pts.first() {
        cur.push(*p);
    }
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len == 0.0 {
            continue;
        }
        let mut pos = 0.0;
        while len - pos > left {
            pos += left;
            let t = pos / len;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            if on {
                cur.push(p);
                out.push(std::mem::take(&mut cur));
            } else {
                cur = vec![p];
            }
            on = !on;
            k = (k + 1) % dash.len();
            left = dash[k];
        }
        left -= len - pos;
        if on {
            cur.push(b);
        }
    }
    if on && cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// The contours of `pts` stroked with `s` (fill them with the non-zero
/// rule): a quad per segment, bevel joins, round caps on wide lines.
pub fn stroke_contours(pts: &[PointF], s: &Stroke, closed: bool) -> Vec<Vec<PointF>> {
    let mut out = Vec::new();
    let hw = s.width / 2.0;
    let mut path: Vec<PointF> = pts.to_vec();
    path.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    if closed && path.len() > 2 {
        path.push(path[0]);
    }
    if path.len() < 2 {
        if let Some(p) = path.first()
            && (s.round_caps || s.width >= 2.0)
        {
            out.push(orient(circle(p.0, p.1, hw)));
        }
        return out;
    }
    let runs = if s.dash.is_empty() {
        vec![path]
    } else {
        dash_runs(&path, &s.dash)
    };
    for run in runs {
        let n = run.len();
        if n < 2 {
            continue;
        }
        let dir: Vec<(f64, f64)> = (0..n - 1)
            .map(|i| {
                let (a, b) = (run[i], run[i + 1]);
                let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2))
                    .sqrt()
                    .max(1e-12);
                ((b.0 - a.0) / l, (b.1 - a.1) / l)
            })
            .collect();
        for i in 0..n - 1 {
            let (dx, dy) = dir[i];
            let (nx, ny) = (-dy * hw, dx * hw);
            let (a, b) = (run[i], run[i + 1]);
            out.push(orient(vec![
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ]));
        }
        // Bevel joins on the outside of each turn.
        if s.width > 1.5 {
            for i in 1..n - 1 {
                let (d1, d2) = (dir[i - 1], dir[i]);
                let cross = d1.0 * d2.1 - d1.1 * d2.0;
                if cross.abs() < 1e-6 {
                    continue;
                }
                let sg = -cross.signum();
                let p = run[i];
                let e1 = (p.0 - d1.1 * hw * sg, p.1 + d1.0 * hw * sg);
                let e2 = (p.0 - d2.1 * hw * sg, p.1 + d2.0 * hw * sg);
                out.push(orient(vec![p, e1, e2]));
            }
        }
        if s.round_caps && s.width >= 2.0 {
            out.push(orient(circle(run[0].0, run[0].1, hw)));
            out.push(orient(circle(run[n - 1].0, run[n - 1].1, hw)));
        }
    }
    out
}

/// Draws a stroked path (antialiased where the canvas can).
pub fn stroke_path(c: &mut dyn Canvas, pts: &[PointF], s: &Stroke, closed: bool) {
    let contours = stroke_contours(pts, s, closed);
    if !contours.is_empty() {
        c.fill_path(&contours, s.color, FillRule::NonZero);
    }
}

/// Draws several polylines with one pen in one call.
pub fn stroke_paths(c: &mut dyn Canvas, runs: &[Vec<PointF>], s: &Stroke) {
    let mut all = Vec::new();
    for r in runs {
        all.extend(stroke_contours(r, s, false));
    }
    if !all.is_empty() {
        c.fill_path(&all, s.color, FillRule::NonZero);
    }
}

/// A filled polygon (antialiased).
pub fn fill_poly(c: &mut dyn Canvas, pts: &[PointF], color: Color) {
    if pts.len() >= 3 {
        c.fill_path(&[orient(pts.to_vec())], color, FillRule::NonZero);
    }
}

/// A crisp horizontal rule of `thick` device pixels centered on `y`.
pub fn hrule(c: &mut dyn Canvas, x0: i32, x1: i32, y: f64, thick: i32, color: Color) {
    let top = (y - thick as f64 / 2.0).round() as i32;
    c.fill_rect(Rect::new(x0.min(x1), top, x0.max(x1), top + thick), color);
}

/// A crisp vertical rule.
pub fn vrule(c: &mut dyn Canvas, x: f64, y0: i32, y1: i32, thick: i32, color: Color) {
    let left = (x - thick as f64 / 2.0).round() as i32;
    c.fill_rect(Rect::new(left, y0.min(y1), left + thick, y0.max(y1)), color);
}

/// A dotted or dashed crisp rule (a crosshair, a reference).
pub fn dashed_h(c: &mut dyn Canvas, x0: i32, x1: i32, y: i32, color: Color, on: i32, off: i32) {
    let mut x = x0;
    while x < x1 {
        c.fill_rect(Rect::new(x, y, (x + on).min(x1), y + 1), color);
        x += on + off;
    }
}

pub fn dashed_v(c: &mut dyn Canvas, x: i32, y0: i32, y1: i32, color: Color, on: i32, off: i32) {
    let mut y = y0;
    while y < y1 {
        c.fill_rect(Rect::new(x, y, x + 1, (y + on).min(y1)), color);
        y += on + off;
    }
}

/// The outline contours of a marker of `shape` and half-size `r` at (`cx`, `cy`),
/// with `lw` the stroke thickness for the line-drawn shapes; `filled`
/// false makes a ring (an even-odd hole is made by a reversed contour).
pub fn marker_contours(
    shape: MarkerShape,
    cx: f64,
    cy: f64,
    r: f64,
    lw: f64,
    filled: bool,
) -> Vec<Vec<PointF>> {
    let hollow = |outer: Vec<PointF>, inner: Vec<PointF>| {
        let mut inner = orient(inner);
        inner.reverse();
        vec![orient(outer), inner]
    };
    let poly_ring = |f: &dyn Fn(f64) -> Vec<PointF>| {
        if filled {
            vec![orient(f(r))]
        } else {
            hollow(f(r), f((r - lw).max(0.5)))
        }
    };
    match shape {
        MarkerShape::None | MarkerShape::Auto => Vec::new(),
        MarkerShape::Circle => poly_ring(&|rr| circle(cx, cy, rr)),
        MarkerShape::Square => poly_ring(&|rr| {
            vec![
                (cx - rr, cy - rr),
                (cx + rr, cy - rr),
                (cx + rr, cy + rr),
                (cx - rr, cy + rr),
            ]
        }),
        MarkerShape::Diamond => poly_ring(&|rr| {
            let q = rr * 1.25;
            vec![(cx, cy - q), (cx + q, cy), (cx, cy + q), (cx - q, cy)]
        }),
        MarkerShape::TriangleUp => poly_ring(&|rr| {
            let q = rr * 1.2;
            vec![(cx, cy - q), (cx + q, cy + q * 0.8), (cx - q, cy + q * 0.8)]
        }),
        MarkerShape::TriangleDown => poly_ring(&|rr| {
            let q = rr * 1.2;
            vec![(cx, cy + q), (cx + q, cy - q * 0.8), (cx - q, cy - q * 0.8)]
        }),
        MarkerShape::Plus | MarkerShape::Cross | MarkerShape::Star => {
            let s = Stroke::solid(Color::BLACK, lw.max(1.0));
            let mut v = Vec::new();
            let mut seg = |a: PointF, b: PointF| v.extend(stroke_contours(&[a, b], &s, false));
            let d = r * 0.75;
            if matches!(shape, MarkerShape::Plus | MarkerShape::Star) {
                seg((cx - r, cy), (cx + r, cy));
                seg((cx, cy - r), (cx, cy + r));
            }
            if matches!(shape, MarkerShape::Cross | MarkerShape::Star) {
                seg((cx - d, cy - d), (cx + d, cy + d));
                seg((cx - d, cy + d), (cx + d, cy - d));
            }
            v
        }
    }
}

/// The shapes monochrome series cycle through.
pub const SHAPE_CYCLE: [MarkerShape; 6] = [
    MarkerShape::Circle,
    MarkerShape::Square,
    MarkerShape::TriangleUp,
    MarkerShape::Diamond,
    MarkerShape::Cross,
    MarkerShape::TriangleDown,
];

/// The line styles monochrome series cycle through.
pub const DASH_CYCLE: [LineStyle; 4] = [
    LineStyle::Solid,
    LineStyle::Dash,
    LineStyle::Dot,
    LineStyle::DashDot,
];

/// Draws the markers at `centres` in one color.
pub fn draw_markers(
    c: &mut dyn Canvas,
    shape: MarkerShape,
    centres: &[PointF],
    r: f64,
    lw: f64,
    filled: bool,
    color: Color,
) {
    if centres.is_empty() || matches!(shape, MarkerShape::None | MarkerShape::Auto) {
        return;
    }
    // In batches, so a million markers are not one path.
    for chunk in centres.chunks(2000) {
        let mut all = Vec::with_capacity(chunk.len());
        for p in chunk {
            all.extend(marker_contours(shape, p.0, p.1, r, lw, filled));
        }
        c.fill_path(&all, color, FillRule::NonZero);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_covers_its_width() {
        let s = Stroke::solid(Color::BLACK, 4.0);
        let cs = stroke_contours(&[(0.0, 0.0), (10.0, 0.0)], &s, false);
        assert_eq!(cs.len(), 1);
        let ys: Vec<f64> = cs[0].iter().map(|p| p.1).collect();
        assert_eq!(
            ys.iter().cloned().fold(f64::MIN, f64::max)
                - ys.iter().cloned().fold(f64::MAX, f64::min),
            4.0
        );
    }

    #[test]
    fn dashes_split_a_line() {
        let s = Stroke {
            color: Color::BLACK,
            width: 1.0,
            dash: vec![4.0, 4.0],
            round_caps: false,
        };
        let cs = stroke_contours(&[(0.0, 0.0), (32.0, 0.0)], &s, false);
        assert_eq!(cs.len(), 4, "four dashes of a 32 pixel line");
        let long = stroke_contours(
            &[(0.0, 0.0), (100.0, 0.0)],
            &Stroke::styled(Color::BLACK, 1.0, LineStyle::Dash, 1.0),
            false,
        );
        assert!(long.len() >= 9);
    }

    #[test]
    fn markers_have_shapes_and_hollow_ones_a_hole() {
        let filled = marker_contours(MarkerShape::Square, 10.0, 10.0, 4.0, 1.0, true);
        assert_eq!(filled.len(), 1);
        let ring = marker_contours(MarkerShape::Square, 10.0, 10.0, 4.0, 1.0, false);
        assert_eq!(ring.len(), 2);
        assert_eq!(
            marker_contours(MarkerShape::Star, 0.0, 0.0, 4.0, 1.0, true).len(),
            4
        );
        assert!(marker_contours(MarkerShape::None, 0.0, 0.0, 4.0, 1.0, true).is_empty());
        let a = |p: &Vec<PointF>| {
            (0..p.len())
                .map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1)
                .sum::<f64>()
        };
        assert!(
            a(&ring[0]) > 0.0 && a(&ring[1]) < 0.0,
            "the hole runs the other way"
        );
    }
}
