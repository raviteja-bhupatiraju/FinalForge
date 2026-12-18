//! Painting a chart onto any `Canvas`: a window, a bitmap, a printer, the
//! SVG writer.  Antialiased paths, crisp rules, decimated lines.

use ccl::graphics::{Canvas, FillRule, PointF};
use ccl::types::*;

use crate::chart::Chart;
use crate::draw::*;
use crate::layout::*;
use crate::look::{Look, colormap, over, series_color};
use crate::model::*;
use crate::numeric::{catmull_tangents, hermite_points, minmax_decimate, monotone_tangents};
use crate::scale::{ScaleKind, Transform};

/// How the bars of a pane share each category.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Slot {
    pub at: usize,
    pub of: usize,
}

impl Chart {
    /// The bar slots of the series of `pane`.
    pub(crate) fn bar_slots(&self, pane: usize) -> Vec<Option<Slot>> {
        let mut out = vec![None; self.series.len()];
        for horizontal in [false, true] {
            for ya in [YAxisId::Left, YAxisId::Right] {
                let members: Vec<usize> = self
                    .series
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| {
                        s.active
                            && s.kind == SeriesKind::Bar
                            && self.pane_of(s) == pane
                            && s.horizontal == horizontal
                            && s.y_axis == ya
                    })
                    .map(|(i, _)| i)
                    .collect();
                let singles: Vec<usize> = members
                    .iter()
                    .copied()
                    .filter(|i| !self.series.get(*i).is_some_and(|s| s.stacked))
                    .collect();
                let has_stack = members
                    .iter()
                    .any(|i| self.series.get(*i).is_some_and(|s| s.stacked));
                let of = singles.len() + usize::from(has_stack);
                for (k, i) in singles.iter().enumerate() {
                    out[*i] = Some(Slot { at: k, of });
                }
                for i in members
                    .iter()
                    .filter(|i| self.series.get(**i).is_some_and(|s| s.stacked))
                {
                    out[*i] = Some(Slot {
                        at: singles.len(),
                        of,
                    });
                }
            }
        }
        out
    }

    /// Paints everything.  `overlay` adds the interactive parts (cursors,
    /// crosshair, selection, tooltip).
    #[allow(clippy::too_many_arguments)] // canvas, size, scale, font, background and overlay are independent inputs
    pub fn render(
        &self,
        c: &mut dyn Canvas,
        w: i32,
        h: i32,
        m: Metrics,
        font: &Font,
        back: Color,
        overlay: bool,
    ) -> Layout {
        let look = Look::new(self.theme, back);
        let cell = c.character_cell().is_some();
        let lay = self.layout(&*c, w, h, m, font, look.dark);
        let f = scaled_font(font, m.fs, false);
        c.fill_rect(Rect::bounds(0, 0, w, h), look.back);
        let aa = c.set_antialias(self.antialias && !cell);
        let th = c.text_height(&f);
        if let Some(r) = lay.title {
            c.text_rect(
                r,
                &self.title,
                &scaled_font(font, m.fs, true),
                look.text,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        for pane in &lay.panes {
            self.paint_pane(c, &lay, pane, &look, &f, th, cell);
        }
        self.paint_legend(c, &lay, &look, &f, th, cell);
        if overlay {
            self.paint_overlay(c, &lay, &look, &f, th);
        }
        c.set_antialias(aa);
        lay
    }

    #[allow(clippy::too_many_arguments)] // threads the shared paint context like the other paint_* helpers
    fn paint_pane(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        f: &Font,
        th: i32,
        cell: bool,
    ) {
        let m = lay.m;
        let plot = pane.plot;
        if !pane.title.is_empty() {
            c.text_out(
                Point::new(plot.left + m.px(4.0), pane.outer.top),
                &pane.title,
                &scaled_font(f, 1.0, true),
                look.text,
            );
        }
        if self.pane_all_pies(pane.index) {
            self.paint_pies(c, pane, look, f, th, cell);
            return;
        }
        let thin = m.px(1.0).max(1);
        // Grid under everything.
        if !cell {
            for a in pane.axes.iter().flatten() {
                if !a.grid {
                    continue;
                }
                if a.minor_grid {
                    for v in &a.ticks.minor {
                        self.grid_line(c, pane, a, *v, look.grid_minor, thin);
                    }
                }
                for (v, _) in &a.labels {
                    self.grid_line(c, pane, a, *v, look.grid, thin);
                }
            }
        }
        let old = c.set_clip(Some(Rect::new(
            plot.left,
            plot.top - 1,
            plot.right + 1,
            plot.bottom + 1,
        )));
        self.paint_annotations(c, pane, look, f, true);
        let stacks = self.stacks(pane.index);
        let slots = self.bar_slots(pane.index);
        let mut order: Vec<usize> = (0..self.series.len())
            .filter(|i| {
                self.series.get(*i).is_some_and(|s| {
                    s.active && self.pane_of(s) == pane.index && s.kind != SeriesKind::Pie
                })
            })
            .collect();
        order.sort_by_key(|i| (self.series.get(*i).map_or(0, |s| s.z_order), *i));
        for i in order {
            let Some(s) = self.series.get(i) else {
                continue;
            };
            self.paint_series(c, lay, pane, look, f, i, s, &stacks, &slots, cell);
        }
        self.paint_annotations(c, pane, look, f, false);
        c.set_clip(old);
        self.paint_axes(c, lay, pane, look, f, th, cell);
    }

    fn grid_line(
        &self,
        c: &mut dyn Canvas,
        pane: &PaneBox,
        a: &AxisBox,
        v: f64,
        color: Color,
        thick: i32,
    ) {
        let p = pane.plot;
        if v < a.t.lo.min(a.t.hi) || v > a.t.lo.max(a.t.hi) {
            return;
        }
        if a.id.horizontal() {
            vrule(c, pane.fx(a.id, v), p.top, p.bottom, thick, color);
        } else {
            hrule(c, p.left, p.right, pane.fy(a.id, v), thick, color);
        }
    }

    #[allow(clippy::too_many_arguments)] // threads the shared paint context like the other paint_* helpers
    fn paint_axes(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        f: &Font,
        th: i32,
        cell: bool,
    ) {
        let m = lay.m;
        let plot = pane.plot;
        let thick = m.px(1.0).max(1);
        let tick = if cell { 0 } else { m.px(4.0) };
        let gap = if cell { 1 } else { m.px(4.0) };
        // The zero line of the first value axis.
        if let Some(a) = pane.axis(AxisId::Left)
            && !cell
            && a.t.kind == ScaleKind::Linear
            && a.t.lo.min(a.t.hi) < 0.0
            && a.t.lo.max(a.t.hi) > 0.0
        {
            hrule(
                c,
                plot.left,
                plot.right,
                pane.fy(AxisId::Left, 0.0),
                thick,
                look.axis,
            );
        }
        for a in pane.axes.iter().flatten() {
            if !a.visible {
                continue;
            }
            // The axis line and ticks.
            if !cell {
                match a.id {
                    AxisId::Left => vrule(
                        c,
                        plot.left as f64 - 0.5 * thick as f64 + 0.5,
                        plot.top,
                        plot.bottom,
                        thick,
                        look.axis,
                    ),
                    AxisId::Right => vrule(
                        c,
                        plot.right as f64 - 0.5 * thick as f64 + 0.5,
                        plot.top,
                        plot.bottom,
                        thick,
                        look.axis,
                    ),
                    AxisId::Bottom => hrule(
                        c,
                        plot.left,
                        plot.right,
                        plot.bottom as f64 - 0.5 * thick as f64 + 0.5,
                        thick,
                        look.axis,
                    ),
                    AxisId::Top => hrule(
                        c,
                        plot.left,
                        plot.right,
                        plot.top as f64 + 0.5 * thick as f64 - 0.5,
                        thick,
                        look.axis,
                    ),
                }
                let lo = a.t.lo.min(a.t.hi);
                let hi = a.t.lo.max(a.t.hi);
                let mut tick_at = |v: f64, len: i32| {
                    if v < lo || v > hi || len <= 0 {
                        return;
                    }
                    match a.id {
                        AxisId::Left => hrule(
                            c,
                            plot.left - len,
                            plot.left,
                            pane.fy(a.id, v),
                            thick,
                            look.axis,
                        ),
                        AxisId::Right => hrule(
                            c,
                            plot.right,
                            plot.right + len,
                            pane.fy(a.id, v),
                            thick,
                            look.axis,
                        ),
                        AxisId::Bottom => vrule(
                            c,
                            pane.fx(a.id, v),
                            plot.bottom,
                            plot.bottom + len,
                            thick,
                            look.axis,
                        ),
                        AxisId::Top => vrule(
                            c,
                            pane.fx(a.id, v),
                            plot.top - len,
                            plot.top,
                            thick,
                            look.axis,
                        ),
                    }
                };
                for (v, _) in &a.labels {
                    tick_at(*v, tick);
                }
                if a.minor_ticks {
                    for v in &a.ticks.minor {
                        tick_at(*v, (tick as f64 * 0.55).round() as i32);
                    }
                }
            }
            if !a.labelled {
                continue;
            }
            // Labels.
            let mut last_end = i32::MIN;
            let n = a.labels.len();
            for (k, (v, text)) in a.labels.iter().enumerate() {
                let tw = c.text_width(text, f);
                match a.id {
                    AxisId::Bottom | AxisId::Top => {
                        let x = pane.fx(a.id, *v).round() as i32 - tw / 2;
                        // Skip a label that would touch the one before.
                        if x < last_end + gap && !(k + 1 == n && k > 0 && x > last_end) {
                            continue;
                        }
                        let y = if a.id == AxisId::Bottom {
                            plot.bottom + tick + if cell { 0 } else { gap }
                        } else {
                            plot.top - tick - th - if cell { 0 } else { gap }
                        };
                        c.text_out(Point::new(x, y), text, f, look.dim);
                        last_end = x + tw;
                    }
                    AxisId::Left => {
                        let y = pane.fy(a.id, *v).round() as i32 - th / 2;
                        c.text_out(
                            Point::new(plot.left - tw - tick - if cell { 1 } else { gap }, y),
                            text,
                            f,
                            look.dim,
                        );
                    }
                    AxisId::Right => {
                        let y = pane.fy(a.id, *v).round() as i32 - th / 2;
                        c.text_out(
                            Point::new(plot.right + tick + if cell { 1 } else { gap }, y),
                            text,
                            f,
                            look.dim,
                        );
                    }
                }
            }
            // Title.
            if a.title.is_empty() {
                continue;
            }
            let tw = c.text_width(&a.title, f);
            match a.id {
                AxisId::Bottom => c.text_rect(
                    Rect::new(
                        plot.left,
                        pane.outer.bottom - th - m.px(2.0),
                        plot.right,
                        pane.outer.bottom,
                    ),
                    &a.title,
                    f,
                    look.text,
                    Alignment::Center,
                    TextLayout::Center,
                ),
                AxisId::Top => c.text_rect(
                    Rect::new(
                        plot.left,
                        pane.outer.top,
                        plot.right,
                        pane.outer.top + th + m.px(2.0),
                    ),
                    &a.title,
                    f,
                    look.text,
                    Alignment::Center,
                    TextLayout::Center,
                ),
                AxisId::Left => {
                    if cell {
                        c.text_out(Point::new(2, plot.top), &a.title, f, look.text);
                    } else {
                        c.text_out_rotated(
                            Point::new(
                                pane.outer.left + m.px(2.0),
                                i32::midpoint(plot.top, plot.bottom) + tw / 2,
                            ),
                            &a.title,
                            f,
                            look.text,
                            900,
                        );
                    }
                }
                AxisId::Right => {
                    c.text_out_rotated(
                        Point::new(
                            pane.outer.right - th - m.px(2.0),
                            i32::midpoint(plot.top, plot.bottom) + tw / 2,
                        ),
                        &a.title,
                        f,
                        look.text,
                        900,
                    );
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Series
    // -----------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn paint_series(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        f: &Font,
        i: usize,
        s: &ChartSeries,
        stacks: &[Option<Stack>],
        slots: &[Option<Slot>],
        cell: bool,
    ) {
        let (xa, ya) = Self::axes_of(s);
        if pane.axis(xa).is_none() || pane.axis(ya).is_none() {
            return;
        }
        let color = self.color_of(i, look.dark);
        let m = lay.m;
        match s.kind {
            SeriesKind::Line | SeriesKind::Point => {
                self.paint_line_series(c, lay, pane, look, i, s, color, xa, ya, cell);
                self.paint_error_bars(c, lay, pane, s, color, xa, ya);
            }
            SeriesKind::Area => {
                self.paint_area(c, lay, pane, look, i, s, color, xa, ya, stacks[i].as_ref())
            }
            SeriesKind::Band => self.paint_band(c, lay, pane, look, s, color, xa, ya),
            SeriesKind::Bar => self.paint_bars(
                c,
                lay,
                pane,
                look,
                s,
                color,
                xa,
                ya,
                stacks[i].as_ref(),
                slots[i],
                cell,
            ),
            SeriesKind::Histogram => self.paint_histogram(c, lay, pane, look, s, color, xa, ya),
            SeriesKind::ErrorBar => self.paint_error_bars(c, lay, pane, s, color, xa, ya),
            SeriesKind::ConstantLine => {
                if let Some(v) = s.data.y().first() {
                    let st = Stroke::styled(
                        color,
                        s.line_width * m.s,
                        if s.line_style == LineStyle::Auto {
                            LineStyle::Dash
                        } else {
                            s.line_style
                        },
                        m.s,
                    );
                    let p = pane.plot;
                    if s.vertical {
                        let x = pane.fx(xa, *v);
                        stroke_path(c, &[(x, p.top as f64), (x, p.bottom as f64)], &st, false);
                    } else {
                        let y = pane.fy(ya, *v);
                        stroke_path(c, &[(p.left as f64, y), (p.right as f64, y)], &st, false);
                    }
                }
            }
            SeriesKind::Pie => {}
        }
        if s.show_marks && !matches!(s.kind, SeriesKind::ConstantLine | SeriesKind::Histogram) {
            let th = c.text_height(f);
            let vis = s.data.visible(
                pane.axis(xa).map_or(0.0, |a| a.t.lo.min(a.t.hi)),
                pane.axis(xa).map_or(0.0, |a| a.t.lo.max(a.t.hi)),
            );
            for r in vis.start..vis.end.min(vis.start + 300) {
                let (x, y) = (s.data.x()[r], s.data.y()[r]);
                if !y.is_finite() {
                    continue;
                }
                let t = self.axis_cfg(pane.index, ya).mark(y);
                let p = Point::new(pane.fx(xa, x).round() as i32, pane.fy(ya, y).round() as i32);
                c.text_out(
                    Point::new(p.x - c.text_width(&t, f) / 2, p.y - th - m.px(2.0)),
                    &t,
                    f,
                    look.text,
                );
            }
        }
    }

    /// Line points of a series in device space: decimated to the pixel
    /// columns when there are many, stepped or smoothed on request.
    fn device_runs(
        &self,
        pane: &PaneBox,
        s: &ChartSeries,
        xa: AxisId,
        ya: AxisId,
        allow_decimate: bool,
    ) -> Vec<Vec<PointF>> {
        let ax = pane.axis(xa).expect("axis");
        let plot = pane.plot;
        let (lo, hi) = (ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
        let vis = s.data.visible(lo, hi);
        let (x, y) = (&s.data.x()[vis.clone()], &s.data.y()[vis.clone()]);
        let w = plot.width().max(1);
        let cols = w as usize;
        let to_px = |v: f64| plot.left as f64 + ax.t.frac(v) * w as f64;
        let decimate = allow_decimate
            && s.decimation != Decimation::None
            && s.data.is_sorted()
            && x.len() > cols * 3
            && s.smooth == SmoothKind::None
            && s.step == StepStyle::None;
        let mut runs: Vec<Vec<PointF>> = if decimate && s.decimation == Decimation::Lttb {
            // The shape with two points per pixel column (gaps split the runs).
            let mut runs = Vec::new();
            let mut start = 0;
            for end in (0..=x.len()).filter(|i| *i == x.len() || !y[*i].is_finite()) {
                if end > start {
                    let (xs, ys) = (&x[start..end], &y[start..end]);
                    let idx = if xs.len() > cols * 2 {
                        crate::numeric::lttb(xs, ys, cols * 2)
                    } else {
                        (0..xs.len()).collect()
                    };
                    runs.push(
                        idx.into_iter()
                            .map(|i| (to_px(xs[i]), pane.fy(ya, ys[i])))
                            .collect(),
                    );
                }
                start = end + 1;
            }
            runs
        } else if decimate {
            let key = (
                s.data.revision(),
                lo.to_bits() as i64,
                hi.to_bits() as i64,
                w as i64 ^ ((ax.t.inverted as i64) << 40),
            );
            let mut cache = s.runs.0.borrow_mut();
            if cache.key != key || cache.runs.is_empty() {
                let rel = |v: f64| ax.t.frac(v) * w as f64;
                let runs = if x.len() > 300_000 {
                    crate::chart::parallel_decimate(x, y, &rel)
                } else {
                    minmax_decimate(x, y, &rel)
                };
                *cache = RunCache { key, runs };
            }
            cache
                .runs
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|(px, yv)| (plot.left as f64 + px, pane.fy(ya, *yv)))
                        .collect()
                })
                .collect()
        } else {
            let mut runs = Vec::new();
            let mut cur: Vec<PointF> = Vec::new();
            for (a, b) in x.iter().zip(y) {
                if !b.is_finite() || !a.is_finite() {
                    if !cur.is_empty() {
                        runs.push(std::mem::take(&mut cur));
                    }
                    continue;
                }
                cur.push((to_px(*a), pane.fy(ya, *b)));
            }
            if !cur.is_empty() {
                runs.push(cur);
            }
            runs
        };
        for run in runs.iter_mut() {
            match s.step {
                StepStyle::None => {}
                st => {
                    let src = std::mem::take(run);
                    for (k, p) in src.iter().enumerate() {
                        if k == 0 {
                            run.push(*p);
                            continue;
                        }
                        let q = src[k - 1];
                        match st {
                            StepStyle::Pre => {
                                run.push((q.0, p.1));
                                run.push(*p);
                            }
                            StepStyle::Post => {
                                run.push((p.0, q.1));
                                run.push(*p);
                            }
                            _ => {
                                let mid = (q.0 + p.0) / 2.0;
                                run.push((mid, q.1));
                                run.push((mid, p.1));
                                run.push(*p);
                            }
                        }
                    }
                }
            }
            if s.smooth != SmoothKind::None
                && run.len() >= 3
                && run.len() <= 20_000
                && s.step == StepStyle::None
            {
                let rev = run.first().map(|p| p.0) > run.last().map(|p| p.0);
                let mut pts = run.clone();
                if rev {
                    pts.reverse();
                }
                if pts.windows(2).all(|w| w[1].0 > w[0].0) {
                    let (px, py): (Vec<f64>, Vec<f64>) = pts.iter().cloned().unzip();
                    let tg = if s.smooth == SmoothKind::Monotone {
                        monotone_tangents(&px, &py)
                    } else {
                        catmull_tangents(&px, &py)
                    };
                    let mut out = hermite_points(&px, &py, &tg, 12);
                    if rev {
                        out.reverse();
                    }
                    *run = out;
                }
            }
        }
        runs
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_line_series(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        i: usize,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
        cell: bool,
    ) {
        let m = lay.m;
        let style = self.line_style_of(i, s);
        let runs = self.device_runs(pane, s, xa, ya, true);
        if style != LineStyle::None && s.kind == SeriesKind::Line {
            let st = Stroke {
                round_caps: s.line_width >= 2.0,
                ..Stroke::styled(color, s.line_width * m.s, style, m.s)
            };
            if cell {
                for r in &runs {
                    let pts: Vec<Point> = r
                        .iter()
                        .map(|p| Point::new(p.0.round() as i32, p.1.round() as i32))
                        .collect();
                    c.polyline(&pts, color, ccl::graphics::PenStyle::Solid);
                }
            } else {
                stroke_paths(c, &runs, &st);
            }
        } else if style != LineStyle::None
            && s.kind == SeriesKind::Point
            && s.line_style != LineStyle::Auto
        {
            let st = Stroke::styled(color, s.line_width * m.s, style, m.s);
            stroke_paths(c, &runs, &st);
        }
        let shape = self.marker_of(i, s);
        if shape == MarkerShape::None {
            return;
        }
        if cell {
            for r in &runs {
                for p in r {
                    c.text_out(
                        Point::new(p.0.round() as i32, p.1.round() as i32),
                        "*",
                        &Font::default(),
                        color,
                    );
                }
            }
            return;
        }
        let ax = pane.axis(xa).expect("axis");
        let vis = s.data.visible(ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
        let r0 = s.marker_size * m.s / 2.0;
        let lw = (1.5 * m.s).max(1.0);
        let (x, y) = (&s.data.x()[vis.clone()], &s.data.y()[vis.clone()]);
        let own = s.data.colors();
        let sizes = s.data.sizes();
        let cvals = s.data.cvals();
        let plot = pane.plot;
        // Occupancy: one marker per pixel cell (a dense scatter draws what shows).
        // Below 4000 points `thin` is off and the cell size is unused.
        let cellpx = if x.len() > 50_000 {
            (r0 * 0.8).round().max(1.0) as i32
        } else {
            1
        };
        let gw = (plot.width() / cellpx + 2).max(1) as usize;
        let gh = (plot.height() / cellpx + 2).max(1) as usize;
        let thin = sizes.is_empty() && x.len() > 4000;
        let mut occ = if thin {
            vec![0u64; (gw * gh).div_ceil(64)]
        } else {
            Vec::new()
        };
        // Color range for color-by-value.
        let (cmin, cmax) = cvals
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| {
                (a.0.min(*v), a.1.max(*v))
            });
        let (smin, smax) = sizes
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| {
                (a.0.min(*v), a.1.max(*v))
            });
        let mut batches: Vec<(Color, Vec<Vec<PointF>>)> = Vec::new();
        // Tiny filled markers are plain squares: dense scatters stay fast.
        let tiny = s.marker_filled
            && sizes.is_empty()
            && r0 <= 2.6
            && matches!(shape, MarkerShape::Circle | MarkerShape::Square);
        let mut small: Vec<(Color, Vec<Rect>)> = Vec::new();
        let batch_of = |col: Color, batches: &mut Vec<(Color, Vec<Vec<PointF>>)>| -> usize {
            match batches.iter().position(|b| b.0 == col) {
                Some(k) => k,
                None => {
                    batches.push((col, Vec::new()));
                    batches.len() - 1
                }
            }
        };
        let mut drawn = 0usize;
        for k in 0..x.len() {
            let (xv, yv) = (x[k], y[k]);
            if !xv.is_finite() || !yv.is_finite() {
                continue;
            }
            let px = pane.fx(xa, xv);
            let py = pane.fy(ya, yv);
            if px < plot.left as f64 - r0
                || px > plot.right as f64 + r0
                || py < plot.top as f64 - r0
                || py > plot.bottom as f64 + r0
            {
                continue;
            }
            if thin {
                let gx = ((px - plot.left as f64) / cellpx as f64).max(0.0) as usize;
                let gy = ((py - plot.top as f64) / cellpx as f64).max(0.0) as usize;
                let bit = gy.min(gh - 1) * gw + gx.min(gw - 1);
                if occ[bit / 64] >> (bit % 64) & 1 == 1 {
                    continue;
                }
                occ[bit / 64] |= 1 << (bit % 64);
            }
            let r = if !sizes.is_empty() && smax > smin && sizes[vis.start + k].is_finite() {
                let t = ((sizes[vis.start + k] - smin) / (smax - smin))
                    .clamp(0.0, 1.0)
                    .sqrt();
                (s.max_bubble * m.s / 2.0 * (0.15 + 0.85 * t)).max(1.5)
            } else {
                r0
            };
            let col = if !cvals.is_empty() && cmax > cmin && cvals[vis.start + k].is_finite() {
                // 32 steps of the map: a few batches.
                let t = ((cvals[vis.start + k] - cmin) / (cmax - cmin) * 31.0).round() / 31.0;
                colormap(s.color_map, t)
            } else if let Some(Some(cc)) = own.get(vis.start + k) {
                *cc
            } else {
                color
            };
            if tiny {
                let d = (r0 * 2.0).round().max(1.0) as i32;
                let rect = Rect::bounds(px.round() as i32 - d / 2, py.round() as i32 - d / 2, d, d);
                match small.iter_mut().find(|e| e.0 == col) {
                    Some(e) => e.1.push(rect),
                    None => small.push((col, vec![rect])),
                }
            } else {
                let b = batch_of(col, &mut batches);
                batches[b]
                    .1
                    .extend(marker_contours(shape, px, py, r, lw, s.marker_filled));
            }
            drawn += 1;
            if drawn > 600_000 {
                break;
            }
        }
        for (col, polys) in batches {
            for chunk in polys.chunks(4000) {
                c.fill_path(chunk, col, FillRule::NonZero);
            }
        }
        for (col, rects) in small {
            for r in rects {
                c.fill_rect(r, col);
            }
        }
        let _ = look;
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_error_bars(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
    ) {
        let (xe, ye) = (s.data.xerr(), s.data.yerr());
        if xe.is_empty() && ye.is_empty() {
            return;
        }
        let m = lay.m;
        let ax = pane.axis(xa).expect("axis");
        let vis = s.data.visible(ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
        let thick = (1.4 * m.s).round().max(1.0) as i32;
        let cap = (s.cap_size * m.s / 2.0).round() as i32;
        let plot = pane.plot;
        let step = (vis.len() / 20_000).max(1);
        for k in vis.clone().step_by(step) {
            let (x, y) = (s.data.x()[k], s.data.y()[k]);
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let (px, py) = (pane.fx(xa, x), pane.fy(ya, y));
            if let Some((lo, hi)) = ye.get(k)
                && (*lo != 0.0 || *hi != 0.0)
            {
                let (a, b) = (pane.fy(ya, y - lo.abs()), pane.fy(ya, y + hi.abs()));
                if a.is_finite() && b.is_finite() {
                    vrule(
                        c,
                        px,
                        b.round() as i32,
                        a.round() as i32 + thick,
                        thick,
                        color,
                    );
                    if cap > 0 {
                        hrule(
                            c,
                            px.round() as i32 - cap,
                            px.round() as i32 + cap + 1,
                            a,
                            thick,
                            color,
                        );
                        hrule(
                            c,
                            px.round() as i32 - cap,
                            px.round() as i32 + cap + 1,
                            b,
                            thick,
                            color,
                        );
                    }
                }
            }
            if let Some((lo, hi)) = xe.get(k)
                && (*lo != 0.0 || *hi != 0.0)
            {
                let (a, b) = (pane.fx(xa, x - lo.abs()), pane.fx(xa, x + hi.abs()));
                if a.is_finite() && b.is_finite() {
                    hrule(
                        c,
                        a.round() as i32,
                        b.round() as i32 + thick,
                        py,
                        thick,
                        color,
                    );
                    if cap > 0 {
                        vrule(
                            c,
                            a,
                            py.round() as i32 - cap,
                            py.round() as i32 + cap + 1,
                            thick,
                            color,
                        );
                        vrule(
                            c,
                            b,
                            py.round() as i32 - cap,
                            py.round() as i32 + cap + 1,
                            thick,
                            color,
                        );
                    }
                }
            }
        }
        let _ = plot;
        if s.kind == SeriesKind::ErrorBar {
            let shape = if s.marker == MarkerShape::Auto {
                MarkerShape::None
            } else {
                s.marker
            };
            if shape != MarkerShape::None {
                let pts: Vec<PointF> = vis
                    .clone()
                    .step_by(step)
                    .filter(|k| s.data.y()[*k].is_finite())
                    .map(|k| (pane.fx(xa, s.data.x()[k]), pane.fy(ya, s.data.y()[k])))
                    .collect();
                draw_markers(
                    c,
                    shape,
                    &pts,
                    s.marker_size * m.s / 2.0,
                    (1.5 * m.s).max(1.0),
                    s.marker_filled,
                    color,
                );
            }
        }
    }

    fn fill_color(&self, s: &ChartSeries, look: &Look, color: Color, default_alpha: f64) -> Color {
        if look.high_contrast {
            return color;
        }
        let a = if s.fill_alpha > 0 {
            s.fill_alpha as f64 / 100.0
        } else {
            default_alpha
        };
        over(color, look.back, a)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_area(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        i: usize,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
        stack: Option<&Stack>,
    ) {
        let m = lay.m;
        let ax = pane.axis(xa).expect("axis");
        let vis = s.data.visible(ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
        let fill = self.fill_color(s, look, color, if stack.is_some() { 0.75 } else { 0.30 });
        let base_y = |k: usize| match stack {
            Some(st) => pane.fy(ya, st.base[k]),
            None => pane.fy(
                ya,
                s.baseline.clamp(
                    pane.axis(ya).map_or(0.0, |a| a.t.lo.min(a.t.hi)),
                    pane.axis(ya).map_or(1.0, |a| a.t.lo.max(a.t.hi)),
                ),
            ),
        };
        let top_y = |k: usize| match stack {
            Some(st) => pane.fy(ya, st.top[k]),
            None => pane.fy(ya, s.data.y()[k]),
        };
        // Runs of finite values.
        let mut k = vis.start;
        let mut tops: Vec<PointF> = Vec::new();
        let mut bots: Vec<PointF> = Vec::new();
        let step = (vis.len() / (pane.plot.width().max(1) as usize * 3)).max(1);
        let flush = |c: &mut dyn Canvas, tops: &mut Vec<PointF>, bots: &mut Vec<PointF>| {
            if tops.len() >= 2 {
                let mut poly = tops.clone();
                poly.extend(bots.iter().rev());
                fill_poly(c, &poly, fill);
            }
            tops.clear();
            bots.clear();
        };
        while k < vis.end {
            let (x, y) = (s.data.x()[k], s.data.y()[k]);
            if x.is_finite() && y.is_finite() {
                let px = pane.fx(xa, x);
                tops.push((px, top_y(k)));
                bots.push((px, base_y(k)));
            } else {
                flush(c, &mut tops, &mut bots);
            }
            k += step;
        }
        flush(c, &mut tops, &mut bots);
        // The line along the top.
        let outline = if stack.is_some() {
            let pts: Vec<PointF> = (vis.start..vis.end)
                .step_by(step)
                .filter(|k| s.data.x()[*k].is_finite())
                .map(|k| (pane.fx(xa, s.data.x()[k]), top_y(k)))
                .collect();
            vec![pts]
        } else {
            self.device_runs(pane, s, xa, ya, true)
        };
        let st = Stroke::styled(
            color,
            s.line_width.min(2.0) * m.s,
            self.line_style_of(i, s),
            m.s,
        );
        stroke_paths(c, &outline, &st);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_band(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
    ) {
        let m = lay.m;
        let y2 = s.data.y2();
        if y2.is_empty() {
            return;
        }
        let ax = pane.axis(xa).expect("axis");
        let vis = s.data.visible(ax.t.lo.min(ax.t.hi), ax.t.lo.max(ax.t.hi));
        let cols = pane.plot.width().max(1) as usize;
        let step = (vis.len() / (cols * 2)).max(1);
        let fill = self.fill_color(s, look, color, 0.28);
        let (mut up, mut lo): (Vec<PointF>, Vec<PointF>) = (Vec::new(), Vec::new());
        let flush = |c: &mut dyn Canvas, up: &mut Vec<PointF>, lo: &mut Vec<PointF>| {
            if up.len() >= 2 {
                let mut poly = up.clone();
                poly.extend(lo.iter().rev());
                fill_poly(c, &poly, fill);
            }
            up.clear();
            lo.clear();
        };
        let mut k = vis.start;
        while k < vis.end {
            let (x, a, b) = (s.data.x()[k], s.data.y()[k], y2[k]);
            if x.is_finite() && a.is_finite() && b.is_finite() {
                // Reduced to the column: the envelope of the rows it skips.
                let end = (k + step).min(vis.end);
                let (mut hi_v, mut lo_v) = (a.max(b), a.min(b));
                for (&p, &q) in s.data.y()[k..end].iter().zip(&y2[k..end]) {
                    if p.is_finite() && q.is_finite() {
                        hi_v = hi_v.max(p.max(q));
                        lo_v = lo_v.min(p.min(q));
                    }
                }
                let px = pane.fx(xa, x);
                up.push((px, pane.fy(ya, hi_v)));
                lo.push((px, pane.fy(ya, lo_v)));
            } else {
                flush(c, &mut up, &mut lo);
            }
            k += step;
        }
        flush(c, &mut up, &mut lo);
        // Thin edges.
        if s.line_style != LineStyle::None && s.line_width > 0.0 {
            let st = Stroke::solid(color, (s.line_width * 0.5).max(0.8) * m.s);
            let top: Vec<PointF> = (vis.start..vis.end)
                .step_by(step)
                .filter(|k| s.data.x()[*k].is_finite() && s.data.y()[*k].is_finite())
                .map(|k| (pane.fx(xa, s.data.x()[k]), pane.fy(ya, s.data.y()[k])))
                .collect();
            let bot: Vec<PointF> = (vis.start..vis.end)
                .step_by(step)
                .filter(|k| s.data.x()[*k].is_finite() && y2[*k].is_finite())
                .map(|k| (pane.fx(xa, s.data.x()[k]), pane.fy(ya, y2[k])))
                .collect();
            stroke_paths(c, &[top, bot], &st);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_bars(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
        stack: Option<&Stack>,
        slot: Option<Slot>,
        cell: bool,
    ) {
        let m = lay.m;
        let plot = pane.plot;
        let ia = if s.horizontal { ya } else { xa };
        let Some(iax) = pane.axis(ia) else { return };
        let vis = s
            .data
            .visible(iax.t.lo.min(iax.t.hi), iax.t.lo.max(iax.t.hi));
        let slot_n = slot.map_or(1, |s| s.of);
        let bw = if s.horizontal {
            plot.height()
        } else {
            plot.width()
        } as f64
            / (iax.t.hi - iax.t.lo).abs().max(1e-12)
            * s.bar_width.clamp(0.05, 1.0)
            / slot_n as f64;
        let gap = if bw > 5.0 && !cell { m.px(1.0) } else { 0 };
        let _ = look;
        for k in vis {
            let Some(r) = self.bar_rect(pane, s, slot, stack, k, gap) else {
                continue;
            };
            if r.right < plot.left - 1
                || r.left > plot.right + 1
                || r.bottom < plot.top - 1
                || r.top > plot.bottom + 1
            {
                continue;
            }
            let own = s.data.colors().get(k).copied().flatten().unwrap_or(color);
            c.fill_rect(r, own);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_histogram(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        pane: &PaneBox,
        look: &Look,
        s: &ChartSeries,
        color: Color,
        xa: AxisId,
        ya: AxisId,
    ) {
        let m = lay.m;
        let (edges, heights) = self.hist_of(s);
        let fill = self.fill_color(s, look, color, 0.65);
        let edge = if look.high_contrast { look.text } else { color };
        let base = pane.fy(ya, 0.0);
        for (k, h) in heights.iter().enumerate() {
            let (x0, x1) = (pane.fx(xa, edges[k]), pane.fx(xa, edges[k + 1]));
            let top = pane.fy(ya, *h);
            let r = Rect::new(
                x0.round() as i32,
                top.round().min(base.round()) as i32,
                (x1.round() as i32).max(x0.round() as i32 + 1),
                (base.round() as i32).max(top.round() as i32 + 1),
            );
            c.fill_rect(r, fill);
            let t = m.px(1.0).max(1);
            c.fill_rect(Rect::new(r.left, r.top, r.right, r.top + t), edge);
            c.fill_rect(Rect::new(r.left, r.top, r.left + t, r.bottom), edge);
            c.fill_rect(Rect::new(r.right - t, r.top, r.right, r.bottom), edge);
        }
    }

    // -----------------------------------------------------------------
    // Annotations
    // -----------------------------------------------------------------

    fn paint_annotations(
        &self,
        c: &mut dyn Canvas,
        pane: &PaneBox,
        look: &Look,
        f: &Font,
        behind: bool,
    ) {
        let m = Metrics { s: 1.0, fs: 1.0 };
        let _ = m;
        let plot = pane.plot;
        for (i, a) in self.annotations.iter().enumerate() {
            // Bands and filled shapes lie under the series (there is no alpha to see through them).
            let fills = matches!(a.kind, AnnotationKind::HSpan | AnnotationKind::VSpan)
                || (matches!(a.kind, AnnotationKind::Rect | AnnotationKind::Ellipse)
                    && a.fill_alpha > 0);
            if !a.visible
                || (a.behind || fills) != behind
                || (a.pane.max(0) as usize).min(self.pane_count() - 1) != pane.index
            {
                continue;
            }
            let xa = if a.x_axis == XAxisId::Top {
                AxisId::Top
            } else {
                AxisId::Bottom
            };
            let ya = if a.y_axis == YAxisId::Right {
                AxisId::Right
            } else {
                AxisId::Left
            };
            let Some((x1, y1, x2, y2)) = self.annotation_pixels(pane, a, xa, ya) else {
                continue;
            };
            let color = if a.color == Color::DEFAULT {
                series_color(self.palette, i + 3, look.dark)
            } else {
                a.color
            };
            let st = Stroke::styled(
                color,
                a.line_width * pane_scale(pane),
                a.line_style,
                pane_scale(pane),
            );
            let fill = |alpha_default: f64| {
                over(
                    color,
                    look.back,
                    if a.fill_alpha > 0 {
                        a.fill_alpha as f64 / 100.0
                    } else {
                        alpha_default
                    },
                )
            };
            match a.kind {
                AnnotationKind::HLine => stroke_path(
                    c,
                    &[(plot.left as f64, y1), (plot.right as f64, y1)],
                    &st,
                    false,
                ),
                AnnotationKind::VLine => stroke_path(
                    c,
                    &[(x1, plot.top as f64), (x1, plot.bottom as f64)],
                    &st,
                    false,
                ),
                AnnotationKind::HSpan => c.fill_rect(
                    Rect::new(
                        plot.left,
                        y1.min(y2).round() as i32,
                        plot.right,
                        (y1.max(y2).round() as i32).max(y1.min(y2).round() as i32 + 1),
                    ),
                    fill(0.18),
                ),
                AnnotationKind::VSpan => c.fill_rect(
                    Rect::new(
                        x1.min(x2).round() as i32,
                        plot.top,
                        (x1.max(x2).round() as i32).max(x1.min(x2).round() as i32 + 1),
                        plot.bottom,
                    ),
                    fill(0.18),
                ),
                AnnotationKind::Line => stroke_path(c, &[(x1, y1), (x2, y2)], &st, false),
                AnnotationKind::Arrow => {
                    stroke_path(c, &[(x1, y1), (x2, y2)], &st, false);
                    let ang = (y2 - y1).atan2(x2 - x1);
                    let len = (a.line_width * 4.0).max(9.0);
                    let wing = |d: f64| (x2 - len * (ang + d).cos(), y2 - len * (ang + d).sin());
                    fill_poly(c, &[(x2, y2), wing(0.42), wing(-0.42)], color);
                }
                AnnotationKind::Rect => {
                    let r = Rect::new(
                        x1.min(x2).round() as i32,
                        y1.min(y2).round() as i32,
                        x1.max(x2).round() as i32,
                        y1.max(y2).round() as i32,
                    );
                    if a.fill_alpha > 0 {
                        c.fill_rect(r, fill(0.2));
                    }
                    stroke_path(
                        c,
                        &[
                            (r.left as f64, r.top as f64),
                            (r.right as f64, r.top as f64),
                            (r.right as f64, r.bottom as f64),
                            (r.left as f64, r.bottom as f64),
                        ],
                        &st,
                        true,
                    );
                }
                AnnotationKind::Ellipse => {
                    let (cx, cy, rx, ry) = (
                        (x1 + x2) / 2.0,
                        (y1 + y2) / 2.0,
                        (x2 - x1).abs() / 2.0,
                        (y2 - y1).abs() / 2.0,
                    );
                    let pts: Vec<PointF> = (0..64)
                        .map(|k| {
                            (
                                cx + rx * (k as f64 / 64.0 * std::f64::consts::TAU).cos(),
                                cy + ry * (k as f64 / 64.0 * std::f64::consts::TAU).sin(),
                            )
                        })
                        .collect();
                    if a.fill_alpha > 0 {
                        fill_poly(c, &pts, fill(0.2));
                    }
                    stroke_path(c, &pts, &st, true);
                }
                AnnotationKind::Text => {
                    let th = c.text_height(f);
                    let tw = c.text_width(&a.text, f);
                    let (px, py) = (x1.round() as i32, y1.round() as i32);
                    let _ = tw;
                    c.text_out(
                        Point::new(px, py - th / 2),
                        &a.text,
                        f,
                        if a.color == Color::DEFAULT {
                            look.text
                        } else {
                            color
                        },
                    );
                }
            }
            if matches!(
                a.kind,
                AnnotationKind::HLine
                    | AnnotationKind::VLine
                    | AnnotationKind::HSpan
                    | AnnotationKind::VSpan
                    | AnnotationKind::Line
                    | AnnotationKind::Arrow
                    | AnnotationKind::Rect
                    | AnnotationKind::Ellipse
            ) && !a.text.is_empty()
            {
                let th = c.text_height(f);
                let (tx, ty) = match a.kind {
                    AnnotationKind::HLine | AnnotationKind::HSpan => {
                        (plot.left as f64 + 4.0, y1.min(y2) - th as f64 - 1.0)
                    }
                    AnnotationKind::VLine | AnnotationKind::VSpan => {
                        (x1.min(x2) + 4.0, plot.top as f64 + 2.0)
                    }
                    _ => (x2 + 4.0, y2 - th as f64 / 2.0),
                };
                c.text_out(
                    Point::new(tx.round() as i32, ty.round() as i32),
                    &a.text,
                    f,
                    color,
                );
            }
        }
    }

    /// An annotation's coordinates in pixels.
    pub fn annotation_pixels(
        &self,
        pane: &PaneBox,
        a: &ChartAnnotation,
        xa: AxisId,
        ya: AxisId,
    ) -> Option<(f64, f64, f64, f64)> {
        let p = pane.plot;
        Some(match a.anchor {
            AnnotationAnchor::Data => {
                pane.axis(xa)?;
                pane.axis(ya)?;
                (
                    pane.fx(xa, a.x1),
                    pane.fy(ya, a.y1),
                    pane.fx(xa, a.x2),
                    pane.fy(ya, a.y2),
                )
            }
            AnnotationAnchor::Fraction => {
                let fx = |v: f64| p.left as f64 + v * p.width() as f64;
                let fy = |v: f64| p.top as f64 + v * p.height() as f64;
                (fx(a.x1), fy(a.y1), fx(a.x2), fy(a.y2))
            }
            AnnotationAnchor::Pixel => (
                p.left as f64 + a.x1,
                p.top as f64 + a.y1,
                p.left as f64 + a.x2,
                p.top as f64 + a.y2,
            ),
        })
    }

    // -----------------------------------------------------------------
    // Pies
    // -----------------------------------------------------------------

    fn paint_pies(
        &self,
        c: &mut dyn Canvas,
        pane: &PaneBox,
        look: &Look,
        f: &Font,
        th: i32,
        cell: bool,
    ) {
        let plot = pane.plot;
        let pies: Vec<usize> = self
            .series
            .iter()
            .enumerate()
            .filter(|(_, s)| s.active && s.kind == SeriesKind::Pie && self.pane_of(s) == pane.index)
            .map(|(i, _)| i)
            .collect();
        for (k, si) in pies.iter().enumerate() {
            let Some(s) = self.series.get(*si) else {
                continue;
            };
            let pts = s.points();
            let total: f64 = pts.iter().map(|p| p.y.max(0.0)).sum();
            if total <= 0.0 {
                continue;
            }
            let cw = plot.width() / pies.len() as i32;
            let area = Rect::new(
                plot.left + k as i32 * cw,
                plot.top,
                plot.left + (k as i32 + 1) * cw,
                plot.bottom,
            );
            let d = area.width().min(area.height()) - 8;
            let (cx, cy) = (area.left + area.width() / 2, area.top + area.height() / 2);
            let mut a0 = -std::f64::consts::FRAC_PI_2;
            for (i, p) in pts.iter().enumerate() {
                let a1 = a0 + p.y.max(0.0) / total * std::f64::consts::TAU;
                let color = p.color.unwrap_or(series_color(self.palette, i, look.dark));
                // The slice in pixel-edge coordinates, about a point per
                // pixel of its arc: canvases that smooth edges draw it
                // round at any scale.
                let n = ((a1 - a0) * d as f64 / 2.0).ceil().max(2.0) as usize;
                let (fx, fy, fr) = (cx as f64 + 0.5, cy as f64 + 0.5, d as f64 / 2.0);
                // Each slice reaches a pixel back under the one before (and
                // the last over the first), so no seam of background shows
                // between smoothed edges.
                let over = 1.0 / fr.max(1.0);
                let s0 = if i > 0 && a1 > a0 { a0 - over } else { a0 };
                let s1 = if i + 1 == pts.len() && i > 0 && a1 > a0 {
                    a1 + over
                } else {
                    a1
                };
                let hole = s.donut.clamp(0.0, 0.95) * fr;
                let mut poly: Vec<PointF> = Vec::new();
                if hole <= 0.0 {
                    poly.push((fx, fy));
                }
                for j in 0..=n {
                    let a = s0 + (s1 - s0) * j as f64 / n as f64;
                    poly.push((fx + a.cos() * fr, fy + a.sin() * fr));
                }
                if hole > 0.0 {
                    for j in (0..=n).rev() {
                        let a = s0 + (s1 - s0) * j as f64 / n as f64;
                        poly.push((fx + a.cos() * hole, fy + a.sin() * hole));
                    }
                }
                if cell {
                    let mid = (a0 + a1) / 2.0;
                    c.text_out(
                        Point::new(
                            cx + (mid.cos() * d as f64 / 3.0) as i32,
                            cy + (mid.sin() * d as f64 / 3.0) as i32,
                        ),
                        &format!("{}", i + 1),
                        f,
                        color,
                    );
                } else {
                    c.fill_path(&[poly], color, FillRule::NonZero);
                }
                if s.show_marks {
                    let mid = (a0 + a1) / 2.0;
                    let t = if p.label.is_empty() {
                        crate::scale::tick_text(p.y)
                    } else {
                        p.label.clone()
                    };
                    let q = Point::new(
                        cx + (mid.cos() * d as f64 * 0.62) as i32,
                        cy + (mid.sin() * d as f64 * 0.62) as i32,
                    );
                    c.text_out(
                        Point::new(q.x - c.text_width(&t, f) / 2, q.y - th / 2),
                        &t,
                        f,
                        look.text,
                    );
                }
                a0 = a1;
            }
        }
    }

    // -----------------------------------------------------------------
    // Legend
    // -----------------------------------------------------------------

    fn paint_legend(
        &self,
        c: &mut dyn Canvas,
        lay: &Layout,
        look: &Look,
        f: &Font,
        th: i32,
        cell: bool,
    ) {
        let Some(lb) = &lay.legend else { return };
        let m = lay.m;
        if lb.inside && !cell {
            c.fill_rect(lb.rect, over(look.back, look.back, 1.0));
            c.frame_rect(lb.rect, look.grid);
        }
        for e in &lb.entries {
            let r = e.rect;
            let (sw_w, sw_h) = (
                if cell { 1 } else { m.px(18.0) },
                if cell { 1 } else { m.px(10.0) },
            );
            let cy = r.top + r.height() / 2;
            let color = if e.active { e.color } else { look.dim };
            if cell {
                c.text_out(Point::new(r.left, r.top), "#", f, color);
            } else if let Some(i) = e.series.and_then(|i| self.series.get(i).map(|s| (i, s))) {
                let (i, s) = i;
                match s.kind {
                    SeriesKind::Bar
                    | SeriesKind::Histogram
                    | SeriesKind::Area
                    | SeriesKind::Band => {
                        let fill = if s.kind == SeriesKind::Bar || !e.active {
                            color
                        } else {
                            self.fill_color(
                                s,
                                look,
                                color,
                                if s.kind == SeriesKind::Area {
                                    0.55
                                } else {
                                    0.5
                                },
                            )
                        };
                        c.fill_rect(Rect::bounds(r.left, cy - sw_h / 2, sw_w, sw_h), fill);
                        if s.kind != SeriesKind::Bar {
                            hrule(
                                c,
                                r.left,
                                r.left + sw_w,
                                (cy - sw_h / 2) as f64 + 0.5,
                                m.px(1.0).max(1),
                                color,
                            );
                        }
                    }
                    SeriesKind::Pie => {
                        c.fill_rect(Rect::bounds(r.left, cy - sw_h / 2, sw_w, sw_h), color)
                    }
                    _ => {
                        let style = self.line_style_of(i, s);
                        if style != LineStyle::None && s.kind != SeriesKind::ErrorBar {
                            let st =
                                Stroke::styled(color, (s.line_width.min(3.0)) * m.s, style, m.s);
                            stroke_path(
                                c,
                                &[
                                    (r.left as f64, cy as f64),
                                    ((r.left + sw_w) as f64, cy as f64),
                                ],
                                &st,
                                false,
                            );
                        }
                        let shape = self.marker_of(i, s);
                        if shape != MarkerShape::None {
                            draw_markers(
                                c,
                                shape,
                                &[((r.left + sw_w / 2) as f64, cy as f64)],
                                (s.marker_size.min(9.0)) * m.s / 2.0,
                                (1.5 * m.s).max(1.0),
                                s.marker_filled,
                                color,
                            );
                        } else if style == LineStyle::None {
                            c.fill_rect(
                                Rect::bounds(
                                    r.left + sw_w / 2 - sw_h / 2,
                                    cy - sw_h / 2,
                                    sw_h,
                                    sw_h,
                                ),
                                color,
                            );
                        }
                    }
                }
            } else {
                c.fill_rect(Rect::bounds(r.left, cy - sw_h / 2, sw_w, sw_h), color);
            }
            let tx = r.left + if cell { 2 } else { sw_w + m.px(6.0) };
            let ty = cy - th / 2;
            c.text_out(
                Point::new(tx, ty),
                &e.text,
                f,
                if e.active { look.text } else { look.dim },
            );
            if !e.active && !cell {
                let tw = c.text_width(&e.text, f);
                hrule(c, tx, tx + tw, cy as f64, m.px(1.0).max(1), look.dim);
            }
        }
    }

    // -----------------------------------------------------------------
    // Interactive overlay
    // -----------------------------------------------------------------

    fn paint_overlay(&self, c: &mut dyn Canvas, lay: &Layout, look: &Look, f: &Font, th: i32) {
        let m = lay.m;
        // Selected points.
        if !self.selection.is_empty() {
            let mut pts: Vec<PointF> = Vec::new();
            for (si, k) in self.selection.iter().take(5000) {
                if let Some(pp) = self.point_pixels(lay, *si, *k) {
                    pts.push((pp.0, pp.1));
                }
            }
            draw_markers(
                c,
                MarkerShape::Circle,
                &pts,
                5.5 * m.s,
                2.0 * m.s,
                false,
                look.accent,
            );
        }
        // Zoom or selection rectangle.
        if let Some(d) = &self.drag
            && let Some((a, b, kind)) = d.rect()
        {
            let r = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
            let tint = over(look.accent, look.back, 0.14);
            // Only the border and corners are drawn over what is there (no alpha on this canvas).
            let _ = tint;
            c.frame_rect(r, look.accent);
            let _ = kind;
        }
        // Crosshair.
        if self.crosshair
            && let Some(mp) = self.mouse
            && let Some(pane) = lay.pane_at(mp)
        {
            // Snapped to the nearest point when one is near, with its values.
            let snap = self
                .pick(lay, mp, 30.0 * m.s)
                .and_then(|h| self.point_pixels(lay, h.series, h.index).map(|p| (h, p)));
            let (cx, cy) = snap.map_or((mp.x, mp.y), |(_, p)| {
                (p.0.round() as i32, p.1.round() as i32)
            });
            dashed_h(c, pane.plot.left, pane.plot.right, cy, look.dim, 3, 3);
            dashed_v(c, cx, pane.plot.top, pane.plot.bottom, look.dim, 3, 3);
            if let Some((h, p)) = snap {
                draw_markers(
                    c,
                    MarkerShape::Circle,
                    &[(p.0, p.1)],
                    5.0 * m.s,
                    1.8 * m.s,
                    false,
                    look.text,
                );
                let text = self.hint_text(lay, h);
                let tw = c.text_width(&text, f) + m.px(8.0);
                let x = (cx + m.px(10.0)).min(lay.w - tw - 2).max(0);
                let r = Rect::bounds(x, (cy - th - m.px(10.0)).max(0), tw, th + m.px(4.0));
                c.fill_rect(r, look.hint_back);
                c.frame_rect(r, look.hint_edge);
                c.text_out(
                    Point::new(r.left + m.px(4.0), r.top + m.px(2.0)),
                    &text,
                    f,
                    look.text,
                );
            }
        }
        // Data cursors.
        let mut readouts: Vec<String> = Vec::new();
        let mut values: Vec<(f64, f64)> = Vec::new();
        for (n, cur) in self.cursors.iter().enumerate() {
            let Some((si, k)) = *cur else { continue };
            let (Some(pp), Some(s)) = (self.point_pixels(lay, si, k), self.series.get(si)) else {
                continue;
            };
            let pane = &lay.panes[self.pane_of(s)];
            let col = look.accent;
            dashed_v(
                c,
                pp.0.round() as i32,
                pane.plot.top,
                pane.plot.bottom,
                col,
                4,
                3,
            );
            draw_markers(
                c,
                MarkerShape::Circle,
                &[(pp.0, pp.1)],
                4.5 * m.s,
                2.0 * m.s,
                false,
                col,
            );
            let name = if n == 0 { "A" } else { "B" };
            c.text_out(
                Point::new(pp.0.round() as i32 + 4, pane.plot.top + 2),
                name,
                f,
                col,
            );
            let (xa, ya) = Self::axes_of(s);
            let (x, y) = (s.data.x()[k], s.data.y()[k]);
            readouts.push(format!(
                "{name}: {}, {}",
                self.axis_cfg(pane.index, xa).mark(x),
                self.axis_cfg(pane.index, ya).mark(y)
            ));
            values.push((x, y));
        }
        if values.len() == 2 {
            let (dx, dy) = (values[1].0 - values[0].0, values[1].1 - values[0].1);
            let mut t = format!(
                "\u{394}x = {}, \u{394}y = {}",
                crate::scale::format_number(
                    crate::scale::sig_round(dx, 6),
                    self.bottom_axis.number_format,
                    0.0
                ),
                crate::scale::format_number(
                    crate::scale::sig_round(dy, 6),
                    self.left_axis.number_format,
                    0.0
                )
            );
            if dx != 0.0 {
                t.push_str(&format!(
                    ", slope {}",
                    crate::scale::format_number(
                        crate::scale::sig_round(dy / dx, 5),
                        crate::scale::NumberFormat::Auto,
                        0.0
                    )
                ));
            }
            readouts.push(t);
        }
        if !readouts.is_empty() {
            let plot = lay.panes[0].plot;
            let tw = readouts
                .iter()
                .map(|t| c.text_width(t, f))
                .max()
                .unwrap_or(0)
                + m.px(10.0);
            let r = Rect::bounds(
                plot.left + m.px(8.0),
                plot.top + m.px(8.0) + th,
                tw,
                readouts.len() as i32 * (th + 2) + m.px(6.0),
            );
            c.fill_rect(r, look.hint_back);
            c.frame_rect(r, look.hint_edge);
            for (i, t) in readouts.iter().enumerate() {
                c.text_out(
                    Point::new(r.left + m.px(5.0), r.top + m.px(3.0) + i as i32 * (th + 2)),
                    t,
                    f,
                    look.text,
                );
            }
        }
        // The keyboard cursor.
        if let Some((si, k)) = self.kb
            && self.focused
            && let Some(pp) = self.point_pixels(lay, si, k)
        {
            draw_markers(
                c,
                MarkerShape::Square,
                &[(pp.0, pp.1)],
                6.0 * m.s,
                2.0 * m.s,
                false,
                look.text,
            );
        }
        // The tooltip.
        if let Some((at, text)) = &self.hint {
            let lines: Vec<&str> = text.lines().collect();
            let tw = lines.iter().map(|l| c.text_width(l, f)).max().unwrap_or(0) + m.px(8.0);
            let hh = lines.len() as i32 * th + m.px(4.0);
            let x = (at.x + m.px(12.0)).min(lay.w - tw - 2).max(0);
            let y = (at.y - hh - m.px(8.0)).max(0);
            let r = Rect::bounds(x, y, tw, hh);
            c.fill_rect(r, look.hint_back);
            c.frame_rect(r, look.hint_edge);
            for (i, l) in lines.iter().enumerate() {
                c.text_out(
                    Point::new(r.left + m.px(4.0), r.top + m.px(2.0) + i as i32 * th),
                    l,
                    f,
                    look.text,
                );
            }
        }
    }

    /// The pixel of row `k` of series `si`.
    pub(crate) fn point_pixels(&self, lay: &Layout, si: usize, k: usize) -> Option<(f64, f64)> {
        let s = self.series.get(si)?;
        let pane = lay.panes.get(self.pane_of(s))?;
        let (xa, ya) = Self::axes_of(s);
        let (x, y) = (*s.data.x().get(k)?, *s.data.y().get(k)?);
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        pane.axis(xa)?;
        pane.axis(ya)?;
        if s.horizontal && s.kind == SeriesKind::Bar {
            return Some((pane.fx(xa, y), pane.fy(ya, x)));
        }
        Some((pane.fx(xa, x), pane.fy(ya, y)))
    }
}

/// The transform of an axis box (tests).
pub fn axis_transform(lay: &Layout, pane: usize, id: AxisId) -> Option<Transform> {
    lay.panes.get(pane)?.axis(id).map(|a| a.t)
}

/// The geometry scale a pane was laid out with is not kept per pane; annotations use one pixel per unit.
fn pane_scale(_pane: &PaneBox) -> f64 {
    1.0
}
