//! `DomainUpDown` (feature `domainupdown`; WinForms' `DomainUpDown`): a
//! text from a list (`Items`) in an edit with up/down arrows.
//!
//! Like `SpinEdit` it is a small container owning an edit and an up-down
//! (neither streamed).  The up arrow (and the Up key) selects the previous
//! item, the down arrow the next one, as in WinForms; `Wrap` goes round at
//! the ends.  Typed text selects the item it matches; without `ReadOnly`
//! text that matches no item is kept (`SelectedIndex` is then -1).

use crate::app::App;
use crate::comctrls::{UpDown, UpDownButton};
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::stdctrls::Edit;
use crate::types::*;

/// `DomainUpDown`.
#[derive(Debug)]
pub struct DomainUpDown {
    pub ctl: ControlBase,
    items: Vec<String>,
    selected_index: i32,
    /// The shown text (an item's, or typed text matching none).
    text: String,
    wrap: bool,
    read_only: bool,
    sorted: bool,
    edit: Option<ComponentId>,
    arrows: Option<ComponentId>,
    pending: bool,
    /// `OnSelectedItemChanged`: `SelectedIndex` changed.
    pub on_selected_item_changed: Event<()>,
    /// `OnChange`: the text changed (an item picked or text typed).
    pub on_change: Event<()>,
}

impl Default for DomainUpDown {
    fn default() -> Self {
        DomainUpDown {
            ctl: ControlBase::with_size(120, 23),
            items: Vec::new(),
            selected_index: -1,
            text: String::new(),
            wrap: false,
            read_only: false,
            sorted: false,
            edit: None,
            arrows: None,
            pending: false,
            on_selected_item_changed: Event::new(),
            on_change: Event::new(),
        }
    }
}

impl DomainUpDown {
    /// `Items`: the values to step through.
    pub fn items(&self) -> &[String] {
        &self.items
    }
    pub fn set_items(&mut self, items: Vec<String>) {
        let current = self.selected_item().map(str::to_string);
        self.items = items;
        if self.sorted {
            self.sort_items();
        }
        // The same text stays selected where it still is.
        self.selected_index = current
            .and_then(|t| self.items.iter().position(|i| *i == t))
            .map_or(-1, |i| i as i32);
        if self.ctl.base.is_loading() {
            return;
        }
        self.pending = true;
    }
    fn sort_items(&mut self) {
        self.items.sort_by_key(|a| a.to_lowercase());
    }
    /// `SelectedIndex`: the selected item, -1 for none.
    pub fn selected_index(&self) -> i32 {
        self.selected_index
    }
    /// Selects item `i` (-1: none) without events.
    pub fn set_selected_index(&mut self, i: i32) {
        let i = if self.ctl.base.is_loading() || (0..self.items.len() as i32).contains(&i) {
            i
        } else {
            -1
        };
        self.selected_index = i;
        if let Some(t) = self.items.get(i.max(0) as usize).filter(|_| i >= 0) {
            self.text = t.clone();
        }
        self.pending = true;
    }
    /// `SelectedItem`: the selected item's text.
    pub fn selected_item(&self) -> Option<&str> {
        usize::try_from(self.selected_index)
            .ok()
            .and_then(|i| self.items.get(i))
            .map(String::as_str)
    }
    /// `Text`: what the edit shows.
    pub fn text(&self) -> &str {
        &self.text
    }
    crate::property! {
        /// `Wrap`: stepping past the last item goes to the first (and back).
        wrap, set_wrap: bool;
    }
    /// `ReadOnly`: only the arrows (and keys) change the value.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    pub fn set_read_only(&mut self, v: bool) {
        self.read_only = v;
        self.pending = true;
    }
    /// `Sorted`: `Items` are kept in alphabetical order.
    pub fn sorted(&self) -> bool {
        self.sorted
    }
    pub fn set_sorted(&mut self, v: bool) {
        self.sorted = v;
        if v {
            let current = self.selected_item().map(str::to_string);
            self.sort_items();
            if let Some(t) = current {
                self.selected_index = self
                    .items
                    .iter()
                    .position(|i| *i == t)
                    .map_or(-1, |i| i as i32);
            }
        }
        self.pending = true;
    }
    /// The inner edit.
    pub fn edit(&self) -> Option<ComponentId> {
        self.edit
    }

    /// `UpButton`: the previous item.
    pub fn up_button(&mut self, app: &mut App) {
        self.step(app, -1);
    }
    /// `DownButton`: the next item.
    pub fn down_button(&mut self, app: &mut App) {
        self.step(app, 1);
    }
    fn step(&mut self, app: &mut App, delta: i32) {
        let n = self.items.len() as i32;
        if n == 0 {
            return;
        }
        let i = if self.selected_index < 0 {
            if delta > 0 { 0 } else { n - 1 }
        } else {
            let i = self.selected_index + delta;
            if self.wrap {
                i.rem_euclid(n)
            } else {
                i.clamp(0, n - 1)
            }
        };
        self.select(app, i);
    }
    /// Selects item `i` and fires the events when anything changed.
    pub fn select(&mut self, app: &mut App, i: i32) {
        let Some(t) = usize::try_from(i)
            .ok()
            .and_then(|k| self.items.get(k))
            .cloned()
        else {
            return;
        };
        let index_changed = i != self.selected_index;
        let text_changed = t != self.text;
        self.selected_index = i;
        self.text = t;
        self.relayout(app);
        if index_changed {
            crate::fire!(self.on_selected_item_changed, app, self, &mut ());
        }
        if text_changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn text_entered(&mut self, app: &mut App, text: String) {
        if text == self.text {
            return;
        }
        if let Some(i) = self
            .items
            .iter()
            .position(|it| it.eq_ignore_ascii_case(text.trim()))
        {
            self.select(app, i as i32);
            return;
        }
        if self.read_only {
            self.relayout(app);
            return;
        }
        let index_changed = self.selected_index != -1;
        self.selected_index = -1;
        self.text = text;
        self.relayout(app);
        if index_changed {
            crate::fire!(self.on_selected_item_changed, app, self, &mut ());
        }
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn stepped(&mut self, app: &mut App, b: UpDownButton) {
        match b {
            UpDownButton::Next => self.up_button(app),
            UpDownButton::Prev => self.down_button(app),
        }
    }
    fn ensure_parts(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        if self.edit.is_none_or(|e| !app.exists(e)) {
            let e = app.create_control::<Edit>(Some(me), me).id();
            if let Some(ed) = app.get_mut::<Edit>(e) {
                ed.on_editing_done.set(move |app, sender, _| {
                    let text = sender
                        .downcast_ref::<Edit>()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<DomainUpDown, _>(me, |app, s| {
                            s.text_entered(app, text)
                        });
                    });
                });
                ed.ctl.on_key_down.set(move |app, sender, args| {
                    let delta = match args.key {
                        Some(VirtualKey::UP) => -1,
                        Some(VirtualKey::DOWN) => 1,
                        _ => return,
                    };
                    args.key = None;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<DomainUpDown, _>(me, |app, s| s.step(app, delta));
                    });
                });
            }
            self.edit = Some(e);
        }
        if self.arrows.is_none_or(|a| !app.exists(a)) {
            let a = app.create_control::<UpDown>(Some(me), me).id();
            if let Some(ud) = app.get_mut::<UpDown>(a) {
                ud.on_click.set(move |app, sender, args| {
                    let b = args.button;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<DomainUpDown, _>(me, |app, s| s.stepped(app, b));
                    });
                });
            }
            self.arrows = Some(a);
        }
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        self.ensure_parts(app);
        let size = self.ctl.size();
        let aw = 17.min(size.cx);
        if let Some(ed) = self.edit.and_then(|e| app.get_mut::<Edit>(e)) {
            let r = Rect::bounds(0, 0, (size.cx - aw).max(0), size.cy);
            if ed.ctl.bounds() != r {
                ed.ctl.set_bounds_rect(r);
            }
            if ed.text() != self.text {
                ed.set_text(self.text.clone());
            }
            ed.set_read_only(self.read_only);
        }
        if let Some(c) = self.arrows.and_then(|a| app.control_mut(a)) {
            let r = Rect::bounds((size.cx - aw).max(0), 0, aw, size.cy);
            if c.ctl().bounds() != r {
                c.ctl_mut().set_bounds_rect(r);
            }
        }
    }
}

crate::impl_component!(DomainUpDown, class = "DomainUpDown", control = ctl);

impl Component for DomainUpDown {
    fn after_construction(&mut self, app: &mut App) {
        self.relayout(app);
    }
    fn loaded(&mut self, app: &mut App) {
        if self.sorted {
            self.sort_items();
        }
        if !(0..self.items.len() as i32).contains(&self.selected_index) {
            self.selected_index = -1;
        } else {
            self.text = self.items[self.selected_index as usize].clone();
        }
        self.relayout(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.relayout(app);
    }
}

impl Control for DomainUpDown {
    fn data_value(&self) -> Option<String> {
        Some(self.text.clone())
    }
    fn set_data_value(&mut self, value: &str) {
        self.selected_index = self
            .items
            .iter()
            .position(|i| i == value)
            .map_or(-1, |i| i as i32);
        self.text = value.to_string();
        self.pending = true;
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn resize(&mut self, app: &mut App) {
        self.relayout(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn crate::graphics::Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl DomainUpDown {
        @base ctl;
        Items: Strings { get(s) s.items.clone(); set(s, v) s.set_items(v); }
        SelectedIndex: Int { get(s) s.selected_index; set(s, v) s.set_selected_index(v); }
        Text: Str { get(s) s.text.clone(); set(s, v) { s.text = v; s.pending = true; }; }
        Wrap: Bool (wrap, set_wrap);
        ReadOnly: Bool (read_only, set_read_only);
        Sorted: Bool (sorted, set_sorted);
        OnSelectedItemChanged: Event (on_selected_item_changed);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<DomainUpDown>();
}
