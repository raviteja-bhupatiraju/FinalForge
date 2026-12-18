//! `IdleTimer` (LCL): a timer that runs only while the user leaves the
//! program alone.  With `AutoEnabled` it starts when the application
//! becomes idle and stops at the next user input, so `OnTimer` fires after
//! `Interval` milliseconds without input (an auto-save, a screen saver).
//!
//! User input is seen from the screen state the application keeps (the
//! mouse moving or being pressed, focus and the active form changing).

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::event::Event;

crate::ccl_enum! {
    /// `AutoStartEvent` / `AutoEndEvent`.
    #[derive(Default)]
    pub enum IdleTimerAutoEvent {
        #[default]
        OnIdle => "itaOnIdle",
        OnIdleEnd => "itaOnIdleEnd",
        OnUserInput => "itaOnUserInput",
    }
}

/// What the screen looked like: changes mean user input.
#[derive(Clone, Copy, Debug, PartialEq)]
struct InputMark {
    hover: Option<Instant>,
    focused: Option<ComponentId>,
    active: Option<ComponentId>,
    hint_done: bool,
}

impl InputMark {
    fn of(app: &App) -> Self {
        InputMark {
            hover: app.screen.hover_since,
            focused: app.screen.focused,
            active: app.screen.active_form,
            hint_done: app.screen.hint_done,
        }
    }
}

/// `IdleTimer`.
#[derive(Debug)]
pub struct IdleTimer {
    pub(crate) base: ComponentBase,
    enabled: bool,
    interval: u32,
    /// `AutoEnabled`: start and stop with idleness (see the module docs).
    pub auto_enabled: bool,
    pub auto_start_event: IdleTimerAutoEvent,
    pub auto_end_event: IdleTimerAutoEvent,
    /// Running: since when (the next `OnTimer` is `Interval` later).
    since: Option<Instant>,
    mark: Option<InputMark>,
    pub on_timer: Event<()>,
    pub on_start_timer: Event<()>,
    pub on_stop_timer: Event<()>,
}

impl Default for IdleTimer {
    fn default() -> Self {
        IdleTimer {
            base: ComponentBase::default(),
            enabled: true,
            interval: 1000,
            auto_enabled: false,
            auto_start_event: IdleTimerAutoEvent::OnIdle,
            auto_end_event: IdleTimerAutoEvent::OnUserInput,
            since: None,
            mark: None,
            on_timer: Event::new(),
            on_start_timer: Event::new(),
            on_stop_timer: Event::new(),
        }
    }
}

impl IdleTimer {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    /// `Enabled`: without `AutoEnabled`, the timer runs while enabled
    /// (firing from the idle cycle); with it, `Enabled` follows idleness.
    pub fn set_enabled(&mut self, v: bool) {
        self.enabled = v;
        self.since = v.then(Instant::now);
    }
    pub fn interval(&self) -> u32 {
        self.interval
    }
    pub fn set_interval(&mut self, ms: u32) {
        self.interval = ms;
    }
    /// Whether the timer is counting now.
    pub fn running(&self) -> bool {
        self.since.is_some()
    }
    /// Notes user input now (also called by the idle check when it sees
    /// input): an auto-enabled timer stops.
    pub fn user_input(&mut self, app: &mut App) {
        if self.auto_enabled && self.since.is_some() {
            self.since = None;
            self.enabled = false;
            crate::fire!(self.on_stop_timer, app, self, &mut ());
        }
    }
}

crate::impl_component!(IdleTimer, class = "IdleTimer", base = base);

impl Component for IdleTimer {
    fn after_construction(&mut self, _app: &mut App) {
        if self.enabled && !self.auto_enabled {
            self.since = Some(Instant::now());
        }
    }
    fn loaded(&mut self, app: &mut App) {
        self.after_construction(app);
    }
    fn wants_idle(&self) -> bool {
        (self.enabled || self.auto_enabled) && !self.base.is_designing()
    }
    fn idle(&mut self, app: &mut App) {
        let now = InputMark::of(app);
        let input = self.mark.is_some_and(|m| m != now);
        self.mark = Some(now);
        if self.auto_enabled {
            if input {
                self.user_input(app);
                return;
            }
            if self.since.is_none() {
                // Idle again: the timer starts.
                self.enabled = true;
                self.since = Some(Instant::now());
                crate::fire!(self.on_start_timer, app, self, &mut ());
                return;
            }
        }
        let Some(since) = self.since else { return };
        if since.elapsed() >= Duration::from_millis(self.interval.max(1) as u64) {
            self.since = Some(Instant::now());
            crate::fire!(self.on_timer, app, self, &mut ());
        }
    }
}

crate::published! {
    impl IdleTimer {
        @base base;
        Enabled: Bool { get(s) s.enabled; set(s, v) s.set_enabled(v); }
        Interval: Int { get(s) s.interval; set(s, v) s.set_interval(v); }
        AutoEnabled: Bool { get(s) s.auto_enabled; set(s, v) s.auto_enabled = v; }
        AutoStartEvent: Ident { get(s) s.auto_start_event; set(s, v) s.auto_start_event = v; }
        AutoEndEvent: Ident { get(s) s.auto_end_event; set(s, v) s.auto_end_event = v; }
        OnTimer: Event (on_timer);
        OnStartTimer: Event (on_start_timer);
        OnStopTimer: Event (on_stop_timer);
    }
}
