//! `Chart` (after Lazarus' TAChart and TeeChart, aimed at science first):
//! panes with any of four axes each, series of many kinds on columnar
//! data, annotations, a legend, themes, and the mouse and keyboard tools
//! of a `ChartToolset`.
//!
//! A chart is designed and streamed like any component: the series, panes
//! and annotations are collections.  Each series' `Values` are lines
//! `label=value` (or `x=y`, or just `y`), optionally followed by
//! `;color` for the point's own color (`Jan=12;clRed`); `Values2`,
//! `XError`, `YError`, `Sizes` and `ColorValues` hold the other columns.
//! Big data is set from code (`ChartSeries::set_xy`, `append`) or comes
//! from a dataset (`DataSource`, the series' `XField` and `YField`).

use std::cell::Cell;
use std::cmp::Ordering;

use ccl::app::App;
use ccl::collection::{Collection, CollectionItem};
use ccl::component::{Component, ComponentId, Operation};
use ccl::controls::{Control, ControlBase, Dirty, PaintInfo};
use ccl::event::Event;
use ccl::graphics::Canvas;
use ccl::messages::*;
use ccl::types::*;

use crate::charttools::{ChartToolKind, ChartToolset};
use crate::layout::{Layout, Metrics, PaneBox};
use crate::model::*;
use crate::numeric::Run;
use crate::scale::Transform;

pub use crate::look::PALETTE;
pub use crate::model::{AxisRange, ChartAxis, ChartPoint, ChartSeries, SeriesKind};
pub use crate::scale::{format_date_time, format_value, ticks};

/// A clicked point (`OnPointClick`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartPointArgs {
    pub series: usize,
    pub index: usize,
}

/// `OnClickSeries`: the series and point clicked, with the button and the
/// mouse position.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartClickArgs {
    pub series: usize,
    pub index: usize,
    pub button: MouseButton,
    pub x: i32,
    pub y: i32,
}

/// `OnSelectionChanged`: how many points the rubber band took and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartSelectionArgs {
    pub count: usize,
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

/// The visible part of the data (`LogicalExtent`): x and y ranges of the
/// main pane's primary axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartExtent {
    pub x: (f64, f64),
    pub y: (f64, f64),
}

/// A point found under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub series: usize,
    pub index: usize,
    /// Distance in device pixels (0: inside a bar).
    pub distance: f64,
}

type Views = Vec<[Option<(f64, f64)>; 4]>;

/// A mouse drag in progress.
#[derive(Clone, Debug)]
pub(crate) enum Drag {
    Zoom {
        a: Point,
        b: Point,
        pane: usize,
        only: Option<AxisId>,
    },
    Pan {
        from: Point,
        pane: usize,
        only: Option<AxisId>,
        start: Vec<(AxisId, Transform)>,
    },
    Select {
        a: Point,
        b: Point,
    },
}

impl Drag {
    pub(crate) fn rect(&self) -> Option<(Point, Point, u8)> {
        match self {
            Drag::Zoom { a, b, .. } => Some((*a, *b, 0)),
            Drag::Select { a, b } => Some((*a, *b, 1)),
            Drag::Pan { .. } => None,
        }
    }
}

/// `Chart`.
#[derive(Debug)]
pub struct Chart {
    pub(crate) ctl: ControlBase,
    pub(crate) series: Collection<ChartSeries>,
    pub(crate) panes: Collection<ChartPane>,
    pub(crate) annotations: Collection<ChartAnnotation>,
    pub(crate) title: String,
    pub(crate) legend: bool,
    pub(crate) legend_position: LegendPosition,
    pub(crate) legend_columns: i32,
    pub(crate) margin: i32,
    pub(crate) left_axis: ChartAxis,
    pub(crate) right_axis: ChartAxis,
    pub(crate) bottom_axis: ChartAxis,
    pub(crate) top_axis: ChartAxis,
    pub(crate) theme: ChartTheme,
    pub(crate) palette: ChartPalette,
    pub(crate) main_weight: f64,
    pub(crate) main_title: String,
    pub(crate) live_window: f64,
    pub(crate) antialias: bool,
    pub(crate) toolset: Option<ComponentId>,
    pub(crate) data_source: Option<ComponentId>,
    pub(crate) bound: Option<(u64, ComponentId)>,
    /// The zoomed or panned ranges per pane and axis (`None`: automatic).
    pub(crate) views: Views,
    history: Vec<Views>,
    pub(crate) drag: Option<Drag>,
    /// The mouse, for the crosshair and the point hint.
    pub(crate) mouse: Option<Point>,
    pub(crate) crosshair: bool,
    pub(crate) hint: Option<(Point, String)>,
    /// The two data cursors and which one the next click sets.
    pub(crate) cursors: [Option<(usize, usize)>; 2],
    next_cursor: usize,
    pub(crate) selection: Vec<(usize, usize)>,
    /// The keyboard cursor.
    pub(crate) kb: Option<(usize, usize)>,
    pub(crate) focused: bool,
    /// The scale of the last paint (events work with it).
    last_scale: Cell<f64>,
    pub on_point_click: Event<ChartPointArgs>,
    pub on_click_series: Event<ChartClickArgs>,
    pub on_extent_changed: Event<()>,
    pub on_selection_changed: Event<ChartSelectionArgs>,
    pub on_cursor_moved: Event<ChartPointArgs>,
}

impl Default for Chart {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 200);
        ctl.color = Color::WINDOW;
        ctl.set_tab_stop(true);
        Chart {
            ctl,
            series: Collection::new(),
            panes: Collection::new(),
            annotations: Collection::new(),
            title: String::new(),
            legend: true,
            legend_position: LegendPosition::Right,
            legend_columns: 0,
            margin: 8,
            left_axis: ChartAxis::default(),
            right_axis: ChartAxis::hidden(),
            bottom_axis: ChartAxis::default(),
            top_axis: ChartAxis::hidden(),
            theme: ChartTheme::Auto,
            palette: ChartPalette::Default,
            main_weight: 1.0,
            main_title: String::new(),
            live_window: 0.0,
            antialias: true,
            toolset: None,
            data_source: None,
            bound: None,
            views: Vec::new(),
            history: Vec::new(),
            drag: None,
            mouse: None,
            crosshair: false,
            hint: None,
            cursors: [None, None],
            next_cursor: 0,
            selection: Vec::new(),
            kb: None,
            focused: false,
            last_scale: Cell::new(1.0),
            on_point_click: Event::new(),
            on_click_series: Event::new(),
            on_extent_changed: Event::new(),
            on_selection_changed: Event::new(),
            on_cursor_moved: Event::new(),
        }
    }
}

impl Chart {
    ccl::property! {
        /// `Title`.
        title, set_title: String => Dirty::PAINT;
        /// `Legend.Visible`.
        legend, set_legend: bool => Dirty::PAINT;
        legend_position, set_legend_position: LegendPosition => Dirty::PAINT;
        legend_columns, set_legend_columns: i32 => Dirty::PAINT;
        margin, set_margin: i32 => Dirty::PAINT;
        theme, set_theme: ChartTheme => Dirty::PAINT;
        palette, set_palette: ChartPalette => Dirty::PAINT;
        main_weight, set_main_weight: f64 => Dirty::PAINT;
        main_title, set_main_title: String => Dirty::PAINT;
        live_window, set_live_window: f64 => Dirty::PAINT;
        antialias, set_antialias: bool => Dirty::PAINT;
    }
    /// The grid lines at the ticks (both primary axes).
    pub fn grid(&self) -> bool {
        self.left_axis.grid
    }
    pub fn set_grid(&mut self, v: bool) {
        self.left_axis.grid = v;
        self.bottom_axis.grid = v;
        self.ctl.invalidate();
    }
    /// `LeftAxis.Title`.
    pub fn left_title(&self) -> &str {
        &self.left_axis.title
    }
    pub fn set_left_title(&mut self, v: impl Into<String>) {
        self.left_axis.title = v.into();
        self.ctl.invalidate();
    }
    /// `BottomAxis.Title`.
    pub fn bottom_title(&self) -> &str {
        &self.bottom_axis.title
    }
    pub fn set_bottom_title(&mut self, v: impl Into<String>) {
        self.bottom_axis.title = v.into();
        self.ctl.invalidate();
    }
    pub fn left_axis(&self) -> &ChartAxis {
        &self.left_axis
    }
    pub fn left_axis_mut(&mut self) -> &mut ChartAxis {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.left_axis
    }
    pub fn right_axis(&self) -> &ChartAxis {
        &self.right_axis
    }
    pub fn right_axis_mut(&mut self) -> &mut ChartAxis {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.right_axis
    }
    pub fn bottom_axis(&self) -> &ChartAxis {
        &self.bottom_axis
    }
    pub fn bottom_axis_mut(&mut self) -> &mut ChartAxis {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.bottom_axis
    }
    pub fn top_axis(&self) -> &ChartAxis {
        &self.top_axis
    }
    pub fn top_axis_mut(&mut self) -> &mut ChartAxis {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.top_axis
    }
    /// `Toolset`.
    pub fn toolset(&self) -> Option<ComponentId> {
        self.toolset
    }
    pub fn set_toolset(&mut self, v: Option<ComponentId>) {
        self.toolset = v;
    }
    /// `DataSource`: the dataset the series with an `XField` or `YField` read.
    pub fn data_source(&self) -> Option<ComponentId> {
        self.data_source
    }
    pub fn set_data_source(&mut self, v: Option<ComponentId>) {
        self.data_source = v;
        self.bound = None;
    }
    pub fn series(&self) -> &Collection<ChartSeries> {
        &self.series
    }
    pub fn series_mut(&mut self) -> &mut Collection<ChartSeries> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.series
    }
    pub fn panes(&self) -> &Collection<ChartPane> {
        &self.panes
    }
    pub fn panes_mut(&mut self) -> &mut Collection<ChartPane> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.panes
    }
    pub fn annotations(&self) -> &Collection<ChartAnnotation> {
        &self.annotations
    }
    pub fn annotations_mut(&mut self) -> &mut Collection<ChartAnnotation> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.annotations
    }
    /// Adds a series; its index.
    pub fn add_series(&mut self, kind: SeriesKind, title: &str) -> usize {
        let s = self.series.add();
        s.kind = kind;
        s.title = title.to_string();
        self.ctl.invalidate();
        self.series.len() - 1
    }
    /// Adds a least-squares line through series `series` as a new line series titled
    /// with its equation and R squared; the index and `(a, b, r2)` of `y = a + b x`.
    pub fn add_linear_fit(&mut self, series: usize) -> Option<(usize, (f64, f64, f64))> {
        let s = self.series.get(series)?;
        let (a, b, r2) = crate::numeric::linear_fit(s.data.x(), s.data.y())?;
        let b_text = crate::scale::format_number(
            crate::scale::sig_round(b, 4),
            crate::scale::NumberFormat::Auto,
            0.0,
        );
        let a_text = crate::scale::format_number(
            crate::scale::sig_round(a.abs(), 4),
            crate::scale::NumberFormat::Auto,
            0.0,
        );
        let title = format!(
            "y = {b_text} x {} {a_text}  (R\u{b2} = {:.4})",
            if a < 0.0 { '-' } else { '+' },
            r2
        );
        let bounds = s.data.bounds()?;
        let (pane, xa, ya) = (s.pane, s.x_axis, s.y_axis);
        let i = self.add_series(SeriesKind::Line, &title);
        let f = self.series.get_mut(i)?;
        f.set_xy(
            &[bounds.x.0, bounds.x.1],
            &[a + b * bounds.x.0, a + b * bounds.x.1],
        );
        f.pane = pane;
        f.x_axis = xa;
        f.y_axis = ya;
        f.line_style = LineStyle::Dash;
        Some((i, (a, b, r2)))
    }
    /// Like [`Chart::add_linear_fit`] for a power law `y = A x^b` (a line on log-log axes):
    /// fitted to the logarithms of the positive points; `(A, b, r2)`.
    pub fn add_power_fit(&mut self, series: usize) -> Option<(usize, (f64, f64, f64))> {
        let s = self.series.get(series)?;
        let pts: Vec<(f64, f64)> = s
            .data
            .x()
            .iter()
            .zip(s.data.y())
            .filter(|(x, y)| **x > 0.0 && **y > 0.0)
            .map(|(x, y)| (x.log10(), y.log10()))
            .collect();
        let (lx, ly): (Vec<f64>, Vec<f64>) = pts.into_iter().unzip();
        let (a, b, r2) = crate::numeric::linear_fit(&lx, &ly)?;
        let amp = 10f64.powf(a);
        let title = format!(
            "y = {} x^{}  (R\u{b2} = {:.4})",
            crate::scale::format_number(
                crate::scale::sig_round(amp, 4),
                crate::scale::NumberFormat::Auto,
                0.0
            ),
            crate::scale::format_number(
                crate::scale::sig_round(b, 4),
                crate::scale::NumberFormat::Auto,
                0.0
            ),
            r2
        );
        let bounds = s.data.bounds()?;
        let (pane, xa, ya) = (s.pane, s.x_axis, s.y_axis);
        let lo = bounds.x.0.max(f64::MIN_POSITIVE);
        let i = self.add_series(SeriesKind::Line, &title);
        let f = self.series.get_mut(i)?;
        let xs: Vec<f64> = (0..=60)
            .map(|k| lo * (bounds.x.1 / lo).powf(k as f64 / 60.0))
            .collect();
        f.set_xy(&xs, &xs.iter().map(|x| amp * x.powf(b)).collect::<Vec<_>>());
        f.pane = pane;
        f.x_axis = xa;
        f.y_axis = ya;
        f.line_style = LineStyle::Dash;
        Some((i, (amp, b, r2)))
    }
    /// Adds a point to series `i` (live data); the chart repaints.
    pub fn append_point(&mut self, series: usize, x: f64, y: f64) {
        if let Some(s) = self.series.get_mut(series) {
            s.data.push(x, y);
        }
        self.ctl.invalidate();
    }

    // ---- ranges and zoom --------------------------------------------------

    /// The data's extent (`GetFullExtent`) of the main pane's primary axes,
    /// the axis ranges applied.
    pub fn full_extent(&self) -> ChartExtent {
        let x = self.resolve_axis_with(0, AxisId::Bottom, &[]);
        let y = self.resolve_axis_with(0, AxisId::Left, &[]);
        ChartExtent {
            x: (x.lo, x.hi),
            y: (y.lo, y.hi),
        }
    }
    /// `LogicalExtent`: what is shown now.
    pub fn extent(&self) -> ChartExtent {
        let x = self.resolve_axis(0, AxisId::Bottom);
        let y = self.resolve_axis(0, AxisId::Left);
        ChartExtent {
            x: (x.lo, x.hi),
            y: (y.lo, y.hi),
        }
    }
    /// `IsZoomed`.
    pub fn is_zoomed(&self) -> bool {
        self.views.iter().any(|v| v.iter().any(Option::is_some))
    }
    fn view_slot(&mut self, pane: usize, id: AxisId) -> &mut Option<(f64, f64)> {
        if self.views.len() <= pane {
            self.views.resize(pane + 1, [None; 4]);
        }
        &mut self.views[pane][id as usize]
    }
    fn remember(&mut self) {
        if self.history.last() != Some(&self.views) {
            self.history.push(self.views.clone());
            if self.history.len() > 60 {
                self.history.remove(0);
            }
        }
    }
    /// Sets the range of one axis (zoom or pan), fires `OnExtentChanged`.
    pub fn set_axis_range(&mut self, app: &mut App, pane: usize, id: AxisId, lo: f64, hi: f64) {
        if hi.partial_cmp(&lo) != Some(Ordering::Greater) || !lo.is_finite() || !hi.is_finite() {
            return;
        }
        self.remember();
        *self.view_slot(pane, id) = Some((lo, hi));
        self.ctl.invalidate();
        ccl::fire!(self.on_extent_changed, app, self, &mut ());
    }
    /// Shows `e` on the main pane's primary axes (zoom or pan).
    pub fn set_extent(&mut self, app: &mut App, e: ChartExtent) {
        if ![e.x.0, e.x.1, e.y.0, e.y.1].iter().all(|v| v.is_finite())
            || e.x.1 <= e.x.0
            || e.y.1 <= e.y.0
        {
            return;
        }
        self.remember();
        *self.view_slot(0, AxisId::Bottom) = Some(e.x);
        *self.view_slot(0, AxisId::Left) = Some(e.y);
        self.ctl.invalidate();
        ccl::fire!(self.on_extent_changed, app, self, &mut ());
    }
    /// `ZoomFull` (`UndoZoom`): the whole data again.
    pub fn zoom_full(&mut self, app: &mut App) {
        if self.is_zoomed() {
            self.remember();
            self.views.clear();
            self.ctl.invalidate();
            ccl::fire!(self.on_extent_changed, app, self, &mut ());
        }
    }
    /// One step back in the zoom history.
    pub fn zoom_back(&mut self, app: &mut App) {
        // The newest entry is the state as it was before the last change.
        if let Some(v) = self.history.pop() {
            if v == self.views {
                return self.zoom_back(app);
            }
            self.views = v;
            self.ctl.invalidate();
            ccl::fire!(self.on_extent_changed, app, self, &mut ());
        }
    }
    /// Scales every axis of `pane` (or only `only`) by `k` around the point `at`.
    pub fn zoom_at(
        &mut self,
        app: &mut App,
        lay: &Layout,
        pane: usize,
        at: Point,
        k: f64,
        only: Option<AxisId>,
    ) {
        let Some(pb) = lay.panes.get(pane) else {
            return;
        };
        let mut changes = Vec::new();
        for a in pb.axes.iter().flatten() {
            if only.is_some_and(|o| o != a.id)
                || (only.is_none() && !a.visible && !self.axis_in_use(pane, a.id))
            {
                continue;
            }
            let centre = if a.id.horizontal() {
                pb.vx(a.id, at.x as f64)
            } else {
                pb.vy(a.id, at.y as f64)
            };
            changes.push((a.id, zoom_range(&a.t, centre, k)));
        }
        if changes.is_empty() {
            return;
        }
        self.remember();
        for (id, (lo, hi)) in changes {
            *self.view_slot(pane, id) = Some((lo, hi));
        }
        self.ctl.invalidate();
        ccl::fire!(self.on_extent_changed, app, self, &mut ());
    }
    fn axis_in_use(&self, pane: usize, id: AxisId) -> bool {
        self.axis_cfg(pane, id).visible
            || self
                .series
                .iter()
                .any(|s| s.active && s.is_xy() && self.pane_of(s) == pane && Self::uses_axis(s, id))
    }

    // ---- geometry for events --------------------------------------------------

    /// The metrics a paint of this control uses (`dpi` aware once painted).
    fn input_metrics(&self) -> Metrics {
        Metrics {
            s: self.last_scale.get(),
            fs: 1.0,
        }
    }
    /// The layout for the mouse and keys: the same as the last paint.
    pub fn layout_now(&self, app: &App) -> Layout {
        let dark = crate::look::Look::new(self.theme, self.ctl.color).dark;
        self.layout(
            app.metrics(),
            self.ctl.width(),
            self.ctl.height(),
            self.input_metrics(),
            &self.ctl.font,
            dark,
        )
    }

    // ---- hit testing ------------------------------------------------------------

    /// The point nearest to `p` (client pixels) within `radius`.
    pub fn pick(&self, lay: &Layout, p: Point, radius: f64) -> Option<Hit> {
        let pane = lay.pane_at(p)?;
        let slots = self.bar_slots(pane.index);
        let stacks = self.stacks(pane.index);
        let mut best: Option<Hit> = None;
        let offer = |h: Hit, best: &mut Option<Hit>| {
            if best.is_none_or(|b| h.distance < b.distance) {
                *best = Some(h);
            }
        };
        for (si, s) in self.series.iter().enumerate() {
            if !s.active
                || self.pane_of(s) != pane.index
                || matches!(
                    s.kind,
                    SeriesKind::Pie | SeriesKind::ConstantLine | SeriesKind::Band
                )
            {
                continue;
            }
            let (xa, ya) = Self::axes_of(s);
            let (Some(ax), Some(_)) = (pane.axis(xa), pane.axis(ya)) else {
                continue;
            };
            match s.kind {
                SeriesKind::Histogram => {
                    let (edges, heights) = self.hist_of(s);
                    let base = pane.fy(ya, 0.0);
                    for (k, h) in heights.iter().enumerate() {
                        let (x0, x1, top) = (
                            pane.fx(xa, edges[k]),
                            pane.fx(xa, edges[k + 1]),
                            pane.fy(ya, *h),
                        );
                        if p.x as f64 >= x0
                            && p.x as f64 <= x1
                            && p.y as f64 >= top.min(base)
                            && p.y as f64 <= top.max(base)
                        {
                            offer(
                                Hit {
                                    series: si,
                                    index: k,
                                    distance: 0.0,
                                },
                                &mut best,
                            );
                        }
                    }
                }
                SeriesKind::Bar => {
                    let vis = s.data.visible(ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
                    for k in vis {
                        if let Some(r) =
                            self.bar_rect(pane, s, slots[si], stacks[si].as_ref(), k, 0)
                            && r.contains(p)
                        {
                            offer(
                                Hit {
                                    series: si,
                                    index: k,
                                    distance: 0.0,
                                },
                                &mut best,
                            );
                        }
                    }
                }
                _ => {
                    // Rows near the pointer in x (bisection when sorted).
                    let (lo, hi) = (
                        pane.vx(xa, p.x as f64 - radius),
                        pane.vx(xa, p.x as f64 + radius),
                    );
                    let range = if s.data.is_sorted() {
                        s.data.visible(lo.min(hi), lo.max(hi))
                    } else {
                        0..s.data.len().min(300_000)
                    };
                    for k in range {
                        let (x, y) = (s.data.x()[k], s.data.y()[k]);
                        if !x.is_finite() || !y.is_finite() {
                            continue;
                        }
                        let (px, py) = (pane.fx(xa, x), pane.fy(ya, y));
                        let d = ((px - p.x as f64).powi(2) + (py - p.y as f64).powi(2)).sqrt();
                        if d <= radius {
                            offer(
                                Hit {
                                    series: si,
                                    index: k,
                                    distance: d,
                                },
                                &mut best,
                            );
                        }
                    }
                }
            }
        }
        best
    }

    /// The text of a tooltip for a point.
    pub fn hint_text(&self, lay: &Layout, hit: Hit) -> String {
        let Some(s) = self.series.get(hit.series) else {
            return String::new();
        };
        let pane = self.pane_of(s);
        let (xa, ya) = Self::axes_of(s);
        let _ = lay;
        if s.kind == SeriesKind::Histogram {
            let (edges, heights) = self.hist_of(s);
            let (a, b) = (
                edges.get(hit.index).copied().unwrap_or(0.0),
                edges.get(hit.index + 1).copied().unwrap_or(0.0),
            );
            return format!(
                "{}: [{}, {}) = {}",
                s.display_name(),
                self.axis_cfg(pane, xa).mark(a),
                self.axis_cfg(pane, xa).mark(b),
                crate::scale::format_number(
                    crate::scale::sig_round(heights.get(hit.index).copied().unwrap_or(0.0), 6),
                    crate::scale::NumberFormat::Auto,
                    0.0
                )
            );
        }
        let (Some(x), Some(y)) = (s.data.x().get(hit.index), s.data.y().get(hit.index)) else {
            return String::new();
        };
        let label = s
            .data
            .labels()
            .get(hit.index)
            .filter(|l| !l.is_empty())
            .cloned();
        let xt = label.unwrap_or_else(|| self.axis_cfg(pane, xa).mark(*x));
        let mut t = format!(
            "{}: {xt}, {}",
            s.display_name(),
            self.axis_cfg(pane, ya).mark(*y)
        );
        if let Some((lo, hi)) = s.data.yerr().get(hit.index) {
            if lo == hi && *lo != 0.0 {
                t.push_str(&format!(" \u{b1} {}", self.axis_cfg(pane, ya).mark(*lo)));
            } else if *lo != 0.0 || *hi != 0.0 {
                t.push_str(&format!(
                    " (-{}, +{})",
                    self.axis_cfg(pane, ya).mark(*lo),
                    self.axis_cfg(pane, ya).mark(*hi)
                ));
            }
        }
        t
    }

    // ---- selection and cursors --------------------------------------------------

    /// The points selected with the rubber band.
    pub fn selection(&self) -> &[(usize, usize)] {
        &self.selection
    }
    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.ctl.invalidate();
    }
    /// The data cursors (series, row).
    pub fn cursors(&self) -> [Option<(usize, usize)>; 2] {
        self.cursors
    }
    /// Puts data cursor `n` (0 or 1) on a point.
    pub fn set_cursor(&mut self, n: usize, at: Option<(usize, usize)>) {
        if n < 2 {
            self.cursors[n] = at;
            self.ctl.invalidate();
        }
    }
    /// The points inside the pixel rectangle `r`.
    pub fn points_in(&self, lay: &Layout, r: Rect) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (si, s) in self.series.iter().enumerate() {
            if !s.active
                || matches!(
                    s.kind,
                    SeriesKind::Pie | SeriesKind::ConstantLine | SeriesKind::Histogram
                )
            {
                continue;
            }
            for k in 0..s.data.len().min(2_000_000) {
                if let Some((px, py)) = self.point_pixels(lay, si, k)
                    && px >= r.left as f64
                    && px <= r.right as f64
                    && py >= r.top as f64
                    && py <= r.bottom as f64
                {
                    out.push((si, k));
                    if out.len() >= 200_000 {
                        return out;
                    }
                }
            }
        }
        out
    }

    // ---- the tools ----------------------------------------------------------------

    fn tools<'a>(&self, app: &'a App) -> Option<&'a ChartToolset> {
        self.toolset.and_then(|t| app.get::<ChartToolset>(t))
    }
    fn tool_flags(&self, app: &App) -> (bool, bool, bool, bool) {
        self.tools(app).map_or((false, false, false, false), |t| {
            (
                t.has(ChartToolKind::DataPointHint),
                t.has(ChartToolKind::Crosshair),
                t.has(ChartToolKind::ZoomWheel),
                t.has(ChartToolKind::PanWheel),
            )
        })
    }

    /// `CopyToClipboard`: the values as tab-separated text (series title,
    /// x, label, y per line).
    pub fn copy_to_clipboard(&self, app: &mut App) {
        app.set_clipboard_text(&self.data_text());
    }
    /// The values as tab-separated text.
    pub fn data_text(&self) -> String {
        let mut out = String::from("Series\tX\tLabel\tY\n");
        for s in self.series.iter() {
            let d = &s.data;
            for i in 0..d.len().min(1_000_000) {
                out.push_str(&format!(
                    "{}\t{}\t{}\t{}\n",
                    s.display_name(),
                    d.x()[i],
                    d.labels().get(i).map_or("", String::as_str),
                    d.y()[i]
                ));
            }
        }
        out
    }

    /// A sentence for screen readers: the series, their sizes and ranges.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for s in self.series.iter().filter(|s| s.active) {
            let kind = s.kind.ident().trim_start_matches("sk").to_lowercase();
            let mut t = format!("{} ({kind}, {} points", s.display_name(), s.data.len());
            if let Some(b) = s.data.bounds()
                && s.is_xy()
            {
                t.push_str(&format!(
                    ", x {} to {}, y {} to {}",
                    crate::scale::format_number(
                        crate::scale::sig_round(b.x.0, 4),
                        crate::scale::NumberFormat::Auto,
                        0.0
                    ),
                    crate::scale::format_number(
                        crate::scale::sig_round(b.x.1, 4),
                        crate::scale::NumberFormat::Auto,
                        0.0
                    ),
                    crate::scale::format_number(
                        crate::scale::sig_round(b.y.0, 4),
                        crate::scale::NumberFormat::Auto,
                        0.0
                    ),
                    crate::scale::format_number(
                        crate::scale::sig_round(b.y.1, 4),
                        crate::scale::NumberFormat::Auto,
                        0.0
                    )
                ));
            }
            t.push(')');
            parts.push(t);
        }
        parts.join("; ")
    }

    /// What the keyboard cursor is on, as a sentence.
    pub fn cursor_readout(&self) -> Option<String> {
        let (si, k) = self.kb?;
        let s = self.series.get(si)?;
        let pane = self.pane_of(s);
        let (xa, ya) = Self::axes_of(s);
        Some(format!(
            "{}, point {} of {}: {}, {}",
            s.display_name(),
            k + 1,
            s.data.len(),
            self.axis_cfg(pane, xa).mark(*s.data.x().get(k)?),
            self.axis_cfg(pane, ya).mark(*s.data.y().get(k)?)
        ))
    }

    // ---- keyboard ------------------------------------------------------------------

    fn kb_series(&self) -> Vec<usize> {
        self.series
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.active
                    && !matches!(
                        s.kind,
                        SeriesKind::Pie | SeriesKind::ConstantLine | SeriesKind::Histogram
                    )
                    && !s.data.is_empty()
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn move_kb(&mut self, app: &mut App, d_row: i64, d_series: i64) {
        let list = self.kb_series();
        if list.is_empty() {
            return;
        }
        let (si, k) = match self.kb {
            Some(c) if list.contains(&c.0) => c,
            _ => (list[0], 0),
        };
        let (mut si, mut k) = (si, k as i64);
        if d_series != 0 {
            let pos = list.iter().position(|i| *i == si).unwrap_or(0) as i64;
            let np = (pos + d_series).rem_euclid(list.len() as i64) as usize;
            // The new series' row nearest in x.
            let x = self
                .series
                .get(si)
                .and_then(|s| s.data.x().get(k as usize))
                .copied()
                .unwrap_or(0.0);
            si = list[np];
            k = self
                .series
                .get(si)
                .and_then(|s| s.data.nearest_x(x))
                .unwrap_or(0) as i64;
        }
        let len = self.series.get(si).map_or(0, |s| s.data.len()) as i64;
        k = (k + d_row).clamp(0, (len - 1).max(0));
        self.kb = Some((si, k as usize));
        // Keep it in view.
        let lay = self.layout_now(app);
        if let (Some((px, py)), Some(s)) =
            (self.point_pixels(&lay, si, k as usize), self.series.get(si))
        {
            let pane = &lay.panes[self.pane_of(s)];
            let (xa, ya) = Self::axes_of(s);
            let p = pane.plot;
            let m = 12.0;
            let mut moves: Vec<(usize, AxisId, f64, f64)> = Vec::new();
            if px < p.left as f64 + m || px > p.right as f64 - m {
                let x = s.data.x()[k as usize];
                if let Some(a) = pane.axis(xa) {
                    let half = (a.t.hi - a.t.lo).abs() / 2.0;
                    moves.push((pane.index, xa, x - half, x + half));
                }
            }
            if py < p.top as f64 + m || py > p.bottom as f64 - m {
                let y = s.data.y()[k as usize];
                if let Some(a) = pane.axis(ya) {
                    let half = (a.t.hi - a.t.lo).abs() / 2.0;
                    moves.push((pane.index, ya, y - half, y + half));
                }
            }
            for (pi, id, lo, hi) in moves {
                self.set_axis_range(app, pi, id, lo, hi);
            }
        }
        self.ctl.invalidate();
        let mut a = ChartPointArgs {
            series: si,
            index: k as usize,
        };
        ccl::fire!(self.on_cursor_moved, app, self, &mut a);
    }

    // ---- data binding -----------------------------------------------------------

    /// Reads the series that name fields from the data source (when it
    /// changed since).
    #[cfg(feature = "db")]
    pub fn refresh_from_data_source(&mut self, app: &mut App) {
        use ccl::db::{FieldValue, data_set, source_data_set};
        let Some(src) = self.data_source else { return };
        let Some(ds) = source_data_set(app, src) else {
            if self.bound.take().is_some() {
                for s in self.series.iter_mut().filter(|s| !s.y_field.is_empty()) {
                    s.data.clear();
                }
                self.ctl.invalidate();
            }
            return;
        };
        let Some(core) = data_set(app, ds) else {
            return;
        };
        let key = (core.version(), ds);
        if self.bound == Some(key) {
            return;
        }
        fn num(v: &FieldValue) -> Option<f64> {
            match v {
                FieldValue::Integer(i) => Some(*i as f64),
                FieldValue::Float(f) => Some(*f),
                FieldValue::Boolean(b) => Some(f64::from(u8::from(*b))),
                FieldValue::Text(t) => t.trim().parse().ok(),
                _ => None,
            }
        }
        let fields = core.fields();
        let idx = |n: &str| {
            if n.is_empty() {
                None
            } else {
                fields.iter().position(|f| f.name.eq_ignore_ascii_case(n))
            }
        };
        for s in self.series.iter_mut().filter(|s| !s.y_field.is_empty()) {
            let (xi, yi, y2i, xei, yei, li, szi, ci) = (
                idx(&s.x_field),
                idx(&s.y_field),
                idx(&s.y2_field),
                idx(&s.x_error_field),
                idx(&s.y_error_field),
                idx(&s.label_field),
                idx(&s.size_field),
                idx(&s.color_field),
            );
            let Some(yi) = yi else { continue };
            let (mut xs, mut ys, mut y2, mut xe, mut ye, mut sz, mut cv) = (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            let mut labels: Vec<String> = Vec::new();
            for (n, r) in core.records().enumerate() {
                let Some(y) = r.values.get(yi).and_then(num) else {
                    continue;
                };
                xs.push(
                    xi.and_then(|i| r.values.get(i))
                        .and_then(num)
                        .unwrap_or(n as f64),
                );
                ys.push(y);
                if let Some(i) = y2i {
                    y2.push(r.values.get(i).and_then(num).unwrap_or(f64::NAN));
                }
                if let Some(i) = xei {
                    let e = r.values.get(i).and_then(num).unwrap_or(0.0);
                    xe.push((e, e));
                }
                if let Some(i) = yei {
                    let e = r.values.get(i).and_then(num).unwrap_or(0.0);
                    ye.push((e, e));
                }
                if let Some(i) = szi {
                    sz.push(r.values.get(i).and_then(num).unwrap_or(f64::NAN));
                }
                if let Some(i) = ci {
                    cv.push(r.values.get(i).and_then(num).unwrap_or(f64::NAN));
                }
                if let Some(i) = li {
                    labels.push(match r.values.get(i) {
                        Some(FieldValue::Text(t)) => t.clone(),
                        Some(v) => num(v).map(|n| n.to_string()).unwrap_or_default(),
                        None => String::new(),
                    });
                }
            }
            s.data.set_xy(&xs, &ys);
            if !y2.is_empty() {
                s.data.set_y2(&y2);
            }
            if !xe.is_empty() {
                s.data.set_xerr(&xe);
            }
            if !ye.is_empty() {
                s.data.set_yerr(&ye);
            }
            if !sz.is_empty() {
                s.data.set_sizes(&sz);
            }
            if !cv.is_empty() {
                s.data.set_cvals(&cv);
            }
            if !labels.is_empty() {
                s.data.set_labels(labels);
            }
        }
        self.bound = Some(key);
        self.ctl.invalidate();
    }
}

/// The range after scaling `t` by `k` around `centre` (in the axis' own space).
pub fn zoom_range(t: &Transform, centre: f64, k: f64) -> (f64, f64) {
    let (a, b) = (t.t(t.lo.min(t.hi)), t.t(t.lo.max(t.hi)));
    let c = t.t(centre).clamp(a, b);
    let (na, nb) = (c - (c - a) * k, c + (b - c) * k);
    if t.is_log() {
        (10f64.powf(na), 10f64.powf(nb))
    } else {
        (na, nb)
    }
}

/// The range after moving by `df` of its length (positive: the content moves right/up).
pub fn pan_range(t: &Transform, df: f64) -> (f64, f64) {
    let (a, b) = (t.value(0.0 - df), t.value(1.0 - df));
    (a.min(b), a.max(b))
}

/// Decimates `x`, `y` (sorted by x) on several threads: the columns are
/// split into bands, each band decimated apart, and the runs joined.
pub fn parallel_decimate(x: &[f64], y: &[f64], px: &(dyn Fn(f64) -> f64 + Sync)) -> Vec<Run> {
    let workers = ccl::par::workers().max(1);
    let n = x.len();
    let chunk = n.div_ceil(workers).max(100_000);
    let spans: Vec<(usize, usize)> = (0..n)
        .step_by(chunk)
        .map(|s| (s, (s + chunk).min(n)))
        .collect();
    let parts = ccl::par::par_map_min(&spans, 1, |(a, b)| {
        crate::numeric::minmax_decimate(&x[*a..*b], &y[*a..*b], px)
    });
    let mut out: Vec<Run> = Vec::new();
    for (k, part) in parts.into_iter().enumerate() {
        let mut part = part.into_iter();
        if k > 0
            && let (Some(first), Some(last)) = (part.next(), out.last_mut())
        {
            // Joined, unless a gap (NaN) lies at the seam.
            let seam_gap = !y[spans[k].0].is_finite() || !y[spans[k - 1].1 - 1].is_finite();
            if seam_gap {
                out.push(first);
            } else {
                last.extend(first);
            }
        } else if k > 0 {
            continue;
        } else if let Some(f) = part.next() {
            out.push(f);
        }
        out.extend(part);
    }
    out
}

ccl::impl_component!(Chart, class = "Chart", control = ctl);

impl Component for Chart {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self.toolset == Some(component) {
                self.toolset = None;
            }
            if self.data_source == Some(component) {
                self.data_source = None;
            }
        }
    }
    fn wants_idle(&self) -> bool {
        self.data_source.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        #[cfg(feature = "db")]
        self.refresh_from_data_source(app);
        #[cfg(not(feature = "db"))]
        let _ = app;
    }
}

impl Control for Chart {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::OEM_PLUS
                | VirtualKey::OEM_MINUS
                | VirtualKey::BACK
                | VirtualKey::ESCAPE
                | VirtualKey::RETURN
        )
    }
    fn do_enter(&mut self, app: &mut App) {
        self.focused = true;
        self.ctl.invalidate();
        ccl::fire!(self.ctl.on_enter, app, self, &mut ());
    }
    fn do_exit(&mut self, app: &mut App) {
        self.focused = false;
        self.ctl.invalidate();
        ccl::fire!(self.ctl.on_exit, app, self, &mut ());
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        let lay = self.layout_now(app);
        let p = Point::new(args.x, args.y);
        let radius = 8.0 * lay.m.s;
        let (kinds, legend_toggle) = match self.tools(app) {
            Some(t) => (
                t.clone_state(),
                t.button_tool(ChartToolKind::LegendToggle, args.button, args.shift),
            ),
            None => (Default::default(), false),
        };
        if legend_toggle && let Some(e) = lay.legend_at(p).and_then(|e| e.series) {
            if let Some(s) = self.series.get_mut(e) {
                s.active = !s.active;
            }
            self.ctl.invalidate();
            return;
        }
        if let Some(hit) = self.pick(&lay, p, radius) {
            let mut a = ChartPointArgs {
                series: hit.series,
                index: hit.index,
            };
            ccl::fire!(self.on_point_click, app, self, &mut a);
            let mut c = ChartClickArgs {
                series: hit.series,
                index: hit.index,
                button: args.button,
                x: args.x,
                y: args.y,
            };
            ccl::fire!(self.on_click_series, app, self, &mut c);
        }
        if kinds.cursor(args.button, args.shift) && lay.pane_at(p).is_some() {
            if let Some(hit) = self
                .pick(&lay, p, 40.0 * lay.m.s)
                .or_else(|| self.nearest_in_pane(&lay, p))
            {
                let n = self.next_cursor;
                self.cursors[n] = Some((hit.series, hit.index));
                self.next_cursor = 1 - n;
                self.kb = Some((hit.series, hit.index));
                self.ctl.invalidate();
                let mut a = ChartPointArgs {
                    series: hit.series,
                    index: hit.index,
                };
                ccl::fire!(self.on_cursor_moved, app, self, &mut a);
            }
            return;
        }
        let in_plot = lay.pane_at(p).map(|b| b.index);
        let on_axis = lay.axis_at(p).map(|(b, id)| (b.index, id));
        self.drag = match kinds.drag(args.button, args.shift) {
            Some(ChartToolKind::ZoomDrag) => match (in_plot, on_axis) {
                (Some(pane), _) => Some(Drag::Zoom {
                    a: p,
                    b: p,
                    pane,
                    only: None,
                }),
                (None, Some((pane, id))) => Some(Drag::Zoom {
                    a: p,
                    b: p,
                    pane,
                    only: Some(id),
                }),
                _ => None,
            },
            Some(ChartToolKind::PanDrag) => {
                let (pane, only) = match (in_plot, on_axis) {
                    (Some(pane), _) => (pane, None),
                    (None, Some((pane, id))) => (pane, Some(id)),
                    _ => return,
                };
                let start = lay.panes[pane]
                    .axes
                    .iter()
                    .flatten()
                    .filter(|a| only.is_none_or(|o| o == a.id))
                    .map(|a| (a.id, a.t))
                    .collect();
                self.remember();
                Some(Drag::Pan {
                    from: p,
                    pane,
                    only,
                    start,
                })
            }
            Some(ChartToolKind::Select) if in_plot.is_some() => Some(Drag::Select { a: p, b: p }),
            _ => None,
        };
        if kinds.reset_on_double_click && args.shift.contains(ShiftKey::Alt) {
            self.zoom_full(app);
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        let lay = self.layout_now(app);
        match self.drag.clone() {
            Some(Drag::Zoom { a, pane, only, .. }) => {
                self.drag = Some(Drag::Zoom {
                    a,
                    b: p,
                    pane,
                    only,
                });
                self.ctl.invalidate();
            }
            Some(Drag::Select { a, .. }) => {
                self.drag = Some(Drag::Select { a, b: p });
                self.ctl.invalidate();
            }
            Some(Drag::Pan {
                from,
                pane,
                only,
                start,
            }) => {
                if let Some(pb) = lay.panes.get(pane) {
                    let (dx, dy) = (
                        (p.x - from.x) as f64 / pb.plot.width().max(1) as f64,
                        (p.y - from.y) as f64 / pb.plot.height().max(1) as f64,
                    );
                    for (id, t) in &start {
                        if only.is_some_and(|o| o != *id) {
                            continue;
                        }
                        let df = if id.horizontal() { dx } else { -dy };
                        let (lo, hi) = pan_range(t, df);
                        *self.view_slot(pane, *id) = Some((lo, hi));
                    }
                    self.ctl.invalidate();
                    ccl::fire!(self.on_extent_changed, app, self, &mut ());
                }
            }
            None => {}
        }
        let (hint, cross, _, _) = self.tool_flags(app);
        let new_hint = if hint && self.drag.is_none() {
            self.pick(&lay, p, 8.0 * lay.m.s)
                .map(|h| (p, self.hint_text(&lay, h)))
        } else {
            None
        };
        if new_hint != self.hint || (cross && self.mouse != Some(p)) {
            self.ctl.invalidate();
        }
        self.hint = new_hint;
        self.crosshair = cross;
        self.mouse = Some(p);
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        let lay = self.layout_now(app);
        match self.drag.take() {
            Some(Drag::Zoom { a, b, pane, only }) => {
                if (b.x - a.x).abs() < 4 && (b.y - a.y).abs() < 4 {
                    self.ctl.invalidate();
                    return;
                }
                if b.x < a.x && only.is_none() {
                    // Dragged leftwards: the whole data again.
                    self.zoom_full(app);
                    self.ctl.invalidate();
                    return;
                }
                let Some(pb) = lay.panes.get(pane) else {
                    return;
                };
                self.remember();
                let mut any = false;
                for ax in pb.axes.iter().flatten() {
                    if only.is_some_and(|o| o != ax.id)
                        || (only.is_none() && !ax.visible && !self.axis_in_use(pane, ax.id))
                    {
                        continue;
                    }
                    let (v0, v1) = if ax.id.horizontal() {
                        (pb.vx(ax.id, a.x as f64), pb.vx(ax.id, b.x as f64))
                    } else {
                        (pb.vy(ax.id, a.y as f64), pb.vy(ax.id, b.y as f64))
                    };
                    if (v1 - v0).abs() > 0.0 && v0.is_finite() && v1.is_finite() {
                        *self.view_slot(pane, ax.id) = Some((v0.min(v1), v0.max(v1)));
                        any = true;
                    }
                }
                self.ctl.invalidate();
                if any {
                    ccl::fire!(self.on_extent_changed, app, self, &mut ());
                }
            }
            Some(Drag::Select { a, b }) => {
                let r = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
                if r.width() < 3 && r.height() < 3 {
                    self.selection.clear();
                } else {
                    self.selection = self.points_in(&lay, r);
                }
                let mut ev = ChartSelectionArgs {
                    count: self.selection.len(),
                    ..Default::default()
                };
                if let Some(pb) = lay.pane_at(a).or_else(|| lay.panes.first()) {
                    let (v0, v1) = (
                        pb.vx(AxisId::Bottom, r.left as f64),
                        pb.vx(AxisId::Bottom, r.right as f64),
                    );
                    let (w0, w1) = (
                        pb.vy(AxisId::Left, r.bottom as f64),
                        pb.vy(AxisId::Left, r.top as f64),
                    );
                    ev.x_min = v0.min(v1);
                    ev.x_max = v0.max(v1);
                    ev.y_min = w0.min(w1);
                    ev.y_max = w0.max(w1);
                }
                self.ctl.invalidate();
                ccl::fire!(self.on_selection_changed, app, self, &mut ev);
            }
            Some(Drag::Pan { .. }) | None => {}
        }
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let (_, _, zoom, pan) = self.tool_flags(app);
        let lay = self.layout_now(app);
        let at = self.mouse.unwrap_or(Point::new(
            lay.panes[0].plot.left + lay.panes[0].plot.width() / 2,
            lay.panes[0].plot.top + lay.panes[0].plot.height() / 2,
        ));
        let pane = lay
            .pane_at(at)
            .map(|b| (b.index, None))
            .or_else(|| lay.axis_at(at).map(|(b, id)| (b.index, Some(id))))
            .unwrap_or((0, None));
        if zoom && !args.shift.contains(ShiftKey::Shift) {
            let k = if args.delta > 0 { 0.8 } else { 1.25 };
            // Over an axis strip the wheel zooms that axis alone.
            self.zoom_at(app, &lay, pane.0, at, k, pane.1);
            args.handled = true;
        } else if pan {
            let e = lay
                .panes
                .get(pane.0)
                .and_then(|b| b.axis(AxisId::Bottom))
                .map(|a| a.t);
            if let Some(t) = e {
                let d = 0.1 * if args.delta > 0 { 1.0 } else { -1.0 };
                let (lo, hi) = pan_range(&t, d);
                self.set_axis_range(app, pane.0, AxisId::Bottom, lo, hi);
                args.handled = true;
            }
        }
    }

    fn mouse_leave(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hint.take().is_some() || self.crosshair {
            self.ctl.invalidate();
        }
        self.mouse = None;
    }

    fn dbl_click(&mut self, app: &mut App) {
        if self.tools(app).is_some_and(|t| t.has(ChartToolKind::Reset)) {
            self.zoom_full(app);
        }
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let shift = args.shift.contains(ShiftKey::Shift);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let step = if shift { 10 } else { 1 };
        let lay = self.layout_now(app);
        let centre = Point::new(
            lay.panes[0].plot.left + lay.panes[0].plot.width() / 2,
            lay.panes[0].plot.top + lay.panes[0].plot.height() / 2,
        );
        let handled = match key {
            VirtualKey::LEFT => {
                self.move_kb(app, -step, 0);
                true
            }
            VirtualKey::RIGHT => {
                self.move_kb(app, step, 0);
                true
            }
            VirtualKey::UP => {
                self.move_kb(app, 0, -1);
                true
            }
            VirtualKey::DOWN => {
                self.move_kb(app, 0, 1);
                true
            }
            VirtualKey::HOME if ctrl => {
                let list = self.kb_series();
                if let Some(first) = list.first() {
                    self.kb = Some((*first, 0));
                    self.move_kb(app, 0, 0);
                }
                true
            }
            VirtualKey::END => {
                if let Some(si) = self.kb_series().last().copied() {
                    let n = self.series.get(si).map_or(1, |s| s.data.len());
                    self.kb = Some((si, n - 1));
                    self.move_kb(app, 0, 0);
                }
                true
            }
            VirtualKey::HOME => {
                self.zoom_full(app);
                true
            }
            VirtualKey::BACK => {
                self.zoom_back(app);
                true
            }
            VirtualKey::OEM_PLUS | VirtualKey(0x6B) => {
                self.zoom_at(app, &lay, 0, centre, 0.8, None);
                true
            }
            VirtualKey::OEM_MINUS | VirtualKey(0x6D) => {
                self.zoom_at(app, &lay, 0, centre, 1.25, None);
                true
            }
            VirtualKey::PRIOR | VirtualKey::NEXT => {
                if let Some(a) = lay.panes[0].axis(AxisId::Bottom) {
                    let (lo, hi) =
                        pan_range(&a.t, if key == VirtualKey::PRIOR { 0.5 } else { -0.5 });
                    self.set_axis_range(app, 0, AxisId::Bottom, lo, hi);
                }
                true
            }
            VirtualKey::ESCAPE => {
                self.cursors = [None, None];
                self.selection.clear();
                self.kb = None;
                self.drag = None;
                self.ctl.invalidate();
                true
            }
            VirtualKey::RETURN | VirtualKey::SPACE => {
                if let Some((series, index)) = self.kb {
                    let mut a = ChartPointArgs { series, index };
                    ccl::fire!(self.on_point_click, app, self, &mut a);
                }
                true
            }
            VirtualKey(0x43) if ctrl => {
                self.copy_image_to_clipboard(app);
                true
            }
            _ => false,
        };
        if handled {
            args.key = None;
        }
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        // Coordinates are logical: the canvas maps them to the device's pixels.
        let s = 1.0;
        self.last_scale.set(s);
        let sample;
        let chart: &Chart =
            if self.series.is_empty() && self.data_source.is_none() && self.ctl.base.is_designing()
            {
                sample = self.with_sample_data();
                &sample
            } else {
                self
            };
        chart.render(
            c,
            w,
            h,
            Metrics { s, fs: 1.0 },
            &info.font,
            info.color,
            true,
        );
    }
}

impl Chart {
    /// A copy of the chart's settings with a few sample series (what the
    /// designer shows on an empty chart).
    pub fn with_sample_data(&self) -> Chart {
        let mut c = Chart {
            title: self.title.clone(),
            legend: self.legend,
            legend_position: self.legend_position,
            theme: self.theme,
            palette: self.palette,
            margin: self.margin,
            left_axis: self.left_axis.clone(),
            bottom_axis: self.bottom_axis.clone(),
            ..Chart::default()
        };
        c.ctl.color = self.ctl.color;
        let a = c.add_series(SeriesKind::Line, "Sample A");
        let b = c.add_series(SeriesKind::Line, "Sample B");
        for i in 0..=24 {
            let x = i as f64 / 24.0 * 6.0;
            c.series
                .get_mut(a)
                .unwrap()
                .add_xy(x, (x * 1.1).sin() * 3.0 + 5.0);
            c.series
                .get_mut(b)
                .unwrap()
                .add_xy(x, (x * 0.8).cos() * 2.0 + 3.0);
        }
        c
    }

    /// Sets the pane count and adds the series of a typical scientific chart:
    /// nothing is added to an existing chart's series.
    pub fn layout_for(
        &self,
        tm: &dyn ccl::graphics::TextMetrics,
        w: i32,
        h: i32,
        scale: f64,
        font: &Font,
    ) -> Layout {
        let dark = crate::look::Look::new(self.theme, self.ctl.color).dark;
        self.layout(tm, w, h, Metrics { s: scale, fs: 1.0 }, font, dark)
    }

    /// The nearest point of any series within `p`'s pane, however far.
    fn nearest_in_pane(&self, lay: &Layout, p: Point) -> Option<Hit> {
        let pane = lay.pane_at(p)?;
        let mut best: Option<Hit> = None;
        for (si, s) in self.series.iter().enumerate() {
            if !s.active
                || self.pane_of(s) != pane.index
                || matches!(
                    s.kind,
                    SeriesKind::Pie | SeriesKind::ConstantLine | SeriesKind::Histogram
                )
            {
                continue;
            }
            let (xa, _) = Self::axes_of(s);
            let vx = pane.vx(xa, p.x as f64);
            let Some(k) = s.data.nearest_x(vx) else {
                continue;
            };
            let Some((px, py)) = self.point_pixels(lay, si, k) else {
                continue;
            };
            let d = ((px - p.x as f64).powi(2) + (py - p.y as f64).powi(2)).sqrt();
            if best.is_none_or(|b| d < b.distance) {
                best = Some(Hit {
                    series: si,
                    index: k,
                    distance: d,
                });
            }
        }
        best
    }

    /// The pixel rectangle of a bar (`gap` pixels narrower).
    pub(crate) fn bar_rect(
        &self,
        pane: &PaneBox,
        s: &ChartSeries,
        slot: Option<crate::paint::Slot>,
        stack: Option<&crate::layout::Stack>,
        k: usize,
        gap: i32,
    ) -> Option<Rect> {
        let slot = slot.unwrap_or(crate::paint::Slot { at: 0, of: 1 });
        let (xa, ya) = Self::axes_of(s);
        let (ia, va) = if s.horizontal { (ya, xa) } else { (xa, ya) };
        let iax = pane.axis(ia)?;
        pane.axis(va)?;
        let span = (iax.t.hi - iax.t.lo).abs().max(1e-12);
        let length = if s.horizontal {
            pane.plot.height()
        } else {
            pane.plot.width()
        } as f64;
        let group = (length / span * s.bar_width.clamp(0.05, 1.0)).max(2.0);
        let bw = (group / slot.of.max(1) as f64).max(1.0);
        let (x, y) = (*s.data.x().get(k)?, *s.data.y().get(k)?);
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (b0, b1) = match stack {
            Some(st) => (st.base[k], st.top[k]),
            None => (s.baseline, y),
        };
        let centre = if s.horizontal {
            pane.fy(ia, x)
        } else {
            pane.fx(ia, x)
        };
        let u0 = centre - group / 2.0 + slot.at as f64 * bw;
        let (v0, v1) = if s.horizontal {
            (pane.fx(va, b0), pane.fx(va, b1))
        } else {
            (pane.fy(va, b0), pane.fy(va, b1))
        };
        let (ua, ub) = (
            u0.round() as i32,
            ((u0 + bw).round() as i32 - gap).max(u0.round() as i32 + 1),
        );
        let (mut a, mut b) = (v0.round() as i32, v1.round() as i32);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        b = b.max(a + 1);
        Some(if s.horizontal {
            Rect::new(a, ua, b, ub)
        } else {
            Rect::new(ua, a, ub, b)
        })
    }
}

ccl::published! {
    impl Chart {
        @base ctl;
        Title: Str (title, set_title);
        Legend: Bool (legend, set_legend);
        #[meta(category = "Legend", description = "Where the legend goes")]
        LegendPosition: Ident (legend_position, set_legend_position);
        #[meta(category = "Legend", description = "Columns of the legend (0: automatic)")]
        LegendColumns: Int (legend_columns, set_legend_columns);
        #[meta(category = "Appearance", description = "The space round the chart in pixels")]
        Margin: Int (margin, set_margin);
        #[meta(category = "Appearance", description = "Light, dark, or the control's color")]
        Theme: Ident (theme, set_theme);
        #[meta(category = "Appearance", description = "The colors series get by default (color-blind-safe and monochrome ones among them)")]
        Palette: Ident (palette, set_palette);
        #[meta(category = "Appearance", description = "Whether lines and shapes are drawn with smooth edges")]
        Antialias: Bool (antialias, set_antialias);
        #[meta(category = "Panes", description = "The share of the height of the main pane")]
        MainWeight: Float (main_weight, set_main_weight);
        #[meta(category = "Panes", description = "The title of the main pane")]
        MainPaneTitle: Str (main_title, set_main_title);
        #[meta(category = "Data", description = "For live data: the span of x shown, following the newest point (0: all)")]
        LiveWindow: Float (live_window, set_live_window);
        // Older forms: `LeftAxis.Grid` / `LeftAxis.Title` / `BottomAxis.Title` now.
        #[nostore] Grid: Bool { get(s) s.grid(); set(s, v) s.set_grid(v); }
        #[nostore] LeftAxisTitle: Str { get(s) s.left_axis.title.clone(); set(s, v) s.left_axis.title = v; }
        #[nostore] BottomAxisTitle: Str { get(s) s.bottom_axis.title.clone(); set(s, v) s.bottom_axis.title = v; }
        #[meta(category = "Axes", description = "The left axis of the main pane")]
        LeftAxis: Object (left_axis);
        #[meta(category = "Axes", description = "The bottom axis of the main pane")]
        BottomAxis: Object (bottom_axis);
        #[meta(category = "Axes", description = "The right (secondary) axis of the main pane; series use it with YAxis = yaRight")]
        RightAxis: Object (right_axis);
        #[meta(category = "Axes", description = "The top (secondary) axis of the main pane; series use it with XAxis = xaTop")]
        TopAxis: Object (top_axis);
        #[meta(category = "Tools", description = "The mouse tools: zoom, pan, hints, cursors")]
        Toolset: Ref { get(s) s.toolset; set(s, v) s.toolset = v; }
        #[meta(category = "Data", description = "The dataset the series with an XField / YField read")]
        DataSource: Ref { get(s) s.data_source; set(s, v) s.set_data_source(v); }
        #[meta(category = "Data", description = "The series: kind, data and look of each")]
        Series: Collection (series);
        #[meta(category = "Panes", description = "More plot areas below the main one")]
        Panes: Collection (panes);
        #[meta(category = "Annotations", description = "Lines, bands, arrows, shapes and text on the plot")]
        Annotations: Collection (annotations);
        OnPointClick: Event (on_point_click);
        OnClickSeries: Event (on_click_series);
        OnExtentChanged: Event (on_extent_changed);
        OnSelectionChanged: Event (on_selection_changed);
        OnCursorMoved: Event (on_cursor_moved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_values_ticks_and_hit_tests_follow_the_series() {
        let mut app = App::headless();
        let ch = app.create::<Chart>(None);
        let i = app[ch].add_series(SeriesKind::Bar, "Sales");
        for (l, v) in [("A", 3.0), ("B", 5.0)] {
            app[ch].series_mut().get_mut(i).unwrap().add(v, l);
        }
        let hit = std::rc::Rc::new(std::cell::Cell::new(None));
        let h2 = hit.clone();
        app[ch]
            .on_point_click
            .set(move |_, _, a: &mut ChartPointArgs| h2.set(Some(a.index)));
        let lay = app[ch].layout_now(&app);
        let pane = &lay.panes[0];
        let (x, y) = (pane.fx(AxisId::Bottom, 1.0), pane.fy(AxisId::Left, 2.0));
        app.with_taken_as::<Chart, _>(ch, |app, c| {
            c.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::empty(),
                    x: x as i32,
                    y: y as i32,
                },
            )
        });
        assert_eq!(hit.get(), Some(1), "a click in the second bar");
    }
}
