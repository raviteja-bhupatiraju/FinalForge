//! The accessibility tree (N7, feature `accessibility`): what screen readers
//! (Narrator, NVDA, JAWS through UI Automation; Orca through AT-SPI) are
//! told about a form, built from CCL's component tree.
//!
//! * [`build_tree`] makes the tree of a form (or any control) and every
//!   visible control inside it; [`build_control_tree`] the tree of one
//!   control and its *items* only (what the Win32 widgetset hands to one
//!   painted control's window).  Each node is a control or an item: a tab of
//!   a `TabBar`, a row or cell of a grid, a node of a `TreeView`, an item of
//!   a `ListView` ([`AccessibleItem`], registered per class with
//!   [`set_class_accessible_items`]).
//! * A node carries the control's [`AccessibleInfo`] (role, name,
//!   description, value, states; bounds in screen coordinates, logical
//!   pixels), a range value ([`NumericValue`]) and the actions it supports
//!   ([`AccessActions`]).
//! * [`perform_action`] runs a request of an assistive technology: a click,
//!   focus, expand/collapse, a new value (through reflection: `Text`,
//!   `Position`, `Value`), increment/decrement, scroll into view.  A class
//!   handles its own items ([`set_class_accessible_action`]).
//! * [`to_accesskit`] turns a tree into an AccessKit `TreeUpdate` (the
//!   platform adapters' input) and [`request_from_accesskit`] turns their
//!   action requests back.
//!
//! Native controls (`Button`, `Edit`, `ListBox`...) keep the providers of
//! their platform; the widgetsets use these trees for the controls CCL
//! paints itself (`NativeKind::Custom`).  The per-class registrations of the
//! built-in classes are in `access::classes` and are made on first use.

/// The AccessKit crate the trees convert to (for platform adapters and
/// tests).
pub use accesskit;

use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

use super::{AccessibleInfo, AccessibleRole, AccessibleStates, accessible_info};
use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::Control;
use crate::reflect::Value;
use crate::types::{Point, Rect};

/// What an assistive technology asks a control or item to do.
#[derive(Clone, Debug, PartialEq)]
pub enum AccessAction {
    /// Invoke, toggle, select (UIA `Invoke`/`Toggle`/`SelectionItem.Select`).
    Click,
    Focus,
    Expand,
    Collapse,
    /// A new text value (`ValuePattern.SetValue`).
    SetValue(String),
    /// A new range value (`RangeValuePattern.SetValue`).
    SetNumericValue(f64),
    Increment,
    Decrement,
    ScrollIntoView,
}

/// The actions a node supports (a small bit set).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessActions(pub u16);

impl AccessActions {
    pub const NONE: Self = Self(0);
    pub const CLICK: Self = Self(1);
    pub const FOCUS: Self = Self(2);
    pub const EXPAND: Self = Self(4);
    pub const COLLAPSE: Self = Self(8);
    pub const SET_VALUE: Self = Self(16);
    pub const INCREMENT: Self = Self(32);
    pub const DECREMENT: Self = Self(64);
    pub const SCROLL_INTO_VIEW: Self = Self(128);

    pub const fn union(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
    pub const fn contains(self, o: Self) -> bool {
        self.0 & o.0 == o.0 && o.0 != 0
    }
    pub fn insert(&mut self, o: Self) {
        self.0 |= o.0;
    }
    /// Whether `a` is one of these.
    pub fn supports(self, a: &AccessAction) -> bool {
        self.contains(match a {
            AccessAction::Click => Self::CLICK,
            AccessAction::Focus => Self::FOCUS,
            AccessAction::Expand => Self::EXPAND,
            AccessAction::Collapse => Self::COLLAPSE,
            AccessAction::SetValue(_) | AccessAction::SetNumericValue(_) => Self::SET_VALUE,
            AccessAction::Increment => Self::INCREMENT,
            AccessAction::Decrement => Self::DECREMENT,
            AccessAction::ScrollIntoView => Self::SCROLL_INTO_VIEW,
        })
    }
}

impl std::ops::BitOr for AccessActions {
    type Output = Self;
    fn bitor(self, o: Self) -> Self {
        self.union(o)
    }
}

/// A range value: a slider, spin edit, progress bar, scroll bar.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NumericValue {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// The increment of `Increment`/`Decrement` (0: 1).
    pub step: f64,
}

/// A part of a control that is not a control of its own: a tab, a grid row
/// or cell, a tree node, a list item, a status bar panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessibleItem {
    /// The class's key of the item, unique in the control (an index, a node
    /// id); [`perform_action`] hands it back.  Below `u32::MAX`.
    pub key: u32,
    pub role: AccessibleRole,
    pub name: String,
    pub description: String,
    pub value: Option<String>,
    pub numeric: Option<NumericValue>,
    pub states: AccessibleStates,
    /// In the control's client coordinates; empty: the control's bounds.
    pub bounds: Rect,
    pub actions: AccessActions,
    pub children: Vec<AccessibleItem>,
}

impl AccessibleItem {
    pub fn new(key: u32, role: AccessibleRole, name: impl Into<String>) -> Self {
        AccessibleItem {
            key,
            role,
            name: name.into(),
            ..Default::default()
        }
    }
    pub fn with_bounds(mut self, r: Rect) -> Self {
        self.bounds = r;
        self
    }
    pub fn with_actions(mut self, a: AccessActions) -> Self {
        self.actions = a;
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.states.selected = on;
        self
    }
}

/// One node of an [`AccessTree`]: a control (`item` `None`) or one of its
/// items.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessNode {
    /// The node's id ([`node_id`]).
    pub node: u64,
    pub control: ComponentId,
    pub item: Option<u32>,
    /// Role, name, description, value, states; `bounds` in screen
    /// coordinates (logical pixels).
    pub info: AccessibleInfo,
    pub numeric: Option<NumericValue>,
    pub actions: AccessActions,
    pub children: Vec<u64>,
}

/// The accessibility tree of a form or control (the root first).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessTree {
    pub root: u64,
    /// The node with the keyboard focus (the root when nothing inside has
    /// it).
    pub focus: u64,
    pub nodes: Vec<AccessNode>,
}

impl AccessTree {
    pub fn get(&self, node: u64) -> Option<&AccessNode> {
        self.nodes.iter().find(|n| n.node == node)
    }
    /// The first node named `name`.
    pub fn find(&self, name: &str) -> Option<&AccessNode> {
        self.nodes.iter().find(|n| n.info.name == name)
    }
    /// The node of control `id`.
    pub fn of_control(&self, id: ComponentId) -> Option<&AccessNode> {
        self.nodes
            .iter()
            .find(|n| n.control == id && n.item.is_none())
    }
    pub fn children_of(&self, node: u64) -> Vec<&AccessNode> {
        self.get(node)
            .map(|n| n.children.iter().filter_map(|c| self.get(*c)).collect())
            .unwrap_or_default()
    }
    /// The tree as indented text: `Role "name" = value [states]` per line
    /// (tests, debugging).
    pub fn dump(&self) -> String {
        let mut out = String::new();
        self.dump_node(self.root, 0, &mut out);
        out
    }
    fn dump_node(&self, node: u64, depth: usize, out: &mut String) {
        let Some(n) = self.get(node) else { return };
        use std::fmt::Write;
        let _ = write!(
            out,
            "{}{:?} {:?}",
            "  ".repeat(depth),
            n.info.role,
            n.info.name
        );
        if let Some(v) = &n.info.value {
            let _ = write!(out, " = {v:?}");
        }
        if let Some(v) = n.numeric {
            let _ = write!(out, " = {} ({}..{})", v.value, v.min, v.max);
        }
        let s = &n.info.states;
        let mut flags = Vec::new();
        if s.focused {
            flags.push("focused".to_string());
        }
        if s.unavailable {
            flags.push("disabled".to_string());
        }
        if s.read_only {
            flags.push("read-only".to_string());
        }
        if let Some(c) = s.checked {
            flags.push(if c { "checked" } else { "unchecked" }.to_string());
        }
        if let Some(e) = s.expanded {
            flags.push(if e { "expanded" } else { "collapsed" }.to_string());
        }
        if s.selected {
            flags.push("selected".to_string());
        }
        if !flags.is_empty() {
            let _ = write!(out, " [{}]", flags.join(", "));
        }
        out.push('\n');
        for c in &n.children {
            self.dump_node(*c, depth + 1, out);
        }
    }
}

/// The node id of control `control` (`item` `None`) or one of its items:
/// the control's registry index in the high half, `item + 1` in the low.
pub fn node_id(control: ComponentId, item: Option<u32>) -> u64 {
    (u64::from(control.index()) << 32) | item.map_or(0, |k| u64::from(k) + 1)
}

/// The item key of node `node` (`None`: the control itself).
pub fn item_of(node: u64) -> Option<u32> {
    match node & 0xFFFF_FFFF {
        0 => None,
        k => Some((k - 1) as u32),
    }
}

// ---- text metrics while the widgetset is busy ----------------------------

thread_local! {
    static LENT_METRICS: std::cell::Cell<Option<*const (dyn crate::graphics::TextMetrics + 'static)>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` (which builds trees) with `m` as [`App::metrics`] while the
/// widgetset is taken out of the application: a widgetset answering a
/// screen reader from inside its message loop lends its own.
pub fn with_metrics<R>(m: &dyn crate::graphics::TextMetrics, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<*const (dyn crate::graphics::TextMetrics + 'static)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            LENT_METRICS.with(|c| c.set(self.0));
        }
    }
    let p: *const (dyn crate::graphics::TextMetrics + '_) = m;
    // SAFETY: the pointer is only handed out while `f` runs (the guard
    // puts the previous one back), and `m` outlives that.
    let p: *const (dyn crate::graphics::TextMetrics + 'static) = unsafe { std::mem::transmute(p) };
    let _restore = Restore(LENT_METRICS.with(|c| c.replace(Some(p))));
    f()
}

/// The metrics lent by [`with_metrics`], while it runs.
pub(crate) fn lent_metrics<'a>() -> Option<&'a dyn crate::graphics::TextMetrics> {
    // SAFETY: see `with_metrics`; callers use it within the lending call.
    LENT_METRICS.with(|c| c.get()).map(|p| unsafe { &*p })
}

// ---- per-class registries -------------------------------------------------

type ClassItems = Rc<dyn Fn(&dyn Component, &App, &mut Vec<AccessibleItem>)>;
type ClassAction = Rc<dyn Fn(&mut App, ComponentId, Option<u32>, &AccessAction) -> Option<bool>>;

thread_local! {
    static CLASS_ITEMS: RefCell<Vec<(TypeId, ClassItems)>> = const { RefCell::new(Vec::new()) };
    static CLASS_ACTIONS: RefCell<Vec<(TypeId, ClassAction)>> = const { RefCell::new(Vec::new()) };
}

/// The items of a class's controls (tabs, rows and cells, tree nodes, list
/// items): `f` appends them (only the visible ones of a long list).
pub fn set_class_accessible_items<T: Control>(f: fn(&T, &App, &mut Vec<AccessibleItem>)) {
    let erased: ClassItems = Rc::new(
        move |c: &dyn Component, app: &App, out: &mut Vec<AccessibleItem>| {
            if let Some(t) = c.as_any().downcast_ref::<T>() {
                f(t, app, out);
            }
        },
    );
    CLASS_ITEMS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|(t, _)| *t != TypeId::of::<T>());
        v.push((TypeId::of::<T>(), erased));
    });
}

/// How a class's controls run [`AccessAction`]s on themselves (`item`
/// `None`) or their items: `f` returns whether it did; the defaults of
/// [`perform_action`] apply to what it leaves (`item` `None` only).
pub fn set_class_accessible_action<T: Control>(
    f: fn(&mut T, &mut App, Option<u32>, &AccessAction) -> Option<bool>,
) {
    let erased: ClassAction = Rc::new(
        move |app: &mut App, id: ComponentId, item: Option<u32>, a: &AccessAction| {
            app.get::<T>(id)?;
            app.with_taken_as::<T, _>(id, |app, t| f(t, app, item, a))
                .flatten()
        },
    );
    CLASS_ACTIONS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|(t, _)| *t != TypeId::of::<T>());
        v.push((TypeId::of::<T>(), erased));
    });
}

/// The painted ListView rows shared by the desktop accessibility bridges.
#[cfg(any(feature = "gtk", feature = "qt"))]
pub(crate) fn list_view_items(app: &App, id: ComponentId) -> Option<Vec<AccessibleItem>> {
    let list = app.get::<crate::comctrls::ListView>(id)?;
    super::classes::ensure_registered();
    Some(class_items(list, app))
}

fn class_items(c: &dyn Control, app: &App) -> Vec<AccessibleItem> {
    let t = c.as_any().type_id();
    let mut out = Vec::new();
    if let Some(f) = CLASS_ITEMS.with(|v| {
        v.borrow()
            .iter()
            .find(|(x, _)| *x == t)
            .map(|(_, f)| f.clone())
    }) {
        f(c.as_component(), app, &mut out);
    }
    out
}

// ---- building -------------------------------------------------------------

/// A property as a number (`Int`, `Float`, or text).
fn num_prop(c: &dyn Control, names: &[&str]) -> Option<f64> {
    names.iter().find_map(|n| {
        c.get_prop(n).and_then(|v| {
            v.as_float()
                .or_else(|| v.as_int().map(|i| i as f64))
                .or_else(|| v.to_text().trim().parse().ok())
        })
    })
}

/// The range value of a slider, spin edit, progress bar or scroll bar.
fn numeric_of(c: &dyn Control, role: AccessibleRole) -> Option<NumericValue> {
    use AccessibleRole as R;
    if !matches!(
        role,
        R::Slider | R::SpinButton | R::ProgressBar | R::ScrollBar | R::Dial
    ) {
        return None;
    }
    let value = num_prop(c, &["Position", "Value"])?;
    let min = num_prop(c, &["Min", "MinValue"]).unwrap_or(0.0);
    let max = num_prop(c, &["Max", "MaxValue"]).unwrap_or(100.0);
    let step = num_prop(c, &["Increment", "SmallChange", "LineSize", "Frequency"])
        .filter(|s| *s > 0.0)
        .unwrap_or(1.0);
    Some(NumericValue {
        value,
        min,
        max,
        step,
    })
}

/// The actions a control supports by default (its role and states).
fn default_actions(info: &AccessibleInfo, numeric: Option<&NumericValue>) -> AccessActions {
    use AccessibleRole as R;
    let mut a = AccessActions::NONE;
    if info.states.unavailable {
        return a;
    }
    if info.states.focusable {
        a.insert(AccessActions::FOCUS);
    }
    if matches!(
        info.role,
        R::PushButton
            | R::CheckButton
            | R::RadioButton
            | R::Link
            | R::MenuItem
            | R::PageTab
            | R::SplitButton
            | R::ButtonDropDown
            | R::ButtonMenu
            | R::OutlineButton
    ) {
        a.insert(AccessActions::CLICK);
    }
    if !info.states.read_only && info.value.is_some() && matches!(info.role, R::Text | R::ComboBox)
    {
        a.insert(AccessActions::SET_VALUE);
    }
    if numeric.is_some() && !info.states.read_only && info.role != R::ProgressBar {
        a.insert(AccessActions::SET_VALUE | AccessActions::INCREMENT | AccessActions::DECREMENT);
    }
    a
}

/// Where control `id`'s outer rectangle is on the screen.
fn screen_bounds(app: &App, id: ComponentId) -> Rect {
    let Some(c) = app.control(id) else {
        return Rect::default();
    };
    let b = c.ctl().bounds();
    match c.ctl().parent() {
        Some(p) => {
            let tl = app.client_to_screen(p, Point::new(b.left, b.top));
            Rect::new(tl.x, tl.y, tl.x + b.width(), tl.y + b.height())
        }
        None => {
            let tl = app.client_to_screen(id, Point::new(0, 0));
            let cr = c.client_rect();
            Rect::new(tl.x, tl.y, tl.x + cr.width(), tl.y + cr.height())
        }
    }
}

/// The tree of `root` (a form, or any control) and every visible control
/// inside it, with their items.  `None` when `root` is not a control.
pub fn build_tree(app: &App, root: ComponentId) -> Option<AccessTree> {
    build(app, root, true)
}

/// The tree of control `id` and its items, without the controls inside it
/// (each painted control's window holds its own on Win32).
pub fn build_control_tree(app: &App, id: ComponentId) -> Option<AccessTree> {
    build(app, id, false)
}

fn build(app: &App, root: ComponentId, deep: bool) -> Option<AccessTree> {
    super::classes::ensure_registered();
    app.control(root)?;
    let mut tree = AccessTree {
        root: node_id(root, None),
        focus: node_id(root, None),
        nodes: Vec::new(),
    };
    add_control(app, root, deep, true, &mut tree);
    Some(tree)
}

fn add_control(
    app: &App,
    id: ComponentId,
    deep: bool,
    is_root: bool,
    tree: &mut AccessTree,
) -> Option<u64> {
    let c = app.control(id)?;
    if !is_root && !c.ctl().visible() {
        return None;
    }
    let mut info = accessible_info(app, id)?;
    if !is_root && info.role == AccessibleRole::None {
        return None;
    }
    info.bounds = screen_bounds(app, id);
    let numeric = numeric_of(c, info.role);
    let actions = default_actions(&info, numeric.as_ref());
    let me = node_id(id, None);
    if info.states.focused {
        tree.focus = me;
    }
    let pos = tree.nodes.len();
    tree.nodes.push(AccessNode {
        node: me,
        control: id,
        item: None,
        info,
        numeric,
        actions,
        children: Vec::new(),
    });
    let mut children = Vec::new();
    let origin = app.client_to_screen(id, Point::new(0, 0));
    let control_bounds = tree.nodes[pos].info.bounds;
    let focused = tree.nodes[pos].info.states.focused;
    let disabled = tree.nodes[pos].info.states.unavailable;
    for item in class_items(c, app) {
        let at = add_item(id, item, origin, control_bounds, focused, disabled, tree);
        children.push(tree.nodes[at].node);
    }
    if deep {
        for child in c.ctl().children().to_vec() {
            if let Some(n) = add_control(app, child, true, false, tree) {
                children.push(n);
            }
        }
    }
    tree.nodes[pos].children = children;
    Some(me)
}

/// Adds `item` (and its children) to `tree`; its index in `tree.nodes`.
fn add_item(
    control: ComponentId,
    item: AccessibleItem,
    origin: Point,
    control_bounds: Rect,
    control_focused: bool,
    disabled: bool,
    tree: &mut AccessTree,
) -> usize {
    let me = node_id(control, Some(item.key));
    let bounds = if item.bounds.is_empty() {
        control_bounds
    } else {
        item.bounds.offset(origin.x, origin.y)
    };
    let mut states = item.states;
    states.focused = control_focused && item.states.focused;
    states.unavailable |= disabled;
    if states.focused {
        tree.focus = me;
    }
    let info = AccessibleInfo {
        id: Some(control),
        role: item.role,
        name: item.name,
        description: item.description,
        value: item.value,
        states,
        bounds,
        ..Default::default()
    };
    let actions = if states.unavailable {
        AccessActions::NONE
    } else {
        item.actions
    };
    let pos = tree.nodes.len();
    tree.nodes.push(AccessNode {
        node: me,
        control,
        item: Some(item.key),
        info,
        numeric: item.numeric,
        actions,
        children: Vec::new(),
    });
    let own_bounds = !item.bounds.is_empty();
    let kids: Vec<usize> = item
        .children
        .into_iter()
        .map(|c| {
            add_item(
                control,
                c,
                origin,
                control_bounds,
                control_focused,
                disabled,
                tree,
            )
        })
        .collect();
    // A row without bounds of its own spans its cells.
    if !own_bounds && !kids.is_empty() {
        let mut u: Option<Rect> = None;
        for &k in &kids {
            if let Some(b) =
                Some(tree.nodes[k].info.bounds).filter(|b| !b.is_empty() && *b != control_bounds)
            {
                u = Some(match u {
                    None => b,
                    Some(r) => Rect::new(
                        r.left.min(b.left),
                        r.top.min(b.top),
                        r.right.max(b.right),
                        r.bottom.max(b.bottom),
                    ),
                });
            }
        }
        if let Some(u) = u {
            tree.nodes[pos].info.bounds = u;
        }
    }
    tree.nodes[pos].children = kids.iter().map(|&k| tree.nodes[k].node).collect();
    pos
}

// ---- actions --------------------------------------------------------------

/// Runs `action` on control `id` (`item` `None`) or one of its items, as an
/// assistive technology asked; whether it was done.  The class's handler
/// ([`set_class_accessible_action`]) first; then, for the control itself:
/// `Click` clicks it, `Focus` focuses it, `SetValue` sets `Text` (or the
/// range value), `SetNumericValue`/`Increment`/`Decrement` set `Position`
/// or `Value`, `ScrollIntoView` succeeds (the control is in its form).
pub fn perform_action(
    app: &mut App,
    id: ComponentId,
    item: Option<u32>,
    action: &AccessAction,
) -> bool {
    super::classes::ensure_registered();
    let Some(c) = app.control(id) else {
        return false;
    };
    if !c.ctl().enabled() {
        return false;
    }
    let t = c.as_any().type_id();
    let class = CLASS_ACTIONS.with(|v| {
        v.borrow()
            .iter()
            .find(|(x, _)| *x == t)
            .map(|(_, f)| f.clone())
    });
    if let Some(f) = class
        && let Some(done) = f(app, id, item, action)
    {
        app.sync();
        return done;
    }
    if item.is_some() {
        return matches!(action, AccessAction::ScrollIntoView);
    }
    let done = default_action(app, id, action);
    app.sync();
    done
}

fn default_action(app: &mut App, id: ComponentId, action: &AccessAction) -> bool {
    let Some(info) = accessible_info(app, id) else {
        return false;
    };
    let numeric = app.control(id).and_then(|c| numeric_of(c, info.role));
    match action {
        AccessAction::Click => {
            app.click(id);
            true
        }
        AccessAction::Focus => app.set_focus(id),
        AccessAction::ScrollIntoView => true,
        AccessAction::SetValue(s) if numeric.is_some() => match s.trim().parse::<f64>() {
            Ok(v) => set_numeric(app, id, numeric, v),
            Err(_) => false,
        },
        AccessAction::SetValue(s) => {
            if info.states.read_only {
                return false;
            }
            app.control_mut(id)
                .is_some_and(|c| c.set_prop("Text", Value::Str(s.clone())).is_ok())
        }
        AccessAction::SetNumericValue(v) => set_numeric(app, id, numeric, *v),
        AccessAction::Increment | AccessAction::Decrement => {
            let Some(n) = numeric else { return false };
            let step = if n.step > 0.0 { n.step } else { 1.0 };
            let v = if *action == AccessAction::Increment {
                n.value + step
            } else {
                n.value - step
            };
            set_numeric(app, id, numeric, v)
        }
        AccessAction::Expand | AccessAction::Collapse => {
            let on = *action == AccessAction::Expand;
            app.control_mut(id).is_some_and(|c| {
                c.set_prop("DroppedDown", Value::Bool(on)).is_ok()
                    || c.set_prop("Expanded", Value::Bool(on)).is_ok()
            })
        }
    }
}

fn set_numeric(app: &mut App, id: ComponentId, numeric: Option<NumericValue>, v: f64) -> bool {
    let Some(n) = numeric else { return false };
    let v = v.clamp(n.min.min(n.max), n.max.max(n.min));
    let Some(c) = app.control_mut(id) else {
        return false;
    };
    for name in ["Position", "Value"] {
        let Some(old) = c.get_prop(name) else {
            continue;
        };
        let value = match old {
            Value::Int(_) => Value::Int(v.round() as i64),
            Value::Float(_) => Value::Float(v),
            _ => Value::Str(v.to_string()),
        };
        return c.set_prop(name, value).is_ok();
    }
    false
}

// ---- AccessKit --------------------------------------------------------------

/// The AccessKit role of `role` (the MSAA set of [`AccessibleRole`]).
pub fn accesskit_role(role: AccessibleRole, info: &AccessibleInfo) -> accesskit::Role {
    use AccessibleRole as R;
    use accesskit::Role as K;
    match role {
        R::Default | R::Client | R::Pane => K::Pane,
        R::None | R::WhiteSpace => K::GenericContainer,
        R::TitleBar => K::TitleBar,
        R::MenuBar => K::MenuBar,
        R::ScrollBar => K::ScrollBar,
        R::Grip | R::Separator | R::Border => K::Splitter,
        R::Sound | R::Animation => K::Image,
        R::Cursor | R::Caret => K::Caret,
        R::Alert => K::Alert,
        R::Window => K::Window,
        R::MenuPopup => K::Menu,
        R::MenuItem => K::MenuItem,
        R::ToolTip | R::HelpBalloon => K::Tooltip,
        R::Application => K::Application,
        R::Document => K::Document,
        R::Chart | R::Diagram | R::Equation => K::Figure,
        R::Dialog => K::Dialog,
        R::Grouping => K::Group,
        R::ToolBar => K::Toolbar,
        R::StatusBar => K::Status,
        R::Table => K::Table,
        R::ColumnHeader => K::ColumnHeader,
        R::RowHeader => K::RowHeader,
        R::Column => K::Group,
        R::Row => K::Row,
        R::Cell => K::Cell,
        R::Link => K::Link,
        R::Character | R::StaticText => K::Label,
        R::List => K::List,
        R::ListItem => K::ListItem,
        R::Outline => K::Tree,
        R::OutlineItem => K::TreeItem,
        R::PageTab => K::Tab,
        R::PropertyPage => K::TabPanel,
        R::Indicator | R::ProgressBar => K::ProgressIndicator,
        R::Graphic => K::Image,
        R::Text if info.states.multi_line => K::MultilineTextInput,
        R::Text if info.states.protected => K::PasswordInput,
        R::Text | R::HotkeyField | R::IpAddress => K::TextInput,
        R::PushButton
        | R::ButtonDropDown
        | R::ButtonMenu
        | R::ButtonDropDownGrid
        | R::SplitButton
        | R::OutlineButton => K::Button,
        R::CheckButton => K::CheckBox,
        R::RadioButton => K::RadioButton,
        R::ComboBox | R::DropList => K::ComboBox,
        R::Dial | R::Slider => K::Slider,
        R::SpinButton => K::SpinButton,
        R::PageTabList => K::TabList,
        R::Clock => K::Timer,
    }
}

/// The AccessKit update holding all of `tree`: bounds relative to
/// `origin` (the top-left of the native window's client area, screen
/// coordinates in logical pixels), scaled by `scale` (device pixels per
/// logical pixel).
pub fn to_accesskit(tree: &AccessTree, origin: Point, scale: f64) -> accesskit::TreeUpdate {
    use accesskit::{Action, Node, NodeId, Toggled, TreeId, TreeInfo};
    let nodes = tree
        .nodes
        .iter()
        .map(|n| {
            let i = &n.info;
            let mut node = Node::new(accesskit_role(i.role, i));
            if !i.name.is_empty() {
                node.set_label(i.name.clone());
            }
            if !i.description.is_empty() {
                node.set_description(i.description.clone());
            }
            if let Some(v) = &i.value
                && !i.states.protected
            {
                node.set_value(v.clone());
            } else if i.role == AccessibleRole::StaticText && !i.name.is_empty() {
                // AccessKit names a label by its value.
                node.set_value(i.name.clone());
            }
            if let Some(v) = n.numeric {
                node.set_numeric_value(v.value);
                node.set_min_numeric_value(v.min);
                node.set_max_numeric_value(v.max);
                if v.step > 0.0 {
                    node.set_numeric_value_step(v.step);
                }
            }
            if !i.keyboard_shortcut.is_empty() {
                node.set_access_key(i.keyboard_shortcut.clone());
            }
            let s = &i.states;
            if s.unavailable {
                node.set_disabled();
            }
            if s.read_only {
                node.set_read_only();
            }
            if s.invisible {
                node.set_hidden();
            }
            if let Some(c) = s.checked {
                node.set_toggled(if c { Toggled::True } else { Toggled::False });
            }
            if let Some(e) = s.expanded {
                node.set_expanded(e);
            }
            if n.item.is_some()
                && matches!(
                    i.role,
                    AccessibleRole::PageTab
                        | AccessibleRole::ListItem
                        | AccessibleRole::OutlineItem
                        | AccessibleRole::Row
                        | AccessibleRole::Cell
                )
            {
                node.set_selected(s.selected);
            }
            let b = i.bounds;
            node.set_bounds(accesskit::Rect::new(
                f64::from(b.left - origin.x) * scale,
                f64::from(b.top - origin.y) * scale,
                f64::from(b.right - origin.x) * scale,
                f64::from(b.bottom - origin.y) * scale,
            ));
            let a = n.actions;
            for (flag, action) in [
                (AccessActions::CLICK, Action::Click),
                (AccessActions::FOCUS, Action::Focus),
                (AccessActions::EXPAND, Action::Expand),
                (AccessActions::COLLAPSE, Action::Collapse),
                (AccessActions::SET_VALUE, Action::SetValue),
                (AccessActions::INCREMENT, Action::Increment),
                (AccessActions::DECREMENT, Action::Decrement),
                (AccessActions::SCROLL_INTO_VIEW, Action::ScrollIntoView),
            ] {
                if a.contains(flag) {
                    node.add_action(action);
                }
            }
            node.set_children(n.children.iter().map(|c| NodeId(*c)).collect::<Vec<_>>());
            (NodeId(n.node), node)
        })
        .collect();
    let mut info = TreeInfo::new(NodeId(tree.root));
    info.toolkit_name = Some("CCL".to_string());
    info.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_string());
    accesskit::TreeUpdate {
        nodes,
        tree: Some(info),
        tree_id: TreeId::ROOT,
        focus: NodeId(tree.focus),
    }
}

/// The node and [`AccessAction`] of an AccessKit action request (`None`
/// for actions CCL does not support).
pub fn request_from_accesskit(req: &accesskit::ActionRequest) -> Option<(u64, AccessAction)> {
    use accesskit::{Action, ActionData};
    let action = match req.action {
        Action::Click => AccessAction::Click,
        Action::Focus => AccessAction::Focus,
        Action::Expand => AccessAction::Expand,
        Action::Collapse => AccessAction::Collapse,
        Action::Increment => AccessAction::Increment,
        Action::Decrement => AccessAction::Decrement,
        Action::ScrollIntoView => AccessAction::ScrollIntoView,
        Action::SetValue => match &req.data {
            Some(ActionData::Value(s)) => AccessAction::SetValue(s.to_string()),
            Some(ActionData::NumericValue(v)) => AccessAction::SetNumericValue(*v),
            _ => return None,
        },
        _ => return None,
    };
    Some((req.target_node.0, action))
}
