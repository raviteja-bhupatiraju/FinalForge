//! The form designer's layout guides (snap lines).
//!
//! While a control is moved, resized, drawn from the palette or dropped,
//! the designer lines it up with its siblings and its container, as the
//! snap lines of Visual Studio, Delphi, Lazarus and Qt Designer do, and
//! shows what it lined up with:
//!
//! - edges (left with left, right with right, top, bottom, and touching),
//! - centers (with a sibling, or the middle of the container),
//! - text baselines (labels, edits, buttons, check boxes...),
//! - the standard spacing between two controls and the padding from the
//!   container's edges (shown with the distance),
//! - gaps equal to another gap in the same row or column,
//! - the same width or height as a sibling (resizing),
//! - and the distances to the nearest neighbors or container edges.
//!
//! Everything here is pure geometry in one coordinate space (the design
//! root's client coordinates): a [`SnapContext`] is made once when a drag
//! starts, from the rectangles of the siblings, with its lines sorted so a
//! mouse move only searches near the moving edges (binary search) and
//! scans the siblings once for neighbors; nothing is allocated per move
//! except the guides written into the caller's vector.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::controls::OverlayMark;
use ccl::types::{Color, Font, Rect, Size};

/// What a guide shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuideKind {
    /// Edges lined up (left with left, right with right, top, bottom, or
    /// touching), with a sibling or the container.
    Edge,
    /// Centers lined up, with a sibling or the middle of the container.
    Center,
    /// Text baselines lined up.
    Baseline,
    /// The standard spacing between two controls.
    Spacing,
    /// The standard padding from the container's edge.
    Padding,
    /// A gap equal to another gap in the same row or column.
    EqualGap,
    /// The same width or height as a sibling.
    SizeMatch,
    /// A measured distance to the nearest neighbor or container edge.
    Distance,
}

impl GuideKind {
    /// Which of two candidates at the same distance wins (lower first).
    fn priority(self) -> i32 {
        match self {
            // Text lined up matters most (a pixel nearer edge or center
            // does not take it away).
            GuideKind::Baseline => -20,
            GuideKind::Edge => 0,
            GuideKind::Padding | GuideKind::Spacing => 1,
            GuideKind::EqualGap | GuideKind::SizeMatch => 2,
            GuideKind::Center => 3,
            GuideKind::Distance => 9,
        }
    }
}

/// A guide to draw, in root client coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    /// A line at `x = pos` (`vertical`) or `y = pos`, from `a` to `b`
    /// across (inclusive).  `end`: a right or bottom edge, drawn on its
    /// last pixel (`pos` is that pixel), so a hairline thinner than a
    /// pixel goes on the edge's last device pixel.
    Line {
        vertical: bool,
        pos: i32,
        a: i32,
        b: i32,
        kind: GuideKind,
        end: bool,
    },
    /// The distance from `a` to `b` along x (`horizontal`) or y, drawn
    /// across at `at`, with its value.
    Measure {
        horizontal: bool,
        a: i32,
        b: i32,
        at: i32,
        kind: GuideKind,
    },
    /// `rect` has the width (`horizontal`) or height the resized control
    /// was given: a dimension line along it.
    Size { rect: Rect, horizontal: bool },
}

/// The colors of the guides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GuideColors {
    pub edge: Color,
    pub center: Color,
    pub baseline: Color,
    pub spacing: Color,
    pub equal: Color,
    pub size: Color,
    pub distance: Color,
    /// The background of the position and size readout.
    pub readout: Color,
    /// The numbers on the labels.
    pub text: Color,
    /// The standard scheme: the readout takes the IDE's accent when drawn
    /// (the other colors are fixed mid tones that read on a light and a
    /// dark form alike, >= 3:1).
    pub themed: bool,
}

impl GuideColors {
    /// The names of the color schemes, for the options.
    pub const SCHEMES: [&'static str; 3] = ["Standard", "Classic", "High contrast"];

    /// The color scheme called `name` (the standard one for an unknown
    /// name).
    pub fn scheme(name: &str) -> GuideColors {
        match name.to_ascii_lowercase().as_str() {
            "classic" => {
                let pink = Color::Rgb(255, 0, 128);
                GuideColors {
                    edge: pink,
                    center: pink,
                    baseline: pink,
                    spacing: pink,
                    equal: pink,
                    size: pink,
                    distance: Color::Rgb(128, 128, 128),
                    readout: Color::Rgb(64, 64, 64),
                    text: Color::WHITE,
                    themed: false,
                }
            }
            "high contrast" | "contrast" => GuideColors {
                edge: Color::Rgb(255, 0, 0),
                center: Color::Rgb(0, 0, 255),
                baseline: Color::Rgb(255, 0, 255),
                spacing: Color::Rgb(0, 128, 0),
                equal: Color::Rgb(255, 0, 0),
                size: Color::Rgb(255, 128, 0),
                distance: Color::Rgb(0, 0, 0),
                readout: Color::Rgb(0, 0, 0),
                text: Color::WHITE,
                themed: false,
            },
            // Magenta-ish and not the selection's blue, so a guide is never
            // taken for a frame; every color keeps >= 3:1 against white,
            // light gray and the dark forms' background.
            _ => GuideColors {
                edge: Color::Rgb(225, 30, 170),
                center: Color::Rgb(0, 125, 125),
                baseline: Color::Rgb(150, 70, 230),
                spacing: Color::Rgb(0, 125, 125),
                equal: Color::Rgb(220, 40, 40),
                size: Color::Rgb(200, 92, 0),
                distance: Color::Rgb(112, 112, 112),
                readout: Color::Rgb(45, 45, 48),
                text: Color::WHITE,
                themed: true,
            },
        }
    }

    /// The color of guides of `kind`.
    pub fn of(&self, kind: GuideKind) -> Color {
        match kind {
            GuideKind::Edge => self.edge,
            GuideKind::Center => self.center,
            GuideKind::Baseline => self.baseline,
            GuideKind::Spacing | GuideKind::Padding => self.spacing,
            GuideKind::EqualGap => self.equal,
            GuideKind::SizeMatch => self.size,
            GuideKind::Distance => self.distance,
        }
    }
}

/// The guide settings (Tools > Options > Form Designer).
#[derive(Clone, Debug, PartialEq)]
pub struct GuideOptions {
    /// How near (pixels) an edge must come to snap.
    pub snap_distance: i32,
    /// The standard spacing between controls.
    pub spacing: i32,
    /// The standard padding from a container's edges.
    pub padding: i32,
    /// Snap to text baselines.
    pub baselines: bool,
    /// Show the distances to the neighbors and the position or size
    /// readout by the mouse.
    pub show_distances: bool,
    pub colors: GuideColors,
}

impl Default for GuideOptions {
    fn default() -> Self {
        GuideOptions {
            snap_distance: 6,
            spacing: 8,
            padding: 8,
            baselines: true,
            show_distances: true,
            colors: GuideColors::scheme("Standard"),
        }
    }
}

/// The parts of a moving rectangle that snap, along one axis.
pub const START: u8 = 1;
/// The right or bottom edge.
pub const END: u8 = 2;
/// The center.
pub const MID: u8 = 4;
/// The text baseline (vertical axis only).
pub const BASE: u8 = 8;

/// A sibling the moving controls line up with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub rect: Rect,
    /// The text baseline (absolute y), if it shows text.
    pub baseline: Option<i32>,
}

impl Target {
    pub fn new(rect: Rect) -> Self {
        Target {
            rect,
            baseline: None,
        }
    }
    pub fn with_baseline(rect: Rect, baseline: i32) -> Self {
        Target {
            rect,
            baseline: Some(baseline),
        }
    }
}

/// What moves: its rectangle, its baseline (offset from its top) and the
/// parts of it that snap along each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moving {
    pub rect: Rect,
    pub baseline: Option<i32>,
    pub x: u8,
    pub y: u8,
}

impl Moving {
    /// A rectangle moved as a whole: every edge, the centers and the
    /// baseline snap.
    pub fn moved(rect: Rect, baseline: Option<i32>) -> Self {
        Moving {
            rect,
            baseline,
            x: START | END | MID,
            y: START | END | MID | if baseline.is_some() { BASE } else { 0 },
        }
    }
    /// A rectangle resized by its `left`, `top`, `right`, `bottom` edges
    /// (those that move snap; the size matches siblings' sizes).
    pub fn resized(rect: Rect, left: bool, top: bool, right: bool, bottom: bool) -> Self {
        let f = |a: bool, b: bool| if a { START } else { 0 } | if b { END } else { 0 };
        Moving {
            rect,
            baseline: None,
            x: f(left, right),
            y: f(top, bottom),
        }
    }
}

/// A line a moving feature can snap to.
#[derive(Clone, Copy, Debug)]
struct Line {
    pos: i32,
    kind: GuideKind,
    /// The moving features it matches.
    matches: u8,
    /// The target it comes from, or [`PARENT`].
    target: u32,
}

const PARENT: u32 = u32::MAX;

/// A candidate position for one moving feature.
#[derive(Clone, Copy, Debug)]
struct Cand {
    feature: u8,
    pos: i32,
    kind: GuideKind,
}

/// The extent of `r` along x (`h`) or y.
fn span(r: &Rect, h: bool) -> (i32, i32) {
    if h {
        (r.left, r.right)
    } else {
        (r.top, r.bottom)
    }
}

/// The extent of `r` across (y for `h`, x otherwise).
fn cross(r: &Rect, h: bool) -> (i32, i32) {
    span(r, !h)
}

fn overlaps(a: (i32, i32), b: (i32, i32)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// The siblings and container one drag lines up with, prepared for fast
/// lookups.
#[derive(Clone, Debug)]
pub struct SnapContext {
    targets: Vec<Target>,
    parent: Rect,
    clip: Rect,
    /// Lines along x (vertical guide lines) and y, sorted by position.
    xs: Vec<Line>,
    ys: Vec<Line>,
    /// The gaps between neighbors in a row (`h_gaps`) or column, as
    /// `(gap, before, after)`, sorted by gap.
    h_gaps: Vec<(i32, u32, u32)>,
    v_gaps: Vec<(i32, u32, u32)>,
    /// `(width, target)` and `(height, target)`, sorted.
    widths: Vec<(i32, u32)>,
    heights: Vec<(i32, u32)>,
    snap_distance: i32,
    spacing: i32,
    baselines: bool,
}

impl SnapContext {
    /// The context of a drag inside the container whose client area is
    /// `parent` (its visible part `clip`), among `targets`.
    pub fn new(parent: Rect, clip: Rect, targets: Vec<Target>, opts: &GuideOptions) -> Self {
        let mut xs = Vec::with_capacity(targets.len() * 3 + 5);
        let mut ys = Vec::with_capacity(targets.len() * 4 + 5);
        for (i, t) in targets.iter().enumerate() {
            let i = i as u32;
            let r = t.rect;
            xs.push(Line {
                pos: r.left,
                kind: GuideKind::Edge,
                matches: START | END,
                target: i,
            });
            xs.push(Line {
                pos: r.right,
                kind: GuideKind::Edge,
                matches: START | END,
                target: i,
            });
            xs.push(Line {
                pos: i32::midpoint(r.left, r.right),
                kind: GuideKind::Center,
                matches: MID,
                target: i,
            });
            ys.push(Line {
                pos: r.top,
                kind: GuideKind::Edge,
                matches: START | END,
                target: i,
            });
            ys.push(Line {
                pos: r.bottom,
                kind: GuideKind::Edge,
                matches: START | END,
                target: i,
            });
            ys.push(Line {
                pos: i32::midpoint(r.top, r.bottom),
                kind: GuideKind::Center,
                matches: MID,
                target: i,
            });
            if opts.baselines
                && let Some(b) = t.baseline
            {
                ys.push(Line {
                    pos: b,
                    kind: GuideKind::Baseline,
                    matches: BASE,
                    target: i,
                });
            }
        }
        for (lines, (a, b)) in [
            (&mut xs, span(&parent, true)),
            (&mut ys, span(&parent, false)),
        ] {
            lines.push(Line {
                pos: a,
                kind: GuideKind::Edge,
                matches: START,
                target: PARENT,
            });
            lines.push(Line {
                pos: b,
                kind: GuideKind::Edge,
                matches: END,
                target: PARENT,
            });
            lines.push(Line {
                pos: i32::midpoint(a, b),
                kind: GuideKind::Center,
                matches: MID,
                target: PARENT,
            });
            if opts.padding > 0 && b - a > 2 * opts.padding {
                lines.push(Line {
                    pos: a + opts.padding,
                    kind: GuideKind::Padding,
                    matches: START,
                    target: PARENT,
                });
                lines.push(Line {
                    pos: b - opts.padding,
                    kind: GuideKind::Padding,
                    matches: END,
                    target: PARENT,
                });
            }
        }
        xs.sort_by_key(|l| l.pos);
        ys.sort_by_key(|l| l.pos);
        let gaps = |h: bool| {
            // Each target's nearest neighbor after it in its row (column).
            let mut order: Vec<u32> = (0..targets.len() as u32).collect();
            order.sort_by_key(|i| span(&targets[*i as usize].rect, h).0);
            let mut out = Vec::new();
            for (k, &i) in order.iter().enumerate() {
                let a = &targets[i as usize].rect;
                let end = span(a, h).1;
                let mut best: Option<(i32, u32)> = None;
                for &j in &order[k + 1..] {
                    let b = &targets[j as usize].rect;
                    let start = span(b, h).0;
                    if best.is_some_and(|(s, _)| start > s) {
                        break;
                    }
                    if start >= end
                        && overlaps(cross(a, h), cross(b, h))
                        && best.is_none_or(|(s, _)| start < s)
                    {
                        best = Some((start, j));
                    }
                }
                if let Some((start, j)) = best
                    && start > end
                {
                    out.push((start - end, i, j));
                }
            }
            out.sort_unstable();
            out
        };
        let sizes = |h: bool| {
            let mut v: Vec<(i32, u32)> = targets
                .iter()
                .enumerate()
                .map(|(i, t)| (span(&t.rect, h).1 - span(&t.rect, h).0, i as u32))
                .collect();
            v.sort_unstable();
            v
        };
        let (h_gaps, v_gaps, widths, heights) =
            (gaps(true), gaps(false), sizes(true), sizes(false));
        SnapContext {
            targets,
            parent,
            clip,
            xs,
            ys,
            h_gaps,
            v_gaps,
            widths,
            heights,
            snap_distance: opts.snap_distance.max(0),
            spacing: opts.spacing.max(0),
            baselines: opts.baselines,
        }
    }

    /// The container's client area.
    pub fn parent(&self) -> Rect {
        self.parent
    }
    /// The visible part of the container: guides are drawn inside it.
    pub fn clip(&self) -> Rect {
        self.clip
    }
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// The value of moving feature `f` of `m` along x (`h`) or y.
    fn value(m: &Moving, h: bool, f: u8) -> i32 {
        let (a, b) = span(&m.rect, h);
        match f {
            START => a,
            END => b,
            MID => i32::midpoint(a, b),
            _ => m.rect.top + m.baseline.unwrap_or(0),
        }
    }

    /// Whether the gap `g` between two targets is in the same row
    /// (column) as `band`, the moving rectangle's extent across: a gap
    /// elsewhere on the form is not one to repeat.
    fn in_band(&self, g: &(i32, u32, u32), band: (i32, i32), h: bool) -> bool {
        overlaps(cross(&self.targets[g.1 as usize].rect, h), band)
            || overlaps(cross(&self.targets[g.2 as usize].rect, h), band)
    }

    /// The nearest targets before and after `m` along x (`h`) or y that
    /// overlap it across (`tol`: how far into `m` they may reach).
    fn neighbours(&self, r: &Rect, h: bool, tol: i32) -> (Option<u32>, Option<u32>) {
        let (s, e) = span(r, h);
        let c = cross(r, h);
        let mut before: Option<(i32, u32)> = None;
        let mut after: Option<(i32, u32)> = None;
        for (i, t) in self.targets.iter().enumerate() {
            if !overlaps(cross(&t.rect, h), c) {
                continue;
            }
            let (ts, te) = span(&t.rect, h);
            if te <= s + tol && ts < s && before.is_none_or(|(b, _)| te > b) {
                before = Some((te, i as u32));
            }
            if ts >= e - tol && te > e && after.is_none_or(|(a, _)| ts < a) {
                after = Some((ts, i as u32));
            }
        }
        (before.map(|b| b.1), after.map(|a| a.1))
    }

    /// Calls `f` with every candidate within `tol` of a moving feature of
    /// `m` along x (`h`) or y.
    fn candidates(&self, m: &Moving, h: bool, tol: i32, f: &mut dyn FnMut(Cand)) {
        let feats = if h { m.x } else { m.y };
        if feats == 0 {
            return;
        }
        let lines = if h { &self.xs } else { &self.ys };
        for feat in [START, END, MID, BASE] {
            if feats & feat == 0 || (feat == BASE && !self.baselines) {
                continue;
            }
            let v = Self::value(m, h, feat);
            let from = lines.partition_point(|l| l.pos < v - tol);
            for l in lines[from..].iter().take_while(|l| l.pos <= v + tol) {
                if l.matches & feat != 0 {
                    f(Cand {
                        feature: feat,
                        pos: l.pos,
                        kind: l.kind,
                    });
                }
            }
        }
        // Spacing and equal gaps to the neighbors.
        let (before, after) = self.neighbours(&m.rect, h, tol);
        let (s, e) = span(&m.rect, h);
        let gaps = if h { &self.h_gaps } else { &self.v_gaps };
        let near = |g0: i32| {
            let from = gaps.partition_point(|x| x.0 < g0 - tol);
            gaps[from..].iter().take_while(move |x| x.0 <= g0 + tol)
        };
        if feats & START != 0
            && let Some(b) = before
        {
            let be = span(&self.targets[b as usize].rect, h).1;
            if self.spacing > 0 {
                f(Cand {
                    feature: START,
                    pos: be + self.spacing,
                    kind: GuideKind::Spacing,
                });
            }
            // A pair that starts at the same neighbor only repeats an edge.
            for g in near(s - be).filter(|g| g.1 != b && self.in_band(g, cross(&m.rect, h), h)) {
                f(Cand {
                    feature: START,
                    pos: be + g.0,
                    kind: GuideKind::EqualGap,
                });
            }
        }
        if feats & END != 0
            && let Some(a) = after
        {
            let as_ = span(&self.targets[a as usize].rect, h).0;
            if self.spacing > 0 {
                f(Cand {
                    feature: END,
                    pos: as_ - self.spacing,
                    kind: GuideKind::Spacing,
                });
            }
            for g in near(as_ - e).filter(|g| g.2 != a && self.in_band(g, cross(&m.rect, h), h)) {
                f(Cand {
                    feature: END,
                    pos: as_ - g.0,
                    kind: GuideKind::EqualGap,
                });
            }
        }
        // Centered between the two neighbors (equal gaps both sides).
        if feats & (START | END) == START | END
            && let (Some(b), Some(a)) = (before, after)
        {
            let be = span(&self.targets[b as usize].rect, h).1;
            let as_ = span(&self.targets[a as usize].rect, h).0;
            let free = as_ - be - (e - s);
            if free > 0 && free % 2 == 0 {
                f(Cand {
                    feature: START,
                    pos: be + free / 2,
                    kind: GuideKind::EqualGap,
                });
            }
        }
        // The size of a sibling (one edge moving).
        let one = feats & (START | END);
        if one == START || one == END {
            let sizes = if h { &self.widths } else { &self.heights };
            let len = e - s;
            let from = sizes.partition_point(|x| x.0 < len - tol);
            for w in sizes[from..]
                .iter()
                .take_while(|x| x.0 <= len + tol)
                .filter(|x| x.0 > 0)
            {
                if one == END {
                    f(Cand {
                        feature: END,
                        pos: s + w.0,
                        kind: GuideKind::SizeMatch,
                    });
                } else {
                    f(Cand {
                        feature: START,
                        pos: e - w.0,
                        kind: GuideKind::SizeMatch,
                    });
                }
            }
        }
    }

    /// The correction along x and y (`None`: nothing near) that snaps `m`
    /// to the nearest line, the nearest by distance and then by kind.
    pub fn snap(&self, m: &Moving) -> (Option<i32>, Option<i32>) {
        let tol = self.snap_distance;
        let axis = |h: bool| {
            let mut best: Option<(i32, i32)> = None;
            self.candidates(m, h, tol, &mut |c| {
                let d = c.pos - Self::value(m, h, c.feature);
                if d.abs() > tol {
                    return;
                }
                let score = d.abs() * 16 + c.kind.priority();
                if best.is_none_or(|(s, _)| score < s) {
                    best = Some((score, d));
                }
            });
            best.map(|b| b.1)
        };
        if tol == 0 {
            return (None, None);
        }
        (axis(true), axis(false))
    }

    /// Writes the guides of `m` where it is: every line it is exactly on
    /// (`lines`), and the distances to its neighbors (`distances`).
    pub fn annotate(&self, m: &Moving, lines: bool, distances: bool, out: &mut Vec<Guide>) {
        let first = out.len();
        if lines {
            for h in [true, false] {
                self.annotate_axis(m, h, out);
            }
        }
        if distances {
            for h in [true, false] {
                self.distances(m, h, first, out);
            }
        }
    }

    fn annotate_axis(&self, m: &Moving, h: bool, out: &mut Vec<Guide>) {
        let feats = if h { m.x } else { m.y };
        if feats == 0 {
            return;
        }
        let r = m.rect;
        let (s, e) = span(&r, h);
        let mc = cross(&r, h);
        let lines = if h { &self.xs } else { &self.ys };
        // The siblings an edge lines up with (their centers would only
        // repeat it).
        let mut edged = [PARENT; 64];
        let mut n_edged = 0;
        // Lines it is on (centers last: an edge or baseline lined up with
        // the same sibling says it already).
        for feat in [START, END, BASE, MID] {
            if feats & feat == 0 || (feat == BASE && !self.baselines) {
                continue;
            }
            let v = Self::value(m, h, feat);
            let from = lines.partition_point(|l| l.pos < v);
            for l in lines[from..].iter().take_while(|l| l.pos == v) {
                if l.matches & feat == 0 {
                    continue;
                }
                if matches!(l.kind, GuideKind::Edge | GuideKind::Baseline)
                    && l.target != PARENT
                    && n_edged < edged.len()
                {
                    edged[n_edged] = l.target;
                    n_edged += 1;
                }
                if l.kind == GuideKind::Center
                    && l.target != PARENT
                    && edged[..n_edged].contains(&l.target)
                {
                    continue;
                }
                let tc = if l.target == PARENT {
                    cross(&self.parent, h)
                } else {
                    cross(&self.targets[l.target as usize].rect, h)
                };
                match l.kind {
                    GuideKind::Padding => {
                        let (ps, pe) = span(&self.parent, h);
                        let (a, b) = if feat == START { (ps, s) } else { (e, pe) };
                        push_unique(
                            out,
                            Guide::Measure {
                                horizontal: h,
                                a,
                                b,
                                at: i32::midpoint(mc.0, mc.1),
                                kind: GuideKind::Padding,
                            },
                        );
                    }
                    GuideKind::Baseline => {
                        let t = &self.targets[l.target as usize].rect;
                        let (a, b) = (r.left.min(t.left), r.right.max(t.right));
                        push_line(out, false, v, a, b - 1, GuideKind::Baseline, false);
                    }
                    kind => {
                        // Along the container for its own lines; from the
                        // sibling to the moving rectangle otherwise.
                        let (a, b) = if l.target == PARENT {
                            tc
                        } else {
                            (mc.0.min(tc.0), mc.1.max(tc.1))
                        };
                        // A right or bottom edge is drawn on its last pixel.
                        let pos = if feat == END { v - 1 } else { v };
                        push_line(out, h, pos, a, b - 1, kind, feat == END);
                    }
                }
            }
        }
        // Spacing and equal gaps.
        let (before, after) = self.neighbours(&r, h, 0);
        let gap_before = before.map(|b| (s - span(&self.targets[b as usize].rect, h).1, b));
        let gap_after = after.map(|a| (span(&self.targets[a as usize].rect, h).0 - e, a));
        let at = |t: u32| {
            let tc = cross(&self.targets[t as usize].rect, h);
            i32::midpoint(mc.0.max(tc.0), mc.1.min(tc.1))
        };
        let moving_gaps = [(gap_before, true), (gap_after, false)];
        for (g, is_before) in moving_gaps {
            let Some((g, t)) = g else { continue };
            if g <= 0 {
                continue;
            }
            let (a, b) = if is_before { (s - g, s) } else { (e, e + g) };
            let feat = if is_before { START } else { END };
            if feats & feat == 0 {
                continue;
            }
            let other = if is_before { gap_after } else { gap_before };
            let both_equal =
                feats & (START | END) == START | END && other.is_some_and(|o| o.0 == g);
            let gaps = if h { &self.h_gaps } else { &self.v_gaps };
            let from = gaps.partition_point(|x| x.0 < g);
            let mut equal: [Option<(i32, u32, u32)>; 24] = [None; 24];
            let mut n = 0;
            for x in gaps[from..].iter().take_while(|x| x.0 == g) {
                // A pair sharing the neighbor only repeats an edge.
                if (is_before && x.1 == t) || (!is_before && x.2 == t) || !self.in_band(x, mc, h) {
                    continue;
                }
                if n < equal.len() {
                    equal[n] = Some(*x);
                    n += 1;
                }
            }
            if g == self.spacing && n == 0 && !both_equal {
                push_unique(
                    out,
                    Guide::Measure {
                        horizontal: h,
                        a,
                        b,
                        at: at(t),
                        kind: GuideKind::Spacing,
                    },
                );
                continue;
            }
            if n > 0 || both_equal {
                push_unique(
                    out,
                    Guide::Measure {
                        horizontal: h,
                        a,
                        b,
                        at: at(t),
                        kind: GuideKind::EqualGap,
                    },
                );
                for x in equal.iter().flatten() {
                    let (ra, rb) = (
                        &self.targets[x.1 as usize].rect,
                        &self.targets[x.2 as usize].rect,
                    );
                    let (ca, cb) = (cross(ra, h), cross(rb, h));
                    let at = i32::midpoint(ca.0.max(cb.0), ca.1.min(cb.1));
                    push_unique(
                        out,
                        Guide::Measure {
                            horizontal: h,
                            a: span(ra, h).1,
                            b: span(rb, h).0,
                            at,
                            kind: GuideKind::EqualGap,
                        },
                    );
                }
            }
        }
        // The size of a sibling (one edge moving).
        let one = feats & (START | END);
        if one == START || one == END {
            let sizes = if h { &self.widths } else { &self.heights };
            let len = e - s;
            let from = sizes.partition_point(|x| x.0 < len);
            // (At most a dozen siblings marked.)
            for (shown, w) in sizes[from..]
                .iter()
                .take_while(|x| x.0 == len)
                .take(12)
                .enumerate()
            {
                if shown == 0 {
                    out.push(Guide::Size {
                        rect: r,
                        horizontal: h,
                    });
                }
                out.push(Guide::Size {
                    rect: self.targets[w.1 as usize].rect,
                    horizontal: h,
                });
            }
        }
    }

    /// The distances from `m` to its nearest neighbors (or the container
    /// edges) along x (`h`) or y, unless a guide written since `first`
    /// shows them already.
    fn distances(&self, m: &Moving, h: bool, first: usize, out: &mut Vec<Guide>) {
        let r = m.rect;
        let (s, e) = span(&r, h);
        let mc = cross(&r, h);
        let (ps, pe) = span(&self.parent, h);
        let (before, after) = self.neighbours(&r, h, 0);
        let mid = |t: Option<u32>| match t {
            Some(t) => {
                let tc = cross(&self.targets[t as usize].rect, h);
                i32::midpoint(mc.0.max(tc.0), mc.1.min(tc.1))
            }
            None => i32::midpoint(mc.0, mc.1),
        };
        let a0 = before.map_or(ps, |b| span(&self.targets[b as usize].rect, h).1);
        let b1 = after.map_or(pe, |a| span(&self.targets[a as usize].rect, h).0);
        for (a, b, t) in [(a0, s, before), (e, b1, after)] {
            if b <= a {
                continue;
            }
            let shown = out[first..].iter().any(|g| matches!(g, Guide::Measure { horizontal, a: ga, b: gb, .. } if *horizontal == h && *ga == a && *gb == b));
            if !shown {
                out.push(Guide::Measure {
                    horizontal: h,
                    a,
                    b,
                    at: mid(t),
                    kind: GuideKind::Distance,
                });
            }
        }
    }
}

/// Adds a line, merged with a line of the same kind at the same place.
fn push_line(
    out: &mut Vec<Guide>,
    vertical: bool,
    pos: i32,
    a: i32,
    b: i32,
    kind: GuideKind,
    end: bool,
) {
    for g in out.iter_mut() {
        if let Guide::Line {
            vertical: v,
            pos: p,
            a: ga,
            b: gb,
            kind: k,
            end: e,
        } = g
            && *v == vertical
            && *p == pos
            && *k == kind
            && *e == end
        {
            *ga = (*ga).min(a);
            *gb = (*gb).max(b);
            return;
        }
    }
    out.push(Guide::Line {
        vertical,
        pos,
        a,
        b,
        kind,
        end,
    });
}

/// Adds a measure unless the same distance is shown already.
fn push_unique(out: &mut Vec<Guide>, g: Guide) {
    if let Guide::Measure { horizontal, a, b, at, .. } = g
        && out.iter().any(|x| matches!(x, Guide::Measure { horizontal: h, a: xa, b: xb, at: xt, .. } if *h == horizontal && *xa == a && *xb == b && *xt == at))
    {
        return;
    }
    out.push(g);
}

/// `v` on the grid of `step` whose origin is `origin`.
pub fn grid_snap(v: i32, origin: i32, step: i32) -> i32 {
    if step <= 1 {
        return v;
    }
    origin + ((v - origin) as f64 / step as f64).round() as i32 * step
}

// ---------------------------------------------------------------------------
// Text baselines
// ---------------------------------------------------------------------------

/// The text baseline of control `id`, as an offset from its top, from its
/// font's metrics and where it draws its text: labels at their `Layout`,
/// one-line controls (edits, buttons, check boxes, combo boxes) centered,
/// group boxes on their top border, memos and lists on their first line.
/// `None` for controls that show no text.
pub fn baseline_of(app: &App, id: ComponentId) -> Option<i32> {
    let c = app.control(id)?;
    let any = app.get_dyn(id)?;
    let class = any.class_name().to_ascii_lowercase();
    let font = app.effective_font(id);
    let fm = app.metrics().font_metrics(&font);
    let (th, asc) = (fm.height.max(1), fm.ascent.max(1));
    let h = c.ctl().height();
    let has = |p: &str| any.has_prop(p);
    if class.contains("label") || class == "statictext" || class == "dbtext" {
        let layout = any
            .get_prop("Layout")
            .map(|v| v.to_text().to_ascii_lowercase())
            .unwrap_or_default();
        let top = if layout.contains("center") {
            (h - th) / 2
        } else if layout.contains("bottom") {
            h - th
        } else {
            0
        };
        return Some(top + asc);
    }
    if class.contains("groupbox") || class.contains("radiogroup") || class.contains("checkgroup") {
        return Some(asc);
    }
    if c.accepts_children() {
        return None;
    }
    if (has("Caption") || has("Text")) && h <= 2 * th + 8 {
        return Some((h - th) / 2 + asc);
    }
    if has("Lines") || has("Items") {
        let i = c.client_insets();
        return Some(i.top + 2 + asc);
    }
    None
}

// ---------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------

/// The point size of the guide labels (distances, the position and size
/// readout): small, in the regular UI font (never bold), scaled with the
/// DPI by the widgetset like any text.
pub const LABEL_POINTS: i32 = 8;

/// The space around a label's text, across and down.
pub const LABEL_PADDING: (i32, i32) = (4, 1);

/// The font of the guide labels.
pub fn label_font() -> Font {
    OverlayMark::label_font(LABEL_POINTS)
}

/// The size of the label showing `text` (its text and the padding).
pub fn label_size(app: &App, text: &str) -> Size {
    let e = app.metrics().text_extent(text, &label_font());
    Size::new(
        e.cx + 2 * LABEL_PADDING.0,
        e.cy.max(1) + 2 * LABEL_PADDING.1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> GuideOptions {
        GuideOptions::default()
    }

    fn ctx(targets: Vec<Target>) -> SnapContext {
        let parent = Rect::new(0, 0, 400, 300);
        SnapContext::new(parent, parent, targets, &opts())
    }

    #[test]
    fn edges_snap_within_the_distance_and_not_beyond() {
        let c = ctx(vec![Target::new(Rect::bounds(100, 40, 80, 24))]);
        // Left 3 px right of the sibling's left: snaps back.
        let m = Moving::moved(Rect::bounds(103, 120, 60, 20), None);
        assert_eq!(c.snap(&m).0, Some(-3));
        // Right edge 2 px short of the sibling's right (180).
        let m = Moving::moved(Rect::bounds(122, 120, 56, 20), None);
        assert_eq!(c.snap(&m).0, Some(2));
        // Too far from everything.
        let m = Moving::moved(Rect::bounds(240, 120, 60, 20), None);
        assert_eq!(c.snap(&m).0, None);
    }

    #[test]
    fn the_nearest_line_wins_and_edges_beat_centres_at_the_same_distance() {
        let c = ctx(vec![
            Target::new(Rect::bounds(100, 40, 80, 24)),
            Target::new(Rect::bounds(260, 40, 40, 24)),
        ]);
        // Left at 98: edge 100 is 2 away.
        let m = Moving::moved(Rect::bounds(98, 120, 40, 20), None);
        assert_eq!(c.snap(&m).0, Some(2));
        // A center 3 to the right (140) and an edge 3 to the left (114):
        // the edge.
        let c = ctx(vec![
            Target::new(Rect::bounds(100, 40, 80, 24)),
            Target::new(Rect::bounds(10, 200, 104, 24)),
        ]);
        let m = Moving::moved(Rect::bounds(117, 120, 40, 20), None);
        assert_eq!(c.snap(&m).0, Some(-3));
    }

    #[test]
    fn centres_snap_to_siblings_and_the_container_middle() {
        let c = ctx(vec![Target::new(Rect::bounds(100, 40, 80, 24))]);
        // Center of the sibling is 140; moving 30 wide at 127 has mid 142.
        let m = Moving::moved(Rect::bounds(127, 150, 30, 20), None);
        assert_eq!(c.snap(&m).0, Some(-2));
        // The container's middle (200, 150).
        let m = Moving::moved(Rect::bounds(252, 143, 40, 10), None);
        assert_eq!(c.snap(&m).1, Some(2), "vertical middle 150");
        let mut out = Vec::new();
        let m = Moving::moved(Rect::bounds(180, 250, 40, 10), None);
        c.annotate(&m, true, false, &mut out);
        assert!(
            out.contains(&Guide::Line {
                vertical: true,
                pos: 200,
                a: 0,
                b: 299,
                kind: GuideKind::Center,
                end: false
            }),
            "{out:?}"
        );
    }

    #[test]
    fn baselines_snap_text_to_text() {
        // A label whose baseline is at 61, an edit 23 high with its
        // baseline 16 below its top.
        let c = ctx(vec![Target::with_baseline(
            Rect::bounds(16, 48, 60, 15),
            61,
        )]);
        // Baseline at 59, 2 above the label's; its middle (54) is only 1
        // from the label's (55), but text lines up first.
        let m = Moving::moved(Rect::bounds(90, 43, 120, 23), Some(16));
        assert_eq!(c.snap(&m).1, Some(2));
        let mut out = Vec::new();
        let m = Moving::moved(Rect::bounds(90, 45, 120, 23), Some(16));
        c.annotate(&m, true, false, &mut out);
        assert!(
            out.contains(&Guide::Line {
                vertical: false,
                pos: 61,
                a: 16,
                b: 209,
                kind: GuideKind::Baseline,
                end: false
            }),
            "{out:?}"
        );
        // Without baseline snapping the middle pulls it instead.
        let o = GuideOptions {
            baselines: false,
            ..opts()
        };
        let c = SnapContext::new(
            Rect::new(0, 0, 400, 300),
            Rect::new(0, 0, 400, 300),
            vec![Target::with_baseline(Rect::bounds(16, 48, 60, 15), 61)],
            &o,
        );
        let m = Moving::moved(Rect::bounds(90, 43, 120, 23), Some(16));
        assert_eq!(c.snap(&m).1, Some(1));
    }

    #[test]
    fn spacing_and_padding_snap_and_are_measured() {
        let c = ctx(vec![Target::new(Rect::bounds(100, 40, 80, 24))]);
        // 10 px right of the sibling: the 8 px spacing pulls it to 188.
        let m = Moving::moved(Rect::bounds(190, 40, 60, 24), None);
        assert_eq!(c.snap(&m).0, Some(-2));
        let mut out = Vec::new();
        c.annotate(
            &Moving::moved(Rect::bounds(188, 40, 60, 24), None),
            true,
            false,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 180,
                b: 188,
                at: 52,
                kind: GuideKind::Spacing
            }),
            "{out:?}"
        );
        // 6 px from the container's left: the 8 px padding.
        let m = Moving::moved(Rect::bounds(6, 200, 60, 24), None);
        assert_eq!(c.snap(&m).0, Some(2));
        out.clear();
        c.annotate(
            &Moving::moved(Rect::bounds(8, 200, 60, 24), None),
            true,
            false,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 0,
                b: 8,
                at: 212,
                kind: GuideKind::Padding
            }),
            "{out:?}"
        );
    }

    #[test]
    fn equal_gaps_in_a_row_snap_and_show_every_equal_gap() {
        // Two buttons 20 apart; a third to the right of them.
        let a = Rect::bounds(20, 40, 60, 24);
        let b = Rect::bounds(100, 40, 60, 24);
        let c = ctx(vec![Target::new(a), Target::new(b)]);
        let m = Moving::moved(Rect::bounds(183, 40, 60, 24), None); // gap 23
        assert_eq!(c.snap(&m).0, Some(-3), "gap 20 like the others");
        let mut out = Vec::new();
        c.annotate(
            &Moving::moved(Rect::bounds(180, 40, 60, 24), None),
            true,
            false,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 160,
                b: 180,
                at: 52,
                kind: GuideKind::EqualGap
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 80,
                b: 100,
                at: 52,
                kind: GuideKind::EqualGap
            }),
            "{out:?}"
        );
        // Centered between two neighbors.
        let c = ctx(vec![
            Target::new(Rect::bounds(20, 40, 60, 24)),
            Target::new(Rect::bounds(200, 40, 60, 24)),
        ]);
        let m = Moving::moved(Rect::bounds(112, 40, 50, 24), None); // free 70: centered at 115
        assert_eq!(c.snap(&m).0, Some(3));
        out.clear();
        c.annotate(
            &Moving::moved(Rect::bounds(115, 40, 50, 24), None),
            true,
            false,
            &mut out,
        );
        let equal = out
            .iter()
            .filter(|g| {
                matches!(
                    g,
                    Guide::Measure {
                        kind: GuideKind::EqualGap,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(equal, 2, "{out:?}");
    }

    #[test]
    fn resizing_snaps_the_moving_edge_and_matches_sizes() {
        let c = ctx(vec![
            Target::new(Rect::bounds(100, 40, 80, 24)),
            Target::new(Rect::bounds(100, 200, 120, 30)),
        ]);
        // Right edge dragged: the width 118 is 2 short of the sibling's 120
        // (and no edge nearer).
        let m = Moving::resized(Rect::bounds(260, 100, 118, 24), false, false, true, false);
        assert_eq!(c.snap(&m).0, Some(2));
        let mut out = Vec::new();
        let m = Moving::resized(Rect::bounds(260, 100, 120, 24), false, false, true, false);
        c.annotate(&m, true, false, &mut out);
        assert!(
            out.contains(&Guide::Size {
                rect: Rect::bounds(100, 200, 120, 30),
                horizontal: true
            }),
            "{out:?}"
        );
        // Only the moving edge snaps: a left edge near 100 is ignored when
        // the right edge moves.
        let m = Moving::resized(Rect::bounds(102, 100, 31, 24), false, false, true, false);
        assert_eq!(c.snap(&m).0, None);
        // Bottom edge to the sibling's bottom.
        let m = Moving::resized(Rect::bounds(300, 30, 40, 32), false, false, false, true);
        assert_eq!(c.snap(&m).1, Some(2));
    }

    #[test]
    fn nested_containers_use_their_own_client_area() {
        // A panel's client area at (50, 60) in root coordinates.
        let parent = Rect::bounds(50, 60, 200, 100);
        let c = SnapContext::new(parent, parent, vec![], &opts());
        let m = Moving::moved(Rect::bounds(55, 120, 40, 20), None);
        assert_eq!(c.snap(&m).0, Some(3), "the panel's padding at 58");
        let m = Moving::moved(Rect::bounds(51, 100, 40, 20), None);
        assert_eq!(c.snap(&m).0, Some(-1), "the panel's left edge");
        let mut out = Vec::new();
        c.annotate(
            &Moving::moved(Rect::bounds(58, 100, 40, 20), None),
            false,
            true,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 50,
                b: 58,
                at: 110,
                kind: GuideKind::Distance
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: false,
                a: 120,
                b: 160,
                at: 78,
                kind: GuideKind::Distance
            }),
            "{out:?}"
        );
    }

    #[test]
    fn a_group_snaps_by_its_bounding_box() {
        // Two selected controls, moved together: their box is what snaps.
        let c = ctx(vec![Target::new(Rect::bounds(100, 40, 80, 24))]);
        let group = Rect::bounds(10, 100, 30, 20).union(&Rect::bounds(60, 140, 20, 20));
        // The box 46..116 is near nothing.
        let m = Moving::moved(group.offset(36, 0), None);
        assert_eq!(c.snap(&m).0, None);
        // The box 102..172: its left edge 2 from the sibling's left.
        let m = Moving::moved(group.offset(92, 0), None);
        assert_eq!(c.snap(&m).0, Some(-2));
    }

    #[test]
    fn distances_go_to_the_nearest_neighbour_or_the_edge() {
        let c = ctx(vec![
            Target::new(Rect::bounds(10, 40, 40, 24)),
            Target::new(Rect::bounds(300, 40, 40, 24)),
        ]);
        let mut out = Vec::new();
        c.annotate(
            &Moving::moved(Rect::bounds(100, 40, 60, 24), None),
            false,
            true,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 50,
                b: 100,
                at: 52,
                kind: GuideKind::Distance
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: true,
                a: 160,
                b: 300,
                at: 52,
                kind: GuideKind::Distance
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Measure {
                horizontal: false,
                a: 0,
                b: 40,
                at: 130,
                kind: GuideKind::Distance
            }),
            "{out:?}"
        );
    }

    #[test]
    fn every_sibling_on_a_line_and_the_container_show_at_once() {
        // Three siblings with their left edges at 40 (different rows), one
        // to the right whose top and bottom the moving box shares.
        let c = ctx(vec![
            Target::new(Rect::bounds(40, 20, 60, 20)),
            Target::new(Rect::bounds(40, 60, 80, 20)),
            Target::new(Rect::bounds(200, 150, 50, 20)),
            Target::new(Rect::bounds(40, 250, 30, 20)),
        ]);
        let mut out = Vec::new();
        c.annotate(
            &Moving::moved(Rect::bounds(40, 150, 50, 20), None),
            true,
            false,
            &mut out,
        );
        // One left-edge line through all three and the moving box.
        assert!(
            out.contains(&Guide::Line {
                vertical: true,
                pos: 40,
                a: 20,
                b: 269,
                kind: GuideKind::Edge,
                end: false
            }),
            "{out:?}"
        );
        // Top and bottom with the sibling to the right (the bottom on its
        // last pixel); its center would only repeat them.
        assert!(
            out.contains(&Guide::Line {
                vertical: false,
                pos: 150,
                a: 40,
                b: 249,
                kind: GuideKind::Edge,
                end: false
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Line {
                vertical: false,
                pos: 169,
                a: 40,
                b: 249,
                kind: GuideKind::Edge,
                end: true
            }),
            "{out:?}"
        );
        assert!(
            !out.iter().any(|g| matches!(
                g,
                Guide::Line {
                    vertical: false,
                    kind: GuideKind::Center,
                    ..
                }
            )),
            "{out:?}"
        );
        // In the container's bottom right corner: both its edges, along it.
        out.clear();
        c.annotate(
            &Moving::moved(Rect::new(350, 280, 400, 300), None),
            true,
            false,
            &mut out,
        );
        assert!(
            out.contains(&Guide::Line {
                vertical: true,
                pos: 399,
                a: 0,
                b: 299,
                kind: GuideKind::Edge,
                end: true
            }),
            "{out:?}"
        );
        assert!(
            out.contains(&Guide::Line {
                vertical: false,
                pos: 299,
                a: 0,
                b: 399,
                kind: GuideKind::Edge,
                end: true
            }),
            "{out:?}"
        );
    }

    #[test]
    fn labels_use_the_regular_ui_font() {
        let f = label_font();
        assert!(!f.style.contains(ccl::types::FontStyle::Bold));
        assert_eq!(
            f.name,
            ccl::types::Font::default().name,
            "the UI font family"
        );
    }

    #[test]
    fn grid_snap_is_relative_to_the_container() {
        assert_eq!(grid_snap(13, 0, 8), 16);
        assert_eq!(grid_snap(13, 3, 8), 11);
        assert_eq!(grid_snap(13, 0, 1), 13);
    }
}
