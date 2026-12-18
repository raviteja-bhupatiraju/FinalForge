//! Faults that must not end the program: a panic in an event handler, a
//! panic inside a window procedure, and a message recursion that would run
//! the stack out.
//!
//! * [`callback`]: the guard every function a widgetset hands to the
//!   system (window and subclass procedures, enumeration callbacks, hooks,
//!   GTK signal handlers) runs its Rust part in.  A panic is caught there,
//!   before it reaches the foreign frames (where Rust would abort the
//!   process), and the callback answers as if CCL were not there (the
//!   default window procedure).  Callbacks nested too deeply, or with too
//!   little stack left, are not dispatched into CCL at all: the default
//!   procedure answers, so a recursion between windows (a message a handler
//!   sends that comes back to it) ends instead of overflowing the stack.
//! * [`catch`]: `Application.Run` and `ShowModal` run each round of their
//!   message loop in it, as the VCL's `Application.HandleException` does: a
//!   panic in an event handler is reported (`OnException`) and the loop
//!   goes on.  The application puts back what it had taken out
//!   (`with_taken`, the widgetset, event handlers) on the way out.
//! * [`take_recovered`]: what was caught in callbacks, for the application
//!   to report on its next round.
//!
//! The cost on the normal path is a thread-local counter, one comparison
//! against the stack limit and the (free unless it unwinds) landing pad of
//! `catch_unwind`.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Native callbacks nested deeper than this are not dispatched into CCL.
/// Ordinary nesting (a message sent while one is handled: a resize, a focus
/// change, a paint) stays far below it.
pub const MAX_CALLBACK_DEPTH: u32 = 200;

/// Of the stack left, at most this much is kept for the system (the default
/// window procedure, kernel callbacks): below it callbacks are not
/// dispatched into CCL.  A quarter of a smaller stack.
pub const STACK_RESERVE: usize = 256 * 1024;

/// The most recovered faults kept for [`take_recovered`].
const MAX_PENDING: usize = 16;

struct Guard {
    /// Native callbacks running on this thread, nested.
    depth: Cell<u32>,
    /// `catch`/`callback` scopes running: a panic now is caught.
    catching: Cell<u32>,
    /// Below this address callbacks are cut off (0: not known yet).
    stack_limit: Cell<usize>,
    /// Below this address not even the default procedure runs.
    stack_critical: Cell<usize>,
    /// A cut off was reported since the last `take_recovered`.
    cut_reported: Cell<bool>,
    /// Callbacks cut off on this thread.
    cut_offs: Cell<u64>,
}

thread_local! {
    static GUARD: Guard = const {
        Guard { depth: Cell::new(0), catching: Cell::new(0), stack_limit: Cell::new(0), stack_critical: Cell::new(0), cut_reported: Cell::new(false), cut_offs: Cell::new(0) }
    };
    static RECOVERED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The address of the current stack frame (near enough).
#[inline(always)]
fn stack_pointer() -> usize {
    let probe = 0u8;
    std::hint::black_box(&probe) as *const u8 as usize
}

#[cfg(windows)]
#[cold]
#[inline(never)]
fn init_stack_limits(g: &Guard) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    let (mut low, mut high) = (0usize, 0usize);
    // SAFETY: two out values.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    let size = high.saturating_sub(low);
    if size == 0 {
        g.stack_limit.set(1);
        return;
    }
    let reserve = (size / 4).min(STACK_RESERVE);
    g.stack_limit.set(low + reserve);
    g.stack_critical.set(low + reserve / 4);
}

#[cfg(not(windows))]
#[cold]
#[inline(never)]
fn init_stack_limits(g: &Guard) {
    // Only the depth limit: 1 is below every stack.
    g.stack_limit.set(1);
}

/// Bytes of stack left above the point where callbacks are cut off
/// (`None`: not known on this platform).
pub fn stack_headroom() -> Option<usize> {
    GUARD.with(|g| {
        if g.stack_limit.get() == 0 {
            init_stack_limits(g);
        }
        let limit = g.stack_limit.get();
        (limit > 1).then(|| stack_pointer().saturating_sub(limit))
    })
}

/// How many callbacks were cut off on this thread (too deep, or too little
/// stack left).
pub fn cut_offs() -> u64 {
    GUARD.with(|g| g.cut_offs.get())
}

/// How deeply native callbacks are nested on this thread now.
pub fn callback_depth() -> u32 {
    GUARD.with(|g| g.depth.get())
}

/// Whether a panic on this thread now would be caught by [`catch`] or
/// [`callback`] (the panic hook writes a recovered report then, without a
/// dialog).
pub fn catching() -> bool {
    GUARD.with(|g| g.catching.get() > 0)
}

/// The message of a panic payload.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into())
}

/// Runs the Rust part of a native callback.  `fallback` answers instead
/// when `body` panics or the callback is nested too deeply (the default
/// window procedure); with almost no stack left the callback returns
/// `R::default()` without calling anything.
#[inline]
pub fn callback<R: Default>(fallback: impl FnOnce() -> R, body: impl FnOnce() -> R) -> R {
    let entered = GUARD.with(|g| {
        let mut limit = g.stack_limit.get();
        if limit == 0 {
            init_stack_limits(g);
            limit = g.stack_limit.get();
        }
        let depth = g.depth.get();
        if depth >= MAX_CALLBACK_DEPTH || stack_pointer() < limit {
            return Err(depth);
        }
        g.depth.set(depth + 1);
        g.catching.set(g.catching.get() + 1);
        Ok(depth)
    });
    let depth = match entered {
        Ok(d) => d,
        Err(d) => return cut_off(d, fallback),
    };
    let r = catch_unwind(AssertUnwindSafe(body));
    GUARD.with(|g| {
        g.depth.set(depth);
        g.catching.set(g.catching.get() - 1);
    });
    match r {
        Ok(v) => v,
        Err(p) => {
            recovered(format!(
                "Internal error in a window message (recovered): {}",
                panic_message(&*p)
            ));
            fallback()
        }
    }
}

#[cold]
#[inline(never)]
fn cut_off<R: Default>(depth: u32, fallback: impl FnOnce() -> R) -> R {
    let critical = GUARD.with(|g| {
        g.cut_offs.set(g.cut_offs.get() + 1);
        let first = !g.cut_reported.replace(true);
        let critical = stack_pointer() < g.stack_critical.get();
        if first {
            let left = stack_pointer().saturating_sub(g.stack_critical.get());
            let text = format!("Message recursion cut off: {depth} nested window messages, {} KB of stack left (a handler sends a message that comes back to it)", left / 1024);
            eprintln!("{text}");
            push_recovered(text);
        }
        critical
    });
    if critical { R::default() } else { fallback() }
}

/// Runs `f`; a panic in it is caught (the panic hook still reports it) and
/// returned as its message.
pub fn catch<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    GUARD.with(|g| g.catching.set(g.catching.get() + 1));
    let r = catch_unwind(AssertUnwindSafe(f));
    GUARD.with(|g| g.catching.set(g.catching.get().saturating_sub(1)));
    r.map_err(|p| panic_message(&*p))
}

/// [`catch`], with the panic's payload (to go on with it).
pub fn catch_payload<R>(f: impl FnOnce() -> R) -> Result<R, Box<dyn std::any::Any + Send>> {
    GUARD.with(|g| g.catching.set(g.catching.get() + 1));
    let r = catch_unwind(AssertUnwindSafe(f));
    GUARD.with(|g| g.catching.set(g.catching.get().saturating_sub(1)));
    r
}

#[cold]
fn recovered(text: String) {
    push_recovered(text);
}

fn push_recovered(text: String) {
    // Never panics here: this runs where a panic would abort.
    RECOVERED.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut()
            && r.len() < MAX_PENDING
        {
            r.push(text);
        }
    });
}

/// The faults caught in callbacks since the last call (the application
/// reports them through `OnException`).
pub fn take_recovered() -> Vec<String> {
    GUARD.with(|g| g.cut_reported.set(false));
    RECOVERED.with(|r| {
        r.try_borrow_mut()
            .map(|mut r| std::mem::take(&mut *r))
            .unwrap_or_default()
    })
}

/// Whether faults are waiting for [`take_recovered`] (cheap: once per
/// message loop round).
pub fn has_recovered() -> bool {
    RECOVERED.with(|r| r.try_borrow().is_ok_and(|r| !r.is_empty()))
}
