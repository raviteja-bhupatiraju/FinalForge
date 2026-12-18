//! The terminal widgetset's own chrome: window frames, the menu bar, popup menus, message boxes, a line prompt,
//! hints.  They are drawn straight into the cell grid; the ones that wait for the user are [`Overlay`]s that
//! run their own small event loop over the screen.

use super::canvas::{FrameStyle, box_glyph, rgb_of};
use super::cell::*;
use super::host::MouseKind;
use super::theme;
use crate::app::App;
use crate::component::ComponentId;
use crate::hintplace::HintAnchor;
use crate::menus::MenuEntry;
use crate::types::*;

/// The colors the chrome uses (the active style's system colors).
#[derive(Clone, Copy)]
pub struct Pal {
    pub face: Rgb,
    pub text: Rgb,
    pub shadow: Rgb,
    pub sel_bg: Rgb,
    pub sel_fg: Rgb,
    pub gray: Rgb,
    pub menu_bg: Rgb,
    pub menu_fg: Rgb,
    pub work: Rgb,
    pub hint_bg: Rgb,
    pub hint_fg: Rgb,
}

impl Pal {
    pub fn get() -> Pal {
        let c = |s: SystemColor| rgb_of(Color::System(s));
        Pal {
            face: c(SystemColor::BtnFace),
            text: c(SystemColor::WindowText),
            shadow: c(SystemColor::BtnShadow),
            sel_bg: c(SystemColor::Highlight),
            sel_fg: c(SystemColor::HighlightText),
            gray: c(SystemColor::GrayText),
            menu_bg: c(SystemColor::Menu),
            menu_fg: c(SystemColor::MenuText),
            work: c(SystemColor::AppWorkSpace),
            hint_bg: c(SystemColor::InfoBk),
            hint_fg: c(SystemColor::InfoText),
        }
    }
}

/// Fills a rectangle of cells with blanks on `bg`.
pub fn fill(g: &mut Grid, col: i32, row: i32, cols: i32, rows: i32, fg: Rgb, bg: Rgb) {
    for r in row..row + rows {
        for c in col..col + cols {
            if g.get(c, r).is_none() {
                continue;
            }
            // Through `put` first, so a wide character that is cut is mended.
            g.put(c, r, ' ', fg, 0);
            if let Some(cell) = g.get_mut(c, r) {
                *cell = Cell {
                    ch: ' ',
                    fg,
                    bg,
                    attrs: 0,
                    width: 1,
                    link: 0,
                    ul: None,
                };
            }
        }
    }
}

/// Writes `text` from `(col, row)` in at most `max` columns; the columns written.
pub fn put_str(g: &mut Grid, col: i32, row: i32, text: &str, fg: Rgb, attrs: u8, max: i32) -> i32 {
    let mut x = 0;
    for ch in text.chars() {
        let w = char_width(ch) as i32;
        if w == 0 {
            continue;
        }
        if x + w > max {
            break;
        }
        g.put(
            col + x,
            row,
            if ch.is_control() { ' ' } else { ch },
            fg,
            attrs,
        );
        x += w;
    }
    x
}

/// A box of cells with a frame.
#[allow(clippy::too_many_arguments)]
pub fn draw_box(
    g: &mut Grid,
    col: i32,
    row: i32,
    cols: i32,
    rows: i32,
    fg: Rgb,
    bg: Rgb,
    style: FrameStyle,
) {
    fill(g, col, row, cols, rows, fg, bg);
    if cols < 2 || rows < 2 {
        return;
    }
    let (l, r, t, b) = (col, col + cols - 1, row, row + rows - 1);
    let (u, d, lf, rt) = (1u8, 2u8, 4u8, 8u8);
    for c in l + 1..r {
        g.put(c, t, box_glyph(lf | rt, style), fg, 0);
        g.put(c, b, box_glyph(lf | rt, style), fg, 0);
    }
    for rr in t + 1..b {
        g.put(l, rr, box_glyph(u | d, style), fg, 0);
        g.put(r, rr, box_glyph(u | d, style), fg, 0);
    }
    g.put(l, t, box_glyph(d | rt, style), fg, 0);
    g.put(r, t, box_glyph(d | lf, style), fg, 0);
    g.put(l, b, box_glyph(u | rt, style), fg, 0);
    g.put(r, b, box_glyph(u | lf, style), fg, 0);
}

/// A window: a frame whose top edge carries the title and the close mark, in the accent while the window is the
/// active one and quiet while it is not.
#[allow(clippy::too_many_arguments)]
pub fn draw_window(
    g: &mut Grid,
    col: i32,
    row: i32,
    w: i32,
    h: i32,
    title: &str,
    active: bool,
    close: bool,
    style: FrameStyle,
) {
    let pal = Pal::get();
    let textual = theme::textual();
    // (Textual: the primary color for the active window, the quiet line of every container for the others.)
    let border = if active {
        pal.sel_bg
    } else if textual {
        theme::tx().border
    } else {
        super::stdskin::outline(pal.face)
    };
    if textual && style != FrameStyle::Ascii && w >= 3 && h >= 3 {
        tall_frame(g, col, row, w, h, border, pal.face);
    } else {
        draw_box(g, col, row, w, h, border, pal.face, style);
    }
    if w < 8 {
        return;
    }
    let fg = if active { pal.text } else { pal.gray };
    let room = w - 4 - if close { 5 } else { 0 };
    put_str(
        g,
        col + 2,
        row,
        &format!(" {title} "),
        fg,
        attr::BOLD,
        room.max(0),
    );
    if close {
        put_str(g, col + w - 5, row, " × ", fg, 0, 3);
    }
}

/// A window in the Textual look: its face edged by thin lines on the outside of its outer cells (`▔` and `▁` along
/// the top and bottom rows, quarter-cell lines down the sides), so it ends crisply on what is under it.
fn tall_frame(g: &mut Grid, col: i32, row: i32, w: i32, h: i32, edge: Rgb, face: Rgb) {
    let (l, r, t, b) = (col, col + w - 1, row, row + h - 1);
    // What is under the window's sides, before the face covers it.
    let under: Vec<(Rgb, Rgb)> = (t..=b)
        .map(|rr| {
            (
                g.get(l, rr).map_or(face, |c| c.bg),
                g.get(r, rr).map_or(face, |c| c.bg),
            )
        })
        .collect();
    fill(g, col, row, w, h, edge, face);
    let mut set = |c: i32, rr: i32, ch: char, fg: Rgb, bg: Rgb| {
        if let Some(cell) = g.get_mut(c, rr) {
            *cell = Cell {
                ch,
                fg,
                bg,
                attrs: 0,
                width: 1,
                link: 0,
                ul: None,
            };
        }
    };
    for c in l + 1..r {
        set(c, t, '▔', edge, face);
        set(c, b, '▁', edge, face);
    }
    for (i, rr) in (t..=b).enumerate() {
        set(l, rr, '▊', under[i].0, edge);
        set(r, rr, '▎', edge, under[i].1);
    }
}

/// The face of a dialog button: the accent for the one that is chosen.  (The brackets are in the face's own color, so
/// they show only where colors do not.)
fn dialog_button(g: &mut Grid, x: i32, y: i32, w: i32, caption: &str, chosen: bool) {
    let pal = Pal::get();
    if theme::textual() {
        // A solid block, the chosen one in the primary color; the caption bold and centered.
        let tx = theme::tx();
        let (fg, bg) = if chosen {
            (tx.on_primary, tx.primary)
        } else {
            (tx.fg, tx.panel)
        };
        fill(g, x, y, w, 1, fg, bg);
        let cw = text_width(caption) as i32;
        put_str(g, x + (w - cw) / 2, y, caption, fg, attr::BOLD, w - 2);
        return;
    }
    let lifted = if pal.face.lum() > 128 {
        pal.face.mix(Rgb(0, 0, 0), 0.08)
    } else {
        pal.face.mix(Rgb(255, 255, 255), 0.10)
    };
    let (fg, bg) = if chosen {
        (pal.sel_fg, pal.sel_bg)
    } else {
        (pal.text, lifted)
    };
    fill(g, x, y, w, 1, fg, bg);
    g.put(x, y, '[', bg, 0);
    g.put(x + w - 1, y, ']', bg, 0);
    put_str(
        g,
        x + 2,
        y,
        caption,
        fg,
        if chosen { attr::BOLD } else { 0 },
        w - 4,
    );
}

/// The shadow of a window at `(col, row)`: two columns to the right, one row below.
pub fn shadow(g: &mut Grid, col: i32, row: i32, cols: i32, rows: i32) {
    // (The Textual look is flat: surfaces are told apart by their color.)
    if theme::textual() {
        return;
    }
    // (On a light surface a shadow that dark would be a black slab.)
    let light = g
        .get(col + cols, row + 1)
        .or_else(|| g.get(col + 2, row + rows))
        .is_some_and(|c| c.bg.lum() > 140);
    let f = if light { 0.72 } else { 0.45 };
    g.dim_rect(col + cols, row + 1, 2, rows, f);
    g.dim_rect(col + 2, row + rows, cols - 2, 1, f);
}

/// A hint: a small framed box with a shadow, for `anchor` (in cells): the rows below its owner, else above it, never over it.
pub fn draw_hint_for(g: &mut Grid, text: &str, anchor: &HintAnchor) {
    let pal = Pal::get();
    let lines: Vec<&str> = text.lines().take(6).collect();
    let w = lines.iter().map(|l| text_width(l)).max().unwrap_or(0) as i32 + 4;
    let h = lines.len() as i32 + 2;
    // The shadow takes two more columns on the right.
    let area = Rect::new(0, 0, g.cols as i32 - 2, g.rows as i32);
    let at = crate::hintplace::place(anchor, Size::new(w, h), area, 0, 1);
    let (c, r) = (at.left, at.top);
    shadow(g, c, r, w, h);
    if theme::textual() {
        // A flat panel with a cell of padding around the text.
        fill(g, c, r, w, h, pal.hint_fg, theme::tx().panel);
    } else {
        draw_box(g, c, r, w, h, pal.shadow, pal.hint_bg, FrameStyle::Light);
    }
    for (i, l) in lines.iter().enumerate() {
        put_str(g, c + 2, r + 1 + i as i32, l, pal.hint_fg, 0, w - 4);
    }
}

/// What waits for the user over the screen.
pub trait Overlay {
    /// Draws over a copy of the screen.
    fn paint(&mut self, g: &mut Grid);
    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>);
    fn mouse(&mut self, kind: MouseKind, col: i32, row: i32);
    fn finished(&self) -> bool;
    /// The screen was resized while the overlay waits.
    fn set_screen(&mut self, _size: (i32, i32)) {}
}

fn is_ctrl_or_alt(shift: ShiftState) -> bool {
    shift.contains(ShiftKey::Ctrl) || shift.contains(ShiftKey::Alt)
}

// ----- menus -----

/// An item of a menu being shown.
#[derive(Clone, Debug)]
pub struct MItem {
    pub id: ComponentId,
    pub label: String,
    pub accel: Option<char>,
    pub shortcut: String,
    pub enabled: bool,
    pub checked: bool,
    /// The one-cell symbol of the item's icon (drawn where a check mark would be).
    pub icon: Option<char>,
    pub separator: bool,
    pub children: Vec<MItem>,
}

/// The accelerator letter of a menu item (`&Open` is `o`), lower case.
pub fn accel_of(app: &App, id: ComponentId) -> Option<char> {
    let raw = app.get::<crate::menus::MenuItem>(id)?.caption().to_string();
    let (plain, at) = crate::menus::split_accel(&raw);
    at.and_then(|a| plain[a..].chars().next())
        .map(|c| c.to_ascii_lowercase())
}

/// The items at `depth` of the flat `entries`, with their sub-menus.
pub fn parse_items(app: &App, e: &[MenuEntry], i: &mut usize, depth: usize) -> Vec<MItem> {
    let mut v = Vec::new();
    while *i < e.len() && e[*i].depth >= depth {
        let en = &e[*i];
        *i += 1;
        // A caption may carry its own shortcut after a tab (`Cut\tCtrl+X`): the shortcut column's.
        let (label, tabbed) = en.caption.split_once('\t').unwrap_or((&en.caption, ""));
        let mut it = MItem {
            id: en.id,
            label: label.to_string(),
            accel: accel_of(app, en.id),
            shortcut: super::keyfall::shown(if en.shortcut.is_empty() {
                tabbed
            } else {
                &en.shortcut
            }),
            enabled: en.enabled,
            checked: en.checked,
            icon: app.menu_item_cell_glyph(en.id),
            separator: en.separator,
            children: Vec::new(),
        };
        if *i < e.len() && e[*i].depth > depth {
            it.children = parse_items(app, e, i, depth + 1);
        }
        v.push(it);
    }
    v
}

struct Level {
    items: Vec<MItem>,
    col: i32,
    row: i32,
    w: i32,
    h: i32,
    /// The item chosen by the keyboard (or by a press).
    sel: Option<usize>,
    /// The item under the pointer: its own, lighter state.
    hover: Option<usize>,
}

/// A popup menu, or the menu under an item of the menu bar.
pub struct MenuOverlay {
    levels: Vec<Level>,
    screen: (i32, i32),
    chosen: Option<ComponentId>,
    done: bool,
    /// Moving between the menus of the menu bar: the step (+1, -1).
    pub switch: Option<i32>,
    bar: bool,
    moved: bool,
    last: Option<(i32, i32)>,
    style: FrameStyle,
}

impl MenuOverlay {
    pub fn new(
        items: Vec<MItem>,
        col: i32,
        row: i32,
        screen: (i32, i32),
        bar: bool,
        keyboard: bool,
        style: FrameStyle,
    ) -> MenuOverlay {
        let mut m = MenuOverlay {
            levels: Vec::new(),
            screen,
            chosen: None,
            done: false,
            switch: None,
            bar,
            moved: false,
            last: None,
            style,
        };
        m.open_level(items, col, row, keyboard);
        m
    }
    pub fn chosen(&self) -> Option<ComponentId> {
        self.chosen
    }

    fn open_level(&mut self, items: Vec<MItem>, col: i32, row: i32, select_first: bool) {
        let lw = items
            .iter()
            .map(|i| text_width(&i.label) as i32)
            .max()
            .unwrap_or(0);
        let sw = items
            .iter()
            .map(|i| text_width(&i.shortcut) as i32)
            .max()
            .unwrap_or(0);
        let w = 2 + 3 + lw + if sw > 0 { 2 + sw } else { 0 } + 2;
        let h = items.len() as i32 + 2;
        let col = col.min(self.screen.0 - w).max(0);
        let row = if row + h > self.screen.1 {
            (self.screen.1 - h).max(0)
        } else {
            row
        };
        let sel = if select_first {
            items.iter().position(|i| !i.separator && i.enabled)
        } else {
            None
        };
        self.levels.push(Level {
            items,
            col,
            row,
            w,
            h,
            sel,
            hover: None,
        });
    }

    fn at(&self, col: i32, row: i32) -> Option<(usize, usize)> {
        for (li, l) in self.levels.iter().enumerate().rev() {
            if col >= l.col && col < l.col + l.w && row >= l.row && row < l.row + l.h {
                let idx = row - l.row - 1;
                if col > l.col
                    && col < l.col + l.w - 1
                    && idx >= 0
                    && (idx as usize) < l.items.len()
                {
                    return Some((li, idx as usize));
                }
                return Some((li, usize::MAX));
            }
        }
        None
    }

    fn open_child(&mut self, li: usize, idx: usize, keyboard: bool) {
        self.levels.truncate(li + 1);
        let l = &self.levels[li];
        let item = &l.items[idx];
        if !item.children.is_empty() && item.enabled {
            let (c, r) = (l.col + l.w - 1, l.row + 1 + idx as i32);
            let kids = item.children.clone();
            self.open_level(kids, c, r, keyboard);
        }
    }

    fn activate(&mut self, li: usize, idx: usize, keyboard: bool) {
        let item = self.levels[li].items[idx].clone();
        if item.separator || !item.enabled {
            return;
        }
        if !item.children.is_empty() {
            self.open_child(li, idx, keyboard);
        } else {
            self.chosen = Some(item.id);
            self.done = true;
        }
    }

    /// A key after the pointer: continues from the hovered item.
    fn adopt_hover(&mut self) {
        if let Some(l) = self.levels.last_mut()
            && let Some(h) = l.hover.take()
        {
            l.sel = Some(h);
        }
    }

    fn step(&mut self, delta: i32) {
        self.adopt_hover();
        let Some(l) = self.levels.last_mut() else {
            return;
        };
        let n = l.items.len() as i32;
        if n == 0 {
            return;
        }
        let mut i = l.sel.map_or(if delta > 0 { -1 } else { n }, |s| s as i32);
        for _ in 0..n {
            i = (i + delta).rem_euclid(n);
            let it = &l.items[i as usize];
            if !it.separator && it.enabled {
                l.sel = Some(i as usize);
                return;
            }
        }
    }
}

impl Overlay for MenuOverlay {
    fn set_screen(&mut self, size: (i32, i32)) {
        self.screen = size;
    }
    fn paint(&mut self, g: &mut Grid) {
        let pal = Pal::get();
        let textual = theme::textual();
        let tx = theme::tx();
        for l in &self.levels {
            shadow(g, l.col, l.row, l.w, l.h);
            if textual {
                // A flat panel: the frame's cells are its padding.
                fill(g, l.col, l.row, l.w, l.h, pal.menu_fg, pal.menu_bg);
            } else {
                draw_box(
                    g,
                    l.col,
                    l.row,
                    l.w,
                    l.h,
                    pal.shadow,
                    pal.menu_bg,
                    self.style,
                );
            }
            for (i, it) in l.items.iter().enumerate() {
                let r = l.row + 1 + i as i32;
                let selected = l.sel == Some(i);
                if it.separator {
                    if textual {
                        for c in l.col + 1..l.col + l.w - 1 {
                            g.put(c, r, box_glyph(12, self.style), tx.border, 0);
                        }
                        continue;
                    }
                    for c in l.col + 1..l.col + l.w - 1 {
                        g.put(c, r, box_glyph(12, self.style), pal.shadow, 0);
                    }
                    g.put(l.col, r, box_glyph(1 | 2 | 8, self.style), pal.shadow, 0);
                    g.put(
                        l.col + l.w - 1,
                        r,
                        box_glyph(1 | 2 | 4, self.style),
                        pal.shadow,
                        0,
                    );
                    continue;
                }
                let hovered = l.hover == Some(i) && !selected && it.enabled;
                let lifted = if textual {
                    tx.lift(pal.menu_bg, 0.08)
                } else {
                    pal.menu_bg.mix(pal.sel_bg, 0.30)
                };
                let (fg, bg) = if selected {
                    (pal.sel_fg, pal.sel_bg)
                } else if hovered {
                    (pal.menu_fg, lifted)
                } else if it.enabled {
                    (pal.menu_fg, pal.menu_bg)
                } else {
                    (pal.gray, pal.menu_bg)
                };
                let bold = if textual && selected { attr::BOLD } else { 0 };
                fill(g, l.col + 1, r, l.w - 2, 1, fg, bg);
                if it.checked {
                    let mark = if textual && !selected { tx.success } else { fg };
                    g.put(
                        l.col + 2,
                        r,
                        if self.style == FrameStyle::Ascii {
                            'x'
                        } else {
                            '✓'
                        },
                        mark,
                        attr::BOLD,
                    );
                } else if let Some(icon) = it.icon {
                    g.put(l.col + 2, r, icon, fg, 0);
                }
                put_str(g, l.col + 4, r, &it.label, fg, bold, l.w - 6);
                if let Some(a) = it.accel
                    && let Some(p) = it.label.chars().position(|c| c.to_ascii_lowercase() == a)
                {
                    let x = l.col
                        + 4
                        + text_width(&it.label.chars().take(p).collect::<String>()) as i32;
                    g.put(
                        x,
                        r,
                        it.label.chars().nth(p).unwrap_or(' '),
                        fg,
                        attr::UNDERLINE | bold,
                    );
                }
                if !it.children.is_empty() {
                    g.put(
                        l.col + l.w - 2,
                        r,
                        '▸',
                        if textual && !selected { pal.gray } else { fg },
                        0,
                    );
                } else if !it.shortcut.is_empty() {
                    let sw = text_width(&it.shortcut) as i32;
                    put_str(
                        g,
                        l.col + l.w - 2 - sw,
                        r,
                        &it.shortcut,
                        if selected { fg } else { pal.gray },
                        0,
                        sw,
                    );
                }
            }
        }
    }

    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>) {
        if matches!(
            key,
            VirtualKey::RETURN | VirtualKey::SPACE | VirtualKey::RIGHT
        ) {
            self.adopt_hover();
        }
        let li = self.levels.len() - 1;
        match key {
            VirtualKey::ESCAPE => {
                if self.levels.len() > 1 {
                    self.levels.pop();
                } else {
                    self.done = true;
                }
            }
            VirtualKey::DOWN => self.step(1),
            VirtualKey::UP => self.step(-1),
            VirtualKey::HOME => {
                self.levels[li].sel = None;
                self.levels[li].hover = None;
                self.step(1);
            }
            VirtualKey::END => {
                self.levels[li].sel = None;
                self.levels[li].hover = None;
                self.step(-1);
            }
            VirtualKey::RIGHT => match self.levels[li].sel {
                Some(i) if !self.levels[li].items[i].children.is_empty() => {
                    self.open_child(li, i, true)
                }
                _ if self.bar => {
                    self.switch = Some(1);
                    self.done = true;
                }
                _ => {}
            },
            VirtualKey::LEFT => {
                if self.levels.len() > 1 {
                    self.levels.pop();
                } else if self.bar {
                    self.switch = Some(-1);
                    self.done = true;
                }
            }
            VirtualKey::RETURN | VirtualKey::SPACE => {
                if let Some(i) = self.levels[li].sel {
                    self.activate(li, i, true);
                }
            }
            _ => {
                if let Some(c) = ch
                    .filter(|_| !is_ctrl_or_alt(shift))
                    .map(|c| c.to_ascii_lowercase())
                    && let Some(i) = self.levels[li]
                        .items
                        .iter()
                        .position(|it| it.accel == Some(c) && !it.separator)
                {
                    self.levels[li].sel = Some(i);
                    self.activate(li, i, true);
                }
            }
        }
    }

    fn mouse(&mut self, kind: MouseKind, col: i32, row: i32) {
        let hit = self.at(col, row);
        match kind {
            MouseKind::Move | MouseKind::Drag(_) => {
                if self.last.is_some_and(|p| p != (col, row)) {
                    self.moved = true;
                }
                self.last = Some((col, row));
                if let Some((li, idx)) = hit
                    && idx != usize::MAX
                {
                    self.levels.truncate(li + 1);
                    let it = &self.levels[li].items[idx];
                    if !it.separator {
                        let was = self.levels[li].hover;
                        self.levels[li].hover = Some(idx);
                        self.levels[li].sel = None;
                        if was != Some(idx) && !self.levels[li].items[idx].children.is_empty() {
                            self.open_child(li, idx, false);
                        }
                    }
                }
            }
            MouseKind::Down(_) => match hit {
                Some((li, idx)) if idx != usize::MAX => {
                    self.levels[li].sel = Some(idx);
                    self.levels[li].hover = None;
                    self.activate(li, idx, false);
                }
                Some(_) => {}
                None => self.done = true,
            },
            MouseKind::Up(_) => {
                if let Some((li, idx)) = hit
                    && idx != usize::MAX
                    && self.moved
                {
                    self.activate(li, idx, false);
                }
            }
            MouseKind::Wheel { .. } => {}
        }
        if self.last.is_none() {
            self.last = Some((col, row));
        }
    }

    fn finished(&self) -> bool {
        self.done
    }
}

// ----- message box -----

/// The caption of a message box button.
pub fn button_caption(b: MsgDlgBtn) -> &'static str {
    match b {
        MsgDlgBtn::Yes => "Yes",
        MsgDlgBtn::No => "No",
        MsgDlgBtn::Ok => "OK",
        MsgDlgBtn::Cancel => "Cancel",
        MsgDlgBtn::Abort => "Abort",
        MsgDlgBtn::Retry => "Retry",
        MsgDlgBtn::Ignore => "Ignore",
        MsgDlgBtn::All => "All",
        MsgDlgBtn::NoToAll => "No to all",
        MsgDlgBtn::YesToAll => "Yes to all",
        MsgDlgBtn::Close => "Close",
    }
}

/// Word wraps `text` to `width` columns.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let w = text_width(word);
            if !line.is_empty() && text_width(&line) + 1 + w > width {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
            while text_width(&line) > width {
                let mut cut = String::new();
                let mut rest = String::new();
                for ch in line.chars() {
                    if rest.is_empty() && text_width(&cut) + char_width(ch) <= width {
                        cut.push(ch);
                    } else {
                        rest.push(ch);
                    }
                }
                out.push(cut);
                line = rest;
            }
        }
        out.push(line);
    }
    out
}

/// `MessageDlg` / `ShowMessage`.
pub struct MessageBox {
    caption: String,
    lines: Vec<String>,
    kind: MsgDlgType,
    buttons: Vec<MsgDlgBtn>,
    sel: usize,
    result: Option<MsgDlgBtn>,
    screen: (i32, i32),
    style: FrameStyle,
    /// The rectangles of the buttons from the last paint.
    rects: Vec<(i32, i32, i32)>,
}

impl MessageBox {
    pub fn new(
        caption: &str,
        message: &str,
        kind: MsgDlgType,
        buttons: Vec<MsgDlgBtn>,
        default: Option<MsgDlgBtn>,
        screen: (i32, i32),
        style: FrameStyle,
    ) -> MessageBox {
        let width = (screen.0 - 14).clamp(16, 60) as usize;
        let sel = default
            .and_then(|d| buttons.iter().position(|b| *b == d))
            .unwrap_or(0);
        MessageBox {
            caption: caption.to_string(),
            lines: wrap(message, width),
            kind,
            buttons,
            sel,
            result: None,
            screen,
            style,
            rects: Vec::new(),
        }
    }
    pub fn result(&self) -> Option<MsgDlgBtn> {
        self.result
    }
    fn dims(&self) -> (i32, i32, i32, i32) {
        let btn_w: i32 = self
            .buttons
            .iter()
            .map(|b| text_width(button_caption(*b)) as i32 + 4)
            .sum::<i32>()
            + (self.buttons.len() as i32 - 1).max(0) * 2;
        let text_w = self.lines.iter().map(|l| text_width(l)).max().unwrap_or(0) as i32 + 8;
        let w = text_w
            .max(btn_w + 6)
            .max(text_width(&self.caption) as i32 + 8)
            .min(self.screen.0);
        let h = (self.lines.len() as i32 + 6).min(self.screen.1);
        ((self.screen.0 - w) / 2, (self.screen.1 - h) / 2, w, h)
    }
    fn escape_button(&self) -> Option<MsgDlgBtn> {
        Self::escape_of(&self.buttons)
    }
    /// The button that means "dismissed" in a set of buttons (what Escape answers).
    pub fn escape_of(buttons: &[MsgDlgBtn]) -> Option<MsgDlgBtn> {
        [
            MsgDlgBtn::Cancel,
            MsgDlgBtn::No,
            MsgDlgBtn::Close,
            MsgDlgBtn::Ok,
            MsgDlgBtn::Abort,
            MsgDlgBtn::Ignore,
        ]
        .into_iter()
        .find(|b| buttons.contains(b))
    }
}

impl Overlay for MessageBox {
    fn set_screen(&mut self, size: (i32, i32)) {
        self.screen = size;
    }
    fn paint(&mut self, g: &mut Grid) {
        let pal = Pal::get();
        let (col, row, w, h) = self.dims();
        shadow(g, col, row, w, h);
        draw_window(g, col, row, w, h, &self.caption, true, false, self.style);
        let (icon, tone) = match self.kind {
            MsgDlgType::Warning => ('!', Rgb(200, 150, 0)),
            MsgDlgType::Error => ('x', Rgb(200, 30, 30)),
            MsgDlgType::Information => ('i', Rgb(30, 100, 200)),
            MsgDlgType::Confirmation => ('?', Rgb(30, 100, 200)),
            MsgDlgType::Custom => (' ', pal.text),
        };
        if theme::textual() && icon != ' ' {
            // A chip in the color of the kind of message.
            let tx = theme::tx();
            let chip = match self.kind {
                MsgDlgType::Warning => tx.warning,
                MsgDlgType::Error => tx.error,
                _ => tx.primary,
            };
            let ink = if chip.lum() > 150 {
                Rgb(18, 18, 18)
            } else {
                Rgb(255, 255, 255)
            };
            fill(g, col + 2, row + 2, 3, 1, ink, chip);
            g.put(col + 3, row + 2, icon, ink, attr::BOLD);
        } else {
            g.put(
                col + 2,
                row + 2,
                if icon == ' ' { ' ' } else { '(' },
                tone,
                attr::BOLD,
            );
            g.put(col + 3, row + 2, icon, tone, attr::BOLD);
            g.put(
                col + 4,
                row + 2,
                if icon == ' ' { ' ' } else { ')' },
                tone,
                attr::BOLD,
            );
        }
        for (i, l) in self.lines.iter().enumerate() {
            put_str(g, col + 6, row + 2 + i as i32, l, pal.text, 0, w - 8);
        }
        let btn_w: i32 = self
            .buttons
            .iter()
            .map(|b| text_width(button_caption(*b)) as i32 + 4)
            .sum::<i32>()
            + (self.buttons.len() as i32 - 1).max(0) * 2;
        let mut x = col + (w - btn_w) / 2;
        let y = row + h - 2;
        self.rects.clear();
        for (i, b) in self.buttons.iter().enumerate() {
            let cap = button_caption(*b);
            let bw = text_width(cap) as i32 + 4;
            dialog_button(g, x, y, bw, cap, i == self.sel);
            self.rects.push((x, y, bw));
            x += bw + 2;
        }
    }

    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>) {
        let n = self.buttons.len();
        match key {
            VirtualKey::RETURN | VirtualKey::SPACE => {
                self.result = self.buttons.get(self.sel).copied()
            }
            VirtualKey::ESCAPE => self.result = self.escape_button(),
            VirtualKey::LEFT | VirtualKey::UP => self.sel = (self.sel + n - 1) % n.max(1),
            VirtualKey::RIGHT | VirtualKey::DOWN => self.sel = (self.sel + 1) % n.max(1),
            VirtualKey::TAB => {
                self.sel = if shift.contains(ShiftKey::Shift) {
                    (self.sel + n - 1) % n.max(1)
                } else {
                    (self.sel + 1) % n.max(1)
                };
            }
            _ => {
                // The first letter of a caption chooses it.
                if let Some(c) = ch
                    .filter(|_| !is_ctrl_or_alt(shift))
                    .map(|c| c.to_ascii_lowercase())
                    && let Some(b) = self
                        .buttons
                        .iter()
                        .find(|b| button_caption(**b).to_ascii_lowercase().starts_with(c))
                {
                    self.result = Some(*b);
                }
            }
        }
    }

    fn mouse(&mut self, kind: MouseKind, col: i32, row: i32) {
        let hit = self
            .rects
            .iter()
            .position(|(x, y, w)| row == *y && col >= *x && col < *x + *w);
        match kind {
            MouseKind::Move | MouseKind::Drag(_) => {
                if let Some(i) = hit {
                    self.sel = i;
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                if let Some(i) = hit {
                    self.sel = i;
                    self.result = self.buttons.get(i).copied();
                }
            }
            _ => {}
        }
    }

    fn finished(&self) -> bool {
        self.result.is_some()
    }
}

// ----- a line of text -----

/// Asks for one line of text (a file name, a color): what the file dialogs are.
pub struct Prompt {
    title: String,
    label: String,
    text: Vec<char>,
    pos: usize,
    done: bool,
    accepted: bool,
    screen: (i32, i32),
    style: FrameStyle,
}

impl Prompt {
    pub fn new(
        title: &str,
        label: &str,
        initial: &str,
        screen: (i32, i32),
        style: FrameStyle,
    ) -> Prompt {
        let text: Vec<char> = initial.chars().collect();
        Prompt {
            title: title.to_string(),
            label: label.to_string(),
            pos: text.len(),
            text,
            done: false,
            accepted: false,
            screen,
            style,
        }
    }
    /// What was typed, when it was accepted with Enter.
    pub fn result(&self) -> Option<String> {
        self.accepted.then(|| self.text.iter().collect())
    }
    fn dims(&self) -> (i32, i32, i32, i32) {
        let w = (self.screen.0 - 8).clamp(24, 70);
        ((self.screen.0 - w) / 2, (self.screen.1 - 7) / 2, w, 7)
    }
}

impl Overlay for Prompt {
    fn set_screen(&mut self, size: (i32, i32)) {
        self.screen = size;
    }
    fn paint(&mut self, g: &mut Grid) {
        let pal = Pal::get();
        let (col, row, w, h) = self.dims();
        shadow(g, col, row, w, h);
        draw_window(g, col, row, w, h, &self.title, true, false, self.style);
        put_str(g, col + 2, row + 2, &self.label, pal.text, 0, w - 4);
        if theme::textual() {
            // A field with the thin edges of one that has the focus (in the primary color), on the surface.
            let tx = theme::tx();
            fill(g, col + 2, row + 3, w - 4, 1, tx.fg, tx.surface);
            if let Some(c) = g.get_mut(col + 2, row + 3) {
                *c = Cell {
                    ch: '▊',
                    fg: pal.face,
                    bg: tx.primary,
                    attrs: 0,
                    width: 1,
                    link: 0,
                    ul: None,
                };
            }
            if let Some(c) = g.get_mut(col + w - 3, row + 3) {
                *c = Cell {
                    ch: '▎',
                    fg: tx.primary,
                    bg: pal.face,
                    attrs: 0,
                    width: 1,
                    link: 0,
                    ul: None,
                };
            }
        } else {
            // The field is a surface below the window's, with the accent bar of a field that has the focus.
            let field = pal
                .face
                .mix(Rgb(0, 0, 0), if pal.face.lum() > 128 { 0.07 } else { 0.35 });
            fill(g, col + 2, row + 3, w - 4, 1, pal.text, field);
            g.put(col + 2, row + 3, '▎', pal.sel_bg, 0);
        }
        let room = (w - 6) as usize;
        let start = self.pos.saturating_sub(room);
        let shown: String = self.text.iter().skip(start).take(room).collect();
        put_str(g, col + 3, row + 3, &shown, pal.text, 0, w - 6);
        if theme::textual() {
            // Key hints as the footer shows them.
            let tx = theme::tx();
            let mut x = col + 2;
            for (k, what) in [("Enter", "OK"), ("Esc", "Cancel")] {
                x += put_str(g, x, row + 5, k, tx.accent, attr::BOLD, col + w - 2 - x) + 1;
                x += put_str(g, x, row + 5, what, tx.muted, 0, col + w - 2 - x) + 3;
            }
        } else {
            put_str(
                g,
                col + 2,
                row + 5,
                "Enter: OK    Esc: Cancel",
                pal.gray,
                0,
                w - 4,
            );
        }
        // The cursor is a reversed cell.
        let cx = col + 3 + (self.pos - start) as i32;
        if let Some(c) = g.get_mut(cx, row + 3) {
            std::mem::swap(&mut c.fg, &mut c.bg);
        }
    }

    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>) {
        match key {
            VirtualKey::RETURN => {
                self.accepted = true;
                self.done = true;
            }
            VirtualKey::ESCAPE => self.done = true,
            VirtualKey::LEFT => self.pos = self.pos.saturating_sub(1),
            VirtualKey::RIGHT => self.pos = (self.pos + 1).min(self.text.len()),
            VirtualKey::HOME => self.pos = 0,
            VirtualKey::END => self.pos = self.text.len(),
            VirtualKey::BACK => {
                if self.pos > 0 {
                    self.text.remove(self.pos - 1);
                    self.pos -= 1;
                }
            }
            VirtualKey::DELETE => {
                if self.pos < self.text.len() {
                    self.text.remove(self.pos);
                }
            }
            _ => {
                if let Some(c) = ch.filter(|c| !c.is_control() && !is_ctrl_or_alt(shift)) {
                    self.text.insert(self.pos, c);
                    self.pos += 1;
                }
            }
        }
    }

    fn mouse(&mut self, _kind: MouseKind, _col: i32, _row: i32) {}

    fn finished(&self) -> bool {
        self.done
    }
}
