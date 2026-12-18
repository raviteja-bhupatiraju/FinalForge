//! The notification history: the last [`CAPACITY`] status, error and info messages the IDE showed,
//! with time, severity, the feature they came from and an optional action.
//!
//! Pure logic (no widgets, no clock): a bounded ring buffer, coalescing of repeats, the unread
//! count, filters and the toast rate limit.  `Ide::set_status` and its siblings feed it
//! ([`Log::push`]); worker threads post through [`post_from_worker`]; the Notifications tool window
//! and the bell in the status bar (`features/notifications.rs`) show it.  Nothing is persisted.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::IdeCommand;

/// The most notifications kept; the oldest go first.
pub const CAPACITY: usize = 200;
/// The same message again within this many milliseconds counts up the entry instead of adding one.
pub const COALESCE_MS: u64 = 2_000;
/// At most [`TOAST_MAX`] toasts per this many milliseconds (a failing loop does not flood the screen).
pub const TOAST_WINDOW_MS: u64 = 10_000;
pub const TOAST_MAX: usize = 3;
/// A message is cut to this many characters (a pasted log does not eat memory).
pub const MAX_TEXT_CHARS: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Info => "Info",
            Severity::Warning => "Warning",
            Severity::Error => "Error",
        }
    }

    /// The severity a plain status message reads as: failures are errors, cautions warnings.
    pub fn classify(text: &str) -> Severity {
        let t = text.to_lowercase();
        const ERROR: &[&str] = &[
            "error",
            "failed",
            "could not",
            "cannot",
            "can't",
            "unable to",
            "did not build",
            "not found",
            "crashed",
            "panic",
        ];
        const WARNING: &[&str] = &[
            "warning",
            "no longer",
            "read-only",
            "nothing was",
            "skipped",
        ];
        if ERROR.iter().any(|w| t.contains(w)) {
            Severity::Error
        } else if WARNING.iter().any(|w| t.contains(w)) {
            Severity::Warning
        } else {
            Severity::Info
        }
    }
}

/// What an entry's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    /// Shows a pane (`"messages"`, `"output"`, a feature page).
    Pane(&'static str),
    /// Runs an IDE command (a retry).
    Command(IdeCommand),
}

/// An entry's action: `label` is the button caption ("Open log", "Retry").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub label: &'static str,
    pub kind: ActionKind,
}

impl Action {
    pub const fn open_pane(label: &'static str, pane: &'static str) -> Action {
        Action {
            label,
            kind: ActionKind::Pane(pane),
        }
    }
    pub const fn run(label: &'static str, cmd: IdeCommand) -> Action {
        Action {
            label,
            kind: ActionKind::Command(cmd),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    pub id: u64,
    /// Milliseconds since the Unix epoch of the latest occurrence.
    pub time_ms: u64,
    pub severity: Severity,
    /// The feature or part of the IDE ("Build", "Git", "IDE").
    pub source: String,
    pub text: String,
    pub action: Option<Action>,
    pub read: bool,
    /// How many times it happened (coalesced repeats).
    pub count: u32,
}

impl Notification {
    /// The text copied: `12:30:05 Error (Build): text (x3)`.
    pub fn copy_text(&self, clock: &str) -> String {
        let times = if self.count > 1 {
            format!(" (x{})", self.count)
        } else {
            String::new()
        };
        format!(
            "{clock} {} ({}): {}{times}",
            self.severity.label(),
            self.source,
            self.text
        )
    }
}

/// Which entries the list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Only this severity.
    pub severity: Option<Severity>,
    /// Only this source.
    pub source: Option<String>,
}

impl Filter {
    pub fn matches(&self, n: &Notification) -> bool {
        self.severity.is_none_or(|s| s == n.severity)
            && self.source.as_ref().is_none_or(|s| *s == n.source)
    }
}

/// What [`Log::push`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pushed {
    pub id: u64,
    /// A repeat folded into an earlier entry.
    pub coalesced: bool,
    /// The message deserves a transient toast (an error, new, within the rate limit).
    pub toast: bool,
}

/// The history, newest first.
#[derive(Debug, Default)]
pub struct Log {
    items: VecDeque<Notification>,
    next_id: u64,
    toasts: VecDeque<u64>,
    /// Bumped by every change (the window refreshes when it moved).
    revision: u64,
}

impl Log {
    /// Records a message.  `now_ms` is the clock (tests pass their own).
    pub fn push(
        &mut self,
        now_ms: u64,
        severity: Severity,
        source: &str,
        text: &str,
        action: Option<Action>,
    ) -> Pushed {
        let text = clip(text.trim());
        self.revision += 1;
        // A repeat of a recent entry: count it up, bring it to the front, unread again.
        let same = self.items.iter().position(|n| {
            now_ms.saturating_sub(n.time_ms) <= COALESCE_MS
                && n.severity == severity
                && n.source == source
                && n.text == text
        });
        if let Some(i) = same
            && let Some(mut n) = self.items.remove(i)
        {
            n.count = n.count.saturating_add(1);
            n.time_ms = now_ms;
            n.read = false;
            if action.is_some() {
                n.action = action;
            }
            let id = n.id;
            self.items.push_front(n);
            return Pushed {
                id,
                coalesced: true,
                toast: false,
            };
        }
        self.next_id += 1;
        let id = self.next_id;
        self.items.push_front(Notification {
            id,
            time_ms: now_ms,
            severity,
            source: source.to_string(),
            text,
            action,
            read: false,
            count: 1,
        });
        self.items.truncate(CAPACITY);
        let toast = severity == Severity::Error && self.allow_toast(now_ms);
        Pushed {
            id,
            coalesced: false,
            toast,
        }
    }

    fn allow_toast(&mut self, now_ms: u64) -> bool {
        while self
            .toasts
            .front()
            .is_some_and(|t| now_ms.saturating_sub(*t) > TOAST_WINDOW_MS)
        {
            self.toasts.pop_front();
        }
        if self.toasts.len() >= TOAST_MAX {
            return false;
        }
        self.toasts.push_back(now_ms);
        true
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Changes so far (a cheap "did anything change" check).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Newest first.
    pub fn iter(&self) -> impl Iterator<Item = &Notification> {
        self.items.iter()
    }

    pub fn get(&self, id: u64) -> Option<&Notification> {
        self.items.iter().find(|n| n.id == id)
    }

    /// The entries `filter` lets through, newest first.
    pub fn filtered(&self, filter: &Filter) -> Vec<&Notification> {
        self.items.iter().filter(|n| filter.matches(n)).collect()
    }

    /// The sources present, sorted, for the filter choice.
    pub fn sources(&self) -> Vec<String> {
        let mut s: Vec<String> = self.items.iter().map(|n| n.source.clone()).collect();
        s.sort();
        s.dedup();
        s
    }

    pub fn unread(&self) -> usize {
        self.items.iter().filter(|n| !n.read).count()
    }

    /// The worst severity among the unread entries.
    pub fn unread_worst(&self) -> Option<Severity> {
        self.items
            .iter()
            .filter(|n| !n.read)
            .map(|n| n.severity)
            .max()
    }

    /// Marks everything read; whether anything changed.
    pub fn mark_all_read(&mut self) -> bool {
        let any = self.unread() > 0;
        for n in &mut self.items {
            n.read = true;
        }
        if any {
            self.revision += 1;
        }
        any
    }

    pub fn mark_read(&mut self, id: u64) -> bool {
        match self.items.iter_mut().find(|n| n.id == id && !n.read) {
            Some(n) => {
                n.read = true;
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    /// Removes one entry.
    pub fn dismiss(&mut self, id: u64) -> bool {
        match self.items.iter().position(|n| n.id == id) {
            Some(i) => {
                self.items.remove(i);
                self.revision += 1;
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.revision += 1;
    }
}

fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_CHARS {
        text.to_string()
    } else {
        text.chars().take(MAX_TEXT_CHARS).collect::<String>() + "..."
    }
}

/// The bell's accessible name: `Notifications, 3 unread`.
pub fn bell_name(unread: usize) -> String {
    match unread {
        0 => "Notifications, none unread".to_string(),
        n => format!("Notifications, {n} unread"),
    }
}

/// The bell's text: the bell and the unread count (the accessible name is [`bell_name`]).
pub fn bell_text(unread: usize) -> String {
    match unread {
        0 => "\u{1F514}".to_string(),
        n if n > 99 => "\u{1F514} 99+".to_string(),
        n => format!("\u{1F514} {n}"),
    }
}

// ---- worker threads -----------------------------------------------------------------------------

static POSTED: Mutex<Vec<(Severity, String, String)>> = Mutex::new(Vec::new());
/// Posts from threads that cannot reach the IDE: bounded, the oldest dropped.
const POSTED_MAX: usize = 100;

/// Records a message from a worker thread; the IDE takes it on its next idle tick.
pub fn post_from_worker(severity: Severity, source: &str, text: impl Into<String>) {
    let mut q = POSTED.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() >= POSTED_MAX {
        q.remove(0);
    }
    q.push((severity, source.to_string(), text.into()));
}

/// The messages workers posted since the last call.
pub fn take_worker_posts() -> Vec<(Severity, String, String)> {
    std::mem::take(&mut *POSTED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(log: &mut Log, t: u64, text: &str) -> Pushed {
        log.push(t, Severity::Info, "IDE", text, None)
    }

    #[test]
    fn newest_first_and_unread_counts() {
        let mut log = Log::default();
        push(&mut log, 0, "a");
        push(&mut log, 10_000, "b");
        push(&mut log, 20_000, "c");
        let texts: Vec<_> = log.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["c", "b", "a"]);
        assert_eq!(log.unread(), 3);
        assert!(log.mark_all_read());
        assert_eq!(log.unread(), 0);
        assert!(!log.mark_all_read());
    }

    #[test]
    fn the_ring_keeps_the_newest_200() {
        let mut log = Log::default();
        for i in 0..250u64 {
            push(&mut log, i * 10_000, &format!("message {i}"));
        }
        assert_eq!(log.len(), CAPACITY);
        assert_eq!(log.iter().next().unwrap().text, "message 249");
        assert_eq!(log.iter().last().unwrap().text, "message 50");
    }

    #[test]
    fn repeats_within_two_seconds_coalesce() {
        let mut log = Log::default();
        let first = push(&mut log, 1_000, "same");
        log.mark_all_read();
        let again = push(&mut log, 2_500, "same");
        assert!(again.coalesced && again.id == first.id);
        assert_eq!(log.len(), 1);
        let n = log.iter().next().unwrap();
        assert_eq!((n.count, n.read, n.time_ms), (2, false, 2_500));
        // Later than two seconds after the latest: a new entry.
        let later = push(&mut log, 5_000, "same");
        assert!(!later.coalesced);
        assert_eq!(log.len(), 2);
        // Another severity or source is another message.
        log.push(5_100, Severity::Error, "IDE", "same", None);
        log.push(5_100, Severity::Info, "Git", "same", None);
        assert_eq!(log.len(), 4);
    }

    #[test]
    fn a_coalesced_repeat_comes_to_the_front() {
        let mut log = Log::default();
        push(&mut log, 1_000, "a");
        push(&mut log, 1_100, "b");
        push(&mut log, 1_200, "a");
        let texts: Vec<_> = log.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["a", "b"]);
    }

    #[test]
    fn only_errors_toast_and_the_rate_is_limited() {
        let mut log = Log::default();
        assert!(!push(&mut log, 0, "fine").toast);
        let err = |log: &mut Log, t, text: &str| log.push(t, Severity::Error, "Build", text, None);
        assert!(err(&mut log, 0, "e1").toast);
        assert!(err(&mut log, 100, "e2").toast);
        assert!(err(&mut log, 200, "e3").toast);
        assert!(
            !err(&mut log, 300, "e4").toast,
            "the fourth within ten seconds"
        );
        // A repeat never toasts again.
        assert!(!err(&mut log, 400, "e4").toast);
        // The window passes.
        assert!(err(&mut log, 20_000, "e5").toast);
    }

    #[test]
    fn filters_by_severity_and_source() {
        let mut log = Log::default();
        log.push(0, Severity::Error, "Build", "x", None);
        log.push(10_000, Severity::Info, "Git", "y", None);
        log.push(20_000, Severity::Error, "Git", "z", None);
        let f = |severity, source: Option<&str>| Filter {
            severity,
            source: source.map(str::to_string),
        };
        assert_eq!(log.filtered(&Filter::default()).len(), 3);
        assert_eq!(log.filtered(&f(Some(Severity::Error), None)).len(), 2);
        assert_eq!(log.filtered(&f(None, Some("Git"))).len(), 2);
        assert_eq!(
            log.filtered(&f(Some(Severity::Error), Some("Git"))).len(),
            1
        );
        assert_eq!(log.sources(), ["Build", "Git"]);
    }

    #[test]
    fn dismiss_clear_and_mark_read() {
        let mut log = Log::default();
        let a = push(&mut log, 0, "a").id;
        let b = push(&mut log, 10_000, "b").id;
        assert!(log.mark_read(a));
        assert!(!log.mark_read(a));
        assert_eq!(log.unread(), 1);
        assert!(log.dismiss(b));
        assert!(!log.dismiss(b));
        assert_eq!(log.len(), 1);
        log.clear();
        assert!(log.is_empty());
        assert_eq!(log.unread(), 0);
    }

    #[test]
    fn classification_and_worst_unread() {
        assert_eq!(Severity::classify("Build failed."), Severity::Error);
        assert_eq!(Severity::classify("Could not save x"), Severity::Error);
        assert_eq!(
            Severity::classify("The editor is read-only."),
            Severity::Warning
        );
        assert_eq!(Severity::classify("Saved x."), Severity::Info);
        let mut log = Log::default();
        assert_eq!(log.unread_worst(), None);
        log.push(0, Severity::Info, "a", "i", None);
        log.push(10_000, Severity::Warning, "a", "w", None);
        assert_eq!(log.unread_worst(), Some(Severity::Warning));
    }

    #[test]
    fn long_text_is_clipped_and_copy_text_names_everything() {
        let mut log = Log::default();
        log.push(0, Severity::Info, "IDE", &"x".repeat(5_000), None);
        assert!(log.iter().next().unwrap().text.chars().count() <= MAX_TEXT_CHARS + 3);
        log.push(10_000, Severity::Error, "Build", "boom", None);
        log.push(10_500, Severity::Error, "Build", "boom", None);
        let n = log.iter().next().unwrap();
        assert_eq!(n.copy_text("12:00:00"), "12:00:00 Error (Build): boom (x2)");
    }

    #[test]
    fn the_bell_names_the_unread_count() {
        assert_eq!(bell_name(3), "Notifications, 3 unread");
        assert_eq!(bell_name(0), "Notifications, none unread");
        assert_eq!(bell_text(0), "\u{1F514}");
        assert_eq!(bell_text(3), "\u{1F514} 3");
        assert_eq!(bell_text(120), "\u{1F514} 99+");
    }

    #[test]
    fn worker_posts_are_bounded_and_taken_once() {
        take_worker_posts();
        for i in 0..150 {
            post_from_worker(Severity::Error, "Scratch", format!("e{i}"));
        }
        let posts = take_worker_posts();
        assert_eq!(posts.len(), POSTED_MAX);
        assert_eq!(posts.last().unwrap().2, "e149");
        assert!(take_worker_posts().is_empty());
    }
}
