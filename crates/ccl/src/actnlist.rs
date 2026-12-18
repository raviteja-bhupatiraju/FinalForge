//! `Action` / `ActionList`.
//!
//! An action centralizes caption, enabled state, shortcut and the execute
//! handler for any number of client controls.  Delphi links clients through
//! `TActionLink` objects created per control class; here the action simply
//! keeps the ids of its clients and the application pushes a snapshot to
//! each of them through [`crate::controls::Control::action_changed`].
//!
//! Standard actions (`TEditCopy`, `TFileOpen`, ...) are `Action`s too: a
//! [`StandardAction`] class gives one its defaults, its class name (an
//! `.rfm` says `object EditCopy1: EditCopy`) and what it does to a target
//! (the focused control, the form).  [`register_standard_action`] makes a
//! class known to a [`ClassRegistry`].

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::reflect::{ErasedHandler, PropError, PropInfo, Reflect, Value};
use crate::types::*;

/// The state a client control mirrors.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionSnapshot {
    pub caption: String,
    pub enabled: bool,
    pub visible: bool,
    pub checked: bool,
    pub hint: String,
    pub shortcut: ShortCut,
    pub image_index: i32,
}

/// `Action`.
#[derive(Debug)]
pub struct Action {
    /// The component base and a standard action class's own properties.
    pub(crate) tail: ActionTail,
    caption: String,
    enabled: bool,
    visible: bool,
    checked: bool,
    hint: String,
    shortcut: ShortCut,
    pub(crate) auto_check: bool,
    pub(crate) group_index: i32,
    pub(crate) image_index: i32,
    pub(crate) category: String,
    pub(crate) action_list: Option<ComponentId>,
    pub(crate) clients: Vec<ComponentId>,
    pub(crate) changed: bool,
    pub on_execute: Event<()>,
    pub on_update: Event<()>,
    /// `OnHint`: the hint of a linked control is about to show.
    pub on_hint: Event<ActionHintArgs>,
    /// The standard action class this action is (`None`: a plain `Action`).
    pub(crate) standard: Option<&'static dyn StandardAction>,
    pub(crate) secondary_shortcuts: Vec<ShortCut>,
    pub(crate) disable_if_no_handler: bool,
    pub(crate) grayed: bool,
}

/// `Action.OnHint`: change `hint`, or clear `can_show` to show none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionHintArgs {
    pub hint: String,
    pub can_show: bool,
}

/// The properties a standard action class adds (`TFileOpen.Dialog`,
/// `TBrowseURL.URL`, a DataSet action's `DataSource`): any published
/// type.  [`StandardAction::extension`] makes it; [`Action::ext`] reads
/// it.
pub trait ActionExt: Reflect + std::fmt::Debug + 'static {
    fn as_any(&self) -> &dyn std::any::Any;
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

impl<T: Reflect + std::fmt::Debug + 'static> ActionExt for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// An action's component base plus the properties of its standard class
/// (what `published!` sees as the action's base).
#[derive(Debug, Default)]
pub struct ActionTail {
    pub base: ComponentBase,
    pub ext: Option<Box<dyn ActionExt>>,
}

impl ActionTail {
    fn ext_has(&self, name: &str) -> bool {
        self.ext.as_ref().is_some_and(|e| {
            e.prop_list()
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(name))
        })
    }
}

impl Reflect for ActionTail {
    fn props(&self, out: &mut Vec<PropInfo>) {
        self.base.props(out);
        if let Some(e) = &self.ext {
            e.props(out);
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        match &self.ext {
            Some(e) if self.ext_has(name) => e.get_prop(name),
            _ => self.base.get_prop(name),
        }
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        if self.ext_has(name) {
            return self.ext.as_mut().unwrap().set_prop(name, value);
        }
        self.base.set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        match &self.ext {
            Some(e) if self.ext_has(name) => e.enum_values(name),
            _ => self.base.enum_values(name),
        }
    }
    fn collection_item(&self, name: &str, index: usize) -> Option<&dyn Reflect> {
        match &self.ext {
            Some(e) if self.ext_has(name) => e.collection_item(name, index),
            _ => self.base.collection_item(name, index),
        }
    }
    fn collection_item_mut(&mut self, name: &str, index: usize) -> Option<&mut dyn Reflect> {
        if self.ext_has(name) {
            return self.ext.as_mut().unwrap().collection_item_mut(name, index);
        }
        self.base.collection_item_mut(name, index)
    }
    fn sub_object(&self, name: &str) -> Option<&dyn Reflect> {
        match &self.ext {
            Some(e) if self.ext_has(name) => e.sub_object(name),
            _ => self.base.sub_object(name),
        }
    }
    fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
        if self.ext_has(name) {
            return self.ext.as_mut().unwrap().sub_object_mut(name);
        }
        self.base.sub_object_mut(name)
    }
    fn bind_event(&mut self, name: &str, handler: ErasedHandler) -> Result<(), PropError> {
        if self.ext_has(name) {
            return self.ext.as_mut().unwrap().bind_event(name, handler);
        }
        self.base.bind_event(name, handler)
    }
    #[cfg(feature = "reflect-methods")]
    fn event_binding(
        &self,
        name: &str,
        h: &crate::methods::DynHandler,
    ) -> Option<crate::methods::EventBinding> {
        match &self.ext {
            Some(e) if self.ext_has(name) => e.event_binding(name, h),
            _ => self.base.event_binding(name, h),
        }
    }
}

impl std::fmt::Debug for dyn StandardAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StandardAction({})", self.class_name())
    }
}

impl Default for Action {
    fn default() -> Self {
        Action {
            tail: ActionTail::default(),
            caption: String::new(),
            enabled: true,
            visible: true,
            checked: false,
            hint: String::new(),
            shortcut: ShortCut::none(),
            auto_check: false,
            group_index: 0,
            image_index: -1,
            category: String::new(),
            action_list: None,
            clients: Vec::new(),
            changed: true,
            on_execute: Event::new(),
            on_update: Event::new(),
            on_hint: Event::new(),
            standard: None,
            secondary_shortcuts: Vec::new(),
            disable_if_no_handler: false,
            grayed: false,
        }
    }
}

impl Action {
    /// A new action of standard action class `class`, with its defaults.
    pub fn standard(class: &'static dyn StandardAction) -> Action {
        let mut a = Action {
            standard: Some(class),
            disable_if_no_handler: true,
            ..Action::default()
        };
        a.tail.ext = class.extension();
        class.init(&mut a);
        a
    }
    /// The properties of the action's standard class, if they are a `T`.
    pub fn ext<T: 'static>(&self) -> Option<&T> {
        self.tail.ext.as_deref()?.as_any().downcast_ref::<T>()
    }
    /// The properties of the action's standard class, if they are a `T`.
    pub fn ext_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.tail
            .ext
            .as_deref_mut()?
            .as_any_mut()
            .downcast_mut::<T>()
    }
    /// Whether `key` + `shift` is the action's `ShortCut` or one of its
    /// `SecondaryShortCuts`.
    pub fn is_shortcut(&self, key: VirtualKey, shift: ShiftState) -> bool {
        self.has_shortcut(&|s| s.matches(key, shift))
    }
    /// Whether the action's `ShortCut` or one of its `SecondaryShortCuts`
    /// passes `hit` (chords are routed with it).
    pub fn has_shortcut(&self, hit: &dyn Fn(&ShortCut) -> bool) -> bool {
        hit(&self.shortcut) || self.secondary_shortcuts.iter().any(hit)
    }
    /// `SecondaryShortCuts`: more keys that execute the action.
    pub fn secondary_shortcuts(&self) -> &[ShortCut] {
        &self.secondary_shortcuts
    }
    pub fn set_secondary_shortcuts(&mut self, v: Vec<ShortCut>) {
        self.secondary_shortcuts = v;
    }
    fn secondary_texts(&self) -> Vec<String> {
        self.secondary_shortcuts
            .iter()
            .map(|s| s.to_string())
            .collect()
    }
    fn set_secondary_texts(&mut self, v: Vec<String>) {
        self.secondary_shortcuts = v
            .iter()
            .filter_map(|t| ShortCut::parse(t))
            .filter(|s| s.key.is_some())
            .collect();
    }
    crate::property! {
        /// `DisableIfNoHandler`: with no `OnExecute` (and, for a standard
        /// action, no target) the action is disabled.  On by default for
        /// standard actions, off for plain ones.
        disable_if_no_handler, set_disable_if_no_handler: bool;
        /// `Grayed`: the linked check boxes show the third state.
        grayed, set_grayed: bool;
    }
    /// The standard action class of this action, if it is one.
    pub fn standard_class(&self) -> Option<&'static dyn StandardAction> {
        self.standard
    }
    pub fn caption(&self) -> &str {
        &self.caption
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.caption = s.into();
        self.changed = true;
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, v: bool) {
        if v != self.enabled {
            self.enabled = v;
            self.changed = true;
        }
    }
    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn set_visible(&mut self, v: bool) {
        if v != self.visible {
            self.visible = v;
            self.changed = true;
        }
    }
    pub fn checked(&self) -> bool {
        self.checked
    }
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.changed = true;
        }
    }
    pub fn hint(&self) -> &str {
        &self.hint
    }
    pub fn set_hint(&mut self, s: impl Into<String>) {
        self.hint = s.into();
        self.changed = true;
    }
    pub fn shortcut(&self) -> ShortCut {
        self.shortcut
    }
    pub fn set_shortcut(&mut self, s: ShortCut) {
        self.shortcut = s;
        self.changed = true;
    }
    /// `ImageIndex`: the image shown by the linked clients.
    pub fn image_index(&self) -> i32 {
        self.image_index
    }
    /// `ImageIndex`: the image shown by the linked clients.
    pub fn set_image_index(&mut self, v: i32) {
        if v != self.image_index {
            self.image_index = v;
            self.changed = true;
        }
    }
    crate::property! {
        /// `AutoCheck`: executing the action toggles `Checked`.
        auto_check, set_auto_check: bool;
        /// `GroupIndex`: actions with the same non-zero index behave as
        /// radio items.
        group_index, set_group_index: i32;
        /// `Category`: the group the action is listed under in the editor.
        category, set_category: String;
    }
    pub fn action_list(&self) -> Option<ComponentId> {
        self.action_list
    }
    pub fn clients(&self) -> &[ComponentId] {
        &self.clients
    }
    pub fn snapshot(&self) -> ActionSnapshot {
        ActionSnapshot {
            caption: self.caption.clone(),
            enabled: self.enabled,
            visible: self.visible,
            checked: self.checked,
            hint: self.hint.clone(),
            shortcut: self.shortcut,
            image_index: self.image_index,
        }
    }

    /// Whether the action's list is suspended (`asSuspended...`).
    fn suspended(&self, app: &App) -> Option<ActionListState> {
        let l = app.get::<ActionList>(self.action_list?)?;
        (l.state != ActionListState::Normal).then_some(l.state)
    }

    /// `Execute`: toggles `Checked` when `AutoCheck` is set and fires
    /// `OnExecute`, else the action list's `OnExecute`, else
    /// `Application.OnActionExecute`, else (a standard action) does it to
    /// the target: the focused control, its parents, the active form, the
    /// main form.  Returns whether anything handled it.
    pub fn execute(&mut self, app: &mut App) -> bool {
        if !self.enabled || self.suspended(app).is_some() {
            return false;
        }
        if self.auto_check {
            if self.group_index > 0 {
                // Radio behavior: checking one action of a group unchecks
                // the others of the same list (or owner).
                self.set_checked(true);
                let me = self.tail.base.id();
                let (group, list, owner) =
                    (self.group_index, self.action_list, self.tail.base.owner());
                let others: Vec<ComponentId> = app
                    .registry
                    .iter()
                    .filter(|(id, c)| {
                        *id != me
                            && c.downcast_ref::<Action>().is_some_and(|a| {
                                a.group_index == group
                                    && if list.is_some() {
                                        a.action_list == list
                                    } else {
                                        a.tail.base.owner() == owner
                                    }
                            })
                    })
                    .map(|(id, _)| id)
                    .collect();
                for o in others {
                    if let Some(a) = app.get_mut::<Action>(o) {
                        a.set_checked(false);
                    }
                }
            } else {
                self.set_checked(!self.checked);
            }
        }
        if self.on_execute.is_assigned() {
            crate::fire!(self.on_execute, app, self, &mut ());
            return true;
        }
        let id = self.tail.base.id();
        let mut args = ActionArgs {
            action: id,
            handled: false,
        };
        if let Some(list) = self.action_list {
            app.with_taken(list, |app, l| {
                if let Some(l) = l.downcast_mut::<ActionList>() {
                    crate::fire!(l.on_execute, app, l, &mut args);
                }
            });
            if args.handled {
                return true;
            }
        }
        app.fire_app(
            crate::appevents::AppEventKind::ActionExecute,
            |a| &mut a.events.on_action_execute,
            &mut args,
        );
        if args.handled {
            return true;
        }
        if let Some(class) = self.standard
            && let Some(target) = app.action_target(class)
        {
            class.execute_target(app, self, target);
            return true;
        }
        false
    }

    /// `Update`: fires `OnUpdate`, else the list's `OnUpdate`, else
    /// `Application.OnActionUpdate`, else (a standard action) lets the
    /// target set `Enabled`/`Checked`; with no target and
    /// `DisableIfNoHandler`, the action is disabled.
    pub fn update(&mut self, app: &mut App) {
        match self.suspended(app) {
            Some(ActionListState::SuspendedEnabled) => return self.set_enabled(true),
            Some(_) => return,
            None => {}
        }
        if self.on_update.is_assigned() {
            crate::fire!(self.on_update, app, self, &mut ());
            return;
        }
        let id = self.tail.base.id();
        let mut args = ActionArgs {
            action: id,
            handled: false,
        };
        if let Some(list) = self.action_list {
            app.with_taken(list, |app, l| {
                if let Some(l) = l.downcast_mut::<ActionList>() {
                    crate::fire!(l.on_update, app, l, &mut args);
                }
            });
            if args.handled {
                return;
            }
        }
        if app.events.on_action_update.is_assigned() || !app.fw.listeners.is_empty() {
            app.fire_app(
                crate::appevents::AppEventKind::ActionUpdate,
                |a| &mut a.events.on_action_update,
                &mut args,
            );
            if args.handled {
                return;
            }
        }
        if let Some(class) = self.standard {
            match app.action_target(class) {
                Some(t) => class.update_target(app, self, t),
                None if self.disable_if_no_handler => self.set_enabled(false),
                None => {}
            }
        } else if self.disable_if_no_handler {
            let has = self.on_execute.is_assigned();
            self.set_enabled(has);
        }
    }
}

impl App {
    /// The target of standard action `class` (`HandlesTarget`): the
    /// focused control, then its parents, the active form, the main form.
    pub fn action_target(&self, class: &dyn StandardAction) -> Option<ComponentId> {
        let mut seen = Vec::new();
        let mut cur = self.screen.focused.filter(|f| self.is_showing(*f));
        while let Some(c) = cur {
            if seen.len() > crate::app::MAX_PARENT_DEPTH {
                break;
            }
            seen.push(c);
            cur = self.control(c).and_then(|x| x.ctl().parent());
        }
        for f in [self.screen.active_form(), self.main_form()]
            .into_iter()
            .flatten()
        {
            if !seen.contains(&f) {
                seen.push(f);
            }
        }
        seen.into_iter().find(|t| class.handles_target(self, *t))
    }

    /// `ActionList.State :=`: fires `OnStateChange`.
    pub fn set_action_list_state(&mut self, list: ComponentId, state: ActionListState) {
        let changed = self.get_mut::<ActionList>(list).is_some_and(|l| {
            let c = l.state != state;
            l.state = state;
            c
        });
        if changed {
            self.with_taken_as::<ActionList, _>(list, |app, l| {
                crate::fire!(l.on_state_change, app, l, &mut ())
            });
        }
    }
}

// Not `impl_component!`: a standard action streams as its own class.
impl crate::component::ComponentAccess for Action {
    fn base(&self) -> &ComponentBase {
        &self.tail.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.tail.base
    }
    fn class_name(&self) -> &'static str {
        self.standard.map_or("Action", |s| s.class_name())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn as_component_mut(&mut self) -> &mut dyn Component {
        self
    }
    fn as_component(&self) -> &dyn Component {
        self
    }
}

impl std::ops::Deref for Action {
    type Target = ComponentBase;
    fn deref(&self) -> &ComponentBase {
        &self.tail.base
    }
}

impl std::ops::DerefMut for Action {
    fn deref_mut(&mut self) -> &mut ComponentBase {
        &mut self.tail.base
    }
}

impl Component for Action {
    fn wants_idle(&self) -> bool {
        true
    }
    fn idle(&mut self, app: &mut App) {
        self.update(app);
        if self.changed {
            self.changed = false;
            let snap = self.snapshot();
            for c in self.clients.clone() {
                app.notify_action_client(c, &snap);
            }
        }
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            self.clients.retain(|c| *c != component);
            if self.action_list == Some(component) {
                self.action_list = None;
            }
        }
    }
    fn set_parent_component(&mut self, app: &mut App, parent: Option<ComponentId>) {
        let old = std::mem::replace(&mut self.action_list, parent);
        // `ActionList.OnChange`: an action joined or left it.
        for l in [old, parent].into_iter().flatten() {
            if old != parent
                && app
                    .get::<ActionList>(l)
                    .is_some_and(|x| x.on_change.is_assigned())
            {
                app.with_taken_as::<ActionList, _>(l, |app, x| {
                    crate::fire!(x.on_change, app, x, &mut ())
                });
            }
        }
    }
    fn parent_component(&self) -> Option<ComponentId> {
        self.action_list
    }
}

crate::published! {
    impl Action {
        @base tail;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.set_caption(v); }
        Enabled: Bool { get(s) s.enabled; set(s, v) s.set_enabled(v); }
        Visible: Bool { get(s) s.visible; set(s, v) s.set_visible(v); }
        Checked: Bool { get(s) s.checked; set(s, v) s.set_checked(v); }
        Hint: Str { get(s) s.hint.clone(); set(s, v) s.set_hint(v); }
        ShortCut: ShortCut { get(s) s.shortcut; set(s, v) s.set_shortcut(v); }
        AutoCheck: Bool (auto_check, set_auto_check);
        GroupIndex: Int (group_index, set_group_index);
        ImageIndex: Int (image_index, set_image_index);
        Category: Str (category, set_category);
        SecondaryShortCuts: Strings { get(s) s.secondary_texts(); set(s, v) s.set_secondary_texts(v); }
        DisableIfNoHandler: Bool (disable_if_no_handler, set_disable_if_no_handler);
        Grayed: Bool (grayed, set_grayed);
        OnExecute: Event (on_execute);
        OnUpdate: Event (on_update);
        OnHint: Event (on_hint);
    }
}

/// Arguments of `ActionList.OnExecute` / `OnUpdate`.
#[derive(Clone, Debug)]
pub struct ActionArgs {
    pub action: ComponentId,
    pub handled: bool,
}

crate::ccl_enum! {
    pub enum ActionListState {
        Normal => "asNormal",
        Suspended => "asSuspended",
        SuspendedEnabled => "asSuspendedEnabled",
    }
}

/// `ActionList`: groups actions; actions nest under it in `.rfm` files.
#[derive(Debug)]
pub struct ActionList {
    pub(crate) base: ComponentBase,
    pub(crate) state: ActionListState,
    pub(crate) images: Option<ComponentId>,
    pub on_execute: Event<ActionArgs>,
    pub on_update: Event<ActionArgs>,
    /// `OnChange`: an action joined or left the list.
    pub on_change: Event<()>,
    /// `OnStateChange`: `State` changed (`App::set_action_list_state`).
    pub on_state_change: Event<()>,
}

impl Default for ActionList {
    fn default() -> Self {
        ActionList {
            base: ComponentBase::default(),
            state: ActionListState::Normal,
            images: None,
            on_execute: Event::new(),
            on_update: Event::new(),
            on_change: Event::new(),
            on_state_change: Event::new(),
        }
    }
}

impl ActionList {
    crate::property! {
        /// `State`: whether the list's actions are updated and executed
        /// (`asSuspended`: neither; `asSuspendedEnabled`: neither, and
        /// they show enabled).
        state, set_state: ActionListState;
        /// `Images`: the image list the actions' `ImageIndex` picks from
        /// (the menus and tool bars that show them use the same list).
        images, set_images: Option<ComponentId>;
    }
    /// Actions attached to this list (`Actions[i]`).
    pub fn actions(&self, app: &App) -> Vec<ComponentId> {
        let me = self.base.id();
        app.registry
            .iter()
            .filter(|(_, c)| {
                c.downcast_ref::<Action>()
                    .is_some_and(|a| a.action_list == Some(me))
            })
            .map(|(id, _)| id)
            .collect()
    }
}

crate::impl_component!(ActionList, class = "ActionList", base = base);

impl Component for ActionList {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.images == Some(component) {
            self.images = None;
        }
    }
}

crate::published! {
    impl ActionList {
        @base base;
        Images: Ref (images, set_images);
        State: Ident (state, set_state);
        OnExecute: Event (on_execute);
        OnUpdate: Event (on_update);
        OnChange: Event (on_change);
        OnStateChange: Event (on_state_change);
    }
}

// ---------------------------------------------------------------------------
// Standard actions
// ---------------------------------------------------------------------------

/// A standard action class (`TEditCopy`, `TFileExit`): an [`Action`] with
/// defaults and a behavior of its own, run against a *target* (the
/// focused control, then the form, then the application, as the VCL's
/// `TBasicAction.HandlesTarget` dispatch does).  A class is a `static`
/// value; [`register_standard_action`] registers it.
///
/// An action with an `OnExecute` handler runs that instead, as in Delphi.
pub trait StandardAction: 'static {
    /// The class name it streams as (`EditCopy`).
    fn class_name(&self) -> &'static str;
    /// The group the IDE's "New Standard Action" list shows it in (`Edit`).
    fn category(&self) -> &'static str {
        ""
    }
    /// Sets the defaults of a new action of this class: `Caption`,
    /// `Hint`, `ShortCut`, `Category`, `ImageIndex`.
    fn init(&self, _action: &mut Action) {}
    /// `HandlesTarget`: whether the action applies to `target`.
    fn handles_target(&self, app: &App, target: ComponentId) -> bool;
    /// `UpdateTarget`: refreshes the action's state (`Enabled`,
    /// `Checked`) for `target`.  The action is taken out of the registry
    /// while this runs.
    fn update_target(&self, _app: &mut App, _action: &mut Action, _target: ComponentId) {}
    /// `ExecuteTarget`: does the action to `target`.
    fn execute_target(&self, app: &mut App, action: &mut Action, target: ComponentId);
    /// The class's own published properties (`Dialog`, `URL`,
    /// `DataSource`...), made fresh for each new action; `None`: none.
    fn extension(&self) -> Option<Box<dyn ActionExt>> {
        None
    }
}

thread_local! {
    /// Every standard action class registered so far, in order.
    static STANDARD_ACTIONS: std::cell::RefCell<Vec<&'static dyn StandardAction>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers standard action class `class` with `classes` (an `.rfm`'s
/// `object EditCopy1: EditCopy` then makes an [`Action`] of that class)
/// and with the list [`standard_actions`] returns.
pub fn register_standard_action(classes: &mut ClassRegistry, class: &'static dyn StandardAction) {
    classes.register_with(
        class.class_name(),
        Some("ccl::actnlist::Action"),
        std::rc::Rc::new(move || Box::new(Action::standard(class))),
    );
    STANDARD_ACTIONS.with(|l| {
        let mut l = l.borrow_mut();
        if !l
            .iter()
            .any(|c| c.class_name().eq_ignore_ascii_case(class.class_name()))
        {
            l.push(class);
        }
    });
}

/// The standard action classes registered so far (for the IDE's "New
/// Standard Action" list).
pub fn standard_actions() -> Vec<&'static dyn StandardAction> {
    STANDARD_ACTIONS.with(|l| l.borrow().clone())
}
