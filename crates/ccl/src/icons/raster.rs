//! Icon path data to pixels: an SVG path parser (every command, arcs
//! included), Bézier flattening, round-capped and round-joined strokes as
//! contours, and antialiased coverage through
//! [`crate::graphics::path_coverage`].  No dependency, a few kilobytes of
//! code: what a program pays for its first icon.

use crate::graphics::{FillRule, PointF, path_coverage};
use crate::types::Rect;

/// One element of an icon, its path data, with whether it is filled as
/// well as stroked.
pub(crate) struct Element<'a> {
    pub filled: bool,
    pub d: &'a str,
}

/// The elements of icon data (`d;d;Fd`: an `F` marks a filled one).
pub(crate) fn elements(data: &str) -> impl Iterator<Item = Element<'_>> {
    data.split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|s| match s.strip_prefix('F') {
            Some(d) => Element { filled: true, d },
            None => Element {
                filled: false,
                d: s,
            },
        })
}

/// A path segment, in absolute coordinates (arcs become cubics).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seg {
    Move(PointF),
    Line(PointF),
    Cubic(PointF, PointF, PointF),
    Close,
}

/// A tokenizer over path data: commands, numbers and arc flags.
struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn skip_sep(&mut self) {
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',')
        {
            self.i += 1;
        }
    }
    /// The next command letter, if one comes next.
    fn command(&mut self) -> Option<u8> {
        self.skip_sep();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    /// Whether a number follows (the command repeats).
    fn number_follows(&mut self) -> bool {
        self.skip_sep();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }
    fn number(&mut self) -> Option<f64> {
        self.skip_sep();
        let start = self.i;
        let s = self.s;
        if matches!(s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if matches!(s.get(self.i), Some(b'e' | b'E'))
            && s.get(self.i + 1)
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+'))
        {
            self.i += 2;
            while s.get(self.i).is_some_and(u8::is_ascii_digit) {
                self.i += 1;
            }
        }
        std::str::from_utf8(&s[start..self.i]).ok()?.parse().ok()
    }
    /// An arc flag: one character, `0` or `1`, separators optional.
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

/// Parses SVG path data into absolute segments.  A malformed command ends
/// the path there (as SVG renders up to the error).
pub(crate) fn parse_path(d: &str, out: &mut Vec<Seg>) {
    let mut t = Tokens {
        s: d.as_bytes(),
        i: 0,
    };
    let (mut cur, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // The last control point, for S and T.
    let mut last_cubic: Option<PointF> = None;
    let mut last_quad: Option<PointF> = None;
    let mut cmd = match t.command() {
        Some(c) => c,
        None => return,
    };
    loop {
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { (0.0, 0.0) };
        let pt = |t: &mut Tokens| -> Option<PointF> {
            Some((t.number()? + base.0, t.number()? + base.1))
        };
        let ok = (|| -> Option<()> {
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    cur = pt(&mut t)?;
                    start = cur;
                    out.push(Seg::Move(cur));
                    last_cubic = None;
                    last_quad = None;
                    // Further pairs are line-tos.
                    cmd = if rel { b'l' } else { b'L' };
                    return Some(());
                }
                b'L' => {
                    cur = pt(&mut t)?;
                    out.push(Seg::Line(cur));
                    last_cubic = None;
                    last_quad = None;
                }
                b'H' => {
                    cur = (t.number()? + base.0, cur.1);
                    out.push(Seg::Line(cur));
                    last_cubic = None;
                    last_quad = None;
                }
                b'V' => {
                    cur = (cur.0, t.number()? + if rel { cur.1 } else { 0.0 });
                    out.push(Seg::Line(cur));
                    last_cubic = None;
                    last_quad = None;
                }
                b'C' => {
                    let (c1, c2, p) = (pt(&mut t)?, pt(&mut t)?, pt(&mut t)?);
                    out.push(Seg::Cubic(c1, c2, p));
                    last_cubic = Some(c2);
                    last_quad = None;
                    cur = p;
                }
                b'S' => {
                    let c1 = last_cubic.map_or(cur, |c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1));
                    let (c2, p) = (pt(&mut t)?, pt(&mut t)?);
                    out.push(Seg::Cubic(c1, c2, p));
                    last_cubic = Some(c2);
                    last_quad = None;
                    cur = p;
                }
                b'Q' => {
                    let (q, p) = (pt(&mut t)?, pt(&mut t)?);
                    out.push(quad(cur, q, p));
                    last_quad = Some(q);
                    last_cubic = None;
                    cur = p;
                }
                b'T' => {
                    let q = last_quad.map_or(cur, |c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1));
                    let p = pt(&mut t)?;
                    out.push(quad(cur, q, p));
                    last_quad = Some(q);
                    last_cubic = None;
                    cur = p;
                }
                b'A' => {
                    let (rx, ry, rot) = (t.number()?, t.number()?, t.number()?);
                    let (large, sweep) = (t.flag()?, t.flag()?);
                    let p = pt(&mut t)?;
                    arc(cur, rx, ry, rot, large, sweep, p, out);
                    last_cubic = None;
                    last_quad = None;
                    cur = p;
                }
                b'Z' => {
                    out.push(Seg::Close);
                    cur = start;
                    last_cubic = None;
                    last_quad = None;
                }
                _ => return None,
            }
            Some(())
        })();
        if ok.is_none() {
            return;
        }
        if cmd.eq_ignore_ascii_case(&b'Z') || !t.number_follows() {
            match t.command() {
                Some(c) => cmd = c,
                None => return,
            }
        }
    }
}

/// A quadratic Bézier as a cubic.
fn quad(p0: PointF, q: PointF, p: PointF) -> Seg {
    let c1 = (
        p0.0 + 2.0 / 3.0 * (q.0 - p0.0),
        p0.1 + 2.0 / 3.0 * (q.1 - p0.1),
    );
    let c2 = (p.0 + 2.0 / 3.0 * (q.0 - p.0), p.1 + 2.0 / 3.0 * (q.1 - p.1));
    Seg::Cubic(c1, c2, p)
}

/// An SVG elliptical arc as cubics of at most 90 degrees (SVG 1.1 F.6.5).
#[allow(clippy::too_many_arguments)]
fn arc(
    p0: PointF,
    rx: f64,
    ry: f64,
    rot_deg: f64,
    large: bool,
    sweep: bool,
    p: PointF,
    out: &mut Vec<Seg>,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if (p0.0 - p.0).abs() < 1e-12 && (p0.1 - p.1).abs() < 1e-12 {
        return;
    }
    if rx < 1e-12 || ry < 1e-12 {
        out.push(Seg::Line(p));
        return;
    }
    let phi = rot_deg.to_radians();
    let (s, c) = phi.sin_cos();
    let (dx, dy) = ((p0.0 - p.0) / 2.0, (p0.1 - p.1) / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    // Radii too small to reach: scaled up until they do.
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        let k = l.sqrt();
        rx *= k;
        ry *= k;
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut co = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        co = -co;
    }
    let (cx1, cy1) = (co * rx * y1 / ry, -co * ry * x1 / rx);
    let (cx, cy) = (
        c * cx1 - s * cy1 + (p0.0 + p.0) / 2.0,
        s * cx1 + c * cy1 + (p0.1 + p.1) / 2.0,
    );
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1 - cx1) / rx, (y1 - cy1) / ry);
    let (vx, vy) = ((-x1 - cx1) / rx, (-y1 - cy1) / ry);
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f64::consts::TAU;
    }
    let n = (delta.abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
        .ceil()
        .max(1.0) as usize;
    let step = delta / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |t: f64| -> (PointF, PointF) {
        let (st, ct) = t.sin_cos();
        // The point, and the derivative direction scaled by the radii.
        let pt = (
            cx + rx * ct * c - ry * st * s,
            cy + rx * ct * s + ry * st * c,
        );
        let d = (-rx * st * c - ry * ct * s, -rx * st * s + ry * ct * c);
        (pt, d)
    };
    let mut t = theta1;
    for i in 0..n {
        let (a, da) = at(t);
        let (b, db) = at(t + step);
        let end = if i + 1 == n { p } else { b };
        out.push(Seg::Cubic(
            (a.0 + k * da.0, a.1 + k * da.1),
            (b.0 - k * db.0, b.1 - k * db.1),
            end,
        ));
        t += step;
    }
}

/// A polyline of the flattened path, and whether it is closed.
pub(crate) type Poly = (Vec<PointF>, bool);

/// `segs` mapped by `scale` and `offset` and flattened to polylines
/// within about `tolerance` device pixels.
pub(crate) fn flatten(segs: &[Seg], scale: f64, offset: PointF, tolerance: f64) -> Vec<Poly> {
    let map = |p: PointF| (p.0 * scale + offset.0, p.1 * scale + offset.1);
    let mut out: Vec<Poly> = Vec::new();
    let mut cur: Vec<PointF> = Vec::new();
    let mut last = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    let flush = |cur: &mut Vec<PointF>, closed: bool, out: &mut Vec<Poly>| {
        if cur.len() > 1 || (cur.len() == 1 && !closed) {
            out.push((std::mem::take(cur), closed));
        } else {
            cur.clear();
        }
    };
    for s in segs {
        match *s {
            Seg::Move(p) => {
                flush(&mut cur, false, &mut out);
                last = map(p);
                start = last;
                cur.push(last);
            }
            Seg::Line(p) => {
                if cur.is_empty() {
                    cur.push(last);
                }
                last = map(p);
                cur.push(last);
            }
            Seg::Cubic(c1, c2, p) => {
                if cur.is_empty() {
                    cur.push(last);
                }
                let (p0, p1, p2, p3) = (last, map(c1), map(c2), map(p));
                // Subdivisions from the control polygon's second
                // differences (the curve's deviation bound).
                let dd = |a: PointF, b: PointF, c: PointF| {
                    ((a.0 - 2.0 * b.0 + c.0).powi(2) + (a.1 - 2.0 * b.1 + c.1).powi(2)).sqrt()
                };
                let m = dd(p0, p1, p2).max(dd(p1, p2, p3));
                let n = ((0.75 * m / tolerance).sqrt().ceil() as usize).clamp(1, 128);
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    cur.push((
                        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
                        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
                    ));
                }
                last = p3;
            }
            Seg::Close => {
                if !cur.is_empty() {
                    flush(&mut cur, true, &mut out);
                }
                last = start;
            }
        }
    }
    flush(&mut cur, false, &mut out);
    out
}

fn signed_area(p: &[PointF]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        / 2.0
}

/// `p` turned counter-clockwise, so that a nonzero fill of overlapping
/// pieces is their union.
fn oriented(mut p: Vec<PointF>) -> Vec<PointF> {
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    p
}

fn disc(c: PointF, r: f64) -> Vec<PointF> {
    let n = ((std::f64::consts::TAU * r / 0.35).ceil() as usize).clamp(8, 96);
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// The outline of polyline `poly` stroked `width` wide with round caps and
/// joins, as contours for a nonzero fill: a quad per segment, a disc at
/// each sharp corner and end, a wedge where a curve bends gently.
pub(crate) fn stroke(poly: &Poly, width: f64, out: &mut Vec<Vec<PointF>>) {
    let hw = width / 2.0;
    let (pts, closed) = (&poly.0, poly.1);
    let mut p: Vec<PointF> = Vec::with_capacity(pts.len());
    for q in pts {
        if p.last()
            .is_none_or(|l: &PointF| (l.0 - q.0).abs() > 1e-6 || (l.1 - q.1).abs() > 1e-6)
        {
            p.push(*q);
        }
    }
    if closed
        && p.len() > 2
        && (p[0].0 - p[p.len() - 1].0).abs() < 1e-6
        && (p[0].1 - p[p.len() - 1].1).abs() < 1e-6
    {
        p.pop();
    }
    if p.len() == 1 {
        // A dot: a round cap on its own.
        out.push(oriented(disc(p[0], hw)));
        return;
    }
    let n = p.len();
    let segs = if closed { n } else { n - 1 };
    let dir = |i: usize| {
        let (a, b) = (p[i % n], p[(i + 1) % n]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2))
            .sqrt()
            .max(1e-12);
        ((b.0 - a.0) / len, (b.1 - a.1) / len)
    };
    for i in 0..segs {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let (dx, dy) = dir(i);
        let (nx, ny) = (-dy * hw, dx * hw);
        out.push(oriented(vec![
            (a.0 + nx, a.1 + ny),
            (b.0 + nx, b.1 + ny),
            (b.0 - nx, b.1 - ny),
            (a.0 - nx, a.1 - ny),
        ]));
    }
    let joins: Vec<usize> = if closed {
        (0..n).collect()
    } else {
        (1..n - 1).collect()
    };
    for v in joins {
        let (d1, d2) = (dir((v + n - 1) % n), dir(v));
        let turn = (d1.0 * d2.1 - d1.1 * d2.0)
            .atan2(d1.0 * d2.0 + d1.1 * d2.1)
            .abs();
        let c = p[v];
        if turn > 0.5 {
            out.push(oriented(disc(c, hw)));
        } else if turn > 1e-4 {
            // A gentle bend: the gap on its outer side is a thin wedge.
            for s in [1.0, -1.0] {
                let (a, b) = (
                    (c.0 - d1.1 * hw * s, c.1 + d1.0 * hw * s),
                    (c.0 - d2.1 * hw * s, c.1 + d2.0 * hw * s),
                );
                if signed_area(&[c, a, b]).abs() > 1e-9 {
                    out.push(oriented(vec![c, a, b]));
                }
            }
        }
    }
    if !closed {
        out.push(oriented(disc(p[0], hw)));
        out.push(oriented(disc(p[n - 1], hw)));
    }
}

/// The coverage (0-255, `px` x `px`, row-major) of icon `data` drawn in a
/// `px`-pixel square: Lucide's 24-unit grid, strokes 2 units wide (never
/// thinner than 1.5 device pixels, so small icons stay legible).
pub(crate) fn coverage(data: &str, px: i32) -> Vec<u8> {
    let px = px.max(1);
    let scale = px as f64 / 24.0;
    let width = (2.0 * scale).max(1.5);
    let mut segs = Vec::new();
    let mut strokes: Vec<Vec<PointF>> = Vec::new();
    let mut fills: Vec<Vec<PointF>> = Vec::new();
    for el in elements(data) {
        segs.clear();
        parse_path(el.d, &mut segs);
        for poly in flatten(&segs, scale, (0.0, 0.0), 0.05) {
            if el.filled && poly.0.len() > 2 {
                fills.push(poly.0.clone());
            }
            stroke(&poly, width, &mut strokes);
        }
    }
    // Sample rows per pixel: small icons need the finest edges.
    let sub = if px <= 24 {
        16
    } else if px <= 48 {
        8
    } else {
        4
    };
    let area = Rect::new(0, 0, px, px);
    let mut cov = path_coverage(&strokes, FillRule::NonZero, area, sub);
    if !fills.is_empty() {
        for (c, f) in cov
            .iter_mut()
            .zip(path_coverage(&fills, FillRule::NonZero, area, sub))
        {
            *c = (*c).max(f);
        }
    }
    cov
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_command() {
        let mut s = Vec::new();
        parse_path(
            "M1 2h3v4H2V1l1 1L5 5c1 1 2 2 3 3s1 1 2 2q1 1 2 0t2 0a1 1 0 0 1 2 0z",
            &mut s,
        );
        assert_eq!(s[0], Seg::Move((1.0, 2.0)));
        assert_eq!(s[1], Seg::Line((4.0, 2.0)));
        assert_eq!(s[2], Seg::Line((4.0, 6.0)));
        assert_eq!(s[3], Seg::Line((2.0, 6.0)));
        assert_eq!(s[4], Seg::Line((2.0, 1.0)));
        assert_eq!(s[5], Seg::Line((3.0, 2.0)));
        assert_eq!(s[6], Seg::Line((5.0, 5.0)));
        assert!(matches!(s[7], Seg::Cubic(_, _, (8.0, 8.0))));
        assert!(matches!(s.last(), Some(Seg::Close)));
    }

    #[test]
    fn compact_arc_flags_and_numbers() {
        // `a.5.5 0 0 1 .923 0`: numbers run together, flags unseparated.
        let mut s = Vec::new();
        parse_path("M0 0a.5.5 0 011 0", &mut s);
        match s.last() {
            Some(Seg::Cubic(_, _, p)) => assert!((p.0 - 1.0).abs() < 1e-9 && p.1.abs() < 1e-9),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_full_circle_covers_its_ring() {
        let cov = coverage("M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0z", 24);
        // On the ring (x = 2 at mid height) dark, the center empty.
        assert!(cov[12 * 24 + 2] > 200, "{}", cov[12 * 24 + 2]);
        assert_eq!(cov[12 * 24 + 12], 0);
    }
}
