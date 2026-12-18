//! Method and event-argument reflection: calling a component's methods
//! (`Items.Add`, `Nodes.Add`, `Cells[c, r]`, `ShowModal`) and reading and
//! writing any event's arguments *by name*, for code that cannot name Rust
//! types: the C ABI that Nim, Zig and C programs use, scripting, tests.
//!
//! # Opt-in, and paid for per class
//!
//! Delphi 2010's extended RTTI described every method of every class and
//! made every executable carry it.  Here nothing exists unless the
//! `reflect-methods` feature is on (it is not in `ext-all`): a Rust program
//! built without it is byte-for-byte what it was.  With it on, a class's
//! table ([`ClassMethods`]) is reached only from that class's vtable
//! ([`ComponentAccess::method_table`](crate::component::ComponentAccess::method_table)),
//! which only exists in a program that registers or creates the class, so
//! the linker drops the tables of the classes a program does not use.
//!
//! Only a curated, useful surface is listed per class (the methods a
//! program calls on a list, a tree, a grid, a form), with typed parameters
//! ([`ArgKind`]), not every function: listing everything is what bloats.
//!
//! # Declaring
//!
//! ```ignore
//! ccl::reflect_methods! {
//!     impl ListBox : ccl::methods::CONTROL {
//!         fn Add(s, app, text: Str) -> Int { s.items_mut().add(text) as i64 }
//!         fn Clear(s, app) { s.items_mut().clear() }
//!     }
//!     app {
//!         // Methods that need the component left in the registry (forms).
//!         fn Close(app, id) -> Bool { app.close_form(id) }
//!     }
//! }
//!
//! ccl::reflect_args! {
//!     "TreeNodeArgs" => TreeNodeArgs {
//!         node: Int { get(a) node_out(a.node); set(a, v) a.node = node_in(v); }
//!     }
//! }
//! ```
//!
//! Events of any argument type that implements [`ArgsReflect`] (made by
//! `reflect_args!`) bind to a [`DynHandler`] through
//! [`Reflect::event_binding`](crate::reflect::Reflect::event_binding),
//! paint-time events included: their handlers get a [`PaintCanvas`] whose
//! methods ([`canvas_call`]) draw with a pen, a brush and a font.

use std::rc::Rc;

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::graphics::Canvas;
use crate::reflect::{ErasedHandler, PropError, Value};
use crate::types::{Color, EnumValue, Point, Rect};

mod args;
mod canvas;
mod classes;
#[cfg(feature = "db")]
mod db;

pub use canvas::{CANVAS, PaintCanvas, canvas_call};
pub use classes::{COMPONENT, CONTROL, FORM};
#[cfg(feature = "db")]
pub use db::DATASET;

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

/// A method's argument or result, or an event argument's field.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Color(Color),
    /// A component (`None`: nil).
    Ref(Option<ComponentId>),
    /// A list of strings (`TStrings`).
    List(Vec<String>),
    Rect(Rect),
    Point(Point),
}

/// The type of a parameter, a result or a field.  The numbers are the C
/// ABI's (`CCL_V_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ArgKind {
    Nil = 0,
    Bool = 1,
    Int = 2,
    Float = 3,
    Str = 4,
    Color = 5,
    Ref = 6,
    List = 7,
    Rect = 8,
    Point = 9,
}

impl ArgKind {
    pub fn name(self) -> &'static str {
        match self {
            ArgKind::Nil => "Nil",
            ArgKind::Bool => "Bool",
            ArgKind::Int => "Int",
            ArgKind::Float => "Float",
            ArgKind::Str => "Str",
            ArgKind::Color => "Color",
            ArgKind::Ref => "Ref",
            ArgKind::List => "List",
            ArgKind::Rect => "Rect",
            ArgKind::Point => "Point",
        }
    }
    pub fn from_i32(k: i32) -> Option<ArgKind> {
        Some(match k {
            0 => ArgKind::Nil,
            1 => ArgKind::Bool,
            2 => ArgKind::Int,
            3 => ArgKind::Float,
            4 => ArgKind::Str,
            5 => ArgKind::Color,
            6 => ArgKind::Ref,
            7 => ArgKind::List,
            8 => ArgKind::Rect,
            9 => ArgKind::Point,
            _ => return None,
        })
    }
}

impl Arg {
    pub fn kind(&self) -> ArgKind {
        match self {
            Arg::Nil => ArgKind::Nil,
            Arg::Bool(_) => ArgKind::Bool,
            Arg::Int(_) => ArgKind::Int,
            Arg::Float(_) => ArgKind::Float,
            Arg::Str(_) => ArgKind::Str,
            Arg::Color(_) => ArgKind::Color,
            Arg::Ref(_) => ArgKind::Ref,
            Arg::List(_) => ArgKind::List,
            Arg::Rect(_) => ArgKind::Rect,
            Arg::Point(_) => ArgKind::Point,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Arg::Int(i) => Some(*i),
            Arg::Bool(b) => Some(*b as i64),
            Arg::Float(f) => Some(*f as i64),
            Arg::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Arg::Float(f) => Some(*f),
            Arg::Int(i) => Some(*i as f64),
            Arg::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Arg::Bool(b) => Some(*b),
            Arg::Int(i) => Some(*i != 0),
            Arg::Str(s) => match s.to_ascii_lowercase().as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<String> {
        match self {
            Arg::Str(s) => Some(s.clone()),
            Arg::List(l) => Some(l.join("\n")),
            Arg::Nil => Some(String::new()),
            Arg::Int(_) | Arg::Float(_) | Arg::Bool(_) | Arg::Color(_) => Some(self.to_text()),
            _ => None,
        }
    }
    /// A color: itself, `0xRRGGBB`, or `.rfm` text (`clRed`, `$0000FF`).
    pub fn as_color(&self) -> Option<Color> {
        match self {
            Arg::Color(c) => Some(*c),
            Arg::Int(i) if *i >= 0 => Some(Color::Rgb((*i >> 16) as u8, (*i >> 8) as u8, *i as u8)),
            Arg::Str(s) => Color::from_rfm(s),
            _ => None,
        }
    }
    pub fn as_ref(&self) -> Option<Option<ComponentId>> {
        match self {
            Arg::Ref(r) => Some(*r),
            Arg::Nil => Some(None),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<Vec<String>> {
        match self {
            Arg::List(l) => Some(l.clone()),
            Arg::Str(s) => Some(if s.is_empty() {
                Vec::new()
            } else {
                s.lines().map(str::to_string).collect()
            }),
            Arg::Nil => Some(Vec::new()),
            _ => None,
        }
    }
    pub fn as_rect(&self) -> Option<Rect> {
        match self {
            Arg::Rect(r) => Some(*r),
            _ => None,
        }
    }
    pub fn as_point(&self) -> Option<Point> {
        match self {
            Arg::Point(p) => Some(*p),
            Arg::Rect(r) => Some(Point::new(r.left, r.top)),
            _ => None,
        }
    }
    /// A textual form (what a C caller reading a string gets).
    pub fn to_text(&self) -> String {
        match self {
            Arg::Nil => String::new(),
            Arg::Bool(b) => if *b { "True" } else { "False" }.into(),
            Arg::Int(i) => i.to_string(),
            Arg::Float(f) => f.to_string(),
            Arg::Str(s) => s.clone(),
            Arg::Color(c) => c.to_rfm(),
            Arg::Ref(Some(id)) => id.to_bits().to_string(),
            Arg::Ref(None) => String::new(),
            Arg::List(l) => l.join("\n"),
            Arg::Rect(r) => format!("{},{},{},{}", r.left, r.top, r.right, r.bottom),
            Arg::Point(p) => format!("{},{}", p.x, p.y),
        }
    }
    /// From a property value.
    pub fn from_value(v: Value) -> Arg {
        match v {
            Value::Nil => Arg::Nil,
            Value::Bool(b) => Arg::Bool(b),
            Value::Int(i) => Arg::Int(i),
            Value::Float(f) => Arg::Float(f),
            Value::Str(s) | Value::Ident(s) | Value::RefName(s) => Arg::Str(s),
            Value::Color(c) => Arg::Color(c),
            Value::Ref(r) => Arg::Ref(r),
            Value::List(l) => Arg::List(l),
            Value::Set(v) => Arg::Str(format!("[{}]", v.join(", "))),
            other => Arg::Str(other.to_text()),
        }
    }
    /// As a property value.
    pub fn to_value(&self) -> Value {
        match self {
            Arg::Nil => Value::Nil,
            Arg::Bool(b) => Value::Bool(*b),
            Arg::Int(i) => Value::Int(*i),
            Arg::Float(f) => Value::Float(*f),
            Arg::Str(s) => Value::Str(s.clone()),
            Arg::Color(c) => Value::Color(*c),
            Arg::Ref(r) => Value::Ref(*r),
            Arg::List(l) => Value::List(l.clone()),
            Arg::Rect(_) | Arg::Point(_) => Value::Str(self.to_text()),
        }
    }
}

/// Why a call or a field access failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MethodError {
    /// The class has no such method (or the arguments no such field).
    NoMethod(String),
    /// A wrong number or type of arguments.
    BadArgs(String),
    NoComponent,
    /// The method ran and failed (an index out of range, a dialog that
    /// could not open).
    Failed(String),
}

impl std::fmt::Display for MethodError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MethodError::NoMethod(m) => write!(f, "no method or field '{m}'"),
            MethodError::BadArgs(m) => write!(f, "bad arguments: {m}"),
            MethodError::NoComponent => write!(f, "no such component"),
            MethodError::Failed(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for MethodError {}

pub type MethodResult = Result<Arg, MethodError>;

/// A failure of a method body (an index out of range...).
#[cold]
#[inline(never)]
pub fn fail(msg: impl Into<String>) -> MethodError {
    MethodError::Failed(msg.into())
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// A method that runs on the component (taken out of the registry for the
/// call, or the sender of the running event).
pub type CompFn = fn(&mut App, &mut dyn Component, &[Arg]) -> MethodResult;
/// A method that runs on the application with the component's id, the
/// component left in the registry (`ShowModal`, `Close`).
pub type AppFn = fn(&mut App, ComponentId, &[Arg]) -> MethodResult;

#[derive(Clone, Copy)]
pub enum Invoke {
    Comp(CompFn),
    App(AppFn),
}

/// One method: its name, typed parameters, result type and body.
pub struct MethodInfo<F: 'static> {
    pub name: &'static str,
    pub params: &'static [(&'static str, ArgKind)],
    pub ret: ArgKind,
    pub call: F,
}

impl<F> MethodInfo<F> {
    /// `Add(text: Str): Int`.
    pub fn signature(&self) -> String {
        let p: Vec<String> = self
            .params
            .iter()
            .map(|(n, k)| format!("{n}: {}", k.name()))
            .collect();
        format!("{}({}): {}", self.name, p.join(", "), self.ret.name())
    }
}

/// The methods of a class, and those it inherits.
pub struct ClassMethods {
    pub class: &'static str,
    pub methods: &'static [MethodInfo<Invoke>],
    pub base: Option<&'static ClassMethods>,
}

impl ClassMethods {
    /// Method `name` (ASCII case-insensitive), here or in a base.
    pub fn find(&'static self, name: &str) -> Option<&'static MethodInfo<Invoke>> {
        let mut t = Some(self);
        while let Some(c) = t {
            if let Some(m) = c.methods.iter().find(|m| m.name.eq_ignore_ascii_case(name)) {
                return Some(m);
            }
            t = c.base;
        }
        None
    }
    /// Every method, own first (a method a base also has is listed once).
    pub fn all(&'static self) -> Vec<&'static MethodInfo<Invoke>> {
        let mut out: Vec<&'static MethodInfo<Invoke>> = Vec::new();
        let mut t = Some(self);
        while let Some(c) = t {
            for m in c.methods {
                if !out.iter().any(|o| o.name.eq_ignore_ascii_case(m.name)) {
                    out.push(m);
                }
            }
            t = c.base;
        }
        out
    }
}

/// A class with a method table (made by [`crate::reflect_methods!`]).
pub trait HasMethods {
    fn class_methods() -> &'static ClassMethods;
}

/// The methods of `c`: its class's table, else the shared table of forms,
/// controls or components.
pub fn methods_of(c: &dyn Component) -> &'static ClassMethods {
    if let Some(t) = c.method_table() {
        t
    } else if c.as_form().is_some() {
        &FORM
    } else if c.as_control().is_some() {
        &CONTROL
    } else {
        &COMPONENT
    }
}

fn check_args<F>(m: &MethodInfo<F>, args: &[Arg]) -> Result<(), MethodError> {
    if args.len() != m.params.len() {
        return Err(MethodError::BadArgs(format!(
            "{} takes {} argument(s), not {}",
            m.signature(),
            m.params.len(),
            args.len()
        )));
    }
    Ok(())
}

fn no_method(c: &dyn Component, name: &str) -> MethodError {
    MethodError::NoMethod(format!("{}.{name}", c.class_name()))
}

/// Calls method `name` of component `id` (`Add`, `Nodes.Add` is `AddNode`,
/// see each class's table).  The component is taken out of the registry
/// for the call, so it must not be the sender of a running event (use
/// [`call_on`] with the sender).
pub fn call(app: &mut App, id: ComponentId, name: &str, args: &[Arg]) -> MethodResult {
    let Some(c) = app.get_dyn(id) else {
        return Err(MethodError::NoComponent);
    };
    let Some(m) = methods_of(c).find(name) else {
        return Err(no_method(c, name));
    };
    check_args(m, args)?;
    match m.call {
        Invoke::App(f) => f(app, id, args),
        Invoke::Comp(f) => app
            .with_taken(id, |app, c| f(app, c, args))
            .unwrap_or(Err(MethodError::NoComponent)),
    }
}

/// Calls method `name` of a component in hand (an event's sender).
pub fn call_on(app: &mut App, comp: &mut dyn Component, name: &str, args: &[Arg]) -> MethodResult {
    let Some(m) = methods_of(comp).find(name) else {
        return Err(no_method(comp, name));
    };
    check_args(m, args)?;
    match m.call {
        Invoke::App(f) => f(app, comp.id(), args),
        Invoke::Comp(f) => f(app, comp, args),
    }
}

// ---------------------------------------------------------------------------
// Event arguments
// ---------------------------------------------------------------------------

/// An event's arguments, read and written by field name.
pub trait ArgsReflect: 'static {
    /// The type's name (`TreeNodeArgs`).
    fn type_name(&self) -> &'static str;
    /// Its fields and their types.
    fn fields(&self) -> &'static [(&'static str, ArgKind)];
    fn get_field(&self, name: &str) -> Option<Arg>;
    fn set_field(&mut self, name: &str, v: &Arg) -> Result<(), MethodError>;
}

/// [`ArgsReflect`] with the name and fields known from the type.
pub trait ArgsType: ArgsReflect + Sized {
    const NAME: &'static str;
    const FIELDS: &'static [(&'static str, ArgKind)];
}

/// A handler that takes any argument type: `event` for ordinary events,
/// `paint` for paint-time ones (with the canvas, the app shared).
#[derive(Clone)]
pub struct DynHandler {
    pub event: Rc<DynEventFn>,
    pub paint: Rc<DynPaintFn>,
}

/// An ordinary event's handler for any argument type.
pub type DynEventFn = dyn Fn(&mut App, &mut dyn Component, &mut dyn ArgsReflect);
/// A paint-time event's handler for any argument type.
pub type DynPaintFn = dyn Fn(&App, &dyn Component, &mut dyn Canvas, &mut dyn ArgsReflect);

impl DynHandler {
    /// A handler for ordinary events only (a paint event's does nothing).
    pub fn event(
        f: impl Fn(&mut App, &mut dyn Component, &mut dyn ArgsReflect) + 'static,
    ) -> DynHandler {
        DynHandler {
            event: Rc::new(f),
            paint: Rc::new(|_, _, _, _| {}),
        }
    }
    /// A handler for paint-time events only.
    pub fn paint(
        f: impl Fn(&App, &dyn Component, &mut dyn Canvas, &mut dyn ArgsReflect) + 'static,
    ) -> DynHandler {
        DynHandler {
            event: Rc::new(|_, _, _| {}),
            paint: Rc::new(f),
        }
    }
}

/// What [`Reflect::event_binding`](crate::reflect::Reflect::event_binding)
/// makes of a [`DynHandler`] for one event: handlers of the event's own
/// argument type.
pub struct EventBinding {
    /// The event's argument type ([`ArgsType::NAME`]).
    pub args_type: &'static str,
    /// A paint-time event (its handler gets the canvas).
    pub paint: bool,
    /// Makes a handler to bind ([`Reflect::bind_event`](crate::reflect::Reflect::bind_event))
    /// or to register by name ([`MethodTable::register_erased`](crate::event::MethodTable::register_erased)).
    pub factory: Rc<dyn Fn() -> ErasedHandler>,
}

/// Binds `h` to event `event` of `comp`; the event's argument type.
pub fn bind_dyn(
    comp: &mut dyn Component,
    event: &str,
    h: &DynHandler,
) -> Result<&'static str, MethodError> {
    let Some(b) = comp.event_binding(event, h) else {
        return Err(if comp.has_prop(event) {
            MethodError::Failed(format!(
                "{}.{event}: its argument type has no reflection",
                comp.class_name()
            ))
        } else {
            MethodError::NoMethod(format!("{}.{event}", comp.class_name()))
        });
    };
    comp.bind_event(event, (b.factory)())
        .map_err(|e: PropError| MethodError::Failed(e.to_string()))?;
    Ok(b.args_type)
}

impl crate::event::MethodTable {
    /// Registers, under `name`, handlers made by `factory` (an
    /// [`EventBinding`]'s), so the `.rfm` loader binds them by name.
    pub fn register_erased(&mut self, name: &str, factory: Rc<dyn Fn() -> ErasedHandler>) {
        self.insert_erased(name, Box::new(move || factory()));
    }

    /// [`register_erased`](Self::register_erased) for one more argument
    /// type: the handlers already under `name` stay, and the `.rfm` loader
    /// binds the one whose type is the event's.
    pub fn register_erased_also(&mut self, name: &str, factory: Rc<dyn Fn() -> ErasedHandler>) {
        self.push_erased(name, Box::new(move || factory()));
    }
}

/// How the [`crate::reflect_methods!`] / [`crate::published!`] expansions
/// find a class's table and an event's argument reflection, falling back
/// to "none" for classes and argument types that have none (autoref
/// specialization on concrete types).
#[doc(hidden)]
pub mod probe {
    use std::cell::RefCell;
    use std::marker::PhantomData;
    use std::rc::Rc;

    use super::*;
    use crate::event::{Event, Handler, erase};
    use crate::ownerdraw::{PaintEvent, PaintHandler};

    pub struct Probe<T>(PhantomData<T>);
    impl<T> Probe<T> {
        #[allow(clippy::new_without_default)]
        pub fn new() -> Self {
            Probe(PhantomData)
        }
    }
    pub trait ViaTable {
        fn table(&self) -> Option<&'static ClassMethods>;
    }
    impl<T: HasMethods> ViaTable for Probe<T> {
        fn table(&self) -> Option<&'static ClassMethods> {
            Some(T::class_methods())
        }
    }
    pub trait ViaNone {
        fn table(&self) -> Option<&'static ClassMethods> {
            None
        }
    }
    impl<T> ViaNone for &Probe<T> {}

    pub struct EvProbe<'a, E>(pub &'a E);
    pub trait ViaEvent {
        fn binding(&self, h: &DynHandler) -> Option<EventBinding>;
    }
    impl<A: ArgsType> ViaEvent for EvProbe<'_, Event<A>> {
        fn binding(&self, h: &DynHandler) -> Option<EventBinding> {
            let f = h.event.clone();
            let handler: Handler<A> = Rc::new(RefCell::new(
                move |app: &mut App, s: &mut dyn Component, a: &mut A| f(app, s, a),
            ));
            Some(EventBinding {
                args_type: A::NAME,
                paint: false,
                factory: Rc::new(move || erase(handler.clone())),
            })
        }
    }
    impl<A: ArgsType> ViaEvent for EvProbe<'_, PaintEvent<A>> {
        fn binding(&self, h: &DynHandler) -> Option<EventBinding> {
            let f = h.paint.clone();
            let handler: PaintHandler<A> = Rc::new(RefCell::new(
                move |app: &App, s: &dyn Component, c: &mut dyn Canvas, a: &mut A| f(app, s, c, a),
            ));
            Some(EventBinding {
                args_type: A::NAME,
                paint: true,
                factory: Rc::new(move || Box::new(handler.clone()) as ErasedHandler),
            })
        }
    }
    pub trait ViaNoEvent {
        fn binding(&self, _h: &DynHandler) -> Option<EventBinding> {
            None
        }
    }
    impl<E> ViaNoEvent for &EvProbe<'_, E> {}
}

// ---------------------------------------------------------------------------
// Conversions for the macros
// ---------------------------------------------------------------------------

/// The parameter kinds a [`crate::reflect_methods!`] signature names
/// (`text: Str`), each with its Rust type.
#[doc(hidden)]
pub mod kind {
    use super::*;

    pub trait Kind {
        type T;
        const KIND: ArgKind;
        fn get(a: &Arg) -> Option<Self::T>;
    }
    macro_rules! kinds {
        ($($k:ident => $t:ty, $f:ident;)*) => {
            $(
                pub struct $k;
                impl Kind for $k {
                    type T = $t;
                    const KIND: ArgKind = ArgKind::$k;
                    fn get(a: &Arg) -> Option<$t> {
                        a.$f()
                    }
                }
            )*
        };
    }
    kinds! {
        Bool => bool, as_bool;
        Int => i64, as_int;
        Float => f64, as_float;
        Str => ::std::string::String, as_str;
        Color => crate::types::Color, as_color;
        Ref => Option<crate::component::ComponentId>, as_ref;
        List => Vec<::std::string::String>, as_list;
        Rect => crate::types::Rect, as_rect;
        Point => crate::types::Point, as_point;
    }

    /// Parameter `i` (named `name`) as kind `K`.  Out of line: one copy per
    /// kind, not one per parameter of every method (size matters here).
    #[inline(never)]
    pub fn param<K: Kind>(args: &[Arg], i: usize, name: &str) -> Result<K::T, MethodError> {
        args.get(i)
            .and_then(K::get)
            .ok_or_else(|| bad_param(name, K::KIND, args.get(i)))
    }

    #[cold]
    #[inline(never)]
    pub fn bad_param(name: &str, k: ArgKind, got: Option<&Arg>) -> MethodError {
        MethodError::BadArgs(format!(
            "'{name}' takes {}, not {}",
            k.name(),
            got.map_or("nothing", |a| a.kind().name())
        ))
    }

    /// The component a method was called on, as its class (one copy per
    /// class).
    #[inline(never)]
    pub fn this<T: Component>(c: &mut dyn Component) -> Result<&mut T, MethodError> {
        match c.downcast_mut::<T>() {
            Some(t) => Ok(t),
            None => Err(MethodError::NoComponent),
        }
    }
}

/// A method body's result as an [`Arg`].
pub trait IntoArg {
    fn into_arg(self) -> Arg;
}
macro_rules! into_arg {
    ($($t:ty => |$v:ident| $e:expr;)*) => { $( impl IntoArg for $t { fn into_arg(self) -> Arg { let $v = self; $e } } )* };
}
into_arg! {
    () => |_v| Arg::Nil;
    bool => |v| Arg::Bool(v);
    i32 => |v| Arg::Int(v as i64);
    i64 => |v| Arg::Int(v);
    u32 => |v| Arg::Int(v as i64);
    u64 => |v| Arg::Int(v as i64);
    usize => |v| Arg::Int(v as i64);
    f64 => |v| Arg::Float(v);
    String => |v| Arg::Str(v);
    &str => |v| Arg::Str(v.to_string());
    Color => |v| Arg::Color(v);
    ComponentId => |v| Arg::Ref(Some(v));
    Option<ComponentId> => |v| Arg::Ref(v);
    Vec<String> => |v| Arg::List(v);
    Rect => |v| Arg::Rect(v);
    Point => |v| Arg::Point(v);
    Arg => |v| v;
    // An index that may be absent (`-1`).
    Option<usize> => |v| Arg::Int(v.map_or(-1, |i| i as i64));
    Option<String> => |v| Arg::Str(v.unwrap_or_default());
    Option<&str> => |v| Arg::Str(v.unwrap_or_default().to_string());
}

/// A field's Rust value from an [`Arg`] (the setters of
/// [`crate::reflect_args!`]'s plain fields).
pub trait FromArg: Sized {
    fn from_arg(a: &Arg) -> Option<Self>;
}
macro_rules! from_arg {
    ($($t:ty => |$a:ident| $e:expr;)*) => { $( impl FromArg for $t { fn from_arg($a: &Arg) -> Option<$t> { $e } } )* };
}
from_arg! {
    bool => |a| a.as_bool();
    i32 => |a| a.as_int().and_then(|i| i32::try_from(i).ok());
    i64 => |a| a.as_int();
    u32 => |a| a.as_int().and_then(|i| u32::try_from(i).ok());
    u64 => |a| a.as_int().and_then(|i| u64::try_from(i).ok());
    usize => |a| a.as_int().and_then(|i| usize::try_from(i).ok());
    f64 => |a| a.as_float();
    String => |a| a.as_str();
    Color => |a| a.as_color();
    Rect => |a| a.as_rect();
    Point => |a| a.as_point();
    Option<ComponentId> => |a| a.as_ref();
    ComponentId => |a| a.as_ref().flatten();
    Option<usize> => |a| a.as_int().map(|i| usize::try_from(i).ok());
    Vec<String> => |a| a.as_list();
}

/// An enumeration as its ordinal (fields of event arguments).
pub fn ord_of<E: EnumValue>(e: E) -> Arg {
    Arg::Int(e.ord() as i64)
}
/// An enumeration from its ordinal.
pub fn enum_ord<E: EnumValue>(i: i64) -> Option<E> {
    E::from_ord(usize::try_from(i).ok()?)
}
/// An enumeration from its ordinal or its `.rfm` identifier.
pub fn enum_of<E: EnumValue>(a: &Arg) -> Option<E> {
    match a {
        Arg::Str(s) => E::from_ident(s),
        _ => a
            .as_int()
            .and_then(|i| E::from_ord(usize::try_from(i).ok()?)),
    }
}

#[doc(hidden)]
#[cold]
#[inline(never)]
pub fn bad_field(ty: &str, name: &str) -> MethodError {
    MethodError::NoMethod(format!("{ty}.{name}"))
}

#[doc(hidden)]
#[cold]
#[inline(never)]
pub fn bad_value(ty: &str, name: &str, v: &Arg) -> MethodError {
    MethodError::BadArgs(format!(
        "{ty}.{name} cannot take a {} ({})",
        v.kind().name(),
        v.to_text()
    ))
}

#[doc(hidden)]
#[cold]
#[inline(never)]
pub fn read_only(ty: &str, name: &str) -> MethodError {
    MethodError::Failed(format!("{ty}.{name} is read-only"))
}

/// Every argument type with reflection that the library's events use
/// (for binding generators; a program does not call it).
pub fn args_types() -> Vec<(&'static str, &'static [(&'static str, ArgKind)])> {
    args::all()
}

thread_local! {
    /// Argument types of component packages' events (see [`register_package_args`]).
    static PACKAGE_ARGS: std::cell::RefCell<Vec<(&'static str, &'static [(&'static str, ArgKind)])>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Makes a package's own event argument type known to binding generators
/// ([`package_args_types`]); a package calls this in its `register_classes`
/// for each argument type it gave a `reflect_args!`.
pub fn register_package_args<A: ArgsType>() {
    PACKAGE_ARGS.with(|t| {
        let mut t = t.borrow_mut();
        if !t.iter().any(|(n, _)| *n == A::NAME) {
            t.push((A::NAME, A::FIELDS));
        }
    });
}

/// The argument types the registered packages declared (name with fields).
pub fn package_args_types() -> Vec<(&'static str, &'static [(&'static str, ArgKind)])> {
    PACKAGE_ARGS.with(|t| t.borrow().clone())
}

/// Declares a class's method table: see the [module](crate::methods).
/// `static NAME = "Class" as Type = |c| conversion, base = BASE { .. }`
/// declares a shared table (a family of classes reached by a trait).
#[macro_export]
macro_rules! reflect_methods {
    (impl $ty:ty $(: $base:path)? { $($items:tt)* } $(app { $($aitems:tt)* })?) => {
        impl $crate::methods::HasMethods for $ty {
            fn class_methods() -> &'static $crate::methods::ClassMethods {
                static TABLE: $crate::methods::ClassMethods = $crate::reflect_methods!(@table stringify!($ty), $ty,
                    |__c| $crate::methods::kind::this::<$ty>(__c)?, [$($base)?], { $($items)* } { $($($aitems)*)? });
                &TABLE
            }
        }
    };
    (static $vis:vis $table:ident = $class:literal as $sty:ty = |$cc:ident| $conv:expr $(, base = $base:path)? ; { $($items:tt)* } $(app { $($aitems:tt)* })?) => {
        $vis static $table: $crate::methods::ClassMethods = $crate::reflect_methods!(@table $class, $sty, |$cc| $conv, [$($base)?], { $($items)* } { $($($aitems)*)? });
    };
    (@table $class:expr, $sty:ty, |$cc:ident| $conv:expr, [$($base:path)?], {
        $( $(#[$m:meta])* fn $name:ident ( $s:ident, $app:ident $(, $p:ident : $k:ident)* ) $(-> $rk:ident)? $body:block )*
    } {
        $( $(#[$am:meta])* fn $aname:ident ( $aapp:ident, $aid:ident $(, $ap:ident : $ak:ident)* ) $(-> $ark:ident)? $abody:block )*
    }) => {
        $crate::methods::ClassMethods {
            class: $class,
            methods: &[
                $( $crate::methods::MethodInfo {
                    name: stringify!($name),
                    params: &[$((stringify!($p), <$crate::methods::kind::$k as $crate::methods::kind::Kind>::KIND)),*],
                    ret: $crate::reflect_methods!(@ret $($rk)?),
                    call: $crate::methods::Invoke::Comp({
                        #[allow(unused_variables, unused_mut, unused_assignments, non_snake_case, clippy::unnecessary_cast, clippy::needless_question_mark)]
                        fn __call(__app: &mut $crate::app::App, $cc: &mut dyn $crate::component::Component, __a: &[$crate::methods::Arg]) -> $crate::methods::MethodResult {
                            let $s: &mut $sty = $conv;
                            let $app = __app;
                            let mut __i = 0usize;
                            $( let $p = $crate::methods::kind::param::<$crate::methods::kind::$k>(__a, __i, stringify!($p))?; __i += 1; )*
                            #[allow(unreachable_code)]
                            Ok($crate::methods::IntoArg::into_arg($body))
                        }
                        __call
                    }),
                }, )*
                $( $crate::methods::MethodInfo {
                    name: stringify!($aname),
                    params: &[$((stringify!($ap), <$crate::methods::kind::$ak as $crate::methods::kind::Kind>::KIND)),*],
                    ret: $crate::reflect_methods!(@ret $($ark)?),
                    call: $crate::methods::Invoke::App({
                        #[allow(unused_variables, unused_mut, unused_assignments, non_snake_case, clippy::unnecessary_cast)]
                        fn __call(__app: &mut $crate::app::App, __id: $crate::component::ComponentId, __a: &[$crate::methods::Arg]) -> $crate::methods::MethodResult {
                            let $aapp = __app;
                            let $aid = __id;
                            let mut __i = 0usize;
                            $( let $ap = $crate::methods::kind::param::<$crate::methods::kind::$ak>(__a, __i, stringify!($ap))?; __i += 1; )*
                            #[allow(unreachable_code)]
                            Ok($crate::methods::IntoArg::into_arg($abody))
                        }
                        __call
                    }),
                }, )*
            ],
            base: $crate::reflect_methods!(@base $($base)?),
        }
    };
    (@ret) => { $crate::methods::ArgKind::Nil };
    (@ret $k:ident) => { <$crate::methods::kind::$k as $crate::methods::kind::Kind>::KIND };
    (@base) => { ::std::option::Option::None };
    (@base $b:path) => { ::std::option::Option::Some(&$b) };
}

/// Declares the reflection of event argument types: see the
/// [module](crate::methods).  A field is `name: Kind (field)` (read and
/// written directly), `name: Kind { get(a) expr; }` (read-only) or
/// `name: Kind { get(a) expr; set(a, v) stmt; }` (`v` of the kind's type).
#[macro_export]
macro_rules! reflect_args {
    ($( $tn:literal => $ty:ty { $( $f:ident : $k:ident $body:tt $(;)? )* } )*) => {
        $(
            impl $crate::methods::ArgsType for $ty {
                const NAME: &'static str = $tn;
                const FIELDS: &'static [(&'static str, $crate::methods::ArgKind)] =
                    &[$((stringify!($f), <$crate::methods::kind::$k as $crate::methods::kind::Kind>::KIND)),*];
            }
            impl $crate::methods::ArgsReflect for $ty {
                fn type_name(&self) -> &'static str {
                    $tn
                }
                fn fields(&self) -> &'static [(&'static str, $crate::methods::ArgKind)] {
                    <$ty as $crate::methods::ArgsType>::FIELDS
                }
                // The name is looked up once in a static table (one shared,
                // out-of-line search) and dispatched on its index, as
                // `published!` does: size matters here.
                #[allow(unused_variables, unused_mut, unused_assignments)]
                fn get_field(&self, name: &str) -> ::std::option::Option<$crate::methods::Arg> {
                    const __N: &[&str] = &[$(stringify!($f)),*];
                    let __i = $crate::reflect::conv::find(__N, name);
                    let mut __k = 0usize;
                    $( if __i == __k {
                        return ::std::option::Option::Some($crate::reflect_args!(@get self, $body));
                    } __k += 1; )*
                    ::std::option::Option::None
                }
                #[allow(unused_variables, unused_mut, unused_assignments, unreachable_code)]
                fn set_field(&mut self, name: &str, v: &$crate::methods::Arg) -> ::std::result::Result<(), $crate::methods::MethodError> {
                    const __N: &[&str] = &[$(stringify!($f)),*];
                    let __i = $crate::reflect::conv::find(__N, name);
                    let mut __k = 0usize;
                    $( if __i == __k {
                        return $crate::reflect_args!(@set self, v, $tn, stringify!($f), $k, $body);
                    } __k += 1; )*
                    Err($crate::methods::bad_field($tn, name))
                }
            }
        )*
    };
    (@get $s:ident, ($fld:ident)) => { $crate::methods::IntoArg::into_arg(::std::clone::Clone::clone(&$s.$fld)) };
    (@get $s:ident, { get($g:ident) $get:expr; $(set($ss:ident, $v:ident) $set:expr;)? }) => {{ let $g = &*$s; $crate::methods::IntoArg::into_arg($get) }};
    (@set $s:ident, $val:ident, $tn:literal, $n:expr, $k:ident, ($fld:ident)) => {
        match $crate::methods::FromArg::from_arg($val) {
            ::std::option::Option::Some(x) => { $s.$fld = x; Ok(()) }
            ::std::option::Option::None => Err($crate::methods::bad_value($tn, $n, $val)),
        }
    };
    (@set $s:ident, $val:ident, $tn:literal, $n:expr, $k:ident, { get($g:ident) $get:expr; }) => {
        Err($crate::methods::read_only($tn, $n))
    };
    (@set $s:ident, $val:ident, $tn:literal, $n:expr, $k:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {
        match <$crate::methods::kind::$k as $crate::methods::kind::Kind>::get($val) {
            ::std::option::Option::Some($v) => { let $ss = &mut *$s; $set; Ok(()) }
            ::std::option::Option::None => Err($crate::methods::bad_value($tn, $n, $val)),
        }
    };
}

/// The `Reflect::event_binding` of a [`crate::published!`] class.
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_event_binding {
    ([$($base:ident).*] [$($ext:ident)?] $( $name:ident : $kind:ident $body:tt ; )*) => {
        #[allow(unused_variables, unreachable_code)]
        fn event_binding(&self, name: &str, h: &$crate::methods::DynHandler) -> ::std::option::Option<$crate::methods::EventBinding> {
            #[allow(unused_imports)]
            use $crate::methods::probe::{ViaEvent as _, ViaNoEvent as _};
            const __N: &[&str] = &[$(stringify!($name)),*];
            let __i = $crate::reflect::conv::find(__N, name);
            $( $crate::__ccl_event_binding!(@arm $kind, self, __i, __N, $name, h, $body); )*
            $( if let ::std::option::Option::Some(b) = self.$ext.__event_binding(name, h) { return ::std::option::Option::Some(b); } )?
            $crate::__ccl_event_binding!(@base self, name, h, $($base).*)
        }
    };
    (@arm Event, $s:ident, $i:ident, $n:ident, $name:ident, $h:ident, ($f:ident $(, $set:ident)?)) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return (&$crate::methods::probe::EvProbe(&$s.$f)).binding($h);
        }
    };
    (@arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $h:ident, $body:tt) => {};
    (@base $s:ident, $name:ident, $h:ident, ) => { ::std::option::Option::None };
    (@base $s:ident, $name:ident, $h:ident, $($base:ident).+) => {
        $crate::reflect::Reflect::event_binding(&$s.$($base).+, $name, $h)
    };
}

/// `ComponentAccess::method_table` of an [`crate::impl_component!`] class.
#[doc(hidden)]
#[macro_export]
macro_rules! __ccl_method_table {
    ($ty:ty) => {
        fn method_table(&self) -> ::std::option::Option<&'static $crate::methods::ClassMethods> {
            #[allow(unused_imports)]
            use $crate::methods::probe::{ViaNone as _, ViaTable as _};
            (&$crate::methods::probe::Probe::<$ty>::new()).table()
        }
    };
}
