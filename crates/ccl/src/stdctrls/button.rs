//! `Button`, and finding a form's default and cancel buttons.

use super::*;

// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `TButtonStyle`: a push button, a command link or a split button.
    pub enum ButtonStyle {
        PushButton => "bsPushButton",
        CommandLink => "bsCommandLink",
        SplitButton => "bsSplitButton",
    }
}

crate::ccl_enum! {
    /// `TImageAlignment`: where a button's image sits.
    pub enum ImageAlignment {
        Left => "iaLeft",
        Right => "iaRight",
        Top => "iaTop",
        Bottom => "iaBottom",
        Center => "iaCenter",
    }
}

/// `TImageMargins`: space around a button's image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageMargins {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

crate::published! {
    impl ImageMargins {
        Left: Int (left);
        Top: Int (top);
        Right: Int (right);
        Bottom: Int (bottom);
    }
}

/// The width of a split button's arrow part.
const SPLIT_WIDTH: i32 = 16;

/// `Button`.  Native on Win32/GTK; with an image (`Images` +
/// `ImageIndex`), a split or command-link `Style`, it is drawn by CCL.
#[derive(Debug)]
pub struct Button {
    pub ctl: ControlBase,
    pub default: bool,
    pub cancel: bool,
    pub modal_result: ModalResult,
    pub(crate) word_wrap: bool,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) hot_image_index: i32,
    pub(crate) pressed_image_index: i32,
    pub(crate) disabled_image_index: i32,
    pub(crate) selected_image_index: i32,
    pub(crate) image_alignment: ImageAlignment,
    pub(crate) image_margins: ImageMargins,
    pub(crate) style: ButtonStyle,
    pub(crate) drop_down_menu: Option<ComponentId>,
    pub(crate) command_link_hint: String,
    /// `IconName`: a bundled icon (feature `icons`) when there is no
    /// `Images` picture.
    pub(crate) icon: crate::picture::IconRef,
    pressed: bool,
    /// The press began on the arrow part of a split button.
    arrow_pressed: bool,
    /// The hover color fading in and out (custom drawn styles).
    hover: crate::visuals::HoverFade,
    /// `OnDropDownClick`: the arrow part of a split button was clicked
    /// (before `DropDownMenu` shows).
    pub on_drop_down_click: Event<()>,
}

impl Default for Button {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(75, 25);
        ctl.tab_stop = true;
        Button {
            ctl,
            default: false,
            cancel: false,
            modal_result: ModalResult::None,
            word_wrap: false,
            images: None,
            image_index: -1,
            hot_image_index: -1,
            pressed_image_index: -1,
            disabled_image_index: -1,
            selected_image_index: -1,
            image_alignment: ImageAlignment::Left,
            image_margins: ImageMargins::default(),
            style: ButtonStyle::PushButton,
            drop_down_menu: None,
            command_link_hint: String::new(),
            icon: crate::picture::IconRef::default(),
            pressed: false,
            arrow_pressed: false,
            hover: crate::visuals::HoverFade::new(),
            on_drop_down_click: Event::new(),
        }
    }
}

impl Button {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Default`: Enter on the form clicks this button.
        default, set_default: bool => Dirty::PAINT | Dirty::CONTENT;
        /// `Cancel`: Escape on the form clicks this button.
        cancel, set_cancel: bool;
        /// `ModalResult`: closes a modal form with this result when clicked.
        modal_result, set_modal_result: ModalResult;
        /// `WordWrap`: the caption wraps onto several lines.
        word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::RECREATE;
        /// `Images`: the image list the button's images come from.
        images, set_images: Option<ComponentId> => Dirty::PAINT | Dirty::RECREATE;
        /// `ImageIndex`: the image in `Images`; -1 for none.
        image_index, set_image_index: i32 => Dirty::PAINT | Dirty::RECREATE;
        /// `HotImageIndex`: the image while the mouse is over the button.
        hot_image_index, set_hot_image_index: i32 => Dirty::PAINT;
        /// `PressedImageIndex`: the image while the button is pressed.
        pressed_image_index, set_pressed_image_index: i32 => Dirty::PAINT;
        /// `DisabledImageIndex`: the image of a disabled button (-1: grayed `ImageIndex`).
        disabled_image_index, set_disabled_image_index: i32 => Dirty::PAINT;
        /// `SelectedImageIndex`: the image while the button has the focus.
        selected_image_index, set_selected_image_index: i32 => Dirty::PAINT;
        /// `ImageAlignment`: where the image sits.
        image_alignment, set_image_alignment: ImageAlignment => Dirty::PAINT;
        /// `ImageMargins`: space around the image.
        image_margins, set_image_margins: ImageMargins => Dirty::PAINT;
        /// `Style`: push button, command link or split button.
        style, set_style: ButtonStyle => Dirty::PAINT | Dirty::RECREATE;
        /// `DropDownMenu`: the popup menu of a split button's arrow.
        drop_down_menu, set_drop_down_menu: Option<ComponentId>;
        /// `CommandLinkHint`: the note under a command link's caption.
        command_link_hint, set_command_link_hint: String => Dirty::PAINT;
    }
    /// Drawn by CCL rather than as a native push button: it has an image or
    /// a style the native button does not draw everywhere.
    pub fn is_custom_drawn(&self) -> bool {
        (self.images.is_some() && self.image_index >= 0)
            || self.icon.image().is_some()
            || self.style != ButtonStyle::PushButton
    }
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`; `''`: none).
    pub fn set_icon_name(&mut self, v: &str) {
        if v != self.icon.spec() {
            self.icon.set(v, crate::picture::IconRef::SIZE);
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::RECREATE);
        }
    }
    /// The arrow part of a split button (client coordinates).
    pub fn arrow_rect(&self) -> Option<Rect> {
        (self.style == ButtonStyle::SplitButton).then(|| {
            Rect::new(
                self.ctl.width() - SPLIT_WIDTH,
                0,
                self.ctl.width(),
                self.ctl.height(),
            )
        })
    }
    /// The image index for the button's current state.
    fn state_image(&self, enabled: bool, focused: bool) -> (i32, bool) {
        let pick = |i: i32| if i >= 0 { Some(i) } else { None };
        if !enabled {
            return match pick(self.disabled_image_index) {
                Some(i) => (i, true),
                None => (self.image_index, false),
            };
        }
        let i = if self.pressed && self.ctl.mouse_over {
            pick(self.pressed_image_index)
        } else if self.ctl.mouse_over {
            pick(self.hot_image_index)
        } else if focused {
            pick(self.selected_image_index)
        } else {
            None
        };
        (i.unwrap_or(self.image_index), true)
    }
    /// Pops up `DropDownMenu` under the button (`OnDropDownClick` first).
    pub fn drop_down(&mut self, app: &mut App) {
        crate::fire!(self.on_drop_down_click, app, self, &mut ());
        let Some(menu) = self.drop_down_menu.filter(|m| app.exists(*m)) else {
            return;
        };
        // `self` may be taken out of the registry: go through the parent.
        let Some(parent) = self.ctl.parent() else {
            return;
        };
        let Some(form) = app.nearest_form(parent) else {
            return;
        };
        let b = self.ctl.bounds();
        let at = app.client_to_form(parent, Point::new(b.left, b.bottom));
        let me = self.ctl.base.id();
        app.popup(menu, form, at, Some(me));
    }
}

crate::impl_component!(Button, class = "Button", control = ctl);

impl Component for Button {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.images == Some(component) {
                self.images = None;
            }
            if self.drop_down_menu == Some(component) {
                self.drop_down_menu = None;
            }
        }
    }
}

impl Control for Button {
    fn native_kind(&self) -> NativeKind {
        if self.is_custom_drawn() {
            NativeKind::Custom
        } else {
            NativeKind::Button
        }
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let e = m.text_extent(self.ctl.text(), self.ctl.font());
        let extra = if self.style == ButtonStyle::SplitButton {
            SPLIT_WIDTH
        } else {
            0
        };
        if self.style == ButtonStyle::CommandLink {
            let h = m.text_extent(&self.command_link_hint, self.ctl.font());
            return Some(Size::new(e.cx.max(h.cx) + 40, e.cy + h.cy + 16));
        }
        Some(Size::new(e.cx + 16 + extra, e.cy + 8))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left {
            self.pressed = true;
            self.arrow_pressed = self
                .arrow_rect()
                .is_some_and(|r| r.contains(Point::new(args.x, args.y)));
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        if self.pressed {
            self.pressed = false;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        if self.is_custom_drawn() {
            crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        }
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        if self.is_custom_drawn() {
            crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        }
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn click(&mut self, app: &mut App) {
        if std::mem::take(&mut self.arrow_pressed) {
            self.drop_down(app);
            return;
        }
        if self.modal_result != ModalResult::None {
            // `self` is taken out of the registry while it handles the click,
            // so start the search from the parent.
            if let Some(form) = self.ctl.parent().and_then(|p| app.nearest_form(p))
                && let Some(f) = app.form_mut(form)
            {
                f.form_mut().set_modal_result(self.modal_result);
            }
        }
        if let Some(action) = self.ctl.action
            && !self.ctl.on_click.is_assigned()
        {
            app.execute_action(action);
            return;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        } else if args.key == Some(VirtualKey::DOWN)
            && args.shift.contains(ShiftKey::Alt)
            && self.style == ButtonStyle::SplitButton
        {
            // Alt+Down opens a split button's menu, as in Windows.
            args.key = None;
            self.drop_down(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_face(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let il = self
            .images
            .and_then(|i| app.get::<crate::imglist::ImageList>(i));
        self.paint_face(il, c, info);
    }
}

impl Button {
    fn paint_face(
        &self,
        il: Option<&crate::imglist::ImageList>,
        c: &mut dyn Canvas,
        info: &PaintInfo,
    ) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let coarse = c.character_cell().is_some();
        let color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if (!self.is_custom_drawn() && !crate::visuals::ml::on()) || coarse {
            // The classic face (character canvases draw every style so).
            c.fill_rect(r, Color::BTN_FACE);
            bevel(c, r, true);
            if info.focused || self.default {
                c.frame_rect(r.inflate(-1, -1), Color::BTN_TEXT);
            }
            // The accelerator's `&` is not drawn (`&&` is a literal one).
            let caption = if coarse {
                let (index, _) = self.state_image(info.enabled, info.focused);
                let sym = il
                    .and_then(|il| il.cell_glyph(index))
                    .or_else(|| crate::comctrls::cell_icons::glyph(self.icon.spec()));
                crate::comctrls::cell_icons::captioned(sym, self.ctl.text())
            } else {
                crate::menus::split_accel(self.ctl.text()).0
            };
            let text = if self.style == ButtonStyle::SplitButton {
                format!("{caption} v")
            } else {
                caption
            };
            if self.word_wrap && !coarse {
                draw_wrapped(c, r.inflate(-4, -2), &text, info, color);
            } else if coarse {
                // The accelerator's `&` is not shown; its letter is underlined.
                let size = c.text_extent(&crate::menus::split_accel(&text).0, &info.font);
                let p = Point::new(
                    r.left + (r.width() - size.cx) / 2,
                    r.top + (r.height() - size.cy) / 2,
                );
                crate::buttons::text_out_accel(c, p, &text, &info.font, color);
            } else {
                c.text_rect(
                    r,
                    &text,
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            return;
        }
        c.fill_rect(r, info.color);
        let hot = self.ctl.mouse_over && info.enabled;
        let down = self.pressed && hot;
        let flat = self.style == ButtonStyle::CommandLink;
        crate::buttons::draw_button_face(
            c,
            r,
            crate::buttons::FaceState {
                down: down && !self.arrow_pressed,
                focused: self.default,
                enabled: info.enabled,
                flat,
                hot_level: crate::buttons::hot_level(self.hover.level(0)),
                ..Default::default()
            },
        );
        let color = crate::buttons::face_text_color(info.enabled);
        crate::visuals::focus_ring(c, info, r, crate::visuals::chrome_radius());
        let mut content = r.inflate(-4, -2);
        if let Some(ar) = self.arrow_rect() {
            if down && self.arrow_pressed {
                crate::buttons::draw_button_face(
                    c,
                    ar,
                    crate::buttons::FaceState {
                        hot,
                        down: true,
                        enabled: info.enabled,
                        ..Default::default()
                    },
                );
            }
            c.line(
                Point::new(ar.left, ar.top + 4),
                Point::new(ar.left, ar.bottom - 4),
                crate::graphics::themed_color(
                    Color::Rgb(173, 173, 173),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.3,
                ),
                PenStyle::Solid,
            );
            let (ax, ay) = (i32::midpoint(ar.left, ar.right), ar.height() / 2 - 1);
            for i in 0..3 {
                c.line(
                    Point::new(ax - 2 + i, ay + i),
                    Point::new(ax + 3 - i, ay + i),
                    color,
                    PenStyle::Solid,
                );
            }
            content.right = ar.left - 2;
        }
        let (index, enabled_look) = self.state_image(info.enabled, info.focused);
        let image = il
            .and_then(|il| il.get(index))
            .or_else(|| self.icon.image());
        let off = i32::from(down && !self.arrow_pressed);
        if self.style == ButtonStyle::CommandLink {
            // Image (or a green arrow) at the left; caption, then the note.
            let gx = content.left + 4 + self.image_margins.left;
            let mut tx = gx + 20;
            match image {
                Some(img) => {
                    let p = Point::new(gx + off, content.top + 6 + self.image_margins.top + off);
                    draw_state_image(c, p, img, enabled_look && info.enabled);
                    tx = gx + img.width + 6 + self.image_margins.right;
                }
                None => {
                    let ac = if info.enabled {
                        crate::graphics::themed_color(
                            Color::Rgb(0, 120, 60),
                            Color::Rgb(108, 203, 95),
                            Color::Rgb(108, 203, 95),
                            0.0,
                        )
                    } else {
                        Color::GRAY_TEXT
                    };
                    let (ax, ay) = (gx + off, content.top + 12 + off);
                    c.line(
                        Point::new(ax, ay),
                        Point::new(ax + 12, ay),
                        ac,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(ax, ay + 1),
                        Point::new(ax + 12, ay + 1),
                        ac,
                        PenStyle::Solid,
                    );
                    for i in 0..5 {
                        c.line(
                            Point::new(ax + 8 + i, ay - 4 + i),
                            Point::new(ax + 8 + i, ay + 6 - i),
                            ac,
                            PenStyle::Solid,
                        );
                    }
                }
            }
            let mut big = info.font.clone();
            big.size = if big.size > 0 { big.size + 3 } else { 12 };
            let th = c.text_height(&big);
            let caption_color = if info.enabled {
                crate::graphics::themed_color(
                    Color::Rgb(0, 51, 153),
                    Color::System(SystemColor::HotLight),
                    Color::WINDOW_TEXT,
                    0.0,
                )
            } else {
                Color::GRAY_TEXT
            };
            c.text_out(
                Point::new(tx + off, content.top + 4 + off),
                self.ctl.text(),
                &big,
                caption_color,
            );
            if !self.command_link_hint.is_empty() {
                let mut y = content.top + 6 + th + off;
                for line in wrap_text(
                    &self.command_link_hint,
                    (content.right - tx).max(1),
                    c,
                    &info.font,
                ) {
                    c.text_out(Point::new(tx + off, y), &line, &info.font, color);
                    y += c.text_height(&info.font);
                }
            }
            return;
        }
        let m = self.image_margins;
        let gs = image.map_or(Size::default(), |i| i.size());
        let mut text_r = content.offset(off, off);
        if let Some(img) = image {
            let (gx, gy) = match self.image_alignment {
                ImageAlignment::Left => (
                    content.left + m.left,
                    i32::midpoint(content.top, content.bottom) - gs.cy / 2 + m.top - m.bottom,
                ),
                ImageAlignment::Right => (
                    content.right - m.right - gs.cx,
                    i32::midpoint(content.top, content.bottom) - gs.cy / 2 + m.top - m.bottom,
                ),
                ImageAlignment::Top => (
                    i32::midpoint(content.left, content.right) - gs.cx / 2 + m.left - m.right,
                    content.top + m.top,
                ),
                ImageAlignment::Bottom => (
                    i32::midpoint(content.left, content.right) - gs.cx / 2 + m.left - m.right,
                    content.bottom - m.bottom - gs.cy,
                ),
                ImageAlignment::Center => (
                    i32::midpoint(content.left, content.right) - gs.cx / 2 + m.left - m.right,
                    i32::midpoint(content.top, content.bottom) - gs.cy / 2 + m.top - m.bottom,
                ),
            };
            draw_state_image(
                c,
                Point::new(gx + off, gy + off),
                img,
                enabled_look && info.enabled,
            );
            match self.image_alignment {
                ImageAlignment::Left => text_r.left = gx + gs.cx + m.right + off,
                ImageAlignment::Right => text_r.right = gx - m.left + off,
                ImageAlignment::Top => text_r.top = gy + gs.cy + m.bottom + off,
                ImageAlignment::Bottom => text_r.bottom = gy - m.top + off,
                ImageAlignment::Center => {}
            }
        }
        let text = self.ctl.text().replace('&', "");
        if self.word_wrap {
            draw_wrapped(c, text_r, &text, info, color);
        } else {
            c.text_rect(
                text_r,
                &text,
                &info.font,
                color,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

/// An image, grayed unless `enabled`.
fn draw_state_image(c: &mut dyn Canvas, p: Point, img: &crate::graphics::Image, enabled: bool) {
    if enabled {
        c.draw_image(p, img)
    } else {
        c.draw_image(p, &img.grayed())
    }
}

/// `text` word-wrapped and centered in `r`.
fn draw_wrapped(c: &mut dyn Canvas, r: Rect, text: &str, info: &PaintInfo, color: Color) {
    let lines = wrap_text(text, r.width().max(1), c, &info.font);
    let lh = c.text_height(&info.font);
    let mut y = i32::midpoint(r.top, r.bottom) - lh * lines.len() as i32 / 2;
    for line in lines {
        c.text_rect(
            Rect::new(r.left, y, r.right, y + lh),
            &line,
            &info.font,
            color,
            Alignment::Center,
            TextLayout::Top,
        );
        y += lh;
    }
}

crate::published! {
    impl Button {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Default: Bool (default, set_default);
        Cancel: Bool (cancel, set_cancel);
        ModalResult: Ident (modal_result, set_modal_result);
        WordWrap: Bool (word_wrap, set_word_wrap);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        HotImageIndex: Int (hot_image_index, set_hot_image_index);
        PressedImageIndex: Int (pressed_image_index, set_pressed_image_index);
        DisabledImageIndex: Int (disabled_image_index, set_disabled_image_index);
        SelectedImageIndex: Int (selected_image_index, set_selected_image_index);
        IconName: Str { get(s) s.icon_name().to_string(); set(s, v) s.set_icon_name(&v); }
        ImageAlignment: Ident (image_alignment, set_image_alignment);
        ImageMargins: Object (image_margins);
        Style: Ident (style, set_style);
        DropDownMenu: Ref (drop_down_menu, set_drop_down_menu);
        CommandLinkHint: Str (command_link_hint, set_command_link_hint);
        OnDropDownClick: Event (on_drop_down_click);
    }
}

/// The first showing, enabled control on `form` whose published Boolean
/// property `prop` (`Default` / `Cancel`) is true: any button class, as in
/// the VCL.
fn find_flagged_button(app: &App, form: ComponentId, prop: &str) -> Option<ComponentId> {
    app.descendants(form).into_iter().find(|id| {
        // Showing and enabled up the parent chain: not on a hidden panel
        // or an inactive tab sheet.
        app.control(*id).is_some()
            && app.is_showing(*id)
            && app.is_enabled(*id)
            && app.get_dyn(*id).and_then(|c| c.get_prop(prop))
                == Some(crate::reflect::Value::Bool(true))
    })
}

/// The visible, enabled button with `Default = True` on `form`.
pub fn find_default_button(app: &App, form: ComponentId) -> Option<ComponentId> {
    find_flagged_button(app, form, "Default")
}

/// The visible, enabled button with `Cancel = True` on `form`.
pub fn find_cancel_button(app: &App, form: ComponentId) -> Option<ComponentId> {
    find_flagged_button(app, form, "Cancel")
}

/// On a character grid a dialog's Enter and Escape need no flagged button: the button that answers `result` stands
/// in (a form that only says what its buttons return).
pub fn find_answering_button(
    app: &App,
    form: ComponentId,
    result: crate::types::ModalResult,
) -> Option<ComponentId> {
    app.descendants(form).into_iter().find(|id| {
        app.get::<Button>(*id)
            .is_some_and(|b| b.modal_result == result)
            && app.is_showing(*id)
            && app.is_enabled(*id)
    })
}
