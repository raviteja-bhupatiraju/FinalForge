//! `Animator` (feature `animation`): tweens a numeric published property
//! of another component (`Left`, `Width`, `Position`, `Font.Size`, ...)
//! from `From` to `To` over `Duration` milliseconds, with an easing curve
//! (WPF's `DoubleAnimation`, VCL's `TFloatAnimation`).
//!
//! It ticks on the application's idle cycle, as the activity indicator
//! does (about every 50 ms while the program waits, at once when messages
//! arrive).  `Int` properties get rounded values, `Float` ones exact
//! values; the property path goes through `Reflect::set_path`, so every
//! published numeric property works, including sub-objects.
//!
//! With reduced motion ([`reduced_motion`]: the Windows "show animations"
//! setting off, or [`set_reduced_motion`]) an animation jumps to its end
//! value at once.  [`animate`] starts a one-shot animation from code.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId, Handle, Operation};
use crate::event::Event;
use crate::reflect::Value;

crate::ccl_enum! {
    /// `Easing`: the curve from `From` to `To`.
    #[derive(Default)]
    pub enum Easing {
        #[default]
        Linear => "etLinear",
        QuadIn => "etQuadIn",
        QuadOut => "etQuadOut",
        QuadInOut => "etQuadInOut",
        CubicIn => "etCubicIn",
        CubicOut => "etCubicOut",
        CubicInOut => "etCubicInOut",
        SineIn => "etSineIn",
        SineOut => "etSineOut",
        SineInOut => "etSineInOut",
        BackIn => "etBackIn",
        BackOut => "etBackOut",
        ElasticOut => "etElasticOut",
        BounceOut => "etBounceOut",
    }
}

impl Easing {
    /// The eased fraction for time fraction `t` (0..=1).
    pub fn apply(self, t: f64) -> f64 {
        use std::f64::consts::PI;
        let t = t.clamp(0.0, 1.0);
        let bounce_out = |t: f64| {
            let (n, d) = (7.5625, 2.75);
            if t < 1.0 / d {
                n * t * t
            } else if t < 2.0 / d {
                let t = t - 1.5 / d;
                n * t * t + 0.75
            } else if t < 2.5 / d {
                let t = t - 2.25 / d;
                n * t * t + 0.9375
            } else {
                let t = t - 2.625 / d;
                n * t * t + 0.984375
            }
        };
        const C1: f64 = 1.70158;
        match self {
            Easing::Linear => t,
            Easing::QuadIn => t * t,
            Easing::QuadOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::QuadInOut => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Easing::CubicIn => t * t * t,
            Easing::CubicOut => 1.0 - (1.0 - t).powi(3),
            Easing::CubicInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Easing::SineIn => 1.0 - (t * PI / 2.0).cos(),
            Easing::SineOut => (t * PI / 2.0).sin(),
            Easing::SineInOut => -((PI * t).cos() - 1.0) / 2.0,
            Easing::BackIn => (C1 + 1.0) * t * t * t - C1 * t * t,
            Easing::BackOut => 1.0 + (C1 + 1.0) * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2),
            Easing::ElasticOut => {
                if t == 0.0 || t == 1.0 {
                    t
                } else {
                    2f64.powf(-10.0 * t) * ((t * 10.0 - 0.75) * (2.0 * PI / 3.0)).sin() + 1.0
                }
            }
            Easing::BounceOut => bounce_out(t),
        }
    }
}

// Reduced motion lives in `utils` (N4: every control can ask it).
pub use crate::utils::{reduced_motion, set_reduced_motion};

/// `Animator`.
#[derive(Debug)]
pub struct Animator {
    pub(crate) base: ComponentBase,
    target: Option<ComponentId>,
    property_name: String,
    from: f64,
    to: f64,
    duration: i32,
    easing: Easing,
    looped: bool,
    auto_reverse: bool,
    active: bool,
    /// Destroy the animator when it finishes (made by [`animate`]).
    free_on_finish: bool,
    /// When the running animation started (shifted by `seek`).
    started: Option<Instant>,
    /// Whether the property is an `Int` (else a `Float`), learned at the
    /// first value of a run rather than on every tick.
    int_kind: Option<bool>,
    /// `OnFinished`: the animation reached its end (not fired while
    /// `Loop`).
    pub on_finished: Event<()>,
    /// `OnProcess`: a new value was set.
    pub on_process: Event<()>,
}

impl Default for Animator {
    fn default() -> Self {
        Animator {
            base: ComponentBase::default(),
            target: None,
            property_name: String::new(),
            from: 0.0,
            to: 100.0,
            duration: 250,
            easing: Easing::Linear,
            looped: false,
            auto_reverse: false,
            active: false,
            free_on_finish: false,
            started: None,
            int_kind: None,
            on_finished: Event::new(),
            on_process: Event::new(),
        }
    }
}

impl Animator {
    crate::property! {
        /// `Target`: the component whose property is animated.
        target, set_target: Option<ComponentId>;
        /// `PropertyName`: the property (a path: `Font.Size`).
        property_name, set_property_name: String;
        /// `From`: the start value.
        from, set_from: f64;
        /// `To`: the end value.
        to, set_to: f64;
        /// `Duration`: milliseconds from `From` to `To`.
        duration, set_duration: i32;
        /// `Easing`.
        easing, set_easing: Easing;
        /// `Loop`: start again at the end (`OnFinished` does not fire).
        looped, set_looped: bool;
        /// `AutoReverse`: run back to `From` after reaching `To`.
        auto_reverse, set_auto_reverse: bool;
    }
    /// `Active`: whether the animation runs.
    pub fn active(&self) -> bool {
        self.active
    }
    /// `Active :=`; the animation starts from `From` on the next idle
    /// (`start` starts it at once).
    pub fn set_active(&mut self, v: bool) {
        self.active = v;
        if !v {
            self.started = None;
        }
    }
    /// Whether it is running now.
    pub fn running(&self) -> bool {
        self.active && self.started.is_some()
    }
    /// `Start`: runs from `From` (straight to the end value when the
    /// system asks for reduced motion).
    pub fn start(&mut self, app: &mut App) {
        self.active = true;
        self.int_kind = None;
        if reduced_motion() {
            return self.stop_at_end(app);
        }
        self.started = Some(Instant::now());
        self.tick(app, Duration::ZERO);
    }
    /// `Stop`: stops where it is (`OnFinished` does not fire).
    pub fn stop(&mut self) {
        self.set_active(false);
    }
    /// `StopAtEnd`: sets the end value and finishes.
    pub fn stop_at_end(&mut self, app: &mut App) {
        let end = if self.auto_reverse {
            self.from
        } else {
            self.to
        };
        self.set_value(app, end);
        self.finish(app);
    }
    /// Moves the running animation to `ms` milliseconds after its start
    /// (for tests and scrubbing) and sets that value.
    pub fn seek(&mut self, app: &mut App, ms: u64) {
        if !self.active {
            return;
        }
        let d = Duration::from_millis(ms);
        self.started = Instant::now().checked_sub(d).or(Some(Instant::now()));
        self.tick(app, d);
    }
    /// The value at `elapsed` after the start, and whether the animation
    /// has ended (never with `Loop`).
    pub fn value_at(&self, elapsed: Duration) -> (f64, bool) {
        let dur = self.duration.max(1) as f64;
        let cycle = if self.auto_reverse { 2.0 * dur } else { dur };
        let mut t = elapsed.as_secs_f64() * 1000.0;
        let done = !self.looped && t >= cycle;
        if done {
            t = cycle;
        } else if self.looped {
            t %= cycle;
        }
        let f = if self.auto_reverse && t > dur {
            1.0 - (t - dur) / dur
        } else {
            (t / dur).min(1.0)
        };
        // A reversed run eases back along the same curve.
        let e = self.easing.apply(f);
        (self.from + (self.to - self.from) * e, done)
    }
    fn set_value(&mut self, app: &mut App, v: f64) {
        let (Some(t), false) = (self.target, self.property_name.is_empty()) else {
            return;
        };
        let Some(c) = app.get_dyn_mut(t) else { return };
        let int = match self.int_kind {
            Some(int) => int,
            None => {
                let int = match c.get_path(&self.property_name) {
                    Some(Value::Float(_)) => false,
                    Some(Value::Int(_)) => true,
                    _ => return,
                };
                self.int_kind = Some(int);
                int
            }
        };
        let value = if int {
            Value::Int(v.round() as i64)
        } else {
            Value::Float(v)
        };
        let _ = c.set_path(&self.property_name, value);
        crate::fire!(self.on_process, app, self, &mut ());
    }
    fn tick(&mut self, app: &mut App, elapsed: Duration) {
        let (v, done) = self.value_at(elapsed);
        self.set_value(app, v);
        if done {
            self.finish(app);
        }
    }
    fn finish(&mut self, app: &mut App) {
        self.active = false;
        self.started = None;
        crate::fire!(self.on_finished, app, self, &mut ());
        if self.free_on_finish {
            app.release(self.base.id());
        }
    }
}

crate::impl_component!(Animator, class = "Animator", base = base);

impl Component for Animator {
    fn wants_idle(&self) -> bool {
        self.active && !self.base.is_designing()
    }
    fn idle(&mut self, app: &mut App) {
        match self.started {
            None => self.start(app),
            Some(s) => self.tick(app, s.elapsed()),
        }
    }
    fn notification(&mut self, app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.target == Some(component) {
            self.target = None;
            self.set_active(false);
            // An `animate` animator never reaches its end now.
            if self.free_on_finish {
                app.release(self.base.id());
            }
        }
    }
}

crate::published! {
    impl Animator {
        @base base;
        Target: Ref (target, set_target);
        PropertyName: Str (property_name, set_property_name);
        From: Float (from, set_from);
        To: Float (to, set_to);
        Duration: Int (duration, set_duration);
        Easing: Ident (easing, set_easing);
        Loop: Bool (looped, set_looped);
        AutoReverse: Bool (auto_reverse, set_auto_reverse);
        Active: Bool (active, set_active);
        OnFinished: Event (on_finished);
        OnProcess: Event (on_process);
    }
}

/// Animates property `prop` of `target` from its current value to `to`
/// over `ms` milliseconds (`TAnimator.AnimateFloat`).  The animator is
/// owned by the target's owner and frees itself at the end.
pub fn animate(
    app: &mut App,
    target: impl Into<ComponentId>,
    prop: &str,
    to: f64,
    ms: i32,
) -> Handle<Animator> {
    animate_with(app, target, prop, to, ms, Easing::QuadOut)
}

/// [`animate`] with an easing curve.
pub fn animate_with(
    app: &mut App,
    target: impl Into<ComponentId>,
    prop: &str,
    to: f64,
    ms: i32,
    easing: Easing,
) -> Handle<Animator> {
    let target = target.into();
    let owner = app.get_dyn(target).and_then(|c| c.base().owner());
    let from = match app.get_dyn(target).and_then(|c| c.get_path(prop)) {
        Some(Value::Int(i)) => i as f64,
        Some(Value::Float(f)) => f,
        _ => to,
    };
    let h = app.create::<Animator>(owner);
    app.with_taken_as::<Animator, _>(h.id(), |app, a| {
        a.target = Some(target);
        a.property_name = prop.to_string();
        a.from = from;
        a.to = to;
        a.duration = ms;
        a.easing = easing;
        a.free_on_finish = true;
        a.start(app);
    });
    h
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Animator>();
}
