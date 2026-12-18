//! The object inspector grid: CCL's [`ccl::propgrid::PropertyGrid`] with what
//! the designer adds plugged in (`create`): the rows read as the form
//! designer shows them (module-qualified references, a form's own position,
//! bold for what an inherited form overrides, the property guide, bindings,
//! the pictures of an image list), the lists of the drop-downs (references,
//! handlers, fields) and the "..." dialogs.
//!
//! The grid only presents and collects values; whoever owns it applies
//! them (the IDE does, through the designer, so every change can be
//! undone).  It reports edits through `on_edit` (answered with `handled`)
//! and asks for dialogs through `on_ellipsis`.

use std::collections::HashSet;

use ccl::Handle;
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::propgrid::{Candidates, GridObject, GroupPlan};
use ccl::reflect::{PropKind, Reflect};
use ccl::types::*;

pub use ccl::propgrid::{
    GridRow as PropRow, PropertyEditArgs as PropEditArgs, PropertyGrid,
    PropertyPathArgs as PropPathArgs, common_shortcuts, describe, hint_of, kind_label, set_chips,
    typeahead_match,
};

use super::inspector::value_text;

/// Whether `r` is a category heading.
pub fn is_category_row(r: &PropRow) -> bool {
    r.is_category()
}

/// `rows` under category headings (Delphi's "Arrange by Category").
pub fn categorized(rows: Vec<PropRow>) -> Vec<PropRow> {
    ccl::propgrid::categorize_rows(rows)
}

/// Color names offered by the color drop-down.
pub fn color_names() -> Vec<String> {
    let mut v: Vec<String> = [
        "clBlack", "clMaroon", "clGreen", "clNavy", "clGray", "clSilver", "clRed", "clLime",
        "clYellow", "clBlue", "clWhite",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.extend(SystemColor::ALL.iter().map(|c| c.ident().to_string()));
    v
}

fn parse_set(text: &str) -> Vec<String> {
    text.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `Segoe UI, 9 pt, Bold` for a font's sub-rows (`Font.Name`, `Font.Size`, `Font.Style`).
pub fn font_summary(kids: &[PropRow], path: &str) -> Option<String> {
    let get = |leaf: &str| {
        kids.iter()
            .find(|k| k.path.eq_ignore_ascii_case(&format!("{path}.{leaf}")))
            .map(|k| k.value.trim().to_string())
    };
    let name = get("Name").filter(|n| !n.is_empty())?;
    let mut s = name;
    if let Some(size) = get("Size").filter(|z| !z.is_empty() && z != "0") {
        s.push_str(&format!(", {size} pt"));
    }
    if let Some(style) = get("Style") {
        let parts: Vec<String> = parse_set(&style)
            .iter()
            .map(|m| m.trim_start_matches("fs").to_string())
            .collect();
        if !parts.is_empty() {
            s.push_str(&format!(", {}", parts.join(" ")));
        }
    }
    Some(s)
}

// ---- what the designer knows about a row --------------------------------------

/// A file or folder name, picked with a file dialog (`FileName`,
/// `DatabaseName`, `InitialDir`).
fn is_file_name(r: &PropRow, editor: &str) -> bool {
    if r.kind != Some(PropKind::Str) {
        return false;
    }
    // The property says what it is; the name decides only when it does not.
    match editor {
        "" => {}
        "none" => return false,
        e => return ccl::reflect::PathEditor::parse(e).is_some(),
    }
    [
        "FileName",
        "DatabaseName",
        "Database",
        "InitialDir",
        "Directory",
        "Path",
    ]
    .iter()
    .any(|n| r.leaf().eq_ignore_ascii_case(n))
}

/// `IconName` (and the Material controls' `NavIcon`, `LeadingIcon`): a bundled icon, picked in the Icon Picker.
fn is_icon_name(r: &PropRow) -> bool {
    r.kind == Some(PropKind::Str)
        && ["IconName", "NavIcon", "LeadingIcon"]
            .iter()
            .any(|n| r.leaf().eq_ignore_ascii_case(n))
}

/// A file dialog's `Filter`, edited as a table of names and masks.
fn is_filter(r: &PropRow) -> bool {
    r.kind == Some(PropKind::Str) && r.leaf().eq_ignore_ascii_case("Filter")
}

/// `ImageIndex` (`SelectedIndex`): an entry of an image list, picked from its pictures.
pub fn is_image_index(r: &PropRow) -> bool {
    r.kind == Some(PropKind::Int)
        && ["ImageIndex", "SelectedIndex"]
            .iter()
            .any(|n| r.leaf().eq_ignore_ascii_case(n))
}

/// `DataField` (a persistent field's or grid column's `FieldName`): a
/// text property picked from the dataset's fields.
fn is_data_field(r: &PropRow) -> bool {
    r.kind == Some(PropKind::Str)
        && (r.path.eq_ignore_ascii_case("DataField")
            || (r.path.contains('.') && r.leaf().eq_ignore_ascii_case("FieldName"))
            || super::data_editors::is_field_pick(r.leaf())
            || super::editors2::binding::is_pick(r.leaf()))
}

/// `MasterFields`: edited in the Field Link Designer.
fn is_field_link(r: &PropRow) -> bool {
    r.kind == Some(PropKind::Str) && r.leaf().eq_ignore_ascii_case("MasterFields")
}

/// Whether every property of `obj` equals the one of `def`.
fn object_is_default(obj: &dyn Reflect, def: Option<&dyn Reflect>) -> bool {
    let Some(def) = def else { return true };
    obj.prop_list().into_iter().all(|p| match p.kind {
        PropKind::Object => match (obj.sub_object(p.name), def.sub_object(p.name)) {
            (Some(a), Some(b)) => object_is_default(a, Some(b)),
            _ => true,
        },
        PropKind::Collection | PropKind::Event => true,
        _ => def
            .get_prop(p.name)
            .is_none_or(|dv| obj.get_prop(p.name).is_none_or(|v| v == dv)),
    })
}

/// Adjusts the grid's rows to how the designer shows them (see the module docs).
fn decorate(
    app: &App,
    objects: &[GridObject],
    prefix: &str,
    _events: bool,
    rows: &mut Vec<PropRow>,
) {
    let Some(GridObject::Component(target)) = objects.first() else {
        return;
    };
    let target = *target;
    let Some(c) = app.get_dyn(target) else { return };
    let single = objects.len() == 1;
    let class = c.class_name().to_string();
    let def = if prefix.is_empty() {
        app.classes.construct(c.class_name())
    } else {
        None
    };
    let def_ref: Option<&dyn Reflect> = def.as_ref().map(|d| d.as_component() as &dyn Reflect);
    let root_obj = c.as_component() as &dyn Reflect;
    super::inspector::reading(app, target, || {
        for r in rows.iter_mut() {
            let Some(kind) = r.kind else { continue };
            // The object that owns the property: its own metadata (`editor`).
            let parent_path = r.path.rsplit_once('.').map_or("", |(p, _)| p);
            let owner = if parent_path.is_empty() {
                Some(root_obj)
            } else {
                ccl::reflect::resolve_path(root_obj, parent_path)
            };
            if single && r.member.is_none() {
                match kind {
                    PropKind::Ref => {
                        let v = root_obj
                            .get_path(&r.path)
                            .unwrap_or(ccl::reflect::Value::Nil);
                        r.value = value_text(app, &v);
                    }
                    PropKind::Strings => r.value = "(TStrings)".into(),
                    // A connection's password is not shown (typing a new one sets it).
                    PropKind::Str if r.leaf() == "Password" && !r.value.is_empty() => {
                        r.value = "********".into()
                    }
                    PropKind::Object => {
                        let sub = ccl::reflect::resolve_path(root_obj, &r.path);
                        let sub_def = def_ref.and_then(|d| ccl::reflect::resolve_path(d, &r.path));
                        if let Some(s) = sub {
                            r.is_default = object_is_default(s, sub_def);
                        }
                    }
                    _ => {}
                }
            }
            // Name is never bold.
            if r.top && r.path == "Name" {
                r.is_default = true;
            }
            let editor = match (kind, owner) {
                (PropKind::Str, Some(o)) => ccl::reflect::prop_meta_of(o, r.leaf()).editor,
                _ => "",
            };
            // "..." dialogs and lists the reflection does not know of.
            if matches!(
                kind,
                PropKind::Strings | PropKind::Collection | PropKind::Picture
            ) {
                r.read_only = false;
                r.expandable = false;
                r.dialog = true;
            }
            if is_file_name(r, editor)
                || is_icon_name(r)
                || is_filter(r)
                || is_image_index(r)
                || is_field_link(r)
            {
                r.dialog = true;
            }
            if is_data_field(r) {
                r.pick = true;
            }
        }
        // A designed form shows its own Left and Top, not where it is drawn.
        if prefix.is_empty()
            && let Some(p) = super::form_position(target)
        {
            for r in rows.iter_mut() {
                match r.path.as_str() {
                    "Left" => r.value = p.x.to_string(),
                    "Top" => r.value = p.y.to_string(),
                    _ => continue,
                }
                r.is_default = false;
            }
        }
        // In an inherited form, bold is what it overrides of its ancestor.
        if prefix.is_empty()
            && let Some(keys) = super::inherit::overridden(app, target)
        {
            for r in rows
                .iter_mut()
                .filter(|r| r.path != "Name" && r.kind.is_some())
            {
                r.is_default = !super::inherit::is_overridden(&keys, &r.path);
            }
        }
        // The property guide's help for the class (one sentence, and what to do next).
        if prefix.is_empty() {
            for r in rows.iter_mut().filter(|r| r.top && r.member.is_none()) {
                if let Some((help, next)) = super::prop_guide::row_help(&class, &r.name) {
                    r.description = help.to_string();
                    r.guide = next.to_string();
                }
            }
        }
        // Bound properties: marked, with what sets them.
        if prefix.is_empty() {
            for (prop, b) in super::bindings::bound_properties(app, target) {
                if let Some(r) = rows
                    .iter_mut()
                    .find(|r| r.member.is_none() && r.path.eq_ignore_ascii_case(&prop))
                {
                    r.bound = Some(super::bindings::describe(app, b));
                }
            }
        }
        if prefix.is_empty()
            && let Some(images) = super::image_list_for(app, target)
                .and_then(|il| app.get::<ccl::imglist::ImageList>(il))
        {
            for r in rows.iter_mut().filter(|r| is_image_index(r)) {
                r.picture = r
                    .value
                    .trim()
                    .parse()
                    .ok()
                    .and_then(|i| images.get(i))
                    .cloned();
            }
        }
    });
    // Name leads (the rest is alphabetical).
    let name_path = if prefix.is_empty() {
        "Name".to_string()
    } else {
        format!("{prefix}.Name")
    };
    if let Some(i) = rows.iter().position(|r| r.top && r.path == name_path) {
        let n = rows.remove(i);
        rows.insert(0, n);
    }
}

/// The lists of the drop-down editors.
fn candidates(app: &App, g: &PropertyGrid, r: &PropRow) -> Option<Candidates> {
    let t = g.target()?;
    let root = g.root(app);
    match r.kind? {
        PropKind::Ref => Some(Candidates {
            items: root.map_or_else(
                || vec![String::new()],
                |root| ref_candidates(app, root, t, &r.path),
            ),
            editable: true,
        }),
        PropKind::Event => {
            // The compatible handlers of the form and its code.
            let items = match root {
                Some(root) => {
                    let unit = g
                        .owner_data
                        .as_ref()
                        .and_then(|d| d.downcast_ref::<std::path::PathBuf>())
                        .and_then(|p| {
                            std::fs::read_to_string(p)
                                .ok()
                                .map(|text| crate::lang::form_units_for(p).handlers(&text))
                        });
                    super::handler_candidates_in(app, root, t, &r.path, unit.unwrap_or_default())
                }
                None => vec![String::new()],
            };
            Some(Candidates {
                items,
                editable: true,
            })
        }
        // A Binding's SourcePath / TargetProperty / Converter.
        PropKind::Str
            if let Some(items) = super::editors2::binding::candidates(app, t, &r.path) =>
        {
            Some(Candidates {
                items,
                editable: true,
            })
        }
        PropKind::Str if r.pick => {
            let mut items = match root {
                Some(root) => super::data_editors::field_candidates(app, root, t, &r.path)
                    .unwrap_or_else(|| data_field_candidates(app, t)),
                None => data_field_candidates(app, t),
            };
            items.insert(0, String::new());
            Some(Candidates {
                items,
                editable: true,
            })
        }
        _ => None,
    }
}

/// What the grouped view leads with for `class`: the guide's essentials, then its common ones, then the curated list.
fn group_plan(class: &str, events: bool) -> GroupPlan {
    let guide = super::prop_guide::guide(class);
    let common: Vec<String> = if events {
        Vec::new()
    } else {
        guide
            .common
            .iter()
            .copied()
            .chain(super::common_props::common_for(class))
            .map(str::to_string)
            .collect()
    };
    GroupPlan {
        essentials: guide.essentials.iter().map(|s| s.to_string()).collect(),
        common,
        intro: guide.intro.to_string(),
        category_rank: Some(super::common_props::category_rank),
    }
}

/// A grid made for the designer: alphabetical, no toolbar, with the designer's rows, lists and groups.
pub fn create(app: &mut App, owner: ComponentId, parent: ComponentId) -> Handle<PropertyGrid> {
    let g = app.create_control::<PropertyGrid>(Some(owner), parent);
    let pg = app.get_mut::<PropertyGrid>(g).unwrap();
    pg.set_toolbar_visible(false);
    pg.set_property_sort(ccl::propgrid::PropertySort::Alphabetical);
    pg.set_name_width(130);
    pg.set_item_height(21);
    pg.set_row_decorator(decorate);
    pg.set_candidates(candidates);
    pg.set_group_source(group_plan);
    g
}

/// The rows of `target` (properties, or events when `events`).
pub fn build_rows(
    app: &App,
    target: ComponentId,
    events: bool,
    expanded: &HashSet<String>,
) -> Vec<PropRow> {
    build_rows_at(app, target, "", events, expanded)
}

/// The rows of the object at `prefix` inside `target` (a collection item
/// such as `Panels[1]`, or the component for `""`), as the designer shows them.
pub fn build_rows_at(
    app: &App,
    target: ComponentId,
    prefix: &str,
    events: bool,
    expanded: &HashSet<String>,
) -> Vec<PropRow> {
    let objects = [GridObject::Component(target)];
    let mut rows = ccl::propgrid::build_rows(app, &objects, prefix, events, expanded);
    decorate(app, &objects, prefix, events, &mut rows);
    rows
}

/// The fields a data-aware control's `DataField` can name: those of its
/// data source's dataset.
fn data_field_candidates(app: &App, target: ComponentId) -> Vec<String> {
    if let Some(source) = app.control(target).and_then(|c| c.ctl().data_source()) {
        return ccl::db::schema(app, source);
    }
    if let Some(grid) = app
        .get::<ccl::db::DBGrid>(target)
        .and_then(ccl::db::DBGrid::data_source)
    {
        return ccl::db::schema(app, grid);
    }
    if app
        .get_dyn(target)
        .is_some_and(|c| c.as_data_set().is_some())
    {
        return ccl::db::data_set_fields(app, target)
            .map(|f| f.into_iter().map(|f| f.name).collect())
            .unwrap_or_default();
    }
    Vec::new()
}

/// Component names a reference property can point to, by property name.
pub fn ref_candidates(
    app: &App,
    root: ComponentId,
    target: ComponentId,
    path: &str,
) -> Vec<String> {
    let leaf = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    let wanted: Option<&[&str]> = match leaf.as_str() {
        "action" => Some(&["Action"]),
        "images" => Some(&["ImageList"]),
        "popupmenu" | "dropdownmenu" => Some(&["PopupMenu"]),
        "menu" => Some(&["MainMenu"]),
        "activepage" => Some(&["TabSheet"]),
        "datasource" | "mastersource" | "listsource" => Some(&["DataSource"]),
        _ => None,
    };
    let target_class = app
        .get_dyn(target)
        .map(|c| c.class_name())
        .unwrap_or_default();
    let mut ids: Vec<ComponentId> = vec![root];
    ids.extend(app.registry.owned_by(root));
    let mut out = vec![String::new()];
    let parent = app.control(target).and_then(|c| c.ctl().parent());
    for id in ids {
        let Some(c) = app.get_dyn(id) else { continue };
        if c.name().is_empty() || id == target {
            continue;
        }
        let ok = match (wanted, leaf.as_str()) {
            (Some(classes), "activepage") => {
                classes.contains(&c.class_name())
                    && app.control(id).and_then(|x| x.ctl().parent()) == Some(target)
            }
            // A master or list source is another dataset's.
            (Some(classes), "mastersource" | "listsource") => {
                classes.contains(&c.class_name())
                    && (leaf == "listsource" || ccl::db::source_data_set(app, id) != Some(target))
            }
            (Some(classes), _) => classes.contains(&c.class_name()),
            // A transaction's or script's connection.
            (None, "database") => ccl::db::transaction::connection(app, id).is_some(),
            // A data source's dataset; a dataset's connection of its kind.
            (None, "dataset") => c.as_data_set().is_some(),
            (None, "connection") if target_class.starts_with("SQLite") => {
                c.class_name() == "SQLiteConnection"
            }
            (None, "connection") if target_class.starts_with("PostgreSQL") => {
                c.class_name() == "PostgreSQLConnection"
            }
            (None, "connection") if target_class.starts_with("MySQL") => {
                c.class_name() == "MySQLConnection"
            }
            (None, "connection") if target_class.starts_with("ODBC") => {
                c.class_name() == "ODBCConnection"
            }
            // AnchorSideX.Control: siblings and the parent.
            (None, "control") => {
                c.as_control().is_some()
                    && (Some(id) == parent
                        || app.control(id).and_then(|x| x.ctl().parent()) == parent)
            }
            (None, _) => true,
        };
        if ok {
            out.push(c.name().to_string());
        }
    }
    // A data module's data sources and datasets (`ShopData.CustomersSource`):
    // those of the modules the form uses (its `Uses`, which loading and
    // typing a qualified name keep complete), loaded beside the designed
    // form.  A module it does not use yet is offered last as "Use <Module>...".
    if matches!(
        leaf.as_str(),
        "datasource" | "mastersource" | "listsource" | "dataset" | "source" | "connection"
    ) {
        let used = super::uses::design_uses(app, root);
        let mut unused: Vec<String> = Vec::new();
        for (module, mroot) in super::livedata::module_copies() {
            if mroot == root {
                continue;
            }
            let mut found = false;
            let mut items = Vec::new();
            for id in app.registry.owned_by(mroot) {
                let Some(c) = app.get_dyn(id) else { continue };
                let fits = match leaf.as_str() {
                    "dataset" => c.as_data_set().is_some(),
                    "source" => c.class_name() == "DataSource" || c.as_data_set().is_some(),
                    "connection" => {
                        c.class_name().ends_with("Connection")
                            && ["SQLite", "PostgreSQL", "MySQL", "ODBC"].iter().any(|p| {
                                target_class.starts_with(p) && c.class_name().starts_with(p)
                            })
                    }
                    _ => c.class_name() == "DataSource",
                };
                if fits && !c.name().is_empty() {
                    found = true;
                    items.push(format!("{module}.{}", c.name()));
                }
            }
            if used.iter().any(|u| u.eq_ignore_ascii_case(&module)) {
                out.extend(items);
            } else if found {
                unused.push(module);
            }
        }
        out.extend(unused.into_iter().map(|m| format!("Use {m}...")));
    }
    out
}
