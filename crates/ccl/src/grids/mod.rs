//! `StringGrid` and `DrawGrid`: grids of cells with fixed rows/columns,
//! keyboard and mouse selection, in-place editing and owner draw.
//!
//! Delphi's hierarchy (`TCustomGrid` → `TDrawGrid` → `TStringGrid`) is one
//! generic control, [`CustomGrid`]: [`StringGrid`] and [`DrawGrid`] are its
//! two classes.  The cell texts and `Objects` are allocated on the first
//! write, so a `DrawGrid` that paints its cells from `OnDrawCell` stores
//! nothing per cell.  Painting fires `OnPrepareCanvas` and `OnDrawCell`
//! (paint-time events, see [`crate::ownerdraw`]); the events that need the
//! application (`OnSelectCell`, `OnSetEditText`, `OnClick`) are ordinary.

use std::marker::PhantomData;

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::ownerdraw::{DrawCellArgs, OwnerDrawState, PaintEvent};
use crate::strings::Strings;
use crate::types::*;

pub mod args;
pub mod columns;
pub mod csv;
pub mod drawgrid;
#[cfg(feature = "grid-extras")]
pub mod extras;

pub use args::*;
pub use columns::*;
pub use csv::*;
pub use drawgrid::*;
#[cfg(feature = "grid-extras")]
pub use extras::*;

crate::ccl_enum! {
    pub enum GridOption {
        FixedVertLine => "goFixedVertLine",
        FixedHorzLine => "goFixedHorzLine",
        VertLine => "goVertLine",
        HorzLine => "goHorzLine",
        RangeSelect => "goRangeSelect",
        Editing => "goEditing",
        Tabs => "goTabs",
        RowSelect => "goRowSelect",
        AlwaysShowEditor => "goAlwaysShowEditor",
        ColSizing => "goColSizing",
        RowSizing => "goRowSizing",
        ThumbTracking => "goThumbTracking",
        ColMoving => "goColMoving",
        RowMoving => "goRowMoving",
    }
}
pub type GridOptions = EnumSet<GridOption>;

/// What makes a [`CustomGrid`] one class or the other: [`StringCells`]
/// ([`StringGrid`]) or [`DrawCells`] ([`DrawGrid`]).
pub trait GridKind: 'static + std::fmt::Debug {}

/// The [`StringGrid`] class.
#[derive(Debug)]
pub struct StringCells;
/// The [`DrawGrid`] class.
#[derive(Debug)]
pub struct DrawCells;
impl GridKind for StringCells {}
impl GridKind for DrawCells {}

/// `StringGrid`: a grid that stores a text (and an `Objects` value) per
/// cell.
pub type StringGrid = CustomGrid<StringCells>;

/// A header being pressed (a click, or the start of a column / row move).
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeaderPress {
    is_column: bool,
    index: usize,
}

/// The grid control behind [`StringGrid`] and [`DrawGrid`].
#[derive(Debug)]
pub struct CustomGrid<K: GridKind> {
    pub ctl: ControlBase,
    col_count: usize,
    row_count: usize,
    fixed_cols: usize,
    fixed_rows: usize,
    pub(crate) default_col_width: i32,
    pub(crate) default_row_height: i32,
    col_widths: Vec<Option<i32>>,
    /// Painted on a character-cell widgetset: the scrolling columns stretch to the grid's width (see `col_width`).
    fit_wide: std::cell::Cell<bool>,
    /// The vertical scroll bar's thumb being dragged: the grab offset.
    sb_drag: Option<i32>,
    /// The horizontal thumb's grab offset while it is dragged.
    hb_drag: Option<i32>,
    /// The scroll bars' thickness: 16 pixels, or a character cell (set when painting).
    bar_wh: std::cell::Cell<(i32, i32)>,
    row_heights: Vec<Option<i32>>,
    /// The alignment of each column's cells (the fixed rows are left
    /// aligned); missing: left.
    col_aligns: Vec<Alignment>,
    /// Row-major texts; empty until a cell is written.
    cells: Vec<String>,
    /// Row-major `Objects`; empty until one is set.
    objects: Vec<u64>,
    columns: Collection<GridColumn>,
    col: usize,
    row: usize,
    /// The other corner of a range selection (`goRangeSelect`).
    anchor: Option<(usize, usize)>,
    top_row: usize,
    left_col: usize,
    options: GridOptions,
    editor: Option<String>,
    edit_mask: String,
    pub(crate) fixed_color: Color,
    pub(crate) alternate_color: Color,
    pub(crate) default_drawing: bool,
    pub(crate) column_click_sorts: bool,
    /// The column sorted by a header click, and whether descending.
    sorted_by: Option<(usize, bool)>,
    pressed: Option<HeaderPress>,
    pub on_select_cell: Event<SelectCellArgs>,
    pub on_set_edit_text: Event<SetEditTextArgs>,
    pub on_selection: Event<()>,
    pub on_get_edit_text: Event<GetEditTextArgs>,
    pub on_get_edit_mask: Event<GetEditMaskArgs>,
    pub on_validate_entry: Event<ValidateEntryArgs>,
    pub on_top_left_changed: Event<()>,
    pub on_header_click: Event<HeaderClickArgs>,
    pub on_col_row_moved: Event<ColRowMovedArgs>,
    pub on_checkbox_toggled: Event<CheckboxToggledArgs>,
    pub on_button_click: Event<GridCellArgs>,
    pub on_compare_cells: Event<CompareCellsArgs>,
    /// `OnDrawCell` (paint time): draws a cell; set `handled` to skip the
    /// default text.
    pub on_draw_cell: PaintEvent<DrawCellArgs>,
    /// `OnPrepareCanvas` (paint time): a cell's colors and font.
    pub on_prepare_canvas: PaintEvent<PrepareCanvasArgs>,
    /// `OnGetCellText` (paint time, feature `grid-extras`): the text a
    /// cell shows for its stored value (WinForms `CellFormatting`).
    #[cfg(feature = "grid-extras")]
    pub on_get_cell_text: PaintEvent<CellTextArgs>,
    /// `OnSetCellText` (feature `grid-extras`): typed or pasted text
    /// becomes the stored value (WinForms `CellParsing`).
    #[cfg(feature = "grid-extras")]
    pub on_set_cell_text: Event<CellParseArgs>,
    /// `OnLinkClick` (feature `grid-extras`): a cell of a `csLink`
    /// column was clicked.
    #[cfg(feature = "grid-extras")]
    pub on_link_click: Event<GridCellArgs>,
    /// `Images` (feature `grid-extras`): what `csImage` columns draw.
    #[cfg(feature = "grid-extras")]
    pub(crate) images: Option<crate::component::ComponentId>,
    _kind: PhantomData<K>,
}

impl<K: GridKind> Default for CustomGrid<K> {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 100);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        CustomGrid {
            ctl,
            col_count: 5,
            row_count: 5,
            fixed_cols: 1,
            fixed_rows: 1,
            default_col_width: 64,
            default_row_height: 20,
            col_widths: vec![None; 5],
            fit_wide: std::cell::Cell::new(false),
            sb_drag: None,
            hb_drag: None,
            bar_wh: std::cell::Cell::new((16, 16)),
            row_heights: vec![None; 5],
            col_aligns: Vec::new(),
            cells: Vec::new(),
            objects: Vec::new(),
            columns: Collection::new(),
            col: 1,
            row: 1,
            anchor: None,
            top_row: 1,
            left_col: 1,
            options: GridOptions::of(&[
                GridOption::FixedVertLine,
                GridOption::FixedHorzLine,
                GridOption::VertLine,
                GridOption::HorzLine,
                GridOption::RangeSelect,
            ]),
            editor: None,
            edit_mask: String::new(),
            fixed_color: Color::BTN_FACE,
            alternate_color: Color::WINDOW,
            default_drawing: true,
            column_click_sorts: false,
            sorted_by: None,
            pressed: None,
            on_select_cell: Event::new(),
            on_set_edit_text: Event::new(),
            on_selection: Event::new(),
            on_get_edit_text: Event::new(),
            on_get_edit_mask: Event::new(),
            on_validate_entry: Event::new(),
            on_top_left_changed: Event::new(),
            on_header_click: Event::new(),
            on_col_row_moved: Event::new(),
            on_checkbox_toggled: Event::new(),
            on_button_click: Event::new(),
            on_compare_cells: Event::new(),
            on_draw_cell: PaintEvent::new(),
            on_prepare_canvas: PaintEvent::new(),
            #[cfg(feature = "grid-extras")]
            on_get_cell_text: PaintEvent::new(),
            #[cfg(feature = "grid-extras")]
            on_set_cell_text: Event::new(),
            #[cfg(feature = "grid-extras")]
            on_link_click: Event::new(),
            #[cfg(feature = "grid-extras")]
            images: None,
            _kind: PhantomData,
        }
    }
}

/// Re-lays a row-major `v` (`rows` rows of `old` columns) as `new`
/// columns; an unallocated (empty) `v` stays empty.
fn reshape<T: Clone + Default>(v: &mut Vec<T>, old: usize, new: usize, rows: usize) {
    if v.is_empty() || old == new {
        return;
    }
    let mut out = vec![T::default(); new * rows];
    for r in 0..rows {
        for c in 0..new.min(old) {
            if let Some(x) = v.get_mut(r * old + c) {
                out[r * new + c] = std::mem::take(x);
            }
        }
    }
    *v = out;
}

/// The cells of `v` (row-major, `cols` wide) as rows, for permuting.
fn take_rows<T: Default>(v: &mut [T], cols: usize, rows: std::ops::Range<usize>) -> Vec<Vec<T>> {
    rows.map(|r| {
        (0..cols)
            .map(|c| std::mem::take(&mut v[r * cols + c]))
            .collect()
    })
    .collect()
}

fn put_rows<T>(v: &mut [T], cols: usize, first: usize, rows: Vec<Vec<T>>) {
    for (i, row) in rows.into_iter().enumerate() {
        for (c, x) in row.into_iter().enumerate() {
            v[(first + i) * cols + c] = x;
        }
    }
}

/// Moves item `from` of `v` to `to` (a no-op when out of range).
fn move_in<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Moves item `from` of a slice to `to`, shifting the ones between.
fn move_in_slice<T>(v: &mut [T], from: usize, to: usize) {
    if from < to {
        v[from..=to].rotate_left(1);
    } else if to < from {
        v[to..=from].rotate_right(1);
    }
}

/// Orders two cell texts: numbers by value and before texts, texts
/// without case.
pub fn compare_cell_texts(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.trim().parse::<f64>().ok(), b.trim().parse::<f64>().ok()) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        // Char by char: sorting compares O(n log n) times, without allocating.
        (None, None) => a
            .chars()
            .flat_map(char::to_lowercase)
            .cmp(b.chars().flat_map(char::to_lowercase)),
    }
}

/// A stable merge sort with a fallible comparator (a user's
/// `OnCompareCells` need not be a total order, which `sort_by` may reject).
fn merge_sort(v: &mut Vec<usize>, cmp: &mut dyn FnMut(usize, usize) -> std::cmp::Ordering) {
    if v.len() <= 1 {
        return;
    }
    let mut right = v.split_off(v.len() / 2);
    merge_sort(v, cmp);
    merge_sort(&mut right, cmp);
    let left = std::mem::take(v);
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if cmp(right[j], left[i]) == std::cmp::Ordering::Less {
            v.push(right[j]);
            j += 1;
        } else {
            v.push(left[i]);
            i += 1;
        }
    }
    v.extend_from_slice(&left[i..]);
    v.extend_from_slice(&right[j..]);
}

/// The width of a cell button (ellipsis, pick list arrow).
fn button_width(m: &dyn TextMetrics) -> i32 {
    m.character_cell().map_or(16, |c| c.cx)
}

impl<K: GridKind> CustomGrid<K>
where
    CustomGrid<K>: Control,
{
    fn resize_storage(&mut self) {
        if !self.cells.is_empty() {
            self.cells
                .resize(self.col_count * self.row_count, String::new());
        }
        if !self.objects.is_empty() {
            self.objects.resize(self.col_count * self.row_count, 0);
        }
        self.col_widths.resize(self.col_count, None);
        self.row_heights.resize(self.row_count, None);
    }
    pub fn col_count(&self) -> usize {
        self.col_count
    }
    pub fn row_count(&self) -> usize {
        self.row_count
    }
    pub fn fixed_cols(&self) -> usize {
        self.fixed_cols
    }
    pub fn fixed_rows(&self) -> usize {
        self.fixed_rows
    }
    pub fn options(&self) -> GridOptions {
        self.options
    }
    pub fn set_options(&mut self, o: GridOptions) {
        self.options = o;
        if !o.contains(GridOption::RangeSelect) {
            self.anchor = None;
        }
        self.ctl.invalidate();
    }
    crate::property! {
        /// `DefaultColWidth`: the width of columns without their own width.
        default_col_width, set_default_col_width: i32 => Dirty::PAINT;
        /// `DefaultRowHeight`: the height of rows without their own height.
        default_row_height, set_default_row_height: i32 => Dirty::PAINT;
        /// `FixedColor`: the background of the fixed cells.
        fixed_color, set_fixed_color: Color => Dirty::PAINT;
        /// `AlternateColor`: the background of every other scrollable row
        /// (the grid's `Color`: no stripes).
        alternate_color, set_alternate_color: Color => Dirty::PAINT;
        /// `DefaultDrawing`: the grid fills the cells and draws their texts;
        /// off, `OnDrawCell` draws everything.
        default_drawing, set_default_drawing: bool => Dirty::PAINT;
        /// `ColumnClickSorts`: clicking a column title sorts the rows by it.
        column_click_sorts, set_column_click_sorts: bool;
    }
    /// `ColCount := n`, keeping existing cell contents.
    pub fn set_col_count(&mut self, n: usize) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        let n = n.max(1);
        reshape(&mut self.cells, self.col_count, n, self.row_count);
        reshape(&mut self.objects, self.col_count, n, self.row_count);
        self.col_count = n;
        self.resize_storage();
        self.clamp_selection();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    pub fn set_row_count(&mut self, n: usize) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        let n = n.max(1);
        self.row_count = n;
        self.resize_storage();
        self.clamp_selection();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    pub fn set_fixed_cols(&mut self, n: usize) {
        self.fixed_cols = n.min(self.col_count.saturating_sub(1));
        self.left_col = self.fixed_cols;
        self.sync_columns();
        self.clamp_selection();
        self.ctl.invalidate();
    }
    pub fn set_fixed_rows(&mut self, n: usize) {
        self.fixed_rows = n.min(self.row_count.saturating_sub(1));
        self.top_row = self.fixed_rows;
        self.clamp_selection();
        self.ctl.invalidate();
    }
    fn clamp_selection(&mut self) {
        // The fixed counts shrink with the grid first (one scrollable
        // column/row always remains), so every range below has min <= max.
        self.col_count = self.col_count.max(1);
        self.row_count = self.row_count.max(1);
        self.fixed_cols = self.fixed_cols.min(self.col_count - 1);
        self.fixed_rows = self.fixed_rows.min(self.row_count - 1);
        self.col = self.col.clamp(self.fixed_cols, self.col_count - 1);
        self.row = self.row.clamp(self.fixed_rows, self.row_count - 1);
        self.top_row = self.top_row.clamp(self.fixed_rows, self.row_count - 1);
        self.left_col = self.left_col.clamp(self.fixed_cols, self.col_count - 1);
        if let Some((c, r)) = self.anchor {
            self.anchor = Some((
                c.clamp(self.fixed_cols, self.col_count - 1),
                r.clamp(self.fixed_rows, self.row_count - 1),
            ));
        }
    }

    // ---- columns ---------------------------------------------------------

    /// `Columns`.
    pub fn columns(&self) -> &Collection<GridColumn> {
        &self.columns
    }
    /// `Columns` for changing; call [`update_columns`](Self::update_columns)
    /// after adding, removing or hiding columns.
    pub fn columns_mut(&mut self) -> &mut Collection<GridColumn> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        &mut self.columns
    }
    /// `Columns.Add`: a column titled `title`; its index in `Columns`.
    pub fn add_column(&mut self, title: &str, width: i32) -> usize {
        self.columns.push(GridColumn {
            title: title.to_string(),
            width,
            ..Default::default()
        });
        self.update_columns();
        self.columns.len() - 1
    }
    fn set_columns_items(&mut self, items: Vec<Vec<(String, crate::reflect::Value)>>) {
        self.columns.set_items(items);
        self.update_columns();
    }
    /// Makes `ColCount` follow `Columns`: the fixed columns plus one per
    /// visible column.
    pub fn update_columns(&mut self) {
        self.sync_columns();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    fn sync_columns(&mut self) {
        if self.columns.is_empty() {
            return;
        }
        let n = self.fixed_cols + self.columns.iter().filter(|c| c.visible).count();
        if n.max(1) != self.col_count {
            self.set_col_count(n);
        }
    }
    /// The index in `Columns` of grid column `col`, if `Columns` has one.
    pub fn column_index(&self, col: usize) -> Option<usize> {
        if self.columns.is_empty() || col < self.fixed_cols {
            return None;
        }
        self.columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.visible)
            .nth(col - self.fixed_cols)
            .map(|(i, _)| i)
    }
    /// The [`GridColumn`] of grid column `col`.
    pub fn column(&self, col: usize) -> Option<&GridColumn> {
        self.column_index(col).and_then(|i| self.columns.get(i))
    }
    /// The grid column showing `Columns[index]` (`None` when hidden).
    pub fn grid_col_of(&self, index: usize) -> Option<usize> {
        if !self.columns.get(index)?.visible {
            return None;
        }
        Some(
            self.fixed_cols
                + self
                    .columns
                    .iter()
                    .take(index)
                    .filter(|c| c.visible)
                    .count(),
        )
    }

    // ---- cells -----------------------------------------------------------

    /// `Cells[col, row]`.
    pub fn cell(&self, col: usize, row: usize) -> &str {
        if col < self.col_count && row < self.row_count {
            self.cells
                .get(row * self.col_count + col)
                .map_or("", |s| s.as_str())
        } else {
            ""
        }
    }
    pub fn set_cell(&mut self, col: usize, row: usize, value: impl Into<String>) {
        if col < self.col_count && row < self.row_count {
            let value = value.into();
            if self.cells.is_empty() {
                if value.is_empty() {
                    return;
                }
                self.cells = vec![String::new(); self.col_count * self.row_count];
            }
            self.cells[row * self.col_count + col] = value;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    /// `Objects[col, row]`: a value kept with the cell (an id, an index).
    pub fn object(&self, col: usize, row: usize) -> u64 {
        if col < self.col_count && row < self.row_count {
            self.objects
                .get(row * self.col_count + col)
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }
    pub fn set_object(&mut self, col: usize, row: usize, value: u64) {
        if col < self.col_count && row < self.row_count {
            if self.objects.is_empty() {
                if value == 0 {
                    return;
                }
                self.objects = vec![0; self.col_count * self.row_count];
            }
            self.objects[row * self.col_count + col] = value;
        }
    }
    /// `Rows[row]` as a string list.
    pub fn row_strings(&self, row: usize) -> Strings {
        Strings::from(
            (0..self.col_count)
                .map(|c| self.cell(c, row).to_string())
                .collect::<Vec<_>>(),
        )
    }
    pub fn set_row_strings(&mut self, row: usize, values: &Strings) {
        for (c, v) in values.iter().enumerate().take(self.col_count) {
            self.set_cell(c, row, v.clone());
        }
    }
    /// `Cols[col]`.
    pub fn col_strings(&self, col: usize) -> Strings {
        Strings::from(
            (0..self.row_count)
                .map(|r| self.cell(col, r).to_string())
                .collect::<Vec<_>>(),
        )
    }
    pub fn col_width(&self, col: usize) -> i32 {
        let w = self.base_col_width(col);
        if self.fit_wide.get() && w > 0 && col >= self.fixed_cols {
            return self.stretched_col_width(col, w);
        }
        w
    }
    fn base_col_width(&self, col: usize) -> i32 {
        if let Some(c) = self.column(col) {
            return if c.visible { c.width } else { 0 };
        }
        self.col_widths
            .get(col)
            .copied()
            .flatten()
            .unwrap_or(self.default_col_width)
    }
    /// A terminal's grid is as wide as its panel and its few columns would leave most of it empty: they grow
    /// in proportion (up to twice), and the last one takes what is left.
    fn stretched_col_width(&self, col: usize, w: i32) -> i32 {
        if self.col_count > 40 {
            return w;
        }
        let fixed: i32 = (0..self.fixed_cols).map(|c| self.base_col_width(c)).sum();
        // The room of the vertical scroll bar.
        let avail = self.client_width() - fixed - self.bar_wh.get().0;
        let total: i32 = (self.fixed_cols..self.col_count)
            .map(|c| self.base_col_width(c))
            .sum();
        if total <= 0 || avail <= total {
            return w;
        }
        let grown = avail.min(total * 2);
        let last = (self.fixed_cols..self.col_count)
            .rev()
            .find(|&c| self.base_col_width(c) > 0)
            .unwrap_or(col);
        if col == last {
            return avail
                - (self.fixed_cols..last)
                    .map(|c| self.base_col_width(c) * grown / total)
                    .sum::<i32>();
        }
        w * grown / total
    }
    pub fn set_col_width(&mut self, col: usize, w: i32) {
        if let Some(i) = self.column_index(col) {
            if let Some(c) = self.columns.get_mut(i) {
                c.width = w.max(0);
            }
            self.ctl.invalidate();
        } else if let Some(c) = self.col_widths.get_mut(col) {
            *c = Some(w.max(0));
            self.ctl.invalidate();
        }
    }
    /// How column `col`'s cells are aligned.
    pub fn col_alignment(&self, col: usize) -> Alignment {
        if let Some(c) = self.column(col) {
            return c.alignment;
        }
        self.col_aligns
            .get(col)
            .copied()
            .unwrap_or(Alignment::LeftJustify)
    }
    pub fn set_col_alignment(&mut self, col: usize, a: Alignment) {
        if let Some(i) = self.column_index(col) {
            if let Some(c) = self.columns.get_mut(i) {
                c.alignment = a;
            }
            self.ctl.invalidate();
            return;
        }
        if self.col_aligns.len() <= col {
            if a == Alignment::LeftJustify {
                return;
            }
            self.col_aligns.resize(col + 1, Alignment::LeftJustify);
        }
        if self.col_aligns[col] != a {
            self.col_aligns[col] = a;
            self.ctl.invalidate();
        }
    }
    pub fn row_height(&self, row: usize) -> i32 {
        let h = self
            .row_heights
            .get(row)
            .copied()
            .flatten()
            .unwrap_or(self.default_row_height);
        if crate::visuals::ml::on() {
            h.max(crate::visuals::ml::row_h())
        } else {
            h
        }
    }
    pub fn set_row_height(&mut self, row: usize, h: i32) {
        if let Some(r) = self.row_heights.get_mut(row) {
            *r = Some(h.max(0));
            self.ctl.invalidate();
        }
    }
    /// `Clean`: clears all non-fixed cells.
    pub fn clear(&mut self) {
        if !self.cells.is_empty() {
            for r in self.fixed_rows..self.row_count {
                for c in self.fixed_cols..self.col_count {
                    self.cells[r * self.col_count + c].clear();
                }
            }
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `AutoSizeColumns`: every column as wide as its widest text.
    pub fn auto_size_columns(&mut self, m: &dyn TextMetrics) {
        for c in 0..self.col_count {
            self.auto_size_column(c, m);
        }
    }
    /// `AutoSizeColumn`: column `col` as wide as its widest text.
    pub fn auto_size_column(&mut self, col: usize, m: &dyn TextMetrics) {
        let font = self.ctl.font.clone();
        let pad = m.character_cell().map_or(8, |c| c.cx);
        let mut w = (0..self.row_count)
            .map(|r| m.text_width(self.display_text(col, r).as_ref(), &font))
            .max()
            .unwrap_or(0);
        if self
            .column(col)
            .is_some_and(|c| c.button_style == ColumnButtonStyle::CheckboxColumn)
        {
            w = w.max(m.character_cell().map_or(16, |c| c.cx * 3));
        }
        self.set_col_width(col, (w + pad).max(m.character_cell().map_or(16, |c| c.cx)));
    }

    // ---- rows and columns ------------------------------------------------

    /// `DeleteRow`.
    pub fn delete_row(&mut self, row: usize) {
        self.delete_col_row(false, row);
    }
    /// `InsertRow` before `row`.
    pub fn insert_row(&mut self, row: usize) {
        self.insert_col_row(false, row);
    }
    /// `DeleteColRow(IsColumn, Index)`; the last column or row stays.
    pub fn delete_col_row(&mut self, is_column: bool, index: usize) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        if is_column {
            if index >= self.col_count || self.col_count <= 1 {
                return;
            }
            if let Some(i) = self.column_index(index) {
                self.columns.delete(i);
            }
            if !self.cells.is_empty() {
                for r in (0..self.row_count).rev() {
                    self.cells.remove(r * self.col_count + index);
                }
            }
            if !self.objects.is_empty() {
                for r in (0..self.row_count).rev() {
                    self.objects.remove(r * self.col_count + index);
                }
            }
            self.col_widths.remove(index);
            if index < self.col_aligns.len() {
                self.col_aligns.remove(index);
            }
            self.col_count -= 1;
        } else {
            if index >= self.row_count || self.row_count <= 1 {
                return;
            }
            let start = index * self.col_count;
            if !self.cells.is_empty() {
                self.cells.drain(start..start + self.col_count);
            }
            if !self.objects.is_empty() {
                self.objects.drain(start..start + self.col_count);
            }
            self.row_heights.remove(index);
            self.row_count -= 1;
        }
        self.clamp_selection();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `InsertColRow(IsColumn, Index)`: an empty column or row before
    /// `index` (with `Columns`, a new column there).
    pub fn insert_col_row(&mut self, is_column: bool, index: usize) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        if is_column {
            let index = index.min(self.col_count);
            if !self.columns.is_empty() && index >= self.fixed_cols {
                let at = self.column_index(index).unwrap_or(self.columns.len());
                self.columns.insert(at, GridColumn::default());
            }
            if !self.cells.is_empty() {
                for r in (0..self.row_count).rev() {
                    self.cells.insert(r * self.col_count + index, String::new());
                }
            }
            if !self.objects.is_empty() {
                for r in (0..self.row_count).rev() {
                    self.objects.insert(r * self.col_count + index, 0);
                }
            }
            self.col_widths.insert(index, None);
            if index < self.col_aligns.len() {
                self.col_aligns.insert(index, Alignment::LeftJustify);
            }
            self.col_count += 1;
        } else {
            let index = index.min(self.row_count);
            let start = index * self.col_count;
            if !self.cells.is_empty() {
                self.cells.splice(
                    start..start,
                    std::iter::repeat_n(String::new(), self.col_count),
                );
            }
            if !self.objects.is_empty() {
                self.objects
                    .splice(start..start, std::iter::repeat_n(0, self.col_count));
            }
            self.row_heights.insert(index, None);
            self.row_count += 1;
        }
        self.clamp_selection();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `MoveColRow(IsColumn, FromIndex, ToIndex)`: the texts, `Objects`,
    /// size (and `Columns` item) move along.
    pub fn move_col_row(&mut self, is_column: bool, from: usize, to: usize) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        let n = if is_column {
            self.col_count
        } else {
            self.row_count
        };
        if from >= n || to >= n || from == to {
            return;
        }
        if is_column {
            if let (Some(a), Some(b)) = (self.column_index(from), self.column_index(to)) {
                self.columns.move_item(a, b);
            }
            let cols = self.col_count;
            for r in 0..self.row_count {
                if !self.cells.is_empty() {
                    move_in_slice(&mut self.cells[r * cols..(r + 1) * cols], from, to);
                }
                if !self.objects.is_empty() {
                    move_in_slice(&mut self.objects[r * cols..(r + 1) * cols], from, to);
                }
            }
            move_in(&mut self.col_widths, from, to);
            if self.col_aligns.len() < n {
                self.col_aligns.resize(n, Alignment::LeftJustify);
            }
            move_in(&mut self.col_aligns, from, to);
        } else {
            let cols = self.col_count;
            let (lo, hi) = (from.min(to), from.max(to));
            if !self.cells.is_empty() {
                let mut rows = take_rows(&mut self.cells, cols, lo..hi + 1);
                move_in(&mut rows, from - lo, to - lo);
                put_rows(&mut self.cells, cols, lo, rows);
            }
            if !self.objects.is_empty() {
                let mut rows = take_rows(&mut self.objects, cols, lo..hi + 1);
                move_in(&mut rows, from - lo, to - lo);
                put_rows(&mut self.objects, cols, lo, rows);
            }
            move_in(&mut self.row_heights, from, to);
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `ExchangeColRow(IsColumn, Index, WithIndex)`.
    pub fn exchange_col_row(&mut self, is_column: bool, a: usize, b: usize) {
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi {
            return;
        }
        // Two moves: `hi` to `lo` pushes `lo` to `lo + 1`, which then goes to `hi`.
        self.move_col_row(is_column, hi, lo);
        self.move_col_row(is_column, lo + 1, hi);
    }
    /// `SortColRow(IsColumn, Index, FromIndex, ToIndex)` without
    /// `OnCompareCells`: when `is_column`, rows `from..=to` are ordered by
    /// their cells in column `index` (else columns by row `index`).
    /// Numbers order by value, before texts.
    pub fn sort_col_row(
        &mut self,
        is_column: bool,
        index: usize,
        from: usize,
        to: usize,
        descending: bool,
    ) {
        let keys: Vec<String> = (0..if is_column {
            self.row_count
        } else {
            self.col_count
        })
            .map(|i| {
                if is_column {
                    self.cell(index, i)
                } else {
                    self.cell(i, index)
                }
                .to_string()
            })
            .collect();
        self.sort_by(is_column, from, to, &mut |a, b| {
            let o = compare_cell_texts(&keys[a], &keys[b]);
            if descending { o.reverse() } else { o }
        });
    }
    /// `SortColRow` asking `OnCompareCells` (when assigned) for each pair.
    pub fn sort_col_row_with(
        &mut self,
        app: &mut App,
        is_column: bool,
        index: usize,
        from: usize,
        to: usize,
        descending: bool,
    ) {
        self.commit_editor(app);
        if !self.on_compare_cells.is_assigned() {
            self.sort_col_row(is_column, index, from, to, descending);
            return;
        }
        let ev = std::mem::take(&mut self.on_compare_cells);
        let me: &mut Self = self;
        let n = if is_column {
            me.row_count
        } else {
            me.col_count
        };
        let to = to.min(n.saturating_sub(1));
        if from >= to {
            me.on_compare_cells.restore(ev);
            return;
        }
        let mut order: Vec<usize> = (from..=to).collect();
        {
            let mut cmp = |a: usize, b: usize| {
                let (ac, ar, bc, br) = if is_column {
                    (index, a, index, b)
                } else {
                    (a, index, b, index)
                };
                let mut args = CompareCellsArgs {
                    a_col: ac,
                    a_row: ar,
                    b_col: bc,
                    b_row: br,
                    result: 0,
                };
                ev.fire(
                    app,
                    crate::component::ComponentAccess::as_component_mut(&mut *me),
                    &mut args,
                );
                let o = args.result.cmp(&0);
                if descending { o.reverse() } else { o }
            };
            merge_sort(&mut order, &mut cmp);
        }
        me.on_compare_cells.restore(ev);
        me.apply_order(is_column, from, order);
    }
    fn sort_by(
        &mut self,
        is_column: bool,
        from: usize,
        to: usize,
        cmp: &mut dyn FnMut(usize, usize) -> std::cmp::Ordering,
    ) {
        let n = if is_column {
            self.row_count
        } else {
            self.col_count
        };
        let to = to.min(n.saturating_sub(1));
        if from >= to {
            return;
        }
        let mut order: Vec<usize> = (from..=to).collect();
        merge_sort(&mut order, cmp);
        self.apply_order(is_column, from, order);
    }
    /// Puts the rows (`is_column`) or columns listed in `order` at `from..`.
    fn apply_order(&mut self, is_column: bool, from: usize, order: Vec<usize>) {
        // An open editor is canceled (call `commit_editor` first to keep it).
        if self.editor.is_some() {
            self.cancel_editor();
        }
        let to = from + order.len();
        if is_column {
            // The current row stays with its record.
            if let Some(k) = order.iter().position(|i| *i == self.row)
                && (from..to).contains(&self.row)
            {
                self.row = from + k;
                self.anchor = None;
            }
            let cols = self.col_count;
            if !self.cells.is_empty() {
                let mut old = take_rows(&mut self.cells, cols, from..to);
                let rows: Vec<Vec<String>> = order
                    .iter()
                    .map(|i| std::mem::take(&mut old[i - from]))
                    .collect();
                put_rows(&mut self.cells, cols, from, rows);
            }
            if !self.objects.is_empty() {
                let mut old = take_rows(&mut self.objects, cols, from..to);
                let rows: Vec<Vec<u64>> = order
                    .iter()
                    .map(|i| std::mem::take(&mut old[i - from]))
                    .collect();
                put_rows(&mut self.objects, cols, from, rows);
            }
            let heights: Vec<Option<i32>> = order.iter().map(|i| self.row_heights[*i]).collect();
            self.row_heights[from..to].copy_from_slice(&heights);
        } else {
            let cols = self.col_count;
            for r in 0..self.row_count {
                if !self.cells.is_empty() {
                    let mut old: Vec<String> = (from..to)
                        .map(|c| std::mem::take(&mut self.cells[r * cols + c]))
                        .collect();
                    for (k, i) in order.iter().enumerate() {
                        self.cells[r * cols + from + k] = std::mem::take(&mut old[i - from]);
                    }
                }
                if !self.objects.is_empty() {
                    let old: Vec<u64> = (from..to).map(|c| self.objects[r * cols + c]).collect();
                    for (k, i) in order.iter().enumerate() {
                        self.objects[r * cols + from + k] = old[i - from];
                    }
                }
            }
            let widths: Vec<Option<i32>> = order.iter().map(|i| self.col_widths[*i]).collect();
            self.col_widths[from..to].copy_from_slice(&widths);
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }

    // ---- selection and scrolling -----------------------------------------

    pub fn col(&self) -> usize {
        self.col
    }
    pub fn row(&self) -> usize {
        self.row
    }
    /// `Selection`: the selected range (the current cell without a range).
    pub fn selection(&self) -> GridRect {
        let cur = (self.col, self.row);
        let r = GridRect::span(self.anchor.unwrap_or(cur), cur);
        if self.options.contains(GridOption::RowSelect) {
            GridRect {
                left: self.fixed_cols,
                right: self.col_count - 1,
                ..r
            }
        } else {
            r
        }
    }
    /// `Selection := r`: the current cell goes to its top-left corner.
    pub fn set_selection(&mut self, r: GridRect) {
        let clamp = |c: usize, r: usize, s: &Self| {
            (
                c.clamp(s.fixed_cols, s.col_count - 1),
                r.clamp(s.fixed_rows, s.row_count - 1),
            )
        };
        let a = clamp(r.right, r.bottom, self);
        let (c, rr) = clamp(r.left, r.top, self);
        self.col = c;
        self.row = rr;
        self.anchor = (a != (c, rr) && self.options.contains(GridOption::RangeSelect)).then_some(a);
        self.ctl.invalidate();
    }
    /// `TopRow`: the first scrollable row shown.
    pub fn top_row(&self) -> usize {
        self.top_row
    }
    pub fn set_top_row(&mut self, r: usize) {
        self.top_row = r.clamp(self.fixed_rows, self.max_top_row());
        self.ctl.invalidate();
    }
    /// `LeftCol`: the first scrollable column shown.
    pub fn left_col(&self) -> usize {
        self.left_col
    }
    pub fn set_left_col(&mut self, c: usize) {
        self.left_col = c.clamp(self.fixed_cols, self.col_count - 1);
        self.ctl.invalidate();
    }
    /// The room the scroll bars take off the client area: (right side, bottom).  A bar is there
    /// when the rows (columns) do not all fit in the room the other bar leaves (CTRLS-07).
    fn bar_room(&self) -> (i32, i32) {
        let (bw, bh) = self.bar_wh.get();
        let (cw, ch) = (self.client_width(), self.client_height());
        let (fw, fh) = (self.visible_fixed_width(), self.visible_fixed_height());
        let v_needed = |hroom: i32| self.max_top_row_in(ch - hroom - fh) > self.fixed_rows;
        let h_needed = |vroom: i32| self.max_left_col_in(cw - vroom - fw) > self.fixed_cols;
        let mut v = v_needed(0);
        let mut h = h_needed(if v { bw } else { 0 });
        if h && !v {
            v = v_needed(bh);
        }
        if v {
            h = h_needed(bw);
        }
        (if v { bw } else { 0 }, if h { bh } else { 0 })
    }
    /// The vertical scroll bar, when the rows do not all fit.  Its first-row range and page are the
    /// scrollable rows.
    fn vbar(&self) -> Option<(crate::comctrls::vscroll::BarGeom, usize)> {
        let (rw, rh) = self.bar_room();
        if rw == 0 {
            return None;
        }
        let range = self.max_top_row().saturating_sub(self.fixed_rows);
        let page = self.visible_row_count();
        let top = self.top_row.saturating_sub(self.fixed_rows);
        let mut client = self.client_rect();
        client.bottom -= rh;
        crate::comctrls::vscroll::geom_w(client, self.visible_fixed_height(), rw, range, page, top)
            .map(|g| (g, range))
    }
    /// The horizontal scroll bar, when the columns do not all fit.
    fn hbar(&self) -> Option<(crate::comctrls::vscroll::BarGeom, usize)> {
        let (rw, rh) = self.bar_room();
        if rh == 0 {
            return None;
        }
        let range = self.max_left_col().saturating_sub(self.fixed_cols);
        let page = self.visible_col_count();
        let pos = self.left_col.saturating_sub(self.fixed_cols);
        let mut client = self.client_rect();
        client.right -= rw;
        crate::comctrls::vscroll::hgeom(client, self.visible_fixed_width(), rh, range, page, pos)
            .map(|g| (g, range))
    }
    fn paint_vbar(&self, c: &mut dyn Canvas) {
        if let Some((g, _)) = self.vbar() {
            crate::comctrls::vscroll::paint(c, &g, self.sb_drag.is_some());
        }
        if let Some((g, _)) = self.hbar() {
            crate::comctrls::vscroll::paint_h(c, &g, self.hb_drag.is_some());
        }
        let (rw, rh) = self.bar_room();
        if rw > 0 && rh > 0 {
            let cr = self.client_rect();
            c.fill_rect(
                Rect::new(cr.right - rw, cr.bottom - rh, cr.right, cr.bottom),
                crate::graphics::scroll_track_color(),
            );
        }
    }
    /// Moves the first column to `left` columns right of the fixed ones.
    fn scroll_to_left_offset(&mut self, app: &mut App, left: usize) {
        let old = self.left_col;
        self.left_col = (self.fixed_cols + left).clamp(self.fixed_cols, self.col_count - 1);
        self.ctl.invalidate();
        if old != self.left_col {
            crate::fire!(self.on_top_left_changed, app, self, &mut ());
        }
    }
    /// Moves the first row to `top` rows below the fixed ones.
    fn scroll_to_top_offset(&mut self, app: &mut App, top: usize) {
        let old = self.top_row;
        self.top_row = (self.fixed_rows + top).clamp(self.fixed_rows, self.max_top_row());
        self.ctl.invalidate();
        if old != self.top_row {
            crate::fire!(self.on_top_left_changed, app, self, &mut ());
        }
    }
    /// `VisibleRowCount`: the scrollable rows that fit completely.
    pub fn visible_row_count(&self) -> usize {
        let avail = self.client_height() - self.bar_room().1 - self.visible_fixed_height();
        let mut used = 0;
        let mut n = 0;
        for r in self.top_row..self.row_count {
            used += self.row_height(r);
            if used > avail {
                break;
            }
            n += 1;
        }
        n
    }
    /// `VisibleColCount`: the scrollable columns that fit completely.
    pub fn visible_col_count(&self) -> usize {
        let avail = self.client_width() - self.bar_room().0 - self.visible_fixed_width();
        let mut used = 0;
        let mut n = 0;
        for c in self.left_col..self.col_count {
            used += self.col_width(c);
            if used > avail {
                break;
            }
            n += 1;
        }
        n
    }
    /// The in-place editor text, if editing.
    pub fn editor_text(&self) -> Option<&str> {
        self.editor.as_deref()
    }
    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }
    /// The current cell's mask from `OnGetEditMask` while editing.
    pub fn edit_mask(&self) -> &str {
        &self.edit_mask
    }
    /// Replaces the in-place editor's text (a `DBGrid` edits a field's
    /// stored value, not its formatted one).
    #[cfg(feature = "db")]
    pub(crate) fn set_editor_text(&mut self, text: String) {
        if let Some(e) = self.editor.as_mut() {
            *e = text;
            self.ctl.invalidate();
        }
    }

    /// `CellRect` in client coordinates, honoring scrolling.
    pub fn cell_rect(&self, col: usize, row: usize) -> Rect {
        let mut x = 0;
        for c in 0..col {
            if c < self.fixed_cols || c >= self.left_col {
                x += self.col_width(c);
            }
        }
        if col >= self.fixed_cols && col < self.left_col {
            return Rect::default();
        }
        let mut y = 0;
        for r in 0..row {
            if r < self.fixed_rows || r >= self.top_row {
                y += self.row_height(r);
            }
        }
        if row >= self.fixed_rows && row < self.top_row {
            return Rect::default();
        }
        Rect::bounds(x, y, self.col_width(col), self.row_height(row))
    }

    /// `MouseToCell`.
    pub fn mouse_to_cell(&self, p: Point) -> Option<(usize, usize)> {
        let mut col = None;
        let mut x = 0;
        for c in 0..self.col_count {
            if c >= self.fixed_cols && c < self.left_col {
                continue;
            }
            let w = self.col_width(c);
            if p.x >= x && p.x < x + w {
                col = Some(c);
                break;
            }
            x += w;
        }
        let mut row = None;
        let mut y = 0;
        for r in 0..self.row_count {
            if r >= self.fixed_rows && r < self.top_row {
                continue;
            }
            let h = self.row_height(r);
            if p.y >= y && p.y < y + h {
                row = Some(r);
                break;
            }
            y += h;
        }
        Some((col?, row?))
    }

    /// Moves the selection, asking `OnSelectCell` first.  Returns whether
    /// the selection moved.
    pub fn select(&mut self, app: &mut App, col: usize, row: usize) -> bool {
        self.move_to(app, col, row, false)
    }
    /// Moves the current cell; `extend` keeps the other corner of the
    /// range (`goRangeSelect`, Shift).
    fn move_to(&mut self, app: &mut App, col: usize, row: usize, extend: bool) -> bool {
        if col >= self.col_count
            || row >= self.row_count
            || col < self.fixed_cols
            || row < self.fixed_rows
        {
            return false;
        }
        let extend = extend
            && self.options.contains(GridOption::RangeSelect)
            && !self.options.contains(GridOption::RowSelect);
        let new_anchor = if extend {
            Some(self.anchor.unwrap_or((self.col, self.row)))
        } else {
            None
        };
        if (col, row) == (self.col, self.row) {
            if new_anchor != self.anchor {
                self.anchor = new_anchor;
                self.ctl.invalidate();
            }
            return true;
        }
        let mut args = SelectCellArgs {
            col,
            row,
            can_select: true,
        };
        crate::fire!(self.on_select_cell, app, self, &mut args);
        if !args.can_select {
            return false;
        }
        let (col, row) = (
            args.col.min(self.col_count - 1).max(self.fixed_cols),
            args.row.min(self.row_count - 1).max(self.fixed_rows),
        );
        self.commit_editor(app);
        if self.editor.is_some() {
            // Validation refused the entry: stay in this cell.
            return false;
        }
        self.col = col;
        self.row = row;
        self.anchor = new_anchor.filter(|a| *a != (col, row));
        let top_left = (self.top_row, self.left_col);
        self.scroll_into_view();
        self.ctl.invalidate();
        crate::fire!(self.on_selection, app, self, &mut ());
        if top_left != (self.top_row, self.left_col) {
            crate::fire!(self.on_top_left_changed, app, self, &mut ());
        }
        true
    }

    fn scroll_into_view(&mut self) {
        // The cell's far edge is kept as `top_row` / `left_col` advance
        // instead of measuring the cell again for every step.
        let mut client = self.client_rect();
        let (rw, rh) = self.bar_room();
        client.right -= rw;
        client.bottom -= rh;
        // Vertical.
        self.top_row = self.top_row.min(self.row);
        let mut bottom = self.visible_fixed_height()
            + (self.top_row..=self.row)
                .map(|r| self.row_height(r))
                .sum::<i32>();
        while bottom > client.bottom && self.top_row < self.row {
            bottom -= self.row_height(self.top_row);
            self.top_row += 1;
        }
        self.left_col = self.left_col.min(self.col);
        let mut right = self.visible_fixed_width()
            + (self.left_col..=self.col)
                .map(|c| self.col_width(c))
                .sum::<i32>();
        while right > client.right && self.left_col < self.col {
            right -= self.col_width(self.left_col);
            self.left_col += 1;
        }
    }

    // ---- editing ---------------------------------------------------------

    /// Whether the current cell takes the in-place editor.
    fn cell_editable(&self, col: usize) -> bool {
        self.options.contains(GridOption::Editing)
            && !self.column(col).is_some_and(|c| {
                c.read_only
                    || matches!(
                        c.button_style,
                        ColumnButtonStyle::CheckboxColumn | ColumnButtonStyle::ButtonColumn
                    )
            })
    }
    /// `EditorMode := True`.
    pub fn show_editor(&mut self) {
        if self.cell_editable(self.col) && self.editor.is_none() {
            self.editor = Some(self.cell(self.col, self.row).to_string());
            self.ctl.invalidate();
        }
    }
    /// `EditorMode := True` with `OnGetEditText` and `OnGetEditMask`.
    pub fn show_editor_with(&mut self, app: &mut App) {
        if !self.cell_editable(self.col) || self.editor.is_some() {
            return;
        }
        let (col, row) = (self.col, self.row);
        let mut a = GetEditTextArgs {
            col,
            row,
            value: self.cell(col, row).to_string(),
        };
        crate::fire!(self.on_get_edit_text, app, self, &mut a);
        let mut m = GetEditMaskArgs {
            col,
            row,
            value: String::new(),
        };
        crate::fire!(self.on_get_edit_mask, app, self, &mut m);
        self.edit_mask = m.value;
        self.editor = Some(a.value);
        self.ctl.invalidate();
    }
    /// Stores the editor text into the cell (`OnValidateEntry`, then
    /// `OnSetEditText`).  When validation refuses the text the editor stays
    /// open with it (Escape cancels).
    pub fn commit_editor(&mut self, app: &mut App) {
        if let Some(text) = self.editor.take() {
            let (c, r) = (self.col, self.row);
            if !self.write_cell_checked(app, c, r, text.clone()) {
                self.editor = Some(text);
                self.ctl.invalidate();
            }
        }
    }
    /// Stores `text` into cell (`c`, `r`) the way typing does: validates it
    /// when it differs from the cell (`OnValidateEntry`), fires
    /// `OnSetEditText`, then sets the cell.  `false` when validation
    /// refused the text.
    fn write_cell_checked(&mut self, app: &mut App, c: usize, r: usize, text: String) -> bool {
        let old = self.cell(c, r).to_string();
        let mut text = text;
        if text != old {
            let mut v = ValidateEntryArgs {
                col: c,
                row: r,
                old_value: old,
                new_value: text,
                valid: true,
            };
            crate::fire!(self.on_validate_entry, app, self, &mut v);
            if !v.valid {
                self.ctl.invalidate();
                return false;
            }
            text = v.new_value;
        }
        let mut args = SetEditTextArgs {
            col: c,
            row: r,
            value: text,
        };
        crate::fire!(self.on_set_edit_text, app, self, &mut args);
        #[cfg(feature = "grid-extras")]
        let args = SetEditTextArgs {
            value: self.parse_cell_text(app, c, r, args.value),
            ..args
        };
        self.set_cell(c, r, args.value);
        true
    }
    pub fn cancel_editor(&mut self) {
        self.editor = None;
        self.ctl.invalidate();
    }
    /// Whether cell (`col`, `row`) of a check box column is checked.
    pub fn cell_checked(&self, col: usize, row: usize) -> bool {
        self.column(col)
            .is_some_and(|c| self.cell(col, row) == c.value_checked)
    }
    /// Toggles a check box cell (`OnCheckboxToggled`).
    pub fn toggle_checkbox(&mut self, app: &mut App, col: usize, row: usize) {
        let Some(c) = self
            .column(col)
            .filter(|c| c.button_style == ColumnButtonStyle::CheckboxColumn && !c.read_only)
        else {
            return;
        };
        let checked = self.cell(col, row) != c.value_checked;
        let v = if checked {
            c.value_checked.clone()
        } else {
            c.value_unchecked.clone()
        };
        self.set_cell(col, row, v);
        let mut a = CheckboxToggledArgs { col, row, checked };
        crate::fire!(self.on_checkbox_toggled, app, self, &mut a);
    }
    /// Opens the current cell's pick list under it; picking an item stores
    /// it (as the editor would).  `false` when the column has none.
    pub fn drop_down_pick_list(&mut self, app: &mut App) -> bool {
        let Some(c) = self
            .column(self.col)
            .filter(|c| c.has_pick_list() && !c.read_only)
        else {
            return false;
        };
        let items = c.pick_list.clone();
        let cur = self
            .editor
            .clone()
            .unwrap_or_else(|| self.cell(self.col, self.row).to_string());
        let selected = items
            .iter()
            .position(|s| *s == cur)
            .map_or(-1, |i| i as i32);
        let o = self.client_origin();
        let r = self.cell_rect(self.col, self.row).offset(o.x, o.y);
        let me = self.ctl.base.id();
        let (col, row) = (self.col, self.row);
        let picked = items.clone();
        crate::stdctrls::drop_down_list(app, &self.ctl, r, items, selected, 8, move |app, i| {
            let Some(text) = picked.get(i as usize).cloned() else {
                return;
            };
            app.with_taken_as::<Self, _>(me, |app, g| {
                if (g.col, g.row) == (col, row) {
                    g.editor = Some(text);
                    g.commit_editor(app);
                    g.ctl.invalidate();
                }
            });
        })
        .is_some()
    }
    /// The rectangle of cell (`col`, `row`)'s button, client coordinates:
    /// the right end of the current cell of an ellipsis, button or pick
    /// list column, every cell of a button column.
    fn cell_button(&self, col: usize, row: usize, m: &dyn TextMetrics) -> Option<Rect> {
        let c = self.column(col)?;
        if row < self.fixed_rows {
            return None;
        }
        // Decided before measuring: `cell_rect` walks every row and column,
        // and painting asks this of every visible cell.
        let current = (col, row) == (self.col, self.row);
        let whole = match c.button_style {
            ColumnButtonStyle::ButtonColumn => true,
            ColumnButtonStyle::Ellipsis | ColumnButtonStyle::Button if current && !c.read_only => {
                false
            }
            _ if current && c.has_pick_list() && !c.read_only => false,
            _ => return None,
        };
        let r = self.cell_rect(col, row);
        Some(if whole {
            r
        } else {
            Rect::new(r.right - button_width(m), r.top, r.right, r.bottom)
        })
    }
    /// The text shown in a cell (a column title in the first fixed row).
    fn display_text(&self, col: usize, row: usize) -> std::borrow::Cow<'_, str> {
        if row == 0
            && self.fixed_rows > 0
            && let Some(c) = self.column(col)
        {
            return std::borrow::Cow::Borrowed(c.title.as_str());
        }
        std::borrow::Cow::Borrowed(self.cell(col, row))
    }

    /// The selection as tab-separated lines (`CopyToClipboard`).
    pub fn selection_text(&self) -> String {
        let s = self.selection();
        (s.top..=s.bottom)
            .map(|r| {
                (s.left..=s.right)
                    .map(|c| self.cell(c, r))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    /// `CopyToClipboard`: the selected cells, tab separated.
    pub fn copy_to_clipboard(&self, app: &mut App) {
        app.set_clipboard_text(&self.selection_text());
    }

    /// The largest `TopRow` that still fills the client area down to the
    /// last row.
    fn max_top_row(&self) -> usize {
        self.max_top_row_in(self.client_height() - self.bar_room().1 - self.visible_fixed_height())
    }
    /// The largest `LeftCol` that still fills the client area out to the last column.
    fn max_left_col(&self) -> usize {
        self.max_left_col_in(self.client_width() - self.bar_room().0 - self.visible_fixed_width())
    }
    fn max_left_col_in(&self, avail: i32) -> usize {
        let mut used = 0;
        let mut left = self.col_count - 1;
        while left > self.fixed_cols {
            used += self.col_width(left);
            if used + self.col_width(left - 1) > avail {
                break;
            }
            left -= 1;
        }
        left.max(self.fixed_cols)
    }
    fn max_top_row_in(&self, avail: i32) -> usize {
        let mut used = 0;
        let mut top = self.row_count - 1;
        while top > self.fixed_rows {
            used += self.row_height(top);
            if used + self.row_height(top - 1) > avail {
                break;
            }
            top -= 1;
        }
        top.max(self.fixed_rows)
    }
    fn visible_fixed_width(&self) -> i32 {
        (0..self.fixed_cols).map(|c| self.col_width(c)).sum()
    }
    fn visible_fixed_height(&self) -> i32 {
        (0..self.fixed_rows).map(|r| self.row_height(r)).sum()
    }

    /// A click in the fixed area ended on `(col, row)`: a header click, a
    /// column / row move or a sort.
    fn header_released(&mut self, app: &mut App, p: HeaderPress, col: usize, row: usize) {
        let target = if p.is_column { col } else { row };
        let movable = if p.is_column {
            self.options.contains(GridOption::ColMoving) && col >= self.fixed_cols
        } else {
            self.options.contains(GridOption::RowMoving) && row >= self.fixed_rows
        };
        if target != p.index && movable {
            self.move_col_row(p.is_column, p.index, target);
            let mut a = ColRowMovedArgs {
                is_column: p.is_column,
                from: p.index,
                to: target,
            };
            crate::fire!(self.on_col_row_moved, app, self, &mut a);
            return;
        }
        if target != p.index {
            return;
        }
        let mut a = HeaderClickArgs {
            is_column: p.is_column,
            index: p.index,
        };
        crate::fire!(self.on_header_click, app, self, &mut a);
        if p.is_column && self.column_click_sorts && p.index >= self.fixed_cols {
            let desc = self.sorted_by == Some((p.index, false));
            self.sort_col_row_with(
                app,
                true,
                p.index,
                self.fixed_rows,
                self.row_count - 1,
                desc,
            );
            self.sorted_by = Some((p.index, desc));
        }
    }

    /// Paints the grid; `app` (when painting through `paint_with_app`)
    /// runs the paint-time events with `sender`.
    fn paint_grid(
        &self,
        app: Option<&App>,
        sender: &dyn Component,
        c: &mut dyn Canvas,
        info: &PaintInfo,
    ) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let client = self.client_rect();
        let thick = c.frame_thickness();
        let coarse = c.character_cell().is_some();
        self.fit_wide.set(coarse);
        self.bar_wh
            .set(c.character_cell().map_or((16, 16), |cc| (cc.cx, cc.cy)));
        let text_color = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let sel = self.selection();
        let has_range = self.anchor.is_some() || self.options.contains(GridOption::RowSelect);
        let owner_draw = app.is_some() && self.on_draw_cell.is_assigned();
        let prepare = app.is_some() && self.on_prepare_canvas.is_assigned();
        // Cell rectangles as `cell_rect` gives them, built up row by row
        // (`cell_rect` per cell would walk all rows and columns each time).
        let mut y = 0;
        for r in 0..self.row_count {
            if r >= self.fixed_rows && r < self.top_row {
                continue;
            }
            if y >= client.bottom {
                break;
            }
            let rh = self.row_height(r);
            let mut x = 0;
            let look = crate::visuals::row_look();
            for col in 0..self.col_count {
                if col >= self.fixed_cols && col < self.left_col {
                    continue;
                }
                if x >= client.right {
                    break;
                }
                let cr = Rect::bounds(x, y, self.col_width(col), rh);
                x = cr.right;
                if cr.is_empty() {
                    continue;
                }
                let fixed = r < self.fixed_rows || col < self.fixed_cols;
                let current = col == self.col && r == self.row;
                let selected = !fixed && (current || (has_range && sel.contains(col, r)));
                let column = if fixed { None } else { self.column(col) };
                let base = match column.map(|c| c.color) {
                    Some(cc) if cc != Color::DEFAULT && cc != Color::NONE => cc,
                    _ if !fixed
                        && (r - self.fixed_rows) % 2 == 1
                        && self.alternate_color != self.ctl.color =>
                    {
                        self.alternate_color
                    }
                    _ => info.color,
                };
                let (mut bg, mut fg) = if selected && info.focused {
                    (look.fill(true), look.text(true, text_color))
                } else if selected && (look.is_chrome() || crate::visuals::ml::on()) {
                    (look.fill(false), text_color)
                } else if fixed {
                    (self.fixed_color, Color::BTN_TEXT)
                } else {
                    (base, text_color)
                };
                let state = OwnerDrawState {
                    selected,
                    focused: current && info.focused,
                    disabled: !info.enabled,
                    ..Default::default()
                };
                let mut font = None;
                if prepare && let Some(app) = app {
                    let mut a = PrepareCanvasArgs {
                        col: col as i32,
                        row: r as i32,
                        rect: cr,
                        state,
                        color: bg,
                        font: info.font.clone(),
                        text_color: fg,
                    };
                    self.on_prepare_canvas.fire(app, sender, c, &mut a);
                    bg = a.color;
                    fg = a.text_color;
                    font = Some(a.font);
                }
                let font = font.as_ref().unwrap_or(&info.font);
                if self.default_drawing && (fixed || selected || bg != info.color) {
                    c.fill_rect(cr, bg);
                }
                let mut handled = !self.default_drawing;
                if owner_draw && let Some(app) = app {
                    let mut a = DrawCellArgs {
                        col: col as i32,
                        row: r as i32,
                        rect: cr,
                        state,
                        handled: false,
                    };
                    self.on_draw_cell.fire(app, sender, c, &mut a);
                    handled |= a.handled;
                }
                if !handled {
                    let editing = current && self.editor.is_some();
                    let text_area = Rect::new(
                        cr.left + thick.cx / 2,
                        cr.top,
                        cr.right - thick.cx,
                        cr.bottom,
                    );
                    match column.map(|c| c.button_style) {
                        Some(ColumnButtonStyle::CheckboxColumn) => {
                            let on = self.cell_checked(col, r);
                            if coarse {
                                c.text_rect(
                                    cr,
                                    if on { "[x]" } else { "[ ]" },
                                    font,
                                    fg,
                                    Alignment::Center,
                                    TextLayout::Center,
                                );
                            } else {
                                let b = Rect::bounds(
                                    cr.left + (cr.width() - 13) / 2,
                                    cr.top + (rh - 13) / 2,
                                    13,
                                    13,
                                );
                                crate::graphics::paint_check_box(c, b, (on) as u8, true);
                            }
                        }
                        Some(ColumnButtonStyle::ButtonColumn) => {
                            let b = cr.inflate(-1, -1);
                            if !coarse {
                                c.fill_rect(b, Color::BTN_FACE);
                                c.frame_3d(b, true, 1);
                            }
                            let t = crate::graphics::fit_text(
                                c,
                                self.cell(col, r),
                                b.width().max(0),
                                font,
                            );
                            c.text_rect(
                                b,
                                &t,
                                font,
                                Color::BTN_TEXT,
                                Alignment::Center,
                                TextLayout::Center,
                            );
                        }
                        #[cfg(feature = "grid-extras")]
                        _ if !editing && !fixed && self.styled_column(col) => {
                            self.paint_styled_cell(app, sender, c, col, r, cr, font, fg)
                        }
                        _ => {
                            let text = if editing {
                                format!("{}|", self.editor.as_deref().unwrap_or(""))
                            } else {
                                self.display_text(col, r).into_owned()
                            };
                            #[cfg(feature = "grid-extras")]
                            let text = if editing || fixed {
                                text
                            } else {
                                self.formatted_text(app, sender, c, col, r, text)
                            };
                            let mut area = text_area;
                            if let Some(b) = self.cell_button(col, r, c) {
                                area.right = b.left;
                            }
                            let text =
                                crate::graphics::fit_text(c, &text, area.width().max(0), font);
                            let align = if r < self.fixed_rows || editing {
                                Alignment::LeftJustify
                            } else {
                                self.col_alignment(col)
                            };
                            c.text_rect(area, &text, font, fg, align, TextLayout::Center);
                            #[cfg(feature = "grid-extras")]
                            if r + 1 == self.fixed_rows {
                                self.paint_sort_glyph(c, col, cr);
                            }
                        }
                    }
                    // The button of the current cell (ellipsis, pick list).
                    if column.is_some_and(|c| c.button_style != ColumnButtonStyle::ButtonColumn)
                        && let Some(b) = self.cell_button(col, r, c)
                    {
                        let b = Rect::new(b.left, b.top, b.right.min(cr.right), b.bottom);
                        let label = if column.is_some_and(|c| c.has_pick_list()) {
                            "v"
                        } else {
                            "..."
                        };
                        if !coarse {
                            c.fill_rect(b.inflate(-1, -1), Color::BTN_FACE);
                            c.frame_3d(b.inflate(-1, -1), true, 1);
                        }
                        c.text_rect(
                            b,
                            label,
                            font,
                            Color::BTN_TEXT,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                }
                // Grid lines on the right and bottom edges.
                let line_v = cr.width() >= 3 * thick.cx
                    && if fixed {
                        self.options.contains(GridOption::FixedVertLine)
                    } else {
                        self.options.contains(GridOption::VertLine)
                    };
                let line_h = cr.height() >= 3 * thick.cy
                    && if fixed {
                        self.options.contains(GridOption::FixedHorzLine)
                    } else {
                        self.options.contains(GridOption::HorzLine)
                    };
                let line_color = if crate::visuals::ml::on() {
                    crate::visuals::ml::outline_variant()
                } else {
                    crate::graphics::themed_color(
                        Color::SILVER,
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.22,
                    )
                };
                if line_v {
                    c.line(
                        Point::new(cr.right - 1, cr.top),
                        Point::new(cr.right - 1, cr.bottom - 1),
                        line_color,
                        PenStyle::Solid,
                    );
                }
                if line_h {
                    c.line(
                        Point::new(cr.left, cr.bottom - 1),
                        Point::new(cr.right - 1, cr.bottom - 1),
                        line_color,
                        PenStyle::Solid,
                    );
                }
                // The keyboard focus on the current cell (`DrawFocusRect`).
                if current && info.focused && !fixed && !coarse && self.editor.is_none() {
                    if crate::visuals::ml::on() {
                        crate::visuals::ml::ring_rr(
                            c,
                            cr.inflate(-1, -1),
                            4,
                            2,
                            crate::visuals::ml::primary(),
                        );
                    } else {
                        crate::graphics::draw_focus_rect(c, cr.inflate(-1, -1));
                    }
                }
            }
            y += rh;
        }
        // On a character canvas the frame would cover the first row/column.
        if self.ctl.border_style() == BorderStyle::Single && thick.cy <= 2 {
            if crate::visuals::ml::on() && !coarse {
                crate::visuals::ml::ring_rr(
                    c,
                    bounds,
                    12,
                    1,
                    crate::visuals::ml::outline_variant(),
                );
            } else {
                c.frame_rect(bounds, Color::System(SystemColor::BtnShadow));
            }
        }
    }
}

impl<K: GridKind> Control for CustomGrid<K>
where
    CustomGrid<K>: Component + ControlAccess,
{
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        match key {
            VirtualKey::TAB => self.options.contains(GridOption::Tabs),
            VirtualKey::RETURN | VirtualKey::ESCAPE => self.editor.is_some(),
            _ => true,
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        // The scroll bar first: a thumb drag, or a page up / down.
        if let Some((g, range)) = self.vbar() {
            let p = Point::new(args.x, args.y);
            if g.track.contains(p) {
                self.commit_editor(app);
                if g.thumb.contains(p) {
                    self.sb_drag = Some(args.y - g.thumb.top);
                } else {
                    let page = self.visible_row_count().max(1);
                    let top = self.top_row.saturating_sub(self.fixed_rows);
                    let top = if args.y < g.thumb.top {
                        top.saturating_sub(page)
                    } else {
                        (top + page).min(range)
                    };
                    self.scroll_to_top_offset(app, top);
                }
                return;
            }
        }
        if let Some((g, range)) = self.hbar() {
            let p = Point::new(args.x, args.y);
            if g.track.contains(p) {
                self.commit_editor(app);
                if g.thumb.contains(p) {
                    self.hb_drag = Some(args.x - g.thumb.left);
                } else {
                    let page = self.visible_col_count().max(1);
                    let at = self.left_col.saturating_sub(self.fixed_cols);
                    let at = if args.x < g.thumb.left {
                        at.saturating_sub(page)
                    } else {
                        (at + page).min(range)
                    };
                    self.scroll_to_left_offset(app, at);
                }
                return;
            }
        }
        let Some((c, r)) = self.mouse_to_cell(Point::new(args.x, args.y)) else {
            return;
        };
        if c < self.fixed_cols || r < self.fixed_rows {
            // A header: a click or a move, decided on release.  The text
            // being edited is stored before rows or columns move.
            self.commit_editor(app);
            self.pressed = if r < self.fixed_rows && c >= self.fixed_cols {
                Some(HeaderPress {
                    is_column: true,
                    index: c,
                })
            } else if c < self.fixed_cols && r >= self.fixed_rows {
                Some(HeaderPress {
                    is_column: false,
                    index: r,
                })
            } else {
                None
            };
            return;
        }
        let m = app.metrics();
        let on_button = self
            .cell_button(c, r, m)
            .is_some_and(|b| b.contains(Point::new(args.x, args.y)));
        let style = self.column(c).map(|col| col.button_style);
        let same = (c, r) == (self.col, self.row);
        let extend = args.shift.contains(ShiftKey::Shift);
        if !self.move_to(app, c, r, extend) {
            return;
        }
        match style {
            Some(ColumnButtonStyle::CheckboxColumn) => self.toggle_checkbox(app, c, r),
            Some(ColumnButtonStyle::ButtonColumn) => {
                let mut a = GridCellArgs { col: c, row: r };
                crate::fire!(self.on_button_click, app, self, &mut a);
            }
            _ if on_button && same => {
                if self.column(c).is_some_and(|col| col.has_pick_list()) {
                    self.drop_down_pick_list(app);
                } else {
                    let mut a = GridCellArgs { col: c, row: r };
                    crate::fire!(self.on_button_click, app, self, &mut a);
                }
            }
            _ if same && !extend && self.options.contains(GridOption::Editing) => {
                self.show_editor_with(app)
            }
            _ => {}
        }
        #[cfg(feature = "grid-extras")]
        self.cell_clicked(app, c, r);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if let (Some(grab), Some((g, range))) = (self.sb_drag, self.vbar()) {
            let top =
                crate::comctrls::vscroll::top_from_drag(&g, range, args.y - grab - g.track.top);
            self.scroll_to_top_offset(app, top);
        }
        if let (Some(grab), Some((g, range))) = (self.hb_drag, self.hbar()) {
            let at =
                crate::comctrls::vscroll::left_from_drag(&g, range, args.x - grab - g.track.left);
            self.scroll_to_left_offset(app, at);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.sb_drag.take().is_some() || self.hb_drag.take().is_some() {
            self.ctl.invalidate();
            return;
        }
        if let Some(p) = self.pressed.take() {
            // Off the cells (past the last column) counts as the last one.
            let (c, r) = self
                .mouse_to_cell(Point::new(args.x, args.y))
                .unwrap_or((self.col_count - 1, self.row_count - 1));
            self.header_released(app, p, c, r);
            self.ctl.invalidate();
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.show_editor_with(app);
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        // Shift+wheel scrolls by columns.
        if args.shift.contains(ShiftKey::Shift) {
            let old = self.left_col;
            self.left_col = if args.delta > 0 {
                self.left_col.saturating_sub(1)
            } else {
                self.left_col + 1
            }
            .clamp(self.fixed_cols, self.col_count - 1);
            self.ctl.invalidate();
            args.handled = true;
            if old != self.left_col {
                crate::fire!(self.on_top_left_changed, app, self, &mut ());
            }
            return;
        }
        // Scrolls three rows per notch without moving the selection.
        let lines = ((args.delta * 3 / 120).unsigned_abs() as usize).max(1);
        let top = if args.delta > 0 {
            self.top_row.saturating_sub(lines)
        } else {
            self.top_row + lines
        };
        let old = self.top_row;
        self.top_row = top.clamp(self.fixed_rows, self.max_top_row());
        self.ctl.invalidate();
        args.handled = true;
        if old != self.top_row {
            crate::fire!(self.on_top_left_changed, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let (c, r) = (self.col, self.row);
        let rows_per_page = ((self.client_height() - self.visible_fixed_height())
            / self.default_row_height.max(1))
        .max(1) as usize;
        let shift = args.shift.contains(ShiftKey::Shift);
        let alt = args.shift.contains(ShiftKey::Alt);
        let handled = match key {
            VirtualKey::DOWN if alt => self.drop_down_pick_list(app),
            VirtualKey(0x73) => self.drop_down_pick_list(app), // F4
            VirtualKey::LEFT => {
                self.move_to(app, c.saturating_sub(1).max(self.fixed_cols), r, shift) || true
            }
            VirtualKey::RIGHT => {
                self.move_to(app, (c + 1).min(self.col_count - 1), r, shift) || true
            }
            VirtualKey::UP => {
                self.move_to(app, c, r.saturating_sub(1).max(self.fixed_rows), shift) || true
            }
            VirtualKey::DOWN => {
                self.move_to(app, c, (r + 1).min(self.row_count - 1), shift) || true
            }
            VirtualKey::HOME if args.shift.contains(ShiftKey::Ctrl) => {
                self.move_to(app, self.fixed_cols, self.fixed_rows, shift) || true
            }
            VirtualKey::END if args.shift.contains(ShiftKey::Ctrl) => {
                self.move_to(app, self.col_count - 1, self.row_count - 1, shift) || true
            }
            VirtualKey::HOME => self.move_to(app, self.fixed_cols, r, shift) || true,
            VirtualKey::END => self.move_to(app, self.col_count - 1, r, shift) || true,
            VirtualKey::PRIOR => {
                self.move_to(
                    app,
                    c,
                    r.saturating_sub(rows_per_page).max(self.fixed_rows),
                    shift,
                ) || true
            }
            VirtualKey::NEXT => {
                self.move_to(app, c, (r + rows_per_page).min(self.row_count - 1), shift) || true
            }
            VirtualKey::TAB if self.options.contains(GridOption::Tabs) => {
                let back = args.shift.contains(ShiftKey::Shift);
                let (nc, nr) = if back {
                    if c > self.fixed_cols {
                        (c - 1, r)
                    } else if r > self.fixed_rows {
                        (self.col_count - 1, r - 1)
                    } else {
                        (c, r)
                    }
                } else if c + 1 < self.col_count {
                    (c + 1, r)
                } else if r + 1 < self.row_count {
                    (self.fixed_cols, r + 1)
                } else {
                    (c, r)
                };
                self.select(app, nc, nr);
                true
            }
            VirtualKey::RETURN if self.editor.is_some() => {
                self.commit_editor(app);
                self.ctl.invalidate();
                true
            }
            VirtualKey::ESCAPE if self.editor.is_some() => {
                self.cancel_editor();
                true
            }
            VirtualKey::SPACE
                if self.editor.is_none()
                    && self.column(c).is_some_and(|col| {
                        col.button_style == ColumnButtonStyle::CheckboxColumn
                    }) =>
            {
                self.toggle_checkbox(app, c, r);
                true
            }
            VirtualKey::F1 => false,
            VirtualKey(0x71) => {
                // F2
                self.show_editor_with(app);
                true
            }
            VirtualKey::BACK if self.editor.is_some() => {
                if let Some(e) = &mut self.editor {
                    e.pop();
                }
                self.ctl.invalidate();
                true
            }
            VirtualKey::DELETE if self.editor.is_none() && self.cell_editable(c) => {
                self.set_cell(c, r, "");
                let mut a = SetEditTextArgs {
                    col: c,
                    row: r,
                    value: String::new(),
                };
                crate::fire!(self.on_set_edit_text, app, self, &mut a);
                true
            }
            _ => false,
        };
        if handled {
            args.key = None;
        }
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() || !self.cell_editable(self.col) {
            return;
        }
        if ch == ' '
            && self.editor.is_none()
            && self
                .column(self.col)
                .is_some_and(|c| c.button_style == ColumnButtonStyle::CheckboxColumn)
        {
            return;
        }
        if self.editor.is_none() {
            // Typing replaces the old value, after `OnGetEditText` and
            // `OnGetEditMask` have been asked.
            self.show_editor_with(app);
            if let Some(e) = &mut self.editor {
                e.clear();
            }
        }
        if let Some(e) = &mut self.editor {
            e.push(ch);
        }
        args.ch = None;
        self.ctl.invalidate();
    }
    fn do_exit(&mut self, app: &mut App) {
        self.commit_editor(app);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_grid(None, self, c, info);
        self.paint_vbar(c);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_grid(Some(app), self, c, info);
        self.paint_vbar(c);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => true,
            EditCommand::SelectAll => self.options.contains(GridOption::RangeSelect),
            EditCommand::Cut | EditCommand::Paste | EditCommand::Delete => {
                self.options.contains(GridOption::Editing)
            }
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.copy_to_clipboard(app),
            EditCommand::SelectAll if self.options.contains(GridOption::RangeSelect) => {
                self.col = self.fixed_cols;
                self.row = self.fixed_rows;
                self.anchor = Some((self.col_count - 1, self.row_count - 1));
                self.ctl.invalidate();
            }
            EditCommand::Cut | EditCommand::Delete
                if self.options.contains(GridOption::Editing) =>
            {
                // The editor open: the command is for its text.
                if let Some(e) = self.editor.as_mut() {
                    if cmd == EditCommand::Cut {
                        let text = std::mem::take(e);
                        app.set_clipboard_text(&text);
                        self.ctl.invalidate();
                    }
                    return true;
                }
                if cmd == EditCommand::Cut {
                    self.copy_to_clipboard(app);
                }
                let s = self.selection();
                for r in s.top..=s.bottom {
                    for c in s.left..=s.right {
                        if self.cell_editable(c) && !self.cell(c, r).is_empty() {
                            self.write_cell_checked(app, c, r, String::new());
                        }
                    }
                }
            }
            EditCommand::Paste if self.options.contains(GridOption::Editing) => {
                let text = app.clipboard_text();
                if let Some(e) = self.editor.as_mut() {
                    // Into the open editor: the first cell's text.
                    let first = text.split(['\t', '\r', '\n']).next().unwrap_or("");
                    e.push_str(first);
                    self.ctl.invalidate();
                    return true;
                }
                // Quoted cells with line breaks (Excel) stay one cell.
                let records = if text.contains('"') {
                    csv::parse_csv(&text, '\t')
                } else {
                    text.lines()
                        .map(|l| l.split('\t').map(str::to_string).collect())
                        .collect()
                };
                for (i, rec) in records.into_iter().enumerate() {
                    for (j, v) in rec.into_iter().enumerate() {
                        let (c, r) = (self.col + j, self.row + i);
                        if c < self.col_count
                            && r < self.row_count
                            && self.cell_editable(c)
                            && self.cell(c, r) != v
                        {
                            self.write_cell_checked(app, c, r, v);
                        }
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

crate::impl_component!(StringGrid, class = "StringGrid", control = ctl);

impl Component for StringGrid {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// The last fixed row shows the captions, then one row per item (a fixed
/// column is left alone); each row's item is in `Objects[0, row]` (plus
/// one: a column click sorts the rows).
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for StringGrid {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let n = items.rows.len();
        let width = items
            .rows
            .iter()
            .map(Vec::len)
            .chain([items.captions.len(), 1])
            .max()
            .unwrap_or(1);
        if self.columns.is_empty() {
            self.set_col_count(self.fixed_cols + width);
        }
        self.set_row_count(self.fixed_rows + n.max(1));
        let (fc, fr) = (self.fixed_cols, self.fixed_rows);
        if fr > 0 {
            for c in fc..self.col_count {
                self.set_cell(
                    c,
                    fr - 1,
                    items.captions.get(c - fc).cloned().unwrap_or_default(),
                );
            }
        }
        for r in fr..self.row_count {
            let row = items.rows.get(r - fr);
            for c in fc..self.col_count {
                self.set_cell(
                    c,
                    r,
                    row.and_then(|t| t.get(c - fc)).cloned().unwrap_or_default(),
                );
            }
            self.set_object(
                0,
                r,
                if row.is_some() {
                    (r - fr + 1) as u64
                } else {
                    0
                },
            );
        }
    }
    fn bound_index(&self) -> Option<usize> {
        if self.row < self.fixed_rows {
            return None;
        }
        (self.object(0, self.row) as usize).checked_sub(1)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let Some(row) = row else { return };
        if let Some(r) =
            (self.fixed_rows..self.row_count).find(|r| self.object(0, *r) == row as u64 + 1)
        {
            let c = self.col;
            self.set_selection(GridRect {
                left: c,
                top: r,
                right: c,
                bottom: r,
            });
        }
    }
}

/// The published properties of a grid class (the same for both).
macro_rules! grid_published {
    ($ty:ty $(; $($extra:tt)*)?) => {
        crate::published! {
            impl $ty {
                @base ctl;
                ColCount: Int { get(s) s.col_count as i64; set(s, v) s.set_col_count(v); }
                RowCount: Int { get(s) s.row_count as i64; set(s, v) s.set_row_count(v); }
                FixedCols: Int { get(s) s.fixed_cols as i64; set(s, v) s.set_fixed_cols(v); }
                FixedRows: Int { get(s) s.fixed_rows as i64; set(s, v) s.set_fixed_rows(v); }
                DefaultColWidth: Int (default_col_width, set_default_col_width);
                DefaultRowHeight: Int (default_row_height, set_default_row_height);
                FixedColor: Color (fixed_color, set_fixed_color);
                AlternateColor: Color (alternate_color, set_alternate_color);
                DefaultDrawing: Bool (default_drawing, set_default_drawing);
                ColumnClickSorts: Bool (column_click_sorts, set_column_click_sorts);
                Options: Set { get(s) s.options; set(s, v) s.set_options(v); }
                Columns: Collection (columns, set_columns_items);
                OnSelectCell: Event (on_select_cell);
                OnSetEditText: Event (on_set_edit_text);
                OnSelection: Event (on_selection);
                OnGetEditText: Event (on_get_edit_text);
                OnGetEditMask: Event (on_get_edit_mask);
                OnValidateEntry: Event (on_validate_entry);
                OnTopLeftChanged: Event (on_top_left_changed);
                OnHeaderClick: Event (on_header_click);
                OnColRowMoved: Event (on_col_row_moved);
                OnCheckboxToggled: Event (on_checkbox_toggled);
                OnButtonClick: Event (on_button_click);
                OnCompareCells: Event (on_compare_cells);
                OnDrawCell: Event (on_draw_cell);
                OnPrepareCanvas: Event (on_prepare_canvas);
                $($($extra)*)?
            }
        }
    };
}
pub(crate) use grid_published;

#[cfg(not(feature = "grid-extras"))]
grid_published!(StringGrid);
#[cfg(feature = "grid-extras")]
grid_published!(StringGrid; Images: Ref (images); OnGetCellText: Event (on_get_cell_text); OnSetCellText: Event (on_set_cell_text); OnLinkClick: Event (on_link_click););

/// Registers `DrawGrid` (`StringGrid` is in the standard list), the
/// grids' Rust paths and their event argument types.
pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    fn string_grid() -> Box<dyn Component> {
        Box::new(StringGrid::default())
    }
    fn draw_grid() -> Box<dyn Component> {
        Box::new(DrawGrid::default())
    }
    // Generic types: the code names them by their aliases.
    classes.register_with(
        "StringGrid",
        Some("ccl::grids::StringGrid"),
        std::rc::Rc::new(string_grid),
    );
    classes.register_with(
        "DrawGrid",
        Some("ccl::grids::DrawGrid"),
        std::rc::Rc::new(draw_grid),
    );
    crate::event::register_paint_args_type::<PrepareCanvasArgs>("ccl::grids::PrepareCanvasArgs");
    crate::event::register_args_type::<GetEditTextArgs>("ccl::grids::GetEditTextArgs");
    crate::event::register_args_type::<GetEditMaskArgs>("ccl::grids::GetEditMaskArgs");
    crate::event::register_args_type::<ValidateEntryArgs>("ccl::grids::ValidateEntryArgs");
    crate::event::register_args_type::<HeaderClickArgs>("ccl::grids::HeaderClickArgs");
    crate::event::register_args_type::<ColRowMovedArgs>("ccl::grids::ColRowMovedArgs");
    crate::event::register_args_type::<CheckboxToggledArgs>("ccl::grids::CheckboxToggledArgs");
    crate::event::register_args_type::<GridCellArgs>("ccl::grids::GridCellArgs");
    crate::event::register_args_type::<CompareCellsArgs>("ccl::grids::CompareCellsArgs");
    #[cfg(feature = "grid-extras")]
    extras::register_args();
}
