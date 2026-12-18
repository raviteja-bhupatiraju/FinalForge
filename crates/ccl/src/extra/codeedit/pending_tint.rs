//! The faint tint of the caret's line while a completion request is still unanswered.
//!
//! `PendingTint` is a pure function of the clock: every method takes `now`, so the delay, the
//! fade and the time limit are tested with a controlled clock.  The editor keeps one, the owner
//! of the request begins and ends it, and every widgetset reads the same step when it paints.

use std::time::{Duration, Instant};

use super::*;

/// Nothing shows before the request has been pending this long, so quick answers never flash.
pub const PENDING_TINT_DELAY: Duration = Duration::from_millis(200);
/// The tint fades in over this time after the delay.
pub const PENDING_TINT_FADE: Duration = Duration::from_millis(120);
/// A request that is never answered stops tinting after this (a lost answer never sticks).
pub const PENDING_TINT_LIMIT: Duration = Duration::from_secs(10);
/// The tint's strengths: step 0 is none, the last step is the full tint.
pub const PENDING_TINT_STEPS: u8 = 4;
/// How much of the selection color the full tint mixes into the background.
const FULL_MIX: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingTint {
    /// The caret when the request was made.
    pub pos: TextPos,
    since: Instant,
}

impl PendingTint {
    pub fn new(pos: TextPos, now: Instant) -> Self {
        PendingTint { pos, since: now }
    }

    pub fn expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= PENDING_TINT_LIMIT
    }

    /// The tint's strength at `now`, 0 to `PENDING_TINT_STEPS`.
    pub fn step(&self, now: Instant) -> u8 {
        let elapsed = now.saturating_duration_since(self.since);
        if elapsed < PENDING_TINT_DELAY || self.expired(now) {
            return 0;
        }
        let fade = elapsed - PENDING_TINT_DELAY;
        if fade >= PENDING_TINT_FADE {
            return PENDING_TINT_STEPS;
        }
        1 + (fade.as_millis() * u128::from(PENDING_TINT_STEPS - 1) / PENDING_TINT_FADE.as_millis())
            as u8
    }

    /// The caret moved away from where the request was made: it no longer applies.
    pub fn left_by(&self, caret: TextPos) -> bool {
        caret.line != self.pos.line || caret.col < self.pos.col
    }
}

/// `base` at `step` of the tint: the theme's selection color mixed in at low strength.
pub fn tint_color(theme: &EditorTheme, base: Color, step: u8) -> Color {
    let part = f64::from(step.min(PENDING_TINT_STEPS)) / f64::from(PENDING_TINT_STEPS);
    crate::graphics::blend_colors(base, theme.selection, FULL_MIX * part)
}

impl CodeEdit {
    /// `CompletionPendingTint`: whether a pending completion tints the caret's line (on by default).
    pub fn completion_pending_tint(&self) -> bool {
        self.pending_tint_enabled
    }

    pub fn set_completion_pending_tint(&mut self, on: bool) {
        self.pending_tint_enabled = on;
        if !on {
            self.end_completion_pending();
        }
    }

    /// A completion request for the caret was sent and is not answered yet.
    pub fn begin_completion_pending(&mut self) {
        self.begin_completion_pending_at(Instant::now());
    }

    pub fn begin_completion_pending_at(&mut self, now: Instant) {
        self.end_completion_pending();
        if self.pending_tint_enabled {
            self.pending_tint = Some(PendingTint::new(self.caret(), now));
        }
    }

    /// The request was answered, failed, was canceled or superseded.
    pub fn end_completion_pending(&mut self) {
        if self.pending_tint.take().is_some() && self.pending_step != 0 {
            self.ctl.invalidate();
        }
        self.pending_step = 0;
    }

    pub fn completion_pending(&self) -> bool {
        self.pending_tint.is_some()
    }

    /// The line to tint at `now` and the tint's strength (1 to `PENDING_TINT_STEPS`).
    pub fn completion_pending_tint_at(&self, now: Instant) -> Option<(usize, u8)> {
        let p = self.pending_tint.as_ref()?;
        let step = p.step(now);
        (step > 0).then_some((p.pos.line, step))
    }

    /// The line a painter tints now, `None` when none is.
    pub fn completion_pending_line(&self) -> Option<usize> {
        self.completion_pending_tint_at(Instant::now())
            .map(|(line, _)| line)
    }

    /// Idle: ends a request that no longer applies and repaints when the tint changes strength.
    pub(crate) fn tick_completion_pending(&mut self, now: Instant) {
        let Some(p) = self.pending_tint else { return };
        if p.expired(now) || !self.ctl.focused || p.left_by(self.caret()) {
            self.end_completion_pending();
            return;
        }
        let step = p.step(now);
        if step != self.pending_step {
            self.pending_step = step;
            self.ctl.invalidate();
        }
    }
}
