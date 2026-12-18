//! The model side of the Craw form designer (no window system in here).
//!
//! A `.crawform` file is a tree of components of Craw classes.  The designer
//! (`designer/ide/craw_forms.rs`) shows it on the same design surface as the
//! Rust forms: every Craw component is projected onto a *stand-in* CCL
//! control (see [`ClassInfo`]) whose published properties are the Craw
//! class's own (read from `craw/formClasses`), so the surface, the selection
//! handles, the Properties and Events pages, the Structure tree, alignment,
//! z-order, copy and paste and undo are the Rust designer's own.
//!
//! The text stays the single source of truth and belongs to `craw lsp`: after
//! each change of the surface, [`diff`] turns "what the surface showed before"
//! and "what it shows now" into `craw/formEdit` ops, the server's returned
//! text replaces the form's text, and nothing here ever prints a `.crawform`
//! itself (comments and untouched lines survive because the server edits the
//! parsed text).
//!
//! This module holds what is testable without a window: reading the classes,
//! the projection to `.rfm` text (what the surface loads), the diff to ops,
//! the Craw side of a form's code file ([`CrawUnits`]) and the palette's
//! categories.
//!
//! # Geometry convention
//!
//! A component is placed with published properties: `left`/`top`/`width`/
//! `height` (or `x`/`y`/`w`/`h`, either spelling, any case).  A class that
//! has none of them is laid out by the designer (stacked in its parent) and
//! its place is not saved.  Add `published property left = 0` and so on to a
//! base class (the `Control` of the `craw_components` template does) to make
//! every component movable and resizable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ccl::reflect::{PropKind, Value};
use serde_json::{Value as Json, json};

use super::craw_highlight::code_mask;
use super::forms::{self, Word};
use super::{FormUnits, UnitHandler};

/// A `'static` copy of `s` (property and class names are `&'static str` in CCL's reflection); one
/// copy per distinct text.
pub fn intern(s: &str) -> &'static str {
    use std::cell::RefCell;
    use std::collections::HashSet;
    thread_local! { static SET: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new()); }
    SET.with(|set| {
        let mut set = set.borrow_mut();
        if let Some(&k) = set.get(s) {
            return k;
        }
        let k: &'static str = Box::leak(s.to_string().into_boxed_str());
        set.insert(k);
        k
    })
}

/// How a component is drawn on the surface (the look of the runtime widget it stands for).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Generic,
    Button,
    Check,
    Radio,
    Label,
    Edit,
    Memo,
    Combo,
    List,
    Panel,
    Image,
    Grid,
    Bar,
}

impl Look {
    /// The look of a class named `name` (checked on the class, then its bases).
    pub fn of_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Look {
        for n in names {
            let l = n.to_ascii_lowercase();
            let has = |ws: &[&str]| ws.iter().any(|w| l.contains(w));
            let look = if has(&["checkbox", "check_box", "checkbutton", "toggle"]) {
                Look::Check
            } else if has(&["radio"]) {
                Look::Radio
            } else if has(&["button", "btn"]) {
                Look::Button
            } else if has(&["combo", "dropdown", "select", "choice"]) {
                Look::Combo
            } else if has(&["listbox", "listview", "list"]) {
                Look::List
            } else if has(&["memo", "textarea", "multiline", "richtext"]) {
                Look::Memo
            } else if has(&[
                "edit",
                "input",
                "entry",
                "textbox",
                "textfield",
                "spin",
                "password",
            ]) {
                Look::Edit
            } else if has(&["label", "caption", "text", "heading", "static"]) {
                Look::Label
            } else if has(&["image", "picture", "icon", "canvas", "chart"]) {
                Look::Image
            } else if has(&["grid", "table", "tree"]) {
                Look::Grid
            } else if has(&["progress", "slider", "trackbar", "scroll", "gauge"]) {
                Look::Bar
            } else if has(&[
                "panel",
                "group",
                "box",
                "frame",
                "container",
                "card",
                "page",
                "tab",
                "layout",
                "window",
                "form",
            ]) {
                Look::Panel
            } else {
                continue;
            };
            return look;
        }
        Look::Generic
    }

    /// The size a new component of this look starts with.
    pub fn default_size(self) -> (i32, i32) {
        match self {
            Look::Button => (88, 28),
            Look::Check | Look::Radio => (120, 22),
            Look::Label => (96, 20),
            Look::Edit | Look::Combo => (160, 26),
            Look::Memo | Look::List => (200, 100),
            Look::Panel => (240, 140),
            Look::Image => (96, 96),
            Look::Grid => (240, 140),
            Look::Bar => (160, 18),
            Look::Generic => (120, 32),
        }
    }
}

/// One published property of a class.
#[derive(Clone, Debug)]
pub struct PropDef {
    /// Its name in Craw (`caption`).
    pub name: String,
    /// Its name on the surface (`Caption`).
    pub ccl: &'static str,
    /// The type annotation (or the type inferred from the default).
    pub ty: String,
    pub kind: PropKind,
    pub default: Json,
    /// The choices of an enumeration (`# choices: left, center, right` in its doc comment).
    pub choices: Vec<&'static str>,
    pub docs: Option<String>,
}

/// One event of a class.
#[derive(Clone, Debug)]
pub struct EventDef {
    pub name: String,
    /// `OnClick` on the surface.
    pub ccl: &'static str,
    pub params: Vec<String>,
}

/// The published properties that place a component.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geom {
    pub left: Option<String>,
    pub top: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
}

impl Geom {
    fn of(names: &[String]) -> Geom {
        let find = |c: &[&str]| {
            names
                .iter()
                .find(|n| c.iter().any(|x| n.eq_ignore_ascii_case(x)))
                .cloned()
        };
        Geom {
            left: find(&["left", "x"]),
            top: find(&["top", "y"]),
            width: find(&["width", "w"]),
            height: find(&["height", "h"]),
        }
    }

    fn is(&self, name: &str) -> bool {
        [&self.left, &self.top, &self.width, &self.height]
            .iter()
            .any(|g| g.as_deref() == Some(name))
    }

    /// Whether the class can be placed at all.
    pub fn places(&self) -> bool {
        self.left.is_some() && self.top.is_some()
    }

    /// Whether the class can be resized.
    pub fn sizes(&self) -> bool {
        self.width.is_some() && self.height.is_some()
    }
}

/// A Craw class as the designer needs it.
#[derive(Clone, Debug)]
pub struct ClassInfo {
    pub name: String,
    /// `name` as the surface's class (interned).
    pub ccl_class: &'static str,
    /// The class, then its bases.
    pub chain: Vec<String>,
    pub component: bool,
    /// The published properties without the geometry ones.
    pub props: Vec<PropDef>,
    pub events: Vec<EventDef>,
    pub geom: Geom,
    /// Values of the geometry properties when unset.
    pub geom_default: BTreeMap<String, Json>,
    /// It has `add_child`: other components can be dropped on it.
    pub container: bool,
    pub look: Look,
    /// The palette page: the file that defines it (`ui.craw` → `Ui`).
    pub category: String,
    pub docs: Option<String>,
}

impl ClassInfo {
    /// A class the metadata does not know (the form names it): a name and nothing else.
    pub fn unknown(name: &str) -> ClassInfo {
        ClassInfo {
            name: name.to_string(),
            ccl_class: intern(name),
            chain: vec![name.to_string()],
            component: true,
            props: Vec::new(),
            events: Vec::new(),
            geom: Geom::default(),
            geom_default: BTreeMap::new(),
            container: false,
            look: Look::of_names([name]),
            category: String::new(),
            docs: None,
        }
    }

    pub fn prop_by_ccl(&self, ccl: &str) -> Option<&PropDef> {
        self.props.iter().find(|p| p.ccl.eq_ignore_ascii_case(ccl))
    }

    pub fn event_by_ccl(&self, ccl: &str) -> Option<&EventDef> {
        self.events.iter().find(|e| e.ccl.eq_ignore_ascii_case(ccl))
    }
}

/// `caption` → `Caption`, `max_value` → `MaxValue`.
pub fn pascal(name: &str) -> String {
    name.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            p.chars()
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + &p[c.len_utf8()..])
                .unwrap_or_default()
        })
        .collect()
}

/// The surface's name of an event: `Click` → `OnClick` (a name that starts `On` + capital stays).
pub fn event_ccl_name(name: &str) -> String {
    let b = name.as_bytes();
    if b.len() > 2 && name.starts_with("On") && b[2].is_ascii_uppercase() {
        name.to_string()
    } else {
        format!("On{}", pascal(name))
    }
}

fn kind_for(ty: &str, default: &Json, components: &[String], choices: bool) -> PropKind {
    match ty.to_ascii_lowercase().as_str() {
        "int" | "integer" | "i64" | "number" => PropKind::Int,
        "float" | "double" | "f64" | "real" => PropKind::Float,
        "bool" | "boolean" => PropKind::Bool,
        "str" | "string" | "text" => {
            if choices {
                PropKind::Ident
            } else {
                PropKind::Str
            }
        }
        "list" | "array" => PropKind::Strings,
        "color" | "colour" => PropKind::Color,
        _ if components.iter().any(|c| c == ty) => PropKind::Ref,
        _ => match default {
            Json::Number(n) if n.is_i64() => PropKind::Int,
            Json::Number(_) => PropKind::Float,
            Json::Bool(_) => PropKind::Bool,
            Json::Array(_) => PropKind::Strings,
            _ => PropKind::Str,
        },
    }
}

/// The choices of properties the standard UI library names the same in every class.
fn known_choices(prop: &str) -> Vec<&'static str> {
    match prop {
        "align" => vec!["none", "top", "bottom", "left", "right", "client"],
        "orientation" => vec!["horizontal", "vertical"],
        "scroll_bars" => vec!["none", "horizontal", "vertical", "both"],
        "window_state" => vec!["normal", "minimized", "maximized"],
        "modal_result" => vec![
            "none",
            "ok",
            "cancel",
            "abort",
            "retry",
            "ignore",
            "yes",
            "no",
            "all",
            "no_to_all",
            "yes_to_all",
            "close",
        ],
        _ => Vec::new(),
    }
}

/// `choices: a, b, c` in a doc comment.
fn choices_of(docs: &Option<String>) -> Vec<&'static str> {
    let Some(d) = docs else { return Vec::new() };
    d.lines()
        .find_map(|l| {
            l.trim()
                .trim_start_matches('#')
                .trim()
                .strip_prefix("choices:")
        })
        .map(|c| {
            c.split(',')
                .map(|s| intern(s.trim()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The classes of a form's context.
#[derive(Clone, Debug, Default)]
pub struct Classes {
    pub by_name: BTreeMap<String, Rc<ClassInfo>>,
    /// Function names of the paired `.craw` (`None`: unknown).
    pub handlers: Option<Vec<String>>,
}

impl Classes {
    /// From `craw/formClasses`' `classes` (inheritance flattened).
    pub fn from_json(classes: &[Json]) -> Classes {
        let components: Vec<String> = classes
            .iter()
            .filter(|c| c["component"] == true)
            .filter_map(|c| c["name"].as_str().map(String::from))
            .collect();
        let mut by_name = BTreeMap::new();
        for c in classes {
            let Some(name) = c["name"].as_str() else {
                continue;
            };
            let all = c["allProperties"]
                .as_array()
                .or_else(|| c["properties"].as_array())
                .cloned()
                .unwrap_or_default();
            let published: Vec<&Json> = all
                .iter()
                .filter(|p| p["published"] == true && p["readonly"] != true)
                .collect();
            let names: Vec<String> = published
                .iter()
                .filter_map(|p| p["name"].as_str().map(String::from))
                .collect();
            let geom = Geom::of(&names);
            let mut geom_default = BTreeMap::new();
            let mut props = Vec::new();
            for p in published {
                let Some(pname) = p["name"].as_str() else {
                    continue;
                };
                if geom.is(pname) {
                    geom_default.insert(pname.to_string(), p["default"].clone());
                    continue;
                }
                // The surface owns `Name`.
                if pname.eq_ignore_ascii_case("name") {
                    continue;
                }
                let docs = p["docs"].as_str().map(String::from);
                let choices = choices_of(&docs);
                let ty = p["type"].as_str().unwrap_or("").to_string();
                let choices = if choices.is_empty() && ty.eq_ignore_ascii_case("string") {
                    known_choices(pname)
                } else {
                    choices
                };
                props.push(PropDef {
                    name: pname.to_string(),
                    ccl: intern(&pascal(pname)),
                    kind: kind_for(&ty, &p["default"], &components, !choices.is_empty()),
                    ty,
                    default: p["default"].clone(),
                    choices,
                    docs,
                });
            }
            let events = c["allEvents"]
                .as_array()
                .or_else(|| c["events"].as_array())
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let n = e["name"].as_str()?;
                    Some(EventDef {
                        name: n.to_string(),
                        ccl: intern(&event_ccl_name(n)),
                        params: e["params"]
                            .as_array()
                            .map(|p| {
                                p.iter()
                                    .filter_map(|s| s.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect();
            let mut chain = vec![name.to_string()];
            chain.extend(
                c["bases"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b.as_str().map(String::from)),
            );
            let look = Look::of_names(chain.iter().map(String::as_str));
            // Only containers take other components (every `ui` control has `add_child`).
            let container = look == Look::Panel
                && c["allMethods"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|m| m["name"] == "add_child");
            let category = c["uri"]
                .as_str()
                .and_then(|u| u.rsplit(['/', ':']).next())
                .and_then(|f| f.strip_suffix(".craw"))
                .map(pascal)
                .unwrap_or_default();
            by_name.insert(
                name.to_string(),
                Rc::new(ClassInfo {
                    name: name.to_string(),
                    ccl_class: intern(name),
                    look,
                    chain,
                    component: c["component"] == true,
                    props,
                    events,
                    geom,
                    geom_default,
                    container,
                    category,
                    docs: c["docs"].as_str().map(String::from),
                }),
            );
        }
        Classes {
            by_name,
            handlers: None,
        }
    }

    pub fn get(&self, name: &str) -> Rc<ClassInfo> {
        self.by_name
            .get(name)
            .cloned()
            .unwrap_or_else(|| Rc::new(ClassInfo::unknown(name)))
    }

    /// The palette's pages: the component classes by the file that defines them, those of the standard
    /// UI library (`ui*.craw`) first as "Standard". The designer (`craw_palette`) regroups the classes
    /// that the standard CCL palette knows onto its pages; the rest keep these file-based pages.
    pub fn palette(&self, root_class: Option<&str>) -> Vec<(String, Vec<String>)> {
        let mut pages: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for c in self
            .by_name
            .values()
            .filter(|c| c.component && !matches!(c.name.as_str(), "Component" | "Control"))
        {
            // A form class (the root's, and what extends it) is not dropped on a form.
            if Some(c.name.as_str()) == root_class
                || c.chain
                    .iter()
                    .skip(1)
                    .any(|b| Some(b.as_str()) == root_class)
            {
                continue;
            }
            let page = if c.category.is_empty() {
                "Project".to_string()
            } else if c.category.eq_ignore_ascii_case("ui") {
                "Standard".to_string()
            } else {
                c.category.clone()
            };
            pages.entry(page).or_default().push(c.name.clone());
        }
        let mut out: Vec<(String, Vec<String>)> = pages.into_iter().collect();
        out.sort_by_key(|(p, _)| (p != "Standard", p.clone()));
        out
    }
}

// ---- the model -----------------------------------------------------------------------------

/// A component of a form as the designer knows it: its published properties (all of them, with
/// the class's defaults for what the file does not say), its events and its children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obj {
    pub name: String,
    pub class: String,
    /// By Craw name (geometry included).
    pub props: BTreeMap<String, Json>,
    pub events: BTreeMap<String, Option<String>>,
    pub children: Vec<Obj>,
}

impl Obj {
    pub fn find(&self, name: &str) -> Option<&Obj> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Obj> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(name))
    }

    /// The names from the root to `name`.
    pub fn path_of(&self, name: &str) -> Option<Vec<String>> {
        if self.name == name {
            return Some(vec![self.name.clone()]);
        }
        for c in &self.children {
            if let Some(mut p) = c.path_of(name) {
                p.insert(0, self.name.clone());
                return Some(p);
            }
        }
        None
    }

    fn parent_of(&self, name: &str) -> Option<&Obj> {
        if self.children.iter().any(|c| c.name == name) {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.parent_of(name))
    }

    /// Every component, parents first.
    pub fn walk(&self) -> Vec<&Obj> {
        let mut v = vec![self];
        for c in &self.children {
            v.extend(c.walk());
        }
        v
    }
}

/// The explicit part of `craw/formParse`'s `form`: what the file says.
pub fn explicit_from_json(j: &Json) -> Obj {
    Obj {
        name: j["name"].as_str().unwrap_or("").to_string(),
        class: j["class"].as_str().unwrap_or("").to_string(),
        props: j["properties"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p["name"].as_str()?.to_string(), p["value"].clone())))
            .collect(),
        events: j["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some((
                    e["name"].as_str()?.to_string(),
                    e["handler"].as_str().map(String::from),
                ))
            })
            .collect(),
        children: j["children"]
            .as_array()
            .into_iter()
            .flatten()
            .map(explicit_from_json)
            .collect(),
    }
}

/// The value of a property with the class's default when the file does not say, in the form of its
/// type (an int where the type is a float is a float).
pub fn effective(def_default: &Json, explicit: Option<&Json>, kind: PropKind) -> Json {
    let v = explicit.cloned().unwrap_or_else(|| def_default.clone());
    normalize(&v, kind)
}

/// A value in the one form its kind has, so that equal values compare equal.
pub fn normalize(v: &Json, kind: PropKind) -> Json {
    match (kind, v) {
        (PropKind::Float, Json::Number(n)) => json!(n.as_f64().unwrap_or(0.0)),
        (PropKind::Int, Json::Number(n)) if !n.is_i64() => {
            json!(n.as_f64().unwrap_or(0.0).round() as i64)
        }
        (PropKind::Int, Json::Null) => json!(0),
        (PropKind::Float, Json::Null) => json!(0.0),
        (PropKind::Bool, Json::Null) => json!(false),
        (PropKind::Str, Json::Null) => json!(""),
        (PropKind::Strings, Json::Null) => json!([]),
        _ => v.clone(),
    }
}

/// The projection of a form: every component with all its published properties (defaults filled
/// in).  Geometry properties are left out when unset (the surface places those itself).
pub fn project(explicit: &Obj, classes: &Classes) -> Obj {
    let info = classes.get(&explicit.class);
    let mut props = BTreeMap::new();
    for p in &info.props {
        props.insert(
            p.name.clone(),
            effective(&p.default, explicit.props.get(&p.name), p.kind),
        );
    }
    for (n, v) in &explicit.props {
        if info.geom.is(n) {
            props.insert(n.clone(), normalize(v, PropKind::Int));
        }
    }
    let mut events = BTreeMap::new();
    for e in &info.events {
        events.insert(
            e.name.clone(),
            explicit.events.get(&e.name).cloned().flatten(),
        );
    }
    Obj {
        name: explicit.name.clone(),
        class: explicit.class.clone(),
        props,
        events,
        children: explicit
            .children
            .iter()
            .map(|c| project(c, classes))
            .collect(),
    }
}

// ---- Craw values <-> surface values -----------------------------------------------------------

/// `#rrggbb` (or an integer `0xrrggbb`) as a color.
pub fn color_of(v: &Json) -> Option<ccl::types::Color> {
    match v {
        Json::String(s) => {
            let h = s.trim().strip_prefix('#')?;
            if h.len() != 6 {
                return ccl::types::Color::from_rfm(s);
            }
            let n = u32::from_str_radix(h, 16).ok()?;
            Some(ccl::types::Color::Rgb(
                (n >> 16) as u8,
                (n >> 8) as u8,
                n as u8,
            ))
        }
        Json::Number(n) => {
            let n = n.as_u64()? as u32;
            Some(ccl::types::Color::Rgb(
                (n >> 16) as u8,
                (n >> 8) as u8,
                n as u8,
            ))
        }
        _ => None,
    }
}

/// A color as the text Craw holds it in.
pub fn color_text(c: ccl::types::Color) -> String {
    let (r, g, b) = c.to_rgb_default();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Craw text typed for an untyped property: a number, `True`/`False`/`None`, or a string
/// (quotes optional).
pub fn parse_any(text: &str) -> Json {
    let t = text.trim();
    if let Ok(i) = t.parse::<i64>() {
        return json!(i);
    }
    if let Ok(f) = t.parse::<f64>() {
        return json!(f);
    }
    match t {
        "True" | "true" => json!(true),
        "False" | "false" => json!(false),
        "None" => Json::Null,
        _ => json!(
            t.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(t)
        ),
    }
}

/// The surface value of a Craw value.
pub fn to_surface(def: &PropDef, v: &Json) -> Value {
    match def.kind {
        PropKind::Bool => Value::Bool(v.as_bool().unwrap_or(false)),
        PropKind::Int => Value::Int(
            v.as_i64()
                .or_else(|| v.as_f64().map(|f| f as i64))
                .unwrap_or(0),
        ),
        PropKind::Float => Value::Float(v.as_f64().unwrap_or(0.0)),
        PropKind::Strings => Value::List(
            v.as_array()
                .into_iter()
                .flatten()
                .map(|s| {
                    s.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| s.to_string())
                })
                .collect(),
        ),
        PropKind::Color => Value::Color(color_of(v).unwrap_or(ccl::types::Color::NONE)),
        PropKind::Ref => match v.get("ref").and_then(|r| r.as_str()) {
            Some(n) => Value::RefName(n.to_string()),
            None => Value::Ref(None),
        },
        PropKind::Ident => Value::Ident(v.as_str().unwrap_or("").to_string()),
        _ => match v {
            Json::String(s) => Value::Str(s.clone()),
            Json::Null if def.ty.is_empty() || def.ty.eq_ignore_ascii_case("any") => {
                Value::Str("None".into())
            }
            Json::Null => Value::Str(String::new()),
            other => Value::Str(other.to_string()),
        },
    }
}

/// The Craw value of a surface value (`ref_name` names a component reference's target).
pub fn from_surface(
    def: &PropDef,
    v: &Value,
    ref_name: &dyn Fn(ccl::component::ComponentId) -> String,
) -> Json {
    match (def.kind, v) {
        (PropKind::Bool, v) => json!(v.as_bool().unwrap_or(false)),
        (PropKind::Int, v) => json!(v.as_int().unwrap_or(0)),
        (PropKind::Float, v) => json!(v.as_float().unwrap_or(0.0)),
        (PropKind::Strings, v) => json!(v.as_list().unwrap_or_default()),
        (PropKind::Color, Value::Color(c)) if *c != ccl::types::Color::NONE => {
            json!(color_text(*c))
        }
        (PropKind::Color, _) => Json::Null,
        (PropKind::Ref, Value::Ref(Some(id))) => json!({ "ref": ref_name(*id) }),
        (PropKind::Ref, Value::RefName(n)) => json!({ "ref": n }),
        (PropKind::Ref, _) => Json::Null,
        (PropKind::Ident, v) => json!(v.as_str().unwrap_or("")),
        (_, Value::Str(s)) => {
            if def.ty.is_empty() || def.ty.eq_ignore_ascii_case("any") {
                parse_any(s)
            } else {
                json!(s)
            }
        }
        (_, other) => json!(other.to_text()),
    }
}

// ---- .rfm projection ------------------------------------------------------------------------

/// Where components go when the form does not place them: stacked in their parent.
const STACK_GAP: i32 = 8;
/// The margin around stacked components.
const STACK_MARGIN: i32 = 12;

fn num(v: Option<&Json>) -> Option<i64> {
    v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// `rfm` text of the projection of `explicit` for the surface to load.  The root is `Left`/`Top`-less
/// (the designer places it); children without a stated place are stacked.
pub fn to_rfm(explicit: &Obj, classes: &Classes) -> String {
    let mut out = String::new();
    write_obj(explicit, classes, 0, true, 0, &mut out);
    out
}

fn write_obj(o: &Obj, classes: &Classes, depth: usize, root: bool, stack_y: i32, out: &mut String) {
    use std::fmt::Write;
    let info = classes.get(&o.class);
    let pad = "  ".repeat(depth);
    let _ = writeln!(out, "{pad}object {}: {}", o.name, info.ccl_class);
    let inner = format!("{pad}  ");
    let g = &info.geom;
    let (dw, dh) = if root {
        (480, 360)
    } else {
        info.look.default_size()
    };
    // Geometry: stated, else the look's size and the stack.
    let get = |n: &Option<String>| n.as_ref().and_then(|n| num(o.props.get(n)));
    let width = get(&g.width).filter(|w| *w > 0).unwrap_or(dw as i64);
    let height = get(&g.height).filter(|h| *h > 0).unwrap_or(dh as i64);
    if !root {
        let left = get(&g.left)
            .filter(|_| g.left.as_ref().is_some_and(|n| o.props.contains_key(n)))
            .unwrap_or(STACK_MARGIN as i64);
        let top = get(&g.top)
            .filter(|_| g.top.as_ref().is_some_and(|n| o.props.contains_key(n)))
            .unwrap_or(stack_y as i64);
        let _ = writeln!(out, "{inner}Left = {left}\n{inner}Top = {top}");
    }
    let _ = writeln!(out, "{inner}Width = {width}\n{inner}Height = {height}");
    for p in &info.props {
        let Some(v) = o.props.get(&p.name) else {
            continue;
        };
        if *v == normalize(&p.default, p.kind) && !matches!(p.kind, PropKind::Ref) {
            continue;
        }
        if matches!(p.kind, PropKind::Ref) && v.get("ref").is_none() {
            continue;
        }
        if matches!(p.kind, PropKind::Color) && color_of(v).is_none() {
            continue;
        }
        let _ = writeln!(
            out,
            "{inner}{} = {}",
            p.ccl,
            ccl::rfm::value_text(&to_surface(p, v))
        );
    }
    for (e, h) in &o.events {
        if let (Some(h), Some(def)) = (h, info.events.iter().find(|d| &d.name == e)) {
            let _ = writeln!(out, "{inner}{} = {h}", def.ccl);
        }
    }
    let mut y = STACK_MARGIN;
    for c in &o.children {
        let cinfo = classes.get(&c.class);
        write_obj(c, classes, depth + 1, false, y, out);
        let h = num(cinfo.geom.height.as_ref().and_then(|n| c.props.get(n)))
            .filter(|h| *h > 0)
            .unwrap_or(cinfo.look.default_size().1 as i64) as i32;
        y += h + STACK_GAP;
    }
    let _ = writeln!(out, "{pad}end");
}

// ---- diff -----------------------------------------------------------------------------------

/// Edits that turn the form `before` (what the surface showed) into `after`, as `craw/formEdit` ops.
/// `file` is the file's explicit model (to tell removing a property from setting its default).
pub fn diff(before: &Obj, after: &Obj, file: &Obj, classes: &Classes) -> Vec<Json> {
    let mut ops = Vec::new();
    // `w` follows the ops, so every path is the one the server has when the op runs.
    let mut w = before.clone();
    let mut file = file.clone();
    let after_names: Vec<&str> = after.walk().iter().map(|o| o.name.as_str()).collect();
    let before_names: Vec<&str> = before.walk().iter().map(|o| o.name.as_str()).collect();

    // 1. Renames: a component gone from a parent and a new one of the same class at the same
    //    place in the same parent are one component renamed.
    let mut renamed: Vec<(String, String)> = Vec::new();
    for parent in after.walk() {
        let Some(old_parent) = w.find(&parent.name).cloned().or_else(|| {
            renamed
                .iter()
                .find(|(_, n)| *n == parent.name)
                .and_then(|(o, _)| w.find(o).cloned())
        }) else {
            continue;
        };
        let gone: Vec<&Obj> = old_parent
            .children
            .iter()
            .filter(|c| !after_names.contains(&c.name.as_str()))
            .collect();
        let fresh: Vec<&Obj> = parent
            .children
            .iter()
            .filter(|c| !before_names.contains(&c.name.as_str()))
            .collect();
        // Each gone child pairs with the unused new one of its class nearest its place.
        let mut used: Vec<&str> = Vec::new();
        for old in &gone {
            let oi = old_parent
                .children
                .iter()
                .position(|c| c.name == old.name)
                .unwrap_or(0) as i64;
            let best = fresh
                .iter()
                .filter(|n| n.class == old.class && !used.contains(&n.name.as_str()))
                .min_by_key(|n| {
                    (parent
                        .children
                        .iter()
                        .position(|c| c.name == n.name)
                        .unwrap_or(0) as i64
                        - oi)
                        .abs()
                });
            if let Some(n) = best {
                used.push(n.name.as_str());
                renamed.push((old.name.clone(), n.name.clone()));
            }
        }
    }
    for (old, new) in &renamed {
        if let Some(path) = w.path_of(old) {
            ops.push(json!({ "op": "renameComponent", "path": path, "newName": new }));
            if let Some(o) = w.find_mut(old) {
                o.name = new.clone();
            }
            if let Some(o) = file.find_mut(old) {
                o.name = new.clone();
            }
        }
    }

    // 2. Components the form gained, parents first.
    for o in after.walk() {
        if w.find(&o.name).is_some() {
            continue;
        }
        let Some(parent) = after.parent_of(&o.name) else {
            continue;
        };
        let Some(ppath) = w.path_of(&parent.name) else {
            continue;
        };
        ops.push(
            json!({ "op": "addComponent", "parent": ppath, "name": o.name, "class": o.class }),
        );
        let blank = Obj {
            name: o.name.clone(),
            class: o.class.clone(),
            props: classes_defaults(&o.class, classes),
            events: Default::default(),
            children: Vec::new(),
        };
        if let Some(p) = w.find_mut(&parent.name) {
            p.children.push(blank.clone());
        }
        if let Some(fp) = file.find_mut(&parent.name) {
            fp.children.push(Obj {
                name: o.name.clone(),
                class: o.class.clone(),
                ..Default::default()
            });
        }
    }

    // 3. Components under another parent now.
    for o in after.walk() {
        let (Some(np), Some(op)) = (after.parent_of(&o.name), w.parent_of(&o.name)) else {
            continue;
        };
        if np.name == op.name {
            continue;
        }
        let (Some(path), Some(new_parent)) = (w.path_of(&o.name), w.path_of(&np.name)) else {
            continue;
        };
        ops.push(json!({ "op": "moveComponent", "path": path, "newParent": new_parent }));
        let taken = remove_from(&mut w, &o.name);
        if let (Some(t), Some(p)) = (taken, w.find_mut(&np.name)) {
            p.children.push(t);
        }
        let ftaken = remove_from(&mut file, &o.name);
        if let (Some(t), Some(p)) = (ftaken, file.find_mut(&np.name)) {
            p.children.push(t);
        }
    }

    // 4. Components the form lost (what remains of `w` that `after` lacks), deepest last so a
    //    parent takes its children with it.
    let doomed: Vec<String> = w
        .walk()
        .iter()
        .filter(|o| !after_names.contains(&o.name.as_str()))
        .map(|o| o.name.clone())
        .collect();
    for name in doomed {
        if let Some(path) = w.path_of(&name) {
            ops.push(json!({ "op": "removeComponent", "path": path }));
            remove_from(&mut w, &name);
            remove_from(&mut file, &name);
        }
    }

    // 5. Order among the children of each parent.
    for parent in after.walk() {
        for (i, c) in parent.children.iter().enumerate() {
            let Some(cur) = w.find(&parent.name) else {
                break;
            };
            if cur.children.get(i).map(|x| x.name.as_str()) == Some(c.name.as_str()) {
                continue;
            }
            if let Some(path) = w.path_of(&c.name) {
                ops.push(json!({ "op": "reorderComponent", "path": path, "index": i }));
                reorder(&mut w, &parent.name, &c.name, i);
                reorder(&mut file, &parent.name, &c.name, i);
            }
        }
    }

    // 6. Properties and events.
    for o in after.walk() {
        let Some(old) = w.find(&o.name).cloned() else {
            continue;
        };
        let Some(path) = w.path_of(&o.name) else {
            continue;
        };
        let info = classes.get(&o.class);
        let in_file = file.find(&o.name);
        for (n, v) in &o.props {
            let kind = info
                .props
                .iter()
                .find(|p| &p.name == n)
                .map(|p| p.kind)
                .unwrap_or(PropKind::Int);
            let old_v = old.props.get(n).map(|v| normalize(v, kind));
            let v = normalize(v, kind);
            if old_v.as_ref() == Some(&v) {
                continue;
            }
            let default = info
                .props
                .iter()
                .find(|p| &p.name == n)
                .map(|p| normalize(&p.default, p.kind))
                .or_else(|| {
                    info.geom_default
                        .get(n)
                        .map(|d| normalize(d, PropKind::Int))
                });
            let explicit = in_file.is_some_and(|f| f.props.contains_key(n));
            if default.as_ref() == Some(&v) {
                if explicit {
                    ops.push(json!({ "op": "removeProperty", "path": path, "name": n }));
                }
                continue;
            }
            ops.push(json!({ "op": "setProperty", "path": path, "name": n, "value": v }));
        }
        for (e, h) in &o.events {
            if old.events.get(e).cloned().flatten() != *h {
                ops.push(json!({ "op": "bindEvent", "path": path, "event": e, "handler": h }));
            }
        }
    }
    ops
}

fn classes_defaults(class: &str, classes: &Classes) -> BTreeMap<String, Json> {
    classes
        .get(class)
        .props
        .iter()
        .map(|p| (p.name.clone(), normalize(&p.default, p.kind)))
        .collect()
}

fn remove_from(tree: &mut Obj, name: &str) -> Option<Obj> {
    if let Some(i) = tree.children.iter().position(|c| c.name == name) {
        return Some(tree.children.remove(i));
    }
    tree.children.iter_mut().find_map(|c| remove_from(c, name))
}

fn reorder(tree: &mut Obj, parent: &str, name: &str, index: usize) {
    let Some(p) = tree.find_mut(parent) else {
        return;
    };
    if let Some(i) = p.children.iter().position(|c| c.name == name) {
        let c = p.children.remove(i);
        let at = index.min(p.children.len());
        p.children.insert(at, c);
    }
}

// ---- diagnostics ------------------------------------------------------------------------------

/// A form diagnostic from the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    /// 0-based line in the form's text.
    pub line: usize,
    pub message: String,
    pub error: bool,
}

pub fn diags_from_json(j: &Json) -> Vec<Diag> {
    j.as_array()
        .into_iter()
        .flatten()
        .map(|d| Diag {
            line: d["line"].as_u64().unwrap_or(0) as usize,
            message: d["message"].as_str().unwrap_or("").to_string(),
            error: d["severity"].as_str().unwrap_or("error") == "error",
        })
        .collect()
}

/// The component an `object` line belongs to (its path), for badges.
pub fn component_at_line(text: &str, line: usize) -> Option<String> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut found = None;
    for (n, raw) in text.lines().enumerate() {
        let body = raw.trim_start_matches(' ');
        let indent = raw.len() - body.len();
        if let Some(rest) = body.strip_prefix("object ")
            && let Some((name, _)) = rest.split_once(':')
        {
            while stack.last().is_some_and(|(i, _)| *i >= indent) {
                stack.pop();
            }
            stack.push((indent, name.trim().to_string()));
        } else if !body.is_empty() && !body.starts_with('#') {
            while stack.last().is_some_and(|(i, _)| *i >= indent) {
                stack.pop();
            }
        }
        if n == line {
            found = stack.last().map(|(_, n)| n.clone());
            break;
        }
    }
    found
}

// ---- the form's code file ---------------------------------------------------------------------

/// The handler parameters of events by handler name (`ok_click` → `["sender"]`), set by the designer
/// when it wires an event, read when the stub is written.
mod params {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! { pub static BY_HANDLER: RefCell<HashMap<String, Vec<String>>> = RefCell::new(HashMap::new()); }
}

/// Remembers the parameters of the event handler `handler` will be.
pub fn remember_handler_params(handler: &str, params_of_event: Vec<String>) {
    params::BY_HANDLER.with(|m| {
        m.borrow_mut().insert(handler.to_string(), params_of_event);
    });
}

/// `Button1Click` → `button1_click` (what a handler is called in Craw).
pub fn snake(method: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = method.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit())
        {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// The `def` lines of a Craw file: `(name, 0-based line)`.
pub fn functions(text: &str) -> Vec<(String, usize)> {
    text.lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let r = l.strip_prefix("def ")?;
            let n: String = r
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!n.is_empty()).then_some((n, i))
        })
        .collect()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// What the word at `w` is, from the code around it on its line.
fn word_kind(text: &str, mask: &[bool], starts: &[usize], w: &std::ops::Range<usize>) -> Word {
    use Word::{Binding, Definition, Other, Use};
    let line = text[..w.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[w.end..].find('\n').map_or(text.len(), |i| w.end + i);
    let before = forms::tokens(text, mask, line..w.start, is_ident_char);
    let after = forms::tokens(text, mask, w.end..end, is_ident_char);
    let (first, last) = (
        before.first().copied(),
        before.last().copied().unwrap_or(""),
    );
    let next = after.first().copied().unwrap_or("");
    if last == "def" && text[line..].starts_with("def ") {
        return Definition;
    }
    if last == "." {
        // `self.save()` in a function of the unit with a parameter `self` is a call of the
        // function `save` (Craw looks for one after the methods); `doc.save()` may be either.
        let own = before.len() >= 2
            && before[before.len() - 2] == "self"
            && (before.len() < 3 || before[before.len() - 3] != ".")
            && next == "("
            && takes_self(text, mask, starts, w.start);
        return if own { Use } else { Other };
    }
    const DECLARE: &[&str] = &[
        "def",
        "gen",
        "as",
        "for",
        "lambda",
        "global",
        "nonlocal",
        "data",
        "class",
        "struct",
        "trait",
        "component",
        "event",
        "property",
        "macro",
        "template",
    ];
    let has = |t: &str| before.contains(&t);
    let depth = before
        .iter()
        .map(|t| match *t {
            "(" | "[" | "{" => 1,
            ")" | "]" | "}" => -1,
            _ => 0,
        })
        .sum::<i32>();
    // `save => ...`, `(save, x) => ...`
    let lambda = forms::followed_by(text, mask, w, |rest| rest.starts_with("=>"));
    // In the parentheses after `def name`, but for a default value.
    let parameter = last != "="
        && forms::enclosing(text, mask, w.start).is_some_and(|open| {
            let line = text[..open].rfind('\n').map_or(0, |i| i + 1);
            matches!(
                forms::tokens(text, mask, line..open, is_ident_char)[..],
                [.., "def" | "gen", _]
            )
        });
    let pattern = first == Some("case") && !has(":") && !has("if");
    if DECLARE.contains(&last)
        || matches!(first, Some("from" | "import"))
        || lambda
        || parameter
        || pattern
        || has("lambda") && !has(":")
        || has("for") && !has("in")
    {
        return Binding;
    }
    let assigns = next.ends_with('=') && !["==", "!=", "<=", ">="].contains(&next);
    if assigns && depth > 0 {
        // A keyword argument.
        return Other;
    }
    if depth == 0
        && (assigns || next == "," && after.contains(&"=") || next == ":" && before.is_empty())
    {
        return Binding;
    }
    Use
}

/// Whether the top-level block that holds `at` is a function with a parameter `self`.
fn takes_self(text: &str, mask: &[bool], starts: &[usize], at: usize) -> bool {
    let Some(&start) = starts[..forms::block_of(starts, at)].last() else {
        return false;
    };
    let Some(open) = text[start..at].find('(').map(|i| start + i) else {
        return false;
    };
    text[start..].starts_with("def ")
        && forms::closing(text, mask, open).is_some_and(|close| {
            forms::tokens(text, mask, open..close, is_ident_char).contains(&"self")
        })
}

/// Whether `name` is something of the unit already: a function, a variable, an import.
fn is_taken(text: &str, name: &str) -> bool {
    if functions(text).iter().any(|(n, _)| n == name) {
        return true;
    }
    let mask = code_mask(text);
    let starts = forms::block_starts(text, &mask);
    forms::whole_words(text, &mask, name, is_ident_char)
        .iter()
        .filter(|w| word_kind(text, &mask, &starts, w) == Word::Binding)
        .any(|w| {
            let line = text[..w.start].rfind('\n').map_or(0, |i| i + 1);
            let before = forms::tokens(text, &mask, line..w.start, is_ident_char);
            starts.contains(&w.start)
                || starts.contains(&line)
                    && (before.len() == 1 || matches!(before[0], "from" | "import"))
        })
}

/// Craw's form units: the code of a `.crawform` is the `.craw` of the same name.
pub struct CrawUnits;

impl FormUnits for CrawUnits {
    fn lowercase_names(&self) -> bool {
        true
    }
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        rfm.with_extension("craw")
    }
    fn handler_name(&self, method: &str) -> String {
        snake(method)
    }
    fn new_unit(&self, form: &str, _rfm: &str) -> String {
        format!("# The event handlers of {form} (the form: {form}.crawform).\n")
    }
    fn sync_components(
        &self,
        _unit: &Path,
        _form: &str,
        _fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn add_handler(
        &self,
        unit: &Path,
        form: &str,
        method: &str,
        _event: &str,
        _args: &str,
        _sender: &str,
    ) -> std::io::Result<usize> {
        let mut text = forms::read_if_exists(unit)?.unwrap_or_else(|| self.new_unit(form, ""));
        if let Some((_, line)) = functions(&text).into_iter().find(|(n, _)| n == method) {
            // The body's line (1-based): the one after `def`.
            return Ok(line + 2);
        }
        let ps = params::BY_HANDLER
            .with(|m| m.borrow().get(method).cloned())
            .unwrap_or_else(|| vec!["sender".to_string()]);
        let eol = forms::eol_of(&text);
        let def = format!("def {method}({}):{eol}    return None{eol}", ps.join(", "));
        // `ui.load_form` only finds the handlers defined above the line that calls it, so a
        // new one goes in front of that line (`form = ui.load_form(...)`), not after `ui.run`.
        let mut lines: Vec<&str> = text.lines().collect();
        let load = lines
            .iter()
            .position(|l| !l.starts_with([' ', '\t', '#']) && l.contains("load_form("));
        if let Some(i) = load {
            let mut at = i;
            // Above the comment lines that belong to the call.
            while at > 0 && lines[at - 1].starts_with('#') {
                at -= 1;
            }
            let block = format!("{def}{eol}{eol}");
            lines.insert(at, &block);
            let mut out = lines.join(eol);
            out.push_str(eol);
            forms::save_unit(unit, &out)?;
            return Ok(at + 2);
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push_str(eol);
        }
        if !text.trim().is_empty() {
            text.push_str(eol);
        }
        let at = text.lines().count();
        text.push_str(&def);
        forms::save_unit(unit, &text)?;
        Ok(at + 2)
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        if !functions(&text).iter().any(|(n, _)| n == old) || is_taken(&text, new) {
            return Ok(false);
        }
        let mask = code_mask(&text);
        let starts = forms::block_starts(&text, &mask);
        let words = forms::whole_words(&text, &mask, old, is_ident_char);
        let uses = forms::bare_uses(&starts, words, |w| word_kind(&text, &mask, &starts, w));
        // `{"save": save}` registers the function under the name the form uses.
        let keys: Vec<_> = uses
            .iter()
            .filter_map(|w| {
                let before = text[..w.start].trim_end().strip_suffix(':')?.trim_end();
                let key = before.strip_suffix(['"', '\''])?.strip_suffix(old)?;
                key.ends_with(['"', '\''])
                    .then(|| key.len()..key.len() + old.len())
            })
            .collect();
        let words = uses.into_iter().chain(keys).collect();
        forms::save_unit(unit, &forms::respell(&text, words, new))?;
        Ok(true)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(unit) else {
            return false;
        };
        let Some((_, line)) = functions(&text).into_iter().find(|(n, _)| n == method) else {
            return false;
        };
        text.lines()
            .skip(line + 1)
            .take_while(|l| l.is_empty() || l.starts_with(' ') || l.starts_with('\t'))
            .any(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#') && t != "return None" && t != "pass"
            })
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        if self.handler_has_code(unit, method) {
            return Ok(false);
        }
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some((_, line)) = functions(&text).into_iter().find(|(n, _)| n == method) else {
            return Ok(false);
        };
        let lines: Vec<&str> = text.lines().collect();
        let mut end = line + 1;
        while end < lines.len()
            && (lines[end].is_empty()
                || lines[end].starts_with(' ')
                || lines[end].starts_with('\t'))
        {
            end += 1;
        }
        let kept: Vec<String> = lines[..line]
            .iter()
            .chain(lines[end..].iter())
            .map(|l| l.to_string())
            .collect();
        forms::save_unit(unit, &forms::join_lines(&kept, forms::eol_of(&text), &text))?;
        Ok(true)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        functions(text)
            .into_iter()
            .map(|(method, _)| UnitHandler {
                method,
                sender: "dyn Component".into(),
                args: "()".into(),
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        functions(text)
            .into_iter()
            .find(|(n, _)| n == method)
            .map(|(_, l)| l)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir.join("src"))?;
        let toml = dir.join("craw.toml");
        if !toml.exists() {
            let name = super::craw::project_name_of(dir);
            std::fs::write(
                &toml,
                format!(
                    "# A Craw project: Final Forge builds `entry` with `craw build` and runs it.\n[project]\nname = \"{name}\"\nentry = \"src/main.craw\"\n"
                ),
            )?;
        }
        Ok(dir
            .join("src")
            .join(format!("{}.crawform", form.to_ascii_lowercase())))
    }
    fn ensure_project_files(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        super::craw::entry_of(dir)
    }
    fn project_units(&self, _main_text: &str) -> Vec<String> {
        Vec::new()
    }
    fn add_project_unit(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
        _first: bool,
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn remove_project_unit(&self, _main_text: &str, _module: &str) -> Option<String> {
        None
    }
}

// ---- templates ----------------------------------------------------------------------------------
//
// The components are the standard `ui` library's (`import ui`, built into the Craw tools): the server
// reports them for every form, so a project needs no component file of its own.  A form is run with
// `ui.load_form("x.crawform")`.

/// The empty form of the `craw_application` template: the same shape as the other languages' (Form1, 480 x 360).
pub const EMPTY_FORM: &str = "# Form1: open it in the IDE designer (Alt+F12 shows this text).\n# The code that goes with it is main.craw (the same name, the extension .craw):\n# its functions are the event handlers.\nobject Form1: Form\n    caption = \"Form1\"\n    left = 200\n    top = 120\n    width = 480\n    height = 360\n    position = \"screen_center\"\n";

/// `main.craw` of the `craw_application` template: the program that shows main.crawform.
pub const EMPTY_MAIN: &str = r#"# The program: it shows Form1, designed in main.crawform.
#
# Open main.crawform in Final Forge's form designer (Alt+F12 shows its text); double-click an event there
# to jump to its handler in this file, or to write a new one. F9 builds and runs the program.
import ui

form = ui.load_form("main.crawform")
# Forms have no OnCreate event in Craw: set properties here, right after the form is loaded.
# This is how a property is set in Craw: assign it (lower case name) on the component.
form.caption = "Form1 - set by OnCreate"
ui.run(form)
"#;

/// `main.crawform` of the `craw_button_demo` template: the empty form plus `button1` and `label1`, the same
/// sizes and positions as every language's Button and Event Demo (`lang::BUTTON_DEMO_RFM`).
pub const BUTTON_DEMO_FORM: &str = "# Form1: open it in the IDE designer (Alt+F12 shows this text).\n# The code that goes with it is main.craw (the same name, the extension .craw):\n# its functions are the event handlers.\nobject Form1: Form\n    caption = \"Form1\"\n    left = 200\n    top = 120\n    width = 480\n    height = 360\n    position = \"screen_center\"\n\n    object button1: Button\n        caption = \"Click me\"\n        left = 24\n        top = 24\n        width = 120\n        height = 32\n        on Click = button1_click\n\n    object label1: Label\n        caption = \"Ready\"\n        left = 24\n        top = 72\n        width = 432\n        height = 24\n        anchors = \"left,top,right\"\n";

/// `main.craw` of the `craw_button_demo` template: the click handler (it counts) and the program.
pub const BUTTON_DEMO_MAIN: &str = r#"# The program: it shows Form1, designed in main.crawform, and handles button1's click.
#
# Open main.crawform in Final Forge's form designer (Alt+F12 shows its text); double-click an event there
# to jump to its handler in this file, or to write a new one. F9 builds and runs the program.
import ui

clicks = 0

def button1_click(sender):
    global clicks
    clicks = clicks + 1
    plural = "" if clicks == 1 else "s"
    sender.form().find("label1").caption = f"Clicked {clicks} time{plural}"

form = ui.load_form("main.crawform")
# Forms have no OnCreate event in Craw: set properties here, right after the form is loaded.
# Here the label's caption is set. This is how a property is set in Craw: assign it (lower case name) on the component.
form.find("label1").caption = "Set by OnCreate"
ui.run(form)
"#;

/// The `[dependencies]` table appended to `craw.toml` in the `craw_rust_interop` template: crates.io crates
/// that `src/rust/helpers.rs` and the inline Rust of `main.craw` use (Cargo fetches them on the first build).
pub const RUST_INTEROP_DEPENDENCIES: &str = "\n# Rust crates from crates.io, downloaded by Cargo on the first build (an internet connection is needed once).\n# Add more here: they can be used in src/rust/*.rs and in inline Rust, in Debug and Release.\n[dependencies]\nsha2 = \"0.10\"\nregex = \"1\"\n";

/// The form of the `craw_rust_interop` template.
pub const RUST_INTEROP_FORM: &str = "# Form1: open it in the IDE designer (Alt+F12 shows this text).\n# The code that goes with it is main.craw (the same name, the extension .craw):\n# its functions are the event handlers. They call Rust: inline `rust:` blocks and the\n# functions of src/rust/helpers.rs.\nobject Form1: Form\n    caption = \"Craw: Rust Interop\"\n    left = 200\n    top = 60\n    width = 560\n    height = 580\n    position = \"screen_center\"\n\n    object title_label: Label\n        caption = \"Text for the Rust code:\"\n        left = 16\n        top = 14\n        width = 300\n        height = 20\n\n    object input_edit: Edit\n        text = \"hello craw hello rust\"\n        left = 16\n        top = 38\n        width = 520\n        height = 24\n        anchors = \"left,top,right\"\n\n    object checksum_button: Button\n        caption = \"Checksum (a Rust file)\"\n        left = 16\n        top = 76\n        width = 250\n        height = 30\n        on Click = checksum_click\n\n    object cores_button: Button\n        caption = \"CPU threads (inline Rust)\"\n        left = 286\n        top = 76\n        width = 250\n        height = 30\n        on Click = cores_click\n\n    object gauge_button: Button\n        caption = \"Add a sample (a Rust struct)\"\n        left = 16\n        top = 116\n        width = 250\n        height = 30\n        on Click = gauge_click\n\n    object words_button: Button\n        caption = \"Word counts (HashMap)\"\n        left = 286\n        top = 116\n        width = 250\n        height = 30\n        on Click = words_click\n\n    object match_button: Button\n        caption = \"Data classes and match\"\n        left = 16\n        top = 156\n        width = 250\n        height = 30\n        on Click = match_click\n\n    object pipes_button: Button\n        caption = \"Pipes and composition\"\n        left = 286\n        top = 156\n        width = 250\n        height = 30\n        on Click = pipes_click\n\n    object generator_button: Button\n        caption = \"Generator (lazy) summed in Rust\"\n        left = 16\n        top = 196\n        width = 250\n        height = 30\n        on Click = generator_click\n\n    object template_button: Button\n        caption = \"Templates and macros\"\n        left = 286\n        top = 196\n        width = 250\n        height = 30\n        on Click = template_click\n\n    object errors_button: Button\n        caption = \"Ok / Err, ?? and None\"\n        left = 16\n        top = 236\n        width = 250\n        height = 30\n        on Click = errors_click\n\n    object component_button: Button\n        caption = \"Component with events\"\n        left = 286\n        top = 236\n        width = 250\n        height = 30\n        on Click = component_click\n\n    object matrix_button: Button\n        caption = \"Matrices and slicing\"\n        left = 16\n        top = 276\n        width = 250\n        height = 30\n        on Click = matrix_click\n\n    object all_button: Button\n        caption = \"Run everything\"\n        left = 286\n        top = 276\n        width = 250\n        height = 30\n        on Click = all_click\n\n    object crates_button: Button\n        caption = \"Crates (sha2 + regex)\"\n        left = 16\n        top = 316\n        width = 250\n        height = 30\n        on Click = crates_click\n\n    object crates_label: Label\n        caption = \"Crate result appears here\"\n        left = 286\n        top = 322\n        width = 250\n        height = 20\n\n    object output_memo: Memo\n        read_only = True\n        left = 16\n        top = 364\n        width = 520\n        height = 190\n        scroll_bars = \"vertical\"\n        anchors = \"left,top,right,bottom\"\n";

/// `main.craw` of the `craw_rust_interop` template: handlers that call inline Rust and `src/rust/helpers.rs`.
pub const RUST_INTEROP_MAIN: &str = r##"# Craw and Rust in one program.
#
# Two ways to use Rust here, and both get rust-analyzer's completion, hover, go to definition and
# error checking in Final Forge:
#   1. inline Rust: a `rust:` block (it gives its last expression back) or an expression `®( ... )`;
#   2. Rust files: src/rust/helpers.rs is a module of the program. `from rust.helpers import ...`
#      makes its public functions callable from Craw; inline Rust can also name them (helpers::checksum).
# Try it: put the caret after `std::thread::` below, or after `helpers::`, and press Ctrl+Space.
import ui
from rust.helpers import checksum, new_gauge, gauge_push, gauge_report, word_counts, top_word, shout, sha256_hex, count_matches

# A top-level name that holds a Rust handle directly is not unwrapped when it is passed back to Rust in a
# compiled program, so the handle lives in a one-element list: gauges[0].
gauges = [new_gauge()]

def log(window, text):
    window.find("output_memo").append(text)

def checksum_click(sender):
    win = sender.form()
    text = win.find("input_edit").text
    # checksum() is written in Rust (src/rust/helpers.rs); an inline expression counts the characters.
    letters = ®(text.to_string().chars().count() as i64)
    log(win, f"checksum of '{text}' ({letters} characters) = {checksum(text)}")

def cores_click(sender):
    win = sender.form()
    # A block of Rust: its last expression is the value.
    cores = rust:
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        threads as i64
    log(win, f"This computer runs {cores} threads in parallel")

def gauge_click(sender):
    win = sender.form()
    # gauges[0] is a struct that lives in Rust; Craw only hands it from one Rust function to the next.
    gauge_push(gauges[0], len(win.find("input_edit").text) * 1.5)
    log(win, gauge_report(gauges[0]))

def words_click(sender):
    win = sender.form()
    text = win.find("input_edit").text
    counts = word_counts(text)
    best = top_word(text)
    log(win, f"{len(counts)} different words; most frequent: {best}; shouted: {shout(text)}")

# ---------------------------------------------------------------------------------------------
# The rest of the buttons show what is special about Craw itself, next to the Rust above.
# ---------------------------------------------------------------------------------------------

# Data classes: `data Name(fields)` gives a constructor, a printout, equality and match patterns.
data Reading(sensor, value)

def split_words(text):
    return text.split(" ")

def match_click(sender):
    win = sender.form()
    words = split_words(win.find("input_edit").text)
    readings = [Reading(w, len(w) * 4.0) for w in words]
    # Gather `xs..field` lists a field of every record; the mask `xs[.field > v]` filters records.
    names = readings..sensor
    long_ones = readings[.value > 16]
    long_names = long_ones..sensor
    log(win, f"gather: {names}; mask (value > 16): {long_names}")
    # `match` takes records, lists and literals apart, with guards.
    for r in readings:
        match r:
            case Reading(s, v) if v > 16:
                log(win, f"{s} is long")
            case Reading(s, _):
                log(win, f"{s} is short")

# Pipes, composition, partial application and broadcasting.
def square(x):
    return x * x

def add(a, b):
    return a + b

def show(x):
    return "got " + str(x)

def pipes_click(sender):
    win = sender.form()
    words = split_words(win.find("input_edit").text)
    even_squares = [1, 2, 3, 4, 5, 6] |> filter((_ % 2 == 0)) |> map(square) |> sum
    # A pipe feeds each word to the Rust checksum() of helpers.rs.
    sums = words |> map(checksum)
    inc_then_square = (_ + 1) >> square
    plus_ten = add$(_, 10)
    broadcast = [1, 2, 3] .+ 1
    composed = inc_then_square(3)
    shifted = plus_ten(5)
    log(win, f"sum of even squares {even_squares}; (3+1) squared {composed}; 5 plus ten {shifted}")
    log(win, f"Rust checksums through a pipe: {sums}; broadcast .+ 1: {broadcast}")
    skipped = None |?> show
    applied = 5 |?> show
    log(win, f"None-aware pipe: {skipped} and {applied}")

# Generators: `gen` and `yield` make lazy, even endless, sequences.
gen fibonacci():
    a = 0
    b = 1
    while True:
        yield a
        t = a + b
        a = b
        b = t

def take(g, n):
    out = []
    for i in range(n):
        out.append(next(g))
    return out

def generator_click(sender):
    win = sender.form()
    first = take(fibonacci(), 12)
    log(win, f"first 12 Fibonacci numbers, taken lazily from an endless generator: {first}")
    # Craw's list is a Vec<i64> inside the Rust block.
    total = rust:
        let numbers: Vec<i64> = first.clone().try_into_native::<Vec<i64>>().unwrap();
        numbers.iter().sum::<i64>()
    log(win, f"summed by Rust: {total}")

# Templates and macros introduce new statements at compile time.
template note(window, msg):
    log(window, "template: " + msg)

template repeat(times, body):
    _k = 0
    while _k < times:
        body
        _k = _k + 1

macro expect(window, cond, msg):
    if cond:
        window.find("output_memo").append("expect ok: " + msg)
    if not cond:
        window.find("output_memo").append("expect FAILED: " + msg)

def template_click(sender):
    win = sender.form()
    note(win, "called like a function")
    # The body is a block of its own, so it grows a list (an assignment there would be a new variable).
    laps = []
    repeat 3:
        laps.append(1)
    @expect(win, len(laps) == 3, "a block template ran its body three times")
    @expect(win, checksum("") == 0, "the Rust checksum of nothing is 0")

# Absence and failure are values: None, ??, ?., Ok and Err (the postfix `?` returns early
# from a compiled program; interpreted runs would abort, so this demo uses match instead).
def parse_digit(text):
    if len(text) != 1:
        return Err("not a single character: " + text)
    if text in "0123456789":
        return Ok(text)
    return Err("not a digit: " + text)

def describe(result):
    match result:
        case Ok(value):
            return "ok " + str(value)
        case Err(reason):
            return "error: " + reason

def errors_click(sender):
    win = sender.form()
    text = win.find("input_edit").text
    settings = {"theme": "dark"}
    first_char = describe(parse_digit(text[0:1]))
    whole = describe(parse_digit(text))
    log(win, f"first character: {first_char}; whole text: {whole}")
    seven = describe(parse_digit("7"))
    theme = settings.get("theme") ?? "light"
    font = settings.get("font") ?? "mono"
    log(win, f"digit: {seven}")
    log(win, f"?? gives defaults: theme {theme}, font {font}")

# Components are classes with published properties and multicast events (the designer lists them).
component Meter:
    published property label = ""
    event Alarm(sender, level)
    property level = 0
    def raise_to(self, n):
        self.level = n
        if n > 5:
            self.Alarm(self, n)

def component_click(sender):
    win = sender.form()
    meter = Meter()
    meter.label = "boiler"
    alarms = []
    meter.Alarm += (who, n) => alarms.append(n)
    meter.raise_to(3)
    meter.raise_to(9)
    meter.raise_to(12)
    log(win, f"{meter.label}: level {meter.level}; the Alarm event fired for {alarms}")

# Native matrices (a semicolon ends a row), element-wise dot operators and Python-style slices.
def matrix_click(sender):
    win = sender.form()
    m = [1, 2; 3, 4]
    doubled = m .* 2
    corner = m[1, 0]
    vals = [10, 20, 30, 40, 50]
    every_other = vals[::2]
    backwards = vals[::-1]
    log(win, f"matrix {m}; doubled {doubled}; m[1, 0] = {corner}")
    log(win, f"slices: {every_other} and {backwards}")

# Crates: craw.toml lists `sha2` and `regex` under [dependencies] (Cargo downloads them on the first
# build). helpers.rs uses both; the inline block below calls regex directly; Craw calls the helpers.
def crates_click(sender):
    win = sender.form()
    text = win.find("input_edit").text
    digest = sha256_hex(text)
    words = count_matches(text, "[a-z]+")
    # Inline Rust can name any crate of [dependencies] too.
    vowels = ®(regex::Regex::new("[aeiou]").unwrap().find_iter(&text.to_string()).count() as i64)
    summary = f"sha256 {digest[:12]}..., {words} words, {vowels} vowels"
    win.find("crates_label").caption = summary
    print(summary)
    log(win, f"crates (sha2, regex): {summary}")

def all_click(sender):
    for handler in [crates_click, checksum_click, cores_click, gauge_click, words_click, match_click, pipes_click, generator_click, template_click, errors_click, component_click, matrix_click]:
        handler(sender)

form = ui.load_form("main.crawform")
log(form, "Click a button: the first four run Rust, the others show Craw's own features.")
ui.run(form)
"##;

/// `src/rust/helpers.rs` of the `craw_rust_interop` template.
pub const RUST_INTEROP_HELPERS: &str = r##"//! Rust functions of this program. Craw calls them with `from rust.helpers import name`.
//!
//! This is a normal Rust file: rust-analyzer completes, checks and navigates it in Final Forge.
//! `use crate::CrawValue;` gives access to Craw's own value type when a function needs it.

use std::collections::HashMap;

use regex::Regex;
use sha2::{Digest, Sha256};

/// The SHA-256 of `text` as hex: `sha2` is a crates.io crate listed in craw.toml under [dependencies].
pub fn sha256_hex(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// How many times `pattern` (a `regex` crate pattern) matches in `text`.
pub fn count_matches(text: &str, pattern: &str) -> i64 {
    Regex::new(pattern).map_or(0, |re| re.find_iter(text).count() as i64)
}

/// A rolling checksum of `text`.
pub fn checksum(text: &str) -> i64 {
    text.bytes().fold(0i64, |sum, byte| (sum * 31 + byte as i64) % 1_000_007)
}

/// Collects numbers and describes them. Craw holds one without looking inside.
pub struct Gauge {
    samples: Vec<f64>,
}

impl Gauge {
    pub fn new() -> Self {
        Gauge { samples: Vec::new() }
    }

    pub fn push(&mut self, sample: f64) {
        self.samples.push(sample);
    }

    pub fn mean(&self) -> f64 {
        if self.samples.is_empty() {
            return 0.0;
        }
        self.samples.iter().sum::<f64>() / self.samples.len() as f64
    }

    pub fn max(&self) -> f64 {
        self.samples.iter().copied().fold(f64::MIN, f64::max)
    }
}

pub fn new_gauge() -> Gauge {
    Gauge::new()
}

pub fn gauge_push(gauge: &mut Gauge, sample: f64) {
    gauge.push(sample);
}

/// The text Craw shows: formatting done on the Rust side.
pub fn gauge_report(gauge: &Gauge) -> String {
    format!("{} sample(s), mean {:.2}, max {:.2}", gauge.samples.len(), gauge.mean(), gauge.max())
}

/// How often each word occurs (a Rust `HashMap` becomes a Craw dict).
pub fn word_counts(text: &str) -> HashMap<String, i64> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    counts
}

/// The most frequent word, if there is any text (an `Option` becomes a value or `None`).
pub fn top_word(text: &str) -> Option<String> {
    word_counts(text).into_iter().max_by_key(|(word, n)| (*n, std::cmp::Reverse(word.clone()))).map(|(word, _)| word)
}

pub fn shout(text: &str) -> String {
    format!("{}!", text.to_uppercase())
}
"##;

/// The sign-in form of the `craw_login_sample` template (the Craw tools' `templates/login-form`).
pub const LOGIN_FORM: &str = "# The login window: open it in the IDE designer, or run main.craw.\n# The code that goes with it is main.craw (the same name, the extension .craw):\n# its functions are the event handlers.\nobject LoginForm: Form\n    caption = \"Sign in\"\n    width = 340\n    height = 200\n    position = \"screen_center\"\n\n    object TitleLabel: Label\n        caption = \"Welcome back\"\n        left = 20\n        top = 14\n        width = 300\n        height = 24\n        font_size = 14\n        font_bold = True\n\n    object UserLabel: Label\n        caption = \"User name\"\n        left = 20\n        top = 56\n        width = 90\n        height = 17\n\n    object UserEdit: Edit\n        left = 120\n        top = 52\n        width = 200\n        height = 23\n        text_hint = \"your name\"\n\n    object PasswordLabel: Label\n        caption = \"Password\"\n        left = 20\n        top = 88\n        width = 90\n        height = 17\n\n    object PasswordEdit: Edit\n        left = 120\n        top = 84\n        width = 200\n        height = 23\n        password_char = \"*\"\n\n    object MessageLabel: Label\n        left = 20\n        top = 122\n        width = 300\n        height = 17\n        font_color = \"#AA0000\"\n\n    object LoginButton: Button\n        caption = \"Log in\"\n        left = 120\n        top = 150\n        width = 90\n        height = 28\n        default = True\n        on Click = login_click\n\n    object CancelButton: Button\n        caption = \"Cancel\"\n        left = 230\n        top = 150\n        width = 90\n        height = 28\n        cancel = True\n        on Click = cancel_click\n";

/// `main.craw` of the `craw_login_sample` template: the handlers of main.crawform and the program.
pub const LOGIN_MAIN: &str = r#"# A sign-in window, designed in main.crawform and run here.
#
# Open main.crawform in Final Forge's form designer (F12 shows its text); double-click an event there
# to jump to its handler in this file, or to write a new one. F9 builds and runs the program.
import ui

def valid_login(user, password):
    # Returns a message when the input is not acceptable, else None.
    if user.strip() == "":
        return "Please enter your user name."
    if len(password) < 6:
        return "The password needs at least 6 characters."
    return None

def login_click(sender):
    window = sender.form()
    user = window.find("UserEdit").text
    password = window.find("PasswordEdit").text
    problem = valid_login(user, password)
    message = window.find("MessageLabel")
    if problem != None:
        message.caption = problem
        window.find("UserEdit").focus()
        return None
    message.caption = ""
    ui.message("Welcome, " + user + "!", "Signed in")
    window.close()

def cancel_click(sender):
    sender.form().close()

form = ui.load_form("main.crawform")
ui.run(form)
"#;

/// File > New Form in a Craw project: `src/formN.crawform` and its `formN.craw` (the handlers).
pub fn add_form_to_project(dir: &Path) -> std::io::Result<PathBuf> {
    // Beside the program's entry file: `ui.load_form("formN.crawform")` is relative to where the program runs.
    let src = super::craw::entry_of(dir)
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| dir.join("src"));
    std::fs::create_dir_all(&src)?;
    let mut n = 1;
    let name = loop {
        let name = format!("Form{n}");
        let stem = name.to_ascii_lowercase();
        if !src.join(format!("{stem}.crawform")).exists()
            && !src.join(format!("{stem}.craw")).exists()
        {
            break name;
        }
        n += 1;
    };
    let stem = name.to_ascii_lowercase();
    let form = src.join(format!("{stem}.crawform"));
    std::fs::write(
        &form,
        format!(
            "# {name}. Open it in the form designer; F12 shows this text.\nobject {name}: Form\n    caption = \"{name}\"\n    left = 200\n    top = 120\n    width = 480\n    height = 360\n"
        ),
    )?;
    std::fs::write(
        src.join(format!("{stem}.craw")),
        format!(
            "# The event handlers of {name} ({stem}.crawform). Double-click an event in the designer to add one.\nimport ui\n\ndef show_{stem}():\n    # Shows the form and returns when it is closed.\n    form = ui.load_form(\"{stem}.crawform\")\n    ui.run(form)\n"
        ),
    )?;
    Ok(form)
}

/// The marker lines of the form code a designer keeps in the paired `.craw`.
pub const GENERATED_START: &str = "# --- form code: generated from";
pub const GENERATED_END: &str = "# --- end of form code ---";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn craw_names_new_components_in_lower_case() {
        assert!(CrawUnits.lowercase_names());
        assert!(
            BUTTON_DEMO_FORM.contains("object button1: Button")
                && BUTTON_DEMO_FORM.contains("object label1: Label")
        );
        assert!(BUTTON_DEMO_MAIN.contains("find(\"label1\")"));
        assert!(BUTTON_DEMO_MAIN.contains("form.find(\"label1\").caption = \"Set by OnCreate\""));
        assert!(EMPTY_MAIN.contains("form.caption = \"Form1 - set by OnCreate\""));
    }

    pub(crate) fn sample_classes() -> Classes {
        let prop = |n: &str, t: &str, d: Json| json!({ "name": n, "type": t, "published": true, "readonly": false, "default": d, "docs": null });
        let control = json!({
            "name": "Control", "component": true, "bases": [], "uri": "file:///p/ui.craw",
            "allProperties": [prop("left", "Int", json!(0)), prop("top", "Int", json!(0)), prop("width", "Int", json!(0)), prop("height", "Int", json!(0)), prop("caption", "String", json!(""))],
            "allEvents": [{ "name": "Click", "params": ["sender"] }],
            "allMethods": [{ "name": "add_child" }],
        });
        let button = json!({
            "name": "Button", "component": true, "bases": ["Control"], "uri": "file:///p/ui.craw",
            "allProperties": [prop("left", "Int", json!(0)), prop("top", "Int", json!(0)), prop("width", "Int", json!(0)), prop("height", "Int", json!(0)), prop("caption", "String", json!("")), prop("default", "Bool", json!(false)), prop("size", "Float", json!(1.5))],
            "allEvents": [{ "name": "Click", "params": ["sender"] }],
            "allMethods": [],
        });
        let form = json!({
            "name": "Form", "component": true, "bases": ["Control"], "uri": "file:///p/ui.craw",
            "allProperties": [prop("width", "Int", json!(0)), prop("height", "Int", json!(0)), prop("title", "String", json!(""))],
            "allEvents": [], "allMethods": [{ "name": "add_child" }],
        });
        Classes::from_json(&[control, button, form])
    }

    fn obj(name: &str, class: &str, props: &[(&str, Json)], children: Vec<Obj>) -> Obj {
        Obj {
            name: name.into(),
            class: class.into(),
            props: props
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            events: Default::default(),
            children,
        }
    }

    #[test]
    fn classes_read_geometry_properties_apart() {
        crate::register();
        let c = sample_classes();
        let b = c.get("Button");
        assert_eq!(
            b.geom,
            Geom {
                left: Some("left".into()),
                top: Some("top".into()),
                width: Some("width".into()),
                height: Some("height".into())
            }
        );
        assert!(
            b.props
                .iter()
                .any(|p| p.name == "caption" && p.kind == PropKind::Str && p.ccl == "Caption")
        );
        assert!(
            b.props
                .iter()
                .any(|p| p.name == "size" && p.kind == PropKind::Float)
        );
        assert!(b.props.iter().all(|p| p.name != "width"));
        assert_eq!(b.look, Look::Button);
        assert_eq!(b.events[0].ccl, "OnClick");
        assert!(c.get("Form").container && !b.container);
        assert_eq!(
            c.palette(Some("Form")),
            vec![("Standard".to_string(), vec!["Button".to_string()])]
        );
    }

    #[test]
    fn the_projection_places_what_the_file_does_not() {
        crate::register();
        let c = sample_classes();
        let form = obj(
            "F",
            "Form",
            &[("title", json!("T"))],
            vec![
                obj(
                    "A",
                    "Button",
                    &[
                        ("left", json!(40)),
                        ("top", json!(30)),
                        ("caption", json!("OK")),
                    ],
                    vec![],
                ),
                obj("B", "Button", &[], vec![]),
            ],
        );
        let rfm = to_rfm(&form, &c);
        assert!(
            rfm.starts_with("object F: Form\n  Width = 480\n  Height = 360\n  Title = 'T'\n"),
            "{rfm}"
        );
        assert!(rfm.contains("object A: Button\n    Left = 40\n    Top = 30\n    Width = 88\n    Height = 28\n    Caption = 'OK'\n"), "{rfm}");
        // B is stacked under A (12 + 28 + 8).
        assert!(
            rfm.contains("object B: Button\n    Left = 12\n    Top = 48\n"),
            "{rfm}"
        );
        ccl::rfm::check_syntax(&rfm).unwrap();
    }

    #[test]
    fn a_move_and_a_new_caption_are_two_set_property_ops() {
        crate::register();
        let c = sample_classes();
        let before = project(
            &obj(
                "F",
                "Form",
                &[],
                vec![obj(
                    "A",
                    "Button",
                    &[("left", json!(40)), ("top", json!(30))],
                    vec![],
                )],
            ),
            &c,
        );
        let mut after = before.clone();
        after.children[0].props.insert("left".into(), json!(50));
        after.children[0]
            .props
            .insert("caption".into(), json!("Go"));
        let file = obj(
            "F",
            "Form",
            &[],
            vec![obj(
                "A",
                "Button",
                &[("left", json!(40)), ("top", json!(30))],
                vec![],
            )],
        );
        let ops = diff(&before, &after, &file, &c);
        assert_eq!(
            ops,
            vec![
                json!({"op":"setProperty","path":["F","A"],"name":"caption","value":"Go"}),
                json!({"op":"setProperty","path":["F","A"],"name":"left","value":50})
            ]
        );
    }

    #[test]
    fn back_to_the_default_removes_the_property_that_was_in_the_file() {
        crate::register();
        let c = sample_classes();
        let file = obj(
            "F",
            "Form",
            &[],
            vec![obj("A", "Button", &[("caption", json!("OK"))], vec![])],
        );
        let before = project(&file, &c);
        let mut after = before.clone();
        after.children[0].props.insert("caption".into(), json!(""));
        assert_eq!(
            diff(&before, &after, &file, &c),
            vec![json!({"op":"removeProperty","path":["F","A"],"name":"caption"})]
        );
    }

    #[test]
    fn adding_renaming_moving_removing_and_ordering() {
        crate::register();
        let c = sample_classes();
        let file = obj(
            "F",
            "Form",
            &[],
            vec![
                obj("P", "Form", &[], vec![]),
                obj("A", "Button", &[], vec![]),
                obj("B", "Button", &[], vec![]),
            ],
        );
        let before = project(&file, &c);
        // A renamed to Ok, B moved under P, a new Cancel added at the front.
        let mut after = before.clone();
        after.children[1].name = "Ok".into();
        let b = after.children.remove(2);
        after.children[0].children.push(b);
        let mut cancel = project(&obj("Cancel", "Button", &[], vec![]), &c);
        cancel.props.insert("caption".into(), json!("Cancel"));
        after.children.insert(0, cancel);
        let ops = diff(&before, &after, &file, &c);
        let kinds: Vec<&str> = ops.iter().map(|o| o["op"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "renameComponent",
                "addComponent",
                "moveComponent",
                "reorderComponent",
                "setProperty"
            ],
            "{ops:?}"
        );
        assert_eq!(ops[0]["path"], json!(["F", "A"]));
        assert_eq!(ops[2]["newParent"], json!(["F", "P"]));
        assert_eq!(
            ops[3],
            json!({"op":"reorderComponent","path":["F","Cancel"],"index":0})
        );
        let removed = {
            let mut a2 = before.clone();
            a2.children.remove(2);
            diff(&before, &a2, &file, &c)
        };
        assert_eq!(
            removed,
            vec![json!({"op":"removeComponent","path":["F","B"]})]
        );
    }

    #[test]
    fn event_wiring_is_a_bind_event_op() {
        crate::register();
        let c = sample_classes();
        let file = obj("F", "Form", &[], vec![obj("A", "Button", &[], vec![])]);
        let before = project(&file, &c);
        let mut after = before.clone();
        after.children[0]
            .events
            .insert("Click".into(), Some("a_click".into()));
        assert_eq!(
            diff(&before, &after, &file, &c),
            vec![json!({"op":"bindEvent","path":["F","A"],"event":"Click","handler":"a_click"})]
        );
        assert!(diff(&before, &before, &file, &c).is_empty());
    }

    #[test]
    fn the_form_templates_write_a_project_and_a_new_form() {
        crate::register();
        use crate::lang::Language;
        let dir = std::env::temp_dir().join(format!("rs-crawtpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let main = crate::lang::craw::Craw
            .create_from_template("craw_application", &dir)
            .unwrap();
        assert_eq!(main, dir.join("main.crawform"));
        assert!(
            std::fs::read_to_string(dir.join("craw.toml"))
                .unwrap()
                .contains("entry = \"main.craw\"")
        );
        assert!(
            std::fs::read_to_string(dir.join("main.craw"))
                .unwrap()
                .contains("ui.load_form(\"main.crawform\")")
        );
        // The application is an empty Form1, like the other languages'; the sign-in form is a separate sample.
        let form = std::fs::read_to_string(dir.join("main.crawform")).unwrap();
        assert!(
            form.contains("object Form1: Form")
                && form.contains("caption = \"Form1\"")
                && !form.contains("Button")
                && !form.contains("Label"),
            "{form}"
        );
        assert!(
            !std::fs::read_to_string(dir.join("main.craw"))
                .unwrap()
                .contains("login")
        );
        let sample = std::env::temp_dir().join(format!("rs-crawlogin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sample);
        crate::lang::craw::Craw
            .create_from_template("craw_login_sample", &sample)
            .unwrap();
        assert!(
            std::fs::read_to_string(sample.join("main.crawform"))
                .unwrap()
                .contains("object LoginForm: Form")
        );
        let _ = std::fs::remove_dir_all(&sample);
        let f = add_form_to_project(&dir).unwrap();
        assert_eq!(f, dir.join("form1.crawform"));
        assert!(
            std::fs::read_to_string(dir.join("form1.craw"))
                .unwrap()
                .contains("def show_form1")
        );
        assert_eq!(
            add_form_to_project(&dir).unwrap(),
            dir.join("form2.crawform")
        );
        assert!(
            crate::lang::craw::Craw
                .templates()
                .iter()
                .any(|t| t.key == "craw_application" && t.form)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pascal_and_event_names_follow_ccl_conventions() {
        crate::register();
        assert_eq!(pascal("max_value"), "MaxValue");
        assert_eq!(event_ccl_name("Click"), "OnClick");
        assert_eq!(event_ccl_name("OnClose"), "OnClose");
        assert_eq!(snake("Button1Click"), "button1_click");
        assert_eq!(parse_any("12"), json!(12));
        assert_eq!(parse_any("None"), Json::Null);
        assert_eq!(parse_any("\"x\""), json!("x"));
        assert_eq!(color_text(color_of(&json!("#10ff20")).unwrap()), "#10ff20");
        assert_eq!(
            component_at_line(
                "object F: Form\n    object A: Button\n        caption = 1\n",
                2
            )
            .as_deref(),
            Some("A")
        );
    }

    #[test]
    fn the_code_file_gets_stubs_with_the_events_parameters() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-crawunits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let unit = dir.join("main.craw");
        let _ = std::fs::remove_file(&unit);
        remember_handler_params("a_click", vec!["sender".into(), "x".into()]);
        let u = CrawUnits;
        let line = u
            .add_handler(&unit, "F", "a_click", "Click", "()", "")
            .unwrap();
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            text.contains("def a_click(sender, x):\n    return None\n"),
            "{text}"
        );
        assert_eq!(text.lines().nth(line - 1).unwrap().trim(), "return None");
        // Again: found, not repeated.
        u.add_handler(&unit, "F", "a_click", "Click", "()", "")
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&unit)
                .unwrap()
                .matches("def a_click")
                .count(),
            1
        );
        assert!(!u.handler_has_code(&unit, "a_click"));
        assert!(u.remove_handler(&unit, "a_click").unwrap());
        assert!(!std::fs::read_to_string(&unit).unwrap().contains("a_click"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
