//! The object inspector model: property rows as text, and text-to-property
//! conversion, both over [`ccl::reflect::Reflect`].
//!
//! Delphi's inspector is driven by property editors registered per type.
//! Here every property kind has one textual form (the one used in `.rfm`
//! files) so the model is small and the same rows can be shown in a grid, a
//! list box, or printed on a terminal.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::reflect::{PropKind, Reflect, Value};

/// One line of the inspector.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorRow {
    /// Dotted path (`Font.Size`).
    pub name: String,
    pub kind: PropKind,
    pub value: String,
}

/// A line of the structure (component tree) view.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub depth: usize,
    pub id: ComponentId,
    pub name: String,
    pub class: String,
}

thread_local! {
    /// The top-level component whose properties are being read (a form or
    /// data module): a reference into another one shows as `Module.Name`.
    static INSPECTING: std::cell::Cell<Option<ComponentId>> = const { std::cell::Cell::new(None) };
}

/// The top-level component that owns `id` (itself when it has no owner).
pub fn top_of(app: &App, id: ComponentId) -> ComponentId {
    let mut cur = id;
    while let Some(o) = app.get_dyn(cur).and_then(|c| c.base().owner()) {
        cur = o;
    }
    cur
}

/// Reads the properties of `id`'s component with references into other
/// forms or data modules written `Module.Name`.
pub fn reading<R>(app: &App, id: ComponentId, f: impl FnOnce() -> R) -> R {
    let prev = INSPECTING.with(|c| c.replace(Some(top_of(app, id))));
    let r = f();
    INSPECTING.with(|c| c.set(prev));
    r
}

pub fn value_text(app: &App, v: &Value) -> String {
    match v {
        Value::Ref(Some(id)) => {
            let name = app
                .get_dyn(*id)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            match INSPECTING.with(|c| c.get()) {
                Some(top)
                    if !name.is_empty() && top_of(app, *id) != top && top_of(app, *id) != *id =>
                {
                    app.get_dyn(top_of(app, *id))
                        .map(|o| format!("{}.{name}", o.name()))
                        .unwrap_or(name)
                }
                _ => name,
            }
        }
        Value::Ref(None) => String::new(),
        Value::List(l) => l.join(" | "),
        Value::Method(m) => m.clone().unwrap_or_default(),
        other => other.to_text(),
    }
}

fn collect(app: &App, obj: &dyn Reflect, prefix: &str, events: bool, out: &mut Vec<InspectorRow>) {
    let mut props = obj.prop_list();
    props.sort_by_key(|p| p.name.to_lowercase());
    for p in props {
        if p.name == "DesignInfo" {
            continue;
        }
        let full = if prefix.is_empty() {
            p.name.to_string()
        } else {
            format!("{prefix}.{}", p.name)
        };
        match p.kind {
            PropKind::Object => {
                if let Some(sub) = obj.sub_object(p.name) {
                    collect(app, sub, &full, events, out);
                }
            }
            PropKind::Event if events => {
                let v = obj.get_prop(p.name).unwrap_or(Value::Method(None));
                out.push(InspectorRow {
                    name: full,
                    kind: p.kind,
                    value: value_text(app, &v),
                });
            }
            PropKind::Event => {}
            _ if !events => {
                let Some(v) = obj.get_prop(p.name) else {
                    continue;
                };
                out.push(InspectorRow {
                    name: full,
                    kind: p.kind,
                    value: value_text(app, &v),
                });
            }
            _ => {}
        }
    }
}

/// Property rows (or event rows when `events`) of a component.  `Name`
/// comes first, the rest alphabetically with sub-objects flattened.
pub fn rows(app: &App, id: ComponentId, events: bool) -> Vec<InspectorRow> {
    let Some(c) = app.get_dyn(id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    reading(app, id, || {
        collect(app, c.as_component() as &dyn Reflect, "", events, &mut out)
    });
    if let Some(i) = out.iter().position(|r| r.name == "Name") {
        let name = out.remove(i);
        out.insert(0, name);
    }
    out
}

/// Parses a textual value for a property of `kind`.  References are
/// resolved by component name under `root`.
pub fn parse(app: &App, root: ComponentId, kind: PropKind, text: &str) -> Result<Value, String> {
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
        PropKind::Str => Value::Str(text.to_string()),
        PropKind::Ident => Value::Ident(t.to_string()),
        PropKind::Set => {
            let inner = t.trim_start_matches('[').trim_end_matches(']');
            Value::Set(
                inner
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            )
        }
        PropKind::Color => Value::Color(
            ccl::types::Color::from_rfm(t).ok_or_else(|| format!("'{t}' is not a color"))?,
        ),
        PropKind::ShortCut => Value::Str(t.to_string()),
        PropKind::Ref => {
            if t.is_empty() || t.eq_ignore_ascii_case("nil") {
                Value::Ref(None)
            } else {
                Value::Ref(Some(
                    resolve_ref(app, root, t).ok_or_else(|| format!("no component named '{t}'"))?,
                ))
            }
        }
        PropKind::Strings => Value::List(if t.is_empty() {
            Vec::new()
        } else {
            text.split(['|', '\n'])
                .map(|s| s.trim().to_string())
                .collect()
        }),
        PropKind::Event if !t.is_empty() && !ccl::component::is_valid_ident(t) => {
            return Err(format!("'{t}' is not a valid handler name"));
        }
        PropKind::Event => Value::Method(if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }),
        PropKind::Object | PropKind::Collection => {
            return Err("this property is edited through its sub-properties".into());
        }
        PropKind::Picture
            if t.is_empty()
                || t.eq_ignore_ascii_case("(None)")
                || t.eq_ignore_ascii_case("nil") =>
        {
            Value::Picture(None)
        }
        PropKind::Picture => {
            return Err("a picture is loaded with the Picture Editor (click ...)".into());
        }
    })
}

/// The component a reference names, seen from `root`: one of `root`'s, `root`
/// itself, or another form's or data module's (`ShopData.CustomersSource`,
/// a top-level component loaded beside the designed form).
pub fn resolve_ref(app: &App, root: ComponentId, name: &str) -> Option<ComponentId> {
    let name = name.trim();
    if let Some(id) = app.find_component(root, name).or_else(|| {
        app.get_dyn(root)
            .filter(|c| c.name().eq_ignore_ascii_case(name))
            .map(|_| root)
    }) {
        return Some(id);
    }
    let (form, comp) = name.split_once('.')?;
    let owner = app
        .registry
        .iter()
        .find(|(id, c)| {
            *id != root && c.base().owner().is_none() && c.name().eq_ignore_ascii_case(form.trim())
        })
        .map(|(id, _)| id)?;
    app.find_component(owner, comp.trim())
}

/// How `root`'s references write component `id`: its name, or
/// `Module.Name` for another top-level component's (a data module's).
pub fn ref_name(app: &App, root: ComponentId, id: ComponentId) -> String {
    let Some(c) = app.get_dyn(id) else {
        return String::new();
    };
    match c.base().owner() {
        Some(o) if o != root => match app.get_dyn(o) {
            Some(oc) if oc.base().owner().is_none() => format!("{}.{}", oc.name(), c.name()),
            _ => c.name().to_string(),
        },
        _ => c.name().to_string(),
    }
}

/// The kind of a (possibly dotted) property of `id`.
pub fn kind_of(app: &App, id: ComponentId, path: &str) -> Option<PropKind> {
    let c = app.get_dyn(id)?;
    let (head, leaf) = path.rsplit_once('.').unwrap_or(("", path));
    ccl::reflect::resolve_path(c.as_component() as &dyn Reflect, head)
        .and_then(|r| r.prop_info(leaf))
        .map(|i| i.kind)
}

/// Words the `.rfm` format and the designer's text handling treat specially.
const RESERVED_FORM_WORDS: [&str; 8] = [
    "end",
    "object",
    "inherited",
    "inline",
    "item",
    "nil",
    "true",
    "false",
];

/// DESIGN-12: the one name check for every way of renaming a component.
pub fn check_component_name(
    app: &App,
    root: ComponentId,
    id: ComponentId,
    name: &str,
) -> Result<(), String> {
    if !ccl::component::is_valid_ident(name) {
        return Err(format!("'{name}' is not a valid identifier"));
    }
    if RESERVED_FORM_WORDS
        .iter()
        .any(|w| w.eq_ignore_ascii_case(name))
    {
        return Err(format!("'{name}' is a reserved word of form files"));
    }
    let root_clash = id != root
        && app
            .get_dyn(root)
            .is_some_and(|c| c.name().eq_ignore_ascii_case(name));
    if root_clash || app.find_component(root, name).is_some_and(|x| x != id) {
        return Err(format!("a component named '{name}' already exists"));
    }
    Ok(())
}

/// Applies `text` to property `path` of `id`.  Handles `Name` validation,
/// reference resolution, event binding through the method table and
/// `Action` linking.
pub fn apply(
    app: &mut App,
    root: ComponentId,
    id: ComponentId,
    path: &str,
    text: &str,
) -> Result<(), String> {
    let kind = kind_of(app, id, path).ok_or_else(|| format!("unknown property '{path}'"))?;
    if path.eq_ignore_ascii_case("Name") {
        check_component_name(app, root, id, text.trim())?;
    }
    let value = parse(app, root, kind, text)?;
    if kind == PropKind::Ref && path.eq_ignore_ascii_case("Action") {
        app.set_action(id, value.as_ref().flatten());
        return Ok(());
    }
    if kind == PropKind::Event {
        let name = value.as_method().flatten();
        let c = app.get_dyn_mut(id).ok_or("component vanished")?;
        c.set_path(path, Value::Method(name.clone()))
            .map_err(|e| e.to_string())?;
        if let Some(n) = name
            && let Some(h) = app.methods.handler(&n)
        {
            let c = app.get_dyn_mut(id).ok_or("component vanished")?;
            c.bind_event(path, h).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let c = app.get_dyn_mut(id).ok_or("component vanished")?;
    c.set_path(path, value).map_err(|e| e.to_string())?;
    if let Some(ctl) = c.as_control_mut() {
        ctl.ctl_mut().mark_dirty(ccl::controls::Dirty::ALL);
    }
    Ok(())
}

/// The structure view: the root, its controls (depth first), then the
/// non-visual components, nested under their parent component.
pub fn tree(app: &App, root: ComponentId) -> Vec<TreeRow> {
    let mut out = Vec::new();
    fn row(app: &App, id: ComponentId, depth: usize) -> Option<TreeRow> {
        let c = app.get_dyn(id)?;
        Some(TreeRow {
            depth,
            id,
            name: c.name().to_string(),
            class: c.class_name().to_string(),
        })
    }
    fn controls(
        app: &App,
        root: ComponentId,
        id: ComponentId,
        depth: usize,
        out: &mut Vec<TreeRow>,
    ) {
        if let Some(c) = app.control(id) {
            for ch in c.ctl().children() {
                if app.get_dyn(*ch).is_some_and(|x| x.owner() == Some(root)) {
                    if let Some(r) = row(app, *ch, depth) {
                        out.push(r);
                    }
                    controls(app, root, *ch, depth + 1, out);
                }
            }
        }
    }
    fn non_visual(
        app: &App,
        root: ComponentId,
        parent: Option<ComponentId>,
        depth: usize,
        out: &mut Vec<TreeRow>,
    ) {
        for id in app.registry.owned_by(root) {
            let Some(c) = app.get_dyn(id) else { continue };
            if c.as_control().is_some()
                || c.parent_component() != parent
                || super::bindings::is_binding_class(c.class_name())
            {
                continue;
            }
            if let Some(r) = row(app, id, depth) {
                out.push(r);
            }
            non_visual(app, root, Some(id), depth + 1, out);
        }
    }
    if let Some(r) = row(app, root, 0) {
        out.push(r);
    }
    controls(app, root, root, 1, &mut out);
    non_visual(app, root, None, 1, &mut out);
    // The bindings, under a "Bindings" node (it stands for the form).
    let bindings = super::bindings::form_bindings(app, root);
    if !bindings.is_empty() {
        out.push(TreeRow {
            depth: 1,
            id: root,
            name: BINDINGS_NODE.to_string(),
            class: String::new(),
        });
        out.extend(bindings.into_iter().filter_map(|b| row(app, b, 2)));
    }
    // The data modules the form uses, under a "Uses" node.
    let used = super::uses::design_uses(app, root);
    if !used.is_empty() {
        let loaded: Vec<String> = super::livedata::module_copies()
            .into_iter()
            .map(|c| c.0)
            .collect();
        out.push(TreeRow {
            depth: 1,
            id: root,
            name: USES_NODE.to_string(),
            class: USES_CLASS.to_string(),
        });
        for m in used {
            let class = if loaded.iter().any(|l| l.eq_ignore_ascii_case(&m)) {
                USED_CLASS
            } else {
                MISSING_CLASS
            };
            out.push(TreeRow {
                depth: 2,
                id: root,
                name: m,
                class: class.to_string(),
            });
        }
    }
    out
}

/// The Structure view's node for the data modules a form uses, and its rows.
pub const USES_NODE: &str = "Uses";
const USES_CLASS: &str = "\u{1}uses";
const USED_CLASS: &str = "\u{1}used";
const MISSING_CLASS: &str = "\u{1}missing";

/// Whether `r` belongs to the "Uses" node of the Structure view.
pub fn is_uses_row(r: &TreeRow) -> bool {
    r.class.starts_with('\u{1}')
}

/// The text of a "Uses" row (`None`: another row).
pub fn uses_label(r: &TreeRow) -> Option<String> {
    match r.class.as_str() {
        USES_CLASS => Some(r.name.clone()),
        USED_CLASS => Some(r.name.clone()),
        MISSING_CLASS => Some(format!("{} (missing from the project)", r.name)),
        _ => None,
    }
}

/// The name of the Structure view's node that holds the bindings.
pub const BINDINGS_NODE: &str = "Bindings";

/// Whether `r` is the "Bindings" node of the Structure view.
pub fn is_group_row(r: &TreeRow) -> bool {
    r.class.is_empty() && r.name == BINDINGS_NODE
}

/// A plain-text rendering of the inspector (for terminals and tests).
pub fn print_rows(rows: &[InspectorRow]) -> String {
    let width = rows.iter().map(|r| r.name.len()).max().unwrap_or(8);
    rows.iter()
        .map(|r| format!("{:<width$}  {}", r.name, r.value, width = width))
        .collect::<Vec<_>>()
        .join("\n")
}
