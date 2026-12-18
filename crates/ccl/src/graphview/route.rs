//! Edge routing: the polyline an edge takes between two boxes.  Plain
//! geometry of rectangles, so that it is tested without a window.
//!
//! An orthogonal route leaves a box at the middle of a side (or at a row,
//! for an edge attached to a port), goes a few pixels straight out, and
//! then takes the cheapest of a set of candidates with one to three
//! bends: the fewest crossings of other boxes first, then the fewest
//! bends, then the shortest.

use crate::graphics::PointF;
use crate::types::Rect;

/// A side of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    /// The unit vector pointing out of the box.
    pub fn out(self) -> (i32, i32) {
        match self {
            Side::Left => (-1, 0),
            Side::Right => (1, 0),
            Side::Top => (0, -1),
            Side::Bottom => (0, 1),
        }
    }
}

/// Where an edge meets a box: a point on its border and the side it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    pub side: Side,
}

/// The anchors for an edge from box `a` to box `b`.  With a row's `y` on
/// either end (a port) the edge meets the sides, level with the row;
/// without, it leaves by the sides that face each other.
pub fn anchors(a: Rect, b: Rect, a_row: Option<i32>, b_row: Option<i32>) -> (Anchor, Anchor) {
    let (acx, bcx) = ((a.left + a.right) / 2, (b.left + b.right) / 2);
    let (acy, bcy) = ((a.top + a.bottom) / 2, (b.top + b.bottom) / 2);
    if a_row.is_none() && b_row.is_none() && b.top >= a.bottom {
        return (
            Anchor {
                x: acx,
                y: a.bottom,
                side: Side::Bottom,
            },
            Anchor {
                x: bcx,
                y: b.top,
                side: Side::Top,
            },
        );
    }
    if a_row.is_none() && b_row.is_none() && b.bottom <= a.top {
        return (
            Anchor {
                x: acx,
                y: a.top,
                side: Side::Top,
            },
            Anchor {
                x: bcx,
                y: b.bottom,
                side: Side::Bottom,
            },
        );
    }
    // Side by side, or attached to rows.
    let (sa, sb) = if b.left >= a.right {
        (Side::Right, Side::Left)
    } else if b.right <= a.left {
        (Side::Left, Side::Right)
    } else if bcx >= acx {
        // Overlapping columns (rows of boxes above each other): both on the
        // right, the edge makes a bracket.
        (Side::Right, Side::Right)
    } else {
        (Side::Left, Side::Left)
    };
    let at = |r: Rect, s: Side, row: Option<i32>, cy: i32| Anchor {
        x: if s == Side::Left { r.left } else { r.right },
        y: row.unwrap_or(cy).clamp(r.top, r.bottom),
        side: s,
    };
    (at(a, sa, a_row, acy), at(b, sb, b_row, bcy))
}

type Pt = (i32, i32);

fn seg_hits(p: Pt, q: Pt, r: Rect) -> bool {
    if p.1 == q.1 {
        let (lo, hi) = (p.0.min(q.0), p.0.max(q.0));
        p.1 > r.top && p.1 < r.bottom && lo < r.right && hi > r.left
    } else if p.0 == q.0 {
        let (lo, hi) = (p.1.min(q.1), p.1.max(q.1));
        p.0 > r.left && p.0 < r.right && lo < r.bottom && hi > r.top
    } else {
        // Not axis-parallel: its bounding box is a fair test.
        let (l, t, rr, b) = (p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1));
        l < r.right && rr > r.left && t < r.bottom && b > r.top
    }
}

/// Drops repeated points and the middle point of straight runs.
fn simplify(pts: Vec<Pt>) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last() == Some(&p) {
            continue;
        }
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            if (a.0 == b.0 && b.0 == p.0) || (a.1 == b.1 && b.1 == p.1) {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

/// A route between two anchors around `obstacles` (the other boxes; the
/// two ends' own boxes belong in it too, so that a route does not run
/// through them), leaving and entering `stub` pixels straight.
pub fn orthogonal(a: Anchor, b: Anchor, obstacles: &[Rect], stub: i32) -> Vec<PointF> {
    let stub = stub.max(2);
    let step = |an: Anchor| {
        let (dx, dy) = an.side.out();
        (an.x + dx * stub, an.y + dy * stub)
    };
    let (p0, q0) = ((a.x, a.y), (b.x, b.y));
    let (p1, q1) = (step(a), step(b));
    let margin = stub.max(8);
    // Boxes far from the span cannot be in the way: with many boxes only
    // those near it count.
    let span = Rect::new(
        p1.0.min(q1.0),
        p1.1.min(q1.1),
        p1.0.max(q1.0),
        p1.1.max(q1.1),
    )
    .inflate(6 * margin, 6 * margin);
    let near_boxes: Vec<Rect>;
    let obstacles = if obstacles.len() > 24 {
        near_boxes = obstacles
            .iter()
            .copied()
            .filter(|r| {
                r.left < span.right
                    && r.right > span.left
                    && r.top < span.bottom
                    && r.bottom > span.top
            })
            .collect();
        &near_boxes[..]
    } else {
        obstacles
    };

    // The candidates between p1 and q1.
    let mut xs: Vec<i32> = vec![(p1.0 + q1.0) / 2];
    let mut ys: Vec<i32> = vec![(p1.1 + q1.1) / 2];
    let (lo_x, hi_x) = (p1.0.min(q1.0), p1.0.max(q1.0));
    let (lo_y, hi_y) = (p1.1.min(q1.1), p1.1.max(q1.1));
    xs.extend([lo_x - margin, hi_x + margin, p1.0, q1.0]);
    ys.extend([lo_y - margin, hi_y + margin, p1.1, q1.1]);
    for r in obstacles {
        xs.extend([r.left - margin, r.right + margin]);
        ys.extend([r.top - margin, r.bottom + margin]);
    }
    // The channels between boxes (the middle of the gap beside each).
    for r in obstacles {
        for s in obstacles {
            if r.right < s.left {
                xs.push((r.right + s.left) / 2);
            }
            if r.bottom < s.top {
                ys.push((r.bottom + s.top) / 2);
            }
        }
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    // Many boxes: only candidates near the span (a detour far away is never
    // cheapest).
    let near = |v: i32, lo: i32, hi: i32| v >= lo - 8 * margin && v <= hi + 8 * margin;
    xs.retain(|v| near(*v, lo_x, hi_x));
    ys.retain(|v| near(*v, lo_y, hi_y));
    // At most a dozen of each, the ones nearest the middle of the span.
    let (mx, my) = ((lo_x + hi_x) / 2, (lo_y + hi_y) / 2);
    xs.sort_by_key(|v| ((v - mx).abs(), *v));
    ys.sort_by_key(|v| ((v - my).abs(), *v));
    xs.truncate(12);
    ys.truncate(12);

    let mut shapes: Vec<Vec<Pt>> = vec![vec![p1, (q1.0, p1.1), q1], vec![p1, (p1.0, q1.1), q1]];
    if p1.0 == q1.0 || p1.1 == q1.1 {
        shapes.push(vec![p1, q1]);
    }
    for &x in &xs {
        shapes.push(vec![p1, (x, p1.1), (x, q1.1), q1]);
    }
    for &y in &ys {
        shapes.push(vec![p1, (p1.0, y), (q1.0, y), q1]);
    }
    // Round the back: out, along, round (U shapes when both leave the same way).
    for &x in &xs {
        for &y in &ys {
            shapes.push(vec![p1, (x, p1.1), (x, y), (q1.0, y), q1]);
            shapes.push(vec![p1, (p1.0, y), (x, y), (x, q1.1), q1]);
        }
    }

    let (da, db) = (a.side.out(), b.side.out());
    let mut best: Option<(i64, Vec<Pt>)> = None;
    for s in shapes {
        // Boxes met between the stubs (the stubs themselves leave the boxes).
        let mut cost: i64 = 0;
        for w in s.windows(2) {
            for r in obstacles {
                if seg_hits(w[0], w[1], *r) {
                    cost += 100_000;
                }
            }
        }
        // The first run must lead away from the box and the last one towards
        // it: no running along a border, no turning back.
        let run = |from: Pt, to: Pt| (to.0 - from.0, to.1 - from.1);
        if let Some(next) = s.iter().find(|p| **p != s[0]) {
            let d = run(s[0], *next);
            if d.0 * da.0 + d.1 * da.1 <= 0 {
                cost += 50_000;
            }
        }
        if let Some(prev) = s.iter().rev().find(|p| **p != s[s.len() - 1]) {
            let d = run(*prev, s[s.len() - 1]);
            if d.0 * db.0 + d.1 * db.1 >= 0 {
                cost += 50_000;
            }
        }
        let mut pts = vec![p0];
        pts.extend(s);
        pts.push(q0);
        let pts = simplify(pts);
        if pts.len() < 2 {
            continue;
        }
        cost += (pts.len() as i64 - 2) * 40;
        cost += pts
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs()) as i64)
            .sum::<i64>();
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, pts));
        }
    }
    let pts = best.map(|b| b.1).unwrap_or_else(|| vec![p0, p1, q1, q0]);
    pts.into_iter().map(|p| (p.0 as f64, p.1 as f64)).collect()
}

/// A loop from a box to itself: out of the right side and back in, lower.
pub fn self_loop(r: Rect, reach: i32) -> Vec<PointF> {
    let reach = reach.max(8);
    let h = r.height().max(8);
    let (y0, y1) = (r.top + h / 3, r.top + 2 * h / 3);
    vec![
        (r.right as f64, y0 as f64),
        ((r.right + reach) as f64, y0 as f64),
        ((r.right + reach) as f64, y1 as f64),
        (r.right as f64, y1 as f64),
    ]
}

/// A straight line between two anchors.
pub fn straight(a: Anchor, b: Anchor) -> Vec<PointF> {
    vec![(a.x as f64, a.y as f64), (b.x as f64, b.y as f64)]
}

/// A cubic curve leaving `a` and entering `b` at right angles, as a
/// polyline.
pub fn curved(a: Anchor, b: Anchor) -> Vec<PointF> {
    let (p0, p3) = ((a.x as f64, a.y as f64), (b.x as f64, b.y as f64));
    let dist = ((p3.0 - p0.0).powi(2) + (p3.1 - p0.1).powi(2)).sqrt();
    let d = (dist / 2.5).max(30.0);
    let (da, db) = (a.side.out(), b.side.out());
    let p1 = (p0.0 + da.0 as f64 * d, p0.1 + da.1 as f64 * d);
    let p2 = (p3.0 + db.0 as f64 * d, p3.1 + db.1 as f64 * d);
    let n = 24;
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0,
                w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1,
            )
        })
        .collect()
}

/// The length of a polyline.
pub fn length(pts: &[PointF]) -> f64 {
    pts.windows(2)
        .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
        .sum()
}

/// The point a fraction `t` (0..=1) of the way along a polyline, and the
/// direction of the run it is on.
pub fn point_at(pts: &[PointF], t: f64) -> (PointF, (f64, f64)) {
    if pts.len() < 2 {
        return (pts.first().copied().unwrap_or((0.0, 0.0)), (1.0, 0.0));
    }
    let total = length(pts);
    let mut left = total * t.clamp(0.0, 1.0);
    for w in pts.windows(2) {
        let l = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        if l > 0.0 && left <= l {
            let k = left / l;
            return (
                (
                    w[0].0 + (w[1].0 - w[0].0) * k,
                    w[0].1 + (w[1].1 - w[0].1) * k,
                ),
                ((w[1].0 - w[0].0) / l, (w[1].1 - w[0].1) / l),
            );
        }
        left -= l;
    }
    let (a, b) = (pts[pts.len() - 2], pts[pts.len() - 1]);
    let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-9);
    (b, ((b.0 - a.0) / l, (b.1 - a.1) / l))
}

/// The direction of the last run (towards the end), unit length.
pub fn end_direction(pts: &[PointF]) -> (f64, f64) {
    point_at(pts, 1.0).1
}

/// The direction of the first run, pointing back along the line from its
/// start (towards the start, outwards), unit length.
pub fn start_direction(pts: &[PointF]) -> (f64, f64) {
    let d = point_at(pts, 0.0).1;
    (-d.0, -d.1)
}

/// How far point `p` is from the polyline.
pub fn distance(pts: &[PointF], p: PointF) -> f64 {
    if pts.len() == 1 {
        return ((pts[0].0 - p.0).powi(2) + (pts[0].1 - p.1).powi(2)).sqrt();
    }
    pts.windows(2)
        .map(|w| {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let l2 = dx * dx + dy * dy;
            let t = if l2 == 0.0 {
                0.0
            } else {
                (((p.0 - w[0].0) * dx + (p.1 - w[0].1) * dy) / l2).clamp(0.0, 1.0)
            };
            let (cx, cy) = (w[0].0 + t * dx, w[0].1 + t * dy);
            ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// The smallest rectangle holding the polyline.
pub fn bounds(pts: &[PointF]) -> Rect {
    if pts.is_empty() {
        return Rect::new(0, 0, 0, 0);
    }
    let l = pts
        .iter()
        .map(|p| p.0)
        .fold(f64::INFINITY, f64::min)
        .floor() as i32;
    let t = pts
        .iter()
        .map(|p| p.1)
        .fold(f64::INFINITY, f64::min)
        .floor() as i32;
    let r = pts
        .iter()
        .map(|p| p.0)
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil() as i32;
    let b = pts
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil() as i32;
    Rect::new(l, t, r, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts_i(p: &[PointF]) -> Vec<(i32, i32)> {
        p.iter().map(|q| (q.0 as i32, q.1 as i32)).collect()
    }

    fn orthogonal_only(p: &[PointF]) -> bool {
        p.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1)
    }

    #[test]
    fn boxes_above_each_other_meet_bottom_to_top() {
        let a = Rect::bounds(0, 0, 100, 40);
        let b = Rect::bounds(0, 100, 100, 40);
        let (x, y) = anchors(a, b, None, None);
        assert_eq!((x.x, x.y, x.side), (50, 40, Side::Bottom));
        assert_eq!((y.x, y.y, y.side), (50, 100, Side::Top));
        // Reversed, the other way round.
        let (x, y) = anchors(b, a, None, None);
        assert_eq!((x.side, y.side), (Side::Top, Side::Bottom));
    }

    #[test]
    fn rows_attach_at_the_sides_level_with_the_row() {
        let a = Rect::bounds(0, 0, 100, 80);
        let b = Rect::bounds(200, 50, 100, 80);
        let (x, y) = anchors(a, b, Some(30), Some(90));
        assert_eq!((x.x, x.y, x.side), (100, 30, Side::Right));
        assert_eq!((y.x, y.y, y.side), (200, 90, Side::Left));
        // Boxes in the same column: a bracket on the right.
        let c = Rect::bounds(0, 200, 100, 80);
        let (x, y) = anchors(a, c, Some(30), Some(230));
        assert_eq!((x.side, y.side), (Side::Right, Side::Right));
    }

    #[test]
    fn a_straight_drop_is_one_segment_and_an_offset_one_is_a_z() {
        let a = Rect::bounds(0, 0, 100, 40);
        let b = Rect::bounds(0, 120, 100, 40);
        let (x, y) = anchors(a, b, None, None);
        let r = orthogonal(x, y, &[a, b], 12);
        assert_eq!(pts_i(&r), vec![(50, 40), (50, 120)]);
        let c = Rect::bounds(200, 120, 100, 40);
        let (x, y) = anchors(a, c, None, None);
        let r = orthogonal(x, y, &[a, c], 12);
        assert!(orthogonal_only(&r));
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(pts_i(&r)[0], (50, 40));
        assert_eq!(pts_i(&r)[3], (250, 120));
        // It leaves downwards and enters downwards; the middle run is level,
        // between the boxes.
        assert_eq!(r[0].0, r[1].0);
        assert_eq!(r[1].1, r[2].1);
        assert!(r[1].1 > 40.0 && r[1].1 < 120.0);
    }

    #[test]
    fn routes_go_round_boxes_in_the_way() {
        let a = Rect::bounds(0, 0, 100, 40);
        let b = Rect::bounds(0, 300, 100, 40);
        let wall = Rect::bounds(-30, 140, 160, 40);
        let (x, y) = anchors(a, b, None, None);
        let r = orthogonal(x, y, &[a, b, wall], 12);
        assert!(orthogonal_only(&r));
        for w in r.windows(2) {
            let (p, q) = (
                (w[0].0 as i32, w[0].1 as i32),
                (w[1].0 as i32, w[1].1 as i32),
            );
            assert!(!seg_hits(p, q, wall), "{r:?} crosses the wall");
        }
        assert!(r.len() >= 4);
    }

    #[test]
    fn a_route_keeps_out_of_its_own_boxes() {
        // Both on the right, level: a bracket outside both.
        let a = Rect::bounds(0, 0, 100, 40);
        let b = Rect::bounds(0, 120, 100, 40);
        let (x, y) = anchors(a, b, Some(20), Some(140));
        let r = orthogonal(x, y, &[a, b], 12);
        assert!(orthogonal_only(&r));
        assert!(
            r.iter().any(|p| p.0 > 100.0),
            "goes out to the right: {r:?}"
        );
        // The ends are the anchors.
        assert_eq!(pts_i(&r)[0], (100, 20));
        assert_eq!(*pts_i(&r).last().unwrap(), (100, 140));
    }

    #[test]
    fn curves_and_loops_have_their_ends_in_place() {
        let a = Rect::bounds(0, 0, 100, 40);
        let b = Rect::bounds(200, 100, 100, 40);
        let (x, y) = anchors(a, b, None, None);
        let c = curved(x, y);
        assert_eq!(c.len(), 25);
        assert_eq!((c[0].0, c[0].1), (x.x as f64, x.y as f64));
        let e = c[c.len() - 1];
        assert!((e.0 - y.x as f64).abs() < 1e-9 && (e.1 - y.y as f64).abs() < 1e-9);
        let l = self_loop(a, 24);
        assert_eq!(l.len(), 4);
        assert!(l[1].0 > 100.0);
    }

    #[test]
    fn polyline_measures() {
        let p = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(length(&p), 20.0);
        let (mid, dir) = point_at(&p, 0.5);
        assert_eq!((mid, dir), ((10.0, 0.0), (1.0, 0.0)));
        assert_eq!(end_direction(&p), (0.0, 1.0));
        assert_eq!(start_direction(&p), (-1.0, 0.0));
        assert_eq!(distance(&p, (5.0, 3.0)), 3.0);
        assert_eq!(distance(&p, (13.0, 10.0)), 3.0);
        assert_eq!(bounds(&p), Rect::new(0, 0, 10, 10));
    }

    #[test]
    fn simplify_drops_straight_runs() {
        assert_eq!(
            simplify(vec![(0, 0), (0, 5), (0, 9), (4, 9), (4, 9)]),
            vec![(0, 0), (0, 9), (4, 9)]
        );
    }
}
