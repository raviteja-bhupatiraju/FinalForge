//! The model of a [`PropertyGrid`](super::PropertyGrid): what it shows
//! (rows built from [`Reflect`]), values as text, text back to values.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::app::App;
use crate::component::ComponentId;
use crate::reflect::{PropKind, Reflect, Value};
use crate::types::*;

/// An object a property grid shows: a component of the application, or
/// any [`Reflect`] object held by the program (an `observable!` view
/// model, a settings struct).
#[derive(Clone)]
pub enum GridObject {
    Component(ComponentId),
    Object(Rc<RefCell<dyn Reflect>>),
}

impl std::fmt::Debug for GridObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GridObject::Component(id) => write!(f, "Component({id:?})"),
            GridObject::Object(_) => f.write_str("Object(..)"),
        }
    }
}

impl PartialEq for GridObject {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (GridObject::Component(a), GridObject::Component(b)) => a == b,
            (GridObject::Object(a), GridObject::Object(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl GridObject {
    /// Runs `f` on the object (`None`: the component is gone, or the
    /// object is borrowed mutably right now).
    pub fn with<R>(&self, app: &App, f: impl FnOnce(&dyn Reflect) -> R) -> Option<R> {
        match self {
            GridObject::Component(id) => app
                .get_dyn(*id)
                .map(|c| f(c.as_component() as &dyn Reflect)),
            GridObject::Object(o) => o.try_borrow().ok().map(|o| f(&*o)),
        }
    }
    /// Runs `f` on the object, mutably.
    pub fn with_mut<R>(&self, app: &mut App, f: impl FnOnce(&mut dyn Reflect) -> R) -> Option<R> {
        match self {
            GridObject::Component(id) => app
                .get_dyn_mut(*id)
                .map(|c| f(c.as_component_mut() as &mut dyn Reflect)),
            GridObject::Object(o) => o.try_borrow_mut().ok().map(|mut o| f(&mut *o)),
        }
    }
    fn is_component(&self) -> bool {
        matches!(self, GridObject::Component(_))
    }
}

/// One line of a property grid.
#[derive(Clone, Debug, PartialEq)]
pub struct GridRow {
    /// Dotted path (`Font.Size`, `Panels[1].Text`); a category row's is
    /// empty.
    pub path: String,
    /// What the name column shows: the property, the category, `[1]`
    /// for a collection item, or the identifier of a set member.
    pub name: String,
    pub depth: usize,
    /// `None`: a category heading.
    pub kind: Option<PropKind>,
    /// The category of the top-level property it belongs to.
    pub category: String,
    /// The help pane's text (`#[meta(description = ..)]`).
    pub description: String,
    /// The default value as text, when known (`#[meta(default = ..)]`,
    /// else the class default of a component).
    pub default_value: Option<String>,
    /// `false`: a `#[nostore]` property (shown gray).
    pub stored: bool,
    pub expandable: bool,
    pub expanded: bool,
    /// The member a set member row toggles.
    pub member: Option<String>,
    /// The identifiers of an enumeration or set.
    pub values: Vec<String>,
    /// Cannot be edited in the grid (a reference of a plain object, a
    /// picture, a collection header).
    pub read_only: bool,
    /// The text shown, as built (a source that computes its own text, see
    /// [`PropertyGrid::set_row_source`](super::PropertyGrid::set_row_source),
    /// fills it; a grid over plain objects reads the live value instead).
    pub value: String,
    /// Whether the value equals the default (a non-default is drawn bold).
    pub is_default: bool,
    /// A property of the shown objects themselves (not a heading, a
    /// nested row or a set member).
    pub top: bool,
    /// A picture drawn beside the value (the image an `ImageIndex` picks).
    pub picture: Option<crate::graphics::Image>,
    /// What binds the property (the name is marked and the help pane tells).
    pub bound: Option<String>,
    /// What to do next, shown with the description.
    pub guide: String,
    /// Shows a "..." button although the kind has no dialog of its own;
    /// [`PropertyGrid::on_ellipsis`](super::PropertyGrid) opens it.
    pub dialog: bool,
    /// Shows a drop-down button; the owner's candidate source fills the list.
    pub pick: bool,
}

impl GridRow {
    /// A row with the defaults every field starts from.
    pub fn blank(
        path: impl Into<String>,
        name: impl Into<String>,
        depth: usize,
        kind: Option<PropKind>,
    ) -> GridRow {
        GridRow {
            path: path.into(),
            name: name.into(),
            depth,
            kind,
            category: String::new(),
            description: String::new(),
            default_value: None,
            stored: true,
            expandable: false,
            expanded: false,
            member: None,
            values: Vec::new(),
            read_only: false,
            value: String::new(),
            is_default: true,
            top: false,
            picture: None,
            bound: None,
            guide: String::new(),
            dialog: false,
            pick: false,
        }
    }
    /// A key that identifies the row across rebuilds.
    pub fn key(&self) -> String {
        match (&self.kind, &self.member) {
            (None, _) => format!("[{}]", self.name),
            (_, Some(m)) => format!("{}#{m}", self.path),
            _ => self.path.clone(),
        }
    }
    pub fn is_category(&self) -> bool {
        self.kind.is_none()
    }
    /// The last segment of the path (the property's own name).
    pub fn leaf(&self) -> &str {
        self.path.rsplit('.').next().unwrap_or(&self.path)
    }
    /// A font, picked in the Font dialog.
    pub fn is_font(&self) -> bool {
        self.kind == Some(PropKind::Object) && self.leaf().eq_ignore_ascii_case("Font")
    }
    /// Shows a drop-down button (picked from a list).
    pub fn has_drop_down(&self) -> bool {
        self.member.is_none()
            && !self.read_only
            && (self.pick
                || matches!(
                    self.kind,
                    Some(
                        PropKind::Ident
                            | PropKind::Color
                            | PropKind::Ref
                            | PropKind::Event
                            | PropKind::ShortCut
                    )
                ))
    }
    /// Shows a "..." button (a dialog).
    pub fn has_ellipsis(&self) -> bool {
        self.member.is_none()
            && !self.read_only
            && (self.dialog || self.kind == Some(PropKind::Color) || self.is_font())
    }
    /// Whether the value is not the default (the row is drawn bold).
    pub fn is_modified(&self) -> bool {
        !self.is_default
    }
}

/// Metadata of a property: (category, description, browsable, default).
#[cfg(feature = "prop-meta")]
fn meta(
    obj: &dyn Reflect,
    name: &str,
    kind: PropKind,
) -> (&'static str, &'static str, bool, Option<&'static str>) {
    let m = crate::reflect::prop_meta_of(obj, name);
    let cat = if m.category.is_empty() {
        crate::reflect::default_category(name, Some(kind))
    } else {
        m.category
    };
    (cat, m.description, m.browsable, m.default_value)
}

/// Metadata of a property without `prop-meta`: the category from the
/// name alone.
#[cfg(not(feature = "prop-meta"))]
fn meta(
    _obj: &dyn Reflect,
    name: &str,
    kind: PropKind,
) -> (&'static str, &'static str, bool, Option<&'static str>) {
    (fallback_category(name, kind), "", true, None)
}

/// The category of a property from its name (feature `prop-meta` has the
/// full table, `reflect::default_category`).
#[cfg(not(feature = "prop-meta"))]
fn fallback_category(name: &str, kind: PropKind) -> &'static str {
    const TABLE: &[(&str, &[&str])] = &[
        (
            "Layout",
            &[
                "Left",
                "Top",
                "Width",
                "Height",
                "Align",
                "Anchors",
                "AutoSize",
                "BorderSpacing",
                "Constraints",
                "ClientWidth",
                "ClientHeight",
                "Margins",
                "Padding",
            ],
        ),
        (
            "Appearance",
            &[
                "Caption",
                "Text",
                "Color",
                "Font",
                "ParentColor",
                "ParentFont",
                "BorderStyle",
                "Cursor",
                "Alignment",
                "Style",
            ],
        ),
        (
            "Behavior",
            &[
                "Enabled",
                "Visible",
                "TabOrder",
                "TabStop",
                "ReadOnly",
                "PopupMenu",
                "Action",
                "Default",
                "Cancel",
                "MaxLength",
            ],
        ),
        ("Help and Hints", &["Hint", "ShowHint", "ParentShowHint"]),
    ];
    for (cat, names) in TABLE {
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return cat;
        }
    }
    if kind == PropKind::Event {
        "Events"
    } else {
        "Misc"
    }
}

/// What the rows of a grid are built with.
pub(crate) struct BuildOptions<'a> {
    pub expanded: &'a HashSet<String>,
    /// The grid writes only through `set_prop` of components (references
    /// resolve by name).
    pub components: bool,
    /// Events instead of properties.
    pub events: bool,
    /// The object shown is the one at this path inside the first object
    /// (`Panels[1]`); the rows' paths start with it.
    pub prefix: &'a str,
}

fn collect(
    obj: &dyn Reflect,
    def: Option<&dyn Reflect>,
    prefix: &str,
    depth: usize,
    o: &BuildOptions,
    out: &mut Vec<GridRow>,
) {
    let mut props = obj.prop_list();
    props.sort_by_key(|p| p.name.to_lowercase());
    for p in props {
        if p.name == "DesignInfo" || (p.kind == PropKind::Event) != o.events {
            continue;
        }
        let (category, description, browsable, default) = meta(obj, p.name, p.kind);
        if !browsable {
            continue;
        }
        let path = if prefix.is_empty() {
            p.name.to_string()
        } else {
            format!("{prefix}.{}", p.name)
        };
        let default_value = default.map(str::to_string).or_else(|| {
            def.and_then(|d| d.get_prop(p.name))
                .filter(|_| !matches!(p.kind, PropKind::Object | PropKind::Collection))
                .map(|v| v.to_text())
        });
        let values: Vec<String> = obj
            .enum_values(p.name)
            .map(|v| v.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default();
        let expandable = matches!(
            p.kind,
            PropKind::Object | PropKind::Collection | PropKind::Set
        );
        let expanded = expandable && o.expanded.contains(&path);
        let read_only = matches!(p.kind, PropKind::Picture | PropKind::Collection)
            || (p.kind == PropKind::Ref && !o.components);
        out.push(GridRow {
            category: category.to_string(),
            description: description.to_string(),
            default_value,
            stored: p.stored,
            expandable,
            expanded,
            values: values.clone(),
            read_only,
            top: depth == 0,
            ..GridRow::blank(path.clone(), p.name, depth, Some(p.kind))
        });
        if !expanded {
            continue;
        }
        match p.kind {
            PropKind::Object => {
                if let Some(sub) = obj.sub_object(p.name) {
                    collect(
                        sub,
                        def.and_then(|d| d.sub_object(p.name)),
                        &path,
                        depth + 1,
                        o,
                        out,
                    );
                }
            }
            PropKind::Collection => {
                let count = match obj.get_prop(p.name) {
                    Some(Value::Items(items)) => items.len(),
                    _ => 0,
                };
                for i in 0..count {
                    let Some(item) = obj.collection_item(p.name, i) else {
                        continue;
                    };
                    let ipath = format!(
                        "{prefix}{}{}[{i}]",
                        if prefix.is_empty() { "" } else { "." },
                        p.name
                    );
                    let open = o.expanded.contains(&ipath);
                    out.push(GridRow {
                        category: category.to_string(),
                        expandable: true,
                        expanded: open,
                        ..GridRow::blank(
                            ipath.clone(),
                            format!("[{i}]"),
                            depth + 1,
                            Some(PropKind::Object),
                        )
                    });
                    if open {
                        collect(item, None, &ipath, depth + 2, o, out);
                    }
                }
            }
            PropKind::Set => {
                for ident in &values {
                    out.push(GridRow {
                        category: category.to_string(),
                        stored: p.stored,
                        member: Some(ident.clone()),
                        ..GridRow::blank(
                            path.clone(),
                            ident.clone(),
                            depth + 1,
                            Some(PropKind::Bool),
                        )
                    });
                }
            }
            _ => {}
        }
    }
}

/// The rows of `objects` (the properties they all have).
pub(crate) fn build(app: &App, objects: &[GridObject], o: &BuildOptions) -> Vec<GridRow> {
    let Some(first) = objects.first() else {
        return Vec::new();
    };
    let def = match first {
        GridObject::Component(id) if o.prefix.is_empty() => app
            .get_dyn(*id)
            .and_then(|c| app.classes.construct(c.class_name())),
        _ => None,
    };
    let mut rows = first
        .with(app, |obj| {
            let mut v = Vec::new();
            let shown = if o.prefix.is_empty() {
                Some(obj)
            } else {
                crate::reflect::resolve_path(obj, o.prefix)
            };
            if let Some(shown) = shown {
                collect(
                    shown,
                    def.as_ref().map(|d| d.as_component() as &dyn Reflect),
                    o.prefix,
                    0,
                    o,
                    &mut v,
                );
            }
            v
        })
        .unwrap_or_default();
    // Several objects: the properties they share (by top-level name and kind).
    for other in objects.iter().skip(1) {
        let shared: HashSet<(String, PropKind)> = other
            .with(app, |obj| {
                obj.prop_list()
                    .into_iter()
                    .map(|p| (p.name.to_ascii_lowercase(), p.kind))
                    .collect()
            })
            .unwrap_or_default();
        let mut keep_top = false;
        rows.retain(|r| {
            if r.depth == 0 {
                keep_top = r
                    .kind
                    .is_some_and(|k| shared.contains(&(r.name.to_ascii_lowercase(), k)))
                    && r.path != "Name";
            }
            keep_top
        });
    }
    // What each row shows, and whether that is its default.
    for r in rows.iter_mut() {
        r.value = common_text(app, objects, r);
        r.is_default = match (&r.default_value, r.kind) {
            (_, Some(PropKind::Event)) => r.value.is_empty(),
            (Some(d), Some(k))
                if r.member.is_none() && !matches!(k, PropKind::Object | PropKind::Collection) =>
            {
                r.value == *d || r.value == d.trim_matches('\'')
            }
            _ => true,
        };
    }
    rows
}

/// `rows` under a heading per category (alphabetical), each property
/// with its sub-rows beneath it; a category in `collapsed` shows only
/// its heading.
pub(crate) fn categorize(rows: Vec<GridRow>, collapsed: &HashSet<String>) -> Vec<GridRow> {
    let mut groups: Vec<(String, Vec<GridRow>)> = Vec::new();
    let mut cur: Option<usize> = None;
    for mut r in rows {
        if r.top {
            cur = Some(match groups.iter().position(|(c, _)| *c == r.category) {
                Some(i) => i,
                None => {
                    groups.push((r.category.clone(), Vec::new()));
                    groups.len() - 1
                }
            });
        }
        r.depth += 1;
        if let Some(i) = cur {
            groups[i].1.push(r);
        }
    }
    groups.sort_by_cached_key(|g| g.0.to_lowercase());
    let mut out = Vec::new();
    for (cat, rows) in groups {
        let open = !collapsed.contains(&cat);
        out.push(GridRow {
            category: cat.clone(),
            expandable: true,
            expanded: open,
            read_only: true,
            ..GridRow::blank(String::new(), cat, 0, None)
        });
        if open {
            out.extend(rows);
        }
    }
    out
}

/// What the grouped view leads with for a class: the properties to set
/// first, the common ones, and a sentence for the first heading.
#[derive(Clone, Debug, Default)]
pub struct GroupPlan {
    /// Names under the "Essentials" heading, in order.
    pub essentials: Vec<String>,
    /// Names under "Common", in order.
    pub common: Vec<String>,
    /// Shown in the description pane for the "Essentials" heading.
    pub intro: String,
    /// Order of the remaining categories (unknown ones last, by name).
    pub category_rank: Option<fn(&str) -> usize>,
}

/// The headings the grouped view opens by default.
pub const FAVORITES: &str = "Favorites";
pub const ESSENTIALS: &str = "Essentials";
pub const COMMON: &str = "Common";

pub(crate) fn default_open(cat: &str) -> bool {
    cat == FAVORITES || cat == ESSENTIALS || cat == COMMON
}

/// `rows` in the grouped arrangement: pinned properties (Favorites), the
/// plan's essentials and common properties, then the other categories
/// with their property count, closed unless toggled.  A closed group
/// contributes only its heading.
pub(crate) fn group(
    rows: Vec<GridRow>,
    plan: &GroupPlan,
    pins: &HashSet<String>,
    toggled: &HashSet<String>,
) -> Vec<GridRow> {
    let mut props: Vec<Vec<GridRow>> = Vec::new();
    for r in rows {
        if r.top {
            props.push(Vec::new());
        }
        if let Some(l) = props.last_mut() {
            l.push(r);
        }
    }
    let mut ess: Vec<(usize, Vec<GridRow>)> = Vec::new();
    let mut fav: Vec<Vec<GridRow>> = Vec::new();
    let mut com: Vec<(usize, Vec<GridRow>)> = Vec::new();
    let mut rest: Vec<(String, Vec<Vec<GridRow>>)> = Vec::new();
    for p in props {
        let name = p[0].name.clone();
        if pins.contains(&name) {
            fav.push(p);
        } else if let Some(i) = plan
            .essentials
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&name))
        {
            ess.push((i, p));
        } else if let Some(i) = plan
            .common
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&name))
        {
            com.push((i, p));
        } else {
            let cat = if p[0].category.is_empty() {
                "Misc".to_string()
            } else {
                p[0].category.clone()
            };
            match rest.iter_mut().find(|(c, _)| *c == cat) {
                Some((_, v)) => v.push(p),
                None => rest.push((cat, vec![p])),
            }
        }
    }
    ess.sort_by_key(|(i, _)| *i);
    com.sort_by_key(|(i, _)| *i);
    let rank = plan.category_rank.unwrap_or(|_| 0);
    rest.sort_by_key(|(c, _)| (rank(c), c.to_ascii_lowercase()));
    let mut out = Vec::new();
    let mut section = |cat: &str, groups: Vec<Vec<GridRow>>| {
        if groups.is_empty() {
            return;
        }
        let open = default_open(cat) ^ toggled.contains(cat);
        let mut h = GridRow {
            category: cat.to_string(),
            expandable: true,
            expanded: open,
            read_only: true,
            value: format!("({})", groups.len()),
            ..GridRow::blank(String::new(), cat, 0, None)
        };
        if cat == ESSENTIALS {
            h.description = plan.intro.clone();
        }
        out.push(h);
        if open {
            out.extend(groups.into_iter().flatten());
        }
    };
    section(FAVORITES, fav);
    section(ESSENTIALS, ess.into_iter().map(|(_, p)| p).collect());
    section(COMMON, com.into_iter().map(|(_, p)| p).collect());
    for (cat, groups) in rest {
        section(&cat, groups);
    }
    out
}

/// A value as the grid shows it.
pub fn value_text(app: &App, kind: PropKind, v: &Value) -> String {
    match (kind, v) {
        (_, Value::Ref(Some(id))) => app
            .get_dyn(*id)
            .map(|c| c.name().to_string())
            .unwrap_or_default(),
        (_, Value::Ref(None)) => String::new(),
        (_, Value::List(l)) => l.join(" | "),
        (PropKind::Collection, Value::Items(items)) => format!("({} items)", items.len()),
        (_, Value::Method(m)) => m.clone().unwrap_or_default(),
        (_, other) => other.to_text(),
    }
}

/// The text of row `r` for one object.
pub(crate) fn row_text(app: &App, obj: &dyn Reflect, r: &GridRow) -> String {
    let Some(kind) = r.kind else {
        return String::new();
    };
    if let Some(m) = &r.member {
        let on = matches!(obj.get_path(&r.path), Some(Value::Set(v)) if v.iter().any(|x| x.eq_ignore_ascii_case(m)));
        return if on { "True".into() } else { "False".into() };
    }
    match kind {
        PropKind::Object if r.name.starts_with('[') => {
            // A collection item: its display name, else its first text.
            let item = crate::reflect::resolve_path(obj, &r.path);
            let text = item.and_then(|i| {
                ["DisplayName", "Caption", "Text", "Name", "Title"]
                    .iter()
                    .find_map(|n| {
                        i.get_prop(n)
                            .and_then(|v| v.as_str().map(str::to_string))
                            .filter(|s| !s.is_empty())
                    })
            });
            text.unwrap_or_else(|| "(item)".into())
        }
        PropKind::Object => {
            if r.is_font()
                && let Some(f) = crate::reflect::resolve_path(obj, &r.path)
            {
                let name = f.get_prop("Name").map(|v| v.to_text()).unwrap_or_default();
                let size = f.get_prop("Size").and_then(|v| v.as_int()).unwrap_or(0);
                return if size > 0 {
                    format!("{name}, {size}pt")
                } else {
                    name
                };
            }
            format!("({})", r.name)
        }
        PropKind::Collection => match obj.get_path(&r.path) {
            Some(Value::Items(items)) => format!("({} items)", items.len()),
            _ => "(collection)".into(),
        },
        PropKind::Picture => match obj.get_path(&r.path) {
            Some(Value::Picture(Some(img))) => format!("({}x{})", img.width, img.height),
            _ => "(None)".into(),
        },
        _ => obj
            .get_path(&r.path)
            .map(|v| value_text(app, kind, &v))
            .unwrap_or_default(),
    }
}

/// The text of row `r`: the objects' common value, or empty where they
/// differ.
pub(crate) fn common_text(app: &App, objects: &[GridObject], r: &GridRow) -> String {
    let mut out: Option<String> = None;
    for o in objects {
        let Some(t) = o.with(app, |obj| row_text(app, obj, r)) else {
            continue;
        };
        match &out {
            None => out = Some(t),
            Some(prev) if *prev != t => return String::new(),
            Some(_) => {}
        }
    }
    out.unwrap_or_default()
}

/// Parses text typed for a property of `kind`.  A reference names a
/// component owned by `root`.
pub fn parse_value(
    app: &App,
    root: Option<ComponentId>,
    kind: PropKind,
    text: &str,
) -> Result<Value, String> {
    let t = text.trim();
    Ok(match kind {
        PropKind::Bool => match t.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Value::Bool(true),
            "false" | "0" | "no" | "" => Value::Bool(false),
            _ => return Err(format!("'{t}' is not a boolean")),
        },
        PropKind::Int => Value::Int(
            t.parse::<i64>()
                .map_err(|_| format!("'{t}' is not an integer"))?,
        ),
        PropKind::Float => Value::Float(
            t.parse::<f64>()
                .map_err(|_| format!("'{t}' is not a number"))?,
        ),
        PropKind::Str | PropKind::ShortCut => Value::Str(text.to_string()),
        PropKind::Ident => Value::Ident(t.to_string()),
        PropKind::Set => Value::Set(
            t.trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        ),
        PropKind::Color => {
            Value::Color(Color::from_rfm(t).ok_or_else(|| format!("'{t}' is not a color"))?)
        }
        PropKind::Ref => {
            if t.is_empty() || t.eq_ignore_ascii_case("nil") {
                Value::Ref(None)
            } else {
                let root = root.ok_or("no form to find the component in")?;
                let id = app
                    .find_component(root, t)
                    .or_else(|| {
                        app.get_dyn(root)
                            .filter(|c| c.name().eq_ignore_ascii_case(t))
                            .map(|_| root)
                    })
                    .ok_or_else(|| format!("no component named '{t}'"))?;
                Value::Ref(Some(id))
            }
        }
        PropKind::Strings => Value::List(if t.is_empty() {
            Vec::new()
        } else {
            text.split(['|', '\n'])
                .map(|s| s.trim().to_string())
                .collect()
        }),
        PropKind::Picture | PropKind::Object | PropKind::Collection | PropKind::Event => {
            return Err("this property cannot be typed in".into());
        }
    })
}

/// Whether the objects are components (writes mark them for repaint).
pub(crate) fn any_component(objects: &[GridObject]) -> bool {
    objects.iter().any(GridObject::is_component)
}
