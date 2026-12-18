//! The UI-thread stall detector.
//!
//! The IDE's idle handler calls [`heartbeat`] (the loop wakes at least every
//! 50 ms).  A watchdog thread looks at the heartbeat every 20 ms; when the UI
//! thread has not beaten for longer than the threshold it logs one line to
//! standard error with the label of what the thread said it was busy with
//! ([`busy`]; `?` when nothing said), and another when the thread is back
//! with how long it was gone.  No backtraces, and no cost while it is off
//! beyond one relaxed atomic load.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

static START: OnceLock<Instant> = OnceLock::new();
static BEAT_MS: AtomicU64 = AtomicU64::new(0);
static THRESHOLD_MS: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static UI: OnceLock<ThreadId> = OnceLock::new();
static LABELS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static STALLS: Mutex<Vec<Stall>> = Mutex::new(Vec::new());

/// A stall seen: how long and what the UI thread was busy with.
#[derive(Clone, Debug, PartialEq)]
pub struct Stall {
    pub millis: u64,
    pub label: String,
}

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Says that the calling thread is the UI thread.
pub fn mark_ui_thread() {
    let _ = UI.set(std::thread::current().id());
}

pub(super) fn is_ui_thread() -> bool {
    UI.get()
        .is_some_and(|id| *id == std::thread::current().id())
}

/// The threshold, when the watchdog runs.
pub fn threshold() -> Option<Duration> {
    match THRESHOLD_MS.load(Ordering::Relaxed) {
        0 => None,
        ms => Some(Duration::from_millis(ms)),
    }
}

pub fn watchdog_running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// The UI thread is alive (called from its idle handler).
pub fn heartbeat() {
    if RUNNING.load(Ordering::Relaxed) {
        if UI.get().is_none() {
            mark_ui_thread();
        }
        BEAT_MS.store(now_ms(), Ordering::Relaxed);
    }
}

/// While the guard lives the UI thread is busy with `label`.
#[must_use = "the label is dropped with the guard"]
pub struct Busy(bool);

pub fn busy(label: &'static str) -> Busy {
    if !watchdog_running() {
        return Busy(false);
    }
    if let Ok(mut l) = LABELS.lock() {
        l.push(label);
    }
    Busy(true)
}

impl Drop for Busy {
    fn drop(&mut self) {
        if self.0
            && let Ok(mut l) = LABELS.lock()
        {
            l.pop();
        }
    }
}

/// Starts the watchdog (once); a second call only changes the threshold.
pub fn start_watchdog(threshold: Duration) {
    THRESHOLD_MS.store(threshold.as_millis().max(1) as u64, Ordering::Relaxed);
    BEAT_MS.store(now_ms(), Ordering::Relaxed);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("final-forge-stall-watchdog".into())
        .spawn(|| {
            let mut stalled_since: Option<(u64, String)> = None;
            while RUNNING.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
                let (beat, limit) = (
                    BEAT_MS.load(Ordering::Relaxed),
                    THRESHOLD_MS.load(Ordering::Relaxed),
                );
                let age = now_ms().saturating_sub(beat);
                match &mut stalled_since {
                    None if age > limit => {
                        let label = LABELS
                            .lock()
                            .ok()
                            .and_then(|l| l.last().copied())
                            .unwrap_or("?");
                        eprintln!(
                            "[stall] UI thread blocked for more than {limit} ms, busy with: {label}"
                        );
                        stalled_since = Some((beat, label.to_string()));
                    }
                    Some((since, label)) if beat != *since => {
                        // It came back: how long it was gone (beat to beat).
                        let total = beat.saturating_sub(*since);
                        eprintln!("[stall] UI thread was blocked {total} ms ({label})");
                        if let Ok(mut s) = STALLS.lock() {
                            s.push(Stall {
                                millis: total,
                                label: std::mem::take(label),
                            });
                            let n = s.len();
                            if n > 500 {
                                s.drain(..n - 500);
                            }
                        }
                        stalled_since = None;
                    }
                    _ => {}
                }
            }
        });
}

pub fn stop_watchdog() {
    RUNNING.store(false, Ordering::SeqCst);
    THRESHOLD_MS.store(0, Ordering::Relaxed);
}

pub fn stalls() -> Vec<Stall> {
    STALLS.lock().map(|s| s.clone()).unwrap_or_default()
}

pub(super) fn reset() {
    if let Ok(mut s) = STALLS.lock() {
        s.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_thread_is_reported_with_its_label() {
        reset();
        mark_ui_thread();
        start_watchdog(Duration::from_millis(60));
        heartbeat();
        {
            let _b = busy("test-block");
            std::thread::sleep(Duration::from_millis(250));
        }
        heartbeat();
        std::thread::sleep(Duration::from_millis(80));
        heartbeat();
        let seen = stalls();
        stop_watchdog();
        assert!(
            seen.iter()
                .any(|s| s.label == "test-block" && s.millis >= 200),
            "{seen:?}"
        );
    }
}
