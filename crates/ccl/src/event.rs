//! Events: the replacement for Delphi method pointers (`procedure ... of object`).
//!
//! A Delphi event property holds *one* method pointer.  An [`Event`] here
//! holds any number of closures, so [`Event::set`] gives Delphi semantics
//! (replace) and [`Event::add`] gives multicast semantics (JVCL re-invents
//! multicast events in several places; here they are free).
//!
//! Every handler receives three things:
//!
//! * `app` – exclusive access to the whole application (registry, widgetset,
//!   message queue).  This is the Rust answer to Delphi's global `Application`
//!   and to the fact that any method can reach any component through its
//!   fields.
//! * `sender` – the component firing the event, by exclusive reference.  The
//!   sender has been *taken out* of the registry for the duration of the
//!   call, so it is reachable only through this parameter, never through
//!   `app`.  This is the one rule that replaces Delphi's unrestricted
//!   aliasing and makes the borrow checker happy.
//! * `args` – the event arguments, mutable so that `var` parameters such as
//!   `CanClose` or `Key` keep their meaning.
//!
//! Handlers can also be bound *by name* through a [`MethodTable`], which is
//! what the `.rfm` reader needs for `OnClick = Button1Click`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::app::App;
use crate::component::Component;
use crate::reflect::{ErasedHandler, PropError};

/// The boxed handler type.
pub type HandlerFn<A> = dyn FnMut(&mut App, &mut dyn Component, &mut A);
/// A shared, clonable handler.
pub type Handler<A> = Rc<RefCell<HandlerFn<A>>>;

/// An event property.  `A` is the argument type; `()` for `TNotifyEvent`.
pub struct Event<A> {
    handlers: Vec<Handler<A>>,
    name: Option<String>,
    /// Set by `set`/`clear` (replacing assignments), so that [`Event::restore`]
    /// keeps what a running handler assigned instead of merging.
    replaced: bool,
}

impl<A> Default for Event<A> {
    fn default() -> Self {
        Event {
            handlers: Vec::new(),
            name: None,
            replaced: false,
        }
    }
}

impl<A> Clone for Event<A> {
    fn clone(&self) -> Self {
        Event {
            handlers: self.handlers.clone(),
            name: self.name.clone(),
            replaced: false,
        }
    }
}

impl<A> std::fmt::Debug for Event<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Event({} handlers{})",
            self.handlers.len(),
            match &self.name {
                Some(n) => format!(", name={n}"),
                None => String::new(),
            }
        )
    }
}

impl<A: 'static> Event<A> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces all handlers with `f` (Delphi `OnClick := Handler`).
    pub fn set<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&mut App, &mut dyn Component, &mut A) + 'static,
    {
        self.handlers.clear();
        self.handlers.push(Rc::new(RefCell::new(f)));
        self.replaced = true;
        self
    }

    /// Appends a handler (multicast).
    pub fn add<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&mut App, &mut dyn Component, &mut A) + 'static,
    {
        self.handlers.push(Rc::new(RefCell::new(f)));
        self
    }

    /// Appends an already shared handler.
    pub fn add_shared(&mut self, h: Handler<A>) -> &mut Self {
        self.handlers.push(h);
        self
    }

    /// Removes all handlers (`OnClick := nil`).
    pub fn clear(&mut self) {
        self.handlers.clear();
        self.name = None;
        self.replaced = true;
    }

    /// `Assigned(OnClick)`.
    pub fn is_assigned(&self) -> bool {
        !self.handlers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }

    /// The method name this event was bound with (for streaming).
    pub fn handler_name(&self) -> Option<String> {
        self.name.clone()
    }

    /// Records a method name without binding (the streaming reader does this
    /// first and binds later through a [`MethodTable`]).
    pub fn set_handler_name(&mut self, name: Option<String>) {
        if name.is_none() {
            self.handlers.clear();
        }
        self.name = name;
        self.replaced = true;
    }

    /// Binds a type-erased handler produced by [`MethodTable::handler`].
    pub fn bind_erased(&mut self, h: ErasedHandler, prop: &str) -> Result<(), PropError> {
        match h.downcast::<Handler<A>>() {
            Ok(h) => {
                self.handlers.clear();
                self.handlers.push(*h);
                self.replaced = true;
                Ok(())
            }
            Err(_) => Err(wrong_handler_type(prop)),
        }
    }

    /// Invokes every handler.  Normally called through [`crate::fire!`], which takes
    /// the event out of the sender first so that `sender` can be passed by
    /// exclusive reference.  A handler that is already running (re-entrant
    /// firing) is skipped.  Not inlined, as [`Event::restore`].
    #[inline(never)]
    pub fn fire(&self, app: &mut App, sender: &mut dyn Component, args: &mut A) {
        for h in &self.handlers {
            if let Ok(mut f) = h.try_borrow_mut() {
                f(app, sender, args);
            } else {
                reentrant_skip();
            }
        }
    }

    /// [`Event::fire`], returning a panic of a handler instead of passing
    /// it on, so [`crate::fire!`] puts the handlers back first (else the
    /// event would lose them to a panic).  Not inlined, as `fire`.
    #[inline(never)]
    pub fn fire_caught(
        &self,
        app: &mut App,
        sender: &mut dyn Component,
        args: &mut A,
    ) -> Option<Box<dyn std::any::Any + Send>> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.fire(app, sender, args)
        }))
        .err()
    }

    /// Re-merges an event that was taken out with `mem::take` for firing.
    /// If a handler replaced or cleared the event meanwhile (`OnClick :=
    /// nil` inside `OnClick`), that assignment wins; handlers merely added
    /// are appended to the taken ones.  Not inlined: [`fire!`](crate::fire)
    /// calls it at every event, and one copy per argument type is enough.
    #[inline(never)]
    pub fn restore(&mut self, mut taken: Event<A>) {
        if std::mem::replace(&mut self.replaced, false) {
            return;
        }
        if self.name.is_none() {
            self.name = taken.name.take();
        }
        let added = std::mem::take(&mut self.handlers);
        self.handlers = taken.handlers;
        self.handlers.extend(added);
    }
}

/// The error of binding a handler of another argument type (shared by
/// every `Event<A>`).
#[cold]
#[inline(never)]
pub(crate) fn wrong_handler_type(prop: &str) -> PropError {
    PropError::Invalid(format!(
        "handler bound to '{prop}' has the wrong argument type"
    ))
}

/// Fires an event stored in a field of `sender`.
///
/// ```ignore
/// fire!(self.ctl.on_click, app, self, &mut ());
/// ```
#[macro_export]
macro_rules! fire {
    ($ev:expr, $app:expr, $sender:expr, $args:expr) => {{
        let __taken = ::std::mem::take(&mut $ev);
        let mut __panic = None;
        if __taken.is_assigned() {
            let __app: &mut $crate::app::App = $app;
            __panic = __taken.fire_caught(
                __app,
                $crate::component::ComponentAccess::as_component_mut($sender),
                $args,
            );
        }
        $ev.restore(__taken);
        if let Some(__p) = __panic {
            ::std::panic::resume_unwind(__p);
        }
    }};
}

/// A handler's sender type: a component class (`Button`), cast from the
/// component that fired, or `dyn Component` for a handler any component
/// can call.
pub trait Sender {
    fn cast(c: &mut dyn Component) -> Option<&mut Self>;
    /// The shared cast, for paint-time handlers (see [`crate::ownerdraw`]).
    fn cast_ref(c: &dyn Component) -> Option<&Self>;
}

impl<T: Component> Sender for T {
    fn cast(c: &mut dyn Component) -> Option<&mut T> {
        c.downcast_mut::<T>()
    }
    fn cast_ref(c: &dyn Component) -> Option<&T> {
        c.downcast_ref::<T>()
    }
}

impl Sender for dyn Component {
    fn cast(c: &mut dyn Component) -> Option<&mut dyn Component> {
        Some(c)
    }
    fn cast_ref(c: &dyn Component) -> Option<&dyn Component> {
        Some(c)
    }
}

/// A form's view of the application, made by [`form!`](crate::form): what
/// a handler registered with [`MethodTable::register_form`] gets as `app`.
/// It is the [`App`] (through `Deref`) plus an accessor per component of
/// the form, `app.Edit1()`.
pub trait FormView: Sized + 'static {
    /// The form's components as handles (`app.controls().Edit1`), for
    /// closures and timers that outlive the handler.
    type Controls: Copy + 'static;
    /// The components of the form `near` (an event's sender) belongs to;
    /// `None` without a form.  A component it names that is missing (it was
    /// destroyed) or of another class is a handle that does not resolve.
    fn controls_of(app: &App, near: &dyn Component) -> Option<Self::Controls>;
    /// `app` seen as this form's view.
    fn view(app: &mut App) -> &mut Self;
    /// `app` seen as this form's view, shared (paint-time handlers).
    fn view_ref(app: &App) -> &Self;
}

/// Declares a form's components, the way a Delphi form class declares
/// `Edit1: Edit`.  Final Forge writes and updates this in each unit; a
/// handler then gets the form's view of the application:
///
/// ```ignore
/// ccl::form! {
///     pub Form1 {
///         Edit1: Edit,
///         Button1: Button,
///     }
/// }
///
/// pub fn button1_click(app: &mut Form1, sender: &mut Button, args: &mut ()) {
///     app.Edit1().set_text("Hello");   // another control of the form
///     app.terminate();                 // still the App
/// }
/// ```
///
/// `app.controls()` gives the components as
/// [`Handle`](crate::component::Handle)s (`app.controls().Edit1`) and the
/// form itself (`app.controls().form`).  The sender is taken out while its
/// event runs, so it is `sender`, not `app.Button1()`.
///
/// Naming the form's file, as a Delphi project names a unit's (`pub Form1
/// in "unit1.rfm" { ... }`), adds `Form1::create(app)`: a new instance of
/// the form from its `.rfm`, compiled into the program (an MDI child, a
/// dialog shown many times).
///
/// An inherited form names its ancestor's struct (`pub Form2 in
/// "unit2.rfm" inherits crate::unit1::Form1 { ... }`): its `.rfm` starts
/// `inherited Form2: Form1` and holds only what differs, and `create`
/// loads the ancestor's text first (see [`rfm::load_inherited`](crate::rfm::load_inherited)).
/// Its fields list the inherited components too.  Events of inherited
/// components keep the ancestor's handlers: they are registered by the
/// ancestor's unit and find their components by name, so they run on the
/// descendant's.
#[macro_export]
macro_rules! form {
    ($(#[$m:meta])* $vis:vis $name:ident in $rfm:literal { $($field:ident : $ty:ty),* $(,)? }) => {
        $crate::form!($(#[$m])* $vis $name { $($field: $ty),* });

        impl $name {
            /// The texts the form is loaded from (an inherited form's
            /// ancestor is loaded from these).
            pub fn rfm_texts(texts: &mut ::std::vec::Vec<&'static str>) {
                texts.push(include_str!($rfm));
            }

            #[doc = concat!("Creates a `", stringify!($name), "` from `", $rfm, "`, hidden (`app.show_form(id)` shows it); the first form a program creates is its main form.  `None` when the file does not load (the reason is printed).")]
            pub fn create(app: &mut $crate::app::App) -> ::std::option::Option<$crate::component::ComponentId> {
                $crate::form!(@loaded $rfm, $crate::rfm::load(app, include_str!($rfm)))
            }
        }
    };
    // What `create` returns for a load's result.
    (@loaded $rfm:literal, $result:expr) => {
        match $result {
            ::std::result::Result::Ok(report) => {
                for w in &report.warnings {
                    eprintln!("{}: {w}", $rfm);
                }
                report.root
            }
            ::std::result::Result::Err(e) => {
                eprintln!("{}: {e}", $rfm);
                ::std::option::Option::None
            }
        }
    };
    // An inherited form (Delphi's visual form inheritance): its `.rfm`
    // holds what differs from the form `$ancestor`, whose text is loaded
    // first.  Its fields list every component, the inherited ones too.
    ($(#[$m:meta])* $vis:vis $name:ident in $rfm:literal inherits $ancestor:path { $($field:ident : $ty:ty),* $(,)? }) => {
        $crate::form!($(#[$m])* $vis $name { $($field: $ty),* });

        impl $name {
            /// The texts the form is loaded from: its ancestors', then its own.
            pub fn rfm_texts(texts: &mut ::std::vec::Vec<&'static str>) {
                <$ancestor>::rfm_texts(texts);
                texts.push(include_str!($rfm));
            }

            #[doc = concat!("Creates a `", stringify!($name), "` from its ancestor's `.rfm` and `", $rfm, "`, hidden (`app.show_form(id)` shows it).  `None` when they do not load (the reason is printed).")]
            pub fn create(app: &mut $crate::app::App) -> ::std::option::Option<$crate::component::ComponentId> {
                let mut texts = ::std::vec::Vec::new();
                Self::rfm_texts(&mut texts);
                $crate::form!(@loaded $rfm, $crate::rfm::load_inherited(app, &texts))
            }
        }
    };
    // A frame: its components belong to each user component made from it.
    ($(#[$m:meta])* $vis:vis $name:ident in $rfm:literal as component { $($field:ident : $ty:ty),* $(,)? }) => {
        $crate::form!(@define [$(#[$m])*] $vis $name, owner, { $($field: $ty),* });

        /// Registers the user component (named as the frame) and the
        /// classes inside it.
        $vis fn register_classes(classes: &mut $crate::component::ClassRegistry) {
            $(classes.register::<$ty>();)*
            $crate::frames::register_user_component(classes, stringify!($name), include_str!($rfm));
        }
    };
    ($(#[$m:meta])* $vis:vis $name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        $crate::form!(@define [$(#[$m])*] $vis $name, form, { $($field: $ty),* });

        /// Registers the classes of the form's components, so its `.rfm`
        /// loads into an [`App::lean`]($crate::app::App::lean) program
        /// that links only these.
        $vis fn register_classes(classes: &mut $crate::component::ClassRegistry) {
            classes.register::<$crate::forms::Form>();
            classes.register::<$crate::forms::DataModule>();
            $(classes.register::<$ty>();)*
        }
    };
    (@scope form, $app:ident, $near:ident) => { $app.form_of($near) };
    (@scope owner, $app:ident, $near:ident) => { ::std::option::Option::Some($near.base().owner().unwrap_or($near.base().id())) };
    // The view of a form (its components are found from its top owner) or
    // of a frame (from the sender's own owner: the user component).
    (@define [$(#[$m:meta])*] $vis:vis $name:ident, $scope:ident, { $($field:ident : $ty:ty),* }) => {
        $(#[$m])*
        #[repr(transparent)]
        $vis struct $name {
            __app: $crate::app::App,
        }

        const _: () = {
            /// The form's components as handles.
            #[allow(non_snake_case)]
            #[derive(Clone, Copy, Debug)]
            pub struct Controls {
                /// The form itself.
                pub form: $crate::component::ComponentId,
                $(pub $field: $crate::component::Handle<$ty>,)*
            }

            impl $crate::event::FormView for $name {
                type Controls = Controls;
                fn controls_of(app: &$crate::app::App, near: &dyn $crate::component::Component) -> ::std::option::Option<Controls> {
                    let form = $crate::form!(@scope $scope, app, near)?;
                    // One that is gone (destroyed, renamed) is a handle to nothing:
                    // only the code that uses it fails, not every handler.
                    ::std::option::Option::Some(Controls {
                        form,
                        $($field: app
                            .handle_in::<$ty>(form, near, stringify!($field))
                            .unwrap_or_else(|| $crate::component::ComponentId::placeholder().typed()),)*
                    })
                }
                #[allow(unsafe_code)]
                fn view(app: &mut $crate::app::App) -> &mut $name {
                    // SAFETY: the struct is `repr(transparent)` over `App`.
                    unsafe { &mut *(app as *mut $crate::app::App as *mut $name) }
                }
                #[allow(unsafe_code)]
                fn view_ref(app: &$crate::app::App) -> &$name {
                    // SAFETY: the struct is `repr(transparent)` over `App`.
                    unsafe { &*(app as *const $crate::app::App as *const $name) }
                }
            }

            #[allow(non_snake_case, dead_code)]
            impl $name {
                /// The form's components as handles, and the form itself.
                pub fn controls(&self) -> Controls {
                    match self.__app.form_view::<Controls>() {
                        ::std::option::Option::Some(c) => c,
                        ::std::option::Option::None => panic!("{}: not inside one of its handlers", stringify!($name)),
                    }
                }
                $(
                    #[doc = concat!("The form's `", stringify!($field), "`.")]
                    pub fn $field(&mut self) -> &mut $ty {
                        let h = self.controls().$field;
                        match self.__app.get_mut::<$ty>(h) {
                            ::std::option::Option::Some(c) => c,
                            ::std::option::Option::None => panic!("{}: not available (the sender of this event is `sender`; or it was destroyed, or renamed since the program was built)", stringify!($field)),
                        }
                    }
                )*
            }

            impl ::std::ops::Deref for $name {
                type Target = $crate::app::App;
                fn deref(&self) -> &$crate::app::App { &self.__app }
            }
            impl ::std::ops::DerefMut for $name {
                fn deref_mut(&mut self) -> &mut $crate::app::App { &mut self.__app }
            }
        };
    };
}

/// Sets a handler whose sender comes typed, for forms built in code:
///
/// ```ignore
/// ccl::on!(button.on_click, |app, sender: Button| sender.set_caption("Clicked!"));
/// ccl::on!(edit.on_key_down, |app, sender: Edit, args: KeyArgs| { /* ... */ });
/// ```
///
/// A handler fired by a component of another class does nothing.
#[macro_export]
macro_rules! on {
    ($ev:expr, |$app:ident, $sender:ident : $sty:ty| $body:expr) => {
        $ev.set(
            move |$app: &mut $crate::app::App,
                  __s: &mut dyn $crate::component::Component,
                  _: &mut _| {
                let _ = &$app; // a handler need not use it
                if let ::std::option::Option::Some($sender) =
                    <$sty as $crate::event::Sender>::cast(__s)
                {
                    $body;
                }
            },
        )
    };
    ($ev:expr, |$app:ident, $sender:ident : $sty:ty, $args:ident : $aty:ty| $body:expr) => {
        $ev.set(
            move |$app: &mut $crate::app::App,
                  __s: &mut dyn $crate::component::Component,
                  $args: &mut $aty| {
                let _ = &$app; // a handler need not use it
                if let ::std::option::Option::Some($sender) =
                    <$sty as $crate::event::Sender>::cast(__s)
                {
                    $body;
                }
            },
        )
    };
}

/// Another component of the sender's form, by name and class:
///
/// ```ignore
/// ccl::find!(app, sender, Edit1: Edit).set_text("Hello");
/// ```
///
/// Panics with a clear message when there is no such component (see
/// [`App::component`](crate::app::App::component); `App::try_component`
/// does not panic).
#[macro_export]
macro_rules! find {
    ($app:expr, $sender:expr, $name:ident : $ty:ty) => {
        $app.component::<$ty>(&*$sender, stringify!($name))
    };
}

/// A table of named handlers, the stand-in for Delphi's `MethodAddress` /
/// `TReader.OnFindMethod`.  A form registers its handlers by name so that an
/// `.rfm` file can reference them.  Names are case-insensitive, as Pascal
/// identifiers are.
#[derive(Default)]
pub struct MethodTable {
    /// Keyed by the lower-cased name; holds the name as registered, and a
    /// factory for each argument type the handler is registered for.
    methods: HashMap<String, (String, Vec<HandlerFactory>)>,
}

/// Makes a fresh handle to a registered handler at each binding.
type HandlerFactory = Box<dyn Fn() -> ErasedHandler>;

/// The key a handler's name is looked up by: without case or underscores,
/// so `button1_click` (the function's name) and `Button1Click` (Delphi's
/// spelling, older forms) name the same handler.
pub fn method_key(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '_')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether `a` and `b` name the same handler (see [`method_key`]).
pub fn same_method(a: &str, b: &str) -> bool {
    method_key(a) == method_key(b)
}

impl MethodTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a handler for argument type `A` under `name`.
    pub fn register<A: 'static>(
        &mut self,
        name: &str,
        f: impl FnMut(&mut App, &mut dyn Component, &mut A) + 'static,
    ) {
        let shared: Handler<A> = Rc::new(RefCell::new(f));
        self.insert_erased(
            name,
            Box::new(move || Box::new(shared.clone()) as ErasedHandler),
        );
    }

    /// Registers a handler whose sender comes typed: `fn(&mut App, &mut
    /// Button, &mut ())`, or `&mut dyn Component` for any sender.  A
    /// component of another class firing it does nothing (and says so on
    /// stderr, as a wrong event binding is a bug).
    pub fn register_for<S: Sender + ?Sized + 'static, A: 'static>(
        &mut self,
        name: &str,
        mut f: impl FnMut(&mut App, &mut S, &mut A) + 'static,
    ) {
        let method = name.to_string();
        self.register::<A>(name, move |app, sender, args| match S::cast(sender) {
            Some(s) => f(app, s, args),
            None => eprintln!(
                "{method}: fired by {} ({}), which is not a {}",
                sender.name(),
                sender.class_name(),
                std::any::type_name::<S>()
            ),
        });
    }

    /// Registers a handler that gets its form's view of the application
    /// (a struct made by [`form!`](crate::form)): `fn(&mut Form1, &mut
    /// Button, &mut ())`, with `app.Edit1()` for the form's components.
    /// What Final Forge writes for each event.
    pub fn register_form<V: FormView, S: Sender + ?Sized + 'static, A: 'static>(
        &mut self,
        name: &str,
        mut f: impl FnMut(&mut V, &mut S, &mut A) + 'static,
    ) {
        let method = name.to_string();
        self.register::<A>(name, move |app, sender, args| {
            let Some(controls) = V::controls_of(app, &*sender) else {
                eprintln!(
                    "{method}: {} is not on a form {} can view",
                    sender.name(),
                    std::any::type_name::<V>()
                );
                return;
            };
            match S::cast(sender) {
                Some(s) => app.with_form_view(controls, |app| f(V::view(app), s, args)),
                None => eprintln!(
                    "{method}: fired by {} ({}), which is not a {}",
                    sender.name(),
                    sender.class_name(),
                    std::any::type_name::<S>()
                ),
            }
        });
    }

    /// Registers a handler made by `factory` (each binding gets a fresh
    /// handle to the same handler) under `name`.
    pub(crate) fn insert_erased(&mut self, name: &str, factory: Box<dyn Fn() -> ErasedHandler>) {
        self.methods
            .insert(method_key(name), (name.to_string(), vec![factory]));
    }

    /// Adds a handler of another argument type to those under `name`.
    #[cfg(feature = "reflect-methods")]
    pub(crate) fn push_erased(&mut self, name: &str, factory: HandlerFactory) {
        self.methods
            .entry(method_key(name))
            .or_insert_with(|| (name.to_string(), Vec::new()))
            .1
            .push(factory);
    }

    pub fn contains(&self, name: &str) -> bool {
        self.methods.contains_key(&method_key(name))
    }

    /// Produces a fresh type-erased handle to the named method.
    pub fn handler(&self, name: &str) -> Option<ErasedHandler> {
        self.handlers(name).next()
    }

    /// Fresh handles to the named method, one for each argument type it is
    /// registered for.
    pub(crate) fn handlers(&self, name: &str) -> impl Iterator<Item = ErasedHandler> + '_ {
        self.methods
            .get(&method_key(name))
            .into_iter()
            .flat_map(|(_, factories)| factories.iter().map(|f| f()))
    }

    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.methods.values().map(|(n, _)| n.as_str()).collect();
        v.sort_unstable();
        v
    }
}

impl std::fmt::Debug for MethodTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MethodTable{:?}", self.names())
    }
}

/// Helper so that `Box<dyn Any>` downcasting of handlers has a name.
pub fn erase<A: 'static>(h: Handler<A>) -> ErasedHandler {
    Box::new(h) as Box<dyn Any>
}

// ---------------------------------------------------------------------------
// Argument types, for generated handler stubs
// ---------------------------------------------------------------------------

type Registrar = fn(&mut MethodTable, &str);

macro_rules! arg_types {
    ($($name:literal => $t:ty),* $(,)?) => {
        &[$(($name, (|m: &mut MethodTable, n: &str| m.register::<$t>(n, |_, _, _| {})) as Registrar)),*]
    };
}

/// Every argument type a published event of the library uses, as written
/// in a unit (which has `use ccl::prelude::*;`).
const ARG_TYPES: &[(&str, Registrar)] = arg_types! {
    "()" => (),
    "MouseArgs" => crate::messages::MouseArgs,
    "MouseMoveArgs" => crate::messages::MouseMoveArgs,
    "MouseWheelArgs" => crate::messages::MouseWheelArgs,
    "KeyArgs" => crate::messages::KeyArgs,
    "KeyPressArgs" => crate::messages::KeyPressArgs,
    "CloseQueryArgs" => crate::messages::CloseQueryArgs,
    "CloseArgs" => crate::messages::CloseArgs,
    "String" => String,
    "usize" => usize,
    "ComponentId" => crate::component::ComponentId,
    "ccl::actnlist::ActionArgs" => crate::actnlist::ActionArgs,
    "ccl::checklst::CheckItemArgs" => crate::checklst::CheckItemArgs,
    "ccl::extctrls::ItemClickArgs" => crate::extctrls::ItemClickArgs,
    "ccl::stdctrls::ScrollEventArgs" => crate::stdctrls::ScrollEventArgs,
    "ccl::grids::SelectCellArgs" => crate::grids::SelectCellArgs,
    "ccl::grids::SetEditTextArgs" => crate::grids::SetEditTextArgs,
    "ccl::comctrls::ColumnClickArgs" => crate::comctrls::ColumnClickArgs,
    "ccl::comctrls::ListItemArgs" => crate::comctrls::ListItemArgs,
    "ccl::comctrls::TabChangingArgs" => crate::comctrls::TabChangingArgs,
    "ccl::comctrls::TabCloseArgs" => crate::comctrls::TabCloseArgs,
    "ccl::comctrls::TabClickArgs" => crate::comctrls::TabClickArgs,
    "ccl::comctrls::TabDragArgs" => crate::comctrls::TabDragArgs,
    "ccl::comctrls::TabIndexChangingArgs" => crate::comctrls::TabIndexChangingArgs,
    "ccl::comctrls::TreeExpandArgs" => crate::comctrls::TreeExpandArgs,
    "ccl::comctrls::TreeNodeArgs" => crate::comctrls::TreeNodeArgs,
    "ccl::comctrls::UpDownChangingArgs" => crate::comctrls::UpDownChangingArgs,
    "ccl::comctrls::UpDownClickArgs" => crate::comctrls::UpDownClickArgs,
    "ccl::extra::appstorage::StorageErrorArgs" => crate::extra::appstorage::StorageErrorArgs,
    "ccl::extra::thread::ThreadArgs" => crate::extra::thread::ThreadArgs,
    "ccl::extra::thread::ThreadExceptionArgs" => crate::extra::thread::ThreadExceptionArgs,
    "ccl::extra::validators::CustomValidateArgs" => crate::extra::validators::CustomValidateArgs,
    "ccl::extra::validators::ValidateFailArgs" => crate::extra::validators::ValidateFailArgs,
    "ccl::valedit::ValidateArgs" => crate::valedit::ValidateArgs,
    "ccl::headerctrl::HeaderSectionArgs" => crate::headerctrl::HeaderSectionArgs,
    "ccl::webview::WebMessageArgs" => crate::webview::WebMessageArgs,
};

/// The argument types of the library's paint-time events (see
/// [`crate::ownerdraw`]): a handler for one of these takes the canvas.
const PAINT_ARG_TYPES: &[(&str, Registrar)] = &[
    (
        "PaintArgs",
        register_paint_trial::<crate::ownerdraw::PaintArgs>,
    ),
    (
        "DrawItemArgs",
        register_paint_trial::<crate::ownerdraw::DrawItemArgs>,
    ),
    (
        "MeasureItemArgs",
        register_paint_trial::<crate::ownerdraw::MeasureItemArgs>,
    ),
    (
        "DrawCellArgs",
        register_paint_trial::<crate::ownerdraw::DrawCellArgs>,
    ),
];

#[cfg(feature = "db")]
const DB_ARG_TYPES: &[(&str, Registrar)] = arg_types! {
    "ccl::db::NavigateButton" => crate::db::NavigateButton,
};
#[cfg(not(feature = "db"))]
const DB_ARG_TYPES: &[(&str, Registrar)] = &[];

thread_local! {
    /// Argument types of component packages' events (see
    /// [`register_args_type`]).
    static CUSTOM_ARG_TYPES: std::cell::RefCell<Vec<(&'static str, Registrar)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Argument types of component packages' paint-time events (see
    /// [`register_paint_args_type`]).
    static CUSTOM_PAINT_ARG_TYPES: std::cell::RefCell<Vec<(&'static str, Registrar)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn register_trial<A: 'static>(m: &mut MethodTable, n: &str) {
    m.register::<A>(n, |_, _, _| {});
}

fn register_paint_trial<A: 'static>(m: &mut MethodTable, n: &str) {
    m.register_paint::<A>(n, |_, _, _, _| {});
}

/// Makes a package's own event argument type known by the name a unit
/// writes it with (`python4rust::PyCallArgs`), so handler stubs for its
/// events get it.  A package calls this in its `register_classes`.
pub fn register_args_type<A: 'static>(name: &'static str) {
    CUSTOM_ARG_TYPES.with(|t| {
        let mut t = t.borrow_mut();
        if !t.iter().any(|(n, _)| *n == name) {
            t.push((name, register_trial::<A> as Registrar));
        }
    });
}

/// Makes a package's own paint-time event argument type known (see
/// [`register_args_type`] and [`crate::ownerdraw`]).
pub fn register_paint_args_type<A: 'static>(name: &'static str) {
    CUSTOM_PAINT_ARG_TYPES.with(|t| {
        let mut t = t.borrow_mut();
        if !t.iter().any(|(n, _)| *n == name) {
            t.push((name, register_paint_trial::<A> as Registrar));
        }
    });
}

/// Whether `args` (an argument type as [`args_type_of`] names it) is a
/// paint-time event's: its handler takes `&self`, the sender shared and
/// the canvas (see [`crate::ownerdraw`]).
pub fn is_paint_args(args: &str) -> bool {
    let last = |t: &str| t.trim().rsplit("::").next().unwrap_or("").to_string();
    let a = last(args);
    PAINT_ARG_TYPES.iter().any(|(n, _)| last(n) == a)
        || CUSTOM_PAINT_ARG_TYPES.with(|t| t.borrow().iter().any(|(n, _)| last(n) == a))
}

/// The argument type of event `event` of `c`, as a unit writes it: the
/// type a trial handler binds with (the check the `.rfm` loader makes).
/// A paint-time event's is one [`is_paint_args`] knows.
pub fn args_type_of(c: &mut dyn Component, event: &str) -> Option<&'static str> {
    let mut custom: Vec<(&'static str, Registrar)> = CUSTOM_ARG_TYPES.with(|t| t.borrow().clone());
    custom.extend(CUSTOM_PAINT_ARG_TYPES.with(|t| t.borrow().clone()));
    let types = || {
        ARG_TYPES
            .iter()
            .chain(PAINT_ARG_TYPES)
            .chain(DB_ARG_TYPES)
            .chain(custom.iter())
    };
    let mut table = MethodTable::new();
    for (name, register) in types() {
        register(&mut table, name);
    }
    types().map(|(name, _)| *name).find(|name| {
        table
            .handler(name)
            .is_some_and(|h| c.bind_event(event, h).is_ok())
    })
}

/// CCLCORE-23: a handler that is already running is not re-entered; debug
/// builds say so once.
#[cold]
fn reentrant_skip() {
    if cfg!(debug_assertions) {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("ccl: a handler is already running; this firing was skipped");
        }
    }
}
