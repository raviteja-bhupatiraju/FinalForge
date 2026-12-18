//! `FlowPanel` and `GridPanel` (Delphi's, WinForms' `FlowLayoutPanel`
//! and `TableLayoutPanel`): panels that place their children themselves.
//! A child's `BorderSpacing` is its margin.
//!
//! Both have a `ControlCollection` naming their controls: a grid panel's
//! says which cell (and how many cells) each control takes, a flow
//! panel's where a line breaks (`WrapAfter`).

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::extctrls::Panel;
use crate::graphics::Canvas;
use crate::reflect::{PropError, PropInfo, PropKind, Reflect, Value};
use crate::types::*;

crate::ccl_enum! {
    /// `FlowStyle`: where the first child goes and which way they run.
    #[derive(Default)]
    pub enum FlowStyle {
        #[default]
        LeftRightTopBottom => "fsLeftRightTopBottom",
        RightLeftTopBottom => "fsRightLeftTopBottom",
        LeftRightBottomTop => "fsLeftRightBottomTop",
        RightLeftBottomTop => "fsRightLeftBottomTop",
        TopBottomLeftRight => "fsTopBottomLeftRight",
        BottomTopLeftRight => "fsBottomTopLeftRight",
        TopBottomRightLeft => "fsTopBottomRightLeft",
        BottomTopRightLeft => "fsBottomTopRightLeft",
    }
}

// ---------------------------------------------------------------------------
// ControlCollection
// ---------------------------------------------------------------------------

/// An entry of a `ControlCollection` (`TControlItem`): a control, by name
/// (`Control = Button1`), and where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlItem {
    pub control: String,
    /// The cell (grid panel).
    pub column: i32,
    pub row: i32,
    /// How many columns and rows it spans (grid panel).
    pub column_span: i32,
    pub row_span: i32,
    /// A new line after it (flow panel).
    pub wrap_after: bool,
}

impl Default for ControlItem {
    fn default() -> Self {
        ControlItem {
            control: String::new(),
            column: 0,
            row: 0,
            column_span: 1,
            row_span: 1,
            wrap_after: false,
        }
    }
}

impl CollectionItem for ControlItem {
    fn display_name(&self) -> String {
        if self.control.is_empty() {
            "(none)".into()
        } else {
            self.control.clone()
        }
    }
}

/// Which properties a control item streams: a grid panel's cell, or a
/// flow panel's line break.  Kept in the item so one type serves both.
const GRID_PROPS: [&str; 5] = ["Control", "Column", "Row", "ColumnSpan", "RowSpan"];

impl Reflect for ControlItem {
    fn props(&self, out: &mut Vec<PropInfo>) {
        let kind = |n: &str| match n {
            "Control" => PropKind::Str,
            "WrapAfter" => PropKind::Bool,
            _ => PropKind::Int,
        };
        for n in GRID_PROPS.iter().chain(&["WrapAfter"]) {
            // The flow panel's items have no cell, the grid panel's no
            // line break: only what differs from the default is stored
            // beyond `Control`.
            let stored = match *n {
                "Control" => true,
                "WrapAfter" => self.wrap_after,
                "ColumnSpan" => self.column_span != 1,
                "RowSpan" => self.row_span != 1,
                _ => !self.wrap_after,
            };
            out.push(PropInfo {
                name: n,
                kind: kind(n),
                stored,
            });
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        Some(match name.to_ascii_lowercase().as_str() {
            // A component reference, written bare as Delphi does.
            "control" => Value::Ident(self.control.clone()),
            "column" => Value::Int(self.column as i64),
            "row" => Value::Int(self.row as i64),
            "columnspan" => Value::Int(self.column_span as i64),
            "rowspan" => Value::Int(self.row_span as i64),
            "wrapafter" => Value::Bool(self.wrap_after),
            _ => return None,
        })
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        let int = |v: &Value| {
            v.as_int()
                .map(|i| i as i32)
                .ok_or_else(|| PropError::TypeMismatch {
                    property: name.to_string(),
                    expected: PropKind::Int,
                })
        };
        match name.to_ascii_lowercase().as_str() {
            "control" => {
                self.control = match &value {
                    Value::Ident(s) | Value::Str(s) | Value::RefName(s) => s.clone(),
                    Value::Nil => String::new(),
                    _ => {
                        return Err(PropError::TypeMismatch {
                            property: name.into(),
                            expected: PropKind::Str,
                        });
                    }
                }
            }
            "column" => self.column = int(&value)?,
            "row" => self.row = int(&value)?,
            "columnspan" => self.column_span = int(&value)?.max(1),
            "rowspan" => self.row_span = int(&value)?.max(1),
            "wrapafter" => {
                self.wrap_after = value.as_bool().ok_or_else(|| PropError::TypeMismatch {
                    property: name.into(),
                    expected: PropKind::Bool,
                })?
            }
            _ => return Err(PropError::NoSuchProperty(name.into())),
        }
        Ok(())
    }
}

/// The child of `ctl` named `name`.
fn child_named(app: &App, ctl: &ControlBase, name: &str) -> Option<ComponentId> {
    ctl.children().iter().copied().find(|c| {
        app.get_dyn(*c)
            .is_some_and(|x| x.name().eq_ignore_ascii_case(name))
    })
}

/// How a control sits in its cell, from its `Align` and `Anchors`: both
/// sides anchored (or `alClient`) stretches it, one side puts it there,
/// none centers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellAlign {
    /// -1 start, 0 center, 1 end, 2 stretch; horizontal and vertical.
    pub h: i8,
    pub v: i8,
}

impl CellAlign {
    fn of(align: Align, anchors: Anchors) -> CellAlign {
        if align == Align::Client {
            return CellAlign { h: 2, v: 2 };
        }
        let side = |a: bool, b: bool| match (a, b) {
            (true, true) => 2,
            (true, false) => -1,
            (false, true) => 1,
            (false, false) => 0,
        };
        CellAlign {
            h: side(
                anchors.contains(AnchorKind::Left),
                anchors.contains(AnchorKind::Right),
            ),
            v: side(
                anchors.contains(AnchorKind::Top),
                anchors.contains(AnchorKind::Bottom),
            ),
        }
    }
    fn place(len: i32, size: i32, how: i8) -> (i32, i32) {
        match how {
            2 => (0, len.max(0)),
            -1 => (0, size.min(len.max(0))),
            1 => {
                let s = size.min(len.max(0));
                (len - s, s)
            }
            _ => {
                let s = size.min(len.max(0));
                ((len - s) / 2, s)
            }
        }
    }
}

/// A control's entry resolved to its id: the item, and how it sits.
#[derive(Clone, Debug, PartialEq)]
pub struct BoundItem {
    pub id: ComponentId,
    pub item: ControlItem,
    pub align: CellAlign,
}

/// Resolves the names of `items` among `ctl`'s children.
fn bind(app: &App, ctl: &ControlBase, items: &Collection<ControlItem>) -> Vec<BoundItem> {
    items
        .iter()
        .filter_map(|it| {
            let id = child_named(app, ctl, &it.control)?;
            let c = app.control(id)?;
            Some(BoundItem {
                id,
                item: it.clone(),
                align: CellAlign::of(c.ctl().align(), c.ctl().anchors()),
            })
        })
        .collect()
}

/// The item of `child` in `items` (by name), added when missing.
fn item_for<'a>(items: &'a mut Collection<ControlItem>, name: &str) -> &'a mut ControlItem {
    let i = match items
        .iter()
        .position(|it| it.control.eq_ignore_ascii_case(name))
    {
        Some(i) => i,
        None => items.push(ControlItem {
            control: name.to_string(),
            ..Default::default()
        }),
    };
    items.get_mut(i).unwrap()
}

// ---------------------------------------------------------------------------
// FlowPanel
// ---------------------------------------------------------------------------

/// `FlowPanel`: children one after another, wrapping at the edge.  It has
/// all of `Panel`'s properties.
#[derive(Debug)]
pub struct FlowPanel {
    pub(crate) panel: Panel,
    flow_style: FlowStyle,
    auto_wrap: bool,
    controls: Collection<ControlItem>,
    /// The controls that end a line, resolved from `controls`.
    breaks: Vec<ComponentId>,
    pending: bool,
}

impl Default for FlowPanel {
    fn default() -> Self {
        let mut panel = Panel::default();
        panel.ctl.set_size(185, 41);
        FlowPanel {
            panel,
            flow_style: FlowStyle::LeftRightTopBottom,
            auto_wrap: true,
            controls: Collection::new(),
            breaks: Vec::new(),
            pending: false,
        }
    }
}

impl FlowPanel {
    pub fn flow_style(&self) -> FlowStyle {
        self.flow_style
    }
    pub fn set_flow_style(&mut self, s: FlowStyle) {
        self.flow_style = s;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// `AutoWrap`: a new row (or column) when one is full.
    pub fn auto_wrap(&self) -> bool {
        self.auto_wrap
    }
    pub fn set_auto_wrap(&mut self, v: bool) {
        self.auto_wrap = v;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// `ControlCollection`.
    pub fn control_collection(&self) -> &Collection<ControlItem> {
        &self.controls
    }
    fn set_control_items(&mut self, v: Vec<Vec<(String, Value)>>) {
        self.controls.set_items(v);
        self.pending = true;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// `ControlCollection[..].WrapAfter`: a new line after control `id`.
    pub fn set_wrap_after(&mut self, app: &App, id: ComponentId, v: bool) {
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        item_for(&mut self.controls, &name).wrap_after = v;
        self.rebind(app);
    }
    fn rebind(&mut self, app: &App) {
        self.pending = false;
        self.breaks = bind(app, &self.panel.ctl, &self.controls)
            .into_iter()
            .filter(|b| b.item.wrap_after)
            .map(|b| b.id)
            .collect();
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
}

/// The flow of `items` (sizes, margins, and whether a line ends after
/// each) in `client`.
pub fn flow(client: Rect, style: FlowStyle, wrap: bool, items: &[(Size, Rect)]) -> Vec<Rect> {
    flow_with_breaks(
        client,
        style,
        wrap,
        &items
            .iter()
            .map(|(s, m)| (*s, *m, false))
            .collect::<Vec<_>>(),
    )
}

/// [`flow`] with forced line breaks.
pub fn flow_with_breaks(
    client: Rect,
    style: FlowStyle,
    wrap: bool,
    items: &[(Size, Rect, bool)],
) -> Vec<Rect> {
    use FlowStyle::*;
    let horizontal = matches!(
        style,
        LeftRightTopBottom | RightLeftTopBottom | LeftRightBottomTop | RightLeftBottomTop
    );
    let reverse_main = matches!(
        style,
        RightLeftTopBottom | RightLeftBottomTop | BottomTopLeftRight | BottomTopRightLeft
    );
    let reverse_cross = matches!(
        style,
        LeftRightBottomTop | RightLeftBottomTop | TopBottomRightLeft | BottomTopRightLeft
    );
    let (main_len, cross_len) = if horizontal {
        (client.width(), client.height())
    } else {
        (client.height(), client.width())
    };
    // In main/cross coordinates from the start corner.
    let mut out = Vec::with_capacity(items.len());
    let (mut pos, mut line, mut line_size) = (0, 0, 0);
    let mut broken = false;
    for (size, m, brk) in items {
        let (w, h) = (size.cx + m.left + m.right, size.cy + m.top + m.bottom);
        let (main, cross) = if horizontal { (w, h) } else { (h, w) };
        if pos > 0 && (broken || (wrap && pos + main > main_len)) {
            pos = 0;
            line += line_size;
            line_size = 0;
        }
        out.push((pos, line, main, cross));
        pos += main;
        line_size = line_size.max(cross);
        broken = *brk;
    }
    out.into_iter()
        .zip(items)
        .map(|((p, l, main, cross), (size, m, _))| {
            let p = if reverse_main { main_len - p - main } else { p };
            let l = if reverse_cross {
                cross_len - l - cross
            } else {
                l
            };
            let (x, y) = if horizontal { (p, l) } else { (l, p) };
            Rect::bounds(
                client.left + x + m.left,
                client.top + y + m.top,
                size.cx,
                size.cy,
            )
        })
        .collect()
}

crate::impl_component!(FlowPanel, class = "FlowPanel", control = panel.ctl);

impl Component for FlowPanel {
    fn loaded(&mut self, app: &mut App) {
        self.rebind(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.rebind(app);
    }
}

impl Control for FlowPanel {
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let items: Vec<(Size, Rect, bool)> = children
            .iter()
            .map(|(id, s, m)| (*s, *m, self.breaks.contains(id)))
            .collect();
        Some(flow_with_breaks(
            client.inflate(-self.panel.border_width, -self.panel.border_width),
            self.flow_style,
            self.auto_wrap,
            &items,
        ))
    }
    fn child_list_changed(&mut self, _app: &mut App, _child: ComponentId, _inserted: bool) {
        self.pending = !self.controls.is_empty();
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.panel.paint_with_app(app, c, info);
    }
    fn client_insets(&self) -> Rect {
        self.panel.client_insets()
    }
}

crate::published! {
    impl FlowPanel {
        @base panel;
        FlowStyle: Ident { get(s) s.flow_style; set(s, v) s.set_flow_style(v); }
        AutoWrap: Bool { get(s) s.auto_wrap; set(s, v) s.set_auto_wrap(v); }
        ControlCollection: Collection { get(s) s.controls.to_items(); set(s, v) s.set_control_items(v); }
    }
}

// ---------------------------------------------------------------------------
// GridPanel
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `SizeStyle`: a column's (row's) width: pixels, a share of what is
    /// left, or as wide as its widest control.
    #[derive(Default)]
    pub enum SizeStyle {
        Absolute => "ssAbsolute",
        #[default]
        Percent => "ssPercent",
        Auto => "ssAuto",
    }
}

crate::ccl_enum! {
    /// `ExpandStyle`: what a full grid does with one more control.
    #[derive(Default)]
    pub enum ExpandStyle {
        #[default]
        AddRows => "emAddRows",
        AddColumns => "emAddColumns",
        FixedSize => "emFixedSize",
    }
}

/// A column or row of a `GridPanel` (`TColumnItem`, `TRowItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct CellItem {
    pub size_style: SizeStyle,
    /// Pixels (`ssAbsolute`) or percent (`ssPercent`).
    pub value: f64,
}

impl Default for CellItem {
    fn default() -> Self {
        CellItem {
            size_style: SizeStyle::Percent,
            value: 50.0,
        }
    }
}

impl CollectionItem for CellItem {
    fn display_name(&self) -> String {
        match self.size_style {
            SizeStyle::Absolute => format!("{} px", self.value),
            SizeStyle::Percent => format!("{}%", self.value),
            SizeStyle::Auto => "Auto".into(),
        }
    }
}

crate::published! {
    impl CellItem {
        SizeStyle: Ident (size_style);
        Value: Float (value);
    }
}

/// `GridPanel`: children in a grid of columns and rows.  A control named
/// in `ControlCollection` takes its `Column` / `Row` (spanning
/// `ColumnSpan` x `RowSpan` cells) and sits in its cell by its `Align` /
/// `Anchors`; the others fill the free cells in order (left to right, then
/// down), centered.
#[derive(Debug)]
pub struct GridPanel {
    pub(crate) panel: Panel,
    columns: Collection<CellItem>,
    rows: Collection<CellItem>,
    expand_style: ExpandStyle,
    controls: Collection<ControlItem>,
    /// `controls` resolved to ids (on load, child changes, edits).
    bound: Vec<BoundItem>,
    pending: bool,
}

/// A child's cell in a [`GridPanel`]: column, row, column span, row span, alignment.
type GridCell = (usize, usize, usize, usize, CellAlign);

impl Default for GridPanel {
    fn default() -> Self {
        let mut panel = Panel::default();
        panel.ctl.set_size(185, 89);
        let mut columns = Collection::new();
        columns.add();
        columns.add();
        let mut rows = Collection::new();
        rows.add();
        rows.add();
        GridPanel {
            panel,
            columns,
            rows,
            expand_style: ExpandStyle::AddRows,
            controls: Collection::new(),
            bound: Vec::new(),
            pending: false,
        }
    }
}

impl GridPanel {
    pub fn columns(&self) -> &Collection<CellItem> {
        &self.columns
    }
    pub fn columns_mut(&mut self) -> &mut Collection<CellItem> {
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        &mut self.columns
    }
    pub fn rows(&self) -> &Collection<CellItem> {
        &self.rows
    }
    pub fn rows_mut(&mut self) -> &mut Collection<CellItem> {
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        &mut self.rows
    }
    pub fn expand_style(&self) -> ExpandStyle {
        self.expand_style
    }
    pub fn set_expand_style(&mut self, e: ExpandStyle) {
        self.expand_style = e;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// `ControlCollection`.
    pub fn control_collection(&self) -> &Collection<ControlItem> {
        &self.controls
    }
    /// `ControlCollection`, to edit; the layout follows on the next idle
    /// cycle (or [`GridPanel::rebind`]).
    pub fn control_collection_mut(&mut self) -> &mut Collection<ControlItem> {
        self.pending = true;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
        &mut self.controls
    }
    fn set_control_items(&mut self, v: Vec<Vec<(String, Value)>>) {
        self.controls.set_items(v);
        self.pending = true;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// Puts control `id` in cell (`column`, `row`), spanning `column_span`
    /// x `row_span` cells (`ControlCollection.AddControl`).
    pub fn set_cell(
        &mut self,
        app: &App,
        id: ComponentId,
        column: i32,
        row: i32,
        column_span: i32,
        row_span: i32,
    ) {
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let it = item_for(&mut self.controls, &name);
        it.column = column.max(0);
        it.row = row.max(0);
        it.column_span = column_span.max(1);
        it.row_span = row_span.max(1);
        self.rebind(app);
    }
    /// Resolves `ControlCollection` (names to the child controls, their
    /// alignment in the cell) and lays out again.
    pub fn rebind(&mut self, app: &App) {
        self.pending = false;
        self.bound = bind(app, &self.panel.ctl, &self.controls);
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// How many columns and rows `n` controls make.
    fn grid_size(&self, n: usize) -> (usize, usize) {
        let (mut cols, mut rows) = (self.columns.len().max(1), self.rows.len().max(1));
        if n > cols * rows {
            match self.expand_style {
                ExpandStyle::AddRows => rows = n.div_ceil(cols),
                ExpandStyle::AddColumns => cols = n.div_ceil(rows),
                ExpandStyle::FixedSize => {}
            }
        }
        (cols, rows)
    }
    /// The cell of each child; `None`: no cell left in a fixed-size grid.
    fn place(
        &self,
        children: &[(ComponentId, Size, Rect)],
    ) -> (usize, usize, Vec<Option<GridCell>>) {
        let (mut cols, mut rows) = self.grid_size(children.len());
        // Explicit cells may need more rows or columns.
        for b in &self.bound {
            if !children.iter().any(|c| c.0 == b.id) {
                continue;
            }
            let (c, r) = (b.item.column.max(0) as usize, b.item.row.max(0) as usize);
            // A wild `Row`/`Column` (a corrupt form) must not allocate a
            // grid of billions of cells; such a cell is simply not there.
            if c >= MAX_GRID_CELLS || r >= MAX_GRID_CELLS {
                continue;
            }
            match self.expand_style {
                ExpandStyle::AddRows => rows = rows.max(r + 1),
                ExpandStyle::AddColumns => cols = cols.max(c + 1),
                ExpandStyle::FixedSize => {}
            }
        }
        let mut taken = vec![false; cols * rows];
        let mut out = vec![None; children.len()];
        for (i, (id, _, _)) in children.iter().enumerate() {
            let Some(b) = self.bound.iter().find(|b| b.id == *id) else {
                continue;
            };
            let (c, r) = (b.item.column.max(0) as usize, b.item.row.max(0) as usize);
            if c >= cols || r >= rows {
                continue;
            }
            let cs = (b.item.column_span.max(1) as usize).min(cols - c);
            let rs = (b.item.row_span.max(1) as usize).min(rows - r);
            for y in r..r + rs {
                for x in c..c + cs {
                    taken[y * cols + x] = true;
                }
            }
            out[i] = Some((c, r, cs, rs, b.align));
        }
        // The others: the next free cell.
        let mut next = 0;
        for (i, slot) in out.iter_mut().enumerate() {
            if slot.is_some() || self.bound.iter().any(|b| b.id == children[i].0) {
                continue;
            }
            while next < taken.len() && taken[next] {
                next += 1;
            }
            if next >= taken.len() {
                if self.expand_style == ExpandStyle::FixedSize {
                    continue;
                }
                // Grow by a row (AddColumns grows too: a row keeps it simple
                // once the explicit cells are fixed).
                rows += 1;
                taken.resize(cols * rows, false);
            }
            taken[next] = true;
            *slot = Some((next % cols, next / cols, 1, 1, CellAlign::default()));
        }
        (cols, rows, out)
    }
}

/// The most rows (or columns) an explicit cell may add to a `GridPanel`.
const MAX_GRID_CELLS: usize = 1024;

/// The sizes of `items` (extra ones auto) across `total` pixels; `auto`
/// gives an auto cell's size.
fn sizes(items: &[CellItem], count: usize, total: i32, auto: impl Fn(usize) -> i32) -> Vec<i32> {
    let item = |i: usize| {
        items.get(i).cloned().unwrap_or(CellItem {
            size_style: SizeStyle::Auto,
            value: 0.0,
        })
    };
    let mut out = vec![0; count];
    let mut used = 0;
    for (i, o) in out.iter_mut().enumerate() {
        let it = item(i);
        match it.size_style {
            SizeStyle::Absolute => *o = it.value as i32,
            SizeStyle::Auto => *o = auto(i),
            SizeStyle::Percent => continue,
        }
        used += *o;
    }
    let rest = (total - used).max(0);
    let pct: f64 = (0..count)
        .map(item)
        .filter(|i| i.size_style == SizeStyle::Percent)
        .map(|i| i.value)
        .sum();
    if pct > 0.0 {
        for (i, o) in out.iter_mut().enumerate() {
            let it = item(i);
            if it.size_style == SizeStyle::Percent {
                *o = (rest as f64 * it.value / pct).round() as i32;
            }
        }
    }
    out
}

crate::impl_component!(GridPanel, class = "GridPanel", control = panel.ctl);

impl Component for GridPanel {
    fn loaded(&mut self, app: &mut App) {
        self.rebind(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.rebind(app);
    }
}

impl Control for GridPanel {
    fn child_list_changed(&mut self, app: &mut App, _child: ComponentId, _inserted: bool) {
        if !self.controls.is_empty() {
            self.rebind(app);
        }
    }
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let client = client.inflate(-self.panel.border_width, -self.panel.border_width);
        let (cols, rows, cells) = self.place(children);
        let cols_items: Vec<CellItem> = self.columns.iter().cloned().collect();
        let rows_items: Vec<CellItem> = self.rows.iter().cloned().collect();
        // An auto column (row) is as wide as its widest control that spans
        // only it.
        let auto = |vertical: bool, k: usize| {
            children
                .iter()
                .zip(&cells)
                .filter_map(|((_, s, m), cell)| {
                    let (c, r, cs, rs, _) = (*cell)?;
                    if vertical {
                        (r == k && rs == 1).then_some(s.cy + m.top + m.bottom)
                    } else {
                        (c == k && cs == 1).then_some(s.cx + m.left + m.right)
                    }
                })
                .max()
                .unwrap_or(0)
        };
        let col_w = sizes(&cols_items, cols, client.width(), |c| auto(false, c));
        let row_h = sizes(&rows_items, rows, client.height(), |r| auto(true, r));
        let mut out = Vec::with_capacity(children.len());
        for ((_, size, m), cell) in children.iter().zip(&cells) {
            let Some((c, r, cs, rs, align)) = *cell else {
                // No cell left (a fixed-size grid): where it was.
                out.push(Rect::bounds(client.left, client.top, size.cx, size.cy));
                continue;
            };
            let x = client.left + col_w[..c].iter().sum::<i32>();
            let y = client.top + row_h[..r].iter().sum::<i32>();
            let (cw, ch) = (
                col_w[c..c + cs].iter().sum::<i32>() - m.left - m.right,
                row_h[r..r + rs].iter().sum::<i32>() - m.top - m.bottom,
            );
            let (dx, w) = CellAlign::place(cw, size.cx, align.h);
            let (dy, h) = CellAlign::place(ch, size.cy, align.v);
            out.push(Rect::bounds(x + m.left + dx, y + m.top + dy, w, h));
        }
        Some(out)
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.panel.paint_with_app(app, c, info);
        // The cells, while designing.
        if self.panel.ctl.base.is_designing() && c.character_cell().is_none() {
            let client = Rect::bounds(0, 0, self.panel.ctl.width(), self.panel.ctl.height())
                .inflate(-self.panel.border_width, -self.panel.border_width);
            let cols_items: Vec<CellItem> = self.columns.iter().cloned().collect();
            let rows_items: Vec<CellItem> = self.rows.iter().cloned().collect();
            let col_w = sizes(&cols_items, cols_items.len().max(1), client.width(), |_| 0);
            let row_h = sizes(&rows_items, rows_items.len().max(1), client.height(), |_| 0);
            let mut x = client.left;
            for w in &col_w[..col_w.len().saturating_sub(1)] {
                x += w;
                c.line(
                    Point::new(x, client.top),
                    Point::new(x, client.bottom),
                    Color::GRAY,
                    crate::graphics::PenStyle::Dot,
                );
            }
            let mut y = client.top;
            for h in &row_h[..row_h.len().saturating_sub(1)] {
                y += h;
                c.line(
                    Point::new(client.left, y),
                    Point::new(client.right, y),
                    Color::GRAY,
                    crate::graphics::PenStyle::Dot,
                );
            }
        }
    }
    fn client_insets(&self) -> Rect {
        self.panel.client_insets()
    }
}

crate::published! {
    impl GridPanel {
        @base panel;
        ColumnCollection: Collection (columns);
        RowCollection: Collection (rows);
        ControlCollection: Collection { get(s) s.controls.to_items(); set(s, v) s.set_control_items(v); }
        ExpandStyle: Ident { get(s) s.expand_style; set(s, v) s.set_expand_style(v); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_flow_and_wrap() {
        let client = Rect::bounds(0, 0, 100, 100);
        let items = [
            (Size::new(40, 20), Rect::default()),
            (Size::new(40, 30), Rect::default()),
            (Size::new(40, 20), Rect::default()),
        ];
        let r = flow(client, FlowStyle::LeftRightTopBottom, true, &items);
        assert_eq!(
            r,
            vec![
                Rect::bounds(0, 0, 40, 20),
                Rect::bounds(40, 0, 40, 30),
                Rect::bounds(0, 30, 40, 20)
            ]
        );
        let r = flow(client, FlowStyle::RightLeftTopBottom, false, &items[..2]);
        assert_eq!(r[0], Rect::bounds(60, 0, 40, 20));
        let r = flow_with_breaks(
            client,
            FlowStyle::LeftRightTopBottom,
            true,
            &[
                (Size::new(10, 10), Rect::default(), true),
                (Size::new(10, 10), Rect::default(), false),
            ],
        );
        assert_eq!(
            r[1],
            Rect::bounds(0, 10, 10, 10),
            "WrapAfter breaks the line"
        );
    }

    #[test]
    fn the_grid_shares_out_its_cells() {
        let cells = [
            CellItem {
                size_style: SizeStyle::Absolute,
                value: 20.0,
            },
            CellItem {
                size_style: SizeStyle::Percent,
                value: 25.0,
            },
            CellItem {
                size_style: SizeStyle::Percent,
                value: 75.0,
            },
        ];
        assert_eq!(sizes(&cells, 3, 120, |_| 0), vec![20, 25, 75]);
        let g = GridPanel::default();
        assert_eq!(g.grid_size(5), (2, 3), "rows are added");
        let kids: Vec<(ComponentId, Size, Rect)> = (0..4)
            .map(|_| {
                (
                    ComponentId::from_bits(0),
                    Size::new(10, 10),
                    Rect::default(),
                )
            })
            .collect();
        let r = g
            .layout_children(Rect::bounds(0, 0, 100, 60), &kids)
            .unwrap();
        assert_eq!(
            r[3],
            Rect::bounds(70, 40, 10, 10),
            "the last control centered in the last cell"
        );
    }

    #[test]
    fn items_span_cells_and_others_fill_the_gaps() {
        let mut g = GridPanel::default();
        let (a, b, c) = (
            ComponentId::from_bits(1),
            ComponentId::from_bits(2),
            ComponentId::from_bits(3),
        );
        // `a` spans the whole first row, stretched; `b` goes to (1, 1).
        g.bound = vec![
            BoundItem {
                id: a,
                item: ControlItem {
                    column: 0,
                    row: 0,
                    column_span: 2,
                    ..Default::default()
                },
                align: CellAlign { h: 2, v: -1 },
            },
            BoundItem {
                id: b,
                item: ControlItem {
                    column: 1,
                    row: 1,
                    ..Default::default()
                },
                align: CellAlign { h: 1, v: 1 },
            },
        ];
        let kids = [
            (a, Size::new(10, 10), Rect::default()),
            (b, Size::new(10, 10), Rect::default()),
            (c, Size::new(10, 10), Rect::default()),
        ];
        let r = g
            .layout_children(Rect::bounds(0, 0, 100, 60), &kids)
            .unwrap();
        assert_eq!(
            r[0],
            Rect::bounds(0, 0, 100, 10),
            "two columns wide, at the top"
        );
        assert_eq!(
            r[1],
            Rect::bounds(90, 50, 10, 10),
            "anchored right and bottom"
        );
        assert_eq!(
            r[2],
            Rect::bounds(20, 40, 10, 10),
            "the free cell (0, 1), centered"
        );
    }
}
