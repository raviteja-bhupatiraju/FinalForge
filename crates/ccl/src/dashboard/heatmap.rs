//! `HeatMap`: a grid of values colored by a scale (activity by weekday
//! and hour, error rates by service and region), with row and column
//! labels, a legend, the value in each cell, hover and keyboard
//! selection.
//!
//! ```text
//! object HeatMap1: HeatMap
//!   RowLabels.Strings = ('Mon' 'Tue' 'Wed')
//!   ColumnLabels.Strings = ('8 am' '9 am' '10 am')
//!   Values.Strings = ('3 5 2' '4 8 6' '1 - 7')
//!   ValueFormat = '0'
//! end
//! ```
//!
//! `Values` holds a line per row, numbers separated by spaces, commas or
//! semicolons; `-` (or anything that is not a number) is a missing cell,
//! drawn empty.  A `ListBinding` fills the map from a list or dataset:
//! each row's numeric columns are the values, its first text column the
//! row label, the column captions the column labels.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, TextMetrics, round_rect_path};
use crate::messages::*;
use crate::types::*;

use super::{diverging_color, format_value, muted_text_color, sequential_color};

crate::ccl_enum! {
    /// `HeatMapColorScale`: one hue from light to dark (magnitudes), or two
    /// hues around a neutral midpoint (above and below `Midpoint`).
    #[derive(Default)]
    pub enum HeatMapColorScale {
        #[default]
        Sequential => "hcsSequential",
        Diverging => "hcsDiverging",
    }
}

crate::ccl_enum! {
    /// `HeatMapLegend`: where the color scale's legend goes.
    #[derive(Default)]
    pub enum HeatMapLegend {
        None => "hlNone",
        #[default]
        Right => "hlRight",
        Bottom => "hlBottom",
    }
}

/// `OnCellClick` / `OnSelectCell`: the cell, and its value (`NaN` when
/// missing).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatMapCellArgs {
    pub row: i32,
    pub col: i32,
    pub value: f64,
}

/// Where the parts of a heat map go, in client coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatMapLayout {
    /// The cells' area (labels outside it).
    pub grid: Rect,
    pub rows: usize,
    pub cols: usize,
    /// The row labels' column, left of `grid`.
    pub row_labels: Rect,
    /// The column labels' row, above `grid`.
    pub col_labels: Rect,
    /// The legend's color bar (empty without a legend).
    pub legend_bar: Rect,
    /// Where its minimum and maximum labels go.
    pub legend_min: Rect,
    pub legend_max: Rect,
}

impl HeatMapLayout {
    /// The rectangle of cell (`row`, `col`), the gap left out.
    pub fn cell_rect(&self, row: usize, col: usize, gap: i32) -> Rect {
        if self.rows == 0 || self.cols == 0 {
            return Rect::default();
        }
        let g = self.grid;
        let x = |c: usize| g.left + (g.width() as i64 * c as i64 / self.cols as i64) as i32;
        let y = |r: usize| g.top + (g.height() as i64 * r as i64 / self.rows as i64) as i32;
        let half = gap / 2;
        Rect::new(
            x(col) + half,
            y(row) + half,
            x(col + 1) - (gap - half),
            y(row + 1) - (gap - half),
        )
    }
}

/// `HeatMap`.  Arrow keys move the selected cell (Home/End: the row's
/// ends, Ctrl+Home/End: the corners), a click selects and fires
/// `OnCellClick`; hovering shows the cell's row, column and value in a
/// callout.
#[derive(Debug)]
pub struct HeatMap {
    pub ctl: ControlBase,
    pub(crate) row_labels: Vec<String>,
    pub(crate) column_labels: Vec<String>,
    values: Vec<Vec<f64>>,
    pub(crate) color_scale: HeatMapColorScale,
    pub(crate) auto_range: bool,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) midpoint: f64,
    pub(crate) show_values: bool,
    pub(crate) value_format: String,
    pub(crate) cell_gap: i32,
    pub(crate) cell_radius: i32,
    pub(crate) legend: HeatMapLegend,
    pub(crate) show_hover: bool,
    selected: Option<(usize, usize)>,
    hot: Option<(usize, usize)>,
    pub on_cell_click: Event<HeatMapCellArgs>,
    pub on_select_cell: Event<HeatMapCellArgs>,
}

impl Default for HeatMap {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(420, 220);
        ctl.tab_stop = true;
        HeatMap {
            ctl,
            row_labels: Vec::new(),
            column_labels: Vec::new(),
            values: Vec::new(),
            color_scale: HeatMapColorScale::Sequential,
            auto_range: true,
            min: 0.0,
            max: 100.0,
            midpoint: 0.0,
            show_values: true,
            value_format: String::new(),
            cell_gap: 2,
            cell_radius: 3,
            legend: HeatMapLegend::Right,
            show_hover: true,
            selected: None,
            hot: None,
            on_cell_click: Event::new(),
            on_select_cell: Event::new(),
        }
    }
}

/// A row of `Values` text: numbers, a non-number is a missing cell.
fn parse_row(line: &str) -> Vec<f64> {
    line.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .unwrap_or(f64::NAN)
        })
        .collect()
}

fn row_text(row: &[f64]) -> String {
    row.iter()
        .map(|v| {
            if v.is_finite() {
                format_value(*v, "")
            } else {
                "-".into()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const SAMPLE_ROWS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const SAMPLE_COLS: [&str; 10] = [
    "8a", "9a", "10a", "11a", "12p", "1p", "2p", "3p", "4p", "5p",
];

/// The designer's sample: visits by weekday and hour.
fn sample() -> (Vec<String>, Vec<String>, Vec<Vec<f64>>) {
    let values = (0..7)
        .map(|r| {
            (0..10)
                .map(|c| {
                    let weekend = if r >= 5 { 0.45 } else { 1.0 };
                    let peak = (-((c as f64 - 3.5) / 2.6).powi(2)).exp()
                        + 0.55 * (-((c as f64 - 7.5) / 1.8).powi(2)).exp();
                    ((12.0 + 80.0 * peak * weekend + ((r * 7 + c * 3) % 9) as f64) as i64) as f64
                })
                .collect()
        })
        .collect();
    (
        SAMPLE_ROWS.iter().map(|s| s.to_string()).collect(),
        SAMPLE_COLS.iter().map(|s| s.to_string()).collect(),
        values,
    )
}

impl HeatMap {
    crate::property! {
        /// `ColorScale`: sequential (one hue) or diverging (two hues).
        color_scale, set_color_scale: HeatMapColorScale => Dirty::PAINT;
        /// `ShowValues`: each cell shows its value.
        show_values, set_show_values: bool => Dirty::PAINT;
        /// `CellGap`: the space between cells (pixels).
        cell_gap, set_cell_gap: i32 => Dirty::PAINT;
        /// `CellRadius`: the cells' corner radius (0: square).
        cell_radius, set_cell_radius: i32 => Dirty::PAINT;
        /// `Legend`: right of the cells, below them, or none.
        legend, set_legend: HeatMapLegend => Dirty::PAINT;
        /// `ShowHover`: hovering a cell shows its value in a callout.
        show_hover, set_show_hover: bool => Dirty::PAINT;
    }
    /// `RowLabels`.
    pub fn row_labels(&self) -> &[String] {
        &self.row_labels
    }
    pub fn set_row_labels<S: Into<String>>(&mut self, labels: impl IntoIterator<Item = S>) {
        self.row_labels = labels.into_iter().map(Into::into).collect();
        self.ctl.invalidate();
    }
    /// `ColumnLabels`.
    pub fn column_labels(&self) -> &[String] {
        &self.column_labels
    }
    pub fn set_column_labels<S: Into<String>>(&mut self, labels: impl IntoIterator<Item = S>) {
        self.column_labels = labels.into_iter().map(Into::into).collect();
        self.ctl.invalidate();
    }
    /// The values, a row each (`NaN`: a missing cell).
    pub fn values(&self) -> &[Vec<f64>] {
        &self.values
    }
    pub fn set_values(&mut self, rows: Vec<Vec<f64>>) {
        self.values = rows;
        self.clamp_selection();
        self.ctl.invalidate();
    }
    /// The value of a cell (`None`: outside the grid or missing).
    pub fn value(&self, row: usize, col: usize) -> Option<f64> {
        self.values
            .get(row)?
            .get(col)
            .copied()
            .filter(|v| v.is_finite())
    }
    /// Sets a cell's value, growing the grid as needed.
    pub fn set_value(&mut self, row: usize, col: usize, v: f64) {
        if self.values.len() <= row {
            self.values.resize(row + 1, Vec::new());
        }
        let r = &mut self.values[row];
        if r.len() <= col {
            r.resize(col + 1, f64::NAN);
        }
        r[col] = v;
        self.ctl.invalidate();
    }
    /// `AutoRange`: the scale runs from the smallest to the largest value
    /// (else from `Min` to `Max`).
    pub fn auto_range(&self) -> bool {
        self.auto_range
    }
    pub fn set_auto_range(&mut self, v: bool) {
        self.auto_range = v;
        self.ctl.invalidate();
    }
    /// `Min` and `Max`: the scale's ends when not `AutoRange`.
    pub fn set_range(&mut self, min: f64, max: f64) {
        self.min = min;
        self.max = max;
        self.auto_range = false;
        self.ctl.invalidate();
    }
    /// `Midpoint`: the neutral value of a diverging scale.
    pub fn midpoint(&self) -> f64 {
        self.midpoint
    }
    pub fn set_midpoint(&mut self, v: f64) {
        self.midpoint = v;
        self.ctl.invalidate();
    }
    /// `ValueFormat`: a `FormatFloat` pattern for the cells, the legend and
    /// the callout (see [`super::format_value`]).
    pub fn value_format(&self) -> &str {
        &self.value_format
    }
    pub fn set_value_format(&mut self, f: impl Into<String>) {
        self.value_format = f.into();
        self.ctl.invalidate();
    }
    /// The number of rows and columns.
    pub fn dimensions(&self) -> (usize, usize) {
        let (rl, cl, v) = (
            self.row_labels.len(),
            self.column_labels.len(),
            &self.values,
        );
        (
            v.len().max(rl),
            v.iter().map(Vec::len).max().unwrap_or(0).max(cl),
        )
    }
    fn shows_sample(&self) -> bool {
        self.values.is_empty() && self.ctl.base.is_designing()
    }
    /// What is drawn: the data, or the designer's sample.
    fn view(&self) -> (Vec<String>, Vec<String>, Vec<Vec<f64>>) {
        if self.shows_sample() {
            return sample();
        }
        (
            self.row_labels.clone(),
            self.column_labels.clone(),
            self.values.clone(),
        )
    }
    /// The scale's ends: `Min`/`Max`, or the values' range.
    pub fn range(&self) -> (f64, f64) {
        let (_, _, values) = self.view();
        if !self.auto_range {
            return (self.min.min(self.max), self.max.max(self.min));
        }
        let mut it = values.iter().flatten().copied().filter(|v| v.is_finite());
        let Some(first) = it.next() else {
            return (0.0, 1.0);
        };
        let (lo, hi) = it.fold((first, first), |(a, b), v| (a.min(v), b.max(v)));
        if self.color_scale == HeatMapColorScale::Diverging {
            // Symmetric around the midpoint, so that it is the neutral gray.
            let d = (hi - self.midpoint)
                .abs()
                .max((lo - self.midpoint).abs())
                .max(1e-12);
            return (self.midpoint - d, self.midpoint + d);
        }
        if hi - lo < 1e-12 {
            (lo - 0.5, hi + 0.5)
        } else {
            (lo, hi)
        }
    }
    /// Where `v` is on the scale: 0..=1.
    pub fn scale_position(&self, v: f64) -> f64 {
        let (lo, hi) = self.range();
        if hi - lo < 1e-12 {
            0.5
        } else {
            ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
        }
    }
    /// The color of value `v`.
    pub fn color_of(&self, v: f64) -> Color {
        let t = self.scale_position(v);
        match self.color_scale {
            HeatMapColorScale::Sequential => sequential_color(t),
            HeatMapColorScale::Diverging => diverging_color(t),
        }
    }
    /// `SelectedRow` / `SelectedCol`: the selected cell.
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.selected
    }
    /// Selects a cell from code (no event).
    pub fn set_selected(&mut self, cell: Option<(usize, usize)>) {
        self.selected = cell;
        self.clamp_selection();
        self.ctl.invalidate();
    }
    fn clamp_selection(&mut self) {
        let (rows, cols) = self.dimensions();
        if let Some((r, c)) = self.selected
            && (rows == 0 || cols == 0 || r >= rows || c >= cols)
        {
            self.selected = (rows > 0 && cols > 0).then(|| (r.min(rows - 1), c.min(cols - 1)));
        }
    }
    /// The hovered cell.
    pub fn hot(&self) -> Option<(usize, usize)> {
        self.hot
    }
    /// The text a cell's callout (and a screen reader) gets:
    /// `Row · Column: value`.
    pub fn cell_text(&self, row: usize, col: usize) -> String {
        let (rl, cl, values) = self.view();
        let r = rl
            .get(row)
            .cloned()
            .unwrap_or_else(|| format!("Row {}", row + 1));
        let c = cl
            .get(col)
            .cloned()
            .unwrap_or_else(|| format!("Column {}", col + 1));
        let v = values
            .get(row)
            .and_then(|x| x.get(col))
            .copied()
            .filter(|v| v.is_finite());
        format!(
            "{r} · {c}: {}",
            v.map_or("no value".to_string(), |v| format_value(
                v,
                &self.value_format
            ))
        )
    }
    /// The parts' places for client size `w` x `h` in `font`.
    pub fn layout_with(&self, m: &dyn TextMetrics, font: &Font, w: i32, h: i32) -> HeatMapLayout {
        let (rl, cl, values) = self.view();
        let rows = values.len().max(rl.len());
        let cols = values.iter().map(Vec::len).max().unwrap_or(0).max(cl.len());
        let th = m.text_height(font);
        // Room for the focus ring around the outer cells.
        let pad = 3;
        let label_w = rl
            .iter()
            .map(|s| m.text_width(s, font))
            .max()
            .map_or(0, |w| w + 10);
        let header_h = if cl.is_empty() { 0 } else { th + 6 };
        let (lo, hi) = self.range();
        let (min_t, max_t) = (
            format_value(lo, &self.value_format),
            format_value(hi, &self.value_format),
        );
        let legend_label_w = m.text_width(&min_t, font).max(m.text_width(&max_t, font));
        let mut grid = Rect::new(pad + label_w, pad + header_h, w - pad, h - pad);
        let (mut bar, mut lmin, mut lmax) = (Rect::default(), Rect::default(), Rect::default());
        match self.legend {
            HeatMapLegend::Right => {
                let lw = 12 + 6 + legend_label_w;
                grid.right -= lw + 14;
                bar = Rect::new(grid.right + 14, grid.top, grid.right + 26, grid.bottom);
                lmax = Rect::new(bar.right + 6, bar.top, w - pad, bar.top + th);
                lmin = Rect::new(bar.right + 6, bar.bottom - th, w - pad, bar.bottom);
            }
            HeatMapLegend::Bottom => {
                grid.bottom -= 10 + th + 14;
                let bw = grid.width().clamp(0, 240);
                bar = Rect::bounds(grid.right - bw, grid.bottom + 12, bw, 10);
                // Both labels under the bar's ends.
                lmin = Rect::new(
                    bar.left,
                    bar.bottom + 2,
                    bar.left + legend_label_w.max(1),
                    bar.bottom + 2 + th,
                );
                lmax = Rect::new(
                    bar.right - legend_label_w.max(1),
                    bar.bottom + 2,
                    bar.right,
                    bar.bottom + 2 + th,
                );
            }
            HeatMapLegend::None => {}
        }
        if grid.right < grid.left {
            grid.right = grid.left;
        }
        if grid.bottom < grid.top {
            grid.bottom = grid.top;
        }
        HeatMapLayout {
            grid,
            rows,
            cols,
            row_labels: Rect::new(pad, grid.top, grid.left - 4, grid.bottom),
            col_labels: Rect::new(grid.left, pad, grid.right, grid.top),
            legend_bar: bar,
            legend_min: lmin,
            legend_max: lmax,
        }
    }
    /// The layout at the control's size.
    pub fn layout(&self, app: &App) -> HeatMapLayout {
        let font = app.effective_font(self.ctl.base.id());
        self.layout_with(app.metrics(), &font, self.ctl.width(), self.ctl.height())
    }
    /// The cell at client point (`x`, `y`) (gaps belong to their cell).
    pub fn cell_at(&self, app: &App, x: i32, y: i32) -> Option<(usize, usize)> {
        let l = self.layout(app);
        let g = l.grid;
        if l.rows == 0
            || l.cols == 0
            || !g.contains(Point::new(x, y))
            || g.width() <= 0
            || g.height() <= 0
        {
            return None;
        }
        let c = ((x - g.left) as i64 * l.cols as i64 / g.width() as i64) as usize;
        let r = ((y - g.top) as i64 * l.rows as i64 / g.height() as i64) as usize;
        Some((r.min(l.rows - 1), c.min(l.cols - 1)))
    }
    /// The rectangle of a cell in client coordinates.
    pub fn cell_rect(&self, app: &App, row: usize, col: usize) -> Rect {
        self.layout(app).cell_rect(row, col, self.cell_gap.max(0))
    }
    fn args(&self, (row, col): (usize, usize)) -> HeatMapCellArgs {
        HeatMapCellArgs {
            row: row as i32,
            col: col as i32,
            value: self.value(row, col).unwrap_or(f64::NAN),
        }
    }
    /// Selects a cell as the keyboard does: `OnSelectCell` when it changed.
    pub fn select_cell(&mut self, app: &mut App, row: usize, col: usize) {
        let (rows, cols) = self.dimensions();
        if rows == 0 || cols == 0 {
            return;
        }
        let cell = (row.min(rows - 1), col.min(cols - 1));
        if self.selected == Some(cell) {
            return;
        }
        self.selected = Some(cell);
        self.ctl.invalidate();
        let mut a = self.args(cell);
        crate::fire!(self.on_select_cell, app, self, &mut a);
    }
    fn set_hot(&mut self, app: &mut App, hot: Option<(usize, usize)>) {
        if hot == self.hot {
            return;
        }
        self.hot = hot;
        self.ctl.invalidate();
        // The status bar's hint (`Application.Hint`) follows the cell.
        match hot {
            Some((r, c)) => {
                let t = self.cell_text(r, c);
                app.set_hint(&t);
            }
            None => app.set_hint(""),
        }
    }
}

crate::impl_component!(HeatMap, class = "HeatMap", control = ctl);
impl Component for HeatMap {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// A `ListBinding` fills the map: per row, the columns that hold numbers
/// are the values and the first that does not is the row's label; the
/// captions of the value columns label the columns.  The selection
/// follows the current row.
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for HeatMap {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let ncols = items
            .rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(items.captions.len());
        // A column is numeric when every non-empty text in it parses.
        let numeric: Vec<bool> = (0..ncols)
            .map(|c| {
                let mut any = false;
                let all = items.rows.iter().all(|r| {
                    let t = r.get(c).map_or("", |s| s.trim());
                    if t.is_empty() {
                        return true;
                    }
                    any = true;
                    t.parse::<f64>().is_ok()
                });
                all && any
            })
            .collect();
        let label_col = (0..ncols).find(|c| !numeric[*c]);
        self.column_labels = (0..ncols)
            .filter(|c| numeric[*c])
            .map(|c| items.captions.get(c).cloned().unwrap_or_default())
            .collect();
        if self.column_labels.iter().all(String::is_empty) {
            self.column_labels.clear();
        }
        self.row_labels = match label_col {
            Some(lc) => items
                .rows
                .iter()
                .map(|r| r.get(lc).cloned().unwrap_or_default())
                .collect(),
            None => Vec::new(),
        };
        self.values = items
            .rows
            .iter()
            .map(|r| {
                (0..ncols)
                    .filter(|c| numeric[*c])
                    .map(|c| {
                        r.get(c)
                            .and_then(|t| t.trim().parse::<f64>().ok())
                            .unwrap_or(f64::NAN)
                    })
                    .collect()
            })
            .collect();
        self.clamp_selection();
        self.ctl.invalidate();
    }
    fn bound_index(&self) -> Option<usize> {
        self.selected.map(|s| s.0)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let col = self.selected.map_or(0, |s| s.1);
        self.set_selected(row.map(|r| (r, col)));
    }
}

/// Black or white, whichever reads better on `back`.
fn text_on(back: Color) -> Color {
    let (r, g, b) = back.to_rgb_default();
    let lin = |v: u8| {
        let c = v as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    // Contrast against white vs black: white wins below about 0.18.
    if l > 0.18 {
        Color::Rgb(0x14, 0x14, 0x14)
    } else {
        Color::WHITE
    }
}

impl Control for HeatMap {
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
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        if let Some((r, c)) = self.cell_at(app, args.x, args.y) {
            self.select_cell(app, r, c);
            let mut a = self.args((r, c));
            crate::fire!(self.on_cell_click, app, self, &mut a);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.cell_at(app, args.x, args.y);
        self.set_hot(app, hot);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.set_hot(app, None);
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let (rows, cols) = self.dimensions();
        if rows == 0 || cols == 0 {
            return;
        }
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let Some(key) = args.key else { return };
        let (r, c) = match self.selected {
            Some(s) => s,
            // The first key selects the first cell.
            None if matches!(
                key,
                VirtualKey::LEFT
                    | VirtualKey::RIGHT
                    | VirtualKey::UP
                    | VirtualKey::DOWN
                    | VirtualKey::HOME
                    | VirtualKey::END
            ) =>
            {
                args.key = None;
                self.select_cell(app, 0, 0);
                return;
            }
            None => return,
        };
        let to = match key {
            VirtualKey::LEFT => (r, c.saturating_sub(1)),
            VirtualKey::RIGHT => (r, (c + 1).min(cols - 1)),
            VirtualKey::UP => (r.saturating_sub(1), c),
            VirtualKey::DOWN => ((r + 1).min(rows - 1), c),
            VirtualKey::HOME if ctrl => (0, 0),
            VirtualKey::END if ctrl => (rows - 1, cols - 1),
            VirtualKey::HOME => (r, 0),
            VirtualKey::END => (r, cols - 1),
            VirtualKey::SPACE | VirtualKey::RETURN => {
                args.key = None;
                let mut a = self.args((r, c));
                crate::fire!(self.on_cell_click, app, self, &mut a);
                return;
            }
            _ => return,
        };
        args.key = None;
        self.select_cell(app, to.0, to.1);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let (rl, cl, values) = self.view();
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if c.character_cell().is_some() {
            // One line per row: label, then the values.
            let mut y = 0;
            if !cl.is_empty() {
                c.text_out(
                    Point::new(0, 0),
                    &format!("      {}", cl.join(" ")),
                    &info.font,
                    text,
                );
                y += c.text_height(&info.font);
            }
            for (i, row) in values.iter().enumerate() {
                let line = format!(
                    "{:<5} {}",
                    rl.get(i).map_or("", |s| s.as_str()),
                    row.iter()
                        .map(|v| if v.is_finite() {
                            format_value(*v, &self.value_format)
                        } else {
                            "-".into()
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                c.text_out(Point::new(0, y), &line, &info.font, text);
                y += c.text_height(&info.font);
            }
            return;
        }
        let l = self.layout_with(c, &info.font, w, h);
        let hc = crate::visuals::hc();
        let muted = if info.enabled {
            muted_text_color()
        } else {
            Color::GRAY_TEXT
        };
        let gap = self.cell_gap.max(0);
        // Column labels, centered over their cells (clipped to them).
        for (i, s) in cl.iter().enumerate().take(l.cols) {
            let cr = l.cell_rect(0, i, gap);
            let r = Rect::new(
                cr.left - gap / 2,
                l.col_labels.top,
                cr.right + (gap - gap / 2),
                l.col_labels.bottom - 2,
            );
            c.text_rect(
                r,
                s,
                &info.font,
                muted,
                Alignment::Center,
                TextLayout::Bottom,
            );
        }
        for (i, s) in rl.iter().enumerate().take(l.rows) {
            let cr = l.cell_rect(i, 0, gap);
            let r = Rect::new(l.row_labels.left, cr.top, l.row_labels.right - 4, cr.bottom);
            c.text_rect(
                r,
                s,
                &info.font,
                muted,
                Alignment::RightJustify,
                TextLayout::Center,
            );
        }
        let radius = self.cell_radius.max(0) as f64;
        let mut small = info.font.clone();
        if small.size > 1 {
            small.size -= 1;
        }
        let th = c.text_height(&small);
        let surface = info.color;
        for r in 0..l.rows {
            for col in 0..l.cols {
                let cr = l.cell_rect(r, col, gap);
                if cr.width() <= 0 || cr.height() <= 0 {
                    continue;
                }
                let v = values
                    .get(r)
                    .and_then(|x| x.get(col))
                    .copied()
                    .filter(|v| v.is_finite());
                let path = |rr: Rect| {
                    round_rect_path(
                        rr.left as f64,
                        rr.top as f64,
                        rr.right as f64,
                        rr.bottom as f64,
                        radius.min(rr.width() as f64 / 2.0),
                        radius.min(rr.height() as f64 / 2.0),
                    )
                };
                let hot = self.hot == Some((r, col)) && info.enabled;
                match v {
                    None => {
                        // Missing: an outline only.
                        let line = if hc {
                            Color::GRAY_TEXT
                        } else {
                            super::grid_color()
                        };
                        c.fill_path(&[path(cr)], line, FillRule::NonZero);
                        c.fill_path(&[path(cr.inflate(-1, -1))], surface, FillRule::NonZero);
                    }
                    Some(v) if hc => {
                        // No color scale in high contrast: the value as a
                        // bar filling the cell from the bottom, framed.
                        let t = self.scale_position(v);
                        c.fill_path(
                            &[path(cr)],
                            if hot {
                                Color::HIGHLIGHT
                            } else {
                                Color::WINDOW_TEXT
                            },
                            FillRule::NonZero,
                        );
                        c.fill_path(
                            &[path(cr.inflate(-1, -1))],
                            Color::WINDOW,
                            FillRule::NonZero,
                        );
                        let inner = cr.inflate(-2, -2);
                        let bh = (inner.height() as f64 * t).round() as i32;
                        if bh > 0 {
                            c.fill_rect(
                                Rect::new(inner.left, inner.bottom - bh, inner.right, inner.bottom),
                                Color::HIGHLIGHT,
                            );
                        }
                    }
                    Some(v) => {
                        let mut fill = self.color_of(v);
                        if !info.enabled {
                            fill = crate::graphics::blend_colors(fill, surface, 0.6);
                        }
                        c.fill_path(&[path(cr)], fill, FillRule::NonZero);
                        if hot {
                            // A ring in the text color marks the hovered cell.
                            let ring = Color::WINDOW_TEXT;
                            let outer = path(cr);
                            let mut inner = path(cr.inflate(-2, -2));
                            inner.reverse();
                            c.fill_path(&[outer, inner], ring, FillRule::NonZero);
                        }
                    }
                }
                if self.show_values
                    && let Some(v) = v
                {
                    let s = format_value(v, &self.value_format);
                    let tw = c.text_width(&s, &small);
                    if tw + 4 <= cr.width() && th <= cr.height() {
                        let color = if hc {
                            Color::WINDOW_TEXT
                        } else if !info.enabled {
                            Color::GRAY_TEXT
                        } else {
                            text_on(self.color_of(v))
                        };
                        if hc {
                            // On the bar or the window: a backing keeps it legible.
                            let tr = Rect::bounds(
                                cr.left + (cr.width() - tw) / 2 - 2,
                                cr.top + (cr.height() - th) / 2,
                                tw + 4,
                                th,
                            );
                            c.fill_rect(tr, Color::WINDOW);
                        }
                        c.text_rect(cr, &s, &small, color, Alignment::Center, TextLayout::Center);
                    }
                }
            }
        }
        // The selected cell: the focus ring around it while focused, a
        // thin ring otherwise.
        if let Some((r, col)) = self.selected.filter(|_| !self.shows_sample()) {
            let cr = l.cell_rect(r, col, gap);
            if crate::visuals::focus_visible(info) {
                crate::visuals::draw_focus_ring(c, cr.inflate(2, 2), self.cell_radius.max(0) + 2);
            } else {
                let ring = if hc {
                    Color::HIGHLIGHT
                } else {
                    Color::WINDOW_TEXT
                };
                let outer = round_rect_path(
                    cr.left as f64 - 1.0,
                    cr.top as f64 - 1.0,
                    cr.right as f64 + 1.0,
                    cr.bottom as f64 + 1.0,
                    radius + 1.0,
                    radius + 1.0,
                );
                let mut inner = round_rect_path(
                    cr.left as f64 + 1.0,
                    cr.top as f64 + 1.0,
                    cr.right as f64 - 1.0,
                    cr.bottom as f64 - 1.0,
                    (radius - 1.0).max(0.0),
                    (radius - 1.0).max(0.0),
                );
                inner.reverse();
                c.fill_path(&[outer, inner], ring, FillRule::NonZero);
            }
        } else if crate::visuals::focus_visible(info) {
            crate::visuals::draw_focus_ring(c, l.grid.inflate(2, 2), 4);
        }
        // The legend: the scale as a gradient with its ends' values.
        if self.legend != HeatMapLegend::None && !l.legend_bar.is_empty() {
            let b = l.legend_bar;
            let vertical = self.legend == HeatMapLegend::Right;
            let steps = if vertical { b.height() } else { b.width() };
            if hc {
                c.fill_rect(b, Color::WINDOW);
                // Empty to full, as the cells' bars: low to high, left to
                // right or bottom to top.
                let pts = if vertical {
                    vec![
                        (b.left as f64, b.bottom as f64),
                        (b.left as f64, b.top as f64),
                        (b.right as f64, b.top as f64),
                    ]
                } else {
                    vec![
                        (b.left as f64, b.bottom as f64),
                        (b.right as f64, b.bottom as f64),
                        (b.right as f64, b.top as f64),
                    ]
                };
                c.fill_path(&[pts], Color::HIGHLIGHT, FillRule::NonZero);
                c.frame_rect(b, Color::WINDOW_TEXT);
            } else {
                let (lo, hi) = self.range();
                for i in 0..steps.max(0) {
                    let t = (i as f64 + 0.5) / steps.max(1) as f64;
                    let v = lo + (hi - lo) * if vertical { 1.0 - t } else { t };
                    let col = self.color_of(v);
                    let r = if vertical {
                        Rect::new(b.left, b.top + i, b.right, b.top + i + 1)
                    } else {
                        Rect::new(b.left + i, b.top, b.left + i + 1, b.bottom)
                    };
                    c.fill_rect(r, col);
                }
            }
            let (lo, hi) = self.range();
            let (lt, ht) = (
                format_value(lo, &self.value_format),
                format_value(hi, &self.value_format),
            );
            if vertical {
                c.text_rect(
                    l.legend_max,
                    &ht,
                    &small,
                    muted,
                    Alignment::LeftJustify,
                    TextLayout::Top,
                );
                c.text_rect(
                    l.legend_min,
                    &lt,
                    &small,
                    muted,
                    Alignment::LeftJustify,
                    TextLayout::Bottom,
                );
                if self.color_scale == HeatMapColorScale::Diverging {
                    let mid = Rect::new(
                        l.legend_max.left,
                        (b.top + b.bottom) / 2 - th / 2,
                        l.legend_max.right,
                        (b.top + b.bottom) / 2 + th - th / 2,
                    );
                    c.text_rect(
                        mid,
                        &format_value(self.midpoint, &self.value_format),
                        &small,
                        muted,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
            } else {
                c.text_rect(
                    Rect::new(b.left, b.bottom + 2, b.right, b.bottom + 2 + th),
                    &lt,
                    &small,
                    muted,
                    Alignment::LeftJustify,
                    TextLayout::Top,
                );
                c.text_rect(
                    Rect::new(b.left, b.bottom + 2, b.right, b.bottom + 2 + th),
                    &ht,
                    &small,
                    muted,
                    Alignment::RightJustify,
                    TextLayout::Top,
                );
            }
        }
        // The hovered cell's callout, above the cell (below near the top).
        if self.show_hover
            && info.enabled
            && let Some((r, col)) = self.hot
        {
            let s = self.cell_text(r, col);
            let cr = l.cell_rect(r, col, gap);
            let (tw, th) = (c.text_width(&s, &info.font), c.text_height(&info.font));
            let (bw, bh) = (tw + 16, th + 10);
            let x = ((cr.left + cr.right) / 2 - bw / 2).clamp(2, (w - bw - 2).max(2));
            let above = cr.top - bh - 6 >= 0;
            let y = if above {
                cr.top - bh - 6
            } else {
                cr.bottom + 6
            };
            let bubble = Rect::bounds(x, y, bw, bh);
            let (back, fore, line) = if hc {
                (Color::WINDOW, Color::WINDOW_TEXT, Color::WINDOW_TEXT)
            } else {
                // Inverted: dark on a light style, light on a dark one.
                let back = crate::graphics::themed_color(
                    Color::Rgb(0x24, 0x24, 0x24),
                    Color::WINDOW_TEXT,
                    Color::WINDOW,
                    0.08,
                );
                (
                    back,
                    crate::graphics::themed_color(Color::WHITE, Color::WINDOW, Color::WINDOW, 0.0),
                    back,
                )
            };
            let p = round_rect_path(
                bubble.left as f64,
                bubble.top as f64,
                bubble.right as f64,
                bubble.bottom as f64,
                5.0,
                5.0,
            );
            c.fill_path(&[p], line, FillRule::NonZero);
            if hc {
                let p = round_rect_path(
                    bubble.left as f64 + 1.0,
                    bubble.top as f64 + 1.0,
                    bubble.right as f64 - 1.0,
                    bubble.bottom as f64 - 1.0,
                    4.0,
                    4.0,
                );
                c.fill_path(&[p], back, FillRule::NonZero);
            }
            c.text_rect(
                bubble,
                &s,
                &info.font,
                fore,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

crate::published! {
    impl HeatMap {
        @base ctl;
        RowLabels: Strings { get(s) s.row_labels.clone(); set(s, v) s.set_row_labels(v); }
        ColumnLabels: Strings { get(s) s.column_labels.clone(); set(s, v) s.set_column_labels(v); }
        Values: Strings { get(s) s.values.iter().map(|r| row_text(r)).collect::<Vec<String>>(); set(s, v) s.set_values(v.iter().map(|l| parse_row(l)).collect()); }
        ColorScale: Ident (color_scale, set_color_scale);
        AutoRange: Bool (auto_range, set_auto_range);
        Min: Float { get(s) s.min; set(s, v) { s.min = v; s.ctl.invalidate(); }; }
        Max: Float { get(s) s.max; set(s, v) { s.max = v; s.ctl.invalidate(); }; }
        Midpoint: Float (midpoint, set_midpoint);
        ShowValues: Bool (show_values, set_show_values);
        ValueFormat: Str { get(s) s.value_format.clone(); set(s, v) s.set_value_format(v); }
        CellGap: Int (cell_gap, set_cell_gap);
        CellRadius: Int (cell_radius, set_cell_radius);
        Legend: Ident (legend, set_legend);
        ShowHover: Bool (show_hover, set_show_hover);
        #[nostore] SelectedRow: Int { get(s) s.selected.map_or(-1, |c| c.0 as i64); set(s, v) { let v: i64 = v; let col = s.selected.map_or(0, |c| c.1); s.set_selected(usize::try_from(v).ok().map(|r| (r, col))); }; }
        #[nostore] SelectedCol: Int { get(s) s.selected.map_or(-1, |c| c.1 as i64); set(s, v) { let v: i64 = v; let row = s.selected.map_or(0, |c| c.0); s.set_selected(usize::try_from(v).ok().map(|c| (row, c))); }; }
        OnCellClick: Event (on_cell_click);
        OnSelectCell: Event (on_select_cell);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<HeatMap>();
    crate::event::register_args_type::<HeatMapCellArgs>("ccl::dashboard::heatmap::HeatMapCellArgs");
    #[cfg(feature = "accessibility")]
    register_accessibility();
}

#[cfg(feature = "accessibility")]
fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<HeatMap>(|h, _app, info| {
        info.role = R::Table;
        let (rows, cols) = h.dimensions();
        if info.description.is_empty() {
            let (lo, hi) = h.range();
            info.description = format!(
                "{rows} rows, {cols} columns, values from {} to {}",
                format_value(lo, &h.value_format),
                format_value(hi, &h.value_format)
            );
        }
        if let Some((r, c)) = h.selected {
            info.value = Some(h.cell_text(r, c));
        }
    });
    set_class_accessible_items::<HeatMap>(|h, app, out| {
        let (rows, cols) = h.dimensions();
        let l = h.layout(app);
        for r in 0..rows.min(200) {
            let name = h
                .row_labels
                .get(r)
                .cloned()
                .unwrap_or_else(|| format!("Row {}", r + 1));
            let mut row = AccessibleItem::new((r as u32) << 12 | 0xFFF, R::Row, name);
            for c in 0..cols.min(0xFFF) {
                let mut cell =
                    AccessibleItem::new((r as u32) << 12 | c as u32, R::Cell, h.cell_text(r, c))
                        .with_bounds(l.cell_rect(r, c, h.cell_gap.max(0)))
                        .with_actions(AccessActions::CLICK);
                cell.value = h.value(r, c).map(|v| format_value(v, &h.value_format));
                cell.states.selected = h.selected == Some((r, c));
                cell.states.focused = cell.states.selected;
                row.children.push(cell);
            }
            out.push(row);
        }
    });
    set_class_accessible_action::<HeatMap>(|h, app, item, a| {
        let k = item?;
        if *a != AccessAction::Click || k & 0xFFF == 0xFFF {
            return Some(false);
        }
        h.select_cell(app, (k >> 12) as usize, (k & 0xFFF) as usize);
        Some(true)
    });
}
