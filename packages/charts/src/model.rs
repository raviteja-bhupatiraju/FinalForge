//! The streamed parts of a chart: series, axes, panes and annotations.
//! Each is a component-like object with published properties, so a chart
//! is designed and streamed to `.rfm` like any other component.

use std::cell::RefCell;

use ccl::collection::CollectionItem;
use ccl::types::*;

use crate::data::SeriesData;
use crate::numeric::{BinRule, HistMode};
use crate::scale::{NumberFormat, ScaleKind, format_date_time, format_number, format_value};

ccl::ccl_enum! {
    /// How a series is drawn.
    #[derive(Default)]
    pub enum SeriesKind {
        #[default]
        Line => "skLine",
        Bar => "skBar",
        Area => "skArea",
        /// Markers only (a scatter plot; `Sizes` make it a bubble chart,
        /// `ColorValues` color the markers by value).
        Point => "skPoint",
        /// A pie, a donut with `Donut` above 0.
        Pie => "skPie",
        /// A line across the chart at the first value (`TConstantLine`;
        /// vertical with `Vertical`).
        ConstantLine => "skConstantLine",
        /// `YError` / `XError` whiskers on the points.
        ErrorBar => "skErrorBar",
        /// The area between `Values` and `Values2` (an uncertainty envelope).
        Band => "skBand",
        /// A histogram of the y values.
        Histogram => "skHistogram",
    }
}

ccl::ccl_enum! {
    /// The pattern of a line.
    #[derive(Default)]
    pub enum LineStyle {
        /// Solid, or by series in the monochrome palette.
        #[default]
        Auto => "lsAuto",
        Solid => "lsSolid",
        Dash => "lsDash",
        Dot => "lsDot",
        DashDot => "lsDashDot",
        /// No line (markers only).
        None => "lsNone",
    }
}

ccl::ccl_enum! {
    /// The shape of a marker.
    #[derive(Default)]
    pub enum MarkerShape {
        /// None on lines, circles on points; by series in the monochrome palette.
        #[default]
        Auto => "msAuto",
        None => "msNone",
        Circle => "msCircle",
        Square => "msSquare",
        Diamond => "msDiamond",
        TriangleUp => "msTriangleUp",
        TriangleDown => "msTriangleDown",
        Cross => "msCross",
        Plus => "msPlus",
        Star => "msStar",
    }
}

ccl::ccl_enum! {
    /// How a line steps between points.
    #[derive(Default)]
    pub enum StepStyle {
        #[default]
        None => "ssNone",
        /// The new value from the previous point on.
        Pre => "ssPre",
        /// The change half way between the points.
        Mid => "ssMid",
        /// The value held until the next point.
        Post => "ssPost",
    }
}

ccl::ccl_enum! {
    /// Interpolation of a line between points.
    #[derive(Default)]
    pub enum SmoothKind {
        #[default]
        None => "smNone",
        /// Monotone cubic: never overshoots the data.
        Monotone => "smMonotone",
        CatmullRom => "smCatmullRom",
    }
}

ccl::ccl_enum! {
    /// How a long line is reduced to what shows.
    #[derive(Default)]
    pub enum Decimation {
        /// The first, lowest, highest and last point per pixel column: spikes survive.
        #[default]
        MinMax => "dmMinMax",
        /// Largest-triangle-three-buckets: the shape with fewer points.
        Lttb => "dmLttb",
        /// Every point.
        None => "dmNone",
    }
}

ccl::ccl_enum! {
    /// Color maps for values.
    #[derive(Default)]
    pub enum ColorMap {
        #[default]
        Viridis => "cmViridis",
        Plasma => "cmPlasma",
        CoolWarm => "cmCoolWarm",
        Grayscale => "cmGrayscale",
    }
}

ccl::ccl_enum! {
    /// The horizontal axis a series is measured on.
    #[derive(Default)]
    pub enum XAxisId {
        #[default]
        Bottom => "xaBottom",
        Top => "xaTop",
    }
}

ccl::ccl_enum! {
    /// The vertical axis a series is measured on.
    #[derive(Default)]
    pub enum YAxisId {
        #[default]
        Left => "yaLeft",
        Right => "yaRight",
    }
}

/// One of the four axes of a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxisId {
    Left = 0,
    Right = 1,
    Bottom = 2,
    Top = 3,
}

impl AxisId {
    pub const ALL: [AxisId; 4] = [AxisId::Left, AxisId::Right, AxisId::Bottom, AxisId::Top];
    pub fn horizontal(self) -> bool {
        matches!(self, AxisId::Bottom | AxisId::Top)
    }
}

/// A point: its x (the index for labeled values), y, label and own
/// color.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub color: Option<Color>,
}

/// Cached work of drawing a series (decimated runs, histogram bins), kept
/// with the series and never compared or streamed.
#[derive(Debug, Default)]
pub struct Cache<T>(pub RefCell<T>);

impl<T: Default> Clone for Cache<T> {
    fn clone(&self) -> Self {
        Cache(RefCell::new(T::default()))
    }
}
impl<T> PartialEq for Cache<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What is kept of a histogram.
#[derive(Debug, Default)]
pub struct HistCache {
    pub key: u64,
    pub edges: Vec<f64>,
    pub heights: Vec<f64>,
}

/// What is kept of a decimated line.
#[derive(Debug, Default)]
pub struct RunCache {
    pub key: (u64, i64, i64, i64),
    pub runs: Vec<Vec<(f64, f64)>>,
}

/// The most points a series writes into a form (`Values`); more belong in
/// code or in a dataset.
pub const STREAM_LIMIT: usize = 20_000;

/// A series (`TChartSeries`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub title: String,
    pub kind: SeriesKind,
    /// `clDefault`: the next color of the palette.
    pub color: Color,
    /// Values written at the points.
    pub show_marks: bool,
    pub active: bool,
    /// `Stacked`: a bar or area series on top of the stacked ones before it.
    pub stacked: bool,
    /// `Percent`: stacked up to 100 %.
    pub percent: bool,
    /// `Vertical`: a constant line at an x instead of a y.
    pub vertical: bool,
    /// Bars lying down: the values along x.
    pub horizontal: bool,
    /// The pane (0: the main one).
    pub pane: i32,
    pub x_axis: XAxisId,
    pub y_axis: YAxisId,
    pub line_style: LineStyle,
    pub line_width: f64,
    pub marker: MarkerShape,
    pub marker_size: f64,
    pub marker_filled: bool,
    pub step: StepStyle,
    pub smooth: SmoothKind,
    pub decimation: Decimation,
    /// Opacity of fills in percent (areas, bands, bars; 0: automatic).
    pub fill_alpha: i32,
    /// Where bars and areas stand.
    pub baseline: f64,
    pub z_order: i32,
    pub show_in_legend: bool,
    /// The width of error bar caps in pixels.
    pub cap_size: f64,
    /// A bar's width as a fraction of its slot.
    pub bar_width: f64,
    pub bins: i32,
    pub bin_rule: BinRule,
    pub bin_width: f64,
    pub hist_mode: HistMode,
    /// The hole of a pie, as a fraction of its radius.
    pub donut: f64,
    pub color_map: ColorMap,
    /// The largest marker of a bubble series, in pixels.
    pub max_bubble: f64,
    /// A ring buffer: the most points kept (0: all).
    pub ring_size: i32,
    pub x_field: String,
    pub y_field: String,
    pub y2_field: String,
    pub x_error_field: String,
    pub y_error_field: String,
    pub label_field: String,
    pub size_field: String,
    pub color_field: String,
    pub data: SeriesData,
    /// The lines `Values` was set from while the data is as they made it.
    text: Vec<String>,
    text_rev: u64,
    pub(crate) hist: Cache<HistCache>,
    pub(crate) runs: Cache<RunCache>,
}

impl Default for ChartSeries {
    fn default() -> Self {
        ChartSeries {
            title: String::new(),
            kind: SeriesKind::Line,
            color: Color::DEFAULT,
            show_marks: false,
            active: true,
            stacked: false,
            percent: false,
            vertical: false,
            horizontal: false,
            pane: 0,
            x_axis: XAxisId::Bottom,
            y_axis: YAxisId::Left,
            line_style: LineStyle::Auto,
            line_width: 2.0,
            marker: MarkerShape::Auto,
            marker_size: 7.0,
            marker_filled: true,
            step: StepStyle::None,
            smooth: SmoothKind::None,
            decimation: Decimation::MinMax,
            fill_alpha: 0,
            baseline: 0.0,
            z_order: 0,
            show_in_legend: true,
            cap_size: 6.0,
            bar_width: 0.7,
            bins: 0,
            bin_rule: BinRule::Fixed,
            bin_width: 0.0,
            hist_mode: HistMode::Count,
            donut: 0.0,
            color_map: ColorMap::Viridis,
            max_bubble: 28.0,
            ring_size: 0,
            x_field: String::new(),
            y_field: String::new(),
            y2_field: String::new(),
            x_error_field: String::new(),
            y_error_field: String::new(),
            label_field: String::new(),
            size_field: String::new(),
            color_field: String::new(),
            data: SeriesData::new(),
            text: Vec::new(),
            text_rev: u64::MAX,
            hist: Cache::default(),
            runs: Cache::default(),
        }
    }
}

impl CollectionItem for ChartSeries {
    fn display_name(&self) -> String {
        if self.title.is_empty() {
            "Series".into()
        } else {
            self.title.clone()
        }
    }
}

fn num_lines(v: &[f64]) -> Vec<String> {
    v.iter().map(|a| a.to_string()).collect()
}

fn pair_lines(v: &[(f64, f64)]) -> Vec<String> {
    v.iter()
        .map(|(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a},{b}")
            }
        })
        .collect()
}

fn parse_nums(lines: &[String]) -> Vec<f64> {
    lines
        .iter()
        .map(|l| l.trim().parse().unwrap_or(f64::NAN))
        .collect()
}

fn parse_pairs(lines: &[String]) -> Vec<(f64, f64)> {
    lines
        .iter()
        .map(|l| match l.split_once(',') {
            Some((a, b)) => (
                a.trim().parse().unwrap_or(0.0),
                b.trim().parse().unwrap_or(0.0),
            ),
            None => {
                let v = l.trim().parse().unwrap_or(0.0);
                (v, v)
            }
        })
        .collect()
}

ccl::published! {
    impl ChartSeries {
        Title: Str (title);
        Kind: Ident (kind);
        Color: Color (color);
        ShowMarks: Bool (show_marks);
        Active: Bool (active);
        Stacked: Bool (stacked);
        Percent: Bool (percent);
        Vertical: Bool (vertical);
        Horizontal: Bool (horizontal);
        Pane: Int (pane);
        XAxis: Ident (x_axis);
        YAxis: Ident (y_axis);
        LineStyle: Ident (line_style);
        LineWidth: Float (line_width);
        Marker: Ident (marker);
        MarkerSize: Float (marker_size);
        MarkerFilled: Bool (marker_filled);
        Step: Ident (step);
        Smooth: Ident (smooth);
        Decimation: Ident (decimation);
        FillAlpha: Int (fill_alpha);
        Baseline: Float (baseline);
        ZOrder: Int (z_order);
        ShowInLegend: Bool (show_in_legend);
        CapSize: Float (cap_size);
        BarWidth: Float (bar_width);
        Bins: Int (bins);
        BinRule: Ident (bin_rule);
        BinWidth: Float (bin_width);
        HistMode: Ident (hist_mode);
        Donut: Float (donut);
        ColorMap: Ident (color_map);
        MaxBubble: Float (max_bubble);
        RingSize: Int (ring_size, set_ring_size);
        XField: Str (x_field);
        YField: Str (y_field);
        Y2Field: Str (y2_field);
        XErrorField: Str (x_error_field);
        YErrorField: Str (y_error_field);
        LabelField: Str (label_field);
        SizeField: Str (size_field);
        ColorField: Str (color_field);
        Values: Strings { get(s) s.values(); set(s, v) s.set_values(v); }
        Values2: Strings { get(s) if s.data.len() <= STREAM_LIMIT { num_lines(s.data.y2()) } else { Vec::new() }; set(s, v) s.data.set_y2(&parse_nums(&v)); }
        XError: Strings { get(s) if s.data.len() <= STREAM_LIMIT { pair_lines(s.data.xerr()) } else { Vec::new() }; set(s, v) s.data.set_xerr(&parse_pairs(&v)); }
        YError: Strings { get(s) if s.data.len() <= STREAM_LIMIT { pair_lines(s.data.yerr()) } else { Vec::new() }; set(s, v) s.data.set_yerr(&parse_pairs(&v)); }
        Sizes: Strings { get(s) if s.data.len() <= STREAM_LIMIT { num_lines(s.data.sizes()) } else { Vec::new() }; set(s, v) s.data.set_sizes(&parse_nums(&v)); }
        ColorValues: Strings { get(s) if s.data.len() <= STREAM_LIMIT { num_lines(s.data.cvals()) } else { Vec::new() }; set(s, v) s.data.set_cvals(&parse_nums(&v)); }
    }
}

impl ChartSeries {
    /// `Values` as the lines `label=value;color`, `x=y` or `y`.
    pub fn values(&self) -> Vec<String> {
        if self.text_rev == self.data.revision() {
            return self.text.clone();
        }
        if self.data.len() > STREAM_LIMIT {
            return Vec::new();
        }
        let (x, y) = (self.data.x(), self.data.y());
        let (labels, colors) = (self.data.labels(), self.data.colors());
        (0..x.len())
            .map(|i| {
                let label = labels.get(i).map(String::as_str).unwrap_or("");
                let value = y[i];
                let mut s = if !label.is_empty() {
                    format!("{label}={value}")
                } else if x[i] != i as f64 {
                    format!("{}={value}", x[i])
                } else {
                    value.to_string()
                };
                if let Some(Some(c)) = colors.get(i) {
                    s.push(';');
                    s.push_str(&c.to_rfm());
                }
                s
            })
            .collect()
    }

    /// Sets the data from `Values` lines.  Lines that are not a number
    /// (after `=`) are skipped, as in older forms.
    pub fn set_values(&mut self, lines: Vec<String>) {
        let (mut xs, mut ys, mut labels, mut colors) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut any_label, mut any_color) = (false, false);
        for (i, l) in lines.iter().enumerate() {
            let (l, color) = match l.rsplit_once(';') {
                Some((v, c)) => (v, Color::from_rfm(c.trim())),
                None => (l.as_str(), None),
            };
            let (k, v) = match l.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => ("", l.trim()),
            };
            let Ok(y) = v.parse::<f64>() else { continue };
            let (x, label) = match k.parse::<f64>() {
                Ok(x) => (x, String::new()),
                Err(_) => (i as f64, k.to_string()),
            };
            any_label |= !label.is_empty();
            any_color |= color.is_some();
            xs.push(x);
            ys.push(y);
            labels.push(label);
            colors.push(color);
        }
        let (y2, xe, ye, sz, cv) = (
            self.data.y2().to_vec(),
            self.data.xerr().to_vec(),
            self.data.yerr().to_vec(),
            self.data.sizes().to_vec(),
            self.data.cvals().to_vec(),
        );
        self.data.set_xy(&xs, &ys);
        if any_label {
            self.data.set_labels(labels);
        }
        if any_color {
            self.data.set_colors(colors);
        }
        // The other columns are separate properties: they stay.
        if !y2.is_empty() {
            self.data.set_y2(&y2);
        }
        if !xe.is_empty() {
            self.data.set_xerr(&xe);
        }
        if !ye.is_empty() {
            self.data.set_yerr(&ye);
        }
        if !sz.is_empty() {
            self.data.set_sizes(&sz);
        }
        if !cv.is_empty() {
            self.data.set_cvals(&cv);
        }
        self.text = lines;
        self.text_rev = self.data.revision();
        // Re-applying the columns bumped the revision; keep the text valid.
        self.text_rev = self.data.revision();
    }

    /// The points the values make.
    pub fn points(&self) -> Vec<ChartPoint> {
        let d = &self.data;
        (0..d.len())
            .map(|i| ChartPoint {
                x: d.x()[i],
                y: d.y()[i],
                label: d.labels().get(i).cloned().unwrap_or_default(),
                color: d.colors().get(i).copied().flatten(),
            })
            .collect()
    }
    /// Adds a point (`AddXY`).
    pub fn add_xy(&mut self, x: f64, y: f64) {
        self.data.push(x, y);
    }
    /// Adds a labeled value (`Add(value, label)`).
    pub fn add(&mut self, y: f64, label: &str) {
        let i = self.data.len() as f64;
        self.data.push_labeled(i, y, label, None);
    }
    /// Adds a value with its own color (`Add(value, label, color)`).
    pub fn add_colored(&mut self, y: f64, label: &str, color: Color) {
        let i = self.data.len() as f64;
        self.data.push_labeled(i, y, label, Some(color));
    }
    /// Replaces the data by `x` and `y`.
    pub fn set_xy(&mut self, x: &[f64], y: &[f64]) {
        self.data.set_xy(x, y);
    }
    /// Appends a point to a series that may be a ring buffer (live data).
    pub fn append(&mut self, x: f64, y: f64) {
        self.data.push(x, y);
    }
    /// `XValues`: the x of every point.
    pub fn x_values(&self) -> Vec<f64> {
        self.data.x().to_vec()
    }
    /// `YValues`.
    pub fn y_values(&self) -> Vec<f64> {
        self.data.y().to_vec()
    }
    pub fn clear(&mut self) {
        self.data.clear();
        self.text.clear();
    }
    /// `RingSize`, applied to the data at once (the published property).
    pub fn set_ring_size(&mut self, v: i32) {
        self.ring_size = v;
        self.apply_ring();
    }
    /// Applies `RingSize` to the data (after the property changed).
    pub fn apply_ring(&mut self) {
        self.data.set_capacity(self.ring_size.max(0) as usize);
    }
    /// Whether the series is drawn on the plane (everything but a pie).
    pub fn is_xy(&self) -> bool {
        self.kind != SeriesKind::Pie
    }
}

/// `Range` of an axis: fixed ends instead of the data's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxisRange {
    pub min: f64,
    pub max: f64,
    pub use_min: bool,
    pub use_max: bool,
}

ccl::published! {
    impl AxisRange {
        Min: Float (min);
        Max: Float (max);
        UseMin: Bool (use_min);
        UseMax: Bool (use_max);
    }
}

/// An axis (`TChartAxis`): the left, bottom, right or top one of a pane.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartAxis {
    pub title: String,
    pub visible: bool,
    /// `Grid.Visible`.
    pub grid: bool,
    pub minor_grid: bool,
    pub minor_ticks: bool,
    pub inverted: bool,
    /// `Logarithmic` (`Transformations`): powers of ten are equally spaced.
    pub logarithmic: bool,
    pub category: bool,
    pub range: AxisRange,
    /// `Marks.Format`: `%.2f`, `%d`, or Delphi's `0.00`/`#,##0` (empty:
    /// `NumberFormat`).
    pub marks_format: String,
    pub number_format: NumberFormat,
    /// `Marks.Style = smsDateTime`: the values are dates (days since
    /// 1899-12-30, as `TDateTime`), shown with `DateTimeFormat` (empty:
    /// by the tick step).
    pub date_time: bool,
    pub date_time_format: String,
    /// Written after the title: `Voltage (V)`.
    pub units: String,
    /// Extra room around the data on this axis, as a fraction of its span.
    pub padding: f64,
}

impl Default for ChartAxis {
    fn default() -> Self {
        ChartAxis {
            title: String::new(),
            visible: true,
            grid: true,
            minor_grid: false,
            minor_ticks: false,
            inverted: false,
            logarithmic: false,
            category: false,
            range: AxisRange::default(),
            marks_format: String::new(),
            number_format: NumberFormat::Auto,
            date_time: false,
            date_time_format: String::new(),
            units: String::new(),
            padding: 0.0,
        }
    }
}

ccl::published! {
    impl ChartAxis {
        Title: Str (title);
        Visible: Bool (visible);
        Grid: Bool (grid);
        MinorGrid: Bool (minor_grid);
        MinorTicks: Bool (minor_ticks);
        Inverted: Bool (inverted);
        Logarithmic: Bool (logarithmic);
        Category: Bool (category);
        Range: Object (range);
        MarksFormat: Str (marks_format);
        NumberFormat: Ident (number_format);
        DateTime: Bool (date_time);
        DateTimeFormat: Str (date_time_format);
        Units: Str (units);
        Padding: Float (padding);
    }
}

impl ChartAxis {
    /// An axis that starts out hidden (the right and top ones).
    pub fn hidden() -> Self {
        ChartAxis {
            visible: false,
            grid: false,
            ..Default::default()
        }
    }
    pub fn scale_kind(&self) -> ScaleKind {
        if self.logarithmic {
            ScaleKind::Log
        } else if self.date_time {
            ScaleKind::Time
        } else if self.category {
            ScaleKind::Category
        } else {
            ScaleKind::Linear
        }
    }
    /// The title with its units.
    pub fn full_title(&self) -> String {
        match (self.title.is_empty(), self.units.is_empty()) {
            (_, true) => self.title.clone(),
            (true, false) => format!("({})", self.units),
            (false, false) => format!("{} ({})", self.title, self.units),
        }
    }
    /// A tick label for `v`; `step` is the major tick step and `time_format`
    /// the format a time axis chose.
    pub fn mark_for(&self, v: f64, step: f64, time_format: Option<&str>) -> String {
        if self.date_time {
            let f = if self.date_time_format.is_empty() {
                time_format.unwrap_or("yyyy-mm-dd")
            } else {
                self.date_time_format.as_str()
            };
            return format_date_time(v, f);
        }
        if !self.marks_format.is_empty() {
            return format_value(v, &self.marks_format);
        }
        let s = format_number(
            v,
            self.number_format,
            if self.logarithmic { 0.0 } else { step },
        );
        #[cfg(feature = "i18n")]
        {
            ccl::i18n::localize_number(s)
        }
        #[cfg(not(feature = "i18n"))]
        s
    }
    /// A value as the tooltips and readouts write it.
    pub fn mark(&self, v: f64) -> String {
        if self.date_time {
            return format_date_time(
                v,
                if self.date_time_format.is_empty() {
                    "yyyy-mm-dd hh:nn"
                } else {
                    &self.date_time_format
                },
            );
        }
        if !self.marks_format.is_empty() {
            return format_value(v, &self.marks_format);
        }
        let s = format_number(
            crate::scale::sig_round(v, 6),
            if self.number_format == NumberFormat::Auto {
                NumberFormat::Auto
            } else {
                self.number_format
            },
            0.0,
        );
        #[cfg(feature = "i18n")]
        {
            ccl::i18n::localize_number(s)
        }
        #[cfg(not(feature = "i18n"))]
        s
    }
}

/// An extra plot area below the main one (`Panes`): its own axes and
/// series (those whose `Pane` is its number, 1 for the first of these).
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPane {
    pub title: String,
    /// The share of the height (the main pane's is `Chart.MainWeight`).
    pub weight: f64,
    /// The x axis follows the main pane's range and zoom.
    pub share_x: bool,
    pub left_axis: ChartAxis,
    pub right_axis: ChartAxis,
    pub bottom_axis: ChartAxis,
    pub top_axis: ChartAxis,
}

impl Default for ChartPane {
    fn default() -> Self {
        ChartPane {
            title: String::new(),
            weight: 1.0,
            share_x: true,
            left_axis: ChartAxis::default(),
            right_axis: ChartAxis::hidden(),
            bottom_axis: ChartAxis::default(),
            top_axis: ChartAxis::hidden(),
        }
    }
}

impl CollectionItem for ChartPane {
    fn display_name(&self) -> String {
        if self.title.is_empty() {
            "Pane".into()
        } else {
            self.title.clone()
        }
    }
}

ccl::published! {
    impl ChartPane {
        Title: Str (title);
        Weight: Float (weight);
        ShareX: Bool (share_x);
        LeftAxis: Object (left_axis);
        RightAxis: Object (right_axis);
        BottomAxis: Object (bottom_axis);
        TopAxis: Object (top_axis);
    }
}

ccl::ccl_enum! {
    /// What an annotation is.
    #[derive(Default)]
    pub enum AnnotationKind {
        /// A horizontal line at `Y1`.
        #[default]
        HLine => "akHLine",
        /// A vertical line at `X1`.
        VLine => "akVLine",
        /// A band between `Y1` and `Y2`.
        HSpan => "akHSpan",
        /// A band between `X1` and `X2`.
        VSpan => "akVSpan",
        /// A line from (`X1`, `Y1`) to (`X2`, `Y2`).
        Line => "akLine",
        /// A line with an arrow head at (`X2`, `Y2`).
        Arrow => "akArrow",
        Rect => "akRect",
        Ellipse => "akEllipse",
        /// `Text` at (`X1`, `Y1`).
        Text => "akText",
    }
}

ccl::ccl_enum! {
    /// What an annotation's coordinates are measured in.
    #[derive(Default)]
    pub enum AnnotationAnchor {
        /// Axis values.
        #[default]
        Data => "anData",
        /// Fractions 0..1 of the plot area (from the top left).
        Fraction => "anFraction",
        /// Pixels from the top left of the plot area.
        Pixel => "anPixel",
    }
}

/// A line, band, arrow, shape or text on the plot (`Annotations`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChartAnnotation {
    pub kind: AnnotationKind,
    pub anchor: AnnotationAnchor,
    pub pane: i32,
    pub x_axis: XAxisId,
    pub y_axis: YAxisId,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub text: String,
    pub color: Color,
    pub line_style: LineStyle,
    pub line_width: f64,
    /// Opacity of the fill of spans and shapes in percent (0: none for shapes, 18 for spans).
    pub fill_alpha: i32,
    /// Drawn below the series.
    pub behind: bool,
    pub visible: bool,
}

impl Default for ChartAnnotation {
    fn default() -> Self {
        ChartAnnotation {
            kind: AnnotationKind::HLine,
            anchor: AnnotationAnchor::Data,
            pane: 0,
            x_axis: XAxisId::Bottom,
            y_axis: YAxisId::Left,
            x1: 0.0,
            y1: 0.0,
            x2: 0.0,
            y2: 0.0,
            text: String::new(),
            color: Color::DEFAULT,
            line_style: LineStyle::Dash,
            line_width: 1.5,
            fill_alpha: 0,
            behind: false,
            visible: true,
        }
    }
}

impl CollectionItem for ChartAnnotation {
    fn display_name(&self) -> String {
        if self.text.is_empty() {
            self.kind.ident().trim_start_matches("ak").to_string()
        } else {
            self.text.clone()
        }
    }
}

ccl::published! {
    impl ChartAnnotation {
        Kind: Ident (kind);
        Anchor: Ident (anchor);
        Pane: Int (pane);
        XAxis: Ident (x_axis);
        YAxis: Ident (y_axis);
        X1: Float (x1);
        Y1: Float (y1);
        X2: Float (x2);
        Y2: Float (y2);
        Text: Str (text);
        Color: Color (color);
        LineStyle: Ident (line_style);
        LineWidth: Float (line_width);
        FillAlpha: Int (fill_alpha);
        Behind: Bool (behind);
        Visible: Bool (visible);
    }
}

ccl::ccl_enum! {
    /// Where the legend goes.
    #[derive(Default)]
    pub enum LegendPosition {
        #[default]
        Right => "lpRight",
        Left => "lpLeft",
        Top => "lpTop",
        Bottom => "lpBottom",
        InsideTopRight => "lpInsideTopRight",
        InsideTopLeft => "lpInsideTopLeft",
        InsideBottomRight => "lpInsideBottomRight",
        InsideBottomLeft => "lpInsideBottomLeft",
    }
}

ccl::ccl_enum! {
    /// The colors of the chart's own parts.
    #[derive(Default)]
    pub enum ChartTheme {
        /// Follows the control's color: light or dark, high contrast.
        #[default]
        Auto => "ctAuto",
        Light => "ctLight",
        Dark => "ctDark",
    }
}

ccl::ccl_enum! {
    /// The colors series get by default.
    #[derive(Default)]
    pub enum ChartPalette {
        /// Ten distinct colors.
        #[default]
        Default => "cpDefault",
        /// Okabe-Ito: distinguishable with every common color vision deficiency.
        ColorBlind => "cpColorBlind",
        /// Black and grays, with line patterns and marker shapes set apart
        /// (for print).
        Monochrome => "cpMonochrome",
        /// Eight steps of a perceptually uniform scale.
        Viridis => "cpViridis",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_through_the_columns() {
        let mut s = ChartSeries::default();
        let lines = vec![
            "Jan=12".to_string(),
            "Feb=7.5".into(),
            "3".into(),
            "bad".into(),
            "Mar=4;clRed".into(),
        ];
        s.set_values(lines.clone());
        assert_eq!(s.values(), lines, "the text a form was loaded from is kept");
        let p = s.points();
        assert_eq!(p.len(), 4);
        assert_eq!((p[1].x, p[1].y, p[1].label.as_str()), (1.0, 7.5, "Feb"));
        assert_eq!(p[3].color, Some(Color::RED));
        // Changed by code: written from the columns.
        s.add_xy(10.0, 2.0);
        let v = s.values();
        assert_eq!(v.len(), 5);
        assert_eq!(v[4], "10=2");
        assert_eq!(v[0], "Jan=12");
        let mut t = ChartSeries::default();
        t.set_values(v);
        assert_eq!(t.points().len(), 5);
    }

    #[test]
    fn extra_columns_are_properties() {
        use ccl::reflect::{Reflect, Value};
        let mut s = ChartSeries::default();
        s.set_values(vec!["1=2".into(), "2=3".into()]);
        s.set_prop("YError", Value::List(vec!["0.5".into(), "0.1,0.2".into()]))
            .unwrap();
        assert_eq!(s.data.yerr(), &[(0.5, 0.5), (0.1, 0.2)]);
        assert_eq!(
            s.get_prop("YError").unwrap().as_list().unwrap(),
            vec!["0.5".to_string(), "0.1,0.2".into()]
        );
        s.set_prop("Values", Value::List(vec!["1=5".into(), "2=6".into()]))
            .unwrap();
        assert_eq!(
            s.data.yerr().len(),
            2,
            "the errors stay when the values change"
        );
    }

    #[test]
    fn axes_title_and_marks() {
        let mut a = ChartAxis {
            title: "Voltage".into(),
            units: "V".into(),
            ..Default::default()
        };
        assert_eq!(a.full_title(), "Voltage (V)");
        a.number_format = NumberFormat::SI;
        assert_eq!(a.mark_for(0.0015, 0.0005, None), "1.5m");
        a.marks_format = "%.1f".into();
        assert_eq!(a.mark_for(2.0, 0.5, None), "2.0");
        let d = ChartAxis {
            date_time: true,
            ..Default::default()
        };
        assert_eq!(d.mark_for(45292.0, 1.0, Some("yyyy-mm")), "2024-01");
    }
}
