//! Filter edits (LCL `TListFilterEdit`, `TListViewFilterEdit`,
//! `TTreeFilterEdit`): an edit box that shows only the items of a list
//! box, list view or tree view that match what is typed.
//!
//! The first time the filter is not empty the edit keeps a copy of the
//! list's items and shows the matching ones; clearing the filter puts all
//! of them back (and forgets the copy, so changes made to the list in the
//! meantime are seen by the next filter).  The text matches anywhere in an
//! item (`fsoMatchOnlyAtStart`: at its start), ignoring case unless
//! `fsoCaseSensitive`; with `*`, `?` or `[` it is a mask
//! ([`crate::masks`]).  `OnFilterItem` can overrule the match per item.
//! Up, Down, Page Up and Page Down move in the list while typing.

use crate::app::App;
use crate::comctrls::{ListItem, ListView, TreeNodes, TreeView};
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics, fit_text};
use crate::lineedit::{LineChange, LineEditor};
use crate::masks::Mask;
use crate::messages::*;
use crate::stdctrls::ListBox;
use crate::strings::Strings;
use crate::types::*;

crate::ccl_enum! {
    /// `FilterOptions`.
    pub enum FilterStringOption {
        CaseSensitive => "fsoCaseSensitive",
        MatchOnlyAtStart => "fsoMatchOnlyAtStart",
    }
}
pub type FilterStringOptions = EnumSet<FilterStringOption>;

/// `OnFilterItem`: whether item `index` (text `text`) stays; `accept` comes
/// preset with the filter's own verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilterItemArgs {
    pub index: usize,
    pub text: String,
    pub accept: bool,
}

/// Whether `item` matches `filter` under `options` (the default test of a
/// filter edit).
pub fn filter_matches(filter: &str, item: &str, options: FilterStringOptions) -> bool {
    if filter.is_empty() {
        return true;
    }
    let case = options.contains(FilterStringOption::CaseSensitive);
    let at_start = options.contains(FilterStringOption::MatchOnlyAtStart);
    if filter.contains(['*', '?', '[']) {
        let mask = if at_start {
            format!("{filter}*")
        } else {
            format!("*{filter}*")
        };
        return Mask::with_case(&mask, case).matches(item);
    }
    if case {
        if at_start {
            item.starts_with(filter)
        } else {
            item.contains(filter)
        }
    } else {
        let (f, i) = (filter.to_lowercase(), item.to_lowercase());
        if at_start {
            i.starts_with(&f)
        } else {
            i.contains(&f)
        }
    }
}

/// The edit box part shared by the three filter edits.
#[derive(Debug, Default)]
struct FilterBox {
    edit: LineEditor,
    options: FilterStringOptions,
    text_hint: String,
}

impl FilterBox {
    fn paint(&self, c: &mut dyn Canvas, w: i32, h: i32, info: &PaintInfo) {
        let area = crate::maskedit::paint_edit_box(c, w, h, info);
        if self.edit.is_empty() && !info.focused && !self.text_hint.is_empty() {
            let t = fit_text(c, &self.text_hint, area.width().max(0), &info.font);
            c.text_rect(
                area,
                &t,
                &info.font,
                Color::GRAY_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            return;
        }
        let fg = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        self.edit.paint(c, area, &info.font, fg, info.focused);
    }
}

/// Sends key `key` to the filtered control `target` (moving in it while
/// the focus stays in the edit).
fn forward_key(
    app: &mut App,
    target: Option<ComponentId>,
    key: VirtualKey,
    shift: ShiftState,
) -> bool {
    let Some(t) = target.filter(|t| app.exists(*t)) else {
        return false;
    };
    app.with_taken(t, |app, c| {
        if let Some(c) = c.as_control_mut() {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(key),
                    shift,
                },
            );
        }
    });
    true
}

/// The `Control` part of a filter edit: typing edits the filter and
/// re-applies it; the list keys go to the filtered control.
macro_rules! filter_edit_control {
    ($ty:ty, $target:ident) => {
        impl Control for $ty {
            fn text_input_rect(&self) -> Option<Rect> {
                self.fbox.edit.caret_rect()
            }
            fn accepts_children(&self) -> bool {
                false
            }
            fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
                matches!(
                    key,
                    VirtualKey::LEFT
                        | VirtualKey::RIGHT
                        | VirtualKey::HOME
                        | VirtualKey::END
                        | VirtualKey::BACK
                        | VirtualKey::DELETE
                        | VirtualKey::UP
                        | VirtualKey::DOWN
                        | VirtualKey::PRIOR
                        | VirtualKey::NEXT
                ) || crate::stdctrls::is_text_editing_key(key, shift)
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
                if matches!(
                    key,
                    VirtualKey::UP | VirtualKey::DOWN | VirtualKey::PRIOR | VirtualKey::NEXT
                ) {
                    if forward_key(app, self.$target, key, args.shift) {
                        args.key = None;
                    }
                    return;
                }
                match self.fbox.edit.key(app, key, args.shift) {
                    LineChange::Ignored => return,
                    LineChange::Moved => self.ctl.invalidate(),
                    LineChange::Changed => self.text_changed_by_user(app),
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
                if self.fbox.edit.type_char(ch) {
                    self.text_changed_by_user(app);
                }
            }
            fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
                crate::fire!(self.ctl.on_mouse_down, app, self, args);
                if args.button == MouseButton::Left {
                    let font = self.ctl.font.clone();
                    app.set_focus(self.ctl.base.id());
                    let left = if app.metrics().character_cell().is_some() {
                        0
                    } else {
                        4
                    };
                    self.fbox.edit.click(
                        app.metrics(),
                        &font,
                        args.x - left,
                        args.shift.contains(ShiftKey::Shift),
                    );
                    self.ctl.invalidate();
                }
            }
            fn do_enter(&mut self, app: &mut App) {
                crate::fire!(self.ctl.on_enter, app, self, &mut ());
                self.ctl.invalidate();
            }
            fn do_exit(&mut self, app: &mut App) {
                crate::fire!(self.ctl.on_exit, app, self, &mut ());
                self.ctl.invalidate();
            }
            fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
                self.fbox
                    .paint(c, self.ctl.width(), self.ctl.height(), info);
            }
        }

        impl $ty {
            /// `Filter` (`Text`): what the items must match.
            pub fn filter(&self) -> String {
                self.fbox.edit.text()
            }
            /// `Filter := s` without applying it (call [`Self::apply_filter`]).
            pub fn set_filter_text(&mut self, s: &str) {
                self.fbox.edit.set_text(s);
                self.ctl.mark_dirty(Dirty::PAINT);
            }
            /// `Filter := s`, applied to the list at once.
            pub fn set_filter(&mut self, app: &mut App, s: &str) {
                self.set_filter_text(s);
                self.apply_filter(app);
            }
            /// `FilterOptions`.
            pub fn options(&self) -> FilterStringOptions {
                self.fbox.options
            }
            pub fn set_options(&mut self, o: FilterStringOptions) {
                self.fbox.options = o;
            }
            /// `TextHint`: shown gray while the filter is empty.
            pub fn text_hint(&self) -> &str {
                &self.fbox.text_hint
            }
            pub fn set_text_hint(&mut self, s: impl Into<String>) {
                self.fbox.text_hint = s.into();
                self.ctl.invalidate();
            }
            /// `ResetFilter`: clears the filter and shows every item again.
            pub fn reset_filter(&mut self, app: &mut App) {
                self.set_filter(app, "");
            }
            fn text_changed_by_user(&mut self, app: &mut App) {
                self.ctl.invalidate();
                crate::fire!(self.on_change, app, self, &mut ());
                self.apply_filter(app);
            }
            /// The verdicts for `texts`: the default match, then
            /// `OnFilterItem`.
            fn verdicts(&mut self, app: &mut App, texts: &[String]) -> Vec<bool> {
                let filter = self.filter();
                let mut out = Vec::with_capacity(texts.len());
                for (index, t) in texts.iter().enumerate() {
                    let mut a = FilterItemArgs {
                        index,
                        text: t.clone(),
                        accept: filter_matches(&filter, t, self.fbox.options),
                    };
                    if !filter.is_empty() && self.on_filter_item.is_assigned() {
                        crate::fire!(self.on_filter_item, app, self, &mut a);
                    }
                    out.push(a.accept);
                }
                out
            }
        }
    };
}

// ---------------------------------------------------------------------------
// ListFilterEdit
// ---------------------------------------------------------------------------

/// `ListFilterEdit`: filters a [`ListBox`] (`FilteredListbox`).
#[derive(Debug)]
pub struct ListFilterEdit {
    pub(crate) ctl: ControlBase,
    fbox: FilterBox,
    pub(crate) filtered_list_box: Option<ComponentId>,
    /// All the items, while a filter hides some.
    original: Option<Strings>,
    pub on_change: Event<()>,
    pub on_filter_item: Event<FilterItemArgs>,
    pub on_after_filter: Event<()>,
}

impl Default for ListFilterEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(120, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ListFilterEdit {
            ctl,
            fbox: FilterBox::default(),
            filtered_list_box: None,
            original: None,
            on_change: Event::new(),
            on_filter_item: Event::new(),
            on_after_filter: Event::new(),
        }
    }
}

impl ListFilterEdit {
    /// `FilteredListbox`.
    pub fn filtered_list_box(&self) -> Option<ComponentId> {
        self.filtered_list_box
    }
    /// `FilteredListbox := l`; a copy of another list's items is dropped.
    pub fn set_filtered_list_box(&mut self, l: Option<ComponentId>) {
        if l != self.filtered_list_box {
            self.filtered_list_box = l;
            self.original = None;
        }
    }
    /// `ApplyFilter`: shows the matching items of the list box (all of
    /// them for an empty filter); the selected item stays selected if it
    /// still shows.
    pub fn apply_filter(&mut self, app: &mut App) {
        let Some(id) = self
            .filtered_list_box
            .filter(|id| app.get::<ListBox>(*id).is_some())
        else {
            return;
        };
        if self.filter().is_empty() {
            if let Some(all) = self.original.take() {
                set_list_box_items(app, id, all);
            }
        } else {
            let all = match &self.original {
                Some(o) => o.clone(),
                None => {
                    let o = app
                        .get::<ListBox>(id)
                        .map(|l| l.items().clone())
                        .unwrap_or_default();
                    self.original = Some(o.clone());
                    o
                }
            };
            let keep = self.verdicts(app, all.as_slice());
            let mut shown = all;
            for i in (0..keep.len()).rev() {
                if !keep[i] {
                    shown.delete(i);
                }
            }
            set_list_box_items(app, id, shown);
        }
        crate::fire!(self.on_after_filter, app, self, &mut ());
    }
}

/// Replaces list box `id`'s items, keeping the selected text selected.
fn set_list_box_items(app: &mut App, id: ComponentId, items: Strings) {
    let Some(l) = app.get_mut::<ListBox>(id) else {
        return;
    };
    let selected = l.selected_text().map(str::to_string);
    {
        let mut it = l.items_mut();
        let s: &mut Strings = &mut it;
        *s = items;
    }
    let at = selected
        .and_then(|t| l.items().iter().position(|s| *s == t))
        .map_or(-1, |i| i as i32);
    l.set_item_index(at);
}

crate::impl_component!(ListFilterEdit, class = "ListFilterEdit", control = ctl);
impl Component for ListFilterEdit {}
filter_edit_control!(ListFilterEdit, filtered_list_box);

crate::published! {
    impl ListFilterEdit {
        @base ctl;
        FilteredListbox: Ref (filtered_list_box, set_filtered_list_box);
        Filter: Str { get(s) s.filter(); set(s, v) s.set_filter_text(&v); }
        FilterOptions: Set { get(s) s.fbox.options; set(s, v) s.set_options(v); }
        TextHint: Str { get(s) s.fbox.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        OnChange: Event (on_change);
        OnFilterItem: Event (on_filter_item);
        OnAfterFilter: Event (on_after_filter);
    }
}

// ---------------------------------------------------------------------------
// ListViewFilterEdit
// ---------------------------------------------------------------------------

/// `ListViewFilterEdit`: filters a [`ListView`] (`FilteredListview`).
#[derive(Debug)]
pub struct ListViewFilterEdit {
    pub(crate) ctl: ControlBase,
    fbox: FilterBox,
    pub(crate) filtered_list_view: Option<ComponentId>,
    /// `ByAllFields`: the sub-items count too, not only the caption.
    pub(crate) by_all_fields: bool,
    original: Option<Vec<ListItem>>,
    pub on_change: Event<()>,
    pub on_filter_item: Event<FilterItemArgs>,
    pub on_after_filter: Event<()>,
}

impl Default for ListViewFilterEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(120, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ListViewFilterEdit {
            ctl,
            fbox: FilterBox::default(),
            filtered_list_view: None,
            by_all_fields: false,
            original: None,
            on_change: Event::new(),
            on_filter_item: Event::new(),
            on_after_filter: Event::new(),
        }
    }
}

impl ListViewFilterEdit {
    crate::property! {
        /// `ByAllFields`: match the sub-items too.
        by_all_fields, set_by_all_fields: bool;
    }
    /// `FilteredListview`.
    pub fn filtered_list_view(&self) -> Option<ComponentId> {
        self.filtered_list_view
    }
    pub fn set_filtered_list_view(&mut self, l: Option<ComponentId>) {
        if l != self.filtered_list_view {
            self.filtered_list_view = l;
            self.original = None;
        }
    }
    /// `ApplyFilter`: shows the matching items of the list view.
    pub fn apply_filter(&mut self, app: &mut App) {
        let Some(id) = self
            .filtered_list_view
            .filter(|id| app.get::<ListView>(*id).is_some())
        else {
            return;
        };
        let shown: Vec<ListItem> = if self.filter().is_empty() {
            match self.original.take() {
                Some(all) => all,
                None => return,
            }
        } else {
            let all = match &self.original {
                Some(o) => o.clone(),
                None => {
                    let o = app
                        .get::<ListView>(id)
                        .map(|l| l.items().to_vec())
                        .unwrap_or_default();
                    self.original = Some(o.clone());
                    o
                }
            };
            // The fields to match, joined so that one test covers them.
            let texts: Vec<String> = all
                .iter()
                .map(|i| {
                    if self.by_all_fields {
                        std::iter::once(i.caption.as_str())
                            .chain(i.sub_items.iter().map(String::as_str))
                            .collect::<Vec<_>>()
                            .join("\t")
                    } else {
                        i.caption.clone()
                    }
                })
                .collect();
            let keep = if self.by_all_fields {
                let filter = self.filter();
                let opts = self.fbox.options;
                let fields: Vec<String> = texts
                    .iter()
                    .map(|t| {
                        if t.split('\t').any(|f| filter_matches(&filter, f, opts)) {
                            filter.clone()
                        } else {
                            String::new()
                        }
                    })
                    .collect();
                // Rows matched on any field pass the default test; OnFilterItem
                // still sees the caption.
                let mut v = self.verdicts(
                    app,
                    &all.iter().map(|i| i.caption.clone()).collect::<Vec<_>>(),
                );
                for (k, f) in v.iter_mut().zip(&fields) {
                    *k = *k || !f.is_empty();
                }
                v
            } else {
                self.verdicts(app, &texts)
            };
            all.into_iter()
                .zip(keep)
                .filter(|(_, k)| *k)
                .map(|(i, _)| i)
                .collect()
        };
        if let Some(lv) = app.get_mut::<ListView>(id) {
            lv.clear();
            for item in shown {
                lv.add_item(item);
            }
        }
        crate::fire!(self.on_after_filter, app, self, &mut ());
    }
}

crate::impl_component!(
    ListViewFilterEdit,
    class = "ListViewFilterEdit",
    control = ctl
);
impl Component for ListViewFilterEdit {}
filter_edit_control!(ListViewFilterEdit, filtered_list_view);

crate::published! {
    impl ListViewFilterEdit {
        @base ctl;
        FilteredListview: Ref (filtered_list_view, set_filtered_list_view);
        Filter: Str { get(s) s.filter(); set(s, v) s.set_filter_text(&v); }
        FilterOptions: Set { get(s) s.fbox.options; set(s, v) s.set_options(v); }
        ByAllFields: Bool (by_all_fields, set_by_all_fields);
        TextHint: Str { get(s) s.fbox.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        OnChange: Event (on_change);
        OnFilterItem: Event (on_filter_item);
        OnAfterFilter: Event (on_after_filter);
    }
}

// ---------------------------------------------------------------------------
// TreeFilterEdit
// ---------------------------------------------------------------------------

/// `TreeFilterEdit`: filters a [`TreeView`] (`FilteredTreeview`): a node
/// shows if it matches or one of its descendants does; the parents of the
/// matches are expanded.
#[derive(Debug)]
pub struct TreeFilterEdit {
    pub(crate) ctl: ControlBase,
    fbox: FilterBox,
    pub(crate) filtered_tree_view: Option<ComponentId>,
    original: Option<TreeNodes>,
    pub on_change: Event<()>,
    pub on_filter_item: Event<FilterItemArgs>,
    pub on_after_filter: Event<()>,
}

impl Default for TreeFilterEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(120, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        TreeFilterEdit {
            ctl,
            fbox: FilterBox::default(),
            filtered_tree_view: None,
            original: None,
            on_change: Event::new(),
            on_filter_item: Event::new(),
            on_after_filter: Event::new(),
        }
    }
}

impl TreeFilterEdit {
    /// `FilteredTreeview`.
    pub fn filtered_tree_view(&self) -> Option<ComponentId> {
        self.filtered_tree_view
    }
    pub fn set_filtered_tree_view(&mut self, t: Option<ComponentId>) {
        if t != self.filtered_tree_view {
            self.filtered_tree_view = t;
            self.original = None;
        }
    }
    /// `ApplyFilter`: shows the matching nodes and their ancestors (node
    /// ids stay the same, so `Data` and the selection survive).
    pub fn apply_filter(&mut self, app: &mut App) {
        let Some(id) = self
            .filtered_tree_view
            .filter(|id| app.get::<TreeView>(*id).is_some())
        else {
            return;
        };
        let shown = if self.filter().is_empty() {
            match self.original.take() {
                Some(all) => all,
                None => return,
            }
        } else {
            let all = match &self.original {
                Some(o) => o.clone(),
                None => {
                    let o = app
                        .get::<TreeView>(id)
                        .map(|t| t.items().clone())
                        .unwrap_or_default();
                    self.original = Some(o.clone());
                    o
                }
            };
            let order: Vec<usize> = all.iter_depth_first().map(|(n, _)| n).collect();
            let texts: Vec<String> = order
                .iter()
                .map(|n| all.get(*n).map_or(String::new(), |x| x.text.clone()))
                .collect();
            let hit = self.verdicts(app, &texts);
            // A node stays if it or a descendant matched: walk up from
            // every match.
            let mut keep = std::collections::HashSet::new();
            for (n, h) in order.iter().zip(&hit) {
                if *h {
                    let mut cur = Some(*n);
                    while let Some(c) = cur {
                        if !keep.insert(c) {
                            break;
                        }
                        cur = all.get(c).and_then(|x| x.parent());
                    }
                }
            }
            let mut shown = all;
            for n in &order {
                if !keep.contains(n) {
                    shown.delete(*n);
                } else if let Some(node) = shown.get_mut(*n)
                    && node.children().iter().any(|c| keep.contains(c))
                {
                    node.expanded = true;
                }
            }
            shown
        };
        if let Some(tv) = app.get_mut::<TreeView>(id) {
            let sel = tv.selected();
            *tv.items_mut() = shown;
            let still = sel.filter(|s| tv.items().get(*s).is_some());
            tv.set_selected(still);
            tv.ctl.invalidate();
        }
        crate::fire!(self.on_after_filter, app, self, &mut ());
    }
}

crate::impl_component!(TreeFilterEdit, class = "TreeFilterEdit", control = ctl);
impl Component for TreeFilterEdit {}
filter_edit_control!(TreeFilterEdit, filtered_tree_view);

crate::published! {
    impl TreeFilterEdit {
        @base ctl;
        FilteredTreeview: Ref (filtered_tree_view, set_filtered_tree_view);
        Filter: Str { get(s) s.filter(); set(s, v) s.set_filter_text(&v); }
        FilterOptions: Set { get(s) s.fbox.options; set(s, v) s.set_options(v); }
        TextHint: Str { get(s) s.fbox.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        OnChange: Event (on_change);
        OnFilterItem: Event (on_filter_item);
        OnAfterFilter: Event (on_after_filter);
    }
}

/// Registers the filter edits and their argument type.
pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<ListFilterEdit>();
    classes.register::<ListViewFilterEdit>();
    classes.register::<TreeFilterEdit>();
    crate::event::register_args_type::<FilterItemArgs>("ccl::filteredit::FilterItemArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matching() {
        let none = FilterStringOptions::empty();
        assert!(filter_matches("", "anything", none));
        assert!(filter_matches("ell", "Hello", none));
        assert!(!filter_matches(
            "ell",
            "Hello",
            FilterStringOptions::of(&[FilterStringOption::MatchOnlyAtStart])
        ));
        assert!(!filter_matches(
            "hello",
            "Hello",
            FilterStringOptions::of(&[FilterStringOption::CaseSensitive])
        ));
        assert!(filter_matches("*.rs", "main.rs", none));
        assert!(filter_matches("m?in", "main.rs", none));
    }
}
