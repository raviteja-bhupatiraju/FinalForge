//! Data-aware controls of their own: `DBRadioGroup` (a field chosen from
//! `Items`, written as the matching `Values` entry).

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, PaintInfo};
use crate::graphics::Canvas;
use crate::messages::{KeyArgs, MouseArgs};
use crate::types::*;

/// `DBRadioGroup`: one radio button per `Items` entry; the field's value
/// is the chosen entry's `Values` entry (its caption when `Values` has
/// none).  It draws its buttons itself.
#[derive(Debug)]
pub struct DBRadioGroup {
    pub(crate) ctl: ControlBase,
    items: Vec<String>,
    /// `Values`: what each entry writes into the field.
    values: Vec<String>,
    item_index: i32,
    columns: i32,
    /// `OnChange`: another entry was chosen.
    pub on_change: crate::event::Event<()>,
}

impl Default for DBRadioGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 105);
        ctl.tab_stop = true;
        DBRadioGroup {
            ctl,
            items: Vec::new(),
            values: Vec::new(),
            item_index: -1,
            columns: 1,
            on_change: crate::event::Event::new(),
        }
    }
}

const CAPTION: i32 = 16;

impl DBRadioGroup {
    pub fn items(&self) -> &[String] {
        &self.items
    }
    pub fn set_items(&mut self, items: Vec<String>) {
        self.items = items;
        self.ctl.invalidate();
    }
    pub fn values(&self) -> &[String] {
        &self.values
    }
    pub fn set_values(&mut self, values: Vec<String>) {
        self.values = values;
    }
    /// `ItemIndex` (-1: none).
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    pub fn set_item_index(&mut self, i: i32) {
        self.item_index = if (0..self.items.len() as i32).contains(&i) {
            i
        } else {
            -1
        };
        self.ctl.invalidate();
    }
    /// `Value`: what the chosen entry writes.
    pub fn value(&self) -> String {
        usize::try_from(self.item_index)
            .ok()
            .map(|i| {
                self.values
                    .get(i)
                    .or(self.items.get(i))
                    .cloned()
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }
    /// The entry whose value is `v` (the field's text).
    fn index_of(&self, v: &str) -> i32 {
        let by = |list: &[String]| {
            list.iter()
                .position(|s| s == v || s.eq_ignore_ascii_case(v))
        };
        let i = if self.values.is_empty() {
            by(&self.items)
        } else {
            by(&self.values).filter(|i| *i < self.items.len())
        };
        i.map_or(-1, |i| i as i32)
    }
    pub fn columns(&self) -> i32 {
        self.columns
    }
    pub fn set_columns(&mut self, n: i32) {
        self.columns = n.max(1);
        self.ctl.invalidate();
    }
    /// Entry `i`'s rectangle.
    fn item_rect(&self, i: usize) -> Rect {
        let cols = self.columns.max(1) as usize;
        let per_col = self.items.len().div_ceil(cols).max(1);
        let (col, row) = (i / per_col, i % per_col);
        let inner_w = (self.ctl.width() - 12).max(1);
        let inner_h = (self.ctl.height() - CAPTION - 6).max(1);
        let w = inner_w / cols as i32;
        let h = (inner_h / per_col as i32).max(1);
        Rect::bounds(6 + col as i32 * w, CAPTION + row as i32 * h, w, h)
    }
    /// Chooses entry `i` (as the user does).
    pub fn choose(&mut self, app: &mut App, i: i32) {
        if i != self.item_index && (0..self.items.len() as i32).contains(&i) {
            self.item_index = i;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(DBRadioGroup, class = "DBRadioGroup", control = ctl);

impl Component for DBRadioGroup {}

impl Control for DBRadioGroup {
    fn data_value(&self) -> Option<String> {
        Some(self.value())
    }
    fn set_data_value(&mut self, value: &str) {
        self.item_index = self.index_of(value);
        self.ctl.invalidate();
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP | VirtualKey::DOWN | VirtualKey::LEFT | VirtualKey::RIGHT
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        if args.button == MouseButton::Left
            && let Some(i) = (0..self.items.len())
                .find(|&i| self.item_rect(i).contains(Point::new(args.x, args.y)))
        {
            self.choose(app, i as i32);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.items.len() as i32;
        let to = match args.key {
            Some(VirtualKey::UP | VirtualKey::LEFT) => (self.item_index - 1).max(0),
            Some(VirtualKey::DOWN | VirtualKey::RIGHT) => (self.item_index + 1).min(n - 1),
            _ => return,
        };
        args.key = None;
        self.choose(app, to);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        // The group frame with the caption on its top edge.
        c.frame_rect(
            Rect::new(1, CAPTION / 2, w - 1, h - 1),
            Color::System(SystemColor::BtnShadow),
        );
        let caption = self.ctl.text();
        let fg = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if !caption.is_empty() {
            let tw = c.text_extent(caption, &info.font).cx;
            c.fill_rect(Rect::new(6, 0, 10 + tw, CAPTION), info.color);
            c.text_rect(
                Rect::new(8, 0, 10 + tw, CAPTION),
                caption,
                &info.font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        for (i, text) in self.items.iter().enumerate() {
            let r = self.item_rect(i);
            let cy = i32::midpoint(r.top, r.bottom);
            // A radio button: a round box, a dot in the chosen one.
            let dot = Rect::new(r.left, cy - 6, r.left + 13, cy + 7);
            let cells = c.whole_cells();
            if cells {
                // (On a character grid the button is a character.)
                let mark = if i as i32 == self.item_index {
                    "◉"
                } else {
                    "○"
                };
                let at = Rect::new(r.left, r.top, dot.right + 4, r.bottom);
                c.text_rect(
                    at,
                    mark,
                    &info.font,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            } else {
                c.fill_ellipse(dot, Color::WINDOW);
                c.ellipse(dot, Color::System(SystemColor::BtnShadow));
                if i as i32 == self.item_index {
                    c.fill_ellipse(dot.inflate(-3, -3), fg);
                }
            }
            c.text_rect(
                Rect::new(dot.right + 4, r.top, r.right, r.bottom),
                text,
                &info.font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if !cells && info.focused && i as i32 == self.item_index.max(0) {
                c.frame_rect(
                    Rect::new(
                        dot.right + 2,
                        cy - 8,
                        (dot.right + 6 + c.text_extent(text, &info.font).cx).min(r.right),
                        cy + 8,
                    ),
                    Color::System(SystemColor::BtnShadow),
                );
            }
        }
    }
}

crate::published! {
    impl DBRadioGroup {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Items: Strings { get(s) s.items.clone(); set(s, v) s.set_items(v); }
        Values: Strings { get(s) s.values.clone(); set(s, v) s.set_values(v); }
        Columns: Int { get(s) s.columns; set(s, v) s.set_columns(v); }
        ItemIndex: Int { get(s) s.item_index; set(s, v) s.set_item_index(v); }
        OnChange: Event (on_change);
    }
}
