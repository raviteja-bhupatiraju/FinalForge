//! `Timer`.

use super::*;

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

/// `Timer`.  Fires `OnTimer` from the application's idle cycle, so it works
/// on every widgetset and never from another thread.
#[derive(Debug)]
pub struct Timer {
    pub(crate) base: ComponentBase,
    enabled: bool,
    interval: u32,
    deadline: Option<Instant>,
    /// Started, as the events told.
    running: bool,
    /// Stopped since: `OnStopTimer` is due, also when it runs again.
    stopped: bool,
    pub on_timer: Event<()>,
    pub on_start_timer: Event<()>,
    pub on_stop_timer: Event<()>,
}

impl Default for Timer {
    fn default() -> Self {
        Timer {
            base: ComponentBase::default(),
            enabled: true,
            interval: 1000,
            deadline: None,
            running: false,
            stopped: false,
            on_timer: Event::new(),
            on_start_timer: Event::new(),
            on_stop_timer: Event::new(),
        }
    }
}

impl Timer {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, v: bool) {
        self.enabled = v;
        self.deadline = if v && self.interval > 0 {
            Some(Instant::now() + Duration::from_millis(self.interval as u64))
        } else {
            None
        };
        self.stopped |= self.running && self.deadline.is_none();
    }
    pub fn interval(&self) -> u32 {
        self.interval
    }
    pub fn set_interval(&mut self, ms: u32) {
        self.interval = ms;
        self.set_enabled(self.enabled);
    }
    /// When the timer next fires, if enabled.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
    /// Fires `OnStopTimer` and `OnStartTimer` for what `enabled` and
    /// `interval` were set to since the last idle cycle.
    fn tell_transitions(&mut self, app: &mut App) {
        if std::mem::take(&mut self.stopped) {
            self.running = false;
            crate::fire!(self.on_stop_timer, app, self, &mut ());
        }
        if !self.running && self.deadline.is_some() {
            self.running = true;
            crate::fire!(self.on_start_timer, app, self, &mut ());
        }
    }
    /// Fires `OnTimer` now (used by tests; `Timer` in Delphi).
    pub fn fire_now(&mut self, app: &mut App) {
        crate::fire!(self.on_timer, app, self, &mut ());
    }
}

/// The first beat after `now` of a timer that was due at `due`: the ticks
/// missed meanwhile are skipped, and the beat does not drift.
fn next_beat(due: Instant, interval: u32, now: Instant) -> Instant {
    let interval = u64::from(interval.max(1));
    let missed = (now - due).as_millis() as u64 / interval;
    due + Duration::from_millis((missed + 1) * interval)
}

crate::impl_component!(Timer, class = "Timer", base = base);

impl Component for Timer {
    fn after_construction(&mut self, _app: &mut App) {
        self.set_enabled(self.enabled);
    }
    fn wants_idle(&self) -> bool {
        self.enabled || self.stopped
    }
    fn idle(&mut self, app: &mut App) {
        self.tell_transitions(app);
        let Some(due) = self.deadline else { return };
        let now = Instant::now();
        if now >= due {
            self.deadline = Some(next_beat(due, self.interval, now));
            crate::fire!(self.on_timer, app, self, &mut ());
            self.tell_transitions(app);
        }
    }
}

crate::published! {
    impl Timer {
        @base base;
        Enabled: Bool { get(s) s.enabled; set(s, v) s.set_enabled(v); }
        Interval: Int { get(s) s.interval; set(s, v) s.set_interval(v); }
        OnTimer: Event (on_timer);
        OnStartTimer: Event (on_start_timer);
        OnStopTimer: Event (on_stop_timer);
    }
}
