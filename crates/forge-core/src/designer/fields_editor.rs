//! Delphi's Fields Editor and the DBGrid Columns Editor.
//!
//! The Fields Editor lists a dataset's persistent fields (`Fields`):
//! Add Fields... picks some of the fields its storage has, Add All Fields
//! takes the rest, Remove drops them, Move Up / Move Down order them (the
//! order a `DBGrid` shows them in); the selected field's `DisplayLabel`,
//! `DisplayWidth`, `Visible`, `Alignment`, `ReadOnly` and `DisplayFormat`
//! are edited in an object inspector grid beside the list.  Add to Form
//! puts the selected field on the form: a label, a plain control and a
//! binding ([`super::bindings`]).
//!
//! The Columns Editor does the same for a `DBGrid`'s `Columns`: Add New,
//! Add All Fields, Delete and moves; each column's `FieldName` is picked
//! from its data source's fields.
//!
//! The same editor lists a `MemDataSet`'s `FieldDefs` (Add, Load from
//! File..., Create DataSet) and a query's `Params` (Refresh from SQL), see
//! [`super::data_editors`].  The Fields Editor's New Field... makes a
//! data, calculated or lookup field; a double click on a calculated field
//! opens the dataset's `OnCalcFields` handler.
//!
//! All show a live preview: a copy of the dataset, opened in the editor
//! (the designed one keeps its `Active`), in a grid laid out as the
//! program will show it.  Every change goes through the designer, one undo
//! step each.  Design-time only.

use ccl::app::App;
use ccl::collection::{Collection, CollectionItem};
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::db::{Column, DBGrid, DataSource, Field, PersistentField};
use ccl::extctrls::{Panel, Splitter};
use ccl::forms::Form;
use ccl::reflect::{PropKind, Reflect, Value};
use ccl::stdctrls::{Button, ListBox};
use ccl::types::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::DesignSurface;
use super::data_editors;
use super::propgrid::{PropPathArgs, PropertyGrid};

/// Which list an editor edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A dataset's `Fields`.
    Fields,
    /// A `DBGrid`'s `Columns`.
    Columns,
    /// A `MemDataSet`'s `FieldDefs`.
    FieldDefs,
    /// A query's `Params`.
    Params,
}

impl Kind {
    /// The collection property.
    pub fn property(self) -> &'static str {
        match self {
            Kind::Fields => "Fields",
            Kind::Columns => "Columns",
            Kind::FieldDefs => "FieldDefs",
            Kind::Params => "Params",
        }
    }
    /// The property that names an item (`FieldName`, `Name`).
    pub fn name_property(self) -> &'static str {
        match self {
            Kind::Fields | Kind::Columns => "FieldName",
            Kind::FieldDefs | Kind::Params => "Name",
        }
    }
}

/// Whether `id` is a dataset (it has a Fields Editor).
pub fn is_data_set(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id).is_some_and(|c| c.as_data_set().is_some())
}

/// Whether `id` is a `DBGrid` (it has a Columns Editor).
pub fn is_db_grid(app: &App, id: ComponentId) -> bool {
    app.get::<DBGrid>(id).is_some()
}

// ---- the lists -------------------------------------------------------------

/// The items of `kind`'s list of `id`, as streamed.
pub fn items(app: &App, id: ComponentId, kind: Kind) -> Vec<Vec<(String, Value)>> {
    match app.get_dyn(id).and_then(|c| c.get_prop(kind.property())) {
        Some(Value::Items(v)) => v,
        _ => Vec::new(),
    }
}

pub(crate) fn prop<'a>(item: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    item.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

pub(crate) fn text(item: &[(String, Value)], name: &str) -> String {
    prop(item, name).map(Value::to_text).unwrap_or_default()
}

/// Whether a persistent field (as streamed) is calculated or looked up.
pub(crate) fn origin(item: &[(String, Value)]) -> String {
    let o = text(item, "FieldKind");
    if o.is_empty() { "fkData".into() } else { o }
}

/// The names of `kind`'s list of `id` (`FieldName`, or `Name`).
pub fn field_names(app: &App, id: ComponentId, kind: Kind) -> Vec<String> {
    items(app, id, kind)
        .iter()
        .map(|i| text(i, kind.name_property()))
        .collect()
}

/// An item as streamed.
pub(crate) fn streamed<T: CollectionItem>(item: T) -> Vec<(String, Value)> {
    let mut c = Collection::new();
    c.push(item);
    c.to_items().pop().unwrap_or_default()
}

/// The fields dataset `ds`'s storage has (it is read when closed).
pub fn storage_fields(app: &App, ds: ComponentId) -> Result<Vec<Field>, String> {
    ccl::db::data_set_fields(app, ds)
}

/// The dataset `grid` shows, through its data source.
pub fn grid_data_set(app: &App, grid: ComponentId) -> Option<ComponentId> {
    app.get::<DBGrid>(grid)?
        .data_source()
        .and_then(|s| ccl::db::source_data_set(app, s))
}

/// The fields of the storage that are not persistent yet, in storage order.
pub fn missing_fields(app: &App, ds: ComponentId) -> Result<Vec<Field>, String> {
    let have = field_names(app, ds, Kind::Fields);
    Ok(storage_fields(app, ds)?
        .into_iter()
        .filter(|f| !have.iter().any(|h| h.eq_ignore_ascii_case(&f.name)))
        .collect())
}

/// Sets `kind`'s list of `id` to `items`: one undo step.
pub(crate) fn store(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    kind: Kind,
    items: Vec<Vec<(String, Value)>>,
) -> Result<(), String> {
    s.set_property_value(app, id, kind.property(), Value::Items(items))
}

/// Adds the fields `names` of `ds`'s storage as persistent fields (Add
/// Fields...); how many were added.
pub fn add_fields(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
    names: &[String],
) -> Result<usize, String> {
    let add: Vec<Field> = missing_fields(app, ds)?
        .into_iter()
        .filter(|f| names.iter().any(|n| n.eq_ignore_ascii_case(&f.name)))
        .collect();
    if add.is_empty() {
        return Ok(0);
    }
    let mut list = items(app, ds, Kind::Fields);
    list.extend(add.iter().map(|f| streamed(PersistentField::for_field(f))));
    store(app, s, ds, Kind::Fields, list)?;
    Ok(add.len())
}

/// Add All Fields: every field not persistent yet.
pub fn add_all_fields(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
) -> Result<usize, String> {
    let names: Vec<String> = missing_fields(app, ds)?
        .into_iter()
        .map(|f| f.name)
        .collect();
    add_fields(app, s, ds, &names)
}

/// Removes item `index` of `kind`'s list (Remove, Delete).
pub fn remove_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    kind: Kind,
    index: usize,
) -> Result<(), String> {
    let mut list = items(app, id, kind);
    if index >= list.len() {
        return Err("nothing to remove".into());
    }
    list.remove(index);
    store(app, s, id, kind, list)
}

/// Moves item `index` by `delta` places; where it went.
pub fn move_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    kind: Kind,
    index: usize,
    delta: i32,
) -> Option<usize> {
    let mut list = items(app, id, kind);
    let to = index
        .checked_add_signed(delta as isize)
        .filter(|t| *t < list.len() && index < list.len())?;
    let it = list.remove(index);
    list.insert(to, it);
    store(app, s, id, kind, list).ok().map(|()| to)
}

/// The columns Add All Fields gives `grid`: one per persistent field that
/// is visible, or per field of the storage when it has none.
pub fn all_columns(app: &App, grid: ComponentId) -> Result<Vec<Column>, String> {
    let ds = grid_data_set(app, grid)
        .ok_or("set the grid's DataSource (to a data source with a DataSet) first")?;
    let persistent = items(app, ds, Kind::Fields);
    if !persistent.is_empty() {
        return Ok(persistent
            .iter()
            .filter(|f| prop(f, "Visible").and_then(Value::as_bool).unwrap_or(true))
            .map(|f| Column {
                field_name: text(f, "FieldName"),
                alignment: prop(f, "Alignment")
                    .and_then(|v| v.as_ident())
                    .unwrap_or(Alignment::LeftJustify),
                ..Default::default()
            })
            .collect());
    }
    Ok(storage_fields(app, ds)?
        .iter()
        .map(|f| Column {
            field_name: f.name.clone(),
            alignment: PersistentField::for_field(f).alignment,
            ..Default::default()
        })
        .collect())
}

/// Add All Fields of the Columns Editor: the grid's columns become one
/// per field (those it had are replaced).
pub fn add_all_columns(
    app: &mut App,
    s: &mut DesignSurface,
    grid: ComponentId,
) -> Result<usize, String> {
    let cols = all_columns(app, grid)?;
    let n = cols.len();
    store(
        app,
        s,
        grid,
        Kind::Columns,
        cols.into_iter().map(streamed).collect(),
    )?;
    Ok(n)
}

/// Add New: an empty column at the end; its index.
pub fn add_column(
    app: &mut App,
    s: &mut DesignSurface,
    grid: ComponentId,
) -> Result<usize, String> {
    let mut list = items(app, grid, Kind::Columns);
    list.push(streamed(Column::default()));
    let i = list.len() - 1;
    store(app, s, grid, Kind::Columns, list)?;
    Ok(i)
}

/// Appends `item` (as streamed) to `kind`'s list of `id`; its index.
pub fn add_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    kind: Kind,
    item: Vec<(String, Value)>,
) -> Result<usize, String> {
    let mut list = items(app, id, kind);
    list.push(item);
    let i = list.len() - 1;
    store(app, s, id, kind, list)?;
    Ok(i)
}

/// The list's line for each item: its field (a column's title too), and
/// whether it is hidden or names no field of the storage (a parameter:
/// none of the SQL).
pub fn labels(app: &App, id: ComponentId, kind: Kind, known: &[String]) -> Vec<String> {
    items(app, id, kind)
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let name = text(it, kind.name_property());
            let virt = kind == Kind::Fields && origin(it) != "fkData";
            let mut l = match kind {
                Kind::Fields => match origin(it).as_str() {
                    "fkCalculated" => format!("{name}  (calculated)"),
                    "fkLookup" => format!("{name}  (lookup)"),
                    _ => name.clone(),
                },
                Kind::Columns => {
                    let title = text(it, "Title");
                    let shown = if name.is_empty() {
                        "(no field)".to_string()
                    } else {
                        name.clone()
                    };
                    if title.is_empty() {
                        format!("{i} - {shown}")
                    } else {
                        format!("{i} - {shown}: {title}")
                    }
                }
                Kind::FieldDefs => {
                    let mut l = format!("{name}: {}", text(it, "DataType"));
                    if let Some(size) = prop(it, "Size").and_then(Value::as_int).filter(|s| *s > 0)
                    {
                        l.push_str(&format!("({size})"));
                    }
                    if prop(it, "Required").and_then(Value::as_bool) == Some(true) {
                        l.push_str(", required");
                    }
                    l
                }
                Kind::Params => {
                    let v = text(it, "Value");
                    format!(
                        "{name} = {}  ({})",
                        if v.is_empty() { "(null)" } else { &v },
                        text(it, "DataType")
                    )
                }
            };
            if !virt
                && !name.is_empty()
                && !known.is_empty()
                && !known.iter().any(|k| k.eq_ignore_ascii_case(&name))
            {
                l.push_str(if kind == Kind::Params {
                    "  (not in the SQL)"
                } else {
                    "  (missing)"
                });
            }
            if prop(it, "Visible").and_then(Value::as_bool) == Some(false) {
                l.push_str("  (hidden)");
            }
            l
        })
        .collect()
}

// ---- the preview -------------------------------------------------------------

/// The editor's preview: a copy of the dataset, a data source and a grid,
/// all the editor form's.
struct Preview {
    data_set: ComponentId,
    grid: ComponentId,
}

/// A closed copy of dataset `ds` owned by `owner`.
pub(crate) fn copy_data_set(
    app: &mut App,
    owner: ComponentId,
    ds: ComponentId,
) -> Result<ComponentId, String> {
    let class = app
        .get_dyn(ds)
        .map(|c| c.class_name())
        .ok_or("no dataset")?;
    let mut copy = app
        .classes
        .construct(class)
        .ok_or("unknown dataset class")?;
    {
        let src = app.get_dyn(ds).ok_or("no dataset")?;
        copy.assign_from(src.as_component() as &dyn Reflect);
    }
    copy.base_mut().name = String::new();
    let _ = copy.set_prop("Active", Value::Bool(false));
    Ok(app.insert_boxed(copy, Some(owner)))
}

/// Closes dataset `id` and opens it again.
pub(crate) fn reopen(app: &mut App, id: ComponentId) -> Result<(), String> {
    if let Some(c) = app.get_dyn_mut(id) {
        let _ = c.set_prop("Active", Value::Bool(false));
    }
    ccl::db::with_data_set(app, id, |app, ds| {
        ccl::db::sync_active(app, ds);
        Ok(())
    })?;
    app.open_data_set(id)
}

/// A copy of dataset `ds` owned by `owner` with a data source and `grid`
/// showing it (closed).
fn make_preview(
    app: &mut App,
    owner: ComponentId,
    ds: ComponentId,
    grid: ComponentId,
) -> Result<Preview, String> {
    let copy = copy_data_set(app, owner, ds)?;
    let source = app.create::<DataSource>(Some(owner));
    app.get_mut::<DataSource>(source)
        .unwrap()
        .set_data_set(Some(copy));
    app.get_mut::<DBGrid>(grid)
        .unwrap()
        .set_data_source(Some(source.id()));
    Ok(Preview {
        data_set: copy,
        grid,
    })
}

/// A copy of dataset `ds` owned by `owner`, opened, with a data source and
/// `grid` showing it.  `Err`: why it does not open.
fn open_preview(
    app: &mut App,
    owner: ComponentId,
    ds: ComponentId,
    grid: ComponentId,
) -> Result<Preview, String> {
    let p = make_preview(app, owner, ds, grid)?;
    app.open_data_set(p.data_set)?;
    Ok(p)
}

/// Shows the designed `FieldDefs` or `Params` (`kind`) of `ds` in the
/// preview: the copy takes them and opens again.
fn sync_list_preview(
    app: &mut App,
    p: &Preview,
    ds: ComponentId,
    kind: Kind,
) -> Result<(), String> {
    let list = Value::Items(items(app, ds, kind));
    let fields = Value::Items(items(app, ds, Kind::Fields));
    if let Some(c) = app.get_dyn_mut(p.data_set) {
        let _ = c.set_prop(kind.property(), list);
        let _ = c.set_prop("Fields", fields);
        // A MemDataSet shows its definitions, not the file it loads.
        if kind == Kind::FieldDefs {
            let _ = c.set_prop("FileName", Value::Str(String::new()));
        }
    }
    let r = reopen(app, p.data_set);
    app.with_taken_as::<DBGrid, _>(p.grid, |app, g| g.idle(app));
    r
}

/// Shows the designed `Fields` (and `Columns` of `designed_grid`) in the
/// preview.
/// The lookup datasets of `ds`'s lookup fields, copied by name beside the
/// preview's copy (which finds them by name) and opened: the preview shows
/// the looked up values.
fn lookup_copies(app: &mut App, p: &Preview, ds: ComponentId) {
    let owner = app.get_dyn(ds).and_then(|c| c.base().owner());
    let preview_owner = app.get_dyn(p.data_set).and_then(|c| c.base().owner());
    let (Some(owner), Some(preview_owner)) = (owner, preview_owner) else {
        return;
    };
    for it in items(app, ds, Kind::Fields) {
        let name = text(&it, "LookupDataSet");
        if origin(&it) != "fkLookup"
            || name.trim().is_empty()
            || app.find_component(preview_owner, name.trim()).is_some()
        {
            continue;
        }
        let Some(src) = app.find_component(owner, name.trim()) else {
            continue;
        };
        if let Ok(copy) = copy_data_set(app, preview_owner, src) {
            if let Some(c) = app.get_dyn_mut(copy) {
                c.base_mut().name = name.trim().to_string();
            }
            let _ = app.open_data_set(copy);
        }
    }
}

fn sync_preview(app: &mut App, p: &Preview, ds: ComponentId, designed_grid: Option<ComponentId>) {
    let fields = Value::Items(items(app, ds, Kind::Fields));
    if let Some(c) = app.get_dyn_mut(p.data_set) {
        let _ = c.set_prop("Fields", fields);
    }
    lookup_copies(app, p, ds);
    let columns = Value::Items(
        designed_grid
            .map(|g| items(app, g, Kind::Columns))
            .unwrap_or_default(),
    );
    if let Some(c) = app.get_dyn_mut(p.grid) {
        let _ = c.set_prop("Columns", columns);
    }
    app.with_taken_as::<DBGrid, _>(p.grid, |app, g| g.idle(app));
}

// ---- the dialogs -------------------------------------------------------------

/// Add Fields...: the fields not yet persistent, all checked; the ones
/// kept checked, or `None` when canceled.
pub fn add_fields_dialog(app: &mut App, fields: &[Field]) -> Option<Vec<String>> {
    use ccl::checklst::CheckListBox;
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption("Add Fields");
        form.form.ctl.set_size(300, 380);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let bottom = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(bottom).unwrap();
        p.ctl.set_height(44);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
    }
    header(app, fid, "Available fields:");
    let list = app.create_control::<CheckListBox>(Some(fid), fid);
    {
        let l = app.get_mut::<CheckListBox>(list).unwrap();
        l.ctl.set_align(Align::Client);
        l.set_items(
            fields
                .iter()
                .map(|f| format!("{}  ({:?})", f.name, f.kind))
                .collect(),
        );
        for i in 0..fields.len() {
            l.set_checked(i, true);
        }
        l.set_item_index(0);
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 112),
        ("Cancel", ModalResult::Cancel, 200),
    ] {
        let b = app.create_control::<Button>(Some(fid), bottom.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, 9, 80, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
    app.sync();
    app.set_focus(list.id());
    let r = app.show_modal(fid);
    let picked: Vec<String> = app
        .get::<CheckListBox>(list)
        .map(|l| {
            l.checked_indexes()
                .into_iter()
                .filter_map(|i| fields.get(i).map(|f| f.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    app.destroy(f);
    (r == ModalResult::Ok).then_some(picked)
}

/// A caption strip over a column.
fn header(app: &mut App, owner: ComponentId, text: &str) -> ComponentId {
    let p = app.create_control::<Panel>(Some(owner), owner);
    let panel = app.get_mut::<Panel>(p).unwrap();
    panel.ctl.set_height(24);
    panel.ctl.set_align(Align::Top);
    panel.bevel_outer = BevelKind::None;
    panel.alignment = Alignment::LeftJustify;
    panel.border_width = 4;
    panel.set_caption(text);
    p.id()
}

/// A panel aligned `align` (`size` wide or high) with a caption strip;
/// the panel and the strip.
fn area(
    app: &mut App,
    form: ComponentId,
    align: Align,
    size: i32,
    text: &str,
) -> (ComponentId, ComponentId) {
    let p = app.create_control::<Panel>(Some(form), form);
    {
        let panel = app.get_mut::<Panel>(p).unwrap();
        if matches!(align, Align::Top | Align::Bottom) {
            panel.ctl.set_height(size);
        } else {
            panel.ctl.set_width(size);
        }
        panel.ctl.set_align(align);
        panel.bevel_outer = BevelKind::None;
        panel.border_width = 4;
    }
    let h = header(app, p.id(), text);
    (p.id(), h)
}

fn set_caption(app: &mut App, panel: ComponentId, text: &str) {
    if let Some(p) = app.get_mut::<Panel>(panel) {
        p.set_caption(text);
    }
}

/// The Fields Editor of dataset `target` ([`Kind::Fields`]), the Columns
/// Editor of `DBGrid` `target` ([`Kind::Columns`]), the FieldDefs editor
/// of a `MemDataSet` or the Params editor of a query.  Changes go through
/// the designer (`surface`), one undo step each.  `Some(event)`: a
/// calculated field was double clicked, the dataset's handler of `event`
/// (`OnCalcFields`) is to be opened.
pub fn fields_editor_dialog(
    app: &mut App,
    title: &str,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    kind: Kind,
) -> Option<String> {
    let ds = match kind {
        Kind::Columns => grid_data_set(app, target),
        _ => Some(target),
    };
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(820, 600);
        form.form.set_position(Position::MainFormCenter);
    }
    let bar = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(bar).unwrap();
        p.ctl.set_height(36);
        p.ctl.set_align(Align::Top);
        p.bevel_outer = BevelKind::None;
    }
    let status = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(status).unwrap();
        p.ctl.set_height(24);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
        p.alignment = Alignment::LeftJustify;
        p.border_width = 6;
    }
    let (preview_area, preview_head) = area(app, fid, Align::Bottom, 210, "Preview:");
    let split = app.create_control::<Splitter>(Some(fid), fid);
    app[split].ctl_mut().set_align(Align::Bottom);
    app[split].ctl_mut().set_height(5);
    app[split].ctl_mut().set_cursor(Cursor::VSplit);
    let list_caption = match kind {
        Kind::Fields => "Persistent fields:",
        Kind::Columns => "Columns:",
        Kind::FieldDefs => "Field definitions:",
        Kind::Params => "Parameters:",
    };
    let (left, _) = area(app, fid, Align::Left, 300, list_caption);
    let split2 = app.create_control::<Splitter>(Some(fid), fid);
    app[split2].ctl_mut().set_align(Align::Left);
    app[split2].ctl_mut().set_left(300);
    let (right, _) = area(app, fid, Align::Client, 0, "Properties:");
    let list = app.create_control::<ListBox>(Some(fid), left);
    app.get_mut::<ListBox>(list)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let grid = super::propgrid::create(app, fid, right);
    app.get_mut::<PropertyGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let pgrid = app.create_control::<DBGrid>(Some(fid), preview_area);
    app.control_mut(pgrid.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let (lid, gid, sid) = (list.id(), grid.id(), status.id());

    // The storage's fields (for the list's marks and the status line), and
    // the preview, when the dataset opens.  A parameter list is checked
    // against the SQL's parameters.
    let known: Vec<Field> = match kind {
        Kind::Fields | Kind::Columns => ds
            .and_then(|d| storage_fields(app, d).ok())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let names: Rc<Vec<String>> = Rc::new(match kind {
        Kind::Params => data_editors::sql_param_names(app, target),
        _ => known.iter().map(|f| f.name.clone()).collect(),
    });
    let preview: Option<Rc<Preview>> = match (kind, ds) {
        (Kind::FieldDefs | Kind::Params, Some(d)) => match make_preview(app, fid, d, pgrid.id()) {
            Ok(p) => Some(Rc::new(p)),
            Err(e) => {
                set_caption(app, preview_head, &format!("Preview: none ({e})"));
                None
            }
        },
        (_, Some(d)) => match open_preview(app, fid, d, pgrid.id()) {
            Ok(p) => Some(Rc::new(p)),
            Err(e) => {
                set_caption(app, preview_head, &format!("Preview: none ({e})"));
                None
            }
        },
        (_, None) => {
            set_caption(
                app,
                preview_head,
                "Preview: none (the grid has no DataSource with a DataSet)",
            );
            None
        }
    };
    // Undo reloads the designed form: the target is found again by name.
    let target_name: Rc<str> = app
        .get_dyn(target)
        .map(|c| c.name().into())
        .unwrap_or_else(|| "".into());
    let cur = move |app: &App| app.find_component(root, &target_name).unwrap_or(target);
    let designed_ds = {
        let cur = cur.clone();
        move |app: &App| match kind {
            Kind::Columns => grid_data_set(app, cur(app)),
            _ => Some(cur(app)),
        }
    };
    let hint: Rc<dyn Fn(&App) -> String> = {
        let (known, cur, names) = (known.clone(), cur.clone(), names.clone());
        Rc::new(move |app: &App| {
            let sel = app.get::<ListBox>(lid).map_or(-1, |l| l.item_index());
            let list = items(app, cur(app), kind);
            match (kind, usize::try_from(sel).ok().and_then(|i| list.get(i))) {
                (Kind::FieldDefs, Some(it)) => format!("{}: a field of type {} when the dataset is created.", text(it, "Name"), text(it, "DataType")),
                (Kind::Params, Some(it)) => {
                    let name = text(it, "Name");
                    if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                        format!(":{name} in the SQL.  Its Value is used when the query opens (here too: the preview).")
                    } else {
                        format!("{name}: not in the SQL (Refresh from SQL drops it).")
                    }
                }
                (Kind::Fields, Some(it)) if origin(it) == "fkCalculated" => format!("{}: calculated in OnCalcFields.  Double-click to write the handler.", text(it, "FieldName")),
                (Kind::Fields, Some(it)) if origin(it) == "fkLookup" => {
                    format!("{}: looked up in {} ({} = {}), showing its {}.", text(it, "FieldName"), text(it, "LookupDataSet"), text(it, "KeyFields"), text(it, "LookupKeyFields"), text(it, "LookupResultField"))
                }
                (_, Some(it)) => {
                    let name = text(it, "FieldName");
                    match known.iter().find(|f| f.name.eq_ignore_ascii_case(&name)) {
                        Some(f) => format!("{}: {:?} field.", f.name, f.kind),
                        None if name.is_empty() => "Pick the column's FieldName.".into(),
                        None => format!("{name}: not a field of the dataset (now)."),
                    }
                }
                (Kind::Fields, None) if list.is_empty() => format!("No persistent fields: the dataset shows all {} of its fields.  Add All Fields makes them persistent; New Field... adds a calculated or lookup field.", known.len()),
                (Kind::Columns, None) if list.is_empty() => "No columns: the grid shows the dataset's fields.  Add All Fields makes a column of each.".into(),
                (Kind::FieldDefs, None) if list.is_empty() => "No field definitions: Add makes one; Load from File... reads them from a JSON or CSV file.".into(),
                (Kind::Params, None) if list.is_empty() => "No parameters: the SQL has no :name in it.".into(),
                _ => "Ctrl+Z undoes a change, Ctrl+Y redoes it.".into(),
            }
        })
    };
    // The list preview opens again only when the list changed.
    let shown_list: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));
    // Shows the items in the list, item `sel` in the grid, and the preview.
    type ShowIndex = Rc<dyn Fn(&mut App, i32)>;
    let show: ShowIndex = {
        let (names, preview, hint, cur, designed_ds) = (
            names.clone(),
            preview.clone(),
            hint.clone(),
            cur.clone(),
            designed_ds.clone(),
        );
        Rc::new(move |app: &mut App, sel: i32| {
            let t = cur(app);
            let labels = labels(app, t, kind, &names);
            let sel = sel.clamp(-1, labels.len() as i32 - 1);
            if let Some(l) = app.get_mut::<ListBox>(lid) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                l.set_item_index(sel);
            }
            let prefix = if sel >= 0 {
                format!("{}[{sel}]", kind.property())
            } else {
                "-".to_string()
            };
            app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                g.set_item(app, Some(root), t, &prefix)
            });
            if let (Some(p), Some(ds)) = (&preview, designed_ds(app)) {
                match kind {
                    Kind::Fields | Kind::Columns => {
                        sync_preview(app, p, ds, (kind == Kind::Columns).then_some(t))
                    }
                    _ => {
                        let now = Some(Value::Items(items(app, ds, kind)));
                        if *shown_list.borrow() != now {
                            *shown_list.borrow_mut() = now;
                            let head = match sync_list_preview(app, p, ds, kind) {
                                Ok(()) => "Preview:".to_string(),
                                Err(e) => format!("Preview: none ({e})"),
                            };
                            set_caption(app, preview_head, &head);
                        }
                    }
                }
            }
            let h = hint(app);
            set_caption(app, sid, &h);
        })
    };
    let selected = move |app: &App| app.get::<ListBox>(lid).map_or(-1, |l| l.item_index());
    // Runs a designer change on the target; then shows the item it returns.
    let change = {
        let (show, cur) = (show.clone(), cur.clone());
        // The job runs on the target; the item to show, or what went wrong.
        type ItemJob =
            Box<dyn FnOnce(&mut App, &mut DesignSurface, ComponentId) -> Result<i32, String>>;
        Rc::new(move |app: &mut App, job: ItemJob| {
            let t = cur(app);
            match app.with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s, t)) {
                Some(Ok(sel)) => show(app, sel),
                Some(Err(e)) => app.show_message(&e),
                None => {}
            }
        })
    };
    // Item property edits.
    {
        let (show, cur) = (show.clone(), cur.clone());
        app.get_mut::<PropertyGrid>(grid)
            .unwrap()
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, t) = (a.path.clone(), a.text.clone());
                let (pid, show, cur) = (sender.base().id(), show.clone(), cur.clone());
                app.defer_until_back(pid, move |app| {
                    let target = cur(app);
                    if let Some(Err(e)) = app
                        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                            s.set_property(app, target, &p, &t)
                        })
                    {
                        app.show_message(&e);
                    }
                    show(app, selected(app));
                });
            });
    }
    // "..." of an item's string list (a column's PickList).
    {
        let (show, cur) = (show.clone(), cur.clone());
        app.get_mut::<PropertyGrid>(grid).unwrap().on_ellipsis.set(
            move |app, sender, a: &mut PropPathArgs| {
                if a.kind != Some(PropKind::Strings) {
                    return;
                }
                a.handled = true;
                let (p, pid, show, cur) = (
                    a.path.clone(),
                    sender.base().id(),
                    show.clone(),
                    cur.clone(),
                );
                app.defer_until_back(pid, move |app| {
                    let t = cur(app);
                    let lines = app
                        .get_dyn(t)
                        .and_then(|c| c.get_path(&p))
                        .and_then(|v| v.as_list())
                        .unwrap_or_default();
                    let leaf = p.rsplit('.').next().unwrap_or(&p).to_string();
                    if let Some(new) = super::shared::edit_lines_dialog(
                        app,
                        &format!("String List Editor - {leaf}"),
                        lines,
                    ) && let Some(Err(e)) = app
                        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                            s.set_property(app, t, &p, &new.join("\n"))
                        })
                    {
                        app.show_message(&e);
                    }
                    show(app, selected(app));
                });
            },
        );
    }
    {
        let show = show.clone();
        app.get_mut::<ListBox>(list)
            .unwrap()
            .on_selection_change
            .set(move |app, sender, _| {
                let sel = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let (sid, show) = (sender.base().id(), show.clone());
                app.defer_until_back(sid, move |app| show(app, sel));
            });
    }
    {
        let show = show.clone();
        super::action_editor::undo_keys(
            app,
            fid,
            surface,
            Rc::new(move |app: &mut App| show(app, selected(app))),
        );
    }
    // A double click on a calculated field: its OnCalcFields handler.
    let handler: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    if kind == Kind::Fields {
        let (handler, cur) = (handler.clone(), cur.clone());
        app.get_mut::<ListBox>(list)
            .unwrap()
            .ctl
            .on_dbl_click
            .set(move |app, _, _| {
                let sel = selected(app);
                let calculated = usize::try_from(sel)
                    .ok()
                    .and_then(|i| {
                        items(app, cur(app), kind)
                            .get(i)
                            .map(|it| origin(it) == "fkCalculated")
                    })
                    .unwrap_or(false);
                if calculated {
                    *handler.borrow_mut() = Some("OnCalcFields".into());
                    if let Some(form) = app.get_mut::<Form>(fid) {
                        form.form.set_modal_result(ModalResult::Ok);
                    }
                }
            });
    }

    // The button bar (icons; Close stays text): (name, icon, label, keys, tip, action); a `None` name is a separator.
    type Tb = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        u8,
    );
    const SEP_: Tb = ("", "", "", "", "", 255);
    let buttons: Vec<Tb> = match kind {
        Kind::Fields => vec![
            (
                "addfields",
                "list-plus",
                "Add Fields...",
                "",
                "pick fields of the dataset to make persistent",
                0,
            ),
            (
                "addall",
                "list-checks",
                "Add All Fields",
                "",
                "make every field persistent",
                1,
            ),
            (
                "newfield",
                "square-plus",
                "New Field...",
                "",
                "a new data, calculated or lookup field",
                7,
            ),
            SEP_,
            (
                "remove",
                "trash",
                "Remove",
                "",
                "remove the persistent field (the grid no longer shows it)",
                2,
            ),
            ("up", "arrow-up", "Move Up", "", "show the field earlier", 3),
            (
                "down",
                "arrow-down",
                "Move Down",
                "",
                "show the field later",
                4,
            ),
            SEP_,
            (
                "toform",
                "layout-template",
                "Add to Form",
                "",
                "add the field to the form: a label, a control and a binding",
                12,
            ),
        ],
        Kind::Columns => vec![
            (
                "addnew",
                "plus",
                "Add New",
                "",
                "a new column; pick its FieldName",
                5,
            ),
            (
                "addall",
                "list-checks",
                "Add All Fields",
                "",
                "a column for each field (replacing the columns)",
                6,
            ),
            SEP_,
            ("delete", "trash", "Delete", "", "delete the column", 2),
            ("up", "arrow-up", "Move Up", "", "move the column left", 3),
            (
                "down",
                "arrow-down",
                "Move Down",
                "",
                "move the column right",
                4,
            ),
        ],
        Kind::FieldDefs => vec![
            ("add", "plus", "Add", "", "a new field definition", 8),
            (
                "delete",
                "trash",
                "Delete",
                "",
                "delete the field definition",
                2,
            ),
            ("up", "arrow-up", "Move Up", "", "move the definition up", 3),
            (
                "down",
                "arrow-down",
                "Move Down",
                "",
                "move the definition down",
                4,
            ),
            SEP_,
            (
                "load",
                "file-input",
                "Load from File...",
                "",
                "field definitions read from a JSON, CSV or MemDataSet file",
                9,
            ),
            (
                "create",
                "database",
                "Create DataSet",
                "",
                "make the dataset active with these fields (Active = True)",
                10,
            ),
        ],
        Kind::Params => vec![
            (
                "refresh",
                "refresh-cw",
                "Refresh from SQL",
                "",
                "one parameter per :name of the SQL (values kept)",
                11,
            ),
            SEP_,
            ("add", "plus", "Add", "", "a new parameter", 8),
            ("delete", "trash", "Delete", "", "delete the parameter", 2),
            ("up", "arrow-up", "Move Up", "", "move the parameter up", 3),
            (
                "down",
                "arrow-down",
                "Move Down",
                "",
                "move the parameter down",
                4,
            ),
        ],
    };
    let ibar = {
        use super::iconbar::{self, SEP, tool};
        let items = buttons
            .iter()
            .map(|t| {
                if t.5 == 255 {
                    SEP
                } else {
                    tool(t.0, t.1, t.2, t.3, t.4)
                }
            })
            .collect();
        iconbar::icon_bar(app, fid, bar.id(), "FieldsEd", items)
    };
    ibar.place(app, Rect::bounds(4, 3, 820 - 16 - 6 - 76 - 12 - 4, 30));
    ibar.set_anchors(
        app,
        Anchors::of(&[AnchorKind::Left, AnchorKind::Top, AnchorKind::Right]),
    );
    for (name, _, _, _, _, action) in buttons {
        if action == 255 {
            continue;
        }
        let (change, cur) = (change.clone(), cur.clone());
        ibar.on(app, name, move |app| {
            let sel = selected(app);
            let at = usize::try_from(sel).ok();
            match action {
                0 => {
                    let missing = match missing_fields(app, cur(app)) {
                        Ok(m) => m,
                        Err(e) => return app.show_message(&format!("The dataset's fields cannot be read: {e}")),
                    };
                    if missing.is_empty() {
                        return app.show_message("Every field of the dataset is persistent already.");
                    }
                    let Some(names) = add_fields_dialog(app, &missing) else { return };
                    change(app, Box::new(move |app, s, t| add_fields(app, s, t, &names).map(|_| items(app, t, kind).len() as i32 - 1)));
                }
                1 => change(app, Box::new(move |app, s, t| {
                    let before = items(app, t, kind).len() as i32;
                    match add_all_fields(app, s, t)? {
                        0 => Err("Every field of the dataset is persistent already.".into()),
                        _ => Ok(before),
                    }
                })),
                2 => {
                    let Some(i) = at else { return };
                    change(app, Box::new(move |app, s, t| remove_item(app, s, t, kind, i).map(|()| sel.min(items(app, t, kind).len() as i32 - 1))));
                }
                3 | 4 => {
                    let Some(i) = at else { return };
                    let delta = if action == 3 { -1 } else { 1 };
                    change(app, Box::new(move |app, s, t| Ok(move_item(app, s, t, kind, i, delta).map_or(sel, |to| to as i32))));
                }
                5 => change(app, Box::new(move |app, s, t| add_column(app, s, t).map(|i| i as i32))),
                6 => {
                    if !items(app, cur(app), kind).is_empty()
                        && app.message_dlg("Columns Editor", "Delete existing columns?", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) != ModalResult::Yes
                    {
                        return;
                    }
                    change(app, Box::new(move |app, s, t| add_all_columns(app, s, t).map(|_| 0)));
                }
                7 => {
                    let Some(field) = data_editors::new_field_dialog(app, root, cur(app)) else { return };
                    change(app, Box::new(move |app, s, t| data_editors::add_new_field(app, s, t, &field).map(|i| i as i32)));
                }
                8 if kind == Kind::FieldDefs => change(app, Box::new(move |app, s, t| data_editors::add_field_def(app, s, t).map(|i| i as i32))),
                8 => change(app, Box::new(move |app, s, t| data_editors::add_param(app, s, t).map(|i| i as i32))),
                9 => {
                    let Some(path) = data_editors::pick_file(app, "Load FieldDefs from", "Data files (*.json;*.csv;*.tsv;*.txt;*.cclmem)|*.json;*.csv;*.tsv;*.txt;*.cclmem|All files (*.*)|*.*", "") else { return };
                    change(app, Box::new(move |app, s, t| data_editors::load_field_defs(app, s, t, &path).map(|_| 0)));
                }
                10 => change(app, Box::new(move |app, s, t| data_editors::create_data_set(app, s, t).map(|_| sel))),
                12 => {
                    let Some(name) = at.and_then(|i| items(app, cur(app), kind).get(i).map(|it| text(it, "FieldName"))) else {
                        return app.show_message("Select the field to add to the form.");
                    };
                    change(app, Box::new(move |app, s, t| {
                        let p = s.field_drop_point(app);
                        s.drop_field(app, t, &name, p).map(|_| sel)
                    }));
                }
                _ => change(app, Box::new(move |app, s, t| data_editors::refresh_params(app, s, t).map(|_| 0))),
            }
        });
    }
    let b = app.create_control::<Button>(Some(fid), bar.id());
    {
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption("Close");
        btn.ctl.set_bounds(820 - 16 - 76 - 6, 5, 76, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
        btn.modal_result = ModalResult::Ok;
        btn.cancel = true;
    }

    show(
        app,
        if items(app, target, kind).is_empty() {
            -1
        } else {
            0
        },
    );
    app.sync();
    app.set_focus(lid);
    app.show_modal(fid);
    app.destroy(f);
    handler.take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::{Backend, FieldKind, FieldValue, Row};

    /// A `csv` engine for the tests (the IDE has none of its own): comma
    /// separated, a header line, numbers and text.
    struct TestCsv;
    struct TestFile(String);

    impl Backend for TestFile {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let text = std::fs::read_to_string(&self.0).map_err(|e| e.to_string())?;
            let mut lines = text.lines();
            let head: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
            let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
            let kind = |i: usize| {
                if rows.iter().all(|r| r[i].parse::<i64>().is_ok()) {
                    FieldKind::Integer
                } else {
                    FieldKind::Text
                }
            };
            let fields: Vec<Field> = head
                .iter()
                .enumerate()
                .map(|(i, n)| Field::new(*n, kind(i)))
                .collect();
            let rows = rows
                .iter()
                .map(|r| Row {
                    key: None,
                    values: r
                        .iter()
                        .zip(&fields)
                        .map(|(v, f)| FieldValue::parse(f.kind, v).unwrap())
                        .collect(),
                })
                .collect();
            Ok((fields, rows))
        }
    }

    impl ccl::db::engine::Engines for TestCsv {
        fn names(&self) -> Vec<String> {
            vec!["csv".into()]
        }
        fn open(&self, _: &str, params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
            Ok(Box::new(TestFile(
                ccl::db::engine::param(params, "file").to_string(),
            )))
        }
        fn execute(&self, _: &str, _: &[(String, String)], _: &str) -> Result<usize, String> {
            Err("no".into())
        }
    }

    fn csv(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("rs_fields_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.csv");
        std::fs::write(&p, "id,name,qty\n1,Pen,10\n2,Ink,3\n").unwrap();
        p.display().to_string()
    }

    fn form(file: &str) -> (App, ComponentId) {
        if !ccl::db::engine::available("csv") {
            ccl::db::engine::install("test-csv", Rc::new(TestCsv));
        }
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let rfm = format!(
            "object F: Form\n  object T: CSVDataSet\n    FileName = '{file}'\n  end\n  object S: DataSource\n    DataSet = T\n  end\n  object G: DBGrid\n    DataSource = S\n  end\nend\n"
        );
        ccl::rfm::load_into(&mut app, f.id(), &rfm).unwrap();
        (app, f.id())
    }

    #[test]
    fn storage_fields_missing_fields_and_labels() {
        let file = csv("labels");
        let (mut app, f) = form(&file);
        let t = app.find_component(f, "T").unwrap();
        let g = app.find_component(f, "G").unwrap();
        assert!(is_data_set(&app, t) && !is_data_set(&app, g) && is_db_grid(&app, g));
        assert_eq!(grid_data_set(&app, g), Some(t));
        let names: Vec<String> = storage_fields(&app, t)
            .unwrap()
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["id", "name", "qty"]);
        assert!(
            !ccl::db::data_set(&app, t).unwrap().active(),
            "read without opening"
        );
        app.get_dyn_mut(t)
            .unwrap()
            .set_prop(
                "Fields",
                Value::Items(vec![
                    streamed(PersistentField {
                        field_name: "qty".into(),
                        visible: false,
                        ..Default::default()
                    }),
                    streamed(PersistentField {
                        field_name: "gone".into(),
                        ..Default::default()
                    }),
                ]),
            )
            .unwrap();
        assert_eq!(
            missing_fields(&app, t)
                .unwrap()
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "name"]
        );
        assert_eq!(
            labels(&app, t, Kind::Fields, &names),
            ["qty  (hidden)", "gone  (missing)"]
        );
        // Columns from persistent fields: the visible ones only.
        let cols = all_columns(&app, g).unwrap();
        assert_eq!(
            cols.iter()
                .map(|c| c.field_name.as_str())
                .collect::<Vec<_>>(),
            ["gone"]
        );
        app.get_dyn_mut(t)
            .unwrap()
            .set_prop("Fields", Value::Items(Vec::new()))
            .unwrap();
        let cols = all_columns(&app, g).unwrap();
        assert_eq!(
            cols.iter()
                .map(|c| (c.field_name.as_str(), c.alignment))
                .collect::<Vec<_>>(),
            [
                ("id", Alignment::RightJustify),
                ("name", Alignment::LeftJustify),
                ("qty", Alignment::RightJustify)
            ]
        );
        let _ = std::fs::remove_dir_all(std::path::Path::new(&file).parent().unwrap());
    }

    #[test]
    fn the_preview_opens_a_copy_and_follows_the_lists() {
        let file = csv("preview");
        let (mut app, f) = form(&file);
        let t = app.find_component(f, "T").unwrap();
        let g = app.find_component(f, "G").unwrap();
        let host = app.create_form::<Form>();
        let pg = app.create_control::<DBGrid>(Some(host.id()), host.id());
        let p = open_preview(&mut app, host.id(), t, pg.id()).unwrap();
        assert!(
            !ccl::db::data_set(&app, t).unwrap().active(),
            "the designed dataset stays closed"
        );
        assert_eq!(
            app.get_dyn(t).unwrap().get_prop("Active"),
            Some(Value::Bool(false))
        );
        sync_preview(&mut app, &p, t, None);
        assert_eq!(
            app.get::<DBGrid>(pg).unwrap().titles(),
            ["id", "name", "qty"]
        );
        app.get_dyn_mut(t)
            .unwrap()
            .set_prop(
                "Fields",
                Value::Items(vec![streamed(PersistentField {
                    field_name: "name".into(),
                    display_label: "Item".into(),
                    ..Default::default()
                })]),
            )
            .unwrap();
        sync_preview(&mut app, &p, t, None);
        assert_eq!(app.get::<DBGrid>(pg).unwrap().titles(), ["Item"]);
        assert_eq!(app.get::<DBGrid>(pg).unwrap().grid().cell(1, 2), "Ink");
        app.get_dyn_mut(g)
            .unwrap()
            .set_prop(
                "Columns",
                Value::Items(vec![streamed(Column {
                    field_name: "qty".into(),
                    title: "Qty".into(),
                    ..Default::default()
                })]),
            )
            .unwrap();
        sync_preview(&mut app, &p, t, Some(g));
        assert_eq!(app.get::<DBGrid>(pg).unwrap().titles(), ["Qty"]);
        app.destroy(host);
        let _ = std::fs::remove_dir_all(std::path::Path::new(&file).parent().unwrap());
    }
}
