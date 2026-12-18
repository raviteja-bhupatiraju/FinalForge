//! `RadioGroup` and `CheckGroup`.

use super::*;

// ---------------------------------------------------------------------------
// RadioGroup / CheckGroup
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `ColumnLayout` of a button group: fill rows first or columns first.
    #[derive(Default)]
    pub enum ColumnLayout {
        #[default]
        HorizontalThenVertical => "clHorizontalThenVertical",
        VerticalThenHorizontal => "clVerticalThenHorizontal",
    }
}

/// The child-sizing of a button group for `n` buttons in `columns`,
/// laid out by `layout`; with `auto_fill` the buttons share the space.
fn group_sizing_for(columns: i32, n: usize, layout: ColumnLayout, auto_fill: bool) -> ChildSizing {
    let mut s = group_sizing(columns);
    if layout == ColumnLayout::VerticalThenHorizontal {
        s.layout = ControlChildrenLayout::TopToBottomThenLeftToRight;
        s.controls_per_line = ((n as i32 + columns.max(1) - 1) / columns.max(1)).max(1);
    }
    if !auto_fill {
        s.enlarge_horizontal = ChildControlResizeStyle::Anchor;
        s.enlarge_vertical = ChildControlResizeStyle::Anchor;
    }
    s
}

/// Hooks a group button's `OnEnter` / `OnExit` to the group's
/// `OnItemEnter` / `OnItemExit` (item `index`), for group type `G`.
fn hook_focus<G: Component>(
    app: &mut App,
    button: ComponentId,
    group: ComponentId,
    index: usize,
    fire: fn(&mut G, &mut App, usize, bool),
) {
    let Some(c) = app.control_mut(button) else {
        return;
    };
    for enter in [true, false] {
        let handler = move |app: &mut App, sender: &mut dyn Component, _: &mut ()| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<G, _>(group, |app, g| fire(g, app, index, enter));
            });
        };
        if enter {
            c.ctl_mut().on_enter.set(handler);
        } else {
            c.ctl_mut().on_exit.set(handler);
        }
    }
}

/// On a grid of character cells the buttons of a group keep a row each, one under the other, instead of sharing the
/// height (a share of a fraction of a row cannot be drawn).
fn keep_rows(app: &mut App, sizing: &mut ChildSizing, kids: &[ComponentId]) {
    let Some(cell) = app.metrics().character_cell() else {
        return;
    };
    sizing.enlarge_vertical = ChildControlResizeStyle::Anchor;
    sizing.shrink_vertical = ChildControlResizeStyle::Anchor;
    for k in kids {
        if let Some(c) = app.control_mut(*k) {
            c.ctl_mut().set_height(cell.cy);
        }
    }
}

/// The child-sizing of a button group: `Columns` per line, buttons share
/// the space (Lazarus `TCustomRadioGroup.Create`).
fn group_sizing(columns: i32) -> ChildSizing {
    ChildSizing {
        left_right_spacing: 6,
        top_bottom_spacing: 0,
        horizontal_spacing: 0,
        vertical_spacing: 0,
        layout: ControlChildrenLayout::LeftToRightThenTopToBottom,
        controls_per_line: columns.max(1),
        enlarge_horizontal: ChildControlResizeStyle::Homogenous,
        enlarge_vertical: ChildControlResizeStyle::Homogenous,
        shrink_horizontal: ChildControlResizeStyle::Scale,
        shrink_vertical: ChildControlResizeStyle::Scale,
    }
}

fn paint_group_frame(ctl: &ControlBase, caption_height: i32, c: &mut dyn Canvas, info: &PaintInfo) {
    let r = Rect::bounds(0, 0, ctl.width(), ctl.height());
    c.fill_rect(r, info.color);
    if crate::visuals::ml::on() && c.character_cell().is_none() {
        crate::visuals::ml::group_card(
            c,
            r.right,
            r.bottom,
            caption_height,
            ctl.text(),
            info.enabled,
            info.color,
        );
        return;
    }
    c.frame_rect(
        Rect::new(0, caption_height / 2, r.right, r.bottom),
        Color::System(SystemColor::BtnShadow),
    );
    if !ctl.text().is_empty() {
        let text = format!(" {} ", ctl.text());
        let w = c.text_width(&text, &info.font);
        let tr = Rect::new(8, 0, 8 + w, caption_height);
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

/// `RadioGroup`: a group box of radio buttons made from `Items`; one of
/// them (`ItemIndex`) is checked.  The buttons are owned by the group and
/// not streamed.
#[derive(Debug)]
pub struct RadioGroup {
    pub(crate) ctl: ControlBase,
    pub(crate) caption_height: i32,
    items: Strings,
    item_index: i32,
    columns: i32,
    buttons: Vec<ComponentId>,
    pending: bool,
    pub(crate) auto_fill: bool,
    pub(crate) column_layout: ColumnLayout,
    /// Items whose button is disabled (`Buttons[i].Enabled := False`).
    disabled: Vec<bool>,
    pub on_selection_changed: Event<()>,
    /// `OnItemEnter` / `OnItemExit`: a button got or lost the focus.
    pub on_item_enter: Event<ItemClickArgs>,
    pub on_item_exit: Event<ItemClickArgs>,
}

impl Default for RadioGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 105);
        ctl.child_sizing = group_sizing(1);
        RadioGroup {
            ctl,
            caption_height: 16,
            items: Strings::new(),
            item_index: -1,
            columns: 1,
            buttons: Vec::new(),
            pending: true,
            auto_fill: true,
            column_layout: ColumnLayout::HorizontalThenVertical,
            disabled: Vec::new(),
            on_selection_changed: Event::new(),
            on_item_enter: Event::new(),
            on_item_exit: Event::new(),
        }
    }
}

impl RadioGroup {
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// Changes the items; the buttons follow on the next idle cycle (or
    /// [`RadioGroup::rebuild`]).
    pub fn set_items(&mut self, items: Vec<String>) {
        self.items.set_from_vec(items);
        if self.item_index >= self.items.len() as i32 {
            self.item_index = -1;
        }
        self.pending = true;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    pub fn set_item_index(&mut self, i: i32) {
        let i = if i >= 0 && (i as usize) < self.items.len() {
            i
        } else {
            -1
        };
        if i != self.item_index {
            self.item_index = i;
            self.pending = true;
        }
    }
    pub fn columns(&self) -> i32 {
        self.columns
    }
    pub fn set_columns(&mut self, n: i32) {
        self.columns = n.max(1);
        self.update_sizing();
    }
    fn update_sizing(&mut self) {
        self.ctl.child_sizing = group_sizing_for(
            self.columns,
            self.items.len(),
            self.column_layout,
            self.auto_fill,
        );
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// `AutoFill`: the buttons share out the space.
    pub fn auto_fill(&self) -> bool {
        self.auto_fill
    }
    pub fn set_auto_fill(&mut self, v: bool) {
        self.auto_fill = v;
        self.update_sizing();
    }
    /// `ColumnLayout`: fill the rows or the columns first.
    pub fn column_layout(&self) -> ColumnLayout {
        self.column_layout
    }
    pub fn set_column_layout(&mut self, v: ColumnLayout) {
        self.column_layout = v;
        self.update_sizing();
    }
    /// Whether item `i` can be chosen (`Buttons[i].Enabled`).
    pub fn item_enabled(&self, i: usize) -> bool {
        !self.disabled.get(i).copied().unwrap_or(false)
    }
    /// Enables or disables the button of item `i` (applied on the next
    /// idle cycle).
    pub fn set_item_enabled(&mut self, i: usize, v: bool) {
        if i >= self.disabled.len() {
            self.disabled.resize(i + 1, false);
        }
        self.disabled[i] = !v;
        self.pending = true;
    }
    fn item_focus(&mut self, app: &mut App, index: usize, enter: bool) {
        let mut a = ItemClickArgs { index };
        if enter {
            crate::fire!(self.on_item_enter, app, self, &mut a);
        } else {
            crate::fire!(self.on_item_exit, app, self, &mut a);
        }
    }
    /// The radio buttons, in item order.
    pub fn buttons(&self) -> &[ComponentId] {
        &self.buttons
    }
    /// Makes one radio button per item and checks the one at `ItemIndex`.
    pub fn rebuild(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.buttons.retain(|b| app.exists(*b));
        while self.buttons.len() > self.items.len() {
            let b = self.buttons.pop().unwrap();
            app.destroy(b);
        }
        while self.buttons.len() < self.items.len() {
            let b = app
                .create_control::<crate::stdctrls::RadioButton>(Some(me), me)
                .id();
            let index = self.buttons.len() as i32;
            if let Some(rb) = app.get_mut::<crate::stdctrls::RadioButton>(b) {
                rb.ctl.auto_size = false;
                rb.on_change.set(move |app, sender, _| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<RadioGroup, _>(me, |app, g| {
                            g.button_checked(app, index)
                        });
                    });
                });
            }
            hook_focus::<RadioGroup>(app, b, me, index as usize, RadioGroup::item_focus);
            self.buttons.push(b);
        }
        for (i, b) in self.buttons.clone().into_iter().enumerate() {
            let caption = self.items.get(i).unwrap_or("").to_string();
            let checked = i as i32 == self.item_index;
            if let Some(rb) = app.get_mut::<crate::stdctrls::RadioButton>(b) {
                if rb.caption() != caption {
                    rb.set_caption(caption);
                }
                rb.set_checked(checked);
                rb.ctl.tab_stop = checked || (self.item_index < 0 && i == 0);
                rb.ctl
                    .set_enabled(!self.disabled.get(i).copied().unwrap_or(false));
            }
        }
        self.ctl.child_sizing = group_sizing_for(
            self.columns,
            self.items.len(),
            self.column_layout,
            self.auto_fill,
        );
        keep_rows(app, &mut self.ctl.child_sizing, &self.buttons.clone());
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    fn button_checked(&mut self, app: &mut App, index: i32) {
        if index != self.item_index {
            self.item_index = index;
            self.rebuild(app);
            crate::fire!(self.on_selection_changed, app, self, &mut ());
            crate::fire!(self.ctl.on_click, app, self, &mut ());
        }
    }
}

crate::impl_component!(RadioGroup, class = "RadioGroup", control = ctl);

impl Component for RadioGroup {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
    fn after_construction(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.rebuild(app);
        }
    }
}

/// One button per row (the buttons follow on the next idle cycle).
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for RadioGroup {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        self.set_items(
            (0..items.rows.len())
                .map(|i| items.text(i).to_string())
                .collect(),
        );
    }
    fn bound_index(&self) -> Option<usize> {
        usize::try_from(self.item_index()).ok()
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        self.set_item_index(row.map_or(-1, |r| r as i32));
    }
}

impl Control for RadioGroup {
    fn native_kind(&self) -> NativeKind {
        NativeKind::GroupBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        Rect::new(2, self.caption_height + 2, 2, 2)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        paint_group_frame(&self.ctl, self.caption_height, c, info);
    }
}

crate::published! {
    impl RadioGroup {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Items: Strings { get(s) s.items.to_vec(); set(s, v) s.set_items(v); }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        Columns: Int { get(s) s.columns; set(s, v) s.set_columns(v); }
        AutoFill: Bool (auto_fill, set_auto_fill);
        ColumnLayout: Ident (column_layout, set_column_layout);
        OnSelectionChanged: Event (on_selection_changed);
        OnItemEnter: Event (on_item_enter);
        OnItemExit: Event (on_item_exit);
    }
}

/// Arguments of `CheckGroup.OnItemClick`.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemClickArgs {
    pub index: usize,
}

/// `CheckGroup`: a group box of check boxes made from `Items`.
#[derive(Debug)]
pub struct CheckGroup {
    pub(crate) ctl: ControlBase,
    pub(crate) caption_height: i32,
    items: Strings,
    checked: Vec<bool>,
    columns: i32,
    boxes: Vec<ComponentId>,
    pending: bool,
    pub(crate) auto_fill: bool,
    pub(crate) column_layout: ColumnLayout,
    /// Items whose check box is disabled (`CheckEnabled[i] := False`).
    disabled: Vec<bool>,
    pub on_item_click: Event<ItemClickArgs>,
    pub on_item_enter: Event<ItemClickArgs>,
    pub on_item_exit: Event<ItemClickArgs>,
}

impl Default for CheckGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 105);
        ctl.child_sizing = group_sizing(1);
        CheckGroup {
            ctl,
            caption_height: 16,
            items: Strings::new(),
            checked: Vec::new(),
            columns: 1,
            boxes: Vec::new(),
            pending: true,
            auto_fill: true,
            column_layout: ColumnLayout::HorizontalThenVertical,
            disabled: Vec::new(),
            on_item_click: Event::new(),
            on_item_enter: Event::new(),
            on_item_exit: Event::new(),
        }
    }
}

impl CheckGroup {
    pub fn items(&self) -> &Strings {
        &self.items
    }
    /// Replaces the items; the new items start unchecked.
    pub fn set_items(&mut self, items: Vec<String>) {
        self.checked = vec![false; items.len()];
        self.items.set_from_vec(items);
        self.pending = true;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// `Checked[Index]`.
    pub fn checked(&self, index: usize) -> bool {
        self.checked.get(index).copied().unwrap_or(false)
    }
    pub fn set_checked(&mut self, index: usize, v: bool) {
        if index < self.items.len() {
            self.checked.resize(self.items.len(), false);
            self.checked[index] = v;
            self.pending = true;
        }
    }
    pub fn columns(&self) -> i32 {
        self.columns
    }
    pub fn set_columns(&mut self, n: i32) {
        self.columns = n.max(1);
        self.update_sizing();
    }
    fn update_sizing(&mut self) {
        self.ctl.child_sizing = group_sizing_for(
            self.columns,
            self.items.len(),
            self.column_layout,
            self.auto_fill,
        );
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    /// `AutoFill`: the check boxes share out the space.
    pub fn auto_fill(&self) -> bool {
        self.auto_fill
    }
    pub fn set_auto_fill(&mut self, v: bool) {
        self.auto_fill = v;
        self.update_sizing();
    }
    /// `ColumnLayout`: fill the rows or the columns first.
    pub fn column_layout(&self) -> ColumnLayout {
        self.column_layout
    }
    pub fn set_column_layout(&mut self, v: ColumnLayout) {
        self.column_layout = v;
        self.update_sizing();
    }
    /// `CheckEnabled[Index]`.
    pub fn check_enabled(&self, i: usize) -> bool {
        !self.disabled.get(i).copied().unwrap_or(false)
    }
    /// `CheckEnabled[Index]` (applied on the next idle cycle).
    pub fn set_check_enabled(&mut self, i: usize, v: bool) {
        if i >= self.disabled.len() {
            self.disabled.resize(i + 1, false);
        }
        self.disabled[i] = !v;
        self.pending = true;
    }
    fn item_focus(&mut self, app: &mut App, index: usize, enter: bool) {
        let mut a = ItemClickArgs { index };
        if enter {
            crate::fire!(self.on_item_enter, app, self, &mut a);
        } else {
            crate::fire!(self.on_item_exit, app, self, &mut a);
        }
    }
    pub fn boxes(&self) -> &[ComponentId] {
        &self.boxes
    }
    pub fn rebuild(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.checked.resize(self.items.len(), false);
        self.boxes.retain(|b| app.exists(*b));
        while self.boxes.len() > self.items.len() {
            let b = self.boxes.pop().unwrap();
            app.destroy(b);
        }
        while self.boxes.len() < self.items.len() {
            let b = app
                .create_control::<crate::stdctrls::CheckBox>(Some(me), me)
                .id();
            let index = self.boxes.len();
            if let Some(cb) = app.get_mut::<crate::stdctrls::CheckBox>(b) {
                cb.ctl.auto_size = false;
                cb.on_change.set(move |app, sender, _| {
                    let on = sender
                        .downcast_ref::<crate::stdctrls::CheckBox>()
                        .is_some_and(|c| c.checked());
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<CheckGroup, _>(me, |app, g| {
                            g.box_changed(app, index, on)
                        });
                    });
                });
            }
            hook_focus::<CheckGroup>(app, b, me, index, CheckGroup::item_focus);
            self.boxes.push(b);
        }
        for (i, b) in self.boxes.clone().into_iter().enumerate() {
            let caption = self.items.get(i).unwrap_or("").to_string();
            let on = self.checked[i];
            if let Some(cb) = app.get_mut::<crate::stdctrls::CheckBox>(b) {
                if cb.caption() != caption {
                    cb.set_caption(caption);
                }
                cb.set_checked(on);
                cb.ctl
                    .set_enabled(!self.disabled.get(i).copied().unwrap_or(false));
            }
        }
        self.ctl.child_sizing = group_sizing_for(
            self.columns,
            self.items.len(),
            self.column_layout,
            self.auto_fill,
        );
        keep_rows(app, &mut self.ctl.child_sizing, &self.boxes.clone());
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    fn box_changed(&mut self, app: &mut App, index: usize, on: bool) {
        if self.checked.get(index).copied() != Some(on) {
            if let Some(c) = self.checked.get_mut(index) {
                *c = on;
            }
            let mut a = ItemClickArgs { index };
            crate::fire!(self.on_item_click, app, self, &mut a);
        }
    }
}

crate::impl_component!(CheckGroup, class = "CheckGroup", control = ctl);

impl Component for CheckGroup {
    fn after_construction(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.rebuild(app);
        }
    }
}

impl Control for CheckGroup {
    fn native_kind(&self) -> NativeKind {
        NativeKind::GroupBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        Rect::new(2, self.caption_height + 2, 2, 2)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        paint_group_frame(&self.ctl, self.caption_height, c, info);
    }
}

crate::published! {
    impl CheckGroup {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Items: Strings { get(s) s.items.to_vec(); set(s, v) s.set_items(v); }
        Columns: Int { get(s) s.columns; set(s, v) s.set_columns(v); }
        AutoFill: Bool (auto_fill, set_auto_fill);
        ColumnLayout: Ident (column_layout, set_column_layout);
        OnItemClick: Event (on_item_click);
        OnItemEnter: Event (on_item_enter);
        OnItemExit: Event (on_item_exit);
    }
}
