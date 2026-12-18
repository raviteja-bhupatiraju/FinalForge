//! `ListBinding`: fills a list-like control from a list source and keeps
//! its selection in step with the source's current item (FMX
//! `TLinkListControlToField`, WinForms `DataSource` + `DisplayMember` +
//! `ValueMember`).
//!
//! ```text
//! object CustomerList: ListBinding
//!   Source = CustomersSource
//!   Target = CustomerBox
//!   DisplayPath = '{First} {Last}'
//!   ValuePath = 'Id'
//! end
//! ```
//!
//! The source is a [`BindingSource`] (its view: sorted, filtered), a
//! `DataSource` or a dataset (feature `db`: its records as shown), or a
//! list set in code ([`ListBinding::set_source_list`]).  Rows follow every
//! change of the source after one cycle; `SelectedValue` is the selected
//! row's `ValuePath` value, and a [`Binding`](super::Binding) may target
//! it (a lookup combo: `ListBinding1.SelectedValue` two-way to an order's
//! `CustomerId`).

use std::rc::Rc;

use super::list::ObjectList;
use super::source::BindingSource;
use super::template::{self, Segment};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Handle};
use crate::reflect::Value;

/// The rows a [`ListBinding`] gives a list control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoundItems {
    /// Column captions (multi-column controls; empty: none).
    pub captions: Vec<String>,
    /// The texts of each row, one per column (a plain list shows the
    /// first).
    pub rows: Vec<Vec<String>>,
    /// Each row's parent row (trees; empty: all at the top).
    pub parents: Vec<Option<usize>>,
}

impl BoundItems {
    /// The text a single-column control shows for row `i`.
    pub fn text(&self, i: usize) -> &str {
        self.rows
            .get(i)
            .and_then(|r| r.first())
            .map_or("", String::as_str)
    }
    /// Row `i`'s parent row (`None`: a top-level row).
    pub fn parent(&self, i: usize) -> Option<usize> {
        self.parents
            .get(i)
            .copied()
            .flatten()
            .filter(|p| *p != i && *p < self.rows.len())
    }
}

/// A list-like control a [`ListBinding`] can fill: implemented by the list
/// controls in their own modules (feature `binding`) and reached through
/// `Component::as_list_target`.
///
/// To make another control bindable: implement this trait for it under
/// `#[cfg(feature = "binding")]` with the control's own public setters (so
/// the native widget follows), and return `Some(self)` from
/// `as_list_target` / `as_list_target_mut` in its `impl Component`.  Row
/// numbers are those of [`BoundItems::rows`]: a control that reorders its
/// items (`Sorted`, a header click) keeps each item's row in its
/// `Objects`/`Data` to map back.
pub trait ListTarget {
    /// Replaces the control's items.
    fn set_bound_items(&mut self, items: &BoundItems);
    /// The selected row (`None`: none).
    fn bound_index(&self) -> Option<usize>;
    /// Selects row `row` (`None`: nothing).
    fn set_bound_index(&mut self, row: Option<usize>);
}

/// A display, value or column path: a property path (a field name of a
/// dataset) or a template.
#[derive(Clone, Debug)]
enum Path {
    None,
    Plain(String),
    Template(Vec<Segment>),
}

impl Path {
    fn parse(s: &str) -> Path {
        let s = s.trim();
        if s.is_empty() {
            Path::None
        } else if template::is_template(s) {
            template::parse(s).map_or_else(|_| Path::Plain(s.to_string()), Path::Template)
        } else {
            Path::Plain(s.to_string())
        }
    }
}

/// A column's caption when the line gives none: the path, or a template's
/// paths (`{First} {Last}` → `First Last`).
fn caption_of(s: &str) -> String {
    match Path::parse(s) {
        Path::Template(t) => template::render(&t, |p| Some(Value::Str(p.to_string()))),
        _ => s.trim().to_string(),
    }
}

/// The rows of the source, read once per refill.
enum Reader<'a> {
    None,
    /// A list; `map`: the list index of each row (a `BindingSource`'s view).
    List {
        list: Rc<dyn ObjectList>,
        map: Option<Vec<usize>>,
    },
    #[cfg(feature = "db")]
    Data(DataRows<'a>),
    #[cfg(not(feature = "db"))]
    #[allow(dead_code)]
    Never(std::marker::PhantomData<&'a ()>),
}

/// A dataset's records as shown (the edited one with its edit buffer),
/// read in place.
#[cfg(feature = "db")]
struct DataRows<'a> {
    ds: ComponentId,
    core: &'a crate::db::DataSetCore,
    names: Vec<String>,
    formats: Vec<Option<crate::db::PersistentField>>,
    /// The record being edited (not given to `OnFieldGetText`) and its
    /// edit buffer.
    editing: Option<usize>,
    edited: Vec<crate::db::FieldValue>,
}

#[cfg(feature = "db")]
impl DataRows<'_> {
    fn field(&self, row: usize, path: &str) -> Option<(usize, &crate::db::FieldValue)> {
        let i = self
            .names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(path))?;
        let values = if self.editing == Some(row) {
            &self.edited[..]
        } else {
            &self.core.record(row)?.values[..]
        };
        Some((i, values.get(i)?))
    }
}

impl Reader<'_> {
    fn count(&self) -> usize {
        match self {
            Reader::None => 0,
            Reader::List { list, map } => map.as_ref().map_or_else(|| list.count(), Vec::len),
            #[cfg(feature = "db")]
            Reader::Data(d) => d.core.record_count(),
            #[cfg(not(feature = "db"))]
            Reader::Never(_) => 0,
        }
    }
    /// The path to show when none is given: a dataset's first field.
    fn fallback(&self) -> Option<String> {
        match self {
            #[cfg(feature = "db")]
            Reader::Data(d) => d.names.first().cloned(),
            _ => None,
        }
    }
    fn value(&self, row: usize, path: &str) -> Option<Value> {
        match self {
            Reader::None => None,
            #[cfg(not(feature = "db"))]
            Reader::Never(_) => None,
            Reader::List { list, map } => {
                let i = match map {
                    Some(m) => *m.get(row)?,
                    None => row,
                };
                list.get(i, path)
            }
            #[cfg(feature = "db")]
            Reader::Data(d) => d.field(row, path).map(|(_, v)| super::fields::to_value(v)),
        }
    }
    /// Field or property `path` of `row` as shown (a field's
    /// `DisplayFormat`).
    fn text(&self, row: usize, path: &str) -> String {
        #[cfg(feature = "db")]
        if let Reader::Data(d) = self {
            return d
                .field(row, path)
                .map(|(i, v)| {
                    d.formats[i]
                        .as_ref()
                        .map_or_else(|| v.display(), |p| p.display(v))
                })
                .unwrap_or_default();
        }
        self.key(row, path)
    }
    /// The value as text, unformatted (what `SelectedValue` compares).
    fn key(&self, row: usize, path: &str) -> String {
        #[cfg(feature = "db")]
        if let Reader::Data(d) = self {
            return d
                .field(row, path)
                .map(|(_, v)| v.display())
                .unwrap_or_default();
        }
        match self.value(row, path) {
            Some(v) if !v.is_nil() => v.to_text(),
            _ => String::new(),
        }
    }
    fn cell(&self, row: usize, path: &Path) -> String {
        match path {
            Path::None => String::new(),
            Path::Plain(p) => self.text(row, p),
            Path::Template(t) => template::render(t, |p| self.value(row, p)),
        }
    }
    fn key_of(&self, row: usize, path: &Path) -> Option<String> {
        match path {
            Path::None => None,
            Path::Plain(p) => Some(self.key(row, p)),
            Path::Template(t) => Some(template::render(t, |p| self.value(row, p))),
        }
    }
}

/// What the source looked like when last read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stamp {
    from: Option<ComponentId>,
    a: u64,
    b: u64,
}

/// `ListBinding`: `Target`'s items are the rows of `Source`.
pub struct ListBinding {
    pub(crate) base: ComponentBase,
    source: Option<ComponentId>,
    target: Option<ComponentId>,
    display_path: String,
    value_path: String,
    columns: Vec<String>,
    parent_path: String,
    /// `SyncCurrent`: selecting a row makes it the source's current item
    /// (`BindingSource.Position`, the dataset's record), and moving the
    /// source selects its row.  Default `true`.
    pub sync_current: bool,
    list: Option<Rc<dyn ObjectList>>,
    // ---- state ----
    selected_value: String,
    /// `SelectedValue` was set: select its row on the next cycle.
    select_pending: bool,
    filled: bool,
    seen: Stamp,
    items: BoundItems,
    values: Vec<String>,
    /// The target's selection and the source's position after the last
    /// cycle (a difference is a change by the user or by code).
    last_index: Option<usize>,
    last_pos: Option<usize>,
}

impl Default for ListBinding {
    fn default() -> Self {
        ListBinding {
            base: ComponentBase::default(),
            source: None,
            target: None,
            display_path: String::new(),
            value_path: String::new(),
            columns: Vec::new(),
            parent_path: String::new(),
            sync_current: true,
            list: None,
            selected_value: String::new(),
            select_pending: false,
            filled: false,
            seen: Stamp::default(),
            items: BoundItems::default(),
            values: Vec::new(),
            last_index: None,
            last_pos: None,
        }
    }
}

impl std::fmt::Debug for ListBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListBinding")
            .field("name", &self.base.name)
            .field("source", &self.source)
            .field("target", &self.target)
            .field("display_path", &self.display_path)
            .field("value_path", &self.value_path)
            .finish()
    }
}

crate::impl_component!(ListBinding, class = "ListBinding", base = base);

impl ListBinding {
    pub fn source(&self) -> Option<ComponentId> {
        self.source
    }
    /// `Source`: a `BindingSource`, or (feature `db`) a `DataSource` or a
    /// dataset.
    pub fn set_source(&mut self, s: Option<ComponentId>) {
        self.source = s;
        self.restart();
        super::notify::links_changed();
    }
    /// A list as the source, in code (no `BindingSource`; no current item,
    /// so `SyncCurrent` does nothing).  It wins over `Source`.
    pub fn set_source_list(&mut self, list: Option<Rc<dyn ObjectList>>) {
        self.list = list;
        self.restart();
        super::notify::links_changed();
    }
    pub fn target(&self) -> Option<ComponentId> {
        self.target
    }
    /// `Target`: the list control (`ListBox`, `ComboBox`, `ListView`,
    /// `StringGrid`, `TreeView`, ...: see [`ListTarget`]).
    pub fn set_target(&mut self, t: Option<ComponentId>) {
        self.target = t;
        self.restart();
        super::notify::links_changed();
    }
    pub fn display_path(&self) -> &str {
        &self.display_path
    }
    /// `DisplayPath` (`DisplayMember`): the property or field shown, or a
    /// template (`{First} {Last}`, `{Price:N2} x {Qty}`).
    pub fn set_display_path(&mut self, p: impl Into<String>) {
        self.display_path = p.into();
        self.restart();
    }
    pub fn value_path(&self) -> &str {
        &self.value_path
    }
    /// `ValuePath` (`ValueMember`): the property or field `SelectedValue`
    /// is; empty: the shown text.
    pub fn set_value_path(&mut self, p: impl Into<String>) {
        self.value_path = p.into();
        self.restart();
    }
    pub fn columns(&self) -> &[String] {
        &self.columns
    }
    /// `Columns` (multi-column controls): one line per column, `Path` or
    /// `Caption=Path`, the path a template too; when set they replace
    /// `DisplayPath` (a plain list shows the first).
    pub fn set_columns(&mut self, c: Vec<String>) {
        self.columns = c;
        self.restart();
    }
    pub fn parent_path(&self) -> &str {
        &self.parent_path
    }
    /// `ParentPath` (trees): the item's parent, matched against the other
    /// items' `ValuePath` values; empty: flat.
    pub fn set_parent_path(&mut self, p: impl Into<String>) {
        self.parent_path = p.into();
        self.restart();
    }
    /// `SelectedValue`: the selected row's `ValuePath` value (empty: none).
    pub fn selected_value(&self) -> &str {
        &self.selected_value
    }
    /// Selects the row with value `v` on the next cycle.
    pub fn set_selected_value(&mut self, v: impl Into<String>) {
        let v = v.into();
        if v != self.selected_value {
            self.selected_value = v;
            self.select_pending = true;
        }
    }
    /// The rows shown last.
    pub fn items(&self) -> &BoundItems {
        &self.items
    }
    /// `ValuePath` of each row shown.
    pub fn values(&self) -> &[String] {
        &self.values
    }
    /// Fills the control again on the next cycle.
    pub fn restart(&mut self) {
        self.filled = false;
    }

    /// The source's stamp (its version, its list's).
    fn stamp(&self, app: &App) -> Stamp {
        if let Some(l) = &self.list {
            return Stamp {
                from: None,
                a: l.version().wrapping_add(1),
                b: Rc::as_ptr(l) as *const () as usize as u64,
            };
        }
        let Some(src) = self.source else {
            return Stamp::default();
        };
        if let Some(bs) = app.get::<BindingSource>(src) {
            return Stamp {
                from: Some(src),
                a: bs.version(),
                b: bs.data_source().map_or(0, |l| l.version()),
            };
        }
        #[cfg(feature = "db")]
        if let Some(ds) = super::fields::data_set_of(app, src) {
            return Stamp {
                from: Some(ds),
                a: super::fields::stamp(app, Some(ds)),
                b: 1,
            };
        }
        Stamp {
            from: Some(src),
            a: 0,
            b: 0,
        }
    }

    /// The source's current row.
    fn position(&self, app: &App) -> Option<usize> {
        if self.list.is_some() {
            return None;
        }
        let src = self.source?;
        if let Some(bs) = app.get::<BindingSource>(src) {
            return usize::try_from(bs.position()).ok();
        }
        #[cfg(feature = "db")]
        if let Some(ds) = super::fields::data_set_of(app, src) {
            let core = crate::db::data_set(app, ds)?;
            if core.active()
                && core.record_count() > 0
                && core.state() != crate::db::DataSetState::Insert
            {
                return Some(core.rec_no());
            }
        }
        None
    }

    /// Makes `row` the source's current item.
    fn move_source(&self, app: &mut App, row: usize) {
        if self.list.is_some() {
            return;
        }
        let Some(src) = self.source else { return };
        if let Some(bs) = app.get_mut::<BindingSource>(src) {
            bs.set_position(row as i32);
            return;
        }
        #[cfg(feature = "db")]
        if let Some(ds) = super::fields::data_set_of(app, src)
            && crate::db::data_set(app, ds).is_some_and(|c| c.active() && c.rec_no() != row)
        {
            let _ = crate::db::apply(app, ds, crate::db::DataOp::MoveTo(row));
        }
    }

    fn reader<'a>(&self, app: &'a App) -> Reader<'a> {
        if let Some(l) = &self.list {
            return Reader::List {
                list: l.clone(),
                map: None,
            };
        }
        let Some(src) = self.source else {
            return Reader::None;
        };
        if let Some(bs) = app.get::<BindingSource>(src) {
            let Some(list) = bs.data_source().cloned() else {
                return Reader::None;
            };
            let map = (0..bs.count()).filter_map(|p| bs.list_index(p)).collect();
            return Reader::List {
                list,
                map: Some(map),
            };
        }
        #[cfg(feature = "db")]
        if let Some(ds) = super::fields::data_set_of(app, src) {
            let Some(c) = app.get_dyn(ds).and_then(|c| c.as_data_set()) else {
                return Reader::None;
            };
            let core = c.core();
            if !core.active() {
                return Reader::None;
            }
            let names: Vec<String> = core.fields().iter().map(|f| f.name.clone()).collect();
            let editing = (core.state() == crate::db::DataSetState::Edit)
                .then(|| core.rec_no())
                .filter(|r| *r < core.record_count());
            let edited = if editing.is_some() {
                core.current_values()
            } else {
                Vec::new()
            };
            let formats = names
                .iter()
                .map(|n| {
                    c.persistent_fields()
                        .iter()
                        .find(|p| p.field_name.eq_ignore_ascii_case(n))
                        .cloned()
                })
                .collect();
            return Reader::Data(DataRows {
                ds,
                core,
                names,
                formats,
                editing,
                edited,
            });
        }
        Reader::None
    }

    /// The columns: `Columns`, else `DisplayPath` (else `ValuePath`, else a
    /// dataset's first field).
    fn column_specs(&self, fallback: Option<String>) -> Vec<(String, Path)> {
        let mut out = Vec::new();
        for line in &self.columns {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let (caption, path) = match line.split_once('=') {
                Some((c, p)) if !c.contains('{') => (c.trim().to_string(), p.trim()),
                _ => (caption_of(line), line),
            };
            out.push((caption, Path::parse(path)));
        }
        if out.is_empty() {
            let p = [self.display_path.trim(), self.value_path.trim()]
                .into_iter()
                .find(|p| !p.is_empty())
                .map(str::to_string)
                .or(fallback)
                .unwrap_or_default();
            out.push((caption_of(&p), Path::parse(&p)));
        }
        out
    }

    /// The source's rows, and each row's value.
    fn read(&self, app: &mut App) -> (BoundItems, Vec<String>) {
        // Read in place (the records are not copied); what `OnFieldGetText`
        // needs is taken out first, as it runs with the app.
        let reader = self.reader(app);
        let n = reader.count();
        let specs = self.column_specs(reader.fallback());
        #[allow(unused_mut)]
        let mut rows: Vec<Vec<String>> = (0..n)
            .map(|r| specs.iter().map(|(_, p)| reader.cell(r, p)).collect())
            .collect();
        let value_path = Path::parse(&self.value_path);
        let keys: Vec<Option<String>> = (0..n).map(|r| reader.key_of(r, &value_path)).collect();
        let parent_path = Path::parse(&self.parent_path);
        let parent_keys: Vec<Option<String>> = if matches!(parent_path, Path::None) {
            Vec::new()
        } else {
            (0..n).map(|r| reader.key_of(r, &parent_path)).collect()
        };
        #[cfg(feature = "db")]
        let get_text = match &reader {
            Reader::Data(d) => Some((
                d.ds,
                d.editing,
                specs
                    .iter()
                    .map(|(_, p)| {
                        if let Path::Plain(p) = p {
                            d.names.iter().position(|n| n.eq_ignore_ascii_case(p))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<Option<usize>>>(),
            )),
            _ => None,
        };
        drop(reader);
        // `OnFieldGetText` of the plain field columns.
        #[cfg(feature = "db")]
        if let Some((ds, editing, fields)) = get_text
            && fields.iter().any(Option::is_some)
        {
            let recs: Vec<usize> = (0..n).filter(|r| editing != Some(*r)).collect();
            let mut texts: Vec<Vec<String>> = recs.iter().map(|&r| rows[r].clone()).collect();
            crate::db::get_texts(app, ds, &recs, &fields, &mut texts, true);
            for (r, t) in recs.into_iter().zip(texts) {
                rows[r] = t;
            }
        }
        let values: Vec<String> = keys
            .into_iter()
            .enumerate()
            .map(|(r, k)| k.unwrap_or_else(|| rows[r].first().cloned().unwrap_or_default()))
            .collect();
        let parents = if matches!(parent_path, Path::None) {
            Vec::new()
        } else {
            let mut index = std::collections::HashMap::new();
            for (i, v) in values.iter().enumerate() {
                index.entry(v.as_str()).or_insert(i);
            }
            parent_keys
                .into_iter()
                .enumerate()
                .map(|(r, k)| {
                    k.filter(|k| !k.is_empty())
                        .and_then(|k| index.get(k.as_str()).copied())
                        .filter(|p| *p != r)
                })
                .collect()
        };
        let captions = specs.into_iter().map(|(c, _)| c).collect();
        (
            BoundItems {
                captions,
                rows,
                parents,
            },
            values,
        )
    }

    fn target_index(&self, app: &App) -> Option<usize> {
        app.get_dyn(self.target?)?.as_list_target()?.bound_index()
    }
    /// Selects `row` in the target (when it is not already); the
    /// selection after.
    fn select(&self, app: &mut App, row: Option<usize>) -> Option<usize> {
        let target = self.target?;
        if self.target_index(app) != row
            && let Some(t) = app.get_dyn_mut(target).and_then(|c| c.as_list_target_mut())
        {
            t.set_bound_index(row);
        }
        self.target_index(app)
    }
    fn value_at(&self, row: Option<usize>) -> String {
        row.and_then(|r| self.values.get(r))
            .cloned()
            .unwrap_or_default()
    }

    /// One cycle: the rows again when the source changed, then the
    /// selection one way or the other.
    pub fn sync(&mut self, app: &mut App) {
        let Some(target) = self.target else { return };
        if app
            .get_dyn(target)
            .and_then(|c| c.as_list_target())
            .is_none()
        {
            return;
        }
        // A `BindingSource` makes its view again after a list change.
        if self.list.is_none()
            && let Some(src) = self.source
            && app.get::<BindingSource>(src).is_some_and(|bs| {
                bs.data_source().map_or(0, |l| l.version()) != self.seen.b || !self.filled
            })
            && let Some(bs) = app.get_mut::<BindingSource>(src)
        {
            bs.check();
        }
        let stamp = self.stamp(app);
        let pos = self.position(app);
        if !self.filled || stamp != self.seen {
            let first = !self.filled;
            self.filled = true;
            self.seen = stamp;
            let (items, values) = self.read(app);
            let changed = first || items != self.items;
            if changed || values != self.values {
                // The selection stays on the source's current item, else
                // on the same value.
                let keep = if self.sync_current && pos.is_some() {
                    pos
                } else if self.selected_value.is_empty() {
                    None
                } else {
                    values.iter().position(|v| *v == self.selected_value)
                };
                if changed
                    && let Some(t) = app.get_dyn_mut(target).and_then(|c| c.as_list_target_mut())
                {
                    t.set_bound_items(&items);
                }
                self.items = items;
                self.values = values;
                self.last_index = self.select(app, keep);
                self.last_pos = pos;
                if !self.select_pending {
                    self.selected_value = self.value_at(self.last_index);
                }
            }
        }
        if self.select_pending {
            // `SelectedValue` set (by code or a binding).
            self.select_pending = false;
            let row = self.values.iter().position(|v| *v == self.selected_value);
            self.last_index = self.select(app, row);
            if self.sync_current
                && let Some(r) = row
                && pos != Some(r)
            {
                self.move_source(app, r);
                self.last_pos = self.position(app);
                self.seen = self.stamp(app);
            }
            return;
        }
        let t = self.target_index(app);
        if t != self.last_index {
            // The user (or code) selected another row.
            self.last_index = t;
            self.selected_value = self.value_at(t);
            if self.sync_current
                && let Some(r) = t
                && pos != Some(r)
            {
                self.move_source(app, r);
                self.seen = self.stamp(app);
            }
            self.last_pos = self.position(app);
        } else if pos != self.last_pos {
            // The source moved.
            self.last_pos = pos;
            if self.sync_current && pos.is_some() {
                self.last_index = self.select(app, pos);
                self.selected_value = self.value_at(self.last_index);
            }
        }
    }
}

impl Component for ListBinding {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.source == Some(component) {
                self.source = None;
                self.restart();
            }
            if self.target == Some(component) {
                self.target = None;
            }
        }
    }
}

impl super::notify::Link for ListBinding {
    fn watches(&self, _app: &App, out: &mut Vec<ComponentId>) {
        out.extend(self.target);
    }
    fn due(&self, app: &App) -> bool {
        self.target.is_some()
            && (!self.filled || self.select_pending || self.stamp(app) != self.seen)
    }
    fn run(&mut self, app: &mut App) {
        self.sync(app);
    }
    fn target(&self) -> Option<ComponentId> {
        self.target
    }
    fn source(&self) -> Option<ComponentId> {
        self.source
    }
    fn reset(&mut self) {
        self.restart();
    }
}

crate::published! {
    impl ListBinding {
        @base base;
        #[meta(category = "Data", description = "A BindingSource, a DataSource or a dataset")]
        Source: Ref { get(s) s.source; set(s, v) s.set_source(v); }
        #[meta(category = "Data", description = "The list control filled (ListBox, ComboBox, ListView, StringGrid, TreeView)")]
        Target: Ref { get(s) s.target; set(s, v) s.set_target(v); }
        #[meta(category = "Data", description = "The property or field shown, or a template ({First} {Last})")]
        DisplayPath: Str { get(s) s.display_path.clone(); set(s, v) s.set_display_path(v); }
        #[meta(category = "Data", description = "The property or field SelectedValue is (empty: the shown text)")]
        ValuePath: Str { get(s) s.value_path.clone(); set(s, v) s.set_value_path(v); }
        #[meta(category = "Data", description = "One line per column: Path or Caption=Path (ListView, StringGrid)")]
        Columns: Strings { get(s) s.columns.clone(); set(s, v) s.set_columns(v); }
        #[meta(category = "Data", description = "The item's parent value, matched against ValuePath (TreeView)")]
        ParentPath: Str { get(s) s.parent_path.clone(); set(s, v) s.set_parent_path(v); }
        #[nostore] #[meta(category = "Data", description = "The ValuePath value of the selected row")]
        SelectedValue: Str { get(s) s.selected_value.clone(); set(s, v) s.set_selected_value(v); }
        #[meta(category = "Behavior", description = "Selecting a row moves the source's current item, and back")]
        SyncCurrent: Bool (sync_current);
    }
}

impl App {
    /// `ListControl.DataSource = source; DisplayMember = display_path`:
    /// fills `target` from `source` (a `BindingSource`, a `DataSource` or
    /// a dataset).  The binding is owned by the target's owner.
    pub fn bind_list(
        &mut self,
        target: impl Into<ComponentId>,
        source: impl Into<ComponentId>,
        display_path: &str,
    ) -> Handle<ListBinding> {
        let (target, source) = (target.into(), source.into());
        let owner = self.get_dyn(target).and_then(|c| c.owner());
        let h = self.create::<ListBinding>(owner);
        if let Some(l) = self.get_mut::<ListBinding>(h) {
            l.set_target(Some(target));
            l.set_source(Some(source));
            l.set_display_path(display_path);
        }
        h
    }
}
