//! `ComboBoxEx` (items with an image and an indent, VCL `TComboBoxEx` /
//! `TJvImageComboBox`), `ImageListBox` (`TJvImageListBox`) and
//! `CheckComboBox` (a drop-down of check boxes, LCL `TCheckComboBox` /
//! `TJvCheckedComboBox`).
//!
//! Both are CCL-painted on every widgetset; their lists drop down as a
//! list box on the form ([`drop_down_list`](crate::stdctrls::drop_down_list)
//! for `ComboBoxEx`, a [`CheckListBox`] for `CheckComboBox`).

use crate::app::App;
use crate::checklst::CheckListBox;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics, fit_text};
use crate::imglist::ImageList;
use crate::lineedit::{LineChange, LineEditor};
use crate::messages::*;
use crate::stdctrls::CheckBoxState;
use crate::strings::Strings;
use crate::types::*;

/// Pixels per `Indent` level of a [`ComboExItem`].
const INDENT_STEP: i32 = 10;

/// Draws the drop-down arrow at the right of a combo face `w` x `h`.
fn paint_arrow(c: &mut dyn Canvas, w: i32, h: i32, top: i32, font: &Font, open: bool) {
    if c.character_cell().is_some() {
        c.text_out(
            Point::new(w - 1, top),
            if open { "^" } else { "v" },
            font,
            Color::WINDOW_TEXT,
        );
        return;
    }
    if crate::visuals::ml::on() {
        crate::visuals::ml::chevron(
            c,
            w - 20,
            h / 2,
            10,
            open,
            2,
            crate::visuals::ml::on_variant(),
        );
        return;
    }
    let (cx, cy) = (w - 9, h / 2);
    for k in 0..4 {
        let y = if open { cy + 2 - k } else { cy - 1 + k };
        c.line(
            Point::new(cx - 3 + k, y),
            Point::new(cx + 4 - k, y),
            Color::BTN_TEXT,
            PenStyle::Solid,
        );
    }
}

/// Where a click at `x` lands: on the arrow button.
fn on_arrow(w: i32, x: i32, m: &dyn TextMetrics) -> bool {
    x >= w - m.character_cell().map_or(18, |c| c.cx * 2)
}

// ---------------------------------------------------------------------------
// ComboBoxEx
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `Style` of a [`ComboBoxEx`].
    pub enum ComboExStyle {
        DropDown => "csExDropDown",
        Simple => "csExSimple",
        DropDownList => "csExDropDownList",
    }
}

/// An item of `ItemsEx` (`TComboExItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct ComboExItem {
    pub caption: String,
    pub image_index: i32,
    /// The image while the item is selected; -1 uses `ImageIndex`.
    pub selected_image_index: i32,
    pub overlay_image_index: i32,
    /// Indentation in levels of ten pixels.
    pub indent: i32,
    /// Application data (`Data`).
    pub data: u64,
}

impl Default for ComboExItem {
    fn default() -> Self {
        ComboExItem {
            caption: String::new(),
            image_index: -1,
            selected_image_index: -1,
            overlay_image_index: -1,
            indent: 0,
            data: 0,
        }
    }
}

impl CollectionItem for ComboExItem {
    fn display_name(&self) -> String {
        if self.caption.is_empty() {
            "ComboExItem".into()
        } else {
            self.caption.clone()
        }
    }
}

crate::published! {
    impl ComboExItem {
        Caption: Str (caption);
        ImageIndex: Int (image_index);
        SelectedImageIndex: Int (selected_image_index);
        OverlayImageIndex: Int (overlay_image_index);
        Indent: Int (indent);
    }
}

/// `ComboBoxEx`: a combo box whose items have an image and an indent.
#[derive(Debug)]
pub struct ComboBoxEx {
    pub(crate) ctl: ControlBase,
    items_ex: Collection<ComboExItem>,
    item_index: i32,
    pub(crate) images: Option<ComponentId>,
    pub(crate) style: ComboExStyle,
    pub(crate) drop_down_count: i32,
    edit: LineEditor,
    dropped: Option<ComponentId>,
    pub on_change: Event<()>,
    pub on_select: Event<()>,
    pub on_drop_down: Event<()>,
    pub on_close_up: Event<()>,
}

impl Default for ComboBoxEx {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(145, 24);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ComboBoxEx {
            ctl,
            items_ex: Collection::new(),
            item_index: -1,
            images: None,
            style: ComboExStyle::DropDown,
            drop_down_count: 8,
            edit: LineEditor::default(),
            dropped: None,
            on_change: Event::new(),
            on_select: Event::new(),
            on_drop_down: Event::new(),
            on_close_up: Event::new(),
        }
    }
}

impl ComboBoxEx {
    crate::property! {
        /// `Images`: where the items' `ImageIndex` comes from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `Style`: editable drop-down, simple, or pick-only list.
        style, set_style: ComboExStyle => Dirty::PAINT;
        /// `DropDownCount`: rows the list shows.
        drop_down_count, set_drop_down_count: i32;
    }
    /// `ItemsEx`.
    pub fn items_ex(&self) -> &Collection<ComboExItem> {
        &self.items_ex
    }
    /// `ItemsEx` for changing; repaints.
    pub fn items_ex_mut(&mut self) -> &mut Collection<ComboExItem> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.items_ex
    }
    /// `ItemsEx.AddItem(Caption, ImageIndex, SelectedImageIndex,
    /// OverlayImageIndex, Indent, Data)`; the new item's index.
    pub fn add_item(
        &mut self,
        caption: &str,
        image_index: i32,
        selected_image_index: i32,
        indent: i32,
        data: u64,
    ) -> usize {
        self.ctl.invalidate();
        self.items_ex.push(ComboExItem {
            caption: caption.into(),
            image_index,
            selected_image_index,
            indent,
            data,
            ..Default::default()
        })
    }
    /// `Items`: the captions.
    pub fn items(&self) -> Strings {
        Strings::from(
            self.items_ex
                .iter()
                .map(|i| i.caption.clone())
                .collect::<Vec<_>>(),
        )
    }
    /// `Items := lines`: one item per line, no image.
    pub fn set_items(&mut self, lines: Vec<String>) {
        self.items_ex.clear();
        for l in lines {
            self.items_ex.push(ComboExItem {
                caption: l,
                ..Default::default()
            });
        }
        self.item_index = self.item_index.min(self.items_ex.len() as i32 - 1);
        self.ctl.invalidate();
    }
    /// `ItemIndex`; -1 for none.
    pub fn item_index(&self) -> i32 {
        if self.item_index >= 0 && (self.item_index as usize) < self.items_ex.len() {
            self.item_index
        } else {
            -1
        }
    }
    /// Selects an item and shows its caption as the text.
    pub fn set_item_index(&mut self, i: i32) {
        let i = if i < 0 || i as usize >= self.items_ex.len() {
            -1
        } else {
            i
        };
        self.item_index = i;
        let text = self
            .items_ex
            .get(i.max(0) as usize)
            .filter(|_| i >= 0)
            .map_or(String::new(), |it| it.caption.clone());
        self.edit.set_text(&text);
        self.edit.select_all();
        self.ctl.invalidate();
    }
    /// `Text`.
    pub fn text(&self) -> String {
        self.edit.text()
    }
    /// `Text := s`; selects the item with that caption, if any.
    pub fn set_text(&mut self, s: &str) {
        self.edit.set_text(s);
        self.item_index = self
            .items_ex
            .iter()
            .position(|i| i.caption.eq_ignore_ascii_case(s))
            .map_or(-1, |i| i as i32);
        self.ctl.invalidate();
    }
    /// `DroppedDown`.
    pub fn dropped_down(&self) -> bool {
        self.dropped.is_some()
    }
    fn editable(&self) -> bool {
        self.style != ComboExStyle::DropDownList
    }
    fn select(&mut self, app: &mut App, i: i32) {
        if i == self.item_index() || i < 0 || i as usize >= self.items_ex.len() {
            return;
        }
        self.set_item_index(i);
        crate::fire!(self.on_select, app, self, &mut ());
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn typed(&mut self, app: &mut App) {
        let t = self.edit.text();
        self.item_index = self
            .items_ex
            .iter()
            .position(|i| i.caption.eq_ignore_ascii_case(&t))
            .map_or(-1, |i| i as i32);
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// The row height of the list: the text or the images, whichever is
    /// taller.
    fn row_height(&self, app: &App) -> i32 {
        let m = app.metrics();
        if let Some(cc) = m.character_cell() {
            return cc.cy;
        }
        let ih = self
            .images
            .and_then(|i| app.get::<ImageList>(i))
            .map_or(0, |il| il.height + 2);
        (m.text_height(&self.ctl.font) + 2).max(ih)
    }
    /// Draws item `index` (image, indent, caption) in `r`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_item(
        &self,
        app: &App,
        c: &mut dyn Canvas,
        index: i32,
        r: Rect,
        font: &Font,
        fg: Color,
        selected: bool,
        enabled: bool,
    ) {
        draw_ex_item(
            app,
            c,
            self.images,
            &self.items_ex,
            index,
            r,
            font,
            fg,
            selected,
            enabled,
        );
    }
    /// Opens (or closes) the list (`DroppedDown := True`).
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(l) = self.dropped.take() {
            app.destroy(l);
            self.ctl.invalidate();
            crate::fire!(self.on_close_up, app, self, &mut ());
            return;
        }
        crate::fire!(self.on_drop_down, app, self, &mut ());
        let me = self.ctl.base.id();
        let captions: Vec<String> = self.items_ex.iter().map(|i| i.caption.clone()).collect();
        let anchor = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let rh = self.row_height(app);
        let list = crate::stdctrls::drop_down_list(
            app,
            &self.ctl,
            anchor,
            captions,
            self.item_index(),
            self.drop_down_count,
            move |app, i| {
                app.with_taken_as::<ComboBoxEx, _>(me, |app, cb| {
                    cb.dropped = None;
                    cb.select(app, i);
                    crate::fire!(cb.on_close_up, app, cb, &mut ());
                });
            },
        );
        let Some(list) = list else { return };
        let rows = self
            .drop_down_count
            .max(1)
            .min(self.items_ex.len().max(1) as i32);
        let l = &mut app[list];
        l.set_item_height(rh);
        let b = l.ctl.bounds();
        if app.metrics().character_cell().is_none() {
            app[list]
                .ctl
                .set_bounds(b.left, b.top, b.width(), rows * rh + 4);
        }
        app[list].on_draw_item.set(move |app, _sender, c, a| {
            if let Some(cb) = app.get::<ComboBoxEx>(me) {
                let fg = if a.state.selected {
                    Color::HIGHLIGHT_TEXT
                } else {
                    Color::WINDOW_TEXT
                };
                cb.draw_item(
                    app,
                    c,
                    a.index,
                    a.rect,
                    &cb.ctl.font,
                    fg,
                    a.state.selected,
                    true,
                );
                a.handled = true;
            }
        });
        // The list closes itself when it loses the focus; forget it then.
        let lid = list.id();
        app[list].ctl.on_exit.add(move |app, _, _| {
            if let Some(cb) = app.get_mut::<ComboBoxEx>(me)
                && cb.dropped == Some(lid)
            {
                cb.dropped = None;
                cb.ctl.invalidate();
            }
        });
        self.dropped = Some(lid);
        self.ctl.invalidate();
    }
}

crate::impl_component!(ComboBoxEx, class = "ComboBoxEx", control = ctl);
impl Component for ComboBoxEx {}

impl Control for ComboBoxEx {
    fn drop_down_state(&self) -> Option<bool> {
        Some(self.dropped_down())
    }
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::BACK
                | VirtualKey::DELETE
        ) || (self.editable() && crate::stdctrls::is_text_editing_key(key, shift))
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let n = self.items_ex.len() as i32;
        let i = self.item_index();
        match key {
            VirtualKey::DOWN if args.shift.contains(ShiftKey::Alt) => self.drop_down(app),
            VirtualKey(0x73) => self.drop_down(app), // F4
            VirtualKey::DOWN if n > 0 => self.select(app, (i + 1).min(n - 1)),
            VirtualKey::UP if n > 0 => self.select(app, (i - 1).max(0)),
            VirtualKey::HOME if !self.editable() && n > 0 => self.select(app, 0),
            VirtualKey::END if !self.editable() && n > 0 => self.select(app, n - 1),
            _ if self.editable() => match self.edit.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.typed(app),
            },
            _ => return,
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        if self.editable() {
            if self.edit.type_char(ch) {
                self.typed(app);
            }
        } else {
            let lower = ch.to_lowercase().to_string();
            if let Some(i) = self
                .items_ex
                .iter()
                .position(|it| it.caption.to_lowercase().starts_with(&lower))
            {
                self.select(app, i as i32);
            }
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        if !self.editable() || on_arrow(self.ctl.width(), args.x, app.metrics()) {
            self.drop_down(app);
        } else {
            let font = self.ctl.font.clone();
            let shift = args.shift.contains(ShiftKey::Shift);
            let x = args.x - self.text_left(app);
            self.edit.click(app.metrics(), &font, x, shift);
            self.ctl.invalidate();
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.ctl.invalidate();
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let area = crate::maskedit::paint_edit_box(c, w, h, info);
        let cell = c.character_cell().is_some();
        let fg = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let text_r = Rect::new(
            area.left,
            area.top,
            w - if cell {
                2
            } else if crate::visuals::ml::on() {
                40
            } else {
                18
            },
            area.bottom,
        );
        let i = self.item_index();
        let shows_item = i >= 0
            && self
                .items_ex
                .get(i as usize)
                .is_some_and(|it| it.caption == self.edit.text());
        if shows_item && !(self.editable() && info.focused) {
            let sel = info.focused && !cell;
            if sel {
                c.fill_rect(text_r, Color::HIGHLIGHT);
            }
            // The face shows the item without its indent.
            let mut it_r = text_r;
            it_r.left -= self.items_ex.get(i as usize).map_or(0, |it| {
                it.indent.max(0) * if cell { 1 } else { INDENT_STEP }
            });
            self.draw_item(
                app,
                c,
                i,
                it_r,
                &info.font,
                if sel { Color::HIGHLIGHT_TEXT } else { fg },
                true,
                info.enabled,
            );
        } else {
            let mut r = text_r;
            if let Some(il) = self
                .images
                .and_then(|id| app.get::<ImageList>(id))
                .filter(|_| !cell && shows_item)
            {
                r.left += il.width + 4;
            }
            self.edit
                .paint(c, r, &info.font, fg, info.focused && self.editable());
        }
        paint_arrow(c, w, h, area.top, &info.font, self.dropped.is_some());
    }
}

impl ComboBoxEx {
    /// Where the edited text starts, in control coordinates.
    fn text_left(&self, app: &App) -> i32 {
        if app.metrics().character_cell().is_some() {
            0
        } else {
            4
        }
    }
}

crate::published! {
    impl ComboBoxEx {
        @base ctl;
        ItemsEx: Collection (items_ex);
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        Text: Str { get(s) s.text(); set(s, v) s.set_text(&v); }
        Images: Ref (images, set_images);
        Style: Ident (style, set_style);
        DropDownCount: Int (drop_down_count, set_drop_down_count);
        OnChange: Event (on_change);
        OnSelect: Event (on_select);
        OnDropDown: Event (on_drop_down);
        OnCloseUp: Event (on_close_up);
    }
}

// ---------------------------------------------------------------------------
// ImageListBox
// ---------------------------------------------------------------------------

/// `ImageListBox` (`TJvImageListBox`): a list whose items have an image
/// and an indent, like the list of a [`ComboBoxEx`].
#[derive(Debug)]
pub struct ImageListBox {
    pub(crate) ctl: ControlBase,
    items_ex: Collection<ComboExItem>,
    item_index: i32,
    top: usize,
    pub(crate) images: Option<ComponentId>,
    pub(crate) item_height: i32,
    pub on_selection_change: Event<()>,
}

impl Default for ImageListBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 97);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ImageListBox {
            ctl,
            items_ex: Collection::new(),
            item_index: -1,
            top: 0,
            images: None,
            item_height: 0,
            on_selection_change: Event::new(),
        }
    }
}

impl ImageListBox {
    crate::property! {
        /// `Images`: where the items' `ImageIndex` comes from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `ItemHeight`: 0 fits the text and the images.
        item_height, set_item_height: i32 => Dirty::PAINT;
    }
    /// `Items`.
    pub fn items_ex(&self) -> &Collection<ComboExItem> {
        &self.items_ex
    }
    pub fn items_ex_mut(&mut self) -> &mut Collection<ComboExItem> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.items_ex
    }
    /// Appends an item; its index.
    pub fn add_item(&mut self, caption: &str, image_index: i32, indent: i32) -> usize {
        self.ctl.invalidate();
        self.items_ex.push(ComboExItem {
            caption: caption.into(),
            image_index,
            indent,
            ..Default::default()
        })
    }
    /// `ItemIndex`; -1 for none.
    pub fn item_index(&self) -> i32 {
        if self.item_index >= 0 && (self.item_index as usize) < self.items_ex.len() {
            self.item_index
        } else {
            -1
        }
    }
    pub fn set_item_index(&mut self, i: i32) {
        self.item_index = if i < 0 || i as usize >= self.items_ex.len() {
            -1
        } else {
            i
        };
        self.ctl.invalidate();
    }
    /// The row height measured with `m` (the canvas while painting: the
    /// widgetset is in use then, so `app.metrics()` is not available).
    fn row_height(&self, app: &App, m: &dyn TextMetrics) -> i32 {
        if let Some(cc) = m.character_cell() {
            return cc.cy;
        }
        if self.item_height > 0 {
            return self.item_height;
        }
        let ih = self
            .images
            .and_then(|i| app.get::<ImageList>(i))
            .map_or(0, |il| il.height + 2);
        (m.text_height(&self.ctl.font) + 2).max(ih)
    }
    fn page(&self, app: &App) -> usize {
        (self.client_height() / self.row_height(app, app.metrics()).max(1)).max(1) as usize
    }
    fn select(&mut self, app: &mut App, i: i32) {
        let i = i.clamp(-1, self.items_ex.len() as i32 - 1);
        if i == self.item_index() {
            return;
        }
        self.item_index = i;
        if i >= 0 {
            let (iu, page) = (i as usize, self.page(app));
            if iu < self.top {
                self.top = iu;
            } else if iu >= self.top + page {
                self.top = iu + 1 - page;
            }
        }
        self.ctl.invalidate();
        crate::fire!(self.on_selection_change, app, self, &mut ());
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
}

crate::impl_component!(ImageListBox, class = "ImageListBox", control = ctl);
impl Component for ImageListBox {}

impl Control for ImageListBox {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        )
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.items_ex.len() as i32;
        if n == 0 {
            return;
        }
        let (i, page) = (self.item_index(), self.page(app) as i32);
        let to = match args.key {
            Some(VirtualKey::UP) => (i - 1).max(0),
            Some(VirtualKey::DOWN) => (i + 1).min(n - 1),
            Some(VirtualKey::HOME) => 0,
            Some(VirtualKey::END) => n - 1,
            Some(VirtualKey::PRIOR) => (i - page).max(0),
            Some(VirtualKey::NEXT) => (i.max(0) + page).min(n - 1),
            _ => return,
        };
        args.key = None;
        self.select(app, to);
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left || args.y < 0 {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let i = self.top + (args.y / self.row_height(app, app.metrics()).max(1)) as usize;
        if i < self.items_ex.len() {
            self.select(app, i as i32);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.items_ex.len().saturating_sub(self.page(app));
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        let o = self.client_origin();
        let old = c.set_origin(c.origin().offset(o.x, o.y));
        let rh = if coarse {
            c.character_cell().map_or(1, |cc| cc.cy)
        } else {
            self.row_height(app, &*c)
        };
        let w = self.client_width();
        for i in self.top..self.items_ex.len() {
            let y = (i - self.top) as i32 * rh;
            if y >= self.client_height() {
                break;
            }
            let r = Rect::new(0, y, w, y + rh);
            let sel = i as i32 == self.item_index();
            if sel {
                c.fill_rect(
                    r,
                    if info.focused {
                        Color::HIGHLIGHT
                    } else {
                        Color::BTN_FACE
                    },
                );
            }
            let fg = if sel && info.focused {
                Color::HIGHLIGHT_TEXT
            } else if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            };
            draw_ex_item(
                app,
                c,
                self.images,
                &self.items_ex,
                i as i32,
                r,
                &info.font,
                fg,
                sel,
                info.enabled,
            );
        }
        c.set_origin(old);
        if self.ctl.border_style() == BorderStyle::Single && !coarse {
            crate::visuals::ml::frame_or(c, bounds, Color::System(SystemColor::BtnShadow));
        }
    }
}

crate::published! {
    impl ImageListBox {
        @base ctl;
        Items: Collection (items_ex);
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        Images: Ref (images, set_images);
        ItemHeight: Int (item_height, set_item_height);
        OnSelectionChange: Event (on_selection_change);
    }
}

/// Draws item `index` of `items` (image, indent, caption) in `r`.
#[allow(clippy::too_many_arguments)]
fn draw_ex_item(
    app: &App,
    c: &mut dyn Canvas,
    images: Option<ComponentId>,
    items: &Collection<ComboExItem>,
    index: i32,
    r: Rect,
    font: &Font,
    fg: Color,
    selected: bool,
    enabled: bool,
) {
    let Some(item) = usize::try_from(index).ok().and_then(|i| items.get(i)) else {
        return;
    };
    let cell = c.character_cell().is_some();
    let mut x = r.left + 2 + item.indent.max(0) * if cell { 1 } else { INDENT_STEP };
    if let Some(il) = images
        .and_then(|i| app.get::<ImageList>(i))
        .filter(|_| !cell)
    {
        let idx = if selected && item.selected_image_index >= 0 {
            item.selected_image_index
        } else {
            item.image_index
        };
        let at = Point::new(x, r.top + (r.height() - il.height) / 2);
        if idx >= 0 {
            il.draw(c, at, idx, enabled);
            if item.overlay_image_index >= 0 {
                il.draw(c, at, item.overlay_image_index, enabled);
            }
        }
        x += il.width + 4;
    }
    let t = fit_text(c, &item.caption, (r.right - x).max(0), font);
    c.text_rect(
        Rect::new(x, r.top, r.right, r.bottom),
        &t,
        font,
        fg,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
}

// ---------------------------------------------------------------------------
// CheckComboBox
// ---------------------------------------------------------------------------

/// `OnItemChange`: item `index` was checked or unchecked.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckComboItemArgs {
    pub index: usize,
}

/// `CheckComboBox`: a combo box whose list has a check box per item; the
/// text lists the checked items.
#[derive(Debug)]
pub struct CheckComboBox {
    pub(crate) ctl: ControlBase,
    items: Strings,
    states: Vec<CheckBoxState>,
    enabled_items: Vec<bool>,
    pub(crate) allow_grayed: bool,
    /// What separates the checked items in the text.
    pub(crate) delimiter: String,
    pub(crate) drop_down_count: i32,
    item_index: i32,
    dropped: Option<ComponentId>,
    pub on_item_change: Event<CheckComboItemArgs>,
    pub on_change: Event<()>,
    pub on_drop_down: Event<()>,
    pub on_close_up: Event<()>,
}

impl Default for CheckComboBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(145, 24);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        CheckComboBox {
            ctl,
            items: Strings::new(),
            states: Vec::new(),
            enabled_items: Vec::new(),
            allow_grayed: false,
            delimiter: ", ".into(),
            drop_down_count: 8,
            item_index: -1,
            dropped: None,
            on_item_change: Event::new(),
            on_change: Event::new(),
            on_drop_down: Event::new(),
            on_close_up: Event::new(),
        }
    }
}

impl CheckComboBox {
    crate::property! {
        /// `AllowGrayed`: a click cycles through the grayed state too.
        allow_grayed, set_allow_grayed: bool;
        /// `DropDownCount`: rows the list shows.
        drop_down_count, set_drop_down_count: i32;
    }
    /// `Delimiter`: what separates the checked items in `Text`.
    pub fn delimiter(&self) -> &str {
        &self.delimiter
    }
    pub fn set_delimiter(&mut self, d: impl Into<String>) {
        self.delimiter = d.into();
        self.ctl.invalidate();
    }
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// Replaces the items; all start unchecked and enabled.
    pub fn set_items(&mut self, v: Vec<String>) {
        self.states = vec![CheckBoxState::Unchecked; v.len()];
        self.enabled_items = vec![true; v.len()];
        self.items.set_from_vec(v);
        self.item_index = self.item_index.min(self.items.len() as i32 - 1);
        self.ctl.invalidate();
    }
    /// `AddItem(s, state)`; its index.
    pub fn add_item(&mut self, s: impl Into<String>, state: CheckBoxState) -> usize {
        self.states.push(state);
        self.enabled_items.push(true);
        self.ctl.invalidate();
        self.items.add(s)
    }
    pub fn delete(&mut self, i: usize) {
        if i < self.items.len() {
            self.items.delete(i);
            self.states.remove(i);
            self.enabled_items.remove(i);
            self.item_index = self.item_index.min(self.items.len() as i32 - 1);
            self.ctl.invalidate();
        }
    }
    pub fn clear(&mut self) {
        self.set_items(Vec::new());
    }
    /// `Checked[i]`.
    pub fn checked(&self, i: usize) -> bool {
        self.state(i) == CheckBoxState::Checked
    }
    pub fn set_checked(&mut self, i: usize, v: bool) {
        self.set_state(
            i,
            if v {
                CheckBoxState::Checked
            } else {
                CheckBoxState::Unchecked
            },
        );
    }
    /// `State[i]`.
    pub fn state(&self, i: usize) -> CheckBoxState {
        self.states
            .get(i)
            .copied()
            .unwrap_or(CheckBoxState::Unchecked)
    }
    pub fn set_state(&mut self, i: usize, s: CheckBoxState) {
        if let Some(st) = self.states.get_mut(i) {
            *st = s;
            self.ctl.invalidate();
        }
    }
    /// `ItemEnabled[i]`.
    pub fn item_enabled(&self, i: usize) -> bool {
        self.enabled_items.get(i).copied().unwrap_or(true)
    }
    pub fn set_item_enabled(&mut self, i: usize, v: bool) {
        if let Some(e) = self.enabled_items.get_mut(i) {
            *e = v;
            self.ctl.invalidate();
        }
    }
    /// `CheckAll(state, allow_grayed, allow_disabled)`.
    pub fn check_all(&mut self, state: CheckBoxState, allow_grayed: bool, allow_disabled: bool) {
        for i in 0..self.items.len() {
            if (allow_disabled || self.item_enabled(i))
                && (allow_grayed || state != CheckBoxState::Grayed)
            {
                self.states[i] = state;
            }
        }
        self.ctl.invalidate();
    }
    /// `ItemIndex`: the item last clicked; -1 for none.
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    pub fn set_item_index(&mut self, i: i32) {
        self.item_index = i.clamp(-1, self.items.len() as i32 - 1);
    }
    /// `Text`: the checked (and grayed) items, separated by `Delimiter`.
    pub fn text(&self) -> String {
        self.items
            .iter()
            .enumerate()
            .filter(|(i, _)| self.state(*i) != CheckBoxState::Unchecked)
            .map(|(_, s)| s.as_str())
            .collect::<Vec<_>>()
            .join(&self.delimiter)
    }
    /// `Toggle(i)`: the next state of item `i` (`OnItemChange`).
    pub fn toggle(&mut self, app: &mut App, i: usize) {
        if i >= self.items.len() || !self.item_enabled(i) {
            return;
        }
        let next = match self.state(i) {
            CheckBoxState::Unchecked => CheckBoxState::Checked,
            CheckBoxState::Checked if self.allow_grayed => CheckBoxState::Grayed,
            _ => CheckBoxState::Unchecked,
        };
        self.set_state(i, next);
        self.item_index = i as i32;
        self.changed(app, i);
    }
    fn changed(&mut self, app: &mut App, i: usize) {
        let mut a = CheckComboItemArgs { index: i };
        crate::fire!(self.on_item_change, app, self, &mut a);
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// The `.rfm` form of `Items`: a line per item, `#1Checked` /
    /// `#1State=2` / `#1Disabled` after it when not the defaults.
    fn item_lines(&self) -> Vec<String> {
        self.items
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut attrs = Vec::new();
                match self.state(i) {
                    CheckBoxState::Checked => attrs.push("Checked".to_string()),
                    CheckBoxState::Grayed => attrs.push("State=2".to_string()),
                    CheckBoxState::Unchecked => {}
                }
                if !self.item_enabled(i) {
                    attrs.push("Disabled".to_string());
                }
                if attrs.is_empty() {
                    s.clone()
                } else {
                    format!("{s}{}{}", crate::comctrls::ITEM_ATTRS, attrs.join(" "))
                }
            })
            .collect()
    }
    fn set_item_lines(&mut self, lines: Vec<String>) {
        let mut items = Vec::new();
        let mut states = Vec::new();
        let mut enabled = Vec::new();
        for l in &lines {
            let (text, attrs) = crate::comctrls::split_item_attrs(l);
            let mut st = CheckBoxState::Unchecked;
            let mut en = true;
            for (k, v) in attrs {
                match k {
                    "Checked" if v != 0 => st = CheckBoxState::Checked,
                    "State" => {
                        st = if v == 2 {
                            CheckBoxState::Grayed
                        } else if v == 1 {
                            CheckBoxState::Checked
                        } else {
                            CheckBoxState::Unchecked
                        }
                    }
                    "Disabled" if v != 0 => en = false,
                    _ => {}
                }
            }
            items.push(text.to_string());
            states.push(st);
            enabled.push(en);
        }
        self.set_items(items);
        self.states = states;
        self.enabled_items = enabled;
    }
    /// Opens (or closes) the check list under the box.
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(l) = self.dropped.take() {
            app.destroy(l);
            self.ctl.invalidate();
            crate::fire!(self.on_close_up, app, self, &mut ());
            return;
        }
        crate::fire!(self.on_drop_down, app, self, &mut ());
        let me = self.ctl.base.id();
        let Some(form) = self.ctl.parent().and_then(|p| app.parent_form(p)) else {
            return;
        };
        let b = self.ctl.bounds();
        let mut p = Point::new(b.left, b.bottom);
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent.filter(|p| *p != form) {
            let Some(pc) = app.control(pid) else { break };
            let o = pc.client_origin();
            let pb = pc.ctl().bounds();
            p = Point::new(p.x + pb.left + o.x, p.y + pb.top + o.y);
            parent = pc.ctl().parent();
        }
        let list = app.create::<CheckListBox>(Some(form));
        let rows = self
            .drop_down_count
            .max(1)
            .min(self.items.len().max(1) as i32);
        let rh = app[list].row_height(app.metrics());
        let cell = app.metrics().character_cell().is_some();
        {
            let l = &mut app[list];
            l.set_items(self.items.to_vec());
            for i in 0..self.items.len() {
                l.set_state(i, self.state(i));
                l.set_item_enabled(i, self.item_enabled(i));
            }
            l.set_allow_grayed(self.allow_grayed);
            l.set_item_index(self.item_index);
            l.ctl.set_bounds(
                p.x,
                p.y + 1,
                b.width(),
                rows * rh + if cell { 0 } else { 4 },
            );
        }
        app.set_parent(list.id(), Some(form));
        // A click on the box toggles it (`OnClickCheck`); one on the text
        // toggles too, as in a check combo the whole row is the box.
        let boxed = std::rc::Rc::new(std::cell::Cell::new(false));
        let b1 = boxed.clone();
        app[list].on_click_check.set(move |app, sender, a| {
            b1.set(true);
            let st = sender
                .as_any()
                .downcast_ref::<CheckListBox>()
                .map_or(CheckBoxState::Unchecked, |l| l.state(a.index));
            sync_from_list(app, me, a.index, st);
        });
        app[list].on_item_click.set(move |app, sender, a| {
            if boxed.replace(false) {
                return;
            }
            let Some(l) = sender.as_any_mut().downcast_mut::<CheckListBox>() else {
                return;
            };
            if !l.item_enabled(a.index) {
                return;
            }
            let next = match l.state(a.index) {
                CheckBoxState::Unchecked => CheckBoxState::Checked,
                CheckBoxState::Checked if l.allow_grayed => CheckBoxState::Grayed,
                _ => CheckBoxState::Unchecked,
            };
            l.set_state(a.index, next);
            sync_from_list(app, me, a.index, next);
        });
        let close = move |app: &mut App, id: ComponentId| {
            app.defer_until_back(id, move |app| {
                if !app.exists(id) {
                    return;
                }
                app.destroy(id);
                if let Some(cb) = app.get_mut::<CheckComboBox>(me)
                    && cb.dropped == Some(id)
                {
                    cb.dropped = None;
                    cb.ctl.invalidate();
                    app.with_taken_as::<CheckComboBox, _>(me, |app, cb| {
                        crate::fire!(cb.on_close_up, app, cb, &mut ())
                    });
                }
                app.set_focus(me);
            });
        };
        app[list].ctl.on_key_down.set(move |app, sender, a| {
            if matches!(a.key, Some(VirtualKey::ESCAPE | VirtualKey::RETURN)) {
                a.key = None;
                close(app, sender.base().id());
            }
        });
        app[list]
            .ctl
            .on_exit
            .set(move |app, sender, _| close(app, sender.base().id()));
        self.dropped = Some(list.id());
        self.ctl.invalidate();
        app.set_focus(list.id());
    }
}

/// Copies item `i`'s state from the dropped list back to combo `me` and
/// fires its `OnItemChange`.
fn sync_from_list(app: &mut App, me: ComponentId, i: usize, st: CheckBoxState) {
    app.with_taken_as::<CheckComboBox, _>(me, |app, cb| {
        if cb.state(i) != st {
            cb.set_state(i, st);
            cb.item_index = i as i32;
            cb.changed(app, i);
        }
    });
}

crate::impl_component!(CheckComboBox, class = "CheckComboBox", control = ctl);
impl Component for CheckComboBox {}

impl Control for CheckComboBox {
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(key, VirtualKey::UP | VirtualKey::DOWN | VirtualKey::SPACE)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.items.len() as i32;
        match args.key {
            Some(VirtualKey::DOWN) if args.shift.contains(ShiftKey::Alt) => self.drop_down(app),
            Some(VirtualKey(0x73)) => self.drop_down(app), // F4
            Some(VirtualKey::DOWN) if n > 0 => self.item_index = (self.item_index + 1).min(n - 1),
            Some(VirtualKey::UP) if n > 0 => self.item_index = (self.item_index - 1).max(0),
            Some(VirtualKey::SPACE) if self.item_index >= 0 => {
                let i = self.item_index as usize;
                self.toggle(app, i);
            }
            _ => return,
        }
        self.ctl.invalidate();
        args.key = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            app.set_focus(self.ctl.base.id());
            self.drop_down(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let area = crate::maskedit::paint_edit_box(c, w, h, info);
        let cell = c.character_cell().is_some();
        let text_r = Rect::new(
            area.left,
            area.top,
            w - if cell { 2 } else { 18 },
            area.bottom,
        );
        let fg = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let t = fit_text(c, &self.text(), text_r.width().max(0), &info.font);
        c.text_rect(
            text_r,
            &t,
            &info.font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        paint_arrow(c, w, h, area.top, &info.font, self.dropped.is_some());
    }
}

crate::published! {
    impl CheckComboBox {
        @base ctl;
        Items: Strings { get(s) s.item_lines(); set(s, v) s.set_item_lines(v); }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        AllowGrayed: Bool (allow_grayed, set_allow_grayed);
        Delimiter: Str { get(s) s.delimiter.clone(); set(s, v) s.set_delimiter(v); }
        DropDownCount: Int (drop_down_count, set_drop_down_count);
        OnItemChange: Event (on_item_change);
        OnChange: Event (on_change);
        OnDropDown: Event (on_drop_down);
        OnCloseUp: Event (on_close_up);
    }
}

/// Registers `ComboBoxEx`, `CheckComboBox` and their argument types.
pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<ComboBoxEx>();
    classes.register::<ImageListBox>();
    classes.register::<CheckComboBox>();
    crate::event::register_args_type::<CheckComboItemArgs>("ccl::comboex::CheckComboItemArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_combo_text_lists_the_checked_items() {
        let mut app = App::headless();
        let cb = app.create::<CheckComboBox>(None);
        app[cb].set_items(vec!["Red".into(), "Green".into(), "Blue".into()]);
        app[cb].set_checked(0, true);
        app[cb].set_checked(2, true);
        assert_eq!(app[cb].text(), "Red, Blue");
        app[cb].set_delimiter(";");
        assert_eq!(app[cb].text(), "Red;Blue");
        let lines = app[cb].item_lines();
        let mut other = CheckComboBox::default();
        other.set_item_lines(lines);
        assert!(other.checked(0) && !other.checked(1) && other.checked(2));
    }

    #[test]
    fn combo_ex_keys_select_items() {
        let mut app = App::headless();
        let cb = app.create::<ComboBoxEx>(None);
        app[cb].add_item("One", 0, -1, 0, 1);
        app[cb].add_item("Two", 1, -1, 1, 2);
        app.with_taken_as::<ComboBoxEx, _>(cb, |app, c| {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::DOWN),
                    shift: ShiftState::empty(),
                },
            )
        });
        assert_eq!(app[cb].item_index(), 0);
        assert_eq!(app[cb].text(), "One");
        app[cb].set_text("two");
        assert_eq!(app[cb].item_index(), 1);
    }
}
