//! The component reference, from CCL's reflection: every class the
//! IDE's palette offers is constructed, and its published properties,
//! events, enumeration values and defaults are read from the instance.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use ccl::component::ClassRegistry;
use ccl::reflect::{PropKind, Reflect, Value};

use crate::srcdocs::SrcDocs;

#[derive(Clone, Debug)]
pub struct PropDoc {
    /// `Caption`, or `Font.Style` for a nested property.
    pub path: String,
    pub kind: PropKind,
    pub default: String,
    pub values: Vec<String>,
    pub description: String,
    /// Nested properties are indented.
    pub depth: usize,
    /// The class that introduces it (`Control`, `Edit`...) when this class only inherits it;
    /// `None` when the class introduces it itself.
    pub from: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EventDoc {
    pub name: String,
    /// `()`, `KeyArgs`, `ccl::grids::SelectCellArgs`...
    pub args: String,
    pub paint: bool,
    pub description: String,
    /// As `PropDoc::from`.
    pub from: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ClassDoc {
    pub name: String,
    pub category: String,
    pub type_path: String,
    pub purpose: String,
    pub notes: String,
    pub feature: Option<String>,
    pub is_control: bool,
    pub props: Vec<PropDoc>,
    pub events: Vec<EventDoc>,
    pub icon_png: Vec<u8>,
    /// The class whose members this one extends (a family such as `SQLiteQuery` -> `SQLiteTable`),
    /// found from the members the two share; the bases `Control` and `Component` come after it.
    pub parent: Option<String>,
    /// The curated guidance (`docs/src/component-guides/*.toml`), if any.
    pub guide: Option<Guide>,
}

/// Hand-written guidance for one component.
#[derive(Clone, Debug, Default)]
pub struct Guide {
    /// When to use it (Markdown; `Class` in backticks links to the class).
    pub use_when: String,
    /// When not to, and what to use instead.
    pub avoid: String,
    /// The members to start with (names; described from the class's own data).
    pub start: Vec<String>,
    /// The events that matter.
    pub events: Vec<String>,
    /// A short typical-usage note.
    pub usage: String,
}

/// A base class whose members the classes below it inherit: described once, here.
#[derive(Clone, Debug)]
pub struct BaseDoc {
    pub name: String,
    pub parent: Option<String>,
    pub intro: String,
    pub props: Vec<PropDoc>,
    pub events: Vec<EventDoc>,
    /// How many classes inherit from it.
    pub heirs: usize,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub name: String,
    pub slug: String,
    pub classes: Vec<String>,
}

pub struct Model {
    pub categories: Vec<Category>,
    pub classes: BTreeMap<String, ClassDoc>,
    /// Properties and events with no description but their kind's:
    /// name -> the types that have them (for docs/src/properties.toml).
    pub fallbacks: BTreeMap<String, Vec<String>>,
    /// Classes with no one-line purpose (for docs/src/components.toml).
    pub no_purpose: Vec<String>,
    /// `Component` and `Control`: the members every component / control has.
    pub bases: Vec<BaseDoc>,
}

/// The palette pages, read from the IDE's `standard_categories` (so the
/// reference follows the palette without linking the IDE).
pub fn palette_categories(palette_rs: &str) -> Vec<(String, Vec<String>)> {
    let Some(start) = palette_rs.find("fn standard_categories") else {
        return Vec::new();
    };
    let body = &palette_rs[start..];
    // The function ends where `pages` is returned, written `pages.into_iter()` or (rustfmt) `pages\n.into_iter()`.
    let end = ["pages.into_iter()", "pages\n"]
        .iter()
        .filter_map(|m| body.find(m))
        .min()
        .unwrap_or(body.len());
    let body = &body[..end];
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut i = 0;
    let bytes = body.as_bytes();
    let mut expect_name = false;
    while i < bytes.len() {
        if body[i..].starts_with("cat(") {
            expect_name = true;
            i += 4;
            continue;
        }
        if bytes[i] == b'/' && body[i..].starts_with("//") {
            // A comment: skip to the end of the line.
            i = body[i..].find('\n').map_or(bytes.len(), |n| i + n);
            continue;
        }
        if bytes[i] == b'"' {
            let close = body[i + 1..].find('"').map_or(bytes.len(), |n| i + 1 + n);
            let s = body[i + 1..close].to_string();
            if expect_name {
                out.push((s, Vec::new()));
                expect_name = false;
            } else if let Some(last) = out.last_mut()
                && !s.is_empty()
            {
                last.1.push(s);
            }
            i = close + 1;
            continue;
        }
        i += 1;
    }
    out.retain(|(_, c)| !c.is_empty());
    out
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// A tiny reader for `Name = "text"` lines (`#` comments).
pub fn read_pairs(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(v);
            map.insert(
                k.trim().trim_matches('"').to_string(),
                v.replace("\\\"", "\""),
            );
        }
    }
    map
}

fn kind_description(kind: PropKind, values: &[String]) -> String {
    // The Object Inspector's own help texts (crates/forge-core/src/designer/propgrid.rs,
    // `describe`), for properties CCL does not describe itself.
    let list = |v: &[String]| {
        let shown: Vec<&str> = v.iter().take(8).map(|s| s.as_str()).collect();
        format!(
            "{}{}",
            shown.join(", "),
            if v.len() > 8 { ", ..." } else { "" }
        )
    };
    match kind {
        PropKind::Bool => "True or False.".into(),
        PropKind::Int => "Integer.".into(),
        PropKind::Float => "Number.".into(),
        PropKind::Str => "Text.".into(),
        PropKind::Ident => format!("One of: {}.", list(values)),
        PropKind::Set => format!("A set of: {}.", list(values)),
        PropKind::Color => "Color: a name (clRed, clBtnFace) or $BBGGRR; the inspector's ... opens the color dialog.".into(),
        PropKind::ShortCut => "Keyboard shortcut, e.g. Ctrl+S.".into(),
        PropKind::Ref => "Reference to another component on the form.".into(),
        PropKind::Strings => "List of lines; the inspector's ... opens the String List Editor.".into(),
        PropKind::Object => "Nested properties (expand with + in the inspector).".into(),
        PropKind::Collection => "Collection of items; the inspector's ... opens the Collection Editor.".into(),
        PropKind::Event => "Event handler. Double-click it in the inspector to create one.".into(),
        PropKind::Picture => "Picture (PNG, BMP, ICO), stored in the form; the inspector's ... opens the Picture Editor.".into(),
    }
}

pub fn kind_name(kind: PropKind) -> &'static str {
    match kind {
        PropKind::Bool => "Boolean",
        PropKind::Int => "Integer",
        PropKind::Float => "Number",
        PropKind::Str => "Text",
        PropKind::Ident => "Enumeration",
        PropKind::Set => "Set",
        PropKind::Color => "Color",
        PropKind::ShortCut => "Shortcut",
        PropKind::Ref => "Component",
        PropKind::Strings => "String list",
        PropKind::Object => "Object",
        PropKind::Collection => "Collection",
        PropKind::Event => "Event",
        PropKind::Picture => "Picture",
    }
}

fn default_text(v: Option<Value>, kind: PropKind) -> String {
    let Some(v) = v else { return String::new() };
    match (&v, kind) {
        (_, PropKind::Object) => String::new(),
        (Value::Str(s), _) => format!("'{}'", s.replace('\'', "''")),
        (Value::List(l), _) if l.is_empty() => "(empty)".into(),
        (Value::List(l), _) => format!("({} lines)", l.len()),
        (Value::Items(i), _) if i.is_empty() => "(empty)".into(),
        (Value::Ref(None) | Value::Nil, PropKind::Ref) => "(none)".into(),
        (Value::Nil, _) => String::new(),
        (Value::Method(None), _) => String::new(),
        _ => v.to_text(),
    }
}

/// The type names to look a property's description up under, most
/// specific first.
const BASES: &[&str] = &[
    "ControlBase",
    "FormBase",
    "ComponentBase",
    "Control",
    "Component",
    "DataSetCore",
    "ListItems",
];

struct Ctx<'a> {
    src: &'a SrcDocs,
    common: &'a HashMap<String, String>,
    /// Properties described by their kind only: name -> classes.
    fallbacks: std::cell::RefCell<BTreeMap<String, Vec<String>>>,
}

impl Ctx<'_> {
    fn describe(&self, ty: &str, path: &str, kind: PropKind, values: &[String]) -> String {
        let last = path.rsplit('.').next().unwrap_or(path);
        // A nested property (`Font.Style`) is described by its full path
        // only: its last name means something else on the class.
        let nested = path.contains('.');
        if nested {
            let generic = path
                .split('.')
                .map(|s| s.trim_end_matches(|c: char| c.is_ascii_digit()))
                .collect::<Vec<_>>()
                .join(".");
            // AnchorSideLeft.Control -> AnchorSide*.Control.
            let starred = match path.split_once('.') {
                Some((head, tail)) if head.starts_with("AnchorSide") => {
                    format!("AnchorSide*.{tail}")
                }
                _ => String::new(),
            };
            if let Some(d) = self
                .common
                .get(path)
                .or_else(|| self.common.get(&generic))
                .or_else(|| self.common.get(&starred))
            {
                return d.clone();
            }
        } else {
            if let Some(d) = self.src.prop(ty, last) {
                return d.to_string();
            }
            if let Some(d) = self.common.get(path) {
                return d.clone();
            }
            for b in BASES {
                if let Some(d) = self.src.prop(b, last) {
                    return d.to_string();
                }
            }
        }
        self.fallbacks
            .borrow_mut()
            .entry(path.to_string())
            .or_default()
            .push(ty.to_string());
        kind_description(kind, values)
    }

    fn walk(
        &self,
        ty: &str,
        obj: &dyn Reflect,
        prefix: &str,
        depth: usize,
        props: &mut Vec<PropDoc>,
        events: &mut Vec<EventDoc>,
    ) {
        let mut seen = std::collections::HashSet::new();
        for p in obj.prop_list() {
            if !seen.insert(p.name) {
                continue;
            }
            let path = if prefix.is_empty() {
                p.name.to_string()
            } else {
                format!("{prefix}.{}", p.name)
            };
            if p.kind == PropKind::Event {
                let description = self.describe(ty, &path, p.kind, &[]);
                events.push(EventDoc {
                    name: path,
                    args: "()".to_string(),
                    paint: false,
                    description,
                    from: None,
                });
                continue;
            }
            let values: Vec<String> = obj
                .enum_values(p.name)
                .map(|v| v.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default();
            let default = default_text(obj.get_prop(p.name), p.kind);
            let description = self.describe(ty, &path, p.kind, &values);
            props.push(PropDoc {
                path: path.clone(),
                kind: p.kind,
                default,
                values,
                description,
                depth,
                from: None,
            });
            if p.kind == PropKind::Object
                && depth < 2
                && let Some(sub) = obj.sub_object(p.name)
            {
                self.walk(ty, sub, &path, depth + 1, props, events);
            }
        }
    }
}

pub fn collect(repo: &Path) -> Result<Model, String> {
    let palette_rs =
        std::fs::read_to_string(repo.join("crates/forge-core/src/designer/palette.rs"))
            .map_err(|e| format!("palette.rs: {e}"))?;
    let mut pages = palette_categories(&palette_rs);
    if pages.is_empty() {
        return Err("no palette pages found in crates/forge-core/src/designer/palette.rs".into());
    }
    pages.push((
        "Charts".to_string(),
        vec!["Chart".to_string(), "ChartToolset".to_string()],
    ));
    let mut src = SrcDocs::scan(&repo.join("crates/ccl/src"));
    // The Charts package, a default package of the IDE: its classes are documented with the rest.
    src.merge(SrcDocs::scan(&repo.join("packages/charts/src")));
    let docs = repo.join("docs/src");
    let purposes =
        read_pairs(&std::fs::read_to_string(docs.join("components.toml")).unwrap_or_default());
    let common =
        read_pairs(&std::fs::read_to_string(docs.join("properties.toml")).unwrap_or_default());
    let guides = read_guides(&docs.join("component-guides"));
    let ctx = Ctx {
        src: &src,
        common: &common,
        fallbacks: Default::default(),
    };

    let mut classes = ClassRegistry::new();
    ccl::register_standard_classes(&mut classes);
    ccl_charts::register_classes(&mut classes);
    let registered: Vec<String> = classes.names().to_vec();

    let mut categories: Vec<Category> = Vec::new();
    let mut placed = std::collections::HashSet::new();
    for (name, list) in &pages {
        let list: Vec<String> = list
            .iter()
            .filter(|c| classes.contains(c))
            .cloned()
            .collect();
        for c in &list {
            placed.insert(c.to_ascii_lowercase());
        }
        if !list.is_empty() {
            categories.push(Category {
                slug: slug(name),
                name: name.clone(),
                classes: list,
            });
        }
    }
    // Registered classes the palette does not show (Form, MenuItem,
    // TabSheet's relatives...): items made by their parents' editors.
    let mut other: Vec<String> = registered
        .iter()
        .filter(|c| !placed.contains(&c.to_ascii_lowercase()))
        .cloned()
        .collect();
    other.sort();
    if !other.is_empty() {
        categories.push(Category {
            name: "Other Classes".into(),
            slug: "other-classes".into(),
            classes: other,
        });
    }

    let mut out = BTreeMap::new();
    for cat in &categories {
        for name in &cat.classes {
            let built =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| classes.construct(name)));
            let Ok(Some(mut comp)) = built else {
                eprintln!("warning: {name} could not be constructed");
                continue;
            };
            let type_path = classes.type_path(name).unwrap_or("").to_string();
            let ty = type_path.rsplit("::").next().unwrap_or(name).to_string();
            let mut props = Vec::new();
            let mut events = Vec::new();
            let is_control = comp.as_control().is_some();
            ctx.walk(&ty, comp.as_ref(), "", 0, &mut props, &mut events);
            // The handler argument types: a trial handler of each known
            // type is bound (the check the `.rfm` loader makes).
            for e in events.iter_mut().filter(|e| !e.name.contains('.')) {
                if let Some(t) = ccl::event::args_type_of(comp.as_mut(), &e.name) {
                    e.args = t.to_string();
                    e.paint = ccl::event::is_paint_args(t);
                }
            }
            let notes = src
                .struct_doc(&ty, &type_path)
                .map(|s| strip_name_prefix(s, name))
                .unwrap_or_default();
            let purpose = purposes
                .get(name)
                .cloned()
                .unwrap_or_else(|| first_sentence(&notes));
            let module = type_path.split("::").nth(1).unwrap_or("").to_string();
            let feature = src.module_features.get(&module).cloned();
            let icon_png = ccl::glyphs::class_glyph(name).save_png();
            out.insert(
                name.clone(),
                ClassDoc {
                    name: name.clone(),
                    category: cat.name.clone(),
                    type_path,
                    purpose,
                    notes,
                    feature,
                    is_control,
                    props,
                    events,
                    icon_png,
                    parent: None,
                    guide: guides.get(name).cloned(),
                },
            );
        }
    }
    let no_purpose = out
        .values()
        .filter(|c| !purposes.contains_key(&c.name))
        .map(|c| c.name.clone())
        .collect();
    let order: Vec<String> = categories
        .iter()
        .flat_map(|c| c.classes.iter().cloned())
        .collect();
    let bases = crate::inherit::analyze(&mut out, &order);
    Ok(Model {
        categories,
        classes: out,
        fallbacks: ctx.fallbacks.into_inner(),
        no_purpose,
        bases,
    })
}

/// "`Button`.  Native on Win32..." -> "Native on Win32..."; also
/// "`NumberBox` (VCL `TNumberBox`): an integer..." -> "An integer...".
/// Rustdoc's intra-doc links (`` [`TabSheet`] ``) become plain code.
fn strip_name_prefix(doc: &str, name: &str) -> String {
    let mut d = doc.trim().to_string();
    for alias in [name.to_string(), format!("T{name}")] {
        let pre = format!("`{alias}`");
        if let Some(rest) = d.strip_prefix(&pre) {
            let mut rest = rest.trim_start();
            if rest.starts_with('(')
                && let Some(close) = rest.find(')')
            {
                rest = rest[close + 1..].trim_start();
            }
            if let Some(r) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('.')) {
                d = r.trim().to_string();
                break;
            }
        }
    }
    let mut out = String::with_capacity(d.len());
    let mut chars = d.chars().peekable();
    let mut in_link = false;
    while let Some(c) = chars.next() {
        if c == '[' && chars.peek() == Some(&'`') {
            in_link = true;
            continue;
        }
        if c == ']' && in_link {
            in_link = false;
            // A link target in parentheses goes too.
            if chars.peek() == Some(&'(') {
                for n in chars.by_ref() {
                    if n == ')' {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    let mut c = out.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn first_sentence(s: &str) -> String {
    let para = s.split("\n\n").next().unwrap_or("").trim();
    match para.find(". ") {
        Some(i) => para[..=i].to_string(),
        None => para.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_palette_pages() {
        let src = r#"pub fn standard_categories() -> Vec<PaletteCategory> {
            let pages = vec![
                cat("Standard", &["MainMenu", "Button"]),
                cat("Common Controls",
                    // CodeEdit only exists with `code-editor`.
                    &["CodeEdit", ""]),
                cat("Data Access", &data_classes(&["DataSource"])),
            ];
            pages.into_iter().filter(|c| !c.classes.is_empty()).collect()
        }"#;
        let p = palette_categories(src);
        assert_eq!(p.len(), 3);
        assert_eq!(
            p[0],
            (
                "Standard".to_string(),
                vec!["MainMenu".to_string(), "Button".to_string()]
            )
        );
        assert_eq!(p[1].1, vec!["CodeEdit".to_string()]);
        assert_eq!(p[2].1, vec!["DataSource".to_string()]);
    }

    #[test]
    fn stops_reading_at_the_formatted_return_and_ignores_later_strings() {
        let src = "fn standard_categories() -> Vec<PaletteCategory> {\n    let pages = vec![\n        cat(\"Standard\", &[\"Button\"]),\n    ];\n    pages\n        .into_iter()\n        .collect()\n}\n\nfn tests() { p.set_filter(\"button\"); }";
        let p = palette_categories(src);
        assert_eq!(
            p,
            vec![("Standard".to_string(), vec!["Button".to_string()])]
        );
    }

    #[test]
    fn strips_the_class_name_and_links() {
        assert_eq!(
            strip_name_prefix("`NumberBox` (VCL `TNumberBox`): an integer.", "NumberBox"),
            "An integer."
        );
        assert_eq!(
            strip_name_prefix("`TabSheet`: one page of a [`PageControl`].", "TabSheet"),
            "One page of a `PageControl`."
        );
        assert_eq!(
            strip_name_prefix("`Panel`.  See [`crate::x`](y).", "Panel"),
            "See `crate::x`."
        );
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Data Access"), "data-access");
        assert_eq!(slug("Menus, toolbars & actions"), "menus-toolbars-actions");
    }
}

/// The curated guidance: every `*.toml` of `docs/src/component-guides/`, sections
/// `[Class]` with `use`, `avoid`, `start`, `events` (comma-separated member names) and `usage`.
/// A value is a quoted string that may continue over several lines.
pub fn read_guides(dir: &Path) -> HashMap<String, Guide> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out = HashMap::new();
    for f in files {
        parse_guides(&std::fs::read_to_string(&f).unwrap_or_default(), &mut out);
    }
    out
}

pub fn parse_guides(text: &str, out: &mut HashMap<String, Guide>) {
    let mut cur: Option<String> = None;
    let mut pending: Option<(String, String)> = None;
    let finish =
        |cur: &Option<String>, key: &str, value: &str, out: &mut HashMap<String, Guide>| {
            let Some(c) = cur else { return };
            let g = out.entry(c.clone()).or_default();
            let list = |v: &str| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            };
            match key {
                "use" => g.use_when = value.to_string(),
                "avoid" => g.avoid = value.to_string(),
                "usage" => g.usage = value.to_string(),
                "start" => g.start = list(value),
                "events" => g.events = list(value),
                _ => eprintln!("warning: component guide for {c}: unknown key {key}"),
            }
        };
    for line in text.lines() {
        let t = line.trim();
        if let Some((key, value)) = pending.as_mut() {
            value.push(' ');
            if let Some(body) = t.strip_suffix('"').filter(|b| !b.ends_with(BS)) {
                value.push_str(body);
                let (k, v) = (key.clone(), value.replace("\\\"", "\"").trim().to_string());
                pending = None;
                finish(&cur, &k, &v, out);
            } else {
                value.push_str(t);
            }
            continue;
        }
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            cur = Some(name.trim().to_string());
            out.entry(name.trim().to_string()).or_default();
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            let Some(v) = v.strip_prefix('"') else {
                continue;
            };
            if let Some(body) = v.strip_suffix('"').filter(|b| !b.ends_with(BS)) {
                finish(&cur, k, &body.replace("\\\"", "\""), out);
            } else {
                pending = Some((k.to_string(), v.to_string()));
            }
        }
    }
}

const BS: char = char::from_u32(92).unwrap();
