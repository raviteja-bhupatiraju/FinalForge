//! Startup phase timings: `FINAL_FORGE_STARTUP_TRACE=1` prints, on stderr,
//! the time since the process started and the duration of each phase.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct Trace {
    start: Instant,
    last: Mutex<Instant>,
}

static TRACE: OnceLock<Option<Trace>> = OnceLock::new();

fn trace() -> Option<&'static Trace> {
    TRACE
        .get_or_init(|| {
            std::env::var_os("FINAL_FORGE_STARTUP_TRACE")
                .filter(|v| !v.is_empty() && v != "0")
                .map(|_| {
                    let now = Instant::now();
                    Trace {
                        start: now,
                        last: Mutex::new(now),
                    }
                })
        })
        .as_ref()
}

/// Starts the clock (a no-op unless tracing is on).
pub fn begin() {
    if trace().is_some() {
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        eprintln!("[startup] main() entered at unix time {epoch:.3}");
    }
}

/// Marks the end of the phase called `name`.
pub fn phase(name: &str) {
    // The splash screen follows the same marks (whether or not they are traced).
    crate::splash::phase(name);
    let Some(t) = trace() else { return };
    let now = Instant::now();
    let mut last = t.last.lock().unwrap_or_else(|e| e.into_inner());
    let d = now.duration_since(*last);
    *last = now;
    eprintln!(
        "[startup] {:>8.1} ms  +{:>8.1} ms  {name}",
        now.duration_since(t.start).as_secs_f64() * 1000.0,
        d.as_secs_f64() * 1000.0
    );
}
