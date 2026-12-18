//! Geometry of a chart: resolving the axes' ranges, the panes, the
//! strips for tick labels and titles, the legend.  `Layout` is what
//! painting, hit-testing and the tools all work from.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use ccl::collection::CollectionItem;
use ccl::graphics::TextMetrics;
use ccl::types::*;

use crate::chart::Chart;
use crate::draw::SHAPE_CYCLE;
use crate::look::series_color;
use crate::model::*;
use crate::numeric::{bin_edges, histogram};
use crate::scale::{ScaleKind, Ticks, Transform, ticks as nice_ticks};

/// Sizes in device pixels derived from the geometry scale.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    /// Device pixels per logical pixel (geometry: lines, gaps).
    pub s: f64,
    /// Font size factor (1 on a control, the export scale elsewhere).
    pub fs: f64,
}

impl Metrics {
    pub fn px(&self, v: f64) -> i32 {
        (v * self.s).round() as i32
    }
}

/// One axis of a pane as laid out.
#[derive(Clone, Debug)]
pub struct AxisBox {
    pub id: AxisId,
    pub t: Transform,
    pub ticks: Ticks,
    pub labels: Vec<(f64, String)>,
    pub title: String,
    /// The strip beside the plot with the tick labels and the title.
    pub strip: Rect,
    pub grid: bool,
    pub minor_grid: bool,
    pub minor_ticks: bool,
    /// Whether the labels and title are written (a pane above a shared x axis hides them).
    pub labelled: bool,
    pub visible: bool,
}

/// One plot area.
#[derive(Clone, Debug)]
pub struct PaneBox {
    pub index: usize,
    pub outer: Rect,
    pub plot: Rect,
    pub axes: [Option<AxisBox>; 4],
    pub title: String,
}

impl PaneBox {
    pub fn axis(&self, id: AxisId) -> Option<&AxisBox> {
        self.axes[id as usize].as_ref()
    }
    /// The pixel x of `v` on horizontal axis `xa`.
    pub fn fx(&self, xa: AxisId, v: f64) -> f64 {
        let f = self.axis(xa).map_or(0.0, |a| a.t.frac(v));
        self.plot.left as f64 + f * self.plot.width() as f64
    }
    /// The pixel y of `v` on vertical axis `ya`.
    pub fn fy(&self, ya: AxisId, v: f64) -> f64 {
        let f = self.axis(ya).map_or(0.0, |a| a.t.frac(v));
        self.plot.bottom as f64 - f * self.plot.height() as f64
    }
    pub fn vx(&self, xa: AxisId, px: f64) -> f64 {
        let f = (px - self.plot.left as f64) / self.plot.width().max(1) as f64;
        self.axis(xa).map_or(0.0, |a| a.t.value(f))
    }
    pub fn vy(&self, ya: AxisId, py: f64) -> f64 {
        let f = (self.plot.bottom as f64 - py) / self.plot.height().max(1) as f64;
        self.axis(ya).map_or(0.0, |a| a.t.value(f))
    }
}

/// One legend row.
#[derive(Clone, Debug)]
pub struct LegendEntry {
    pub rect: Rect,
    pub series: Option<usize>,
    pub text: String,
    pub color: Color,
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LegendBox {
    pub rect: Rect,
    pub entries: Vec<LegendEntry>,
    pub inside: bool,
}

/// Everything painting and the tools need to know about the geometry.
#[derive(Clone, Debug)]
pub struct Layout {
    pub w: i32,
    pub h: i32,
    pub m: Metrics,
    pub title: Option<Rect>,
    pub legend: Option<LegendBox>,
    pub panes: Vec<PaneBox>,
}

impl Layout {
    pub fn pane_at(&self, p: Point) -> Option<&PaneBox> {
        self.panes.iter().find(|b| b.plot.contains(p))
    }
    /// The pane and axis whose strip is at `p`.
    pub fn axis_at(&self, p: Point) -> Option<(&PaneBox, AxisId)> {
        for b in &self.panes {
            for a in b.axes.iter().flatten() {
                if a.visible && a.strip.contains(p) {
                    return Some((b, a.id));
                }
            }
        }
        None
    }
    /// The legend entry at `p`.
    pub fn legend_at(&self, p: Point) -> Option<&LegendEntry> {
        self.legend
            .as_ref()?
            .entries
            .iter()
            .find(|e| e.rect.contains(p))
    }
}

/// A series' stacked bottoms and tops, per row.
#[derive(Clone, Debug, Default)]
pub struct Stack {
    pub base: Vec<f64>,
    pub top: Vec<f64>,
}

impl Chart {
    pub fn pane_count(&self) -> usize {
        1 + self.panes.len()
    }
    pub(crate) fn pane_of(&self, s: &ChartSeries) -> usize {
        (s.pane.max(0) as usize).min(self.pane_count() - 1)
    }
    pub(crate) fn axis_cfg(&self, pane: usize, id: AxisId) -> &ChartAxis {
        if pane == 0 {
            match id {
                AxisId::Left => &self.left_axis,
                AxisId::Right => &self.right_axis,
                AxisId::Bottom => &self.bottom_axis,
                AxisId::Top => &self.top_axis,
            }
        } else {
            match self.panes.get(pane - 1) {
                Some(p) => match id {
                    AxisId::Left => &p.left_axis,
                    AxisId::Right => &p.right_axis,
                    AxisId::Bottom => &p.bottom_axis,
                    AxisId::Top => &p.top_axis,
                },
                None => &self.left_axis,
            }
        }
    }
    pub(crate) fn uses_axis(s: &ChartSeries, id: AxisId) -> bool {
        match id {
            AxisId::Left => s.y_axis == YAxisId::Left,
            AxisId::Right => s.y_axis == YAxisId::Right,
            AxisId::Bottom => s.x_axis == XAxisId::Bottom,
            AxisId::Top => s.x_axis == XAxisId::Top,
        }
    }
    /// The axes a series is measured on.
    pub(crate) fn axes_of(s: &ChartSeries) -> (AxisId, AxisId) {
        (
            if s.x_axis == XAxisId::Top {
                AxisId::Top
            } else {
                AxisId::Bottom
            },
            if s.y_axis == YAxisId::Right {
                AxisId::Right
            } else {
                AxisId::Left
            },
        )
    }
    /// The color of series `i`.
    pub fn color_of(&self, i: usize, dark: bool) -> Color {
        match self.series.get(i).map(|s| s.color) {
            Some(c) if c != Color::DEFAULT => c,
            _ => series_color(self.palette, i, dark),
        }
    }
    /// The marker shape of series `i` (Auto resolved).
    pub(crate) fn marker_of(&self, i: usize, s: &ChartSeries) -> MarkerShape {
        match s.marker {
            MarkerShape::Auto => {
                let mono = self.palette == ChartPalette::Monochrome;
                match s.kind {
                    SeriesKind::Point => {
                        if mono {
                            SHAPE_CYCLE[i % SHAPE_CYCLE.len()]
                        } else {
                            MarkerShape::Circle
                        }
                    }
                    SeriesKind::Line if mono && s.show_marks => SHAPE_CYCLE[i % SHAPE_CYCLE.len()],
                    _ => MarkerShape::None,
                }
            }
            m => m,
        }
    }
    pub(crate) fn line_style_of(&self, i: usize, s: &ChartSeries) -> LineStyle {
        match s.line_style {
            LineStyle::Auto => {
                if s.kind == SeriesKind::Point {
                    LineStyle::None
                } else if self.palette == ChartPalette::Monochrome {
                    crate::draw::DASH_CYCLE[i % crate::draw::DASH_CYCLE.len()]
                } else {
                    LineStyle::Solid
                }
            }
            l => l,
        }
    }

    /// The histogram of a series: bin edges and heights.
    pub fn hist_of(&self, s: &ChartSeries) -> (Vec<f64>, Vec<f64>) {
        let key = {
            let mut k = s.data.revision().wrapping_mul(0x9E37_79B9_7F4A_7C15);
            for v in [
                s.bins as u64,
                s.bin_rule.ord() as u64,
                s.hist_mode.ord() as u64,
                s.bin_width.to_bits(),
            ] {
                k = k.rotate_left(7) ^ v.wrapping_mul(0x517C_C1B7_2722_0A95);
            }
            k
        };
        let mut c = s.hist.0.borrow_mut();
        if c.key != key || c.edges.is_empty() {
            let edges = bin_edges(s.data.y(), s.bin_rule, s.bins.max(0) as usize, s.bin_width);
            let heights = histogram(s.data.y(), &edges, s.hist_mode);
            *c = HistCache {
                key,
                edges,
                heights,
            };
        }
        (c.edges.clone(), c.heights.clone())
    }

    /// The stacked bottoms and tops of every stacked bar and area series
    /// of `pane` (`None` for the others).
    pub(crate) fn stacks(&self, pane: usize) -> Vec<Option<Stack>> {
        let mut out: Vec<Option<Stack>> = vec![None; self.series.len()];
        // family 0 bars, 1 areas; the value axis; lying down or not
        type Key = (u8, u8, bool);
        let mut running: BTreeMap<Key, HashMap<u64, (f64, f64)>> = BTreeMap::new();
        let mut totals: BTreeMap<Key, HashMap<u64, f64>> = BTreeMap::new();
        let key_of = |s: &ChartSeries| -> Option<Key> {
            if !s.active || !s.stacked || self.pane_of(s) != pane {
                return None;
            }
            match s.kind {
                SeriesKind::Bar => Some((0, s.y_axis.ord() as u8, s.horizontal)),
                SeriesKind::Area => Some((1, s.y_axis.ord() as u8, false)),
                _ => None,
            }
        };
        for s in self.series.iter() {
            if let Some(k) = key_of(s)
                && s.percent
            {
                let t = totals.entry(k).or_default();
                for (x, y) in s.data.x().iter().zip(s.data.y()) {
                    if y.is_finite() {
                        *t.entry(x.to_bits()).or_default() += y.abs();
                    }
                }
            }
        }
        for (i, s) in self.series.iter().enumerate() {
            let Some(k) = key_of(s) else { continue };
            let run = running.entry(k).or_default();
            let (x, y) = (s.data.x(), s.data.y());
            let mut st = Stack {
                base: Vec::with_capacity(y.len()),
                top: Vec::with_capacity(y.len()),
            };
            for (xv, yv) in x.iter().zip(y) {
                let key = xv.to_bits();
                let v = if !yv.is_finite() {
                    0.0
                } else if s.percent {
                    let t = totals
                        .get(&k)
                        .and_then(|t| t.get(&key))
                        .copied()
                        .unwrap_or(1.0);
                    if t > 0.0 { yv / t * 100.0 } else { 0.0 }
                } else {
                    *yv
                };
                // Positives stack up, negatives down.
                let e = run.entry(key).or_insert((s.baseline, s.baseline));
                if v >= 0.0 {
                    st.base.push(e.0);
                    e.0 += v;
                    st.top.push(e.0);
                } else {
                    st.base.push(e.1);
                    e.1 += v;
                    st.top.push(e.1);
                }
            }
            out[i] = Some(st);
        }
        out
    }

    /// The span of the data on one axis of a pane.
    pub(crate) fn axis_data_range(&self, pane: usize, id: AxisId) -> Option<(f64, f64)> {
        let stacks = self.stacks(pane);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut take = |a: f64, b: f64| {
            if a.is_finite() {
                lo = lo.min(a);
            }
            if b.is_finite() {
                hi = hi.max(b);
            }
        };
        for (i, s) in self.series.iter().enumerate() {
            if !s.active || !s.is_xy() || self.pane_of(s) != pane || !Self::uses_axis(s, id) {
                continue;
            }
            // Which role does this axis play for the series?
            let bar_across = s.horizontal && s.kind == SeriesKind::Bar;
            let value_axis = if bar_across {
                id.horizontal()
            } else {
                !id.horizontal()
            };
            match s.kind {
                SeriesKind::ConstantLine => {
                    if let Some(v) = s.data.y().first().copied()
                        && s.vertical == id.horizontal()
                    {
                        take(v, v);
                    }
                    continue;
                }
                SeriesKind::Histogram => {
                    let (edges, heights) = self.hist_of(s);
                    if id.horizontal() {
                        take(
                            *edges.first().unwrap_or(&0.0),
                            *edges.last().unwrap_or(&1.0),
                        );
                    } else {
                        take(0.0, heights.iter().cloned().fold(0.0, f64::max));
                    }
                    continue;
                }
                _ => {}
            }
            let Some(b) = s.data.bounds() else { continue };
            if !value_axis {
                // The index (or x) axis.
                if s.kind == SeriesKind::Bar {
                    take(b.x.0 - 0.5, b.x.1 + 0.5);
                } else {
                    take(b.x.0, b.x.1);
                }
            } else {
                let (mut a, mut c) = b.y;
                if let Some(st) = &stacks[i] {
                    let (mn, mx) = st
                        .base
                        .iter()
                        .chain(&st.top)
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| {
                            (m.0.min(*v), m.1.max(*v))
                        });
                    a = mn;
                    c = mx;
                }
                if matches!(s.kind, SeriesKind::Bar | SeriesKind::Area)
                    && !self.axis_cfg(pane, id).logarithmic
                {
                    a = a.min(s.baseline);
                    c = c.max(s.baseline);
                }
                if s.kind == SeriesKind::ErrorBar || s.kind == SeriesKind::Point {
                    // (error bars are in the bounds already)
                }
                take(a, c);
            }
        }
        (lo <= hi).then_some((lo, hi))
    }

    /// The category labels of an axis: the first labeled series on it.
    pub(crate) fn category_labels(&self, pane: usize, id: AxisId) -> Vec<(f64, String)> {
        for s in self.series.iter() {
            if !s.active || !s.is_xy() || self.pane_of(s) != pane || !Self::uses_axis(s, id) {
                continue;
            }
            let index_axis = if s.horizontal && s.kind == SeriesKind::Bar {
                !id.horizontal()
            } else {
                id.horizontal()
            };
            if index_axis && s.data.labels().iter().any(|l| !l.is_empty()) {
                return s
                    .data
                    .x()
                    .iter()
                    .zip(s.data.labels())
                    .filter(|(_, l)| !l.is_empty())
                    .map(|(x, l)| (*x, l.clone()))
                    .collect();
            }
        }
        Vec::new()
    }

    fn uses_any(&self, pane: usize, id: AxisId) -> bool {
        self.series
            .iter()
            .any(|s| s.active && s.is_xy() && self.pane_of(s) == pane && Self::uses_axis(s, id))
    }

    /// The range an axis shows: the user's zoom, the fixed range, or the data's.
    pub fn resolve_axis(&self, pane: usize, id: AxisId) -> Transform {
        self.resolve_axis_with(pane, id, &self.views)
    }

    /// [`Chart::resolve_axis`] with the zoom `views` given (none: the data's range).
    pub fn resolve_axis_with(
        &self,
        pane: usize,
        id: AxisId,
        views: &[[Option<(f64, f64)>; 4]],
    ) -> Transform {
        // A pane that shares x follows the main pane's.
        if pane > 0 && id.horizontal() && self.panes.get(pane - 1).is_some_and(|p| p.share_x) {
            return self.resolve_axis_with(0, id, views);
        }
        let cfg = self.axis_cfg(pane, id);
        let kind = cfg.scale_kind();
        if let Some((a, b)) = views.get(pane).and_then(|v| v[id as usize]) {
            return Transform::new(a, b, kind, cfg.inverted);
        }
        let mut r = self.axis_data_range(pane, id).unwrap_or((0.0, 1.0));
        // Streaming: the newest `live_window` of x.
        if id.horizontal() && self.live_window > 0.0 {
            let newest = self
                .series
                .iter()
                .filter(|s| s.active && self.pane_of(s) == pane && Self::uses_axis(s, id))
                .filter_map(|s| s.data.x().last().copied())
                .fold(f64::NEG_INFINITY, f64::max);
            if newest.is_finite() {
                r = (newest - self.live_window, newest);
            }
        }
        // Markers must not be clipped at the edge.
        let pointy = self.series.iter().any(|s| {
            s.active
                && self.pane_of(s) == pane
                && Self::uses_axis(s, id)
                && matches!(s.kind, SeriesKind::Point | SeriesKind::ErrorBar)
        });
        if pointy && !(id.horizontal() && self.live_window > 0.0) && kind == ScaleKind::Linear {
            let pad = (r.1 - r.0) * 0.03;
            r = (r.0 - pad, r.1 + pad);
        }
        if cfg.padding > 0.0 {
            if kind == ScaleKind::Log {
                let (a, b) = (r.0.max(1e-300).log10(), r.1.max(1e-300).log10());
                let p = (b - a) * cfg.padding;
                r = (10f64.powf(a - p), 10f64.powf(b + p));
            } else {
                let p = (r.1 - r.0) * cfg.padding;
                r = (r.0 - p, r.1 + p);
            }
        }
        match kind {
            ScaleKind::Log => {
                // Positive values only, whole decades.
                let lo = if r.0 > 0.0 {
                    r.0
                } else {
                    r.1.abs().max(1e-12) / 1000.0
                };
                let hi = r.1.max(lo * 10.0);
                r = (
                    10f64.powf(lo.log10().floor()),
                    10f64.powf(hi.log10().ceil()),
                );
            }
            ScaleKind::Category => {
                r = (r.0.min(-0.5), r.1.max(0.5));
            }
            _ => {
                if r.0 == r.1 {
                    let d = if r.0 == 0.0 { 1.0 } else { r.0.abs() * 0.1 };
                    r = (r.0 - d, r.1 + d);
                }
                // The value axis ends at tick marks.
                if !id.horizontal() && kind == ScaleKind::Linear {
                    let t = nice_ticks(r.0, r.1, 5);
                    r = (
                        r.0.min(*t.first().unwrap_or(&r.0)),
                        r.1.max(*t.last().unwrap_or(&r.1)),
                    );
                }
            }
        }
        // EXT-32: a fixed bound must be finite (and positive on a log axis).
        let usable = |v: f64| v.is_finite() && (kind != ScaleKind::Log || v > 0.0);
        if cfg.range.use_min && usable(cfg.range.min) {
            r.0 = cfg.range.min;
        }
        if cfg.range.use_max && usable(cfg.range.max) {
            r.1 = cfg.range.max;
        }
        if r.1.partial_cmp(&r.0) != Some(Ordering::Greater) {
            r.1 = r.0 + 1.0;
        }
        if !r.0.is_finite() || !r.1.is_finite() {
            r = (0.0, 1.0);
        }
        Transform::new(r.0, r.1, kind, cfg.inverted)
    }

    /// The entries of the legend.  As TChart's automatic legend style
    /// shows a lone pie: its slices; otherwise the series.
    pub(crate) fn legend_entries(&self, dark: bool) -> Vec<(Option<usize>, String, Color, bool)> {
        let mut shown = self.series.iter().filter(|s| s.active);
        if let (Some(pie), None) = (shown.next(), shown.next())
            && pie.kind == SeriesKind::Pie
        {
            return pie
                .points()
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    (
                        None,
                        if p.label.is_empty() {
                            crate::scale::tick_text(p.y)
                        } else {
                            p.label.clone()
                        },
                        p.color.unwrap_or(series_color(self.palette, i, dark)),
                        true,
                    )
                })
                .collect();
        }
        self.series
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.show_in_legend && s.kind != SeriesKind::ConstantLine
                    || (s.kind == SeriesKind::ConstantLine && !s.title.is_empty())
            })
            .filter(|(_, s)| s.show_in_legend)
            .map(|(i, s)| (Some(i), s.display_name(), self.color_of(i, dark), s.active))
            .collect()
    }

    /// The geometry of the chart in `w` x `h` for a canvas with metrics `tm`.
    pub fn layout(
        &self,
        tm: &dyn TextMetrics,
        w: i32,
        h: i32,
        m: Metrics,
        font: &Font,
        dark: bool,
    ) -> Layout {
        let cell = tm.character_cell().is_some();
        let f = scaled_font(font, m.fs, false);
        let th = tm.text_height(&f);
        let gap = if cell { 1 } else { m.px(4.0) };
        let margin = if cell { 0 } else { m.px(self.margin as f64) };
        let tick_len = if cell { 0 } else { m.px(4.0) };

        // Title.
        let mut top = margin;
        let title = if self.title.is_empty() {
            top += if cell { 0 } else { th / 2 + m.px(2.0) };
            None
        } else {
            let hh = if cell { 1 } else { th * 2 };
            let r = Rect::bounds(0, top, w, hh);
            top += hh;
            Some(r)
        };

        // Legend.
        let entries = if self.legend {
            self.legend_entries(dark)
        } else {
            Vec::new()
        };
        let mut left = margin;
        let mut right = w - margin;
        let mut bottom = h - margin;
        let mut legend = None;
        if !entries.is_empty() {
            let text_w = entries
                .iter()
                .map(|e| tm.text_width(&e.1, &f))
                .max()
                .unwrap_or(0);
            let swatch = if cell { 2 } else { m.px(22.0) };
            let row_h = th + if cell { 0 } else { m.px(4.0) };
            let col_w = swatch + text_w + gap * 2;
            let pos = self.legend_position;
            let horizontal_strip = matches!(pos, LegendPosition::Top | LegendPosition::Bottom);
            let inside = matches!(
                pos,
                LegendPosition::InsideTopRight
                    | LegendPosition::InsideTopLeft
                    | LegendPosition::InsideBottomRight
                    | LegendPosition::InsideBottomLeft
            );
            let n = entries.len();
            let cols = if self.legend_columns > 0 {
                (self.legend_columns as usize).min(n)
            } else if horizontal_strip {
                let per = ((w - 2 * margin).max(col_w) / col_w).max(1) as usize;
                per.min(n)
            } else {
                1
            };
            let rows = n.div_ceil(cols);
            let (bw, bh) = (cols as i32 * col_w + gap, rows as i32 * row_h + gap);
            let rect = match pos {
                LegendPosition::Right => {
                    let r = Rect::bounds(right - bw, top, bw, bh);
                    right -= bw + gap;
                    r
                }
                LegendPosition::Left => {
                    let r = Rect::bounds(left, top, bw, bh);
                    left += bw + gap;
                    r
                }
                LegendPosition::Top => {
                    let r = Rect::bounds((w - bw) / 2, top, bw, bh);
                    top += bh + gap;
                    r
                }
                LegendPosition::Bottom => {
                    let r = Rect::bounds((w - bw) / 2, bottom - bh, bw, bh);
                    bottom -= bh + gap;
                    r
                }
                _ => Rect::bounds(0, 0, bw, bh),
            };
            let mut lb = LegendBox {
                rect,
                entries: Vec::new(),
                inside,
            };
            let place = |lb: &mut LegendBox, rect: Rect| {
                for (i, e) in entries.iter().enumerate() {
                    let (c, r) = (i % cols, i / cols);
                    let rr = Rect::bounds(
                        rect.left + gap / 2 + c as i32 * col_w,
                        rect.top + gap / 2 + r as i32 * row_h,
                        col_w,
                        row_h,
                    );
                    lb.entries.push(LegendEntry {
                        rect: rr,
                        series: e.0,
                        text: e.1.clone(),
                        color: e.2,
                        active: e.3,
                    });
                }
                lb.rect = rect;
            };
            if !inside {
                place(&mut lb, rect);
            }
            legend = Some((lb, bw, bh, cols, col_w, row_h));
        }
        let _ = (&mut left, &mut right);

        // Panes.
        let count = self.pane_count();
        let area_h = (bottom - top).max(1);
        let gap_panes = if cell { 0 } else { m.px(8.0) };
        let weights: Vec<f64> = (0..count)
            .map(|i| {
                if i == 0 {
                    self.main_weight
                } else {
                    self.panes.get(i - 1).map_or(1.0, |p| p.weight)
                }
                .max(0.05)
            })
            .collect();
        let total_w: f64 = weights.iter().sum();
        let usable = area_h - gap_panes * (count as i32 - 1);
        let mut outers = Vec::new();
        let mut y = top;
        for (i, wt) in weights.iter().enumerate() {
            let hh = if i + 1 == count {
                bottom - y
            } else {
                (usable as f64 * wt / total_w).round() as i32
            };
            outers.push(Rect::new(left, y, right, y + hh.max(1)));
            y += hh + gap_panes;
        }

        // Axes: ranges, ticks and labels first (they size the strips).
        let est_w = ((right - left) as f64 * 0.85) as i32;
        let mut boxes: Vec<[Option<AxisBox>; 4]> = Vec::new();
        for (pi, outer) in outers.iter().enumerate() {
            let hidden_x = pi + 1 < count && self.panes.get(pi).is_some_and(|p| p.share_x);
            let est_h = (outer.height() as f64 * 0.8) as i32;
            let mut arr: [Option<AxisBox>; 4] = [None, None, None, None];
            for id in AxisId::ALL {
                let cfg = self.axis_cfg(pi, id);
                let used = self.uses_any(pi, id);
                let primary = matches!(id, AxisId::Left | AxisId::Bottom);
                let has_content = !self.pane_all_pies(pi);
                if !has_content || !(primary || cfg.visible || used) {
                    continue;
                }
                let t = self.resolve_axis(pi, id);
                let dim = if id.horizontal() { est_w } else { est_h };
                let target = if id.horizontal() {
                    (dim / m.px(70.0).max(1)).max(2)
                } else {
                    (dim / m.px(36.0).max(1)).max(2)
                } as usize;
                let ticks = t.ticks(target);
                let cats = self.category_labels(pi, id);
                let labels: Vec<(f64, String)> = if !cats.is_empty() && cfg.marks_format.is_empty()
                {
                    let max_labels = (dim / m.px(if id.horizontal() { 46.0 } else { 20.0 }).max(1))
                        .max(1) as usize;
                    let skip = cats.len().div_ceil(max_labels).max(1);
                    cats.into_iter()
                        .enumerate()
                        .filter(|(i, (x, _))| {
                            i % skip == 0
                                && *x >= t.lo.min(t.hi) - 1e-9
                                && *x <= t.lo.max(t.hi) + 1e-9
                        })
                        .map(|(_, c)| c)
                        .collect()
                } else {
                    ticks
                        .major
                        .iter()
                        .filter(|v| {
                            **v >= t.lo.min(t.hi) - 1e-12 * t.hi.abs().max(1.0)
                                && **v <= t.lo.max(t.hi) + 1e-12 * t.hi.abs().max(1.0)
                        })
                        .map(|v| (*v, cfg.mark_for(*v, ticks.step, ticks.time_format)))
                        .collect()
                };
                arr[id as usize] = Some(AxisBox {
                    id,
                    t,
                    ticks,
                    labels,
                    title: cfg.full_title(),
                    strip: Rect::default(),
                    grid: cfg.grid,
                    minor_grid: cfg.minor_grid,
                    minor_ticks: cfg.minor_ticks,
                    labelled: !(id == AxisId::Bottom && hidden_x),
                    visible: cfg.visible || (used && !primary),
                });
            }
            boxes.push(arr);
        }

        // Strip sizes; aligned across panes on the left and right.
        let title_h = if cell { 1 } else { th + m.px(4.0) };
        let side_w = |arr: &[Option<AxisBox>; 4], id: AxisId| -> i32 {
            match &arr[id as usize] {
                Some(a) if a.visible => {
                    let lw = a
                        .labels
                        .iter()
                        .map(|(_, t)| tm.text_width(t, &f))
                        .max()
                        .unwrap_or(0);
                    lw + tick_len + gap + if a.title.is_empty() { 0 } else { title_h }
                }
                _ => 0,
            }
        };
        let left_w = boxes
            .iter()
            .map(|a| side_w(a, AxisId::Left))
            .max()
            .unwrap_or(0)
            .max(if cell { 0 } else { m.px(6.0) });
        let right_w = boxes
            .iter()
            .map(|a| side_w(a, AxisId::Right))
            .max()
            .unwrap_or(0)
            .max(if cell { 0 } else { m.px(10.0) });
        let mut panes = Vec::new();
        for (pi, outer) in outers.iter().enumerate() {
            let arr = &boxes[pi];
            let band_h = |id: AxisId| -> i32 {
                match &arr[id as usize] {
                    Some(a) if a.visible => {
                        if a.labelled {
                            th + tick_len + gap + if a.title.is_empty() { 0 } else { title_h }
                        } else {
                            tick_len
                        }
                    }
                    _ => 0,
                }
            };
            let (bot_h, top_h) = (
                band_h(AxisId::Bottom).max(if cell { 0 } else { m.px(4.0) }),
                band_h(AxisId::Top),
            );
            let pane_title_h = if self.pane_title(pi).is_empty() {
                0
            } else {
                th + gap
            };
            let plot = Rect::new(
                outer.left + left_w,
                outer.top + top_h + pane_title_h,
                outer.right - right_w,
                (outer.bottom - bot_h).max(outer.top + top_h + pane_title_h + 2),
            );
            let mut axes = boxes[pi].clone();
            for a in axes.iter_mut().flatten() {
                a.strip = match a.id {
                    AxisId::Left => Rect::new(outer.left, plot.top, plot.left, plot.bottom),
                    AxisId::Right => Rect::new(plot.right, plot.top, outer.right, plot.bottom),
                    AxisId::Bottom => Rect::new(plot.left, plot.bottom, plot.right, outer.bottom),
                    AxisId::Top => {
                        Rect::new(plot.left, outer.top + pane_title_h, plot.right, plot.top)
                    }
                };
            }
            panes.push(PaneBox {
                index: pi,
                outer: *outer,
                plot,
                axes,
                title: self.pane_title(pi),
            });
        }
        // The legend inside the first plot.
        let legend = legend.map(|(mut lb, bw, bh, cols, col_w, row_h)| {
            if lb.inside {
                let p = panes[0].plot;
                let (x, y) = match self.legend_position {
                    LegendPosition::InsideTopLeft => (p.left + gap, p.top + gap),
                    LegendPosition::InsideBottomLeft => (p.left + gap, p.bottom - bh - gap),
                    LegendPosition::InsideBottomRight => (p.right - bw - gap, p.bottom - bh - gap),
                    _ => (p.right - bw - gap, p.top + gap),
                };
                let rect = Rect::bounds(x, y, bw, bh);
                for (i, e) in entries.iter().enumerate() {
                    let (c, r) = (i % cols, i / cols);
                    let rr = Rect::bounds(
                        rect.left + gap / 2 + c as i32 * col_w,
                        rect.top + gap / 2 + r as i32 * row_h,
                        col_w,
                        row_h,
                    );
                    lb.entries.push(LegendEntry {
                        rect: rr,
                        series: e.0,
                        text: e.1.clone(),
                        color: e.2,
                        active: e.3,
                    });
                }
                lb.rect = rect;
            }
            lb
        });
        Layout {
            w,
            h,
            m,
            title,
            legend,
            panes,
        }
    }

    pub(crate) fn pane_title(&self, i: usize) -> String {
        if i == 0 {
            self.main_title.clone()
        } else {
            self.panes
                .get(i - 1)
                .map(|p| p.title.clone())
                .unwrap_or_default()
        }
    }

    /// Whether the pane has only pies (no axes).
    pub(crate) fn pane_all_pies(&self, pane: usize) -> bool {
        let mut any = false;
        for s in self
            .series
            .iter()
            .filter(|s| s.active && self.pane_of(s) == pane)
        {
            if s.kind != SeriesKind::Pie {
                return false;
            }
            any = true;
        }
        any
    }
}

/// `font` for a canvas at font factor `fs` (`bold` too).
pub fn scaled_font(font: &Font, fs: f64, bold: bool) -> Font {
    let mut f = font.clone();
    if (fs - 1.0).abs() > 1e-9 {
        let base = if f.size == 0 { 9 } else { f.size };
        f.size = ((base as f64) * fs).round().max(1.0) as i32;
    }
    if bold {
        f = f.with_style(FontStyle::Bold);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_round_to_whole_pixels() {
        let m = Metrics { s: 1.5, fs: 1.0 };
        assert_eq!(m.px(4.0), 6);
        assert_eq!(m.px(1.0), 2);
    }
}
