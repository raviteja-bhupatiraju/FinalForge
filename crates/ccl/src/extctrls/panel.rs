//! `Panel` and `GroupBox`.

use super::*;

// ---------------------------------------------------------------------------
// Panel
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `VerticalAlignment` of a caption (`TVerticalAlignment`).
    #[derive(Default)]
    pub enum VerticalAlignment {
        Top => "taAlignTop",
        Bottom => "taAlignBottom",
        #[default]
        Center => "taVerticalCenter",
    }
}

/// `Panel`.
#[derive(Debug)]
pub struct Panel {
    pub ctl: ControlBase,
    pub(crate) bevel_inner: BevelKind,
    pub bevel_outer: BevelKind,
    pub(crate) bevel_width: i32,
    pub border_width: i32,
    pub alignment: Alignment,
    pub(crate) vertical_alignment: VerticalAlignment,
    pub(crate) show_caption: bool,
    pub(crate) word_wrap: bool,
    /// `BevelColor`: the bevels in one color instead of light and shadow
    /// (`clDefault`: the usual 3-D look).
    pub(crate) bevel_color: Color,
    /// `OnPaint`: draws over the panel after its own painting.
    pub on_paint: crate::ownerdraw::PaintEvent<crate::ownerdraw::PaintArgs>,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            ctl: ControlBase::with_size(170, 50),
            bevel_inner: BevelKind::None,
            bevel_outer: BevelKind::Raised,
            bevel_width: 1,
            border_width: 0,
            alignment: Alignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            show_caption: true,
            word_wrap: false,
            bevel_color: Color::DEFAULT,
            on_paint: crate::ownerdraw::PaintEvent::new(),
        }
    }
}

impl Panel {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `BevelInner`: the inner bevel.
        bevel_inner, set_bevel_inner: BevelKind => Dirty::PAINT | Dirty::LAYOUT;
        /// `BevelOuter`: the outer bevel.
        bevel_outer, set_bevel_outer: BevelKind => Dirty::PAINT | Dirty::LAYOUT;
        /// `BevelWidth`: the thickness of each bevel.
        bevel_width, set_bevel_width: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `BorderWidth`: the space between the bevels.
        border_width, set_border_width: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `Alignment`: horizontal placement of the caption.
        alignment, set_alignment: Alignment => Dirty::PAINT;
        /// `VerticalAlignment`: vertical placement of the caption.
        vertical_alignment, set_vertical_alignment: VerticalAlignment => Dirty::PAINT;
        /// `ShowCaption`: false hides the caption.
        show_caption, set_show_caption: bool => Dirty::PAINT;
        /// `WordWrap`: wrap the caption at the width of the panel.
        word_wrap, set_word_wrap: bool => Dirty::PAINT;
        /// `BevelColor`: one color for the bevels (`clDefault`: 3-D).
        bevel_color, set_bevel_color: Color => Dirty::PAINT;
    }
    fn bevel_total(&self) -> i32 {
        let mut t = self.border_width;
        if self.bevel_outer != BevelKind::None {
            t += self.bevel_width;
        }
        if self.bevel_inner != BevelKind::None {
            t += self.bevel_width;
        }
        t
    }
}

crate::impl_component!(Panel, class = "Panel", control = ctl);

impl Component for Panel {}

impl Control for Panel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn client_insets(&self) -> Rect {
        let t = self.bevel_total() + i32::from(self.ctl.border_style() == BorderStyle::Single);
        Rect::new(t, t, t, t)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let mut r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        if material {
            // Material: a bordered or beveled panel is an outlined card with rounded corners; the bevels are not drawn.
            let boxed = self.ctl.border_style() == BorderStyle::Single
                || [self.bevel_outer, self.bevel_inner]
                    .iter()
                    .any(|k| matches!(k, BevelKind::Raised | BevelKind::Lowered));
            if boxed {
                crate::visuals::ml::ring_rr(c, r, 12, 1, crate::visuals::ml::outline_variant());
                r = r.inflate(-1, -1);
            }
        } else if self.ctl.border_style() == BorderStyle::Single {
            c.frame_rect(r, Color::System(SystemColor::BtnShadow));
            r = r.inflate(-1, -1);
        }
        for kind in [self.bevel_outer, self.bevel_inner] {
            if material && matches!(kind, BevelKind::Raised | BevelKind::Lowered) {
                continue;
            }
            let raised = match kind {
                BevelKind::None => None,
                BevelKind::Raised => Some(true),
                BevelKind::Lowered => Some(false),
                BevelKind::Space => {
                    r = r.inflate(-self.bevel_width, -self.bevel_width);
                    None
                }
            };
            if let Some(raised) = raised {
                if self.bevel_color == Color::DEFAULT {
                    c.frame_3d(r, raised, self.bevel_width);
                } else {
                    for i in 0..self.bevel_width.max(1) {
                        c.frame_rect(r.inflate(-i, -i), self.bevel_color);
                    }
                }
                r = r.inflate(-self.bevel_width, -self.bevel_width);
            }
            r = r.inflate(-self.border_width, -self.border_width);
        }
        if self.show_caption && !self.ctl.text().is_empty() {
            let color = if info.enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            };
            let layout = match self.vertical_alignment {
                VerticalAlignment::Top => TextLayout::Top,
                VerticalAlignment::Bottom => TextLayout::Bottom,
                VerticalAlignment::Center => TextLayout::Center,
            };
            if self.word_wrap {
                let lines = crate::stdctrls::wrap_text(self.ctl.text(), r.width(), c, &info.font);
                let lh = c.text_height(&info.font);
                let total = lh * lines.len() as i32;
                let mut y = match layout {
                    TextLayout::Top => r.top,
                    TextLayout::Bottom => r.bottom - total,
                    TextLayout::Center => r.top + (r.height() - total) / 2,
                };
                for l in lines {
                    c.text_rect(
                        Rect::new(r.left, y, r.right, y + lh),
                        &l,
                        &info.font,
                        color,
                        self.alignment,
                        TextLayout::Top,
                    );
                    y += lh;
                }
            } else {
                c.text_rect(
                    r,
                    self.ctl.text(),
                    &info.font,
                    color,
                    self.alignment,
                    layout,
                );
            }
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
        let mut a = crate::ownerdraw::PaintArgs::new(info);
        self.on_paint.fire(app, self, c, &mut a);
    }
}

crate::published! {
    impl Panel {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        BevelInner: Ident (bevel_inner, set_bevel_inner);
        BevelOuter: Ident (bevel_outer, set_bevel_outer);
        BevelWidth: Int (bevel_width, set_bevel_width);
        BorderWidth: Int (border_width, set_border_width);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        Alignment: Ident (alignment, set_alignment);
        VerticalAlignment: Ident (vertical_alignment, set_vertical_alignment);
        ShowCaption: Bool (show_caption, set_show_caption);
        WordWrap: Bool (word_wrap, set_word_wrap);
        BevelColor: Color (bevel_color, set_bevel_color);
        OnPaint: Event (on_paint);
    }
}

// ---------------------------------------------------------------------------
// GroupBox
// ---------------------------------------------------------------------------

/// `GroupBox`: a frame with a caption; children sit below the caption.
#[derive(Debug)]
pub struct GroupBox {
    pub(crate) ctl: ControlBase,
    pub(crate) caption_height: i32,
}

impl Default for GroupBox {
    fn default() -> Self {
        GroupBox {
            ctl: ControlBase::with_size(185, 105),
            caption_height: 16,
        }
    }
}

impl GroupBox {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    /// The height of the caption strip above the children (16 by default): a program with a
    /// larger font makes it taller so that the caption is not drawn over the first row.
    pub fn caption_height(&self) -> i32 {
        self.caption_height
    }
    pub fn set_caption_height(&mut self, h: i32) {
        let h = h.clamp(8, 200);
        if h != self.caption_height {
            self.caption_height = h;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
        }
    }
}

crate::impl_component!(GroupBox, class = "GroupBox", control = ctl);

impl Component for GroupBox {}

impl Control for GroupBox {
    fn native_kind(&self) -> NativeKind {
        NativeKind::GroupBox
    }
    fn clips_children_to_client(&self) -> bool {
        self.ctl.grid_cell.get().is_some()
            && self.ctl.bounds.height() >= 3 * self.ctl.grid_cell.get().map_or(24, |c| c.cy)
    }
    fn client_insets(&self) -> Rect {
        // On a character grid the frame is a cell thick on every side, so that what is inside never touches it.
        if let Some(c) = self.ctl.grid_cell.get()
            && self.ctl.bounds.height() >= 3 * c.cy
        {
            return Rect::new(c.cx, c.cy, c.cx, c.cy);
        }
        Rect::new(2, self.caption_height + 2, 2, 2)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        self.ctl
            .grid_cell
            .set(c.character_cell().filter(|_| c.whole_cells()));
        let frame = Rect::new(0, self.caption_height / 2, r.right, r.bottom);
        if crate::visuals::ml::on() && c.character_cell().is_none() {
            // Material: an outlined card, its label on the outline in the primary color.
            crate::visuals::ml::group_card(
                c,
                r.right,
                r.bottom,
                self.caption_height,
                self.ctl.text(),
                info.enabled,
                info.color,
            );
            return;
        }
        c.frame_rect(frame, Color::System(SystemColor::BtnShadow));
        if !self.ctl.text().is_empty() {
            let text = format!(" {} ", self.ctl.text());
            let w = c.text_width(&text, &info.font);
            let tr = Rect::new(8, 0, 8 + w, self.caption_height);
            c.fill_rect(tr, info.color);
            let color = if info.enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            };
            c.text_rect(
                tr,
                &text,
                &info.font,
                color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
    }
}

crate::published! {
    impl GroupBox {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
    }
}
