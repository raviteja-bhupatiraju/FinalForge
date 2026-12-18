//! `TrackBar` and `UpDown`.

use super::*;

// ---------------------------------------------------------------------------
// TrackBar
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum TrackBarOrientation {
        Horizontal => "trHorizontal",
        Vertical => "trVertical",
    }
}

crate::ccl_enum! {
    pub enum TickStyle {
        None => "tsNone",
        Auto => "tsAuto",
        Manual => "tsManual",
    }
}

crate::ccl_enum! {
    pub enum TickMark {
        BottomRight => "tmBottomRight",
        TopLeft => "tmTopLeft",
        Both => "tmBoth",
    }
}

crate::ccl_enum! {
    /// `TPositionToolTip`: where the position is shown while dragging.
    pub enum PositionToolTip {
        None => "ptNone",
        Top => "ptTop",
        Left => "ptLeft",
        Bottom => "ptBottom",
        Right => "ptRight",
    }
}

/// `TrackBar`: a slider (defaults as in Lazarus: `Max = 10`,
/// `PageSize = 2`, `Frequency = 1`).
#[derive(Debug)]
pub struct TrackBar {
    pub(crate) ctl: ControlBase,
    min: i32,
    max: i32,
    position: i32,
    pub(crate) frequency: i32,
    pub(crate) line_size: i32,
    pub(crate) page_size: i32,
    pub(crate) orientation: TrackBarOrientation,
    pub(crate) tick_style: TickStyle,
    pub(crate) tick_marks: TickMark,
    pub(crate) reversed: bool,
    pub(crate) sel_start: i32,
    pub(crate) sel_end: i32,
    pub(crate) show_sel_range: bool,
    pub(crate) position_tool_tip: PositionToolTip,
    pub(crate) thumb_length: i32,
    pub(crate) slider_visible: bool,
    dragging: bool,
    pub on_change: Event<()>,
}

impl Default for TrackBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(100, 25);
        ctl.tab_stop = true;
        TrackBar {
            ctl,
            min: 0,
            max: 10,
            position: 0,
            frequency: 1,
            line_size: 1,
            page_size: 2,
            orientation: TrackBarOrientation::Horizontal,
            tick_style: TickStyle::Auto,
            tick_marks: TickMark::BottomRight,
            reversed: false,
            sel_start: 0,
            sel_end: 0,
            show_sel_range: true,
            position_tool_tip: PositionToolTip::None,
            thumb_length: 20,
            slider_visible: true,
            dragging: false,
            on_change: Event::new(),
        }
    }
}

impl TrackBar {
    crate::property! {
        /// `Frequency`: the value step between tick marks.
        frequency, set_frequency: i32 => Dirty::PAINT;
        /// `LineSize`: the step of the arrow keys and the mouse wheel.
        line_size, set_line_size: i32;
        /// `PageSize`: the step of Page Up / Page Down and clicks beside the thumb.
        page_size, set_page_size: i32;
        /// `Orientation`: horizontal or vertical slider.
        orientation, set_orientation: TrackBarOrientation => Dirty::PAINT;
        /// `TickStyle`: no ticks, or ticks every `Frequency`.
        tick_style, set_tick_style: TickStyle => Dirty::PAINT;
        /// `TickMarks`: the side(s) of the channel the ticks are drawn on.
        tick_marks, set_tick_marks: TickMark => Dirty::PAINT;
        /// `Reversed`: the minimum is at the right (bottom) end.
        reversed, set_reversed: bool => Dirty::PAINT;
        /// `SelStart`: the start of the selection range drawn in the channel.
        sel_start, set_sel_start: i32 => Dirty::PAINT;
        /// `SelEnd`: the end of the selection range (no range while equal to `SelStart`).
        sel_end, set_sel_end: i32 => Dirty::PAINT;
        /// `ShowSelRange`: draw the `SelStart..SelEnd` range.
        show_sel_range, set_show_sel_range: bool => Dirty::PAINT;
        /// `PositionToolTip`: show the position beside the thumb while dragging.
        position_tool_tip, set_position_tool_tip: PositionToolTip;
        /// `ThumbLength`: the thumb's length across the channel, in pixels.
        thumb_length, set_thumb_length: i32 => Dirty::PAINT;
        /// `SliderVisible`: draw the thumb.
        slider_visible, set_slider_visible: bool => Dirty::PAINT;
    }
    /// The selection range in channel coordinates, when one is shown.
    pub fn sel_range_pixels(&self) -> Option<(i32, i32)> {
        if !self.show_sel_range || self.sel_end <= self.sel_start {
            return None;
        }
        let (a, b) = (
            self.value_to_pos(self.sel_start.clamp(self.min, self.max)),
            self.value_to_pos(self.sel_end.clamp(self.min, self.max)),
        );
        Some((a.min(b), a.max(b)))
    }
    /// Shows (or hides, `None`) the position tool tip beside the thumb.
    fn position_hint(&self, app: &mut App, show: bool) {
        if self.position_tool_tip == PositionToolTip::None {
            return;
        }
        let Some(parent) = self.ctl.parent() else {
            return;
        };
        let Some(form) = app.nearest_form(parent) else {
            return;
        };
        let b = self.ctl.bounds();
        let p = self.value_to_pos(self.position);
        let local = match (self.position_tool_tip, self.horizontal()) {
            (PositionToolTip::Top, true) | (PositionToolTip::Left, true) => Point::new(p, -20),
            (_, true) => Point::new(p, b.height() + 2),
            (PositionToolTip::Left, false) | (PositionToolTip::Top, false) => Point::new(-30, p),
            (_, false) => Point::new(b.width() + 2, p),
        };
        let at = app.client_to_form(parent, Point::new(b.left + local.x, b.top + local.y));
        let text = self.position.to_string();
        app.with_ws(|app, ws| ws.show_hint(app, show.then_some(text.as_str()), form, at));
    }
    /// `Min`: the smallest position.
    pub fn min(&self) -> i32 {
        self.min
    }
    /// `Min`: the smallest position (`Max` and `Position` follow if needed).
    pub fn set_min(&mut self, v: i32) {
        let max = self.max;
        self.set_range(v, max);
    }
    /// `Max`: the largest position.
    pub fn max(&self) -> i32 {
        self.max
    }
    /// `Max`: the largest position (at least `Min`; `Position` follows if needed).
    pub fn set_max(&mut self, v: i32) {
        let min = self.min;
        self.set_range(min, v);
    }
    /// `SetParams(min, max)`: both ends at once; the position is clamped.
    pub fn set_range(&mut self, min: i32, max: i32) {
        self.min = min;
        self.max = max.max(min);
        self.position = self.position.clamp(self.min, self.max);
        self.ctl.invalidate();
    }
    /// `Position`: the current value.
    pub fn position(&self) -> i32 {
        self.position
    }
    /// `Position`: sets the value, clamped to `Min..=Max`, without `OnChange`.
    pub fn set_position(&mut self, p: i32) {
        let p = p.clamp(self.min, self.max);
        if p != self.position {
            self.position = p;
            self.ctl.invalidate();
        }
    }
    fn change_to(&mut self, app: &mut App, p: i32) {
        let p = p.clamp(self.min, self.max);
        if p != self.position {
            self.position = p;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn horizontal(&self) -> bool {
        self.orientation == TrackBarOrientation::Horizontal
    }
    const THUMB: i32 = 10;
    /// Start and length of the channel along the bar's axis.
    fn channel(&self) -> (i32, i32) {
        let len = if self.horizontal() {
            self.ctl.width()
        } else {
            self.ctl.height()
        };
        (Self::THUMB, (len - 2 * Self::THUMB).max(1))
    }
    // In i64: a wide range (`Max - Min`) times the channel length
    // overflows i32.
    fn value_to_pos(&self, v: i32) -> i32 {
        let (start, len) = self.channel();
        let span = (i64::from(self.max) - i64::from(self.min)).max(1);
        let f = ((i64::from(v) - i64::from(self.min)) * i64::from(len) / span) as i32;
        if self.reversed {
            start + len - f
        } else {
            start + f
        }
    }
    fn pos_to_value(&self, p: i32) -> i32 {
        let (start, len) = self.channel();
        let span = (i64::from(self.max) - i64::from(self.min)).max(1);
        let f = if self.reversed {
            start + len - p
        } else {
            p - start
        };
        (i64::from(self.min) + ((f as i64 * span) as f64 / len as f64).round() as i64)
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

crate::impl_component!(TrackBar, class = "TrackBar", control = ctl);
impl Component for TrackBar {}

impl Control for TrackBar {
    fn accepts_children(&self) -> bool {
        false
    }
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
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let at = if self.horizontal() { args.x } else { args.y };
        let thumb = self.value_to_pos(self.position);
        if (at - thumb).abs() <= Self::THUMB / 2 + 2 {
            self.dragging = true;
        } else {
            let dir = if (at > thumb) != self.reversed { 1 } else { -1 };
            let p = self.position + dir * self.page_size.max(1);
            self.change_to(app, p);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.dragging {
            let at = if self.horizontal() { args.x } else { args.y };
            let v = self.pos_to_value(at);
            self.change_to(app, v);
            self.position_hint(app, true);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if std::mem::take(&mut self.dragging) {
            self.position_hint(app, false);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let p = self.position
                + if args.delta > 0 {
                    self.line_size
                } else {
                    -self.line_size
                };
            self.change_to(app, p);
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let p = match key {
            VirtualKey::LEFT | VirtualKey::UP => self.position - self.line_size,
            VirtualKey::RIGHT | VirtualKey::DOWN => self.position + self.line_size,
            VirtualKey::PRIOR => self.position - self.page_size,
            VirtualKey::NEXT => self.position + self.page_size,
            VirtualKey::HOME => self.min,
            VirtualKey::END => self.max,
            _ => return,
        };
        self.change_to(app, p);
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let coarse = c.character_cell().is_some();
        let (start, len) = self.channel();
        let h = self.horizontal();
        let mid = if h { r.height() / 2 } else { r.width() / 2 };
        if coarse {
            let s = format!("{}", self.position);
            c.text_rect(
                r,
                &format!("[{:-<w$}] {s}", "", w = 4),
                &info.font,
                Color::BTN_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            return;
        }
        if crate::visuals::ml::on() {
            // Material slider: a 4 dp rounded track, the part up to the thumb in the primary color, a 20 dp round thumb (a halo while held).
            use crate::visuals::ml;
            let p = self.value_to_pos(self.position);
            let (a, b) = (start, start + len);
            let seg = |from: i32, to: i32| {
                if h {
                    Rect::new(from, mid - 2, to, mid + 2)
                } else {
                    Rect::new(mid - 2, from, mid + 2, to)
                }
            };
            let (active, inactive) = if info.enabled {
                (ml::primary(), ml::tonal())
            } else {
                (
                    ml::disabled(ml::on_surface(), info.color),
                    mix_off(info.color),
                )
            };
            ml::fill_rr(c, seg(a, b), 2, inactive);
            let (from, to) = if self.reversed { (p, b) } else { (a, p) };
            ml::fill_rr(c, seg(from.min(to), from.max(to)), 2, active);
            if self.slider_visible {
                let tr = if h {
                    Rect::bounds(p - 10, mid - 10, 20, 20)
                } else {
                    Rect::bounds(mid - 10, p - 10, 20, 20)
                };
                if info.enabled && (self.dragging || self.ctl.mouse_over || info.focused) {
                    ml::fill_circle(
                        c,
                        tr.inflate(10, 10),
                        crate::visuals::mix(info.color, ml::primary(), 0.14),
                    );
                }
                ml::fill_circle(c, tr, active);
            }
            return;
        }
        // Channel.
        let ch = if h {
            Rect::new(start, mid - 2, start + len, mid + 2)
        } else {
            Rect::new(mid - 2, start, mid + 2, start + len)
        };
        c.fill_rect(
            ch,
            crate::graphics::themed_color(
                Color::Rgb(231, 234, 234),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.2,
            ),
        );
        c.frame_rect(
            ch,
            crate::graphics::themed_color(
                Color::Rgb(214, 214, 214),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.3,
            ),
        );
        if let Some((a, b)) = self.sel_range_pixels() {
            let sel = if h {
                Rect::new(a, mid - 2, b + 1, mid + 2)
            } else {
                Rect::new(mid - 2, a, mid + 2, b + 1)
            };
            c.fill_rect(
                sel,
                if info.enabled {
                    crate::visuals::chrome_tokens().map_or(Color::HIGHLIGHT, |t| t.accent)
                } else {
                    Color::GRAY
                },
            );
        }
        // Ticks.
        if self.tick_style == TickStyle::Auto && self.frequency > 0 {
            let mut v = self.min;
            while v <= self.max {
                let p = self.value_to_pos(v);
                for side in [TickMark::BottomRight, TickMark::TopLeft] {
                    if self.tick_marks != side && self.tick_marks != TickMark::Both {
                        continue;
                    }
                    let (a, b) = if side == TickMark::BottomRight {
                        (mid + 7, mid + 10)
                    } else {
                        (mid - 10, mid - 7)
                    };
                    let tick = crate::visuals::border_color(Color::GRAY);
                    if h {
                        c.line(Point::new(p, a), Point::new(p, b), tick, PenStyle::Solid);
                    } else {
                        c.line(Point::new(a, p), Point::new(b, p), tick, PenStyle::Solid);
                    }
                }
                match v.checked_add(self.frequency) {
                    Some(n) => v = n,
                    None => break,
                }
            }
        }
        // Thumb.
        if !self.slider_visible {
            crate::visuals::focus_ring(c, info, r, 0);
            return;
        }
        let p = self.value_to_pos(self.position);
        let t = Self::THUMB / 2;
        // `ThumbLength` across the channel (20 by default: 9 above, 7 below).
        let tl = self.thumb_length.max(4) * 16 / 20;
        let (lo, hi) = (mid - tl * 9 / 16, mid + tl * 7 / 16);
        let thumb = if h {
            Rect::new(p - t, lo, p + t + 1, hi)
        } else {
            Rect::new(lo, p - t, hi, p + t + 1)
        };
        let fill = if !info.enabled {
            crate::graphics::themed_color(
                Color::Rgb(204, 204, 204),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.25,
            )
        } else if self.dragging || self.ctl.mouse_over {
            down_frame()
        } else {
            crate::graphics::themed_color(
                Color::Rgb(0, 122, 217),
                Color::HIGHLIGHT,
                Color::System(SystemColor::HotLight),
                0.5,
            )
        };
        let fill = match crate::visuals::chrome_tokens() {
            Some(t) if info.enabled => t.accent_for(self.ctl.mouse_over, self.dragging),
            _ => fill,
        };
        let fill = if !info.enabled && crate::visuals::hc() {
            Color::GRAY_TEXT
        } else {
            fill
        };
        c.fill_rect(thumb, fill);
        crate::visuals::focus_ring(c, info, r, 0);
    }
}

crate::published! {
    impl TrackBar {
        @base ctl;
        Min: Int { get(s) s.min; set(s, v) s.set_min(v); }
        Max: Int { get(s) s.max; set(s, v) s.set_max(v); }
        Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        Frequency: Int (frequency, set_frequency);
        LineSize: Int (line_size, set_line_size);
        PageSize: Int (page_size, set_page_size);
        Orientation: Ident (orientation, set_orientation);
        TickStyle: Ident (tick_style, set_tick_style);
        TickMarks: Ident (tick_marks, set_tick_marks);
        Reversed: Bool (reversed, set_reversed);
        SelStart: Int (sel_start, set_sel_start);
        SelEnd: Int (sel_end, set_sel_end);
        ShowSelRange: Bool (show_sel_range, set_show_sel_range);
        PositionToolTip: Ident (position_tool_tip, set_position_tool_tip);
        ThumbLength: Int (thumb_length, set_thumb_length);
        SliderVisible: Bool (slider_visible, set_slider_visible);
        OnChange: Event (on_change);
    }
}

// ---------------------------------------------------------------------------
// UpDown
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum UpDownOrientation {
        Vertical => "udVertical",
        Horizontal => "udHorizontal",
    }
}

crate::ccl_enum! {
    /// `TUDAlignButton`: the side of its `Associate` an up-down sits on.
    pub enum UpDownAlignButton {
        Left => "udLeft",
        Right => "udRight",
    }
}

/// Which arrow of an up-down was clicked (`TUDBtnType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpDownButton {
    Next,
    Prev,
}

/// `OnClick` of a [`UpDown`].
#[derive(Clone, Debug, PartialEq)]
pub struct UpDownClickArgs {
    pub button: UpDownButton,
}

/// `OnChanging`: set `allow` to false to keep the position.
#[derive(Clone, Debug, PartialEq)]
pub struct UpDownChangingArgs {
    pub new_position: i32,
    pub allow: bool,
}

/// `UpDown`: a pair of arrow buttons that step a position.  With an
/// `Associate`, the position is written to that control's text.
#[derive(Debug)]
pub struct UpDown {
    pub(crate) ctl: ControlBase,
    pub(crate) min: i32,
    pub(crate) max: i32,
    position: i32,
    pub(crate) increment: i32,
    pub(crate) orientation: UpDownOrientation,
    pub(crate) wrap: bool,
    pub(crate) arrow_keys: bool,
    pub(crate) thousands: bool,
    pub(crate) associate: Option<ComponentId>,
    pub(crate) align_button: UpDownAlignButton,
    /// `Associate` or `AlignButton` changed: move beside it at the next idle.
    attach_pending: bool,
    pressed: Option<UpDownButton>,
    pub on_click: Event<UpDownClickArgs>,
    pub on_changing: Event<UpDownChangingArgs>,
}

impl Default for UpDown {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(17, 31);
        ctl.tab_stop = false;
        UpDown {
            ctl,
            min: 0,
            max: 100,
            position: 0,
            increment: 1,
            orientation: UpDownOrientation::Vertical,
            wrap: false,
            arrow_keys: true,
            thousands: true,
            associate: None,
            align_button: UpDownAlignButton::Right,
            attach_pending: false,
            pressed: None,
            on_click: Event::new(),
            on_changing: Event::new(),
        }
    }
}

impl UpDown {
    crate::property! {
        /// `Increment`: the step of one click.
        increment, set_increment: i32;
        /// `Orientation`: arrows up/down or left/right.
        orientation, set_orientation: UpDownOrientation => Dirty::PAINT;
        /// `Wrap`: stepping past one end continues at the other.
        wrap, set_wrap: bool;
        /// `ArrowKeys`: the associate's Up/Down keys step the position.
        arrow_keys, set_arrow_keys: bool;
        /// `Thousands`: the associate's text has thousands separators.
        thousands, set_thousands: bool;
    }
    /// `Associate`: the control (usually an edit) that shows the position;
    /// the up-down moves beside it (`AlignButton`).
    pub fn associate(&self) -> Option<ComponentId> {
        self.associate
    }
    pub fn set_associate(&mut self, v: Option<ComponentId>) {
        if v != self.associate {
            self.associate = v;
            self.attach_pending = v.is_some();
        }
    }
    /// `AlignButton`: the side of the associate the up-down sits on.
    pub fn align_button(&self) -> UpDownAlignButton {
        self.align_button
    }
    pub fn set_align_button(&mut self, v: UpDownAlignButton) {
        if v != self.align_button {
            self.align_button = v;
            self.attach_pending = self.associate.is_some();
        }
    }
    /// Moves the up-down beside its associate, as tall as it.
    pub fn attach(&mut self, app: &App) {
        self.attach_pending = false;
        let Some(a) = self.associate.and_then(|a| app.control(a)) else {
            return;
        };
        if a.ctl().parent() != self.ctl.parent() {
            return;
        }
        let ab = a.ctl().bounds();
        let w = self.ctl.width();
        let x = match self.align_button {
            UpDownAlignButton::Right => ab.right,
            UpDownAlignButton::Left => ab.left - w,
        };
        if self.ctl.bounds() != Rect::bounds(x, ab.top, w, ab.height()) {
            self.ctl.set_bounds(x, ab.top, w, ab.height());
        }
    }
    /// `Min`: the smallest position.
    pub fn min(&self) -> i32 {
        self.min
    }
    /// `Min`: the smallest position; the position is clamped.
    pub fn set_min(&mut self, v: i32) {
        if v != self.min {
            self.min = v;
            self.set_position(self.position);
        }
    }
    /// `Max`: the largest position.
    pub fn max(&self) -> i32 {
        self.max
    }
    /// `Max`: the largest position; the position is clamped.
    pub fn set_max(&mut self, v: i32) {
        if v != self.max {
            self.max = v;
            self.set_position(self.position);
        }
    }
    /// `Position`: the current value.
    pub fn position(&self) -> i32 {
        self.position
    }
    /// `Position`: sets the value, clamped to `Min..=Max` (the associate's text is
    /// updated by [`UpDown::update_associate`] or the next step).
    pub fn set_position(&mut self, p: i32) {
        self.position = p.clamp(self.min, self.max.max(self.min));
        self.ctl.invalidate();
    }
    /// The text written to the associate.
    pub fn position_text(&self) -> String {
        let s = self.position.abs().to_string();
        let digits = if self.thousands && s.len() > 3 {
            let mut out = String::new();
            for (i, ch) in s.chars().enumerate() {
                if i > 0 && (s.len() - i).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(ch);
            }
            out
        } else {
            s
        };
        if self.position < 0 {
            format!("-{digits}")
        } else {
            digits
        }
    }
    /// One step up (`Next`) or down (`Prev`), with `OnChanging` / `OnClick`
    /// and the associate's text updated.
    pub fn step(&mut self, app: &mut App, button: UpDownButton) {
        let delta = if button == UpDownButton::Next {
            self.increment
        } else {
            -self.increment
        };
        let mut p = self.position + delta;
        if p > self.max {
            p = if self.wrap { self.min } else { self.max };
        } else if p < self.min {
            p = if self.wrap { self.max } else { self.min };
        }
        let mut a = UpDownChangingArgs {
            new_position: p,
            allow: true,
        };
        crate::fire!(self.on_changing, app, self, &mut a);
        if a.allow && p != self.position {
            self.position = p;
            self.update_associate(app);
            self.ctl.invalidate();
        }
        let mut c = UpDownClickArgs { button };
        crate::fire!(self.on_click, app, self, &mut c);
    }
    /// Writes the position to the associated control.
    pub fn update_associate(&self, app: &mut App) {
        if let Some(a) = self.associate {
            let text = self.position_text();
            if let Some(c) = app.get_dyn_mut(a)
                && c.has_prop("Text")
            {
                let _ = c.set_prop("Text", crate::reflect::Value::Str(text));
            }
        }
    }
    /// Whether the two arrows are one above the other.  On a grid of character cells a one-row control cannot
    /// stack them: they sit side by side (`▴▾`).
    fn stacked(&self, cell: Option<Size>) -> bool {
        self.orientation == UpDownOrientation::Vertical
            && cell.is_none_or(|cc| self.ctl.height() >= cc.cy * 2)
    }
    fn button_at(&self, p: Point) -> UpDownButton {
        if self.orientation == UpDownOrientation::Vertical
            && !self.stacked(self.ctl.grid_cell.get())
        {
            return if p.x < self.ctl.width() / 2 {
                UpDownButton::Next
            } else {
                UpDownButton::Prev
            };
        }
        match self.orientation {
            UpDownOrientation::Vertical => {
                if p.y < self.ctl.height() / 2 {
                    UpDownButton::Next
                } else {
                    UpDownButton::Prev
                }
            }
            UpDownOrientation::Horizontal => {
                if p.x >= self.ctl.width() / 2 {
                    UpDownButton::Next
                } else {
                    UpDownButton::Prev
                }
            }
        }
    }
}

crate::impl_component!(UpDown, class = "UpDown", control = ctl);

impl Component for UpDown {
    fn wants_idle(&self) -> bool {
        self.attach_pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.ctl.base.is_designing() {
            self.attach_pending = false;
        } else {
            self.attach(app);
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.associate == Some(component) {
            self.associate = None;
        }
    }
}

impl Control for UpDown {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            let b = self.button_at(Point::new(args.x, args.y));
            self.pressed = Some(b);
            self.step(app, b);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.pressed.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.step(
                app,
                if args.delta > 0 {
                    UpDownButton::Next
                } else {
                    UpDownButton::Prev
                },
            );
            args.handled = true;
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let vertical = self.orientation == UpDownOrientation::Vertical;
        self.ctl.grid_cell.set(c.character_cell());
        let stacked = self.stacked(c.character_cell());
        let (a, b) = if stacked {
            (
                Rect::new(0, 0, r.right, r.bottom / 2),
                Rect::new(0, r.bottom / 2, r.right, r.bottom),
            )
        } else if vertical {
            (
                Rect::new(0, 0, r.right / 2, r.bottom),
                Rect::new(r.right / 2, 0, r.right, r.bottom),
            )
        } else {
            (
                Rect::new(r.right / 2, 0, r.right, r.bottom),
                Rect::new(0, 0, r.right / 2, r.bottom),
            )
        };
        let color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if crate::visuals::ml::on() && c.character_cell().is_none() {
            // Material: bare chevrons with a round state layer while held.
            use crate::visuals::ml;
            let col = if info.enabled {
                ml::on_variant()
            } else {
                ml::disabled(ml::on_surface(), info.color)
            };
            for (rect, btn) in [(a, UpDownButton::Next), (b, UpDownButton::Prev)] {
                let (cx, cy) = (
                    i32::midpoint(rect.left, rect.right),
                    i32::midpoint(rect.top, rect.bottom),
                );
                if self.pressed == Some(btn) {
                    let d = rect.width().min(rect.height());
                    ml::fill_circle(
                        c,
                        Rect::bounds(cx - d / 2, cy - d / 2, d, d),
                        crate::visuals::mix(info.color, ml::on_surface(), 0.12),
                    );
                }
                match (vertical, btn) {
                    (true, UpDownButton::Next) => ml::chevron(c, cx, cy, 8, true, 2, col),
                    (true, UpDownButton::Prev) => ml::chevron(c, cx, cy, 8, false, 2, col),
                    (false, UpDownButton::Next) => ml::chevron_h(c, cx, cy, 8, false, 2, col),
                    (false, UpDownButton::Prev) => ml::chevron_h(c, cx, cy, 8, true, 2, col),
                }
            }
            return;
        }
        for (rect, btn) in [(a, UpDownButton::Next), (b, UpDownButton::Prev)] {
            crate::buttons::draw_button_face(
                c,
                rect,
                crate::buttons::FaceState {
                    down: self.pressed == Some(btn),
                    enabled: info.enabled,
                    ..Default::default()
                },
            );
            if c.character_cell().is_some() {
                let s = match (vertical, btn) {
                    (true, UpDownButton::Next) => {
                        if stacked {
                            "^"
                        } else {
                            "▴"
                        }
                    }
                    (true, UpDownButton::Prev) => {
                        if stacked {
                            "v"
                        } else {
                            "▾"
                        }
                    }
                    (false, UpDownButton::Next) => ">",
                    (false, UpDownButton::Prev) => "<",
                };
                c.text_rect(
                    rect,
                    s,
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
                continue;
            }
            // A small triangle.
            let (cx, cy) = (
                i32::midpoint(rect.left, rect.right),
                i32::midpoint(rect.top, rect.bottom),
            );
            for i in 0..3 {
                match (vertical, btn) {
                    (true, UpDownButton::Next) => c.line(
                        Point::new(cx - i, cy - 1 + i),
                        Point::new(cx + i, cy - 1 + i),
                        color,
                        PenStyle::Solid,
                    ),
                    (true, UpDownButton::Prev) => c.line(
                        Point::new(cx - i, cy + 1 - i),
                        Point::new(cx + i, cy + 1 - i),
                        color,
                        PenStyle::Solid,
                    ),
                    (false, UpDownButton::Next) => c.line(
                        Point::new(cx - 1 + i, cy - i),
                        Point::new(cx - 1 + i, cy + i),
                        color,
                        PenStyle::Solid,
                    ),
                    (false, UpDownButton::Prev) => c.line(
                        Point::new(cx + 1 - i, cy - i),
                        Point::new(cx + 1 - i, cy + i),
                        color,
                        PenStyle::Solid,
                    ),
                }
            }
        }
    }
}

crate::published! {
    impl UpDown {
        @base ctl;
        Min: Int (min, set_min);
        Max: Int (max, set_max);
        Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        Increment: Int (increment, set_increment);
        Orientation: Ident (orientation, set_orientation);
        Wrap: Bool (wrap, set_wrap);
        ArrowKeys: Bool (arrow_keys, set_arrow_keys);
        Thousands: Bool (thousands, set_thousands);
        Associate: Ref (associate, set_associate);
        AlignButton: Ident (align_button, set_align_button);
        OnClick: Event (on_click);
        OnChanging: Event (on_changing);
    }
}

/// The fill of a disabled Material track.
fn mix_off(bg: Color) -> Color {
    crate::visuals::mix(bg, crate::visuals::ml::on_surface(), 0.12)
}
