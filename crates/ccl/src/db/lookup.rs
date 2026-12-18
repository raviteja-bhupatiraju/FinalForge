//! `DBLookupComboBox` and `DBLookupListBox`: a field (`DataSource`,
//! `DataField`) chosen from another dataset's records (`ListSource`):
//! the list shows `ListField`, and choosing an entry writes its
//! `KeyField` into the field (`KeyValue`).  The combo box draws its own
//! drop-down: a `DBLookupListBox` under it on the form.

use super::{FieldValue, data_set, source_data_set, split_names};
use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, PaintInfo};
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::{KeyArgs, MouseArgs, MouseWheelArgs};
use crate::types::*;

/// The entries of a lookup control: the list dataset's keys and texts.
#[derive(Clone, Debug, Default)]
pub struct LookupList {
    /// `ListSource`: the data source of the dataset listed.
    pub list_source: Option<ComponentId>,
    /// `KeyField`: the field whose value is written.
    pub key_field: String,
    /// `ListField`: the fields shown (`name;city`).
    pub list_field: String,
    /// `NullValueKey`: the key that clears the value (`Del`).
    pub null_value_key: ShortCut,
    items: Vec<(FieldValue, String)>,
    /// The list dataset and version last read, and the fields read.
    seen: (Option<ComponentId>, u64, String, String),
    /// `KeyValue`.
    key: FieldValue,
}

impl LookupList {
    /// The entries: key and text.
    pub fn items(&self) -> &[(FieldValue, String)] {
        &self.items
    }
    /// The entry of the key, if listed.
    pub fn index(&self) -> Option<usize> {
        if self.key.is_null() {
            return None;
        }
        let k = self.key.display();
        self.items.iter().position(|(v, _)| v.display() == k)
    }
    /// The text shown for the key.
    pub fn text(&self) -> String {
        self.index()
            .map(|i| self.items[i].1.clone())
            .unwrap_or_default()
    }
    /// Reads the entries again when the list dataset changed; whether
    /// they changed.
    pub fn refresh(&mut self, app: &App) -> bool {
        let ds = self.list_source.and_then(|s| source_data_set(app, s));
        let core = ds.and_then(|d| data_set(app, d)).filter(|c| c.active());
        let seen = (
            ds,
            core.map_or(0, super::DataSetCore::version),
            self.key_field.clone(),
            self.list_field.clone(),
        );
        if seen == self.seen {
            return false;
        }
        self.seen = seen;
        self.items.clear();
        let Some(core) = core else { return true };
        let key = core.field_index(&self.key_field);
        let mut shown: Vec<usize> = split_names(&self.list_field)
            .iter()
            .filter_map(|n| core.field_index(n))
            .collect();
        if shown.is_empty() {
            shown.extend(key);
        }
        for r in core.records() {
            let k = key.map_or(FieldValue::Null, |k| r.values[k].clone());
            let text = shown
                .iter()
                .map(|&i| r.values[i].display())
                .collect::<Vec<_>>()
                .join("  ");
            self.items.push((k, text));
        }
        true
    }
    /// `KeyValue := text` (as a field shows it).
    fn set_key_text(&mut self, text: &str) {
        self.key = if text.is_empty() {
            FieldValue::Null
        } else {
            self.items
                .iter()
                .find(|(k, _)| k.display() == text)
                .map_or_else(|| FieldValue::Text(text.into()), |(k, _)| k.clone())
        };
    }
}

/// The published lookup properties of `$ty` (whose `LookupList` is
/// `$l`).
macro_rules! lookup_props {
    ($ty:ty, $l:ident, $($extra:tt)*) => {
        crate::published! {
            impl $ty {
                @base ctl;
                DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
                DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
                ListSource: Ref { get(s) s.$l.list_source; set(s, v) s.$l.list_source = v; }
                KeyField: Str { get(s) s.$l.key_field.clone(); set(s, v) s.$l.key_field = v; }
                ListField: Str { get(s) s.$l.list_field.clone(); set(s, v) s.$l.list_field = v; }
                NullValueKey: ShortCut { get(s) s.$l.null_value_key; set(s, v) s.$l.null_value_key = v; }
                $($extra)*
                OnChange: Event (on_change);
            }
        }
    };
}

const ITEM_HEIGHT: i32 = 18;

// ---------------------------------------------------------------------------
// DBLookupListBox
// ---------------------------------------------------------------------------

/// `DBLookupListBox`: the list dataset's records; the one selected is
/// the field's key.
#[derive(Debug)]
pub struct DBLookupListBox {
    pub(crate) ctl: ControlBase,
    pub(crate) list: LookupList,
    /// The first entry shown.
    top: usize,
    /// `OnChange`: another entry was chosen.
    pub on_change: crate::event::Event<()>,
}

impl Default for DBLookupListBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 97);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        DBLookupListBox {
            ctl,
            list: LookupList::default(),
            top: 0,
            on_change: crate::event::Event::new(),
        }
    }
}

impl DBLookupListBox {
    pub fn list(&self) -> &LookupList {
        &self.list
    }
    pub fn list_mut(&mut self) -> &mut LookupList {
        &mut self.list
    }
    /// `KeyValue`.
    pub fn key_value(&self) -> &FieldValue {
        &self.list.key
    }
    pub fn set_key_value(&mut self, v: FieldValue) {
        self.list.key = v;
        self.scroll_into_view();
        self.ctl.invalidate();
    }
    /// `SelectedItem`: the text of the entry chosen.
    pub fn selected_item(&self) -> String {
        self.list.text()
    }
    fn rows_shown(&self) -> usize {
        ((self.ctl.height() - 4).max(ITEM_HEIGHT) / ITEM_HEIGHT) as usize
    }
    fn scroll_into_view(&mut self) {
        if let Some(i) = self.list.index() {
            let n = self.rows_shown();
            if i < self.top {
                self.top = i;
            } else if i >= self.top + n {
                self.top = i + 1 - n;
            }
        }
    }
    /// Chooses entry `i` (as the user does).
    pub fn choose(&mut self, app: &mut App, i: usize) {
        let Some((k, _)) = self.list.items.get(i).cloned() else {
            return;
        };
        if k != self.list.key {
            self.list.key = k;
            self.scroll_into_view();
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(DBLookupListBox, class = "DBLookupListBox", control = ctl);

impl Component for DBLookupListBox {
    fn wants_idle(&self) -> bool {
        self.list.list_source.is_some() || !self.list.items.is_empty()
    }
    fn idle(&mut self, app: &mut App) {
        if self.list.refresh(app) {
            self.top = self.top.min(self.list.items.len().saturating_sub(1));
            self.ctl.invalidate();
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.list.list_source == Some(component) {
            self.list.list_source = None;
        }
    }
}

impl Control for DBLookupListBox {
    fn data_value(&self) -> Option<String> {
        Some(self.list.key.display())
    }
    fn set_data_value(&mut self, value: &str) {
        self.list.set_key_text(value);
        self.scroll_into_view();
        self.ctl.invalidate();
    }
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
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        if args.button == MouseButton::Left {
            let i = self.top + ((args.y - 2).max(0) / ITEM_HEIGHT) as usize;
            self.choose(app, i);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        let _ = app;
        let max = self.list.items.len().saturating_sub(self.rows_shown());
        self.top = if args.delta > 0 {
            self.top.saturating_sub(3)
        } else {
            (self.top + 3).min(max)
        };
        self.ctl.invalidate();
        args.handled = true;
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if self.list.null_value_key.key.is_some()
            && self.list.null_value_key == ShortCut::new(key, args.shift)
        {
            self.list.key = FieldValue::Null;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
            args.key = None;
            return;
        }
        let n = self.list.items.len();
        if n == 0 {
            return;
        }
        let at = self.list.index();
        let page = self.rows_shown().max(1);
        let to = match key {
            VirtualKey::UP => at.map_or(0, |i| i.saturating_sub(1)),
            VirtualKey::DOWN => at.map_or(0, |i| (i + 1).min(n - 1)),
            VirtualKey::HOME => 0,
            VirtualKey::END => n - 1,
            VirtualKey::PRIOR => at.map_or(0, |i| i.saturating_sub(page)),
            VirtualKey::NEXT => at.map_or(0, |i| (i + page).min(n - 1)),
            _ => return,
        };
        args.key = None;
        self.choose(app, to);
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        None
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        crate::visuals::ml::frame_or(
            c,
            Rect::new(0, 0, w, h),
            Color::System(SystemColor::BtnShadow),
        );
        let selected = self.list.index();
        for (k, (_, text)) in self
            .list
            .items
            .iter()
            .enumerate()
            .skip(self.top)
            .take(self.rows_shown() + 1)
        {
            let y = 2 + (k - self.top) as i32 * ITEM_HEIGHT;
            if y >= h - 2 {
                break;
            }
            let r = Rect::new(2, y, w - 2, (y + ITEM_HEIGHT).min(h - 2));
            let sel = selected == Some(k);
            let fg = if sel {
                c.fill_rect(r, Color::HIGHLIGHT);
                Color::HIGHLIGHT_TEXT
            } else if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            };
            c.text_rect(
                Rect::new(r.left + 2, r.top, r.right - 2, r.bottom),
                text,
                &info.font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
    }
}

lookup_props!(DBLookupListBox, list,);

// ---------------------------------------------------------------------------
// DBLookupComboBox
// ---------------------------------------------------------------------------

/// `DBLookupComboBox`: the text of the chosen record, and a drop-down of
/// the list dataset's records.
#[derive(Debug)]
pub struct DBLookupComboBox {
    pub(crate) ctl: ControlBase,
    pub(crate) list: LookupList,
    /// `DropDownRows`: the entries the drop-down shows.
    pub drop_down_rows: i32,
    /// The list under the combo box, while dropped down.
    dropped: Option<ComponentId>,
    /// `OnChange`: another entry was chosen.
    pub on_change: crate::event::Event<()>,
    /// `OnDropDown` / `OnCloseUp`.
    pub on_drop_down: crate::event::Event<()>,
    pub on_close_up: crate::event::Event<()>,
}

impl Default for DBLookupComboBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(145, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        DBLookupComboBox {
            ctl,
            list: LookupList::default(),
            drop_down_rows: 7,
            dropped: None,
            on_change: crate::event::Event::new(),
            on_drop_down: crate::event::Event::new(),
            on_close_up: crate::event::Event::new(),
        }
    }
}

impl DBLookupComboBox {
    pub fn list(&self) -> &LookupList {
        &self.list
    }
    pub fn list_mut(&mut self) -> &mut LookupList {
        &mut self.list
    }
    /// `KeyValue`.
    pub fn key_value(&self) -> &FieldValue {
        &self.list.key
    }
    pub fn set_key_value(&mut self, v: FieldValue) {
        self.list.key = v;
        self.ctl.invalidate();
    }
    /// `Text`: the chosen record's `ListField`.
    pub fn text(&self) -> String {
        self.list.text()
    }
    /// `DroppedDown`.
    pub fn dropped_down(&self) -> bool {
        self.dropped.is_some()
    }
    /// Chooses entry `i` (as the user does).
    pub fn choose(&mut self, app: &mut App, i: usize) {
        let Some((k, _)) = self.list.items.get(i).cloned() else {
            return;
        };
        if k != self.list.key {
            self.list.key = k;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Opens (or closes) the drop-down under the combo box.
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(l) = self.dropped.take() {
            app.destroy(l);
            self.ctl.invalidate();
            crate::fire!(self.on_close_up, app, self, &mut ());
            return;
        }
        let me = self.ctl.base.id();
        let Some(form) = self.ctl.parent().and_then(|p| app.parent_form(p)) else {
            return;
        };
        let mut p = Point::new(self.ctl.bounds().left, self.ctl.bounds().bottom);
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent.filter(|p| *p != form) {
            let Some(pc) = app.control(pid) else { break };
            let o = pc.client_origin();
            p = Point::new(p.x + pc.ctl().left() + o.x, p.y + pc.ctl().top() + o.y);
            parent = pc.ctl().parent();
        }
        let rows = (self
            .list
            .items
            .len()
            .clamp(1, self.drop_down_rows.max(1) as usize)) as i32;
        let lb = app.create::<DBLookupListBox>(Some(form));
        {
            let l = &mut app[lb];
            l.ctl
                .set_bounds(p.x, p.y + 1, self.ctl.width(), rows * ITEM_HEIGHT + 4);
            l.list = LookupList {
                items: self.list.items.clone(),
                seen: self.list.seen.clone(),
                ..self.list.clone()
            };
            l.scroll_into_view();
        }
        app.set_parent(lb.id(), Some(form));
        let combo = me;
        // A click chooses and closes; Escape or leaving closes.
        let close = move |app: &mut App, list: ComponentId, pick: Option<FieldValue>| {
            app.defer_until_back(list, move |app| {
                let changed = app.get_mut::<DBLookupComboBox>(combo).map(|c| {
                    c.dropped = None;
                    c.ctl.invalidate();
                    match pick {
                        Some(k) if k != c.list.key => {
                            c.list.key = k;
                            true
                        }
                        _ => false,
                    }
                });
                app.destroy(list);
                if let Some(changed) = changed {
                    app.with_taken_as::<DBLookupComboBox, _>(combo, |app, c| {
                        if changed {
                            crate::fire!(c.on_change, app, c, &mut ());
                        }
                        crate::fire!(c.on_close_up, app, c, &mut ());
                    });
                    app.set_focus(combo);
                }
            });
        };
        app[lb].ctl.on_mouse_up.set(move |app, sender, _| {
            let pick = sender
                .as_any()
                .downcast_ref::<DBLookupListBox>()
                .map(|l| l.list.key.clone());
            close(app, sender.base().id(), pick);
        });
        app[lb]
            .ctl
            .on_key_down
            .set(move |app, sender, a| match a.key {
                Some(VirtualKey::ESCAPE) => {
                    a.key = None;
                    close(app, sender.base().id(), None);
                }
                Some(VirtualKey::RETURN) => {
                    a.key = None;
                    let pick = sender
                        .as_any()
                        .downcast_ref::<DBLookupListBox>()
                        .map(|l| l.list.key.clone());
                    close(app, sender.base().id(), pick);
                }
                _ => {}
            });
        app[lb].ctl.on_exit.set(move |app, sender, _| {
            let id = sender.base().id();
            if app
                .get::<DBLookupComboBox>(combo)
                .is_some_and(|c| c.dropped == Some(id))
            {
                close(app, id, None);
            }
        });
        self.dropped = Some(lb.id());
        self.ctl.invalidate();
        crate::fire!(self.on_drop_down, app, self, &mut ());
        app.set_focus(lb.id());
    }
}

crate::impl_component!(DBLookupComboBox, class = "DBLookupComboBox", control = ctl);

impl Component for DBLookupComboBox {
    fn wants_idle(&self) -> bool {
        self.list.list_source.is_some() || !self.list.items.is_empty()
    }
    fn idle(&mut self, app: &mut App) {
        if self.list.refresh(app) {
            self.ctl.invalidate();
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.list.list_source == Some(component) {
            self.list.list_source = None;
        }
    }
}

impl Control for DBLookupComboBox {
    fn data_value(&self) -> Option<String> {
        Some(self.list.key.display())
    }
    fn set_data_value(&mut self, value: &str) {
        self.list.set_key_text(value);
        self.ctl.invalidate();
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP | VirtualKey::DOWN | VirtualKey::HOME | VirtualKey::END
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        if args.button == MouseButton::Left {
            self.drop_down(app);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if self.list.null_value_key.key.is_some()
            && self.list.null_value_key == ShortCut::new(key, args.shift)
        {
            self.list.key = FieldValue::Null;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
            args.key = None;
            return;
        }
        let n = self.list.items.len();
        let at = self.list.index();
        let to = match key {
            VirtualKey::DOWN if args.shift.contains(ShiftKey::Alt) || n == 0 => {
                self.drop_down(app);
                args.key = None;
                return;
            }
            VirtualKey(0x73) => {
                self.drop_down(app);
                args.key = None;
                return;
            }
            VirtualKey::UP => at.map_or(0, |i| i.saturating_sub(1)),
            VirtualKey::DOWN => at.map_or(0, |i| (i + 1).min(n - 1)),
            VirtualKey::HOME => 0,
            VirtualKey::END => n.saturating_sub(1),
            _ => return,
        };
        args.key = None;
        self.choose(app, to);
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(self.ctl.font()) + 8,
        ))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        c.frame_3d(Rect::new(0, 0, w, h), false, 1);
        let bw = (h - 4).clamp(8, 17);
        let button = Rect::new(w - 2 - bw, 2, w - 2, h - 2);
        c.fill_rect(button, Color::BTN_FACE);
        c.frame_3d(button, self.dropped.is_none(), 1);
        // The arrow.
        let (cx, cy) = (
            i32::midpoint(button.left, button.right),
            i32::midpoint(button.top, button.bottom),
        );
        let arrow = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if c.whole_cells() {
            c.text_rect(
                button,
                "▾",
                &info.font,
                arrow,
                Alignment::Center,
                TextLayout::Center,
            );
        } else {
            for k in 0..4 {
                c.fill_rect(
                    Rect::new(cx - 3 + k, cy - 2 + k, cx + 4 - k, cy - 1 + k),
                    arrow,
                );
            }
        }
        let r = Rect::new(3, 3, button.left - 1, h - 3);
        let fg = if info.focused && self.dropped.is_none() {
            c.fill_rect(r, Color::HIGHLIGHT);
            Color::HIGHLIGHT_TEXT
        } else if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        c.text_rect(
            Rect::new(r.left + 2, r.top, r.right, r.bottom),
            &self.list.text(),
            &info.font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
}

lookup_props!(DBLookupComboBox, list, DropDownRows: Int (drop_down_rows); OnDropDown: Event (on_drop_down); OnCloseUp: Event (on_close_up););
