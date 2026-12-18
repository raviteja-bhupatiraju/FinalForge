//! User components made in the form designer (Delphi's frames, published
//! as components of their own).
//!
//! A [`Frame`] (`Frame`) is designed like a form: controls, their
//! properties, their events.  Its `Exposed` list says what the component
//! shows to the forms that use it, each line an outer name and the inner
//! component's property or event:
//!
//! ```text
//! object SearchBox: Frame
//!   Exposed.Strings = (
//!     'Text=Edit1.Text'
//!     'ButtonCaption=Button1.Caption'
//!     'OnSearch=Button1.OnClick')
//!   object Edit1: Edit ... end
//!   object Button1: Button ... end
//! end
//! ```
//!
//! Forms then use class `SearchBox` (`T` and the frame's name): a
//! [`UserComponent`] that builds its inner components from the frame's
//! `.rfm` and has, besides a control's own properties, exactly the exposed
//! ones.  The forms stream only those; the inside is the frame's.  An
//! exposed event fires with the inner component as its sender.
//!
//! A program registers the class from the frame's unit
//! (`ccl::form! { pub SearchBox in "searchbox.rfm" as component { ... } }`
//! makes `register_classes` do it, with the frame compiled in); Final Forge
//! registers it from the file, for the designer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentAccess, ComponentBase, ComponentId};
use crate::controls::{Control, ControlAccess, ControlBase, Dirty};
use crate::forms::{FormBase, FormControl};
use crate::reflect::{ErasedHandler, PropError, PropInfo, PropKind, Reflect, Value};
use crate::strings::Strings;

/// `Frame`: the root of a user component's `.rfm`, designed like a form.
#[derive(Debug)]
pub struct Frame {
    pub form: FormBase,
    /// `Exposed`: `Name=Inner.Property` lines.
    pub(crate) exposed: Strings,
}

impl Default for Frame {
    fn default() -> Self {
        let mut form = FormBase::default();
        form.ctl.set_size(320, 120);
        Frame {
            form,
            exposed: Strings::new(),
        }
    }
}

crate::impl_component!(Frame, class = "Frame", form = form);
impl Component for Frame {}
impl Control for Frame {
    fn paint_with_app(
        &self,
        app: &crate::app::App,
        c: &mut dyn crate::graphics::Canvas,
        info: &crate::controls::PaintInfo,
    ) {
        self.paint(c, info);
        if self.form.ctl.base.is_designing() {
            crate::forms::paint_designing(app, self.form.ctl.base.id(), c, info);
        }
    }
}
impl FormControl for Frame {}

impl Frame {
    pub fn exposed(&self) -> &Strings {
        &self.exposed
    }
    pub fn exposed_mut(&mut self) -> &mut Strings {
        &mut self.exposed
    }
}

crate::published! {
    impl Frame {
        @base form.ctl;
        Exposed: Strings (exposed);
    }
}

/// One `Name=Inner.Property` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExposedLine {
    pub name: String,
    pub inner: String,
    pub path: String,
}

/// Parses an `Exposed` line (`Text=Edit1.Text`); `None` for a bad one.
pub fn parse_exposed(line: &str) -> Option<ExposedLine> {
    let (name, target) = line.split_once('=')?;
    let (inner, path) = target.trim().split_once('.')?;
    let name = name.trim();
    let ok = |s: &str| !s.is_empty() && crate::component::is_valid_ident(s);
    (ok(name) && ok(inner.trim()) && !path.trim().is_empty()).then(|| ExposedLine {
        name: name.to_string(),
        inner: inner.trim().to_string(),
        path: path.trim().to_string(),
    })
}

/// A frame's `.rfm` text, parsed for what does not need an application:
/// its exposed lines and the classes of its components by name.
#[derive(Debug, Default)]
struct FrameInfo {
    exposed: Vec<ExposedLine>,
    classes: HashMap<String, String>,
}

impl FrameInfo {
    fn of(text: &str) -> FrameInfo {
        let mut info = FrameInfo::default();
        let mut in_exposed = false;
        for l in text.lines() {
            let t = l.trim();
            if t.starts_with("Exposed.Strings = (") {
                in_exposed = true;
                continue;
            }
            if in_exposed {
                let line = t.trim_end_matches(')');
                if let Ok(Value::Str(s)) = crate::rfm::parse_value(line) {
                    info.exposed.extend(parse_exposed(&s));
                }
                if t.ends_with(')') {
                    in_exposed = false;
                }
                continue;
            }
            if let Some(rest) = t
                .strip_prefix("object ")
                .or_else(|| t.strip_prefix("inherited "))
                && let Some((name, class)) = rest.split_once(':')
            {
                info.classes
                    .insert(name.trim().to_ascii_lowercase(), class.trim().to_string());
            }
        }
        info
    }
}

thread_local! {
    /// The user component classes: class → its frame's text.
    static CLASSES: RefCell<HashMap<String, Rc<str>>> = RefCell::new(HashMap::new());
    /// Names given to exposed properties (`PropInfo` wants `&'static`).
    static NAMES: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

fn intern(s: &str) -> &'static str {
    NAMES.with(|n| {
        let mut n = n.borrow_mut();
        if let Some(k) = n.get(s) {
            return *k;
        }
        let k: &'static str = Box::leak(s.to_string().into_boxed_str());
        n.insert(k);
        k
    })
}

/// Registers user component class `class` (`SearchBox`) made from the
/// frame `rfm`.  Registering it again (the frame changed) replaces it.
pub fn register_user_component(classes: &mut ClassRegistry, class: &str, rfm: &str) {
    let text: Rc<str> = Rc::from(rfm);
    let class_name = intern(class);
    CLASSES.with(|c| {
        c.borrow_mut()
            .insert(class.to_ascii_lowercase(), text.clone())
    });
    classes.register_with(
        class,
        Some("ccl::frames::UserComponent"),
        Rc::new(move || {
            Box::new(UserComponent::new(class_name, text.clone())) as Box<dyn Component>
        }),
    );
}

/// Whether `class` is a user component class.
pub fn is_user_component(class: &str) -> bool {
    CLASSES.with(|c| c.borrow().contains_key(&class.to_ascii_lowercase()))
}

/// The inner class and event an exposed event of user component `class`
/// is (for its handlers' argument types): `("Button", "OnClick")`.
pub fn exposed_event(class: &str, event: &str) -> Option<(String, String)> {
    let text = CLASSES.with(|c| c.borrow().get(&class.to_ascii_lowercase()).cloned())?;
    let info = FrameInfo::of(&text);
    let line = info
        .exposed
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(event))?;
    Some((
        info.classes.get(&line.inner.to_ascii_lowercase())?.clone(),
        line.path.clone(),
    ))
}

/// The kind of the (dotted) property `path` of component `id`.
fn kind_at(app: &App, id: ComponentId, path: &str) -> Option<PropKind> {
    let c = app.get_dyn(id)?;
    let (head, leaf) = path.rsplit_once('.').unwrap_or(("", path));
    crate::reflect::resolve_path(c.as_component() as &dyn Reflect, head)
        .and_then(|r| r.prop_info(leaf))
        .map(|i| i.kind)
}

/// An exposed property as the component holds it.
#[derive(Debug, Clone)]
struct Exposed {
    name: &'static str,
    inner: Option<ComponentId>,
    path: String,
    kind: PropKind,
}

/// A user component on a form: a control holding the components of its
/// frame, with the frame's exposed properties and events.
pub struct UserComponent {
    pub ctl: ControlBase,
    class: &'static str,
    rfm: Rc<str>,
    exposed: Vec<Exposed>,
    /// The value of each exposed property, by lower-case name (events:
    /// their handler's name).
    values: HashMap<String, Value>,
    /// Exposed properties set since they were last given to the inside.
    dirty: HashSet<String>,
    /// Handlers bound to exposed events, waiting to be given to the
    /// inside.
    pending: Vec<(String, ErasedHandler)>,
    built: bool,
}

impl std::fmt::Debug for UserComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserComponent")
            .field("class", &self.class)
            .finish()
    }
}

impl UserComponent {
    fn new(class: &'static str, rfm: Rc<str>) -> UserComponent {
        let info = FrameInfo::of(&rfm);
        // The kinds are known once the inside exists; until then the
        // exposed properties are plain text.
        let exposed = info
            .exposed
            .iter()
            .map(|l| Exposed {
                name: intern(&l.name),
                inner: None,
                path: l.path.clone(),
                kind: if l.path.starts_with("On") {
                    PropKind::Event
                } else {
                    PropKind::Str
                },
            })
            .collect();
        UserComponent {
            ctl: ControlBase::with_size(320, 120),
            class,
            rfm,
            exposed,
            values: HashMap::new(),
            dirty: HashSet::new(),
            pending: Vec::new(),
            built: false,
        }
    }

    /// The class (`SearchBox`).
    pub fn class(&self) -> &'static str {
        self.class
    }

    /// Makes the inside from the frame (once the component is back in the
    /// registry, so its children can be parented).
    fn build(app: &mut App, me: ComponentId) {
        let Some(text) = app.get::<UserComponent>(me).map(|u| u.rfm.clone()) else {
            return;
        };
        let loaded = crate::rfm::load_inner(app, me, &text);
        let (warnings, props) = match loaded {
            Ok((report, props)) => (report.warnings, props),
            Err(e) => (vec![e.to_string()], Vec::new()),
        };
        for w in warnings {
            eprintln!(
                "{}: {w}",
                app.get::<UserComponent>(me).map_or("frame", |u| u.class)
            );
        }
        let lines: Vec<ExposedLine> = FrameInfo::of(&text).exposed;
        let resolved: Vec<Exposed> = lines
            .iter()
            .map(|l| {
                let inner = app.find_component(me, &l.inner);
                let kind = inner
                    .and_then(|i| kind_at(app, i, &l.path))
                    .unwrap_or(PropKind::Str);
                Exposed {
                    name: intern(&l.name),
                    inner,
                    path: l.path.clone(),
                    kind,
                }
            })
            .collect();
        let initial: Vec<(String, Value)> = resolved
            .iter()
            .filter(|e| e.kind != PropKind::Event)
            .filter_map(|e| {
                Some((
                    e.name.to_ascii_lowercase(),
                    app.get_dyn(e.inner?)?.get_path(&e.path)?,
                ))
            })
            .collect();
        let Some(u) = app.get_mut::<UserComponent>(me) else {
            return;
        };
        // The frame's size is the component's default.
        for (name, v) in props {
            match (name.to_ascii_lowercase().as_str(), v.as_int()) {
                ("width", Some(w)) if !u.dirty.contains("width") => u.ctl.set_width(w as i32),
                ("height", Some(h)) if !u.dirty.contains("height") => u.ctl.set_height(h as i32),
                _ => {}
            }
        }
        u.exposed = resolved;
        for (name, v) in initial {
            u.values.entry(name).or_insert(v);
        }
        u.built = true;
        u.ctl.mark_dirty(Dirty::ALL);
    }

    /// Gives what was set on the component to the inside, and takes what
    /// changed inside (the user typed) back.
    fn exchange(&mut self, app: &mut App) {
        if !self.built {
            return;
        }
        // Runs every idle pass: the list is borrowed, not copied.
        for e in &self.exposed {
            let key = e.name.to_ascii_lowercase();
            let Some(inner) = e.inner else { continue };
            if e.kind == PropKind::Event {
                continue;
            }
            if self.dirty.remove(&key) {
                if let Some(v) = self.values.get(&key).cloned()
                    && let Some(c) = app.get_dyn_mut(inner)
                    && let Err(err) = c.set_path(&e.path, v)
                {
                    eprintln!("{}.{}: {err}", self.class, e.name);
                }
            } else if let Some(v) = app.get_dyn(inner).and_then(|c| c.get_path(&e.path)) {
                self.values.insert(key, v);
            }
        }
        for (name, handler) in std::mem::take(&mut self.pending) {
            let Some(e) = self
                .exposed
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(&name))
            else {
                continue;
            };
            if let Some(c) = e.inner.and_then(|i| app.get_dyn_mut(i))
                && let Err(err) = c.bind_event(&e.path, handler)
            {
                eprintln!("{}.{}: {err}", self.class, e.name);
            }
        }
    }

    /// The exposed property `name`, read from the inside now.
    pub fn exposed_value(&self, app: &App, name: &str) -> Option<Value> {
        let e = self
            .exposed
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))?;
        app.get_dyn(e.inner?)?.get_path(&e.path)
    }

    /// Sets exposed property `name` inside at once.
    pub fn set_exposed(&mut self, app: &mut App, name: &str, v: Value) -> Result<(), PropError> {
        self.set_prop(name, v)?;
        self.exchange(app);
        Ok(())
    }

    fn find(&self, name: &str) -> Option<&Exposed> {
        self.exposed
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

impl ComponentAccess for UserComponent {
    fn base(&self) -> &ComponentBase {
        &self.ctl.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.ctl.base
    }
    fn class_name(&self) -> &'static str {
        self.class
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
    fn as_control(&self) -> Option<&dyn Control> {
        Some(self)
    }
    fn as_control_mut(&mut self) -> Option<&mut dyn Control> {
        Some(self)
    }
}

impl ControlAccess for UserComponent {
    fn ctl(&self) -> &ControlBase {
        &self.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

impl Component for UserComponent {
    fn after_construction(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        app.defer_until_back(me, move |app| UserComponent::build(app, me));
    }
    fn loaded(&mut self, app: &mut App) {
        self.exchange(app);
    }
    fn wants_idle(&self) -> bool {
        !self.exposed.is_empty()
    }
    fn idle(&mut self, app: &mut App) {
        self.exchange(app);
    }
}

impl Reflect for UserComponent {
    fn props(&self, out: &mut Vec<PropInfo>) {
        self.ctl.props(out);
        for e in &self.exposed {
            if !out.iter().any(|p| p.name.eq_ignore_ascii_case(e.name)) {
                out.push(PropInfo {
                    name: e.name,
                    kind: e.kind,
                    stored: true,
                });
            }
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        match self.find(name) {
            Some(e) if e.kind == PropKind::Event => Some(Value::Method(
                self.values
                    .get(&name.to_ascii_lowercase())
                    .and_then(|v| v.as_str().map(str::to_string)),
            )),
            Some(_) => self.values.get(&name.to_ascii_lowercase()).cloned(),
            None => self.ctl.get_prop(name),
        }
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        let Some(e) = self.find(name).cloned() else {
            return self.ctl.set_prop(name, value);
        };
        let key = e.name.to_ascii_lowercase();
        if e.kind == PropKind::Event {
            match value {
                Value::Method(Some(m)) | Value::Ident(m) | Value::Str(m) if !m.is_empty() => {
                    self.values.insert(key, Value::Str(m));
                }
                _ => {
                    self.values.remove(&key);
                }
            }
            return Ok(());
        }
        self.values.insert(key.clone(), value);
        self.dirty.insert(key);
        self.ctl.mark_dirty(Dirty::PAINT);
        Ok(())
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.ctl.enum_values(name)
    }
    fn sub_object(&self, name: &str) -> Option<&dyn Reflect> {
        self.ctl.sub_object(name)
    }
    fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
        self.ctl.sub_object_mut(name)
    }
    fn bind_event(&mut self, name: &str, handler: ErasedHandler) -> Result<(), PropError> {
        match self.find(name) {
            Some(e) if e.kind == PropKind::Event => {
                self.pending.push((e.name.to_string(), handler));
                Ok(())
            }
            _ => self.ctl.bind_event(name, handler),
        }
    }
}

impl Control for UserComponent {
    fn accepts_children(&self) -> bool {
        // Its inside is the frame's; the designer adds nothing to it.
        false
    }
}

/// Registers `Frame` (design time and loading frames by themselves).
pub fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Frame>();
}
