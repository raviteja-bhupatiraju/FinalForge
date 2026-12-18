//! The terminal widgetset: CCL paints every control, onto a grid of terminal cells, and a thin
//! host layer (crossterm, or a scripted one for tests) brings the screen and the input.  A
//! program written with CCL runs unchanged in a modern terminal, with the mouse.
//!
//! * **Cells.** One cell is 8 x 24 logical pixels (a row is as high as a designed edit or button), so a
//!   640 x 480 form is 80 x 20 cells.  The canvas ([`CellCanvas`]) reports a character
//!   cell, so controls lay out as they do for the text widgetset (one-cell frames, `[x]`
//!   check boxes), and adds what a terminal can show: 24-bit colors (256 and 16 by
//!   `COLORTERM` / `TERM`), box-drawing frames (rounded for the Material look), half blocks
//!   for strips, ellipses and images, bold / italic / underline text.
//! * **Windows.** The main form fills the screen (its title goes to the terminal's title);
//!   every other form is a window with a title bar, a frame and a shadow, which can be
//!   dragged by its title; the windows behind a modal one are dimmed.
//! * **Input.** Mouse (press, release, drag, move, wheel, double click), keyboard (kitty
//!   keyboard protocol where there is one, else the legacy keys), bracketed paste, focus
//!   events and resizes (the main form follows the terminal).  Menus open with a click, F10
//!   or Alt+letter; Ctrl+Q closes the top window.
//! * **Output.** A double-buffered grid, only the difference written, in one synchronized
//!   update (`CSI ? 2026`) where the terminal has it; the alternate screen; the terminal's
//!   own cursor at the caret of a text field.
//!
//! See `docs/src/ccl/guides/tui.markdown`.

use std::any::Any;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, EditCommand, NativeHandle};
use crate::graphics::TextMetrics;
use crate::messages::{Message, MouseWheelArgs};
use crate::types::*;
use crate::widgetset::{FileDialogParams, InputEvent, ScreenInfo, Widgetset};

mod canvas;
pub mod cell;
pub mod features;
mod filebrowser;
pub(crate) mod fill;
mod folderpicker;
pub mod headless;
mod host;
mod keyfall;
mod material;
mod probe;
mod skin;
mod skin_dash;
mod skin_data;
mod skin_nav;
mod skin_textual;
mod stdskin;
mod term;
mod term_compat;
pub mod theme;
mod thumb;
mod ui;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_canvas;
#[cfg(test)]
mod tests_code_editor;
#[cfg(test)]
mod tests_controls;
#[cfg(test)]
mod tests_dash;
#[cfg(test)]
mod tests_data;
#[cfg(test)]
mod tests_encoder;
#[cfg(test)]
mod tests_exit;
#[cfg(test)]
mod tests_features;
#[cfg(test)]
mod tests_material;
#[cfg(test)]
mod tests_nav;
#[cfg(test)]
mod tests_stdskin;
#[cfg(test)]
mod tests_term;
#[cfg(test)]
mod tests_textual;

pub use canvas::{CELL, CellCanvas, CellMetrics, FrameStyle, rgb_of, snap_cells};
pub use cell::{Caps, Cell, ColorDepth, CursorShape, CursorState, Encoder, Grid, Rgb};
pub use features::{Features, ImageRung, Notify, Terminal};
pub use headless::{HeadlessHandle, HeadlessHost};
pub use host::{MouseKind, TermEvent, TermHost};
pub use term::{CrosstermHost, map_key, restore_terminal};
pub use term_compat::Glyphs;
pub use theme::Theme;
use ui::{MenuOverlay, MessageBox, Overlay, Pal, Prompt};

/// Settings of the widgetset.
#[derive(Clone, Debug)]
pub struct TuiConfig {
    /// How frames are drawn (`CCL_TUI_BORDER`: `light`, `rounded`, `heavy`, `double`, `ascii`); `None`: rounded for the
    /// Textual theme and the Material look, light otherwise (ASCII on a terminal without box drawing).
    pub border: Option<FrameStyle>,
    /// The look (`CCL_TUI_THEME`: `textual`, the default, or `classic`).
    pub theme: Theme,
    /// The windows behind a modal one are dimmed.
    pub dim_modal: bool,
    /// Windows throw a shadow.
    pub shadows: bool,
}

impl Default for TuiConfig {
    fn default() -> Self {
        TuiConfig {
            border: std::env::var("CCL_TUI_BORDER")
                .ok()
                .and_then(|v| FrameStyle::parse(&v)),
            theme: Theme::from_env(),
            dim_modal: true,
            shadows: true,
        }
    }
}

/// A top-level form.
struct Slot {
    visible: bool,
    /// The window's top-left cell, frame included.
    col: i32,
    row: i32,
    /// The client area, in cells.
    ccols: i32,
    crows: i32,
    menu: bool,
    framed: bool,
    placed: bool,
    /// The size the base form was last told.
    forced: Option<Size>,
}

/// Where a form is on the screen, in cells: `(column, row, columns, rows)`.
type CellRect = (i32, i32, i32, i32);

#[derive(Clone, Copy)]
struct Geo {
    form: ComponentId,
    /// The form that fills the screen (it has no frame, so no close button of its own).
    base: bool,
    framed: bool,
    outer: CellRect,
    client: CellRect,
    menu_row: Option<i32>,
    /// The Textual theme's header (a form without a menu bar: the bar is the header otherwise) and footer of key hints.
    header_row: Option<i32>,
    footer_row: Option<i32>,
}

impl Geo {
    /// The `[x]` of the base form: the last three cells of its header or menu bar, which close it like the X of a
    /// window.  `(row, first column)`; none on a screen too narrow to spare it.
    fn close_cell(&self, cols: i32) -> Option<(i32, i32)> {
        let row = self
            .header_row
            .or(self.menu_row)
            .filter(|_| self.base && cols >= 24)?;
        Some((row, cols - 4))
    }

    /// The width of the menu bar's items: what the `[x]` leaves.
    fn bar_width(&self, cols: i32) -> i32 {
        self.client.2 - 4 * i32::from(self.close_cell(cols).is_some())
    }

    fn contains(r: CellRect, col: i32, row: i32) -> bool {
        col >= r.0 && col < r.0 + r.2 && row >= r.1 && row < r.1 + r.3
    }
}

/// What is under a cell.
enum Hit {
    Client(Geo),
    Menu(Geo, usize),
    Close(Geo),
    Title(Geo),
    /// The footer of key hints, and the hint under the pointer.
    Footer(Geo, Option<usize>),
    Border(Geo),
}

/// The width of the "»" item of a menu bar that is too narrow for its menus.
const OVERFLOW_W: i32 = 3;

struct BarItem {
    label: String,
    accel: Option<char>,
    enabled: bool,
    c0: i32,
    c1: i32,
    /// Cells between `c0` and the caption: 1, or 0 on a bar that had to be packed.
    lead: i32,
    /// The "»" item: the menus that did not fit, as sub-menus.
    more: bool,
}

/// What a hint of the footer does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FooterAct {
    /// Clicks a menu item (the hint shows its shortcut).
    Item(ComponentId),
    /// Opens the menu bar (F10).
    Menu,
    /// Closes the top window (Ctrl+Q).
    Quit,
}

struct FooterItem {
    key: String,
    label: String,
    c0: i32,
    c1: i32,
    act: FooterAct,
}

struct Drag {
    form: ComponentId,
    dx: i32,
    dy: i32,
}

/// The terminal widgetset.
pub struct TuiWidgetset {
    host: Box<dyn TermHost>,
    cfg: TuiConfig,
    cols: i32,
    rows: i32,
    next_handle: u64,
    pending: Vec<InputEvent>,
    names: Vec<(String, ComponentId)>,
    forms: HashMap<ComponentId, Slot>,
    /// The shown forms, bottom to top.
    order: Vec<ComponentId>,
    shift: ShiftState,
    /// The form that took the press, and the button.
    pressed: Option<(ComponentId, MouseButton)>,
    /// The control under the press (a button shown pushed in).
    press_target: Option<ComponentId>,
    drag: Option<Drag>,
    last_click: Option<(Instant, (i32, i32))>,
    /// Alt+K was pressed: the next key is Ctrl+Shift+that key (`keyfall`).
    leader: bool,
    last_cell: (i32, i32),
    /// The form the pointer was last over (for the leave).
    hover: Option<ComponentId>,
    hint: Option<(String, ComponentId, crate::hintplace::HintAnchor)>,
    clipboard: String,
    dirty: bool,
    /// The last frame, without overlays.
    screen: Grid,
    cursor: Option<CursorState>,
    title: String,
    app_title: String,
    open_menu: Option<(ComponentId, usize)>,
    quit_sent: bool,
    /// The scroll thumbs of the last frame (with the form they are on) and the one being dragged.
    thumbs: Vec<(ComponentId, thumb::ThumbHit)>,
    thumb_drag: Option<thumb::ThumbDrag>,
    /// The screen as the base form last left it with no modal form open: a dialog started from inside the program's
    /// own method holds the form (it is `taken`, nothing to paint), and shows this behind itself.
    base_shot: Option<Grid>,
}

impl TuiWidgetset {
    /// The terminal this program runs in.  `Err` when standard input or output is not a terminal.
    pub fn new() -> Result<Self, String> {
        Ok(Self::with_host(Box::new(CrosstermHost::new()?)))
    }

    /// A widgetset over `host`.
    pub fn with_host(host: Box<dyn TermHost>) -> Self {
        crate::styles::tokens::set_touch(false);
        crate::styles::tokens::set_cell_rows(true);
        let (cols, rows) = host.size();
        let (cols, rows) = (cols.max(1) as i32, rows.max(1) as i32);
        let pal = Pal::get();
        TuiWidgetset {
            host,
            cfg: TuiConfig::default(),
            cols,
            rows,
            next_handle: 1,
            pending: Vec::new(),
            names: Vec::new(),
            forms: HashMap::new(),
            order: Vec::new(),
            shift: ShiftState::empty(),
            pressed: None,
            press_target: None,
            drag: None,
            last_click: None,
            leader: false,
            last_cell: (0, 0),
            hover: None,
            hint: None,
            clipboard: String::new(),
            dirty: true,
            screen: Grid::new(
                cols as usize,
                rows as usize,
                Cell::blank(pal.text, pal.work),
            ),
            cursor: None,
            title: String::new(),
            app_title: String::new(),
            open_menu: None,
            quit_sent: false,
            thumbs: Vec::new(),
            thumb_drag: None,
            base_shot: None,
        }
    }

    /// A widgetset on a screen of `cols` x `rows` cells that is only in memory, and the handle that feeds it and reads
    /// what it shows.
    pub fn headless(cols: usize, rows: usize) -> (Self, HeadlessHandle) {
        let (host, handle) = HeadlessHost::new(cols, rows);
        crate::folder_picker::use_memory_store();
        (Self::with_host(Box::new(host)), handle)
    }

    /// The look from now on.
    pub fn set_theme(&mut self, theme: Theme) {
        self.cfg.theme = theme;
        self.dirty = true;
    }

    /// The look.
    pub fn theme(&self) -> Theme {
        self.cfg.theme
    }

    /// The Textual forms are drawn (not with the Material look, which has forms of its own).
    fn textual(&self) -> bool {
        self.cfg.theme == Theme::Textual && !crate::visuals::ml::on()
    }

    /// How frames are drawn from now on.
    pub fn set_border(&mut self, style: FrameStyle) {
        self.cfg.border = Some(style);
        self.dirty = true;
    }

    /// Writes the frames with `depth` colors from now on (the terminal's own depth is the default).
    pub fn set_color_depth(&mut self, depth: ColorDepth) {
        self.host.set_depth(depth);
        self.dirty = true;
    }

    /// What the terminal can do.
    pub fn features(&self) -> Features {
        self.host.features()
    }

    /// Sends a desktop notification where the terminal takes one.
    pub fn notify(&mut self, title: &str, body: &str) {
        self.host.notify(title, body);
    }

    pub fn config(&self) -> &TuiConfig {
        &self.cfg
    }

    pub fn set_config(&mut self, cfg: TuiConfig) {
        self.cfg = cfg;
        self.dirty = true;
    }

    /// The screen size in cells.
    pub fn screen_cells(&self) -> (i32, i32) {
        (self.cols, self.rows)
    }

    fn style(&self) -> FrameStyle {
        if let Some(b) = self.cfg.border {
            return b;
        }
        if !self.host.caps().unicode {
            FrameStyle::Ascii
        } else if crate::visuals::ml::on() || self.textual() {
            FrameStyle::Rounded
        } else {
            FrameStyle::Light
        }
    }

    // ----- forms and geometry -----

    fn is_top_form(app: &App, id: ComponentId) -> bool {
        app.control(id)
            .is_some_and(|c| c.as_form().is_some() && c.ctl().parent().is_none())
    }

    fn top_form_of(app: &App, id: ComponentId) -> Option<ComponentId> {
        let mut cur = id;
        for _ in 0..64 {
            let c = app.control(cur)?;
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return c.as_form().map(|_| cur),
            }
        }
        None
    }

    fn menu_of(app: &App, form: ComponentId) -> Option<ComponentId> {
        app.form(form).and_then(|f| f.form().menu())
    }

    /// The form that fills the screen: the main form, else the first one shown.
    fn base_form(&self, app: &App) -> Option<ComponentId> {
        if let Some(m) = app.main_form()
            && self.forms.get(&m).is_some_and(|s| s.visible)
        {
            return Some(m);
        }
        self.order.first().copied()
    }

    fn geo(&self, app: &App) -> Vec<Geo> {
        let base = self.base_form(app);
        self.order
            .iter()
            .filter_map(|f| {
                let s = self.forms.get(f)?;
                let m = s.menu as i32;
                Some(if Some(*f) == base {
                    let (header, footer) = self.bands(app, *f, s.menu);
                    let top = m + i32::from(header);
                    let bottom = i32::from(footer);
                    Geo {
                        form: *f,
                        base: true,
                        framed: false,
                        outer: (0, 0, self.cols, self.rows),
                        client: (0, top, self.cols, (self.rows - top - bottom).max(1)),
                        menu_row: s.menu.then_some(0),
                        header_row: header.then_some(0),
                        footer_row: footer.then_some(self.rows - 1),
                    }
                } else if s.framed {
                    Geo {
                        form: *f,
                        base: false,
                        framed: true,
                        outer: (s.col, s.row, s.ccols + 2, s.crows + m + 2),
                        client: (s.col + 1, s.row + 1 + m, s.ccols, s.crows),
                        menu_row: s.menu.then_some(s.row + 1),
                        header_row: None,
                        footer_row: None,
                    }
                } else {
                    Geo {
                        form: *f,
                        base: false,
                        framed: false,
                        outer: (s.col, s.row, s.ccols, s.crows + m),
                        client: (s.col, s.row + m, s.ccols, s.crows),
                        menu_row: s.menu.then_some(s.row),
                        header_row: None,
                        footer_row: None,
                    }
                })
            })
            .collect()
    }

    /// The Textual theme's bands of the base form: a header (its caption) when it has no menu bar, the menu bar being
    /// the header otherwise, and a footer of key hints when it has a menu; neither on a small screen.
    fn bands(&self, app: &App, form: ComponentId, menu: bool) -> (bool, bool) {
        if !self.textual() {
            return (false, false);
        }
        let header = !menu
            && self.rows >= 12
            && app
                .control(form)
                .is_some_and(|c| !c.ctl().caption().is_empty());
        (header, menu && self.rows >= 14)
    }

    /// The hints of the footer of `form`, laid out from column 0 over `cols`: the menu items that have a shortcut, as
    /// many as fit, then F10 for the menu and Ctrl+Q.
    fn footer_items(app: &App, form: ComponentId, cols: i32) -> Vec<FooterItem> {
        let mut want: Vec<(String, String, FooterAct)> = Vec::new();
        if let Some(menu) = Self::menu_of(app, form) {
            for e in app.menu_entries(menu) {
                if e.separator || !e.enabled || e.shortcut.is_empty() {
                    continue;
                }
                let label = crate::menus::split_accel(&e.caption)
                    .0
                    .trim_end_matches("...")
                    .trim_end_matches('…')
                    .to_string();
                want.push((footer_key(&e.shortcut), label, FooterAct::Item(e.id)));
            }
        }
        let tail = [
            ("F10".to_string(), "Menu".to_string(), FooterAct::Menu),
            ("^Q".to_string(), "Quit".to_string(), FooterAct::Quit),
        ];
        let width = |k: &str, l: &str| text_width_of(k) + 2 + text_width_of(l) + 1;
        let tail_w: i32 = tail.iter().map(|(k, l, _)| width(k, l)).sum();
        let mut out = Vec::new();
        let mut x = 0;
        for (k, l, act) in want {
            let w = width(&k, &l);
            if x + w + tail_w > cols {
                break;
            }
            out.push(FooterItem {
                key: k,
                label: l,
                c0: x,
                c1: x + w,
                act,
            });
            x += w;
        }
        for (k, l, act) in tail {
            let w = width(&k, &l);
            if x + w <= cols {
                out.push(FooterItem {
                    key: k,
                    label: l,
                    c0: x,
                    c1: x + w,
                    act,
                });
            }
            x += w;
        }
        out
    }

    /// Whether Ctrl+C means something to the program: the focused control has a selection to copy or a
    /// menu of the top or the base form binds it.
    fn ctrl_c_is_taken(&self, app: &App) -> bool {
        let edits = app.focused().and_then(|f| app.control(f)).is_some_and(|c| {
            c.handles_edit_commands() && c.edit_command_enabled(EditCommand::Copy)
        });
        let bound = [self.order.last().copied(), self.base_form(app)]
            .into_iter()
            .flatten()
            .filter_map(|f| Self::menu_of(app, f))
            .any(|m| {
                app.menu_entries(m)
                    .iter()
                    .any(|e| e.shortcut.replace(' ', "").eq_ignore_ascii_case("Ctrl+C"))
            });
        edits || bound
    }

    /// Does what a hint of the footer stands for.
    fn footer_act(&mut self, app: &App, form: ComponentId, act: FooterAct) {
        match act {
            FooterAct::Item(id) => self.pending.push(InputEvent::MenuClick(id)),
            FooterAct::Menu => self.open_bar_menu(app, form, 0, true, None),
            FooterAct::Quit => match self.order.last() {
                Some(f) => self.pending.push(InputEvent::CloseRequest(*f)),
                None => self.pending.push(InputEvent::Quit),
            },
        }
    }

    /// Cells for pixels, rounded up.
    fn cells_for(px: i32, cell: i32) -> i32 {
        ((px + cell - 1) / cell).max(1)
    }

    /// The window of a form that is not the base: its size in cells and, the first time, its place.
    fn place_form(&mut self, app: &App, id: ComponentId) {
        let Some(c) = app.control(id) else { return };
        let b = c.ctl().bounds();
        let menu = Self::menu_of(app, id).is_some();
        let framed = app
            .form(id)
            .is_none_or(|f| f.form().border_style() != FormBorderStyle::None);
        let pad = if framed { 2 } else { 0 };
        let m = menu as i32;
        let (cols, rows) = (self.cols, self.rows);
        let designed = app
            .form(id)
            .is_some_and(|f| f.form().position() == Position::Designed)
            && (b.left != 0 || b.top != 0);
        let Some(s) = self.forms.get_mut(&id) else {
            return;
        };
        s.menu = menu;
        s.framed = framed;
        s.ccols = Self::cells_for(b.width(), CELL.cx).min((cols - pad).max(1));
        s.crows = Self::cells_for(b.height(), CELL.cy).min((rows - pad - m).max(1));
        let (ow, oh) = (s.ccols + pad, s.crows + pad + m);
        if !s.placed {
            if designed {
                s.col = (b.left + CELL.cx / 2).div_euclid(CELL.cx);
                s.row = (b.top + CELL.cy / 2).div_euclid(CELL.cy);
            } else {
                // Centered, a little above the middle, and each new window a little off the last.
                s.col = (cols - ow) / 2;
                s.row = ((rows - oh) / 2).max(0);
            }
            s.placed = true;
        }
        s.col = s.col.clamp(0, (cols - ow).max(0));
        s.row = s.row.clamp(0, (rows - oh).max(0));
    }

    /// Tells the base form to fill the screen.
    fn fit_base_form(&mut self, app: &App) {
        if !app.modal_forms().is_empty() {
            return;
        }
        let Some(base) = self.base_form(app) else {
            return;
        };
        let Some(menu) = self.forms.get(&base).map(|s| s.menu) else {
            return;
        };
        let (header, footer) = self.bands(app, base, menu);
        let Some(slot) = self.forms.get_mut(&base) else {
            return;
        };
        let m = menu as i32;
        let want = Size::new(
            self.cols * CELL.cx,
            (self.rows - m - i32::from(header) - i32::from(footer)).max(1) * CELL.cy,
        );
        let cur = app
            .control(base)
            .map(|c| Size::new(c.ctl().width(), c.ctl().height()));
        if cur != Some(want) && slot.forced != Some(want) {
            slot.forced = Some(want);
            self.pending
                .retain(|e| !matches!(e, InputEvent::WindowMoved { form, .. } if *form == base));
            self.pending.push(InputEvent::WindowMoved {
                form: base,
                bounds: Rect::bounds(0, 0, want.cx, want.cy),
            });
        } else if cur == Some(want) {
            slot.forced = None;
        }
    }

    fn raise(&mut self, form: ComponentId) {
        if self.order.last() != Some(&form) && self.order.contains(&form) {
            self.order.retain(|f| *f != form);
            self.order.push(form);
            self.pending.push(InputEvent::Activated(form));
            self.dirty = true;
        }
    }

    // ----- the bar of a form's menu -----

    fn bar_items(app: &App, form: ComponentId, col: i32, width: i32) -> Vec<BarItem> {
        let Some(menu) = Self::menu_of(app, form) else {
            return Vec::new();
        };
        let tops: Vec<_> = app
            .menu_entries(menu)
            .into_iter()
            .filter(|e| e.depth == 0)
            .map(|e| (ui::accel_of(app, e.id), e.enabled, e.caption))
            .collect();
        // Two cells around a caption, one when that makes the bar fit.
        let need = |pad: i32| tops.iter().map(|t| text_width_of(&t.2) + pad).sum::<i32>() + 1;
        let pad = if need(2) <= width { 2 } else { 1 };
        let mut x = col + 1;
        let mut out = Vec::new();
        for (accel, enabled, label) in tops {
            let w = text_width_of(&label) + pad;
            out.push(BarItem {
                label,
                accel,
                enabled,
                c0: x,
                c1: x + w,
                lead: pad - 1,
                more: false,
            });
            x += w;
        }
        // Menus that do not fit go under a "»" at the end.
        if x > col + width {
            let room = col + width - OVERFLOW_W;
            let keep = out.iter().take_while(|i| i.c1 <= room).count();
            let at = out.get(keep).map_or(x, |i| i.c0);
            out.truncate(keep);
            out.push(BarItem {
                label: "»".into(),
                accel: None,
                enabled: true,
                c0: at,
                c1: at + OVERFLOW_W,
                lead: 1,
                more: true,
            });
        }
        out
    }

    /// Opens the menu under item `index` of `form`'s menu bar, and the neighbors when the arrow keys ask.
    /// `first_key`: a letter typed into the menu as soon as it is open (an Alt+letter for a menu under the `»`).
    fn open_bar_menu(
        &mut self,
        app: &App,
        form: ComponentId,
        index: usize,
        keyboard: bool,
        first_key: Option<char>,
    ) {
        let mut index = index;
        for _ in 0..16 {
            let Some(g) = self.geo(app).into_iter().find(|g| g.form == form) else {
                return;
            };
            let Some(row) = g.menu_row else { return };
            let items = Self::bar_items(app, form, g.client.0, g.bar_width(self.cols));
            if items.is_empty() {
                return;
            }
            index = index.min(items.len() - 1);
            let Some(menu) = Self::menu_of(app, form) else {
                return;
            };
            let entries = app.menu_entries(menu);
            let roots = ui::parse_items(app, &entries, &mut 0, 0);
            let kids = if items[index].more {
                roots.get(index..).unwrap_or_default().to_vec()
            } else {
                roots
                    .get(index)
                    .map(|r| r.children.clone())
                    .unwrap_or_default()
            };
            if kids.is_empty() || !items[index].enabled {
                return;
            }
            self.open_menu = Some((form, index));
            self.render(app);
            let mut ov = MenuOverlay::new(
                kids,
                items[index].c0,
                row + 1,
                (self.cols, self.rows),
                true,
                keyboard,
                self.style(),
            );
            if let Some(c) = first_key.filter(|_| items[index].more) {
                ov.key(VirtualKey(0), ShiftState::empty(), Some(c));
            }
            let alive = self.run_overlay(&mut ov);
            self.open_menu = None;
            self.dirty = true;
            if let Some(id) = ov.chosen() {
                self.pending.push(InputEvent::MenuClick(id));
            }
            match ov.switch {
                Some(d) if alive => {
                    index = (index as i32 + d).rem_euclid(items.len() as i32) as usize
                }
                _ => return,
            }
        }
    }

    // ----- painting -----

    fn render(&mut self, app: &App) {
        // The theme's palette is the one every control paints with, for the whole frame.
        theme::set_terminal_dark(self.host.dark_mode());
        theme::scope(self.cfg.theme, 0, || self.render_frame(app));
    }

    fn render_frame(&mut self, app: &App) {
        let style = self.style();
        let caps = self.host.caps();
        let feats = self.host.features();
        let textual = self.textual();
        let (cols, rows) = (self.cols, self.rows);
        let work = Pal::get();
        let mut screen = Grid::new(
            cols as usize,
            rows as usize,
            Cell::blank(work.text, work.work),
        );
        let geos = self.geo(app);
        let modal = app.modal_forms().last().copied();
        let focused = app.focused();
        let focus_form = focused.and_then(|f| Self::top_form_of(app, f));
        let top = geos.len().saturating_sub(1);
        let base = self.base_form(app);
        self.thumbs.clear();
        let mut caret: Option<(usize, i32, i32)> = None;
        for (z, g) in geos.iter().enumerate() {
            if app.control(g.form).is_none() {
                if z == 0
                    && let Some(shot) = &self.base_shot
                {
                    screen.blit(shot, 0, 0);
                }
                continue;
            }
            if self.cfg.dim_modal && Some(g.form) == modal && z > 0 {
                screen.dim_rect(0, 0, cols, rows, 0.55);
            }
            // A window over the screen is a level up: its own surface, a step above the screen's.
            theme::scope(self.cfg.theme, u8::from(g.framed), || {
                let pal = Pal::get();
                let (cc, cr, cw, ch) = g.client;
                let mut cg = Grid::new(
                    cw.max(1) as usize,
                    ch.max(1) as usize,
                    Cell::blank(pal.text, pal.face),
                );
                let mut at = None;
                {
                    let mut cv = CellCanvas::new(&mut cg, style);
                    // Every depth gets the skins: `term_compat` maps the finished frame to the palette (and glyphs) of the terminal.
                    cv.fancy = true;
                    cv.unicode = caps.unicode;
                    cv.truecolor = caps.depth == ColorDepth::True;
                    cv.links = feats.hyperlinks;
                    if let Some(px) = feats.cell_px {
                        cv.cell_px = px;
                    }
                    cv.curly = feats.styled_underline;
                    cv.rung = feats.image_rung();
                    cv.skin = Some(self.skin_for(app, g));
                    crate::bitmap::paint_to(app, g.form, &mut cv, Point::default());
                    at = at.or(cv.caret);
                    let (cc0, cr0) = (cc, cr);
                    self.thumbs.extend(cv.thumbs.drain(..).map(|mut t| {
                        t.col += cc0;
                        t.a += cr0;
                        (g.form, t)
                    }));
                }
                self.state_pass(app, g, &mut cg);
                if g.framed {
                    let (oc, or, ow, oh) = g.outer;
                    if self.cfg.shadows && !textual {
                        ui::shadow(&mut screen, oc, or, ow, oh);
                    }
                    let active = z == top;
                    let caption = app
                        .control(g.form)
                        .map(|c| c.ctl().caption().to_string())
                        .unwrap_or_default();
                    ui::draw_window(&mut screen, oc, or, ow, oh, &caption, active, true, style);
                }
                screen.blit(&cg, cc, cr);
                let caption = app
                    .control(g.form)
                    .map(|c| c.ctl().caption().to_string())
                    .unwrap_or_default();
                if let Some(mr) = g.menu_row {
                    self.paint_menu_bar(
                        app,
                        &mut screen,
                        g,
                        mr,
                        if textual && Some(g.form) == base {
                            &caption
                        } else {
                            ""
                        },
                    );
                }
                if let Some(hr) = g.header_row {
                    self.paint_header(&mut screen, hr, &caption, caps.unicode);
                }
                if let Some(fr) = g.footer_row {
                    self.paint_footer(app, &mut screen, g, fr);
                }
                // The caret of the focused control of this form.
                if Some(g.form) == focus_form
                    && let (Some((col, row)), Some(fid)) = (at, focused)
                    && let Some(fc) = app.control(fid)
                {
                    let p = app.client_to_form(fid, Point::new(0, 0));
                    let r = Rect::bounds(p.x, p.y, fc.ctl().width(), fc.ctl().height())
                        .inflate(CELL.cx, CELL.cy);
                    if r.contains(Point::new(
                        col * CELL.cx + CELL.cx / 2,
                        row * CELL.cy + CELL.cy / 2,
                    )) {
                        caret = Some((z, cc + col, cr + row));
                    }
                }
            });
        }
        if let Some((text, form, anchor)) = self.hint.clone()
            && let Some(g) = geos.iter().find(|g| g.form == form)
        {
            let anchor = anchor.to_cells(CELL).offset(g.client.0, g.client.1);
            theme::scope(self.cfg.theme, 1, || {
                ui::draw_hint_for(&mut screen, &text, &anchor)
            });
        }
        // The terminal's cursor is the caret, unless a window above covers it.
        self.cursor = caret.and_then(|(z, col, row)| {
            let covered = geos[z + 1..]
                .iter()
                .any(|g| Geo::contains(g.outer, col, row));
            let read_only = focused
                .and_then(|f| app.get_dyn(f))
                .and_then(|c| c.get_path("ReadOnly"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            (!covered && col >= 0 && row >= 0 && col < cols && row < rows).then_some(CursorState {
                col: col as usize,
                row: row as usize,
                shape: if read_only {
                    CursorShape::Underline
                } else {
                    CursorShape::Bar
                },
            })
        });
        if modal.is_none() && geos.first().is_some_and(|g| app.control(g.form).is_some()) {
            self.base_shot = Some(screen.clone());
        }
        self.screen = screen;
        self.update_progress(app);
    }

    /// The bar of `g`'s menu on row `mr`.  Under the Textual theme it is the header too: a panel-colored band with
    /// `title` (the base form's caption) centered where it clears the items.
    fn paint_menu_bar(&self, app: &App, screen: &mut Grid, g: &Geo, mr: i32, title: &str) {
        let pal = Pal::get();
        let (cc, cw) = (g.client.0, g.client.2);
        let textual = self.textual();
        let tx = theme::tx();
        // The bar is a band a little above the form's surface (the panel color of the Textual theme).
        let bar_bg = if textual {
            tx.panel
        } else {
            pal.menu_bg.mix(skin::readable(pal.menu_bg), 0.05)
        };
        ui::fill(screen, cc, mr, cw, 1, pal.menu_fg, bar_bg);
        let items = Self::bar_items(app, g.form, cc, g.bar_width(self.cols));
        for (i, it) in items.iter().enumerate() {
            let open = self.open_menu == Some((g.form, i));
            // The item under the pointer is lifted (the pointer is where the last mouse event put it).
            let hovered = !open
                && it.enabled
                && self.last_cell.1 == mr
                && self.last_cell.0 >= it.c0
                && self.last_cell.0 < it.c1
                && Self::accepts_input(app, g.form);
            let lifted = if textual {
                tx.lift(bar_bg, 0.08)
            } else {
                skin::hot(bar_bg)
            };
            let (fg, bg) = if open {
                (pal.sel_fg, pal.sel_bg)
            } else if hovered {
                (pal.menu_fg, lifted)
            } else if it.enabled {
                (pal.menu_fg, bar_bg)
            } else {
                (pal.gray, bar_bg)
            };
            let bold = if textual && open { cell::attr::BOLD } else { 0 };
            ui::fill(screen, it.c0, mr, it.c1 - it.c0, 1, fg, bg);
            ui::put_str(
                screen,
                it.c0 + it.lead,
                mr,
                &it.label,
                fg,
                bold,
                it.c1 - it.c0 - 1 - it.lead,
            );
            if let Some(a) = it.accel
                && let Some(p) = it.label.chars().position(|c| c.to_ascii_lowercase() == a)
            {
                let x =
                    it.c0 + it.lead + text_width_of(&it.label.chars().take(p).collect::<String>());
                screen.put(
                    x,
                    mr,
                    it.label.chars().nth(p).unwrap_or(' '),
                    fg,
                    cell::attr::UNDERLINE | bold,
                );
            }
        }
        let tw = text_width_of(title);
        let end = items.last().map_or(cc, |it| it.c1);
        if tw > 0 {
            let at = (cc + (cw - tw) / 2).max(end + 2);
            if at + tw < cc + cw - 4 {
                ui::put_str(screen, at, mr, title, tx.fg, 0, tw);
            }
        }
        if let Some((row, c0)) = g.close_cell(self.cols) {
            ui::fill(screen, c0, row, 3, 1, pal.menu_fg, bar_bg);
            ui::put_str(screen, c0, row, "[x]", pal.menu_fg, cell::attr::BOLD, 3);
        }
    }

    /// The Textual header: a panel-colored band with the form's caption in the middle.
    fn paint_header(&self, screen: &mut Grid, row: i32, title: &str, unicode: bool) {
        let tx = theme::tx();
        ui::fill(screen, 0, row, self.cols, 1, tx.fg, tx.panel);
        if unicode {
            screen.put(1, row, '⭘', tx.muted, 0);
        }
        let tw = text_width_of(title).min(if self.cols >= 40 {
            self.cols - 24
        } else {
            self.cols - 6
        });
        ui::put_str(
            screen,
            ((self.cols - tw) / 2).max(4),
            row,
            title,
            tx.fg,
            0,
            tw,
        );
        if self.cols >= 24 {
            if self.cols >= 40 {
                ui::put_str(screen, self.cols - 12, row, "^Q Quit", tx.muted, 0, 7);
            }
            ui::put_str(
                screen,
                self.cols - 4,
                row,
                "[x]",
                tx.fg,
                cell::attr::BOLD,
                3,
            );
        }
    }

    /// The Textual footer: the key hints, each key in the accent and its meaning after it; the hint under the pointer
    /// is lifted.
    fn paint_footer(&self, app: &App, screen: &mut Grid, g: &Geo, row: i32) {
        let tx = theme::tx();
        ui::fill(screen, 0, row, self.cols, 1, tx.fg, tx.panel);
        let live = Self::accepts_input(app, g.form);
        if self.leader {
            ui::put_str(
                screen,
                1,
                row,
                "Alt+K: now the key for Ctrl+Shift+key (Esc cancels)",
                tx.accent,
                cell::attr::BOLD,
                self.cols - 1,
            );
            return;
        }
        for it in Self::footer_items(app, g.form, self.cols) {
            let hovered = live
                && self.last_cell.1 == row
                && self.last_cell.0 >= it.c0
                && self.last_cell.0 < it.c1;
            let bg = if hovered {
                tx.lift(tx.panel, 0.10)
            } else {
                tx.panel
            };
            ui::fill(screen, it.c0, row, it.c1 - it.c0, 1, tx.fg, bg);
            let kw = ui::put_str(
                screen,
                it.c0 + 1,
                row,
                &it.key,
                tx.accent,
                cell::attr::BOLD,
                it.c1 - it.c0,
            );
            ui::put_str(
                screen,
                it.c0 + kw + 2,
                row,
                &it.label,
                tx.fg,
                0,
                it.c1 - it.c0 - kw - 2,
            );
        }
    }

    /// The first visible progress bar is the terminal's taskbar progress.
    fn update_progress(&mut self, app: &App) {
        let mut pct = None;
        for (id, c) in app.registry.iter() {
            if let Some(pb) = c.downcast_ref::<crate::extctrls::ProgressBar>()
                && app.control(id).is_some_and(|x| x.ctl().visible())
                && app.is_showing(app.parent_form(id).unwrap_or(id))
            {
                let (lo, hi) = (pb.min(), pb.max());
                if hi > lo {
                    pct = Some(
                        (((pb.position() - lo) as f64 / (hi - lo) as f64) * 100.0)
                            .round()
                            .clamp(0.0, 100.0) as u8,
                    );
                    break;
                }
            }
        }
        self.host.set_progress(pct);
    }

    /// The pointer, the focus and the clock as the painter of `g`'s controls sees them.
    fn skin_for(&self, app: &App, g: &Geo) -> skin::Skin {
        let (col, row) = self.last_cell;
        let on_form = matches!(self.hit(app, col, row), Some(Hit::Client(h)) if h.form == g.form)
            && Self::accepts_input(app, g.form);
        let under = on_form
            .then(|| {
                app.control_at_pos(g.form, Self::client_px(app, g, col, row))
                    .map(|(id, _)| id)
            })
            .flatten();
        skin::Skin {
            pointer: on_form.then_some((col - g.client.0, row - g.client.1)),
            under,
            pressed: self.press_target.filter(|_| self.pressed.is_some()),
            focused: app.focused(),
            tick: skin::tick(),
        }
    }

    /// Buttons under the pointer are lightened, a pressed one is shown in reverse.  (The Textual skins draw these
    /// states themselves.)
    fn state_pass(&self, app: &App, g: &Geo, cg: &mut Grid) {
        if self.textual() {
            return;
        }
        let (col, row) = self.last_cell;
        if !Geo::contains(g.client, col, row) || !Self::accepts_input(app, g.form) {
            return;
        }
        let p = Self::client_px(app, g, col, row);
        let Some((id, _)) = app.control_at_pos(g.form, p) else {
            return;
        };
        let target = self.press_target.filter(|_| self.pressed.is_some());
        if target.is_some_and(|t| t != id) {
            return;
        }
        let Some(c) = app.control(id) else { return };
        if !["Button", "BitBtn", "CheckBox", "Toggle", "Chip"]
            .iter()
            .any(|k| c.class_name().contains(k))
            || !app.is_enabled(id)
        {
            return;
        }
        // A button is a face that takes the accent while it is pressed; a check box or a radio button only tints.
        let face = matches!(c.class_name(), "Button" | "BitBtn" | "SpeedButton" | "Chip");
        let accent = skin::accent();
        let o = app.client_to_form(id, Point::new(0, 0));
        let (c0, r0, c1, r1) =
            snap_cells(Rect::bounds(o.x, o.y, c.ctl().width(), c.ctl().height()));
        for r in r0..r1 {
            for cc in c0..c1 {
                if let Some(cell) = cg.get_mut(cc, r) {
                    if target.is_some() && face {
                        cell.bg = accent.mix(Rgb(0, 0, 0), 0.20);
                        cell.fg = skin::readable(cell.bg);
                    } else if target.is_some() {
                        cell.bg = cell.bg.mix(accent, 0.30);
                    } else if cell.bg.lum() > 140 {
                        cell.bg = cell.bg.mix(Rgb(255, 255, 255), 0.35);
                    } else {
                        cell.bg = cell.bg.mix(Rgb(255, 255, 255), 0.16);
                    }
                }
            }
        }
    }

    fn present(&mut self) {
        let grid = self.screen.clone();
        self.host.present(&grid, self.cursor);
    }

    // ----- overlays -----

    /// Shows `overlay` over the screen and runs a small event loop until it is finished.  `false` when the
    /// application is ending.
    fn run_overlay(&mut self, overlay: &mut dyn Overlay) -> bool {
        let mut base = self.screen.clone();
        let mut idle = 0;
        loop {
            let mut g = base.clone();
            // Menus and message boxes are a level above the screen, as windows are.
            theme::scope(self.cfg.theme, 1, || overlay.paint(&mut g));
            self.host.present(&g, None);
            if overlay.finished() {
                break;
            }
            let mut evs = Vec::new();
            self.host.pump(Some(Duration::from_millis(100)), &mut evs);
            if evs.is_empty() {
                if self.host.unattended() {
                    idle += 1;
                    if idle > 2 {
                        break;
                    }
                }
                continue;
            }
            idle = 0;
            for ev in evs {
                match ev {
                    TermEvent::Quit => {
                        self.pending.push(InputEvent::Quit);
                        return false;
                    }
                    TermEvent::Resize { cols, rows } => {
                        // A resize does not answer the overlay (XPLAT-02).
                        self.resize(cols, rows);
                        self.dirty = true;
                        base = self.screen.clone();
                        overlay.set_screen((self.cols, self.rows));
                    }
                    TermEvent::Key { release: true, .. } => {}
                    TermEvent::Key { key, shift, ch, .. } => overlay.key(key, shift, ch),
                    TermEvent::Mouse { kind, col, row, .. } => overlay.mouse(kind, col, row),
                    TermEvent::Paste(s) => s
                        .chars()
                        .for_each(|c| overlay.key(VirtualKey(0), ShiftState::empty(), Some(c))),
                    TermEvent::Focus(_) => {}
                }
                if overlay.finished() {
                    break;
                }
            }
        }
        self.dirty = true;
        true
    }

    // ----- input -----

    fn resize(&mut self, cols: usize, rows: usize) {
        self.cols = cols.max(1) as i32;
        self.rows = rows.max(1) as i32;
        let pal = Pal::get();
        self.screen = Grid::new(
            self.cols as usize,
            self.rows as usize,
            Cell::blank(pal.text, pal.work),
        );
        // Windows come back inside the screen.
        let (c, r) = (self.cols, self.rows);
        for s in self.forms.values_mut() {
            if s.framed || s.placed {
                let (ow, oh) = (
                    s.ccols + if s.framed { 2 } else { 0 },
                    s.crows + s.menu as i32 + if s.framed { 2 } else { 0 },
                );
                s.col = s.col.clamp(0, (c - ow).max(0));
                s.row = s.row.clamp(0, (r - oh).max(0));
            }
            s.forced = None;
        }
        self.dirty = true;
    }

    fn hit(&self, app: &App, col: i32, row: i32) -> Option<Hit> {
        for g in self.geo(app).into_iter().rev() {
            if !Geo::contains(g.outer, col, row) {
                continue;
            }
            if Geo::contains(g.client, col, row) {
                return Some(Hit::Client(g));
            }
            if let Some((r, c0)) = g.close_cell(self.cols)
                && row == r
                && (c0..c0 + 3).contains(&col)
            {
                return Some(Hit::Close(g));
            }
            if g.footer_row == Some(row) {
                return Some(Hit::Footer(
                    g,
                    Self::footer_items(app, g.form, self.cols)
                        .iter()
                        .position(|i| col >= i.c0 && col < i.c1),
                ));
            }
            if g.menu_row == Some(row) {
                let items = Self::bar_items(app, g.form, g.client.0, g.bar_width(self.cols));
                return Some(match items.iter().position(|i| col >= i.c0 && col < i.c1) {
                    Some(i) => Hit::Menu(g, i),
                    None => Hit::Border(g),
                });
            }
            if g.framed && row == g.outer.1 {
                return Some(
                    if col >= g.outer.0 + g.outer.2 - 4 && col < g.outer.0 + g.outer.2 - 1 {
                        Hit::Close(g)
                    } else {
                        Hit::Title(g)
                    },
                );
            }
            return Some(Hit::Border(g));
        }
        None
    }

    /// A cell of `g`'s client area as a point in the form's client space (the left part of the cell: a click on a
    /// character puts the caret before it).
    fn client_px(app: &App, g: &Geo, col: i32, row: i32) -> Point {
        let (x0, y0) = ((col - g.client.0) * CELL.cx, (row - g.client.1) * CELL.cy);
        let base = Point::new(x0 + 2, y0 + CELL.cy / 2);
        let splitter = |p: Point| {
            app.control_at_pos(g.form, p)
                .and_then(|(id, _)| app.control(id))
                .is_some_and(|c| c.class_name() == "Splitter")
        };
        // A splitter is a few pixels thin and drawn as one cell line: any pixel of the cell grabs it.
        let along_x = (0..CELL.cx)
            .step_by(2)
            .map(|dx| Point::new(x0 + dx, base.y));
        let along_y = (0..CELL.cy)
            .step_by(4)
            .map(|dy| Point::new(base.x, y0 + dy));
        std::iter::once(base)
            .chain(along_x)
            .chain(along_y)
            .find(|p| splitter(*p))
            .unwrap_or(base)
    }

    /// Whether `form` may take input: not behind a modal form.
    fn accepts_input(app: &App, form: ComponentId) -> bool {
        app.modal_forms().last().is_none_or(|m| *m == form)
    }

    fn mouse_button(
        &mut self,
        form: ComponentId,
        button: MouseButton,
        down: bool,
        pos: Point,
        cell: (i32, i32),
    ) {
        let shift = self.shift;
        if down {
            let now = Instant::now();
            let double = button == MouseButton::Left
                && self.last_click.is_some_and(|(t, c)| {
                    now.duration_since(t) < Duration::from_millis(450) && c == cell
                });
            self.last_click = if double { None } else { Some((now, cell)) };
            self.pending.push(InputEvent::MouseDown {
                form,
                button,
                shift,
                pos,
            });
            if double {
                self.pending.push(InputEvent::DblClick { form, pos });
            }
            self.pressed = Some((form, button));
        } else {
            self.pending.push(InputEvent::MouseUp {
                form,
                button,
                shift,
                pos,
            });
            self.pressed = None;
        }
    }

    fn translate(&mut self, app: &App, ev: TermEvent) {
        match ev {
            TermEvent::Quit => {
                if !self.quit_sent {
                    self.quit_sent = true;
                    self.pending.push(InputEvent::Quit);
                }
            }
            TermEvent::Focus(f) => {
                self.pending.push(InputEvent::AppActivate(f));
                self.dirty = true;
            }
            TermEvent::Resize { cols, rows } => {
                self.resize(cols, rows);
                self.fit_base_form(app);
            }
            TermEvent::Paste(text) => {
                // Pasted paths of existing files are files dropped on the window.
                let files = dropped_paths(&text);
                if !files.is_empty()
                    && let Some(form) = self.order.last().copied()
                {
                    let pos = self
                        .geo(app)
                        .into_iter()
                        .find(|g| g.form == form)
                        .map_or(Point::default(), |g| {
                            Self::client_px(app, &g, self.last_cell.0, self.last_cell.1)
                        });
                    self.pending
                        .push(InputEvent::DropFiles { form, files, pos });
                    return;
                }
                // Pasting is Ctrl+V on the pasted text: the control inserts it as its own paste does (no
                // auto-indent per line, one undo step), and Ctrl+V itself may never arrive (a terminal keeps it).
                self.clipboard = text;
                let (key, shift) = (
                    VirtualKey::from_char('V'),
                    ShiftState::of(&[ShiftKey::Ctrl]),
                );
                self.pending.push(InputEvent::KeyDown { key, shift });
                self.pending.push(InputEvent::KeyUp { key, shift });
            }
            TermEvent::Key {
                key,
                shift,
                ch,
                release,
            } => {
                let leading = !release && std::mem::take(&mut self.leader);
                self.dirty |= leading;
                let (key, shift, ch) = match keyfall::fold(key, shift, leading) {
                    keyfall::Keyed::Pass(k, s) => (k, s, ch),
                    keyfall::Keyed::Leader => {
                        self.leader |= !release;
                        self.dirty = true;
                        return;
                    }
                    keyfall::Keyed::Stands(k, s) => (k, s, None),
                    keyfall::Keyed::Cancel(true) => return,
                    keyfall::Keyed::Cancel(false) => (key, shift, ch),
                };
                self.shift = shift;
                if release {
                    if key != VirtualKey(0) {
                        self.pending.push(InputEvent::KeyUp { key, shift });
                    }
                    return;
                }
                let ctrl = shift.contains(ShiftKey::Ctrl);
                let alt = shift.contains(ShiftKey::Alt);
                // Ctrl+Q closes the top window (Alt+F4 does where the terminal passes it).
                if (ctrl && key == VirtualKey::from_char('Q')) || (alt && key == VirtualKey(0x73)) {
                    match self.order.last() {
                        Some(f) => self.pending.push(InputEvent::CloseRequest(*f)),
                        None => self.pending.push(InputEvent::Quit),
                    }
                    return;
                }
                // The menu key and Shift+F10 open the context menu where the pointer is.
                if (key == VirtualKey(0x5D)
                    || (key == VirtualKey(0x79) && shift.contains(ShiftKey::Shift)))
                    && !ctrl
                    && !alt
                {
                    let (col, row) = self.last_cell;
                    self.mouse(app, MouseKind::Down(MouseButton::Right), col, row);
                    self.mouse(app, MouseKind::Up(MouseButton::Right), col, row);
                    return;
                }
                // Ctrl+C closes the top window too, unless something has a use for it: a control that edits text
                // (copy), or a menu that binds it.
                if ctrl
                    && !alt
                    && !shift.contains(ShiftKey::Shift)
                    && key == VirtualKey::from_char('C')
                    && !self.ctrl_c_is_taken(app)
                {
                    match self.order.last() {
                        Some(f) => self.pending.push(InputEvent::CloseRequest(*f)),
                        None => self.pending.push(InputEvent::Quit),
                    }
                    return;
                }
                // Menu bar: F10, or Alt and a letter.
                if let Some(form) = self.order.last().copied().filter(|f| {
                    self.forms.get(f).is_some_and(|s| s.menu) && Self::accepts_input(app, *f)
                }) {
                    if key == VirtualKey(0x79) && !ctrl && !alt {
                        self.open_bar_menu(app, form, 0, true, None);
                        return;
                    }
                    if alt
                        && !ctrl
                        && let Some(c) = ch.map(|c| c.to_ascii_lowercase())
                    {
                        let g = self.geo(app).into_iter().find(|g| g.form == form);
                        let items = g
                            .map(|g| Self::bar_items(app, form, g.client.0, g.bar_width(self.cols)))
                            .unwrap_or_default();
                        // A menu under the `»` is found by the letter inside the opened overflow menu.
                        let shown = items.iter().filter(|it| !it.more).count();
                        let under_more = Self::menu_of(app, form).is_some_and(|m| {
                            let tops = app.menu_entries(m).into_iter().filter(|e| e.depth == 0);
                            tops.skip(shown).any(|e| ui::accel_of(app, e.id) == Some(c))
                        });
                        let at = items.iter().position(|it| it.accel == Some(c)).or_else(|| {
                            under_more
                                .then(|| items.iter().position(|it| it.more))
                                .flatten()
                        });
                        if let Some(i) = at {
                            self.open_bar_menu(app, form, i, true, Some(c));
                            return;
                        }
                    }
                }
                if key != VirtualKey(0) {
                    self.pending.push(InputEvent::KeyDown { key, shift });
                }
                if let Some(c) = ch.filter(|c| !ctrl && !alt && !c.is_control()) {
                    self.pending.push(InputEvent::KeyPress(c));
                }
            }
            TermEvent::Mouse {
                kind,
                col,
                row,
                shift,
            } => {
                self.shift = shift;
                self.last_cell = (col, row);
                self.mouse(app, kind, col, row);
            }
        }
    }

    fn mouse(&mut self, app: &App, kind: MouseKind, col: i32, row: i32) {
        if matches!(kind, MouseKind::Move | MouseKind::Drag(_)) {
            self.dirty = true;
        }
        if self.thumb_mouse(app, kind, col, row) {
            return;
        }
        match kind {
            MouseKind::Down(button) => {
                self.hint = None;
                match self.hit(app, col, row) {
                    None => {}
                    Some(Hit::Client(g)) => {
                        if !Self::accepts_input(app, g.form) {
                            self.host.bell();
                            return;
                        }
                        self.raise(g.form);
                        let pos = Self::client_px(app, &g, col, row);
                        self.pending.push(InputEvent::MouseMove {
                            form: g.form,
                            shift: self.shift,
                            pos,
                        });
                        self.press_target = app.control_at_pos(g.form, pos).map(|(id, _)| id);
                        self.dirty = true;
                        self.mouse_button(g.form, button, true, pos, (col, row));
                    }
                    Some(Hit::Menu(g, i)) => {
                        if Self::accepts_input(app, g.form) && button == MouseButton::Left {
                            self.raise(g.form);
                            self.open_bar_menu(app, g.form, i, false, None);
                        }
                    }
                    Some(Hit::Close(g)) => {
                        if Self::accepts_input(app, g.form) {
                            self.pending.push(InputEvent::CloseRequest(g.form));
                        }
                    }
                    Some(Hit::Title(g)) => {
                        if Self::accepts_input(app, g.form) {
                            self.raise(g.form);
                            self.drag = Some(Drag {
                                form: g.form,
                                dx: col - g.outer.0,
                                dy: row - g.outer.1,
                            });
                        }
                    }
                    Some(Hit::Border(g)) if Self::accepts_input(app, g.form) => self.raise(g.form),
                    Some(Hit::Border(_)) => {}
                    Some(Hit::Footer(g, Some(i)))
                        if Self::accepts_input(app, g.form) && button == MouseButton::Left =>
                    {
                        if let Some(act) = Self::footer_items(app, g.form, self.cols)
                            .get(i)
                            .map(|it| it.act)
                        {
                            self.footer_act(app, g.form, act);
                        }
                    }
                    Some(Hit::Footer(..)) => {}
                }
            }
            MouseKind::Up(button) => {
                if let Some(d) = self.drag.take() {
                    if let (Some(s), Some(c)) = (self.forms.get(&d.form), app.control(d.form)) {
                        let (w, h) = (c.ctl().width(), c.ctl().height());
                        self.pending.push(InputEvent::WindowMoved {
                            form: d.form,
                            bounds: Rect::bounds(
                                (s.col + 1) * CELL.cx,
                                (s.row + 1) * CELL.cy,
                                w,
                                h,
                            ),
                        });
                    }
                    return;
                }
                if let Some((form, _)) = self.pressed
                    && let Some(g) = self.geo(app).into_iter().find(|g| g.form == form)
                {
                    let pos = Self::client_px(app, &g, col, row);
                    self.mouse_button(form, button, false, pos, (col, row));
                }
                self.press_target = None;
                self.dirty = true;
            }
            MouseKind::Drag(_) | MouseKind::Move => {
                if let Some(d) = &self.drag {
                    let (form, dx, dy) = (d.form, d.dx, d.dy);
                    let (cols, rows) = (self.cols, self.rows);
                    if let Some(s) = self.forms.get_mut(&form) {
                        let (ow, oh) = (
                            s.ccols + if s.framed { 2 } else { 0 },
                            s.crows + s.menu as i32 + if s.framed { 2 } else { 0 },
                        );
                        s.col = (col - dx).clamp(0, (cols - ow).max(0));
                        s.row = (row - dy).clamp(0, (rows - oh).max(0));
                        self.dirty = true;
                    }
                    return;
                }
                if let Some((form, _)) = self.pressed {
                    if let Some(g) = self.geo(app).into_iter().find(|g| g.form == form) {
                        self.pending.push(InputEvent::MouseMove {
                            form,
                            shift: self.shift,
                            pos: Self::client_px(app, &g, col, row),
                        });
                    }
                    return;
                }
                match self.hit(app, col, row) {
                    Some(Hit::Client(g)) if Self::accepts_input(app, g.form) => {
                        let shape = app
                            .control_at_pos(g.form, Self::client_px(app, &g, col, row))
                            .and_then(|(id, _)| app.control(id).map(|c| c.ctl().cursor()))
                            .unwrap_or(Cursor::Default);
                        self.host.set_pointer(pointer_name(shape));
                        if self.hover.is_some_and(|h| h != g.form)
                            && let Some(h) = self.hover
                        {
                            self.pending.push(InputEvent::MouseMove {
                                form: h,
                                shift: self.shift,
                                pos: Point::new(-100000, -100000),
                            });
                        }
                        self.hover = Some(g.form);
                        self.pending.push(InputEvent::MouseMove {
                            form: g.form,
                            shift: self.shift,
                            pos: Self::client_px(app, &g, col, row),
                        });
                    }
                    _ => {
                        if let Some(h) = self.hover.take() {
                            self.pending.push(InputEvent::MouseMove {
                                form: h,
                                shift: self.shift,
                                pos: Point::new(-100000, -100000),
                            });
                        }
                    }
                }
            }
            MouseKind::Wheel { dx, dy } => {
                if dy == 0 && dx != 0 {
                    if let Some(Hit::Client(g)) = self.hit(app, col, row)
                        && Self::accepts_input(app, g.form)
                    {
                        let p = Self::client_px(app, &g, col, row);
                        if let Some((target, local)) = app.control_at_pos(g.form, p) {
                            self.pending.push(InputEvent::Message(
                                target,
                                Message::MouseWheelHorz(MouseWheelArgs {
                                    shift: self.shift,
                                    delta: dx * 120,
                                    pos: local,
                                    handled: false,
                                }),
                            ));
                        }
                    }
                    return;
                }
                if dy == 0 {
                    return;
                }
                if let Some(Hit::Client(g)) = self.hit(app, col, row)
                    && Self::accepts_input(app, g.form)
                {
                    let p = Self::client_px(app, &g, col, row);
                    if let Some((target, local)) = app.control_at_pos(g.form, p) {
                        self.pending.push(InputEvent::Message(
                            target,
                            Message::MouseWheel(MouseWheelArgs {
                                shift: self.shift,
                                delta: dy * 120,
                                pos: local,
                                handled: false,
                            }),
                        ));
                    }
                }
            }
        }
    }

    fn pump_host(&mut self, app: &App, timeout: Option<Duration>) {
        let mut evs = Vec::new();
        self.host.pump(timeout, &mut evs);
        for ev in evs {
            self.translate(app, ev);
        }
    }

    /// The text for the terminal's title: the base form's caption, else the application's title.
    fn wanted_title(&self, app: &App) -> String {
        self.base_form(app)
            .and_then(|f| app.control(f).map(|c| c.ctl().caption().to_string()))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.app_title.clone())
    }
}

/// The CSS cursor name (`OSC 22`) of a cursor.
fn pointer_name(c: Cursor) -> &'static str {
    match c {
        Cursor::IBeam => "text",
        Cursor::HandPoint => "pointer",
        Cursor::HourGlass | Cursor::AppStart | Cursor::SqlWait => "wait",
        Cursor::Cross => "crosshair",
        Cursor::No | Cursor::NoDrop => "not-allowed",
        Cursor::SizeAll => "move",
        Cursor::SizeNS | Cursor::VSplit => "ns-resize",
        Cursor::SizeWE | Cursor::HSplit => "ew-resize",
        Cursor::SizeNESW => "nesw-resize",
        Cursor::SizeNWSE => "nwse-resize",
        Cursor::Help => "help",
        Cursor::Drag | Cursor::MultiDrag => "grabbing",
        _ => "default",
    }
}

/// The files named by pasted text: one per line or several quoted, `file://` addresses decoded; empty unless every
/// one exists (so ordinary pasted text is typed).
pub fn dropped_paths(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut tokens = Vec::new();
        if line.starts_with('"') || line.starts_with('\'') {
            let mut rest = line;
            while let Some(q) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
                match rest[1..].find(q) {
                    Some(end) => {
                        tokens.push(rest[1..1 + end].to_string());
                        rest = rest[end + 2..].trim_start();
                    }
                    None => return Vec::new(),
                }
            }
            if !rest.is_empty() {
                return Vec::new();
            }
        } else {
            tokens.push(line.to_string());
        }
        for t in tokens {
            let path = match t.strip_prefix("file://") {
                Some(u) => {
                    let u = u.strip_prefix("localhost").unwrap_or(u);
                    let u = if u.len() > 2 && u.starts_with('/') && u.as_bytes()[2] == b':' {
                        &u[1..]
                    } else {
                        u
                    };
                    let windows_path = u.len() > 2 && u.as_bytes()[1] == b':';
                    let mut out = Vec::new();
                    let b = u.as_bytes();
                    let mut i = 0;
                    while i < b.len() {
                        // Decoded on bytes: a `%` before a multi-byte character is not a boundary (XPLAT-16).
                        if b[i] == b'%'
                            && i + 2 < b.len()
                            && let (Some(h), Some(l)) = (
                                (b[i + 1] as char).to_digit(16),
                                (b[i + 2] as char).to_digit(16),
                            )
                        {
                            out.push((h * 16 + l) as u8);
                            i += 3;
                        } else {
                            out.push(b[i]);
                            i += 1;
                        }
                    }
                    let p = String::from_utf8_lossy(&out).to_string();
                    if windows_path {
                        p.replace('/', "\\")
                    } else {
                        p
                    }
                }
                None => t,
            };
            // Only absolute names are drops; a pasted `src` or `README.md` is text (XPLAT-16).
            let p = std::path::Path::new(&path);
            if !p.is_absolute() || !p.exists() {
                return Vec::new();
            }
            found.push(path);
        }
    }
    found
}

/// A shortcut as the footer shows it: `Ctrl+S` is `^S`, `Shift` and `Alt` stay words.
fn footer_key(shortcut: &str) -> String {
    keyfall::shown(shortcut).replace("Ctrl+", "^")
}

fn text_width_of(s: &str) -> i32 {
    cell::text_width(s) as i32
}

impl Widgetset for TuiWidgetset {
    fn name(&self) -> &'static str {
        "tui"
    }

    fn init(&mut self) -> ScreenInfo {
        let (c, r) = self.host.size();
        self.resize(c, r);
        ScreenInfo {
            width: self.cols * CELL.cx,
            height: self.rows * CELL.cy,
            pixels_per_inch: 96,
        }
    }

    fn cell_size(&self) -> Option<Size> {
        Some(CELL)
    }

    fn unattended(&self) -> bool {
        self.host.unattended()
    }

    fn poll_events(&mut self, app: &App, out: &mut Vec<InputEvent>) {
        self.pump_host(app, Some(Duration::ZERO));
        out.append(&mut self.pending);
    }

    fn wait_event(&mut self, app: &App, timeout: Option<Duration>) {
        if !self.pending.is_empty() {
            return;
        }
        self.pump_host(app, Some(timeout.unwrap_or(Duration::from_millis(500))));
    }

    fn terminate(&mut self) {
        self.host.terminate();
    }

    fn waker(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        self.host.waker()
    }

    fn set_app_title(&mut self, title: &str) {
        self.app_title = title.to_string();
        self.dirty = true;
    }

    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let h = NativeHandle(self.next_handle);
        self.next_handle += 1;
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
        {
            self.names.push((c.name().to_string(), id));
        }
        if Self::is_top_form(app, id) {
            let menu = Self::menu_of(app, id).is_some();
            let framed = app
                .form(id)
                .is_none_or(|f| f.form().border_style() != FormBorderStyle::None);
            self.forms.insert(
                id,
                Slot {
                    visible: false,
                    col: 0,
                    row: 0,
                    ccols: 1,
                    crows: 1,
                    menu,
                    framed,
                    placed: false,
                    forced: None,
                },
            );
        }
        h
    }

    fn destroy_handle(&mut self, _app: &App, id: ComponentId, _handle: NativeHandle) {
        self.names.retain(|(_, i)| *i != id);
        if self.forms.remove(&id).is_some() {
            self.order.retain(|f| *f != id);
            self.dirty = true;
        }
        if self.hint.as_ref().is_some_and(|(_, f, _)| *f == id) {
            self.hint = None;
        }
        if self.pressed.is_some_and(|(f, _)| f == id) {
            self.pressed = None;
        }
        if self.hover == Some(id) {
            self.hover = None;
        }
    }

    fn sync_control(&mut self, app: &App, id: ComponentId, dirty: Dirty) {
        self.dirty = true;
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
            && !self.names.iter().any(|(_, i)| *i == id)
        {
            self.names.push((c.name().to_string(), id));
        }
        if !Self::is_top_form(app, id) || !self.forms.contains_key(&id) {
            return;
        }
        if dirty.contains(Dirty::VISIBLE) {
            let visible = app.control(id).is_some_and(|c| c.ctl().visible());
            if let Some(s) = self.forms.get_mut(&id) {
                s.visible = visible;
                s.forced = None;
            }
            self.order.retain(|f| *f != id);
            if visible {
                self.order.push(id);
                self.place_form(app, id);
            }
        }
        if dirty.contains(Dirty::BOUNDS | Dirty::CONTENT | Dirty::VISIBLE)
            && self.base_form(app) != Some(id)
        {
            self.place_form(app, id);
        }
        if dirty.contains(Dirty::CONTENT | Dirty::VISIBLE) {
            let menu = Self::menu_of(app, id).is_some();
            if let Some(s) = self.forms.get_mut(&id) {
                s.menu = menu;
            }
        }
        self.fit_base_form(app);
    }

    fn paint(&mut self, app: &App) {
        if !app.paint_pending_forms().is_empty() {
            self.dirty = true;
        }
        self.fit_base_form(app);
        let title = self.wanted_title(app);
        if title != self.title {
            self.title = title;
            self.host.set_title(&self.title);
        }
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.render(app);
        self.present();
    }

    fn metrics(&self) -> &dyn TextMetrics {
        &CellMetrics
    }

    fn set_focus(&mut self, _app: &App, _id: ComponentId) {
        self.dirty = true;
    }

    fn max_modal_size(&self, _app: &App) -> Option<Size> {
        // The frame takes a cell on each side.
        Some(Size::new(
            (self.cols - 2).max(1) * CELL.cx,
            (self.rows - 2).max(1) * CELL.cy,
        ))
    }

    fn begin_modal(&mut self, _app: &App, _form: ComponentId) {
        self.dirty = true;
    }

    fn end_modal(&mut self, _app: &App, _form: ComponentId) {
        self.dirty = true;
    }

    fn bring_to_front(&mut self, _app: &App, form: ComponentId) {
        if self.forms.get(&form).is_some_and(|s| s.visible) && self.order.last() != Some(&form) {
            self.order.retain(|f| *f != form);
            self.order.push(form);
            self.dirty = true;
        }
    }

    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        let list: Vec<MsgDlgBtn> = buttons.iter().collect();
        let fallback = default
            .or_else(|| list.first().copied())
            .map_or(ModalResult::Cancel, |b| b.modal_result());
        if list.is_empty() {
            return fallback;
        }
        // Closed without an answer (end of input): Cancel/No, never the default (XPLAT-02).
        let dismissed_answer =
            MessageBox::escape_of(&list).map_or(ModalResult::Cancel, |b| b.modal_result());
        let mut mb = MessageBox::new(
            caption,
            message,
            dlg_type,
            list,
            default,
            (self.cols, self.rows),
            self.style(),
        );
        let alive = self.run_overlay(&mut mb);
        // Unattended runs (tests) that simply idle out keep the default answer.
        let dismissed = if alive && self.host.unattended() {
            fallback
        } else {
            dismissed_answer
        };
        mb.result().map_or(dismissed, |b| b.modal_result())
    }

    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        form: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        let g = self.geo(app).into_iter().find(|g| g.form == form)?;
        let at = (
            g.client.0 + pos.x.div_euclid(CELL.cx),
            g.client.1 + pos.y.div_euclid(CELL.cy),
        );
        self.popup_at(app, menu, at)
    }

    fn show_popup_menu_at(
        &mut self,
        app: &App,
        menu: ComponentId,
        pos: Point,
    ) -> Option<ComponentId> {
        self.popup_at(
            app,
            menu,
            (pos.x.div_euclid(CELL.cx), pos.y.div_euclid(CELL.cy)),
        )
    }

    fn show_hint(&mut self, app: &App, text: Option<&str>, form: ComponentId, pos: Point) {
        let new = text.map(|t| (t.to_string(), form, app.hint_anchor(pos)));
        if new != self.hint {
            self.hint = new;
            self.dirty = true;
        }
    }

    fn file_dialog(&mut self, _app: &App, params: &FileDialogParams) -> Option<Vec<String>> {
        let mut b = filebrowser::FileBrowser::new(params, (self.cols, self.rows), self.style());
        self.run_overlay(&mut b);
        b.result()
    }

    fn select_folder(
        &mut self,
        _app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        let mut p = folderpicker::FolderPicker::new(params, (self.cols, self.rows), self.style());
        self.run_overlay(&mut p);
        p.result()
    }

    fn color_dialog(&mut self, _app: &App, initial: Color) -> Option<Color> {
        let (r, g, b) = initial.to_rgb_default();
        let mut p = Prompt::new(
            "Color",
            "Color (#RRGGBB):",
            &format!("#{r:02X}{g:02X}{b:02X}"),
            (self.cols, self.rows),
            self.style(),
        );
        self.run_overlay(&mut p);
        let t = p.result()?;
        let h = t.trim().trim_start_matches('#');
        (h.len() == 6)
            .then(|| u32::from_str_radix(h, 16).ok())
            .flatten()
            .map(|v| Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    fn clipboard_text(&mut self) -> Option<String> {
        Some(self.clipboard.clone())
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        self.clipboard = text.to_string();
        self.host.set_clipboard(text);
        true
    }

    fn set_screen_cursor(&mut self, _app: &App, cursor: Option<Cursor>) {
        self.host
            .set_pointer(pointer_name(cursor.unwrap_or(Cursor::Default)));
    }

    fn tray_balloon(
        &mut self,
        _app: &App,
        _id: ComponentId,
        title: &str,
        text: &str,
        _flags: crate::trayicon::BalloonFlags,
        _timeout_ms: u32,
    ) {
        self.host.notify(title, text);
    }

    fn cursor_pos(&self) -> Option<Point> {
        Some(Point::new(
            self.last_cell.0 * CELL.cx + CELL.cx / 2,
            self.last_cell.1 * CELL.cy + CELL.cy / 2,
        ))
    }

    fn key_pressed(&self, key: VirtualKey) -> Option<bool> {
        match key {
            VirtualKey::SHIFT => Some(self.shift.contains(ShiftKey::Shift)),
            VirtualKey::CONTROL => Some(self.shift.contains(ShiftKey::Ctrl)),
            VirtualKey(0x12) => Some(self.shift.contains(ShiftKey::Alt)),
            _ => None,
        }
    }

    fn client_origin(&self, app: &App, id: ComponentId) -> Option<Point> {
        let g = self.geo(app).into_iter().find(|g| g.form == id)?;
        Some(Point::new(g.client.0 * CELL.cx, g.client.1 * CELL.cy))
    }

    /// The terminal's background, else dark: what the skins paint when the terminal does not say (`theme::is_dark`),
    /// so the programs' own light/dark choices (the IDE's panel colors) agree with it.
    fn dark_mode(&self) -> Option<bool> {
        self.host.dark_mode().or(Some(true))
    }

    fn native_controls(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

impl TuiWidgetset {
    fn popup_at(&mut self, app: &App, menu: ComponentId, at: (i32, i32)) -> Option<ComponentId> {
        let entries = app.menu_entries(menu);
        let items = ui::parse_items(app, &entries, &mut 0, 0);
        if items.is_empty() {
            return None;
        }
        let mut ov = MenuOverlay::new(
            items,
            at.0,
            at.1,
            (self.cols, self.rows),
            false,
            false,
            self.style(),
        );
        self.run_overlay(&mut ov);
        ov.chosen()
    }
}
