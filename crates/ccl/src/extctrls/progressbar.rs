//! `ProgressBar`.

use super::*;

// ---------------------------------------------------------------------------
// ProgressBar
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum ProgressBarOrientation {
        Horizontal => "pbHorizontal",
        Vertical => "pbVertical",
    }
}

crate::ccl_enum! {
    /// `TProgressBarStyle`: a bar of `Position`, or a marquee for work of
    /// unknown length.
    pub enum ProgressBarStyle {
        Normal => "pbstNormal",
        Marquee => "pbstMarquee",
    }
}

crate::ccl_enum! {
    /// `TProgressBarState`: the bar's color on Windows (green, red, yellow).
    pub enum ProgressBarState {
        Normal => "pbsNormal",
        Error => "pbsError",
        Paused => "pbsPaused",
    }
}

/// The width of the moving block of a marquee, as a fraction of the bar.
const MARQUEE_FRACTION: f64 = 0.25;

/// `ProgressBar`.  Native on Win32/GTK; with `BarShowText` or a
/// `BarColor`, it is drawn by CCL.
#[derive(Debug)]
pub struct ProgressBar {
    pub(crate) ctl: ControlBase,
    min: i32,
    max: i32,
    position: i32,
    pub(crate) step: i32,
    pub(crate) orientation: ProgressBarOrientation,
    pub(crate) smooth: bool,
    pub(crate) style: ProgressBarStyle,
    pub(crate) marquee_interval: i32,
    pub(crate) state: ProgressBarState,
    pub(crate) bar_show_text: bool,
    pub(crate) bar_color: Color,
    pub(crate) background_color: Color,
    /// Where the marquee block is, in 1/1000 of the bar (CCL-drawn bars).
    marquee_pos: i32,
    marquee_due: Option<Instant>,
}

impl Default for ProgressBar {
    fn default() -> Self {
        ProgressBar {
            ctl: ControlBase::with_size(100, 20),
            min: 0,
            max: 100,
            position: 0,
            step: 10,
            orientation: ProgressBarOrientation::Horizontal,
            smooth: false,
            style: ProgressBarStyle::Normal,
            marquee_interval: 10,
            state: ProgressBarState::Normal,
            bar_show_text: false,
            bar_color: Color::DEFAULT,
            background_color: Color::DEFAULT,
            marquee_pos: 0,
            marquee_due: None,
        }
    }
}

impl ProgressBar {
    pub fn position(&self) -> i32 {
        self.position
    }
    pub fn set_position(&mut self, p: i32) {
        let p = p.clamp(self.min, self.max.max(self.min));
        if p != self.position {
            self.position = p;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn min(&self) -> i32 {
        self.min
    }
    pub fn set_min(&mut self, v: i32) {
        self.min = v;
        self.set_position(self.position);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    pub fn max(&self) -> i32 {
        self.max
    }
    pub fn set_max(&mut self, v: i32) {
        self.max = v;
        self.set_position(self.position);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    crate::property! {
        /// `Step`: the amount `step_it` advances the position by.
        step, set_step: i32;
        /// `Orientation`: fill horizontally or vertically.
        orientation, set_orientation: ProgressBarOrientation => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `Smooth`: a continuous bar instead of blocks.
        smooth, set_smooth: bool => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `Style`: a bar of `Position` or a marquee.
        style, set_style: ProgressBarStyle => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `MarqueeInterval`: milliseconds between marquee steps.
        marquee_interval, set_marquee_interval: i32 => Dirty::CONTENT;
        /// `State`: normal, error (red) or paused (yellow).
        state, set_state: ProgressBarState => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `BarShowText`: the percentage is written on the bar.
        bar_show_text, set_bar_show_text: bool => Dirty::PAINT | Dirty::RECREATE;
        /// `BarColor`: the fill color (`clDefault`: the theme's).
        bar_color, set_bar_color: Color => Dirty::PAINT | Dirty::RECREATE;
        /// `BackgroundColor`: the color of the empty part.
        background_color, set_background_color: Color => Dirty::PAINT;
    }
    /// `StepIt`: advances by `Step`; past `Max` it starts over from `Min`
    /// (as the Windows control does).
    pub fn step_it(&mut self) {
        let next = self.position.saturating_add(self.step);
        if self.step > 0 && next > self.max {
            self.set_position(
                self.min + (next - self.max - 1).rem_euclid((self.max - self.min).max(0) + 1),
            );
        } else if self.step < 0 && next < self.min {
            self.set_position(
                self.max - (self.min - next - 1).rem_euclid((self.max - self.min).max(0) + 1),
            );
        } else {
            self.set_position(next);
        }
    }
    /// `StepBy`: advances by `delta` (clamped, no wrap).
    pub fn step_by(&mut self, delta: i32) {
        self.set_position(self.position.saturating_add(delta));
    }
    /// Completed fraction in `0.0..=1.0`.
    pub fn fraction(&self) -> f64 {
        let range = (self.max - self.min).max(1) as f64;
        ((self.position - self.min) as f64 / range).clamp(0.0, 1.0)
    }
    /// Drawn by CCL instead of the native bar (which cannot show text or
    /// take a color under visual styles).  Changing `Style` or `State`
    /// recreates the control.
    pub fn is_custom_drawn(&self) -> bool {
        // A native bar shows a marquee and the error / paused colors only
        // with visual styles (common controls 6), so CCL draws those too.
        self.bar_show_text || self.bar_color != Color::DEFAULT || self.style == ProgressBarStyle::Marquee || self.state != ProgressBarState::Normal
            // The native bar has no dark look.
            || crate::styles::is_dark()
    }
    /// Where the marquee block starts, in 1/1000 of the bar.
    pub fn marquee_position(&self) -> i32 {
        self.marquee_pos
    }
    /// The fill color for `State` and `BarColor`.
    fn fill_color(&self) -> Color {
        match self.state {
            ProgressBarState::Error if crate::visuals::ml::on() => crate::visuals::ml::error(),
            ProgressBarState::Error => Color::Rgb(218, 38, 38),
            ProgressBarState::Paused => Color::Rgb(218, 203, 38),
            ProgressBarState::Normal if self.bar_color != Color::DEFAULT => self.bar_color,
            ProgressBarState::Normal if crate::visuals::ml::on() => crate::visuals::ml::primary(),
            ProgressBarState::Normal => {
                crate::visuals::chrome_tokens().map_or(Color::Rgb(6, 176, 37), |t| t.progress)
            }
        }
    }
    fn animating(&self) -> bool {
        self.style == ProgressBarStyle::Marquee
            && self.state != ProgressBarState::Paused
            && self.ctl.visible()
            && !self.ctl.base.is_designing()
    }
}

crate::impl_component!(ProgressBar, class = "ProgressBar", control = ctl);

impl Component for ProgressBar {
    fn wants_idle(&self) -> bool {
        self.animating()
    }
    /// Moves the marquee block of a CCL-drawn bar (a native one moves its own).
    fn idle(&mut self, app: &mut App) {
        // CTRLS-26: off screen the marquee stands still.
        if !crate::motion::on_screen(app, &self.ctl) {
            self.marquee_due = None;
            return;
        }
        let now = Instant::now();
        match self.marquee_due {
            Some(due) if now < due => {}
            _ => {
                if self.marquee_due.is_some() {
                    self.marquee_pos = (self.marquee_pos + 20) % 1250;
                    self.ctl.invalidate();
                }
                self.marquee_due =
                    Some(now + Duration::from_millis(self.marquee_interval.max(1) as u64 * 3));
            }
        }
    }
}

impl Control for ProgressBar {
    fn native_kind(&self) -> NativeKind {
        if self.is_custom_drawn() {
            NativeKind::Custom
        } else {
            NativeKind::ProgressBar
        }
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let back = if self.background_color == Color::DEFAULT {
            Color::WINDOW
        } else {
            self.background_color
        };
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        let vertical = self.orientation == ProgressBarOrientation::Vertical;
        let inner = if material {
            // A slim (4 dp) rounded track centered in the control, the fill rounded too.
            c.fill_rect(r, back);
            let t = 4.min(if vertical { r.width() } else { r.height() });
            let mid = if vertical {
                Rect::bounds((r.width() - t) / 2, 0, t, r.height())
            } else {
                Rect::bounds(0, (r.height() - t) / 2, r.width(), t)
            };
            crate::visuals::ml::fill_rr(c, mid, t / 2, crate::visuals::ml::tonal());
            mid
        } else {
            c.fill_rect(r, back);
            c.frame_rect(r, Color::System(SystemColor::BtnShadow));
            r.inflate(-1, -1)
        };
        let len = if vertical {
            inner.height()
        } else {
            inner.width()
        };
        // The filled span along the bar, from its start.
        let (from, to) = if self.style == ProgressBarStyle::Marquee {
            let block = (len as f64 * MARQUEE_FRACTION) as i32;
            let start = (len + block) * self.marquee_pos / 1000 - block;
            (start.max(0), (start + block).min(len))
        } else {
            (0, (len as f64 * self.fraction()) as i32)
        };
        let filled = if vertical {
            Rect::new(
                inner.left,
                inner.bottom - to,
                inner.right,
                inner.bottom - from,
            )
        } else {
            Rect::new(inner.left + from, inner.top, inner.left + to, inner.bottom)
        };
        if !filled.is_empty() {
            let fill = if c.character_cell().is_some() {
                Color::HIGHLIGHT
            } else {
                self.fill_color()
            };
            if material {
                crate::visuals::ml::fill_rr(c, filled, 2, fill);
            } else {
                c.fill_rect(filled, fill);
            }
        }
        if self.bar_show_text && self.style == ProgressBarStyle::Normal {
            let text = format!("{}%", (self.fraction() * 100.0).round() as i32);
            let color = if info.font.color == Color::DEFAULT {
                Color::WINDOW_TEXT
            } else {
                info.font.color
            };
            c.text_rect(
                r,
                &text,
                &info.font,
                color,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

crate::published! {
    impl ProgressBar {
        @base ctl;
        Min: Int { get(s) s.min; set(s, v) s.set_min(v); }
        Max: Int { get(s) s.max; set(s, v) s.set_max(v); }
        Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        Step: Int (step, set_step);
        Orientation: Ident (orientation, set_orientation);
        Smooth: Bool (smooth, set_smooth);
        Style: Ident (style, set_style);
        MarqueeInterval: Int (marquee_interval, set_marquee_interval);
        State: Ident (state, set_state);
        BarShowText: Bool (bar_show_text, set_bar_show_text);
        BarColor: Color (bar_color, set_bar_color);
        BackgroundColor: Color (background_color, set_background_color);
    }
}
