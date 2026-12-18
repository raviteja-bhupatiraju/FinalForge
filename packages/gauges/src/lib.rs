//! A sample component package for Final Forge: Component > Install
//! Package..., pick this folder, and its classes are on the Gauges page.
//! A package is an ordinary crate with `register_classes`.
//!
//! - `Gauge` (Delphi's `TGauge`): a bar, pie, needle or text showing a
//!   value between `MinValue` and `MaxValue`.
//! - `LED` (`TJvLED`): a lamp that can blink.
//! - `SegmentedLEDDisplay` (`TJvSegmentedLEDDisplay`): seven-segment digits.
//! - `DialButton` (`TJvDialButton`): a knob turned with the mouse or keys.
//! - `Clock` (`TJvClock`): an analog or digital clock.
//! - `Counter`: a number that code steps (non-visual).

use std::time::{Duration, Instant};

use ccl::controls::{Dirty, PaintInfo};
use ccl::graphics::{Canvas, PenStyle};
use ccl::messages::{KeyArgs, MouseArgs, MouseMoveArgs, MouseWheelArgs};
use ccl::prelude::*;

// ---------------------------------------------------------------------------
// Gauge
// ---------------------------------------------------------------------------

ccl::ccl_enum! {
    /// `TGaugeKind`.
    pub enum GaugeKind {
        Text => "gkText",
        HorizontalBar => "gkHorizontalBar",
        VerticalBar => "gkVerticalBar",
        Pie => "gkPie",
        Needle => "gkNeedle",
    }
}

/// `Gauge`: `Value` (`Progress`) between `MinValue` and `Max` (`MaxValue`).
#[derive(Debug)]
pub struct Gauge {
    ctl: ControlBase,
    value: i32,
    min: i32,
    max: i32,
    bar_color: Color,
    back_color: Color,
    show_text: bool,
    kind: GaugeKind,
    /// `OnFull`: the value reached `Max`.
    pub on_full: Event<()>,
    /// `Value` reached `Max`: `OnFull` fires at the next idle (a setter
    /// has no App to fire it with).
    full_pending: bool,
}

impl Default for Gauge {
    fn default() -> Self {
        Gauge {
            ctl: ControlBase::with_size(160, 22),
            value: 40,
            min: 0,
            max: 100,
            bar_color: Color::Rgb(46, 158, 68),
            back_color: Color::WINDOW,
            show_text: true,
            kind: GaugeKind::HorizontalBar,
            on_full: Event::new(),
            full_pending: false,
        }
    }
}

impl Gauge {
    pub fn value(&self) -> i32 {
        self.value
    }
    pub fn set_value(&mut self, v: i32) {
        // `clamp` panics on a `Max` below `MinValue`.
        let v = v.clamp(self.min, self.max.max(self.min));
        if v != self.value {
            // Reaching `Max` from below (not staying there) fires `OnFull`;
            // not a value streamed in.
            if v >= self.max && self.value < self.max && !self.ctl.base.is_loading() {
                self.full_pending = true;
            }
            self.value = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `AddProgress`.
    pub fn add_progress(&mut self, delta: i32) {
        self.set_value(self.value.saturating_add(delta));
    }
    /// `PercentDone`.
    pub fn percent_done(&self) -> i32 {
        // EXT-33: widen before subtracting, so a wide range cannot overflow `i32`.
        let (min, max, v) = (self.min as i64, self.max as i64, self.value as i64);
        let span = (max - min).max(1);
        ((v.clamp(min, max.max(min)) - min) * 100 / span) as i32
    }
    ccl::property! {
        max, set_max: i32 => Dirty::PAINT;
        min, set_min: i32 => Dirty::PAINT;
        bar_color, set_bar_color: Color => Dirty::PAINT;
        back_color, set_back_color: Color => Dirty::PAINT;
        show_text, set_show_text: bool => Dirty::PAINT;
        kind, set_kind: GaugeKind => Dirty::PAINT;
    }
}

ccl::impl_component!(Gauge, class = "Gauge", control = ctl);
impl Component for Gauge {
    fn wants_idle(&self) -> bool {
        self.full_pending
    }
    fn idle(&mut self, app: &mut App) {
        if std::mem::take(&mut self.full_pending) {
            ccl::fire!(self.on_full, app, self, &mut ());
        }
    }
}

/// The point at `angle` radians (0 = right, counter-clockwise) and
/// `radius` from `(cx, cy)`.
fn polar(cx: f64, cy: f64, radius: f64, angle: f64) -> Point {
    Point::new(
        (cx + radius * angle.cos()).round() as i32,
        (cy - radius * angle.sin()).round() as i32,
    )
}

impl Control for Gauge {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, self.back_color);
        let pct = self.percent_done();
        let frac = pct as f64 / 100.0;
        match self.kind {
            GaugeKind::Text => {}
            GaugeKind::HorizontalBar => {
                let filled = ((r.width() - 2) as f64 * frac) as i32;
                if filled > 0 {
                    c.fill_rect(Rect::new(1, 1, 1 + filled, r.bottom - 1), self.bar_color);
                }
            }
            GaugeKind::VerticalBar => {
                let filled = ((r.height() - 2) as f64 * frac) as i32;
                if filled > 0 {
                    c.fill_rect(
                        Rect::new(1, r.bottom - 1 - filled, r.right - 1, r.bottom - 1),
                        self.bar_color,
                    );
                }
            }
            GaugeKind::Pie => {
                let d = r.width().min(r.height()) - 4;
                let pr = Rect::new(
                    (r.width() - d) / 2,
                    (r.height() - d) / 2,
                    (r.width() - d) / 2 + d,
                    (r.height() - d) / 2 + d,
                );
                c.ellipse(pr, Color::GRAY);
                if pct > 0 {
                    // A fan of points from 12 o'clock clockwise.
                    let (cx, cy, rad) = (
                        pr.left as f64 + d as f64 / 2.0,
                        pr.top as f64 + d as f64 / 2.0,
                        d as f64 / 2.0,
                    );
                    let steps = (pct * 64 / 100).max(1);
                    let mut pts = vec![Point::new(cx.round() as i32, cy.round() as i32)];
                    for i in 0..=steps {
                        let a = std::f64::consts::FRAC_PI_2
                            - std::f64::consts::TAU * frac * i as f64 / steps as f64;
                        pts.push(polar(cx, cy, rad, a));
                    }
                    c.fill_polygon(&pts, self.bar_color);
                }
            }
            GaugeKind::Needle => {
                // A half dial with the needle from its center.
                let (cx, cy) = (r.width() as f64 / 2.0, r.height() as f64 - 3.0);
                let rad = (r.width() as f64 / 2.0 - 3.0)
                    .min(r.height() as f64 - 6.0)
                    .max(2.0);
                let arc: Vec<Point> = (0..=32)
                    .map(|i| polar(cx, cy, rad, std::f64::consts::PI * i as f64 / 32.0))
                    .collect();
                c.polyline(&arc, Color::GRAY, PenStyle::Solid);
                let tip = polar(cx, cy, rad - 2.0, std::f64::consts::PI * (1.0 - frac));
                c.line(
                    Point::new(cx as i32, cy as i32),
                    tip,
                    self.bar_color,
                    PenStyle::Solid,
                );
            }
        }
        c.frame_rect(r, Color::GRAY);
        if self.show_text {
            c.text_rect(
                r,
                &format!("{pct}%"),
                &info.font,
                Color::WINDOW_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

ccl::published! {
    impl Gauge {
        @base ctl;
        Kind: Ident (kind, set_kind);
        MinValue: Int (min, set_min);
        Max: Int (max, set_max);
        #[nostore] MaxValue: Int (max, set_max);
        #[meta(key = true)] Value: Int { get(s) s.value; set(s, v) s.set_value(v); }
        #[nostore] Progress: Int { get(s) s.value; set(s, v) s.set_value(v); }
        BarColor: Color (bar_color, set_bar_color);
        #[nostore] ForeColor: Color (bar_color, set_bar_color);
        BackColor: Color (back_color, set_back_color);
        ShowText: Bool (show_text, set_show_text);
        OnFull: Event (on_full);
    }
}

// ---------------------------------------------------------------------------
// LED
// ---------------------------------------------------------------------------

/// `LED` (`TJvLED`): a lamp, lit while `Status`; with `Active` and an
/// `Interval` it blinks.
#[derive(Debug)]
pub struct Led {
    ctl: ControlBase,
    status: bool,
    active: bool,
    interval: i32,
    color_on: Color,
    color_off: Color,
    due: Option<Instant>,
    /// `OnChange`: a blink turned the lamp on or off.
    pub on_change: Event<()>,
    changed: bool,
}

impl Default for Led {
    fn default() -> Self {
        Led {
            ctl: ControlBase::with_size(17, 17),
            status: true,
            active: false,
            interval: 1000,
            color_on: Color::LIME,
            color_off: Color::GREEN,
            due: None,
            on_change: Event::new(),
            changed: false,
        }
    }
}

impl Led {
    ccl::property! {
        /// `ColorOn`: the lit color.
        color_on, set_color_on: Color => Dirty::PAINT;
        /// `ColorOff`: the dark color.
        color_off, set_color_off: Color => Dirty::PAINT;
        /// `Interval`: milliseconds between blinks.
        interval, set_interval: i32;
    }
    /// `Status`: lit.
    pub fn status(&self) -> bool {
        self.status
    }
    pub fn set_status(&mut self, v: bool) {
        if v != self.status {
            self.status = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `Active`: blinking.
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn set_active(&mut self, v: bool) {
        self.active = v;
        self.due = None;
    }
    /// The color shown now.
    pub fn shown_color(&self) -> Color {
        if self.status {
            self.color_on
        } else {
            self.color_off
        }
    }
}

ccl::impl_component!(Led, class = "LED", control = ctl);
impl Component for Led {
    fn wants_idle(&self) -> bool {
        (self.active && self.interval > 0 && !self.ctl.base.is_designing()) || self.changed
    }
    fn idle(&mut self, app: &mut App) {
        if std::mem::take(&mut self.changed) {
            ccl::fire!(self.on_change, app, self, &mut ());
        }
        if !self.active || self.interval <= 0 {
            return;
        }
        let now = Instant::now();
        match self.due {
            Some(d) if now < d => {}
            Some(_) => {
                self.set_status(!self.status);
                self.changed = true;
                self.due = Some(now + Duration::from_millis(self.interval as u64));
            }
            None => self.due = Some(now + Duration::from_millis(self.interval as u64)),
        }
    }
}

impl Control for Led {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        if c.character_cell().is_some() {
            c.text_rect(
                r,
                if self.status { "(*)" } else { "( )" },
                &info.font,
                self.shown_color(),
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let d = r.width().min(r.height()) - 2;
        let lr = Rect::new(
            (r.width() - d) / 2,
            (r.height() - d) / 2,
            (r.width() - d) / 2 + d,
            (r.height() - d) / 2 + d,
        );
        c.fill_ellipse(lr, self.shown_color());
        c.ellipse(lr, Color::Rgb(64, 64, 64));
        if self.status && d >= 8 {
            // A highlight.
            c.fill_ellipse(
                Rect::new(
                    lr.left + d / 4,
                    lr.top + d / 5,
                    lr.left + d / 2,
                    lr.top + d * 9 / 20,
                ),
                Color::Rgb(240, 255, 240),
            );
        }
    }
}

ccl::published! {
    impl Led {
        @base ctl;
        #[meta(key = true)] Status: Bool { get(s) s.status; set(s, v) s.set_status(v); }
        Active: Bool { get(s) s.active; set(s, v) s.set_active(v); }
        Interval: Int (interval, set_interval);
        ColorOn: Color (color_on, set_color_on);
        ColorOff: Color (color_off, set_color_off);
        OnChange: Event (on_change);
    }
}

// ---------------------------------------------------------------------------
// SegmentedLEDDisplay
// ---------------------------------------------------------------------------

/// The lit segments of `ch` (bits a..g = 0..6: top, top right, bottom
/// right, bottom, bottom left, top left, middle); `None` for a character
/// the display cannot show.
pub fn seven_segments(ch: char) -> Option<u8> {
    Some(match ch.to_ascii_uppercase() {
        '0' | 'O' => 0b011_1111,
        '1' => 0b000_0110,
        '2' => 0b101_1011,
        '3' => 0b100_1111,
        '4' => 0b110_0110,
        '5' | 'S' => 0b110_1101,
        '6' => 0b111_1101,
        '7' => 0b000_0111,
        '8' => 0b111_1111,
        '9' => 0b110_1111,
        'A' => 0b111_0111,
        'B' => 0b111_1100,
        'C' => 0b011_1001,
        'D' => 0b101_1110,
        'E' => 0b111_1001,
        'F' => 0b111_0001,
        'H' => 0b111_0110,
        'L' => 0b011_1000,
        'P' => 0b111_0011,
        'U' => 0b011_1110,
        '-' => 0b100_0000,
        '_' => 0b000_1000,
        ' ' => 0,
        _ => return None,
    })
}

/// `SegmentedLEDDisplay`: `Text` in seven-segment digits (`.` and `:`
/// light the dot or colon of a cell; `DigitCount` cells, right-aligned).
#[derive(Debug)]
pub struct SegmentedLedDisplay {
    ctl: ControlBase,
    text: String,
    digit_count: i32,
    color_on: Color,
    color_off: Color,
    back_color: Color,
    spacing: i32,
}

impl Default for SegmentedLedDisplay {
    fn default() -> Self {
        SegmentedLedDisplay {
            ctl: ControlBase::with_size(120, 40),
            text: "0".into(),
            digit_count: 4,
            color_on: Color::Rgb(255, 32, 32),
            color_off: Color::Rgb(60, 12, 12),
            back_color: Color::BLACK,
            spacing: 4,
        }
    }
}

/// One cell of a segmented display: a character and its dot / colon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentCell {
    pub segments: u8,
    pub dot: bool,
    pub colon: bool,
}

impl SegmentedLedDisplay {
    ccl::property! {
        /// `DigitCount`: the number of cells.
        digit_count, set_digit_count: i32 => Dirty::PAINT;
        /// `ColorOn`: lit segments.
        color_on, set_color_on: Color => Dirty::PAINT;
        /// `ColorOff`: dark segments (`clNone`: not drawn).
        color_off, set_color_off: Color => Dirty::PAINT;
        /// `BackColor`: the background.
        back_color, set_back_color: Color => Dirty::PAINT;
        /// `Spacing`: pixels between cells.
        spacing, set_spacing: i32 => Dirty::PAINT;
    }
    /// `Text`.
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// The cells shown, right-aligned in `DigitCount`.
    pub fn cells(&self) -> Vec<SegmentCell> {
        let mut cells: Vec<SegmentCell> = Vec::new();
        for ch in self.text.chars() {
            match ch {
                '.' | ',' if !cells.is_empty() && !cells.last().unwrap().dot => {
                    cells.last_mut().unwrap().dot = true
                }
                ':' if !cells.is_empty() => cells.last_mut().unwrap().colon = true,
                _ => cells.push(SegmentCell {
                    segments: seven_segments(ch).unwrap_or(0b100_0000),
                    dot: matches!(ch, '.' | ','),
                    colon: ch == ':',
                }),
            }
        }
        let n = self.digit_count.max(1) as usize;
        if cells.len() > n {
            cells.drain(..cells.len() - n);
        }
        let mut out = vec![
            SegmentCell {
                segments: 0,
                dot: false,
                colon: false
            };
            n - cells.len()
        ];
        out.extend(cells);
        out
    }
}

ccl::impl_component!(
    SegmentedLedDisplay,
    class = "SegmentedLEDDisplay",
    control = ctl
);
impl Component for SegmentedLedDisplay {}

impl Control for SegmentedLedDisplay {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, self.back_color);
        let cells = self.cells();
        if c.character_cell().is_some() {
            let s: String = self.text.chars().collect();
            c.text_rect(
                r,
                &s,
                &info.font,
                self.color_on,
                Alignment::RightJustify,
                TextLayout::Center,
            );
            return;
        }
        let n = cells.len() as i32;
        let cw = ((r.width() - self.spacing * (n + 1)) / n).max(6);
        let ch = r.height() - 2 * self.spacing;
        let t = (cw / 6).max(2); // segment thickness
        for (i, cell) in cells.iter().enumerate() {
            let x0 = self.spacing + i as i32 * (cw + self.spacing);
            let y0 = self.spacing;
            let w = cw - t - 2; // room for the dot on the right
            let half = ch / 2;
            // a..g as rectangles.
            let segs = [
                Rect::new(x0 + t, y0, x0 + w - t, y0 + t),
                Rect::new(x0 + w - t, y0 + t, x0 + w, y0 + half),
                Rect::new(x0 + w - t, y0 + half, x0 + w, y0 + ch - t),
                Rect::new(x0 + t, y0 + ch - t, x0 + w - t, y0 + ch),
                Rect::new(x0, y0 + half, x0 + t, y0 + ch - t),
                Rect::new(x0, y0 + t, x0 + t, y0 + half),
                Rect::new(x0 + t, y0 + half - t / 2, x0 + w - t, y0 + half - t / 2 + t),
            ];
            for (bit, sr) in segs.iter().enumerate() {
                let on = cell.segments & (1 << bit) != 0;
                if on {
                    c.fill_rect(*sr, self.color_on);
                } else if self.color_off != Color::NONE {
                    c.fill_rect(*sr, self.color_off);
                }
            }
            let dot = Rect::new(x0 + w + 1, y0 + ch - t, x0 + w + 1 + t, y0 + ch);
            if cell.dot {
                c.fill_rect(dot, self.color_on);
            }
            if cell.colon {
                c.fill_rect(
                    Rect::new(
                        x0 + w + 1,
                        y0 + ch / 3 - t / 2,
                        x0 + w + 1 + t,
                        y0 + ch / 3 + t / 2 + 1,
                    ),
                    self.color_on,
                );
                c.fill_rect(
                    Rect::new(
                        x0 + w + 1,
                        y0 + 2 * ch / 3 - t / 2,
                        x0 + w + 1 + t,
                        y0 + 2 * ch / 3 + t / 2 + 1,
                    ),
                    self.color_on,
                );
            }
        }
    }
}

ccl::published! {
    impl SegmentedLedDisplay {
        @base ctl;
        #[meta(key = true)] Text: Str { get(s) s.text.clone(); set(s, v) s.set_text(v); }
        DigitCount: Int (digit_count, set_digit_count);
        ColorOn: Color (color_on, set_color_on);
        ColorOff: Color (color_off, set_color_off);
        BackColor: Color (back_color, set_back_color);
        Spacing: Int (spacing, set_spacing);
    }
}

// ---------------------------------------------------------------------------
// DialButton
// ---------------------------------------------------------------------------

/// The dial's sweep: from 225 degrees (min, bottom left) clockwise to -45
/// (max, bottom right).
const DIAL_START: f64 = 225.0;
const DIAL_SWEEP: f64 = 270.0;

/// `DialButton` (`TJvDialButton`): a knob; drag it round, use the arrow
/// keys, Page Up/Down or the wheel.  `OnChange` fires when the user moves it.
#[derive(Debug)]
pub struct DialButton {
    ctl: ControlBase,
    min: i32,
    max: i32,
    position: i32,
    frequency: i32,
    page_size: i32,
    pointer_color: Color,
    dragging: bool,
    pub on_change: Event<()>,
}

impl Default for DialButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(48, 48);
        ctl.tab_stop = true;
        DialButton {
            ctl,
            min: 0,
            max: 100,
            position: 0,
            frequency: 10,
            page_size: 10,
            pointer_color: Color::Rgb(0, 120, 215),
            dragging: false,
            on_change: Event::new(),
        }
    }
}

impl DialButton {
    ccl::property! {
        /// `Frequency`: the value step between tick marks (0: none).
        frequency, set_frequency: i32 => Dirty::PAINT;
        /// `PageSize`: the step of Page Up / Page Down.
        page_size, set_page_size: i32;
        /// `PointerColor`: the knob's mark.
        pointer_color, set_pointer_color: Color => Dirty::PAINT;
    }
    pub fn min(&self) -> i32 {
        self.min
    }
    pub fn set_min(&mut self, v: i32) {
        self.min = v;
        self.set_position(self.position);
    }
    pub fn max(&self) -> i32 {
        self.max
    }
    pub fn set_max(&mut self, v: i32) {
        self.max = v;
        self.set_position(self.position);
    }
    /// `Position`: from code, no `OnChange`.
    pub fn position(&self) -> i32 {
        self.position
    }
    pub fn set_position(&mut self, p: i32) {
        let p = p.clamp(self.min, self.max.max(self.min));
        if p != self.position {
            self.position = p;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    fn change_to(&mut self, app: &mut App, p: i32) {
        let old = self.position;
        self.set_position(p);
        if self.position != old {
            ccl::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// The pointer's angle for a value, in degrees (counter-clockwise from 3 o'clock).
    pub fn angle_of(&self, v: i32) -> f64 {
        let span = (self.max - self.min).max(1) as f64;
        DIAL_START - DIAL_SWEEP * (v - self.min) as f64 / span
    }
    /// The value at a point (client coordinates) when dragging.
    pub fn value_at(&self, p: Point) -> i32 {
        let (cx, cy) = (
            self.ctl.width() as f64 / 2.0,
            self.ctl.height() as f64 / 2.0,
        );
        let mut a = (cy - p.y as f64).atan2(p.x as f64 - cx).to_degrees();
        // Degrees clockwise from the start of the sweep.
        let mut along = DIAL_START - a;
        if along < 0.0 {
            a += 360.0;
            along = DIAL_START - a;
        }
        let along = if along > DIAL_SWEEP {
            if along > DIAL_SWEEP + (360.0 - DIAL_SWEEP) / 2.0 {
                0.0
            } else {
                DIAL_SWEEP
            }
        } else {
            along
        };
        let span = (self.max - self.min) as f64;
        self.min + (span * along / DIAL_SWEEP).round() as i32
    }
}

ccl::impl_component!(DialButton, class = "DialButton", control = ctl);
impl Component for DialButton {}

impl Control for DialButton {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.dragging = true;
            let v = self.value_at(Point::new(args.x, args.y));
            self.change_to(app, v);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.dragging {
            let v = self.value_at(Point::new(args.x, args.y));
            self.change_to(app, v);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        self.dragging = false;
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let p = self.position + if args.delta > 0 { 1 } else { -1 };
            self.change_to(app, p);
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let p = match key {
            VirtualKey::LEFT | VirtualKey::DOWN => self.position - 1,
            VirtualKey::RIGHT | VirtualKey::UP => self.position + 1,
            VirtualKey::PRIOR => self.position + self.page_size,
            VirtualKey::NEXT => self.position - self.page_size,
            VirtualKey::HOME => self.min,
            VirtualKey::END => self.max,
            _ => return,
        };
        self.change_to(app, p);
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        if c.character_cell().is_some() {
            c.text_rect(
                r,
                &format!("({})", self.position),
                &info.font,
                Color::BTN_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let d = r.width().min(r.height()) - 8;
        let (cx, cy) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
        let rad = d as f64 / 2.0;
        // Ticks round the knob.
        if self.frequency > 0 {
            let mut v = self.min;
            while v <= self.max {
                let a = self.angle_of(v).to_radians();
                c.line(
                    polar(cx, cy, rad + 1.0, a),
                    polar(cx, cy, rad + 3.0, a),
                    Color::GRAY,
                    PenStyle::Solid,
                );
                match v.checked_add(self.frequency) {
                    Some(n) => v = n,
                    None => break,
                }
            }
        }
        let knob = Rect::new(
            (cx - rad) as i32,
            (cy - rad) as i32,
            (cx + rad) as i32,
            (cy + rad) as i32,
        );
        let face = if info.enabled {
            Color::Rgb(225, 225, 225)
        } else {
            Color::Rgb(204, 204, 204)
        };
        c.fill_ellipse(knob, face);
        c.ellipse(
            knob,
            if info.focused {
                Color::Rgb(0, 120, 215)
            } else {
                Color::Rgb(140, 140, 140)
            },
        );
        let a = self.angle_of(self.position).to_radians();
        let tip = polar(cx, cy, rad - 3.0, a);
        let dot = (d / 8).max(3);
        c.fill_ellipse(
            Rect::new(
                tip.x - dot / 2,
                tip.y - dot / 2,
                tip.x - dot / 2 + dot,
                tip.y - dot / 2 + dot,
            ),
            if info.enabled {
                self.pointer_color
            } else {
                Color::GRAY
            },
        );
    }
}

ccl::published! {
    impl DialButton {
        @base ctl;
        Min: Int { get(s) s.min; set(s, v) s.set_min(v); }
        Max: Int { get(s) s.max; set(s, v) s.set_max(v); }
        #[meta(key = true)] Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        Frequency: Int (frequency, set_frequency);
        PageSize: Int (page_size, set_page_size);
        PointerColor: Color (pointer_color, set_pointer_color);
        OnChange: Event (on_change);
    }
}

// ---------------------------------------------------------------------------
// Clock
// ---------------------------------------------------------------------------

ccl::ccl_enum! {
    /// `TJvClockStyle`.
    pub enum ClockStyle {
        Digital => "csDigital",
        Analog => "csAnalog",
    }
}

/// `Clock` (`TJvClock`): the local time, analog or digital, updated every
/// second.  `OnTimer` fires on each tick.
#[derive(Debug)]
pub struct Clock {
    ctl: ControlBase,
    style: ClockStyle,
    show_seconds: bool,
    /// Shows this time instead of the clock's (hour, minute, second).
    fixed: Option<(u32, u32, u32)>,
    shown: (u32, u32, u32),
    due: Option<Instant>,
    pub on_timer: Event<()>,
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            ctl: ControlBase::with_size(80, 80),
            style: ClockStyle::Analog,
            show_seconds: true,
            fixed: None,
            shown: (0, 0, 0),
            due: None,
            on_timer: Event::new(),
        }
    }
}

impl Clock {
    ccl::property! {
        /// `ClockStyle`: hands or digits.
        style, set_style: ClockStyle => Dirty::PAINT;
        /// `ShowSeconds`: a second hand / seconds.
        show_seconds, set_show_seconds: bool => Dirty::PAINT;
    }
    /// Shows a fixed time (`None`: the local clock), e.g. for another zone.
    pub fn set_fixed_time(&mut self, t: Option<(u32, u32, u32)>) {
        self.fixed = t;
        if let Some(t) = t {
            self.shown = t;
        }
        self.ctl.invalidate();
    }
    /// The time shown (hour, minute, second).
    pub fn time(&self) -> (u32, u32, u32) {
        self.shown
    }
    /// The digital text.
    pub fn text(&self) -> String {
        let (h, m, s) = self.shown;
        if self.show_seconds {
            format!("{h:02}:{m:02}:{s:02}")
        } else {
            format!("{h:02}:{m:02}")
        }
    }
}

ccl::impl_component!(Clock, class = "Clock", control = ctl);
impl Component for Clock {
    fn wants_idle(&self) -> bool {
        !self.ctl.base.is_designing() && self.fixed.is_none()
    }
    fn idle(&mut self, app: &mut App) {
        let now = Instant::now();
        if self.due.is_some_and(|d| now < d) {
            return;
        }
        let t = ccl::datetime::DateTime::now().time;
        self.due =
            Some(now + Duration::from_millis(1000u64.saturating_sub(t.millisecond as u64).max(10)));
        let shown = (t.hour, t.minute, t.second);
        if shown != self.shown {
            self.shown = shown;
            self.ctl.invalidate();
            ccl::fire!(self.on_timer, app, self, &mut ());
        }
    }
}

impl Control for Clock {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let text_color = if info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        if self.style == ClockStyle::Digital || c.character_cell().is_some() {
            c.text_rect(
                r,
                &self.text(),
                &info.font,
                text_color,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let d = r.width().min(r.height()) - 4;
        let (cx, cy) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
        let rad = d as f64 / 2.0;
        let face = Rect::new(
            (cx - rad) as i32,
            (cy - rad) as i32,
            (cx + rad) as i32,
            (cy + rad) as i32,
        );
        c.fill_ellipse(face, Color::WHITE);
        c.ellipse(face, Color::Rgb(64, 64, 64));
        for i in 0..12 {
            let a = std::f64::consts::FRAC_PI_2 - std::f64::consts::TAU * i as f64 / 12.0;
            let inner = if i % 3 == 0 { rad - 6.0 } else { rad - 3.0 };
            c.line(
                polar(cx, cy, inner, a),
                polar(cx, cy, rad - 1.0, a),
                Color::Rgb(64, 64, 64),
                PenStyle::Solid,
            );
        }
        let (h, m, s) = self.shown;
        let hand = |frac: f64| std::f64::consts::FRAC_PI_2 - std::f64::consts::TAU * frac;
        let centre = Point::new(cx as i32, cy as i32);
        let hour = hand(((h % 12) as f64 + m as f64 / 60.0) / 12.0);
        let minute = hand((m as f64 + s as f64 / 60.0) / 60.0);
        for (a, len, w) in [(hour, rad * 0.5, 2), (minute, rad * 0.75, 1)] {
            let tip = polar(cx, cy, len, a);
            for o in 0..w {
                c.line(
                    centre.offset(o, 0),
                    tip.offset(o, 0),
                    text_color,
                    PenStyle::Solid,
                );
            }
        }
        if self.show_seconds {
            c.line(
                centre,
                polar(cx, cy, rad * 0.85, hand(s as f64 / 60.0)),
                Color::Rgb(209, 52, 56),
                PenStyle::Solid,
            );
        }
    }
}

ccl::published! {
    impl Clock {
        @base ctl;
        ClockStyle: Ident (style, set_style);
        #[meta(key = true)] ShowSeconds: Bool (show_seconds, set_show_seconds);
        OnTimer: Event (on_timer);
    }
}

// ---------------------------------------------------------------------------
// Counter
// ---------------------------------------------------------------------------

/// `Counter`: a number that code steps (non-visual).
#[derive(Debug, Default)]
pub struct Counter {
    base: ccl::component::ComponentBase,
    pub count: i64,
    pub step: i64,
}

ccl::impl_component!(Counter, class = "Counter", base = base);
impl Component for Counter {}

ccl::published! {
    impl Counter {
        @base base;
        #[meta(key = true)] Count: Int { get(s) s.count; set(s, v) s.count = v; }
        Step: Int { get(s) s.step; set(s, v) s.step = v; }
    }
}

/// The package's classes (what Final Forge and programs register).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<Gauge>();
    classes.register::<Counter>();
    classes.register::<Led>();
    classes.register::<SegmentedLedDisplay>();
    classes.register::<DialButton>();
    classes.register::<Clock>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::graphics::RecordingCanvas;

    #[test]
    fn percent_of_a_full_i32_range() {
        let g = Gauge {
            min: i32::MIN,
            max: i32::MAX,
            value: 0,
            ..Gauge::default()
        };
        assert!((49..=50).contains(&g.percent_done()));
    }

    fn info() -> PaintInfo {
        PaintInfo {
            color: Color::BTN_FACE,
            font: Font::default(),
            enabled: true,
            focused: false,
            client: Rect::new(0, 0, 100, 40),
        }
    }

    /// A pixel canvas: records fills.
    #[derive(Default)]
    struct Pixels {
        fills: Vec<(Rect, Color)>,
        origin: Point,
    }
    impl ccl::graphics::TextMetrics for Pixels {
        fn text_extent(&self, text: &str, _font: &Font) -> Size {
            Size::new(text.len() as i32 * 7, 14)
        }
    }
    impl Canvas for Pixels {
        fn fill_rect(&mut self, r: Rect, color: Color) {
            self.fills.push((r, color));
        }
        fn frame_rect(&mut self, _r: Rect, _color: Color) {}
        fn line(&mut self, _a: Point, _b: Point, _color: Color, _style: PenStyle) {}
        fn text_out(&mut self, _p: Point, _t: &str, _f: &Font, _c: Color) {}
        fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
            let _ = r;
            None
        }
        fn set_origin(&mut self, o: Point) -> Point {
            std::mem::replace(&mut self.origin, o)
        }
        fn origin(&self) -> Point {
            self.origin
        }
    }

    #[test]
    fn segments_light_the_digits() {
        assert_eq!(seven_segments('8'), Some(0x7F));
        assert_eq!(seven_segments('1'), Some(0b110));
        let mut d = SegmentedLedDisplay::default();
        d.set_text("1.5");
        d.set_digit_count(3);
        let cells = d.cells();
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].segments, 0, "padded on the left");
        assert!(cells[1].dot && cells[1].segments == 0b110);
        assert_eq!(cells[2].segments, seven_segments('5').unwrap());
        // "8" lights all seven segments of its cell in ColorOn.
        let mut d = SegmentedLedDisplay::default();
        d.set_text("8");
        d.set_digit_count(1);
        let mut c = Pixels::default();
        d.paint(&mut c, &info());
        assert_eq!(
            c.fills.iter().filter(|(_, col)| *col == d.color_on).count(),
            7
        );
        d.set_text("1");
        let mut c = Pixels::default();
        d.paint(&mut c, &info());
        assert_eq!(
            c.fills.iter().filter(|(_, col)| *col == d.color_on).count(),
            2
        );
    }

    #[test]
    fn led_and_text_canvas_render() {
        let mut led = Led::default();
        let mut c = RecordingCanvas::new();
        led.paint(&mut c, &info());
        assert!(c.ops.iter().any(|o| o.contains("(*)")), "{:?}", c.ops);
        led.set_status(false);
        assert_eq!(led.shown_color(), Color::GREEN);
    }

    #[test]
    fn gauge_kinds_and_aliases() {
        let mut g = Gauge::default();
        g.set_min(10);
        g.set_max(110);
        g.set_value(60);
        assert_eq!(g.percent_done(), 50);
        g.set_prop("Progress", ccl::Value::Int(5)).unwrap();
        assert_eq!(g.value(), 10, "clamped to MinValue");
        g.set_prop("Kind", ccl::Value::Ident("gkPie".into()))
            .unwrap();
        assert_eq!(g.kind, GaugeKind::Pie);
    }

    #[test]
    fn dial_maps_angles_to_values() {
        let mut d = DialButton::default();
        d.ctl.set_bounds(0, 0, 100, 100);
        assert_eq!(d.angle_of(0), 225.0);
        assert_eq!(d.angle_of(100), -45.0);
        // Straight up is the middle of the sweep.
        assert_eq!(d.value_at(Point::new(50, 0)), 50);
        // Left is a third of the way.
        assert_eq!(d.value_at(Point::new(0, 50)), 17);
    }
}
