//! `Sparkline`: a word-sized chart of a list of numbers (a line, an area,
//! bars or wins and losses) with markers on the first, last, lowest and
//! highest points.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::graphics::{Canvas, PenStyle, PointF, TextMetrics};
use crate::messages::*;
use crate::types::*;

use super::draw;

crate::ccl_enum! {
    /// `TSparklineKind`.
    pub enum SparklineKind {
        Line => "skLine",
        Area => "skArea",
        Bar => "skBar",
        WinLoss => "skWinLoss",
    }
}

/// What the designer shows until the sparkline has values.
pub const SAMPLE_VALUES: [f64; 14] = [
    12.0, 14.0, 13.0, 17.0, 15.0, 18.0, 16.0, 21.0, 19.0, 23.0, 20.0, 24.0, 26.0, 25.0,
];

/// How a sparkline looks: what `Sparkline` and the sparkline of a
/// `KpiCard` share.
#[derive(Clone, Debug, PartialEq)]
pub struct SparkStyle {
    pub kind: SparklineKind,
    /// `clDefault`: the first data color.
    pub line_color: Color,
    /// `clDefault`: the line color, faint.
    pub fill_color: Color,
    /// Bars and losses below zero; `clDefault`: the critical color.
    pub negative_color: Color,
    pub line_width: i32,
    pub show_first_marker: bool,
    pub show_last_marker: bool,
    pub show_min_marker: bool,
    pub show_max_marker: bool,
    pub show_reference_line: bool,
    pub reference_value: f64,
    /// `false`: `min`..`max` is the vertical range.
    pub auto_range: bool,
    pub min: f64,
    pub max: f64,
}

impl Default for SparkStyle {
    fn default() -> Self {
        SparkStyle {
            kind: SparklineKind::Line,
            line_color: Color::DEFAULT,
            fill_color: Color::DEFAULT,
            negative_color: Color::DEFAULT,
            line_width: 2,
            show_first_marker: false,
            show_last_marker: true,
            show_min_marker: false,
            show_max_marker: false,
            show_reference_line: false,
            reference_value: 0.0,
            auto_range: true,
            min: 0.0,
            max: 100.0,
        }
    }
}

/// The marker radius (logical pixels).
const MARKER: f64 = 3.0;

impl SparkStyle {
    fn line(&self) -> Color {
        if crate::visuals::hc() {
            return Color::WINDOW_TEXT;
        }
        if self.line_color == Color::DEFAULT {
            super::data_color(0)
        } else {
            self.line_color
        }
    }
    fn negative(&self) -> Color {
        if crate::visuals::hc() {
            return Color::HIGHLIGHT;
        }
        if self.negative_color == Color::DEFAULT {
            super::critical_color()
        } else {
            self.negative_color
        }
    }
    /// The vertical range values are drawn in: the values' (with zero for
    /// bars and areas, and the reference line), or `min`..`max`.
    pub fn range(&self, values: &[f64]) -> (f64, f64) {
        if !self.auto_range && self.max > self.min {
            return (self.min, self.max);
        }
        let mut lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let mut hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !lo.is_finite() {
            return (0.0, 1.0);
        }
        if matches!(self.kind, SparklineKind::Bar | SparklineKind::WinLoss) {
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
        if self.show_reference_line {
            lo = lo.min(self.reference_value);
            hi = hi.max(self.reference_value);
        }
        if hi - lo < 1e-12 {
            let pad = if hi.abs() > 1e-12 {
                hi.abs() * 0.1
            } else {
                1.0
            };
            lo -= pad;
            hi += pad;
        }
        (lo, hi)
    }
    /// Where the points go inside `r`: room for the markers and the line.
    pub fn plot_rect(&self, r: Rect) -> (f64, f64, f64, f64) {
        let pad = match self.kind {
            SparklineKind::Line | SparklineKind::Area => MARKER + 1.5,
            _ => 1.0,
        };
        let pad_x = if matches!(self.kind, SparklineKind::Line | SparklineKind::Area) {
            pad
        } else {
            0.0
        };
        (
            r.left as f64 + pad_x,
            r.top as f64 + pad,
            (r.right as f64 - pad_x).max(r.left as f64 + pad_x + 1.0),
            (r.bottom as f64 - pad).max(r.top as f64 + pad + 1.0),
        )
    }
    /// The center of value `i` of `values` drawn in `r` (bars: the top
    /// center of the bar).
    pub fn point(&self, r: Rect, values: &[f64], i: usize) -> Option<PointF> {
        let v = *values.get(i)?;
        let (l, t, rr, b) = self.plot_rect(r);
        let (lo, hi) = self.range(values);
        let n = values.len();
        let x = match self.kind {
            SparklineKind::Line | SparklineKind::Area => {
                if n == 1 {
                    (l + rr) / 2.0
                } else {
                    l + (rr - l) * i as f64 / (n - 1) as f64
                }
            }
            _ => l + (rr - l) * (i as f64 + 0.5) / n as f64,
        };
        let y = if self.kind == SparklineKind::WinLoss {
            let mid = (t + b) / 2.0;
            if v > 0.0 {
                t
            } else if v < 0.0 {
                b
            } else {
                mid
            }
        } else {
            b - (b - t) * ((v.clamp(lo, hi) - lo) / (hi - lo))
        };
        Some((x, y))
    }
    /// The value nearest `x` (client coordinates) of `values` drawn in `r`.
    pub fn index_at(&self, r: Rect, values: &[f64], x: i32) -> Option<usize> {
        if values.is_empty() || x < r.left || x >= r.right {
            return None;
        }
        let (l, _, rr, _) = self.plot_rect(r);
        let n = values.len();
        let i = match self.kind {
            SparklineKind::Line | SparklineKind::Area => {
                if n == 1 {
                    0.0
                } else {
                    ((x as f64 - l) / (rr - l) * (n - 1) as f64).round()
                }
            }
            _ => ((x as f64 - l) / (rr - l) * n as f64).floor(),
        };
        Some((i.max(0.0) as usize).min(n - 1))
    }
}

/// Paints `values` as a sparkline in `r` over `back` (for the markers'
/// rings), with value `hot` marked.
pub(crate) fn paint_spark(
    c: &mut dyn Canvas,
    r: Rect,
    values: &[f64],
    st: &SparkStyle,
    back: Color,
    hot: Option<usize>,
    enabled: bool,
) {
    if values.is_empty() || r.width() < 2 || r.height() < 2 {
        return;
    }
    let line = if enabled { st.line() } else { Color::GRAY_TEXT };
    let neg = if enabled {
        st.negative()
    } else {
        Color::GRAY_TEXT
    };
    if let Some(cell) = c.character_cell() {
        // One block per cell, its height the value.
        const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let (lo, hi) = st.range(values);
        let cols = (r.width() / cell.cx.max(1)).max(1) as usize;
        let take = &values[values.len().saturating_sub(cols)..];
        let s: String = take
            .iter()
            .map(|v| BLOCKS[(((v - lo) / (hi - lo)) * 7.0).round().clamp(0.0, 7.0) as usize])
            .collect();
        c.text_out(
            Point::new(r.left, r.top + (r.height() - cell.cy).max(0) / 2),
            &s,
            &Font::default(),
            line,
        );
        return;
    }
    let (l, t, rr, b) = st.plot_rect(r);
    let (lo, hi) = st.range(values);
    let y_of = |v: f64| b - (b - t) * ((v.clamp(lo, hi) - lo) / (hi - lo));
    if st.show_reference_line {
        let y = y_of(st.reference_value).round() as i32;
        c.line(
            Point::new(r.left, y),
            Point::new(r.right, y),
            super::muted_text_color(),
            PenStyle::Dot,
        );
    }
    let pts: Vec<PointF> = (0..values.len())
        .filter_map(|i| st.point(r, values, i))
        .collect();
    match st.kind {
        SparklineKind::Line | SparklineKind::Area => {
            if st.kind == SparklineKind::Area && pts.len() > 1 {
                let base = y_of(lo.max(0.0).min(hi));
                let mut poly = pts.clone();
                poly.push((pts[pts.len() - 1].0, base));
                poly.push((pts[0].0, base));
                let fill = if st.fill_color == Color::DEFAULT {
                    crate::visuals::mix(back, line, 0.22)
                } else {
                    st.fill_color
                };
                draw::fill(c, &[poly], fill);
            }
            if pts.len() == 1 {
                draw::disc(c, pts[0].0, pts[0].1, st.line_width as f64, line);
            } else {
                draw::stroke(c, &pts, st.line_width.max(1) as f64, line);
            }
        }
        SparklineKind::Bar | SparklineKind::WinLoss => {
            let n = values.len() as f64;
            let slot = (rr - l) / n;
            let gap = if slot >= 6.0 {
                (slot * 0.25).clamp(1.0, 4.0)
            } else if slot >= 3.0 {
                1.0
            } else {
                0.0
            };
            let w = (slot - gap).max(1.0);
            let zero = if st.kind == SparklineKind::WinLoss {
                (t + b) / 2.0
            } else {
                y_of(0.0)
            };
            for (i, v) in values.iter().enumerate() {
                let x0 = l + slot * i as f64 + gap / 2.0;
                let color = if *v < 0.0 { neg } else { line };
                let (top, bottom) = if st.kind == SparklineKind::WinLoss {
                    let half = ((b - t) / 2.0 - 1.0).max(1.0);
                    if *v > 0.0 {
                        (zero - half, zero - 0.5)
                    } else if *v < 0.0 {
                        (zero + 0.5, zero + half)
                    } else {
                        (zero - 0.75, zero + 0.75)
                    }
                } else {
                    let y = y_of(*v);
                    let (a, z) = if y < zero { (y, zero) } else { (zero, y) };
                    (a, z.max(a + 1.0))
                };
                let radius = (w / 2.0).min(2.0);
                let color = if *v == 0.0 && st.kind == SparklineKind::WinLoss {
                    super::muted_text_color()
                } else {
                    color
                };
                draw::round_rect(
                    c,
                    x0,
                    top,
                    x0 + w,
                    bottom,
                    if bottom - top > 2.0 * radius {
                        radius
                    } else {
                        0.0
                    },
                    color,
                );
            }
        }
    }
    // Markers: lowest, highest, first, last; each with a ring of the
    // background so that it stands off the line.
    if matches!(st.kind, SparklineKind::Line | SparklineKind::Area) {
        let idx_min = values
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        let idx_max = values
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        let mut marks: Vec<(usize, Color)> = Vec::new();
        if st.show_first_marker {
            marks.push((0, line));
        }
        if st.show_min_marker
            && let Some(i) = idx_min
        {
            marks.push((i, if enabled { neg } else { line }));
        }
        if st.show_max_marker
            && let Some(i) = idx_max
        {
            marks.push((
                i,
                if enabled && !crate::visuals::hc() {
                    super::good_color()
                } else {
                    line
                },
            ));
        }
        if st.show_last_marker {
            marks.push((values.len() - 1, line));
        }
        for (i, color) in marks {
            let (x, y) = pts[i];
            draw::disc(c, x, y, MARKER + 1.5, back);
            draw::disc(c, x, y, MARKER, color);
        }
    }
    if let Some(i) = hot.filter(|i| *i < pts.len()) {
        let (x, y) = pts[i];
        c.line(
            Point::new(x.round() as i32, r.top),
            Point::new(x.round() as i32, r.bottom),
            super::grid_color(),
            PenStyle::Solid,
        );
        draw::disc(c, x, y, MARKER + 2.0, back);
        draw::disc(c, x, y, MARKER + 0.5, line);
    }
}

/// `Sparkline`.  `Values` is a list of numbers (`'3, 5, 2'`); a
/// `ListBinding` fills it from a source's field (`DisplayPath`), and a
/// `Binding` may target `Values`.  The mouse, or the arrow keys, pick a
/// point whose value shows.
#[derive(Debug)]
pub struct Sparkline {
    pub ctl: ControlBase,
    values: Vec<f64>,
    pub(crate) style: SparkStyle,
    /// `ValueFormat`: how a picked point's value is shown.
    pub(crate) value_format: String,
    /// `ShowHover`: show the value of the point under the mouse.
    pub(crate) show_hover: bool,
    hot: Option<usize>,
}

impl Default for Sparkline {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(120, 32);
        ctl.tab_stop = true;
        Sparkline {
            ctl,
            values: Vec::new(),
            style: SparkStyle::default(),
            value_format: String::new(),
            show_hover: true,
            hot: None,
        }
    }
}

macro_rules! style_props {
    ($( $(#[$m:meta])* $get:ident, $set:ident : $t:ty; )*) => {
        $(
            $(#[$m])*
            pub fn $get(&self) -> $t {
                self.style.$get.clone()
            }
            pub fn $set(&mut self, v: $t) {
                if self.style.$get != v {
                    self.style.$get = v;
                    self.ctl.mark_dirty(Dirty::PAINT);
                }
            }
        )*
    };
}

impl Sparkline {
    style_props! {
        /// `Kind`: line, area, bars or win/loss.
        kind, set_kind: SparklineKind;
        /// `LineColor` (`clDefault`: the first data color).
        line_color, set_line_color: Color;
        /// `FillColor` of an area (`clDefault`: the line color, faint).
        fill_color, set_fill_color: Color;
        /// `NegativeColor`: bars and losses below zero.
        negative_color, set_negative_color: Color;
        /// `LineWidth` in pixels.
        line_width, set_line_width: i32;
        /// `ShowFirstMarker`.
        show_first_marker, set_show_first_marker: bool;
        /// `ShowLastMarker`.
        show_last_marker, set_show_last_marker: bool;
        /// `ShowMinMarker`: the lowest point.
        show_min_marker, set_show_min_marker: bool;
        /// `ShowMaxMarker`: the highest point.
        show_max_marker, set_show_max_marker: bool;
        /// `ShowReferenceLine`: a dotted line at `ReferenceValue` (a target).
        show_reference_line, set_show_reference_line: bool;
        /// `ReferenceValue`.
        reference_value, set_reference_value: f64;
        /// `AutoRange`: the values' range (else `Min`..`Max`).
        auto_range, set_auto_range: bool;
        /// `Min` (with `AutoRange` off).
        min, set_min: f64;
        /// `Max` (with `AutoRange` off).
        max, set_max: f64;
    }
    crate::property! {
        /// `ValueFormat`: a `FormatFloat` pattern for shown values.
        value_format, set_value_format: String => Dirty::PAINT;
        /// `ShowHover`: the value of the point under the mouse shows.
        show_hover, set_show_hover: bool => Dirty::PAINT;
    }
    /// The values.
    pub fn values(&self) -> &[f64] {
        &self.values
    }
    /// Sets the values (non-finite ones are dropped); no event.
    pub fn set_values(&mut self, v: &[f64]) {
        let v: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
        if v != self.values {
            self.values = v;
            self.hot = self.hot.filter(|h| *h < self.values.len());
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// Appends a value, dropping the oldest beyond `keep` (a live feed).
    pub fn push_value(&mut self, v: f64, keep: usize) {
        if !v.is_finite() {
            return;
        }
        self.values.push(v);
        if keep > 0 && self.values.len() > keep {
            let cut = self.values.len() - keep;
            self.values.drain(..cut);
        }
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `Values` as text (`3, 5.5, -2`).
    pub fn values_text(&self) -> String {
        super::values_text(&self.values)
    }
    pub fn set_values_text(&mut self, s: &str) {
        self.set_values(&super::parse_values(s));
    }
    /// The style (shared with `KpiCard`).
    pub fn spark_style(&self) -> &SparkStyle {
        &self.style
    }
    /// What is drawn: the values, or sample values in the designer.
    pub fn shown_values(&self) -> &[f64] {
        if self.values.is_empty() && self.ctl.is_designing() {
            &SAMPLE_VALUES
        } else {
            &self.values
        }
    }
    /// The plot's rectangle (client coordinates).
    pub fn plot_area(&self) -> Rect {
        Rect::new(0, 0, self.ctl.width(), self.ctl.height()).inflate(-2, -2)
    }
    /// The point drawn for value `i`.
    pub fn point_pos(&self, i: usize) -> Option<PointF> {
        self.style.point(self.plot_area(), self.shown_values(), i)
    }
    /// The value under `x` (client coordinates).
    pub fn point_at(&self, x: i32) -> Option<usize> {
        self.style
            .index_at(self.plot_area(), self.shown_values(), x)
    }
    /// The picked point (by the mouse or the arrow keys).
    pub fn hot_index(&self) -> Option<usize> {
        self.hot
    }
    pub fn set_hot_index(&mut self, i: Option<usize>) {
        let i = i.filter(|i| *i < self.shown_values().len());
        if i != self.hot {
            self.hot = i;
            self.ctl.invalidate();
        }
    }
    /// A value as shown (`ValueFormat`).
    pub fn format(&self, v: f64) -> String {
        super::format_value(v, &self.value_format)
    }
    /// What a screen reader says about the values: count, lowest,
    /// highest, last.
    pub fn summary(&self) -> String {
        let v = &self.values;
        if v.is_empty() {
            return "No values".into();
        }
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        format!(
            "{} values, lowest {}, highest {}, last {}",
            v.len(),
            self.format(lo),
            self.format(hi),
            self.format(v[v.len() - 1])
        )
    }
}

crate::impl_component!(Sparkline, class = "Sparkline", control = ctl);
impl Component for Sparkline {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// Each row's first column, read as a number (rows that are not are
/// skipped); the picked point is the selected row.
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for Sparkline {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let v: Vec<f64> = (0..items.rows.len())
            .filter_map(|i| items.text(i).trim().replace(',', "").parse::<f64>().ok())
            .collect();
        self.set_values(&v);
    }
    fn bound_index(&self) -> Option<usize> {
        self.hot
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        self.set_hot_index(row);
    }
}

impl Control for Sparkline {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::HOME | VirtualKey::END
        )
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(120, 32))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.shown_values().len();
        if n == 0 {
            return;
        }
        let cur = self.hot;
        let next = match args.key {
            Some(VirtualKey::LEFT) => Some(cur.map_or(n - 1, |i| i.saturating_sub(1))),
            Some(VirtualKey::RIGHT) => Some(cur.map_or(0, |i| (i + 1).min(n - 1))),
            Some(VirtualKey::HOME) => Some(0),
            Some(VirtualKey::END) => Some(n - 1),
            _ => return,
        };
        args.key = None;
        self.set_hot_index(next);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        if self.show_hover {
            let i = self.point_at(args.x);
            self.set_hot_index(i);
        }
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        self.set_hot_index(None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn do_exit(&mut self, app: &mut App) {
        self.set_hot_index(None);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let values = self.shown_values();
        let hot = if self.show_hover { self.hot } else { None };
        paint_spark(
            c,
            self.plot_area(),
            values,
            &self.style,
            info.color,
            hot,
            info.enabled,
        );
        // The picked value in a small label at the side away from it.
        if let Some(i) = hot.filter(|i| *i < values.len())
            && c.character_cell().is_none()
        {
            let text = self.format(values[i]);
            let font = Font {
                size: if info.font.size > 0 {
                    (info.font.size - 1).max(7)
                } else {
                    8
                },
                ..info.font.clone()
            };
            let ts = c.text_extent(&text, &font);
            let (px, _) = self.point_pos(i).unwrap_or_default();
            let w = ts.cx + 8;
            let x = if px > r.width() as f64 / 2.0 {
                2
            } else {
                r.right - w - 2
            };
            let lr = Rect::bounds(x, 2, w, ts.cy + 2);
            draw::round_rect(
                c,
                lr.left as f64,
                lr.top as f64,
                lr.right as f64,
                lr.bottom as f64,
                3.0,
                super::surface_color(),
            );
            draw::round_frame(
                c,
                lr.left as f64,
                lr.top as f64,
                lr.right as f64,
                lr.bottom as f64,
                3.0,
                super::outline_color(),
            );
            c.text_rect(
                lr,
                &text,
                &font,
                if info.font.color == Color::DEFAULT {
                    Color::WINDOW_TEXT
                } else {
                    info.font.color
                },
                Alignment::Center,
                TextLayout::Center,
            );
        }
        crate::visuals::focus_ring(c, info, r, 2);
    }
}

crate::published! {
    impl Sparkline {
        @base ctl;
        Kind: Ident { get(s) s.style.kind; set(s, v) s.set_kind(v); }
        Values: Str { get(s) s.values_text(); set(s, v) s.set_values_text(&v); }
        LineColor: Color { get(s) s.style.line_color; set(s, v) s.set_line_color(v); }
        FillColor: Color { get(s) s.style.fill_color; set(s, v) s.set_fill_color(v); }
        NegativeColor: Color { get(s) s.style.negative_color; set(s, v) s.set_negative_color(v); }
        LineWidth: Int { get(s) s.style.line_width; set(s, v) s.set_line_width(v); }
        ShowFirstMarker: Bool { get(s) s.style.show_first_marker; set(s, v) s.set_show_first_marker(v); }
        ShowLastMarker: Bool { get(s) s.style.show_last_marker; set(s, v) s.set_show_last_marker(v); }
        ShowMinMarker: Bool { get(s) s.style.show_min_marker; set(s, v) s.set_show_min_marker(v); }
        ShowMaxMarker: Bool { get(s) s.style.show_max_marker; set(s, v) s.set_show_max_marker(v); }
        ShowReferenceLine: Bool { get(s) s.style.show_reference_line; set(s, v) s.set_show_reference_line(v); }
        ReferenceValue: Float { get(s) s.style.reference_value; set(s, v) s.set_reference_value(v); }
        AutoRange: Bool { get(s) s.style.auto_range; set(s, v) s.set_auto_range(v); }
        Min: Float { get(s) s.style.min; set(s, v) s.set_min(v); }
        Max: Float { get(s) s.style.max; set(s, v) s.set_max(v); }
        ValueFormat: Str (value_format, set_value_format);
        ShowHover: Bool (show_hover, set_show_hover);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Sparkline>();
    #[cfg(feature = "accessibility")]
    crate::access::set_class_accessible_info::<Sparkline>(|s, _app, info| {
        info.role = crate::access::AccessibleRole::Chart;
        info.description = s.summary();
        info.value = s
            .hot
            .and_then(|i| s.values.get(i))
            .or(s.values.last())
            .map(|v| s.format(*v));
    });
}
