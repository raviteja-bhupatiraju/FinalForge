//! `PropertyGrid` (feature `property-grid`; N5 of the .NET gap packages):
//! WinForms' `PropertyGrid` for any [`Reflect`] object.
//!
//! * Shows a component (`SelectedObject`, designable in `.rfm`; or
//!   [`PropertyGrid::select_object`] / [`PropertyGrid::select_objects`] in
//!   code: the properties several components share, blank where their
//!   values differ, written to all of them), or any object of the program
//!   ([`PropertyGrid::set_object`], [`PropertyGrid::set_shared`]; with
//!   feature `binding`, [`PropertyGrid::set_observable`] repaints when the
//!   view model raises `PropertyChanged`).
//! * `PropertySort`: `psCategorized` (headings from `#[meta(category =
//!   ..)]`, else [`crate::reflect::default_category`] with feature
//!   `prop-meta`) or `psAlphabetical`; the toolbar (`ToolbarVisible`)
//!   switches between them.  [`PropertyGrid::set_grouped`] is the calm
//!   alternative: pinned favorites, a [`GroupPlan`]'s essentials and
//!   common properties first, the other categories closed.
//! * `HelpVisible`: the description pane (`#[meta(description = ..)]`).
//! * An editor per type: a check box for `Bool` (and the members of a
//!   set, which expands), a drop-down list for enumerations and
//!   references, color names plus the color dialog, the font dialog for
//!   `Font`, an in-place edit for text and numbers (Enter or leaving it
//!   applies, Esc reverts), nested objects and collection items expand
//!   with +/-.  Properties that differ from their default are bold.
//! * [`PropertyGrid::set_events`] lists the events instead (a drop-down of
//!   handlers from the candidate source, `OnEventDblClick` to create one).
//! * Owners that apply changes themselves (an undo stack) answer
//!   `OnEdit` and set `handled`; `OnEllipsis` opens the "..." dialogs the
//!   grid does not know; [`PropertyGrid::set_row_decorator`] adjusts the
//!   rows after they are built and [`PropertyGrid::set_candidates`]
//!   supplies the lists of drop-downs.
//! * `#[meta(browsable = false)]` hides a property; `ReadOnly` (or a
//!   property the grid cannot write: a picture, a plain object's
//!   reference) refuses edits; a value `set_prop` rejects is reported in
//!   [`PropertyGrid::last_error`]; `#[nostore]` properties are gray.
//! * `OnPropertyValueChanged` after every change made in the grid.

mod rows;
mod text;
mod view;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub use rows::{
    COMMON, ESSENTIALS, FAVORITES, GridObject, GridRow, GroupPlan, parse_value, value_text,
};
pub use text::{common_shortcuts, describe, hint_of, kind_label, set_chips, typeahead_match};

use crate::app::App;
use crate::component::{Component, ComponentId, Operation};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::TextMetrics;
use crate::reflect::{PropKind, Reflect, Value};
use crate::stdctrls::{ComboBox, ComboBoxStyle, Edit};
use crate::types::*;

crate::ccl_enum! {
    /// `PropertySort`: rows under category headings, or one alphabetical list.
    #[derive(Default)]
    pub enum PropertySort {
        #[default]
        Categorized => "psCategorized",
        Alphabetical => "psAlphabetical",
    }
}

/// `PropertyValueChangedEventArgs`: property `property` (a dotted path)
/// changed in the grid from `old_value` to `new_value` (of the first
/// object shown).
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyValueChangedArgs {
    pub property: String,
    pub old_value: Value,
    pub new_value: Value,
}

/// A value was entered for `path` (the members of a set report the whole
/// set, written `[a, b]`).  An owner that applies the change itself (through
/// an undo stack) does so and sets `handled`; the grid then writes nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyEditArgs {
    pub path: String,
    pub text: String,
    /// The components the grid showed when the value was entered (an
    /// editor can commit after the selection moved on).
    pub targets: Vec<ComponentId>,
    pub handled: bool,
}

/// The "..." button of `path` was clicked, or an event row was double
/// clicked.  An owner that opens the dialog sets `handled`; otherwise
/// the grid opens its own color and font dialogs.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyPathArgs {
    pub path: String,
    pub kind: Option<PropKind>,
    pub handled: bool,
}

/// The list a drop-down editor offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidates {
    pub items: Vec<String>,
    /// Other text may be typed (a combo box, not a fixed list).
    pub editable: bool,
}

/// Adjusts the rows after they are built (`objects`, the `prefix` of the
/// object shown inside the first one, whether events are listed).
pub type RowDecorator = Rc<dyn Fn(&App, &[GridObject], &str, bool, &mut Vec<GridRow>)>;
/// The list for the editor of a row (`None`: the grid's own).
pub type CandidateSource = Rc<dyn Fn(&App, &PropertyGrid, &GridRow) -> Option<Candidates>>;
/// What the grouped view leads with for a class (`class`, `events`).
pub type GroupSource = Rc<dyn Fn(&str, bool) -> GroupPlan>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditorKind {
    Text,
    /// 0: a fixed list, 1: editable.
    Combo(usize),
}

/// The property grid control.
pub struct PropertyGrid {
    pub ctl: ControlBase,
    objects: Vec<GridObject>,
    /// `SelectedObject` set without an application at hand: rows are
    /// rebuilt on the next idle.
    needs_rebuild: bool,
    /// Raised by a view model's `PropertyChanged`: repaint on idle.
    changed: Rc<Cell<bool>>,
    unsubscribe: Vec<Box<dyn FnOnce()>>,
    rows: Vec<GridRow>,
    expanded: HashSet<String>,
    collapsed: HashSet<String>,
    selected: Option<String>,
    top: usize,
    pub(crate) property_sort: PropertySort,
    pub(crate) help_visible: bool,
    pub(crate) toolbar_visible: bool,
    pub(crate) read_only: bool,
    pub(crate) name_width: i32,
    pub(crate) item_height: i32,
    pub(crate) indent: i32,
    pub(crate) category_color: Color,
    pub(crate) line_color: Color,
    last_error: String,
    /// Events instead of properties.
    events: bool,
    /// The object shown inside the first one (`Panels[1]`), or `""`.
    prefix: String,
    /// The form whose components a reference may name, when not the
    /// owner of the first component.
    root: Option<ComponentId>,
    /// Anything the owner's hooks want to find again.
    pub owner_data: Option<Rc<dyn std::any::Any>>,
    decorator: Option<RowDecorator>,
    candidates: Option<CandidateSource>,
    group_source: Option<GroupSource>,
    filter: String,
    /// The calm arrangement: favorites, essentials, common, then closed categories.
    grouped: bool,
    /// Only properties that differ from their default.
    modified_only: bool,
    /// Grouped headings whose open state differs from the default.
    toggled_cats: HashSet<String>,
    /// Pinned property names per class (lower case).
    pinned: HashMap<String, HashSet<String>>,
    /// The class of the first component shown.
    class: String,
    /// The user dragged the divider: the name column stays where it was put (until then it is at
    /// least as wide as the longest property name, whatever the font).
    user_split: bool,
    auto_name: Cell<i32>,
    auto_key: Cell<(usize, i32)>,
    /// The description pane shows two lines instead of one (a click on it switches).
    desc_two_lines: bool,
    /// Some row has guide text: the description pane keeps two lines so it can show it.
    guided: bool,
    /// Type-ahead: what was typed and when.
    typed: (String, Option<std::time::Instant>),
    last_mouse: Point,
    split_drag: bool,
    thumb_grab: Option<i32>,
    edit: Option<ComponentId>,
    combos: [Option<ComponentId>; 2],
    editing: Option<(String, EditorKind)>,
    /// The components when the open editor was opened.
    edit_targets: Vec<ComponentId>,
    drop_next: bool,
    drop_on_up: Option<ComponentId>,
    /// `OnPropertyValueChanged`.
    pub on_property_value_changed: Event<PropertyValueChangedArgs>,
    /// `OnSelectedObjectsChanged`.
    pub on_selected_objects_changed: Event<()>,
    /// A value was entered: the owner may apply it (see [`PropertyEditArgs`]).
    pub on_edit: Event<PropertyEditArgs>,
    /// The "..." button of a row was clicked.
    pub on_ellipsis: Event<PropertyPathArgs>,
    /// An event row was double clicked (create / show the handler).
    pub on_event_dbl_click: Event<PropertyPathArgs>,
    /// The user changed the view state (a pin, a grouped heading opened or closed): save it.
    pub on_pins_changed: Event<()>,
    /// Ctrl+Backspace: the owner resets the selected row to its default.
    pub on_reset: Event<()>,
    /// Ctrl+F: the owner focuses its search box.
    pub on_find: Event<()>,
}

impl std::fmt::Debug for PropertyGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PropertyGrid")
            .field("objects", &self.objects)
            .field("rows", &self.rows.len())
            .finish()
    }
}

impl Default for PropertyGrid {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(240, 320);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        // Each row has a tip of its own (`hint_show`); this one only switches tips on.
        ctl.set_hint("Property");
        ctl.set_show_hint(true);
        PropertyGrid {
            ctl,
            objects: Vec::new(),
            needs_rebuild: false,
            changed: Rc::new(Cell::new(false)),
            unsubscribe: Vec::new(),
            rows: Vec::new(),
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            selected: None,
            top: 0,
            property_sort: PropertySort::Categorized,
            help_visible: true,
            toolbar_visible: true,
            read_only: false,
            name_width: 110,
            item_height: 20,
            indent: 12,
            category_color: Color::BTN_FACE,
            line_color: Color::Rgb(228, 228, 228),
            last_error: String::new(),
            events: false,
            prefix: String::new(),
            root: None,
            owner_data: None,
            decorator: None,
            candidates: None,
            group_source: None,
            filter: String::new(),
            grouped: false,
            modified_only: false,
            toggled_cats: HashSet::new(),
            pinned: HashMap::new(),
            class: String::new(),
            user_split: false,
            auto_name: Cell::new(0),
            auto_key: Cell::new((usize::MAX, 0)),
            desc_two_lines: false,
            guided: false,
            typed: (String::new(), None),
            last_mouse: Point::new(-1, -1),
            split_drag: false,
            thumb_grab: None,
            edit: None,
            combos: [None, None],
            editing: None,
            edit_targets: Vec::new(),
            drop_next: false,
            drop_on_up: None,
            on_property_value_changed: Event::new(),
            on_selected_objects_changed: Event::new(),
            on_edit: Event::new(),
            on_ellipsis: Event::new(),
            on_event_dbl_click: Event::new(),
            on_pins_changed: Event::new(),
            on_reset: Event::new(),
            on_find: Event::new(),
        }
    }
}

impl PropertyGrid {
    crate::property! {
        /// `PropertySort`: categorized (default) or alphabetical (applied
        /// by the next refresh; [`PropertyGrid::set_sort`] refreshes now).
        property_sort, set_property_sort: PropertySort => Dirty::PAINT;
        /// `HelpVisible`: the description pane under the rows.
        help_visible, set_help_visible: bool => Dirty::PAINT;
        /// `ToolbarVisible`: the categorized / alphabetical buttons.
        toolbar_visible, set_toolbar_visible: bool => Dirty::PAINT;
        /// `ReadOnly`: shows values without letting them change.
        read_only, set_read_only: bool => Dirty::PAINT;
        /// `NameWidth`: the width of the name column.
        name_width, set_name_width: i32 => Dirty::PAINT;
        /// `ItemHeight`: the minimum row height.
        item_height, set_item_height: i32 => Dirty::PAINT;
        /// `Indent`: horizontal step of each nesting level in pixels.
        indent, set_indent: i32 => Dirty::PAINT;
        /// `CategoryColor`: the background of category headings.
        category_color, set_category_color: Color => Dirty::PAINT;
        /// `LineColor`: the grid lines.
        line_color, set_line_color: Color => Dirty::PAINT;
    }

    fn me(&self) -> ComponentId {
        self.ctl.base.id()
    }

    // ---- what is shown --------------------------------------------------------

    /// `SelectedObject` as a component (`None` also when the grid shows a
    /// plain object or several).
    pub fn selected_object(&self) -> Option<ComponentId> {
        match self.objects.as_slice() {
            [GridObject::Component(id)] => Some(*id),
            _ => None,
        }
    }
    /// `SelectedObject := id` without an application at hand (`.rfm`,
    /// `set_prop`): the rows follow on the next idle or [`Self::refresh`].
    pub fn set_selected_object(&mut self, id: Option<ComponentId>) {
        if self.selected_object() != id || (id.is_none() && !self.objects.is_empty()) {
            self.replace_objects(id.map(GridObject::Component).into_iter().collect());
            self.needs_rebuild = true;
        }
    }
    /// The objects shown.
    pub fn objects(&self) -> &[GridObject] {
        &self.objects
    }
    /// The first component shown.
    pub fn target(&self) -> Option<ComponentId> {
        self.objects.iter().find_map(|o| match o {
            GridObject::Component(id) => Some(*id),
            GridObject::Object(_) => None,
        })
    }
    /// Every component shown.
    pub fn targets(&self) -> Vec<ComponentId> {
        self.objects
            .iter()
            .filter_map(|o| match o {
                GridObject::Component(id) => Some(*id),
                GridObject::Object(_) => None,
            })
            .collect()
    }
    /// Shows component `id` (or nothing).
    pub fn select_object(&mut self, app: &mut App, id: Option<ComponentId>) {
        self.set_objects(app, id.map(GridObject::Component).into_iter().collect());
    }
    /// `SelectedObjects`: the properties the components share; a value
    /// entered is written to all of them.
    pub fn select_objects(&mut self, app: &mut App, ids: &[ComponentId]) {
        self.set_objects(app, ids.iter().map(|i| GridObject::Component(*i)).collect());
    }
    /// Shows `targets` of a form designed under `root` (references name
    /// the components of `root`), without raising `OnSelectedObjectsChanged`.
    pub fn set_targets(&mut self, app: &App, root: Option<ComponentId>, targets: Vec<ComponentId>) {
        let objects: Vec<GridObject> = targets.into_iter().map(GridObject::Component).collect();
        if objects.first() != self.objects.first() {
            self.top = 0;
        }
        self.replace_objects(objects);
        self.root = root;
        self.refresh(app);
    }
    /// [`Self::set_targets`] for one component.
    pub fn set_target(
        &mut self,
        app: &App,
        root: Option<ComponentId>,
        target: Option<ComponentId>,
    ) {
        self.set_targets(app, root, target.into_iter().collect());
    }
    /// Shows the object at `prefix` inside `target` (a collection item,
    /// `Panels[1]`): the rows' paths start with the prefix.
    pub fn set_item(
        &mut self,
        app: &App,
        root: Option<ComponentId>,
        target: ComponentId,
        prefix: &str,
    ) {
        self.prefix = prefix.to_string();
        self.set_targets(app, root, vec![target]);
    }
    /// The prefix of the object shown inside the first one.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
    /// Shows any object of the program.
    pub fn set_object(&mut self, app: &mut App, obj: Rc<RefCell<dyn Reflect>>) {
        self.set_objects(app, vec![GridObject::Object(obj)]);
    }
    /// Shows a shared object (`Rc<RefCell<T>>`, an `observable!` view
    /// model's `Shared<T>`).
    pub fn set_shared<T: Reflect + 'static>(&mut self, app: &mut App, obj: Rc<RefCell<T>>) {
        self.set_object(app, obj);
    }
    /// Shows an `observable!` view model and repaints when it raises
    /// `PropertyChanged`.
    #[cfg(feature = "binding")]
    pub fn set_observable<T: crate::binding::Observable + 'static>(
        &mut self,
        app: &mut App,
        obj: Rc<RefCell<T>>,
    ) {
        self.set_object(app, obj.clone());
        let flag = self.changed.clone();
        let sub = obj.borrow().notifier().subscribe(move |_| flag.set(true));
        let weak = Rc::downgrade(&obj);
        self.unsubscribe.push(Box::new(move || {
            if let Some(o) = weak.upgrade()
                && let Ok(o) = o.try_borrow()
            {
                o.notifier().unsubscribe(sub);
            }
        }));
    }
    /// Shows `objects` (any mix).
    pub fn set_objects(&mut self, app: &mut App, objects: Vec<GridObject>) {
        let same = objects == self.objects;
        self.replace_objects(objects);
        if !same {
            self.top = 0;
            self.selected = None;
            self.expanded.clear();
        }
        self.refresh(app);
        if !same {
            crate::fire!(self.on_selected_objects_changed, app, self, &mut ());
        }
    }
    fn replace_objects(&mut self, objects: Vec<GridObject>) {
        if self.editing.is_some() {
            self.editing = None;
        }
        for u in self.unsubscribe.drain(..) {
            u();
        }
        self.objects = objects;
    }

    /// `Events`: list the events instead of the properties (applied by
    /// the next refresh).
    pub fn events(&self) -> bool {
        self.events
    }
    pub fn set_events(&mut self, on: bool) {
        self.events = on;
    }
    /// The form whose components references name (the owner of the first
    /// component unless [`Self::set_targets`] gave another).
    pub fn root(&self, app: &App) -> Option<ComponentId> {
        self.root.or_else(|| {
            self.objects.iter().find_map(|o| match o {
                GridObject::Component(id) => app.get_dyn(*id).map(|c| c.owner().unwrap_or(*id)),
                GridObject::Object(_) => None,
            })
        })
    }
    /// Adjusts the rows after the grid built them (before the filter and
    /// the arrangement): sets values, defaults, pictures, markers and
    /// dialog flags the reflection does not know.  A grid with a decorator
    /// shows the rows' `value` text as built; call [`Self::refresh`] after the
    /// objects change.
    pub fn set_row_decorator(
        &mut self,
        f: impl Fn(&App, &[GridObject], &str, bool, &mut Vec<GridRow>) + 'static,
    ) {
        self.decorator = Some(Rc::new(f));
    }
    /// Supplies the lists of the drop-down editors (references, handlers,
    /// fields...); rows it answers `None` for get the grid's own.
    pub fn set_candidates(
        &mut self,
        f: impl Fn(&App, &PropertyGrid, &GridRow) -> Option<Candidates> + 'static,
    ) {
        self.candidates = Some(Rc::new(f));
    }
    /// Supplies what the grouped view leads with for a class.
    pub fn set_group_source(&mut self, f: impl Fn(&str, bool) -> GroupPlan + 'static) {
        self.group_source = Some(Rc::new(f));
    }

    /// Re-reads the properties (after the objects changed shape).
    pub fn refresh(&mut self, app: &App) {
        self.needs_rebuild = false;
        self.objects.retain(|o| match o {
            GridObject::Component(id) => app.exists(*id),
            GridObject::Object(_) => true,
        });
        let opts = rows::BuildOptions {
            expanded: &self.expanded,
            components: rows::any_component(&self.objects),
            events: self.events,
            prefix: &self.prefix,
        };
        let mut all = rows::build(app, &self.objects, &opts);
        if let Some(d) = self.decorator.clone() {
            d(app, &self.objects, &self.prefix, self.events, &mut all);
        }
        self.class = self
            .target()
            .and_then(|t| app.get_dyn(t))
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        if self.modified_only {
            all = modified_rows(all);
        }
        let f = self.filter.to_ascii_lowercase();
        if !f.is_empty() {
            // A filtered row keeps its sub-rows.
            let mut out = Vec::new();
            let mut keep_depth: Option<usize> = None;
            for r in all {
                if let Some(d) = keep_depth {
                    if r.depth > d {
                        out.push(r);
                        continue;
                    }
                    keep_depth = None;
                }
                if r.name.to_ascii_lowercase().contains(&f)
                    || r.path.to_ascii_lowercase().contains(&f)
                {
                    keep_depth = Some(r.depth);
                    out.push(r);
                }
            }
            all = out;
        }
        if self.grouped_active() {
            let plan = self
                .group_source
                .as_ref()
                .map(|g| g(&self.class, self.events))
                .unwrap_or_default();
            let pins = self
                .pinned
                .get(&self.class.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            all = rows::group(all, &plan, &pins, &self.toggled_cats);
        } else if self.property_sort == PropertySort::Categorized && self.prefix.is_empty() {
            all = rows::categorize(all, &self.collapsed);
        }
        self.rows = all;
        self.guided = self
            .rows
            .iter()
            .any(|r| !r.guide.is_empty() || (r.is_category() && !r.description.is_empty()));
        if self
            .selected
            .as_ref()
            .is_some_and(|k| self.row(k).is_none())
        {
            self.selected = None;
        }
        if self.selected.is_none() {
            self.selected = self
                .rows
                .iter()
                .find(|r| !r.is_category())
                .map(GridRow::key);
        }
        self.top = self.top.min(self.rows.len().saturating_sub(1));
        self.ctl.invalidate();
    }

    fn grouped_active(&self) -> bool {
        self.grouped && self.prefix.is_empty() && self.filter.is_empty()
    }

    /// `PropertySort := sort`, rows rebuilt.
    pub fn set_sort(&mut self, app: &App, sort: PropertySort) {
        self.property_sort = sort;
        self.refresh(app);
    }

    /// Only the properties containing `text` in their name or path.
    pub fn filter(&self) -> &str {
        &self.filter
    }
    pub fn set_filter(&mut self, app: &App, text: impl Into<String>) {
        self.filter = text.into();
        self.top = 0;
        self.refresh(app);
    }
    /// Switches between the grouped arrangement and the flat or categorized list.
    pub fn set_grouped(&mut self, app: &App, on: bool) {
        self.grouped = on;
        self.top = 0;
        self.refresh(app);
    }
    pub fn is_grouped(&self) -> bool {
        self.grouped
    }
    pub fn set_modified_only(&mut self, app: &App, on: bool) {
        self.modified_only = on;
        self.top = 0;
        self.refresh(app);
    }
    pub fn is_modified_only(&self) -> bool {
        self.modified_only
    }
    /// Sets the arrangement without telling the owner (restoring saved settings).
    pub fn set_view(&mut self, app: &App, grouped: bool, modified_only: bool) {
        self.grouped = grouped;
        self.modified_only = modified_only;
        self.top = 0;
        self.refresh(app);
    }
    /// Whether the property `name` is pinned for the current class.
    pub fn is_pinned(&self, name: &str) -> bool {
        self.pinned
            .get(&self.class.to_ascii_lowercase())
            .is_some_and(|s| s.contains(name))
    }
    /// The pinned property names of every class (class lower case), for saving.
    pub fn pins(&self) -> Vec<(String, Vec<String>)> {
        let mut v: Vec<(String, Vec<String>)> = self
            .pinned
            .iter()
            .map(|(c, s)| {
                let mut n: Vec<String> = s.iter().cloned().collect();
                n.sort();
                (c.clone(), n)
            })
            .collect();
        v.sort();
        v
    }
    pub fn set_pins(&mut self, pins: Vec<(String, Vec<String>)>) {
        self.pinned = pins
            .into_iter()
            .map(|(c, n)| (c, n.into_iter().collect()))
            .collect();
    }
    /// The grouped headings whose state was changed from the default (for saving).
    pub fn toggled_categories(&self) -> Vec<String> {
        let mut v: Vec<String> = self.toggled_cats.iter().cloned().collect();
        v.sort();
        v
    }
    pub fn set_toggled_categories(&mut self, v: Vec<String>) {
        self.toggled_cats = v.into_iter().collect();
    }
    /// Pins or unpins the property `name` of the current class (a star in the name column).
    pub fn toggle_pin(&mut self, app: &mut App, name: &str) {
        if self.class.is_empty() || name.contains('.') {
            return;
        }
        let set = self
            .pinned
            .entry(self.class.to_ascii_lowercase())
            .or_default();
        if !set.remove(name) {
            set.insert(name.to_string());
        }
        self.refresh(app);
        self.select_key(app.metrics(), name);
        crate::fire!(self.on_pins_changed, app, self, &mut ());
    }

    // ---- rows -------------------------------------------------------------------

    /// The rows shown (category headings, properties, open sub-rows).
    pub fn rows(&self) -> &[GridRow] {
        &self.rows
    }
    /// The row with `key` (a path, `path#member`, or `[Category]`).
    pub fn row(&self, key: &str) -> Option<&GridRow> {
        self.rows.iter().find(|r| r.key() == key)
    }
    pub fn selected_row(&self) -> Option<&GridRow> {
        self.row(self.selected.as_deref()?)
    }
    /// The first visible row.
    pub fn top_row(&self) -> usize {
        self.top
    }
    /// Selects the row with `key`.
    pub fn select_row(&mut self, key: &str) -> bool {
        if self.row(key).is_some() {
            self.selected = Some(key.to_string());
            self.ctl.invalidate();
            true
        } else {
            false
        }
    }
    /// Selects the row with `key` and scrolls it into view.
    pub fn select_key(&mut self, m: &dyn TextMetrics, key: &str) {
        if self.select_row(key) {
            self.scroll_into_view(m);
        }
    }
    /// The text shown for `r`: as the decorator built it, else read from the
    /// objects now (empty where several differ).
    fn shown(&self, app: &App, r: &GridRow) -> String {
        if self.decorator.is_some() {
            r.value.clone()
        } else {
            rows::common_text(app, &self.objects, r)
        }
    }
    /// The text shown for row `key` (empty where several objects differ).
    pub fn value_text(&self, app: &App, key: &str) -> String {
        self.row(key)
            .map(|r| self.shown(app, r))
            .unwrap_or_default()
    }
    /// The class default of `path` as text, for "Reset to default".
    pub fn default_text(&self, app: &App, path: &str) -> Option<String> {
        let c = app.get_dyn(self.target()?)?;
        let def = app.classes.construct(c.class_name())?;
        let v = def.get_path(path)?;
        Some(rows::value_text(app, PropKind::Str, &v))
    }
    /// Puts the selected property's name (or its value) on the clipboard.
    pub fn copy_selected(&self, app: &mut App, value: bool) -> bool {
        let Some(r) = self.selected_row().filter(|r| !r.is_category()).cloned() else {
            return false;
        };
        let text = if value {
            self.shown(app, &r)
        } else {
            r.path.clone()
        };
        app.set_clipboard_text(&text);
        true
    }
    /// Opens or closes a category (`[Layout]`), a nested object, a
    /// collection or a set.
    pub fn set_expanded(&mut self, app: &App, key: &str, open: bool) {
        if let Some(cat) = key.strip_prefix('[').and_then(|k| k.strip_suffix(']')) {
            if self.grouped_active() {
                // Open differs from the heading's default when toggled.
                if open != rows::default_open(cat) {
                    self.toggled_cats.insert(cat.to_string());
                } else {
                    self.toggled_cats.remove(cat);
                }
            } else if open {
                self.collapsed.remove(cat);
            } else {
                self.collapsed.insert(cat.to_string());
            }
        } else if open {
            self.expanded.insert(key.to_string());
        } else {
            self.expanded.remove(key);
        }
        self.refresh(app);
    }
    /// Opens or closes a row on the user's behalf; a heading's state is saved by the owner.
    pub(crate) fn user_expand(&mut self, app: &mut App, key: &str, open: bool) {
        let heading = key.starts_with('[');
        self.set_expanded(app, key, open);
        if heading && self.grouped_active() {
            crate::fire!(self.on_pins_changed, app, self, &mut ());
        }
    }
    /// Why the last value entered was refused (empty: it was accepted).
    pub fn last_error(&self) -> &str {
        &self.last_error
    }
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    // ---- writing ----------------------------------------------------------------

    fn write(
        &mut self,
        app: &mut App,
        path: &str,
        read_only: bool,
        value: Value,
    ) -> Result<(), String> {
        let r = self.write_inner(app, path, read_only, value);
        self.last_error = r.as_ref().err().cloned().unwrap_or_default();
        self.ctl.invalidate();
        r
    }

    fn write_inner(
        &mut self,
        app: &mut App,
        path: &str,
        read_only: bool,
        value: Value,
    ) -> Result<(), String> {
        if self.read_only || read_only {
            return Err(format!("{path} is read-only"));
        }
        let objects = self.objects.clone();
        let old = objects
            .first()
            .and_then(|o| o.with(app, |obj| obj.get_path(path)))
            .flatten()
            .unwrap_or(Value::Nil);
        for o in &objects {
            match o.with_mut(app, |obj| obj.set_path(path, value.clone())) {
                Some(Err(e)) => return Err(e.to_string()),
                Some(Ok(())) => {}
                None => {}
            }
            if let GridObject::Component(id) = o
                && let Some(c) = app.control_mut(*id)
            {
                c.ctl_mut().mark_dirty(Dirty::ALL);
            }
        }
        let new = objects
            .first()
            .and_then(|o| o.with(app, |obj| obj.get_path(path)))
            .flatten()
            .unwrap_or(Value::Nil);
        // A count or a nested object may have changed.
        self.refresh(app);
        let mut args = PropertyValueChangedArgs {
            property: path.to_string(),
            old_value: old,
            new_value: new,
        };
        crate::fire!(self.on_property_value_changed, app, self, &mut args);
        Ok(())
    }

    /// Enters `text` for property `path`: the owner's `OnEdit` may apply it
    /// itself; else it is parsed as `kind` and written to every object.
    fn submit(
        &mut self,
        app: &mut App,
        path: &str,
        kind: Option<PropKind>,
        read_only: bool,
        text: String,
    ) -> Result<(), String> {
        let targets = self.targets();
        self.submit_for(app, path, kind, read_only, text, targets)
    }

    fn submit_for(
        &mut self,
        app: &mut App,
        path: &str,
        kind: Option<PropKind>,
        read_only: bool,
        text: String,
        targets: Vec<ComponentId>,
    ) -> Result<(), String> {
        if self.read_only || read_only {
            self.last_error = format!("{path} is read-only");
            return Err(self.last_error.clone());
        }
        let mut a = PropertyEditArgs {
            path: path.to_string(),
            text: text.clone(),
            targets,
            handled: false,
        };
        crate::fire!(self.on_edit, app, self, &mut a);
        if a.handled {
            self.last_error.clear();
            self.ctl.invalidate();
            return Ok(());
        }
        let Some(kind) = kind else {
            return Err("a category has no value".into());
        };
        let value = match parse_value(app, self.root(app), kind, &text) {
            Ok(v) => v,
            Err(e) => {
                self.last_error = e.clone();
                return Err(e);
            }
        };
        self.write(app, path, false, value)
    }

    /// Enters `text` for row `key` as if typed into its editor.
    pub fn edit_value(&mut self, app: &mut App, key: &str, text: &str) -> Result<(), String> {
        let Some(r) = self.row(key).cloned() else {
            return Err(format!("no property {key}"));
        };
        let Some(kind) = r.kind else {
            return Err("a category has no value".into());
        };
        if r.member.is_some() {
            let want =
                parse_value(app, None, PropKind::Bool, text).map(|v| v.as_bool() == Some(true))?;
            let on = self.value_text(app, key) == "True";
            return if want != on {
                self.toggle(app, key)
            } else {
                Ok(())
            };
        }
        self.submit(app, &r.path, Some(kind), r.read_only, text.to_string())
    }

    /// Flips a `Bool` row or a set member.
    pub fn toggle(&mut self, app: &mut App, key: &str) -> Result<(), String> {
        let Some(r) = self.row(key).cloned() else {
            return Err(format!("no property {key}"));
        };
        let on = self.value_text(app, key) == "True";
        match &r.member {
            Some(m) => {
                let Some(set_row) = self
                    .rows
                    .iter()
                    .find(|x| x.path == r.path && x.member.is_none())
                    .cloned()
                else {
                    return Err(format!("no property {}", r.path));
                };
                let mut members = text::parse_set(&self.shown(app, &set_row));
                if on {
                    members.retain(|x| !x.eq_ignore_ascii_case(m));
                } else {
                    members.push(m.clone());
                }
                // Keep declaration order.
                let ordered: Vec<String> = set_row
                    .values
                    .iter()
                    .filter(|v| members.iter().any(|x| x.eq_ignore_ascii_case(v)))
                    .cloned()
                    .collect();
                self.submit(
                    app,
                    &r.path,
                    Some(PropKind::Set),
                    set_row.read_only,
                    format!("[{}]", ordered.join(", ")),
                )
            }
            None if r.kind == Some(PropKind::Bool) => self.submit(
                app,
                &r.path,
                Some(PropKind::Bool),
                r.read_only,
                if on { "False".into() } else { "True".into() },
            ),
            None => Err(format!("{} is not a boolean", r.path)),
        }
    }

    /// Resets row `key` to its default value (`#[meta(default = ..)]` or
    /// the class default).
    pub fn reset_property(&mut self, app: &mut App, key: &str) -> Result<(), String> {
        let Some(r) = self.row(key).cloned() else {
            return Err(format!("no property {key}"));
        };
        let (Some(kind), Some(d)) = (r.kind, r.default_value.clone()) else {
            return Err(format!("{} has no default", r.path));
        };
        // The default is `.rfm` text: `'abc'` for a string.
        let text = if kind == PropKind::Str {
            d.trim_matches('\'').to_string()
        } else {
            d
        };
        self.submit(app, &r.path, Some(kind), r.read_only, text)
    }

    /// Whether row `key` differs from its default (drawn bold).
    pub fn is_modified(&self, app: &App, key: &str) -> bool {
        let Some(r) = self.row(key) else { return false };
        if self.decorator.is_some() {
            return !r.is_default;
        }
        match (&r.default_value, r.kind) {
            (Some(d), Some(k))
                if r.member.is_none() && !matches!(k, PropKind::Object | PropKind::Collection) =>
            {
                let v = self.value_text(app, key);
                v != *d && v != d.trim_matches('\'')
            }
            (_, Some(PropKind::Event)) => !self.value_text(app, key).is_empty(),
            _ => false,
        }
    }

    // ---- editors ----------------------------------------------------------------

    /// The list and style of the drop-down editor of `r`.
    fn candidates_of(&self, app: &App, r: &GridRow, value: &str) -> (Vec<String>, ComboBoxStyle) {
        if let Some(c) = self.candidates.clone().and_then(|f| f(app, self, r)) {
            return (
                c.items,
                if c.editable {
                    ComboBoxStyle::DropDown
                } else {
                    ComboBoxStyle::DropDownList
                },
            );
        }
        match r.kind {
            Some(PropKind::Ident) => (r.values.clone(), ComboBoxStyle::DropDownList),
            Some(PropKind::Color) => {
                let mut items = color_names();
                if !items.iter().any(|i| i == value) {
                    items.insert(0, value.to_string());
                }
                (items, ComboBoxStyle::DropDown)
            }
            Some(PropKind::Ref) => {
                let mut items = vec![String::new()];
                if let Some(root) = self.root(app) {
                    let mut names: Vec<String> = app
                        .registry
                        .owned_by(root)
                        .into_iter()
                        .filter_map(|id| app.get_dyn(id).map(|c| c.name().to_string()))
                        .filter(|n| !n.is_empty())
                        .collect();
                    names.sort_by_key(|n| n.to_lowercase());
                    items.extend(names);
                }
                (items, ComboBoxStyle::DropDownList)
            }
            Some(PropKind::ShortCut) => {
                let mut items: Vec<String> =
                    common_shortcuts().into_iter().map(str::to_string).collect();
                if !items.iter().any(|i| i == value) {
                    items.insert(0, value.to_string());
                }
                (items, ComboBoxStyle::DropDown)
            }
            _ => (vec![String::new()], ComboBoxStyle::DropDown),
        }
    }

    /// Opens the editor of row `i` (toggles a check box, expands an
    /// object, opens a dialog), as a click on its value does.
    pub fn begin_edit(&mut self, app: &mut App, i: usize) {
        let Some(r) = self.rows.get(i).cloned() else {
            return;
        };
        self.selected = Some(r.key());
        self.ctl.invalidate();
        let Some(kind) = r.kind else {
            self.user_expand(app, &r.key(), !r.expanded);
            return;
        };
        if r.member.is_some() || kind == PropKind::Bool {
            let _ = self.toggle(app, &r.key());
            return;
        }
        if r.is_font() && r.has_ellipsis() {
            if !self.read_only {
                self.ellipsis(app, &r);
            }
            return;
        }
        if r.dialog
            && matches!(
                kind,
                PropKind::Strings | PropKind::Collection | PropKind::Picture
            )
        {
            self.ellipsis(app, &r);
            return;
        }
        if matches!(
            kind,
            PropKind::Object | PropKind::Set | PropKind::Collection
        ) {
            self.set_expanded(app, &r.key(), !r.expanded);
            return;
        }
        if self.read_only || r.read_only || kind == PropKind::Picture {
            return;
        }
        let value = self.shown(app, &r);
        if matches!(
            kind,
            PropKind::Ident
                | PropKind::Color
                | PropKind::Ref
                | PropKind::Event
                | PropKind::ShortCut
        ) || r.pick
            || (kind == PropKind::Str
                && self
                    .candidates
                    .clone()
                    .and_then(|f| f(app, self, &r))
                    .is_some())
        {
            let (items, style) = self.candidates_of(app, &r, &value);
            self.open_combo(app, i, items, &value, style);
        } else {
            self.open_edit(app, i, &value);
        }
        self.ctl.invalidate();
    }

    /// The "..." of row `r`: the owner's dialog, else the grid's own color or font dialog.
    pub(crate) fn ellipsis(&mut self, app: &mut App, r: &GridRow) {
        let mut a = PropertyPathArgs {
            path: r.path.clone(),
            kind: r.kind,
            handled: false,
        };
        crate::fire!(self.on_ellipsis, app, self, &mut a);
        if a.handled {
            return;
        }
        if r.is_font() {
            self.font_dialog(app, r);
        } else if r.kind == Some(PropKind::Color) {
            self.color_dialog(app, r);
        }
    }

    /// The "..." of a color row: the color dialog.
    fn color_dialog(&mut self, app: &mut App, r: &GridRow) {
        let cur = Color::from_rfm(&self.shown(app, r)).unwrap_or(Color::BLACK);
        let mut params = crate::dialogs::ColorDialogParams {
            color: cur,
            custom_colors: vec![Color::WHITE; 16],
            ..Default::default()
        };
        if let Some(c) = app.with_ws(|app, ws| ws.color_dialog_ex(app, &mut params)) {
            let _ = self.submit(
                app,
                &r.path,
                Some(PropKind::Color),
                r.read_only,
                Value::Color(c).to_text(),
            );
        }
    }

    /// A `Font` row: the font dialog, its result written property by
    /// property (`Font.Name`, `Font.Size`, ...).
    fn font_dialog(&mut self, app: &mut App, r: &GridRow) {
        let mut dlg = crate::extdlgs::FontDialog::default();
        let path = r.path.clone();
        let read = self.objects.first().and_then(|o| {
            o.with(app, |obj| {
                crate::reflect::resolve_path(obj, &path)
                    .map(|f| Reflect::assign_from(&mut dlg.font, f))
            })
        });
        if read.flatten().is_none() || !dlg.execute(app) {
            return;
        }
        let font = dlg.font.clone();
        for p in font.prop_list() {
            if let Some(v) = font.get_prop(p.name) {
                let sub = format!("{path}.{}", p.name);
                let differs = self
                    .objects
                    .first()
                    .and_then(|o| o.with(app, |obj| obj.get_path(&sub)))
                    .flatten()
                    .is_none_or(|old| old != v);
                if differs
                    && self
                        .submit(app, &sub, Some(p.kind), false, v.to_text())
                        .is_err()
                {
                    return;
                }
            }
        }
    }

    fn open_edit(&mut self, app: &mut App, i: usize, value: &str) {
        let me = self.me();
        let id = match self.edit.filter(|e| app.exists(*e)) {
            Some(e) => e,
            None => {
                let e = app.create_control::<Edit>(Some(me), me);
                if let Some(ed) = app.get_mut::<Edit>(e) {
                    ed.ctl.border_style = BorderStyle::None;
                    ed.ctl.on_key_down.set(move |app, sender, args| {
                        let sid = sender.base().id();
                        match args.key {
                            Some(VirtualKey::RETURN) => {
                                args.key = None;
                                let text = sender
                                    .downcast_ref::<Edit>()
                                    .map(|e| e.text().to_string())
                                    .unwrap_or_default();
                                app.defer_until_back(sid, move |app| {
                                    app.with_taken_as::<PropertyGrid, _>(me, |app, g| {
                                        g.commit(app, text)
                                    });
                                });
                            }
                            Some(VirtualKey::ESCAPE) => {
                                args.key = None;
                                app.defer_until_back(sid, move |app| {
                                    app.with_taken_as::<PropertyGrid, _>(me, |app, g| {
                                        g.cancel(app)
                                    });
                                });
                            }
                            _ => {}
                        }
                    });
                    ed.on_editing_done.set(move |app, sender, _| {
                        let sid = sender.base().id();
                        let text = sender
                            .downcast_ref::<Edit>()
                            .map(|e| e.text().to_string())
                            .unwrap_or_default();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<PropertyGrid, _>(me, |app, g| g.commit(app, text));
                        });
                    });
                }
                self.edit = Some(e.id());
                e.id()
            }
        };
        let vr = self.value_rect(app.metrics(), i);
        if let Some(ed) = app.get_mut::<Edit>(id) {
            ed.set_text(value);
            ed.ctl.set_bounds(
                vr.left + 1,
                vr.top + 1,
                (vr.width() - 1).max(1),
                (vr.height() - 1).max(1),
            );
            ed.ctl.set_visible(true);
        }
        self.hide(app, self.combos[0]);
        self.hide(app, self.combos[1]);
        self.editing = Some((self.rows[i].key(), EditorKind::Text));
        self.edit_targets = self.targets();
        app.defer_until_back(me, move |app| {
            app.set_focus(id);
        });
    }

    fn open_combo(
        &mut self,
        app: &mut App,
        i: usize,
        items: Vec<String>,
        value: &str,
        style: ComboBoxStyle,
    ) {
        let me = self.me();
        let slot = usize::from(style != ComboBoxStyle::DropDownList);
        let id = match self.combos[slot].filter(|e| app.exists(*e)) {
            Some(e) => e,
            None => {
                let e = app.create_control::<ComboBox>(Some(me), me);
                if let Some(cb) = app.get_mut::<ComboBox>(e) {
                    cb.style = style;
                    cb.drop_down_count = 12;
                    cb.on_select.set(move |app, sender, _| {
                        let sid = sender.base().id();
                        let text = sender
                            .downcast_ref::<ComboBox>()
                            .map(|c| c.selected_text().unwrap_or_else(|| c.text()).to_string())
                            .unwrap_or_default();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<PropertyGrid, _>(me, |app, g| g.commit(app, text));
                        });
                    });
                    cb.ctl.on_key_down.set(move |app, sender, args| {
                        let sid = sender.base().id();
                        match args.key {
                            Some(VirtualKey::RETURN) => {
                                args.key = None;
                                let text = sender
                                    .downcast_ref::<ComboBox>()
                                    .map(|c| c.text().to_string())
                                    .unwrap_or_default();
                                app.defer_until_back(sid, move |app| {
                                    app.with_taken_as::<PropertyGrid, _>(me, |app, g| {
                                        g.commit(app, text)
                                    });
                                });
                            }
                            Some(VirtualKey::ESCAPE) => {
                                args.key = None;
                                app.defer_until_back(sid, move |app| {
                                    app.with_taken_as::<PropertyGrid, _>(me, |app, g| {
                                        g.cancel(app)
                                    });
                                });
                            }
                            _ => {}
                        }
                    });
                    cb.ctl.on_exit.set(move |app, sender, _| {
                        let sid = sender.base().id();
                        // (A cell screen's popup list takes the focus: the pick, or its close, ends the edit.)
                        let listing = sender
                            .downcast_ref::<ComboBox>()
                            .is_some_and(ComboBox::dropped_down);
                        if listing && app.metrics().character_cell().is_some() {
                            return;
                        }
                        let text = sender
                            .downcast_ref::<ComboBox>()
                            .map(|c| c.text().to_string())
                            .unwrap_or_default();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<PropertyGrid, _>(me, |app, g| g.commit(app, text));
                        });
                    });
                }
                self.combos[slot] = Some(e.id());
                e.id()
            }
        };
        let vr = self.value_rect(app.metrics(), i);
        if let Some(cb) = app.get_mut::<ComboBox>(id) {
            cb.items_mut().set_from_vec(items.clone());
            let idx = items
                .iter()
                .position(|s| s == value)
                .map_or(-1, |i| i as i32);
            cb.set_item_index(idx);
            if idx < 0 {
                cb.set_text(value);
            }
            cb.ctl
                .set_bounds(vr.left, vr.top, vr.width().max(1), vr.height().max(1));
            cb.ctl.set_visible(true);
            cb.ctl.mark_dirty(Dirty::ALL);
        }
        self.hide(app, self.edit);
        self.hide(app, self.combos[1 - slot]);
        self.editing = Some((self.rows[i].key(), EditorKind::Combo(slot)));
        self.edit_targets = self.targets();
        self.drop_on_up = self.drop_next.then_some(id);
        app.defer_until_back(me, move |app| {
            app.set_focus(id);
        });
    }

    fn hide(&self, app: &mut App, editor: Option<ComponentId>) {
        if let Some(e) = editor
            && let Some(c) = app.control_mut(e)
            && c.ctl().visible()
        {
            c.ctl_mut().set_visible(false);
        }
    }

    fn hide_editors(&self, app: &mut App) {
        self.hide(app, self.edit);
        self.hide(app, self.combos[0]);
        self.hide(app, self.combos[1]);
    }

    /// The text in the open editor.
    pub fn editor_text(&self, app: &App) -> Option<String> {
        match self.editing.as_ref()?.1 {
            EditorKind::Text => self
                .edit
                .and_then(|e| app.get::<Edit>(e))
                .map(|e| e.text().to_string()),
            EditorKind::Combo(slot) => self.combos[slot]
                .and_then(|e| app.get::<ComboBox>(e))
                .map(|c| c.text().to_string()),
        }
    }

    /// The open editor (an `Edit` or a `ComboBox` child of the grid).
    pub fn editor(&self) -> Option<ComponentId> {
        match self.editing.as_ref()?.1 {
            EditorKind::Text => self.edit,
            EditorKind::Combo(slot) => self.combos[slot],
        }
    }

    /// Ends editing and applies `text` to the edited row.
    pub fn commit(&mut self, app: &mut App, text: String) {
        let Some((key, _)) = self.editing.take() else {
            return;
        };
        self.hide_editors(app);
        let me = self.me();
        app.set_focus(me);
        let targets = std::mem::take(&mut self.edit_targets);
        if targets != self.targets() {
            // The grid moved on to other components: the value is for the
            // ones it was typed for, compared with nothing.
            let kind = self.row(&key).and_then(|r| r.kind);
            let _ = self.submit_for(app, &key, kind, false, text, targets);
            self.ctl.invalidate();
            return;
        }
        let Some(r) = self.row(&key).cloned() else {
            return;
        };
        if self.shown(app, &r) != text {
            let _ = self.submit_for(app, &r.path, r.kind, r.read_only, text, targets);
        }
        self.ctl.invalidate();
    }

    /// Ends editing without a change (Esc).
    pub fn cancel(&mut self, app: &mut App) {
        if self.editing.take().is_some() {
            self.edit_targets.clear();
            self.hide_editors(app);
            let me = self.me();
            app.set_focus(me);
            self.ctl.invalidate();
        }
    }
}

/// The rows a grid would build for `objects` (the object at `prefix` inside the first one;
/// events instead of properties when `events`), with sub-rows open for the paths in
/// `expanded`; flat and undecorated.
pub fn build_rows(
    app: &App,
    objects: &[GridObject],
    prefix: &str,
    events: bool,
    expanded: &HashSet<String>,
) -> Vec<GridRow> {
    rows::build(
        app,
        objects,
        &rows::BuildOptions {
            expanded,
            components: rows::any_component(objects),
            events,
            prefix,
        },
    )
}

/// `rows` under a heading per category, as the categorized sort shows them.
pub fn categorize_rows(rows: Vec<GridRow>) -> Vec<GridRow> {
    rows::categorize(rows, &HashSet::new())
}

/// `rows`' top-level properties (with their sub-rows) that differ from their default.
fn modified_rows(rows: Vec<GridRow>) -> Vec<GridRow> {
    let mut out = Vec::new();
    let mut keep = false;
    for r in rows {
        if r.top {
            keep = !r.is_default && r.path != "Name";
        }
        if keep {
            out.push(r);
        }
    }
    out
}

/// Color names a color row offers.
pub fn color_names() -> Vec<String> {
    let mut v: Vec<String> = [
        "clBlack",
        "clMaroon",
        "clGreen",
        "clOlive",
        "clNavy",
        "clPurple",
        "clTeal",
        "clGray",
        "clSilver",
        "clRed",
        "clLime",
        "clYellow",
        "clBlue",
        "clFuchsia",
        "clAqua",
        "clWhite",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.extend(SystemColor::ALL.iter().map(|c| c.ident().to_string()));
    v
}

crate::impl_component!(PropertyGrid, class = "PropertyGrid", control = ctl);

impl Component for PropertyGrid {
    fn loaded(&mut self, app: &mut App) {
        if self.needs_rebuild {
            self.refresh(app);
        }
    }
    fn wants_idle(&self) -> bool {
        self.needs_rebuild || self.changed.get()
    }
    fn idle(&mut self, app: &mut App) {
        if self.needs_rebuild {
            self.refresh(app);
        }
        if self.changed.replace(false) {
            self.ctl.invalidate();
        }
    }
    fn notification(&mut self, app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self
                .objects
                .iter()
                .any(|o| *o == GridObject::Component(component))
            {
                self.objects
                    .retain(|o| *o != GridObject::Component(component));
                self.refresh(app);
            }
            if self.edit == Some(component) {
                self.edit = None;
            }
            for c in &mut self.combos {
                if *c == Some(component) {
                    *c = None;
                }
            }
        }
    }
}

crate::published! {
    impl PropertyGrid {
        @base ctl;
        SelectedObject: Ref { get(s) s.selected_object(); set(s, v) s.set_selected_object(v); }
        PropertySort: Ident (property_sort, set_property_sort);
        HelpVisible: Bool (help_visible, set_help_visible);
        ToolbarVisible: Bool (toolbar_visible, set_toolbar_visible);
        ReadOnly: Bool (read_only, set_read_only);
        NameWidth: Int (name_width, set_name_width);
        ItemHeight: Int (item_height, set_item_height);
        CategoryColor: Color (category_color, set_category_color);
        LineColor: Color (line_color, set_line_color);
        OnPropertyValueChanged: Event (on_property_value_changed);
        OnSelectedObjectsChanged: Event (on_selected_objects_changed);
    }
}

/// Registers `PropertyGrid` and its event arguments.
pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<PropertyGrid>();
    crate::event::register_args_type::<PropertyValueChangedArgs>(
        "ccl::propgrid::PropertyValueChangedArgs",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, category: &str, is_default: bool) -> GridRow {
        GridRow {
            category: category.into(),
            is_default,
            top: true,
            ..GridRow::blank(name, name, 0, Some(PropKind::Str))
        }
    }

    fn rows() -> Vec<GridRow> {
        vec![
            row("AccessibleName", "Accessibility", true),
            row("Caption", "Appearance", false),
            row("Cursor", "Appearance", true),
            row("Left", "Layout", true),
            row("Name", "", true),
            row("Hint", "Behavior", true),
        ]
    }

    fn plan() -> GroupPlan {
        GroupPlan {
            essentials: vec!["Caption".into()],
            common: vec!["Name".into(), "Left".into()],
            intro: "A push button".into(),
            category_rank: Some(|c| {
                ["Layout", "Appearance", "Behavior", "Data", "Accessibility"]
                    .iter()
                    .position(|x| *x == c)
                    .unwrap_or(9)
            }),
        }
    }

    #[test]
    fn the_grouped_view_leads_with_common_and_collapses_the_rest() {
        let g = rows::group(rows(), &plan(), &HashSet::new(), &HashSet::new());
        let names: Vec<&str> = g
            .iter()
            .map(|r| {
                if r.is_category() {
                    r.name.as_str()
                } else {
                    r.path.as_str()
                }
            })
            .collect();
        assert_eq!(
            names,
            [
                "Essentials",
                "Caption",
                "Common",
                "Name",
                "Left",
                "Appearance",
                "Behavior",
                "Accessibility"
            ],
            "{names:?}"
        );
        assert_eq!(g[0].value, "(1)");
        assert!(g[0].description.starts_with("A push button"));
        assert!(
            g.iter()
                .find(|r| r.name == "Appearance")
                .is_some_and(|r| !r.expanded && r.value == "(1)")
        );
    }

    #[test]
    fn a_toggled_heading_opens_and_a_pinned_property_leads() {
        let toggled: HashSet<String> = ["Appearance".to_string()].into();
        let pins: HashSet<String> = ["Hint".to_string()].into();
        let g = rows::group(rows(), &plan(), &pins, &toggled);
        let names: Vec<&str> = g
            .iter()
            .map(|r| {
                if r.is_category() {
                    r.name.as_str()
                } else {
                    r.path.as_str()
                }
            })
            .collect();
        assert_eq!(names[..3], ["Favorites", "Hint", "Essentials"], "{names:?}");
        assert!(
            names.contains(&"Cursor"),
            "an opened category lists its properties"
        );
    }

    #[test]
    fn modified_only_keeps_what_differs_from_the_default() {
        let m = modified_rows(rows());
        assert_eq!(
            m.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
            ["Caption"]
        );
    }
}
