//! The C ABI of the library: every `#[unsafe(no_mangle)] pub extern "C" fn` here is a symbol of the
//! .dll / .so. Craw has no export syntax and no `--lib` build, so this module is the bridge:
//!
//! * `src/mathlib.craw` registers its functions here (`export!`, from a `rust:` block);
//! * a C function converts its arguments to `CrawValue`s, calls the registered function and
//!   converts the result back (`invoke`);
//! * every function returns a status (0 = ok, 1 = failed; see `mathlib_last_error`) and writes its
//!   result through an out-pointer, so no result value doubles as an error marker.
//!
//! Craw values are not `Send` (they use `Rc`), so each thread that calls the library gets its own copy
//! of the Craw program (its top level runs once per thread, on that thread's first call), its own
//! registered functions, its own handles and its own last error. Handles belong to the thread that made them.
//!
//! Safety contract for callers (the same as for any C library): pointers must be valid for the
//! stated length, text must be NUL-terminated UTF-8, and a handle or string is freed exactly once.

use crate::CrawValue;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

/// Per-thread state: the Craw program's functions, the opaque handles and the last error.
#[derive(Default)]
struct State {
    functions: HashMap<&'static str, CrawValue>,
    handles: HashMap<u64, CrawValue>,
    next_handle: u64,
    last_error: CString,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

/// Called by `export!`.
pub fn register(name: &'static str, function: CrawValue) {
    STATE.with(|s| s.borrow_mut().functions.insert(name, function));
}

/// `c_api::export!(add, fib, ...)`, written once in the `rust:` block of `src/mathlib.craw`: registers each Craw
/// function under its own name. This is a Rust macro because a Craw `macro` or `template` cannot do it (fixed
/// number of arguments, no way to turn a name into a string, and nothing is substituted inside a `rust:` block).
macro_rules! export {
    ($($function:ident),* $(,)?) => {
        $( $crate::c_api::register(stringify!($function), $function.clone()); )*
    };
}
pub(crate) use export;

// ---- Craw values <-> Rust ----------------------------------------------------------------------

type Outcome<T> = Result<T, String>;

fn int(value: CrawValue) -> Outcome<i64> {
    match value {
        CrawValue::Int(n) => Ok(n),
        other => Err(format!("expected an Int result, got {other:?}")),
    }
}

fn float(value: CrawValue) -> Outcome<f64> {
    match value {
        CrawValue::Float(x) => Ok(x),
        CrawValue::Int(n) => Ok(n as f64),
        other => Err(format!("expected a Float result, got {other:?}")),
    }
}

fn boolean(value: CrawValue) -> Outcome<bool> {
    match value {
        CrawValue::Bool(b) => Ok(b),
        other => Err(format!("expected a Bool result, got {other:?}")),
    }
}

fn text(value: CrawValue) -> Outcome<String> {
    match value {
        CrawValue::String(s) => Ok((*s).clone()),
        other => Err(format!("expected a String result, got {other:?}")),
    }
}

fn craw_string(s: String) -> CrawValue {
    CrawValue::String(Rc::new(s))
}

fn craw_floats(xs: &[f64]) -> CrawValue {
    CrawValue::List(Rc::new(RefCell::new(xs.iter().map(|&x| CrawValue::Float(x)).collect())))
}

/// The text behind a C string, or an error for NULL or invalid UTF-8.
unsafe fn c_text(p: *const c_char) -> Outcome<String> {
    if p.is_null() {
        return Err("a NULL string".into());
    }
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| "the text is not valid UTF-8".into())
}

unsafe fn c_slice<'a>(p: *const f64, len: usize) -> Outcome<&'a [f64]> {
    match (p.is_null(), len) {
        (true, 0) => Ok(&[]),
        (true, _) => Err("a NULL array with a length".into()),
        _ => Ok(unsafe { std::slice::from_raw_parts(p, len) }),
    }
}

// ---- calling Craw ------------------------------------------------------------------------------

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "the Craw function failed".into())
}

/// Runs the Craw program's top level once on this thread: it registers the functions.
fn load() {
    if !LOADED.replace(true) {
        crate::craw_main();
    }
}

/// Calls the Craw function `name`. A Craw runtime error (a panic in the generated Rust) becomes `Err`.
fn invoke(name: &str, args: Vec<CrawValue>) -> Outcome<CrawValue> {
    catch_unwind(AssertUnwindSafe(|| {
        load();
        let function = STATE
            .with(|s| s.borrow().functions.get(name).cloned())
            .ok_or_else(|| format!("{name} is not registered in src/mathlib.craw"))?;
        Ok(crate::craw_driver(crate::craw_call(function, args)))
    }))
    .unwrap_or_else(|payload| Err(panic_message(payload)))
}

fn set_error(message: String) {
    let clean = message.replace('\0', " ");
    STATE.with(|s| s.borrow_mut().last_error = CString::new(clean).unwrap_or_default());
}

/// Writes `value` to the out-pointer and returns 0, or records the error and returns 1.
unsafe fn finish<T>(result: Outcome<T>, out: *mut T) -> i32 {
    match result {
        Ok(_) if out.is_null() => fail("the out pointer is NULL".into()),
        Ok(value) => {
            unsafe { out.write(value) };
            0
        }
        Err(message) => fail(message),
    }
}

fn fail(message: String) -> i32 {
    set_error(message);
    1
}

// ---- the exported C functions ------------------------------------------------------------------

/// The library's version, "major.minor" of the C ABI; a static string that is never freed.
#[unsafe(no_mangle)]
pub extern "C" fn mathlib_abi_version() -> *const c_char {
    c"1.0".as_ptr()
}

/// The message of the last failed call on this thread (valid until the next call on this thread; do not free it).
#[unsafe(no_mangle)]
pub extern "C" fn mathlib_last_error() -> *const c_char {
    STATE.with(|s| s.borrow().last_error.as_ptr())
}

/// `add(a, b)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_add(a: i64, b: i64, out: *mut i64) -> i32 {
    unsafe { finish(invoke("add", vec![CrawValue::Int(a), CrawValue::Int(b)]).and_then(int), out) }
}

/// `fib(n)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_fib(n: i64, out: *mut i64) -> i32 {
    unsafe { finish(invoke("fib", vec![CrawValue::Int(n)]).and_then(int), out) }
}

/// `is_prime(n)`: writes 1 or 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_is_prime(n: i64, out: *mut i32) -> i32 {
    unsafe { finish(invoke("is_prime", vec![CrawValue::Int(n)]).and_then(boolean).map(i32::from), out) }
}

/// `dot(xs, ys)` of two arrays of `len` doubles each; the arrays are copied into Craw lists.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_dot(xs: *const f64, ys: *const f64, len: usize, out: *mut f64) -> i32 {
    let result = unsafe { c_slice(xs, len).and_then(|a| c_slice(ys, len).map(|b| (a, b))) }
        .and_then(|(a, b)| invoke("dot", vec![craw_floats(a), craw_floats(b)]))
        .and_then(float);
    unsafe { finish(result, out) }
}

/// `shout(text)`: writes a new NUL-terminated string that the caller releases with `mathlib_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_shout(text_in: *const c_char, out: *mut *mut c_char) -> i32 {
    let result = unsafe { c_text(text_in) }
        .and_then(|t| invoke("shout", vec![craw_string(t)]))
        .and_then(text)
        .and_then(|s| CString::new(s).map_err(|_| "the result contains a NUL byte".to_string()))
        .map(CString::into_raw);
    unsafe { finish(result, out) }
}

/// Releases a string returned by this library. NULL is allowed. Only strings from this library, once each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

/// A new counter starting at `start`: writes an opaque handle (never 0). Release it with `mathlib_counter_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_counter_new(start: i64, out: *mut u64) -> i32 {
    let result = invoke("counter_new", vec![CrawValue::Int(start)]).map(|counter| {
        STATE.with(|s| {
            let mut state = s.borrow_mut();
            state.next_handle += 1;
            let handle = state.next_handle;
            state.handles.insert(handle, counter);
            handle
        })
    });
    unsafe { finish(result, out) }
}

/// Adds `by` to the counter and writes its new value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mathlib_counter_add(handle: u64, by: i64, out: *mut i64) -> i32 {
    let result = STATE
        .with(|s| s.borrow().handles.get(&handle).cloned())
        .ok_or_else(|| format!("{handle} is not a live counter handle on this thread"))
        .and_then(|counter| invoke("counter_add", vec![counter, CrawValue::Int(by)]))
        .and_then(int);
    unsafe { finish(result, out) }
}

/// Releases a counter. Returns 0, or 1 for a handle that is not live (already freed, or made on another thread).
#[unsafe(no_mangle)]
pub extern "C" fn mathlib_counter_free(handle: u64) -> i32 {
    match STATE.with(|s| s.borrow_mut().handles.remove(&handle)) {
        Some(_) => 0,
        None => fail(format!("{handle} is not a live counter handle on this thread")),
    }
}
