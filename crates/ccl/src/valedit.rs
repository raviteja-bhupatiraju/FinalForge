//! `ValueListEditor`: a two-column grid of `Name=Value` strings (an INI
//! section, a dictionary, settings), the values edited in place, each key
//! with its own editing rules (`ItemProps`: a pick list, an ellipsis
//! button, read-only, a maximum length).

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::lineedit::{LineChange, LineEditor};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// What the user may do to the keys (`KeyOptions`).
    pub enum KeyOption {
        Edit => "keyEdit",
        Add => "keyAdd",
        Delete => "keyDelete",
        Unique => "keyUnique",
    }
}
pub type KeyOptions = EnumSet<KeyOption>;

crate::ccl_enum! {
    /// `DisplayOptions` (`TDisplayOptions`).
    pub enum DisplayOption {
        /// The title row (`TitleCaptions`).
        ColumnTitles => "doColumnTitles",
        /// The key column stays half the width when the editor resizes.
        AutoColResize => "doAutoColResize",
        /// The divider between the columns cannot be dragged.
        KeyColFixed => "doKeyColFixed",
    }
}
pub type DisplayOptions = EnumSet<DisplayOption>;

crate::ccl_enum! {
    /// How a value is edited (`TEditStyle`).
    pub enum EditStyle {
        Simple => "esSimple",
        /// A button that fires `OnEditButtonClick`.
        Ellipsis => "esEllipsis",
        /// A drop-down list (`PickList`, `OnGetPickList`).
        PickList => "esPickList",
    }
}

/// The editing rules of the row with key `KeyName` (`TItemProp`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemProp {
    pub key_name: String,
    pub edit_style: EditStyle,
    pub pick_list: Vec<String>,
    pub read_only: bool,
    /// An `EditMask` for the value (kept for the program; the editor does
    /// not enforce it).
    pub edit_mask: String,
    /// The longest value that can be typed (0: any).
    pub max_length: i32,
    /// Shown in the key column instead of the key.
    pub key_desc: String,
}

impl Default for ItemProp {
    fn default() -> Self {
        ItemProp {
            key_name: String::new(),
            edit_style: EditStyle::Simple,
            pick_list: Vec::new(),
            read_only: false,
            edit_mask: String::new(),
            max_length: 0,
            key_desc: String::new(),
        }
    }
}

impl CollectionItem for ItemProp {
    fn display_name(&self) -> String {
        if self.key_name.is_empty() {
            "ItemProp".into()
        } else {
            self.key_name.clone()
        }
    }
}

crate::published! {
    impl ItemProp {
        KeyName: Str (key_name);
        EditStyle: Ident (edit_style);
        PickList: Strings { get(s) s.pick_list.clone(); set(s, v) s.pick_list = v; }
        ReadOnly: Bool (read_only);
        EditMask: Str (edit_mask);
        MaxLength: Int (max_length);
        KeyDesc: Str (key_desc);
    }
}

/// A changed cell (`OnValidate`): its row, key and value; clear `valid` to
/// refuse it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValidateArgs {
    pub row: usize,
    pub key: String,
    pub value: String,
    pub valid: bool,
}

/// `OnGetPickList`: the values to offer for `key` (start with the
/// `ItemProps` pick list; change them freely).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetPickListArgs {
    pub key: String,
    pub values: Vec<String>,
}

/// `ValueListEditor`.
#[derive(Debug)]
pub struct ValueListEditor {
    pub(crate) ctl: ControlBase,
    rows: Vec<(String, String)>,
    titles: [String; 2],
    display_options: DisplayOptions,
    key_options: KeyOptions,
    item_props: Collection<ItemProp>,
    /// The key column's width (0: half).
    key_width: i32,
    row: usize,
    /// The column being edited (0 key, 1 value).
    editing: Option<(usize, LineEditor)>,
    top: usize,
    /// Dragging the divider.
    sizing: bool,
    pub on_strings_change: Event<()>,
    pub on_validate: Event<ValidateArgs>,
    pub on_get_pick_list: Event<GetPickListArgs>,
    pub on_edit_button_click: Event<()>,
}

impl Default for ValueListEditor {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(250, 150);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ValueListEditor {
            ctl,
            rows: Vec::new(),
            titles: ["Key".into(), "Value".into()],
            display_options: DisplayOptions::of(&[
                DisplayOption::ColumnTitles,
                DisplayOption::AutoColResize,
                DisplayOption::KeyColFixed,
            ]),
            key_options: KeyOptions::empty(),
            item_props: Collection::new(),
            key_width: 0,
            row: 0,
            editing: None,
            top: 0,
            sizing: false,
            on_strings_change: Event::new(),
            on_validate: Event::new(),
            on_get_pick_list: Event::new(),
            on_edit_button_click: Event::new(),
        }
    }
}

impl ValueListEditor {
    crate::property! {
        /// `KeyOptions`.
        key_options, set_key_options: KeyOptions;
        /// `DisplayOptions`.
        display_options, set_display_options: DisplayOptions => Dirty::PAINT;
    }
    /// `DisplayOptions` `doColumnTitles`.
    pub fn show_titles(&self) -> bool {
        self.display_options.contains(DisplayOption::ColumnTitles)
    }
    pub fn set_show_titles(&mut self, v: bool) {
        self.display_options = if v {
            self.display_options.with(DisplayOption::ColumnTitles)
        } else {
            self.display_options.without(DisplayOption::ColumnTitles)
        };
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `Strings`: the rows as `Name=Value`.
    pub fn strings(&self) -> Vec<String> {
        self.rows.iter().map(|(k, v)| format!("{k}={v}")).collect()
    }
    pub fn set_strings(&mut self, lines: &[String]) {
        self.rows = lines
            .iter()
            .map(|l| match l.split_once('=') {
                Some((k, v)) => (k.to_string(), v.to_string()),
                None => (l.clone(), String::new()),
            })
            .collect();
        self.row = self.row.min(self.rows.len().saturating_sub(1));
        self.editing = None;
        self.ctl.invalidate();
    }
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
    pub fn row(&self) -> usize {
        self.row
    }
    pub fn key(&self, row: usize) -> Option<&str> {
        self.rows.get(row).map(|r| r.0.as_str())
    }
    /// The value in `row`.
    pub fn row_value(&self, row: usize) -> Option<&str> {
        self.rows.get(row).map(|r| r.1.as_str())
    }
    /// `Values[key]`.
    pub fn value(&self, key: &str) -> Option<&str> {
        self.rows
            .iter()
            .find(|r| r.0.eq_ignore_ascii_case(key))
            .map(|r| r.1.as_str())
    }
    /// `Values[key] := v` (a new row when there is none).
    pub fn set_value(&mut self, key: &str, v: &str) {
        match self.rows.iter_mut().find(|r| r.0.eq_ignore_ascii_case(key)) {
            Some(r) => r.1 = v.to_string(),
            None => self.rows.push((key.to_string(), v.to_string())),
        }
        self.ctl.invalidate();
    }
    /// `FindRow`: the row of `key`.
    pub fn find_row(&self, key: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.0.eq_ignore_ascii_case(key))
    }
    /// `InsertRow`: a row (at the end when `append`, else before the
    /// current one); its index.
    pub fn insert_row(&mut self, key: &str, value: &str, append: bool) -> usize {
        let at = if append {
            self.rows.len()
        } else {
            self.row.min(self.rows.len())
        };
        self.rows.insert(at, (key.to_string(), value.to_string()));
        self.ctl.invalidate();
        at
    }
    /// `DeleteRow`.
    pub fn delete_row(&mut self, row: usize) {
        if row < self.rows.len() {
            self.rows.remove(row);
            self.row = self.row.min(self.rows.len().saturating_sub(1));
            self.editing = None;
            self.ctl.invalidate();
        }
    }
    /// `TitleCaptions`.
    pub fn titles(&self) -> &[String; 2] {
        &self.titles
    }
    pub fn set_titles(&mut self, key: &str, value: &str) {
        self.titles = [key.to_string(), value.to_string()];
        self.ctl.invalidate();
    }
    /// `ItemProps`: the editing rules per key.
    pub fn item_props(&self) -> &Collection<ItemProp> {
        &self.item_props
    }
    /// `ItemProps[key]`, if the key has rules.
    pub fn item_prop(&self, key: &str) -> Option<&ItemProp> {
        self.item_props
            .iter()
            .find(|p| p.key_name.eq_ignore_ascii_case(key))
    }
    /// `ItemProps[key]` for changing; made when the key has none yet.
    pub fn item_prop_mut(&mut self, key: &str) -> &mut ItemProp {
        self.ctl.invalidate();
        let i = match self
            .item_props
            .iter()
            .position(|p| p.key_name.eq_ignore_ascii_case(key))
        {
            Some(i) => i,
            None => self.item_props.push(ItemProp {
                key_name: key.to_string(),
                ..Default::default()
            }),
        };
        self.item_props
            .get_mut(i)
            .expect("an item prop at this index")
    }
    /// The rules of `row`'s key.
    fn row_prop(&self, row: usize) -> Option<&ItemProp> {
        self.key(row).and_then(|k| self.item_prop(k))
    }
    fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        if m.character_cell().is_some() {
            1
        } else {
            m.text_height(&self.ctl.font) + 6
        }
    }
    fn key_col(&self) -> i32 {
        if self.key_width > 0 {
            self.key_width.min((self.ctl.width() - 8).max(8))
        } else {
            self.ctl.width() / 2
        }
    }
    fn head(&self, m: &dyn TextMetrics) -> i32 {
        if self.show_titles() {
            self.row_height(m)
        } else {
            0
        }
    }
    fn visible_rows(&self, m: &dyn TextMetrics) -> usize {
        let rh = self.row_height(m);
        (((self.ctl.height() - self.head(m)) / rh.max(1)).max(1)) as usize
    }
    /// The button of the current row's value (ellipsis, pick list).
    fn button_rect(&self, m: &dyn TextMetrics) -> Option<Rect> {
        let p = self.row_prop(self.row)?;
        if p.edit_style == EditStyle::Simple || p.read_only || self.row < self.top {
            return None;
        }
        let rh = self.row_height(m);
        let y = self.head(m) + (self.row - self.top) as i32 * rh;
        let w = m.character_cell().map_or(16, |c| c.cx);
        Some(Rect::new(
            self.ctl.width() - w - 1,
            y,
            self.ctl.width() - 1,
            y + rh,
        ))
    }
    fn select(&mut self, app: &mut App, row: usize) {
        self.commit(app);
        if !self.rows.is_empty() {
            self.row = row.min(self.rows.len() - 1);
        }
        let vis = self.visible_rows(app.metrics());
        if self.row < self.top {
            self.top = self.row;
        } else if self.row >= self.top + vis {
            self.top = self.row + 1 - vis;
        }
        self.ctl.invalidate();
    }
    fn begin_edit(&mut self, col: usize, initial: Option<&str>) {
        if self.rows.is_empty() || (col == 0 && !self.key_options.contains(KeyOption::Edit)) {
            return;
        }
        if col == 1 && self.row_prop(self.row).is_some_and(|p| p.read_only) {
            return;
        }
        let text = initial.map_or_else(
            || {
                if col == 0 {
                    self.rows[self.row].0.clone()
                } else {
                    self.rows[self.row].1.clone()
                }
            },
            str::to_string,
        );
        let mut e = LineEditor::new(&text);
        if initial.is_none() {
            e.select_all();
        }
        self.editing = Some((col, e));
        self.ctl.invalidate();
    }
    fn commit(&mut self, app: &mut App) {
        let Some((col, e)) = self.editing.take() else {
            return;
        };
        let text = e.text();
        self.store(app, col, text);
    }
    /// Stores `text` as the key (`col` 0) or value of the current row,
    /// through `OnValidate`.
    fn store(&mut self, app: &mut App, col: usize, text: String) {
        let Some(row) = self.rows.get(self.row).cloned() else {
            return;
        };
        let (key, value) = if col == 0 {
            (text.clone(), row.1.clone())
        } else {
            (row.0.clone(), text.clone())
        };
        if col == 0
            && self.key_options.contains(KeyOption::Unique)
            && self
                .rows
                .iter()
                .enumerate()
                .any(|(i, r)| i != self.row && r.0.eq_ignore_ascii_case(&key))
        {
            return;
        }
        let mut a = ValidateArgs {
            row: self.row,
            key: key.clone(),
            value: value.clone(),
            valid: true,
        };
        crate::fire!(self.on_validate, app, self, &mut a);
        if !a.valid || (key, value) == row {
            self.ctl.invalidate();
            return;
        }
        self.rows[self.row] = (a.key, a.value);
        self.ctl.invalidate();
        crate::fire!(self.on_strings_change, app, self, &mut ());
    }
    /// The values the current row's pick list offers (`ItemProps`, then
    /// `OnGetPickList`).
    pub fn pick_list(&mut self, app: &mut App) -> Vec<String> {
        let Some(key) = self.key(self.row).map(str::to_string) else {
            return Vec::new();
        };
        let values = self
            .item_prop(&key)
            .map(|p| p.pick_list.clone())
            .unwrap_or_default();
        let mut a = GetPickListArgs { key, values };
        crate::fire!(self.on_get_pick_list, app, self, &mut a);
        a.values
    }
    /// Opens the current row's pick list under its value; picking stores
    /// the value.  `false` when the row has no pick list.
    pub fn drop_down_pick_list(&mut self, app: &mut App) -> bool {
        if !self
            .row_prop(self.row)
            .is_some_and(|p| p.edit_style == EditStyle::PickList && !p.read_only)
        {
            return false;
        }
        self.commit(app);
        let values = self.pick_list(app);
        if values.is_empty() {
            return false;
        }
        let cur = self.row_value(self.row).unwrap_or("").to_string();
        let selected = values
            .iter()
            .position(|v| *v == cur)
            .map_or(-1, |i| i as i32);
        let m = app.metrics();
        let rh = self.row_height(m);
        let y = self.head(m) + (self.row.saturating_sub(self.top)) as i32 * rh;
        let anchor = Rect::new(self.key_col(), y, self.ctl.width(), y + rh);
        let me = self.ctl.base.id();
        let row = self.row;
        let picked = values.clone();
        crate::stdctrls::drop_down_list(
            app,
            &self.ctl,
            anchor,
            values,
            selected,
            8,
            move |app, i| {
                let Some(v) = picked.get(i as usize).cloned() else {
                    return;
                };
                app.with_taken_as::<ValueListEditor, _>(me, |app, e| {
                    if e.row == row {
                        e.store(app, 1, v);
                    }
                });
            },
        )
        .is_some()
    }
    /// The current row's button: the pick list, or `OnEditButtonClick`.
    fn button_clicked(&mut self, app: &mut App) {
        match self.row_prop(self.row).map(|p| p.edit_style) {
            Some(EditStyle::PickList) => {
                self.drop_down_pick_list(app);
            }
            Some(EditStyle::Ellipsis) => {
                self.commit(app);
                crate::fire!(self.on_edit_button_click, app, self, &mut ());
            }
            _ => {}
        }
    }
}

crate::impl_component!(ValueListEditor, class = "ValueListEditor", control = ctl);
impl Component for ValueListEditor {}

impl Control for ValueListEditor {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        key != VirtualKey::TAB
            && (key != VirtualKey::ESCAPE || self.editing.is_some())
            && (key != VirtualKey::RETURN || self.editing.is_some())
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let alt = args.shift.contains(ShiftKey::Alt);
        if (key == VirtualKey::DOWN && alt) || key == VirtualKey(0x73) {
            // Alt+Down / F4: the pick list.
            if self.drop_down_pick_list(app) {
                args.key = None;
            }
            return;
        }
        if key == VirtualKey::RETURN
            && args.shift.contains(ShiftKey::Ctrl)
            && self
                .row_prop(self.row)
                .is_some_and(|p| p.edit_style == EditStyle::Ellipsis)
        {
            // Ctrl+Enter: the ellipsis button.
            self.button_clicked(app);
            args.key = None;
            return;
        }
        if self.editing.is_some() {
            match key {
                VirtualKey::RETURN => self.commit(app),
                VirtualKey::ESCAPE => self.editing = None,
                VirtualKey::UP => {
                    let r = self.row.saturating_sub(1);
                    self.select(app, r);
                }
                VirtualKey::DOWN => {
                    let r = self.row + 1;
                    self.select(app, r);
                }
                _ => {
                    let Some((_, e)) = self.editing.as_mut() else {
                        return;
                    };
                    if e.key(app, key, args.shift) == LineChange::Ignored {
                        return;
                    }
                }
            }
            self.ctl.invalidate();
            args.key = None;
            return;
        }
        let vis = self.visible_rows(app.metrics());
        match key {
            VirtualKey::UP => self.select(app, self.row.saturating_sub(1)),
            VirtualKey::DOWN => self.select(app, self.row + 1),
            VirtualKey::PRIOR => self.select(app, self.row.saturating_sub(vis)),
            VirtualKey::NEXT => self.select(app, self.row + vis),
            VirtualKey::HOME => self.select(app, 0),
            VirtualKey::END => self.select(app, self.rows.len().saturating_sub(1)),
            VirtualKey(0x71) | VirtualKey::RETURN => self.begin_edit(1, None), // F2
            VirtualKey::INSERT if self.key_options.contains(KeyOption::Add) => {
                // The new row's key is typed in place, whether or not
                // `keyEdit` allows changing existing keys.
                let at = self.insert_row("", "", true);
                self.select(app, at);
                self.editing = Some((0, LineEditor::new("")));
                self.ctl.invalidate();
                crate::fire!(self.on_strings_change, app, self, &mut ());
            }
            VirtualKey::DELETE
                if args.shift.contains(ShiftKey::Ctrl)
                    && self.key_options.contains(KeyOption::Delete) =>
            {
                let r = self.row;
                self.delete_row(r);
                crate::fire!(self.on_strings_change, app, self, &mut ());
            }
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
        let max = self.row_prop(self.row).map_or(0, |p| p.max_length);
        match &mut self.editing {
            Some((col, e)) => {
                let full = *col == 1 && max > 0 && e.len() as i32 >= max && !e.has_selection();
                if !full {
                    e.type_char(ch);
                }
            }
            None => self.begin_edit(1, Some(&ch.to_string())),
        }
        args.ch = None;
        self.ctl.invalidate();
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let m = app.metrics();
        if self
            .button_rect(m)
            .is_some_and(|b| b.contains(Point::new(args.x, args.y)))
        {
            self.button_clicked(app);
            return;
        }
        if !self.display_options.contains(DisplayOption::KeyColFixed)
            && (args.x - self.key_col()).abs() <= 3
        {
            self.sizing = true;
            return;
        }
        let m = app.metrics();
        let rh = self.row_height(m);
        let head = self.head(m);
        if args.y < head {
            return;
        }
        let row = self.top + ((args.y - head) / rh.max(1)) as usize;
        if row >= self.rows.len() {
            return;
        }
        let col = usize::from(args.x >= self.key_col());
        let same = row == self.row && self.editing.is_none();
        self.select(app, row);
        if same {
            self.begin_edit(col, None);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if self.sizing {
            self.key_width = args.x.clamp(8, (self.ctl.width() - 8).max(8));
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.sizing = false;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.begin_edit(1, None);
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let vis = self.visible_rows(app.metrics());
            let max = self.rows.len().saturating_sub(vis);
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        self.commit(app);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let cell = c.character_cell().is_some();
        c.fill_rect(Rect::bounds(0, 0, w, h), info.color);
        let rh = self.row_height(c);
        let kc = self.key_col();
        let button = self.button_rect(c);
        let mut y = 0;
        if self.show_titles() {
            let r = Rect::bounds(0, 0, w, rh);
            c.fill_rect(r, Color::BTN_FACE);
            let bold = info.font.clone().with_style(FontStyle::Bold);
            c.text_rect(
                Rect::new(4, 0, kc, rh),
                &self.titles[0],
                &bold,
                Color::BTN_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(kc + 4, 0, w, rh),
                &self.titles[1],
                &bold,
                Color::BTN_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y = rh;
        }
        for (i, (k, v)) in self.rows.iter().enumerate().skip(self.top) {
            if y >= h {
                break;
            }
            let sel = i == self.row;
            let row = Rect::bounds(0, y, w, rh);
            if sel && self.editing.is_none() {
                c.fill_rect(
                    row,
                    if info.focused {
                        Color::HIGHLIGHT
                    } else {
                        crate::comctrls::down_fill()
                    },
                );
            }
            let fg = if sel && self.editing.is_none() && info.focused {
                Color::HIGHLIGHT_TEXT
            } else {
                Color::WINDOW_TEXT
            };
            let prop = self.item_prop(k);
            let shown_key = prop
                .filter(|p| !p.key_desc.is_empty())
                .map_or(k.as_str(), |p| p.key_desc.as_str());
            for (col, text) in [(0usize, shown_key), (1, v.as_str())] {
                let mut area = if col == 0 {
                    Rect::new(4, y, kc - 2, y + rh)
                } else {
                    Rect::new(kc + 4, y, w - 2, y + rh)
                };
                if col == 1
                    && sel
                    && let Some(b) = button
                {
                    area.right = b.left;
                }
                match &self.editing {
                    Some((ec, e)) if sel && *ec == col => {
                        c.fill_rect(
                            Rect::new(area.left - 3, y, area.right, y + rh),
                            Color::WINDOW,
                        );
                        c.frame_rect(
                            Rect::new(area.left - 3, y, area.right, y + rh),
                            Color::HIGHLIGHT,
                        );
                        e.paint(c, area, &info.font, Color::WINDOW_TEXT, info.focused);
                    }
                    _ => {
                        let t = crate::graphics::fit_text(c, text, area.width().max(0), &info.font);
                        c.text_rect(
                            area,
                            &t,
                            &info.font,
                            fg,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                    }
                }
            }
            if sel && let Some(b) = button {
                if !cell {
                    c.fill_rect(b, Color::BTN_FACE);
                    c.frame_3d(b, true, 1);
                }
                let label = if prop.is_some_and(|p| p.edit_style == EditStyle::PickList) {
                    "v"
                } else {
                    "..."
                };
                c.text_rect(
                    b,
                    label,
                    &info.font,
                    Color::BTN_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            if !cell {
                c.line(
                    Point::new(0, y + rh - 1),
                    Point::new(w, y + rh - 1),
                    crate::graphics::themed_color(
                        Color::Rgb(230, 230, 230),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.12,
                    ),
                    PenStyle::Solid,
                );
            }
            y += rh;
        }
        if !cell {
            c.line(
                Point::new(kc, 0),
                Point::new(kc, h),
                crate::graphics::themed_color(
                    Color::Rgb(210, 210, 210),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.2,
                ),
                PenStyle::Solid,
            );
            c.frame_rect(
                Rect::bounds(0, 0, w, h),
                if info.focused {
                    Color::HIGHLIGHT
                } else {
                    crate::graphics::themed_color(
                        Color::Rgb(122, 122, 122),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.45,
                    )
                },
            );
        }
    }
}

crate::published! {
    impl ValueListEditor {
        @base ctl;
        Strings: Strings { get(s) s.strings(); set(s, v) s.set_strings(&v); }
        TitleCaptions: Strings { get(s) s.titles.to_vec(); set(s, v) s.set_titles(v.first().map_or("Key", String::as_str), v.get(1).map_or("Value", String::as_str)); }
        KeyOptions: Set (key_options, set_key_options);
        DisplayOptions: Set (display_options, set_display_options);
        // Older forms: `doColumnTitles` of `DisplayOptions`.
        #[nostore] ShowTitles: Bool { get(s) s.show_titles(); set(s, v) s.set_show_titles(v); }
        ItemProps: Collection (item_props);
        OnStringsChange: Event (on_strings_change);
        OnValidate: Event (on_validate);
        OnGetPickList: Event (on_get_pick_list);
        OnEditButtonClick: Event (on_edit_button_click);
    }
}

/// Registers the `ValueListEditor`'s event argument types (the class is
/// in the standard list).
pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    let _ = classes;
    crate::event::register_args_type::<GetPickListArgs>("ccl::valedit::GetPickListArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_edit_in_place() {
        let mut app = App::headless();
        let v = app.create::<ValueListEditor>(None);
        app[v].set_strings(&["Name=Ada".to_string(), "Year=1815".to_string()]);
        assert_eq!(app[v].value("year"), Some("1815"));
        let key = |app: &mut App, k: VirtualKey| {
            app.with_taken_as::<ValueListEditor, _>(v, |app, e| {
                e.key_down(
                    app,
                    &mut KeyArgs {
                        key: Some(k),
                        shift: ShiftState::empty(),
                    },
                )
            })
        };
        key(&mut app, VirtualKey::DOWN);
        for ch in "1843".chars() {
            app.with_taken_as::<ValueListEditor, _>(v, |app, e| {
                e.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            });
        }
        key(&mut app, VirtualKey::RETURN);
        assert_eq!(app[v].strings(), vec!["Name=Ada", "Year=1843"]);
        app[v].set_value("Field", "maths");
        assert_eq!(app[v].row_count(), 3);
        assert_eq!(app[v].find_row("FIELD"), Some(2));
    }

    #[test]
    fn item_props_limit_and_lock_values() {
        let mut app = App::headless();
        let v = app.create::<ValueListEditor>(None);
        app[v].set_strings(&["Code=".to_string(), "Fixed=x".to_string()]);
        app[v].item_prop_mut("Code").max_length = 2;
        app[v].item_prop_mut("Fixed").read_only = true;
        let press = |app: &mut App, ch| {
            app.with_taken_as::<ValueListEditor, _>(v, |app, e| {
                e.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            })
        };
        let key = |app: &mut App, k: VirtualKey| {
            app.with_taken_as::<ValueListEditor, _>(v, |app, e| {
                e.key_down(
                    app,
                    &mut KeyArgs {
                        key: Some(k),
                        shift: ShiftState::empty(),
                    },
                )
            })
        };
        for ch in "abc".chars() {
            press(&mut app, ch);
        }
        key(&mut app, VirtualKey::RETURN);
        assert_eq!(app[v].value("Code"), Some("ab"));
        key(&mut app, VirtualKey::DOWN);
        press(&mut app, 'y');
        assert_eq!(app[v].value("Fixed"), Some("x"));
        assert!(app[v].editing.is_none());
    }
}
