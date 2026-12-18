//! The bridge to the Craw program: Craw has no export syntax and no `--lib` build, and a Craw `def` is a
//! closure inside `craw_main`, not a Rust item. So `src/craw_ext.craw` registers its functions here
//! (`export!`, from a `rust:` block) and `src/rust/py_api.rs` calls them by name (`invoke`).
//!
//! Craw values are not `Send` (they use `Rc`), so each thread that calls in gets its own copy of the Craw
//! program: its top level runs once per thread, on that thread's first call, and registers that thread's functions.

use crate::CrawValue;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

thread_local! {
    static FUNCTIONS: RefCell<HashMap<&'static str, CrawValue>> = RefCell::new(HashMap::new());
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

/// Why a call failed.
pub enum Failure {
    /// The function returned `Err(message)`: bad input, as far as the function can tell.
    Rejected(String),
    /// The Craw code failed at run time (a type error, an index out of range, ...) or the name is not registered.
    Crashed(String),
}

/// Called by `export!`.
pub fn register(name: &'static str, function: CrawValue) {
    FUNCTIONS.with(|f| f.borrow_mut().insert(name, function));
}

/// `registry::export!(word_count, stats, ...)`, written once in the `rust:` block of `src/craw_ext.craw`: registers
/// each Craw function under its own name. This is a Rust macro because a Craw `macro` or `template` cannot do it
/// (fixed number of arguments, no way to turn a name into a string, and nothing is substituted inside a `rust:` block).
macro_rules! export {
    ($($function:ident),* $(,)?) => {
        $( $crate::registry::register(stringify!($function), $function.clone()); )*
    };
}
pub(crate) use export;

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

/// Calls the Craw function `name`; an `Ok(v)` result is unwrapped to `v`.
pub fn invoke(name: &str, args: Vec<CrawValue>) -> Result<CrawValue, Failure> {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        load();
        let function = FUNCTIONS
            .with(|f| f.borrow().get(name).cloned())
            .ok_or_else(|| Failure::Crashed(format!("{name} is not registered in src/craw_ext.craw")))?;
        match crate::craw_driver(crate::craw_call(function, args)) {
            CrawValue::Expected(Ok(value)) => Ok(*value),
            CrawValue::Expected(Err(message)) => Err(Failure::Rejected(message)),
            value => Ok(value),
        }
    }));
    outcome.unwrap_or_else(|payload| Err(Failure::Crashed(panic_message(payload))))
}
