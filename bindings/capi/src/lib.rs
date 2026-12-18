//! ccl-capi: a C ABI over CCL.
//!
//! Design rules:
//! * Everything goes through an opaque `CclApp*` (a context that owns the
//!   `App`).  Components are `uint64_t` generational ids (`CCL_NONE` is
//!   none); a stale id fails cleanly instead of dangling.
//! * Properties are read and written by path (`Font.Style`,
//!   `Panels[1].Text`) through CCL's reflection, as string, int or bool.
//! * Events are bound to C callbacks (`fn(app, sender, args, user)`), by
//!   component + event name or, as the designer writes them, by the method
//!   name in the `.rfm` (`OnClick = Button1Click`).  Any event: its
//!   arguments are read and written by field name (`ccl_args_get`,
//!   `ccl_args_set`, CCL's `reflect-methods` argument reflection), and a
//!   paint-time event's handler draws through `ccl_canvas_call`.
//! * Component methods are called by name with an array of `CclValue`s
//!   (`ccl_call(app, id, "Add", argv, argc, &out)`); a class's method
//!   table is linked only into programs that register the class.
//! * Every entry point catches panics (`CCL_E_PANIC`, message in
//!   `ccl_last_error`), checks it runs on the thread that made the app
//!   (`CCL_E_THREAD`), and returns an `int32_t` status (0 = ok).
//! * Strings in are UTF-8, NUL-terminated.  Strings out point into a
//!   buffer of the app's, valid until the next call on that app.
//! * Inside a callback the same `CclApp*` works: the context points at the
//!   `&mut App` the handler was given, and the sender (taken out of the
//!   registry while its event runs) is reachable by its id.

#![allow(clippy::missing_safety_doc)]
// The C names (`ccl_register_MdFab`) are what the C API is; as Rust items (feature `static-link`) they would warn.
#![cfg_attr(feature = "static-link", allow(non_snake_case))]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use ccl_core::App;
use ccl_core::component::{Component, ComponentId};
use ccl_core::event::method_key;
use ccl_core::graphics::Canvas;
use ccl_core::methods::{Arg, ArgsReflect, DynHandler, MethodError, PaintCanvas};
use ccl_core::reflect::{PropError, PropKind, Reflect, Value, resolve_path};
use ccl_core::types::{Color, EnumSet, EnumValue, MsgDlgBtn, MsgDlgType, Point, Rect};

// ---------------------------------------------------------------------------
// Status codes (keep in sync with include/ccl.h)
// ---------------------------------------------------------------------------

pub const CCL_OK: i32 = 0;
pub const CCL_E_ARG: i32 = -1;
pub const CCL_E_NO_COMPONENT: i32 = -2;
pub const CCL_E_NO_PROPERTY: i32 = -3;
pub const CCL_E_TYPE: i32 = -4;
pub const CCL_E_INVALID: i32 = -5;
pub const CCL_E_LOAD: i32 = -6;
pub const CCL_E_THREAD: i32 = -7;
pub const CCL_E_PANIC: i32 = -8;
pub const CCL_E_UNSUPPORTED: i32 = -9;
pub const CCL_E_NO_CLASS: i32 = -10;
pub const CCL_E_STATE: i32 = -11;

/// The version of this C ABI: bumped on any incompatible change (a changed
/// signature, a changed `CclValue` layout, a removed function).  A program
/// checks `ccl_abi_version() == CCL_ABI_VERSION` once at start-up.
pub const CCL_ABI_VERSION: u32 = 1;

// The layout of the value every call passes: a change must bump the version.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<CclValue>() == 48);

/// The ABI version of the library that is loaded.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub extern "C" fn ccl_abi_version() -> u32 {
    CCL_ABI_VERSION
}

/// The library's version (`"0.1.0"`); static, never freed.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub extern "C" fn ccl_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

pub const CCL_NONE: u64 = u64::MAX;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: impl Into<String>) {
    let s = msg.into().replace('\0', " ");
    LAST_ERROR.with(|e| *e.borrow_mut() = CString::new(s).unwrap_or_default());
}

/// Runs `f`, turning panics into `CCL_E_PANIC` (`default` for non-status
/// results).
fn guard<R>(default: R, f: impl FnOnce() -> R) -> R {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            set_error(format!("panic: {msg}"));
            default
        }
    }
}

fn prop_err(e: PropError) -> i32 {
    let code = match &e {
        PropError::NoSuchProperty(_) => CCL_E_NO_PROPERTY,
        PropError::TypeMismatch { .. } => CCL_E_TYPE,
        PropError::ReadOnly(_) | PropError::Invalid(_) => CCL_E_INVALID,
    };
    set_error(e.to_string());
    code
}

unsafe fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        set_error("a string argument is NULL");
        return None;
    }
    match unsafe { CStr::from_ptr(p) }.to_str() {
        Ok(s) => Some(s),
        Err(e) => {
            set_error(format!("a string argument is not UTF-8: {e}"));
            None
        }
    }
}

// ---------------------------------------------------------------------------
// The context
// ---------------------------------------------------------------------------

/// The C side's callback: `sender` is the component that fired the event,
/// `args` its arguments (`NULL`-safe accessors), `user` what was bound.
pub type CclEventFn = Option<
    unsafe extern "C" fn(app: *mut CclApp, sender: u64, args: *mut CclArgs, user: *mut c_void),
>;
/// Frees `user` when the binding goes away (may be NULL).
pub type CclFreeFn = Option<unsafe extern "C" fn(user: *mut c_void)>;
/// A job run on the UI thread (`ccl_sender_queue`).
pub type CclJobFn = Option<unsafe extern "C" fn(app: *mut CclApp, user: *mut c_void)>;

struct Callback {
    f: unsafe extern "C" fn(*mut CclApp, u64, *mut CclArgs, *mut c_void),
    user: *mut c_void,
    /// Set once the binding succeeded: on error `user` stays the caller's.
    free: Cell<CclFreeFn>,
}

impl Drop for Callback {
    fn drop(&mut self) {
        if let Some(free) = self.free.get() {
            unsafe { free(self.user) }
        }
    }
}

/// Opaque to C.  Holds no `App` by value: the app lives behind `owned`
/// and `cur` points at the `&mut App` in use (the outer one, or the one a
/// handler was given), so a callback re-entering the API does not alias
/// a live `&mut`.
pub struct CclApp {
    owned: *mut App,
    cur: Cell<*mut App>,
    /// Senders of the events now running, innermost last.
    senders: RefCell<Vec<(ComponentId, *mut dyn Component)>>,
    /// Methods registered by name, bound when a form loads.
    methods: RefCell<HashMap<String, Rc<Callback>>>,
    out: RefCell<CString>,
    /// The strings of the last `ccl_call` result.
    vals: RefCell<Vec<CString>>,
    /// Paint-time events running: the app is shared, so the calls that
    /// change something fail (`CCL_E_STATE`).
    painting: Cell<u32>,
    /// C callbacks running (events, queued jobs, progress reports, `done`):
    /// the app is in use below them, so `ccl_app_free` fails.
    depth: Cell<u32>,
    warnings: RefCell<CString>,
    /// The texts of the frames registered as classes (`ccl_register_frame`):
    /// the methods they name are bound when a form holding one loads.
    frames: RefCell<Vec<(String, String)>>,
    thread: std::thread::ThreadId,
}

impl CclApp {
    /// The app in use, mutably.  The handle is shared with C, so this is
    /// interior mutability through a raw pointer rather than `&mut self`;
    /// what keeps it from aliasing:
    /// * every exported function checks it runs on the app's thread, and
    ///   takes the borrow for that one call only (none is stored);
    /// * a callback into C re-points `cur` (`enter`) at the `&mut App`
    ///   ccl handed to that event, so a re-entrant call reborrows the
    ///   innermost app instead of the outer one, which is not used again
    ///   until the callback returns and `Enter` restores it.
    #[allow(clippy::mut_from_ref)]
    fn app(&self) -> &mut App {
        // SAFETY: see above: `cur` is the innermost live app on this thread
        // and no other borrow of it is in use during the call.
        unsafe { &mut *self.cur.get() }
    }

    /// The app in use, for reading (also during a paint-time event, when
    /// it is shared).
    fn app_ref(&self) -> &App {
        // SAFETY: as `app`; only shared access.
        unsafe { &*self.cur.get() }
    }

    /// Enters a C callback run with `app`: restores the context when the
    /// callback returns or unwinds.
    fn enter(&self, app: *mut App) -> Enter<'_> {
        self.depth.set(self.depth.get() + 1);
        Enter {
            c: self,
            prev: self.cur.replace(app),
            sender: false,
            paint: false,
        }
    }

    fn put_out(&self, s: &str) -> *const c_char {
        *self.out.borrow_mut() = CString::new(s.replace('\0', " ")).unwrap_or_default();
        self.out.borrow().as_ptr()
    }

    /// Runs `f` on component `id`: from the registry, or the sender of a
    /// running event (taken out of the registry meanwhile).
    fn with_comp<R>(
        &self,
        id: u64,
        f: impl FnOnce(&mut App, &mut dyn Component) -> R,
    ) -> Result<R, i32> {
        let id = ComponentId::from_bits(id);
        let sender = self
            .senders
            .borrow()
            .iter()
            .rev()
            .find(|(sid, _)| *sid == id)
            .map(|(_, p)| *p);
        let app = self.app();
        if let Some(p) = sender {
            // SAFETY: the sender outlives its event, during which this runs.
            return Ok(f(app, unsafe { &mut *p }));
        }
        let app2: *mut App = app;
        match app.get_dyn_mut(id) {
            // SAFETY: `f` gets the app and the component; the component is
            // boxed in the registry and `f` must not destroy it (the
            // functions here only read and write properties).
            Some(c) => Ok(f(unsafe { &mut *app2 }, c)),
            None => {
                set_error(format!("no component {}", app.debug_name(id)));
                Err(CCL_E_NO_COMPONENT)
            }
        }
    }

    /// Reads component `id` (as `with_comp`, shared: allowed while
    /// painting, and the app may be read alongside the component).
    fn with_comp_ref<R>(
        &self,
        id: u64,
        f: impl FnOnce(&App, &dyn Component) -> R,
    ) -> Result<R, i32> {
        let id = ComponentId::from_bits(id);
        let sender = self
            .senders
            .borrow()
            .iter()
            .rev()
            .find(|(sid, _)| *sid == id)
            .map(|(_, p)| *p);
        let app = self.app_ref();
        if let Some(p) = sender {
            // SAFETY: the sender outlives its event, during which this runs.
            return Ok(f(app, unsafe { &*p }));
        }
        match app.get_dyn(id) {
            Some(c) => Ok(f(app, c)),
            None => {
                set_error(format!("no component {}", app.debug_name(id)));
                Err(CCL_E_NO_COMPONENT)
            }
        }
    }
}

/// A C callback's hold on the context (`CclApp::enter`): undoes what the
/// callback's trampoline set up, also when CCL code under it panics.
struct Enter<'a> {
    c: &'a CclApp,
    prev: *mut App,
    /// A sender was pushed.
    sender: bool,
    /// `painting` was raised.
    paint: bool,
}

impl Drop for Enter<'_> {
    fn drop(&mut self) {
        if self.sender {
            self.c.senders.borrow_mut().pop();
        }
        if self.paint {
            self.c.painting.set(self.c.painting.get() - 1);
        }
        self.c.cur.set(self.prev);
        self.c.depth.set(self.c.depth.get() - 1);
    }
}

unsafe fn ctx<'a>(app: *mut CclApp) -> Result<&'a CclApp, i32> {
    if app.is_null() {
        set_error("app is NULL");
        return Err(CCL_E_ARG);
    }
    let c = unsafe { &*app };
    if std::thread::current().id() != c.thread {
        set_error(
            "CCL is called from a thread other than the one that made the app (use ccl_sender_queue)",
        );
        return Err(CCL_E_THREAD);
    }
    Ok(c)
}

/// Fails while a paint-time event runs (the app is shared then).
fn not_painting(c: &CclApp) -> Result<(), i32> {
    if c.painting.get() > 0 {
        set_error("inside a paint-time event only reads and canvas calls are allowed");
        return Err(CCL_E_STATE);
    }
    Ok(())
}

/// The common prologue: panics and errors become a status code.
fn call(app: *mut CclApp, f: impl FnOnce(&CclApp) -> Result<i32, i32>) -> i32 {
    guard(CCL_E_PANIC, || match unsafe { ctx(app) } {
        Ok(c) => f(c).unwrap_or_else(|e| e),
        Err(e) => e,
    })
}

// ---------------------------------------------------------------------------
// Values and event arguments
// ---------------------------------------------------------------------------

// Value kinds (`CclValue.kind`); the same numbers as `ccl_core::methods::ArgKind`.
pub const CCL_V_NIL: i32 = 0;
pub const CCL_V_BOOL: i32 = 1;
pub const CCL_V_INT: i32 = 2;
pub const CCL_V_FLOAT: i32 = 3;
pub const CCL_V_STR: i32 = 4;
pub const CCL_V_COLOR: i32 = 5;
pub const CCL_V_REF: i32 = 6;
pub const CCL_V_LIST: i32 = 7;
pub const CCL_V_RECT: i32 = 8;
pub const CCL_V_POINT: i32 = 9;

/// A method argument or result, or an event argument field.  `b`: Bool;
/// `i`: Int, a Ref's id (`CCL_NONE`: nil), a Color's `0xRRGGBB`; `f`:
/// Float; `s`: Str, a List's lines joined by `\n`, a Color's `.rfm` name
/// (in: when not NULL it wins over `i`); `r`: Rect (left, top, right,
/// bottom) or Point (x, y).  Strings out live until the next call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CclValue {
    pub kind: i32,
    pub b: i32,
    pub i: i64,
    pub f: f64,
    pub s: *const c_char,
    pub r: [i32; 4],
}

impl CclValue {
    fn nil() -> CclValue {
        CclValue {
            kind: CCL_V_NIL,
            b: 0,
            i: 0,
            f: 0.0,
            s: std::ptr::null(),
            r: [0; 4],
        }
    }
}

unsafe fn value_in(v: &CclValue) -> Result<Arg, i32> {
    let s = || unsafe { cstr(v.s) }.map(str::to_string);
    Ok(match v.kind {
        CCL_V_NIL => Arg::Nil,
        CCL_V_BOOL => Arg::Bool(v.b != 0),
        CCL_V_INT => Arg::Int(v.i),
        CCL_V_FLOAT => Arg::Float(v.f),
        CCL_V_STR => Arg::Str(s().unwrap_or_default()),
        CCL_V_COLOR => match s() {
            Some(t) => Arg::Color(Color::from_rfm(&t).ok_or_else(|| {
                set_error(format!("'{t}' is not a color"));
                CCL_E_TYPE
            })?),
            None => Arg::Int(v.i).as_color().map(Arg::Color).unwrap_or(Arg::Nil),
        },
        CCL_V_REF => Arg::Ref(if v.i as u64 == CCL_NONE {
            None
        } else {
            Some(ComponentId::from_bits(v.i as u64))
        }),
        CCL_V_LIST => Arg::List(
            s().map(|t| {
                if t.is_empty() {
                    Vec::new()
                } else {
                    t.split('\n').map(str::to_string).collect()
                }
            })
            .unwrap_or_default(),
        ),
        CCL_V_RECT => Arg::Rect(Rect::new(v.r[0], v.r[1], v.r[2], v.r[3])),
        CCL_V_POINT => Arg::Point(Point::new(v.r[0], v.r[1])),
        k => {
            set_error(format!("unknown value kind {k}"));
            return Err(CCL_E_ARG);
        }
    })
}

/// `a` as a C value; its string (if any) is kept in `keep`.
fn value_out(a: &Arg, keep: &mut Vec<CString>) -> CclValue {
    let mut v = CclValue::nil();
    let mut text = |t: String| {
        keep.push(CString::new(t.replace('\0', " ")).unwrap_or_default());
        keep.last().unwrap().as_ptr()
    };
    match a {
        Arg::Nil => {}
        Arg::Bool(b) => {
            v.kind = CCL_V_BOOL;
            v.b = *b as i32;
            v.i = *b as i64;
        }
        Arg::Int(i) => {
            v.kind = CCL_V_INT;
            v.i = *i;
            v.f = *i as f64;
        }
        Arg::Float(f) => {
            v.kind = CCL_V_FLOAT;
            v.f = *f;
            v.i = *f as i64;
        }
        Arg::Str(s) => {
            v.kind = CCL_V_STR;
            v.s = text(s.clone());
        }
        Arg::Color(c) => {
            v.kind = CCL_V_COLOR;
            let (r, g, b) = c.to_rgb_default();
            v.i = ((r as i64) << 16) | ((g as i64) << 8) | b as i64;
            v.s = text(c.to_rfm());
        }
        Arg::Ref(r) => {
            v.kind = CCL_V_REF;
            v.i = r.map_or(CCL_NONE, |id| id.to_bits()) as i64;
        }
        Arg::List(l) => {
            v.kind = CCL_V_LIST;
            v.i = l.len() as i64;
            v.s = text(l.join("\n"));
        }
        Arg::Rect(r) => {
            v.kind = CCL_V_RECT;
            v.r = [r.left, r.top, r.right, r.bottom];
        }
        Arg::Point(p) => {
            v.kind = CCL_V_POINT;
            v.r = [p.x, p.y, 0, 0];
        }
    }
    v
}

unsafe fn values_in(argv: *const CclValue, argc: i32) -> Result<Vec<Arg>, i32> {
    if argc <= 0 {
        return Ok(Vec::new());
    }
    if argv.is_null() {
        set_error("argv is NULL");
        return Err(CCL_E_ARG);
    }
    unsafe { std::slice::from_raw_parts(argv, argc as usize) }
        .iter()
        .map(|v| unsafe { value_in(v) })
        .collect()
}

fn method_err(e: MethodError) -> i32 {
    let code = match &e {
        MethodError::NoMethod(_) => CCL_E_NO_PROPERTY,
        MethodError::BadArgs(_) => CCL_E_TYPE,
        MethodError::NoComponent => CCL_E_NO_COMPONENT,
        MethodError::Failed(_) => CCL_E_INVALID,
    };
    set_error(e.to_string());
    code
}

// The kinds of the event argument types the first C ABI knew (ccl_args_kind);
// every other type is CCL_ARGS_OTHER: ask ccl_args_type.
pub const CCL_ARGS_NONE: i32 = 0;
pub const CCL_ARGS_MOUSE: i32 = 1;
pub const CCL_ARGS_MOUSE_MOVE: i32 = 2;
pub const CCL_ARGS_MOUSE_WHEEL: i32 = 3;
pub const CCL_ARGS_KEY: i32 = 4;
pub const CCL_ARGS_KEY_PRESS: i32 = 5;
pub const CCL_ARGS_CLOSE_QUERY: i32 = 6;
pub const CCL_ARGS_CLOSE: i32 = 7;
pub const CCL_ARGS_STRING: i32 = 8;
pub const CCL_ARGS_OTHER: i32 = 9;

fn legacy_kind(ty: &str) -> i32 {
    match ty {
        "()" => CCL_ARGS_NONE,
        "MouseArgs" => CCL_ARGS_MOUSE,
        "MouseMoveArgs" => CCL_ARGS_MOUSE_MOVE,
        "MouseWheelArgs" => CCL_ARGS_MOUSE_WHEEL,
        "KeyArgs" => CCL_ARGS_KEY,
        "KeyPressArgs" => CCL_ARGS_KEY_PRESS,
        "CloseQueryArgs" => CCL_ARGS_CLOSE_QUERY,
        "CloseArgs" => CCL_ARGS_CLOSE,
        "String" => CCL_ARGS_STRING,
        _ => CCL_ARGS_OTHER,
    }
}

/// The arguments of a running event: any argument type, read and written
/// by field name (`ccl_args_*`), and during a paint-time event the canvas
/// (`ccl_canvas_call`).  Opaque to C.
pub struct CclArgs {
    args: *mut dyn ArgsReflect,
    canvas: *mut PaintCanvas<'static>,
}

fn with_args<R>(a: *mut CclArgs, f: impl FnOnce(&mut dyn ArgsReflect) -> R) -> Option<R> {
    if a.is_null() {
        set_error("args is NULL");
        return None;
    }
    // SAFETY: a `CclArgs` lives for its callback, where this runs.
    Some(f(unsafe { &mut *(*a).args }))
}

/// The handler CCL runs for a C callback, for any argument type: publishes
/// the app and sender to the context for the call's duration.
fn dyn_handler(ctx: *const CclApp, cb: Rc<Callback>) -> DynHandler {
    let cb2 = cb.clone();
    DynHandler {
        event: Rc::new(
            move |app: &mut App, sender: &mut dyn Component, args: &mut dyn ArgsReflect| {
                // SAFETY: the context outlives the app and so its handlers.
                let c = unsafe { &*ctx };
                let mut g = c.enter(app as *mut App);
                let sid = sender.id();
                // The sender and arguments live only for this call (transmuted
                // to drop the borrows' lifetimes from the trait objects).
                let sp: *mut (dyn Component + '_) = sender;
                let sp: *mut (dyn Component + 'static) = unsafe { std::mem::transmute(sp) };
                c.senders.borrow_mut().push((sid, sp));
                g.sender = true;
                let ap: *mut (dyn ArgsReflect + '_) = args;
                let mut cargs = CclArgs {
                    args: unsafe {
                        std::mem::transmute::<*mut (dyn ArgsReflect + '_), *mut dyn ArgsReflect>(ap)
                    },
                    canvas: std::ptr::null_mut(),
                };
                // A C callback cannot unwind; a panic in CCL code it calls is
                // caught at that entry point.
                unsafe { (cb.f)(ctx as *mut CclApp, sid.to_bits(), &mut cargs, cb.user) };
            },
        ),
        paint: Rc::new(
            move |app: &App,
                  sender: &dyn Component,
                  canvas: &mut dyn Canvas,
                  args: &mut dyn ArgsReflect| {
                let c = unsafe { &*ctx };
                // Painting: the app is shared; the C side may read and draw only
                // (`painting` makes the mutating calls fail, the reads go
                // through `app_ref` / `with_comp_ref`).
                let mut g = c.enter(app as *const App as *mut App);
                c.painting.set(c.painting.get() + 1);
                g.paint = true;
                let sid = sender.id();
                let sp: *const (dyn Component + '_) = sender;
                let sp: *mut (dyn Component + 'static) = unsafe { std::mem::transmute(sp) };
                c.senders.borrow_mut().push((sid, sp));
                g.sender = true;
                let font = app.effective_font(sid);
                let mut pc = PaintCanvas::new(app, canvas, font);
                let ap: *mut (dyn ArgsReflect + '_) = args;
                let mut cargs = CclArgs {
                    args: unsafe {
                        std::mem::transmute::<*mut (dyn ArgsReflect + '_), *mut dyn ArgsReflect>(ap)
                    },
                    canvas: (&mut pc as *mut PaintCanvas<'_>).cast(),
                };
                unsafe { (cb2.f)(ctx as *mut CclApp, sid.to_bits(), &mut cargs, cb2.user) };
            },
        ),
    }
}

/// Binds `cb` to event `event` of `comp`, whatever its argument type.
/// Returns the kind bound (`CCL_ARGS_*`).
fn bind(
    ctx: *const CclApp,
    comp: &mut dyn Component,
    event: &str,
    cb: Rc<Callback>,
) -> Result<i32, i32> {
    let dh = dyn_handler(ctx, cb);
    let Some(b) = comp.event_binding(event, &dh) else {
        return Err(if comp.has_prop(event) {
            set_error(format!(
                "{}.{event}: its argument type has no reflection",
                comp.class_name()
            ));
            CCL_E_UNSUPPORTED
        } else {
            set_error(format!("{} has no event '{event}'", comp.class_name()));
            CCL_E_NO_PROPERTY
        });
    };
    comp.bind_event(event, (b.factory)()).map_err(prop_err)?;
    Ok(legacy_kind(b.args_type))
}

/// Whether `k` names an event (`OnClick`): not a nested path, and not a
/// string list item (`'Имя=x'`; compared as bytes, so any text is safe).
fn is_event_key(k: &str) -> bool {
    k.len() > 2 && k.as_bytes()[..2].eq_ignore_ascii_case(b"on") && !k.contains('.')
}

/// `(class, event, method)` for each `OnX = Method` line of an `.rfm`.
fn rfm_events(text: &str) -> Vec<(String, String, String)> {
    // Objects push their class; collection items (`item` .. `end`) push ""
    // so their `end` does not close the object holding the collection (an
    // item's own events are not the object's).
    let mut stack: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if let Some(rest) = ["object ", "inherited ", "inline "]
            .iter()
            .find_map(|k| lower.starts_with(k).then(|| &t[k.len()..]))
        {
            let class = rest
                .split_once(':')
                .map(|(_, c)| c.trim())
                .unwrap_or(rest)
                .split_whitespace()
                .next()
                .unwrap_or("");
            stack.push(class.to_string());
        } else if lower == "item" {
            stack.push(String::new());
        } else if lower == "end"
            || lower
                .strip_prefix("end")
                .is_some_and(|r| r.trim_start().starts_with('>'))
        {
            // `end`, or the last item's `end>` (Delphi's form).
            stack.pop();
        } else if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if is_event_key(k)
                && v.chars().all(|c| c.is_alphanumeric() || c == '_')
                && !v.is_empty()
                && let Some(class) = stack.last().filter(|c| !c.is_empty())
            {
                out.push((class.clone(), k.to_string(), v.to_string()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The app
// ---------------------------------------------------------------------------

pub const CCL_APP_FULL: u32 = 1;

/// Makes an app, always lean: `flags` is ignored (call `ccl_register_all`
/// for every class, else register what the forms use).  `widgetset`: NULL or "" for the
/// platform's (Win32; GTK elsewhere), or "gtk", "win32", "text", "nogui".
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_app_new(flags: u32, widgetset: *const c_char) -> *mut CclApp {
    guard(std::ptr::null_mut(), || {
        #[allow(non_snake_case, dead_code)]
        fn Err_(m: String) -> ! {
            panic!("{m}")
        }
        // NULL is documented (the platform's widgetset): it must not touch the last error.
        let ws_name = if widgetset.is_null() {
            String::new()
        } else {
            unsafe { cstr(widgetset) }
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        // A program that asks for "skia" runs on the in-memory screen when `CCL_WIDGETSET=skia-headless` says so
        // (tests and screenshots of programs that name their widgetset in code).
        let ws_name = if ws_name == "skia"
            && std::env::var("CCL_WIDGETSET").is_ok_and(|v| v.eq_ignore_ascii_case("skia-headless"))
        {
            "skia-headless".to_string()
        } else {
            ws_name
        };
        #[allow(unused_mut)]
        let mut unknown_ws: Option<String> = None;
        let ws: Box<dyn ccl_core::widgetset::Widgetset> = match ws_name.as_str() {
            "nogui" => Box::new(ccl_core::widgetset::NoGui::new()),
            "text" => Box::new(ccl_core::widgetsets::text::TextWidgetset::new()),
            // The terminal widgetset (feature `tui`); the text one when this is not a terminal.
            #[cfg(feature = "tui")]
            "tui" => match ccl_core::widgetsets::tui::TuiWidgetset::new() {
                Ok(ws) => Box::new(ws),
                Err(e) => {
                    eprintln!("Terminal widgetset: {e}; using the text widgetset");
                    Box::new(ccl_core::widgetsets::text::TextWidgetset::new())
                }
            },
            // Made directly: a library must not set the process environment
            // (`CCL_WIDGETSET`), the host may have threads reading it.
            #[cfg(windows)]
            "win32" => Box::new(ccl_core::widgetsets::win32::Win32Widgetset::new()),
            #[cfg(not(any(windows, target_os = "android")))]
            "gtk" => match ccl_core::widgetsets::gtk::GtkWidgetset::new() {
                Ok(ws) => Box::new(ws),
                Err(e) => {
                    eprintln!("GTK: {e}");
                    Box::new(ccl_core::widgetsets::text::TextWidgetset::new())
                }
            },
            // The Skia widgetset (feature `skia`).  On Android it is the only one: the activity
            // glue's `AndroidApp` (see `android_glue`) is what it draws on.
            #[cfg(all(feature = "skia", target_os = "android"))]
            _ => match android_glue::app().map(ccl_core::widgetsets::skia::SkiaWidgetset::new) {
                Some(Ok(ws)) => Box::new(ws),
                Some(Err(e)) => return Err_(format!("Skia: {e}")),
                None => {
                    return Err_(
                        "Skia: this library is not running as the activity (no android_main)"
                            .into(),
                    );
                }
            },
            // A headless Skia widgetset driven by a script (`CCL_SKIA_SCRIPT`: lines separated by `;`:
            // `shot FILE.png`, `wait MS`, `tap X Y`, `click NAME`, `type TEXT`, `key KEY`, `resize W H`, `quit`),
            // on a screen of `CCL_SKIA_SIZE` (`WIDTHxHEIGHT[@SCALE]`, default 720x1280@2).  For tests and screenshots.
            #[cfg(all(feature = "skia", not(target_os = "android")))]
            "skia-headless" => {
                let (w, h, sc) = skia_headless_size(std::env::var("CCL_SKIA_SIZE").ok().as_deref());
                let script: Vec<String> = std::env::var("CCL_SKIA_SCRIPT")
                    .unwrap_or_default()
                    .split(';')
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                Box::new(ccl_core::widgetsets::skia::SkiaWidgetset::scripted(
                    w, h, sc, script,
                ))
            }
            #[cfg(all(feature = "skia", not(target_os = "android")))]
            "skia" => match ccl_core::widgetsets::skia::SkiaWidgetset::new() {
                Ok(ws) => Box::new(ws),
                Err(e) => {
                    eprintln!("Skia: {e}");
                    ccl_core::widgetsets::default_widgetset(Vec::new())
                }
            },
            // "", or one this build does not have: the platform's.
            #[cfg(not(all(feature = "skia", target_os = "android")))]
            _ => {
                if !ws_name.is_empty() {
                    let m = format!(
                        "ccl_app_new: no widgetset '{ws_name}' in this build; using the platform's"
                    );
                    eprintln!("{m}");
                    unknown_ws = Some(m);
                }
                ccl_core::widgetsets::default_widgetset(Vec::new())
            }
        };
        // Always lean: calling `App::new` here (even behind the flag) would
        // reference every class and defeat the linker's dead-code
        // elimination.  `CCL_APP_FULL` is honored by the bindings calling
        // `ccl_register_all`, which only programs that want it reference.
        let _ = flags & CCL_APP_FULL;
        // The Skia widgetset draws the Material look: install it (light) so `Md*` forms look right at once;
        // `ccl_material_dark` switches.
        #[cfg(feature = "material")]
        let material = ws.name().contains("skia");
        let app = App::lean(ws);
        #[cfg(feature = "material")]
        let mut app = app;
        #[cfg(feature = "material")]
        if material {
            ccl_core::material::install(&mut app, false);
        }
        let owned = Box::into_raw(Box::new(app));
        if let Some(m) = unknown_ws {
            set_error(m);
        }
        Box::into_raw(Box::new(CclApp {
            owned,
            cur: Cell::new(owned),
            senders: RefCell::new(Vec::new()),
            methods: RefCell::new(HashMap::new()),
            out: RefCell::new(CString::default()),
            vals: RefCell::new(Vec::new()),
            painting: Cell::new(0),
            depth: Cell::new(0),
            warnings: RefCell::new(CString::default()),
            frames: RefCell::new(Vec::new()),
            thread: std::thread::current().id(),
        }))
    })
}

/// Frees the app (not from inside one of its callbacks: `CCL_E_STATE`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_app_free(app: *mut CclApp) -> i32 {
    let status = call(app, |c| {
        // Any C callback (an event, a queued job, a progress report, a
        // background `done`) runs inside the app, which must outlive it.
        if c.depth.get() > 0 {
            set_error("ccl_app_free inside a callback");
            return Err(CCL_E_STATE);
        }
        Ok(CCL_OK)
    });
    if status != CCL_OK {
        return status;
    }
    // Freed outside `call`, so no reference into the context is live: the
    // app first (its components' events may still reach the context).
    guard(CCL_E_PANIC, || {
        let owned = unsafe { (*app).owned };
        drop(unsafe { Box::from_raw(owned) });
        drop(unsafe { Box::from_raw(app) });
        CCL_OK
    })
}

/// The message of the last error on this thread.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub extern "C" fn ccl_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// The warnings of the last `ccl_load_form` (one per line; "" if none).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_load_warnings(app: *mut CclApp) -> *const c_char {
    match unsafe { ctx(app) } {
        Ok(c) => c.warnings.borrow().as_ptr(),
        Err(_) => c"".as_ptr(),
    }
}

// ---- classes ------------------------------------------------------------

fn register_one<T: Component + Default>(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().classes.register::<T>();
        Ok(CCL_OK)
    })
}

include!(concat!(env!("OUT_DIR"), "/classes.rs"));

/// Registers every built-in class (`App::new` does this).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_register_all(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        ccl_core::register_standard_classes(&mut c.app().classes);
        Ok(CCL_OK)
    })
}

/// Registers a class by its `.rfm` name.  Convenient, but it links every
/// class: generated programs call `ccl_register_<Name>` instead.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_register_class(app: *mut CclApp, name: *const c_char) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let name = unsafe { cstr(name) }.ok_or(CCL_E_ARG)?;
        if register_by_name(&mut c.app().classes, name) {
            Ok(CCL_OK)
        } else {
            set_error(format!("no class '{name}'"));
            Err(CCL_E_NO_CLASS)
        }
    })
}

// ---- forms ----------------------------------------------------------------

/// Registers a method the `.rfm` names (`OnClick = Button1Click`) before
/// the form loads; the loader binds it to every event naming it, with that
/// event's argument type.  `free` (may be NULL) frees `user` with the app.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_register_method(
    app: *mut CclApp,
    method: *const c_char,
    cb: CclEventFn,
    user: *mut c_void,
    free: CclFreeFn,
) -> i32 {
    call(app, |c| {
        let method = unsafe { cstr(method) }.ok_or(CCL_E_ARG)?;
        let f = cb.ok_or(CCL_E_ARG)?;
        c.methods.borrow_mut().insert(
            method_key(method),
            Rc::new(Callback {
                f,
                user,
                free: Cell::new(free),
            }),
        );
        Ok(CCL_OK)
    })
}

/// Loads a form from `.rfm` text (the first form is the main form) and
/// writes its id to `*out_form`.  Methods registered with
/// `ccl_register_method` are bound.  Warnings: `ccl_load_warnings`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_load_form(
    app: *mut CclApp,
    rfm: *const c_char,
    out_form: *mut u64,
) -> i32 {
    call(app, |c| {
        let text = unsafe { cstr(rfm) }.ok_or(CCL_E_ARG)?;
        load_texts(c, &[text], out_form)
    })
}

/// Loads an inherited form (visual form inheritance): `texts[0]` is the
/// first ancestor's `.rfm` (`object Form1: Form`), each next text a
/// descendant's (`inherited Form2: Form1`, only what it changes), the form
/// itself last.  One text is `ccl_load_form`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_load_form_chain(
    app: *mut CclApp,
    texts: *const *const c_char,
    count: i32,
    out_form: *mut u64,
) -> i32 {
    call(app, |c| {
        if texts.is_null() || count <= 0 {
            set_error("ccl_load_form_chain: no form text");
            return Err(CCL_E_ARG);
        }
        let mut all = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            all.push(unsafe { cstr(*texts.add(i)) }.ok_or(CCL_E_ARG)?);
        }
        load_texts(c, &all, out_form)
    })
}

/// Registers user component class `class` (`SearchBox`) made from the
/// frame `rfm` (designed as a Frame): forms then hold it as any class
/// (`object SearchBox1: SearchBox`), with the properties and events its
/// `Exposed` list names.  The methods the frame's own components name
/// (`OnClick = Button1Click`) are the frame's: register them as
/// `<class>_<method>` (`SearchBox_Button1Click`), so a form's method of the
/// same name stays the form's; they are bound when a form holding the frame
/// loads, and `ccl_frame_of(sender)` is the frame instance the event is
/// in.  The classes inside the frame are the program's to register.
/// Registering it again replaces it.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_register_frame(
    app: *mut CclApp,
    class: *const c_char,
    rfm: *const c_char,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let class = unsafe { cstr(class) }.ok_or(CCL_E_ARG)?;
        let text = unsafe { cstr(rfm) }.ok_or(CCL_E_ARG)?;
        ccl_core::rfm::check_syntax(text).map_err(|e| {
            set_error(format!("{class}: {e}"));
            CCL_E_LOAD
        })?;
        let text = qualify_frame_methods(text, class);
        ccl_core::frames::register_user_component(&mut c.app().classes, class, &text);
        let mut frames = c.frames.borrow_mut();
        frames.retain(|(k, _)| !k.eq_ignore_ascii_case(class));
        frames.push((class.to_string(), text));
        Ok(CCL_OK)
    })
}

/// A frame's text with the methods its events name made its own
/// (`OnClick = Button1Click` becomes `OnClick = SearchBox_Button1Click`).
fn qualify_frame_methods(text: &str, class: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let t = body.trim_start();
        if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if is_event_key(k)
                && !v.is_empty()
                && v.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
                && !v.eq_ignore_ascii_case("nil")
            {
                let indent = &body[..body.len() - t.len()];
                out.push_str(&format!("{indent}{k} = {class}_{v}{}", &line[body.len()..]));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

/// The frame instance (user component) component `id` is in (the frame's
/// components', or the frame itself), or `CCL_NONE`.  A frame's handlers
/// use it to reach the frame's other components.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_frame_of(app: *mut CclApp, id: u64) -> u64 {
    guard(CCL_NONE, || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return CCL_NONE;
        };
        let mut cur = id;
        for _ in 0..4096 {
            match c.with_comp_ref(cur, |_, comp| {
                (
                    ccl_core::frames::is_user_component(comp.class_name()),
                    comp.base().owner(),
                )
            }) {
                Ok((true, _)) => return cur,
                Ok((false, Some(owner))) => cur = owner.to_bits(),
                _ => return CCL_NONE,
            }
        }
        CCL_NONE
    })
}

/// Binds the registered methods the texts name (typed by their events),
/// then loads the form.
fn load_texts(c: &CclApp, texts: &[&str], out_form: *mut u64) -> Result<i32, i32> {
    not_painting(c)?;
    let a = c.app();
    let ctxp = c as *const CclApp;
    // Register each method the form (its ancestors, the frames it may
    // hold) names, typed by its event.
    let mut extra = Vec::new();
    // The argument types each method is registered for in this load: one
    // name may serve events of several.
    let mut typed: HashMap<String, Vec<(&'static str, bool)>> = HashMap::new();
    let frames = c.frames.borrow().clone();
    for text in texts
        .iter()
        .copied()
        .chain(frames.iter().map(|(_, t)| t.as_str()))
    {
        for (class, event, method) in rfm_events(text) {
            let Some(cb) = c.methods.borrow().get(&method_key(&method)).cloned() else {
                continue;
            };
            let Some(probe) = a.classes.construct(&class) else {
                continue;
            };
            match probe.event_binding(&event, &dyn_handler(ctxp, cb)) {
                Some(b) => {
                    let types = typed.entry(method_key(&method)).or_default();
                    if types.is_empty() {
                        a.methods.register_erased(&method, b.factory);
                    } else if !types.contains(&(b.args_type, b.paint)) {
                        a.methods.register_erased_also(&method, b.factory);
                    } else {
                        continue;
                    }
                    types.push((b.args_type, b.paint));
                }
                None if probe.has_prop(&event) => extra.push(format!(
                    "{method}: event {class}.{event} has no argument reflection"
                )),
                None => {}
            }
        }
    }
    let loaded = if texts.len() == 1 {
        ccl_core::rfm::load(a, texts[0])
    } else {
        ccl_core::rfm::load_inherited(a, texts)
    };
    let report = loaded.map_err(|e| {
        set_error(e.to_string());
        CCL_E_LOAD
    })?;
    let mut w = report.warnings.clone();
    w.extend(extra);
    *c.warnings.borrow_mut() = CString::new(w.join("\n").replace('\0', " ")).unwrap_or_default();
    let root = report.root.ok_or_else(|| {
        set_error("the .rfm has no root component");
        CCL_E_LOAD
    })?;
    if !out_form.is_null() {
        unsafe { *out_form = root.to_bits() };
    }
    Ok(CCL_OK)
}

/// The component named `name` owned by `owner` (a form), or `CCL_NONE`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_find(app: *mut CclApp, owner: u64, name: *const c_char) -> u64 {
    guard(CCL_NONE, || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return CCL_NONE;
        };
        let Some(name) = (unsafe { cstr(name) }) else {
            return CCL_NONE;
        };
        match c
            .app_ref()
            .find_component(ComponentId::from_bits(owner), name)
        {
            Some(id) => id.to_bits(),
            None => {
                set_error(format!("no component '{name}'"));
                CCL_NONE
            }
        }
    })
}

/// The main form, or `CCL_NONE`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_main_form(app: *mut CclApp) -> u64 {
    guard(CCL_NONE, || match unsafe { ctx(app) } {
        Ok(c) => c.app_ref().main_form().map_or(CCL_NONE, |f| f.to_bits()),
        Err(_) => CCL_NONE,
    })
}

/// The form (top owner) component `id` belongs to; a form is its own.
/// `CCL_NONE` on error.  Handlers use it to reach the form's components.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_form_of(app: *mut CclApp, id: u64) -> u64 {
    guard(CCL_NONE, || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return CCL_NONE;
        };
        c.with_comp_ref(id, |app, comp| app.form_of(comp))
            .ok()
            .flatten()
            .map_or(CCL_NONE, |f| f.to_bits())
    })
}

/// Name and class of a component (NULL on error).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_component_name(app: *mut CclApp, id: u64) -> *const c_char {
    guard(std::ptr::null(), || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return std::ptr::null();
        };
        match c.with_comp_ref(id, |_, comp| comp.name().to_string()) {
            Ok(s) => c.put_out(&s),
            Err(_) => std::ptr::null(),
        }
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_component_class(app: *mut CclApp, id: u64) -> *const c_char {
    guard(std::ptr::null(), || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return std::ptr::null();
        };
        match c.with_comp_ref(id, |_, comp| comp.class_name()) {
            Ok(s) => c.put_out(s),
            Err(_) => std::ptr::null(),
        }
    })
}

// ---- properties -----------------------------------------------------------

fn get_value(c: &CclApp, id: u64, path: &str) -> Result<Value, i32> {
    c.with_comp_ref(id, |app, comp| {
        let v = comp.get_path(path);
        match v {
            Some(Value::Ref(Some(r))) => Ok(Value::Str(
                app.get_dyn(r)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default(),
            )),
            Some(v) => Ok(v),
            None => {
                set_error(format!("{} has no property '{path}'", comp.class_name()));
                Err(CCL_E_NO_PROPERTY)
            }
        }
    })?
}

fn kind_at(comp: &dyn Component, path: &str) -> Option<PropKind> {
    let r: &dyn Reflect = comp;
    let (obj, last) = match path.rsplit_once('.') {
        Some((head, last)) => (resolve_path(r, head)?, last),
        None => (r, path),
    };
    obj.prop_info(last).map(|p| p.kind)
}

fn set_value(c: &CclApp, id: u64, path: &str, v: Value) -> Result<i32, i32> {
    not_painting(c)?;
    c.with_comp(id, |app, comp| {
        let v = match (kind_at(comp, path), v) {
            (None, _) => {
                set_error(format!("{} has no property '{path}'", comp.class_name()));
                return Err(CCL_E_NO_PROPERTY);
            }
            (Some(PropKind::Ref), Value::Str(name)) => {
                if name.is_empty() {
                    Value::Ref(None)
                } else {
                    let owner = comp.base().owner().unwrap_or(comp.id());
                    match app.find_component(owner, &name) {
                        Some(r) => Value::Ref(Some(r)),
                        None => {
                            set_error(format!("no component '{name}'"));
                            return Err(CCL_E_NO_COMPONENT);
                        }
                    }
                }
            }
            (Some(PropKind::Ident), Value::Str(s)) => Value::Ident(s),
            (Some(PropKind::Event), _) => {
                set_error("use ccl_bind_event for events");
                return Err(CCL_E_TYPE);
            }
            (_, v) => v,
        };
        match comp.set_path(path, v.clone()) {
            Ok(()) => Ok(CCL_OK),
            // A string in `.rfm` syntax (`[akLeft, akTop]`, `clRed`, 12).
            Err(e) => match &v {
                Value::Str(s) => match ccl_core::rfm::parse_value(s) {
                    Ok(pv) => comp.set_path(path, pv).map(|_| CCL_OK).map_err(prop_err),
                    Err(_) => Err(prop_err(e)),
                },
                _ => Err(prop_err(e)),
            },
        }
    })?
}

/// Reads a property as text (`Caption`, `Font.Size`, `Align` -> "alClient",
/// a reference -> the component's name).  `*out` is valid until the next
/// call on the app.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_get_str(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    out: *mut *const c_char,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        let v = get_value(c, id, path)?;
        let text = match &v {
            Value::Set(_) | Value::Color(_) => ccl_core::rfm::value_text(&v),
            v => v.to_text(),
        };
        if !out.is_null() {
            unsafe { *out = c.put_out(&text) };
        }
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_get_int(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    out: *mut i64,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        let v = get_value(c, id, path)?;
        let i = v.as_int().ok_or_else(|| {
            set_error(format!("'{path}' is not an integer ({v:?})"));
            CCL_E_TYPE
        })?;
        if !out.is_null() {
            unsafe { *out = i };
        }
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_get_bool(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    out: *mut bool,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        let v = get_value(c, id, path)?;
        let b = v.as_bool().ok_or_else(|| {
            set_error(format!("'{path}' is not a boolean"));
            CCL_E_TYPE
        })?;
        if !out.is_null() {
            unsafe { *out = b };
        }
        Ok(CCL_OK)
    })
}

/// Writes a property from text: a string property takes it as is; an
/// enumeration its identifier; a reference a component name; anything
/// else `.rfm` syntax (`[akLeft, akTop]`, `clRed`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_set_str(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    value: *const c_char,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        let value = unsafe { cstr(value) }.ok_or(CCL_E_ARG)?;
        set_value(c, id, path, Value::Str(value.to_string()))
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_set_int(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    value: i64,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        set_value(c, id, path, Value::Int(value))
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_set_bool(
    app: *mut CclApp,
    id: u64,
    path: *const c_char,
    value: bool,
) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        set_value(c, id, path, Value::Bool(value))
    })
}

/// The kind of a property (`CCL_KIND_*`), or a negative status.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_prop_kind(app: *mut CclApp, id: u64, path: *const c_char) -> i32 {
    call(app, |c| {
        let path = unsafe { cstr(path) }.ok_or(CCL_E_ARG)?;
        c.with_comp_ref(id, |_, comp| kind_at(comp, path))
            .and_then(|k| {
                k.map(|k| k as i32).ok_or_else(|| {
                    set_error(format!("no property '{path}'"));
                    CCL_E_NO_PROPERTY
                })
            })
    })
}

/// Every published property as "Name:Kind" lines (for tools and codegen).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_prop_list(app: *mut CclApp, id: u64, out: *mut *const c_char) -> i32 {
    call(app, |c| {
        let s = c.with_comp_ref(id, |_, comp| {
            comp.prop_list()
                .iter()
                .map(|p| format!("{}:{:?}", p.name, p.kind))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        if !out.is_null() {
            unsafe { *out = c.put_out(&s) };
        }
        Ok(CCL_OK)
    })
}

// ---- collections ------------------------------------------------------------
//
// A Collection property (`Columns`, `Tabs`, `Panels`...) is a list of items,
// each a flat list of (field, value).  Every mutation reads the whole list,
// changes it and writes it back through the property's own setter, so the
// component rebuilds and refreshes as for any other write.

type ItemList = Vec<Vec<(String, Value)>>;

fn items_get(c: &CclApp, id: u64, prop: &str) -> Result<ItemList, i32> {
    match get_value(c, id, prop)? {
        Value::Items(i) => Ok(i),
        _ => {
            set_error(format!("'{prop}' is not a collection"));
            Err(CCL_E_TYPE)
        }
    }
}

fn items_put(c: &CclApp, id: u64, prop: &str, items: ItemList) -> Result<i32, i32> {
    set_value(c, id, prop, Value::Items(items))
}

fn items_index(items: &ItemList, index: i64) -> Result<usize, i32> {
    if index < 0 || index as usize >= items.len() {
        set_error(format!(
            "item index {index} out of range (count {})",
            items.len()
        ));
        return Err(CCL_E_ARG);
    }
    Ok(index as usize)
}

fn item_field<'a>(items: &'a ItemList, index: i64, field: &str) -> Result<&'a Value, i32> {
    let i = items_index(items, index)?;
    items[i]
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(field))
        .map(|(_, v)| v)
        .ok_or_else(|| {
            set_error(format!("item {index} has no field '{field}'"));
            CCL_E_NO_PROPERTY
        })
}

fn item_set_field(
    c: &CclApp,
    id: u64,
    prop: &str,
    index: i64,
    field: &str,
    make: impl FnOnce(Option<&Value>) -> Result<Value, i32>,
) -> Result<i32, i32> {
    let mut items = items_get(c, id, prop)?;
    let i = items_index(&items, index)?;
    let pos = items[i]
        .iter()
        .position(|(n, _)| n.eq_ignore_ascii_case(field));
    let v = make(pos.map(|p| &items[i][p].1))?;
    match pos {
        Some(p) => items[i][p].1 = v,
        None => items[i].push((field.to_string(), v)),
    }
    items_put(c, id, prop, items)
}

fn value_kind_name(v: &Value) -> &'static str {
    match v {
        Value::Bool(_) => "Bool",
        Value::Int(_) => "Int",
        Value::Float(_) => "Float",
        Value::Str(_) => "Str",
        Value::Ident(_) => "Ident",
        Value::Set(_) => "Set",
        Value::Color(_) => "Color",
        Value::List(_) => "Strings",
        Value::Items(_) => "Collection",
        Value::Picture(_) => "Picture",
        Value::Ref(_) | Value::RefName(_) => "Ref",
        Value::Method(_) => "Event",
        Value::Nil => "Nil",
    }
}

/// Number of items of Collection property `prop`, or -1 on error (see
/// `ccl_last_error`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_count(app: *mut CclApp, id: u64, prop: *const c_char) -> i64 {
    guard(-1, || {
        let r = unsafe { ctx(app) }.and_then(|c| {
            let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
            items_get(c, id, prop).map(|i| i.len() as i64)
        });
        r.unwrap_or(-1)
    })
}

/// Removes every item.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_clear(app: *mut CclApp, id: u64, prop: *const c_char) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        items_get(c, id, prop)?;
        items_put(c, id, prop, Vec::new())
    })
}

/// Appends an item with the component's default field values; returns its
/// index, or -1 on error.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_add(app: *mut CclApp, id: u64, prop: *const c_char) -> i64 {
    guard(-1, || {
        let r = unsafe { ctx(app) }.and_then(|c| {
            let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
            let mut items = items_get(c, id, prop)?;
            items.push(Vec::new());
            let n = items.len() as i64;
            items_put(c, id, prop, items)?;
            // The component may normalize the list; the new item is last.
            Ok(n - 1)
        });
        r.unwrap_or(-1)
    })
}

/// Removes item `index`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_remove(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let mut items = items_get(c, id, prop)?;
        let i = items_index(&items, index)?;
        items.remove(i);
        items_put(c, id, prop, items)
    })
}

/// The field names of item `index` as "Name:Kind" lines (like
/// `ccl_prop_list`).  `*out` is valid until the next call on the app.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_field_list(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    out: *mut *const c_char,
) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let items = items_get(c, id, prop)?;
        let i = items_index(&items, index)?;
        let s = items[i]
            .iter()
            .map(|(n, v)| format!("{n}:{}", value_kind_name(v)))
            .collect::<Vec<_>>()
            .join("\n");
        if !out.is_null() {
            unsafe { *out = c.put_out(&s) };
        }
        Ok(CCL_OK)
    })
}

/// Reads one field of one item as text.  `*out` is valid until the next
/// call on the app.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_get_str(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    out: *mut *const c_char,
) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        let items = items_get(c, id, prop)?;
        let v = item_field(&items, index, field)?;
        let text = match v {
            Value::Set(_) | Value::Color(_) => ccl_core::rfm::value_text(v),
            v => v.to_text(),
        };
        if !out.is_null() {
            unsafe { *out = c.put_out(&text) };
        }
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_get_int(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    out: *mut i64,
) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        let items = items_get(c, id, prop)?;
        let v = item_field(&items, index, field)?;
        let i = v.as_int().ok_or_else(|| {
            set_error(format!("field '{field}' is not an integer ({v:?})"));
            CCL_E_TYPE
        })?;
        if !out.is_null() {
            unsafe { *out = i };
        }
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_get_bool(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    out: *mut bool,
) -> i32 {
    call(app, |c| {
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        let items = items_get(c, id, prop)?;
        let b = item_field(&items, index, field)?.as_bool().ok_or_else(|| {
            set_error(format!("field '{field}' is not a boolean"));
            CCL_E_TYPE
        })?;
        if !out.is_null() {
            unsafe { *out = b };
        }
        Ok(CCL_OK)
    })
}

/// Writes one field of one item from text.  The text is converted to the
/// field's current type (int, bool, float, or `.rfm` syntax for colors,
/// sets and identifiers); a field the item does not have yet is added as a
/// string (the component's setter rejects it if it is not a field).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_set_str(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    value: *const c_char,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        let text = unsafe { cstr(value) }.ok_or(CCL_E_ARG)?;
        item_set_field(c, id, prop, index, field, |old| {
            Ok(match old {
                Some(Value::Int(_)) => {
                    text.trim().parse::<i64>().map(Value::Int).map_err(|_| {
                        set_error(format!("'{text}' is not an integer"));
                        CCL_E_TYPE
                    })?
                }
                Some(Value::Float(_)) => {
                    text.trim().parse::<f64>().map(Value::Float).map_err(|_| {
                        set_error(format!("'{text}' is not a number"));
                        CCL_E_TYPE
                    })?
                }
                Some(Value::Bool(_)) => {
                    Value::Bool(Value::Str(text.to_string()).as_bool().ok_or_else(|| {
                        set_error(format!("'{text}' is not a boolean"));
                        CCL_E_TYPE
                    })?)
                }
                Some(Value::Ident(_)) => Value::Ident(text.to_string()),
                Some(Value::Set(_)) | Some(Value::Color(_)) => ccl_core::rfm::parse_value(text)
                    .map_err(|e| {
                        set_error(format!("{e}"));
                        CCL_E_INVALID
                    })?,
                Some(Value::List(_)) => Value::List(text.split('\n').map(str::to_string).collect()),
                _ => Value::Str(text.to_string()),
            })
        })
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_set_int(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    value: i64,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        item_set_field(c, id, prop, index, field, |_| Ok(Value::Int(value)))
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_set_bool(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    index: i64,
    field: *const c_char,
    value: bool,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        item_set_field(c, id, prop, index, field, |_| Ok(Value::Bool(value)))
    })
}

/// Replaces the whole collection by one item per line of `text` (split at
/// `\n`; empty text clears), each with only `field` set (e.g. `Tabs` with
/// `Caption`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_items_set_all_str(
    app: *mut CclApp,
    id: u64,
    prop: *const c_char,
    field: *const c_char,
    text: *const c_char,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let prop = unsafe { cstr(prop) }.ok_or(CCL_E_ARG)?;
        let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
        let text = unsafe { cstr(text) }.ok_or(CCL_E_ARG)?;
        items_get(c, id, prop)?;
        let items: ItemList = if text.is_empty() {
            Vec::new()
        } else {
            text.split('\n')
                .map(|l| vec![(field.to_string(), Value::Str(l.to_string()))])
                .collect()
        };
        items_put(c, id, prop, items)
    })
}

// ---- events ---------------------------------------------------------------

/// Binds `cb` to event `event` (`OnClick`) of component `id`, replacing
/// its handler.  Any event: its arguments are read and written by field
/// (`ccl_args_*`).  Returns the argument kind (`CCL_ARGS_*`, >= 0) or a
/// negative status.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_bind_event(
    app: *mut CclApp,
    id: u64,
    event: *const c_char,
    cb: CclEventFn,
    user: *mut c_void,
    free: CclFreeFn,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let event = unsafe { cstr(event) }.ok_or(CCL_E_ARG)?;
        let f = cb.ok_or(CCL_E_ARG)?;
        // `user` becomes the binding's (freed with it) only once bound: on
        // an error it stays the caller's, as on every other error path.
        let cbr = Rc::new(Callback {
            f,
            user,
            free: Cell::new(None),
        });
        let ctxp = c as *const CclApp;
        let kind = c.with_comp(id, |_, comp| bind(ctxp, comp, event, cbr.clone()))??;
        cbr.free.set(free);
        Ok(kind)
    })
}

/// `CCL_ARGS_*` of the running event's arguments (`CCL_ARGS_OTHER` for the
/// types without a constant: see `ccl_args_type`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_kind(args: *mut CclArgs) -> i32 {
    with_args(args, |a| legacy_kind(a.type_name())).unwrap_or(CCL_E_ARG)
}

thread_local! {
    /// Strings handed out by the `ccl_args_*` and `ccl_canvas_*` calls,
    /// valid until the next such call on this thread.
    static ARGS_OUT: RefCell<Vec<CString>> = const { RefCell::new(Vec::new()) };
}

fn args_text(s: &str) -> *const c_char {
    ARGS_OUT.with(|b| {
        let mut b = b.borrow_mut();
        b.clear();
        b.push(CString::new(s.replace('\0', " ")).unwrap_or_default());
        b[0].as_ptr()
    })
}

/// The type of the running event's arguments (`TreeNodeArgs`, `()`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_type(args: *mut CclArgs) -> *const c_char {
    guard(std::ptr::null(), || {
        with_args(args, |a| args_text(a.type_name())).unwrap_or(std::ptr::null())
    })
}

/// The fields of the running event's arguments, as `name:Kind` lines.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_fields(args: *mut CclArgs, out: *mut *const c_char) -> i32 {
    guard(CCL_E_PANIC, || {
        match with_args(args, |a| {
            a.fields()
                .iter()
                .map(|(n, k)| format!("{n}:{}", k.name()))
                .collect::<Vec<_>>()
                .join("\n")
        }) {
            Some(s) => {
                if !out.is_null() {
                    unsafe { *out = args_text(&s) };
                }
                CCL_OK
            }
            None => CCL_E_ARG,
        }
    })
}

fn args_get(args: *mut CclArgs, field: *const c_char) -> Result<Arg, i32> {
    let field = unsafe { cstr(field) }.ok_or(CCL_E_ARG)?;
    with_args(args, |a| {
        a.get_field(field).ok_or_else(|| {
            set_error(format!("{} has no field '{field}'", a.type_name()));
            CCL_E_NO_PROPERTY
        })
    })
    .ok_or(CCL_E_ARG)?
}

fn args_set(args: *mut CclArgs, field: *const c_char, v: Arg) -> i32 {
    let Some(field) = (unsafe { cstr(field) }) else {
        return CCL_E_ARG;
    };
    match with_args(args, |a| a.set_field(field, &v)) {
        Some(Ok(())) => CCL_OK,
        Some(Err(e)) => method_err(e),
        None => CCL_E_ARG,
    }
}

/// Reads an argument field as a value of its own kind (`ccl_args_fields`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut CclValue,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(v) => {
            if !out.is_null() {
                ARGS_OUT.with(|b| {
                    let mut b = b.borrow_mut();
                    b.clear();
                    unsafe { *out = value_out(&v, &mut b) };
                });
            }
            CCL_OK
        }
        Err(e) => e,
    })
}

/// Writes an argument field (the `var` parameters: `allow`, `can_close`,
/// `key`, `handled`...).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_set(
    args: *mut CclArgs,
    field: *const c_char,
    value: *const CclValue,
) -> i32 {
    guard(CCL_E_PANIC, || {
        let Some(v) = (unsafe { value.as_ref() }) else {
            set_error("value is NULL");
            return CCL_E_ARG;
        };
        match unsafe { value_in(v) } {
            Ok(a) => args_set(args, field, a),
            Err(e) => e,
        }
    })
}

/// An argument field as an integer: `x`, `y`, `button`, `shift` (bit per
/// `CCL_SHIFT_*`), `key` (virtual key, 0 = swallowed), `ch`, `node`,
/// `index` (-1 = none), `col`, `row`...
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get_int(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut i64,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(v) => match v.as_int() {
            Some(i) => {
                if !out.is_null() {
                    unsafe { *out = i };
                }
                CCL_OK
            }
            None => {
                set_error(format!(
                    "the field is a {}, not an integer",
                    v.kind().name()
                ));
                CCL_E_TYPE
            }
        },
        Err(e) => e,
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get_bool(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut bool,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(v) => match v.as_bool() {
            Some(b) => {
                if !out.is_null() {
                    unsafe { *out = b };
                }
                CCL_OK
            }
            None => {
                set_error(format!("the field is a {}, not a boolean", v.kind().name()));
                CCL_E_TYPE
            }
        },
        Err(e) => e,
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get_float(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut f64,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(v) => match v.as_float() {
            Some(f) => {
                if !out.is_null() {
                    unsafe { *out = f };
                }
                CCL_OK
            }
            None => {
                set_error(format!("the field is a {}, not a number", v.kind().name()));
                CCL_E_TYPE
            }
        },
        Err(e) => e,
    })
}

/// A Rect field (`rect`) as left, top, right, bottom.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get_rect(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut i32,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(Arg::Rect(r)) => {
            if !out.is_null() {
                unsafe {
                    std::slice::from_raw_parts_mut(out, 4)
                        .copy_from_slice(&[r.left, r.top, r.right, r.bottom])
                };
            }
            CCL_OK
        }
        Ok(v) => {
            set_error(format!("the field is a {}, not a Rect", v.kind().name()));
            CCL_E_TYPE
        }
        Err(e) => e,
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_set_int(
    args: *mut CclArgs,
    field: *const c_char,
    value: i64,
) -> i32 {
    guard(CCL_E_PANIC, || args_set(args, field, Arg::Int(value)))
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_set_bool(
    args: *mut CclArgs,
    field: *const c_char,
    value: bool,
) -> i32 {
    guard(CCL_E_PANIC, || args_set(args, field, Arg::Bool(value)))
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_set_float(
    args: *mut CclArgs,
    field: *const c_char,
    value: f64,
) -> i32 {
    guard(CCL_E_PANIC, || args_set(args, field, Arg::Float(value)))
}

/// A field as text (`value` of a String event, `text` of a key press, any
/// field's text form); `*out` lives until the next `ccl_args_*` call on
/// this thread.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_get_str(
    args: *mut CclArgs,
    field: *const c_char,
    out: *mut *const c_char,
) -> i32 {
    guard(CCL_E_PANIC, || match args_get(args, field) {
        Ok(v) => {
            if !out.is_null() {
                unsafe { *out = args_text(&v.to_text()) };
            }
            CCL_OK
        }
        Err(e) => e,
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_args_set_str(
    args: *mut CclArgs,
    field: *const c_char,
    value: *const c_char,
) -> i32 {
    guard(CCL_E_PANIC, || match unsafe { cstr(value) } {
        Some(v) => args_set(args, field, Arg::Str(v.to_string())),
        None => CCL_E_ARG,
    })
}

/// During a paint-time event (`OnPaint`, `OnDrawItem`, `OnDrawCell`...):
/// calls canvas method `method` (`SetBrush`, `FillRect`, `TextOut`,
/// `Rectangle`, `Ellipse`, `Line`, `Draw`, `TextWidth`...; see
/// `ccl_canvas_methods`).  `CCL_E_STATE` outside a paint event.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_canvas_call(
    args: *mut CclArgs,
    method: *const c_char,
    argv: *const CclValue,
    argc: i32,
    out: *mut CclValue,
) -> i32 {
    guard(CCL_E_PANIC, || {
        if args.is_null() {
            set_error("args is NULL");
            return CCL_E_ARG;
        }
        let pc = unsafe { (*args).canvas };
        if pc.is_null() {
            set_error("not a paint-time event: there is no canvas");
            return CCL_E_STATE;
        }
        let Some(m) = (unsafe { cstr(method) }) else {
            return CCL_E_ARG;
        };
        let a = match unsafe { values_in(argv, argc) } {
            Ok(a) => a,
            Err(e) => return e,
        };
        // SAFETY: the canvas lives for the paint callback, where this runs.
        match ccl_core::methods::canvas_call(unsafe { &mut *pc }, m, &a) {
            Ok(v) => {
                if !out.is_null() {
                    ARGS_OUT.with(|b| {
                        let mut b = b.borrow_mut();
                        b.clear();
                        unsafe { *out = value_out(&v, &mut b) };
                    });
                }
                CCL_OK
            }
            Err(e) => method_err(e),
        }
    })
}

/// The canvas methods, as `Name(param: Kind, ...): Kind` lines.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub extern "C" fn ccl_canvas_methods() -> *const c_char {
    guard(std::ptr::null(), || {
        args_text(
            &ccl_core::methods::CANVAS
                .iter()
                .map(|m| m.signature())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    })
}

// ---- methods ----------------------------------------------------------------

/// Calls method `method` of component `id` (`Add`, `AddNode`, `SetCell`,
/// `ShowModal`, ...; `ccl_method_list` lists them) with `argc` arguments;
/// writes the result to `*out` (may be NULL; strings in it live until the
/// next call on the app).  `CCL_E_NO_PROPERTY`: no such method;
/// `CCL_E_TYPE`: wrong arguments; `CCL_E_INVALID`: it failed (an index out
/// of range).  Not from a paint-time event (`CCL_E_STATE`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_call(
    app: *mut CclApp,
    id: u64,
    method: *const c_char,
    argv: *const CclValue,
    argc: i32,
    out: *mut CclValue,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let m = unsafe { cstr(method) }.ok_or(CCL_E_ARG)?;
        let args = unsafe { values_in(argv, argc) }?;
        let cid = ComponentId::from_bits(id);
        let sender = c
            .senders
            .borrow()
            .iter()
            .rev()
            .find(|(sid, _)| *sid == cid)
            .map(|(_, p)| *p);
        let a = c.app();
        let r = match sender {
            // SAFETY: the sender outlives its event, during which this runs.
            Some(p) => ccl_core::methods::call_on(a, unsafe { &mut *p }, m, &args),
            None if !a.exists(cid) => {
                set_error(format!("no component {}", a.debug_name(cid)));
                return Err(CCL_E_NO_COMPONENT);
            }
            None => ccl_core::methods::call(a, cid, m, &args),
        };
        let v = r.map_err(method_err)?;
        if !out.is_null() {
            let mut keep = c.vals.borrow_mut();
            keep.clear();
            unsafe { *out = value_out(&v, &mut keep) };
        }
        Ok(CCL_OK)
    })
}

/// The methods of component `id` (its class's, then those it inherits),
/// as `Name(param: Kind, ...): Kind` lines.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_method_list(
    app: *mut CclApp,
    id: u64,
    out: *mut *const c_char,
) -> i32 {
    call(app, |c| {
        let s = c.with_comp_ref(id, |_, comp| {
            ccl_core::methods::methods_of(comp)
                .all()
                .iter()
                .map(|m| m.signature())
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        if !out.is_null() {
            unsafe { *out = c.put_out(&s) };
        }
        Ok(CCL_OK)
    })
}

/// The color (`0xRRGGBB`) of pixel (`x`, `y`) of control `id` painted
/// offscreen with its children (tests of paint handlers; any widgetset).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_control_pixel(
    app: *mut CclApp,
    id: u64,
    x: i32,
    y: i32,
    out: *mut u32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let cid = ComponentId::from_bits(id);
        let a = c.app();
        if a.control(cid).is_none() {
            set_error("not a control");
            return Err(CCL_E_NO_COMPONENT);
        }
        let img = ccl_core::bitmap::control_image(a, cid);
        if x < 0 || y < 0 || x >= img.width || y >= img.height {
            set_error("outside the control");
            return Err(CCL_E_ARG);
        }
        if !out.is_null() {
            unsafe { *out = img.pixel(x, y) & 0xFF_FFFF };
        }
        Ok(CCL_OK)
    })
}

// ---- running --------------------------------------------------------------

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_show_form(app: *mut CclApp, form: u64) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().show_form(ComponentId::from_bits(form));
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_hide_form(app: *mut CclApp, form: u64) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().hide_form(ComponentId::from_bits(form));
        Ok(CCL_OK)
    })
}

/// Shows a form modally; returns its modal result (`CCL_MR_*`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_show_modal(app: *mut CclApp, form: u64) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        Ok(c.app().show_modal(ComponentId::from_bits(form)).ord() as i32)
    })
}

/// Runs the message loop until the main form closes or `ccl_terminate`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_run(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().run();
        Ok(CCL_OK)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_terminate(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().terminate();
        Ok(CCL_OK)
    })
}

/// Handles pending messages (Application.ProcessMessages).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_process_messages(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().process_messages();
        Ok(CCL_OK)
    })
}

/// Applies pending layout and widgetset updates.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_sync(app: *mut CclApp) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().sync();
        Ok(CCL_OK)
    })
}

/// Runs up to `n` iterations of the message loop (tests).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_pump(app: *mut CclApp, n: u32) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().pump(n as usize);
        Ok(CCL_OK)
    })
}

/// Clicks a control as the user would (fires OnClick, runs its action).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_click(app: *mut CclApp, id: u64) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let id = ComponentId::from_bits(id);
        if !c.app_ref().exists(id) {
            set_error("no such component");
            return Err(CCL_E_NO_COMPONENT);
        }
        c.app().click(id);
        Ok(CCL_OK)
    })
}

/// A message box.  `type`: `CCL_MT_*`; `buttons`: bits of `CCL_MB_*`.
/// Returns the modal result (`CCL_MR_*`).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_message_dlg(
    app: *mut CclApp,
    caption: *const c_char,
    msg: *const c_char,
    dlg_type: i32,
    buttons: u32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let caption = unsafe { cstr(caption) }.unwrap_or("");
        let msg = unsafe { cstr(msg) }.ok_or(CCL_E_ARG)?;
        let t = MsgDlgType::from_ord(dlg_type.max(0) as usize).unwrap_or(MsgDlgType::Information);
        let mut b: Vec<MsgDlgBtn> = MsgDlgBtn::ALL
            .iter()
            .copied()
            .filter(|x| buttons & (1 << x.ord()) != 0)
            .collect();
        if b.is_empty() {
            b.push(MsgDlgBtn::Ok);
        }
        Ok(c.app().message_dlg(caption, msg, t, EnumSet::of(&b)).ord() as i32)
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_show_message(app: *mut CclApp, msg: *const c_char) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        c.app().show_message(unsafe { cstr(msg) }.ok_or(CCL_E_ARG)?);
        Ok(CCL_OK)
    })
}

// ---- threads --------------------------------------------------------------

/// A handle other threads use to run jobs on the UI thread.
pub struct CclSender {
    sender: ccl_core::AppSender,
    ctx: usize,
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_sender_new(app: *mut CclApp) -> *mut CclSender {
    guard(std::ptr::null_mut(), || match unsafe { ctx(app) } {
        Ok(c) => Box::into_raw(Box::new(CclSender {
            sender: c.app_ref().sender(),
            ctx: app as usize,
        })),
        Err(_) => std::ptr::null_mut(),
    })
}

/// Any thread: runs `job(app, user)` on the UI thread soon.  0 when
/// queued; `CCL_E_STATE` when the app is gone.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_sender_queue(
    s: *const CclSender,
    job: CclJobFn,
    user: *mut c_void,
) -> i32 {
    guard(CCL_E_PANIC, || {
        let (Some(s), Some(job)) = (unsafe { s.as_ref() }, job) else {
            return CCL_E_ARG;
        };
        let ctx = s.ctx;
        let user = user as usize;
        let ok = s.sender.queue(move |app: &mut App| {
            let c = unsafe { &*(ctx as *const CclApp) };
            let _g = c.enter(app);
            unsafe { job(ctx as *mut CclApp, user as *mut c_void) };
        });
        if ok { CCL_OK } else { CCL_E_STATE }
    })
}

#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_sender_free(s: *mut CclSender) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
}

// ---- progress and background work ----------------------------------------

/// A progress report's handler, on the UI thread: the latest `value` and
/// `text` reported (earlier ones in the same message cycle are dropped).
pub type CclProgressFn = Option<
    unsafe extern "C" fn(app: *mut CclApp, value: i64, text: *const c_char, user: *mut c_void),
>;
/// Background work (`ccl_run_background`), on a thread of its own: it must
/// not call CCL except `ccl_progress_report` and `ccl_sender_queue`.
pub type CclWorkFn = Option<unsafe extern "C" fn(user: *mut c_void)>;

/// What a progress reporter calls on the UI thread; frees `user` when the
/// reporter and its pending report are gone.
struct ProgressTarget {
    f: unsafe extern "C" fn(*mut CclApp, i64, *const c_char, *mut c_void),
    user: usize,
    free: CclFreeFn,
}

impl Drop for ProgressTarget {
    fn drop(&mut self) {
        if let Some(free) = self.free {
            unsafe { free(self.user as *mut c_void) }
        }
    }
}

/// A typed progress reporter for worker threads (`IProgress<T>`, CCL's
/// `asyncui::Progress`): any thread reports, the UI thread gets the latest
/// report at most once per message cycle.
pub struct CclProgress {
    sender: ccl_core::AppSender,
    ctx: usize,
    latest: std::sync::Arc<std::sync::Mutex<Option<(i64, String)>>>,
    queued: std::sync::Arc<std::sync::atomic::AtomicBool>,
    target: std::sync::Arc<std::sync::Mutex<ProgressTarget>>,
}

// SAFETY: the target's pointers are used only on the UI thread (the jobs
// the sender queues run there); the rest is synchronized.
unsafe impl Send for ProgressTarget {}

/// Makes a progress reporter whose reports run `cb(app, value, text,
/// user)` on the UI thread.  `free` (may be NULL) frees `user` once the
/// reporter is freed and no report is pending.  NULL on error.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_progress_new(
    app: *mut CclApp,
    cb: CclProgressFn,
    user: *mut c_void,
    free: CclFreeFn,
) -> *mut CclProgress {
    guard(std::ptr::null_mut(), || {
        let Ok(c) = (unsafe { ctx(app) }) else {
            return std::ptr::null_mut();
        };
        let Some(f) = cb else {
            set_error("ccl_progress_new: no callback");
            return std::ptr::null_mut();
        };
        Box::into_raw(Box::new(CclProgress {
            sender: c.app_ref().sender(),
            ctx: app as usize,
            latest: Default::default(),
            queued: Default::default(),
            target: std::sync::Arc::new(std::sync::Mutex::new(ProgressTarget {
                f,
                user: user as usize,
                free,
            })),
        }))
    })
}

/// Any thread: reports `value` and `text` (may be NULL).  0 when queued
/// or merged into a pending report; `CCL_E_STATE` when the app is gone.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_progress_report(
    p: *const CclProgress,
    value: i64,
    text: *const c_char,
) -> i32 {
    guard(CCL_E_PANIC, || {
        let Some(p) = (unsafe { p.as_ref() }) else {
            return CCL_E_ARG;
        };
        let text = unsafe { cstr(text) }.unwrap_or("").to_string();
        *p.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some((value, text));
        if p.queued.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return CCL_OK;
        }
        let (latest, queued, target, ctx) =
            (p.latest.clone(), p.queued.clone(), p.target.clone(), p.ctx);
        let ok = p.sender.queue(move |app: &mut App| {
            queued.store(false, std::sync::atomic::Ordering::Release);
            let Some((value, text)) = latest.lock().unwrap_or_else(|e| e.into_inner()).take()
            else {
                return;
            };
            let c = unsafe { &*(ctx as *const CclApp) };
            let _g = c.enter(app);
            let t = target.lock().unwrap_or_else(|e| e.into_inner());
            let s = CString::new(text.replace('\0', " ")).unwrap_or_default();
            unsafe { (t.f)(ctx as *mut CclApp, value, s.as_ptr(), t.user as *mut c_void) };
        });
        if ok { CCL_OK } else { CCL_E_STATE }
    })
}

/// Frees a reporter (its pending report still runs; `user` is freed
/// after it).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_progress_free(p: *mut CclProgress) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}

/// The end of `ccl_run_background_ex`'s work, on the UI thread: `error` is
/// NULL, or why the work failed (valid during the call).
pub type CclDoneFn =
    Option<unsafe extern "C" fn(app: *mut CclApp, error: *const c_char, user: *mut c_void)>;

/// The `user` of background work, freed when the last job holding it goes.
struct BackgroundUser {
    user: *mut c_void,
    free: CclFreeFn,
}

// SAFETY: the caller hands `user` to the work's thread, then to the UI
// thread; one of them has it at a time.
unsafe impl Send for BackgroundUser {}

impl BackgroundUser {
    fn get(&self) -> *mut c_void {
        self.user
    }
}

impl Drop for BackgroundUser {
    fn drop(&mut self) {
        if let Some(free) = self.free {
            unsafe { free(self.user) }
        }
    }
}

/// Runs `work(user)`: `None`, or the message of its panic.
fn run_work(work: unsafe extern "C" fn(*mut c_void), user: *mut c_void) -> Option<String> {
    // SAFETY: the ABIs differ only in that this one may unwind, so that a
    // worker in a language whose errors do is caught here.
    let work = unsafe {
        std::mem::transmute::<
            unsafe extern "C" fn(*mut c_void),
            unsafe extern "C-unwind" fn(*mut c_void),
        >(work)
    };
    let r = catch_unwind(AssertUnwindSafe(|| unsafe { work(user) }));
    r.err().map(|p| ccl_core::fault::panic_message(&*p))
}

/// Starts `work(user)` on a thread of its own, then `finish(app, context,
/// error, user)` on the UI thread.  On an error `user` stays the caller's.
fn start_background(
    app: *mut CclApp,
    work: CclWorkFn,
    user: *mut c_void,
    free: CclFreeFn,
    finish: impl FnOnce(&mut App, *mut CclApp, Option<String>, *mut c_void) + Send + 'static,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let work = work.ok_or(CCL_E_ARG)?;
        let sender = c.app_ref().sender();
        let (ctx, user) = (app as usize, user as usize);
        std::thread::Builder::new()
            .name("ccl-background".into())
            .spawn(move || {
                let user = BackgroundUser {
                    user: user as *mut c_void,
                    free,
                };
                let error = run_work(work, user.get());
                // Not queued, or never run (the app is gone): the job is
                // dropped, and `user` with it.
                sender
                    .queue(move |app: &mut App| finish(app, ctx as *mut CclApp, error, user.get()));
            })
            .map_err(|e| {
                set_error(format!("could not start a thread: {e}"));
                CCL_E_STATE
            })?;
        Ok(CCL_OK)
    })
}

/// Runs `work(user)` on a new thread, then `done(app, user)` on the UI
/// thread (`await Task.Run(..)`): the handler returns at once and the
/// form stays responsive.  `work` may report progress through an
/// `CclProgress` and queue jobs with a `CclSender`; `done` (may be NULL)
/// is where the result goes to the form (and `user` is freed).  Work that
/// fails (its error unwinds into CCL) is reported as an exception of the
/// application (`OnException`); `done` runs all the same.  `done` does not
/// run once the app is freed: `ccl_run_background_ex` frees `user` then too.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_run_background(
    app: *mut CclApp,
    work: CclWorkFn,
    done: CclJobFn,
    user: *mut c_void,
) -> i32 {
    start_background(app, work, user, None, move |app, ctx, error, user| {
        if let Some(e) = error {
            app.handle_exception(format!("background work failed: {e}"));
        }
        if let Some(done) = done {
            let _g = unsafe { &*ctx }.enter(app);
            unsafe { done(ctx, user) };
        }
    })
}

/// `ccl_run_background` whose `done(app, error, user)` is told when the
/// work failed (`error` is not NULL), and whose `user` is freed with
/// `free_user` (may be NULL) exactly once: after `done`, or when `done`
/// cannot run because the app was freed (then on the thread that finds
/// out).  With a NULL `done` a failure is reported as
/// `ccl_run_background` does.  On an error `user` stays the caller's.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_run_background_ex(
    app: *mut CclApp,
    work: CclWorkFn,
    done: CclDoneFn,
    user: *mut c_void,
    free_user: CclFreeFn,
) -> i32 {
    start_background(
        app,
        work,
        user,
        free_user,
        move |app, ctx, error, user| match (done, error) {
            (Some(done), error) => {
                let error = error.map(|e| CString::new(e.replace('\0', " ")).unwrap_or_default());
                let _g = unsafe { &*ctx }.enter(app);
                unsafe {
                    done(
                        ctx,
                        error.as_ref().map_or(std::ptr::null(), |e| e.as_ptr()),
                        user,
                    )
                };
            }
            (None, Some(e)) => app.handle_exception(format!("background work failed: {e}")),
            (None, None) => {}
        },
    )
}

/// Task bar progress of `form` (Windows; elsewhere nothing happens):
/// `state` 0 none, 1 indeterminate, 2 normal, 3 error, 4 paused;
/// `completed` of `total`.
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_set_taskbar_progress(
    app: *mut CclApp,
    form: u64,
    state: i32,
    completed: u64,
    total: u64,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        use ccl_core::taskbar::{TaskbarProgress, TaskbarState};
        let state = match state {
            0 => TaskbarState::None,
            1 => TaskbarState::Indeterminate,
            2 => TaskbarState::Normal,
            3 => TaskbarState::Error,
            4 => TaskbarState::Paused,
            _ => {
                set_error(format!("taskbar state {state} is not 0..4"));
                return Err(CCL_E_ARG);
            }
        };
        c.app().set_taskbar_progress(
            ComponentId::from_bits(form),
            TaskbarProgress {
                state,
                completed: completed.min(total),
                total,
            },
        );
        Ok(CCL_OK)
    })
}

/// `WIDTHxHEIGHT[@SCALE]` (device pixels) of the headless Skia screen; 720x1280@2 when absent or malformed.
#[cfg(all(feature = "skia", not(target_os = "android")))]
pub fn skia_headless_size(text: Option<&str>) -> (i32, i32, f32) {
    let parse = |t: &str| -> Option<(i32, i32, f32)> {
        let (dims, scale) = t.split_once('@').map_or((t, "1"), |(d, s)| (d, s));
        let (w, h) = dims.split_once('x')?;
        Some((
            w.trim().parse().ok()?,
            h.trim().parse().ok()?,
            scale.trim().parse().ok()?,
        ))
    };
    text.and_then(parse)
        .filter(|&(w, h, s)| w > 0 && h > 0 && s > 0.0)
        .unwrap_or((720, 1280, 2.0))
}

/// Android: this library is the app's activity (`android.app.lib_name` = `ccl`).  `android_main` keeps
/// the `AndroidApp` for the Skia widgetset (`ccl_app_new`), loads the program's own library (`libapp.so`,
/// built with the NDK and linked against this one) and calls its exported `int ccl_app_main(void)` on this thread.
#[cfg(all(feature = "skia", target_os = "android"))]
mod android_glue {
    use std::ffi::{CStr, c_void};
    use std::sync::OnceLock;

    use ccl_core::widgetsets::skia::AndroidApp;

    static APP: OnceLock<AndroidApp> = OnceLock::new();

    pub fn app() -> Option<AndroidApp> {
        APP.get().cloned()
    }

    /// The program's library, next to this one in the APK.
    const PROGRAM_LIB: &CStr = c"libapp.so";
    const ENTRY: &CStr = c"ccl_app_main";

    #[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
    fn android_main(android: AndroidApp) {
        ccl_core::widgetsets::skia::android::redirect_stdio_to_logcat("ccl");
        let _ = APP.set(android);
        unsafe {
            let lib = libc::dlopen(PROGRAM_LIB.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if lib.is_null() {
                let e = libc::dlerror();
                let msg = if e.is_null() {
                    "?".into()
                } else {
                    CStr::from_ptr(e).to_string_lossy().into_owned()
                };
                eprintln!("ccl: cannot load {}: {msg}", PROGRAM_LIB.to_string_lossy());
                return;
            }
            let entry = libc::dlsym(lib, ENTRY.as_ptr());
            if entry.is_null() {
                eprintln!(
                    "ccl: {} has no {}",
                    PROGRAM_LIB.to_string_lossy(),
                    ENTRY.to_string_lossy()
                );
                return;
            }
            let entry: unsafe extern "C" fn() -> i32 =
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(entry);
            let code = entry();
            eprintln!("ccl: ccl_app_main returned {code}");
        }
    }
}

#[cfg(all(test, feature = "skia", not(target_os = "android")))]
mod skia_tests {
    use super::skia_headless_size;

    #[test]
    fn headless_size_parses() {
        assert_eq!(skia_headless_size(Some("360x640@2.5")), (360, 640, 2.5));
        assert_eq!(skia_headless_size(Some("800x600")), (800, 600, 1.0));
        assert_eq!(skia_headless_size(Some("bad")), (720, 1280, 2.0));
        assert_eq!(skia_headless_size(Some("0x5")), (720, 1280, 2.0));
        assert_eq!(skia_headless_size(None), (720, 1280, 2.0));
    }
}

/// A popup menu of `items` (separated by newlines; a `-` line is a separator) at the screen point (`x`, `y`) (negative:
/// where the pointer or finger is); the index chosen is stored in `*chosen` (-1: dismissed).
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_popup_menu(
    app: *mut CclApp,
    items: *const c_char,
    x: i32,
    y: i32,
    chosen: *mut i32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let items = unsafe { cstr(items) }.ok_or(CCL_E_ARG)?;
        let a = c.app();
        let menu = a.create::<ccl_core::menus::PopupMenu>(None);
        let mid = menu.id();
        let mut ids = Vec::new();
        for line in items.split('\n') {
            ids.push(a.create_menu_item(None, mid, line).id());
        }
        let at = if x < 0 || y < 0 {
            a.cursor_pos()
        } else {
            ccl_core::types::Point::new(x, y)
        };
        let picked = a.popup_menu(mid, at);
        if let Some(out) = unsafe { chosen.as_mut() } {
            *out = picked
                .and_then(|p| ids.iter().position(|i| *i == p))
                .map_or(-1, |i| i as i32);
        }
        a.destroy(mid);
        Ok(CCL_OK)
    })
}

/// Whether the Material look is dark now (1) or light (0).
#[cfg(feature = "material")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_material_is_dark(app: *mut CclApp) -> i32 {
    call(app, |_c| Ok(i32::from(ccl_core::styles::is_dark())))
}

/// A callback without arguments (a snackbar's action); `user` is the pointer given with it.
pub type CclActionFn = Option<unsafe extern "C" fn(user: *mut c_void)>;

/// Skia widgetset: shows a snackbar (`action` may be null); `on_action(user)` runs when the action is tapped.
/// `CCL_E_UNSUPPORTED` when the app's widgetset has no snackbars.
#[cfg(feature = "skia")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_snackbar(
    app: *mut CclApp,
    text: *const c_char,
    action: *const c_char,
    on_action: CclActionFn,
    user: *mut c_void,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let text = unsafe { cstr(text) }.ok_or(CCL_E_ARG)?;
        let action = unsafe { cstr(action) }.filter(|a| !a.is_empty());
        let (ctx, user) = (app as usize, user as usize);
        // The tap arrives inside the widgetset, with no app to enter: queue
        // the call so it runs as a job does, entered (`ccl_app_free` from
        // it fails) and with the app free to use.
        let sender = c.app_ref().sender();
        let cb: Option<Box<dyn FnOnce()>> = on_action.map(|f| {
            Box::new(move || {
                sender.queue(move |app: &mut App| {
                    let c = unsafe { &*(ctx as *const CclApp) };
                    let _g = c.enter(app);
                    unsafe { f(user as *mut c_void) };
                });
            }) as Box<dyn FnOnce()>
        });
        if ccl_core::widgetsets::skia::snackbar(c.app(), text, action, cb) {
            Ok(CCL_OK)
        } else {
            Err(CCL_E_UNSUPPORTED)
        }
    })
}

/// Skia widgetset: a modal bottom sheet listing `items` (separated by newlines); the index chosen is stored in `*chosen`
/// (-1: dismissed).
#[cfg(feature = "skia")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_bottom_sheet(
    app: *mut CclApp,
    title: *const c_char,
    items: *const c_char,
    chosen: *mut i32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let title = unsafe { cstr(title) }.unwrap_or("");
        let items = unsafe { cstr(items) }.ok_or(CCL_E_ARG)?;
        let list: Vec<&str> = items.split('\n').collect();
        let r = ccl_core::widgetsets::skia::bottom_sheet(c.app(), title, &list);
        if let Some(out) = unsafe { chosen.as_mut() } {
            *out = r.map_or(-1, |i| i as i32);
        }
        Ok(CCL_OK)
    })
}

/// Skia widgetset: the Material date picker, starting at `year`-`month`-`day` (0: today); the date chosen goes to `ymd[0..3]`
/// and 1 is returned, or 0 when it was canceled.
#[cfg(feature = "skia")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_date_picker(
    app: *mut CclApp,
    year: i32,
    month: i32,
    day: i32,
    ymd: *mut i32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        let initial = if year == 0 {
            ccl_core::widgetsets::skia::platform::today()
        } else {
            (year, month.clamp(1, 12) as u32, day.clamp(1, 31) as u32)
        };
        match ccl_core::widgetsets::skia::date_picker(c.app(), initial, None, None) {
            Some((y, m, d)) => {
                if !ymd.is_null() {
                    unsafe {
                        *ymd = y;
                        *ymd.add(1) = m as i32;
                        *ymd.add(2) = d as i32;
                    }
                }
                Ok(1)
            }
            None => Ok(0),
        }
    })
}

/// Skia widgetset: the Material time picker, starting at `hour`:`minute`; the time chosen goes to `hm[0..2]` and 1 is
/// returned, or 0 when it was canceled.
#[cfg(feature = "skia")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_time_picker(
    app: *mut CclApp,
    hour: i32,
    minute: i32,
    is24: i32,
    hm: *mut i32,
) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        match ccl_core::widgetsets::skia::time_picker(
            c.app(),
            hour.clamp(0, 23) as u32,
            minute.clamp(0, 59) as u32,
            is24 != 0,
        ) {
            Some((h, m)) => {
                if !hm.is_null() {
                    unsafe {
                        *hm = h as i32;
                        *hm.add(1) = m as i32;
                    }
                }
                Ok(1)
            }
            None => Ok(0),
        }
    })
}

/// Switches the Material look (Skia widgetset, feature `material`) between light (`dark` = 0) and dark.
#[cfg(feature = "material")]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_material_dark(app: *mut CclApp, dark: i32) -> i32 {
    call(app, |c| {
        not_painting(c)?;
        ccl_core::material::install(c.app(), dark != 0);
        Ok(CCL_OK)
    })
}

// Without the feature the function still exists and says why it cannot work
// (as `build.rs` does for classes), instead of failing at link time.

/// Without feature `material`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "material"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_material_is_dark(app: *mut CclApp) -> i32 {
    call(app, |_c| {
        set_error("ccl_material_is_dark needs a runtime built with the material feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

/// Without feature `material`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "material"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_material_dark(app: *mut CclApp, _dark: i32) -> i32 {
    call(app, |_c| {
        set_error("ccl_material_dark needs a runtime built with the material feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

/// Without feature `skia`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "skia"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_snackbar(
    app: *mut CclApp,
    _text: *const c_char,
    _action: *const c_char,
    _on_action: CclActionFn,
    _user: *mut c_void,
) -> i32 {
    call(app, |_c| {
        set_error("ccl_snackbar needs a runtime built with the skia feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

/// Without feature `skia`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "skia"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_bottom_sheet(
    app: *mut CclApp,
    _title: *const c_char,
    _items: *const c_char,
    _chosen: *mut i32,
) -> i32 {
    call(app, |_c| {
        set_error("ccl_bottom_sheet needs a runtime built with the skia feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

/// Without feature `skia`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "skia"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_date_picker(
    app: *mut CclApp,
    _year: i32,
    _month: i32,
    _day: i32,
    _ymd: *mut i32,
) -> i32 {
    call(app, |_c| {
        set_error("ccl_date_picker needs a runtime built with the skia feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

/// Without feature `skia`: `CCL_E_UNSUPPORTED`.
#[cfg(not(feature = "skia"))]
#[cfg_attr(not(feature = "static-link"), unsafe(no_mangle))]
pub unsafe extern "C" fn ccl_time_picker(
    app: *mut CclApp,
    _hour: i32,
    _minute: i32,
    _is24: i32,
    _hm: *mut i32,
) -> i32 {
    call(app, |_c| {
        set_error("ccl_time_picker needs a runtime built with the skia feature");
        Err(CCL_E_UNSUPPORTED)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_abi_version_is_exported() {
        // EXT-28
        assert_eq!(ccl_abi_version(), 1);
        let v = unsafe { std::ffi::CStr::from_ptr(ccl_version()) };
        assert_eq!(v.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_header_declares_every_exported_function() {
        // EXT-27: ccl.h is hand-written; it must not drift from the source.
        let header = include_str!("../include/ccl.h");
        let source = include_str!("lib.rs");
        let mut missing = Vec::new();
        for (at, _) in source.match_indices("extern \"C\" fn ccl_") {
            let name: String = source[at + "extern \"C\" fn ".len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !header.contains(&format!("{name}(")) {
                missing.push(name);
            }
        }
        assert!(missing.is_empty(), "not declared in ccl.h: {missing:?}");
    }

    #[test]
    fn a_frames_methods_are_its_own() {
        let text = "object SearchBox: Frame\r\n  object Button1: Button\r\n    OnClick = Button1Click\r\n    OnExit = nil\r\n    Caption = 'OnClick = x'\r\n  end\r\nend\r\n";
        let q = qualify_frame_methods(text, "SearchBox");
        assert!(
            q.contains("    OnClick = SearchBox_Button1Click\r\n"),
            "{q}"
        );
        assert!(
            q.contains("OnExit = nil")
                && q.contains("Caption = 'OnClick = x'")
                && q.ends_with("end\r\n"),
            "{q}"
        );
        assert_eq!(
            rfm_events(&q)[0],
            (
                "Button".to_string(),
                "OnClick".to_string(),
                "SearchBox_Button1Click".to_string()
            )
        );
    }

    #[test]
    fn rfm_events_skip_items_and_any_text() {
        let text = "object Form1: Form\n  object Bar: StatusBar\n    Panels = <\n      item\n        Text = 'a'\n      end\n      item\n        Text = 'b'\n      end>\n  end\n  object Bar2: StatusBar\n    Panels = <\n      item\n        Text = 'c'\n      end\n    >\n  end\n  object V: ValueListEditor\n    Strings.Strings = (\n      '\u{418}\u{43c}\u{44f}=x'\n      '\u{65e5}\u{672c}=y')\n    OnClick = VClick\n  end\n  OnShow = FormShow\nend\n";
        let ev = rfm_events(text);
        assert_eq!(
            ev,
            [
                (
                    "ValueListEditor".to_string(),
                    "OnClick".to_string(),
                    "VClick".to_string()
                ),
                (
                    "Form".to_string(),
                    "OnShow".to_string(),
                    "FormShow".to_string()
                )
            ]
        );
        assert!(!qualify_frame_methods(text, "F").contains("F_x"));
    }

    #[test]
    fn inherited_forms_and_frames_load_through_the_c_abi() {
        unsafe {
            let app = ccl_app_new(0, c"nogui".as_ptr());
            assert!(!app.is_null());
            assert_eq!(ccl_register_all(app), CCL_OK);
            let base = c"object Form1: Form\n  Caption = 'Base'\n  object Button1: Button\n    Caption = 'One'\n  end\nend\n";
            let heir = c"inherited Form2: Form1\n  inherited Button1: Button\n    Caption = 'Two'\n  end\n  object Edit1: Edit\n  end\nend\n";
            let texts = [base.as_ptr(), heir.as_ptr()];
            let mut form = CCL_NONE;
            assert_eq!(
                ccl_load_form_chain(app, texts.as_ptr(), 2, &mut form),
                CCL_OK,
                "{:?}",
                CStr::from_ptr(ccl_last_error())
            );
            let button = ccl_find(app, form, c"Button1".as_ptr());
            let mut out: *const c_char = std::ptr::null();
            assert_eq!(
                ccl_get_str(app, button, c"Caption".as_ptr(), &mut out),
                CCL_OK
            );
            assert_eq!(CStr::from_ptr(out).to_str().unwrap(), "Two");
            assert_ne!(ccl_find(app, form, c"Edit1".as_ptr()), CCL_NONE);
            assert_eq!(
                CStr::from_ptr(ccl_component_name(app, form))
                    .to_str()
                    .unwrap(),
                "Form2"
            );
            // A frame as a class: a form holds it, its components are inside.
            let frame = c"object SearchBox: Frame\n  object Edit1: Edit\n  end\nend\n";
            assert_eq!(
                ccl_register_frame(app, c"SearchBox".as_ptr(), frame.as_ptr()),
                CCL_OK
            );
            let holder = c"object Form3: Form\n  object SearchBox1: SearchBox\n  end\nend\n";
            let mut f3 = CCL_NONE;
            assert_eq!(
                ccl_load_form(app, holder.as_ptr(), &mut f3),
                CCL_OK,
                "{:?}",
                CStr::from_ptr(ccl_last_error())
            );
            let sb = ccl_find(app, f3, c"SearchBox1".as_ptr());
            assert_ne!(sb, CCL_NONE);
            assert_eq!(ccl_frame_of(app, sb), sb);
            assert_eq!(ccl_frame_of(app, f3), CCL_NONE);
            assert_eq!(ccl_app_free(app), CCL_OK);
        }
    }

    /// What the callbacks of a test saw, on any thread.
    type Log = std::sync::Mutex<Vec<String>>;

    unsafe fn log<'a>(user: *mut c_void) -> &'a Log {
        unsafe { &*(user as *const Log) }
    }

    unsafe extern "C" fn log_args_type(
        _: *mut CclApp,
        _: u64,
        args: *mut CclArgs,
        user: *mut c_void,
    ) {
        let ty = unsafe { CStr::from_ptr(ccl_args_type(args)) }
            .to_str()
            .unwrap();
        unsafe { log(user) }.lock().unwrap().push(ty.to_string());
    }

    #[test]
    fn one_method_handles_events_of_different_types() {
        let seen = Log::default();
        unsafe {
            let app = ccl_app_new(0, c"nogui".as_ptr());
            assert_eq!(ccl_register_all(app), CCL_OK);
            let user = &raw const seen as *mut c_void;
            assert_eq!(
                ccl_register_method(app, c"Any".as_ptr(), Some(log_args_type), user, None),
                CCL_OK
            );
            let rfm = c"object Form1: Form\n  object Button1: Button\n    OnClick = Any\n    OnKeyDown = Any\n  end\n  object Button2: Button\n    OnClick = Any\n  end\nend\n";
            let mut form = CCL_NONE;
            assert_eq!(ccl_load_form(app, rfm.as_ptr(), &mut form), CCL_OK);
            assert_eq!(CStr::from_ptr(ccl_load_warnings(app)).to_str(), Ok(""));
            let b1 = ccl_find(app, form, c"Button1".as_ptr());
            assert_eq!(ccl_click(app, b1), CCL_OK);
            let key = ccl_core::messages::KeyArgs {
                key: None,
                shift: Default::default(),
            };
            (*app).app().dispatch(
                ComponentId::from_bits(b1),
                ccl_core::messages::Message::KeyDown(key),
            );
            assert_eq!(
                ccl_click(app, ccl_find(app, form, c"Button2".as_ptr())),
                CCL_OK
            );
            assert_eq!(ccl_app_free(app), CCL_OK);
        }
        assert_eq!(*seen.lock().unwrap(), ["()", "KeyArgs", "()"]);
    }

    unsafe extern "C-unwind" fn failing_work(_: *mut c_void) {
        panic!("the worker failed");
    }

    fn failing() -> CclWorkFn {
        // As a worker in a language whose errors unwind: the two ABIs call alike.
        Some(unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut c_void),
                unsafe extern "C" fn(*mut c_void),
            >(failing_work)
        })
    }

    unsafe extern "C" fn log_done(_: *mut CclApp, user: *mut c_void) {
        unsafe { log(user) }.lock().unwrap().push("done".into());
    }

    /// Pumps until `seen` has `n` entries (at most 10 s).
    unsafe fn pump_until(app: *mut CclApp, seen: &Log, n: usize) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while seen.lock().unwrap().len() < n && std::time::Instant::now() < end {
            assert_eq!(unsafe { ccl_pump(app, 1) }, CCL_OK);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn a_failed_background_worker_is_reported() {
        let seen = Rc::new(Log::default());
        unsafe {
            let app = ccl_app_new(0, c"nogui".as_ptr());
            let s = seen.clone();
            (*app)
                .app()
                .on_exception
                .add(move |_, e| s.lock().unwrap().push(e.message.clone()));
            let user = Rc::as_ptr(&seen) as *mut c_void;
            assert_eq!(
                ccl_run_background(app, failing(), Some(log_done), user),
                CCL_OK
            );
            pump_until(app, &seen, 2);
            assert_eq!(
                *seen.lock().unwrap(),
                ["background work failed: the worker failed", "done"]
            );
            seen.lock().unwrap().clear();
            assert_eq!(
                ccl_run_background(app, failing(), None, std::ptr::null_mut()),
                CCL_OK
            );
            pump_until(app, &seen, 1);
            assert_eq!(
                *seen.lock().unwrap(),
                ["background work failed: the worker failed"]
            );
            assert_eq!(ccl_app_free(app), CCL_OK);
        }
    }

    unsafe extern "C" fn log_work(user: *mut c_void) {
        unsafe { log(user) }.lock().unwrap().push("work".into());
    }

    unsafe extern "C" fn log_end(_: *mut CclApp, error: *const c_char, user: *mut c_void) {
        let end = if error.is_null() {
            "ok".into()
        } else {
            unsafe { CStr::from_ptr(error) }
                .to_string_lossy()
                .into_owned()
        };
        unsafe { log(user) }.lock().unwrap().push(end);
    }

    /// The `user` of these tests is a `Log` that outlives the app.
    unsafe extern "C" fn log_free(user: *mut c_void) {
        unsafe { log(user) }.lock().unwrap().push("free".into());
    }

    #[test]
    fn background_work_frees_its_user_once_however_it_ends() {
        let run = |work: CclWorkFn, done: CclDoneFn, entries: usize| {
            let seen = Log::default();
            unsafe {
                let app = ccl_app_new(0, c"nogui".as_ptr());
                let user = &raw const seen as *mut c_void;
                assert_eq!(
                    ccl_run_background_ex(app, work, done, user, Some(log_free)),
                    CCL_OK
                );
                pump_until(app, &seen, entries);
                assert_eq!(ccl_app_free(app), CCL_OK);
            }
            seen.into_inner().unwrap()
        };
        assert_eq!(
            run(Some(log_work), Some(log_end), 3),
            ["work", "ok", "free"]
        );
        assert_eq!(
            run(failing(), Some(log_end), 2),
            ["the worker failed", "free"]
        );
        assert_eq!(run(Some(log_work), None, 2), ["work", "free"]);
        // Refused: `user` stays the caller's.
        let seen = Log::default();
        unsafe {
            let app = ccl_app_new(0, c"nogui".as_ptr());
            let user = &raw const seen as *mut c_void;
            assert_eq!(
                ccl_run_background_ex(app, None, Some(log_end), user, Some(log_free)),
                CCL_E_ARG
            );
            assert_eq!(ccl_app_free(app), CCL_OK);
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    static FREED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    unsafe extern "C" fn work_until_the_app_is_gone(user: *mut c_void) {
        let gone = unsafe { Box::from_raw(user as *mut std::sync::mpsc::Receiver<()>) };
        gone.recv().unwrap();
    }

    unsafe extern "C" fn count_free(_: *mut c_void) {
        FREED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn background_work_that_outlives_the_app_frees_its_user() {
        let (gone, wait) = std::sync::mpsc::channel::<()>();
        unsafe {
            let app = ccl_app_new(0, c"nogui".as_ptr());
            let user = Box::into_raw(Box::new(wait)) as *mut c_void;
            assert_eq!(
                ccl_run_background_ex(
                    app,
                    Some(work_until_the_app_is_gone),
                    Some(log_end),
                    user,
                    Some(count_free)
                ),
                CCL_OK
            );
            assert_eq!(ccl_app_free(app), CCL_OK);
        }
        gone.send(()).unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while FREED.load(std::sync::atomic::Ordering::SeqCst) == 0
            && std::time::Instant::now() < end
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(FREED.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
