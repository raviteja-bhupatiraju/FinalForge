//! `ToolBar` and `ToolButton`.

use super::*;

// ---------------------------------------------------------------------------
// ToolBar / ToolButton
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum ToolButtonStyle {
        Button => "tbsButton",
        Check => "tbsCheck",
        DropDown => "tbsDropDown",
        Separator => "tbsSeparator",
        Divider => "tbsDivider",
        /// The whole button drops its menu down (no separate arrow part).
        ButtonDrop => "tbsButtonDrop",
    }
}

/// The width of a drop-down button's arrow part.
const ARROW_PART: i32 = 12;
/// What the chevron menu calls a button: its caption, else the start of its hint (`Color theme: Light. Click...`,
/// `Open... (Ctrl+O)`).
fn menu_caption(caption: &str, hint: &str) -> String {
    if !caption.is_empty() {
        return caption.to_string();
    }
    let end = hint.find([':', '(', '.']).unwrap_or(hint.len());
    let short = hint[..end].trim_end();
    if short.is_empty() { hint } else { short }.to_string()
}

/// The width of the overflow chevron.
const CHEVRON: i32 = 14;

/// `ToolBar`: lays out its [`ToolButton`]s (and any other child control)
/// left to right, wrapping when `wrapable`.
#[derive(Debug)]
pub struct ToolBar {
    pub ctl: ControlBase,
    pub images: Option<ComponentId>,
    pub button_width: i32,
    pub button_height: i32,
    pub(crate) flat: bool,
    pub(crate) show_captions: bool,
    /// Captions to the right of the image instead of below.
    pub(crate) list: bool,
    pub(crate) wrapable: bool,
    pub(crate) indent: i32,
    pub(crate) hot_images: Option<ComponentId>,
    pub(crate) disabled_images: Option<ComponentId>,
    /// A property changed: re-arrange the buttons on the next idle cycle.
    pending: bool,
    /// The children that did not fit (a non-wrapping bar): shown from the
    /// chevron at the right end.
    hidden: Vec<ComponentId>,
    chevron_down: bool,
    /// The menu the chevron shows (made on demand).
    chevron_menu: Option<ComponentId>,
}

impl Default for ToolBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 26);
        ctl.align = Align::Top;
        ToolBar {
            ctl,
            images: None,
            button_width: 23,
            button_height: 22,
            flat: true,
            show_captions: false,
            list: false,
            wrapable: true,
            indent: 2,
            hot_images: None,
            disabled_images: None,
            pending: false,
            hidden: Vec::new(),
            chevron_down: false,
            chevron_menu: None,
        }
    }
}

/// Setters of [`ToolBar`] properties the buttons are laid out or drawn with:
/// the buttons are re-arranged and repainted on the next idle cycle.
macro_rules! toolbar_property {
    ($($(#[$m:meta])* $field:ident, $setter:ident: $t:ty;)*) => {
        $(
            $(#[$m])*
            pub fn $field(&self) -> $t {
                self.$field
            }
            $(#[$m])*
            pub fn $setter(&mut self, v: $t) {
                if v != self.$field {
                    self.$field = v;
                    self.pending = true;
                    self.ctl.mark_dirty(Dirty::PAINT);
                }
            }
        )*
    };
}

impl ToolBar {
    toolbar_property! {
        /// `Images`: the image list the buttons draw their `ImageIndex` from.
        images, set_images: Option<ComponentId>;
        /// `ButtonWidth`: the width of a button without caption, in pixels.
        button_width, set_button_width: i32;
        /// `ButtonHeight`: the height of the buttons, in pixels.
        button_height, set_button_height: i32;
        /// `Flat`: buttons show a frame only while hot or down.
        flat, set_flat: bool;
        /// `ShowCaptions`: buttons show their caption next to or below the image.
        show_captions, set_show_captions: bool;
        /// `List`: captions to the right of the image instead of below.
        list, set_list: bool;
        /// `Wrapable`: buttons that do not fit wrap to a new row.
        wrapable, set_wrapable: bool;
        /// `Indent`: the space left of the first button, in pixels.
        indent, set_indent: i32;
        /// `HotImages`: the images of the button under the mouse.
        hot_images, set_hot_images: Option<ComponentId>;
        /// `DisabledImages`: the images of disabled buttons (else grayed `Images`).
        disabled_images, set_disabled_images: Option<ComponentId>;
    }
    /// The buttons that did not fit and are reached through the chevron.
    pub fn hidden_buttons(&self) -> &[ComponentId] {
        &self.hidden
    }
    /// The chevron's rectangle, when buttons are hidden.
    pub fn chevron_rect(&self) -> Option<Rect> {
        (!self.hidden.is_empty()).then(|| {
            Rect::new(
                self.client_width() - CHEVRON,
                0,
                self.client_width(),
                self.ctl.height(),
            )
        })
    }
    /// Shows the hidden buttons as a menu under the chevron.
    pub fn show_chevron_menu(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        let menu = match self.chevron_menu.filter(|m| app.exists(*m)) {
            Some(m) => {
                for item in app
                    .get::<crate::menus::PopupMenu>(m)
                    .map(|pm| pm.items().to_vec())
                    .unwrap_or_default()
                {
                    app.destroy(item);
                }
                m
            }
            None => app.create::<crate::menus::PopupMenu>(Some(me)).id(),
        };
        self.chevron_menu = Some(menu);
        for b in self.hidden.clone() {
            let (caption, enabled) = match app.get::<ToolButton>(b) {
                Some(tb)
                    if matches!(
                        tb.style,
                        ToolButtonStyle::Separator | ToolButtonStyle::Divider
                    ) =>
                {
                    ("-".to_string(), true)
                }
                Some(tb) => (
                    menu_caption(tb.ctl.caption(), tb.ctl.hint()),
                    tb.ctl.enabled(),
                ),
                None => match app.control(b) {
                    Some(c) => (
                        menu_caption(c.ctl().caption(), c.ctl().hint()),
                        c.ctl().enabled(),
                    ),
                    None => continue,
                },
            };
            if caption.is_empty() {
                continue;
            }
            let item = app.create_menu_item(Some(me), menu, &caption);
            app[item].set_enabled(enabled);
            app[item].on_click.set(move |app, _, _| app.click(b));
        }
        let Some(parent) = self.ctl.parent() else {
            return;
        };
        let Some(form) = app.nearest_form(parent) else {
            return;
        };
        let b = self.ctl.bounds();
        let at = app.client_to_form(
            parent,
            Point::new(b.left + self.client_width() - CHEVRON, b.bottom),
        );
        app.popup(menu, form, at, Some(me));
    }
    /// Re-arranges (and repaints) the buttons on the next idle cycle.
    pub(crate) fn request_arrange(&mut self) {
        self.pending = true;
        self.ctl.invalidate();
    }
    /// The button height in effect: Material tool buttons are 48 dp high on touch, 40 otherwise.
    fn bh(&self) -> i32 {
        if crate::visuals::ml::on() {
            self.button_height.max(crate::visuals::ml::row_h())
        } else {
            self.button_height
        }
    }
    fn bw(&self) -> i32 {
        if crate::visuals::ml::on() {
            self.button_width.max(crate::visuals::ml::row_h())
        } else {
            self.button_width
        }
    }
    /// `tight`: on a character canvas, a symbol button takes two cells instead of three.
    fn button_size(&self, app: &App, child: ComponentId, tight: bool) -> Size {
        let m = app.metrics();
        let font = app.effective_font(child);
        let Some(b) = app.get::<ToolButton>(child) else {
            let w = app.control(child).map_or(0, |c| c.ctl().width());
            return Size::new(w, self.bh());
        };
        match b.style {
            ToolButtonStyle::Separator | ToolButtonStyle::Divider => {
                Size::new(m.character_cell().map_or(8, |c| c.cx), self.bh())
            }
            _ => {
                let mut w = self.bw();
                if let Some(cell) = m.character_cell() {
                    // A character canvas draws no image: the button is its label (the accelerator mark left out), a
                    // cell of room on each side, in whole cells.  (Pixel widths would overlap the labels.)
                    let reserve = if b.has_cell_icon() {
                        ""
                    } else {
                        &b.label_reserve
                    };
                    let room = if tight && b.has_cell_icon() { 1 } else { 2 };
                    w = m
                        .text_width(&b.cell_label(), &font)
                        .max(m.text_width(reserve, &font))
                        + room * cell.cx;
                } else if self.show_captions && !b.ctl.caption().is_empty() {
                    let tw = m.text_width(&b.ctl.caption().replace('&', ""), &font) + 8;
                    w = if self.list { w + tw } else { w.max(tw) };
                }
                if matches!(
                    b.style,
                    ToolButtonStyle::DropDown | ToolButtonStyle::ButtonDrop
                ) {
                    w += ARROW_PART;
                }
                Size::new(w, self.bh())
            }
        }
    }
    /// The width the buttons are arranged in: the client width, or for a
    /// bar aligned to the top or bottom, the width its parent's alignment
    /// gives it.  (A bar arranged before its parent laid it out, while a
    /// form is made before it shows, has its default width: its buttons
    /// would wrap, or hide, for nothing.)
    fn arrange_width(&self, app: &App) -> i32 {
        let parent = self.ctl.parent().and_then(|p| app.control(p));
        match parent {
            Some(p) if matches!(self.ctl.align(), Align::Top | Align::Bottom) => {
                let (bs, insets) = (self.ctl.border_spacing(), self.client_insets());
                let spacing = p.ctl().child_sizing().left_right_spacing;
                (p.client_rect().width()
                    - 2 * spacing
                    - bs.total_left()
                    - bs.total_right()
                    - insets.left
                    - insets.right)
                    .max(0)
            }
            _ => self.client_width(),
        }
    }
    /// The width that shows every visible button in one row (the indent included): on a character canvas the buttons
    /// are as wide as their labels, so a bar sized in pixels for icons would otherwise push some into the chevron.
    pub fn width_for_buttons(&self, app: &App) -> i32 {
        let children = self
            .ctl
            .children()
            .iter()
            .copied()
            .filter(|ch| app.control(*ch).is_some_and(|c| c.ctl().visible()));
        self.indent
            + children
                .map(|ch| self.button_size(app, ch, false).cx)
                .sum::<i32>()
    }
    /// Positions the child controls; returns the height needed.
    pub fn arrange(&mut self, app: &mut App) -> i32 {
        let cw = self.arrange_width(app);
        let (mut x, mut y) = (self.indent, 2);
        let mut row_h = self.bh();
        let mut wrap_next = false;
        self.hidden.clear();
        let children: Vec<ComponentId> = self
            .ctl
            .children()
            .iter()
            .copied()
            .filter(|ch| app.control(*ch).is_some_and(|c| c.ctl().visible()))
            .collect();
        // A bar that does not wrap shows a chevron for the buttons past its end.
        let total = |tight| -> i32 {
            children
                .iter()
                .map(|ch| self.button_size(app, *ch, tight).cx)
                .sum::<i32>()
        };
        let can_overflow = !self.wrapable && !self.ctl.base.is_designing();
        let tight = can_overflow && self.indent + total(false) > cw;
        let overflow = can_overflow && self.indent + total(tight) > cw;
        let limit = if overflow { cw - CHEVRON } else { i32::MAX };
        for ch in children {
            let s = self.button_size(app, ch, tight);
            if (self.wrapable && x > self.indent && x + s.cx > cw) || wrap_next {
                x = self.indent;
                y += row_h;
                row_h = self.bh();
            }
            wrap_next = app.get::<ToolButton>(ch).is_some_and(|b| b.wrap);
            let h = if app.get::<ToolButton>(ch).is_some() {
                s.cy
            } else {
                app.control(ch).map_or(s.cy, |c| c.ctl().height())
            };
            // Past the end of a non-wrapping bar: reached by the chevron,
            // and moved past the bar's end (its `Visible` is the program's).
            let fits = x + s.cx <= limit && self.hidden.is_empty();
            let b = if fits {
                Rect::bounds(x, y, s.cx, h)
            } else {
                Rect::bounds(cw.max(x), y, s.cx, h)
            };
            if let Some(c) = app.control_mut(ch)
                && c.ctl().bounds() != b
            {
                c.ctl_mut().set_bounds_rect(b);
            }
            if !fits {
                self.hidden.push(ch);
                continue;
            }
            row_h = row_h.max(s.cy);
            x += s.cx;
        }
        let need = y + row_h + 2;
        if self.ctl.height() != need
            && matches!(self.ctl.align(), Align::Top | Align::Bottom | Align::None)
        {
            let b = self.ctl.bounds();
            self.ctl.set_bounds(
                b.left,
                b.top,
                b.width(),
                need + self.client_insets().top + self.client_insets().bottom,
            );
        }
        need
    }
    /// Re-arranges the tool bar `id` (after a button changed).
    pub fn arrange_of(app: &mut App, id: ComponentId) {
        app.with_taken_as::<ToolBar, _>(id, |app, tb| {
            tb.arrange(app);
        });
    }
}

crate::impl_component!(ToolBar, class = "ToolBar", control = ctl);

impl Component for ToolBar {
    fn loaded(&mut self, app: &mut App) {
        self.arrange(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            for f in [
                &mut self.images,
                &mut self.hot_images,
                &mut self.disabled_images,
                &mut self.chevron_menu,
            ] {
                if *f == Some(component) {
                    *f = None;
                }
            }
            self.hidden.retain(|h| *h != component);
        }
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.pending = false;
        self.arrange(app);
        for ch in self.ctl.children().to_vec() {
            if let Some(c) = app.control_mut(ch) {
                c.ctl_mut().invalidate();
            }
        }
    }
}

impl Control for ToolBar {
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.chevron_down = args.button == MouseButton::Left
            && self
                .chevron_rect()
                .is_some_and(|r| r.contains(Point::new(args.x, args.y)));
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn click(&mut self, app: &mut App) {
        if std::mem::take(&mut self.chevron_down) {
            self.show_chevron_menu(app);
            return;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn child_list_changed(&mut self, app: &mut App, _child: ComponentId, _inserted: bool) {
        self.arrange(app);
    }
    fn resize(&mut self, app: &mut App) {
        self.arrange(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        c.fill_rect(
            r,
            if material {
                crate::visuals::ml::container()
            } else {
                info.color
            },
        );
        if c.character_cell().is_none() && !material {
            let line = crate::visuals::chrome_tokens().map_or_else(
                || {
                    crate::graphics::themed_color(
                        Color::Rgb(218, 218, 218),
                        Color::BTN_FACE,
                        Color::BTN_TEXT,
                        0.15,
                    )
                },
                |t| t.border,
            );
            c.line(
                Point::new(0, r.bottom - 1),
                Point::new(r.right - 1, r.bottom - 1),
                line,
                PenStyle::Solid,
            );
        }
        if let Some(ch) = self.chevron_rect() {
            let color = if info.enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            };
            if c.character_cell().is_some() {
                c.text_rect(
                    ch,
                    ">",
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
            } else {
                // Two small arrows: ">>".
                let (x, y) = (ch.left + 3, ch.top + ch.height() / 2 - 3);
                for dx in [0, 4] {
                    for i in 0..3 {
                        c.line(
                            Point::new(x + dx + i, y + i),
                            Point::new(x + dx + i, y + 6 - i),
                            color,
                            PenStyle::Solid,
                        );
                    }
                }
            }
        }
    }
}

crate::published! {
    impl ToolBar {
        @base ctl;
        Images: Ref (images, set_images);
        ButtonWidth: Int (button_width, set_button_width);
        ButtonHeight: Int (button_height, set_button_height);
        Flat: Bool (flat, set_flat);
        ShowCaptions: Bool (show_captions, set_show_captions);
        List: Bool (list, set_list);
        Wrapable: Bool (wrapable, set_wrapable);
        Indent: Int (indent, set_indent);
        HotImages: Ref (hot_images, set_hot_images);
        DisabledImages: Ref (disabled_images, set_disabled_images);
    }
}

/// `ToolButton`.
#[derive(Debug)]
pub struct ToolButton {
    pub ctl: ControlBase,
    pub style: ToolButtonStyle,
    pub image_index: i32,
    /// `IconName`: a bundled icon (feature `icons`) when there is no
    /// `ImageIndex`.
    pub(crate) icon: crate::picture::IconRef,
    pub(crate) icon_px: i32,
    down: bool,
    pub(crate) grouped: bool,
    pub(crate) all_up: bool,
    pressed: bool,
    pub(crate) drop_down_menu: Option<ComponentId>,
    pub(crate) menu_item: Option<ComponentId>,
    pub(crate) wrap: bool,
    pub(crate) marked: bool,
    pub(crate) indeterminate: bool,
    /// The press began on the arrow part.
    arrow_pressed: bool,
    /// The size changed: the tool bar re-arranges on the next idle cycle.
    arrange_pending: bool,
    /// The hover tint fading in and out (the tokens' chrome only).
    hover: crate::visuals::HoverFade,
    /// `OnArrowClick`: the arrow of a drop-down button was clicked (before
    /// `DropdownMenu` shows).
    pub on_arrow_click: Event<()>,
    /// A label the button keeps room for on a character canvas (a button whose caption changes keeps its place).
    pub label_reserve: String,
}

impl Default for ToolButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(23, 22);
        ctl.tab_stop = false;
        ToolButton {
            ctl,
            style: ToolButtonStyle::Button,
            image_index: -1,
            icon: crate::picture::IconRef::default(),
            icon_px: crate::picture::IconRef::SIZE,
            down: false,
            grouped: false,
            all_up: false,
            pressed: false,
            drop_down_menu: None,
            menu_item: None,
            wrap: false,
            marked: false,
            indeterminate: false,
            arrow_pressed: false,
            arrange_pending: false,
            hover: crate::visuals::HoverFade::new(),
            on_arrow_click: Event::new(),
            label_reserve: String::new(),
        }
    }
}

impl ToolButton {
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`): a bundled icon when
    /// `ImageIndex` is -1.
    pub fn set_icon_name(&mut self, v: &str) {
        self.icon.set(v, self.icon_px);
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// The size (logical pixels, 16 by default) a bundled `IconName` is drawn at: the UI size
    /// setting makes the icons of a bigger bar bigger.
    pub fn icon_size(&self) -> i32 {
        self.icon_px
    }
    pub fn set_icon_size(&mut self, px: i32) {
        let px = px.clamp(8, 128);
        if px != self.icon_px {
            self.icon_px = px;
            let spec = self.icon.spec().to_string();
            self.icon.set(&spec, px);
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    crate::property! {
        /// `ImageIndex`: the image in the tool bar's `Images`; -1 for none.
        image_index, set_image_index: i32 => Dirty::PAINT;
        /// `Grouped`: adjacent grouped check buttons act as radio buttons.
        grouped, set_grouped: bool;
        /// `AllowAllUp`: a grouped check button can be released by clicking it.
        all_up, set_all_up: bool;
        /// `DropdownMenu`: the popup menu of a drop-down button.
        drop_down_menu, set_drop_down_menu: Option<ComponentId>;
        /// `MenuItem`: a click runs this menu item.
        menu_item, set_menu_item: Option<ComponentId>;
        /// `Marked`: drawn highlighted.
        marked, set_marked: bool => Dirty::PAINT;
        /// `Indeterminate`: drawn grayed (a check button in neither state).
        indeterminate, set_indeterminate: bool => Dirty::PAINT;
    }
    /// `Wrap`: the next button starts a new row.
    pub fn wrap(&self) -> bool {
        self.wrap
    }
    pub fn set_wrap(&mut self, v: bool) {
        if v != self.wrap {
            self.wrap = v;
            self.arrange_pending = true;
        }
    }
    /// The arrow part of a `tbsDropDown` button (client coordinates).
    pub fn arrow_rect(&self) -> Option<Rect> {
        (self.style == ToolButtonStyle::DropDown).then(|| {
            Rect::new(
                self.ctl.width() - ARROW_PART,
                0,
                self.ctl.width(),
                self.ctl.height(),
            )
        })
    }
    /// `OnArrowClick`, then `DropdownMenu` under the button.
    pub fn drop_down(&mut self, app: &mut App) {
        crate::fire!(self.on_arrow_click, app, self, &mut ());
        let Some(menu) = self.drop_down_menu.filter(|m| app.exists(*m)) else {
            return;
        };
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
    /// `Style`: push button, check button, drop-down button, separator or divider.
    pub fn style(&self) -> ToolButtonStyle {
        self.style
    }
    /// `Style`: push button, check button, drop-down button, separator or divider.
    pub fn set_style(&mut self, v: ToolButtonStyle) {
        if v != self.style {
            self.style = v;
            self.arrange_pending = true;
            self.ctl.invalidate();
        }
    }
    /// `Down`: the button is shown pressed (check buttons).
    pub fn down(&self) -> bool {
        self.down
    }
    /// `Down`: the button is shown pressed (check buttons).
    pub fn set_down(&mut self, v: bool) {
        if v != self.down {
            self.down = v;
            self.ctl.invalidate();
        }
    }
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    /// Whether a terminal draws this button as a one-cell symbol (it has an icon with one).
    pub fn has_cell_icon(&self) -> bool {
        super::cell_icons::glyph(self.icon.spec()).is_some()
    }
    /// What a button shows without an image: the one-cell symbol of its `IconName`, else its caption without the `&` accelerator marks, or the hint's first two
    /// letters.
    fn cell_label(&self) -> String {
        if let Some(g) = super::cell_icons::glyph(self.icon.spec()) {
            g.to_string()
        } else if self.ctl.caption().is_empty() {
            self.ctl.hint().chars().take(2).collect()
        } else {
            self.ctl.caption().replace('&', "")
        }
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    /// Asks the tool bar to arrange its buttons on its next idle pass: this
    /// runs from the button's own hooks, while the button is taken out of
    /// the application, so arranging now would measure it as missing.
    fn rearrange_parent(&self, app: &mut App) {
        if let Some(tb) = self.ctl.parent().and_then(|p| app.get_mut::<ToolBar>(p)) {
            tb.request_arrange();
        }
    }
    /// Releases the other buttons of this button's group.
    fn release_group(&self, app: &mut App) {
        let me = self.ctl.base.id();
        let Some(p) = self.ctl.parent() else { return };
        let sibs: Vec<ComponentId> = app
            .control(p)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let i = sibs.iter().position(|s| *s == me).unwrap_or(0);
        let in_group = |app: &App, id: ComponentId| {
            app.get::<ToolButton>(id)
                .is_some_and(|b| b.grouped && b.style == ToolButtonStyle::Check)
        };
        // A group is a run of adjacent grouped check buttons.
        let mut lo = i;
        while lo > 0 && in_group(app, sibs[lo - 1]) {
            lo -= 1;
        }
        let mut hi = i;
        while hi + 1 < sibs.len() && in_group(app, sibs[hi + 1]) {
            hi += 1;
        }
        for s in &sibs[lo..=hi] {
            if *s != me
                && let Some(b) = app.get_mut::<ToolButton>(*s)
            {
                b.set_down(false);
            }
        }
    }
}

crate::impl_component!(ToolButton, class = "ToolButton", control = ctl);

impl Component for ToolButton {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.drop_down_menu == Some(component) {
                self.drop_down_menu = None;
            }
            if self.menu_item == Some(component) {
                self.menu_item = None;
            }
        }
    }
    fn wants_idle(&self) -> bool {
        self.arrange_pending
    }
    /// Hands the re-arrange to the tool bar: it measures this button, which is
    /// taken out of the application while its own idle runs.
    fn idle(&mut self, app: &mut App) {
        self.arrange_pending = false;
        if let Some(tb) = self.ctl.parent().and_then(|p| app.get_mut::<ToolBar>(p)) {
            tb.request_arrange();
        }
    }
}

impl Control for ToolButton {
    fn accepts_children(&self) -> bool {
        false
    }
    fn text_changed(&mut self, app: &mut App) {
        self.rearrange_parent(app);
    }
    fn visible_changed(&mut self, app: &mut App) {
        self.rearrange_parent(app);
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left
            && matches!(
                self.style,
                ToolButtonStyle::Button
                    | ToolButtonStyle::Check
                    | ToolButtonStyle::DropDown
                    | ToolButtonStyle::ButtonDrop
            )
        {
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
        self.ctl.invalidate();
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn click(&mut self, app: &mut App) {
        if std::mem::take(&mut self.arrow_pressed) || self.style == ToolButtonStyle::ButtonDrop {
            self.drop_down(app);
            return;
        }
        match self.style {
            ToolButtonStyle::Separator | ToolButtonStyle::Divider => return,
            ToolButtonStyle::Check => {
                if self.grouped {
                    if !self.down {
                        self.release_group(app);
                        self.set_down(true);
                    } else if self.all_up {
                        self.set_down(false);
                    }
                } else {
                    let d = !self.down;
                    self.set_down(d);
                }
            }
            _ => {}
        }
        if let Some(action) = self.ctl.action
            && !self.ctl.on_click.is_assigned()
        {
            app.execute_action(action);
            return;
        }
        if let Some(item) = self.menu_item.filter(|m| app.exists(*m))
            && !self.ctl.on_click.is_assigned()
        {
            app.menu_click(item);
            return;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let coarse = c.character_cell().is_some();
        let tb = self.ctl.parent().and_then(|p| app.get::<ToolBar>(p));
        let flat = tb.is_none_or(|t| t.flat);
        match self.style {
            ToolButtonStyle::Separator => return,
            ToolButtonStyle::Divider => {
                if !coarse {
                    let x = r.width() / 2;
                    let line = crate::visuals::chrome_tokens().map_or_else(
                        || {
                            crate::graphics::themed_color(
                                Color::Rgb(200, 200, 200),
                                Color::BTN_FACE,
                                Color::BTN_TEXT,
                                0.25,
                            )
                        },
                        |t| t.border,
                    );
                    c.line(
                        Point::new(x, r.top + 4),
                        Point::new(x, r.bottom - 5),
                        line,
                        PenStyle::Solid,
                    );
                } else {
                    c.text_rect(
                        r,
                        "|",
                        &info.font,
                        Color::GRAY_TEXT,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
                return;
            }
            _ => {}
        }
        let hot = self.ctl.mouse_over && info.enabled;
        let sunken = (self.pressed && hot && !self.arrow_pressed) || self.down;
        let enabled = info.enabled && !self.indeterminate;
        let tokens = crate::visuals::chrome_tokens().filter(|_| !coarse);
        if crate::visuals::ml::on() && !coarse {
            // Material: a pill state layer (8 % hovered, 12 % pressed), the tonal color for a checked button.
            use crate::visuals::ml;
            let b = r.inflate(-2, -2);
            let rad = b.height().min(b.width()) / 2;
            let base = ml::container();
            if self.pressed && hot && !self.arrow_pressed {
                ml::fill_rr(c, b, rad, crate::visuals::mix(base, ml::on_surface(), 0.12));
            } else if self.down || self.marked {
                ml::fill_rr(c, b, rad, ml::tonal());
            } else if hot && !ml::touch() {
                ml::fill_rr(c, b, rad, crate::visuals::mix(base, ml::on_surface(), 0.08));
            }
        } else if let Some(t) = &tokens {
            // The tokens' look: a rounded tint, no frame.  Checked: the faint
            // accent (the icon turns accent); pressed: the accent stronger.
            let b = r.inflate(-1, -1);
            let level = if info.enabled {
                self.hover.level(0).max(if hot && !self.hover.running() {
                    1.0
                } else {
                    0.0
                })
            } else {
                0.0
            };
            if self.marked && !sunken {
                crate::visuals::fill_round(c, b, t.radius_small, t.hover);
            }
            if self.pressed && hot && !self.arrow_pressed {
                crate::visuals::fill_round(
                    c,
                    b,
                    t.radius_small,
                    crate::visuals::mix(t.accent_subtle, t.accent, 0.25),
                );
            } else if self.down {
                crate::visuals::fill_round(
                    c,
                    b,
                    t.radius_small,
                    if hot {
                        crate::visuals::mix(t.accent_subtle, t.accent, 0.12)
                    } else {
                        t.accent_subtle
                    },
                );
            } else if level > 0.0 {
                crate::visuals::fill_round(
                    c,
                    b,
                    t.radius_small,
                    crate::visuals::mix(info.color, t.hover, level),
                );
            }
        } else if !coarse {
            if self.marked && !sunken {
                c.fill_rect(r, hot_fill());
            }
            if sunken {
                c.fill_rect(r, down_fill());
                c.frame_rect(r, down_frame());
            } else if hot {
                c.fill_rect(r, hot_fill());
                c.frame_rect(r, hot_frame());
            } else if !flat {
                c.frame_3d(r, true, 1);
            }
        }
        let show_caption = tb.is_some_and(|t| t.show_captions) && !self.ctl.caption().is_empty();
        let list = tb.is_some_and(|t| t.list);
        // Hot or disabled images when the bar has them.
        let alt = match tb {
            Some(t) if !enabled => t.disabled_images.and_then(|i| image_list(app, Some(i))),
            Some(t) if hot => t.hot_images.and_then(|i| image_list(app, Some(i))),
            _ => None,
        };
        let has_alt = alt.is_some_and(|l| l.get(self.image_index).is_some());
        let il = if has_alt {
            alt
        } else {
            tb.and_then(|t| image_list(app, t.images))
        };
        let draw_enabled = enabled || has_alt;
        let content = if matches!(
            self.style,
            ToolButtonStyle::DropDown | ToolButtonStyle::ButtonDrop
        ) {
            Rect::new(r.left, r.top, r.right - ARROW_PART, r.bottom)
        } else {
            r
        };
        let color = if enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let icon = if (il.is_none() || self.image_index < 0) && !coarse {
            self.icon.image()
        } else {
            None
        };
        match (il, self.image_index >= 0 && !coarse) {
            _ if icon.is_some() => {
                let img = icon.unwrap();
                let (w, h) = (img.width, img.height);
                let off = i32::from(sunken);
                let (ix, iy) = if show_caption && list {
                    (content.left + 4, content.top + (content.height() - h) / 2)
                } else if show_caption {
                    (content.left + (content.width() - w) / 2, content.top + 3)
                } else {
                    (
                        content.left + (content.width() - w) / 2,
                        content.top + (content.height() - h) / 2,
                    )
                };
                let p = Point::new(ix + off, iy + off);
                match &tokens {
                    Some(t) if enabled && self.down => c.draw_image(p, &img.tinted(t.accent_text)),
                    _ if enabled => c.draw_image(p, img),
                    _ => c.draw_image(p, &img.grayed()),
                }
                if show_caption {
                    let tr = if list {
                        Rect::new(ix + w + 4, content.top, content.right, content.bottom)
                    } else {
                        Rect::new(content.left, iy + h, content.right, content.bottom)
                    };
                    c.text_rect(
                        tr,
                        &self.ctl.caption().replace('&', ""),
                        &info.font,
                        color,
                        if list {
                            Alignment::LeftJustify
                        } else {
                            Alignment::Center
                        },
                        TextLayout::Center,
                    );
                }
            }
            (Some(il), true) => {
                let off = i32::from(sunken);
                let (ix, iy) = if show_caption && list {
                    (
                        content.left + 4,
                        content.top + (content.height() - il.height) / 2,
                    )
                } else if show_caption {
                    (
                        content.left + (content.width() - il.width) / 2,
                        content.top + 3,
                    )
                } else {
                    (
                        content.left + (content.width() - il.width) / 2,
                        content.top + (content.height() - il.height) / 2,
                    )
                };
                il.draw(
                    c,
                    Point::new(ix + off, iy + off),
                    self.image_index,
                    draw_enabled,
                );
                if show_caption {
                    let tr = if list {
                        Rect::new(
                            ix + il.width + 4,
                            content.top,
                            content.right,
                            content.bottom,
                        )
                    } else {
                        Rect::new(content.left, iy + il.height, content.right, content.bottom)
                    };
                    c.text_rect(
                        tr,
                        &self.ctl.caption().replace('&', ""),
                        &info.font,
                        color,
                        if list {
                            Alignment::LeftJustify
                        } else {
                            Alignment::Center
                        },
                        TextLayout::Center,
                    );
                }
            }
            _ => {
                // No image (or a character canvas): the caption, or the hint's
                // first letters, centered.
                let text = self.cell_label();
                // (A character canvas shows a pressed button by its face, so the label keeps its cells.)
                let shown = if self.down && !coarse {
                    format!("[{text}]")
                } else {
                    text
                };
                c.text_rect(
                    content,
                    &shown,
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        if self.style == ToolButtonStyle::DropDown && !coarse && (hot || sunken) {
            c.line(
                Point::new(r.right - ARROW_PART, r.top + 3),
                Point::new(r.right - ARROW_PART, r.bottom - 4),
                crate::graphics::themed_color(
                    Color::Rgb(173, 173, 173),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.35,
                ),
                PenStyle::Solid,
            );
        }
        if matches!(
            self.style,
            ToolButtonStyle::DropDown | ToolButtonStyle::ButtonDrop
        ) && !coarse
        {
            let ax = r.right - 8;
            let ay = r.height() / 2 - 1;
            for i in 0..3 {
                c.line(
                    Point::new(ax - 2 + i, ay + i),
                    Point::new(ax + 2 - i, ay + i),
                    color,
                    PenStyle::Solid,
                );
            }
        }
    }
}

crate::published! {
    impl ToolButton {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Style: Ident (style, set_style);
        ImageIndex: Int (image_index, set_image_index);
        IconName: Str { get(s) s.icon_name().to_string(); set(s, v) s.set_icon_name(&v); }
        Down: Bool { get(s) s.down; set(s, v) s.set_down(v); }
        Grouped: Bool (grouped, set_grouped);
        AllowAllUp: Bool (all_up, set_all_up);
        DropdownMenu: Ref (drop_down_menu, set_drop_down_menu);
        MenuItem: Ref (menu_item, set_menu_item);
        Wrap: Bool (wrap, set_wrap);
        Marked: Bool (marked, set_marked);
        Indeterminate: Bool (indeterminate, set_indeterminate);
        OnArrowClick: Event (on_arrow_click);
    }
}
