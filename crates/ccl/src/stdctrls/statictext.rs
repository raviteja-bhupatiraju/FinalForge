//! `StaticText`.

use super::*;

// ---------------------------------------------------------------------------
// StaticText
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum StaticBorderStyle {
        None => "sbsNone",
        Single => "sbsSingle",
        Sunken => "sbsSunken",
    }
}

/// `StaticText`: a label in its own window, with an optional border.
#[derive(Debug)]
pub struct StaticText {
    pub(crate) ctl: ControlBase,
    pub(crate) alignment: Alignment,
    pub(crate) border_style: StaticBorderStyle,
    pub(crate) focus_control: Option<ComponentId>,
    pub(crate) show_accel_char: bool,
    pub(crate) transparent: bool,
    pub(crate) layout: TextLayout,
}

impl Default for StaticText {
    fn default() -> Self {
        StaticText {
            ctl: ControlBase::with_size(65, 17),
            alignment: Alignment::LeftJustify,
            border_style: StaticBorderStyle::None,
            focus_control: None,
            show_accel_char: true,
            transparent: false,
            layout: TextLayout::Top,
        }
    }
}

impl StaticText {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Alignment`: horizontal placement of the caption.
        alignment, set_alignment: Alignment => Dirty::PAINT;
        /// `BorderStyle`: the frame drawn around the text (this shadows
        /// the control's own `BorderStyle`).
        border_style, set_border_style: StaticBorderStyle => Dirty::PAINT;
        /// `FocusControl`: the control that receives focus on the
        /// caption's accelerator.
        focus_control, set_focus_control: Option<ComponentId>;
        /// `ShowAccelChar`: `&` marks an accelerator instead of showing.
        show_accel_char, set_show_accel_char: bool => Dirty::PAINT;
        /// `Transparent`: show the parent through the text.
        transparent, set_transparent: bool => Dirty::PAINT;
        /// `Layout`: vertical placement of the caption.
        layout, set_layout: TextLayout => Dirty::PAINT;
    }
}

crate::impl_component!(StaticText, class = "StaticText", control = ctl);

impl Component for StaticText {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.focus_control == Some(component) {
            self.focus_control = None;
        }
    }
}

impl Control for StaticText {
    fn data_value(&self) -> Option<String> {
        Some(self.caption().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_caption(value);
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        if !self.transparent {
            c.fill_rect(r, info.color);
        }
        match self.border_style {
            StaticBorderStyle::None => {}
            StaticBorderStyle::Single => {
                crate::visuals::ml::frame_or(c, r, Color::System(SystemColor::BtnShadow))
            }
            StaticBorderStyle::Sunken => c.frame_3d(r, false, 1),
        }
        let text = if self.show_accel_char {
            self.ctl.text().replace('&', "")
        } else {
            self.ctl.text().to_string()
        };
        let color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        c.text_rect(
            r.inflate(-2, 0),
            &text,
            &info.font,
            color,
            self.alignment,
            // (On a character grid the text sits on the middle row of its box, as a button caption does.)
            match self.layout {
                TextLayout::Top if c.whole_cells() => TextLayout::Center,
                l => l,
            },
        );
    }
}

crate::published! {
    impl StaticText {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Alignment: Ident (alignment, set_alignment);
        BorderStyle: Ident (border_style, set_border_style);
        FocusControl: Ref (focus_control, set_focus_control);
        ShowAccelChar: Bool (show_accel_char, set_show_accel_char);
        Transparent: Bool (transparent, set_transparent);
        Layout: Ident (layout, set_layout);
    }
}
