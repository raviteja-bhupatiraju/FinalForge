//! `ListItems` (the `Items` of a list control) and `ListBox`.

use super::*;
use crate::ownerdraw::{DrawItemArgs, MeasureItemArgs, OwnerDrawState, PaintEvent};

// ---------------------------------------------------------------------------
// Item lists that keep a selection
// ---------------------------------------------------------------------------

/// `Items` of a [`ListBox`] or [`ComboBox`], borrowed through `items_mut()`.
///
/// It reads like the [`Strings`] it wraps (`Deref`), but `add`, `insert`,
/// `delete` and `clear` keep the selection on the same item, as the VCL's
/// list controls do: inserting before `ItemIndex` moves it down, deleting
/// before it moves it up, and deleting the selected item clears it (`-1`).
/// In a `Sorted` list `add` puts the item in its place.  Other changes made
/// through `DerefMut` (`set_from_vec`, `sort`, ...) only re-clamp the
/// selection (and re-sort a sorted list) when the borrow ends.
pub struct ListItems<'a> {
    pub(super) items: &'a mut Strings,
    pub(super) item_index: &'a mut i32,
    /// The multi-select flags of a list box (may be shorter than `items`).
    pub(super) selected: Option<&'a mut Vec<bool>>,
    /// The list is `Sorted`.
    pub(super) sorted: bool,
}

impl ListItems<'_> {
    /// `Add`: appends (a sorted list inserts in order); the item's index.
    pub fn add(&mut self, value: impl Into<String>) -> usize {
        let value = value.into();
        if self.sorted {
            let at = self.items.sorted_position(&value);
            self.insert(at, value);
            at
        } else {
            self.items.add(value)
        }
    }
    /// `AddObject`: [`add`](Self::add) with `Objects[i]`.
    pub fn add_object(&mut self, value: impl Into<String>, object: u64) -> usize {
        let i = self.add(value);
        self.items.set_object(i, object);
        i
    }
    pub fn insert(&mut self, index: usize, value: impl Into<String>) {
        let index = index.min(self.items.count());
        self.items.insert(index, value);
        if *self.item_index >= index as i32 {
            *self.item_index += 1;
        }
        if let Some(sel) = self.selected.as_deref_mut()
            && index <= sel.len()
        {
            sel.insert(index, false);
        }
    }
    pub fn delete(&mut self, index: usize) -> Option<String> {
        let gone = self.items.delete(index)?;
        let i = index as i32;
        if *self.item_index == i {
            *self.item_index = -1;
        } else if *self.item_index > i {
            *self.item_index -= 1;
        }
        if let Some(sel) = self.selected.as_deref_mut()
            && index < sel.len()
        {
            sel.remove(index);
        }
        Some(gone)
    }
    pub fn clear(&mut self) {
        self.items.clear();
        *self.item_index = -1;
        if let Some(sel) = self.selected.as_deref_mut() {
            sel.clear();
        }
    }
}

impl std::ops::Deref for ListItems<'_> {
    type Target = Strings;
    fn deref(&self) -> &Strings {
        self.items
    }
}

impl std::ops::DerefMut for ListItems<'_> {
    fn deref_mut(&mut self) -> &mut Strings {
        self.items
    }
}

/// Whether `items` are in [`Strings::sort`] order.
pub(super) fn is_sorted(items: &Strings) -> bool {
    items
        .as_slice()
        .windows(2)
        .all(|w| cmp_folded(&w[0], &w[1]).is_le())
}

/// `a.to_lowercase().cmp(&b.to_lowercase())` without allocating: a sorted
/// list checks its order after every change.
fn cmp_folded(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

/// Sorts `items` keeping `item_index` on its item (multi-selection flags
/// are dropped).
pub(super) fn sort_keeping(
    items: &mut Strings,
    item_index: &mut i32,
    selected: Option<&mut Vec<bool>>,
) {
    if is_sorted(items) {
        return;
    }
    // A unique tag on the selected item finds it after the sort.
    let n = items.count();
    let mut tagged: Vec<(String, u64, bool)> = (0..n)
        .map(|i| {
            (
                items.get(i).unwrap_or("").to_string(),
                items.object(i),
                i as i32 == *item_index,
            )
        })
        .collect();
    // sort_by, not sort_by_key: that would lowercase on every comparison.
    tagged.sort_by(|a, b| cmp_folded(&a.0, &b.0));
    items.clear();
    for (i, (s, o, sel)) in tagged.into_iter().enumerate() {
        items.add_object(s, o);
        if sel {
            *item_index = i as i32;
        }
    }
    if let Some(sel) = selected {
        sel.clear();
        sel.resize(n, false);
        if *item_index >= 0 && (*item_index as usize) < n {
            sel[*item_index as usize] = true;
        }
    }
}

impl Drop for ListItems<'_> {
    fn drop(&mut self) {
        if self.sorted {
            sort_keeping(self.items, self.item_index, self.selected.as_deref_mut());
        }
        let n = self.items.count();
        if *self.item_index >= n as i32 {
            *self.item_index = -1;
        }
        if let Some(sel) = self.selected.as_deref_mut() {
            sel.truncate(n);
        }
    }
}

// ---------------------------------------------------------------------------
// ListBox
// ---------------------------------------------------------------------------

/// [`Message::User`] id a widgetset sends to a multi-select [`ListBox`]
/// when the user changed the native selection: `wparam` is an item index,
/// `lparam` is 1 if that item is now selected and 0 if not.  A
/// [`Message::NativeSelectionChanged`] with the caret index follows.
pub const LB_NATIVE_SET_SELECTED: u32 = 0x8000_0101;

crate::ccl_enum! {
    /// `Style`: who draws the items, and where the texts come from.
    pub enum ListBoxStyle {
        Standard => "lbStandard",
        OwnerDrawFixed => "lbOwnerDrawFixed",
        OwnerDrawVariable => "lbOwnerDrawVariable",
        Virtual => "lbVirtual",
    }
}

/// `OnData` of a virtual list box (`lbVirtual`): the handler sets `text`,
/// the text of item `index`.  It runs while the list paints.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDataArgs {
    pub index: i32,
    pub text: String,
}

/// `ListBox`.
#[derive(Debug)]
pub struct ListBox {
    pub ctl: ControlBase,
    /// `Style`; anything but `lbStandard` makes the list CCL-painted
    /// ([`NativeKind::Custom`]).
    pub style: ListBoxStyle,
    items: Strings,
    item_index: i32,
    pub(crate) multi_select: bool,
    pub(crate) extended_select: bool,
    pub(crate) sorted: bool,
    pub(crate) item_height: i32,
    pub(crate) top_index: i32,
    /// `set_top_index` was called: the widgetset scrolls on the next sync.
    pub(crate) top_index_pending: std::cell::Cell<bool>,
    /// `scroll_to_end` was called: the native list scrolls so that the last item is at the bottom.
    pub(crate) end_pending: std::cell::Cell<bool>,
    pub(crate) columns: i32,
    pub(crate) scroll_width: i32,
    pub(crate) integral_height: bool,
    /// `Count` of a virtual list.
    virtual_count: usize,
    /// Where a Shift range starts.
    anchor: i32,
    selected: Vec<bool>,
    /// Heights `OnMeasureItem` gave at the last paint (`lbOwnerDrawVariable`).
    heights: std::cell::RefCell<Vec<i32>>,
    pub on_selection_change: Event<()>,
    /// `OnDrawItem` (owner-draw and virtual styles).
    pub on_draw_item: PaintEvent<DrawItemArgs>,
    /// `OnMeasureItem` (`lbOwnerDrawVariable`).
    pub on_measure_item: PaintEvent<MeasureItemArgs>,
    /// `OnData` (`lbVirtual`).
    pub on_data: PaintEvent<ListDataArgs>,
    /// The image list `item_images` index into (a row draws its image before its text).
    pub images: Option<ComponentId>,
    item_images: Vec<i32>,
}

impl Default for ListBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(100, 80);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ListBox {
            ctl,
            style: ListBoxStyle::Standard,
            items: Strings::new(),
            item_index: -1,
            multi_select: false,
            extended_select: true,
            sorted: false,
            item_height: 0,
            top_index: 0,
            top_index_pending: std::cell::Cell::new(false),
            end_pending: std::cell::Cell::new(false),
            columns: 0,
            scroll_width: 0,
            integral_height: false,
            virtual_count: 0,
            anchor: -1,
            selected: Vec::new(),
            heights: std::cell::RefCell::new(Vec::new()),
            on_selection_change: Event::new(),
            on_draw_item: PaintEvent::new(),
            on_measure_item: PaintEvent::new(),
            on_data: PaintEvent::new(),
            images: None,
            item_images: Vec::new(),
        }
    }
}

/// The content rectangle of a framed list whose frame is `t` thick (a
/// canvas' `frame_thickness` while painting, 2 pixels for hit tests).
fn list_inner(t: Size, r: Rect) -> Rect {
    let dy = if r.height() >= 3 * t.cy { t.cy } else { 0 };
    r.inflate(-t.cx, -dy)
}

/// The frame hit tests and paging assume (the native list's).
const HIT_FRAME: Size = Size { cx: 2, cy: 2 };

/// The frame the list is painted with on this device: a character cell on a character grid, else [`HIT_FRAME`].
fn hit_frame(m: &dyn TextMetrics) -> Size {
    m.character_cell().unwrap_or(HIT_FRAME)
}

impl ListBox {
    /// The image of each row in `images` (-1 or past the end: none); set it after the rows.
    pub fn set_item_images(&mut self, images: Vec<i32>) {
        self.item_images = images;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// `Items` for changing; see [`ListItems`] for how the selection
    /// follows inserted and deleted items.
    pub fn items_mut(&mut self) -> ListItems<'_> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        ListItems {
            items: &mut self.items,
            item_index: &mut self.item_index,
            selected: Some(&mut self.selected),
            sorted: self.sorted,
        }
    }
    /// The number of items (`Count` of a virtual list).
    pub fn count(&self) -> usize {
        if self.style == ListBoxStyle::Virtual {
            self.virtual_count
        } else {
            self.items.count()
        }
    }
    /// `Count := n` of a virtual list (`lbVirtual`): the texts come from
    /// `OnData`.
    pub fn set_count(&mut self, n: usize) {
        self.virtual_count = n;
        self.revalidate();
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    crate::property! {
        /// `MultiSelect`: several items can be selected at once.
        multi_select, set_multi_select: bool => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `ExtendedSelect`: with `MultiSelect`, Shift selects a range and Ctrl
        /// toggles (otherwise a click toggles).
        extended_select, set_extended_select: bool => Dirty::RECREATE;
        /// `ItemHeight`: the height of a row; 0 uses the font height.
        item_height, set_item_height: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `Columns`: more than 0 lays the items out in that many columns.
        columns, set_columns: i32 => Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE;
        /// `ScrollWidth`: the scrollable width (a horizontal scroll bar when
        /// wider than the list).
        scroll_width, set_scroll_width: i32 => Dirty::CONTENT | Dirty::RECREATE;
        /// `IntegralHeight`: the native list shows whole rows only.
        integral_height, set_integral_height: bool => Dirty::RECREATE;
    }
    /// `Sorted`: keep the items in alphabetical order (sorts them now).
    pub fn sorted(&self) -> bool {
        self.sorted
    }
    pub fn set_sorted(&mut self, v: bool) {
        self.sorted = v;
        if v {
            sort_keeping(
                &mut self.items,
                &mut self.item_index,
                Some(&mut self.selected),
            );
        }
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
    }
    /// `Style`.
    pub fn style(&self) -> ListBoxStyle {
        self.style
    }
    pub fn set_style(&mut self, s: ListBoxStyle) {
        if s != self.style {
            self.style = s;
            self.revalidate();
            self.ctl
                .mark_dirty(Dirty::PAINT | Dirty::CONTENT | Dirty::RECREATE);
        }
    }
    /// `ItemIndex`; `-1` when nothing is selected.
    pub fn item_index(&self) -> i32 {
        if self.item_index >= 0 && (self.item_index as usize) < self.count() {
            self.item_index
        } else {
            -1
        }
    }
    /// Re-clamps the selection and scroll position after the item count
    /// changed.
    fn revalidate(&mut self) {
        let n = self.count();
        if self.item_index >= n as i32 {
            self.item_index = -1;
        }
        self.selected.resize(n, false);
        self.top_index = self.top_index.clamp(0, (n as i32 - 1).max(0));
    }
    /// Selects an item; `OnSelectionChange` fires during the next sync.
    pub fn set_item_index(&mut self, i: i32) {
        self.revalidate();
        let i = if i < 0 || i as usize >= self.count() {
            -1
        } else {
            i
        };
        if i != self.item_index {
            self.item_index = i;
            self.anchor = i;
            self.selected = vec![false; self.count()];
            if i >= 0 {
                self.selected[i as usize] = true;
            }
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn selected(&self, i: usize) -> bool {
        if self.multi_select {
            i < self.count() && self.selected.get(i).copied().unwrap_or(false)
        } else {
            self.item_index() == i as i32
        }
    }
    pub fn set_selected(&mut self, i: usize, v: bool) {
        self.revalidate();
        if !self.multi_select {
            if v {
                self.set_item_index(i as i32);
            } else if self.item_index == i as i32 {
                self.set_item_index(-1);
            }
            return;
        }
        if let Some(s) = self.selected.get_mut(i) {
            *s = v;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn sel_count(&self) -> usize {
        if self.multi_select {
            self.selected
                .iter()
                .take(self.count())
                .filter(|s| **s)
                .count()
        } else {
            (self.item_index() >= 0) as usize
        }
    }
    /// `SelectAll` (a multi-select list).
    pub fn select_all(&mut self) {
        if self.multi_select {
            self.selected = vec![true; self.count()];
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self) {
        if self.multi_select {
            self.selected = vec![false; self.count()];
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        } else {
            self.set_item_index(-1);
        }
    }
    /// `DeleteSelected`: removes the selected items.
    pub fn delete_selected(&mut self) {
        if self.style == ListBoxStyle::Virtual {
            return;
        }
        let gone: Vec<usize> = (0..self.count()).filter(|i| self.selected(*i)).collect();
        let mut items = self.items_mut();
        for i in gone.into_iter().rev() {
            items.delete(i);
        }
    }
    /// The selected item's text.
    pub fn selected_text(&self) -> Option<&str> {
        if self.item_index() < 0 {
            None
        } else {
            self.items.get(self.item_index() as usize)
        }
    }
    /// `TopIndex`: the first visible item.
    pub fn top_index(&self) -> i32 {
        self.top_index.clamp(0, (self.count() as i32 - 1).max(0))
    }
    /// Scrolls so that item `i` is the first visible one (as far as the
    /// list can scroll); a log pane calls it with the last index to follow
    /// new lines.
    pub fn set_top_index(&mut self, i: i32) {
        self.top_index = i.clamp(0, (self.count() as i32 - 1).max(0));
        self.top_index_pending.set(true);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// Scrolls so that the last item is the bottom one (a log pane follows new lines with it; `set_top_index`
    /// with the last index would make that item the top one).
    pub fn scroll_to_end(&mut self, app: &App) {
        let rows = self.rows_visible(app);
        self.top_index = (self.count() as i32 - rows).max(0);
        self.top_index_pending.set(true);
        self.end_pending.set(true);
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    pub fn clear(&mut self) {
        self.items_mut().clear();
        self.set_item_index(-1);
    }
    fn effective_item_height(&self, m: &dyn TextMetrics, font: &Font) -> i32 {
        if self.item_height > 0 {
            self.item_height
        } else if crate::visuals::ml::on() {
            m.text_height(font).max(crate::visuals::ml::row_h())
        } else {
            m.text_height(font)
        }
    }
    /// Row `i`'s height: `OnMeasureItem`'s (as measured at the last
    /// paint) for `lbOwnerDrawVariable`, else `ih`.
    fn row_height_of(&self, i: usize, ih: i32) -> i32 {
        if self.style == ListBoxStyle::OwnerDrawVariable {
            self.heights
                .borrow()
                .get(i)
                .copied()
                .filter(|h| *h > 0)
                .unwrap_or(ih)
        } else {
            ih
        }
    }
    fn select_and_notify(&mut self, app: &mut App, i: i32) {
        self.revalidate();
        if i != self.item_index || (self.multi_select && self.sel_count() != (i >= 0) as usize) {
            self.item_index = -2;
            self.set_item_index(i);
            crate::fire!(self.on_selection_change, app, self, &mut ());
            crate::fire!(self.ctl.on_click, app, self, &mut ());
        }
    }
    fn font(&self, app: &App) -> Font {
        if self.ctl.parent_font {
            self.ctl
                .parent()
                .map(|p| app.effective_font(p))
                .unwrap_or_default()
        } else {
            self.ctl.font().clone()
        }
    }
    /// The rectangles of the visible items, `(index, rect)`, as painted.
    fn layout(&self, m: &dyn TextMetrics, font: &Font, frame: Size) -> Vec<(usize, Rect)> {
        let inner = list_inner(
            frame,
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
        );
        let ih = self.effective_item_height(m, font).max(1);
        let n = self.count();
        let mut out = Vec::new();
        let top = self.top_index() as usize;
        if self.columns > 0 {
            let cw = (inner.width() / self.columns).max(1);
            let rows = (inner.height() / ih).max(1) as usize;
            for (k, i) in (top..n).enumerate() {
                let (col, row) = ((k / rows) as i32, (k % rows) as i32);
                let x = inner.left + col * cw;
                if x >= inner.right {
                    break;
                }
                out.push((
                    i,
                    Rect::new(x, inner.top + row * ih, x + cw, inner.top + (row + 1) * ih),
                ));
            }
            return out;
        }
        let mut y = inner.top;
        for i in top..n {
            let h = self.row_height_of(i, ih);
            if y >= inner.bottom || (y + h > inner.bottom && !out.is_empty()) {
                break;
            }
            out.push((i, Rect::new(inner.left, y, inner.right, y + h)));
            y += h;
        }
        out
    }
    /// How many whole items fit in the client area (at least one).
    fn rows_visible(&self, app: &App) -> i32 {
        let font = self.font(app);
        let shown = self
            .layout(app.metrics(), &font, hit_frame(app.metrics()))
            .len() as i32;
        if shown > 0 && self.top_index() as usize + (shown as usize) < self.count() {
            return shown;
        }
        // At the end of the list: what fits from here at the row height.
        let ih = self.effective_item_height(app.metrics(), &font).max(1);
        let inner = list_inner(
            hit_frame(app.metrics()),
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
        );
        let per_col = (inner.height() / ih).max(1);
        (per_col * self.columns.max(1)).max(1)
    }
    /// `ItemAtPos`: the item at `p` (control coordinates); with `existing`
    /// `-1` below the last item, otherwise the count.
    pub fn item_at_pos(&self, app: &App, p: Point, existing: bool) -> i32 {
        let font = self.font(app);
        match self
            .layout(app.metrics(), &font, hit_frame(app.metrics()))
            .into_iter()
            .find(|(_, r)| r.contains(p))
        {
            Some((i, _)) => i as i32,
            None if existing => -1,
            None => self.count() as i32,
        }
    }
    /// `ItemRect`: item `i`'s rectangle while it is visible (empty
    /// otherwise).
    pub fn item_rect(&self, app: &App, i: i32) -> Rect {
        let font = self.font(app);
        self.layout(app.metrics(), &font, hit_frame(app.metrics()))
            .into_iter()
            .find(|(k, _)| *k as i32 == i)
            .map_or(Rect::default(), |(_, r)| r)
    }
    /// Scrolls the custom-painted list so that the item index is visible.
    fn scroll_into_view(&mut self, app: &App) {
        if self.item_index < 0 {
            return;
        }
        let rows = self.rows_visible(app);
        if self.item_index < self.top_index {
            self.top_index = self.item_index;
        } else if self.item_index >= self.top_index + rows {
            self.top_index = self.item_index - rows + 1;
        }
        self.top_index_pending.set(true);
        self.ctl.invalidate();
    }
    /// Selects `a..=b` (a Shift range), keeping other selected items when
    /// `keep`.
    fn select_range(&mut self, a: i32, b: i32, keep: bool) {
        self.revalidate();
        if !keep {
            self.selected = vec![false; self.count()];
        }
        let (lo, hi) = (a.min(b).max(0), a.max(b));
        for i in lo..=hi {
            if let Some(s) = self.selected.get_mut(i as usize) {
                *s = true;
            }
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
    /// The text of item `i` (asks `OnData` in a virtual list).
    fn text_of(&self, app: Option<&App>, c: &mut dyn Canvas, i: usize) -> String {
        if self.style == ListBoxStyle::Virtual {
            let mut a = ListDataArgs {
                index: i as i32,
                text: String::new(),
            };
            if let Some(app) = app {
                self.on_data.fire(app, self, c, &mut a);
            }
            a.text
        } else {
            self.items.get(i).unwrap_or("").to_string()
        }
    }
    fn paint_items(&self, app: Option<&App>, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        if material {
            c.fill_rect(r, info.color);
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
        }
        if self.style == ListBoxStyle::OwnerDrawVariable
            && let Some(app) = app
        {
            // Measure the rows from the top down to the bottom of the list.
            let ih = self.effective_item_height(c, &info.font).max(1);
            let mut heights = vec![0; self.count()];
            let inner = list_inner(c.frame_thickness(), r);
            let mut y = inner.top;
            for (i, h) in heights
                .iter_mut()
                .enumerate()
                .skip(self.top_index() as usize)
            {
                if y >= inner.bottom {
                    break;
                }
                let mut a = MeasureItemArgs {
                    index: i as i32,
                    width: inner.width(),
                    height: ih,
                };
                self.on_measure_item.fire(app, self, c, &mut a);
                *h = a.height.max(1);
                y += *h;
            }
            *self.heights.borrow_mut() = heights;
        }
        let owner_draw = self.style != ListBoxStyle::Standard;
        let frame = c.frame_thickness();
        let look = crate::visuals::row_look();
        for (i, row) in self.layout(c, &info.font, frame) {
            let selected = self.selected(i);
            let (bg, fg) = if selected && material {
                (
                    crate::visuals::ml::tonal(),
                    if info.enabled {
                        Color::WINDOW_TEXT
                    } else {
                        Color::GRAY_TEXT
                    },
                )
            } else if selected && look.is_chrome() {
                (
                    look.fill(info.focused),
                    look.text(
                        info.focused,
                        if info.enabled {
                            Color::WINDOW_TEXT
                        } else {
                            Color::GRAY_TEXT
                        },
                    ),
                )
            } else if selected {
                (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
            } else {
                (
                    info.color,
                    if info.enabled {
                        Color::WINDOW_TEXT
                    } else {
                        Color::GRAY_TEXT
                    },
                )
            };
            if selected {
                c.fill_rect(row, bg);
                if !material {
                    look.bar(c, row, info.focused);
                }
            }
            let mut args = DrawItemArgs {
                index: i as i32,
                rect: row,
                state: OwnerDrawState {
                    selected,
                    focused: info.focused && i as i32 == self.item_index(),
                    disabled: !info.enabled,
                    ..Default::default()
                },
                handled: false,
            };
            if owner_draw && let Some(app) = app {
                self.on_draw_item.fire(app, self, c, &mut args);
            }
            if !args.handled {
                let text = self.text_of(app, c, i);
                let mut left = row.left + if material { 16 } else { 2 };
                let image = self.item_images.get(i).copied().filter(|n| *n >= 0);
                if let (Some(n), Some(il)) = (
                    image,
                    app.and_then(|a| a.get::<crate::imglist::ImageList>(self.images?)),
                ) {
                    let top = if c.character_cell().is_some() {
                        row.top
                    } else {
                        row.top + (row.height() - il.height) / 2
                    };
                    il.draw(c, Point::new(left, top), n, info.enabled);
                    left += il.slot(c);
                }
                c.text_rect(
                    Rect::new(left, row.top, row.right, row.bottom),
                    &text,
                    &info.font,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        if material {
            crate::visuals::ml::ring_rr(c, r, 12, 1, crate::visuals::ml::outline_variant());
        }
    }
    fn page(&self, app: &App) -> i32 {
        (self.rows_visible(app) - 1).max(1)
    }
}

crate::impl_component!(ListBox, class = "ListBox", control = ctl);

impl Component for ListBox {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// Fills `items` from bound rows, each item's row in its `Objects` (a
/// `Sorted` list reorders them).
#[cfg(feature = "binding")]
pub(super) fn fill_bound(mut items: ListItems<'_>, b: &crate::binding::BoundItems) {
    items.clear();
    for i in 0..b.rows.len() {
        items.add_object(b.text(i), i as u64);
    }
}

#[cfg(feature = "binding")]
impl crate::binding::ListTarget for ListBox {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        fill_bound(self.items_mut(), items);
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

impl Control for ListBox {
    fn data_value(&self) -> Option<String> {
        Some(self.selected_text().unwrap_or_default().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        let at = self
            .items()
            .iter()
            .position(|s| s == value)
            .map_or(-1, |i| i as i32);
        self.set_item_index(at);
    }
    fn native_kind(&self) -> NativeKind {
        if self.style == ListBoxStyle::Standard {
            NativeKind::ListBox
        } else {
            NativeKind::Custom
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
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        ) || (self.columns > 0 && matches!(key, VirtualKey::LEFT | VirtualKey::RIGHT))
            || (self.multi_select && key == VirtualKey::SPACE)
            || (shift.contains(ShiftKey::Ctrl) && matches!(key.0, 0x41 | 0x43))
    }
    fn native_selection_changed(&mut self, app: &mut App, index: i32) {
        if self.multi_select {
            // The selected items came before as `LB_NATIVE_SET_SELECTED`;
            // `index` is only the caret.
            self.revalidate();
            self.item_index = if index >= 0 && (index as usize) < self.count() {
                index
            } else {
                -1
            };
            self.ctl.invalidate();
            crate::fire!(self.on_selection_change, app, self, &mut ());
            crate::fire!(self.ctl.on_click, app, self, &mut ());
            return;
        }
        self.select_and_notify(app, index);
    }
    fn user_message(&mut self, _app: &mut App, args: &mut UserArgs) {
        if args.id == LB_NATIVE_SET_SELECTED && self.multi_select {
            self.revalidate();
            if let Some(s) = usize::try_from(args.wparam)
                .ok()
                .and_then(|i| self.selected.get_mut(i))
            {
                // The native list already shows it: no sync needed.
                *s = args.lparam != 0;
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        self.revalidate();
        let i = self.item_at_pos(app, Point::new(args.x, args.y), true);
        if i < 0 {
            return;
        }
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        if self.multi_select && (ctrl || shift || !self.extended_select) {
            if self.extended_select && shift {
                let a = if self.anchor >= 0 { self.anchor } else { i };
                self.select_range(a, i, ctrl);
            } else {
                let v = !self.selected(i as usize);
                self.set_selected(i as usize, v);
                self.anchor = i;
            }
            self.item_index = i;
            crate::fire!(self.on_selection_change, app, self, &mut ());
            crate::fire!(self.ctl.on_click, app, self, &mut ());
        } else {
            self.select_and_notify(app, i);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled
            || (self.native_kind() == NativeKind::ListBox && app.widgetset().native_controls())
        {
            return;
        }
        let lines = ((args.delta * 3 / 120).abs()).max(1);
        let rows = self.rows_visible(app);
        let max = (self.count() as i32 - rows).max(0);
        self.top_index = if args.delta > 0 {
            self.top_index - lines
        } else {
            self.top_index + lines
        }
        .clamp(0, max);
        self.ctl.invalidate();
        args.handled = true;
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        self.revalidate();
        let n = self.count() as i32;
        if n == 0 {
            return;
        }
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        match args.key {
            Some(VirtualKey(0x41)) if ctrl => {
                args.key = None;
                self.select_all();
                crate::fire!(self.on_selection_change, app, self, &mut ());
                return;
            }
            Some(VirtualKey(0x43)) if ctrl => {
                args.key = None;
                self.edit_command(app, EditCommand::Copy);
                return;
            }
            Some(VirtualKey::SPACE) if self.multi_select && self.item_index >= 0 => {
                args.key = None;
                let i = self.item_index as usize;
                let v = !self.selected(i);
                self.set_selected(i, v);
                crate::fire!(self.on_selection_change, app, self, &mut ());
                return;
            }
            _ => {}
        }
        let page = self.page(app);
        let rows = if self.columns > 0 {
            (self.rows_visible(app) / self.columns.max(1)).max(1)
        } else {
            1
        };
        let next = match args.key {
            Some(VirtualKey::UP) => (self.item_index - 1).max(0),
            Some(VirtualKey::DOWN) => (self.item_index + 1).min(n - 1),
            Some(VirtualKey::LEFT) if self.columns > 0 => (self.item_index - rows).max(0),
            Some(VirtualKey::RIGHT) if self.columns > 0 => (self.item_index + rows).min(n - 1),
            Some(VirtualKey::HOME) => 0,
            Some(VirtualKey::END) => n - 1,
            Some(VirtualKey::PRIOR) => (self.item_index - page).max(0),
            Some(VirtualKey::NEXT) => (self.item_index.max(0) + page).min(n - 1),
            _ => return,
        };
        args.key = None;
        if self.multi_select && self.extended_select && args.shift.contains(ShiftKey::Shift) {
            let a = if self.anchor >= 0 {
                self.anchor
            } else {
                self.item_index.max(0)
            };
            self.select_range(a, next, false);
            self.item_index = next;
            crate::fire!(self.on_selection_change, app, self, &mut ());
        } else if self.multi_select && ctrl {
            // Moves the caret only.
            self.item_index = next;
            self.ctl.invalidate();
        } else {
            self.select_and_notify(app, next);
        }
        self.scroll_into_view(app);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_items(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_items(Some(app), c, info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.style != ListBoxStyle::Virtual && self.sel_count() > 0,
            EditCommand::SelectAll => self.multi_select && self.count() > 0,
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        if !self.edit_command_enabled(cmd) {
            return false;
        }
        match cmd {
            EditCommand::Copy => {
                let text: Vec<&str> = (0..self.count())
                    .filter(|i| self.selected(*i))
                    .filter_map(|i| self.items.get(i))
                    .collect();
                app.set_clipboard_text(&text.join("\n"));
                true
            }
            EditCommand::SelectAll => {
                self.select_all();
                crate::fire!(self.on_selection_change, app, self, &mut ());
                true
            }
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Drop-down lists
// ---------------------------------------------------------------------------

/// Opens a list of `items` under `anchor` (a rectangle in `owner`'s
/// coordinates, usually its bounds or a grid cell) on `owner`'s form: the
/// drop-down of a combo box, a grid's pick list.  A click or Enter picks
/// an item: `on_pick(app, index)` runs after the list is gone; Escape or
/// leaving the list closes it without picking.  The list is a
/// custom-painted [`ListBox`] (`lbOwnerDrawFixed`, so it paints the same on
/// every widgetset), returned for the caller to adjust (`OnDrawItem`,
/// `ItemHeight`); `None` when `owner` is on no form.
pub fn drop_down_list(
    app: &mut App,
    owner: &ControlBase,
    anchor: Rect,
    items: Vec<String>,
    selected: i32,
    rows: i32,
    on_pick: impl FnOnce(&mut App, i32) + 'static,
) -> Option<crate::component::Handle<ListBox>> {
    drop_down_list_ex(
        app,
        owner,
        anchor,
        items,
        selected,
        rows,
        move |app, picked| {
            if let Some(i) = picked {
                on_pick(app, i);
            }
        },
    )
}

/// [`drop_down_list`] whose callback also hears of a list closed without
/// picking (`None`): a combo box's `OnCloseUp`.
pub fn drop_down_list_ex(
    app: &mut App,
    owner: &ControlBase,
    anchor: Rect,
    items: Vec<String>,
    selected: i32,
    rows: i32,
    on_close: impl FnOnce(&mut App, Option<i32>) + 'static,
) -> Option<crate::component::Handle<ListBox>> {
    let me = owner.base.id();
    let form = owner.parent().and_then(|p| app.parent_form(p))?;
    // The anchor in form client coordinates.
    let b = owner.bounds();
    let mut p = Point::new(b.left + anchor.left, b.top + anchor.bottom);
    let mut parent = owner.parent();
    while let Some(pid) = parent.filter(|p| *p != form) {
        let Some(pc) = app.control(pid) else { break };
        let o = pc.client_origin();
        let pb = pc.ctl().bounds();
        p = Point::new(p.x + pb.left + o.x, p.y + pb.top + o.y);
        parent = pc.ctl().parent();
    }
    let n = items.len().max(1) as i32;
    let list = app.create::<ListBox>(Some(form));
    let row_h = app.metrics().text_height(owner.font()).max(1);
    let cell = app.metrics().character_cell();
    {
        let l = &mut app[list];
        l.style = ListBoxStyle::OwnerDrawFixed;
        l.ctl.set_font(owner.font().clone());
        l.items_mut().set_from_vec(items);
        l.set_item_index(selected);
        let shown = n.min(rows.max(1));
        let h = match cell {
            Some(c) => (shown + 2) * c.cy,
            None => shown * row_h + 4,
        };
        l.ctl.set_bounds(p.x, p.y + 1, anchor.width().max(40), h);
        l.top_index = (selected - shown + 1).max(0);
    }
    app.set_parent(list.id(), Some(form));
    type Pick = Box<dyn FnOnce(&mut App, Option<i32>)>;
    let pick: std::rc::Rc<std::cell::RefCell<Option<Pick>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(on_close))));
    let close = move |app: &mut App, id: ComponentId, take: bool| {
        let pick = pick.clone();
        app.defer_until_back(id, move |app| {
            if !app.exists(id) {
                return;
            }
            let chosen = app.get::<ListBox>(id).map_or(-1, |l| l.item_index());
            app.destroy(id);
            app.set_focus(me);
            let f = pick.borrow_mut().take();
            if let Some(f) = f {
                f(app, (take && chosen >= 0).then_some(chosen));
            }
        });
    };
    let c1 = close.clone();
    app[list].ctl.on_mouse_up.set(move |app, sender, a| {
        if sender
            .as_any()
            .downcast_ref::<ListBox>()
            .is_some_and(|l| l.item_at_pos(app, Point::new(a.x, a.y), true) >= 0)
        {
            c1(app, sender.base().id(), true);
        }
    });
    let c2 = close.clone();
    app[list]
        .ctl
        .on_key_down
        .set(move |app, sender, a| match a.key {
            Some(VirtualKey::RETURN) => {
                a.key = None;
                c2(app, sender.base().id(), true);
            }
            Some(VirtualKey::ESCAPE) => {
                a.key = None;
                c2(app, sender.base().id(), false);
            }
            _ => {}
        });
    app[list]
        .ctl
        .on_exit
        .set(move |app, sender, _| close(app, sender.base().id(), false));
    app.set_focus(list.id());
    Some(list)
}

crate::published! {
    impl ListBox {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Style: Ident { get(s) s.style; set(s, v) s.set_style(v); }
        Items: Strings { get(s) s.items.to_vec(); set(s, v) s.items_mut().set_from_vec(v); }
        Count: Int { get(s) s.virtual_count as i64; set(s, v) { let n: i64 = v; s.set_count(n.max(0) as usize) }; }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        MultiSelect: Bool (multi_select, set_multi_select);
        ExtendedSelect: Bool (extended_select, set_extended_select);
        Sorted: Bool (sorted, set_sorted);
        ItemHeight: Int (item_height, set_item_height);
        Columns: Int (columns, set_columns);
        TopIndex: Int { get(s) s.top_index; set(s, v) s.set_top_index(v); }
        ScrollWidth: Int (scroll_width, set_scroll_width);
        IntegralHeight: Bool (integral_height, set_integral_height);
        OnSelectionChange: Event (on_selection_change);
        OnDrawItem: Event (on_draw_item);
        OnMeasureItem: Event (on_measure_item);
        OnData: Event (on_data);
    }
}

/// Registers this module's classes and event argument types.
pub(crate) fn register_listbox_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
    crate::event::register_paint_args_type::<ListDataArgs>("ccl::stdctrls::ListDataArgs");
}
