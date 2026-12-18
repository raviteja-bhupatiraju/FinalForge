//! `Rating`: a row of stars for a score ("3.5 of 5"), read-only or
//! editable with the mouse (the stars under it light up as a preview) and
//! the keyboard.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics};
use crate::messages::*;
use crate::types::*;

/// `Rating`: `Value` from 0 to `MaxValue` stars, in whole steps or halves
/// (`AllowHalf`).  A click sets the value under the mouse (with
/// `AllowClear`, a click on the current value clears it); the arrow keys
/// step, Home and End go to 0 and `MaxValue`, a digit sets that many stars.
#[derive(Debug)]
pub struct Rating {
    pub ctl: ControlBase,
    value: f64,
    pub(crate) max_value: i32,
    pub(crate) allow_half: bool,
    pub(crate) read_only: bool,
    pub(crate) allow_clear: bool,
    pub(crate) star_size: i32,
    pub(crate) spacing: i32,
    pub(crate) star_color: Color,
    /// The value under the mouse (the preview).
    hover: Option<f64>,
    pub on_change: Event<()>,
}

impl Default for Rating {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(128, 28);
        ctl.tab_stop = true;
        ctl.auto_size = true;
        Rating {
            ctl,
            value: 0.0,
            max_value: 5,
            allow_half: false,
            read_only: false,
            allow_clear: true,
            star_size: 20,
            spacing: 4,
            star_color: Color::DEFAULT,
            hover: None,
            on_change: Event::new(),
        }
    }
}

/// The room left around the stars for the focus ring.
const MARGIN: i32 = 5;

/// The gold of a lit star.
fn gold() -> Color {
    crate::styles::pick(Color::Rgb(242, 172, 0), Color::Rgb(255, 196, 40))
}

/// The five-pointed star in the square `r`.
pub fn star_path(r: Rect) -> Vec<PointF> {
    let s = f64::from(r.width().min(r.height()));
    let (cx, cy) = (
        f64::from(r.left) + f64::from(r.width()) / 2.0,
        f64::from(r.top) + f64::from(r.height()) / 2.0 + s * 0.04,
    );
    let (outer, inner) = (s * 0.5, s * 0.5 * 0.42);
    (0..10)
        .map(|i| {
            let a = std::f64::consts::PI * f64::from(i) / 5.0 - std::f64::consts::FRAC_PI_2;
            let rad = if i % 2 == 0 { outer } else { inner };
            (cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect()
}

impl Rating {
    crate::property! {
        /// `MaxValue`: the number of stars.
        max_value, set_max_value: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `AllowHalf`: half stars (steps of 0.5).
        allow_half, set_allow_half: bool => Dirty::PAINT;
        /// `ReadOnly`: shows the value; no mouse or keys.
        read_only, set_read_only: bool => Dirty::PAINT;
        /// `AllowClear`: a click on the current value sets 0.
        allow_clear, set_allow_clear: bool;
        /// `StarSize`.
        star_size, set_star_size: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `Spacing`: between stars.
        spacing, set_spacing: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `StarColor`: lit stars (`clDefault`: gold).
        star_color, set_star_color: Color => Dirty::PAINT;
    }
    /// `Value`.
    pub fn value(&self) -> f64 {
        self.value
    }
    /// `Value` from code: snapped to the step, clamped; no events.
    pub fn set_value(&mut self, v: f64) {
        let v = self.snap(v);
        if v != self.value {
            self.value = v;
            self.ctl.invalidate();
        }
    }
    /// The step: 0.5 with `AllowHalf`, else 1.
    pub fn step(&self) -> f64 {
        if self.allow_half { 0.5 } else { 1.0 }
    }
    fn snap(&self, v: f64) -> f64 {
        let s = self.step();
        let v = if v.is_finite() { v } else { 0.0 };
        ((v / s).round() * s).clamp(0.0, f64::from(self.max_value.max(1)))
    }
    /// Sets the value as the user does: `OnChange` when it changed.
    pub fn change_value(&mut self, app: &mut App, v: f64) -> bool {
        let v = self.snap(v);
        if v == self.value {
            return false;
        }
        self.value = v;
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    /// The value previewed under the mouse.
    pub fn hover_value(&self) -> Option<f64> {
        self.hover
    }
    /// Star `i`'s square (client coordinates).
    pub fn star_rect(&self, i: i32) -> Rect {
        let s = self.star_size.max(6);
        Rect::bounds(
            MARGIN + i * (s + self.spacing.max(0)),
            (self.ctl.height() - s) / 2,
            s,
            s,
        )
    }
    /// The value a click at `x` gives (`None`: left of the stars).
    pub fn value_at(&self, x: i32) -> Option<f64> {
        let s = self.star_size.max(6);
        let pitch = s + self.spacing.max(0);
        let n = self.max_value.max(1);
        let dx = x - MARGIN;
        if dx < -MARGIN || x > self.star_rect(n - 1).right + MARGIN {
            return None;
        }
        let i = (dx.max(0) / pitch).min(n - 1);
        let within = (dx - i * pitch).clamp(0, s);
        let v = f64::from(i)
            + if self.allow_half && within * 2 < s {
                0.5
            } else {
                1.0
            };
        Some(v)
    }
    /// "3.5 of 5 stars".
    pub fn value_text(&self) -> String {
        let v = if self.value.fract() == 0.0 {
            format!("{}", self.value as i64)
        } else {
            format!("{}", self.value)
        };
        format!("{v} of {} stars", self.max_value.max(1))
    }
    fn editable(&self) -> bool {
        !self.read_only && self.ctl.enabled()
    }
}

crate::impl_component!(Rating, class = "Rating", control = ctl);
impl Component for Rating {}

impl Control for Rating {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        self.ctl.tab_stop
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        let n = self.max_value.max(1);
        let s = self.star_size.max(6);
        Some(Size::new(
            2 * MARGIN + n * s + (n - 1) * self.spacing.max(0),
            s + 2 * MARGIN,
        ))
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let h = if self.editable() {
            self.value_at(args.x)
        } else {
            None
        };
        if h != self.hover {
            self.hover = h;
            self.ctl.invalidate();
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hover.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button != MouseButton::Left || !self.editable() {
            return;
        }
        if let Some(v) = self.value_at(args.x) {
            let v = if self.allow_clear && self.snap(v) == self.value {
                0.0
            } else {
                v
            };
            self.change_value(app, v);
            // The preview would hide a cleared value.
            if v == 0.0 {
                self.hover = None;
            }
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if !self.editable() {
            return;
        }
        let Some(k) = args.key else { return };
        let step = self.step();
        let max = f64::from(self.max_value.max(1));
        let v = match k {
            VirtualKey::LEFT | VirtualKey::DOWN => self.value - step,
            VirtualKey::RIGHT | VirtualKey::UP => self.value + step,
            VirtualKey::HOME => 0.0,
            VirtualKey::END => max,
            VirtualKey(d @ 0x30..=0x39) => f64::from(d - 0x30),
            VirtualKey(d @ 0x60..=0x69) => f64::from(d - 0x60),
            _ => return,
        };
        args.key = None;
        self.change_value(app, v);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let n = self.max_value.max(1);
        let shown = self.hover.unwrap_or(self.value);
        if c.character_cell().is_some() {
            let s: String = (0..n)
                .map(|i| {
                    if f64::from(i) + 1.0 <= shown {
                        '*'
                    } else if f64::from(i) + 0.5 <= shown {
                        '+'
                    } else {
                        '.'
                    }
                })
                .collect();
            c.text_out(
                Point::new(0, 0),
                &s,
                &info.font,
                if info.enabled {
                    Color::WINDOW_TEXT
                } else {
                    Color::GRAY_TEXT
                },
            );
            return;
        }
        let hc = crate::visuals::hc();
        let lit = if hc {
            if info.enabled {
                Color::HIGHLIGHT
            } else {
                Color::GRAY_TEXT
            }
        } else if !info.enabled {
            crate::graphics::themed_color(
                Color::Rgb(176, 176, 180),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.4,
            )
        } else if self.star_color == Color::DEFAULT {
            gold()
        } else {
            self.star_color
        };
        // The preview is a shade lighter than the value.
        let lit = if self.hover.is_some() && !hc {
            crate::visuals::mix(lit, info.color, 0.25)
        } else {
            lit
        };
        let empty = crate::graphics::themed_color(
            Color::Rgb(214, 214, 218),
            Color::BTN_FACE,
            Color::BTN_TEXT,
            0.26,
        );
        let old = c.set_antialias(true);
        for i in 0..n {
            let sr = self.star_rect(i);
            let path = star_path(sr);
            let part = (shown - f64::from(i)).clamp(0.0, 1.0);
            if hc {
                // System colors: an outlined star, filled when lit.
                if part > 0.0 {
                    fill_part(c, &path, sr, part, lit);
                }
                let pen = crate::graphics::Pen::new(
                    if info.enabled {
                        Color::WINDOW_TEXT
                    } else {
                        Color::GRAY_TEXT
                    },
                    1,
                );
                let outline = crate::graphics::stroke_outline(&path, true, &pen);
                c.fill_path(&outline, pen.color, FillRule::NonZero);
            } else {
                if part < 1.0 {
                    c.fill_path(std::slice::from_ref(&path), empty, FillRule::NonZero);
                }
                if part > 0.0 {
                    fill_part(c, &path, sr, part, lit);
                }
            }
        }
        c.set_antialias(old);
        let row = Rect::new(
            self.star_rect(0).left - 4,
            self.star_rect(0).top - 4,
            self.star_rect(n - 1).right + 4,
            self.star_rect(0).bottom + 4,
        );
        crate::visuals::focus_ring(c, info, row, 6);
    }
}

/// Fills the left `part` (0..=1) of the star `path` in `sr`.
fn fill_part(c: &mut dyn Canvas, path: &[PointF], sr: Rect, part: f64, color: Color) {
    if part >= 1.0 {
        c.fill_path(&[path.to_vec()], color, FillRule::NonZero);
        return;
    }
    let state = crate::graphics::save_state(c);
    let w = (f64::from(sr.width()) * part).round() as i32;
    crate::graphics::intersect_clip_rect(
        c,
        Rect::new(sr.left - 1, sr.top - 1, sr.left + w, sr.bottom + 1),
    );
    c.fill_path(&[path.to_vec()], color, FillRule::NonZero);
    crate::graphics::restore_state(c, state);
}

crate::published! {
    impl Rating {
        @base ctl;
        // Before `Value`, which they bound and snap.
        MaxValue: Int (max_value, set_max_value);
        AllowHalf: Bool (allow_half, set_allow_half);
        Value: Float { get(s) s.value; set(s, v) s.set_value(v); }
        ReadOnly: Bool (read_only, set_read_only);
        AllowClear: Bool (allow_clear, set_allow_clear);
        StarSize: Int (star_size, set_star_size);
        Spacing: Int (spacing, set_spacing);
        StarColor: Color (star_color, set_star_color);
        AutoSize: Bool { get(s) s.ctl.auto_size(); set(s, v) s.ctl.set_auto_size(v); }
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Rating>();
}

#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::set_class_accessible_info;
    use crate::access::tree::{AccessAction, set_class_accessible_action};
    set_class_accessible_info::<Rating>(|r, _app, info| {
        info.value = Some(r.value_text());
        info.states.read_only = r.read_only;
        if info.name.is_empty() {
            info.name = "Rating".into();
        }
    });
    set_class_accessible_action::<Rating>(|r, app, item, a| {
        if item.is_some() || r.read_only {
            return None;
        }
        let v = match a {
            AccessAction::SetNumericValue(v) => *v,
            AccessAction::SetValue(s) => s.split_whitespace().next()?.parse().ok()?,
            AccessAction::Increment => r.value + r.step(),
            AccessAction::Decrement => r.value - r.step(),
            _ => return None,
        };
        r.change_value(app, v);
        Some(true)
    });
}
