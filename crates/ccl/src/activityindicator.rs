//! `ActivityIndicator` (VCL `TActivityIndicator`): a spinning busy sign.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::graphics::{Canvas, TextMetrics};
use crate::types::*;

crate::ccl_enum! {
    /// `TActivityIndicatorType`.
    pub enum ActivityIndicatorType {
        MomentumDots => "aitMomentumDots",
        RotatingSector => "aitRotatingSector",
        SectorRing => "aitSectorRing",
    }
}

crate::ccl_enum! {
    /// `TActivityIndicatorSize`: 24, 32, 48 or 64 pixels.
    pub enum ActivityIndicatorSize {
        Small => "aisSmall",
        Medium => "aisMedium",
        Large => "aisLarge",
        XLarge => "aisXLarge",
    }
}

crate::ccl_enum! {
    /// `TActivityIndicatorColor`: dark marks for light backgrounds, or light ones.
    pub enum ActivityIndicatorColor {
        Black => "aicBlack",
        White => "aicWhite",
    }
}

impl ActivityIndicatorSize {
    pub fn pixels(self) -> i32 {
        match self {
            ActivityIndicatorSize::Small => 24,
            ActivityIndicatorSize::Medium => 32,
            ActivityIndicatorSize::Large => 48,
            ActivityIndicatorSize::XLarge => 64,
        }
    }
}

/// The number of frames in one turn.
pub const ACTIVITY_FRAMES: i32 = 12;

/// `ActivityIndicator`: while `Animate`, steps one frame every
/// `FrameDelay` milliseconds.
#[derive(Debug)]
pub struct ActivityIndicator {
    pub ctl: ControlBase,
    animate: bool,
    pub(crate) frame_delay: i32,
    pub(crate) indicator_type: ActivityIndicatorType,
    indicator_size: ActivityIndicatorSize,
    pub(crate) indicator_color: ActivityIndicatorColor,
    frame: i32,
    due: Option<Instant>,
}

impl Default for ActivityIndicator {
    fn default() -> Self {
        ActivityIndicator {
            ctl: ControlBase::with_size(32, 32),
            animate: false,
            frame_delay: 50,
            indicator_type: ActivityIndicatorType::MomentumDots,
            indicator_size: ActivityIndicatorSize::Medium,
            indicator_color: ActivityIndicatorColor::Black,
            frame: 0,
            due: None,
        }
    }
}

impl ActivityIndicator {
    crate::property! {
        /// `FrameDelay`: milliseconds per frame.
        frame_delay, set_frame_delay: i32;
        /// `IndicatorType`: dots chasing round, a rotating sector or a ring.
        indicator_type, set_indicator_type: ActivityIndicatorType => Dirty::PAINT;
        /// `IndicatorColor`: dark or light marks.
        indicator_color, set_indicator_color: ActivityIndicatorColor => Dirty::PAINT;
    }
    /// `Animate`: the indicator turns.
    pub fn animate(&self) -> bool {
        self.animate
    }
    pub fn set_animate(&mut self, v: bool) {
        if v != self.animate {
            self.animate = v;
            self.due = None;
            self.ctl.invalidate();
        }
    }
    /// `StartAnimation`.
    pub fn start_animation(&mut self) {
        self.set_animate(true);
    }
    /// `StopAnimation`.
    pub fn stop_animation(&mut self) {
        self.set_animate(false);
    }
    /// `IndicatorSize`: also sizes the control.
    pub fn indicator_size(&self) -> ActivityIndicatorSize {
        self.indicator_size
    }
    pub fn set_indicator_size(&mut self, s: ActivityIndicatorSize) {
        self.indicator_size = s;
        let px = s.pixels();
        let b = self.ctl.bounds();
        self.ctl.set_bounds(b.left, b.top, px, px);
    }
    /// The frame shown, `0..ACTIVITY_FRAMES`.
    pub fn frame(&self) -> i32 {
        self.frame
    }
}

crate::impl_component!(
    ActivityIndicator,
    class = "ActivityIndicator",
    control = ctl
);

impl Component for ActivityIndicator {
    fn wants_idle(&self) -> bool {
        self.animate && self.ctl.visible() && !self.ctl.base.is_designing()
    }
    fn idle(&mut self, app: &mut App) {
        // CTRLS-26: off screen (hidden page, minimized window) it stands still.
        if !crate::motion::on_screen(app, &self.ctl) {
            self.due = None;
            return;
        }
        let now = Instant::now();
        match self.due {
            Some(d) if now < d => {}
            Some(_) => {
                self.frame = (self.frame + 1) % ACTIVITY_FRAMES;
                self.ctl.invalidate();
                self.due = Some(now + Duration::from_millis(self.frame_delay.max(1) as u64));
            }
            None => self.due = Some(now + Duration::from_millis(self.frame_delay.max(1) as u64)),
        }
    }
}

impl Control for ActivityIndicator {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        let px = self.indicator_size.pixels();
        Some(Size::new(px, px))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        if !self.animate {
            return;
        }
        // High contrast: system colors; dark marks turn light on a dark
        // palette.
        let (dark, light) = match self.indicator_color {
            _ if crate::visuals::hc() => (Color::WINDOW_TEXT, Color::GRAY_TEXT),
            ActivityIndicatorColor::Black => (
                crate::styles::adapt(Color::Rgb(40, 40, 40)),
                crate::styles::adapt(Color::Rgb(200, 200, 200)),
            ),
            ActivityIndicatorColor::White => (Color::WHITE, Color::Rgb(110, 110, 110)),
        };
        if c.character_cell().is_some() {
            let s = ["|", "/", "-", "\\"][(self.frame % 4) as usize];
            c.text_rect(
                r,
                s,
                &info.font,
                dark,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        if crate::visuals::ml::on() {
            // The Material look: a rotating arc of the primary color over a faint ring, like the circular progress.
            let size = r.width().min(r.height());
            let w = (size / 10).max(3);
            let ring = Rect::bounds(
                (r.width() - size) / 2 + w / 2,
                (r.height() - size) / 2 + w / 2,
                size - w,
                size - w,
            );
            crate::visuals::ml::ring_circle(c, ring, w, crate::visuals::ml::outline_variant());
            let (cx, cy) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
            let rad = f64::from(size - w) / 2.0;
            let start = std::f64::consts::TAU * f64::from(self.frame) / f64::from(ACTIVITY_FRAMES);
            let pts: Vec<(f64, f64)> = (0..=16)
                .map(|k| {
                    let a = start + std::f64::consts::TAU * 0.3 * f64::from(k) / 16.0;
                    (cx + rad * a.cos(), cy + rad * a.sin())
                })
                .collect();
            crate::visuals::ml::stroke(c, &pts, w, crate::visuals::ml::primary());
            return;
        }
        let size = r.width().min(r.height());
        let (cx, cy) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
        let radius = size as f64 / 2.0 - size as f64 / 8.0;
        let dot = (size / 8).max(2);
        let n = ACTIVITY_FRAMES;
        for i in 0..n {
            let a = std::f64::consts::TAU * i as f64 / n as f64 - std::f64::consts::FRAC_PI_2;
            let (x, y) = (cx + radius * a.cos(), cy + radius * a.sin());
            let behind = (self.frame - i).rem_euclid(n);
            let (show, color, d) = match self.indicator_type {
                // Five dots chasing round, shrinking behind the leader.
                ActivityIndicatorType::MomentumDots => (behind < 5, dark, dot - behind / 2),
                // A quarter of the ring, dark at its head.
                ActivityIndicatorType::RotatingSector => {
                    (behind < n / 4, if behind == 0 { dark } else { light }, dot)
                }
                // The whole ring, one dark sector.
                ActivityIndicatorType::SectorRing => {
                    (true, if behind < 2 { dark } else { light }, dot)
                }
            };
            if show {
                let d = d.max(1);
                c.fill_ellipse(
                    Rect::bounds(
                        (x - d as f64 / 2.0).round() as i32,
                        (y - d as f64 / 2.0).round() as i32,
                        d,
                        d,
                    ),
                    color,
                );
            }
        }
    }
}

crate::published! {
    impl ActivityIndicator {
        @base ctl;
        Animate: Bool { get(s) s.animate; set(s, v) s.set_animate(v); }
        FrameDelay: Int (frame_delay, set_frame_delay);
        IndicatorType: Ident (indicator_type, set_indicator_type);
        IndicatorSize: Ident { get(s) s.indicator_size; set(s, v) s.set_indicator_size(v); }
        IndicatorColor: Ident (indicator_color, set_indicator_color);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<ActivityIndicator>();
}
