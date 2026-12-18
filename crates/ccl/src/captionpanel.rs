//! Panels with a title: `CaptionPanel` (JVCL's `TJvCaptionPanel`, and with
//! a gradient its `TJvGradientHeaderPanel`), a panel under a caption bar
//! with buttons; and `DividerBevel` (LCL; JVCL's `GroupHeader` is the same
//! class), a section heading followed by a line.

use crate::app::App;
use crate::comctrls::TrackBarOrientation;
use crate::component::Component;
use crate::containers::text_color;
use crate::controls::*;
use crate::event::Event;
use crate::extctrls::BevelStyle;
use crate::graphics::{Canvas, PenStyle, fit_text};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `CaptionPosition`: the side of the caption bar.
    #[derive(Default)]
    pub enum CaptionPosition {
        Left => "dpLeft",
        #[default]
        Top => "dpTop",
        Right => "dpRight",
        Bottom => "dpBottom",
    }
}

crate::ccl_enum! {
    /// A caption bar button (`TJvCapBtnStyle`).
    pub enum CaptionButton {
        Close => "capClose",
        Max => "capMax",
        Min => "capMin",
        Restore => "capRestore",
        Help => "capHelp",
    }
}

/// `OnButtonClick`: `button` was clicked.  Unless a handler sets
/// `handled`, the close button hides the panel.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionButtonArgs {
    pub button: CaptionButton,
    pub handled: bool,
}

/// `CaptionPanel`: a panel with a caption bar (on any side) carrying
/// buttons; with `AutoDrag` the bar moves the panel.
#[derive(Debug)]
pub struct CaptionPanel {
    pub ctl: ControlBase,
    caption_position: CaptionPosition,
    caption_height: i32,
    caption_color: Color,
    /// With `GradientEnd` set (not `clNone`), the bar fades into it.
    gradient_end: Color,
    caption_font_color: Color,
    buttons: EnumSet<CaptionButton>,
    auto_drag: bool,
    hot: Option<CaptionButton>,
    /// The mouse in the parent where a drag of the bar started, and the
    /// panel's position then.
    drag: Option<(Point, Point)>,
    pub on_button_click: Event<CaptionButtonArgs>,
}

impl Default for CaptionPanel {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 140);
        ctl.border_style = BorderStyle::Single;
        CaptionPanel {
            ctl,
            caption_position: CaptionPosition::Top,
            caption_height: 22,
            caption_color: Color::Rgb(0, 84, 166),
            gradient_end: Color::NONE,
            caption_font_color: Color::WHITE,
            buttons: EnumSet::of(&[CaptionButton::Close]),
            auto_drag: false,
            hot: None,
            drag: None,
            on_button_click: Event::new(),
        }
    }
}

impl CaptionPanel {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `CaptionPosition`: the side the bar is on.
        caption_position, set_caption_position: CaptionPosition => Dirty::PAINT | Dirty::LAYOUT;
        /// `CaptionHeight`: the bar's thickness.
        caption_height, set_caption_height: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `CaptionColor`: the bar's color.
        caption_color, set_caption_color: Color => Dirty::PAINT;
        /// `GradientEnd`: the color the bar fades into (`clNone`: flat).
        gradient_end, set_gradient_end: Color => Dirty::PAINT;
        /// `CaptionFont.Color`.
        caption_font_color, set_caption_font_color: Color => Dirty::PAINT;
        /// `Buttons`: the buttons on the bar.
        buttons, set_buttons: EnumSet<CaptionButton> => Dirty::PAINT;
        /// `AutoDrag`: drag the bar to move the panel.
        auto_drag, set_auto_drag: bool;
    }
    fn bar(&self) -> Rect {
        let (w, h, t) = (self.ctl.width(), self.ctl.height(), self.caption_height);
        match self.caption_position {
            CaptionPosition::Top => Rect::new(0, 0, w, t),
            CaptionPosition::Bottom => Rect::new(0, h - t, w, h),
            CaptionPosition::Left => Rect::new(0, 0, t, h),
            CaptionPosition::Right => Rect::new(w - t, 0, w, h),
        }
    }
    fn vertical(&self) -> bool {
        matches!(
            self.caption_position,
            CaptionPosition::Left | CaptionPosition::Right
        )
    }
    /// The buttons and where they are (control coordinates), from the far
    /// end of the bar.
    fn button_rects(&self) -> Vec<(CaptionButton, Rect)> {
        let bar = self.bar();
        let s = self.caption_height - 4;
        let order = [
            CaptionButton::Close,
            CaptionButton::Max,
            CaptionButton::Restore,
            CaptionButton::Min,
            CaptionButton::Help,
        ];
        order
            .iter()
            .filter(|b| self.buttons.contains(**b))
            .enumerate()
            .map(|(i, b)| {
                let k = i as i32 * (s + 2);
                let r = if self.vertical() {
                    Rect::new(
                        bar.left + 2,
                        bar.top + 2 + k,
                        bar.left + 2 + s,
                        bar.top + 2 + k + s,
                    )
                } else {
                    Rect::new(
                        bar.right - 2 - s - k,
                        bar.top + 2,
                        bar.right - 2 - k,
                        bar.top + 2 + s,
                    )
                };
                (*b, r)
            })
            .collect()
    }
    fn to_control(&self, x: i32, y: i32) -> Point {
        let o = self.client_origin();
        Point::new(x + o.x, y + o.y)
    }
    /// Clicks `button`: `OnButtonClick`, then the close button hides the
    /// panel unless handled.
    pub fn button_click(&mut self, app: &mut App, button: CaptionButton) {
        let mut a = CaptionButtonArgs {
            button,
            handled: false,
        };
        crate::fire!(self.on_button_click, app, self, &mut a);
        if button == CaptionButton::Close && !a.handled {
            self.ctl.set_visible(false);
        }
    }
}

crate::impl_component!(CaptionPanel, class = "CaptionPanel", control = ctl);
impl Component for CaptionPanel {}

impl Control for CaptionPanel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn client_insets(&self) -> Rect {
        let b = i32::from(self.ctl.border_style() == BorderStyle::Single);
        let t = self.caption_height;
        match self.caption_position {
            CaptionPosition::Top => Rect::new(b, t, b, b),
            CaptionPosition::Bottom => Rect::new(b, b, b, t),
            CaptionPosition::Left => Rect::new(t, b, b, b),
            CaptionPosition::Right => Rect::new(b, b, t, b),
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let p = self.to_control(args.x, args.y);
        if let Some((b, _)) = self.button_rects().into_iter().find(|(_, r)| r.contains(p)) {
            self.button_click(app, b);
        } else if self.auto_drag && self.bar().contains(p) {
            let pos = self.ctl.bounds().top_left();
            self.drag = Some((Point::new(pos.x + p.x, pos.y + p.y), pos));
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = self.to_control(args.x, args.y);
        if let Some((start, orig)) = self.drag {
            let pos = self.ctl.bounds().top_left();
            let now = Point::new(pos.x + p.x, pos.y + p.y);
            self.ctl
                .set_position(orig.x + now.x - start.x, orig.y + now.y - start.y);
            return;
        }
        let hot = self
            .button_rects()
            .into_iter()
            .find(|(_, r)| r.contains(p))
            .map(|(b, _)| b);
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.drag = None;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let bar = self.bar();
        // High contrast: a solid highlight bar (no gradient, no colors of
        // its own).
        let hc = crate::visuals::hc();
        let (from, to, font_color) = match (hc, info.enabled) {
            (true, true) => (Color::HIGHLIGHT, Color::NONE, Color::HIGHLIGHT_TEXT),
            (true, false) => (Color::BTN_FACE, Color::NONE, Color::GRAY_TEXT),
            _ => (
                self.caption_color,
                self.gradient_end,
                self.caption_font_color,
            ),
        };
        paint_band(c, bar, from, to, self.vertical());
        // Disabled: the caption dimmed towards the bar (gray text would
        // vanish on a dark bar).
        let tc = if info.enabled || hc {
            font_color
        } else {
            crate::visuals::mix(font_color, from, 0.5)
        };
        let font = info.font.clone().with_style(FontStyle::Bold);
        let buttons = self.button_rects();
        if self.vertical() {
            // Text across a side bar would need rotated text: one letter a
            // line instead.
            let lh = c.text_height(&font);
            let mut y = buttons.last().map_or(bar.top + 4, |(_, r)| r.bottom + 6);
            for ch in self.ctl.text().chars() {
                if y + lh > bar.bottom {
                    break;
                }
                c.text_rect(
                    Rect::new(bar.left, y, bar.right, y + lh),
                    &ch.to_string(),
                    &font,
                    tc,
                    Alignment::Center,
                    TextLayout::Top,
                );
                y += lh;
            }
        } else {
            let right = buttons.last().map_or(bar.right - 4, |(_, r)| r.left - 4);
            let tr = Rect::new(bar.left + 6, bar.top, right, bar.bottom);
            c.text_rect(
                tr,
                &fit_text(c, self.ctl.text(), tr.width().max(0), &font),
                &font,
                tc,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        let coarse = c.character_cell().is_some();
        for (b, r) in buttons {
            if Some(b) == self.hot && !coarse && info.enabled {
                c.frame_rect(r, tc);
            }
            let glyph = match b {
                CaptionButton::Close => "x",
                CaptionButton::Max => "\u{25a1}",
                CaptionButton::Min => "_",
                CaptionButton::Restore => "\u{2750}",
                CaptionButton::Help => "?",
            };
            if b == CaptionButton::Close && !coarse {
                let (cx, cy) = (r.left + r.width() / 2, r.top + r.height() / 2);
                c.line(
                    Point::new(cx - 3, cy - 3),
                    Point::new(cx + 4, cy + 4),
                    tc,
                    PenStyle::Solid,
                );
                c.line(
                    Point::new(cx - 3, cy + 3),
                    Point::new(cx + 4, cy - 4),
                    tc,
                    PenStyle::Solid,
                );
            } else {
                c.text_rect(
                    r,
                    glyph,
                    &info.font,
                    tc,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        if self.ctl.border_style() == BorderStyle::Single || hc {
            crate::visuals::ml::frame_or(
                c,
                Rect::new(0, 0, w, h),
                crate::visuals::border_color(Color::System(SystemColor::BtnShadow)),
            );
        }
    }
}

/// Fills `r` with `from`, fading into `to` (unless `clNone`) along it.
pub(crate) fn paint_band(c: &mut dyn Canvas, r: Rect, from: Color, to: Color, vertical: bool) {
    let (Color::Rgb(r0, g0, b0), Color::Rgb(r1, g1, b1)) = (from, to) else {
        c.fill_rect(r, from);
        return;
    };
    if c.character_cell().is_some() {
        c.fill_rect(r, from);
        return;
    }
    let len = if vertical { r.height() } else { r.width() };
    let steps = (len / 4).clamp(1, 64);
    let mix = |a: u8, b: u8, i: i32| (a as i32 + (b as i32 - a as i32) * i / steps.max(1)) as u8;
    for i in 0..steps {
        let (s, e) = (len * i / steps, len * (i + 1) / steps);
        let band = if vertical {
            Rect::new(r.left, r.top + s, r.right, r.top + e)
        } else {
            Rect::new(r.left + s, r.top, r.left + e, r.bottom)
        };
        c.fill_rect(
            band,
            Color::Rgb(mix(r0, r1, i), mix(g0, g1, i), mix(b0, b1, i)),
        );
    }
}

crate::published! {
    impl CaptionPanel {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        CaptionPosition: Ident (caption_position, set_caption_position);
        CaptionHeight: Int (caption_height, set_caption_height);
        CaptionColor: Color (caption_color, set_caption_color);
        GradientEnd: Color (gradient_end, set_gradient_end);
        CaptionFontColor: Color (caption_font_color, set_caption_font_color);
        Buttons: Set (buttons, set_buttons);
        AutoDrag: Bool (auto_drag, set_auto_drag);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        OnButtonClick: Event (on_button_click);
    }
}

// ---------------------------------------------------------------------------
// DividerBevel
// ---------------------------------------------------------------------------

/// `DividerBevel` (`GroupHeader`): a caption followed by a bevel line, to
/// head a section of a form.
#[derive(Debug)]
pub struct DividerBevel {
    pub ctl: ControlBase,
    bevel_style: BevelStyle,
    orientation: TrackBarOrientation,
    left_indent: i32,
    caption_spacing: i32,
}

impl Default for DividerBevel {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 17);
        ctl.font.style.include(FontStyle::Bold);
        ctl.parent_font = false;
        DividerBevel {
            ctl,
            bevel_style: BevelStyle::Lowered,
            orientation: TrackBarOrientation::Horizontal,
            left_indent: 10,
            caption_spacing: 10,
        }
    }
}

impl DividerBevel {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `BevelStyle`: a sunken or raised line.
        bevel_style, set_bevel_style: BevelStyle => Dirty::PAINT;
        /// `Orientation`: a horizontal or vertical divider.
        orientation, set_orientation: TrackBarOrientation => Dirty::PAINT;
        /// `LeftIndent`: the line before the caption.
        left_indent, set_left_indent: i32 => Dirty::PAINT;
        /// `CaptionSpacing`: the gap around the caption.
        caption_spacing, set_caption_spacing: i32 => Dirty::PAINT;
    }
}

crate::impl_component!(DividerBevel, class = "DividerBevel", control = ctl);
impl Component for DividerBevel {}

impl Control for DividerBevel {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let (dark, light) = if crate::visuals::hc() {
            (Color::WINDOW_TEXT, Color::BTN_FACE)
        } else {
            (
                Color::System(SystemColor::BtnShadow),
                Color::System(SystemColor::BtnHighlight),
            )
        };
        let (first, second) = if self.bevel_style == BevelStyle::Lowered {
            (dark, light)
        } else {
            (light, dark)
        };
        let coarse = c.character_cell().is_some();
        let line = |c: &mut dyn Canvas, a: Point, b: Point, horizontal: bool| {
            if coarse {
                c.line(a, b, dark, PenStyle::Solid);
                return;
            }
            c.line(a, b, first, PenStyle::Solid);
            let (a2, b2) = if horizontal {
                (Point::new(a.x, a.y + 1), Point::new(b.x, b.y + 1))
            } else {
                (Point::new(a.x + 1, a.y), Point::new(b.x + 1, b.y))
            };
            c.line(a2, b2, second, PenStyle::Solid);
        };
        let text = self.ctl.text();
        if self.orientation == TrackBarOrientation::Vertical {
            line(c, Point::new(w / 2 - 1, 0), Point::new(w / 2 - 1, h), false);
            return;
        }
        let y = h / 2 - 1;
        if text.is_empty() {
            line(c, Point::new(0, y), Point::new(w, y), true);
            return;
        }
        let tw = c.text_width(text, &info.font);
        let indent = self.left_indent.max(0);
        let tx = if indent > 0 {
            indent + self.caption_spacing
        } else {
            0
        };
        if indent > 0 {
            line(c, Point::new(0, y), Point::new(indent, y), true);
        }
        c.text_rect(
            Rect::new(tx, 0, tx + tw, h),
            text,
            &info.font,
            text_color(info.enabled),
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        let after = tx + tw + self.caption_spacing;
        if after < w {
            line(c, Point::new(after, y), Point::new(w, y), true);
        }
    }
}

crate::published! {
    impl DividerBevel {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        BevelStyle: Ident (bevel_style, set_bevel_style);
        Orientation: Ident (orientation, set_orientation);
        LeftIndent: Int (left_indent, set_left_indent);
        CaptionSpacing: Int (caption_spacing, set_caption_spacing);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<CaptionPanel>();
    classes.register::<DividerBevel>();
    // JVCL's `GroupHeader` is a divider bevel (it streams back as one).
    classes.register_with(
        "GroupHeader",
        Some(std::any::type_name::<DividerBevel>()),
        std::rc::Rc::new(|| Box::new(DividerBevel::default()) as Box<dyn Component>),
    );
    crate::event::register_args_type::<CaptionButtonArgs>("ccl::captionpanel::CaptionButtonArgs");
}
