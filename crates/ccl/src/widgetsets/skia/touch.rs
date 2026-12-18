//! The pure logic of touch handling: thresholds like Android's `ViewConfiguration`, the velocity
//! tracker, the fling curve of `OverScroller`, the ripple and overscroll geometry and the fade of
//! the scroll indicator.  Nothing here knows controls or Skia, so every part is unit tested
//! (`tests_touch.rs`).  Lengths are logical pixels (dp on Android), times are milliseconds.

use std::collections::VecDeque;

/// Movement before a touch is a scroll, not a tap (`getScaledTouchSlop`, 8 dp).
pub const TOUCH_SLOP: f32 = 8.0;
/// A touch is a press, not the start of a scroll, after this long (`getTapTimeout`).
pub const TAP_TIMEOUT_MS: u64 = 100;
/// A finger resting this long is a long press (`getLongPressTimeout` is 400 ms on a phone).
pub const LONG_PRESS_MS: u64 = 400;
/// The second tap of a double tap comes within this (`getDoubleTapTimeout`).
pub const DOUBLE_TAP_TIMEOUT_MS: u64 = 300;
/// ... and within this distance of the first (`getScaledDoubleTapSlop` is 100 dp; tighter on small screens).
pub const DOUBLE_TAP_SLOP: f32 = 48.0;
/// Slower releases do not fling (`getScaledMinimumFlingVelocity`, dp per second).
pub const MIN_FLING_VELOCITY: f32 = 50.0;
/// Faster ones are limited (`getScaledMaximumFlingVelocity`).
pub const MAX_FLING_VELOCITY: f32 = 8000.0;
/// The velocity tracker looks at this much of the past.
pub const VELOCITY_HORIZON_MS: u64 = 100;
/// A finger that did not move for this long when it was lifted has no velocity.
pub const POINTER_STOPPED_MS: u64 = 40;
/// One frame at 60 Hz.
pub const FRAME_MS: u64 = 16;

/// What the finger did, given where it went down.
pub fn exceeds_slop(dx: f32, dy: f32) -> bool {
    dx * dx + dy * dy > TOUCH_SLOP * TOUCH_SLOP
}

/// Whether a second tap at (`x`, `y`) at `t` follows a first at (`x0`, `y0`) at `t0` as a double tap.
pub fn is_double_tap(t0: u64, x0: f32, y0: f32, t: u64, x: f32, y: f32) -> bool {
    let (dx, dy) = (x - x0, y - y0);
    t >= t0
        && t - t0 <= DOUBLE_TAP_TIMEOUT_MS
        && dx * dx + dy * dy <= DOUBLE_TAP_SLOP * DOUBLE_TAP_SLOP
}

/// Follows a finger and tells how fast it was going when it was lifted: a least-squares line
/// through the positions of the last 100 ms (what Android's `VelocityTracker` does, with a line
/// rather than a quadratic).
#[derive(Clone, Debug, Default)]
pub struct VelocityTracker {
    pts: VecDeque<(u64, f32, f32)>,
}

impl VelocityTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.pts.clear();
    }

    /// The finger is at (`x`, `y`) at time `t`.
    pub fn add(&mut self, t: u64, x: f32, y: f32) {
        // A pause ends the movement that came before it.
        if self
            .pts
            .back()
            .is_some_and(|&(lt, ..)| t.saturating_sub(lt) > POINTER_STOPPED_MS)
        {
            self.pts.clear();
        }
        self.pts.push_back((t, x, y));
        while self
            .pts
            .front()
            .is_some_and(|&(ft, ..)| t.saturating_sub(ft) > VELOCITY_HORIZON_MS)
        {
            self.pts.pop_front();
        }
    }

    /// The velocity (dp per second) at `now`, each axis limited to the maximum fling velocity.
    pub fn velocity(&self, now: u64) -> (f32, f32) {
        let Some(&(lt, ..)) = self.pts.back() else {
            return (0.0, 0.0);
        };
        if now.saturating_sub(lt) > POINTER_STOPPED_MS || self.pts.len() < 2 {
            return (0.0, 0.0);
        }
        let t0 = self.pts[0].0;
        let n = self.pts.len() as f32;
        let ts: Vec<f32> = self
            .pts
            .iter()
            .map(|p| (p.0 - t0) as f32 / 1000.0)
            .collect();
        let slope = |v: &dyn Fn(&(u64, f32, f32)) -> f32| -> f32 {
            let mt = ts.iter().sum::<f32>() / n;
            let mv = self.pts.iter().map(v).sum::<f32>() / n;
            let (mut num, mut den) = (0.0, 0.0);
            for (t, p) in ts.iter().zip(&self.pts) {
                num += (t - mt) * (v(p) - mv);
                den += (t - mt) * (t - mt);
            }
            if den <= 1e-9 {
                0.0
            } else {
                (num / den).clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY)
            }
        };
        (slope(&|p| p.1), slope(&|p| p.2))
    }
}

/// The deceleration of Android's `OverScroller` (friction 0.015, its `DECELERATION_RATE`).
const FRICTION: f32 = 0.015;
const INFLEXION: f32 = 0.35;

fn deceleration_rate() -> f32 {
    (0.78f32).ln() / (0.9f32).ln()
}

/// A fling from a release at velocity `v` dp per second: how far it goes and for how long are
/// those of `OverScroller`; the position over time is `D * (1 - (1 - t / T)^p)` with `p` chosen so
/// the first velocity is `v` and the last is zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fling {
    dir: f32,
    v0: f32,
    dist: f32,
    dur: f32,
    p: f32,
}

impl Fling {
    /// `None` when `v` is too slow for a fling.  `ppi` is the density the length unit has (160 for dp).
    pub fn new(v: f32, ppi: f32) -> Option<Fling> {
        let a = v.abs().min(MAX_FLING_VELOCITY);
        if a < MIN_FLING_VELOCITY {
            return None;
        }
        let coeff = 386.0878 * ppi * 0.84;
        let dr = deceleration_rate();
        let l = (INFLEXION * a / (FRICTION * coeff)).ln();
        let dist = FRICTION * coeff * (dr / (dr - 1.0) * l).exp();
        let dur = (l / (dr - 1.0)).exp();
        if dist < 1.0 || dur <= 0.0 {
            return None;
        }
        Some(Fling {
            dir: v.signum(),
            v0: a,
            dist,
            dur,
            p: (a * dur / dist).max(1.0),
        })
    }

    /// The total distance, positive.
    pub fn distance(&self) -> f32 {
        self.dist
    }

    /// The duration in seconds.
    pub fn duration(&self) -> f32 {
        self.dur
    }

    /// How far the content moved after `t` seconds (signed like the velocity).
    pub fn offset(&self, t: f32) -> f32 {
        let s = (t / self.dur).clamp(0.0, 1.0);
        self.dir * self.dist * (1.0 - (1.0 - s).powf(self.p))
    }

    /// The velocity after `t` seconds.
    pub fn velocity(&self, t: f32) -> f32 {
        if t >= self.dur {
            return 0.0;
        }
        let s = (t / self.dur).max(0.0);
        self.dir * self.dist * self.p / self.dur * (1.0 - s).powf(self.p - 1.0)
    }

    pub fn finished(&self, t: f32) -> bool {
        t >= self.dur
    }

    /// The speed of the release.
    pub fn initial_speed(&self) -> f32 {
        self.v0
    }
}

/// Turns an amount of movement (in any unit) into whole steps and keeps the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quantizer {
    rest: f32,
}

impl Quantizer {
    /// Adds `delta` and returns the whole number of `step`s now due (signed).
    pub fn feed(&mut self, delta: f32, step: f32) -> i32 {
        self.rest += delta;
        let n = (self.rest / step).trunc();
        self.rest -= n * step;
        n as i32
    }

    pub fn reset(&mut self) {
        self.rest = 0.0;
    }
}

/// A touch ripple: a circle growing from the touch point, clipped to the control, that fades
/// when the finger is lifted (and not before the circle has grown a little).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripple {
    pub x: f32,
    pub y: f32,
    pub start: u64,
    pub released: Option<u64>,
    pub max_radius: f32,
}

const RIPPLE_GROW_MS: f32 = 300.0;
const RIPPLE_FADE_MS: f32 = 200.0;
/// The alpha of a press (a state layer is 12 %, the ripple a little more).
pub const RIPPLE_ALPHA: f32 = 0.12;

impl Ripple {
    /// A ripple at (`x`, `y`) in a control of `w` x `h` (the point is relative to the control).
    pub fn new(start: u64, x: f32, y: f32, w: f32, h: f32) -> Ripple {
        Ripple {
            x,
            y,
            start,
            released: None,
            max_radius: farthest_corner(x, y, w, h),
        }
    }

    pub fn release(&mut self, t: u64) {
        if self.released.is_none() {
            self.released = Some(t);
        }
    }

    /// The radius at `t` (ease-out).
    pub fn radius(&self, t: u64) -> f32 {
        let s = (t.saturating_sub(self.start) as f32 / RIPPLE_GROW_MS).clamp(0.0, 1.0);
        let e = 1.0 - (1.0 - s) * (1.0 - s) * (1.0 - s);
        // A touch starts as a spot of 10 % of the way.
        self.max_radius * (0.1 + 0.9 * e)
    }

    /// The opacity factor (0..1, times [`RIPPLE_ALPHA`] for the paint): full while held; after the release it
    /// fades, starting when the circle is grown or at once if it is.
    pub fn alpha(&self, t: u64) -> f32 {
        let Some(r) = self.released else { return 1.0 };
        let fade_start = r.max(self.start + (RIPPLE_GROW_MS * 0.5) as u64);
        if t <= fade_start {
            return 1.0;
        }
        (1.0 - (t - fade_start) as f32 / RIPPLE_FADE_MS).max(0.0)
    }

    pub fn finished(&self, t: u64) -> bool {
        self.released.is_some() && self.alpha(t) <= 0.0
    }
}

/// The distance from (`x`, `y`) to the farthest corner of a `w` x `h` rectangle.
pub fn farthest_corner(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let dx = x.max(w - x);
    let dy = y.max(h - y);
    (dx * dx + dy * dy).sqrt()
}

/// The stretch at an end of a scrolled control: pulled by the finger (with resistance) or by a
/// fling that hit the end, then released to spring back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overscroll {
    /// Signed pull in dp: positive pulls the content away from the start (down at the top).
    pub amount: f32,
    pub velocity: f32,
}

/// The most a stretch shows.
pub const OVERSCROLL_LIMIT: f32 = 120.0;

impl Overscroll {
    /// The finger moved `delta` further past the end; the further it is, the harder it pulls.
    pub fn pull(&mut self, delta: f32) {
        let resist = 1.0 - (self.amount.abs() / OVERSCROLL_LIMIT / 1.5).min(0.9);
        self.amount =
            (self.amount + delta * 0.5 * resist).clamp(-OVERSCROLL_LIMIT, OVERSCROLL_LIMIT);
        self.velocity = 0.0;
    }

    /// A fling arrived at the end with `v` dp per second: a small bump.
    pub fn absorb(&mut self, v: f32) {
        self.velocity += v.clamp(-3000.0, 3000.0) * 0.04;
    }

    /// Advances by `dt` seconds: a critically damped spring back to zero.  Returns whether it moves still.
    pub fn step(&mut self, dt: f32) -> bool {
        let (k, c) = (380.0, 2.0 * 380.0f32.sqrt());
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(0.004);
            let a = -k * self.amount - c * self.velocity;
            self.velocity += a * h;
            self.amount += self.velocity * h;
            left -= h;
        }
        if self.amount.abs() < 0.3 && self.velocity.abs() < 2.0 {
            self.amount = 0.0;
            self.velocity = 0.0;
            return false;
        }
        true
    }

    pub fn active(&self) -> bool {
        self.amount != 0.0 || self.velocity != 0.0
    }
}

/// The opacity of a scroll indicator `since` ms after the last scroll: shown at once, held, then faded.
pub fn indicator_alpha(since: u64) -> f32 {
    const HOLD: u64 = 600;
    const FADE: f32 = 300.0;
    if since <= HOLD {
        1.0
    } else {
        (1.0 - (since - HOLD) as f32 / FADE).max(0.0)
    }
}

/// The thumb of a scroll indicator in a track of `len`: (start, length) for a window of `view`
/// over `total`, at `pos`.  The thumb is never shorter than `min`.
pub fn thumb(len: f32, view: f32, total: f32, pos: f32, min: f32) -> Option<(f32, f32)> {
    if total <= view || total <= 0.0 || len <= 0.0 {
        return None;
    }
    let l = (len * view / total).clamp(min.min(len), len);
    let range = (total - view).max(1.0);
    let s = (len - l) * (pos / range).clamp(0.0, 1.0);
    Some((s, l))
}

/// Compares two frames of a scrolled control (sampled pixels): whether the content moved.
pub fn content_hash(samples: impl Iterator<Item = u32>) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for s in samples {
        h = (h ^ s as u64).wrapping_mul(0x100000001b3);
    }
    h
}
