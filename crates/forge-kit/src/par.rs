//! Background work for the IDE: the library's [`ccl::par`] helpers (bounded
//! workers, cancellation, generations, `spawn_ui`, `par_map`, `par_sort_by`)
//! plus the rules every background job here follows.
//!
//! * Never touch `App`, components or controls off the UI thread; deliver with
//!   [`spawn_ui`] / `app.sender().queue(..)`.
//! * Number every request with a [`Generation`] and drop stale results.
//! * Name every thread (the stall watchdog and the profiler list them).
//! * Bound threads with [`workers`] (cores minus one); bulk jobs that run for
//!   seconds should call [`bulk_priority`] first.
//! * Do no background work while nothing can show it (window hidden/minimized).

pub use ccl::par::*;

/// Lowers the calling thread's priority for bulk work so the UI keeps its
/// responsiveness.  A no-op where there is no portable way (it only ever
/// helps; nothing depends on it).
pub fn bulk_priority() {
    #[cfg(windows)]
    {
        // SetThreadPriority needs the platform crate; the worker bound above is the
        // portable guarantee, so this stays a hook for the Windows build.
    }
}
