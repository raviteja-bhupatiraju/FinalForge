//! Time for the controls that move by themselves: animated pictures,
//! Lottie animations, skeleton shimmer, media positions.
//!
//! * **One clock.**  [`now`] is `Instant::now()`, unless a test froze it
//!   ([`set_fake_now`], [`advance_fake`]): frame timing is then exact and
//!   repeatable, with no sleeping.
//! * **Frames on time, and only then.**  The application waits for input
//!   up to 50 ms between idle cycles; a control that wants its next frame
//!   sooner asks for it with [`request_frame`], and the wait ends then.
//!   Nothing is asked while nothing moves (a hidden control, a minimized
//!   form, a paused animation, reduced motion): no timer, no CPU.
//! * **[`FramePlayer`]**: the frame of a frame animation (GIF, APNG, WebP)
//!   at a time, with loop counts, pause and resume.

use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    /// The frozen time of [`set_fake_now`].
    static FAKE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The earliest frame asked for ([`request_frame`]), in real time.
    static WAKE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The time animations go by: `Instant::now()`, or the fake time of a test.
pub fn now() -> Instant {
    FAKE.with(Cell::get).unwrap_or_else(Instant::now)
}

/// Freezes [`now`] at `t` on this thread (`None`: real time again).
pub fn set_fake_now(t: Option<Instant>) {
    FAKE.with(|f| f.set(t));
}

/// Moves the frozen time on by `d` (freezing it first, at the real time,
/// when it is not frozen).
pub fn advance_fake(d: Duration) {
    FAKE.with(|f| f.set(Some(f.get().unwrap_or_else(Instant::now) + d)));
}

/// Whether [`now`] is frozen.
pub fn is_fake() -> bool {
    FAKE.with(|f| f.get().is_some())
}

/// Asks for an idle cycle (and so a frame) in `delay`: the application's
/// wait for input ends then at the latest.  Asked once per frame by the
/// control that animates; the earliest request wins.
pub fn request_frame(delay: Duration) {
    let at = Instant::now() + delay;
    WAKE.with(|w| w.set(Some(w.get().map_or(at, |old| old.min(at)))));
}

/// The frame asked for, forgotten (the application's wait).
pub(crate) fn take_wake() -> Option<Instant> {
    WAKE.with(|w| w.take())
}

/// The earliest frame asked for since the last call (or since the
/// application last waited), forgotten: whether anything wants to move.
/// For tests.
pub fn take_requested_frame() -> Option<Instant> {
    take_wake()
}

/// The wait for input `timeout`, shortened to the frame asked for.
pub(crate) fn shorten_wait(timeout: Option<Duration>) -> Option<Duration> {
    match take_wake() {
        Some(at) => {
            let d = at.saturating_duration_since(Instant::now());
            Some(timeout.map_or(d, |t| t.min(d)))
        }
        None => timeout,
    }
}

/// Whether a control (its `ControlBase`; it may be taken out of the
/// registry while handling a call) is on screen: visible, every parent
/// showing, and its form not minimized.  What decides whether it moves.
pub fn on_screen(app: &crate::app::App, ctl: &crate::controls::ControlBase) -> bool {
    if !ctl.visible() {
        return false;
    }
    let Some(parent) = ctl.parent() else {
        return false;
    };
    if !app.is_showing(parent) {
        return false;
    }
    let form = app.parent_form(parent).unwrap_or(parent);
    app.form(form)
        .is_none_or(|f| f.form().window_state() != crate::types::WindowState::Minimized)
}

// ---------------------------------------------------------------------------
// Frame animations
// ---------------------------------------------------------------------------

/// Plays a frame animation: which frame shows at a time, given each
/// frame's delay and the number of loops.  Pure timing (no pictures):
/// [`FramePlayer::advance`] with the time moves it on, as far as that
/// time says, so a late idle cycle skips frames instead of slowing down.
#[derive(Clone, Debug, PartialEq)]
pub struct FramePlayer {
    delays: Vec<u32>,
    /// How many times the animation plays (0: for ever).
    loops: u32,
    frame: usize,
    /// Loops completed.
    done: u32,
    playing: bool,
    /// When the frame shown is due to change.
    due: Option<Instant>,
    /// The time left of the frame shown when paused.
    left: Option<Duration>,
    finished: bool,
}

/// The shortest frame delay honored (browsers treat 0-10 ms as 100 ms;
/// CCL keeps 20 ms, as the GIF decoder does).
pub const MIN_FRAME_MS: u32 = 20;

impl FramePlayer {
    /// A player of frames lasting `delays` milliseconds each, playing
    /// `loops` times (0: for ever).  Stopped at frame 0.
    pub fn new(delays: Vec<u32>, loops: u32) -> Self {
        FramePlayer {
            delays,
            loops,
            frame: 0,
            done: 0,
            playing: false,
            due: None,
            left: None,
            finished: false,
        }
    }
    /// The number of frames.
    pub fn frame_count(&self) -> usize {
        self.delays.len()
    }
    /// The frame shown.
    pub fn frame(&self) -> usize {
        self.frame
    }
    /// Loops to play (0: for ever).
    pub fn loops(&self) -> u32 {
        self.loops
    }
    pub fn set_loops(&mut self, n: u32) {
        self.loops = n;
    }
    /// Loops played to the end so far.
    pub fn loops_done(&self) -> u32 {
        self.done
    }
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// Played all its loops (stopped on the last frame).
    pub fn is_finished(&self) -> bool {
        self.finished
    }
    fn delay(&self, i: usize) -> Duration {
        Duration::from_millis(self.delays.get(i).copied().unwrap_or(100).max(MIN_FRAME_MS) as u64)
    }
    /// The whole animation's length (one loop).
    pub fn duration(&self) -> Duration {
        (0..self.delays.len()).map(|i| self.delay(i)).sum()
    }
    /// Starts (or resumes) at `now`; a finished animation starts over.
    pub fn play(&mut self, now: Instant) {
        if self.delays.len() < 2 || self.playing {
            return;
        }
        if self.finished {
            self.rewind();
        }
        self.playing = true;
        self.due = Some(now + self.left.take().unwrap_or_else(|| self.delay(self.frame)));
    }
    /// Pauses at `now`, keeping the time left of the frame shown.
    pub fn pause(&mut self, now: Instant) {
        if !self.playing {
            return;
        }
        self.playing = false;
        self.left = self.due.take().map(|d| d.saturating_duration_since(now));
    }
    /// Stops and goes back to frame 0.
    pub fn rewind(&mut self) {
        self.playing = false;
        self.frame = 0;
        self.done = 0;
        self.due = None;
        self.left = None;
        self.finished = false;
    }
    /// Shows frame `i` (paused players stay paused; a playing one gives
    /// the frame its whole delay from `now`).
    pub fn seek(&mut self, i: usize, now: Instant) {
        if self.delays.is_empty() {
            return;
        }
        self.frame = i.min(self.delays.len() - 1);
        self.finished = false;
        self.left = None;
        if self.playing {
            self.due = Some(now + self.delay(self.frame));
        }
    }
    /// Moves on to the frame due at `now`; whether the frame changed.
    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(mut due) = self.due.filter(|_| self.playing) else {
            return false;
        };
        let before = self.frame;
        // A long stall (a minimized window brought back) skips whole loops
        // at once instead of stepping through them.
        let total = self.duration();
        if !total.is_zero() && now > due + total * 2 && self.loops == 0 {
            let behind = now.duration_since(due);
            let skip = behind.as_nanos() / total.as_nanos();
            due += total * (skip as u32);
        }
        while now >= due {
            if self.frame + 1 < self.delays.len() {
                self.frame += 1;
            } else {
                self.done += 1;
                if self.loops != 0 && self.done >= self.loops {
                    self.playing = false;
                    self.finished = true;
                    self.due = None;
                    return self.frame != before;
                }
                self.frame = 0;
            }
            due += self.delay(self.frame);
        }
        self.due = Some(due);
        self.frame != before
    }
    /// How long until the next frame (`None`: not playing).
    pub fn time_to_next(&self, now: Instant) -> Option<Duration> {
        self.due
            .filter(|_| self.playing)
            .map(|d| d.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_their_delays_and_loops() {
        let t0 = Instant::now();
        let mut p = FramePlayer::new(vec![100, 50, 200], 2);
        p.play(t0);
        assert!(!p.advance(t0 + Duration::from_millis(99)));
        assert!(p.advance(t0 + Duration::from_millis(100)));
        assert_eq!(p.frame(), 1);
        assert!(p.advance(t0 + Duration::from_millis(150)));
        assert_eq!(p.frame(), 2);
        // The end of loop 1: back to frame 0; loop 2 ends on the last frame.
        p.advance(t0 + Duration::from_millis(350));
        assert_eq!((p.frame(), p.loops_done()), (0, 1));
        p.advance(t0 + Duration::from_millis(10_000));
        assert!(p.is_finished() && !p.is_playing());
        assert_eq!(p.frame(), 2);
    }

    #[test]
    fn pausing_keeps_the_time_left() {
        let t0 = Instant::now();
        let mut p = FramePlayer::new(vec![100, 100], 0);
        p.play(t0);
        p.pause(t0 + Duration::from_millis(60));
        assert!(!p.advance(t0 + Duration::from_millis(500)));
        p.play(t0 + Duration::from_millis(1000));
        assert!(!p.advance(t0 + Duration::from_millis(1039)));
        assert!(p.advance(t0 + Duration::from_millis(1040)));
    }
}
