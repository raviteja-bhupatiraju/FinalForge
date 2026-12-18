//! The Menu Designer's tree: a menu's items drawn as the menu shows them
//! (picture, caption, shortcut, submenu arrow, separator lines), indented
//! by level, with a "Type here" row closing each level.  Items are dragged
//! to move them: before or after another item, or onto it to make it a
//! submenu; Ctrl+arrow keys move, indent and outdent them.
//!
//! Like the object inspector's grid, the tree only presents and asks: the
//! dialog that owns it changes the menu (through the designer, so every
//! change can be undone) and refreshes it.  Design-time only.

use ccl::app::App;
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::event::Event;
use ccl::graphics::{Canvas, Image, PenStyle, fit_text};
use ccl::menus::MenuItem;
use ccl::messages::*;
use ccl::types::*;
use std::cell::Cell;
use std::rc::Rc;

use super::DesignSurface;
use ccl::stdctrls::Edit;

/// One line of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuRow {
    /// The item, or `None` for the "Type here" row of `parent`.
    pub item: Option<ComponentId>,
    /// The menu or item the row is in, and its place there.
    pub parent: ComponentId,
    pub index: usize,
    pub depth: usize,
    pub caption: String,
    pub shortcut: String,
    pub separator: bool,
    pub submenu: bool,
    pub checked: bool,
    pub picture: Option<Image>,
}

/// Where a dragged item would go: into `parent` at `index` (counted after
/// the item left its old place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuDrop {
    pub parent: ComponentId,
    pub index: usize,
    /// How it shows: a line under row `row` at `depth`, or row `row`
    /// framed (dropping onto it makes it a submenu).
    pub row: usize,
    pub depth: usize,
    pub onto: bool,
}

/// `OnMove`: put `item` into `parent` at `index`.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuMoveArgs {
    pub item: ComponentId,
    pub parent: ComponentId,
    pub index: usize,
}

/// `OnAdd` (a new item in `parent` at `index`), `OnSelect` (`item`),
/// `OnRename` and `OnDelete` (`item`).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItemArgs {
    pub item: Option<ComponentId>,
    pub parent: ComponentId,
    pub index: usize,
    /// For `OnRename`: where the caption is, for an editor over it.
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// The button is down on row `row`; a drag starts when the mouse moves.
    Pending {
        row: usize,
        start: Point,
    },
    Moving {
        row: usize,
        over: Option<MenuDrop>,
    },
}

pub struct MenuTree {
    pub ctl: ControlBase,
    menu: Option<ComponentId>,
    rows: Vec<MenuRow>,
    selected: Option<usize>,
    hover: Option<usize>,
    top: usize,
    drag: Option<Drag>,
    /// The tree shows a menu bar's menus (a main menu), not the items of
    /// one menu: its first level is drawn bold.
    bar: bool,
    pub row_height: i32,
    pub on_select: Event<MenuItemArgs>,
    pub on_move: Event<MenuMoveArgs>,
    pub on_add: Event<MenuItemArgs>,
    pub on_rename: Event<MenuItemArgs>,
    pub on_delete: Event<MenuItemArgs>,
}

impl std::fmt::Debug for MenuTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MenuTree({} rows)", self.rows.len())
    }
}

impl Default for MenuTree {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(260, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        MenuTree {
            ctl,
            menu: None,
            rows: Vec::new(),
            selected: None,
            hover: None,
            top: 0,
            drag: None,
            bar: false,
            row_height: 24,
            on_select: Event::new(),
            on_move: Event::new(),
            on_add: Event::new(),
            on_rename: Event::new(),
            on_delete: Event::new(),
        }
    }
}

/// The rows of `menu`: its items depth first, each level closed by its
/// "Type here" row.
pub fn menu_rows(app: &App, menu: ComponentId) -> Vec<MenuRow> {
    fn walk(app: &App, parent: ComponentId, depth: usize, out: &mut Vec<MenuRow>) {
        let items = app.menu_items(parent);
        for (index, &id) in items.iter().enumerate() {
            let Some(m) = app.get::<MenuItem>(id) else {
                continue;
            };
            out.push(MenuRow {
                item: Some(id),
                parent,
                index,
                depth,
                caption: m.caption().to_string(),
                shortcut: m.shortcut().to_string(),
                separator: m.is_separator(),
                submenu: m.count() > 0,
                checked: m.checked(),
                picture: app.menu_item_image(id).cloned(),
            });
            if m.count() > 0 {
                walk(app, id, depth + 1, out);
            }
        }
        out.push(MenuRow {
            item: None,
            parent,
            index: items.len(),
            depth,
            caption: String::new(),
            shortcut: String::new(),
            separator: false,
            submenu: false,
            checked: false,
            picture: None,
        });
    }
    let mut out = Vec::new();
    walk(app, menu, 0, &mut out);
    out
}

/// Where `item` (whose row is `from`) goes when dropped at `y` (in rows,
/// fractional) over `rows`; `None` where it cannot go (onto itself or one
/// of its own sub-items).
pub fn drop_target(rows: &[MenuRow], from: usize, at: f32) -> Option<MenuDrop> {
    let dragged = rows.get(from)?;
    let item = dragged.item?;
    let i = (at.max(0.0) as usize).min(rows.len().saturating_sub(1));
    let frac = at - i as f32;
    let r = rows.get(i)?;
    // Inside the dragged item's own subtree: nowhere.
    let inside = |k: usize| {
        k > from
            && rows[k].depth > dragged.depth
            && rows[from + 1..=k].iter().all(|x| x.depth > dragged.depth)
    };
    if i == from || inside(i) {
        return None;
    }
    // Counted after the item leaves its place.
    let fix = |parent: ComponentId, index: usize| {
        if parent == dragged.parent && dragged.index < index {
            index - 1
        } else {
            index
        }
    };
    match r.item {
        // The "Type here" row: the end of its level.
        None => Some(MenuDrop {
            parent: r.parent,
            index: fix(r.parent, r.index),
            row: i,
            depth: r.depth,
            onto: false,
        }),
        Some(target) => {
            if frac < 0.3 {
                Some(MenuDrop {
                    parent: r.parent,
                    index: fix(r.parent, r.index),
                    row: i,
                    depth: r.depth,
                    onto: false,
                })
            } else if frac > 0.7 || r.separator {
                if r.submenu && !r.separator {
                    // After an open submenu's header: its first item.
                    Some(MenuDrop {
                        parent: target,
                        index: 0,
                        row: i,
                        depth: r.depth + 1,
                        onto: false,
                    })
                } else {
                    Some(MenuDrop {
                        parent: r.parent,
                        index: fix(r.parent, r.index + 1),
                        row: i,
                        depth: r.depth,
                        onto: false,
                    })
                }
            } else {
                // Onto it: its last sub-item.
                let n = rows
                    .iter()
                    .filter(|x| x.parent == target && x.item.is_some())
                    .count();
                Some(MenuDrop {
                    parent: target,
                    index: n,
                    row: i,
                    depth: r.depth + 1,
                    onto: true,
                })
            }
        }
    }
    .filter(|d| {
        !(d.parent == item || (d.parent == dragged.parent && d.index == dragged.index && !d.onto))
    })
}

impl MenuTree {
    pub fn rows(&self) -> &[MenuRow] {
        &self.rows
    }

    /// Shows `menu`, selecting `select` (an item, or the first).
    pub fn refresh(&mut self, app: &App, menu: ComponentId, select: Option<ComponentId>) {
        self.menu = Some(menu);
        self.bar = app.get::<ccl::menus::MainMenu>(menu).is_some();
        self.rows = menu_rows(app, menu);
        self.selected = select
            .and_then(|s| self.rows.iter().position(|r| r.item == Some(s)))
            .or(if self.rows.len() > 1 { Some(0) } else { None });
        self.drag = None;
        self.scroll_to_selected();
        self.ctl.invalidate();
    }

    /// The selected item.
    pub fn selected_item(&self) -> Option<ComponentId> {
        self.selected
            .and_then(|i| self.rows.get(i))
            .and_then(|r| r.item)
    }

    /// The row the selection is on (an item or a "Type here" row).
    pub fn selected_row(&self) -> Option<&MenuRow> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    fn visible_rows(&self) -> usize {
        ((self.ctl.height() - 4) / self.row_height).max(1) as usize
    }

    fn scroll_to_selected(&mut self) {
        let Some(s) = self.selected else { return };
        let n = self.visible_rows();
        if s < self.top {
            self.top = s;
        } else if s >= self.top + n {
            self.top = s + 1 - n;
        }
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let i = self.top + (y.max(0) / self.row_height) as usize;
        (y >= 0 && i < self.rows.len()).then_some(i)
    }

    /// The caption's place in row `i` (for an editor over it).
    pub fn caption_rect(&self, i: usize) -> Rect {
        let r = &self.rows[i];
        let y = (i as i32 - self.top as i32) * self.row_height;
        let x = self.text_left(r.depth);
        Rect::new(x - 3, y + 1, self.ctl.width() - 90, y + self.row_height - 1)
    }

    fn text_left(&self, depth: usize) -> i32 {
        8 + depth as i32 * 20 + 26
    }

    fn select(&mut self, app: &mut App, i: usize) {
        let i = i.min(self.rows.len().saturating_sub(1));
        if self.selected == Some(i) {
            return;
        }
        self.selected = Some(i);
        self.scroll_to_selected();
        self.ctl.invalidate();
        let r = self.rows[i].clone();
        let mut a = MenuItemArgs {
            item: r.item,
            parent: r.parent,
            index: r.index,
            rect: Rect::default(),
        };
        ccl::fire!(self.on_select, app, self, &mut a);
    }

    fn fire_move(&mut self, app: &mut App, item: ComponentId, parent: ComponentId, index: usize) {
        let mut a = MenuMoveArgs {
            item,
            parent,
            index,
        };
        ccl::fire!(self.on_move, app, self, &mut a);
    }

    fn fire_add(&mut self, app: &mut App, parent: ComponentId, index: usize) {
        let mut a = MenuItemArgs {
            item: None,
            parent,
            index,
            rect: Rect::default(),
        };
        ccl::fire!(self.on_add, app, self, &mut a);
    }

    /// Asks for the caption of row `i` to be edited in place.
    pub fn begin_rename(&mut self, app: &mut App, i: usize) {
        let Some(r) = self.rows.get(i).cloned() else {
            return;
        };
        match r.item {
            // The "Type here" row makes the item first.
            None => self.fire_add(app, r.parent, r.index),
            Some(_) if r.separator => {}
            Some(item) => {
                let mut a = MenuItemArgs {
                    item: Some(item),
                    parent: r.parent,
                    index: r.index,
                    rect: self.caption_rect(i),
                };
                ccl::fire!(self.on_rename, app, self, &mut a);
            }
        }
    }

    /// Ctrl+Up/Down: one place up or down among its siblings.
    fn shift(&mut self, app: &mut App, delta: i32) {
        let Some(r) = self.selected_row().cloned() else {
            return;
        };
        let Some(item) = r.item else { return };
        let n = app.menu_items(r.parent).len() as i32;
        let j = r.index as i32 + delta;
        if (0..n).contains(&j) {
            self.fire_move(app, item, r.parent, j as usize);
        }
    }

    /// Ctrl+Right: into the item above it (as its last sub-item).
    fn indent(&mut self, app: &mut App) {
        let Some(r) = self.selected_row().cloned() else {
            return;
        };
        let Some(item) = r.item else { return };
        if r.index == 0 {
            return;
        }
        let above = app.menu_items(r.parent)[r.index - 1];
        if app.get::<MenuItem>(above).is_some_and(|m| m.is_separator()) {
            return;
        }
        let n = app.menu_items(above).len();
        self.fire_move(app, item, above, n);
    }

    /// Ctrl+Left: out of its submenu, after the item that held it.
    fn outdent(&mut self, app: &mut App) {
        let Some(r) = self.selected_row().cloned() else {
            return;
        };
        let Some(item) = r.item else { return };
        let Some(holder) = app.get::<MenuItem>(r.parent).map(|_| r.parent) else {
            return;
        };
        let Some(grand) = app.get::<MenuItem>(holder).and_then(|m| m.parent()) else {
            return;
        };
        let at = app.menu_item_index(holder).map_or(0, |i| i + 1);
        self.fire_move(app, item, grand, at);
    }
}

ccl::impl_component!(MenuTree, class = "MenuTree", control = ctl);

impl Component for MenuTree {}

impl Control for MenuTree {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::RETURN
                | VirtualKey::DELETE
                | VirtualKey::INSERT
                | VirtualKey(0x71)
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        let Some(i) = self.row_at(args.y) else { return };
        self.select(app, i);
        if args.button == MouseButton::Left && self.rows[i].item.is_some() {
            self.drag = Some(Drag::Pending {
                row: i,
                start: Point::new(args.x, args.y),
            });
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let hover = self.row_at(args.y);
        if hover != self.hover {
            self.hover = hover;
            self.ctl.invalidate();
        }
        let from = match self.drag {
            Some(Drag::Pending { row, start })
                if (args.x - start.x).abs() + (args.y - start.y).abs() > 4 =>
            {
                row
            }
            Some(Drag::Moving { row, .. }) => row,
            _ => return,
        };
        // Near the top or bottom edge the rows scroll.
        if args.y < 4 && self.top > 0 {
            self.top -= 1;
        } else if args.y > self.ctl.height() - 8 && self.top + self.visible_rows() < self.rows.len()
        {
            self.top += 1;
        }
        let at = self.top as f32 + args.y as f32 / self.row_height as f32;
        let over = drop_target(&self.rows, from, at);
        self.drag = Some(Drag::Moving { row: from, over });
        self.ctl.invalidate();
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(Drag::Moving { row, over: Some(d) }) = self.drag.take()
            && let Some(item) = self.rows.get(row).and_then(|r| r.item)
        {
            self.fire_move(app, item, d.parent, d.index);
        }
        self.drag = None;
        self.ctl.invalidate();
    }

    fn mouse_leave(&mut self, _app: &mut App) {
        self.hover = None;
        self.ctl.invalidate();
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.rows.len().saturating_sub(self.visible_rows());
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.drag = None;
        if let Some(i) = self.selected {
            self.begin_rename(app, i);
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let cur = self.selected.unwrap_or(0);
        let last = self.rows.len().saturating_sub(1);
        match key {
            VirtualKey::UP if ctrl => self.shift(app, -1),
            VirtualKey::DOWN if ctrl => self.shift(app, 1),
            VirtualKey::RIGHT if ctrl => self.indent(app),
            VirtualKey::LEFT if ctrl => self.outdent(app),
            VirtualKey::UP => self.select(app, cur.saturating_sub(1)),
            VirtualKey::DOWN => self.select(app, (cur + 1).min(last)),
            VirtualKey::HOME => self.select(app, 0),
            VirtualKey::END => self.select(app, last),
            VirtualKey::RETURN | VirtualKey(0x71) => self.begin_rename(app, cur),
            VirtualKey::INSERT => {
                if let Some(r) = self.rows.get(cur).cloned() {
                    self.fire_add(app, r.parent, r.index);
                }
            }
            VirtualKey::DELETE => {
                if let Some(r) = self.rows.get(cur).cloned()
                    && r.item.is_some()
                {
                    let mut a = MenuItemArgs {
                        item: r.item,
                        parent: r.parent,
                        index: r.index,
                        rect: Rect::default(),
                    };
                    ccl::fire!(self.on_delete, app, self, &mut a);
                }
            }
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::WINDOW);
        let rh = self.row_height;
        let font = &info.font;
        let bold = font.clone().with_style(FontStyle::Bold);
        let (moving, over) = match self.drag {
            Some(Drag::Moving { row, over }) => (Some(row), over),
            _ => (None, None),
        };
        for (k, r) in self.rows.iter().enumerate().skip(self.top) {
            let y = (k - self.top) as i32 * rh;
            if y > h {
                break;
            }
            let row = Rect::new(0, y, w, y + rh);
            let indent = 8 + r.depth as i32 * 20;
            // Each level's guide line.
            for d in 0..r.depth {
                let x = 8 + d as i32 * 20 + 9;
                c.line(
                    Point::new(x, y),
                    Point::new(x, y + rh),
                    ccl::styles::adapt(Color::Rgb(225, 225, 225)),
                    PenStyle::Solid,
                );
            }
            let selected = self.selected == Some(k);
            if selected {
                c.fill_rect(
                    Rect::new(indent - 2, y + 1, w - 2, y + rh - 1),
                    if self.ctl.focused() {
                        ccl::styles::adapt(Color::Rgb(204, 228, 247))
                    } else {
                        ccl::styles::adapt(Color::Rgb(229, 229, 229))
                    },
                );
                c.frame_rect(
                    Rect::new(indent - 2, y + 1, w - 2, y + rh - 1),
                    ccl::styles::adapt(Color::Rgb(153, 209, 255)),
                );
            } else if self.hover == Some(k) && moving.is_none() {
                c.fill_rect(
                    Rect::new(indent - 2, y + 1, w - 2, y + rh - 1),
                    ccl::styles::adapt(Color::Rgb(229, 243, 255)),
                );
            }
            let text_x = self.text_left(r.depth);
            let dim = ccl::styles::adapt(Color::Rgb(150, 150, 150));
            let fg = if moving == Some(k) {
                dim
            } else {
                Color::WINDOW_TEXT
            };
            match r.item {
                None => {
                    // "Type here": where the next item of the level goes.
                    let caption = if r.depth == 0 && self.bar {
                        "+  Type here (a new menu)"
                    } else {
                        "+  Type here"
                    };
                    c.text_rect(
                        Rect::new(text_x, y, w - 4, y + rh),
                        caption,
                        font,
                        ccl::styles::adapt(Color::Rgb(160, 160, 160)),
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                Some(_) if r.separator => {
                    let my = y + rh / 2;
                    c.line(
                        Point::new(text_x, my),
                        Point::new(w - 12, my),
                        ccl::styles::adapt(Color::Rgb(190, 190, 190)),
                        PenStyle::Solid,
                    );
                }
                Some(_) => {
                    // The picture (or check mark), the caption, the
                    // shortcut, the submenu arrow.
                    if let Some(img) = &r.picture {
                        let side = (rh - 6).max(1);
                        let img = if img.width > side || img.height > side {
                            img.scaled(side, side)
                        } else {
                            img.clone()
                        };
                        c.draw_image(
                            Point::new(
                                indent + 2 + (20 - img.width) / 2,
                                y + (rh - img.height) / 2,
                            ),
                            &img,
                        );
                    } else if r.checked {
                        let (x0, y0) = (indent + 7, y + rh / 2);
                        for d in 0..2 {
                            c.line(
                                Point::new(x0, y0 + d),
                                Point::new(x0 + 3, y0 + 3 + d),
                                fg,
                                PenStyle::Solid,
                            );
                            c.line(
                                Point::new(x0 + 3, y0 + 3 + d),
                                Point::new(x0 + 9, y0 - 3 + d),
                                fg,
                                PenStyle::Solid,
                            );
                        }
                    }
                    let (shown, accel) = ccl::menus::split_accel(&r.caption);
                    let f = if r.depth == 0 && self.bar {
                        &bold
                    } else {
                        font
                    };
                    let sc_w = if r.shortcut.is_empty() {
                        0
                    } else {
                        c.text_width(&r.shortcut, font) + 16
                    };
                    let right = w - 22 - sc_w;
                    let text = fit_text(
                        c,
                        if shown.is_empty() {
                            "(no caption)"
                        } else {
                            &shown
                        },
                        (right - text_x).max(0),
                        f,
                    );
                    c.text_rect(
                        Rect::new(text_x, y, right, y + rh),
                        &text,
                        f,
                        if shown.is_empty() { dim } else { fg },
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    if let Some(at) = accel.filter(|a| *a < text.len() && text.is_char_boundary(*a))
                    {
                        let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
                        let x = text_x + c.text_width(&text[..at], f);
                        let ly = y + (rh + c.text_height(f)) / 2 - 1;
                        c.line(
                            Point::new(x, ly),
                            Point::new(x + c.text_width(&text[at..end], f), ly),
                            fg,
                            PenStyle::Solid,
                        );
                    }
                    if sc_w > 0 {
                        c.text_rect(
                            Rect::new(right, y, w - 22, y + rh),
                            &r.shortcut,
                            font,
                            dim,
                            Alignment::RightJustify,
                            TextLayout::Center,
                        );
                    }
                    if r.submenu {
                        let (ax, ay) = (w - 14, y + rh / 2);
                        for d in 0..4 {
                            c.line(
                                Point::new(ax + d, ay - 3 + d),
                                Point::new(ax + d, ay + 4 - d),
                                fg,
                                PenStyle::Solid,
                            );
                        }
                    }
                }
            }
            // Where the dragged item would land.
            if let Some(d) = over.filter(|d| d.row == k) {
                let accent = ccl::styles::adapt(Color::Rgb(0, 120, 215));
                if d.onto {
                    c.frame_rect(Rect::new(indent - 3, y, w - 1, y + rh), accent);
                    c.frame_rect(Rect::new(indent - 2, y + 1, w - 2, y + rh - 1), accent);
                } else {
                    let below = !(r.item.is_none() || d.index == r.index && d.parent == r.parent);
                    let ly = if below { y + rh - 1 } else { y };
                    let lx = 8 + d.depth as i32 * 20;
                    c.fill_rect(Rect::new(lx, ly - 1, w - 4, ly + 1), accent);
                    c.fill_rect(Rect::new(lx, ly - 3, lx + 2, ly + 3), accent);
                }
            }
            let _ = row;
        }
        c.frame_rect(
            Rect::new(0, 0, w, h),
            ccl::styles::adapt(Color::Rgb(160, 160, 160)),
        );
    }
}

ccl::published! { impl MenuTree { @base ctl; } }

/// A designer change for [`wire`]'s users: the job runs on the surface,
/// then the tree shows the item it returns.
pub type Change = Rc<dyn Fn(&mut App, ChangeJob)>;
/// The work of a [`Change`]: what it does on the surface; the item to show.
pub type ChangeJob = Box<dyn FnOnce(&mut App, &mut DesignSurface) -> Option<ComponentId>>;
/// Shows an item (or none) of a designer's editor: after a change, or as the selection.
pub type ShowItem = Rc<dyn Fn(&mut App, Option<ComponentId>)>;

/// Makes the tree `tid` change its menu through the designer `surface`:
/// moves, new items, deletions, and captions typed in `eid` (an edit
/// beside the tree, hidden until a caption is renamed).  `show(app, item)`
/// refreshes after a change; `selected(app, item)` follows the selection.
/// The change runner, for buttons that do the same.
pub fn wire(
    app: &mut App,
    tid: ComponentId,
    eid: ComponentId,
    surface: ComponentId,
    show: ShowItem,
    selected: ShowItem,
) -> Change {
    // Runs a designer change; then shows `select` (or what it returns).
    let renaming: Rc<Cell<Option<ComponentId>>> = Rc::new(Cell::new(None));
    let change: Change = {
        let show = show.clone();
        Rc::new(move |app: &mut App, job: ChangeJob| {
            let sel = app
                .with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s))
                .flatten();
            show(app, sel);
        })
    };
    // The caption editor over row `rect` of `item`.
    let start_rename = {
        let renaming = renaming.clone();
        Rc::new(move |app: &mut App, item: ComponentId, rect: Rect| {
            let (tx, ty) = app
                .get::<MenuTree>(tid)
                .map_or((0, 0), |t| (t.ctl.left(), t.ctl.top()));
            let caption = app
                .get::<MenuItem>(item)
                .map(|m| m.caption().to_string())
                .unwrap_or_default();
            renaming.set(Some(item));
            if let Some(e) = app.get_mut::<Edit>(eid) {
                e.set_text(caption);
                e.ctl.set_bounds(
                    tx + rect.left + 2,
                    ty + rect.top + 1,
                    rect.width().max(120),
                    rect.height().max(22),
                );
                e.ctl.set_visible(true);
            }
            app.set_focus(eid);
        })
    };
    // Ends the caption editor (`keep`: the text becomes the caption).
    let end_rename = {
        let (renaming, change) = (renaming.clone(), change.clone());
        Rc::new(move |app: &mut App, keep: bool| {
            let Some(item) = renaming.take() else { return };
            let text = app
                .get::<Edit>(eid)
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            if let Some(e) = app.get_mut::<Edit>(eid) {
                e.ctl.set_visible(false);
            }
            if keep
                && app
                    .get::<MenuItem>(item)
                    .is_some_and(|m| m.caption() != text)
            {
                change(
                    app,
                    Box::new(move |app, s| {
                        let _ = s.set_property(app, item, "Caption", &text);
                        Some(item)
                    }),
                );
            }
            app.set_focus(tid);
        })
    };
    {
        let end = end_rename.clone();
        app.get_mut::<Edit>(eid)
            .unwrap()
            .ctl
            .on_key_down
            .set(move |app, sender, args| {
                let keep = match args.key {
                    Some(VirtualKey::RETURN) => true,
                    Some(VirtualKey::ESCAPE) => false,
                    _ => return,
                };
                args.key = None;
                let end = end.clone();
                app.defer_until_back(sender.base().id(), move |app| end(app, keep));
            });
    }
    {
        let end = end_rename.clone();
        app.get_mut::<Edit>(eid)
            .unwrap()
            .ctl
            .on_exit
            .set(move |app, sender, _| {
                let end = end.clone();
                app.defer_until_back(sender.base().id(), move |app| end(app, true));
            });
    }

    let t = app.get_mut::<MenuTree>(tid).unwrap();
    {
        t.on_select.set(move |app, sender, a: &mut MenuItemArgs| {
            let item = a.item;
            let selected = selected.clone();
            app.defer_until_back(sender.base().id(), move |app| selected(app, item));
        });
    }
    {
        let change = change.clone();
        t.on_move.set(move |app, sender, a: &mut MenuMoveArgs| {
            let (item, parent, index) = (a.item, a.parent, a.index);
            let change = change.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                change(
                    app,
                    Box::new(move |app, s| {
                        s.place_menu_item(app, item, parent, index);
                        Some(item)
                    }),
                );
            });
        });
    }
    {
        let (change, start) = (change.clone(), start_rename.clone());
        t.on_add.set(move |app, sender, a: &mut MenuItemArgs| {
            let (parent, index) = (a.parent, a.index);
            let (change, start) = (change.clone(), start.clone());
            app.defer_until_back(sender.base().id(), move |app| {
                change(
                    app,
                    Box::new(move |app, s| Some(s.insert_menu_item(app, parent, index, false))),
                );
                // Straight into naming it.
                let row = app.get::<MenuTree>(tid).and_then(|t| {
                    t.selected_item().and_then(|i| {
                        t.rows()
                            .iter()
                            .position(|r| r.item == Some(i))
                            .map(|k| (i, t.caption_rect(k)))
                    })
                });
                if let Some((item, rect)) = row {
                    start(app, item, rect);
                }
            });
        });
    }
    {
        let start = start_rename.clone();
        t.on_rename.set(move |app, sender, a: &mut MenuItemArgs| {
            let (Some(item), rect) = (a.item, a.rect) else {
                return;
            };
            let start = start.clone();
            app.defer_until_back(sender.base().id(), move |app| start(app, item, rect));
        });
    }
    {
        let change = change.clone();
        t.on_delete.set(move |app, sender, a: &mut MenuItemArgs| {
            let Some(item) = a.item else { return };
            // The next item keeps the selection.
            let (parent, index) = (a.parent, a.index);
            let change = change.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                change(
                    app,
                    Box::new(move |app, s| {
                        s.delete_component(app, item);
                        let items = app.menu_items(parent);
                        items
                            .get(index)
                            .or(items.last())
                            .copied()
                            .or_else(|| app.get::<MenuItem>(parent).map(|_| parent))
                    }),
                );
            });
        });
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(app: &mut App) -> (ComponentId, Vec<ComponentId>, Vec<MenuRow>) {
        let f = app.create_form::<ccl::forms::Form>();
        let src = "object F: Form\n  object M: MainMenu\n    object A: MenuItem\n      Caption = 'A'\n      object A1: MenuItem\n        Caption = 'A1'\n      end\n      object A2: MenuItem\n        Caption = 'A2'\n      end\n    end\n    object B: MenuItem\n      Caption = 'B'\n    end\n  end\nend\n";
        ccl::rfm::load_into(app, f, src).unwrap();
        let m = app.find_component(f.id(), "M").unwrap();
        let ids: Vec<ComponentId> = ["A", "A1", "A2", "B"]
            .iter()
            .map(|n| app.find_component(f.id(), n).unwrap())
            .collect();
        let r = menu_rows(app, m);
        (m, ids, r)
    }

    #[test]
    fn rows_list_the_items_and_each_levels_type_here_row() {
        let mut app = App::headless();
        let (m, ids, r) = rows(&mut app);
        let shape: Vec<(Option<ComponentId>, usize)> =
            r.iter().map(|r| (r.item, r.depth)).collect();
        assert_eq!(
            shape,
            vec![
                (Some(ids[0]), 0),
                (Some(ids[1]), 1),
                (Some(ids[2]), 1),
                (None, 1),
                (Some(ids[3]), 0),
                (None, 0)
            ]
        );
        assert_eq!((r[5].parent, r[5].index), (m, 2));
    }

    #[test]
    fn a_drop_goes_before_after_or_onto_an_item() {
        let mut app = App::headless();
        let (m, ids, r) = rows(&mut app);
        // B (row 4) dragged to the top half of A1 (row 1): first in A.
        let d = drop_target(&r, 4, 1.1).unwrap();
        assert_eq!((d.parent, d.index, d.onto), (ids[0], 0, false));
        // B onto A2's middle: A2's first sub-item.
        let d = drop_target(&r, 4, 2.5).unwrap();
        assert_eq!((d.parent, d.index, d.onto), (ids[2], 0, true));
        // A1 below B: the end of the menu.
        let d = drop_target(&r, 1, 5.2).unwrap();
        assert_eq!((d.parent, d.index), (m, 2));
        // A1 after A2 (its own level): index 1 once A1 has left.
        let d = drop_target(&r, 1, 2.9).unwrap();
        assert_eq!((d.parent, d.index), (ids[0], 1));
        // A into its own sub-item: nowhere; A where it is: nowhere.
        assert!(drop_target(&r, 0, 1.5).is_none());
        assert!(drop_target(&r, 0, 0.5).is_none());
    }

    #[test]
    fn a_mouse_drag_asks_for_the_move_it_shows() {
        let mut app = App::headless();
        let (m, ids, _) = rows(&mut app);
        let host = app.create_form::<ccl::forms::Form>();
        let t = app.create_control::<MenuTree>(Some(host.id()), host.id());
        app.with_taken_as::<MenuTree, _>(t, |app, t| {
            t.ctl.set_bounds(0, 0, 300, 400);
            t.refresh(app, m, None);
        });
        let moved = std::rc::Rc::new(std::cell::RefCell::new(None));
        {
            let moved = moved.clone();
            app.get_mut::<MenuTree>(t)
                .unwrap()
                .on_move
                .set(move |_, _, a: &mut MenuMoveArgs| {
                    *moved.borrow_mut() = Some((a.item, a.parent, a.index))
                });
        }
        let rh = app.get::<MenuTree>(t).unwrap().row_height;
        // B (row 4) dragged onto the middle of A2 (row 2).
        app.with_taken_as::<MenuTree, _>(t, |app, t| {
            t.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 60,
                    y: 4 * rh + 5,
                },
            );
            t.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 60,
                    y: 3 * rh,
                },
            );
            t.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: 60,
                    y: 2 * rh + rh / 2,
                },
            );
            t.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 60,
                    y: 2 * rh + rh / 2,
                },
            );
        });
        assert_eq!(*moved.borrow(), Some((ids[3], ids[2], 0)));
        // A click without a move moves nothing.
        *moved.borrow_mut() = None;
        app.with_taken_as::<MenuTree, _>(t, |app, t| {
            t.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 60,
                    y: 5,
                },
            );
            t.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: 60,
                    y: 5,
                },
            );
        });
        assert!(moved.borrow().is_none());
        // Ctrl+Right puts A2 (selected) into A1.
        app.with_taken_as::<MenuTree, _>(t, |app, t| {
            t.refresh(app, m, Some(ids[2]));
            t.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::RIGHT),
                    shift: ShiftState::of(&[ShiftKey::Ctrl]),
                },
            );
        });
        assert_eq!(*moved.borrow(), Some((ids[2], ids[1], 0)));
    }
}
