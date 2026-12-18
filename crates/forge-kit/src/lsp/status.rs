//! What the status bar's language-server panel says, and when: a pure state machine over the
//! client's [`LspEvent`]s and the clock, so the sequence (starting, ready, indexing, no answer,
//! crashed) is the same for every server and can be tested without a window.

use std::time::{Duration, Instant};

use super::LspEvent;

/// A server that has not answered `initialize` after this long is reported (the panel says so and
/// the Output pane gets the server's own words), so the panel never sits on "starting" silently.
pub const NO_ANSWER_AFTER: Duration = Duration::from_secs(10);

/// rust-analyzer must stay quiescent with no work running this long before the panel says "ready":
/// it is quiescent for a moment between its phases (fetching, build scripts, proc-macros, indexing),
/// and a blip is not "ready".
pub const READY_DEBOUNCE: Duration = Duration::from_millis(750);

/// A rust-analyzer that never reports loading anything (no project) is believed after this long.
pub const LOAD_GRACE: Duration = Duration::from_secs(8);

/// Why a session is not running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The process exited (and was not restarted).
    Crashed,
    /// It runs, but did not answer `initialize` in [`NO_ANSWER_AFTER`].
    NoAnswer,
    /// The program is not installed.
    NotFound,
    /// The process could not be started (a missing library, a blocked or unreadable file).
    CouldNotStart,
}

/// What the panel says of one running job: rust-analyzer's own titles name its phases in its own
/// words ("Roots Scanned 14/16: /long/path"), so the panel gives the plain phase and drops the path.
fn phase_words(
    token: &str,
    title: Option<&str>,
    message: Option<&str>,
) -> (String, Option<String>) {
    let title = title.unwrap_or_default();
    if !token.starts_with("rustAnalyzer/") {
        return (title.to_string(), message.map(Into::into));
    }
    let count = |m: Option<&str>| {
        m.and_then(|m| m.split(':').next())
            .map(str::trim)
            .filter(|m| !m.is_empty() && !m.starts_with(['/', '\\']))
            .map(Into::into)
    };
    match title {
        "Fetching" => ("Fetching metadata".into(), None),
        t if t.starts_with("Roots Scanned") => ("Scanning files".into(), count(message)),
        "Building compile-time-deps" => ("Building build scripts".into(), None),
        "Building CrateGraph" => ("Building crate graph".into(), None),
        t => (t.to_string(), count(message)),
    }
}

/// The facts the panel's text is made of.
#[derive(Debug, Default)]
pub struct StatusView {
    /// Running work (`$/progress`), by token.
    pub progress: Vec<(String, String)>,
    /// The server says it loaded the project (rust-analyzer), or is initialized (every other server).
    pub quiescent: bool,
    /// `experimental/serverStatus` health.
    pub health: String,
    /// `initialize` was answered.
    pub ready: bool,
    /// When the process was started.
    pub started: Option<Instant>,
    pub stopped: Option<Stopped>,
    /// rust-analyzer (the model waits for its loading phases); set by [`apply`](Self::apply).
    gated: bool,
    /// Since when it has been quiescent with no work running.
    settled_since: Option<Instant>,
    /// It reported loading work (`rustAnalyzer/...` progress) since it started.
    load_seen: bool,
    /// When `initialize` was answered.
    ready_since: Option<Instant>,
    /// [`became_ready`](Self::became_ready) has said so.
    announced: bool,
}

impl StatusView {
    /// A server was (re)started now.
    pub fn restart(&mut self, now: Instant) {
        *self = StatusView {
            started: Some(now),
            ..StatusView::default()
        };
    }

    /// No server: nothing is loaded.
    pub fn clear(&mut self) {
        *self = StatusView::default();
    }

    /// The client's news.  `rust`: only rust-analyzer says when it has loaded the project
    /// (`experimental/serverStatus`); another server is ready once it is initialized.
    pub fn apply(&mut self, ev: &LspEvent, rust: bool) {
        self.apply_at(ev, rust, Instant::now());
    }

    /// [`apply`](Self::apply) at the time `now` (what the sequence tests use).
    pub fn apply_at(&mut self, ev: &LspEvent, rust: bool, now: Instant) {
        self.gated = rust;
        match ev {
            LspEvent::Ready => {
                self.ready = true;
                self.ready_since = Some(now);
                self.stopped = None;
                if !rust {
                    self.quiescent = true;
                }
            }
            LspEvent::Status {
                health, quiescent, ..
            } => {
                self.quiescent = *quiescent;
                self.health = health.clone();
            }
            LspEvent::Progress {
                token,
                title,
                message,
                percentage,
                done,
            } => {
                self.progress.retain(|(t, _)| t != token);
                if !done {
                    if token.starts_with("rustAnalyzer/") {
                        self.load_seen = true;
                    }
                    let (title, message) = phase_words(token, title.as_deref(), message.as_deref());
                    let mut text = title;
                    if let Some(m) = message {
                        text = if text.is_empty() {
                            m
                        } else {
                            format!("{text} {m}")
                        };
                    }
                    if let Some(p) = percentage {
                        text = format!("{text} {p}%");
                    }
                    self.progress.push((token.clone(), text));
                }
            }
            LspEvent::Exited(_) => {
                self.progress.clear();
                self.ready = false;
            }
            _ => {}
        }
        if self.quiescent && self.progress.is_empty() {
            self.settled_since.get_or_insert(now);
        } else {
            self.settled_since = None;
        }
    }

    /// The server can really serve the editor.  Another server: it is initialized.  rust-analyzer:
    /// it says it is quiescent, it reported its loading phases (or [`LOAD_GRACE`] passed without
    /// any), no work (fetching, build scripts, proc-macros, indexing, checking) is running, and all
    /// that has held for [`READY_DEBOUNCE`], so a quiescent blip between phases is not "ready".
    pub fn is_ready(&self, now: Instant) -> bool {
        if !self.quiescent || !self.progress.is_empty() {
            return false;
        }
        if !self.gated {
            return true;
        }
        let waited =
            |t: Option<Instant>, d: Duration| t.is_some_and(|t| now.duration_since(t) >= d);
        waited(self.settled_since, READY_DEBOUNCE)
            && (self.load_seen || waited(self.ready_since, LOAD_GRACE))
    }

    /// True once each time [`is_ready`](Self::is_ready) turns true (the editor asks again for what
    /// the server answered empty while loading).
    pub fn became_ready(&mut self, now: Instant) -> bool {
        let ready = self.is_ready(now);
        let first = ready && !self.announced;
        self.announced = ready;
        first
    }

    /// The clock ran: whether the server has been silent for too long (once; the state then says so).
    pub fn watchdog(&mut self, now: Instant) -> bool {
        match self.started {
            Some(t)
                if !self.ready
                    && self.stopped.is_none()
                    && now.duration_since(t) >= NO_ANSWER_AFTER =>
            {
                self.stopped = Some(Stopped::NoAnswer);
                true
            }
            _ => false,
        }
    }

    /// The panel's text for server `name`.
    pub fn text(&self, name: &str, now: Instant) -> String {
        match self.stopped {
            Some(Stopped::Crashed) => return format!("{name}: crashed (click to restart)"),
            Some(Stopped::NoAnswer) => return format!("{name}: no answer (click to see the log)"),
            Some(Stopped::NotFound) => {
                return format!("{name}: not found (click for install help)");
            }
            Some(Stopped::CouldNotStart) => {
                return format!("{name}: could not start (click to try again)");
            }
            None => {}
        }
        if let Some((_, p)) = self.progress.last() {
            format!("{name}: {p}")
        } else if !self.health.is_empty() && self.health != "ok" {
            format!("{name}: {}", self.health)
        } else if self.is_ready(now) {
            format!("{name}: ready")
        } else if self.ready {
            format!("{name}: loading")
        } else {
            let secs = self.started.map_or(0, |t| now.duration_since(t).as_secs());
            if secs >= 2 {
                format!("{name}: starting... {secs} s")
            } else {
                format!("{name}: starting...")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(done: bool, message: &str) -> LspEvent {
        LspEvent::Progress {
            token: "craw-index".into(),
            title: Some("Indexing Craw files".into()),
            message: Some(message.into()),
            percentage: Some(50),
            done,
        }
    }

    #[test]
    fn a_server_goes_from_starting_through_indexing_to_ready() {
        let t0 = Instant::now();
        let mut v = StatusView::default();
        v.restart(t0);
        assert_eq!(v.text("Craw", t0), "Craw: starting...");
        assert_eq!(
            v.text("Craw", t0 + Duration::from_secs(4)),
            "Craw: starting... 4 s"
        );
        v.apply(&LspEvent::Ready, false);
        assert_eq!(v.text("Craw", t0), "Craw: ready");
        v.apply(&progress(false, "5/10"), false);
        assert_eq!(v.text("Craw", t0), "Craw: Indexing Craw files 5/10 50%");
        v.apply(&progress(true, ""), false);
        assert_eq!(v.text("Craw", t0), "Craw: ready");
    }

    #[test]
    fn rust_analyzer_is_loading_until_it_says_it_is_quiescent() {
        let mut v = StatusView::default();
        v.restart(Instant::now());
        let t0 = Instant::now();
        v.apply_at(&LspEvent::Ready, true, t0);
        assert_eq!(v.text("rust-analyzer", t0), "rust-analyzer: loading");
        v.apply_at(&status(true), true, t0);
        // Quiescent, but nothing was loaded yet and the debounce has not passed.
        assert_eq!(v.text("rust-analyzer", t0), "rust-analyzer: loading");
        // A server that reports no loading phase at all is believed after the grace.
        let later = t0 + LOAD_GRACE + READY_DEBOUNCE;
        assert_eq!(v.text("rust-analyzer", later), "rust-analyzer: ready");
    }

    fn status(quiescent: bool) -> LspEvent {
        LspEvent::Status {
            health: "ok".into(),
            quiescent,
            message: None,
        }
    }

    fn ra(token: &str, title: &str, message: Option<&str>, done: bool) -> LspEvent {
        LspEvent::Progress {
            token: format!("rustAnalyzer/{token}"),
            title: Some(title.into()),
            message: message.map(Into::into),
            percentage: None,
            done,
        }
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn an_early_quiescent_blip_does_not_read_ready() {
        let t0 = Instant::now();
        let mut v = StatusView::default();
        v.restart(t0);
        v.apply_at(&LspEvent::Ready, true, t0);
        // quiescent before the workspace fetch even began
        v.apply_at(&status(true), true, at(t0, 10));
        assert_eq!(
            v.text("rust-analyzer", at(t0, 500)),
            "rust-analyzer: loading"
        );
        v.apply_at(&status(false), true, at(t0, 600));
        v.apply_at(&ra("Fetching", "Fetching", None, false), true, at(t0, 610));
        assert_eq!(
            v.text("rust-analyzer", at(t0, 700)),
            "rust-analyzer: Fetching metadata"
        );
        // Quiescent between phases (progress ended, next not begun): still not ready.
        v.apply_at(&ra("Fetching", "Fetching", None, true), true, at(t0, 800));
        v.apply_at(&status(true), true, at(t0, 801));
        assert_eq!(
            v.text("rust-analyzer", at(t0, 900)),
            "rust-analyzer: loading"
        );
        assert!(!v.became_ready(at(t0, 900)));
        v.apply_at(&status(false), true, at(t0, 950));
        v.apply_at(
            &ra(
                "Building compile-time-deps",
                "Building compile-time-deps",
                None,
                false,
            ),
            true,
            at(t0, 951),
        );
        assert_eq!(
            v.text("rust-analyzer", at(t0, 2000)),
            "rust-analyzer: Building build scripts"
        );
        v.apply_at(
            &ra(
                "Building compile-time-deps",
                "Building compile-time-deps",
                None,
                true,
            ),
            true,
            at(t0, 5000),
        );
        v.apply_at(
            &ra("Loading proc-macros", "Loading proc-macros", None, false),
            true,
            at(t0, 5001),
        );
        assert_eq!(
            v.text("rust-analyzer", at(t0, 5002)),
            "rust-analyzer: Loading proc-macros"
        );
        v.apply_at(
            &ra("Loading proc-macros", "Loading proc-macros", None, true),
            true,
            at(t0, 5100),
        );
        // Indexing (cache priming) is work too.
        let index = |pct, done| LspEvent::Progress {
            token: "rustAnalyzer/cachePriming".into(),
            title: Some("Indexing".into()),
            message: Some("3/21 (core)".into()),
            percentage: Some(pct),
            done,
        };
        v.apply_at(&index(14, false), true, at(t0, 5200));
        assert_eq!(
            v.text("rust-analyzer", at(t0, 6000)),
            "rust-analyzer: Indexing 3/21 (core) 14%"
        );
        v.apply_at(&index(100, true), true, at(t0, 9000));
        v.apply_at(&status(true), true, at(t0, 9001));
        // Just finished: the debounce first.
        assert_eq!(
            v.text("rust-analyzer", at(t0, 9100)),
            "rust-analyzer: loading"
        );
        assert!(!v.became_ready(at(t0, 9100)));
        let done = at(t0, 9001) + READY_DEBOUNCE;
        assert_eq!(v.text("rust-analyzer", done), "rust-analyzer: ready");
        assert!(v.became_ready(done));
        assert!(!v.became_ready(done + Duration::from_secs(1)), "once");
        // Checking after a save is work: not ready, and ready again after.
        v.apply_at(
            &LspEvent::Progress {
                token: "rust-analyzer/flycheck/0".into(),
                title: Some("cargo check".into()),
                message: None,
                percentage: None,
                done: false,
            },
            true,
            done + Duration::from_secs(2),
        );
        assert!(!v.is_ready(done + Duration::from_secs(3)));
    }

    #[test]
    fn rust_analyzer_phase_names_are_plain_words_without_paths() {
        let mut v = StatusView::default();
        v.apply(
            &ra(
                "Roots Scanned",
                "Roots Scanned",
                Some("14/16: /home/u/.rustup/toolchains/stable/lib/rustlib/src/rust/library/core"),
                false,
            ),
            true,
        );
        assert_eq!(
            v.text("rust-analyzer", Instant::now()),
            "rust-analyzer: Scanning files 14/16"
        );
    }

    #[test]
    fn a_silent_server_is_reported_once_and_a_late_answer_clears_it() {
        let t0 = Instant::now();
        let mut v = StatusView::default();
        v.restart(t0);
        assert!(!v.watchdog(t0 + Duration::from_secs(9)));
        assert!(v.watchdog(t0 + NO_ANSWER_AFTER));
        assert!(!v.watchdog(t0 + NO_ANSWER_AFTER * 2), "once");
        assert_eq!(v.text("Craw", t0), "Craw: no answer (click to see the log)");
        v.apply(&LspEvent::Ready, false);
        assert_eq!(v.text("Craw", t0), "Craw: ready");
    }

    #[test]
    fn stopped_servers_say_what_to_do() {
        let mut v = StatusView {
            stopped: Some(Stopped::Crashed),
            ..Default::default()
        };
        assert_eq!(
            v.text("Craw", Instant::now()),
            "Craw: crashed (click to restart)"
        );
        v.stopped = Some(Stopped::NotFound);
        assert_eq!(
            v.text("Craw", Instant::now()),
            "Craw: not found (click for install help)"
        );
    }
}
