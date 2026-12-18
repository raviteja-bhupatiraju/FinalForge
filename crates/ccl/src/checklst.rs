//! `CheckListBox` (Lazarus `checklst.pas`): a list box with a check box
//! on every item.

use crate::app::App;
use crate::component::Component;
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics, fit_text};
use crate::messages::*;
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};
use crate::stdctrls::{CheckBoxState, ListBoxStyle};
use crate::strings::Strings;
use crate::types::*;

/// `OnClickCheck` / `OnItemClick`.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckItemArgs {
    pub index: usize,
}

/// `CheckListBox`.
#[derive(Debug)]
pub struct CheckListBox {
    pub ctl: ControlBase,
    items: Strings,
    states: Vec<CheckBoxState>,
    enabled_items: Vec<bool>,
    /// `Header[i]`: a heading row, not checkable or selectable.
    headers: Vec<bool>,
    /// The selection flags of a `MultiSelect` list.
    selected: Vec<bool>,
    item_index: i32,
    top: usize,
    pub(crate) allow_grayed: bool,
    pub(crate) item_height: i32,
    pub(crate) multi_select: bool,
    pub(crate) sorted: bool,
    /// `Style`: `lbOwnerDrawFixed` fires `OnDrawItem` for the text part.
    pub style: ListBoxStyle,
    pub(crate) header_color: Color,
    pub(crate) header_background_color: Color,
    /// `OnDrawItem` (`Style` owner draw): the text area right of the box.
    pub on_draw_item: PaintEvent<DrawItemArgs>,
    pub on_click_check: Event<CheckItemArgs>,
    pub on_item_click: Event<CheckItemArgs>,
    pub on_selection_change: Event<()>,
}

impl Default for CheckListBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 97);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        CheckListBox {
            ctl,
            items: Strings::new(),
            states: Vec::new(),
            enabled_items: Vec::new(),
            headers: Vec::new(),
            selected: Vec::new(),
            item_index: -1,
            top: 0,
            allow_grayed: false,
            item_height: 17,
            multi_select: false,
            sorted: false,
            style: ListBoxStyle::Standard,
            header_color: Color::HIGHLIGHT_TEXT,
            header_background_color: Color::HIGHLIGHT,
            on_draw_item: PaintEvent::new(),
            on_click_check: Event::new(),
            on_item_click: Event::new(),
            on_selection_change: Event::new(),
        }
    }
}

impl CheckListBox {
    crate::property! {
        /// `AllowGrayed`: a click cycles an item through the grayed state too.
        allow_grayed, set_allow_grayed: bool;
        /// `ItemHeight`: the least height of a row.
        item_height, set_item_height: i32 => Dirty::PAINT;
        /// `MultiSelect`: Ctrl+click selects several items.
        multi_select, set_multi_select: bool => Dirty::PAINT;
        /// `Style`.
        style, set_style: ListBoxStyle => Dirty::PAINT;
        /// `HeaderColor`: the text of header items.
        header_color, set_header_color: Color => Dirty::PAINT;
        /// `HeaderBackgroundColor`: the background of header items.
        header_background_color, set_header_background_color: Color => Dirty::PAINT;
    }
    /// `Sorted`: keep the items in alphabetical order (their states move
    /// with them).
    pub fn sorted(&self) -> bool {
        self.sorted
    }
    pub fn set_sorted(&mut self, v: bool) {
        self.sorted = v;
        if v {
            self.sort();
        }
    }
    /// Sorts the items (case ignored); check states, headers, enabled
    /// flags and the selection move with their items.
    pub fn sort(&mut self) {
        let n = self.items.len();
        self.fill_flags();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|i| self.items.get(*i).unwrap_or("").to_lowercase());
        let items: Vec<String> = order
            .iter()
            .map(|i| self.items.get(*i).unwrap_or("").to_string())
            .collect();
        let objects: Vec<u64> = order.iter().map(|i| self.items.object(*i)).collect();
        self.states = order.iter().map(|i| self.states[*i]).collect();
        self.enabled_items = order.iter().map(|i| self.enabled_items[*i]).collect();
        self.headers = order.iter().map(|i| self.headers[*i]).collect();
        self.selected = order.iter().map(|i| self.selected[*i]).collect();
        self.item_index = order
            .iter()
            .position(|i| *i as i32 == self.item_index)
            .map_or(-1, |p| p as i32);
        self.items.set_from_vec(items);
        for (i, o) in objects.into_iter().enumerate() {
            self.items.set_object(i, o);
        }
        self.ctl.invalidate();
    }
    /// Pads the per-item flags to the item count.
    fn fill_flags(&mut self) {
        let n = self.items.len();
        self.states.resize(n, CheckBoxState::Unchecked);
        self.enabled_items.resize(n, true);
        self.headers.resize(n, false);
        self.selected.resize(n, false);
    }
    /// `Header[i]`.
    pub fn header(&self, i: usize) -> bool {
        self.headers.get(i).copied().unwrap_or(false)
    }
    pub fn set_header(&mut self, i: usize, v: bool) {
        if i < self.items.len() {
            self.fill_flags();
            self.headers[i] = v;
            self.ctl.invalidate();
        }
    }
    /// `CheckAll(state, allow_grayed, allow_disabled)`: sets every item
    /// (not headers; disabled ones only with `allow_disabled`; a grayed
    /// item stays grayed unless `allow_grayed`).
    pub fn check_all(&mut self, state: CheckBoxState, allow_grayed: bool, allow_disabled: bool) {
        self.fill_flags();
        for i in 0..self.items.len() {
            if self.headers[i]
                || (!allow_disabled && !self.enabled_items[i])
                || (!allow_grayed && self.states[i] == CheckBoxState::Grayed)
            {
                continue;
            }
            self.states[i] = state;
        }
        self.ctl.invalidate();
    }
    /// `Selected[i]` (the item index when not `MultiSelect`).
    pub fn selected(&self, i: usize) -> bool {
        if self.multi_select {
            self.selected.get(i).copied().unwrap_or(false)
        } else {
            self.item_index == i as i32
        }
    }
    pub fn set_selected(&mut self, i: usize, v: bool) {
        if !self.multi_select {
            if v {
                self.set_item_index(i as i32);
            }
            return;
        }
        if i < self.items.len() {
            self.fill_flags();
            self.selected[i] = v;
            self.ctl.invalidate();
        }
    }
    /// `TopIndex`: the first item shown.
    pub fn top_index(&self) -> usize {
        self.top
    }
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// Replaces the items; the new items start unchecked and enabled.
    pub fn set_items(&mut self, v: Vec<String>) {
        self.states = vec![CheckBoxState::Unchecked; v.len()];
        self.enabled_items = vec![true; v.len()];
        self.headers = vec![false; v.len()];
        self.selected = vec![false; v.len()];
        self.items.set_from_vec(v);
        if self.sorted {
            self.sort();
        }
        self.item_index = self.item_index.min(self.items.len() as i32 - 1);
        self.top = self.top.min(self.items.len().saturating_sub(1));
        self.ctl.invalidate();
    }
    /// `Items.Delete(i)`, with its check state; a selection after `i` moves
    /// with its item.
    pub fn delete(&mut self, i: usize) {
        if i >= self.items.len() {
            return;
        }
        self.fill_flags();
        self.items.delete(i);
        self.states.remove(i);
        self.enabled_items.remove(i);
        self.headers.remove(i);
        self.selected.remove(i);
        if self.item_index == i as i32 {
            self.item_index = -1;
        } else if self.item_index > i as i32 {
            self.item_index -= 1;
        }
        self.top = self.top.min(self.items.len().saturating_sub(1));
        self.ctl.invalidate();
    }
    /// `Items.Clear`.
    pub fn clear(&mut self) {
        self.items.clear();
        self.states.clear();
        self.enabled_items.clear();
        self.headers.clear();
        self.selected.clear();
        self.item_index = -1;
        self.top = 0;
        self.ctl.invalidate();
    }
    /// Appends an item and returns its index.
    pub fn add(&mut self, s: impl Into<String>) -> usize {
        let s = s.into();
        self.fill_flags();
        let i = if self.sorted {
            self.items.sorted_position(&s)
        } else {
            self.items.len()
        };
        self.items.insert(i, s);
        self.states.insert(i, CheckBoxState::Unchecked);
        self.enabled_items.insert(i, true);
        self.headers.insert(i, false);
        self.selected.insert(i, false);
        if self.item_index >= i as i32 {
            self.item_index += 1;
        }
        self.ctl.invalidate();
        i
    }
    /// `Checked[i]`.
    pub fn checked(&self, i: usize) -> bool {
        self.states.get(i) == Some(&CheckBoxState::Checked)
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
    /// `ItemIndex`: the selected row; -1 for none.
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    /// `ItemIndex := i`, clamped to the items.
    pub fn set_item_index(&mut self, i: i32) {
        let i = i.clamp(-1, self.items.len() as i32 - 1);
        if i != self.item_index {
            self.item_index = i;
            self.ctl.invalidate();
        }
    }
    /// The indexes of the checked items.
    pub fn checked_indexes(&self) -> Vec<usize> {
        (0..self.items.len()).filter(|i| self.checked(*i)).collect()
    }
    pub fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        match m.character_cell() {
            Some(c) => c.cy,
            None if crate::visuals::ml::on() => self
                .item_height
                .max(m.text_height(&self.ctl.font) + 2)
                .max(crate::visuals::ml::row_h()),
            None => self.item_height.max(m.text_height(&self.ctl.font) + 2),
        }
    }
    fn page(&self, m: &dyn TextMetrics) -> usize {
        (self.client_height() / self.row_height(m).max(1)).max(1) as usize
    }
    /// Toggles item `i` (unchecked → checked → grayed when allowed).
    pub fn toggle(&mut self, app: &mut App, i: usize) {
        if i >= self.items.len() || !self.item_enabled(i) || self.header(i) {
            return;
        }
        let next = match self.state(i) {
            CheckBoxState::Unchecked => CheckBoxState::Checked,
            CheckBoxState::Checked if self.allow_grayed => CheckBoxState::Grayed,
            _ => CheckBoxState::Unchecked,
        };
        self.set_state(i, next);
        let mut a = CheckItemArgs { index: i };
        crate::fire!(self.on_click_check, app, self, &mut a);
    }
    fn select(&mut self, app: &mut App, i: i32) {
        let i = i.clamp(-1, self.items.len() as i32 - 1);
        if i >= 0 && self.header(i as usize) {
            return;
        }
        if self.multi_select {
            self.fill_flags();
            self.selected.iter_mut().for_each(|s| *s = false);
            if i >= 0 {
                self.selected[i as usize] = true;
            }
        }
        if i == self.item_index {
            return;
        }
        self.item_index = i;
        if i >= 0 {
            let page = self.page(app.metrics());
            let iu = i as usize;
            if iu < self.top {
                self.top = iu;
            } else if iu >= self.top + page {
                self.top = iu + 1 - page;
            }
        }
        self.ctl.invalidate();
        crate::fire!(self.on_selection_change, app, self, &mut ());
    }
    fn check_box_width(&self, m: &dyn TextMetrics) -> i32 {
        m.character_cell()
            .map_or(if crate::visuals::ml::on() { 36 } else { 20 }, |c| c.cx * 4)
    }
}

crate::impl_component!(CheckListBox, class = "CheckListBox", control = ctl);
impl Component for CheckListBox {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// The items are the rows (their check states start unchecked); each
/// item's row is in its `Objects`.
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for CheckListBox {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let sorted = std::mem::replace(&mut self.sorted, false);
        self.set_items(
            (0..items.rows.len())
                .map(|i| items.text(i).to_string())
                .collect(),
        );
        for i in 0..items.rows.len() {
            self.items.set_object(i, i as u64);
        }
        self.sorted = sorted;
        if sorted {
            self.sort();
        }
    }
    fn bound_index(&self) -> Option<usize> {
        usize::try_from(self.item_index())
            .ok()
            .filter(|i| *i < self.items.len())
            .map(|i| self.items.object(i) as usize)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let i = row.and_then(|r| self.items.index_of_object(r as u64));
        self.set_item_index(i.map_or(-1, |i| i as i32));
    }
}

impl Control for CheckListBox {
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
                | VirtualKey::SPACE
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left || args.y < 0 {
            return;
        }
        let i = self.top + (args.y / self.row_height(app.metrics()).max(1)) as usize;
        if i >= self.items.len() {
            return;
        }
        if self.multi_select && args.shift.contains(ShiftKey::Ctrl) && !self.header(i) {
            let v = !self.selected(i);
            self.set_selected(i, v);
            self.item_index = i as i32;
            crate::fire!(self.on_selection_change, app, self, &mut ());
        } else {
            self.select(app, i as i32);
        }
        if args.x < self.check_box_width(app.metrics()) {
            self.toggle(app, i);
        }
        let mut a = CheckItemArgs { index: i };
        crate::fire!(self.on_item_click, app, self, &mut a);
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.item_index >= 0 {
            let i = self.item_index as usize;
            self.toggle(app, i);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.items.len().saturating_sub(self.page(app.metrics()));
            let lines = ((args.delta * 3 / 120).unsigned_abs() as usize).max(1);
            self.top = if args.delta > 0 {
                self.top.saturating_sub(lines)
            } else {
                (self.top + lines).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let n = self.items.len() as i32;
        if n == 0 {
            return;
        }
        let page = self.page(app.metrics()) as i32;
        let i = self.item_index;
        match key {
            VirtualKey::UP => self.select(app, (i - 1).max(0)),
            VirtualKey::DOWN => self.select(app, (i + 1).min(n - 1)),
            VirtualKey::HOME => self.select(app, 0),
            VirtualKey::END => self.select(app, n - 1),
            VirtualKey::PRIOR => self.select(app, (i - page).max(0)),
            VirtualKey::NEXT => self.select(app, (i + page).min(n - 1)),
            VirtualKey::SPACE if i >= 0 => self.toggle(app, i as usize),
            _ => return,
        }
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_items(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_items(Some(app), c, info);
    }
}

impl CheckListBox {
    fn paint_items(&self, app: Option<&App>, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        let _frame = crate::visuals::ml::on() && !coarse;
        let o = self.client_origin();
        let old = c.set_origin(c.origin().offset(o.x, o.y));
        let rh = self.row_height(c);
        let cw = self.check_box_width(c);
        let width = self.client_width();
        for (i, item) in self.items.iter().enumerate().skip(self.top) {
            let y = (i - self.top) as i32 * rh;
            if y >= self.client_height() {
                break;
            }
            let enabled = info.enabled && self.item_enabled(i);
            if self.header(i) {
                let r = Rect::new(0, y, width, y + rh);
                c.fill_rect(r, self.header_background_color);
                let bold = info.font.clone().with_style(FontStyle::Bold);
                let text = fit_text(c, item, (width - 4).max(0), &bold);
                c.text_rect(
                    Rect::new(2, y, width, y + rh),
                    &text,
                    &bold,
                    self.header_color,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                continue;
            }
            let selected = self.selected(i);
            let mut fg = if enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            };
            if selected {
                let look = crate::visuals::row_look();
                look.paint(c, Rect::new(cw, y, width, y + rh), info.focused);
                if info.focused {
                    fg = look.text(true, fg);
                }
            }
            let state = self.state(i);
            if coarse {
                let mark = match state {
                    CheckBoxState::Unchecked => "[ ]",
                    CheckBoxState::Checked => "[x]",
                    CheckBoxState::Grayed => "[-]",
                };
                c.text_out(Point::new(0, y), mark, &info.font, fg);
            } else {
                let b = Rect::bounds(
                    if crate::visuals::ml::on() { 12 } else { 4 },
                    y + (rh - 13) / 2,
                    13,
                    13,
                );
                crate::graphics::paint_check_box(
                    c,
                    b,
                    match state {
                        CheckBoxState::Unchecked => 0,
                        CheckBoxState::Checked => 1,
                        CheckBoxState::Grayed => 2,
                    },
                    enabled,
                );
            }
            let mut a = DrawItemArgs {
                index: i as i32,
                rect: Rect::new(cw, y, width, y + rh),
                state: OwnerDrawState {
                    selected,
                    focused: info.focused && i as i32 == self.item_index,
                    disabled: !enabled,
                    checked: state == CheckBoxState::Checked,
                    ..Default::default()
                },
                handled: false,
            };
            if self.style != ListBoxStyle::Standard
                && let Some(app) = app
            {
                self.on_draw_item.fire(app, self, c, &mut a);
            }
            if !a.handled {
                let text = fit_text(c, item, (width - cw - 2).max(0), &info.font);
                c.text_rect(
                    Rect::new(cw + 2, y, width, y + rh),
                    &text,
                    &info.font,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        c.set_origin(old);
        if _frame {
            crate::visuals::ml::ring_rr(c, bounds, 12, 1, crate::visuals::ml::outline_variant());
        } else if self.ctl.border_style() == BorderStyle::Single && !coarse {
            c.frame_rect(bounds, Color::System(SystemColor::BtnShadow));
        }
    }
}

crate::published! {
    impl CheckListBox {
        @base ctl;
        Items: Strings { get(s) s.items.to_vec(); set(s, v) s.set_items(v); }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        AllowGrayed: Bool (allow_grayed, set_allow_grayed);
        MultiSelect: Bool (multi_select, set_multi_select);
        Sorted: Bool (sorted, set_sorted);
        Style: Ident (style, set_style);
        HeaderColor: Color (header_color, set_header_color);
        HeaderBackgroundColor: Color (header_background_color, set_header_background_color);
        OnDrawItem: Event (on_draw_item);
        ItemHeight: Int (item_height, set_item_height);
        OnClickCheck: Event (on_click_check);
        OnItemClick: Event (on_item_click);
        OnSelectionChange: Event (on_selection_change);
    }
}

/// Registers this module's classes and event argument types.
pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
}
