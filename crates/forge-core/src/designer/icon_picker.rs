//! The Icon Picker: the bundled icons (`ccl::icons`, the Lucide set) in a
//! searchable grid, for an `IconName` property or an image list item.
//! The search matches names and keywords (`delete` finds `trash-2`), the
//! arrows, Home, End and the page keys move through the grid, Enter
//! takes the icon; a preview shows it at every common size on light and
//! dark, with the color picked; the icons used last come first.

use std::cell::RefCell;

use ccl::app::App;
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::event::Event;
use ccl::graphics::Canvas;
use ccl::icons::{self, Icon, IconData};
use ccl::messages::*;
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, Label};
use ccl::types::*;

use super::editors2::ui;

// ---------------------------------------------------------------------------
// Recently used
// ---------------------------------------------------------------------------

/// How many recent icons are kept.
pub const MAX_RECENT: usize = 16;

thread_local! {
    static RECENT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The icons picked last, newest first (names).
pub fn recent() -> Vec<String> {
    RECENT.with(|r| r.borrow().clone())
}

/// Sets the recent icons (from the settings file).
pub fn set_recent(names: Vec<String>) {
    RECENT.with(|r| {
        let mut r = r.borrow_mut();
        *r = names.into_iter().filter(|n| !n.trim().is_empty()).collect();
        r.truncate(MAX_RECENT);
    });
}

/// Puts `name` first among the recent icons.
pub fn note_used(name: &str) {
    RECENT.with(|r| {
        let mut r = r.borrow_mut();
        r.retain(|n| n != name);
        r.insert(0, name.to_string());
        r.truncate(MAX_RECENT);
    });
}

// ---------------------------------------------------------------------------
// The grid
// ---------------------------------------------------------------------------

/// A grid of icons: one is selected (click, the arrows, Home, End, the
/// page keys), Enter or a double click activates it.
#[derive(Debug)]
pub struct IconGrid {
    pub ctl: ControlBase,
    items: Vec<&'static IconData>,
    selected: Option<usize>,
    hot: Option<usize>,
    /// The first row shown.
    top: usize,
    /// A cell's side, and the icons' size in it.
    pub cell: i32,
    pub icon_size: i32,
    /// The color the icons are drawn in (`clDefault`: the text color).
    pub color: Color,
    /// One row only, no scroll bar (the recent icons).
    pub single_row: bool,
    thumb_grab: Option<i32>,
    /// `OnSelect`: the selection moved.
    pub on_select: Event<()>,
    /// `OnActivate`: Enter or a double click.
    pub on_activate: Event<()>,
}

impl Default for IconGrid {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 300);
        ctl.tab_stop = true;
        IconGrid {
            ctl,
            items: Vec::new(),
            selected: None,
            hot: None,
            top: 0,
            cell: 44,
            icon_size: 24,
            color: Color::DEFAULT,
            single_row: false,
            thumb_grab: None,
            on_select: Event::new(),
            on_activate: Event::new(),
        }
    }
}

/// The scroll bar's width.
const BAR: i32 = 12;

impl IconGrid {
    pub fn items(&self) -> &[&'static IconData] {
        &self.items
    }
    /// Replaces the icons, keeping the selected one if it is among them.
    pub fn set_items(&mut self, items: Vec<&'static IconData>) {
        let keep = self.selected_icon();
        self.items = items;
        self.selected = keep.and_then(|k| self.items.iter().position(|i| std::ptr::eq(*i, k)));
        self.top = 0;
        self.hot = None;
        self.scroll_into_view();
        self.ctl.invalidate();
    }
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    pub fn selected_icon(&self) -> Option<&'static IconData> {
        self.selected.and_then(|i| self.items.get(i).copied())
    }
    /// Selects item `i` (from code: no events).
    pub fn select(&mut self, i: Option<usize>) {
        let i = i.filter(|i| *i < self.items.len());
        if i != self.selected {
            self.selected = i;
            self.scroll_into_view();
            self.ctl.invalidate();
        }
    }
    /// Selects the icon named `name`, if listed.
    pub fn select_name(&mut self, name: &str) -> bool {
        let i = self.items.iter().position(|d| d.name() == name);
        self.select(i);
        i.is_some()
    }
    fn width_for_cells(&self) -> i32 {
        (self.ctl.width() - if self.single_row { 0 } else { BAR + 2 }).max(self.cell)
    }
    /// Where the cells start: the grid is centered in the width.
    fn left(&self) -> i32 {
        if self.single_row {
            0
        } else {
            (self.width_for_cells() - self.columns() as i32 * self.cell) / 2
        }
    }
    /// Icons per row.
    pub fn columns(&self) -> usize {
        (self.width_for_cells() / self.cell.max(1)).max(1) as usize
    }
    fn rows(&self) -> usize {
        if self.single_row {
            1
        } else {
            self.items.len().div_ceil(self.columns())
        }
    }
    /// Whole rows that fit.
    pub fn page_rows(&self) -> usize {
        (self.ctl.height() / self.cell.max(1)).max(1) as usize
    }
    pub fn top_row(&self) -> usize {
        self.top
    }
    /// The cell of item `i` (client coordinates), when shown.
    pub fn cell_rect(&self, i: usize) -> Option<Rect> {
        let cols = self.columns();
        let (row, col) = (i / cols, i % cols);
        if self.single_row && row > 0 {
            return None;
        }
        let row = row.checked_sub(self.top)?;
        if row > self.page_rows() {
            return None;
        }
        Some(Rect::bounds(
            self.left() + col as i32 * self.cell,
            row as i32 * self.cell,
            self.cell,
            self.cell,
        ))
    }
    /// The item under `p`.
    pub fn item_at(&self, p: Point) -> Option<usize> {
        let x = p.x - self.left();
        if x < 0 || p.y < 0 || x >= self.columns() as i32 * self.cell {
            return None;
        }
        let (col, row) = (
            (x / self.cell) as usize,
            (p.y / self.cell) as usize + self.top,
        );
        if self.single_row && row > 0 {
            return None;
        }
        let i = row * self.columns() + col;
        (i < self.items.len()).then_some(i)
    }
    fn max_top(&self) -> usize {
        self.rows().saturating_sub(self.page_rows())
    }
    fn scroll_into_view(&mut self) {
        let Some(i) = self.selected else { return };
        if self.single_row {
            return;
        }
        let row = i / self.columns();
        let page = self.page_rows();
        if row < self.top {
            self.top = row;
        } else if row >= self.top + page {
            self.top = row + 1 - page;
        }
        self.top = self.top.min(self.max_top());
    }
    /// Scrolls by `rows`.
    pub fn scroll_by(&mut self, rows: i32) {
        let top = (self.top as i64 + rows as i64).clamp(0, self.max_top() as i64) as usize;
        if top != self.top {
            self.top = top;
            self.ctl.invalidate();
        }
    }
    /// The scroll bar's track and thumb, when there is more than a page.
    fn scrollbar(&self) -> Option<(Rect, Rect)> {
        if self.single_row || self.rows() <= self.page_rows() {
            return None;
        }
        let track = Rect::new(
            self.ctl.width() - BAR,
            0,
            self.ctl.width(),
            self.ctl.height(),
        );
        let (total, page) = (self.rows() as i32, self.page_rows() as i32);
        let th = (track.height() * page / total.max(1))
            .max(24)
            .min(track.height());
        let span = (track.height() - th).max(0);
        let y = if total > page {
            span * self.top as i32 / (total - page)
        } else {
            0
        };
        Some((track, Rect::new(track.left + 2, y, track.right - 2, y + th)))
    }
    fn pick(&mut self, app: &mut App, i: Option<usize>) {
        if i != self.selected && i.is_some() {
            self.select(i);
            ccl::fire!(self.on_select, app, self, &mut ());
        }
    }
}

ccl::impl_component!(IconGrid, class = "IconGrid", control = ctl);
ccl::published! { impl IconGrid { @base ctl; } }
impl Component for IconGrid {}

impl Control for IconGrid {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        let p = Point::new(args.x, args.y);
        if let Some((track, thumb)) = self.scrollbar()
            && track.contains(p)
        {
            if thumb.contains(p) {
                self.thumb_grab = Some(p.y - thumb.top);
            } else {
                let page = self.page_rows() as i32;
                self.scroll_by(if p.y < thumb.top { -page } else { page });
            }
            return;
        }
        if args.button == MouseButton::Left {
            let i = self.item_at(p);
            self.pick(app, i);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        if let Some(grab) = self.thumb_grab {
            if let Some((track, thumb)) = self.scrollbar() {
                let span = (track.height() - thumb.height()).max(1);
                let y = (p.y - grab).clamp(0, span);
                self.top = ((y as usize * self.max_top() + span as usize / 2) / span as usize)
                    .min(self.max_top());
                self.ctl.invalidate();
            }
            return;
        }
        let hot = self.item_at(p);
        if hot != self.hot {
            self.hot = hot;
            let hint = hot
                .and_then(|i| self.items.get(i))
                .map(|d| d.name().to_string())
                .unwrap_or_default();
            self.ctl.set_hint(hint);
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        self.thumb_grab = None;
    }
    fn mouse_leave(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.scroll_by(if args.delta > 0 { -2 } else { 2 });
            args.handled = true;
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.selected.is_some() {
            ccl::fire!(self.on_activate, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let cols = self.columns();
        let page = self.page_rows() * cols;
        let cur = self.selected;
        let next = match key {
            VirtualKey::RIGHT => cur.map_or(0, |i| (i + 1).min(n - 1)),
            VirtualKey::LEFT => cur.map_or(0, |i| i.saturating_sub(1)),
            VirtualKey::DOWN => cur.map_or(0, |i| if i + cols < n { i + cols } else { i }),
            VirtualKey::UP => cur.map_or(0, |i| if i >= cols { i - cols } else { i }),
            VirtualKey::NEXT => cur.map_or(0, |i| (i + page).min(n - 1)),
            VirtualKey::PRIOR => cur.map_or(0, |i| i.saturating_sub(page)),
            VirtualKey::HOME => 0,
            VirtualKey::END => n - 1,
            VirtualKey::RETURN if cur.is_some() => {
                ccl::fire!(self.on_activate, app, self, &mut ());
                args.key = None;
                return;
            }
            _ => return,
        };
        self.pick(app, Some(next));
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, Color::WINDOW);
        let coarse = c.character_cell().is_some();
        if self.items.is_empty() {
            let msg = if self.single_row {
                "Icons you pick show here."
            } else {
                "No icon matches."
            };
            c.text_rect(
                bounds,
                msg,
                &info.font,
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let cols = self.columns();
        let first = self.top * cols;
        let shown = (self.page_rows() + 1) * cols;
        for i in first..(first + shown).min(self.items.len()) {
            let Some(r) = self.cell_rect(i) else { continue };
            let selected = Some(i) == self.selected;
            let hot = Some(i) == self.hot;
            let look = ccl::visuals::item_colors(
                ccl::visuals::ItemState {
                    selected,
                    hot: if hot { 1.0 } else { 0.0 },
                    enabled: info.enabled,
                    down: false,
                },
                Color::WINDOW,
            );
            let cell = r.inflate(-2, -2);
            if selected || hot {
                let path = vec![ccl::graphics::round_rect_path(
                    cell.left as f64,
                    cell.top as f64,
                    cell.right as f64,
                    cell.bottom as f64,
                    4.0,
                    4.0,
                )];
                let aa = c.set_antialias(true);
                c.fill_path(&path, look.fill, ccl::graphics::FillRule::NonZero);
                c.set_antialias(aa);
                if let Some(f) = look.frame {
                    c.frame_rect(cell, f);
                }
            }
            if coarse {
                let name: String = self.items[i].name().chars().take(3).collect();
                c.text_rect(
                    r,
                    &name,
                    &info.font,
                    look.text,
                    Alignment::Center,
                    TextLayout::Center,
                );
                continue;
            }
            let s = self.icon_size;
            let ir = Rect::bounds(
                r.left + (r.width() - s) / 2,
                r.top + (r.height() - s) / 2,
                s,
                s,
            );
            let color = if selected && ccl::visuals::hc() {
                look.text
            } else {
                self.color
            };
            icons::draw(c, ir, self.items[i], color, info.enabled);
            if selected {
                ccl::visuals::focus_ring(c, info, cell, 4);
            }
        }
        if let Some((track, thumb)) = self.scrollbar() {
            c.fill_rect(track, ccl::graphics::scroll_track_color());
            let path = vec![ccl::graphics::round_rect_path(
                thumb.left as f64,
                thumb.top as f64,
                thumb.right as f64,
                thumb.bottom as f64,
                4.0,
                4.0,
            )];
            let aa = c.set_antialias(true);
            c.fill_path(
                &path,
                ccl::graphics::themed_color(
                    Color::Rgb(0xA0, 0xA0, 0xA0),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.35,
                ),
                ccl::graphics::FillRule::NonZero,
            );
            c.set_antialias(aa);
        }
    }
}

// ---------------------------------------------------------------------------
// The preview
// ---------------------------------------------------------------------------

/// The sizes the preview shows.
pub const PREVIEW_SIZES: [i32; 5] = [16, 20, 24, 32, 48];

/// An icon at every size of [`PREVIEW_SIZES`], on a light and on a dark
/// band.
#[derive(Debug, Default)]
pub struct IconPreview {
    pub ctl: ControlBase,
    pub icon: Option<&'static IconData>,
    pub color: Color,
}

ccl::impl_component!(IconPreview, class = "IconPreview", control = ctl);
ccl::published! { impl IconPreview { @base ctl; } }
impl Component for IconPreview {}

impl Control for IconPreview {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let Some(icon) = self.icon else { return };
        if c.character_cell().is_some() {
            c.text_out(
                Point::new(0, 0),
                icon.name(),
                &info.font,
                Color::WINDOW_TEXT,
            );
            return;
        }
        let band = (h - 18) / 2;
        // A light and a dark band: how the icon reads on either.
        let light = (Color::Rgb(0xFA, 0xFA, 0xFA), Color::Rgb(0x24, 0x24, 0x24));
        let dark = (Color::Rgb(0x20, 0x20, 0x20), Color::Rgb(0xF0, 0xF0, 0xF0));
        let total: i32 = PREVIEW_SIZES.iter().sum::<i32>() + 10 * (PREVIEW_SIZES.len() as i32 - 1);
        for (row, (back, text)) in [light, dark].into_iter().enumerate() {
            let top = row as i32 * band;
            let r = Rect::new(0, top, w, top + band);
            let aa = c.set_antialias(true);
            c.fill_path(
                &[ccl::graphics::round_rect_path(
                    r.left as f64,
                    r.top as f64 + 2.0,
                    r.right as f64,
                    r.bottom as f64 - 2.0,
                    6.0,
                    6.0,
                )],
                back,
                ccl::graphics::FillRule::NonZero,
            );
            c.set_antialias(aa);
            let color = if self.color == Color::DEFAULT || ccl::visuals::hc() {
                text
            } else {
                self.color
            };
            let mut x = (w - total) / 2;
            for s in PREVIEW_SIZES {
                icons::draw(
                    c,
                    Rect::bounds(x, top + (band - s) / 2, s, s),
                    icon,
                    color,
                    true,
                );
                x += s + 10;
            }
        }
        let mut x = (w - total) / 2;
        let font = info.font.clone();
        for s in PREVIEW_SIZES {
            c.text_rect(
                Rect::bounds(x - 6, 2 * band + 2, s + 12, 16),
                &s.to_string(),
                &font,
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Top,
            );
            x += s + 10;
        }
    }
}

// ---------------------------------------------------------------------------
// The dialog
// ---------------------------------------------------------------------------

/// The colors offered (`clDefault`: the text color where it is drawn).
pub const COLORS: &[(&str, Color)] = &[
    ("Text color", Color::DEFAULT),
    ("Accent", Color::ACCENT),
    ("Red", Color::Rgb(0xD1, 0x34, 0x38)),
    ("Orange", Color::Rgb(0xCA, 0x50, 0x10)),
    ("Yellow", Color::Rgb(0xC1, 0x9C, 0x00)),
    ("Green", Color::Rgb(0x10, 0x7C, 0x10)),
    ("Teal", Color::Rgb(0x03, 0x83, 0x87)),
    ("Blue", Color::Rgb(0x0F, 0x6C, 0xBD)),
    ("Purple", Color::Rgb(0x87, 0x64, 0xB8)),
    ("Gray", Color::Rgb(0x61, 0x61, 0x61)),
];

/// The controls of an Icon Picker and what it shows.
#[derive(Clone, Debug)]
pub struct Picker {
    pub form: ComponentId,
    pub search: ComponentId,
    pub grid: ComponentId,
    pub recent: ComponentId,
    pub preview: ComponentId,
    pub name: ComponentId,
    pub tags: ComponentId,
    pub count: ComponentId,
    pub colors: ComponentId,
    pub value: ComponentId,
}

impl Picker {
    /// The icon selected (in the grid, else the recent row's).
    pub fn icon(&self, app: &App) -> Option<&'static IconData> {
        app.get::<IconGrid>(self.grid)
            .and_then(|g| g.selected_icon())
    }
    /// The color picked.
    pub fn color(&self, app: &App) -> Color {
        app.get::<ComboBox>(self.colors)
            .and_then(|c| usize::try_from(c.item_index()).ok())
            .and_then(|i| COLORS.get(i))
            .map_or(Color::DEFAULT, |c| c.1)
    }
    /// The reference the picker gives the property (`save`, `heart|clRed`;
    /// `''`: no icon selected).
    pub fn spec(&self, app: &App) -> String {
        self.icon(app)
            .map(|i| Icon::new(i.name()).with_color(self.color(app)).spec())
            .unwrap_or_default()
    }
    /// Shows the icons matching `query`.
    pub fn filter(&self, app: &mut App, query: &str) {
        let items = icons::search(query);
        let n = items.len();
        if let Some(g) = app.get_mut::<IconGrid>(self.grid) {
            g.set_items(items);
            if g.selected().is_none() && n > 0 && !query.trim().is_empty() {
                g.select(Some(0));
            }
        }
        let text = match n {
            0 => "No icons".to_string(),
            1 => "1 icon".to_string(),
            n => format!("{} icons", group(n)),
        };
        if let Some(l) = app.get_mut::<Label>(self.count) {
            l.set_caption(text);
        }
        self.show(app);
    }
    /// Shows the selected icon's name, keywords, preview and reference.
    pub fn show(&self, app: &mut App) {
        let icon = self.icon(app);
        let color = self.color(app);
        let spec = self.spec(app);
        if let Some(p) = app.get_mut::<IconPreview>(self.preview) {
            p.icon = icon;
            p.color = color;
            p.ctl.invalidate();
        }
        for g in [self.grid, self.recent] {
            if let Some(g) = app.get_mut::<IconGrid>(g) {
                g.color = color;
                g.ctl.invalidate();
            }
        }
        let (name, tags) = match icon {
            Some(i) => (
                i.name().to_string(),
                icons::tags(i.name())
                    .split(' ')
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            None => ("(no icon)".to_string(), String::new()),
        };
        if let Some(l) = app.get_mut::<Label>(self.name) {
            l.set_caption(name);
        }
        if let Some(l) = app.get_mut::<Label>(self.tags) {
            l.set_caption(if tags.is_empty() {
                String::new()
            } else {
                format!("Keywords: {tags}")
            });
        }
        if let Some(e) = app.get_mut::<Edit>(self.value)
            && e.text() != spec
        {
            e.set_text(spec);
        }
    }
}

fn group(n: usize) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::new();
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c as char);
    }
    out
}

/// Builds an Icon Picker form showing reference `current` (`save`,
/// `heart|clRed`, or `''`).  [`icon_picker_dialog`] shows it modally.
pub fn build(app: &mut App, title: &str, current: &str) -> Picker {
    icons::register_all();
    const W: i32 = 780;
    let fid = ui::form(app, title, W, 560);
    let bottom = ui::panel(app, fid, fid, Align::Bottom, 44);
    let side = ui::panel(app, fid, fid, Align::Right, 280);
    let top = ui::panel(app, fid, fid, Align::Top, 40);
    ui::label(app, fid, top, "&Search:", 12, 12, 56);
    let search = super::filterbox::filter_box(
        app,
        fid,
        top,
        "Name or keyword: save, arrow, user, chart...",
    )
    .id();
    {
        let e = app.get_mut::<ccl::searchbox::SearchBox>(search).unwrap();
        e.ctl.set_bounds(70, 8, W - 280 - 70 - 120, 23);
        e.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
    }
    let count = ui::label(app, fid, top, "", W - 280 - 110, 12, 100);
    app.get_mut::<Label>(count)
        .unwrap()
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    // The recent row above the grid.
    let (recent_area, _) = ui::area(app, fid, fid, Align::Top, 76, "Recently used");
    let recent = app.create_control::<IconGrid>(Some(fid), recent_area).id();
    {
        let g = app.get_mut::<IconGrid>(recent).unwrap();
        g.ctl.set_align(Align::Client);
        g.single_row = true;
        g.cell = 40;
        g.icon_size = 20;
        g.ctl.tab_stop = false;
        let items: Vec<&'static IconData> = recent_names()
            .iter()
            .filter_map(|n| icons::find(n))
            .collect();
        g.set_items(items);
    }
    let (grid_area, _) = ui::area(app, fid, fid, Align::Client, 0, "All icons");
    let grid = app.create_control::<IconGrid>(Some(fid), grid_area).id();
    app.get_mut::<IconGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    // The side: preview, name, keywords, color, reference.
    let preview = app.create_control::<IconPreview>(Some(fid), side).id();
    app.get_mut::<IconPreview>(preview)
        .unwrap()
        .ctl
        .set_bounds(8, 8, 264, 150);
    let name = ui::label(app, fid, side, "", 10, 166, 260);
    if let Some(l) = app.get_mut::<Label>(name) {
        let mut f = l.ctl.font().clone();
        f.style.include(FontStyle::Bold);
        f.size = 11;
        l.ctl.set_font(f);
        l.ctl.set_height(22);
    }
    let tags = ui::label(app, fid, side, "", 10, 190, 260);
    if let Some(l) = app.get_mut::<Label>(tags) {
        l.ctl.set_height(64);
        l.set_word_wrap(true);
        l.ctl.font_mut().color = Color::GRAY_TEXT;
    }
    ui::label(app, fid, side, "&Color:", 10, 266, 260);
    let colors = app.create_control::<ComboBox>(Some(fid), side).id();
    {
        let cb = app.get_mut::<ComboBox>(colors).unwrap();
        cb.ctl.set_bounds(10, 286, 260, 23);
        cb.set_style(ComboBoxStyle::DropDownList);
        cb.items_mut()
            .set_from_vec(COLORS.iter().map(|c| c.0.to_string()).collect());
        cb.set_item_index(0);
    }
    ui::label(app, fid, side, "Property value:", 10, 320, 260);
    let value = app.create_control::<Edit>(Some(fid), side).id();
    {
        let e = app.get_mut::<Edit>(value).unwrap();
        e.ctl.set_bounds(10, 340, 260, 23);
        e.set_read_only(true);
    }
    ui::label(app, fid, side, "Lucide icons, ISC license", 10, 372, 260);
    let picker = Picker {
        form: fid,
        search,
        grid,
        recent,
        preview,
        name,
        tags,
        count,
        colors,
        value,
    };
    // Buttons.
    let none = ui::button(
        app,
        fid,
        bottom,
        "No Icon",
        Rect::bounds(12, 9, 96, 26),
        "Clears the property",
    );
    app.get_mut::<Button>(none).unwrap().modal_result = ModalResult::No;
    for (i, (caption, result)) in [("OK", ModalResult::Ok), ("Cancel", ModalResult::Cancel)]
        .into_iter()
        .enumerate()
    {
        let b = ui::button(
            app,
            fid,
            bottom,
            caption,
            Rect::bounds(W - 16 - 2 * 90 + i as i32 * 90, 9, 84, 26),
            "",
        );
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
    // Events.
    {
        let p = picker.clone();
        app.get_mut::<ccl::searchbox::SearchBox>(search)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let q = sender
                    .downcast_ref::<ccl::searchbox::SearchBox>()
                    .map(|e| e.text())
                    .unwrap_or_default();
                let (sid, p) = (sender.base().id(), p.clone());
                app.defer_until_back(sid, move |app| p.filter(app, &q));
            });
    }
    {
        let p = picker.clone();
        app.get_mut::<IconGrid>(grid)
            .unwrap()
            .on_select
            .set(move |app, sender, _| {
                let (gid, p) = (sender.base().id(), p.clone());
                app.defer_until_back(gid, move |app| p.show(app));
            });
    }
    {
        let p = picker.clone();
        app.get_mut::<IconGrid>(recent)
            .unwrap()
            .on_select
            .set(move |app, sender, _| {
                let icon = sender
                    .downcast_ref::<IconGrid>()
                    .and_then(|g| g.selected_icon());
                let (gid, p) = (sender.base().id(), p.clone());
                app.defer_until_back(gid, move |app| {
                    if let Some(icon) = icon {
                        select_icon(app, &p, icon.name());
                    }
                });
            });
    }
    for g in [grid, recent] {
        app.get_mut::<IconGrid>(g)
            .unwrap()
            .on_activate
            .set(move |app, _, _| {
                if let Some(f) = app.get_mut::<ccl::forms::Form>(fid) {
                    f.form.set_modal_result(ModalResult::Ok);
                }
            });
    }
    {
        let p = picker.clone();
        app.get_mut::<ComboBox>(colors)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let (cid, p) = (sender.base().id(), p.clone());
                app.defer_until_back(cid, move |app| p.show(app));
            });
    }
    // The current value.
    p_init(app, &picker, current);
    picker
}

fn recent_names() -> Vec<String> {
    recent()
}

/// Selects `name` in the grid, clearing a search that hides it.
pub fn select_icon(app: &mut App, p: &Picker, name: &str) {
    let found = app
        .get_mut::<IconGrid>(p.grid)
        .is_some_and(|g| g.select_name(name));
    if !found {
        if let Some(e) = app.get_mut::<ccl::searchbox::SearchBox>(p.search) {
            e.set_text("");
        }
        p.filter(app, "");
        if let Some(g) = app.get_mut::<IconGrid>(p.grid) {
            g.select_name(name);
        }
    }
    p.show(app);
}

fn p_init(app: &mut App, p: &Picker, current: &str) {
    p.filter(app, "");
    if let Some(icon) = Icon::parse(current) {
        if let Some(i) = COLORS.iter().position(|c| c.1 == icon.color)
            && let Some(cb) = app.get_mut::<ComboBox>(p.colors)
        {
            cb.set_item_index(i as i32);
        }
        if let Some(d) = icon.data() {
            select_icon(app, p, d.name());
        }
    }
    p.show(app);
}

/// The Icon Picker for a property now `current`: `Some(spec)` for OK
/// (`''` for No Icon), `None` for Cancel.  The icon picked goes first in
/// the recent ones.
pub fn icon_picker_dialog(app: &mut App, title: &str, current: &str) -> Option<String> {
    let p = build(app, title, current);
    app.sync();
    app.set_focus(p.search);
    let r = app.show_modal(p.form);
    let out = match r {
        ModalResult::Ok => {
            let spec = p.spec(app);
            if let Some(i) = p.icon(app) {
                note_used(i.name());
            }
            Some(spec)
        }
        ModalResult::No => Some(String::new()),
        _ => None,
    };
    app.destroy(p.form);
    out
}

/// What the Object Inspector shows for an `IconName` value: the icon name
/// and its color, or `(none)`.
pub fn describe(spec: &str) -> String {
    match Icon::parse(spec) {
        Some(i) if i.data().is_some() => i.spec(),
        Some(i) => format!("{} (unknown icon)", i.name),
        None => "(none)".into(),
    }
}
