//! `ComboBox`.

use super::*;
use crate::ownerdraw::{DrawItemArgs, MeasureItemArgs, OwnerDrawState, PaintEvent};

// ---------------------------------------------------------------------------
// ComboBox
// ---------------------------------------------------------------------------

/// [`Message::User`] id a widgetset sends to a [`ComboBox`] when its native
/// list dropped down (`wparam` 1) or closed up (`wparam` 0).
pub const CB_NATIVE_DROPPED_DOWN: u32 = 0x8000_0102;

crate::ccl_enum! {
    pub enum ComboBoxStyle {
        DropDown => "csDropDown",
        Simple => "csSimple",
        DropDownList => "csDropDownList",
        OwnerDrawFixed => "csOwnerDrawFixed",
        OwnerDrawVariable => "csOwnerDrawVariable",
    }
}

crate::ccl_enum! {
    /// `CharCase` of a combo box's text (`TEditCharCase`).
    pub enum ComboCharCase {
        Normal => "ecNormal",
        UpperCase => "ecUpperCase",
        LowerCase => "ecLowerCase",
    }
}

/// `ComboBox`: an edit with a drop-down list.
#[derive(Debug)]
pub struct ComboBox {
    pub ctl: ControlBase,
    items: Strings,
    item_index: i32,
    pub style: ComboBoxStyle,
    pub drop_down_count: i32,
    pub(crate) sorted: bool,
    pub(crate) dropped_down: bool,
    pub(crate) caret: usize,
    pub(crate) auto_complete: bool,
    pub(crate) auto_drop_down: bool,
    pub(crate) auto_close_up: bool,
    pub(crate) read_only: bool,
    pub(crate) max_length: i32,
    pub(crate) text_hint: String,
    pub(crate) char_case: ComboCharCase,
    pub(crate) drop_down_width: i32,
    pub(crate) item_height: i32,
    /// The selected part of the text, in characters.
    sel_start: usize,
    sel_length: usize,
    /// The selection changed in the model: the widgetset applies it to the
    /// native edit on the next sync.
    pub(crate) sel_pending: std::cell::Cell<bool>,
    /// The drop-down list of an owner-draw combo box.
    popup: Option<ComponentId>,
    pub on_change: Event<()>,
    pub on_select: Event<()>,
    pub on_drop_down: Event<()>,
    pub on_close_up: Event<()>,
    /// `OnGetItems`: fired before the list drops down (fill `Items` late).
    pub on_get_items: Event<()>,
    /// `OnDrawItem` (`csOwnerDrawFixed` / `csOwnerDrawVariable`).
    pub on_draw_item: PaintEvent<DrawItemArgs>,
    /// `OnMeasureItem` (`csOwnerDrawVariable`).
    pub on_measure_item: PaintEvent<MeasureItemArgs>,
}

impl Default for ComboBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(100, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ComboBox {
            ctl,
            items: Strings::new(),
            item_index: -1,
            style: ComboBoxStyle::DropDown,
            drop_down_count: 8,
            sorted: false,
            dropped_down: false,
            caret: 0,
            auto_complete: true,
            auto_drop_down: false,
            auto_close_up: false,
            read_only: false,
            max_length: 0,
            text_hint: String::new(),
            char_case: ComboCharCase::Normal,
            drop_down_width: 0,
            item_height: 0,
            sel_start: 0,
            sel_length: 0,
            sel_pending: std::cell::Cell::new(false),
            popup: None,
            on_change: Event::new(),
            on_select: Event::new(),
            on_drop_down: Event::new(),
            on_close_up: Event::new(),
            on_get_items: Event::new(),
            on_draw_item: PaintEvent::new(),
            on_measure_item: PaintEvent::new(),
        }
    }
}

/// How many characters of `item` the lowercased prefix `low` covers, when
/// `item` starts with it (case ignored).  Counted in `item`: lowercasing
/// may change the number of characters (`İ` is two lowercased), and a
/// character the prefix ends inside of counts as covered.
fn prefix_len(item: &str, low: &[char]) -> Option<usize> {
    let mut k = 0;
    for (i, c) in item.chars().enumerate() {
        if k >= low.len() {
            return Some(i);
        }
        for lc in c.to_lowercase() {
            if k < low.len() {
                if lc != low[k] {
                    return None;
                }
                k += 1;
            }
        }
    }
    (k >= low.len()).then(|| item.chars().count())
}

impl ComboBox {
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// `Items` for changing; see [`ListItems`] for how `ItemIndex` follows
    /// inserted and deleted items (the text is left alone).
    pub fn items_mut(&mut self) -> ListItems<'_> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        ListItems {
            items: &mut self.items,
            item_index: &mut self.item_index,
            selected: None,
            sorted: self.sorted,
        }
    }
    pub fn text(&self) -> &str {
        self.ctl.text()
    }
    /// Sets the text; selects the matching item if there is one.
    pub fn set_text(&mut self, s: impl Into<String>) {
        let s = self.cased(&s.into());
        self.item_index = self.items.index_of(&s).map_or(-1, |i| i as i32);
        self.caret = s.chars().count();
        self.sel_start = self.caret;
        self.sel_length = 0;
        self.ctl.set_text(s);
        self.ctl.mark_dirty(Dirty::CONTENT);
    }
    /// `ItemIndex`; `-1` when no item is selected.
    pub fn item_index(&self) -> i32 {
        if self.item_index >= 0 && (self.item_index as usize) < self.items.count() {
            self.item_index
        } else {
            -1
        }
    }
    /// Selects an item and copies it into the text.
    pub fn set_item_index(&mut self, i: i32) {
        let i = if i < 0 || i as usize >= self.items.count() {
            -1
        } else {
            i
        };
        self.item_index = i;
        let text = if i >= 0 {
            self.items.get(i as usize).unwrap_or("").to_string()
        } else {
            String::new()
        };
        self.caret = text.chars().count();
        self.sel_start = self.caret;
        self.sel_length = 0;
        self.ctl.set_text(text);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    crate::property! {
        /// `Style`: editable drop-down, simple list, pick-only list, or an
        /// owner-drawn pick-only list.
        style, set_style: ComboBoxStyle => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `DropDownCount`: how many rows the drop-down list shows.
        drop_down_count, set_drop_down_count: i32 => Dirty::BOUNDS;
        /// `AutoComplete`: typing completes the text from the items.
        auto_complete, set_auto_complete: bool;
        /// `AutoDropDown`: typing opens the list.
        auto_drop_down, set_auto_drop_down: bool;
        /// `AutoCloseUp`: choosing an item with the keys closes the list.
        auto_close_up, set_auto_close_up: bool;
        /// `ReadOnly`: the text cannot be typed (an item can still be picked).
        read_only, set_read_only: bool => Dirty::CONTENT | Dirty::PAINT;
        /// `MaxLength`: the most characters that can be typed (0: no limit).
        max_length, set_max_length: i32 => Dirty::CONTENT;
        /// `CharCase`: typed text is turned to upper or lower case.
        char_case, set_char_case: ComboCharCase => Dirty::CONTENT | Dirty::PAINT;
        /// `DropDownWidth`: the width of the list (0: the box's width).
        drop_down_width, set_drop_down_width: i32 => Dirty::CONTENT;
        /// `ItemHeight`: the height of a list row (owner draw; 0: the font's).
        item_height, set_item_height: i32 => Dirty::CONTENT | Dirty::PAINT;
    }
    /// `Sorted`: keep the items in alphabetical order (sorts them now).
    pub fn sorted(&self) -> bool {
        self.sorted
    }
    pub fn set_sorted(&mut self, v: bool) {
        self.sorted = v;
        if v {
            super::listbox::sort_keeping(&mut self.items, &mut self.item_index, None);
        }
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
    }
    /// `TextHint`: shown grayed while the text is empty.
    pub fn text_hint(&self) -> &str {
        &self.text_hint
    }
    pub fn set_text_hint(&mut self, s: impl Into<String>) {
        self.text_hint = s.into();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `DroppedDown`: the list is open.
    pub fn dropped_down(&self) -> bool {
        self.dropped_down
    }
    /// `DroppedDown := v`: opens or closes the list.
    pub fn set_dropped_down(&mut self, v: bool) {
        if v != self.dropped_down {
            self.dropped_down = v;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn selected_text(&self) -> Option<&str> {
        if self.item_index() < 0 {
            None
        } else {
            self.items.get(self.item_index() as usize)
        }
    }
    /// `SelStart`: where the selection (or the caret) is, in characters.
    pub fn sel_start(&self) -> usize {
        self.sel_start.min(self.ctl.text().chars().count())
    }
    /// `SelLength`.
    pub fn sel_length(&self) -> usize {
        self.sel_length.min(
            self.ctl
                .text()
                .chars()
                .count()
                .saturating_sub(self.sel_start()),
        )
    }
    /// `SelText`: the selected part of the text.
    pub fn sel_text(&self) -> String {
        self.ctl
            .text()
            .chars()
            .skip(self.sel_start())
            .take(self.sel_length())
            .collect()
    }
    /// `SelStart := start; SelLength := length`.
    pub fn set_sel(&mut self, start: usize, length: usize) {
        let n = self.ctl.text().chars().count();
        self.sel_start = start.min(n);
        self.sel_length = length.min(n - self.sel_start);
        self.caret = self.sel_start + self.sel_length;
        self.sel_pending.set(true);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// `SelText := s`: replaces the selection.
    pub fn set_sel_text(&mut self, s: &str) {
        let mut chars: Vec<char> = self.ctl.text().chars().collect();
        let (a, n) = (self.sel_start(), self.sel_length());
        let ins: Vec<char> = self.cased(s).chars().collect();
        chars.splice(a..a + n, ins.iter().copied());
        self.ctl.text = chars.into_iter().collect();
        self.item_index = self.items.index_of(&self.ctl.text).map_or(-1, |i| i as i32);
        self.set_sel(a + ins.len(), 0);
        self.ctl.mark_dirty(Dirty::TEXT);
    }
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        let n = self.ctl.text().chars().count();
        self.set_sel(0, n);
    }
    fn cased(&self, s: &str) -> String {
        match self.char_case {
            ComboCharCase::Normal => s.to_string(),
            ComboCharCase::UpperCase => s.to_uppercase(),
            ComboCharCase::LowerCase => s.to_lowercase(),
        }
    }
    fn owner_draw(&self) -> bool {
        matches!(
            self.style,
            ComboBoxStyle::OwnerDrawFixed | ComboBoxStyle::OwnerDrawVariable
        )
    }
    fn select_and_notify(&mut self, app: &mut App, i: i32) {
        self.item_index = self.item_index();
        if i != self.item_index {
            self.set_item_index(i);
            crate::fire!(self.on_select, app, self, &mut ());
            crate::fire!(self.on_change, app, self, &mut ());
        }
        if self.auto_close_up && self.dropped_down {
            self.close_up(app);
        }
    }
    fn editable(&self) -> bool {
        matches!(self.style, ComboBoxStyle::DropDown | ComboBoxStyle::Simple)
    }
    /// The first item that starts with `prefix` (case ignored), and how
    /// many of its characters the prefix covers.
    fn completion(&self, prefix: &str) -> Option<(usize, usize)> {
        if prefix.is_empty() {
            return None;
        }
        let low: Vec<char> = prefix.chars().flat_map(char::to_lowercase).collect();
        self.items
            .iter()
            .enumerate()
            .find_map(|(i, s)| prefix_len(s, &low).map(|n| (i, n)))
    }
    /// `AutoComplete` after typing `typed`: completes from the first
    /// matching item and selects the added part.  Whether it did.
    fn complete(&mut self, typed: &str) -> bool {
        if !self.auto_complete || !self.editable() {
            return false;
        }
        let Some((i, covered)) = self.completion(typed) else {
            return false;
        };
        let item = self.items.get(i).unwrap_or("").to_string();
        let n = typed.chars().count();
        // The typed characters keep their case; the rest comes from the item
        // (past the characters the typed ones stand for: lowercasing may
        // change their number, `İ`).
        let text: String = typed.chars().chain(item.chars().skip(covered)).collect();
        let total = text.chars().count();
        self.ctl.text = text;
        self.item_index = self.items.index_of(&self.ctl.text).map_or(-1, |i| i as i32);
        self.set_sel(n, total - n);
        true
    }
    /// Opens the list: `OnGetItems`, `OnDropDown`, and for an owner-draw
    /// combo box its own drop-down.
    /// Drops the list down (a character-cell screen opens its popup list).
    pub fn drop_down(&mut self, app: &mut App) {
        crate::fire!(self.on_get_items, app, self, &mut ());
        self.set_dropped_down(true);
        crate::fire!(self.on_drop_down, app, self, &mut ());
        // A character-cell widgetset has no native list to drop: it uses the popup list.
        if self.owner_draw() || app.metrics().character_cell().is_some() {
            self.open_popup(app);
        }
    }
    fn close_up(&mut self, app: &mut App) {
        if let Some(p) = self.popup.take() {
            app.destroy(p);
        }
        self.set_dropped_down(false);
        crate::fire!(self.on_close_up, app, self, &mut ());
    }
    fn open_popup(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        let anchor = Rect::bounds(
            0,
            0,
            if self.drop_down_width > 0 {
                self.drop_down_width
            } else {
                self.ctl.width()
            },
            self.ctl.height(),
        );
        let list = super::listbox::drop_down_list_ex(
            app,
            &self.ctl,
            anchor,
            self.items.to_vec(),
            self.item_index(),
            self.drop_down_count,
            move |app, picked| {
                app.with_taken_as::<ComboBox, _>(me, |app, cb| {
                    cb.popup = None;
                    if let Some(i) = picked {
                        cb.select_and_notify(app, i);
                    }
                    if cb.dropped_down {
                        cb.set_dropped_down(false);
                        crate::fire!(cb.on_close_up, app, cb, &mut ());
                    }
                });
            },
        );
        let Some(list) = list else { return };
        let l = &mut app[list];
        l.item_height = self.item_height;
        if self.style == ComboBoxStyle::OwnerDrawVariable {
            l.style = super::listbox::ListBoxStyle::OwnerDrawVariable;
        }
        // The list's items draw (and measure) through the combo box's
        // handlers, with the combo box as the sender.
        l.on_draw_item.add(move |app, _, c, a| {
            if let Some(cb) = app.get::<ComboBox>(me) {
                cb.on_draw_item.fire(app, cb, c, a);
            }
        });
        l.on_measure_item.add(move |app, _, c, a| {
            if let Some(cb) = app.get::<ComboBox>(me) {
                cb.on_measure_item.fire(app, cb, c, a);
            }
        });
        self.popup = Some(list.id());
    }
    /// The drop-down list of an owner-draw combo box while it is open.
    pub fn popup_list(&self) -> Option<ComponentId> {
        self.popup
    }
    /// Removes the selection from the text (before typing over it).
    fn delete_selection(&mut self) -> bool {
        let n = self.sel_length();
        if n == 0 {
            return false;
        }
        let a = self.sel_start();
        let mut chars: Vec<char> = self.ctl.text().chars().collect();
        chars.drain(a..a + n);
        self.ctl.text = chars.into_iter().collect();
        self.caret = a;
        self.sel_start = a;
        self.sel_length = 0;
        true
    }
    fn text_edited(&mut self, app: &mut App) {
        self.item_index = self.items.index_of(&self.ctl.text).map_or(-1, |i| i as i32);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn paint_face(&self, app: Option<&App>, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        let (arrow_w, inner);
        if material {
            crate::visuals::ml::field(
                c,
                r,
                info.enabled,
                info.focused || self.dropped_down,
                self.ctl.mouse_over,
                false,
                info.color,
            );
            arrow_w = 40;
            inner = Rect::new(r.left + 16, r.top + 2, r.right - arrow_w, r.bottom - 2);
        } else {
            c.fill_rect(
                r,
                if info.enabled {
                    info.color
                } else {
                    Color::BTN_FACE
                },
            );
            bevel(c, r, false);
            arrow_w = c.text_width("v", &info.font) + 4;
            inner = framed_inner(c, Rect::new(r.left, r.top, r.right - arrow_w, r.bottom));
        }
        let color = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let mut handled = false;
        if self.owner_draw()
            && let Some(app) = app
            && self.item_index() >= 0
        {
            let mut a = DrawItemArgs {
                index: self.item_index(),
                rect: inner,
                state: OwnerDrawState {
                    selected: info.focused,
                    focused: info.focused,
                    disabled: !info.enabled,
                    ..Default::default()
                },
                handled: false,
            };
            if info.focused {
                c.fill_rect(inner, Color::HIGHLIGHT);
            }
            self.on_draw_item.fire(app, self, c, &mut a);
            handled = a.handled;
        }
        if !handled {
            if self.ctl.text().is_empty() && !info.focused && !self.text_hint.is_empty() {
                c.text_rect(
                    inner,
                    &self.text_hint,
                    &info.font,
                    Color::GRAY_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            } else {
                c.text_rect(
                    inner,
                    self.ctl.text(),
                    &info.font,
                    color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        let arrow = Rect::new(r.right - arrow_w, r.top, r.right, r.bottom);
        if material {
            let col = if info.enabled {
                crate::visuals::ml::on_variant()
            } else {
                crate::visuals::ml::disabled(crate::visuals::ml::on_surface(), info.color)
            };
            crate::visuals::ml::chevron(
                c,
                arrow.left + arrow_w / 2,
                i32::midpoint(r.top, r.bottom),
                10,
                self.dropped_down,
                2,
                col,
            );
        } else {
            c.text_rect(
                framed_inner(c, arrow.inflate(0, 0)).union(&Rect::new(
                    arrow.left,
                    inner.top,
                    arrow.right,
                    inner.bottom,
                )),
                if self.dropped_down { "^" } else { "v" },
                &info.font,
                Color::BTN_TEXT,
                Alignment::RightJustify,
                TextLayout::Center,
            );
        }
        if info.focused && self.editable() {
            let prefix: String = self.ctl.text().chars().take(self.caret).collect();
            let x = inner.left + c.text_width(&prefix, &info.font);
            let th = c.text_height(&info.font);
            let y = inner.top + (inner.height() - th) / 2;
            c.line(
                Point::new(x, y),
                Point::new(x, y + th - 1),
                Color::WINDOW_TEXT,
                crate::graphics::PenStyle::Solid,
            );
        }
    }
}

crate::impl_component!(ComboBox, class = "ComboBox", control = ctl);

impl Component for ComboBox {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

#[cfg(feature = "binding")]
impl crate::binding::ListTarget for ComboBox {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        super::listbox::fill_bound(self.items_mut(), items);
    }
    fn bound_index(&self) -> Option<usize> {
        usize::try_from(self.item_index())
            .ok()
            .map(|i| self.items.object(i) as usize)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let i = row.and_then(|r| self.items.index_of_object(r as u64));
        self.set_item_index(i.map_or(-1, |i| i as i32));
    }
}

impl Control for ComboBox {
    fn drop_down_state(&self) -> Option<bool> {
        Some(self.dropped_down)
    }
    fn data_value(&self) -> Option<String> {
        Some(self.text().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        match self.items().iter().position(|s| s == value) {
            Some(i) => self.set_item_index(i as i32),
            None => self.set_text(value),
        }
    }
    fn native_kind(&self) -> NativeKind {
        if self.owner_draw() {
            NativeKind::Custom
        } else {
            NativeKind::ComboBox
        }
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
        ) || (self.dropped_down && matches!(key, VirtualKey::RETURN | VirtualKey::ESCAPE))
            || (self.editable() && is_text_editing_key(key, shift))
    }
    fn text_changed(&mut self, app: &mut App) {
        if self.ctl.base.is_loading() {
            return;
        }
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn native_text_changed(&mut self, app: &mut App, text: String) {
        if self.ctl.text == text {
            return;
        }
        // What was there before, without the selected (completed) part:
        // typing that adds to it completes.
        let old: Vec<char> = self.ctl.text.chars().collect();
        let (a, n) = (self.sel_start().min(old.len()), self.sel_length());
        let base: String = old[..a]
            .iter()
            .chain(old[(a + n).min(old.len())..].iter())
            .collect();
        let cased = self.cased(&text);
        let grew = cased.chars().count() > base.chars().count() && cased.starts_with(&base);
        self.ctl.text = cased.clone();
        self.caret = cased.chars().count();
        self.sel_start = self.caret;
        self.sel_length = 0;
        if cased != text {
            self.ctl.mark_dirty(Dirty::TEXT);
            self.sel_pending.set(true);
        }
        if grew && self.complete(&cased) {
            self.ctl.mark_dirty(Dirty::TEXT | Dirty::CONTENT);
        } else {
            self.item_index = self.items.index_of(&self.ctl.text).map_or(-1, |i| i as i32);
        }
        if self.auto_drop_down && !self.dropped_down {
            self.drop_down(app);
        }
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn native_selection_changed(&mut self, app: &mut App, index: i32) {
        self.select_and_notify(app, index);
    }
    fn user_message(&mut self, app: &mut App, args: &mut UserArgs) {
        if args.id == CB_NATIVE_DROPPED_DOWN {
            let open = args.wparam != 0;
            if open != self.dropped_down {
                // The native list is already in that state: no sync needed.
                self.dropped_down = open;
                self.ctl.invalidate();
                if open {
                    crate::fire!(self.on_get_items, app, self, &mut ());
                    crate::fire!(self.on_drop_down, app, self, &mut ());
                } else {
                    crate::fire!(self.on_close_up, app, self, &mut ());
                }
            }
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left && (args.x >= self.ctl.width() - 16 || !self.editable())
        {
            if self.popup.is_some_and(|p| app.exists(p))
                || (self.dropped_down && !self.owner_draw())
            {
                self.close_up(app);
            } else {
                self.popup = None;
                self.dropped_down = false;
                self.drop_down(app);
            }
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        self.item_index = self.item_index();
        // The text may have been set through `ctl` (the `Text` property)
        // without moving the caret: Backspace / Delete index by it.
        self.caret = self.caret.min(self.ctl.text().chars().count());
        let n = self.items.count() as i32;
        let typing = self.editable() && !self.read_only;
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        match key {
            VirtualKey::DOWN if args.shift.contains(ShiftKey::Alt) => {
                if !self.dropped_down {
                    self.drop_down(app);
                }
            }
            VirtualKey(0x73) => {
                // F4
                if self.dropped_down {
                    self.close_up(app)
                } else {
                    self.drop_down(app)
                }
            }
            VirtualKey::DOWN if n > 0 => {
                self.select_and_notify(app, (self.item_index + 1).min(n - 1))
            }
            VirtualKey::UP if n > 0 => self.select_and_notify(app, (self.item_index - 1).max(0)),
            VirtualKey::HOME if !self.editable() && n > 0 => self.select_and_notify(app, 0),
            VirtualKey::END if !self.editable() && n > 0 => self.select_and_notify(app, n - 1),
            VirtualKey::RETURN | VirtualKey::ESCAPE if self.dropped_down => self.close_up(app),
            VirtualKey(0x41) if ctrl && self.editable() => self.select_all(),
            VirtualKey::LEFT if self.editable() => {
                self.caret = self.caret.saturating_sub(1);
                self.sel_start = self.caret;
                self.sel_length = 0;
            }
            VirtualKey::RIGHT if self.editable() => {
                self.caret = (self.caret + 1).min(self.ctl.text().chars().count());
                self.sel_start = self.caret;
                self.sel_length = 0;
            }
            VirtualKey::HOME if self.editable() => self.set_sel(0, 0),
            VirtualKey::END if self.editable() => {
                let n = self.ctl.text().chars().count();
                self.set_sel(n, 0);
            }
            VirtualKey::BACK if typing && (self.sel_length() > 0 || self.caret > 0) => {
                if !self.delete_selection() {
                    let mut chars: Vec<char> = self.ctl.text().chars().collect();
                    chars.remove(self.caret - 1);
                    self.caret -= 1;
                    self.sel_start = self.caret;
                    self.ctl.text = chars.into_iter().collect();
                }
                self.text_edited(app);
            }
            VirtualKey::DELETE
                if typing
                    && (self.sel_length() > 0 || self.caret < self.ctl.text().chars().count()) =>
            {
                if !self.delete_selection() {
                    let mut chars: Vec<char> = self.ctl.text().chars().collect();
                    chars.remove(self.caret);
                    self.ctl.text = chars.into_iter().collect();
                }
                self.text_edited(app);
            }
            _ => return,
        }
        args.key = None;
        self.ctl.invalidate();
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        if self.auto_drop_down && !self.dropped_down {
            self.drop_down(app);
        }
        if !self.editable() {
            // Jump to the first item starting with the character.
            let lower = ch.to_lowercase().to_string();
            if let Some(i) = self
                .items
                .iter()
                .position(|s| s.to_lowercase().starts_with(&lower))
            {
                self.select_and_notify(app, i as i32);
            }
            args.ch = None;
            return;
        }
        args.ch = None;
        if self.read_only {
            return;
        }
        self.delete_selection();
        let mut chars: Vec<char> = self.ctl.text().chars().collect();
        if self.max_length > 0 && chars.len() >= self.max_length as usize {
            return;
        }
        let at = self.caret.min(chars.len());
        let typed: Vec<char> = self.cased(&ch.to_string()).chars().collect();
        let at_end = at == chars.len();
        chars.splice(at..at, typed.iter().copied());
        self.caret = at + typed.len();
        self.sel_start = self.caret;
        self.ctl.text = chars.into_iter().collect();
        if at_end {
            let text = self.ctl.text.clone();
            self.complete(&text);
        }
        self.text_edited(app);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_face(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_face(Some(app), c, info);
    }
    fn handles_edit_commands(&self) -> bool {
        self.editable()
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        let sel = self.sel_length() > 0;
        match cmd {
            EditCommand::Copy => sel,
            EditCommand::Cut | EditCommand::Delete => sel && !self.read_only,
            EditCommand::Paste => !self.read_only,
            EditCommand::SelectAll => !self.ctl.text().is_empty(),
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        if !self.editable() || !self.edit_command_enabled(cmd) {
            return false;
        }
        match cmd {
            EditCommand::Copy => app.set_clipboard_text(&self.sel_text()),
            EditCommand::Cut => {
                app.set_clipboard_text(&self.sel_text());
                self.set_sel_text("");
                self.text_edited(app);
            }
            EditCommand::Delete => {
                self.set_sel_text("");
                self.text_edited(app);
            }
            EditCommand::Paste => {
                let t = app.clipboard_text();
                self.set_sel_text(t.lines().next().unwrap_or(""));
                self.text_edited(app);
            }
            EditCommand::SelectAll => self.select_all(),
            _ => return false,
        }
        true
    }
}

crate::published! {
    impl ComboBox {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Style: Ident (style, set_style);
        Items: Strings { get(s) s.items.to_vec(); set(s, v) s.items_mut().set_from_vec(v); }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        Text: Str { get(s) s.ctl.text().to_string(); set(s, v) s.set_text(v); }
        DropDownCount: Int (drop_down_count, set_drop_down_count);
        Sorted: Bool (sorted, set_sorted);
        AutoComplete: Bool (auto_complete, set_auto_complete);
        AutoDropDown: Bool (auto_drop_down, set_auto_drop_down);
        AutoCloseUp: Bool (auto_close_up, set_auto_close_up);
        ReadOnly: Bool (read_only, set_read_only);
        MaxLength: Int (max_length, set_max_length);
        CharCase: Ident (char_case, set_char_case);
        TextHint: Str { get(s) s.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        DropDownWidth: Int (drop_down_width, set_drop_down_width);
        ItemHeight: Int (item_height, set_item_height);
        OnChange: Event (on_change);
        OnSelect: Event (on_select);
        OnDropDown: Event (on_drop_down);
        OnCloseUp: Event (on_close_up);
        OnGetItems: Event (on_get_items);
        OnDrawItem: Event (on_draw_item);
        OnMeasureItem: Event (on_measure_item);
    }
}

/// Registers this module's classes and event argument types.
pub(crate) fn register_combobox_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
}

#[cfg(test)]
mod tests {
    use super::prefix_len;

    #[test]
    fn completion_counts_the_item_characters() {
        let low = |s: &str| {
            s.chars()
                .flat_map(char::to_lowercase)
                .collect::<Vec<char>>()
        };
        assert_eq!(prefix_len("Apple", &low("AP")), Some(2));
        assert_eq!(prefix_len("Apple", &low("x")), None);
        assert_eq!(prefix_len("Ap", &low("apple")), None);
        // `İ` lowercases to two characters: typed as `İ` it covers one.
        assert_eq!(prefix_len("İstanbul", &low("İs")), Some(2));
        assert_eq!(prefix_len("İstanbul", &low("i")), Some(1));
    }
}
