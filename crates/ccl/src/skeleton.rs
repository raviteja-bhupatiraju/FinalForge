//! `Skeleton` and `SkeletonPanel`: gray placeholder shapes shown while
//! content loads, with a soft highlight sweeping across them (the
//! "shimmer").
//!
//! The shimmer moves by [`crate::motion`]'s clock and asks for frames only
//! while the control is on screen and animations are on
//! ([`crate::visuals::animations_enabled`]: not with reduced motion, not in
//! high contrast); otherwise the shapes are still and nothing runs.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics, ellipse_path, round_rect_path};
use crate::types::*;

crate::ccl_enum! {
    /// `Shape` of a [`Skeleton`].
    #[derive(Default)]
    pub enum SkeletonShape {
        /// `Lines` bars of text, the last one shorter.
        #[default]
        Text => "sksText",
        Rect => "sksRect",
        RoundRect => "sksRoundRect",
        Circle => "sksCircle",
    }
}

/// One sweep of the shimmer, in milliseconds.
pub const SHIMMER_MS: u64 = 1500;
/// The time between shimmer frames.
pub const SHIMMER_FRAME_MS: u64 = 33;

/// The shimmer's clock: when it started (while it runs), and how many
/// frames it asked for (for tests: none while hidden).
#[derive(Clone, Debug, Default)]
pub(crate) struct Shimmer {
    started: Option<Instant>,
    requests: u64,
}

impl Shimmer {
    /// Where the sweep is at `now`: 0 (entering on the left) to 1 (gone
    /// on the right); `None` while still.
    fn phase(&self, now: Instant) -> Option<f64> {
        let s = self.started?;
        let ms = now.saturating_duration_since(s).as_millis() as u64 % SHIMMER_MS;
        Some(ms as f64 / SHIMMER_MS as f64)
    }
    /// From the idle cycle: runs (repaint, next frame asked for) while
    /// `on` and the control is on screen with animations enabled; stops
    /// otherwise.
    fn tick(&mut self, app: &App, ctl: &mut ControlBase, on: bool) {
        let run = on
            && !ctl.base.is_designing()
            && crate::visuals::animations_enabled()
            && crate::motion::on_screen(app, ctl);
        if run {
            if self.started.is_none() {
                self.started = Some(crate::motion::now());
            }
            ctl.invalidate();
            crate::motion::request_frame(Duration::from_millis(SHIMMER_FRAME_MS));
            self.requests += 1;
        } else if self.started.take().is_some() {
            ctl.invalidate();
        }
    }
}

/// The placeholder colors over background `back`: the shapes, and the
/// highlight that sweeps over them.
pub(crate) fn skeleton_colors(back: Color) -> (Color, Color) {
    // The highlight is lighter than the shapes on either palette.
    if crate::styles::is_dark() {
        (
            crate::visuals::mix(back, Color::WHITE, 0.09),
            crate::visuals::mix(back, Color::WHITE, 0.17),
        )
    } else {
        (
            crate::visuals::mix(back, Color::WINDOW_TEXT, 0.11),
            crate::visuals::mix(back, Color::WINDOW_TEXT, 0.035),
        )
    }
}

/// The part of convex polygon `poly` between `x0` and `x1`.
fn clip_x(poly: &[PointF], x0: f64, x1: f64) -> Vec<PointF> {
    let clip = |pts: Vec<PointF>, keep: &dyn Fn(f64) -> bool, edge: f64| -> Vec<PointF> {
        let mut out = Vec::with_capacity(pts.len() + 2);
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let (ia, ib) = (keep(a.0), keep(b.0));
            if ia {
                out.push(a);
            }
            if ia != ib && (b.0 - a.0).abs() > f64::EPSILON {
                let t = (edge - a.0) / (b.0 - a.0);
                out.push((edge, a.1 + t * (b.1 - a.1)));
            }
        }
        out
    };
    let p = clip(poly.to_vec(), &|x| x >= x0, x0);
    clip(p, &|x| x <= x1, x1)
}

/// Paints placeholder shape `poly` (convex): `base`, with the shimmer
/// band (center and half width, in the same coordinates) blended towards
/// `glow`.  In high contrast an outline in `clGrayText`.
pub(crate) fn paint_shape(
    c: &mut dyn Canvas,
    poly: &[PointF],
    base: Color,
    glow: Color,
    band: Option<(f64, f64)>,
) {
    if poly.len() < 3 {
        return;
    }
    if c.character_cell().is_some() {
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in poly {
            l = l.min(p.0);
            t = t.min(p.1);
            r = r.max(p.0);
            b = b.max(p.1);
        }
        c.fill_rect(
            Rect::new(l as i32, t as i32, r as i32, b as i32),
            Color::GRAY_TEXT,
        );
        return;
    }
    let old = c.set_antialias(true);
    if crate::visuals::hc() {
        let pen = crate::graphics::Pen {
            color: Color::GRAY_TEXT,
            width: 1,
            ..Default::default()
        };
        // The outline inside the shape (a stroke on the edge would lose its
        // outer half to the clip at the control's border).
        let (min_x, max_x, min_y, max_y) = poly.iter().fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(a, b, c, d), p| (a.min(p.0), b.max(p.0), c.min(p.1), d.max(p.1)),
        );
        let (cx, cy) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
        let (sx, sy) = (
            ((max_x - min_x - 1.0) / (max_x - min_x)).max(0.0),
            ((max_y - min_y - 1.0) / (max_y - min_y)).max(0.0),
        );
        let inset: Vec<PointF> = poly
            .iter()
            .map(|p| (cx + (p.0 - cx) * sx, cy + (p.1 - cy) * sy))
            .collect();
        c.fill_path(
            &crate::graphics::stroke_outline(&inset, true, &pen),
            Color::GRAY_TEXT,
            FillRule::NonZero,
        );
        c.set_antialias(old);
        return;
    }
    c.fill_path(&[poly.to_vec()], base, FillRule::NonZero);
    if let Some((cx, hw)) = band.filter(|b| b.1 > 0.0) {
        let (min_x, max_x) = poly
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let x0 = min_x.max(cx - hw).floor();
        let x1 = max_x.min(cx + hw).ceil();
        let mut x = x0;
        while x < x1 {
            let t = (1.0 - ((x + 0.5 - cx).abs() / hw)).clamp(0.0, 1.0);
            // Smooth in and out.
            let k = t * t * (3.0 - 2.0 * t);
            if k > 0.02 {
                let strip = clip_x(poly, x.max(min_x), (x + 1.0).min(max_x));
                if strip.len() >= 3 {
                    c.fill_path(
                        &[strip],
                        crate::graphics::blend_colors(base, glow, k),
                        FillRule::NonZero,
                    );
                }
            }
            x += 1.0;
        }
    }
    c.set_antialias(old);
}

/// The shimmer band over a width `w` at `phase`: its center and half width.
fn band_at(phase: Option<f64>, w: i32) -> Option<(f64, f64)> {
    let p = phase?;
    let hw = (f64::from(w) * 0.3).clamp(40.0, 220.0);
    Some((-hw + p * (f64::from(w) + 2.0 * hw), hw))
}

/// A rounded rectangle as a polygon.
fn rrect(r: Rect, radius: f64) -> Vec<PointF> {
    let rad = radius
        .min(f64::from(r.width().min(r.height())) / 2.0)
        .max(0.0);
    if rad <= 0.0 {
        let (l, t, rr, b) = (
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.right),
            f64::from(r.bottom),
        );
        return vec![(l, t), (rr, t), (rr, b), (l, b)];
    }
    round_rect_path(
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
        rad,
        rad,
    )
}

fn circle(r: Rect) -> Vec<PointF> {
    let s = r.width().min(r.height());
    let (l, t) = (r.left + (r.width() - s) / 2, r.top + (r.height() - s) / 2);
    ellipse_path(
        f64::from(l),
        f64::from(t),
        f64::from(l + s),
        f64::from(t + s),
    )
}

/// The bars of a text placeholder of `lines` lines in `r`, the last one
/// `last_pct` per cent of the width.
pub(crate) fn text_bars(r: Rect, lines: i32, last_pct: i32) -> Vec<Rect> {
    let n = lines.max(1);
    let slot = r.height() / n;
    if slot <= 0 {
        return Vec::new();
    }
    let bar = (slot * 3 / 5).clamp(4.min(slot), 14);
    (0..n)
        .map(|i| {
            let w = if i == n - 1 && n > 1 {
                r.width() * last_pct.clamp(10, 100) / 100
            } else {
                r.width()
            };
            Rect::bounds(r.left, r.top + i * slot + (slot - bar) / 2, w, bar)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Skeleton
// ---------------------------------------------------------------------------

/// `Skeleton`: one placeholder: lines of text, a rectangle (rounded or
/// not) or a circle, shimmering while `Animate`.
#[derive(Debug)]
pub struct Skeleton {
    pub ctl: ControlBase,
    pub(crate) shape: SkeletonShape,
    pub(crate) lines: i32,
    pub(crate) last_line_width: i32,
    pub(crate) radius: i32,
    pub(crate) animate: bool,
    shimmer: Shimmer,
}

impl Default for Skeleton {
    fn default() -> Self {
        Skeleton {
            ctl: ControlBase::with_size(200, 60),
            shape: SkeletonShape::Text,
            lines: 3,
            last_line_width: 60,
            radius: 6,
            animate: true,
            shimmer: Shimmer::default(),
        }
    }
}

impl Skeleton {
    crate::property! {
        /// `Shape`: text lines, a rectangle, a rounded rectangle or a circle.
        shape, set_shape: SkeletonShape => Dirty::PAINT;
        /// `Lines`: the bars of a text placeholder.
        lines, set_lines: i32 => Dirty::PAINT;
        /// `LastLineWidth`: the last bar's width, per cent.
        last_line_width, set_last_line_width: i32 => Dirty::PAINT;
        /// `Radius`: the corners of a rounded rectangle.
        radius, set_radius: i32 => Dirty::PAINT;
        /// `Animate`: the shimmer sweeps (when animations are on).
        animate, set_animate: bool => Dirty::PAINT;
    }
    /// The shimmer's position at `now` (0..1), `None` while still.
    pub fn shimmer_phase(&self, now: Instant) -> Option<f64> {
        self.shimmer.phase(now)
    }
    /// How many frames the shimmer asked for so far.
    pub fn frame_requests(&self) -> u64 {
        self.shimmer.requests
    }
    /// The placeholder shapes (client coordinates).
    pub fn shapes(&self) -> Vec<Vec<PointF>> {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        match self.shape {
            SkeletonShape::Text => text_bars(r, self.lines, self.last_line_width)
                .into_iter()
                .map(|b| rrect(b, f64::from(b.height()) / 2.0))
                .collect(),
            SkeletonShape::Rect => vec![rrect(r, 0.0)],
            SkeletonShape::RoundRect => vec![rrect(r, f64::from(self.radius))],
            SkeletonShape::Circle => vec![circle(r)],
        }
    }
}

crate::impl_component!(Skeleton, class = "Skeleton", control = ctl);

impl Component for Skeleton {
    fn wants_idle(&self) -> bool {
        (self.animate && self.ctl.visible()) || self.shimmer.started.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        let on = self.animate;
        self.shimmer.tick(app, &mut self.ctl, on);
    }
}

impl Control for Skeleton {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        None
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let (base, glow) = skeleton_colors(info.color);
        let band = band_at(self.shimmer.phase(crate::motion::now()), r.width());
        for s in self.shapes() {
            paint_shape(c, &s, base, glow, band);
        }
    }
}

crate::published! {
    impl Skeleton {
        @base ctl;
        Shape: Ident (shape, set_shape);
        Lines: Int (lines, set_lines);
        LastLineWidth: Int (last_line_width, set_last_line_width);
        Radius: Int (radius, set_radius);
        Animate: Bool (animate, set_animate);
    }
}

// ---------------------------------------------------------------------------
// SkeletonPanel
// ---------------------------------------------------------------------------

/// `SkeletonPanel`: a container that, while `Loading`, hides its controls
/// and shows a placeholder for each where it is: bars for labels and
/// edits, lines for memos and lists, rounded boxes for buttons and
/// pictures, circles for avatars.  `Loading = False` shows the controls
/// again (those that were hidden before stay hidden).  While designing
/// the controls stay in view.
#[derive(Debug)]
pub struct SkeletonPanel {
    pub ctl: ControlBase,
    loading: bool,
    pub(crate) animate: bool,
    /// The controls `Loading` hid, to show again.
    hidden: Vec<ComponentId>,
    /// `Loading` changed and the controls are not hidden or shown yet.
    pending: bool,
    shimmer: Shimmer,
    /// Placeholders cached by the idle cycle (it has the application): the
    /// shape kind and rectangle of each hidden control.
    places: Vec<(Placeholder, Rect)>,
}

/// What a hidden control's placeholder looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placeholder {
    /// One bar of text (a label, an edit).
    Bar,
    /// Several lines (a memo, a list).
    Lines,
    /// A rounded box (a button, a picture, anything else).
    Box,
    Circle,
}

impl Default for SkeletonPanel {
    fn default() -> Self {
        SkeletonPanel {
            ctl: ControlBase::with_size(260, 160),
            loading: false,
            animate: true,
            hidden: Vec::new(),
            pending: false,
            shimmer: Shimmer::default(),
            places: Vec::new(),
        }
    }
}

/// The placeholder for a control of class `class` sized `w` x `h`.
pub fn placeholder_for(class: &str, w: i32, h: i32) -> Placeholder {
    let has = |s: &str| class.contains(s);
    if has("Avatar") || (has("Shape") && (w - h).abs() <= 2) {
        Placeholder::Circle
    } else if has("Memo")
        || has("ListBox")
        || has("RichEdit")
        || has("ListView")
        || has("TreeView")
        || has("Grid")
        || has("CodeEdit")
    {
        Placeholder::Lines
    } else if h <= 32
        && [
            "Label",
            "StaticText",
            "Edit",
            "ComboBox",
            "DateTimePicker",
            "CheckBox",
            "RadioButton",
            "SpinEdit",
            "NumberBox",
        ]
        .iter()
        .any(|s| has(s))
    {
        Placeholder::Bar
    } else {
        Placeholder::Box
    }
}

impl SkeletonPanel {
    crate::property! {
        /// `Animate`: the shimmer sweeps (when animations are on).
        animate, set_animate: bool => Dirty::PAINT;
    }
    /// `Loading`.
    pub fn loading(&self) -> bool {
        self.loading
    }
    /// `Loading`: the controls hide or show at the next idle cycle (or
    /// at once with [`SkeletonPanel::apply_loading`]).
    pub fn set_loading(&mut self, v: bool) {
        if v != self.loading {
            self.loading = v;
            self.pending = true;
            self.ctl.invalidate();
        }
    }
    /// The placeholders shown (kind, client rectangle).
    pub fn placeholders(&self) -> &[(Placeholder, Rect)] {
        &self.places
    }
    /// The shimmer's position at `now`, `None` while still.
    pub fn shimmer_phase(&self, now: Instant) -> Option<f64> {
        self.shimmer.phase(now)
    }
    /// How many frames the shimmer asked for so far.
    pub fn frame_requests(&self) -> u64 {
        self.shimmer.requests
    }
    /// Hides or shows the controls for `Loading` now.
    pub fn apply_loading(&mut self, app: &mut App) {
        self.pending = false;
        if self.ctl.base.is_designing() || self.ctl.base.is_loading() {
            self.places.clear();
            return;
        }
        if self.loading {
            self.places.clear();
            for ch in self.ctl.children().to_vec() {
                let Some(c) = app.control(ch) else { continue };
                let b = c.ctl().bounds();
                // An empty, auto-sized label has nothing to stand for.
                let place = (b.width() >= 2 && b.height() >= 2)
                    .then(|| (placeholder_for(c.class_name(), b.width(), b.height()), b));
                if c.ctl().visible() {
                    self.places.extend(place);
                    if !self.hidden.contains(&ch) {
                        self.hidden.push(ch);
                    }
                    if let Some(c) = app.control_mut(ch) {
                        c.ctl_mut().set_visible(false);
                    }
                } else if self.hidden.contains(&ch) {
                    self.places.extend(place);
                }
            }
        } else {
            for ch in std::mem::take(&mut self.hidden) {
                if let Some(c) = app.control_mut(ch) {
                    c.ctl_mut().set_visible(true);
                }
            }
            self.places.clear();
        }
        self.ctl.invalidate();
    }
}

crate::impl_component!(SkeletonPanel, class = "SkeletonPanel", control = ctl);

impl Component for SkeletonPanel {
    fn wants_idle(&self) -> bool {
        self.pending
            || (self.loading && self.animate && self.ctl.visible())
            || self.shimmer.started.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.apply_loading(app);
        }
        let on = self.loading && self.animate && !self.places.is_empty();
        self.shimmer.tick(app, &mut self.ctl, on);
    }
    fn loaded(&mut self, app: &mut App) {
        if self.loading {
            self.apply_loading(app);
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            self.hidden.retain(|c| *c != component);
        }
    }
}

impl Control for SkeletonPanel {
    fn accepts_children(&self) -> bool {
        true
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn child_list_changed(&mut self, _app: &mut App, child: ComponentId, inserted: bool) {
        if inserted && self.loading {
            self.pending = true;
        } else if !inserted {
            self.hidden.retain(|c| *c != child);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        if !self.loading || self.places.is_empty() {
            if self.ctl.base.is_designing() {
                c.frame_rect(r, crate::visuals::border_color(Color::GRAY));
            }
            return;
        }
        let (base, glow) = skeleton_colors(info.color);
        let band = band_at(self.shimmer.phase(crate::motion::now()), r.width());
        let o = self.client_origin();
        for (kind, b) in &self.places {
            let b = b.offset(o.x, o.y);
            match kind {
                Placeholder::Bar => {
                    let h = (b.height() * 3 / 5).clamp(8, 14).min(b.height());
                    let bar = Rect::bounds(b.left, b.top + (b.height() - h) / 2, b.width(), h);
                    paint_shape(c, &rrect(bar, f64::from(h) / 2.0), base, glow, band);
                }
                Placeholder::Lines => {
                    let lines = (b.height() / 22).clamp(1, 12);
                    for bar in text_bars(b.inflate(-6, -4), lines, 55) {
                        paint_shape(
                            c,
                            &rrect(bar, f64::from(bar.height()) / 2.0),
                            base,
                            glow,
                            band,
                        );
                    }
                }
                Placeholder::Box => paint_shape(c, &rrect(b, 6.0), base, glow, band),
                Placeholder::Circle => paint_shape(c, &circle(b), base, glow, band),
            }
        }
    }
}

crate::published! {
    impl SkeletonPanel {
        @base ctl;
        Loading: Bool { get(s) s.loading; set(s, v) s.set_loading(v); }
        Animate: Bool (animate, set_animate);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Skeleton>();
    classes.register::<SkeletonPanel>();
}

/// Screen readers hear "Loading" (a busy placeholder has nothing else to
/// say).
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    crate::access::set_class_accessible_info::<Skeleton>(|_s, _app, info| {
        if info.name.is_empty() {
            info.name = "Loading".into();
        }
        info.states.focusable = false;
    });
    crate::access::set_class_accessible_info::<SkeletonPanel>(|p, _app, info| {
        if p.loading() {
            info.description = if info.description.is_empty() {
                "Loading".into()
            } else {
                format!("{} (loading)", info.description)
            };
        }
    });
}
