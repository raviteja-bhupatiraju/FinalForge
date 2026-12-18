//! `RadialGauge` and `LinearGauge`: a value between `Min` and `Max` on a
//! dial or a bar, with colored bands (good, warning, critical ranges),
//! ticks and a big value label.  Value changes animate (not with reduced
//! motion); with `ReadOnly` off a gauge is a slider (mouse and keys).

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

use super::{Tween, draw};

crate::ccl_enum! {
    /// `TGaugeBandKind`: what a band means (its color follows the style),
    /// or `gbCustom` (its `Color`).
    pub enum GaugeBandKind {
        Neutral => "gbNeutral",
        Good => "gbGood",
        Warning => "gbWarning",
        Critical => "gbCritical",
        Custom => "gbCustom",
    }
}

crate::ccl_enum! {
    /// `TRadialGaugeStyle`: a progress arc, or a needle over the bands.
    pub enum RadialGaugeStyle {
        Arc => "rgsArc",
        Needle => "rgsNeedle",
    }
}

crate::ccl_enum! {
    /// `TGaugeOrientation`.
    pub enum GaugeOrientation {
        Horizontal => "goHorizontal",
        Vertical => "goVertical",
    }
}

crate::ccl_enum! {
    /// `TLinearGaugeStyle`: a filled bar, or a pointer over the bands.
    pub enum LinearGaugeStyle {
        Bar => "lgsBar",
        Pointer => "lgsPointer",
    }
}

/// `TGaugeBand`: a range of values with a meaning.
#[derive(Clone, Debug, PartialEq)]
pub struct GaugeBand {
    pub start_value: f64,
    pub end_value: f64,
    pub kind: GaugeBandKind,
    /// The color of a `gbCustom` band.
    pub color: Color,
    /// What the range means (`Normal`, `High`): told to screen readers.
    pub caption: String,
}

impl Default for GaugeBand {
    fn default() -> Self {
        GaugeBand {
            start_value: 0.0,
            end_value: 0.0,
            kind: GaugeBandKind::Neutral,
            color: Color::DEFAULT,
            caption: String::new(),
        }
    }
}

impl GaugeBand {
    pub fn new(start: f64, end: f64, kind: GaugeBandKind) -> GaugeBand {
        GaugeBand {
            start_value: start,
            end_value: end,
            kind,
            ..Default::default()
        }
    }
    /// The color drawn for the band now (style, high contrast).
    pub fn draw_color(&self) -> Color {
        match self.kind {
            GaugeBandKind::Good => super::good_color(),
            GaugeBandKind::Warning => super::warning_color(),
            GaugeBandKind::Critical => super::critical_color(),
            GaugeBandKind::Custom if self.color != Color::DEFAULT && !crate::visuals::hc() => {
                self.color
            }
            _ => {
                if crate::visuals::hc() {
                    Color::WINDOW_TEXT
                } else {
                    super::data_color(0)
                }
            }
        }
    }
    fn contains(&self, v: f64) -> bool {
        let (a, b) = if self.start_value <= self.end_value {
            (self.start_value, self.end_value)
        } else {
            (self.end_value, self.start_value)
        };
        v >= a && v <= b
    }
}

impl CollectionItem for GaugeBand {
    fn display_name(&self) -> String {
        if self.caption.is_empty() {
            format!(
                "{} - {}",
                super::format_value(self.start_value, ""),
                super::format_value(self.end_value, "")
            )
        } else {
            self.caption.clone()
        }
    }
}

crate::published! {
    impl GaugeBand {
        StartValue: Float (start_value);
        EndValue: Float (end_value);
        Kind: Ident (kind);
        Color: Color (color);
        Caption: Str (caption);
    }
}

/// What both gauges have: range, value (animated), bands, labels, slider
/// behavior.
#[derive(Debug)]
pub struct GaugeCore {
    pub(crate) min: f64,
    pub(crate) max: f64,
    tween: Tween,
    pub(crate) animation_ms: i32,
    pub(crate) title: String,
    pub(crate) value_format: String,
    pub(crate) units: String,
    pub(crate) show_value: bool,
    pub(crate) show_ticks: bool,
    pub(crate) tick_count: i32,
    pub(crate) show_tick_labels: bool,
    /// `clDefault`: the color of the band holding the value, else the
    /// first data color.
    pub(crate) value_color: Color,
    pub(crate) read_only: bool,
    pub(crate) small_change: f64,
    pub(crate) large_change: f64,
    dragging: bool,
}

impl Default for GaugeCore {
    fn default() -> Self {
        GaugeCore {
            min: 0.0,
            max: 100.0,
            tween: Tween::new(0.0),
            animation_ms: 400,
            title: String::new(),
            value_format: "0".into(),
            units: String::new(),
            show_value: true,
            show_ticks: true,
            tick_count: 5,
            show_tick_labels: true,
            value_color: Color::DEFAULT,
            read_only: true,
            small_change: 1.0,
            large_change: 10.0,
            dragging: false,
        }
    }
}

/// The value the designer shows for a gauge left at its minimum.
fn sample(core: &GaugeCore) -> f64 {
    core.min + (core.max - core.min) * 0.68
}

impl GaugeCore {
    /// The value (where an animation is going).
    pub fn value(&self) -> f64 {
        self.tween.target()
    }
    /// The value drawn now (part way through an animation).
    pub fn shown_value(&self) -> f64 {
        self.tween.value()
    }
    fn lo_hi(&self) -> (f64, f64) {
        if self.max > self.min {
            (self.min, self.max)
        } else {
            (self.min, self.min + 1.0)
        }
    }
    /// `v` as a fraction of the range, 0..=1.
    pub fn fraction(&self, v: f64) -> f64 {
        let (lo, hi) = self.lo_hi();
        ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
    fn clamp(&self, v: f64) -> f64 {
        let (lo, hi) = self.lo_hi();
        if v.is_finite() { v.clamp(lo, hi) } else { lo }
    }
    /// Sets the value, animating from the shown one; returns when the
    /// animation ends.
    fn set(&mut self, v: f64, animate: bool) -> Option<std::time::Instant> {
        let v = self.clamp(v);
        if animate {
            self.tween.set(v, self.animation_ms.max(0) as u64)
        } else {
            self.tween.jump(v);
            None
        }
    }
    /// The value text (`ValueFormat`, then `Units`).
    pub fn value_text(&self, v: f64) -> String {
        let s = super::format_value(v, &self.value_format);
        if self.units.is_empty() {
            s
        } else {
            format!("{s} {}", self.units)
        }
    }
    pub(crate) fn value_draw_color(
        &self,
        bands: &Collection<GaugeBand>,
        v: f64,
        enabled: bool,
    ) -> Color {
        if !enabled {
            return Color::GRAY_TEXT;
        }
        if crate::visuals::hc() {
            return Color::HIGHLIGHT;
        }
        if self.value_color != Color::DEFAULT {
            return self.value_color;
        }
        band_at(bands, v)
            .filter(|b| b.kind != GaugeBandKind::Neutral)
            .map_or(super::data_color(0), |b| b.draw_color())
    }
    /// The tick values: `TickCount` intervals from `Min` to `Max`.
    pub fn ticks(&self) -> Vec<f64> {
        let (lo, hi) = self.lo_hi();
        let n = self.tick_count.clamp(1, 50);
        (0..=n)
            .map(|i| lo + (hi - lo) * i as f64 / n as f64)
            .collect()
    }
    /// What screen readers are told: the value, and its band's caption.
    pub fn accessible_value(&self, bands: &Collection<GaugeBand>) -> String {
        let v = self.value();
        let mut s = self.value_text(v);
        if let Some(b) = band_at(bands, v).filter(|b| !b.caption.is_empty()) {
            s.push_str(&format!(" ({})", b.caption));
        }
        s
    }
}

/// The band of `bands` holding `v` (the last that does).
pub fn band_at(bands: &Collection<GaugeBand>, v: f64) -> Option<&GaugeBand> {
    bands.iter().rev().find(|b| b.contains(v))
}

/// The key handling both gauges share: arrows by `SmallChange`, pages by
/// `LargeChange`, Home and End; a new value, if any.
fn key_value(core: &GaugeCore, key: VirtualKey) -> Option<f64> {
    let v = core.value();
    Some(match key {
        VirtualKey::RIGHT | VirtualKey::UP => v + core.small_change,
        VirtualKey::LEFT | VirtualKey::DOWN => v - core.small_change,
        VirtualKey::PRIOR => v + core.large_change,
        VirtualKey::NEXT => v - core.large_change,
        VirtualKey::HOME => core.min,
        VirtualKey::END => core.max,
        _ => return None,
    })
}

fn text_color(info: &PaintInfo) -> Color {
    if !info.enabled {
        Color::GRAY_TEXT
    } else if info.font.color == Color::DEFAULT {
        Color::WINDOW_TEXT
    } else {
        info.font.color
    }
}

fn scaled(font: &Font, factor: f64, bold: bool) -> Font {
    let base = if font.size > 0 { font.size } else { 9 };
    let mut f = Font {
        size: ((base as f64) * factor).round().max(6.0) as i32,
        ..font.clone()
    };
    if bold {
        f.style.include(FontStyle::Bold);
    }
    f
}

/// The track (the part of the range not reached).
fn track_color() -> Color {
    if crate::visuals::ml::on() {
        return crate::visuals::ml::tonal();
    }
    crate::graphics::themed_color(
        Color::Rgb(0xE6, 0xE6, 0xE3),
        Color::WINDOW,
        Color::WINDOW_TEXT,
        0.14,
    )
}

macro_rules! core_api {
    ($t:ty) => {
        impl $t {
            /// `Min`.
            pub fn min(&self) -> f64 {
                self.core.min
            }
            pub fn set_min(&mut self, v: f64) {
                self.core.min = v;
                let cur = self.core.value();
                self.core.set(cur, false);
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// `Max`.
            pub fn max(&self) -> f64 {
                self.core.max
            }
            pub fn set_max(&mut self, v: f64) {
                self.core.max = v;
                let cur = self.core.value();
                self.core.set(cur, false);
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// `Value` (where an animation is going).
            pub fn value(&self) -> f64 {
                self.core.value()
            }
            /// `Value :=`: clamped to the range; the needle or bar moves
            /// there over `AnimationMs` (at once with reduced motion or in
            /// the designer).  No event.
            pub fn set_value(&mut self, v: f64) {
                let animate = !self.ctl.is_designing() && self.ctl.handle().is_some();
                let until = self.core.set(v, animate);
                super::repaint_until(self.ctl.id(), until);
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// The value drawn now.
            pub fn shown_value(&self) -> f64 {
                self.core.shown_value()
            }
            /// Whether the value is still moving.
            pub fn animating(&self) -> bool {
                self.core.tween.running()
            }
            /// The value text as drawn (`ValueFormat` and `Units`).
            pub fn value_text(&self) -> String {
                self.core.value_text(self.core.value())
            }
            /// `Bands`.
            pub fn bands(&self) -> &Collection<GaugeBand> {
                &self.bands
            }
            pub fn bands_mut(&mut self) -> &mut Collection<GaugeBand> {
                self.ctl.mark_dirty(Dirty::PAINT);
                &mut self.bands
            }
            /// What screen readers are told: the value, and its band's
            /// caption.
            pub fn accessible_value(&self) -> String {
                self.core.accessible_value(&self.bands)
            }
            /// Replaces the bands with `(from, to, kind)` ranges.
            pub fn set_bands(&mut self, bands: &[(f64, f64, GaugeBandKind)]) {
                self.bands.clear();
                for (a, b, k) in bands {
                    self.bands.push(GaugeBand::new(*a, *b, *k));
                }
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// The shared state.
            pub fn core(&self) -> &GaugeCore {
                &self.core
            }
            fn user_set(&mut self, app: &mut App, v: f64) {
                if self.core.read_only {
                    return;
                }
                let old = self.core.value();
                let v = self.core.clamp(v);
                // The user's own moves follow the hand: no animation.
                self.core.set(v, false);
                self.ctl.invalidate();
                if (old - v).abs() > 1e-12 {
                    crate::fire!(self.on_change, app, self, &mut ());
                }
            }
        }
    };
}

macro_rules! core_setters {
    ($t:ty; $( $(#[$m:meta])* $get:ident, $set:ident : $ty:ty; )*) => {
        impl $t {
            $(
                $(#[$m])*
                pub fn $get(&self) -> $ty {
                    self.core.$get.clone()
                }
                pub fn $set(&mut self, v: $ty) {
                    self.core.$get = v;
                    self.ctl.mark_dirty(Dirty::PAINT);
                }
            )*
        }
    };
}

// ---------------------------------------------------------------------------
// RadialGauge
// ---------------------------------------------------------------------------

/// `RadialGauge`: a dial from `StartAngle` through `SweepAngle` degrees
/// (clockwise from three o'clock; the default opens at the bottom).
#[derive(Debug)]
pub struct RadialGauge {
    pub ctl: ControlBase,
    pub(crate) core: GaugeCore,
    pub(crate) bands: Collection<GaugeBand>,
    pub(crate) style: RadialGaugeStyle,
    pub(crate) start_angle: f64,
    pub(crate) sweep_angle: f64,
    /// The ring's width in pixels; 0: an eighth of the radius.
    pub(crate) thickness: i32,
    /// `OnChange`: the user moved the value (`ReadOnly` off).
    pub on_change: Event<()>,
}

impl Default for RadialGauge {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(160, 140);
        ctl.tab_stop = true;
        RadialGauge {
            ctl,
            core: GaugeCore::default(),
            bands: Collection::new(),
            style: RadialGaugeStyle::Arc,
            start_angle: 135.0,
            sweep_angle: 270.0,
            thickness: 0,
            on_change: Event::new(),
        }
    }
}

core_api!(RadialGauge);
core_setters! { RadialGauge;
    /// `AnimationMs`: how long a value change takes (0: at once).
    animation_ms, set_animation_ms: i32;
    /// `Title`: what the value is (under it).
    title, set_title: String;
    /// `ValueFormat`: a `FormatFloat` pattern (`0`, `0.0`, `0%`).
    value_format, set_value_format: String;
    /// `Units`: after the value, smaller (`rpm`, `°C`).
    units, set_units: String;
    /// `ShowValue`: the value label.
    show_value, set_show_value: bool;
    /// `ShowTicks`: tick marks.
    show_ticks, set_show_ticks: bool;
    /// `TickCount`: intervals between `Min` and `Max`.
    tick_count, set_tick_count: i32;
    /// `ShowTickLabels`: values at the ticks (the needle style) or the ends.
    show_tick_labels, set_show_tick_labels: bool;
    /// `ValueColor` (`clDefault`: the color of the value's band).
    value_color, set_value_color: Color;
    /// `ReadOnly`: off makes the gauge a slider.
    read_only, set_read_only: bool;
    /// `SmallChange`: an arrow key's step.
    small_change, set_small_change: f64;
    /// `LargeChange`: Page Up/Down's step.
    large_change, set_large_change: f64;
}

impl RadialGauge {
    crate::property! {
        /// `Style`: an arc, or a needle.
        style, set_style: RadialGaugeStyle => Dirty::PAINT;
        /// `StartAngle` in degrees, clockwise from three o'clock.
        start_angle, set_start_angle: f64 => Dirty::PAINT;
        /// `SweepAngle` in degrees (clockwise; up to 360).
        sweep_angle, set_sweep_angle: f64 => Dirty::PAINT;
        /// `Thickness` of the ring (0: by the size).
        thickness, set_thickness: i32 => Dirty::PAINT;
    }
    /// The dial: center and outer radius, fitted to the client with the
    /// title below.
    pub fn dial(&self) -> (f64, f64, f64) {
        let (w, h) = (self.ctl.width() as f64, self.ctl.height() as f64);
        let title_h = if self.core.title.is_empty() {
            0.0
        } else {
            18.0
        };
        let sweep = self.sweep_angle.clamp(1.0, 360.0);
        // The part of the circle below the center the sweep reaches.
        let end = self.start_angle + sweep;
        let mut below: f64 = 0.0;
        let mut a = self.start_angle;
        while a <= end {
            below = below.max(a.to_radians().sin());
            a += 5.0;
        }
        below = below.max(end.to_radians().sin());
        let below = below.max(0.25);
        let pad = 6.0;
        let avail_h = (h - title_h - 2.0 * pad).max(10.0);
        let r = (avail_h / (1.0 + below))
            .min((w - 2.0 * pad) / 2.0)
            .max(5.0);
        let cy = pad + r + ((avail_h - r * (1.0 + below)) / 2.0).max(0.0);
        (w / 2.0, cy, r)
    }
    fn ring(&self, r: f64) -> f64 {
        if self.thickness > 0 {
            (self.thickness as f64).min(r * 0.5)
        } else {
            (r * 0.14).clamp(4.0, 28.0)
        }
    }
    /// The angle (degrees) of value `v` on the dial.
    pub fn angle_of(&self, v: f64) -> f64 {
        self.start_angle + self.sweep_angle.clamp(1.0, 360.0) * self.core.fraction(v)
    }
    /// The value at client point `p` (on the dial's sweep), for dragging.
    pub fn value_at_point(&self, p: Point) -> Option<f64> {
        let (cx, cy, _) = self.dial();
        let (dx, dy) = (p.x as f64 - cx, p.y as f64 - cy);
        if dx.abs() < 1e-9 && dy.abs() < 1e-9 {
            return None;
        }
        let sweep = self.sweep_angle.clamp(1.0, 360.0);
        let mut a = dy.atan2(dx).to_degrees() - self.start_angle;
        a = a.rem_euclid(360.0);
        if a > sweep {
            // Outside the sweep: the nearer end.
            a = if a - sweep < 360.0 - a { sweep } else { 0.0 };
        }
        let (lo, hi) = self.core.lo_hi();
        Some(lo + (hi - lo) * a / sweep)
    }
}

crate::impl_component!(RadialGauge, class = "RadialGauge", control = ctl);
impl Component for RadialGauge {}

impl Control for RadialGauge {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        !self.core.read_only && key_value(&self.core, key).is_some()
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(160, 140))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if self.core.read_only {
            return;
        }
        if let Some(v) = args.key.and_then(|k| key_value(&self.core, k)) {
            args.key = None;
            self.user_set(app, v);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if !self.core.read_only
            && args.button == MouseButton::Left
            && let Some(v) = self.value_at_point(Point::new(args.x, args.y))
        {
            self.core.dragging = true;
            self.user_set(app, v);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        if self.core.dragging
            && let Some(v) = self.value_at_point(Point::new(args.x, args.y))
        {
            self.user_set(app, v);
        }
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.core.dragging = false;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let core = &self.core;
        let v = if self.ctl.is_designing() && core.value() == core.min && core.min < core.max {
            sample(core)
        } else {
            core.shown_value()
        };
        let fg = text_color(info);
        if c.character_cell().is_some() {
            let line = format!("{} {}", core.title, core.value_text(v));
            c.text_rect(
                r,
                line.trim(),
                &info.font,
                fg,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let (cx, cy, rad) = self.dial();
        let ring = self.ring(rad);
        let sweep = self.sweep_angle.clamp(1.0, 360.0);
        let start = self.start_angle;
        let value_color = core.value_draw_color(&self.bands, v, info.enabled);
        let track = if crate::visuals::hc() {
            info.color
        } else {
            track_color()
        };
        let frac = core.fraction(v);
        match self.style {
            RadialGaugeStyle::Arc => {
                let mid = rad - ring / 2.0;
                // Bands: a thin ring just outside the track.
                let band_w = if self.bands.is_empty() {
                    0.0
                } else {
                    (ring * 0.28).clamp(2.0, 6.0)
                };
                let mid = mid - if band_w > 0.0 { band_w + 2.0 } else { 0.0 } * 0.5;
                let ring_r = mid;
                draw::stroke(c, &draw::arc(cx, cy, ring_r, start, sweep), ring, track);
                if crate::visuals::hc() {
                    // An outline so the empty track shows.
                    let seg = draw::ring_segment(
                        cx,
                        cy,
                        ring_r - ring / 2.0,
                        ring_r + ring / 2.0,
                        start,
                        sweep,
                    );
                    let mut inner = draw::ring_segment(
                        cx,
                        cy,
                        ring_r - ring / 2.0 + 1.0,
                        ring_r + ring / 2.0 - 1.0,
                        start + 0.5,
                        sweep - 1.0,
                    );
                    inner.reverse();
                    draw::fill(c, &[seg, inner], Color::WINDOW_TEXT);
                }
                if frac > 0.0005 {
                    draw::stroke(
                        c,
                        &draw::arc(cx, cy, ring_r, start, sweep * frac),
                        ring,
                        value_color,
                    );
                }
                if band_w > 0.0 {
                    let br = ring_r + ring / 2.0 + 2.0 + band_w / 2.0;
                    for b in self.bands.iter() {
                        let (f0, f1) = (
                            core.fraction(b.start_value.min(b.end_value)),
                            core.fraction(b.start_value.max(b.end_value)),
                        );
                        if f1 - f0 > 0.0005 {
                            let seg = draw::ring_segment(
                                cx,
                                cy,
                                br - band_w / 2.0,
                                br + band_w / 2.0,
                                start + sweep * f0,
                                sweep * (f1 - f0),
                            );
                            draw::fill(c, &[seg], b.draw_color());
                        }
                    }
                }
                if core.show_ticks {
                    let (t0, t1) = (
                        ring_r - ring / 2.0 - 3.0,
                        ring_r - ring / 2.0 - 3.0 - (ring * 0.35).clamp(3.0, 6.0),
                    );
                    for t in core.ticks() {
                        let a = self.angle_of(t).to_radians();
                        let (ca, sa) = (a.cos(), a.sin());
                        draw::stroke(
                            c,
                            &[(cx + t0 * ca, cy + t0 * sa), (cx + t1 * ca, cy + t1 * sa)],
                            1.0,
                            crate::visuals::mix(info.color, super::muted_text_color(), 0.55),
                        );
                    }
                }
                if core.show_tick_labels {
                    // Min and max under the ends of the arc.
                    let small = scaled(&info.font, 0.85, false);
                    for (val, ang) in [(core.min, start), (core.max, start + sweep)] {
                        let a = ang.to_radians();
                        let (x, y) = (
                            cx + ring_r * a.cos(),
                            cy + ring_r * a.sin() + ring / 2.0 + 2.0,
                        );
                        let s = super::format_value(val, &core.value_format);
                        let ts = c.text_extent(&s, &small);
                        let tx = (x - ts.cx as f64 / 2.0).round() as i32;
                        if (y as i32 + ts.cy) <= r.bottom {
                            c.text_out(
                                Point::new(tx.clamp(0, (r.right - ts.cx).max(0)), y.round() as i32),
                                &s,
                                &small,
                                super::muted_text_color(),
                            );
                        }
                    }
                }
            }
            RadialGaugeStyle::Needle => {
                let ring_r = rad - ring / 2.0;
                // The bands make the ring; where there are none, the track.
                draw::stroke(c, &draw::arc(cx, cy, ring_r, start, sweep), ring, track);
                for b in self.bands.iter() {
                    let (f0, f1) = (
                        core.fraction(b.start_value.min(b.end_value)),
                        core.fraction(b.start_value.max(b.end_value)),
                    );
                    if f1 - f0 > 0.0005 {
                        let seg = draw::ring_segment(
                            cx,
                            cy,
                            ring_r - ring / 2.0,
                            ring_r + ring / 2.0,
                            start + sweep * f0,
                            sweep * (f1 - f0),
                        );
                        draw::fill(c, &[seg], b.draw_color());
                    }
                }
                if self.bands.is_empty() && frac > 0.0005 {
                    let seg = draw::ring_segment(
                        cx,
                        cy,
                        ring_r - ring / 2.0,
                        ring_r + ring / 2.0,
                        start,
                        sweep * frac,
                    );
                    draw::fill(c, &[seg], value_color);
                }
                let inner = ring_r - ring / 2.0;
                let small = scaled(&info.font, 0.85, false);
                if core.show_ticks {
                    let ticks = core.ticks();
                    let last = ticks.len().saturating_sub(1);
                    for (i, t) in ticks.iter().enumerate() {
                        let a = self.angle_of(*t).to_radians();
                        let (ca, sa) = (a.cos(), a.sin());
                        let len = (ring * 0.6).clamp(4.0, 8.0);
                        draw::stroke(
                            c,
                            &[
                                (cx + (inner - 2.0) * ca, cy + (inner - 2.0) * sa),
                                (cx + (inner - 2.0 - len) * ca, cy + (inner - 2.0 - len) * sa),
                            ],
                            1.0,
                            super::muted_text_color(),
                        );
                        // The ends' labels go under the ring (below), clear of the value.
                        let end = sweep < 359.0 && (i == 0 || i == last);
                        if core.show_tick_labels && rad > 40.0 && !end {
                            let s = super::format_value(*t, &core.value_format);
                            let ts = c.text_extent(&s, &small);
                            let lr = inner - 4.0 - len - (ts.cx.max(ts.cy) as f64) * 0.6;
                            // A label the needle points at gives way to it.
                            let gap = (self.angle_of(v).to_radians() - a).abs();
                            if gap < (ts.cx.max(ts.cy) as f64 / 2.0 + 3.0) / lr.max(1.0) {
                                continue;
                            }
                            let (x, y) = (
                                cx + lr * ca - ts.cx as f64 / 2.0,
                                cy + lr * sa - ts.cy as f64 / 2.0,
                            );
                            c.text_out(
                                Point::new(x.round() as i32, y.round() as i32),
                                &s,
                                &small,
                                super::muted_text_color(),
                            );
                        }
                    }
                }
                // The needle: a tapered shape from the hub to near the ring.
                let a = self.angle_of(v).to_radians();
                let (ca, sa) = (a.cos(), a.sin());
                let len = inner - 4.0;
                let base = (rad * 0.05).clamp(2.0, 5.0);
                let needle_color = if info.enabled {
                    if crate::visuals::hc() {
                        Color::WINDOW_TEXT
                    } else {
                        crate::graphics::themed_color(
                            Color::Rgb(0x30, 0x30, 0x30),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.85,
                        )
                    }
                } else {
                    Color::GRAY_TEXT
                };
                let tip = (cx + len * ca, cy + len * sa);
                let tail = (cx - base * 2.0 * ca, cy - base * 2.0 * sa);
                let (nx, ny) = (-sa * base, ca * base);
                draw::fill(
                    c,
                    &[vec![tip, (cx + nx, cy + ny), tail, (cx - nx, cy - ny)]],
                    needle_color,
                );
                draw::disc(c, cx, cy, base * 1.8, needle_color);
                draw::disc(c, cx, cy, base * 0.8, info.color);
                if core.show_tick_labels && sweep < 359.0 {
                    for (val, ang) in [(core.min, start), (core.max, start + sweep)] {
                        let a = ang.to_radians();
                        let (x, y) = (
                            cx + ring_r * a.cos(),
                            cy + ring_r * a.sin() + ring / 2.0 + 2.0,
                        );
                        let s = super::format_value(val, &core.value_format);
                        let ts = c.text_extent(&s, &small);
                        let tx = (x - ts.cx as f64 / 2.0).round() as i32;
                        if (y as i32 + ts.cy)
                            <= r.bottom - if core.title.is_empty() { 0 } else { 18 }
                            || a.sin() < 0.5
                        {
                            c.text_out(
                                Point::new(tx.clamp(0, (r.right - ts.cx).max(0)), y.round() as i32),
                                &s,
                                &small,
                                super::muted_text_color(),
                            );
                        }
                    }
                }
            }
        }
        // The value, big, in the middle (below the hub for the needle).
        if core.show_value {
            let big = match self.style {
                RadialGaugeStyle::Arc => scaled(&info.font, (rad / 34.0).clamp(1.2, 3.2), true),
                RadialGaugeStyle::Needle => scaled(&info.font, (rad / 50.0).clamp(1.0, 2.2), true),
            };
            let text = super::format_value(v, &core.value_format);
            let ts = c.text_extent(&text, &big);
            let units_font = scaled(&info.font, (rad / 60.0).clamp(0.9, 1.4), false);
            let us = if core.units.is_empty() {
                Size::default()
            } else {
                c.text_extent(&core.units, &units_font)
            };
            let gap = if core.units.is_empty() { 0 } else { 3 };
            let total = ts.cx + gap + us.cx;
            let y = match self.style {
                RadialGaugeStyle::Arc => cy - ts.cy as f64 / 2.0,
                RadialGaugeStyle::Needle => cy + rad * 0.2,
            };
            let x = (cx - total as f64 / 2.0).round() as i32;
            let y = y.round() as i32;
            c.text_out(Point::new(x, y), &text, &big, fg);
            if !core.units.is_empty() {
                c.text_out(
                    Point::new(x + ts.cx + gap, y + ts.cy - us.cy - (ts.cy / 10)),
                    &core.units,
                    &units_font,
                    super::muted_text_color(),
                );
            }
        }
        if !core.title.is_empty() {
            let tr = Rect::new(2, r.bottom - 20, r.right - 2, r.bottom - 2);
            let t = draw::fit_text(c, &core.title, &info.font, tr.width());
            c.text_rect(
                tr,
                &t,
                &info.font,
                if info.enabled {
                    super::muted_text_color()
                } else {
                    Color::GRAY_TEXT
                },
                Alignment::Center,
                TextLayout::Center,
            );
        }
        crate::visuals::focus_ring(c, info, r, 6);
    }
}

crate::published! {
    impl RadialGauge {
        @base ctl;
        Min: Float { get(s) s.core.min; set(s, v) s.set_min(v); }
        Max: Float { get(s) s.core.max; set(s, v) s.set_max(v); }
        Value: Float { get(s) s.core.value(); set(s, v) s.set_value(v); }
        Style: Ident (style, set_style);
        StartAngle: Float (start_angle, set_start_angle);
        SweepAngle: Float (sweep_angle, set_sweep_angle);
        Thickness: Int (thickness, set_thickness);
        Bands: Collection (bands);
        Title: Str { get(s) s.core.title.clone(); set(s, v) s.set_title(v); }
        ValueFormat: Str { get(s) s.core.value_format.clone(); set(s, v) s.set_value_format(v); }
        Units: Str { get(s) s.core.units.clone(); set(s, v) s.set_units(v); }
        ShowValue: Bool { get(s) s.core.show_value; set(s, v) s.set_show_value(v); }
        ShowTicks: Bool { get(s) s.core.show_ticks; set(s, v) s.set_show_ticks(v); }
        TickCount: Int { get(s) s.core.tick_count; set(s, v) s.set_tick_count(v); }
        ShowTickLabels: Bool { get(s) s.core.show_tick_labels; set(s, v) s.set_show_tick_labels(v); }
        ValueColor: Color { get(s) s.core.value_color; set(s, v) s.set_value_color(v); }
        ReadOnly: Bool { get(s) s.core.read_only; set(s, v) s.set_read_only(v); }
        SmallChange: Float { get(s) s.core.small_change; set(s, v) s.set_small_change(v); }
        LargeChange: Float { get(s) s.core.large_change; set(s, v) s.set_large_change(v); }
        AnimationMs: Int { get(s) s.core.animation_ms; set(s, v) s.set_animation_ms(v); }
        OnChange: Event (on_change);
    }
}

// ---------------------------------------------------------------------------
// LinearGauge
// ---------------------------------------------------------------------------

/// `LinearGauge`: a horizontal or vertical scale, filled to the value or
/// with a pointer at it, the bands as a strip along it.
#[derive(Debug)]
pub struct LinearGauge {
    pub ctl: ControlBase,
    pub(crate) core: GaugeCore,
    pub(crate) bands: Collection<GaugeBand>,
    pub(crate) style: LinearGaugeStyle,
    pub(crate) orientation: GaugeOrientation,
    /// The bar's thickness in pixels.
    pub(crate) thickness: i32,
    /// `OnChange`: the user moved the value (`ReadOnly` off).
    pub on_change: Event<()>,
}

impl Default for LinearGauge {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(220, 64);
        ctl.tab_stop = true;
        LinearGauge {
            ctl,
            core: GaugeCore::default(),
            bands: Collection::new(),
            style: LinearGaugeStyle::Bar,
            orientation: GaugeOrientation::Horizontal,
            thickness: 8,
            on_change: Event::new(),
        }
    }
}

core_api!(LinearGauge);
core_setters! { LinearGauge;
    /// `AnimationMs`: how long a value change takes (0: at once).
    animation_ms, set_animation_ms: i32;
    /// `Title`: what the value is.
    title, set_title: String;
    /// `ValueFormat`: a `FormatFloat` pattern.
    value_format, set_value_format: String;
    /// `Units`: after the value.
    units, set_units: String;
    /// `ShowValue`: the value label.
    show_value, set_show_value: bool;
    /// `ShowTicks`: tick marks.
    show_ticks, set_show_ticks: bool;
    /// `TickCount`: intervals between `Min` and `Max`.
    tick_count, set_tick_count: i32;
    /// `ShowTickLabels`: values under the ticks.
    show_tick_labels, set_show_tick_labels: bool;
    /// `ValueColor` (`clDefault`: the color of the value's band).
    value_color, set_value_color: Color;
    /// `ReadOnly`: off makes the gauge a slider.
    read_only, set_read_only: bool;
    /// `SmallChange`.
    small_change, set_small_change: f64;
    /// `LargeChange`.
    large_change, set_large_change: f64;
}

/// The parts of a linear gauge (client coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearLayout {
    /// The bar (track).
    pub bar: Rect,
    /// The title and value line (horizontal), or the value on top
    /// (vertical).
    pub header: Rect,
    /// Tick labels.
    pub scale: Rect,
}

impl LinearGauge {
    crate::property! {
        /// `Style`: a filled bar, or a pointer.
        style, set_style: LinearGaugeStyle => Dirty::PAINT;
        /// `Orientation`: `goHorizontal` or `goVertical`.
        orientation, set_orientation: GaugeOrientation => Dirty::PAINT;
        /// `Thickness` of the bar in pixels.
        thickness, set_thickness: i32 => Dirty::PAINT;
    }
    pub(crate) fn vertical(&self) -> bool {
        self.orientation == GaugeOrientation::Vertical
    }
    /// Where the parts go (text 16 px high).
    pub fn layout(&self) -> LinearLayout {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let th = self.thickness.clamp(2, 64);
        let line = 18;
        let pad = 6;
        let has_header = self.core.show_value || !self.core.title.is_empty();
        if self.vertical() {
            let header = Rect::new(0, 0, w, if has_header { line } else { 0 });
            let footer = if self.core.title.is_empty() { 0 } else { line };
            let top = header.bottom + pad + 3;
            let bottom = h - footer - pad - 3;
            let x = if self.core.show_tick_labels {
                (w - th) / 2 - 12
            } else {
                (w - th) / 2
            };
            let bar = Rect::new(x, top, x + th, bottom.max(top + 1));
            LinearLayout {
                bar,
                header,
                scale: Rect::new(bar.right + 6, top - 8, w, bottom + 8),
            }
        } else {
            let header = Rect::new(0, 0, w, if has_header { line } else { 0 });
            let top = header.bottom
                + if has_header { 6 } else { 2 }
                + if self.style == LinearGaugeStyle::Pointer {
                    7
                } else {
                    0
                };
            // Room for the end caps and the pointer at either end.
            let bar = Rect::new(pad, top, (w - pad).max(pad + 1), top + th);
            let band = if self.bands.is_empty() { 0 } else { 6 };
            LinearLayout {
                bar,
                header,
                scale: Rect::new(0, bar.bottom + band + 3, w, h),
            }
        }
    }
    /// Where value `v` lies on the bar (x for horizontal, y for vertical).
    pub fn pos_of(&self, v: f64) -> f64 {
        let b = self.layout().bar;
        let f = self.core.fraction(v);
        if self.vertical() {
            b.bottom as f64 - (b.height() as f64) * f
        } else {
            b.left as f64 + (b.width() as f64) * f
        }
    }
    /// The value at client point `p`, for dragging.
    pub fn value_at_point(&self, p: Point) -> Option<f64> {
        let b = self.layout().bar;
        let f = if self.vertical() {
            (b.bottom - p.y) as f64 / b.height().max(1) as f64
        } else {
            (p.x - b.left) as f64 / b.width().max(1) as f64
        };
        let (lo, hi) = self.core.lo_hi();
        Some(lo + (hi - lo) * f.clamp(0.0, 1.0))
    }
}

crate::impl_component!(LinearGauge, class = "LinearGauge", control = ctl);
impl Component for LinearGauge {}

impl Control for LinearGauge {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        !self.core.read_only && key_value(&self.core, key).is_some()
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        Some(if self.vertical() {
            Size::new(64, 200)
        } else {
            Size::new(220, 64)
        })
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if self.core.read_only {
            return;
        }
        if let Some(v) = args.key.and_then(|k| key_value(&self.core, k)) {
            args.key = None;
            self.user_set(app, v);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if !self.core.read_only
            && args.button == MouseButton::Left
            && let Some(v) = self.value_at_point(Point::new(args.x, args.y))
        {
            self.core.dragging = true;
            self.user_set(app, v);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        if self.core.dragging
            && let Some(v) = self.value_at_point(Point::new(args.x, args.y))
        {
            self.user_set(app, v);
        }
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.core.dragging = false;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let core = &self.core;
        let v = if self.ctl.is_designing() && core.value() == core.min && core.min < core.max {
            sample(core)
        } else {
            core.shown_value()
        };
        let fg = text_color(info);
        if let Some(cell) = c.character_cell() {
            let cols = (r.width() / cell.cx.max(1)).max(4) as usize;
            let label = core.value_text(v);
            let bar_cols = cols.saturating_sub(label.chars().count() + 1).max(2);
            let filled = (core.fraction(v) * bar_cols as f64).round() as usize;
            let s = format!(
                "{}{} {}",
                "█".repeat(filled),
                "░".repeat(bar_cols - filled),
                label
            );
            c.text_out(Point::new(0, 0), &s, &info.font, fg);
            return;
        }
        let lay = self.layout();
        let b = lay.bar;
        let vertical = self.vertical();
        let (l, t, rr, bb) = (b.left as f64, b.top as f64, b.right as f64, b.bottom as f64);
        let rad = (if vertical { rr - l } else { bb - t }) / 2.0;
        let track = if crate::visuals::hc() {
            info.color
        } else {
            track_color()
        };
        draw::round_rect(c, l, t, rr, bb, rad, track);
        if crate::visuals::hc() {
            draw::round_frame(c, l, t, rr, bb, rad, Color::WINDOW_TEXT);
        }
        let value_color = core.value_draw_color(&self.bands, v, info.enabled);
        let p = self.pos_of(v);
        // The bands: a strip beside the bar (below, or left when vertical).
        if !self.bands.is_empty() {
            for band in self.bands.iter() {
                let (a, z) = (
                    self.pos_of(band.start_value.min(band.end_value)),
                    self.pos_of(band.start_value.max(band.end_value)),
                );
                let (a, z) = if a <= z { (a, z) } else { (z, a) };
                if z - a < 0.5 {
                    continue;
                }
                if vertical {
                    draw::round_rect(c, l - 7.0, a, l - 3.0, z, 1.5, band.draw_color());
                } else {
                    draw::round_rect(c, a, bb + 3.0, z, bb + 7.0, 1.5, band.draw_color());
                }
            }
        }
        match self.style {
            LinearGaugeStyle::Bar => {
                if core.fraction(v) > 0.0005 {
                    if vertical {
                        draw::round_rect(c, l, p.min(bb - 2.0 * rad), rr, bb, rad, value_color);
                    } else {
                        draw::round_rect(c, l, t, p.max(l + 2.0 * rad), bb, rad, value_color);
                    }
                }
            }
            LinearGaugeStyle::Pointer => {
                // A triangle pointing at the bar, with a ring of the
                // background.
                let s = 7.0;
                let tri = if vertical {
                    vec![
                        (rr + 2.0, p),
                        (rr + 2.0 + s, p - s * 0.8),
                        (rr + 2.0 + s, p + s * 0.8),
                    ]
                } else {
                    vec![
                        (p, t - 2.0),
                        (p - s * 0.8, t - 2.0 - s),
                        (p + s * 0.8, t - 2.0 - s),
                    ]
                };
                draw::fill(c, &[tri], value_color);
                if vertical {
                    draw::stroke(c, &[(l - 1.0, p), (rr + 1.0, p)], 2.0, value_color);
                } else {
                    draw::stroke(c, &[(p, t - 1.0), (p, bb + 1.0)], 2.0, value_color);
                }
            }
        }
        let small = scaled(&info.font, 0.85, false);
        if core.show_ticks || core.show_tick_labels {
            let ticks = core.ticks();
            let n = ticks.len();
            for (i, tv) in ticks.iter().enumerate() {
                let q = self.pos_of(*tv);
                if core.show_ticks {
                    if vertical {
                        let x = rr + 3.0;
                        draw::stroke(c, &[(x, q), (x + 3.0, q)], 1.0, super::muted_text_color());
                    } else {
                        let y = lay.scale.top as f64;
                        draw::stroke(c, &[(q, y), (q, y + 3.0)], 1.0, super::muted_text_color());
                    }
                }
                if core.show_tick_labels {
                    let s = super::format_value(*tv, &core.value_format);
                    let ts = c.text_extent(&s, &small);
                    if vertical {
                        let pt = Point::new(b.right + 9, (q - ts.cy as f64 / 2.0).round() as i32);
                        c.text_out(pt, &s, &small, super::muted_text_color());
                    } else {
                        // End labels stay inside; the rest center on their tick.
                        let x = if i == 0 {
                            b.left
                        } else if i + 1 == n {
                            b.right - ts.cx
                        } else {
                            (q - ts.cx as f64 / 2.0).round() as i32
                        };
                        let y = lay.scale.top + if core.show_ticks { 4 } else { 1 };
                        if y + ts.cy <= r.bottom + 2 {
                            c.text_out(
                                Point::new(x.clamp(0, (r.right - ts.cx).max(0)), y),
                                &s,
                                &small,
                                super::muted_text_color(),
                            );
                        }
                    }
                }
            }
        }
        // Title left, value right (horizontal); value on top, title under
        // (vertical).
        let value_font = scaled(&info.font, 1.15, true);
        let text = core.value_text(v);
        if vertical {
            if core.show_value {
                c.text_rect(
                    lay.header,
                    &text,
                    &value_font,
                    fg,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            if !core.title.is_empty() {
                let tr = Rect::new(0, r.bottom - 18, r.right, r.bottom);
                let tt = draw::fit_text(c, &core.title, &info.font, tr.width());
                c.text_rect(
                    tr,
                    &tt,
                    &info.font,
                    super::muted_text_color(),
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        } else {
            let mut title_r = Rect::new(b.left, lay.header.top, b.right, lay.header.bottom);
            if core.show_value {
                let ts = c.text_extent(&text, &value_font);
                c.text_rect(
                    Rect::new(b.right - ts.cx, lay.header.top, b.right, lay.header.bottom),
                    &text,
                    &value_font,
                    fg,
                    Alignment::RightJustify,
                    TextLayout::Center,
                );
                title_r.right = b.right - ts.cx - 8;
            }
            if !core.title.is_empty() {
                let tt = draw::fit_text(c, &core.title, &info.font, title_r.width());
                c.text_rect(
                    title_r,
                    &tt,
                    &info.font,
                    if info.enabled {
                        super::muted_text_color()
                    } else {
                        Color::GRAY_TEXT
                    },
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        crate::visuals::focus_ring(c, info, r, 4);
    }
}

crate::published! {
    impl LinearGauge {
        @base ctl;
        Min: Float { get(s) s.core.min; set(s, v) s.set_min(v); }
        Max: Float { get(s) s.core.max; set(s, v) s.set_max(v); }
        Value: Float { get(s) s.core.value(); set(s, v) s.set_value(v); }
        Style: Ident (style, set_style);
        Orientation: Ident (orientation, set_orientation);
        Thickness: Int (thickness, set_thickness);
        Bands: Collection (bands);
        Title: Str { get(s) s.core.title.clone(); set(s, v) s.set_title(v); }
        ValueFormat: Str { get(s) s.core.value_format.clone(); set(s, v) s.set_value_format(v); }
        Units: Str { get(s) s.core.units.clone(); set(s, v) s.set_units(v); }
        ShowValue: Bool { get(s) s.core.show_value; set(s, v) s.set_show_value(v); }
        ShowTicks: Bool { get(s) s.core.show_ticks; set(s, v) s.set_show_ticks(v); }
        TickCount: Int { get(s) s.core.tick_count; set(s, v) s.set_tick_count(v); }
        ShowTickLabels: Bool { get(s) s.core.show_tick_labels; set(s, v) s.set_show_tick_labels(v); }
        ValueColor: Color { get(s) s.core.value_color; set(s, v) s.set_value_color(v); }
        ReadOnly: Bool { get(s) s.core.read_only; set(s, v) s.set_read_only(v); }
        SmallChange: Float { get(s) s.core.small_change; set(s, v) s.set_small_change(v); }
        LargeChange: Float { get(s) s.core.large_change; set(s, v) s.set_large_change(v); }
        AnimationMs: Int { get(s) s.core.animation_ms; set(s, v) s.set_animation_ms(v); }
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<RadialGauge>();
    classes.register::<LinearGauge>();
    #[cfg(feature = "accessibility")]
    {
        use crate::access::{AccessibleRole, set_class_accessible_info};
        set_class_accessible_info::<RadialGauge>(|g, _app, info| {
            info.role = if g.core.read_only {
                AccessibleRole::ProgressBar
            } else {
                AccessibleRole::Slider
            };
            if info.name.is_empty() {
                info.name = g.core.title.clone();
            }
            info.value = Some(g.accessible_value());
            info.states.read_only = g.core.read_only;
        });
        set_class_accessible_info::<LinearGauge>(|g, _app, info| {
            info.role = if g.core.read_only {
                AccessibleRole::ProgressBar
            } else {
                AccessibleRole::Slider
            };
            if info.name.is_empty() {
                info.name = g.core.title.clone();
            }
            info.value = Some(g.accessible_value());
            info.states.read_only = g.core.read_only;
        });
    }
}
