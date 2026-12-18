//! Helpers shared by the `core_*` tests.

use std::time::Duration;

/// Runs `f` on another thread so that a hang fails the test instead of
/// blocking the run.
pub(crate) fn with_timeout<R: Send + 'static, F: FnOnce() -> R + Send + 'static>(
    secs: u64,
    f: F,
) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(secs))
        .expect("timed out (hang) or panicked")
}
