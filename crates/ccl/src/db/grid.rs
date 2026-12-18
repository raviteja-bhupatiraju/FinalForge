//! `DBGrid`: a dataset's records in a grid, one row per record, one
//! column per field, the current record marked in the indicator column.
//! Clicking a row moves the cursor; editing a cell edits the record, and
//! leaving the row posts it.  It is a `StringGrid` underneath.
//!
//! The columns are its `Columns` when it has some; otherwise the
//! dataset's persistent fields (`Fields`) that are visible; otherwise
//! every field (see [`super::fields`]).
//!
//! `Options` (`dgTitles`, `dgIndicator`, `dgRowSelect`, `dgMultiSelect`,
//! ...) shape it; `OnDrawColumnCell` draws cells (paint-time, see
//! [`crate::ownerdraw`]); a Boolean field shows a check box; a click on a
//! title fires `OnTitleClick` (and sorts, with `SortOnTitleClick`).

use std::cell::RefCell;
use std::rc::Rc;

use super::fields::{Column, ColumnButtonStyle, display_text};
use super::{
    Bookmark, DataOp, DataSetState, FieldKind, FieldValue, apply, data_set, set_text,
    source_data_set,
};
use crate::app::App;
use crate::collection::Collection;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, PaintInfo};
use crate::graphics::{Canvas, TextMetrics};
use crate::grids::{GridOption, StringGrid};
use crate::messages::{KeyArgs, KeyPressArgs, MouseArgs, MouseMoveArgs, MouseWheelArgs};
use crate::ownerdraw::{OwnerDrawState, PaintEvent};
use crate::types::*;

crate::ccl_enum! {
    /// `TDBGridOption`.
    pub enum DBGridOption {
        Editing => "dgEditing",
        AlwaysShowEditor => "dgAlwaysShowEditor",
        Titles => "dgTitles",
        Indicator => "dgIndicator",
        ColumnResize => "dgColumnResize",
        ColLines => "dgColLines",
        RowLines => "dgRowLines",
        Tabs => "dgTabs",
        RowSelect => "dgRowSelect",
        AlwaysShowSelection => "dgAlwaysShowSelection",
        ConfirmDelete => "dgConfirmDelete",
        CancelOnExit => "dgCancelOnExit",
        MultiSelect => "dgMultiSelect",
    }
}
pub type DBGridOptions = EnumSet<DBGridOption>;

/// The options of a new grid (Delphi's: Tab moves between the columns).
pub fn default_options() -> DBGridOptions {
    use DBGridOption::*;
    DBGridOptions::of(&[
        Editing,
        Titles,
        Indicator,
        ColumnResize,
        ColLines,
        RowLines,
        Tabs,
        ConfirmDelete,
        CancelOnExit,
    ])
}

/// `OnTitleClick`, `OnCellClick`, `OnEditButtonClick`: the column (its
/// index among those shown, and its field).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnArgs {
    pub column: usize,
    pub field_name: String,
}

/// `OnDrawColumnCell` (paint-time): a data cell to draw.  `text` and
/// `alignment` are what the grid draws by default
/// ([`default_draw_column_cell`]); set `handled` when the cell is done.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawColumnCellArgs {
    pub rect: Rect,
    /// The column, among those shown.
    pub column: usize,
    /// The record (0-based, as shown).
    pub record: usize,
    pub field_name: String,
    pub value: FieldValue,
    pub text: String,
    pub alignment: Alignment,
    pub font: Font,
    pub state: OwnerDrawState,
    pub handled: bool,
}

/// `DefaultDrawColumnCell`: the cell as the grid draws it.
pub fn default_draw_column_cell(c: &mut dyn Canvas, args: &DrawColumnCellArgs) {
    let (bg, fg) = if args.state.selected {
        (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
    } else {
        (Color::WINDOW, Color::WINDOW_TEXT)
    };
    draw_cell(c, args.rect, &args.text, args.alignment, bg, fg, &args.font);
}

/// A cell's background and text, as the grid draws them.
fn draw_cell(
    c: &mut dyn Canvas,
    r: Rect,
    text: &str,
    align: Alignment,
    bg: Color,
    fg: Color,
    font: &Font,
) {
    let thick = c.frame_thickness();
    let cell = Rect::new(r.left, r.top, r.right - 1, r.bottom - 1);
    c.fill_rect(cell, bg);
    let area = Rect::new(r.left + thick.cx / 2, r.top, r.right - thick.cx, r.bottom);
    let text = crate::graphics::fit_text(c, text, area.width().max(0), font);
    c.text_rect(area, &text, font, fg, align, TextLayout::Center);
}

/// A check box for a Boolean cell.
fn draw_check(c: &mut dyn Canvas, r: Rect, value: &FieldValue, bg: Color, fg: Color) {
    c.fill_rect(Rect::new(r.left, r.top, r.right - 1, r.bottom - 1), bg);
    let s = (r.height() - 6).clamp(7, 13);
    let (cx, cy) = (
        i32::midpoint(r.left, r.right),
        i32::midpoint(r.top, r.bottom),
    );
    let b = Rect::new(cx - s / 2, cy - s / 2, cx - s / 2 + s, cy - s / 2 + s);
    c.fill_rect(b, Color::WINDOW);
    c.frame_rect(b, fg);
    match value {
        FieldValue::Boolean(true) => {
            for i in 0..s / 3 {
                c.fill_rect(
                    Rect::new(b.left + 2 + i, cy + i - 1, b.left + 4 + i, cy + i + 1),
                    Color::WINDOW_TEXT,
                );
            }
            for i in 0..s / 2 {
                c.fill_rect(
                    Rect::new(
                        b.left + 2 + s / 3 + i,
                        cy + s / 3 - i - 2,
                        b.left + 4 + s / 3 + i,
                        cy + s / 3 - i,
                    ),
                    Color::WINDOW_TEXT,
                );
            }
        }
        FieldValue::Null => c.fill_rect(
            Rect::new(b.left + 3, b.top + 3, b.right - 3, b.bottom - 3),
            Color::GRAY_TEXT,
        ),
        _ => {}
    }
}

/// What the inner grid reported, applied once the grid is back.
#[derive(Clone, Debug)]
enum GridEvent {
    Select(usize),
    Edit {
        col: usize,
        row: usize,
        text: String,
    },
}

/// A column as shown: the field (index in the dataset) and how.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    field: Option<usize>,
    title: String,
    /// Pixels; `None`: sized to the values.
    width: Option<i32>,
    alignment: Alignment,
    read_only: bool,
    format: String,
    /// `DisplayValues` of a Boolean field.
    values: String,
    color: Color,
    button: ColumnButtonStyle,
    pick_list: Vec<String>,
    boolean: bool,
}

#[derive(Debug)]
pub struct DBGrid {
    pub(crate) grid: StringGrid,
    data_source: Option<ComponentId>,
    /// `Columns`.
    columns: Collection<Column>,
    options: DBGridOptions,
    /// The dataset version and dataset last shown, and the fingerprint of
    /// the columns and persistent fields they were shown with.
    seen: (u64, Option<ComponentId>, u64),
    shown: Vec<Shown>,
    /// The records shown (dataset values and bookmarks, for painting).
    values: Vec<Vec<FieldValue>>,
    events: Rc<RefCell<Vec<GridEvent>>>,
    /// `SelectedRows` (`dgMultiSelect`), and where a Shift-click range
    /// starts.
    selected: Vec<Bookmark>,
    anchor: Option<Bookmark>,
    /// The column last entered (`OnColEnter`/`OnColExit`).
    last_col: usize,
    /// The title cell pressed, and its column's width then.
    title_down: Option<(usize, i32)>,
    /// `DefaultDrawing`: the grid draws cells before `OnDrawColumnCell`.
    pub default_drawing: bool,
    /// `AlternateColor` of every other row (`clDefault`: none).
    pub alternate_color: Color,
    /// `TitleFont` (`Name` empty: the grid's font).
    pub title_font: Font,
    /// `SortOnTitleClick`: a title click orders the dataset by its field
    /// (again: descending).
    pub sort_on_title_click: bool,
    pub on_draw_column_cell: PaintEvent<DrawColumnCellArgs>,
    pub on_title_click: crate::event::Event<ColumnArgs>,
    pub on_cell_click: crate::event::Event<ColumnArgs>,
    pub on_edit_button_click: crate::event::Event<ColumnArgs>,
    pub on_col_enter: crate::event::Event<()>,
    pub on_col_exit: crate::event::Event<()>,
}

impl Default for DBGrid {
    fn default() -> Self {
        let mut grid = StringGrid::default();
        grid.ctl.set_size(320, 160);
        grid.set_options(grid.options().with(GridOption::ColSizing));
        let events: Rc<RefCell<Vec<GridEvent>>> = Rc::default();
        let e = events.clone();
        grid.on_select_cell
            .set(move |_, _, a| e.borrow_mut().push(GridEvent::Select(a.row)));
        let e = events.clone();
        grid.on_set_edit_text.set(move |_, _, a| {
            e.borrow_mut().push(GridEvent::Edit {
                col: a.col,
                row: a.row,
                text: a.value.clone(),
            })
        });
        let mut title_font = Font::default();
        title_font.name.clear();
        DBGrid {
            grid,
            data_source: None,
            columns: Collection::new(),
            options: default_options(),
            seen: (0, None, 0),
            shown: Vec::new(),
            values: Vec::new(),
            events,
            selected: Vec::new(),
            anchor: None,
            last_col: 1,
            title_down: None,
            default_drawing: true,
            alternate_color: Color::DEFAULT,
            title_font,
            sort_on_title_click: false,
            on_draw_column_cell: PaintEvent::default(),
            on_title_click: crate::event::Event::new(),
            on_cell_click: crate::event::Event::new(),
            on_edit_button_click: crate::event::Event::new(),
            on_col_enter: crate::event::Event::new(),
            on_col_exit: crate::event::Event::new(),
        }
    }
}

impl DBGrid {
    pub fn data_source(&self) -> Option<ComponentId> {
        self.data_source
    }
    pub fn set_data_source(&mut self, s: Option<ComponentId>) {
        self.data_source = s;
        self.seen = (0, None, 0);
        self.selected.clear();
    }
    /// `Columns`.
    pub fn columns(&self) -> &Collection<Column> {
        &self.columns
    }
    pub fn columns_mut(&mut self) -> &mut Collection<Column> {
        self.seen = (0, None, 0);
        &mut self.columns
    }
    /// The captions of the columns shown (the header row).
    pub fn titles(&self) -> Vec<String> {
        self.shown.iter().map(|s| s.title.clone()).collect()
    }
    /// `Options`.
    pub fn options(&self) -> DBGridOptions {
        self.options
    }
    pub fn set_options(&mut self, o: DBGridOptions) {
        self.options = o;
        if !o.contains(DBGridOption::MultiSelect) {
            self.selected.clear();
        }
        self.seen = (0, None, 0);
        self.grid.ctl.invalidate();
    }
    /// `SelectedRows`: the records chosen (`dgMultiSelect`).
    pub fn selected_rows(&self) -> &[Bookmark] {
        &self.selected
    }
    /// Adds or removes record `b` from `SelectedRows`.
    pub fn toggle_selected(&mut self, b: Bookmark) {
        match self.selected.iter().position(|x| *x == b) {
            Some(i) => {
                self.selected.remove(i);
            }
            None => self.selected.push(b),
        }
        self.grid.ctl.invalidate();
    }
    /// `SelectedRows.Clear`.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.grid.ctl.invalidate();
    }
    /// `SelectedIndex`: the current column among those shown.
    pub fn selected_index(&self) -> usize {
        self.grid.col().saturating_sub(1)
    }
    /// `SelectedField`: the current column's field name.
    pub fn selected_field(&self, app: &App) -> Option<String> {
        let ds = self.data_source.and_then(|s| source_data_set(app, s))?;
        let f = self.shown.get(self.selected_index())?.field?;
        data_set(app, ds)?.fields().get(f).map(|f| f.name.clone())
    }
    /// The grid it shows the records in.
    pub fn grid(&self) -> &StringGrid {
        &self.grid
    }

    /// The columns as a layout (`SaveLayout`): one line per column shown,
    /// `field<TAB>width<TAB>title`, widths as the user left them.
    pub fn save_layout(&self, app: &App) -> String {
        let ds = self
            .data_source
            .and_then(|s| source_data_set(app, s))
            .and_then(|d| data_set(app, d));
        self.shown
            .iter()
            .enumerate()
            .map(|(k, s)| {
                let field = s
                    .field
                    .and_then(|f| ds.and_then(|c| c.fields().get(f)).map(|f| f.name.clone()))
                    .unwrap_or_default();
                format!("{field}\t{}\t{}\n", self.grid.col_width(k + 1), s.title)
            })
            .collect()
    }
    /// `LoadLayout`: the columns of a [`DBGrid::save_layout`].
    pub fn load_layout(&mut self, layout: &str) {
        let cols = self.columns_mut();
        cols.clear();
        for line in layout.lines().filter(|l| !l.trim().is_empty()) {
            let mut p = line.split('\t');
            let c = cols.add();
            c.field_name = p.next().unwrap_or_default().to_string();
            c.width = p.next().and_then(|w| w.trim().parse().ok()).unwrap_or(0);
            c.title = p.next().unwrap_or_default().to_string();
        }
    }

    /// A fingerprint of the columns and of dataset `ds`'s persistent
    /// fields (0 when there are neither: no cost for a plain grid).
    fn layout_key(&self, app: &App, ds: Option<ComponentId>) -> u64 {
        use std::hash::{Hash, Hasher};
        let fields = ds
            .and_then(|d| app.get_dyn(d))
            .and_then(|c| c.as_data_set())
            .map(|d| d.persistent_fields());
        if self.columns.is_empty()
            && fields.is_none_or(Collection::is_empty)
            && self.options == default_options()
        {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.columns.iter().for_each(|c| c.hash(&mut h));
        fields.into_iter().flatten().for_each(|f| f.hash(&mut h));
        self.options.hash(&mut h);
        h.finish() | 1
    }

    /// The columns to show of dataset `ds`.
    fn layout(&self, app: &App, ds: ComponentId) -> Vec<Shown> {
        let Some(core) = data_set(app, ds) else {
            return Vec::new();
        };
        let fields = app
            .get_dyn(ds)
            .and_then(|c| c.as_data_set())
            .map(|d| d.persistent_fields());
        let find = |name: &str| {
            fields.and_then(|f| f.iter().find(|p| p.field_name.eq_ignore_ascii_case(name)))
        };
        let boolean = |f: Option<usize>| {
            f.and_then(|f| core.fields().get(f))
                .is_some_and(|f| f.kind == FieldKind::Boolean)
        };
        let plain = |field: Option<usize>, title: String, alignment| Shown {
            field,
            title,
            width: None,
            alignment,
            read_only: false,
            format: String::new(),
            values: String::new(),
            color: Color::DEFAULT,
            button: ColumnButtonStyle::Auto,
            pick_list: Vec::new(),
            boolean: boolean(field),
        };
        if !self.columns.is_empty() {
            return self
                .columns
                .iter()
                .filter(|c| c.visible)
                .map(|c| {
                    let pf = find(&c.field_name);
                    let field = core.field_index(&c.field_name);
                    let title = if !c.title.is_empty() {
                        c.title.clone()
                    } else {
                        pf.map_or(c.field_name.clone(), |p| p.caption().to_string())
                    };
                    let width = if c.width > 0 {
                        Some(c.width)
                    } else {
                        pf.filter(|p| p.display_width > 0)
                            .map(|p| chars_width(p.display_width))
                    };
                    let format = pf.map(|p| p.display_format.clone()).unwrap_or_default();
                    let values = pf.map(|p| p.ext.display_values.clone()).unwrap_or_default();
                    Shown {
                        field,
                        title,
                        width,
                        alignment: c.alignment,
                        read_only: c.read_only || pf.is_some_and(|p| p.read_only || p.is_virtual()),
                        boolean: boolean(field) && format.is_empty() && values.is_empty(),
                        format,
                        values,
                        color: c.ext.color,
                        button: c.ext.button_style,
                        pick_list: c.ext.pick_list.clone(),
                    }
                })
                .collect();
        }
        if let Some(fields) = fields.filter(|f| !f.is_empty()) {
            return fields
                .iter()
                .filter(|p| p.visible)
                .map(|p| {
                    let field = core.field_index(&p.field_name);
                    let mut s = plain(field, p.caption().to_string(), p.alignment);
                    s.width = (p.display_width > 0).then(|| chars_width(p.display_width));
                    s.read_only = p.read_only || p.is_virtual();
                    s.format = p.display_format.clone();
                    s.values = p.ext.display_values.clone();
                    s.boolean = s.boolean && s.format.is_empty() && s.values.is_empty();
                    s
                })
                .collect();
        }
        core.fields()
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mut s = plain(
                    Some(i),
                    f.name.clone(),
                    if f.kind.is_numeric() {
                        Alignment::RightJustify
                    } else {
                        Alignment::LeftJustify
                    },
                );
                s.read_only = i >= core.stored_field_count();
                s
            })
            .collect()
    }

    /// The inner grid's options from `Options` and whether the dataset
    /// takes edits.
    fn apply_options(&mut self, editable: bool) {
        use DBGridOption as D;
        let o = self.options;
        let mut g = self.grid.options();
        let set = |g: crate::grids::GridOptions, opt: GridOption, on: bool| {
            if on { g.with(opt) } else { g.without(opt) }
        };
        g = set(
            g,
            GridOption::Editing,
            editable && o.contains(D::Editing) && !o.contains(D::RowSelect),
        );
        g = set(
            g,
            GridOption::AlwaysShowEditor,
            o.contains(D::AlwaysShowEditor),
        );
        g = set(g, GridOption::ColSizing, o.contains(D::ColumnResize));
        g = set(g, GridOption::VertLine, o.contains(D::ColLines));
        g = set(g, GridOption::HorzLine, o.contains(D::RowLines));
        g = set(g, GridOption::Tabs, o.contains(D::Tabs));
        g = set(g, GridOption::RowSelect, o.contains(D::RowSelect));
        if g != self.grid.options() {
            self.grid.set_options(g);
        }
        let titles = if o.contains(D::Titles) {
            self.grid.default_row_height
        } else {
            0
        };
        if self.grid.row_height(0) != titles {
            self.grid.set_row_height(0, titles);
        }
    }

    /// Shows the records again when the dataset changed.
    fn refresh(&mut self, app: &mut App) {
        let ds = self.data_source.and_then(|s| source_data_set(app, s));
        let Some(core) = ds.and_then(|d| data_set(app, d)) else {
            if self.seen != (0, None, 0) {
                self.grid.set_col_count(2);
                self.grid.set_row_count(2);
                self.grid.clear();
                self.seen = (0, None, 0);
                self.shown.clear();
                self.values.clear();
            }
            return;
        };
        let key = self.layout_key(app, ds);
        if self.seen == (core.version(), ds, key) {
            return;
        }
        self.seen = (core.version(), ds, key);
        self.shown = self.layout(app, ds.unwrap());
        let shown = &self.shown;
        let inserting = core.state() == DataSetState::Insert;
        let records = core.record_count() + usize::from(inserting);
        let current = if inserting {
            core.record_count()
        } else {
            core.rec_no()
        };
        let fields: Vec<Option<usize>> = shown.iter().map(|s| s.field).collect();
        let mut values: Vec<Vec<FieldValue>> = core
            .records()
            .map(|r| {
                fields
                    .iter()
                    .map(|f| {
                        f.and_then(|f| r.values.get(f))
                            .cloned()
                            .unwrap_or(FieldValue::Null)
                    })
                    .collect()
            })
            .collect();
        if inserting {
            values.push(vec![FieldValue::Null; fields.len()]);
        }
        // The current record shows its edit buffer.
        if core.modified()
            && let Some(r) = values.get_mut(current)
        {
            *r = fields
                .iter()
                .map(|f| {
                    f.and_then(|f| core.value(f))
                        .cloned()
                        .unwrap_or(FieldValue::Null)
                })
                .collect();
        }
        let mut rows: Vec<Vec<String>> = values
            .iter()
            .map(|r| r.iter().zip(shown).map(|(v, s)| shown_text(v, s)).collect())
            .collect();
        let editable = core.can_modify();
        let get_text = app
            .get_dyn(ds.unwrap())
            .and_then(|c| c.as_data_set())
            .is_some_and(|d| d.assigned(super::DataSetEvent::OnFieldGetText));
        let browsing = !core.modified();
        let count = core.record_count();
        let marker = match core.state() {
            DataSetState::Edit => "\u{270E}",
            DataSetState::Insert => "*",
            _ => "\u{25B6}",
        };
        // `OnFieldGetText` (the stored records only: the edited one shows its buffer).
        if get_text {
            let recs: Vec<usize> = (0..count).filter(|&r| browsing || r != current).collect();
            let mut texts: Vec<Vec<String>> = recs.iter().map(|&r| rows[r].clone()).collect();
            super::get_texts(app, ds.unwrap(), &recs, &fields, &mut texts, true);
            for (r, t) in recs.into_iter().zip(texts) {
                rows[r] = t;
            }
        }
        self.values = values;
        let shown = &self.shown;
        let g = &mut self.grid;
        g.set_col_count(shown.len().max(1) + 1);
        g.set_row_count(records.max(1) + 1);
        g.clear();
        g.set_col_width(
            0,
            if self.options.contains(DBGridOption::Indicator) {
                18
            } else {
                0
            },
        );
        for (c, col) in shown.iter().enumerate() {
            g.set_cell(c + 1, 0, col.title.clone());
            let width = col.width.unwrap_or_else(|| {
                let longest = rows
                    .iter()
                    .take(200)
                    .filter_map(|r| r.get(c))
                    .map(|s| s.chars().count())
                    .max()
                    .unwrap_or(0)
                    .max(col.title.chars().count());
                chars_width(longest.min(40) as i32).max(48)
            });
            g.set_col_width(c + 1, width);
            g.set_col_alignment(c + 1, col.alignment);
        }
        for (r, texts) in rows.into_iter().enumerate() {
            // Only the current record is marked.
            g.set_cell(0, r + 1, "");
            for (c, v) in texts.into_iter().enumerate() {
                g.set_cell(c + 1, r + 1, v);
            }
        }
        if records > 0 {
            g.set_cell(0, current + 1, marker);
        }
        self.apply_options(editable);
        // Follow the cursor (the events this raises are about this row).
        let g = &mut self.grid;
        let col = g.col().max(1);
        g.select(app, col, current + 1);
        self.events.borrow_mut().clear();
        // Bookmarks of records gone are dropped.
        if !self.selected.is_empty()
            && let Some(core) = ds.and_then(|d| data_set(app, d))
        {
            self.selected.retain(|b| core.bookmark_valid(*b));
        }
    }

    /// Applies what the user did in the grid: edits first (at their own
    /// record), then moving the cursor (which posts them).
    fn apply_events(&mut self, app: &mut App) {
        let events: Vec<GridEvent> = self.events.borrow_mut().drain(..).collect();
        let Some(ds) = self.data_source.and_then(|s| source_data_set(app, s)) else {
            return;
        };
        let (edits, selects): (Vec<_>, Vec<_>) = events
            .into_iter()
            .partition(|e| matches!(e, GridEvent::Edit { .. }));
        for e in edits {
            // Row 0 is the title row: no record to edit there.
            let GridEvent::Edit { col, row, text } = e else {
                continue;
            };
            if row == 0 {
                continue;
            }
            let Some(field) = self
                .shown
                .get(col.wrapping_sub(1))
                .filter(|s| !s.read_only)
                .and_then(|s| s.field)
            else {
                continue;
            };
            let Some(name) =
                data_set(app, ds).and_then(|c| c.fields().get(field).map(|f| f.name.clone()))
            else {
                continue;
            };
            let at = data_set(app, ds).map_or(0, |c| {
                if c.state() == DataSetState::Insert {
                    c.record_count()
                } else {
                    c.rec_no()
                }
            });
            if row != at + 1 {
                let _ = apply(app, ds, DataOp::MoveTo(row - 1));
            }
            if let Err(e) = set_text(app, ds, &name, &text) {
                app.handle_exception(format!("{name}: {e}"));
            }
        }
        if let Some(GridEvent::Select(row)) = selects.last() {
            let count = data_set(app, ds).map_or(0, super::DataSetCore::record_count);
            if (1..=count).contains(row)
                && let Err(e) = apply(app, ds, DataOp::MoveTo(row - 1))
            {
                app.handle_exception(e.to_string());
            }
        }
        // Show the result (an edit that did not post is redrawn as stored).
        self.seen = (0, None, 0);
        self.refresh(app);
        self.check_editor(app);
        self.col_changed(app);
    }

    /// Makes cell (`col`, `row`) of the inner grid, and its record, current;
    /// whether it is.
    #[cfg(feature = "accessibility")]
    pub(crate) fn select_cell(&mut self, app: &mut App, col: usize, row: usize) -> bool {
        self.grid.select(app, col, row);
        self.apply_events(app);
        (self.grid.col(), self.grid.row()) == (col, row)
    }

    /// `OnColExit` / `OnColEnter` when the current column changed.
    fn col_changed(&mut self, app: &mut App) {
        let col = self.grid.col();
        if col != self.last_col {
            crate::fire!(self.on_col_exit, app, self, &mut ());
            self.last_col = col;
            crate::fire!(self.on_col_enter, app, self, &mut ());
        }
    }

    /// A read-only column takes no editor; an editor that just opened on a
    /// formatted value edits the stored one.
    fn check_editor(&mut self, app: &App) {
        let Some(text) = self.grid.editor_text() else {
            return;
        };
        let Some(col) = self.shown.get(self.grid.col().wrapping_sub(1)) else {
            return;
        };
        if col.read_only || col.field.is_none() || col.boolean {
            self.grid.cancel_editor();
            return;
        }
        if (col.format.is_empty() && col.values.is_empty())
            || text != self.grid.cell(self.grid.col(), self.grid.row())
        {
            return;
        }
        let ds = self.data_source.and_then(|s| source_data_set(app, s));
        let raw = ds
            .and_then(|d| data_set(app, d))
            .and_then(|c| col.field.and_then(|i| c.value(i)))
            .map(super::FieldValue::display);
        if let Some(raw) = raw {
            self.grid.set_editor_text(raw);
        }
    }

    /// The column `col` (of the inner grid) as event arguments.
    fn column_args(&self, app: &App, col: usize) -> ColumnArgs {
        let ds = self
            .data_source
            .and_then(|s| source_data_set(app, s))
            .and_then(|d| data_set(app, d));
        let field_name = self
            .shown
            .get(col.wrapping_sub(1))
            .and_then(|s| s.field)
            .and_then(|f| ds.and_then(|c| c.fields().get(f)).map(|f| f.name.clone()))
            .unwrap_or_default();
        ColumnArgs {
            column: col.saturating_sub(1),
            field_name,
        }
    }

    /// A title was clicked: `OnTitleClick`, and the sort.
    fn title_click(&mut self, app: &mut App, col: usize) {
        let mut a = self.column_args(app, col);
        if self.sort_on_title_click
            && !a.field_name.is_empty()
            && let Some(ds) = self.data_source.and_then(|s| source_data_set(app, s))
            && let Some(d) = app.get_dyn_mut(ds).and_then(|c| c.as_data_set_mut())
        {
            let now = d.core().index_field_names().to_string();
            let next = if now.eq_ignore_ascii_case(&a.field_name) {
                format!("{}:D", a.field_name)
            } else {
                a.field_name.clone()
            };
            d.core_mut().set_index_field_names(next);
        }
        crate::fire!(self.on_title_click, app, self, &mut a);
    }

    /// Toggles a Boolean cell (a click on its box, or Space).
    fn toggle_boolean(&mut self, app: &mut App, col: usize) -> bool {
        let Some(s) = self
            .shown
            .get(col.wrapping_sub(1))
            .filter(|s| s.boolean && !s.read_only && s.field.is_some())
        else {
            return false;
        };
        let Some(ds) = self.data_source.and_then(|s| source_data_set(app, s)) else {
            return false;
        };
        let Some(core) = data_set(app, ds) else {
            return false;
        };
        if !core.can_modify() || !self.options.contains(DBGridOption::Editing) {
            return false;
        }
        let f = s.field.unwrap();
        let name = core.fields()[f].name.clone();
        let now = core.value(f).is_some_and(FieldValue::as_boolean);
        let _ = super::set_value(app, ds, &name, FieldValue::Boolean(!now));
        self.seen = (0, None, 0);
        self.refresh(app);
        true
    }

    /// The record shown at grid row `row`'s bookmark.
    fn bookmark_of(&self, app: &App, row: usize) -> Option<Bookmark> {
        let ds = self.data_source.and_then(|s| source_data_set(app, s))?;
        data_set(app, ds)?.bookmark_at(row.checked_sub(1)?)
    }

    /// The first data row shown, and each column's left edge and width.
    fn visible_cells(&self) -> (usize, Vec<(usize, i32, i32)>) {
        let title_h = self.grid.row_height(0);
        let top = self
            .grid
            .mouse_to_cell(Point::new(1, title_h + 1))
            .map_or(1, |(_, r)| r.max(1));
        let cols = (1..self.grid.col_count()).filter_map(|c| {
            let r = self.grid.cell_rect(c, top);
            (!r.is_empty()).then_some((c, r.left, r.width()))
        });
        (top, cols.collect())
    }
}

/// `v` as column `s` shows it.
fn shown_text(v: &FieldValue, s: &Shown) -> String {
    if !s.values.is_empty() && matches!(v, FieldValue::Boolean(_)) {
        return display_text(v, &s.values);
    }
    display_text(v, &s.format)
}

crate::impl_component!(DBGrid, class = "DBGrid", control = grid.ctl);

impl Component for DBGrid {
    fn wants_idle(&self) -> bool {
        self.data_source.is_some() || self.seen != (0, None, 0)
    }
    fn idle(&mut self, app: &mut App) {
        self.refresh(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.data_source == Some(component) {
            self.data_source = None;
        }
    }
}

impl Control for DBGrid {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        self.grid.wants_key(key, shift)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        let cell = self.grid.mouse_to_cell(Point::new(args.x, args.y));
        let before = (self.grid.col(), self.grid.row());
        self.title_down = cell
            .filter(|(c, r)| *r == 0 && *c >= 1 && self.options.contains(DBGridOption::Titles))
            .map(|(c, _)| (c, self.grid.col_width(c)));
        self.grid.mouse_down(app, args);
        self.apply_events(app);
        let Some((col, row)) = cell.filter(|(c, r)| *r >= 1 && *c >= 1) else {
            return;
        };
        if args.button != MouseButton::Left {
            return;
        }
        // `dgMultiSelect`: Ctrl toggles a record, Shift takes a range.
        if self.options.contains(DBGridOption::MultiSelect) {
            let b = self.bookmark_of(app, row);
            if args.shift.contains(ShiftKey::Ctrl) {
                if let Some(b) = b {
                    self.toggle_selected(b);
                    self.anchor = Some(b);
                }
            } else if args.shift.contains(ShiftKey::Shift) {
                let ds = self
                    .data_source
                    .and_then(|s| source_data_set(app, s))
                    .and_then(|d| data_set(app, d));
                if let (Some(core), Some(from)) = (
                    ds,
                    self.anchor
                        .and_then(|a| ds.and_then(|c| c.bookmark_position(a))),
                ) {
                    let to = row - 1;
                    self.selected = (from.min(to)..=from.max(to))
                        .filter_map(|p| core.bookmark_at(p))
                        .collect();
                    self.grid.ctl.invalidate();
                }
            } else {
                self.selected.clear();
                self.anchor = b;
                self.grid.ctl.invalidate();
            }
        }
        // A click on the box of a Boolean cell of the current record toggles it.
        if before == (col, row)
            || self.shown.get(col - 1).is_some_and(|s| s.boolean) && before.1 == row
        {
            self.toggle_boolean(app, col);
        }
        let mut a = self.column_args(app, col);
        crate::fire!(self.on_cell_click, app, self, &mut a);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        self.grid.mouse_move(app, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.grid.mouse_up(app, args);
        let cell = self.grid.mouse_to_cell(Point::new(args.x, args.y));
        // A title clicked (not a column resized).
        if let Some((col, width)) = self.title_down.take()
            && cell == Some((col, 0))
            && self.grid.col_width(col) == width
        {
            self.title_click(app, col);
        }
        self.apply_events(app);
    }
    fn dbl_click(&mut self, app: &mut App) {
        let col = self.grid.col();
        if self
            .shown
            .get(col.wrapping_sub(1))
            .is_some_and(|s| s.button == ColumnButtonStyle::Ellipsis)
        {
            let mut a = self.column_args(app, col);
            crate::fire!(self.on_edit_button_click, app, self, &mut a);
            return;
        }
        self.grid.dbl_click(app);
        self.apply_events(app);
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        self.grid.mouse_wheel(app, args);
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        let ds = self.data_source.and_then(|s| source_data_set(app, s));
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let col = self.grid.col();
        let shown = self.shown.get(col.wrapping_sub(1)).cloned();
        match args.key {
            // Escape cancels the record's changes; Insert adds one, as in Delphi.
            Some(VirtualKey::ESCAPE) if !self.grid.is_editing() && ds.is_some() => {
                let _ = apply(app, ds.unwrap(), DataOp::Cancel);
                args.key = None;
                return;
            }
            Some(VirtualKey::INSERT)
                if ds.is_some() && self.options.contains(DBGridOption::Editing) =>
            {
                let _ = apply(app, ds.unwrap(), DataOp::Insert);
                args.key = None;
                return;
            }
            // Ctrl+Delete deletes the record (asking first with `dgConfirmDelete`).
            Some(VirtualKey::DELETE) if ctrl && ds.is_some() && !self.grid.is_editing() => {
                args.key = None;
                if self.options.contains(DBGridOption::ConfirmDelete) {
                    let r = app.message_dlg(
                        "Confirm",
                        "Delete record?",
                        MsgDlgType::Confirmation,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok, MsgDlgBtn::Cancel]),
                    );
                    if r != ModalResult::Ok {
                        return;
                    }
                }
                let _ = apply(app, ds.unwrap(), DataOp::Delete);
                return;
            }
            // Space toggles a Boolean cell.
            Some(VirtualKey::SPACE)
                if !self.grid.is_editing() && shown.as_ref().is_some_and(|s| s.boolean) =>
            {
                if self.toggle_boolean(app, col) {
                    args.key = None;
                }
                return;
            }
            // Ctrl+Return (an ellipsis column): `OnEditButtonClick`.
            Some(VirtualKey::RETURN)
                if ctrl
                    && shown
                        .as_ref()
                        .is_some_and(|s| s.button == ColumnButtonStyle::Ellipsis) =>
            {
                args.key = None;
                let mut a = self.column_args(app, col);
                crate::fire!(self.on_edit_button_click, app, self, &mut a);
                return;
            }
            // Alt/Ctrl+Down: the next `PickList` value.
            Some(VirtualKey::DOWN)
                if (ctrl || args.shift.contains(ShiftKey::Alt))
                    && shown
                        .as_ref()
                        .is_some_and(|s| !s.pick_list.is_empty() && !s.read_only) =>
            {
                args.key = None;
                let s = shown.unwrap();
                if let (Some(ds), Some(f)) = (ds, s.field) {
                    let core = data_set(app, ds);
                    let name = core
                        .and_then(|c| c.fields().get(f))
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    let now = core
                        .and_then(|c| c.value(f))
                        .map(FieldValue::display)
                        .unwrap_or_default();
                    let next = s
                        .pick_list
                        .iter()
                        .position(|p| *p == now)
                        .map_or(0, |i| (i + 1) % s.pick_list.len());
                    let _ = set_text(app, ds, &name, &s.pick_list[next]);
                    self.seen = (0, None, 0);
                    self.refresh(app);
                }
                return;
            }
            _ => {}
        }
        self.grid.key_down(app, args);
        self.apply_events(app);
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        self.grid.key_press(app, args);
        self.apply_events(app);
    }
    fn do_exit(&mut self, app: &mut App) {
        self.grid.do_exit(app);
        self.apply_events(app);
        // `dgCancelOnExit`: an untouched new record is dropped.
        if self.options.contains(DBGridOption::CancelOnExit)
            && let Some(ds) = self.data_source.and_then(|s| source_data_set(app, s))
            && data_set(app, ds).is_some_and(|c| {
                c.state() == DataSetState::Insert
                    && c.current_values().iter().all(FieldValue::is_null)
            })
        {
            let _ = apply(app, ds, DataOp::Cancel);
        }
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        self.grid.preferred_size(m)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.grid.paint(c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.grid.paint(c, info);
        let alternate = self.alternate_color != Color::DEFAULT;
        let colored = self
            .shown
            .iter()
            .any(|s| s.color != Color::DEFAULT || s.boolean);
        let custom_title =
            !self.title_font.name.is_empty() && self.options.contains(DBGridOption::Titles);
        if self.shown.is_empty()
            || !(alternate
                || colored
                || custom_title
                || !self.selected.is_empty()
                || self.on_draw_column_cell.is_assigned())
        {
            return;
        }
        let (top, cols) = self.visible_cells();
        let client = info.client;
        if custom_title {
            for &(col, x, w) in &cols {
                let r = Rect::bounds(x, 0, w, self.grid.row_height(0));
                draw_cell(
                    c,
                    r,
                    self.grid.cell(col, 0),
                    Alignment::LeftJustify,
                    self.grid.fixed_color,
                    Color::BTN_TEXT,
                    &self.title_font,
                );
            }
        }
        let ds = self
            .data_source
            .and_then(|s| source_data_set(app, s))
            .and_then(|d| data_set(app, d));
        let selected_pos: Vec<usize> = ds
            .map(|core| {
                self.selected
                    .iter()
                    .filter_map(|b| core.bookmark_position(*b))
                    .collect()
            })
            .unwrap_or_default();
        let field_names: Vec<String> = self
            .shown
            .iter()
            .map(|s| {
                s.field
                    .and_then(|f| ds.and_then(|c| c.fields().get(f)))
                    .map(|f| f.name.clone())
                    .unwrap_or_default()
            })
            .collect();
        let row_select = self.options.contains(DBGridOption::RowSelect);
        let mut y = self.grid.row_height(0);
        for row in top..self.grid.row_count() {
            if y >= client.bottom {
                break;
            }
            let h = self.grid.row_height(row);
            let record = row - 1;
            let in_selection = selected_pos.contains(&record);
            let current = row == self.grid.row();
            for &(col, x, w) in &cols {
                let Some(s) = self.shown.get(col - 1) else {
                    continue;
                };
                let r = Rect::bounds(x, y, w, h);
                let focus_cell = current && (row_select || col == self.grid.col()) && info.focused;
                let value = self
                    .values
                    .get(record)
                    .and_then(|v| v.get(col - 1))
                    .cloned()
                    .unwrap_or(FieldValue::Null);
                let (bg, fg) = if in_selection || focus_cell {
                    (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
                } else if s.color != Color::DEFAULT {
                    (s.color, Color::WINDOW_TEXT)
                } else if alternate && record % 2 == 1 {
                    (self.alternate_color, Color::WINDOW_TEXT)
                } else {
                    (info.color, Color::WINDOW_TEXT)
                };
                let editing = focus_cell && self.grid.is_editing();
                if self.default_drawing && !editing {
                    let repaint = in_selection
                        || s.color != Color::DEFAULT
                        || (alternate && record % 2 == 1)
                        || s.boolean;
                    if s.boolean && record < self.values.len() {
                        draw_check(c, r, &value, bg, fg);
                    } else if repaint {
                        draw_cell(
                            c,
                            r,
                            self.grid.cell(col, row),
                            s.alignment,
                            bg,
                            fg,
                            &info.font,
                        );
                    }
                }
                if self.on_draw_column_cell.is_assigned() && record < self.values.len() && !editing
                {
                    if !self.default_drawing {
                        c.fill_rect(Rect::new(r.left, r.top, r.right - 1, r.bottom - 1), bg);
                    }
                    let mut a = DrawColumnCellArgs {
                        rect: r,
                        column: col - 1,
                        record,
                        field_name: field_names[col - 1].clone(),
                        value,
                        text: self.grid.cell(col, row).to_string(),
                        alignment: s.alignment,
                        font: info.font.clone(),
                        state: OwnerDrawState {
                            selected: in_selection || focus_cell,
                            focused: focus_cell,
                            disabled: !info.enabled,
                            ..Default::default()
                        },
                        handled: false,
                    };
                    self.on_draw_column_cell.fire(app, self, c, &mut a);
                }
            }
            y += h;
        }
    }
}

crate::published! {
    impl DBGrid {
        @base grid.ctl;
        DataSource: Ref { get(s) s.data_source; set(s, v) s.set_data_source(v); }
        Columns: Collection (columns);
        Options: Set { get(s) s.options; set(s, v) s.set_options(v); }
        DefaultRowHeight: Int { get(s) s.grid.default_row_height; set(s, v) s.grid.default_row_height = v; }
        FixedColor: Color { get(s) s.grid.fixed_color; set(s, v) s.grid.fixed_color = v; }
        AlternateColor: Color (alternate_color);
        DefaultDrawing: Bool (default_drawing);
        TitleFont: Object (title_font);
        SortOnTitleClick: Bool (sort_on_title_click);
        OnDrawColumnCell: Event (on_draw_column_cell);
        OnTitleClick: Event (on_title_click);
        OnCellClick: Event (on_cell_click);
        OnEditButtonClick: Event (on_edit_button_click);
        OnColEnter: Event (on_col_enter);
        OnColExit: Event (on_col_exit);
    }
}

/// The width of a column `chars` characters wide.
fn chars_width(chars: i32) -> i32 {
    chars * 7 + 12
}
