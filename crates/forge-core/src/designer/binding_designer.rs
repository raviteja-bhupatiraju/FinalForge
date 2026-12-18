//! The Bindings Designer's model (FireMonkey's LiveBindings Designer): a
//! diagram of a form's bindings built on the UML diagrams' scene, layout,
//! view and export ([`super::uml`]).
//!
//! * Boxes: the form's datasets and data sources (rows: their fields),
//!   binding sources (rows: their items' properties), and the components
//!   that take part in a binding or were asked for ("Bind Visually"; rows:
//!   their bindable properties, only the bound ones until "... N more" is
//!   clicked).  A list source and a list control have a `*` row: the list.
//! * Lines: from the source's row to the target's row, by mode (one-way
//!   arrow, two-way double arrow, to-source), list bindings and templates
//!   drawn apart, broken ones in red.
//! * Layout: the layered layout on its side (sources left, targets
//!   right); boxes the user moved keep their place, remembered per form in
//!   `.forge/bindings/<form>.json` (beside the project's other diagrams,
//!   never in the code).
//!
//! Design-time only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::graphics::TextMetrics;
use ccl::reflect::Reflect;
use ccl::types::{Point, Size};
use serde::{Deserialize, Serialize};

use super::bindings as b;
use super::uml::diagram::DiagramKind;
use super::uml::layout::{self, LEdge, LNode, LayoutOptions};
use super::uml::links::{self, RowRef};
use super::uml::scene::{Edge, EdgeKind, Node, NodeKind, Row, Scene};

/// How much of a box shows: the 3-state control of its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoxState {
    /// The header only (lines attach to it).
    Collapsed,
    /// A few key properties, and any that are bound.
    Key,
    /// Every property (up to the row limit, then "+k more rows").
    All,
}

impl BoxState {
    pub const EVERY: [BoxState; 3] = [BoxState::Collapsed, BoxState::Key, BoxState::All];

    /// Collapsed, then key, then all, then collapsed again.
    pub fn next(self) -> BoxState {
        match self {
            BoxState::Collapsed => BoxState::Key,
            BoxState::Key => BoxState::All,
            BoxState::All => BoxState::Collapsed,
        }
    }

    pub fn index(self) -> usize {
        match self {
            BoxState::Collapsed => 0,
            BoxState::Key => 1,
            BoxState::All => 2,
        }
    }

    pub fn from_index(i: usize) -> BoxState {
        Self::EVERY[i.min(2)]
    }

    pub fn caption(self) -> &'static str {
        match self {
            BoxState::Collapsed => "Collapsed (header only)",
            BoxState::Key => "Key properties",
            BoxState::All => "All properties",
        }
    }
}

/// Rows a box shows before "+k more rows" (the view's height lowers it).
pub const DEFAULT_ROW_CAP: usize = 16;
/// Key properties of a data box (a data source or binding source) shown
/// besides the bound fields.
pub const KEY_FIELDS: usize = 6;

/// What the designer remembers of a form: where boxes were put, which
/// components show, which show all their members.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BindingsLayout {
    pub version: u32,
    /// The form's name.
    pub form: String,
    /// Top-left corners of the boxes the user moved, by component name.
    pub positions: BTreeMap<String, (i32, i32)>,
    /// Components shown although they are not bound ("Bind Visually").
    pub shown: Vec<String>,
    /// Components hidden from the diagram.
    pub hidden: Vec<String>,
    /// Components showing every member, not only the bound ones.
    pub expanded: Vec<String>,
    pub zoom: f64,
    /// Components showing their common properties (Text, Checked, Value,
    /// Enabled, Visible, Items...) besides the bound ones.
    pub common: Vec<String>,
    /// Components folded to their header (lines attach to it).
    pub collapsed: Vec<String>,
    /// Components opened although a big form folds all but the selected.
    pub opened: Vec<String>,
    /// How much each box shows (the header's 3-state control), by component
    /// name; a box without an entry shows as before (the bound rows, or the
    /// common ones, or all by the lists above).
    pub states: BTreeMap<String, BoxState>,
    /// Properties pinned as key ones, by class name, besides the class's own.
    pub key_pins: BTreeMap<String, Vec<String>>,
    /// Properties unpinned from the key ones, by class name.
    pub key_unpins: BTreeMap<String, Vec<String>>,
    /// Not kept in the file: the components showing every row past the row
    /// limit, and the row limit the view's height allows (0: default).
    #[serde(skip)]
    pub uncapped: Vec<String>,
    #[serde(skip)]
    pub row_cap: usize,
    /// Not kept in the file: the type-to-filter text, the focus component
    /// (only it and what it is bound to show), "only bound" and the
    /// components selected on the form.
    #[serde(skip)]
    pub filter: String,
    #[serde(skip)]
    pub focus: Option<String>,
    #[serde(skip)]
    pub bound_only: bool,
    /// Only the common (published) properties of components, besides the
    /// bound ones; "... more" stays out of the way.
    #[serde(skip)]
    pub common_only: bool,
    #[serde(skip)]
    pub selected: Vec<String>,
}

/// A form with more boxes than this folds the ones not selected, opened or
/// focused to their headers.
pub const COLLAPSE_AFTER: usize = 12;

/// The properties worth offering first for a component of `class`.
pub fn common_props(class: &str) -> &'static [&'static str] {
    match class {
        "Edit" | "MaskEdit" | "Memo" | "RichEdit" => {
            &["Text", "Lines", "Enabled", "Visible", "ReadOnly"]
        }
        "Label" | "StaticText" | "Button" | "BitBtn" | "SpeedButton" | "Panel" | "GroupBox" => {
            &["Caption", "Enabled", "Visible", "Hint"]
        }
        "CheckBox" | "RadioButton" | "ToggleSwitch" => {
            &["Checked", "State", "Caption", "Enabled", "Visible"]
        }
        "ListBox" | "ComboBox" | "CheckListBox" | "RadioGroup" => {
            &["Items", "ItemIndex", "Text", "Enabled", "Visible"]
        }
        "TrackBar" | "ProgressBar" | "SpinEdit" | "ScrollBar" => {
            &["Position", "Value", "Min", "Max", "Enabled", "Visible"]
        }
        "DateTimePicker" | "DatePicker" | "TimePicker" => {
            &["Date", "Time", "DateTime", "Enabled", "Visible"]
        }
        "Image" | "Shape" => &["Visible", "Hint", "Color"],
        _ => &[
            "Text",
            "Caption",
            "Checked",
            "Value",
            "Items",
            "ItemIndex",
            "Position",
            "Enabled",
            "Visible",
        ],
    }
}

/// Whether member `path` is one of `class`'s common properties.
pub fn is_common(class: &str, path: &str) -> bool {
    common_props(class)
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
}

/// The key properties of component `id` of `class`, most important first:
/// the ones the library declares (`#[meta(key = true)]`, a package's
/// registration, the library's table: [`ccl::component::ComponentAccess::key_properties`]),
/// else the hand-written [`common_props`] table.
pub fn key_names(app: &App, id: ComponentId, class: &str) -> Vec<String> {
    let lib = app
        .get_dyn(id)
        .map(|c| c.key_properties())
        .unwrap_or_default();
    if lib.is_empty() {
        common_props(class).iter().map(|s| s.to_string()).collect()
    } else {
        lib
    }
}

/// Whether `class` has key properties from the library (not the fallback).
pub fn has_library_keys(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id)
        .is_some_and(|c| !c.key_properties().is_empty())
}

/// Rows a box may show for a view `view_h` pixels high (at zoom 1) with rows
/// `row_h` apart: what fits under the header, within 8..=[`DEFAULT_ROW_CAP`]
/// (a box that long is plenty; "+k more rows" shows the rest).
pub fn viewport_cap(view_h: i32, row_h: i32) -> usize {
    (((view_h - 70) / row_h.max(1)).max(0) as usize).clamp(8, DEFAULT_ROW_CAP)
}

/// Cuts `rows` (each with a priority: 0 a row a line uses, 1 a key
/// property, 2 any other) to `cap`: every row of priority 0 stays, then the
/// earliest of priority 1, then of 2; the rows keep their order.  How many
/// were left out.
pub fn cap_rows<T>(rows: Vec<(T, u8)>, cap: usize) -> (Vec<T>, usize) {
    if rows.len() <= cap {
        return (rows.into_iter().map(|r| r.0).collect(), 0);
    }
    let mut room = cap.saturating_sub(rows.iter().filter(|r| r.1 == 0).count());
    let mut keep = vec![false; rows.len()];
    for level in 0..=2u8 {
        for (i, r) in rows.iter().enumerate() {
            if r.1 == level && (level == 0 || room > 0) {
                keep[i] = true;
                if level > 0 {
                    room -= 1;
                }
            }
        }
    }
    let hidden = keep.iter().filter(|k| !**k).count();
    (
        rows.into_iter()
            .zip(keep)
            .filter(|(_, k)| *k)
            .map(|(r, _)| r.0)
            .collect(),
        hidden,
    )
}

/// Where the boxes dropped from the Structure view go: a grid of up to four
/// columns from `origin` (the drop point, diagram coordinates), each box
/// `gap` from the next, rows as tall as their tallest box.
pub fn drop_positions(sizes: &[Size], origin: Point, gap: i32) -> Vec<Point> {
    let n = sizes.len();
    let cols = match n {
        0 => 1,
        1..=2 => n,
        3..=6 => 3,
        _ => 4,
    };
    let mut out = Vec::with_capacity(n);
    let mut col_w = vec![0; cols];
    for (i, s) in sizes.iter().enumerate() {
        col_w[i % cols] = col_w[i % cols].max(s.cx);
    }
    let mut y = origin.y;
    for row in sizes.chunks(cols) {
        let mut x = origin.x;
        for (c, s) in row.iter().enumerate() {
            out.push(Point::new(x, y));
            x += col_w[c] + gap;
            let _ = s;
        }
        y += row.iter().map(|s| s.cy).max().unwrap_or(0) + gap;
    }
    out
}

impl BindingsLayout {
    pub fn new(form: &str) -> Self {
        BindingsLayout {
            version: 1,
            form: form.to_string(),
            zoom: 1.0,
            ..Default::default()
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut l: BindingsLayout = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if l.zoom <= 0.0 {
            l.zoom = 1.0;
        }
        Ok(l)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            path,
            serde_json::to_string_pretty(self).unwrap_or_default() + "\n",
        )
        .map_err(|e| e.to_string())
    }

    fn has(list: &[String], name: &str) -> bool {
        list.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    /// Shows `name` (and all its members when `all`).
    pub fn show(&mut self, name: &str, all: bool) {
        self.hidden.retain(|n| !n.eq_ignore_ascii_case(name));
        if !Self::has(&self.shown, name) {
            self.shown.push(name.to_string());
        }
        if all && !Self::has(&self.expanded, name) {
            self.expanded.push(name.to_string());
        }
    }

    pub fn hide(&mut self, name: &str) {
        self.shown.retain(|n| !n.eq_ignore_ascii_case(name));
        if !Self::has(&self.hidden, name) {
            self.hidden.push(name.to_string());
        }
    }

    /// All members of `name`, or only the bound ones.
    pub fn toggle_expanded(&mut self, name: &str) {
        if Self::has(&self.expanded, name) {
            self.expanded.retain(|n| !n.eq_ignore_ascii_case(name));
        } else {
            self.expanded.push(name.to_string());
        }
    }

    pub fn is_expanded(&self, name: &str) -> bool {
        Self::has(&self.expanded, name)
    }

    pub fn is_common(&self, name: &str) -> bool {
        Self::has(&self.common, name)
    }

    /// Shows `name` with its common properties.
    pub fn show_common(&mut self, name: &str) {
        self.show(name, false);
        if !Self::has(&self.common, name) {
            self.common.push(name.to_string());
        }
    }

    /// The "... more" row: linked only, then the common properties, then
    /// every member, then linked only again.
    pub fn cycle_members(&mut self, name: &str) {
        if Self::has(&self.expanded, name) {
            self.expanded.retain(|n| !n.eq_ignore_ascii_case(name));
            self.common.retain(|n| !n.eq_ignore_ascii_case(name));
        } else if Self::has(&self.common, name) {
            self.expanded.push(name.to_string());
        } else {
            self.common.push(name.to_string());
        }
    }

    /// Whether the box of `name` is folded, `big` telling that the form has
    /// more boxes than [`COLLAPSE_AFTER`].
    pub fn is_collapsed(&self, name: &str, big: bool) -> bool {
        if let Some(s) = self.explicit_state(name) {
            return s == BoxState::Collapsed;
        }
        if Self::has(&self.collapsed, name) {
            return true;
        }
        if !big
            || Self::has(&self.opened, name)
            || Self::has(&self.selected, name)
            || Self::has(&self.expanded, name)
            || Self::has(&self.common, name)
        {
            return false;
        }
        !self
            .focus
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(name))
    }

    /// Folds or opens the box of `name` (`now`: how it shows now).
    pub fn toggle_collapsed(&mut self, name: &str, now: bool) {
        if self.explicit_state(name).is_some() {
            self.set_state(
                name,
                if now {
                    BoxState::Key
                } else {
                    BoxState::Collapsed
                },
            );
            return;
        }
        self.collapsed.retain(|n| !n.eq_ignore_ascii_case(name));
        self.opened.retain(|n| !n.eq_ignore_ascii_case(name));
        if now {
            self.opened.push(name.to_string());
        } else {
            self.collapsed.push(name.to_string());
        }
    }

    fn state_key(&self, name: &str) -> Option<&String> {
        self.states.keys().find(|k| k.eq_ignore_ascii_case(name))
    }

    /// The state the user gave the box of `name` (`None`: it shows as it
    /// did before the 3-state control).
    pub fn explicit_state(&self, name: &str) -> Option<BoxState> {
        self.state_key(name)
            .and_then(|k| self.states.get(k))
            .copied()
    }

    /// The state the box of `name` shows in: the user's, else collapsed when
    /// `folded`, all when it shows every member (or `all_default`), else key.
    pub fn box_state(&self, name: &str, folded: bool, all_default: bool) -> BoxState {
        if let Some(s) = self.explicit_state(name) {
            return s;
        }
        if folded {
            BoxState::Collapsed
        } else if Self::has(&self.expanded, name) || all_default {
            BoxState::All
        } else {
            BoxState::Key
        }
    }

    /// Gives the box of `name` a state.
    pub fn set_state(&mut self, name: &str, s: BoxState) {
        if let Some(k) = self.state_key(name).cloned() {
            self.states.remove(&k);
        }
        self.states.insert(name.to_string(), s);
    }

    /// Gives every box of `names` a state.
    pub fn set_states(&mut self, names: &[String], s: BoxState) {
        for n in names {
            self.set_state(n, s);
        }
    }

    /// Goes on to the next state from `now`; the new state.
    pub fn cycle_state(&mut self, name: &str, now: BoxState) -> BoxState {
        let s = now.next();
        self.set_state(name, s);
        s
    }

    /// The key properties of `class` given its library list: the library's
    /// (or the fallback), the pinned ones added, the unpinned removed.
    pub fn key_set(&self, class: &str, library: &[String]) -> Vec<String> {
        let mut out: Vec<String> = library.to_vec();
        let find = |m: &BTreeMap<String, Vec<String>>| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(class))
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        for p in find(&self.key_pins) {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(&p)) {
                out.push(p);
            }
        }
        let unpinned = find(&self.key_unpins);
        out.retain(|o| !unpinned.iter().any(|u| u.eq_ignore_ascii_case(o)));
        out
    }

    /// Pins (`pin`) or unpins `prop` as a key property of `class`; `library`
    /// is the class's own list.
    pub fn set_key(&mut self, class: &str, prop: &str, pin: bool, library: &[String]) {
        let own = library.iter().any(|o| o.eq_ignore_ascii_case(prop));
        let list = |m: &mut BTreeMap<String, Vec<String>>, add: bool| {
            let key = m
                .keys()
                .find(|k| k.eq_ignore_ascii_case(class))
                .cloned()
                .unwrap_or_else(|| class.to_string());
            let v = m.entry(key.clone()).or_default();
            v.retain(|p| !p.eq_ignore_ascii_case(prop));
            if add {
                v.push(prop.to_string());
            }
            if v.is_empty() {
                m.remove(&key);
            }
        };
        // A class's own key property is unpinned by listing it, pinned again by
        // taking it off the list; others are pinned by listing them.
        list(&mut self.key_unpins, !pin && own);
        list(&mut self.key_pins, pin && !own);
    }

    /// Whether the box of `name` shows every row of a long list.
    pub fn is_uncapped(&self, name: &str) -> bool {
        Self::has(&self.uncapped, name)
    }

    /// Shows all rows of the box of `name`, or cuts it at the row limit.
    pub fn toggle_uncapped(&mut self, name: &str) {
        if Self::has(&self.uncapped, name) {
            self.uncapped.retain(|n| !n.eq_ignore_ascii_case(name));
        } else {
            self.uncapped.push(name.to_string());
        }
    }

    /// A component renamed: what is remembered of it follows.
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(p) = self.positions.remove(old) {
            self.positions.insert(new.to_string(), p);
        }
        if let Some(k) = self.state_key(old).cloned()
            && let Some(v) = self.states.remove(&k)
        {
            self.states.insert(new.to_string(), v);
        }
        for list in [
            &mut self.shown,
            &mut self.hidden,
            &mut self.expanded,
            &mut self.common,
            &mut self.collapsed,
            &mut self.opened,
            &mut self.uncapped,
        ] {
            for n in list.iter_mut() {
                if n.eq_ignore_ascii_case(old) {
                    *n = new.to_string();
                }
            }
        }
    }
}

/// Where the layout of form `form_file` (or of form `form` when it has no
/// file yet) is kept: `<project>/.forge/bindings/<form>.json`, the form's
/// folder standing in for a project.  `None`: nowhere (a new form).
pub fn layout_path(project: Option<&Path>, form_file: Option<&Path>) -> Option<PathBuf> {
    let file = form_file?;
    let base = project
        .map(Path::to_path_buf)
        .or_else(|| file.parent().map(Path::to_path_buf))?;
    let stem = file.file_stem()?.to_string_lossy().to_string();
    Some(
        base.join(".forge")
            .join("bindings")
            .join(format!("{stem}.json")),
    )
}

fn name_of(app: &App, id: ComponentId) -> String {
    app.get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

fn ref_of(app: &App, id: ComponentId, prop: &str) -> Option<ComponentId> {
    app.get_dyn(id)?.get_prop(prop)?.as_ref().flatten()
}

fn text_of(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .and_then(|c| c.get_prop(prop))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

/// A box's kind.
pub fn node_kind(app: &App, id: ComponentId) -> NodeKind {
    match app.get_dyn(id) {
        Some(c) if c.class_name() == "BindingSource" => NodeKind::Source,
        Some(c) if c.as_data_set().is_some() || c.class_name() == "DataSource" => NodeKind::Data,
        _ => NodeKind::Component,
    }
}

/// The port of a list's own row.
pub const LIST_PORT: &str = "*";

/// One end of a binding: the component and the member it uses.
struct End {
    id: ComponentId,
    port: String,
}

/// A binding's two ends and how its line looks.
struct Link {
    binding: ComponentId,
    from: End,
    to: End,
    kind: EdgeKind,
    alert: bool,
}

/// The form's bindings as lines.
fn links_of(app: &App, root: ComponentId) -> Vec<Link> {
    let mut out = Vec::new();
    for bid in b::form_bindings(app, root) {
        let (Some(s), Some(t)) = (ref_of(app, bid, "Source"), ref_of(app, bid, "Target")) else {
            continue;
        };
        let list = app
            .get_dyn(bid)
            .is_some_and(|c| c.class_name() == "ListBinding");
        let (from, to, kind) = if list {
            (
                End {
                    id: s,
                    port: LIST_PORT.into(),
                },
                End {
                    id: t,
                    port: LIST_PORT.into(),
                },
                EdgeKind::ListLink,
            )
        } else {
            let path = text_of(app, bid, "SourcePath");
            let kind = if path.contains('{') {
                EdgeKind::TemplateLink
            } else {
                match text_of(app, bid, "Mode").as_str() {
                    "bmTwoWay" | "" => EdgeKind::TwoWay,
                    "bmOneWayToSource" => EdgeKind::ToSource,
                    _ => EdgeKind::OneWay,
                }
            };
            let port = if path.trim().is_empty() {
                LIST_PORT.to_string()
            } else {
                path.trim().to_string()
            };
            (
                End { id: s, port },
                End {
                    id: t,
                    port: text_of(app, bid, "TargetProperty"),
                },
                kind,
            )
        };
        out.push(Link {
            binding: bid,
            from,
            to,
            kind,
            alert: b::binding_status(app, bid).is_some(),
        });
    }
    out
}

/// The members a box of `id` offers: a data source's fields, a binding
/// source's item properties, a component's bindable property paths.
pub fn members(app: &App, id: ComponentId) -> Vec<String> {
    match node_kind(app, id) {
        NodeKind::Data | NodeKind::Source => b::path_candidates(app, id),
        _ => app
            .get_dyn(id)
            .map(|c| super::editors2::binding::property_paths(c.as_component() as &dyn Reflect))
            .unwrap_or_default(),
    }
}

/// The scene of form `root`'s bindings, laid out (and placed where
/// `layout` remembers).
pub fn bindings_scene(
    app: &App,
    root: ComponentId,
    layout: &BindingsLayout,
    m: &dyn TextMetrics,
) -> Scene {
    let links = links_of(app, root);
    let hidden = |id: ComponentId| BindingsLayout::has(&layout.hidden, &name_of(app, id));
    // Which components show, in a stable order: the form's own order.
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root));
    let filter = layout.filter.trim().to_ascii_lowercase();
    let contains = |t: &str| t.to_ascii_lowercase().contains(&filter);
    let focus = layout
        .focus
        .as_deref()
        .and_then(|f| component(app, root, f));
    let linked_to = |id: ComponentId, other: ComponentId| {
        links
            .iter()
            .any(|l| (l.from.id == id && l.to.id == other) || (l.to.id == id && l.from.id == other))
    };
    // Whether `id` is named like the filter, or has a member that is.
    let matches = |id: ComponentId| {
        let class = app
            .get_dyn(id)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        contains(&name_of(app, id))
            || contains(&class)
            || members(app, id).iter().any(|m| contains(m))
    };
    let wanted = |id: ComponentId| {
        let name = name_of(app, id);
        if name.is_empty() || b::is_binding(app, id) || hidden(id) {
            return false;
        }
        let is_linked = links.iter().any(|l| l.from.id == id || l.to.id == id);
        if let Some(f) = focus {
            return id == f || linked_to(id, f);
        }
        if layout.bound_only && !is_linked {
            return false;
        }
        if !filter.is_empty() {
            return matches(id);
        }
        node_kind(app, id) != NodeKind::Component
            || is_linked
            || BindingsLayout::has(&layout.shown, &name)
    };
    let ids: Vec<ComponentId> = ids.into_iter().filter(|id| wanted(*id)).collect();
    let big = ids.len() > COLLAPSE_AFTER;
    let mut nodes: Vec<Node> = Vec::new();
    for &id in &ids {
        let name = name_of(app, id);
        let kind = node_kind(app, id);
        // The members its lines use, as they are written.
        let mut used: Vec<String> = Vec::new();
        for l in &links {
            for e in [&l.from, &l.to] {
                if e.id == id && !used.iter().any(|u| u.eq_ignore_ascii_case(&e.port)) {
                    used.push(e.port.clone());
                }
            }
        }
        let all = members(app, id);
        let class = app
            .get_dyn(id)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        let list = kind != NodeKind::Component || b::is_list_target(app, id);
        // A big form folds the boxes without lines; the ones with lines show
        // just the rows they use (one to three).
        let folded = filter.is_empty() && layout.is_collapsed(&name, big && used.is_empty());
        let is_focus = focus == Some(id);
        let explicit = layout.explicit_state(&name);
        // The key properties: the library's (or the fallback table), as the user pinned.
        let keys = layout.key_set(&class, &key_names(app, id, &class));
        // The box's own name or class matches: all its common rows show;
        // else only the members that match.
        let named = !filter.is_empty() && (contains(&name) || contains(&class));
        let mut rows: Vec<Row> = Vec::new();
        if list && !folded {
            let linked = used.iter().any(|u| u == LIST_PORT);
            rows.push(links::port_row(
                if kind == NodeKind::Component {
                    "* (list)"
                } else {
                    "* (all)"
                },
                LIST_PORT,
                linked,
            ));
        }
        let all_rows = match explicit {
            Some(s) => s == BoxState::All,
            None => layout.is_expanded(&name) || kind != NodeKind::Component,
        };
        let expanded = all_rows
            && !layout.bound_only
            && filter.is_empty()
            && !(layout.common_only && kind == NodeKind::Component);
        let common = !layout.bound_only
            && ((explicit.is_none() && layout.is_common(&name))
                || explicit == Some(BoxState::Key)
                || is_focus
                || named
                || (layout.common_only && kind == NodeKind::Component));
        let mut hidden_count = 0;
        let mut used_rows: Vec<u8> = rows.iter().map(|_| 0).collect();
        for (pi, p) in all.iter().enumerate() {
            let linked = used.iter().any(|u| u.eq_ignore_ascii_case(p));
            let by_filter = !filter.is_empty() && contains(p);
            let keep = if folded {
                false
            } else if layout.bound_only {
                linked
            } else if !filter.is_empty() && kind != NodeKind::Component {
                linked || by_filter || named
            } else if kind != NodeKind::Component
                && explicit == Some(BoxState::Key)
                && !layout.bound_only
            {
                linked || pi < KEY_FIELDS
            } else {
                expanded
                    || linked
                    || by_filter
                    || (common && keys.iter().any(|k| k.eq_ignore_ascii_case(p)))
            };
            if keep {
                rows.push(links::port_row(
                    p.clone(),
                    p.clone(),
                    linked || kind != NodeKind::Component,
                ));
                used_rows.push(if linked {
                    0
                } else if kind != NodeKind::Component
                    || keys.iter().any(|k| k.eq_ignore_ascii_case(p))
                {
                    1
                } else {
                    2
                });
            } else {
                hidden_count += 1;
            }
        }
        // Members used but not offered (a template, a path typed by hand).
        for u in used.iter().filter(|_| !folded) {
            if u != LIST_PORT && !all.iter().any(|p| p.eq_ignore_ascii_case(u)) {
                let mut r = links::port_row(u.clone(), u.clone(), true);
                r.italic = u.contains('{');
                rows.push(r);
                used_rows.push(0);
            }
        }
        // A long box is cut at the row limit (the view's height), the rows
        // its lines use staying; "+k more rows" shows the rest in place.
        let cap = if layout.row_cap == 0 {
            DEFAULT_ROW_CAP
        } else {
            layout.row_cap
        };
        let total = rows.len();
        if !folded && total > cap {
            if layout.is_uncapped(&name) {
                rows.push(links::cap_row(0, total - cap));
            } else {
                let (kept, hidden) = cap_rows(rows.into_iter().zip(used_rows).collect(), cap);
                rows = kept;
                if hidden > 0 {
                    rows.push(links::cap_row(hidden, 0));
                }
            }
        }
        let more = match explicit {
            Some(s) => s == BoxState::Key && hidden_count > 0,
            None => hidden_count > 0 || layout.is_expanded(&name) || layout.is_common(&name),
        };
        if kind == NodeKind::Component
            && !folded
            && !layout.bound_only
            && !layout.common_only
            && more
            && filter.is_empty()
        {
            rows.push(links::more_row(hidden_count));
        }
        let mut n = Node {
            key: name.clone(),
            kind,
            title: name,
            stereotype: Some(class),
            template: None,
            tags: None,
            compartments: if folded { Vec::new() } else { vec![rows] },
            group: String::new(),
            at: None,
            pos: Point::new(0, 0),
            size: Size::new(0, 0),
            alert: false,
            header_h: 0,
            row_h: 0,
            focus: false,
        };
        let shown_state = layout
            .box_state(&n.key, folded, kind != NodeKind::Component)
            .index();
        links::set_box_state(&mut n, shown_state);
        links::measure(&mut n, m);
        nodes.push(n);
    }
    let index = |id: ComponentId| ids.iter().position(|x| *x == id);
    let mut edges = Vec::new();
    for l in &links {
        let (Some(a), Some(z)) = (index(l.from.id), index(l.to.id)) else {
            continue;
        };
        let mut e = Edge::new(a, z, l.kind);
        e.key = Some(name_of(app, l.binding));
        e.alert = l.alert;
        e.from_row = nodes[a].port_row(&l.from.port);
        e.to_row = nodes[z].port_row(&l.to.port);
        edges.push(e);
    }
    let mut s = Scene {
        kind: DiagramKind::Bindings,
        nodes,
        edges,
        groups: Vec::new(),
        compact: false,
        ..Default::default()
    };
    place(&mut s, layout);
    s
}

/// The gaps of the designer's layout.
pub const LAYER_GAP: i32 = 150;
pub const NODE_GAP: i32 = 28;

/// Positions: the user's where remembered, the layered layout's (on its
/// side: sources left) for the rest; boxes without lines stand in a
/// column, data sources at the left, controls at the right.
fn place(s: &mut Scene, l: &BindingsLayout) {
    let lnodes: Vec<LNode> = s
        .nodes
        .iter()
        .map(|n| LNode {
            key: n.key.clone(),
            size: n.size,
            group: String::new(),
        })
        .collect();
    let ledges: Vec<LEdge> = s
        .edges
        .iter()
        .filter(|e| e.from != e.to)
        .map(|e| LEdge {
            upper: e.from,
            lower: e.to,
        })
        .collect();
    let linked: Vec<bool> = (0..s.nodes.len())
        .map(|i| {
            s.edges
                .iter()
                .any(|e| e.from != e.to && (e.from == i || e.to == i))
        })
        .collect();
    let mut auto = layout::layout_with(
        &lnodes,
        &ledges,
        false,
        &LayoutOptions {
            horizontal: true,
            node_gap: NODE_GAP,
            layer_gap: LAYER_GAP,
            aspect: None,
        },
    )
    .pos;
    order_by_rows(s, &mut auto, &linked);
    // The loose ones: a column at the left (sources) or right (controls).
    let placed: Vec<usize> = (0..s.nodes.len()).filter(|&i| linked[i]).collect();
    let left = placed.iter().map(|&i| auto[i].x).min().unwrap_or(0);
    let right = placed
        .iter()
        .map(|&i| auto[i].x + s.nodes[i].size.cx)
        .max()
        .map_or(0, |r| r + LAYER_GAP);
    let (mut ly, mut ry) = (0, 0);
    let mut left_col: Vec<usize> = Vec::new();
    for i in 0..s.nodes.len() {
        if linked[i] {
            continue;
        }
        if s.nodes[i].kind == NodeKind::Component {
            auto[i] = Point::new(right, ry);
            ry += s.nodes[i].size.cy + NODE_GAP;
        } else {
            left_col.push(i);
        }
    }
    if !left_col.is_empty() {
        // Below what the first column already has.
        let col_bottom = placed
            .iter()
            .filter(|&&i| auto[i].x == left)
            .map(|&i| auto[i].y + s.nodes[i].size.cy + NODE_GAP)
            .max()
            .unwrap_or(0);
        ly = ly.max(col_bottom);
        let w = left_col
            .iter()
            .map(|&i| s.nodes[i].size.cx)
            .max()
            .unwrap_or(0);
        let x = if placed.is_empty() {
            0
        } else {
            left + placed
                .iter()
                .filter(|&&i| auto[i].x == left)
                .map(|&i| s.nodes[i].size.cx)
                .max()
                .unwrap_or(w)
                - w
        };
        for i in left_col {
            auto[i] = Point::new(x, ly);
            ly += s.nodes[i].size.cy + NODE_GAP;
        }
    }
    let stored: Vec<Option<(i32, i32)>> = s
        .nodes
        .iter()
        .map(|n| l.positions.get(&n.key).copied())
        .collect();
    if stored.iter().all(Option::is_none) {
        for (n, p) in s.nodes.iter_mut().zip(&auto) {
            n.pos = *p;
        }
        return;
    }
    // New boxes go below the ones placed by hand, where the layout put
    // them across.
    let bottom = s
        .nodes
        .iter()
        .zip(&stored)
        .filter_map(|(n, p)| p.map(|(_, y)| y + n.size.cy))
        .max()
        .unwrap_or(0)
        + NODE_GAP * 2;
    let top_new = s
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, _)| stored[*i].is_none())
        .map(|(i, _)| auto[i].y)
        .min()
        .unwrap_or(0);
    for (i, n) in s.nodes.iter_mut().enumerate() {
        n.pos = match stored[i] {
            Some((x, y)) => Point::new(x, y),
            None => Point::new(auto[i].x, bottom + auto[i].y - top_new),
        };
    }
}

/// The layout orders boxes by box; lines leave from rows.  Column by
/// column (left to right), the boxes are put in the order of the rows
/// their lines come from, so lines from one box's rows fan out without
/// crossing.
fn order_by_rows(s: &Scene, auto: &mut [Point], linked: &[bool]) {
    let mut xs: Vec<i32> = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].x)
        .collect();
    xs.sort();
    xs.dedup();
    let row_off = |n: usize, r: Option<(usize, usize)>| {
        r.map_or(s.nodes[n].header_h / 2, |(c, k)| {
            s.nodes[n].row_y(c, k) - s.nodes[n].pos.y
        })
    };
    for x in xs {
        let col: Vec<usize> = (0..s.nodes.len())
            .filter(|&i| linked[i] && auto[i].x == x)
            .collect();
        let key = |i: usize, auto: &[Point]| -> f64 {
            let ins: Vec<f64> = s
                .edges
                .iter()
                .filter(|e| e.to == i && e.from != i && auto[e.from].x < x)
                .map(|e| {
                    (auto[e.from].y + row_off(e.from, e.from_row)) as f64
                        - row_off(i, e.to_row) as f64
                })
                .collect();
            if ins.is_empty() {
                auto[i].y as f64
            } else {
                ins.iter().sum::<f64>() / ins.len() as f64
            }
        };
        if !col.iter().any(|&i| {
            s.edges
                .iter()
                .any(|e| e.to == i && e.from != i && auto[e.from].x < x)
        }) {
            continue;
        }
        let mut keyed: Vec<(f64, usize)> = col.iter().map(|&i| (key(i, auto), i)).collect();
        keyed.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        });
        // Restacked from where the column starts, each as near its wanted
        // place as the ones above allow.
        let mut y = col
            .iter()
            .map(|&i| auto[i].y)
            .min()
            .unwrap_or(0)
            .min(keyed.first().map_or(0, |k| k.0 as i32));
        for (want, i) in keyed {
            let top = y.max(want.round() as i32);
            auto[i].y = top;
            y = top + s.nodes[i].size.cy + NODE_GAP;
        }
    }
}

// ---- the Sources | Targets lists -------------------------------------------

/// A coarse type of a member, for telling what can be bound to what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeGroup {
    Bool,
    Number,
    Text,
    Lines,
    Color,
    Other,
}

impl TypeGroup {
    pub fn caption(self) -> &'static str {
        match self {
            TypeGroup::Bool => "yes/no",
            TypeGroup::Number => "number",
            TypeGroup::Text => "text",
            TypeGroup::Lines => "list",
            TypeGroup::Color => "color",
            TypeGroup::Other => "",
        }
    }

    fn of_prop(kind: ccl::reflect::PropKind) -> TypeGroup {
        use ccl::reflect::PropKind as K;
        match kind {
            K::Bool => TypeGroup::Bool,
            K::Int | K::Float => TypeGroup::Number,
            K::Str | K::Ident => TypeGroup::Text,
            K::Strings => TypeGroup::Lines,
            K::Color => TypeGroup::Color,
            _ => TypeGroup::Other,
        }
    }

    fn of_field(kind: ccl::db::FieldKind) -> TypeGroup {
        use ccl::db::FieldKind as K;
        match kind {
            K::Boolean => TypeGroup::Bool,
            K::Integer | K::Float => TypeGroup::Number,
            K::Text => TypeGroup::Text,
            _ => TypeGroup::Other,
        }
    }
}

/// Whether a value of type `src` can feed a property of type `tgt` without
/// a converter: the same type, anything onto text, or a type unknown.
pub fn compatible(src: TypeGroup, tgt: TypeGroup) -> bool {
    src == tgt || tgt == TypeGroup::Text || src == TypeGroup::Other || tgt == TypeGroup::Other
}

/// The type of member `port` of `id` (a property path, a field, `*`).
pub fn member_group(app: &App, id: ComponentId, port: &str) -> TypeGroup {
    if port == LIST_PORT {
        return TypeGroup::Lines;
    }
    if node_kind(app, id) != NodeKind::Component {
        let Some(ds) = b::data_set_of(app, id) else {
            return TypeGroup::Other;
        };
        return ccl::db::data_set_fields(app, ds)
            .ok()
            .and_then(|f| f.into_iter().find(|f| f.name.eq_ignore_ascii_case(port)))
            .map_or(TypeGroup::Other, |f| TypeGroup::of_field(f.kind));
    }
    prop_group(app, id, port)
}

fn prop_group(app: &App, id: ComponentId, path: &str) -> TypeGroup {
    let Some(c) = app.get_dyn(id) else {
        return TypeGroup::Other;
    };
    let mut obj: &dyn Reflect = c.as_component() as &dyn Reflect;
    let mut parts = path.split('.').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return obj
                .prop_list()
                .into_iter()
                .find(|p| p.name.eq_ignore_ascii_case(part))
                .map_or(TypeGroup::Other, |p| TypeGroup::of_prop(p.kind));
        }
        match obj.sub_object(part) {
            Some(sub) => obj = sub,
            None => return TypeGroup::Other,
        }
    }
    TypeGroup::Other
}

/// One member in the Sources or Targets list.
#[derive(Clone, Debug, PartialEq)]
pub struct ListMember {
    pub comp: String,
    pub class: String,
    /// The member (`*`: the list).
    pub port: String,
    pub group: TypeGroup,
    pub kind: NodeKind,
    /// A binding already uses it.
    pub bound: bool,
}

impl ListMember {
    /// `Component.Member` (`Component (list)` for the list).
    pub fn label(&self) -> String {
        if self.port == LIST_PORT {
            format!("{} (list)", self.comp)
        } else {
            format!("{}.{}", self.comp, self.port)
        }
    }
}

/// Which list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Sources,
    Targets,
}

/// What the lists show.
#[derive(Clone, Debug, Default)]
pub struct ListQuery {
    /// Words that all appear in the member's `Component.Member` or class.
    pub search: String,
    /// The member picked in the other list (component, member): only what
    /// can be bound to it.
    pub partner: Option<(String, String)>,
    /// Only the types that fit the partner.
    pub compatible: bool,
    /// Only the common properties of components (all of them match when
    /// searching, unless this is on).
    pub common_only: bool,
}

/// The properties of a component worth offering as a *source* (what it
/// holds or shows), when nothing is searched for.
pub const VALUE_PROPS: &[&str] = &[
    "Text",
    "Caption",
    "Checked",
    "State",
    "Value",
    "Position",
    "Items",
    "Lines",
    "ItemIndex",
    "Date",
    "Time",
    "DateTime",
    "Color",
];

/// The members of the Sources or Targets list.  Sources: the fields of the
/// datasets, data sources and binding sources (and their list), and the
/// common properties of the components; targets: the components'
/// properties (and the list of a list control).  A search, or the common
/// filter off, reaches every property.
pub fn list_members(app: &App, root: ComponentId, side: Side, q: &ListQuery) -> Vec<ListMember> {
    let links = links_of(app, root);
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root));
    let words: Vec<String> = q.search.split_whitespace().map(str::to_lowercase).collect();
    let partner = q
        .partner
        .as_ref()
        .and_then(|(c, p)| component(app, root, c).map(|id| (id, p.clone())));
    // A dataset a data source stands for: the data source is the one to bind.
    let covered: Vec<ComponentId> = ids
        .iter()
        .filter(|i| {
            app.get_dyn(**i)
                .is_some_and(|c| c.class_name() == "DataSource")
        })
        .filter_map(|i| ref_of(app, *i, "DataSet"))
        .collect();
    let partner_group = partner.as_ref().map(|(id, p)| member_group(app, *id, p));
    let mut data: Vec<ListMember> = Vec::new();
    let mut rest: Vec<ListMember> = Vec::new();
    for id in ids {
        let name = name_of(app, id);
        if name.is_empty() || b::is_binding(app, id) {
            continue;
        }
        let kind = node_kind(app, id);
        if side == Side::Targets && kind != NodeKind::Component {
            continue;
        }
        let class = app
            .get_dyn(id)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        if side == Side::Sources
            && covered.contains(&id)
            && words.is_empty()
            && !links.iter().any(|l| l.from.id == id || l.to.id == id)
        {
            continue;
        }
        let used = |port: &str| {
            links.iter().any(|l| {
                [&l.from, &l.to]
                    .iter()
                    .any(|e| e.id == id && e.port.eq_ignore_ascii_case(port))
            })
        };
        let mut ports: Vec<String> = Vec::new();
        let list = match side {
            Side::Sources => kind != NodeKind::Component,
            Side::Targets => b::is_list_target(app, id),
        };
        if list {
            ports.push(LIST_PORT.to_string());
        }
        let keys = key_names(app, id, &class);
        let is_key = |p: &str| keys.iter().any(|k| k.eq_ignore_ascii_case(p));
        let fields = if kind != NodeKind::Component {
            b::data_set_of(app, id).and_then(|ds| ccl::db::data_set_fields(app, ds).ok())
        } else {
            None
        };
        for p in members(app, id) {
            let wanted = match side {
                Side::Sources => {
                    VALUE_PROPS.iter().any(|v| v.eq_ignore_ascii_case(&p)) && is_key(&p)
                }
                Side::Targets => is_key(&p),
            };
            let keep = kind != NodeKind::Component
                || used(&p)
                || wanted
                || (!q.common_only && !words.is_empty());
            if keep {
                ports.push(p);
            }
        }
        for port in ports {
            let hay = format!("{name}.{port} {class}").to_lowercase();
            if !words.iter().all(|w| hay.contains(w)) {
                continue;
            }
            let group = match &fields {
                Some(f) if port != LIST_PORT => f
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(&port))
                    .map_or(TypeGroup::Other, |f| TypeGroup::of_field(f.kind)),
                _ => member_group(app, id, &port),
            };
            if let Some((pid, pport)) = &partner {
                let ok = match side {
                    Side::Sources => {
                        b::link_spec(app, id, &port, *pid, pport).is_ok()
                            && (!q.compatible
                                || compatible(group, partner_group.unwrap_or(TypeGroup::Other)))
                    }
                    Side::Targets => {
                        b::link_spec(app, *pid, pport, id, &port).is_ok()
                            && (!q.compatible
                                || compatible(partner_group.unwrap_or(TypeGroup::Other), group))
                    }
                };
                if !ok {
                    continue;
                }
            }
            let m = ListMember {
                comp: name.clone(),
                class: class.clone(),
                port: port.clone(),
                group,
                kind,
                bound: used(&port),
            };
            if kind == NodeKind::Component {
                rest.push(m)
            } else {
                data.push(m)
            }
        }
    }
    data.extend(rest);
    data
}

/// Whether a line dragged out of row `from` may end at row `to` (the
/// view's filter): not from a data source to a data source, a list (`*`)
/// only onto a list, and not onto itself.
pub fn link_filter(s: &Scene, from: RowRef, to: RowRef) -> bool {
    let port = |r: RowRef| {
        s.nodes
            .get(r.0)
            .and_then(|n| n.compartments.get(r.1))
            .and_then(|c| c.get(r.2))
            .and_then(|row| row.port.clone())
    };
    let (Some(fp), Some(tp)) = (port(from), port(to)) else {
        return false;
    };
    let (fk, tk) = (s.nodes[from.0].kind, s.nodes[to.0].kind);
    let data = |k: NodeKind| k != NodeKind::Component;
    if from == to || (data(fk) && data(tk)) {
        return false;
    }
    let listish = |p: &str| b::LIST_PORTS.iter().any(|l| l.eq_ignore_ascii_case(p));
    // A list end: the other end is a list control's list (or a field it
    // shows, from the source's side).
    if fp == LIST_PORT {
        return data(fk)
            && !data(tk)
            && listish(&tp)
            && s.nodes[to.0].port_row(LIST_PORT).is_some();
    }
    if tp == LIST_PORT {
        return if data(tk) {
            !data(fk) && listish(&fp) && s.nodes[from.0].port_row(LIST_PORT).is_some()
        } else {
            data(fk)
        };
    }
    true
}

/// The binding a line of the scene stands for (by its key, the binding's
/// name).
pub fn edge_binding(app: &App, root: ComponentId, key: &str) -> Option<ComponentId> {
    b::form_bindings(app, root)
        .into_iter()
        .find(|id| name_of(app, *id) == key)
}

/// A component of `root` (or `root`) by name.
pub fn component(app: &App, root: ComponentId, name: &str) -> Option<ComponentId> {
    app.find_component(root, name).or_else(|| {
        app.get_dyn(root)
            .filter(|c| c.name().eq_ignore_ascii_case(name))
            .map(|_| root)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::types::Rect;

    #[test]
    fn the_three_states_cycle_and_are_remembered() {
        assert_eq!(BoxState::Collapsed.next(), BoxState::Key);
        assert_eq!(BoxState::Key.next(), BoxState::All);
        assert_eq!(BoxState::All.next(), BoxState::Collapsed);
        for s in BoxState::EVERY {
            assert_eq!(BoxState::from_index(s.index()), s);
        }
        let mut l = BindingsLayout::new("F");
        assert_eq!(l.explicit_state("Edit1"), None);
        // Without an entry the legacy lists decide.
        assert_eq!(l.box_state("Edit1", true, false), BoxState::Collapsed);
        assert_eq!(l.box_state("Edit1", false, true), BoxState::All);
        assert_eq!(l.box_state("Edit1", false, false), BoxState::Key);
        let now = l.box_state("Edit1", false, false);
        assert_eq!(l.cycle_state("Edit1", now), BoxState::All);
        assert_eq!(l.cycle_state("edit1", BoxState::All), BoxState::Collapsed);
        assert_eq!(l.states.len(), 1, "names are matched without case");
        assert!(l.is_collapsed("Edit1", false));
        l.set_states(&["A".into(), "B".into()], BoxState::Key);
        assert_eq!(l.explicit_state("b"), Some(BoxState::Key));
        // Unfolding a box with a state gives it the key state.
        l.toggle_collapsed("Edit1", true);
        assert_eq!(l.explicit_state("Edit1"), Some(BoxState::Key));
        l.rename("A", "Z");
        assert_eq!(l.explicit_state("Z"), Some(BoxState::Key));
        assert_eq!(l.explicit_state("A"), None);
    }

    #[test]
    fn states_and_pins_survive_the_file_and_old_files_load() {
        let mut l = BindingsLayout::new("F");
        l.set_state("Edit1", BoxState::All);
        l.set_state("Label1", BoxState::Collapsed);
        l.set_key("Edit", "Hint", true, &["Text".to_string()]);
        l.set_key("Edit", "Text", false, &["Text".to_string()]);
        l.toggle_uncapped("Edit1");
        let json = serde_json::to_string(&l).unwrap();
        assert!(
            json.contains("\"all\"") && json.contains("collapsed"),
            "{json}"
        );
        let back: BindingsLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(back.states, l.states);
        assert_eq!(back.key_pins, l.key_pins);
        assert_eq!(back.key_unpins, l.key_unpins);
        assert!(
            back.uncapped.is_empty(),
            "the row limit is a session matter"
        );
        let old: BindingsLayout =
            serde_json::from_str("{\"version\":1,\"form\":\"F\",\"collapsed\":[\"Edit1\"]}")
                .unwrap();
        assert!(old.states.is_empty() && old.key_pins.is_empty());
        assert!(old.is_collapsed("Edit1", false));
    }

    #[test]
    fn key_properties_follow_the_class_and_the_users_pins() {
        let lib: Vec<String> = ["Text", "Enabled"].iter().map(|s| s.to_string()).collect();
        let mut l = BindingsLayout::new("F");
        assert_eq!(l.key_set("Edit", &lib), lib);
        l.set_key("Edit", "Hint", true, &lib);
        assert_eq!(l.key_set("edit", &lib), ["Text", "Enabled", "Hint"]);
        l.set_key("Edit", "Enabled", false, &lib);
        assert_eq!(l.key_set("Edit", &lib), ["Text", "Hint"]);
        // Taking a pin back; pinning an own property again.
        l.set_key("Edit", "Hint", false, &lib);
        l.set_key("Edit", "Enabled", true, &lib);
        assert_eq!(l.key_set("Edit", &lib), lib);
        assert!(
            l.key_pins.is_empty() && l.key_unpins.is_empty(),
            "{:?} {:?}",
            l.key_pins,
            l.key_unpins
        );
        // Another class is not touched.
        l.set_key("Label", "Hint", true, &[]);
        assert_eq!(l.key_set("Edit", &lib), lib);
    }

    #[test]
    fn long_boxes_are_cut_but_keep_the_rows_lines_use() {
        let rows: Vec<(String, u8)> = (0..30)
            .map(|i| {
                (
                    format!("p{i}"),
                    if i == 20 || i == 25 {
                        0
                    } else if i == 28 {
                        1
                    } else {
                        2
                    },
                )
            })
            .collect();
        let (kept, hidden) = cap_rows(rows.clone(), 10);
        assert_eq!(kept.len(), 10);
        assert_eq!(hidden, 20);
        assert!(kept.contains(&"p20".to_string()) && kept.contains(&"p25".to_string()));
        assert_eq!(kept[0], "p0");
        assert!(
            kept.contains(&"p28".to_string()),
            "a key property outranks the earlier plain ones"
        );
        assert!(!kept.contains(&"p9".to_string()));
        // The order stays.
        let at = |k: &str| kept.iter().position(|x| x == k).unwrap();
        assert!(at("p6") < at("p20") && at("p20") < at("p25"));
        let (all, none) = cap_rows(rows, 30);
        assert_eq!((all.len(), none), (30, 0));
        // More used rows than the cap: they all stay.
        let (kept, hidden) = cap_rows(
            (0..6)
                .map(|i| (i, 0u8))
                .chain((6..9).map(|i| (i, 2u8)))
                .collect(),
            4,
        );
        assert_eq!((kept.len(), hidden), (6, 3));
        assert_eq!(viewport_cap(300, 25), 9);
        assert_eq!(viewport_cap(100, 25), 8);
        assert_eq!(viewport_cap(5000, 25), DEFAULT_ROW_CAP);
    }

    #[test]
    fn dropped_boxes_are_laid_out_in_a_grid_from_the_drop_point() {
        let sz = |w, h| Size::new(w, h);
        assert!(drop_positions(&[], Point::new(5, 5), 20).is_empty());
        assert_eq!(
            drop_positions(&[sz(100, 50)], Point::new(10, 20), 20),
            [Point::new(10, 20)]
        );
        let two = drop_positions(&[sz(100, 50), sz(80, 70)], Point::new(0, 0), 20);
        assert_eq!(two, [Point::new(0, 0), Point::new(120, 0)]);
        let five = drop_positions(&[sz(100, 50); 5], Point::new(0, 0), 10);
        assert_eq!(five[2], Point::new(220, 0));
        assert_eq!(
            five[3],
            Point::new(0, 60),
            "a new row of three columns below"
        );
        // Nothing overlaps, whatever the sizes.
        let sizes: Vec<Size> = (0..11).map(|i| sz(90 + i * 7, 40 + (i % 4) * 30)).collect();
        let pts = drop_positions(&sizes, Point::new(-50, 10), 12);
        for i in 0..sizes.len() {
            for j in i + 1..sizes.len() {
                let a = Rect::new(
                    pts[i].x,
                    pts[i].y,
                    pts[i].x + sizes[i].cx,
                    pts[i].y + sizes[i].cy,
                );
                let b = Rect::new(
                    pts[j].x,
                    pts[j].y,
                    pts[j].x + sizes[j].cx,
                    pts[j].y + sizes[j].cy,
                );
                assert!(a.intersect(&b).is_empty(), "{i} and {j} overlap");
            }
        }
    }
}
