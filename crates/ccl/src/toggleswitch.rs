//! `ToggleSwitch` (VCL `TToggleSwitch`, JVCL `TJvSwitch`): an on/off
//! slider with an optional state caption beside it.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `TToggleSwitchState`.
    pub enum ToggleSwitchState {
        Off => "tssOff",
        On => "tssOn",
    }
}

/// `TToggleSwitchStateCaptions`: the captions shown for each state.
#[derive(Clone, Debug, PartialEq)]
pub struct StateCaptions {
    pub caption_on: String,
    pub caption_off: String,
}

impl Default for StateCaptions {
    fn default() -> Self {
        StateCaptions {
            caption_on: "On".into(),
            caption_off: "Off".into(),
        }
    }
}

crate::published! {
    impl StateCaptions {
        CaptionOn: Str (caption_on);
        CaptionOff: Str (caption_off);
    }
}

/// `ToggleSwitch`: a click, or Space, flips `State` (unless `ReadOnly`) and
/// fires `OnClick` then `OnChange`.
#[derive(Debug)]
pub struct ToggleSwitch {
    pub ctl: ControlBase,
    state: ToggleSwitchState,
    pub(crate) state_captions: StateCaptions,
    pub(crate) show_state_caption: bool,
    pub(crate) switch_width: i32,
    pub(crate) switch_height: i32,
    pub(crate) thumb_width: i32,
    pub(crate) thumb_color: Color,
    pub(crate) frame_color: Color,
    pub(crate) disabled_color: Color,
    /// `taLeftJustify`: the caption left of the switch; `taRightJustify`
    /// (default): right of it.
    pub(crate) alignment: Alignment,
    pub(crate) read_only: bool,
    /// The hover color fading in and out.
    hover: crate::visuals::HoverFade,
    /// When the thumb began sliding (the tokens' chrome).
    slide: Option<std::time::Instant>,
    pub on_change: Event<()>,
}

impl Default for ToggleSwitch {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(73, 20);
        ctl.tab_stop = true;
        ToggleSwitch {
            ctl,
            state: ToggleSwitchState::Off,
            state_captions: StateCaptions::default(),
            show_state_caption: true,
            switch_width: 50,
            switch_height: 20,
            thumb_width: 0,
            thumb_color: Color::DEFAULT,
            frame_color: Color::DEFAULT,
            disabled_color: Color::DEFAULT,
            alignment: Alignment::RightJustify,
            read_only: false,
            hover: crate::visuals::HoverFade::new(),
            slide: None,
            on_change: Event::new(),
        }
    }
}

/// The color of an "on" switch: the desktop's accent.
const ON_FILL: Color = Color::ACCENT;
/// How long the thumb takes to slide (the tokens' normal motion).
const SLIDE_MS: u64 = 140;

impl ToggleSwitch {
    crate::property! {
        /// `ShowStateCaption`: show `StateCaptions` beside the switch.
        show_state_caption, set_show_state_caption: bool => Dirty::PAINT | Dirty::LAYOUT;
        /// `SwitchWidth`: the slider's width in pixels.
        switch_width, set_switch_width: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `SwitchHeight`: the slider's height in pixels.
        switch_height, set_switch_height: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `ThumbWidth`: the thumb's width; 0 makes it round.
        thumb_width, set_thumb_width: i32 => Dirty::PAINT;
        /// `ThumbColor`: `clDefault` follows the state.
        thumb_color, set_thumb_color: Color => Dirty::PAINT;
        /// `FrameColor`: `clDefault` follows the state.
        frame_color, set_frame_color: Color => Dirty::PAINT;
        /// `DisabledColor`: the fill of a disabled switch.
        disabled_color, set_disabled_color: Color => Dirty::PAINT;
        /// `Alignment`: the caption's side (`taRightJustify`: right of the switch).
        alignment, set_alignment: Alignment => Dirty::PAINT;
        /// `ReadOnly`: clicks and keys do not change the state.
        read_only, set_read_only: bool;
    }
    /// `State`.
    pub fn state(&self) -> ToggleSwitchState {
        self.state
    }
    /// `State` from code: no events.
    pub fn set_state(&mut self, s: ToggleSwitchState) {
        if s != self.state {
            self.state = s;
            // The thumb slides (the tokens' chrome, animations on).
            if crate::visuals::chrome_tokens().is_some() && crate::visuals::animations_enabled() {
                let now = std::time::Instant::now();
                self.slide = Some(now);
                crate::visuals::repaint_until(
                    self.ctl.base.id(),
                    now + std::time::Duration::from_millis(SLIDE_MS),
                );
            }
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `IsOn`.
    pub fn is_on(&self) -> bool {
        self.state == ToggleSwitchState::On
    }
    /// `StateCaptions`.
    pub fn state_captions(&self) -> &StateCaptions {
        &self.state_captions
    }
    pub fn set_state_captions(&mut self, on: impl Into<String>, off: impl Into<String>) {
        self.state_captions = StateCaptions {
            caption_on: on.into(),
            caption_off: off.into(),
        };
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
    }
    /// `Toggle`: flips the state as a click does (events, `ReadOnly`).
    pub fn toggle(&mut self, app: &mut App) {
        if self.read_only {
            return;
        }
        self.set_state(if self.is_on() {
            ToggleSwitchState::Off
        } else {
            ToggleSwitchState::On
        });
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn caption_text(&self) -> &str {
        if self.is_on() {
            &self.state_captions.caption_on
        } else {
            &self.state_captions.caption_off
        }
    }
    /// The slider's rectangle in client coordinates.
    pub fn switch_rect(&self) -> Rect {
        let material = crate::visuals::ml::on();
        let h = if material {
            32.min(self.ctl.height()).max(4)
        } else {
            self.switch_height.min(self.ctl.height()).max(4)
        };
        let w = if material {
            52.max(h)
        } else {
            self.switch_width.max(h)
        };
        let top = (self.ctl.height() - h) / 2;
        let left = if self.show_state_caption && self.alignment == Alignment::LeftJustify {
            (self.ctl.width() - w).max(0)
        } else {
            0
        };
        Rect::bounds(left, top, w, h)
    }
}

crate::impl_component!(ToggleSwitch, class = "ToggleSwitch", control = ctl);
impl Component for ToggleSwitch {}

impl Control for ToggleSwitch {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let font = self.ctl.font();
        let tw = if self.show_state_caption {
            m.text_width(&self.state_captions.caption_on, font)
                .max(m.text_width(&self.state_captions.caption_off, font))
                + 6
        } else {
            0
        };
        Some(Size::new(
            self.switch_width + tw,
            self.switch_height.max(m.text_height(font)),
        ))
    }
    fn click(&mut self, app: &mut App) {
        if !self.read_only {
            self.set_state(if self.is_on() {
                ToggleSwitchState::Off
            } else {
                ToggleSwitchState::On
            });
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        if !self.read_only {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let sw = self.switch_rect();
        let on = self.is_on();
        let text_color = if info.enabled {
            if info.font.color == Color::DEFAULT {
                Color::WINDOW_TEXT
            } else {
                info.font.color
            }
        } else {
            Color::GRAY_TEXT
        };
        if c.character_cell().is_some() {
            let s = if on { "[ =O]" } else { "[O= ]" };
            let w = c.text_width(s, &info.font);
            let (sx, tx) = if self.alignment == Alignment::LeftJustify {
                (r.right - w, 0)
            } else {
                (0, w + c.text_width(" ", &info.font))
            };
            c.text_out(Point::new(sx, 0), s, &info.font, text_color);
            if self.show_state_caption {
                c.text_out(
                    Point::new(tx, 0),
                    self.caption_text(),
                    &info.font,
                    text_color,
                );
            }
            return;
        }
        if crate::visuals::ml::on() {
            // Material 3 switch: 52 x 32 dp; on: primary track and a 24 dp light thumb; off: outlined track and a 16 dp thumb.
            use crate::visuals::ml;
            let h = sw.height();
            let frac = match self.slide {
                Some(s) => {
                    let t = (s.elapsed().as_secs_f64() * 1000.0 / SLIDE_MS as f64).clamp(0.0, 1.0);
                    let e = 1.0 - (1.0 - t) * (1.0 - t);
                    if on { e } else { 1.0 - e }
                }
                None => f64::from(u8::from(on)),
            };
            let (track, outline, thumb_c) = if !info.enabled {
                (
                    if on {
                        ml::disabled(ml::on_surface(), info.color)
                    } else {
                        info.color
                    },
                    ml::disabled(ml::on_surface(), info.color),
                    if on {
                        info.color
                    } else {
                        ml::disabled(ml::on_surface(), info.color)
                    },
                )
            } else if on {
                (ml::primary(), ml::primary(), ml::on_primary())
            } else {
                (ml::container(), ml::outline(), ml::outline())
            };
            ml::fill_rr(c, sw, h / 2, outline);
            ml::fill_rr(c, sw.inflate(-2, -2), h / 2 - 2, track);
            let d = (16.0 + 8.0 * frac).round() as i32;
            let cx = f64::from(sw.left + h / 2) + f64::from(sw.width() - h) * frac;
            ml::fill_circle(
                c,
                Rect::bounds(cx.round() as i32 - d / 2, sw.top + (h - d) / 2, d, d),
                thumb_c,
            );
            if self.show_state_caption {
                let tr = if self.alignment == Alignment::LeftJustify {
                    Rect::new(0, 0, sw.left - 4, r.bottom)
                } else {
                    Rect::new(sw.right + 12, 0, r.right, r.bottom)
                };
                c.text_rect(
                    tr,
                    self.caption_text(),
                    &info.font,
                    text_color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
            return;
        }
        let pick = |set: Color, dflt: Color| if set == Color::DEFAULT { dflt } else { set };
        // How hot: no hover on a disabled or read-only switch.
        let hot = if info.enabled && !self.read_only {
            self.hover.level(0)
        } else {
            0.0
        };
        let off_mark = crate::graphics::themed_color(
            Color::Rgb(51, 51, 51),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.75,
        );
        let (fill, frame, thumb) = if crate::visuals::hc() {
            // System colors only; the state shows in the fill.
            let mark = if hot >= 0.5 {
                Color::HIGHLIGHT
            } else {
                Color::WINDOW_TEXT
            };
            if !info.enabled {
                (info.color, Color::GRAY_TEXT, Color::GRAY_TEXT)
            } else if on {
                (Color::HIGHLIGHT, mark, Color::HIGHLIGHT_TEXT)
            } else {
                (info.color, mark, mark)
            }
        } else if !info.enabled {
            (
                pick(
                    self.disabled_color,
                    crate::graphics::themed_color(
                        Color::Rgb(204, 204, 204),
                        Color::BTN_FACE,
                        Color::BTN_TEXT,
                        0.12,
                    ),
                ),
                crate::graphics::themed_color(
                    Color::Rgb(191, 191, 191),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.22,
                ),
                crate::graphics::themed_color(
                    Color::Rgb(160, 160, 160),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.35,
                ),
            )
        } else if on {
            // Hover: the accent a shade towards the text color.
            let accent = match crate::visuals::chrome_tokens() {
                Some(t) => crate::visuals::mix(t.accent, t.accent_hover, hot),
                None => crate::visuals::mix(ON_FILL, Color::WINDOW_TEXT, 0.15 * hot),
            };
            (
                accent,
                pick(self.frame_color, accent),
                pick(self.thumb_color, Color::WHITE),
            )
        } else {
            let back = crate::visuals::mix(info.color, Color::WINDOW_TEXT, 0.07 * hot);
            (
                back,
                pick(self.frame_color, off_mark),
                pick(self.thumb_color, off_mark),
            )
        };
        // A rounded track: two half discs and a bar.
        let h = sw.height();
        c.fill_ellipse(Rect::bounds(sw.left, sw.top, h, h), frame);
        c.fill_ellipse(Rect::bounds(sw.right - h, sw.top, h, h), frame);
        c.fill_rect(
            Rect::new(sw.left + h / 2, sw.top, sw.right - h / 2, sw.bottom),
            frame,
        );
        let inner = sw.inflate(-2, -2);
        let ih = inner.height();
        if ih > 0 {
            c.fill_ellipse(Rect::bounds(inner.left, inner.top, ih, ih), fill);
            c.fill_ellipse(Rect::bounds(inner.right - ih, inner.top, ih, ih), fill);
            c.fill_rect(
                Rect::new(
                    inner.left + ih / 2,
                    inner.top,
                    inner.right - ih / 2,
                    inner.bottom,
                ),
                fill,
            );
        }
        // The thumb.
        let t = (h - 8).max(2);
        let tw = if self.thumb_width > 0 {
            self.thumb_width.min(sw.width() - 8)
        } else {
            t
        };
        let (off_x, on_x) = (sw.left + 4, sw.right - 4 - tw);
        let frac = match self.slide {
            Some(s)
                if c.character_cell().is_none() && crate::visuals::chrome_tokens().is_some() =>
            {
                let t = (s.elapsed().as_secs_f64() * 1000.0 / SLIDE_MS as f64).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - t) * (1.0 - t);
                if on { e } else { 1.0 - e }
            }
            _ => f64::from(u8::from(on)),
        };
        let tx = off_x + ((on_x - off_x) as f64 * frac).round() as i32;
        let thumb_r = Rect::bounds(tx, sw.top + (h - t) / 2, tw, t);
        if self.thumb_width > 0 {
            c.fill_rect(thumb_r, thumb)
        } else {
            c.fill_ellipse(thumb_r, thumb)
        }
        if self.show_state_caption {
            let tr = if self.alignment == Alignment::LeftJustify {
                Rect::new(0, 0, sw.left - 4, r.bottom)
            } else {
                Rect::new(sw.right + 6, 0, r.right, r.bottom)
            };
            c.text_rect(
                tr,
                self.caption_text(),
                &info.font,
                text_color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        // The keyboard focus: a ring on the track's outline.
        crate::visuals::focus_ring(c, info, sw, sw.height() / 2);
    }
}

crate::published! {
    impl ToggleSwitch {
        @base ctl;
        State: Ident { get(s) s.state; set(s, v) s.set_state(v); }
        StateCaptions: Object (state_captions);
        ShowStateCaption: Bool (show_state_caption, set_show_state_caption);
        SwitchWidth: Int (switch_width, set_switch_width);
        SwitchHeight: Int (switch_height, set_switch_height);
        ThumbWidth: Int (thumb_width, set_thumb_width);
        ThumbColor: Color (thumb_color, set_thumb_color);
        FrameColor: Color (frame_color, set_frame_color);
        DisabledColor: Color (disabled_color, set_disabled_color);
        Alignment: Ident (alignment, set_alignment);
        ReadOnly: Bool (read_only, set_read_only);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<ToggleSwitch>();
}
