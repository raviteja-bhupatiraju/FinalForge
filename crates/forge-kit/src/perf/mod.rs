//! Performance tooling: timing spans, the UI-thread stall detector, the
//! Performance report, a synthetic workspace generator and the benchmark
//! harness behind the `perf_bench` example (see `bench.rs`).
//!
//! Everything is off until asked for, and cheap when on:
//!
//! * `FINAL_FORGE_PERF=1` records [`span`]s (a name, a count, the total and
//!   the worst time) that the Performance report (Tools > Performance
//!   Report) lists;
//! * `FINAL_FORGE_STALL_MS=100` (or the feature setting `perf.stall_ms`)
//!   starts the stall watchdog, which logs to standard error whenever the UI
//!   thread does not come back to its idle loop within that many
//!   milliseconds, with the label of what it was busy with ([`busy`]).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

// `bench` and `feature` open the IDE: they are in the forge-shell crate.
pub mod index;
pub mod stall;
pub mod synth;

pub use stall::{
    Busy, busy, heartbeat, mark_ui_thread, start_watchdog, stop_watchdog, watchdog_running,
};

static ENABLED: AtomicBool = AtomicBool::new(false);
static STATS: Mutex<BTreeMap<&'static str, Stat>> = Mutex::new(BTreeMap::new());

/// What one label measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stat {
    pub count: u64,
    pub total: Duration,
    pub max: Duration,
    pub last: Duration,
    /// Runs on the UI thread that took longer than the stall threshold.
    pub stalls: u64,
}

/// Turns span recording on or off.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Reads `FINAL_FORGE_PERF` and `FINAL_FORGE_STALL_MS`.
pub fn init_from_env() {
    if std::env::var("FINAL_FORGE_PERF").is_ok_and(|v| !v.is_empty() && v != "0") {
        set_enabled(true);
    }
    if let Some(ms) = std::env::var("FINAL_FORGE_STALL_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
    {
        set_enabled(true);
        start_watchdog(Duration::from_millis(ms));
    }
}

/// A running measurement; records itself when dropped.
#[must_use = "a span measures until it is dropped"]
pub struct Span {
    label: &'static str,
    start: Option<Instant>,
}

/// Measures until the returned guard is dropped.  Does nothing (no clock
/// read) while recording is off, unless the stall watchdog is running.
pub fn span(label: &'static str) -> Span {
    Span {
        label,
        start: (enabled() || watchdog_running()).then(Instant::now),
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            record(self.label, start.elapsed());
        }
    }
}

/// Adds one run of `label` that took `d`.
pub fn record(label: &'static str, d: Duration) {
    let stalled = stall::is_ui_thread() && stall::threshold().is_some_and(|t| d >= t);
    if stalled {
        eprintln!("[perf] UI thread: {label} took {} ms", d.as_millis());
    }
    if let Ok(mut m) = STATS.lock() {
        let s = m.entry(label).or_default();
        s.count += 1;
        s.total += d;
        s.last = d;
        s.max = s.max.max(d);
        s.stalls += stalled as u64;
    }
}

/// Runs `f`, recording it as `label`.
pub fn timed<T>(label: &'static str, f: impl FnOnce() -> T) -> T {
    let _s = span(label);
    f()
}

/// The recorded labels, slowest total first.
pub fn stats() -> Vec<(&'static str, Stat)> {
    let mut v: Vec<_> = STATS
        .lock()
        .map(|m| m.iter().map(|(k, s)| (*k, *s)).collect())
        .unwrap_or_default();
    v.sort_by_key(|e| std::cmp::Reverse(e.1.total));
    v
}

pub fn reset() {
    if let Ok(mut m) = STATS.lock() {
        m.clear();
    }
    stall::reset();
}

/// The resident set size of this process in KiB (Linux; 0 elsewhere).
pub fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("VmRSS:")
                    .and_then(|r| r.trim().trim_end_matches("kB").trim().parse().ok())
            })
        })
        .unwrap_or(0)
}

/// The text of the Performance report: the process, the recorded spans and
/// the UI-thread stalls seen.
pub fn report() -> String {
    let mut s = String::new();
    s.push_str("Final Forge performance report\n==============================\n\n");
    s.push_str(&format!(
        "Recording: {}   Stall watchdog: {}\n",
        if enabled() {
            "on"
        } else {
            "off (set FINAL_FORGE_PERF=1)"
        },
        match stall::threshold() {
            Some(t) => format!("on, threshold {} ms", t.as_millis()),
            None => "off (set FINAL_FORGE_STALL_MS=100 or the setting perf.stall_ms)".into(),
        }
    ));
    s.push_str(&format!(
        "Resident memory: {:.1} MB   Threads: {}\n",
        rss_kb() as f64 / 1024.0,
        thread_count()
    ));
    if let Some(w) = inotify_watches() {
        s.push_str(&format!("inotify: {w} watches allowed per user\n"));
    }
    s.push_str("\nTimed operations (slowest total first)\n");
    let st = stats();
    if st.is_empty() {
        s.push_str("  none recorded yet\n");
    }
    s.push_str(&format!(
        "  {:<28} {:>7} {:>10} {:>10} {:>10} {:>7}\n",
        "operation", "count", "total ms", "avg ms", "max ms", "stalls"
    ));
    for (label, x) in st {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        s.push_str(&format!(
            "  {:<28} {:>7} {:>10.1} {:>10.2} {:>10.1} {:>7}\n",
            label,
            x.count,
            ms(x.total),
            ms(x.total) / x.count.max(1) as f64,
            ms(x.max),
            x.stalls
        ));
    }
    let stalls = stall::stalls();
    s.push_str(&format!(
        "\nUI-thread stalls ({} seen, newest last)\n",
        stalls.len()
    ));
    for st in stalls.iter().rev().take(40).rev() {
        s.push_str(&format!("  {:>6} ms  in {}\n", st.millis, st.label));
    }
    s
}

fn thread_count() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("Threads:")
                    .and_then(|r| r.trim().parse().ok())
            })
        })
        .unwrap_or(0)
}

/// `fs.inotify.max_user_watches` (Linux).
pub fn inotify_watches() -> Option<u64> {
    std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_add_up_and_the_report_lists_them() {
        set_enabled(true);
        {
            let _s = span("perf-test-op");
            std::thread::sleep(Duration::from_millis(5));
        }
        timed("perf-test-op", || ());
        let (_, s) = stats()
            .into_iter()
            .find(|(k, _)| *k == "perf-test-op")
            .unwrap();
        assert_eq!(s.count, 2);
        assert!(s.max >= Duration::from_millis(5));
        assert!(report().contains("perf-test-op"));
    }
}
