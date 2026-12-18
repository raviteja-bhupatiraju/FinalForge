//! `ListView`.

use super::*;
use std::collections::BTreeSet;

use crate::graphics::RecordingCanvas;
use crate::lineedit::{LineChange, LineEditor};
use crate::ownerdraw::{DrawCellArgs, DrawItemArgs, OwnerDrawState, PaintEvent};

// ---------------------------------------------------------------------------
// ListView
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum ViewStyle {
        Icon => "vsIcon",
        SmallIcon => "vsSmallIcon",
        List => "vsList",
        Report => "vsReport",
    }
}

crate::ccl_enum! {
    pub enum SortDirection {
        Ascending => "sdAscending",
        Descending => "sdDescending",
    }
}

crate::ccl_enum! {
    /// `SortType`: what keeps the items sorted (`OnCompare` decides when
    /// it is assigned).
    pub enum ListViewSortType {
        None => "stNone",
        Data => "stData",
        Text => "stText",
        Both => "stBoth",
    }
}

/// `ListColumn`.
#[derive(Clone, Debug)]
pub struct ListColumn {
    pub caption: String,
    pub width: i32,
    pub alignment: Alignment,
    /// `AutoSize`: the column takes the width the fixed columns leave
    /// (shared between the auto-sized ones).
    pub auto_size: bool,
    /// `MinWidth` / `MaxWidth`: limits of the width; 0 is none.
    pub min_width: i32,
    pub max_width: i32,
    /// `ImageIndex`: a picture from `SmallImages` beside the caption.
    pub image_index: i32,
}

impl Default for ListColumn {
    fn default() -> Self {
        ListColumn {
            caption: String::new(),
            width: 50,
            alignment: Alignment::LeftJustify,
            auto_size: false,
            min_width: 0,
            max_width: 0,
            image_index: -1,
        }
    }
}

impl ListColumn {
    fn clamp_width(&self, w: i32) -> i32 {
        let w = w.max(self.min_width).max(0);
        if self.max_width > 0 {
            w.min(self.max_width.max(self.min_width))
        } else {
            w
        }
    }
}

impl CollectionItem for ListColumn {
    fn display_name(&self) -> String {
        if self.caption.is_empty() {
            "ListColumn".into()
        } else {
            self.caption.clone()
        }
    }
}

crate::published! {
    impl ListColumn {
        Caption: Str (caption);
        Width: Int (width);
        Alignment: Ident (alignment);
        AutoSize: Bool (auto_size);
        MinWidth: Int (min_width);
        MaxWidth: Int (max_width);
        ImageIndex: Int (image_index);
    }
}

/// `TListItem`: a caption and the texts of the other columns.
#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub caption: String,
    pub sub_items: Vec<String>,
    pub image_index: i32,
    /// `StateIndex`: a picture from `StateImages` (-1: none).
    pub state_index: i32,
    pub checked: bool,
    pub data: u64,
}

impl Default for ListItem {
    fn default() -> Self {
        ListItem {
            caption: String::new(),
            sub_items: Vec::new(),
            image_index: -1,
            state_index: -1,
            checked: false,
            data: 0,
        }
    }
}

impl ListItem {
    pub fn new(caption: impl Into<String>, sub_items: &[&str]) -> Self {
        ListItem {
            caption: caption.into(),
            sub_items: sub_items.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }
    /// The text in column `col` (0 = caption).
    pub fn text(&self, col: usize) -> &str {
        if col == 0 {
            &self.caption
        } else {
            self.sub_items.get(col - 1).map_or("", |s| s.as_str())
        }
    }
}

/// `OnSelectItem`, `OnChange`, `OnInsert`, `OnDeletion`.
#[derive(Clone, Debug, PartialEq)]
pub struct ListItemArgs {
    pub index: Option<usize>,
}

/// `OnColumnClick`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnClickArgs {
    pub column: usize,
}

/// `OnChanging`: the selection is about to move to `index`; clear `allow`
/// to keep it.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewChangingArgs {
    pub index: Option<usize>,
    pub allow: bool,
}

/// `OnEditing`: label editing of item `index` starts; clear `allow` to
/// refuse it.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewEditingArgs {
    pub index: usize,
    pub allow: bool,
}

/// `OnEdited`: the new caption of item `index`; the handler may change
/// `text`, or clear `accept` to keep the old caption.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewEditedArgs {
    pub index: usize,
    pub text: String,
    pub accept: bool,
}

/// `OnCompare`: `compare` < 0 when `item1` sorts before `item2`.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewCompareArgs {
    pub item1: ListItem,
    pub item2: ListItem,
    pub compare: i32,
}

/// `OnData` (owner data): fill `item` for row `index`.  Fired while the
/// list paints, only for the rows it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewDataArgs {
    pub index: usize,
    pub item: ListItem,
}

/// `OnDataHint` (owner data): rows `start..=end` are about to be asked
/// for (to fetch them in one go).
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewDataHintArgs {
    pub start: usize,
    pub end: usize,
}

/// `OnDataFind` (owner data): find an item whose caption is (or starts
/// with, `partial`) `find`, from `start` on; set `index`.
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewDataFindArgs {
    pub find: String,
    pub start: usize,
    pub partial: bool,
    pub wrap: bool,
    pub index: Option<usize>,
}

/// `OnInfoTip`: the hint for item `index` (the caption unless changed).
#[derive(Clone, Debug, PartialEq)]
pub struct ListViewInfoTipArgs {
    pub index: usize,
    pub tip: String,
}

/// A stable merge sort that never panics, whatever the comparison says
/// (handlers' `OnCompare` need not be a total order).
fn merge_sort<T>(v: Vec<T>, cmp: &mut dyn FnMut(&T, &T) -> std::cmp::Ordering) -> Vec<T> {
    if v.len() <= 1 {
        return v;
    }
    let mut v = v;
    let right = v.split_off(v.len() / 2);
    let left = merge_sort(v, cmp);
    let right = merge_sort(right, cmp);
    let mut out = Vec::with_capacity(left.len() + right.len());
    let mut l = left.into_iter().peekable();
    let mut r = right.into_iter().peekable();
    loop {
        match (l.peek(), r.peek()) {
            (Some(a), Some(b)) => {
                if cmp(b, a) == std::cmp::Ordering::Less {
                    out.extend(r.next());
                } else {
                    out.extend(l.next());
                }
            }
            (Some(_), None) => out.extend(l.next()),
            (None, Some(_)) => out.extend(r.next()),
            (None, None) => break,
        }
    }
    out
}

/// `ListView` (report and list styles): rows of items with columns.
#[derive(Debug)]
pub struct ListView {
    pub(crate) ctl: ControlBase,
    pub(crate) view_style: ViewStyle,
    pub(crate) columns: Collection<ListColumn>,
    items: Vec<ListItem>,
    /// `ItemFocused` (and in a single-selection list the selection).
    selected: Option<usize>,
    /// The selected items of a `MultiSelect` list.
    sel: BTreeSet<usize>,
    /// Where a Shift range starts.
    anchor: Option<usize>,
    top: usize,
    /// Report view scrolled sideways: pixels of the columns left of the edge.
    left: i32,
    /// The vertical scroll bar's thumb being dragged: the grab offset.
    sb_drag: Option<i32>,
    /// The horizontal thumb's grab offset while it is dragged.
    hb_drag: Option<i32>,
    /// The room the scroll bars take: (right side, bottom), as of the last paint or bar hit test.
    room: std::cell::Cell<(i32, i32)>,
    pub(crate) row_select: bool,
    pub(crate) grid_lines: bool,
    pub(crate) checkboxes: bool,
    pub(crate) show_column_headers: bool,
    pub(crate) auto_sort: bool,
    sort_column: Option<usize>,
    sort_direction: SortDirection,
    pub(crate) small_images: Option<ComponentId>,
    pub(crate) large_images: Option<ComponentId>,
    pub(crate) state_images: Option<ComponentId>,
    pub(crate) item_height: i32,
    pub(crate) owner_data: bool,
    /// `Items.Count` of an owner-data list.
    items_count: usize,
    pub(crate) multi_select: bool,
    pub(crate) read_only: bool,
    pub(crate) hot_track: bool,
    hot: Option<usize>,
    sort_type: ListViewSortType,
    editing: Option<(usize, LineEditor)>,
    pub on_select_item: Event<ListItemArgs>,
    pub on_column_click: Event<ColumnClickArgs>,
    pub on_item_checked: Event<ListItemArgs>,
    pub on_change: Event<ListItemArgs>,
    pub on_changing: Event<ListViewChangingArgs>,
    pub on_insert: Event<ListItemArgs>,
    pub on_deletion: Event<ListItemArgs>,
    pub on_editing: Event<ListViewEditingArgs>,
    pub on_edited: Event<ListViewEditedArgs>,
    pub on_compare: Event<ListViewCompareArgs>,
    pub on_data_find: Event<ListViewDataFindArgs>,
    pub on_info_tip: Event<ListViewInfoTipArgs>,
    pub on_data: PaintEvent<ListViewDataArgs>,
    pub on_data_hint: PaintEvent<ListViewDataHintArgs>,
    pub on_custom_draw_item: PaintEvent<DrawItemArgs>,
    pub on_custom_draw_sub_item: PaintEvent<DrawCellArgs>,
}

impl Default for ListView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(250, 150);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ListView {
            ctl,
            view_style: ViewStyle::Report,
            columns: Collection::new(),
            items: Vec::new(),
            selected: None,
            sel: BTreeSet::new(),
            anchor: None,
            top: 0,
            left: 0,
            sb_drag: None,
            hb_drag: None,
            room: std::cell::Cell::new((0, 0)),
            row_select: false,
            grid_lines: false,
            checkboxes: false,
            show_column_headers: true,
            auto_sort: true,
            sort_column: None,
            sort_direction: SortDirection::Ascending,
            small_images: None,
            large_images: None,
            state_images: None,
            item_height: 18,
            owner_data: false,
            items_count: 0,
            multi_select: false,
            read_only: false,
            hot_track: false,
            hot: None,
            sort_type: ListViewSortType::None,
            editing: None,
            on_select_item: Event::new(),
            on_column_click: Event::new(),
            on_item_checked: Event::new(),
            on_change: Event::new(),
            on_changing: Event::new(),
            on_insert: Event::new(),
            on_deletion: Event::new(),
            on_editing: Event::new(),
            on_edited: Event::new(),
            on_compare: Event::new(),
            on_data_find: Event::new(),
            on_info_tip: Event::new(),
            on_data: PaintEvent::new(),
            on_data_hint: PaintEvent::new(),
            on_custom_draw_item: PaintEvent::new(),
            on_custom_draw_sub_item: PaintEvent::new(),
        }
    }
}

impl ListView {
    crate::property! {
        /// `ViewStyle`: report (columns) or list layout.
        view_style, set_view_style: ViewStyle => Dirty::PAINT;
        /// `RowSelect`: the selection highlight spans all columns.
        row_select, set_row_select: bool => Dirty::PAINT;
        /// `GridLines`: draw lines between rows and columns (report style).
        grid_lines, set_grid_lines: bool => Dirty::PAINT;
        /// `Checkboxes`: each item has a check box (`Checked`, `OnItemChecked`).
        checkboxes, set_checkboxes: bool => Dirty::PAINT;
        /// `ShowColumnHeaders`: show the header row (report style).
        show_column_headers, set_show_column_headers: bool => Dirty::PAINT;
        /// `AutoSort`: clicking a column header sorts by that column.
        auto_sort, set_auto_sort: bool;
        /// `SmallImages`: the image list the items draw their `ImageIndex` from.
        small_images, set_small_images: Option<ComponentId> => Dirty::PAINT;
        /// `LargeImages`: the item pictures of the icon style.
        large_images, set_large_images: Option<ComponentId> => Dirty::PAINT;
        /// `StateImages`: the pictures of the items' `StateIndex`.
        state_images, set_state_images: Option<ComponentId> => Dirty::PAINT;
        /// `DefaultItemHeight`: the minimum row height, in pixels.
        item_height, set_item_height: i32 => Dirty::PAINT;
        /// `ReadOnly`: the captions cannot be edited in place.
        read_only, set_read_only: bool;
    }
    /// `Columns`: the columns of the report style.
    pub fn columns(&self) -> &Collection<ListColumn> {
        &self.columns
    }
    /// `Columns` for changing: adding, deleting or editing columns repaints the list.
    pub fn columns_mut(&mut self) -> &mut Collection<ListColumn> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        &mut self.columns
    }
    /// `Items`: the rows (empty in an owner-data list).
    pub fn items(&self) -> &[ListItem] {
        &self.items
    }
    /// `Items[i]` for changing; repaints the list.
    pub fn item_mut(&mut self, i: usize) -> Option<&mut ListItem> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        self.items.get_mut(i)
    }
    /// `Items.Count`: the stored items, or an owner-data list's count.
    pub fn item_count(&self) -> usize {
        if self.owner_data {
            self.items_count
        } else {
            self.items.len()
        }
    }
    /// `OwnerData`: the items live in the application, which hands them
    /// out through `OnData` as rows are shown; only the count is stored.
    pub fn owner_data(&self) -> bool {
        self.owner_data
    }
    pub fn set_owner_data(&mut self, v: bool) {
        if v != self.owner_data {
            self.owner_data = v;
            self.reset_selection();
            self.ctl.invalidate();
        }
    }
    /// `Items.Count := n` of an owner-data list.
    pub fn set_items_count(&mut self, n: usize) {
        self.items_count = n;
        self.selected = self.selected.filter(|s| *s < n);
        self.sel.retain(|s| *s < n);
        self.anchor = self.anchor.filter(|a| *a < n);
        self.top = self.top.min(n.saturating_sub(1));
        self.editing = None;
        self.ctl.invalidate();
    }
    /// `MultiSelect`: several items can be selected (Ctrl toggles, Shift
    /// selects a range).
    pub fn multi_select(&self) -> bool {
        self.multi_select
    }
    pub fn set_multi_select(&mut self, v: bool) {
        if v != self.multi_select {
            self.multi_select = v;
            self.sel = self.selected.into_iter().collect();
            self.ctl.invalidate();
        }
    }
    /// `HotTrack`: the item under the mouse is highlighted.
    pub fn hot_track(&self) -> bool {
        self.hot_track
    }
    pub fn set_hot_track(&mut self, v: bool) {
        self.hot_track = v;
        self.hot = None;
        self.ctl.invalidate();
    }
    /// `SortType`: keeps the items sorted by caption, data or both
    /// (without `OnCompare`; [`alpha_sort`](Self::alpha_sort) asks it).
    pub fn sort_type(&self) -> ListViewSortType {
        self.sort_type
    }
    pub fn set_sort_type(&mut self, t: ListViewSortType) {
        self.sort_type = t;
        if t != ListViewSortType::None {
            let mut cmp = Self::type_compare(t);
            self.reorder(&mut |a, b| cmp(a, b));
        }
    }
    fn type_compare(t: ListViewSortType) -> impl FnMut(&ListItem, &ListItem) -> std::cmp::Ordering {
        move |a, b| {
            let text = || a.caption.to_lowercase().cmp(&b.caption.to_lowercase());
            match t {
                ListViewSortType::None => std::cmp::Ordering::Equal,
                ListViewSortType::Data => a.data.cmp(&b.data),
                ListViewSortType::Text => text(),
                ListViewSortType::Both => text().then(a.data.cmp(&b.data)),
            }
        }
    }
    /// Sorts the stored items with `cmp`, keeping the selection on its
    /// items.
    fn reorder(&mut self, cmp: &mut dyn FnMut(&ListItem, &ListItem) -> std::cmp::Ordering) {
        let keyed: Vec<(usize, ListItem)> = std::mem::take(&mut self.items)
            .into_iter()
            .enumerate()
            .collect();
        let sorted = merge_sort(keyed, &mut |a, b| cmp(&a.1, &b.1));
        self.apply_order(sorted);
    }
    /// Takes the items in a new order (`(old index, item)`), moving the
    /// selection along.
    fn apply_order(&mut self, sorted: Vec<(usize, ListItem)>) {
        let mut new_of = vec![0; sorted.len()];
        for (new, (old, _)) in sorted.iter().enumerate() {
            new_of[*old] = new;
        }
        let map = |i: usize| new_of.get(i).copied();
        self.selected = self.selected.and_then(map);
        self.anchor = self.anchor.and_then(map);
        self.sel = self.sel.iter().filter_map(|i| map(*i)).collect();
        self.editing = None;
        self.items = sorted.into_iter().map(|k| k.1).collect();
        self.ctl.invalidate();
    }
    /// `CustomSort`: sorts the items with `cmp`.
    pub fn custom_sort(&mut self, mut cmp: impl FnMut(&ListItem, &ListItem) -> std::cmp::Ordering) {
        self.reorder(&mut cmp);
    }
    /// `AlphaSort`: sorts with `OnCompare` when assigned, else by
    /// `SortType` (caption when it is `stNone`).
    pub fn alpha_sort(&mut self, app: &mut App) {
        if self.owner_data {
            return;
        }
        if self.on_compare.is_assigned() {
            // The items stay in place while the handlers run (CTRLS-29).
            let keyed: Vec<(usize, ListItem)> = self.items.iter().cloned().enumerate().collect();
            let count = keyed.len();
            let ev = std::mem::take(&mut self.on_compare);
            let sorted = merge_sort(keyed, &mut |a, b| {
                let mut args = ListViewCompareArgs {
                    item1: a.1.clone(),
                    item2: b.1.clone(),
                    compare: 0,
                };
                ev.fire(
                    app,
                    crate::component::ComponentAccess::as_component_mut(self),
                    &mut args,
                );
                args.compare.cmp(&0)
            });
            self.on_compare.restore(ev);
            if self.items.len() == count {
                self.apply_order(sorted);
            }
        } else {
            let t = if self.sort_type == ListViewSortType::None {
                ListViewSortType::Text
            } else {
                self.sort_type
            };
            let mut cmp = Self::type_compare(t);
            self.reorder(&mut |a, b| cmp(a, b));
        }
    }
    fn reset_selection(&mut self) {
        self.selected = None;
        self.sel.clear();
        self.anchor = None;
        self.top = 0;
        self.hot = None;
        self.editing = None;
    }
    /// `Items.Add`: appends an item, returns its index.
    pub fn add_item(&mut self, item: ListItem) -> usize {
        self.items.push(item);
        self.ctl.invalidate();
        self.items.len() - 1
    }
    /// `Items.Insert`: puts `item` at `index` (at the end when past it),
    /// moving the selection along, and fires `OnInsert`.
    pub fn insert_item(&mut self, app: &mut App, index: usize, item: ListItem) -> usize {
        let at = index.min(self.items.len());
        self.items.insert(at, item);
        let shift = |i: usize| if i >= at { i + 1 } else { i };
        self.selected = self.selected.map(shift);
        self.anchor = self.anchor.map(shift);
        self.sel = self.sel.iter().map(|i| shift(*i)).collect();
        self.editing = None;
        self.ctl.invalidate();
        let mut a = ListItemArgs { index: Some(at) };
        crate::fire!(self.on_insert, app, self, &mut a);
        at
    }
    /// `Items.Delete(i)`: a selection after `i` moves with its item; the
    /// deleted item's selection is dropped.
    pub fn delete_item(&mut self, i: usize) {
        if i < self.items.len() {
            self.items.remove(i);
            let shift = |s: usize| {
                if s == i {
                    None
                } else if s > i {
                    Some(s - 1)
                } else {
                    Some(s)
                }
            };
            self.selected = self.selected.and_then(shift);
            self.anchor = self.anchor.and_then(shift);
            self.sel = self.sel.iter().filter_map(|s| shift(*s)).collect();
            self.hot = None;
            self.editing = None;
            self.top = self.top.min(self.items.len().saturating_sub(1));
            self.ctl.invalidate();
        }
    }
    /// [`delete_item`](Self::delete_item) firing `OnDeletion` first.
    pub fn delete(&mut self, app: &mut App, i: usize) {
        if i < self.items.len() {
            let mut a = ListItemArgs { index: Some(i) };
            crate::fire!(self.on_deletion, app, self, &mut a);
            self.delete_item(i);
        }
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.items_count = 0;
        self.reset_selection();
        self.ctl.invalidate();
    }
    /// Appends a column of `width` pixels.
    pub fn add_column(&mut self, caption: impl Into<String>, width: i32) {
        self.columns.push(ListColumn {
            caption: caption.into(),
            width,
            ..Default::default()
        });
        self.ctl.invalidate();
    }
    /// `ItemFocused` (the selected item of a single-selection list).
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Selects item `i` alone (no events).
    pub fn set_selected(&mut self, i: Option<usize>) {
        self.selected = i.filter(|i| *i < self.item_count());
        self.sel = self.selected.into_iter().collect();
        self.anchor = self.selected;
        self.ctl.invalidate();
    }
    /// `ItemIndex`: the focused item when it is selected, else the first
    /// selected one; -1 for none.
    pub fn item_index(&self) -> i32 {
        match self.selected {
            Some(s) if self.is_selected(s) => s as i32,
            _ => self.sel.first().map_or(-1, |i| *i as i32),
        }
    }
    pub fn set_item_index(&mut self, i: i32) {
        self.set_selected(usize::try_from(i).ok());
    }
    /// `ItemFocused`.
    pub fn item_focused(&self) -> Option<usize> {
        self.selected
    }
    /// Moves the focus without changing a multi-selection.
    pub fn set_item_focused(&mut self, i: Option<usize>) {
        if self.multi_select {
            self.selected = i.filter(|i| *i < self.item_count());
            self.ctl.invalidate();
        } else {
            self.set_selected(i);
        }
    }
    /// `Items[i].Selected`.
    pub fn is_selected(&self, i: usize) -> bool {
        if self.multi_select {
            self.sel.contains(&i)
        } else {
            self.selected == Some(i)
        }
    }
    /// `Items[i].Selected := v`.
    pub fn set_item_selected(&mut self, i: usize, v: bool) {
        if i >= self.item_count() {
            return;
        }
        if !self.multi_select {
            if v {
                self.set_selected(Some(i));
            } else if self.selected == Some(i) {
                self.set_selected(None);
            }
            return;
        }
        if v {
            self.sel.insert(i);
        } else {
            self.sel.remove(&i);
        }
        self.ctl.invalidate();
    }
    /// `SelCount`.
    pub fn sel_count(&self) -> usize {
        if self.multi_select {
            self.sel.len()
        } else {
            self.selected.is_some() as usize
        }
    }
    /// The selected items, in order.
    pub fn selected_indexes(&self) -> Vec<usize> {
        if self.multi_select {
            self.sel.iter().copied().collect()
        } else {
            self.selected.into_iter().collect()
        }
    }
    /// `SelectAll` (multi-select lists).
    pub fn select_all(&mut self) {
        if self.multi_select {
            self.sel = (0..self.item_count()).collect();
            self.ctl.invalidate();
        }
    }
    /// `ClearSelection`.
    pub fn clear_selection(&mut self) {
        self.sel.clear();
        if !self.multi_select {
            self.selected = None;
        }
        self.ctl.invalidate();
    }
    pub fn sort_column(&self) -> Option<usize> {
        self.sort_column
    }
    pub fn sort_direction(&self) -> SortDirection {
        self.sort_direction
    }
    /// Sorts the items by the text of `col` (numbers compare as numbers,
    /// before the texts).
    pub fn sort(&mut self, col: usize, dir: SortDirection) {
        // The keys are made once per item, and form a total order (mixing
        // number and text comparisons pairwise does not, and `sort_by` may
        // panic on such a comparator).
        let mut keyed: Vec<(Option<f64>, String, usize, ListItem)> =
            std::mem::take(&mut self.items)
                .into_iter()
                .enumerate()
                .map(|(i, item)| {
                    let t = item.text(col);
                    let (num, low) = (t.trim().parse::<f64>().ok(), t.to_lowercase());
                    (num, low, i, item)
                })
                .collect();
        keyed.sort_by(|a, b| {
            let o = match (a.0, b.0) {
                (Some(p), Some(q)) => p.total_cmp(&q),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.1.cmp(&b.1),
            };
            if dir == SortDirection::Descending {
                o.reverse()
            } else {
                o
            }
        });
        self.apply_order(keyed.into_iter().map(|k| (k.2, k.3)).collect());
        self.sort_column = Some(col);
        self.sort_direction = dir;
    }
    /// Item `i` as shown: the stored one, or an owner-data item through
    /// `OnData`.
    pub fn item(&self, app: &App, i: usize) -> Option<ListItem> {
        if !self.owner_data {
            return self.items.get(i).cloned();
        }
        if i >= self.items_count {
            return None;
        }
        Some(self.request(app, &mut RecordingCanvas::new(), i))
    }
    fn request(&self, app: &App, c: &mut dyn Canvas, i: usize) -> ListItem {
        let mut a = ListViewDataArgs {
            index: i,
            item: ListItem::default(),
        };
        self.on_data.fire(app, self, c, &mut a);
        a.item
    }
    /// `FindCaption`: the first item from `start` (after it unless
    /// `inclusive`) whose caption is `value` (or starts with it, `partial`),
    /// wrapping around when `wrap`.  An owner-data list asks `OnDataFind`.
    pub fn find_caption(
        &mut self,
        app: &mut App,
        start: usize,
        value: &str,
        partial: bool,
        inclusive: bool,
        wrap: bool,
    ) -> Option<usize> {
        let first = if inclusive { start } else { start + 1 };
        if self.owner_data {
            let mut a = ListViewDataFindArgs {
                find: value.to_string(),
                start: first,
                partial,
                wrap,
                index: None,
            };
            crate::fire!(self.on_data_find, app, self, &mut a);
            return a.index.filter(|i| *i < self.items_count);
        }
        let low = value.to_lowercase();
        let hit = |it: &ListItem| {
            let c = it.caption.to_lowercase();
            if partial {
                c.starts_with(&low)
            } else {
                c == low
            }
        };
        let n = self.items.len();
        let first = first.min(n);
        let order: Vec<usize> = if wrap {
            (first..n).chain(0..first).collect()
        } else {
            (first..n).collect()
        };
        order.into_iter().find(|i| hit(&self.items[*i]))
    }
    /// `FindData`: the first item from `start` with `data`.
    pub fn find_data(&self, start: usize, data: u64, inclusive: bool, wrap: bool) -> Option<usize> {
        let n = self.items.len();
        let first = (if inclusive { start } else { start + 1 }).min(n);
        let order: Vec<usize> = if wrap {
            (first..n).chain(0..first).collect()
        } else {
            (first..n).collect()
        };
        order.into_iter().find(|i| self.items[*i].data == data)
    }
    /// The items as `.rfm` lines: caption and sub-items separated by tabs,
    /// then the item's `ImageIndex`, `StateIndex` and `Checked` (see
    /// [`ITEM_ATTRS`]) when they are not the defaults.
    fn item_lines(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|i| {
                let text = std::iter::once(i.caption.clone())
                    .chain(i.sub_items.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\t");
                text + &join_item_attrs(&[
                    ("ImageIndex", i.image_index, -1),
                    ("StateIndex", i.state_index, -1),
                    ("Checked", i.checked as i32, 0),
                ])
            })
            .collect()
    }
    fn set_item_lines(&mut self, lines: Vec<String>) {
        self.items = lines
            .into_iter()
            .map(|l| {
                let (text, attrs) = split_item_attrs(&l);
                let mut parts = text.split('\t').map(|s| s.to_string());
                let caption = parts.next().unwrap_or_default();
                let mut item = ListItem {
                    caption,
                    sub_items: parts.collect(),
                    ..Default::default()
                };
                for (k, v) in attrs {
                    match k {
                        "ImageIndex" => item.image_index = v,
                        "StateIndex" => item.state_index = v,
                        "Checked" => item.checked = v != 0,
                        _ => {}
                    }
                }
                item
            })
            .collect();
        self.reset_selection();
        if self.sort_type != ListViewSortType::None {
            let t = self.sort_type;
            self.set_sort_type(t);
        }
        self.ctl.invalidate();
    }
    pub fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        self.ctl.grid_cell.set(m.character_cell());
        match m.character_cell() {
            Some(c) => c.cy,
            None if crate::visuals::ml::on() => self
                .item_height
                .max(m.text_height(&self.ctl.font) + 4)
                .max(crate::visuals::ml::row_h()),
            None => self.item_height.max(m.text_height(&self.ctl.font) + 4),
        }
    }
    /// The row height with the icon style's large pictures.
    fn row_height_with(&self, app: &App, m: &dyn TextMetrics) -> i32 {
        let rh = self.row_height(m);
        if self.view_style == ViewStyle::Icon
            && m.character_cell().is_none()
            && let Some(il) = self.large_images.and_then(|i| app.get::<ImageList>(i))
        {
            return rh.max(il.height + 4);
        }
        rh
    }
    fn header_height(&self, m: &dyn TextMetrics) -> i32 {
        if self.view_style == ViewStyle::Report && self.show_column_headers {
            if crate::visuals::ml::on() {
                crate::visuals::ml::row_h()
            } else {
                self.row_height(m) + if m.character_cell().is_some() { 0 } else { 4 }
            }
        } else {
            0
        }
    }
    fn page_with(&self, m: &dyn TextMetrics, rh: i32) -> usize {
        ((self.client_height() - self.room.get().1 - self.header_height(m)) / rh.max(1)).max(1)
            as usize
    }
    fn page(&self, app: &App) -> usize {
        let m = app.metrics();
        self.page_with(m, self.row_height_with(app, m))
    }
    /// The column widths after `AutoSize`, `MinWidth` and `MaxWidth`.
    pub fn column_widths(&self) -> Vec<i32> {
        let fixed: i32 = self
            .columns
            .iter()
            .filter(|c| !c.auto_size)
            .map(|c| c.clamp_width(c.width))
            .sum();
        let autos = self.columns.iter().filter(|c| c.auto_size).count() as i32;
        let share = if autos > 0 {
            ((self.client_width() - fixed) / autos).max(0)
        } else {
            0
        };
        self.columns
            .iter()
            .map(|c| c.clamp_width(if c.auto_size { share } else { c.width }))
            .collect()
    }
    /// Column edges (x of each column's left, plus the end).
    fn column_lefts(&self) -> Vec<i32> {
        let mut x = -self.left.min(self.max_left());
        let mut out = vec![x];
        for w in self.column_widths() {
            x += w;
            out.push(x);
        }
        if self.columns.is_empty() {
            out.push(self.client_width());
        }
        out
    }
    /// How far a report view can scroll sideways: the columns' width past
    /// the client width.
    fn max_left(&self) -> i32 {
        if self.view_style != ViewStyle::Report {
            return 0;
        }
        let total: i32 = self.column_widths().iter().sum();
        (total - (self.client_width() - self.room.get().0)).max(0)
    }
    /// The room the scroll bars take off the right and the bottom: a bar is there when the items
    /// (the columns) do not all fit in what the other bar leaves (CTRLS-07).
    fn bar_room(&self, app: &App, m: &dyn TextMetrics) -> (i32, i32) {
        let rh = self.row_height_with(app, m);
        let (bw, bh) = m.character_cell().map_or((16, 16), |c| (c.cx, c.cy));
        let report = self.view_style == ViewStyle::Report;
        let total_w: i32 = if report {
            self.column_widths().iter().sum()
        } else {
            0
        };
        let (cw, ch, hh) = (
            self.client_width(),
            self.client_height(),
            self.header_height(m),
        );
        let n = self.item_count();
        let v_needed = |hroom: i32| n > (((ch - hroom - hh) / rh.max(1)).max(1) as usize);
        let h_needed = |vroom: i32| report && total_w > cw - vroom;
        let mut v = v_needed(0);
        let mut h = h_needed(if v { bw } else { 0 });
        if h && !v {
            v = v_needed(bh);
        }
        if v {
            h = h_needed(bw);
        }
        (if v { bw } else { 0 }, if h { bh } else { 0 })
    }
    fn refresh_room(&self, app: &App, m: &dyn TextMetrics) -> (i32, i32) {
        let r = self.bar_room(app, m);
        self.room.set(r);
        r
    }
    /// The vertical scroll bar (below the header) and the range of `top`,
    /// when the items do not all fit.
    fn vbar(&self, app: &App, m: &dyn TextMetrics) -> Option<(super::vscroll::BarGeom, usize)> {
        let (rw, rh) = self.refresh_room(app, m);
        if rw == 0 {
            return None;
        }
        let page = self.page_with(m, self.row_height_with(app, m));
        let range = self.item_count().saturating_sub(page);
        super::vscroll::geom_w(
            Rect::new(0, 0, self.client_width(), self.client_height() - rh),
            self.header_height(m),
            rw,
            range,
            page,
            self.top,
        )
        .map(|g| (g, range))
    }
    /// The horizontal scroll bar and the range of `left` (pixels), when the columns are wider than
    /// the client area.
    fn hbar(&self, app: &App, m: &dyn TextMetrics) -> Option<(super::vscroll::BarGeom, usize)> {
        let (rw, rh) = self.refresh_room(app, m);
        if rh == 0 {
            return None;
        }
        let range = self.max_left().max(0) as usize;
        super::vscroll::hgeom(
            Rect::new(0, 0, self.client_width() - rw, self.client_height()),
            0,
            rh,
            range,
            (self.client_width() - rw).max(1) as usize,
            self.left.max(0) as usize,
        )
        .map(|g| (g, range))
    }
    fn check_width(&self, m: &dyn TextMetrics) -> i32 {
        if self.checkboxes {
            m.character_cell().map_or(20, |c| c.cx * 4)
        } else {
            0
        }
    }
    /// `GetItemAt(x, y)`: the item at a point of the control.
    pub fn get_item_at(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let m = app.metrics();
        let hh = self.header_height(m);
        if y < hh || x < 0 || x >= self.ctl.width() || y >= self.client_height() - self.room.get().1
        {
            return None;
        }
        let i = self.top + ((y - hh) / self.row_height_with(app, m).max(1)) as usize;
        (i < self.item_count()).then_some(i)
    }
    /// The rectangle of item `i`'s row (`DisplayRect`), when it is shown.
    pub fn item_rect(&self, app: &App, i: usize) -> Option<Rect> {
        let m = app.metrics();
        let rh = self.row_height_with(app, m);
        if i < self.top || i >= self.top + self.page_with(m, rh) || i >= self.item_count() {
            return None;
        }
        let y = self.header_height(m) + (i - self.top) as i32 * rh;
        Some(Rect::new(0, y, self.client_width(), y + rh))
    }
    /// How far a report view is scrolled sideways, in pixels.
    pub fn scroll_left(&self) -> i32 {
        self.left
    }
    /// `TopItem`: the first row shown.
    pub fn top_index(&self) -> usize {
        self.top
    }
    fn scroll_to(&mut self, app: &App, i: usize) {
        let page = self.page(app);
        if i < self.top {
            self.top = i;
        } else if i >= self.top + page {
            self.top = i + 1 - page;
        }
    }
    /// Moves the focus (and selection) to `i` as the user does: `OnChanging`
    /// may refuse; `OnSelectItem` and `OnChange` follow.  `extend` selects
    /// the range from the anchor, `toggle` flips `i` (multi-select).
    fn select_index_ex(&mut self, app: &mut App, i: Option<usize>, extend: bool, toggle: bool) {
        let i = i.filter(|i| *i < self.item_count());
        let multi_op = self.multi_select && (extend || toggle);
        if i == self.selected
            && !multi_op
            && (!self.multi_select
                || self.sel.len() == i.is_some() as usize
                    && i.is_none_or(|i| self.sel.contains(&i)))
        {
            return;
        }
        let mut ch = ListViewChangingArgs {
            index: i,
            allow: true,
        };
        crate::fire!(self.on_changing, app, self, &mut ch);
        if !ch.allow {
            return;
        }
        self.commit_edit(app);
        if self.multi_select {
            match i {
                Some(i) if extend => {
                    let a = self
                        .anchor
                        .unwrap_or(i)
                        .min(self.item_count().saturating_sub(1));
                    self.sel = (a.min(i)..=a.max(i)).collect();
                }
                Some(i) if toggle => {
                    if !self.sel.remove(&i) {
                        self.sel.insert(i);
                    }
                    self.anchor = Some(i);
                }
                Some(i) => {
                    self.sel = std::iter::once(i).collect();
                    self.anchor = Some(i);
                }
                None => self.sel.clear(),
            }
        } else {
            self.anchor = i;
        }
        self.selected = i;
        if let Some(i) = i {
            self.scroll_to(app, i);
        }
        self.ctl.invalidate();
        let mut a = ListItemArgs { index: i };
        crate::fire!(self.on_select_item, app, self, &mut a);
        let mut a = ListItemArgs { index: i };
        crate::fire!(self.on_change, app, self, &mut a);
    }
    fn select_index(&mut self, app: &mut App, i: Option<usize>) {
        self.select_index_ex(app, i, false, false);
    }
    /// The item being edited in place, if any.
    pub fn editing(&self) -> Option<usize> {
        self.editing.as_ref().map(|e| e.0)
    }
    /// The in-place editor's text.
    pub fn editor_text(&self) -> Option<String> {
        self.editing.as_ref().map(|e| e.1.text())
    }
    /// `Items[i].EditCaption`: starts editing item `i`'s caption in place
    /// (unless `ReadOnly` or `OnEditing` refuses); whether it started.
    pub fn edit_caption(&mut self, app: &mut App, i: usize) -> bool {
        if self.read_only || i >= self.item_count() {
            return false;
        }
        self.commit_edit(app);
        let mut a = ListViewEditingArgs {
            index: i,
            allow: true,
        };
        crate::fire!(self.on_editing, app, self, &mut a);
        if !a.allow {
            return false;
        }
        let caption = self.item(app, i).map(|it| it.caption).unwrap_or_default();
        let mut e = LineEditor::new(&caption);
        e.select_all();
        self.editing = Some((i, e));
        self.scroll_to(app, i);
        self.ctl.invalidate();
        true
    }
    /// Ends editing in place, keeping the new caption (`OnEdited`).
    pub fn commit_edit(&mut self, app: &mut App) {
        let Some((i, e)) = self.editing.take() else {
            return;
        };
        let mut a = ListViewEditedArgs {
            index: i,
            text: e.text(),
            accept: true,
        };
        crate::fire!(self.on_edited, app, self, &mut a);
        if a.accept
            && let Some(it) = self.items.get_mut(i)
        {
            it.caption = a.text;
        }
        self.ctl.invalidate();
    }
    /// Ends editing in place, dropping the change.
    pub fn cancel_edit(&mut self) {
        if self.editing.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn toggle_checked(&mut self, app: &mut App, i: usize) {
        if let Some(it) = self.items.get_mut(i) {
            it.checked = !it.checked;
            self.ctl.invalidate();
            let mut a = ListItemArgs { index: Some(i) };
            crate::fire!(self.on_item_checked, app, self, &mut a);
        }
    }
}

crate::impl_component!(ListView, class = "ListView", control = ctl);
impl Component for ListView {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// Report style: one column per caption, the rows' other texts as
/// subitems; each item's row is in its `Data` (a header click sorts).
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for ListView {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let same = self.columns.len() == items.captions.len()
            && self
                .columns
                .iter()
                .zip(&items.captions)
                .all(|(c, s)| c.caption == *s);
        if !same {
            let cols = self.columns_mut();
            while cols.len() > items.captions.len() {
                cols.delete(cols.len() - 1);
            }
            for (i, s) in items.captions.iter().enumerate() {
                match cols.get_mut(i) {
                    Some(c) => c.caption = s.clone(),
                    None => {
                        cols.push(ListColumn {
                            caption: s.clone(),
                            width: 100,
                            ..Default::default()
                        });
                    }
                }
            }
        }
        self.clear();
        for (i, r) in items.rows.iter().enumerate() {
            let caption = r.first().cloned().unwrap_or_default();
            self.add_item(ListItem {
                caption,
                sub_items: r.iter().skip(1).cloned().collect(),
                data: i as u64,
                ..Default::default()
            });
        }
    }
    fn bound_index(&self) -> Option<usize> {
        let i = usize::try_from(self.item_index()).ok()?;
        self.items().get(i).map(|it| it.data as usize)
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        let i = row.and_then(|r| self.items().iter().position(|it| it.data == r as u64));
        self.set_selected(i);
    }
}

impl Control for ListView {
    #[cfg(feature = "accessibility")]
    fn native_selection_changed(&mut self, app: &mut App, index: i32) {
        if let Ok(i) = usize::try_from(index)
            && i < self.item_count()
            && self.ctl.enabled()
        {
            self.select_index(app, Some(i));
        }
    }

    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        self.ctl.cell_frame_insets()
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        if self.editing.is_some() {
            return key != VirtualKey::TAB;
        }
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::SPACE
                | VirtualKey(0x71)
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left && args.button != MouseButton::Right {
            return;
        }
        if args.button == MouseButton::Left
            && let Some((g, range)) = self.vbar(app, app.metrics())
            && g.track.contains(Point::new(args.x, args.y))
        {
            self.commit_edit(app);
            if g.thumb.contains(Point::new(args.x, args.y)) {
                self.sb_drag = Some(args.y - g.thumb.top);
            } else {
                let page = self.page(app);
                self.top = if args.y < g.thumb.top {
                    self.top.saturating_sub(page)
                } else {
                    (self.top + page).min(range)
                };
                self.ctl.invalidate();
            }
            return;
        }
        if args.button == MouseButton::Left
            && let Some((g, range)) = self.hbar(app, app.metrics())
            && g.track.contains(Point::new(args.x, args.y))
        {
            self.commit_edit(app);
            if g.thumb.contains(Point::new(args.x, args.y)) {
                self.hb_drag = Some(args.x - g.thumb.left);
            } else {
                let page = (self.client_width() - self.room.get().0).max(1);
                self.left = if args.x < g.thumb.left {
                    (self.left - page).max(0)
                } else {
                    (self.left + page).min(range as i32)
                };
                self.ctl.invalidate();
            }
            return;
        }
        let hh = self.header_height(app.metrics());
        if args.y < hh {
            if args.button != MouseButton::Left {
                return;
            }
            self.commit_edit(app);
            // Header: sort / OnColumnClick.
            let lefts = self.column_lefts();
            if let Some(col) =
                (0..lefts.len() - 1).find(|i| args.x >= lefts[*i] && args.x < lefts[i + 1])
            {
                let mut a = ColumnClickArgs { column: col };
                crate::fire!(self.on_column_click, app, self, &mut a);
                if self.auto_sort && !self.owner_data {
                    let dir = if self.sort_column == Some(col)
                        && self.sort_direction == SortDirection::Ascending
                    {
                        SortDirection::Descending
                    } else {
                        SortDirection::Ascending
                    };
                    self.sort(col, dir);
                }
            }
            return;
        }
        let Some(i) = self.get_item_at(app, args.x, args.y) else {
            self.commit_edit(app);
            if !self.multi_select || !args.shift.contains(ShiftKey::Ctrl) {
                self.select_index(app, None);
            }
            return;
        };
        if args.button == MouseButton::Right {
            // A right click on a selected item keeps a multi-selection.
            if !self.is_selected(i) {
                self.select_index(app, Some(i));
            }
            return;
        }
        let on_check = self.checkboxes && args.x < self.check_width(app.metrics());
        let plain = !args.shift.contains(ShiftKey::Ctrl) && !args.shift.contains(ShiftKey::Shift);
        let again = plain
            && !on_check
            && self.selected == Some(i)
            && self.is_selected(i)
            && self.sel_count() <= 1
            && self.editing.is_none();
        self.select_index_ex(
            app,
            Some(i),
            args.shift.contains(ShiftKey::Shift),
            args.shift.contains(ShiftKey::Ctrl),
        );
        if on_check {
            self.toggle_checked(app, i);
        } else if again {
            // A click on the selected item edits its caption.
            self.edit_caption(app, i);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if let (Some(grab), Some((g, range))) = (self.sb_drag, self.vbar(app, app.metrics())) {
            self.top = super::vscroll::top_from_drag(&g, range, args.y - grab - g.track.top);
            self.ctl.invalidate();
            return;
        }
        if let (Some(grab), Some((g, range))) = (self.hb_drag, self.hbar(app, app.metrics())) {
            self.left =
                super::vscroll::left_from_drag(&g, range, args.x - grab - g.track.left) as i32;
            self.ctl.invalidate();
            return;
        }
        if !self.hot_track && !self.on_info_tip.is_assigned() {
            return;
        }
        let hot = self.get_item_at(app, args.x, args.y);
        if hot != self.hot {
            self.hot = hot;
            if self.hot_track {
                self.ctl.invalidate();
            }
            if let Some(i) = hot
                && self.on_info_tip.is_assigned()
            {
                let tip = self.item(app, i).map(|it| it.caption).unwrap_or_default();
                let mut a = ListViewInfoTipArgs { index: i, tip };
                crate::fire!(self.on_info_tip, app, self, &mut a);
                self.ctl.set_hint(a.tip);
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.sb_drag.take().is_some() | self.hb_drag.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() && self.hot_track {
            self.ctl.invalidate();
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        self.cancel_edit();
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled && args.shift.contains(ShiftKey::Shift) && self.max_left() > 0 {
            // Shift+wheel scrolls the columns sideways.
            let step = 48;
            self.left = if args.delta > 0 {
                (self.left - step).max(0)
            } else {
                (self.left + step).min(self.max_left())
            };
            self.ctl.invalidate();
            args.handled = true;
        } else if !args.handled {
            let max = self.item_count().saturating_sub(self.page(app));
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
        if let Some((_, e)) = self.editing.as_mut() {
            match key {
                VirtualKey::RETURN => self.commit_edit(app),
                VirtualKey::ESCAPE => self.cancel_edit(),
                _ => {
                    if e.key(app, key, args.shift) == LineChange::Ignored {
                        return;
                    }
                }
            }
            self.ctl.invalidate();
            args.key = None;
            return;
        }
        let n = self.item_count();
        if n == 0 {
            return;
        }
        let page = self.page(app);
        let cur = self.selected;
        let next = match key {
            VirtualKey::UP => Some(cur.map_or(0, |i| i.saturating_sub(1))),
            VirtualKey::DOWN => Some(cur.map_or(0, |i| (i + 1).min(n - 1))),
            VirtualKey::HOME => Some(0),
            VirtualKey::END => Some(n - 1),
            VirtualKey::PRIOR => Some(cur.map_or(0, |i| i.saturating_sub(page))),
            VirtualKey::NEXT => Some(cur.map_or(0, |i| (i + page).min(n - 1))),
            VirtualKey::SPACE if self.checkboxes => {
                if let Some(i) = cur {
                    self.toggle_checked(app, i);
                }
                None
            }
            VirtualKey(0x71) => {
                // F2
                if let Some(i) = cur {
                    self.edit_caption(app, i);
                }
                None
            }
            _ => return,
        };
        if next.is_some() {
            self.select_index_ex(app, next, args.shift.contains(ShiftKey::Shift), false);
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if let Some((_, e)) = self.editing.as_mut()
            && !ch.is_control()
        {
            e.type_char(ch);
            args.ch = None;
            self.ctl.invalidate();
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        self.commit_edit(app);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        match (&self.editing, cmd) {
            (
                Some(_),
                EditCommand::Copy | EditCommand::Cut | EditCommand::Paste | EditCommand::SelectAll,
            ) => true,
            (None, EditCommand::Copy) => self.sel_count() > 0 && !self.owner_data,
            (None, EditCommand::SelectAll) => self.multi_select,
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        if let Some((_, e)) = self.editing.as_mut() {
            let done = match cmd {
                EditCommand::Copy => e.copy(app),
                EditCommand::Cut => e.cut(app),
                EditCommand::Paste => e.paste(app),
                EditCommand::SelectAll => {
                    e.select_all();
                    true
                }
                _ => false,
            };
            self.ctl.invalidate();
            return done;
        }
        match cmd {
            EditCommand::Copy if !self.owner_data && self.sel_count() > 0 => {
                // One line per item, the columns separated by tabs.
                let text: Vec<String> = self
                    .selected_indexes()
                    .iter()
                    .filter_map(|i| self.items.get(*i))
                    .map(|it| {
                        std::iter::once(it.caption.clone())
                            .chain(it.sub_items.iter().cloned())
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect();
                app.set_clipboard_text(&text.join("\n"));
                true
            }
            EditCommand::SelectAll if self.multi_select => {
                self.select_all();
                true
            }
            _ => false,
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        self.ctl.grid_cell.set(c.character_cell());
        self.refresh_room(app, c);
        let o = self.client_origin();
        let old = c.set_origin(c.origin().offset(o.x, o.y));
        let (w, h) = (self.client_width(), self.client_height());
        let rh = self.row_height_with(app, c);
        let hh = self.header_height(c);
        let report = self.view_style == ViewStyle::Report;
        let lefts = if report {
            self.column_lefts()
        } else {
            vec![0, w]
        };
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let look = crate::visuals::row_look();
        let pad = c.character_cell().map_or(4, |cc| cc.cx);
        let cw = self.check_width(c);
        let il = if self.view_style == ViewStyle::Icon && self.large_images.is_some() {
            self.large_images
        } else {
            self.small_images
        }
        .and_then(|i| app.get::<ImageList>(i));
        let small = self.small_images.and_then(|i| app.get::<ImageList>(i));
        let state_il = self.state_images.and_then(|i| app.get::<ImageList>(i));
        // Header.
        if hh > 0 {
            if !coarse && crate::visuals::ml::on() {
                c.fill_rect(Rect::new(0, 0, w, hh), crate::visuals::ml::container());
            } else if !coarse {
                c.fill_rect(Rect::new(0, 0, w, hh), Color::WINDOW);
                c.line(
                    Point::new(0, hh - 1),
                    Point::new(w - 1, hh - 1),
                    crate::graphics::themed_color(
                        Color::Rgb(229, 229, 229),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.2,
                    ),
                    PenStyle::Solid,
                );
            }
            for (i, col) in self.columns.iter().enumerate() {
                let r = Rect::new(lefts[i], 0, lefts[i + 1], hh);
                let mut caption = col.caption.clone();
                if self.sort_column == Some(i) {
                    let up = self.sort_direction == SortDirection::Ascending;
                    caption.push_str(match (coarse, up) {
                        (true, true) => " ▴",
                        (true, false) => " ▾",
                        (false, true) => " ^",
                        (false, false) => " v",
                    });
                }
                if coarse
                    && let Some(g) = small
                        .filter(|_| col.image_index >= 0)
                        .and_then(|il| il.cell_glyph(col.image_index))
                {
                    caption = crate::comctrls::cell_icons::captioned(Some(g), &caption);
                }
                let mut left = r.left + pad;
                if let (Some(il), true) = (small, col.image_index >= 0 && !coarse) {
                    il.draw(
                        c,
                        Point::new(left, (hh - il.height) / 2),
                        col.image_index,
                        info.enabled,
                    );
                    left += il.width + 3;
                }
                let t = fit_text(c, &caption, (r.right - pad - left).max(0), &info.font);
                c.text_rect(
                    Rect::new(left, r.top, r.right - pad, r.bottom),
                    &t,
                    &info.font,
                    if crate::visuals::ml::on() && info.enabled {
                        crate::visuals::ml::on_variant()
                    } else {
                        text
                    },
                    col.alignment,
                    TextLayout::Center,
                );
                if !coarse && !crate::visuals::ml::on() {
                    c.line(
                        Point::new(r.right - 1, 3),
                        Point::new(r.right - 1, hh - 4),
                        crate::graphics::themed_color(
                            Color::Rgb(229, 229, 229),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.2,
                        ),
                        PenStyle::Solid,
                    );
                }
            }
        }
        // Rows: only the visible ones (an owner-data list asks only for them).
        let n = self.item_count();
        let rows = ((h - hh).max(0) + rh - 1) / rh.max(1);
        let last = (self.top + rows.max(0) as usize).min(n);
        if self.owner_data && self.top < last {
            let mut a = ListViewDataHintArgs {
                start: self.top,
                end: last - 1,
            };
            self.on_data_hint.fire(app, self, c, &mut a);
        }
        for i in self.top..last {
            let y = hh + (i - self.top) as i32 * rh;
            let owned;
            let item = if self.owner_data {
                owned = self.request(app, c, i);
                &owned
            } else {
                &self.items[i]
            };
            let selected = self.is_selected(i);
            let mut fg = text;
            let row_right = if report {
                lefts.last().copied().unwrap_or(w).min(w)
            } else {
                w
            };
            let state = OwnerDrawState {
                selected,
                focused: info.focused && self.selected == Some(i),
                disabled: !info.enabled,
                hot: self.hot_track && self.hot == Some(i),
                checked: item.checked,
                default: false,
            };
            let mut da = DrawItemArgs {
                index: i as i32,
                rect: Rect::new(0, y, row_right, y + rh),
                state,
                handled: false,
            };
            self.on_custom_draw_item.fire(app, self, c, &mut da);
            if da.handled {
                continue;
            }
            if selected {
                let sel_r = if self.row_select || !report {
                    Rect::new(0, y, row_right, y + rh)
                } else {
                    Rect::new(cw, y, lefts[1].min(w), y + rh)
                };
                look.paint(c, sel_r, info.focused);
                fg = look.text(info.focused, fg);
            } else if state.hot && !coarse {
                c.fill_rect(Rect::new(0, y, row_right, y + rh), hot_fill());
            }
            if self.checkboxes {
                if coarse {
                    c.text_out(
                        Point::new(0, y),
                        if item.checked { "[x]" } else { "[ ]" },
                        &info.font,
                        fg,
                    );
                } else {
                    let b = Rect::bounds(4, y + (rh - 13) / 2, 13, 13);
                    crate::graphics::paint_check_box(c, b, (item.checked) as u8, true);
                }
            }
            let ncols = if report { self.columns.len().max(1) } else { 1 };
            for col in 0..ncols {
                let (l, r) = (lefts[col], lefts.get(col + 1).copied().unwrap_or(w));
                if col > 0 && self.on_custom_draw_sub_item.is_assigned() {
                    let mut ca = DrawCellArgs {
                        col: col as i32,
                        row: i as i32,
                        rect: Rect::new(l, y, r, y + rh),
                        state,
                        handled: false,
                    };
                    self.on_custom_draw_sub_item.fire(app, self, c, &mut ca);
                    if ca.handled {
                        continue;
                    }
                }
                let mut x = l + pad + if col == 0 { cw } else { 0 };
                if col == 0 && !coarse {
                    if let (Some(sil), true) = (state_il, item.state_index >= 0) {
                        sil.draw(
                            c,
                            Point::new(x, y + (rh - sil.height) / 2),
                            item.state_index,
                            info.enabled,
                        );
                        x += sil.width + 2;
                    }
                    if let (Some(il), true) = (il, item.image_index >= 0) {
                        il.draw(
                            c,
                            Point::new(x, y + (rh - il.height) / 2),
                            item.image_index,
                            info.enabled,
                        );
                        x += il.width + 3;
                    }
                }
                if col == 0
                    && let (Some(il), Some(cell)) = (il, c.character_cell())
                    && il.cell_glyph(item.image_index).is_some()
                {
                    il.draw(c, Point::new(x, y), item.image_index, info.enabled);
                    x += cell.cx * 2;
                }
                let area = Rect::new(x, y, r - pad, y + rh);
                if col == 0
                    && let Some((ei, e)) = &self.editing
                    && *ei == i
                {
                    let box_r = Rect::new(area.left - 2, y, area.right.max(area.left + 40), y + rh);
                    c.fill_rect(box_r, Color::WINDOW);
                    if !coarse {
                        c.frame_rect(box_r, Color::HIGHLIGHT);
                    }
                    e.paint(c, area, &info.font, Color::WINDOW_TEXT, info.focused);
                    continue;
                }
                let align = if report {
                    self.columns
                        .get(col)
                        .map_or(Alignment::LeftJustify, |c| c.alignment)
                } else {
                    Alignment::LeftJustify
                };
                let t = fit_text(c, item.text(col), (r - x - pad).max(0), &info.font);
                let cell_fg = if selected && (col == 0 || self.row_select || !report) {
                    fg
                } else {
                    text
                };
                c.text_rect(area, &t, &info.font, cell_fg, align, TextLayout::Center);
            }
            if self.grid_lines && report && !coarse {
                c.line(
                    Point::new(0, y + rh - 1),
                    Point::new(row_right - 1, y + rh - 1),
                    crate::graphics::themed_color(
                        Color::Rgb(240, 240, 240),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.1,
                    ),
                    PenStyle::Solid,
                );
            }
        }
        if self.grid_lines && report && !coarse {
            for x in lefts.iter().skip(1) {
                c.line(
                    Point::new(x - 1, hh),
                    Point::new(x - 1, h - 1),
                    crate::graphics::themed_color(
                        Color::Rgb(240, 240, 240),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.1,
                    ),
                    PenStyle::Solid,
                );
            }
        }
        if let Some((g, _)) = self.vbar(app, c) {
            super::vscroll::paint(c, &g, self.sb_drag.is_some());
        }
        if let Some((g, _)) = self.hbar(app, c) {
            super::vscroll::paint_h(c, &g, self.hb_drag.is_some());
        }
        let (rw, rh) = self.room.get();
        if rw > 0 && rh > 0 {
            c.fill_rect(
                Rect::new(w - rw, h - rh, w, h),
                crate::graphics::scroll_track_color(),
            );
        }
        c.set_origin(old);
        if self.ctl.border_style() == BorderStyle::Single {
            // (A cell grid frames it with box drawing, a cell thick: see `client_insets`.)
            if crate::visuals::ml::on() && !coarse {
                crate::visuals::ml::ring_rr(
                    c,
                    bounds,
                    12,
                    1,
                    crate::visuals::ml::outline_variant(),
                );
            } else {
                c.frame_rect(bounds, Color::System(SystemColor::BtnShadow));
            }
        }
    }
}

crate::published! {
    impl ListView {
        @base ctl;
        ViewStyle: Ident (view_style, set_view_style);
        Columns: Collection (columns);
        OwnerData: Bool (owner_data, set_owner_data);
        Items: Strings { get(s) s.item_lines(); set(s, v) s.set_item_lines(v); }
        MultiSelect: Bool (multi_select, set_multi_select);
        ReadOnly: Bool (read_only, set_read_only);
        RowSelect: Bool (row_select, set_row_select);
        GridLines: Bool (grid_lines, set_grid_lines);
        Checkboxes: Bool (checkboxes, set_checkboxes);
        ShowColumnHeaders: Bool (show_column_headers, set_show_column_headers);
        AutoSort: Bool (auto_sort, set_auto_sort);
        SortType: Ident (sort_type, set_sort_type);
        HotTrack: Bool (hot_track, set_hot_track);
        SmallImages: Ref (small_images, set_small_images);
        LargeImages: Ref (large_images, set_large_images);
        StateImages: Ref (state_images, set_state_images);
        OnSelectItem: Event (on_select_item);
        OnColumnClick: Event (on_column_click);
        OnItemChecked: Event (on_item_checked);
        OnChange: Event (on_change);
        OnChanging: Event (on_changing);
        OnInsert: Event (on_insert);
        OnDeletion: Event (on_deletion);
        OnEditing: Event (on_editing);
        OnEdited: Event (on_edited);
        OnCompare: Event (on_compare);
        OnData: Event (on_data);
        OnDataHint: Event (on_data_hint);
        OnDataFind: Event (on_data_find);
        OnInfoTip: Event (on_info_tip);
        OnCustomDrawItem: Event (on_custom_draw_item);
        OnCustomDrawSubItem: Event (on_custom_draw_sub_item);
    }
}

/// Registers this module's event argument types.
pub(crate) fn register_listview_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
    use crate::event::{register_args_type, register_paint_args_type};
    register_args_type::<ListViewChangingArgs>("ccl::comctrls::ListViewChangingArgs");
    register_args_type::<ListViewEditingArgs>("ccl::comctrls::ListViewEditingArgs");
    register_args_type::<ListViewEditedArgs>("ccl::comctrls::ListViewEditedArgs");
    register_args_type::<ListViewCompareArgs>("ccl::comctrls::ListViewCompareArgs");
    register_args_type::<ListViewDataFindArgs>("ccl::comctrls::ListViewDataFindArgs");
    register_args_type::<ListViewInfoTipArgs>("ccl::comctrls::ListViewInfoTipArgs");
    register_paint_args_type::<ListViewDataArgs>("ccl::comctrls::ListViewDataArgs");
    register_paint_args_type::<ListViewDataHintArgs>("ccl::comctrls::ListViewDataHintArgs");
}
