//! The terminal's own look of the controls: what is drawn over a control after it painted itself.
//!
//! The controls paint their character-cell forms (the text widgetset's heritage: `[x]`, `^ v` arrows, `[----]`).  The
//! tree painter calls [`Canvas::control_painted`] after each control, and [`CellCanvas`] answers it here: the cell
//! forms are redrawn as a terminal can show them (thin tracks, a knob, pills, a braille spinner), and the control
//! under the pointer gets its hover, pressed and unfocused-selection colors.  Everything is cells: a hover repaint
//! changes the background of a row, and the diff encoder writes only that.

use super::canvas::{
    CELL, CellCanvas, CellMetrics, FrameStyle, box_glyph, box_mask, rgb_of, snap_cells,
};
use super::cell::*;
use super::theme;
use crate::app::App;
use crate::component::ComponentId;
use crate::types::{Color, Rect};

/// What the painter needs to know about the pointer, the keyboard focus and the clock.
#[derive(Clone, Debug, Default)]
pub struct Skin {
    /// The pointer, as a cell of the form being painted.
    pub pointer: Option<(i32, i32)>,
    /// The innermost control under the pointer.
    pub under: Option<ComponentId>,
    /// The control the mouse button is down on.
    pub pressed: Option<ComponentId>,
    /// The control with the keyboard focus.
    pub focused: Option<ComponentId>,
    /// Animation frame (about 10 a second).
    pub tick: u64,
}

/// The braille spinner of an `ActivityIndicator` and the circular progress forms.
pub const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// The animation frame: the time in tenths of a second since the first call.
pub fn tick() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
        / 100
}

fn prop(app: &App, id: ComponentId, name: &str) -> Option<crate::reflect::Value> {
    app.get_dyn(id)?.get_path(name)
}
fn pint(app: &App, id: ComponentId, name: &str) -> Option<i64> {
    prop(app, id, name).and_then(|v| v.as_int())
}
fn pfloat(app: &App, id: ComponentId, name: &str) -> Option<f64> {
    prop(app, id, name).and_then(|v| v.as_float().or_else(|| v.as_int().map(|i| i as f64)))
}
fn pbool(app: &App, id: ComponentId, name: &str) -> bool {
    prop(app, id, name)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
fn pstr(app: &App, id: ComponentId, name: &str) -> String {
    prop(app, id, name).map(|v| v.to_text()).unwrap_or_default()
}

/// A background one step lighter (a dark one) or darker (a light one): the hover of a row.
pub fn hot(c: Rgb) -> Rgb {
    if c.lum() > 140 {
        c.mix(Rgb(0, 0, 0), 0.07)
    } else {
        c.mix(Rgb(255, 255, 255), 0.10)
    }
}

/// Black or white, whichever reads on `bg`.
pub fn readable(bg: Rgb) -> Rgb {
    if bg.lum() > 150 {
        Rgb(20, 20, 20)
    } else {
        Rgb(250, 250, 250)
    }
}

pub(super) fn accent() -> Rgb {
    rgb_of(Color::HIGHLIGHT)
}
fn text() -> Rgb {
    rgb_of(Color::WINDOW_TEXT)
}

type Cells = (i32, i32, i32, i32);

impl CellCanvas<'_> {
    fn rich(&self) -> bool {
        self.fancy && self.unicode
    }

    fn bg_at(&self, col: i32, row: i32) -> Rgb {
        self.grid
            .get(col, row)
            .map_or(rgb_of(Color::BTN_FACE), |c| c.bg)
    }

    /// Sets a whole cell (clipped).
    fn set(&mut self, col: i32, row: i32, ch: char, fg: Rgb, bg: Rgb, attrs: u8) {
        if self.in_clip(col, row) {
            self.put_cell(
                col,
                row,
                Cell {
                    ch,
                    fg,
                    bg,
                    attrs,
                    width: 1,
                    link: 0,
                    ul: None,
                },
            );
        }
    }

    /// A glyph over the background that is there.
    fn mark(&mut self, col: i32, row: i32, ch: char, fg: Rgb, attrs: u8) {
        if self.in_clip(col, row) {
            self.grid.put(col, row, ch, fg, attrs);
        }
    }

    /// Blanks the cells on `bg`.
    fn wipe(&mut self, (c0, r0, c1, r1): Cells, bg: Rgb) {
        for r in r0..r1 {
            for c in c0..c1 {
                self.set(c, r, ' ', text(), bg, 0);
            }
        }
    }

    /// Changes the colors of the cells, keeping their glyphs.
    fn recolor(&mut self, (c0, r0, c1, r1): Cells, f: &mut dyn FnMut(&mut Cell)) {
        for r in r0..r1 {
            for c in c0..c1 {
                if self.in_clip(c, r)
                    && let Some(cell) = self.grid.get_mut(c, r)
                {
                    f(cell);
                }
            }
        }
    }

    /// Text on a row from `col`, in `fg` over the background there; the columns used.
    fn put_text(&mut self, col: i32, row: i32, s: &str, fg: Rgb, attrs: u8, max: i32) -> i32 {
        let mut x = 0;
        for ch in s.chars() {
            let w = char_width(ch) as i32;
            if w == 0 {
                continue;
            }
            if x + w > max {
                break;
            }
            if self.in_clip(col + x, row) && (w == 1 || self.in_clip(col + x + 1, row)) {
                self.grid.put(col + x, row, ch, fg, attrs);
            }
            x += w;
        }
        x
    }

    fn is_hot(sk: &Skin, id: ComponentId) -> bool {
        sk.under == Some(id)
    }

    /// The pointer cell, when it is over this control.
    fn pointer_in(sk: &Skin, id: ComponentId, (c0, r0, c1, r1): Cells) -> Option<(i32, i32)> {
        sk.pointer
            .filter(|&(c, r)| sk.under == Some(id) && c >= c0 && c < c1 && r >= r0 && r < r1)
    }

    /// Called by the tree painter after control `id` painted itself.
    pub(super) fn skin_control(&mut self, app: &App, id: ComponentId, bounds: Rect) {
        let Some(sk) = self.skin.clone() else { return };
        if !self.rich() {
            return;
        }
        let Some(ctl) = app.control(id) else { return };
        let cells = snap_cells(bounds);
        let class = ctl.class_name();
        match class {
            "ListBox" | "CheckListBox" | "TreeView" => self.skin_rows(&sk, app, id, cells, None),
            "ListView" => {
                let widths = app
                    .get::<crate::comctrls::ListView>(id)
                    .map(|l| l.column_widths());
                self.skin_rows(&sk, app, id, cells, widths)
            }
            "StringGrid" => self.skin_grid(&sk, app, id, bounds, cells, class),
            "DrawGrid" => self.skin_grid(&sk, app, id, bounds, cells, class),
            "HeaderControl" => self.skin_header(&sk, app, id, cells),
            "PageControl" | "TabControl" | "TabSet" | "TabBar" => {
                self.skin_tabs(&sk, app, id, bounds, cells, class)
            }
            "ScrollBar" => self.skin_scrollbar(&sk, app, id, cells),
            "TrackBar" => self.skin_trackbar(&sk, app, id, cells),
            "ProgressBar" => self.skin_progress(&sk, app, id, cells),
            "ActivityIndicator" => self.skin_spinner(&sk, app, id, cells),
            "Splitter" => self.skin_splitter(&sk, app, id, cells),
            "ToggleSwitch" => self.skin_switch(&sk, app, id, cells),
            "Chip" => self.skin_chip(&sk, app, id, cells),
            "Badge" => self.skin_badge(&sk, app, id, cells),
            "StatusBar" => self.skin_statusbar(&sk, app, id, bounds, cells),
            "ComboBox" => self.skin_combo(&sk, app, id, cells),
            "ToolButton" => {
                // A divider is a rule.
                let line = self.bg_at(cells.0, cells.1).mix(text(), 0.35);
                for r in cells.1..cells.3 {
                    for c in cells.0..cells.2 {
                        if self.grid.get(c, r).is_some_and(|x| x.ch == '|') {
                            self.mark(c, r, '│', line, 0);
                        }
                    }
                }
            }
            c if c.starts_with("Md") => {
                // The pixel shadows and rules the control painted can land on the row next to its cells.
                let (x0, y0, x1, y1) = (
                    bounds.left.div_euclid(CELL.cx),
                    bounds.top.div_euclid(CELL.cy),
                    (bounds.right + CELL.cx - 1).div_euclid(CELL.cx),
                    (bounds.bottom + CELL.cy - 1).div_euclid(CELL.cy),
                );
                for r in y0..y1 {
                    for col in x0..x1 {
                        let outside =
                            col < cells.0 || col >= cells.2 || r < cells.1 || r >= cells.3;
                        if outside
                            && self.in_clip(col, r)
                            && self
                                .grid
                                .get(col, r)
                                .is_some_and(|x| "▀▄▁▔─".contains(x.ch))
                        {
                            let bg = self.bg_at(col, r);
                            self.set(col, r, ' ', text(), bg, 0);
                        }
                    }
                }
                self.skin_material(&sk, app, id, cells, c)
            }
            _ => super::skin_dash::skin(self, &sk, app, id, bounds, cells, class),
        }
        self.skin_standard(&sk, app, id, bounds, cells, class);
        self.skin_data(&sk, app, id, bounds, cells, class);
        if theme::textual() {
            self.skin_textual(&sk, app, id, bounds, cells, class);
        }
    }

    // ----- rows: ListBox, CheckListBox, TreeView, ListView -----

    /// The most common background of the cells.
    fn body_of(&self, (c0, r0, c1, r1): Cells) -> Rgb {
        let mut seen: Vec<(Rgb, usize)> = Vec::new();
        for r in r0..r1 {
            for c in c0..c1 {
                let bg = self.bg_at(c, r);
                match seen.iter_mut().find(|(x, _)| *x == bg) {
                    Some(e) => e.1 += 1,
                    None => seen.push((bg, 1)),
                }
            }
        }
        seen.into_iter()
            .max_by_key(|(_, n)| *n)
            .map_or(text(), |(c, _)| c)
    }

    /// The inside of a control that is framed by box drawing.
    fn inside(&self, (c0, r0, c1, r1): Cells) -> Cells {
        let framed = self
            .grid
            .get(c0, r0)
            .is_some_and(|c| c.ch != ' ' && box_mask(c.ch) != 0);
        if framed && c1 - c0 >= 3 && r1 - r0 >= 3 {
            (c0 + 1, r0 + 1, c1 - 1, r1 - 1)
        } else {
            (c0, r0, c1, r1)
        }
    }

    fn skin_rows(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        cells: Cells,
        columns: Option<Vec<i32>>,
    ) {
        let inner = self.inside(cells);
        let (c0, r0, c1, r1) = inner;
        if c1 <= c0 || r1 <= r0 {
            return;
        }
        let body = self.body_of(inner);
        let sel = accent();
        let focused = sk.focused == Some(id);
        if !focused {
            // A selection in a control that has not the focus is quieter.
            let quiet = sel.mix(body, 0.62);
            self.recolor(inner, &mut |cell| {
                if cell.bg == sel {
                    cell.bg = quiet;
                    cell.fg = readable(quiet);
                }
            });
        }
        // A ListView's header row is a quiet band, and the column under the pointer is lifted.
        let header = columns.is_some()
            && pstr(app, id, "ViewStyle").contains("Report")
            && pbool(app, id, "ShowColumnHeaders");
        if header {
            let band = if theme::textual() {
                theme::tx().panel
            } else {
                body.mix(text(), 0.07)
            };
            self.recolor((c0, r0, c1, r0 + 1), &mut |cell| {
                cell.bg = band;
                cell.attrs |= attr::BOLD;
            });
        }
        let Some((pc, pr)) = Self::pointer_in(sk, id, inner) else {
            return;
        };
        let down = sk.pressed == Some(id);
        if let Some(widths) = columns
            && header
            && pr == r0
        {
            let mut x = c0;
            for w in widths {
                let end = x + ((w + 4) / 8).max(1);
                if pc >= x && pc < end.min(c1) {
                    self.recolor((x, r0, end.min(c1), r0 + 1), &mut |cell| {
                        if down {
                            std::mem::swap(&mut cell.fg, &mut cell.bg);
                        } else {
                            cell.bg = hot(cell.bg);
                        }
                    });
                    return;
                }
                x = end;
            }
            return;
        }
        self.recolor((c0, pr, c1, pr + 1), &mut |cell| {
            if down {
                std::mem::swap(&mut cell.fg, &mut cell.bg);
            } else if cell.bg == body || cell.bg.lum().abs_diff(sel.lum()) < 40 {
                cell.bg = hot(cell.bg);
            }
        });
    }

    // ----- grids -----

    fn skin_grid(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
        class: &str,
    ) {
        let inner = self.inside(cells);
        let body = self.body_of(inner);
        let focused = sk.focused == Some(id);
        let sel = accent();
        if !focused {
            let quiet = sel.mix(body, 0.62);
            self.recolor(inner, &mut |cell| {
                if cell.bg == sel {
                    cell.bg = quiet;
                    cell.fg = readable(quiet);
                }
            });
        }
        let Some((pc, pr)) = Self::pointer_in(sk, id, inner) else {
            return;
        };
        let local = crate::types::Point::new(
            pc * CELL.cx + 2 - bounds.left,
            pr * CELL.cy + CELL.cy / 2 - bounds.top,
        );
        let (cell_at, rect, fixed) = match class {
            "DrawGrid" => match app.get::<crate::grids::DrawGrid>(id) {
                Some(g) => {
                    let at = g.mouse_to_cell(local);
                    (
                        at,
                        at.map(|(c, r)| g.cell_rect(c, r)),
                        at.is_some_and(|(c, r)| r < g.fixed_rows() || c < g.fixed_cols()),
                    )
                }
                None => return,
            },
            _ => match app.get::<crate::grids::StringGrid>(id) {
                Some(g) => {
                    let at = g.mouse_to_cell(local);
                    (
                        at,
                        at.map(|(c, r)| g.cell_rect(c, r)),
                        at.is_some_and(|(c, r)| r < g.fixed_rows() || c < g.fixed_cols()),
                    )
                }
                None => return,
            },
        };
        let (Some(_), Some(rect)) = (cell_at, rect) else {
            return;
        };
        let a = snap_cells(rect.offset(bounds.left, bounds.top));
        let area = (
            a.0.max(inner.0),
            a.1.max(inner.1),
            a.2.min(inner.2),
            a.3.min(inner.3),
        );
        let down = sk.pressed == Some(id);
        self.recolor(area, &mut |cell| {
            if down && fixed {
                std::mem::swap(&mut cell.fg, &mut cell.bg);
            } else if fixed || cell.bg == body {
                cell.bg = hot(cell.bg);
            }
        });
    }

    fn skin_header(&mut self, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
        let Some(h) = app.get::<crate::headerctrl::HeaderControl>(id) else {
            return;
        };
        let line = self.bg_at(cells.0, cells.1).mix(text(), 0.35);
        let mut edge = cells.0;
        for s in h.sections().iter() {
            edge += ((s.width + 4) / 8).max(1);
            for r in cells.1..cells.3 {
                for c in [edge - 1, edge] {
                    if self.grid.get(c, r).is_some_and(|x| x.ch == '|') {
                        self.mark(c, r, '│', line, 0);
                    }
                }
            }
        }
        let Some((pc, _)) = Self::pointer_in(sk, id, cells) else {
            return;
        };
        let down = sk.pressed == Some(id);
        let mut x = cells.0;
        for s in h.sections().iter() {
            let end = x + ((s.width + 4) / 8).max(1);
            if pc >= x && pc < end {
                self.recolor((x, cells.1, end.min(cells.2), cells.3), &mut |cell| {
                    if down {
                        std::mem::swap(&mut cell.fg, &mut cell.bg);
                    } else {
                        cell.bg = hot(cell.bg);
                    }
                });
                return;
            }
            x = end;
        }
    }

    // ----- tab strips -----

    /// The cells of the tabs of a tab strip of `class` painted at `bounds`, and the active one.
    pub(super) fn tab_rects(
        &self,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        class: &str,
    ) -> Option<(Vec<Cells>, Option<usize>)> {
        let (rects, active) = Self::tab_rects_px(app, id, class)?;
        Some((
            rects
                .into_iter()
                .map(|r| snap_cells(r.offset(bounds.left, bounds.top)))
                .collect(),
            active,
        ))
    }

    fn tab_rects_px(app: &App, id: ComponentId, class: &str) -> Option<(Vec<Rect>, Option<usize>)> {
        Some(match class {
            "PageControl" => {
                let p = app.get::<crate::comctrls::PageControl>(id)?;
                let tabs = p.tab_rects(app, &CellMetrics);
                let active = p
                    .active_page()
                    .and_then(|a| tabs.iter().position(|t| t.0 == a));
                (tabs.into_iter().map(|t| t.1).collect(), active)
            }
            "TabControl" => {
                let t = app.get::<crate::comctrls::TabControl>(id)?;
                let font = app.effective_font(id);
                (
                    t.tab_rects(&CellMetrics, &font),
                    usize::try_from(pint(app, id, "TabIndex").unwrap_or(-1)).ok(),
                )
            }
            "TabSet" => {
                let t = app.get::<crate::tabbar::TabSet>(id)?;
                (
                    t.layout_with(app, &CellMetrics)
                        .tabs
                        .into_iter()
                        .flatten()
                        .collect(),
                    usize::try_from(pint(app, id, "TabIndex").unwrap_or(-1)).ok(),
                )
            }
            _ => {
                let t = app.get::<crate::tabbar::TabBar>(id)?;
                (
                    t.layout_with(app, &CellMetrics)
                        .tabs
                        .into_iter()
                        .flatten()
                        .collect(),
                    usize::try_from(t.tab_index()).ok(),
                )
            }
        })
    }

    fn skin_tabs(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        _cells: Cells,
        class: &str,
    ) {
        let (rects, active): (Vec<Rect>, Option<usize>) = match class {
            "PageControl" => match app.get::<crate::comctrls::PageControl>(id) {
                Some(p) => {
                    let tabs = p.tab_rects(app, &CellMetrics);
                    let active = p
                        .active_page()
                        .and_then(|a| tabs.iter().position(|t| t.0 == a));
                    (tabs.into_iter().map(|t| t.1).collect(), active)
                }
                None => return,
            },
            "TabControl" => match app.get::<crate::comctrls::TabControl>(id) {
                Some(t) => {
                    let font = app.effective_font(id);
                    let rects = t.tab_rects(&CellMetrics, &font);
                    (
                        rects,
                        usize::try_from(pint(app, id, "TabIndex").unwrap_or(-1)).ok(),
                    )
                }
                None => return,
            },
            "TabSet" => match app.get::<crate::tabbar::TabSet>(id) {
                Some(t) => (
                    t.layout_with(app, &CellMetrics)
                        .tabs
                        .into_iter()
                        .flatten()
                        .collect(),
                    usize::try_from(pint(app, id, "TabIndex").unwrap_or(-1)).ok(),
                ),
                None => return,
            },
            _ => match app.get::<crate::tabbar::TabBar>(id) {
                Some(t) => (
                    t.layout_with(app, &CellMetrics)
                        .tabs
                        .into_iter()
                        .flatten()
                        .collect(),
                    usize::try_from(t.tab_index()).ok(),
                ),
                None => return,
            },
        };
        let closable = pbool(app, id, "ShowCloseButtons")
            || pbool(app, id, "Closable")
            || pbool(app, id, "CloseButton");
        let acc = accent();
        let pointer = if sk.under == Some(id) {
            sk.pointer
        } else {
            None
        };
        let down = sk.pressed == Some(id);
        for (i, r) in rects.iter().enumerate() {
            let (c0, r0, c1, r1) = snap_cells(r.offset(bounds.left, bounds.top));
            let area = (c0, r0, c1, r1);
            let over = pointer.is_some_and(|(c, row)| c >= c0 && c < c1 && row >= r0 && row < r1);
            // The strip is a band; the active tab is on the surface of the page below it, its text in the accent and
            // underlined; the others are quiet on the band.
            let surface = self
                .grid
                .get(c0, r1)
                .map_or_else(|| self.outer_bg(area), |x| x.bg);
            if Some(i) == active {
                let bg = if down && over {
                    surface.mix(acc, 0.25)
                } else if over {
                    hot(surface)
                } else {
                    surface
                };
                self.recolor(area, &mut |cell| {
                    cell.bg = bg;
                    cell.fg = acc;
                    cell.attrs |= attr::BOLD | attr::UNDERLINE;
                    cell.attrs &= !attr::DIM;
                });
            } else {
                let rest = surface.mix(readable(surface), 0.08);
                let bg = if down && over {
                    rest.mix(acc, 0.35)
                } else if over {
                    hot(rest)
                } else {
                    rest
                };
                self.recolor(area, &mut |cell| {
                    cell.bg = bg;
                    cell.attrs |= if over { 0 } else { attr::DIM };
                });
            }
            if closable && c1 - c0 >= 5 {
                // The control's `x` is the close glyph.
                for c in (c1 - 4..c1).rev() {
                    if self.grid.get(c, r0).is_some_and(|x| x.ch == 'x') {
                        let close_hot = pointer.is_some_and(|(pc, row)| {
                            row >= r0 && row < r1 && pc >= c - 1 && pc <= c + 1
                        });
                        let bg = self.bg_at(c, r0);
                        self.set(
                            c,
                            r0,
                            '×',
                            if close_hot {
                                Rgb(230, 70, 70)
                            } else {
                                readable(bg).mix(bg, 0.35)
                            },
                            bg,
                            if close_hot { attr::BOLD } else { 0 },
                        );
                        break;
                    }
                }
            }
        }
    }

    // ----- scroll bar -----

    fn skin_scrollbar(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let vertical = pstr(app, id, "Kind").contains("Vertical");
        let (min, max, pos, page) = (
            pint(app, id, "Min").unwrap_or(0),
            pint(app, id, "Max").unwrap_or(100),
            pint(app, id, "Position").unwrap_or(0),
            pint(app, id, "PageSize").unwrap_or(0),
        );
        let enabled = app.is_enabled(id);
        let bg = self.bg_at(c0, r0);
        self.wipe((c0, r0, c1, r1), bg);
        let (len, thick) = if vertical {
            (r1 - r0, c1 - c0)
        } else {
            (c1 - c0, r1 - r0)
        };
        let lane = (if vertical { c0 } else { r0 }) + (thick - 1) / 2;
        let ends = len >= 4;
        let n = if ends { len - 2 } else { len };
        let first = if ends { 1 } else { 0 };
        let span = (max - min + 1).max(1);
        // The thumb is its page's share of the lane, and one cell when there is no page.  (A lane of no cells, a bar
        // shorter than its ends, still gets that one cell: `clamp(1, 0)` would panic.)
        let n = n.max(1);
        let thumb = if page > 0 {
            ((n as i64 * page + span / 2) / span).clamp(1, n as i64) as i32
        } else {
            1
        };
        let travel = (max - min - (page - 1).max(0)).max(1);
        let at = (((n - thumb) as i64 * (pos - min).clamp(0, travel) + travel / 2) / travel) as i32;
        let line = bg.mix(text(), 0.30);
        let idle = bg.mix(text(), 0.45);
        let pointer = Self::pointer_in(sk, id, (c0, r0, c1, r1));
        let along = |p: (i32, i32)| if vertical { p.1 - r0 } else { p.0 - c0 };
        let over_thumb =
            pointer.is_some_and(|p| (first + at..first + at + thumb).contains(&along(p)));
        let down = sk.pressed == Some(id);
        if theme::textual() {
            // A slim lane on a shade of the surface, the thumb in a quiet primary (the primary itself under the
            // pointer), placed to the eighth of a cell; no arrows (their cells still step).
            let t = theme::tx();
            // (The control's own face around the lane goes: the lane is on its parent's surface.)
            let outer = self.outer_bg((c0, r0, c1, r1));
            self.wipe((c0, r0, c1, r1), outer);
            let track = outer.mix(t.fg, 0.06);
            let thumb_c = if !enabled {
                track.mix(t.fg, 0.12)
            } else if down && over_thumb {
                t.primary.mix(Rgb(255, 255, 255), 0.15)
            } else {
                t.thumb(track, over_thumb, false)
            };
            let cells: Vec<(i32, i32)> = (0..len)
                .map(|i| {
                    if vertical {
                        (lane, r0 + i)
                    } else {
                        (c0 + i, lane)
                    }
                })
                .collect();
            let span = (max - min - (page - 1).max(0)).max(1) as f64;
            let size8 = if page > 0 {
                ((n as f64 * 8.0 * page as f64 / (max - min + 1).max(1) as f64).round() as i32)
                    .clamp(8, n * 8)
            } else {
                8
            };
            let from8 = first * 8
                + (((n * 8 - size8) as f64) * ((pos - min).clamp(0, span as i64) as f64 / span))
                    .round() as i32;
            super::skin_textual::lane(
                self,
                &cells,
                vertical,
                from8,
                from8 + size8,
                track,
                thumb_c,
                outer,
            );
            return;
        }
        let thumb_fg = if !enabled {
            line
        } else if down && over_thumb {
            accent()
        } else if over_thumb {
            accent().mix(bg, 0.25)
        } else {
            idle
        };
        let at_cell = |i: i32| {
            if vertical {
                (lane, r0 + i)
            } else {
                (c0 + i, lane)
            }
        };
        for i in 0..len {
            let (c, r) = at_cell(i);
            self.mark(c, r, if vertical { '│' } else { '─' }, line, 0);
        }
        for i in first + at..first + at + thumb {
            let (c, r) = at_cell(i);
            self.mark(c, r, if vertical { '┃' } else { '━' }, thumb_fg, attr::BOLD);
        }
        if ends {
            for (i, ch) in [
                (0, if vertical { '▲' } else { '◀' }),
                (len - 1, if vertical { '▼' } else { '▶' }),
            ] {
                let (c, r) = at_cell(i);
                let on = pointer.is_some_and(|p| along(p) == i);
                let fg = if !enabled {
                    line
                } else if on && down {
                    accent()
                } else if on {
                    text()
                } else {
                    idle
                };
                self.mark(c, r, ch, fg, 0);
            }
        }
    }

    // ----- track bar -----

    fn skin_trackbar(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let vertical = pstr(app, id, "Orientation").contains("Vertical");
        let (min, max, pos) = (
            pint(app, id, "Min").unwrap_or(0),
            pint(app, id, "Max").unwrap_or(10),
            pint(app, id, "Position").unwrap_or(0),
        );
        let bg = self.bg_at(c0, r0);
        self.wipe((c0, r0, c1, r1), bg);
        let len = if vertical { r1 - r0 } else { c1 - c0 };
        let lane = if vertical {
            c0 + (c1 - c0 - 1) / 2
        } else {
            r0 + (r1 - r0 - 1) / 2
        };
        let range = (max - min).max(1);
        let reversed = pbool(app, id, "Reversed");
        let frac = ((pos - min).clamp(0, range) as f64 / range as f64) as f32;
        let knob =
            ((len - 1).max(0) as f32 * if reversed { 1.0 - frac } else { frac }).round() as i32;
        self.draw_slider(
            sk,
            id,
            app.is_enabled(id),
            (c0, r0, c1, r1),
            vertical,
            lane,
            len,
            knob,
            bg,
        );
    }

    /// `━━━●━━`: the part up to the knob in the accent, the rest quiet.
    #[allow(clippy::too_many_arguments)]
    fn draw_slider(
        &mut self,
        sk: &Skin,
        id: ComponentId,
        enabled: bool,
        cells: Cells,
        vertical: bool,
        lane: i32,
        len: i32,
        knob: i32,
        bg: Rgb,
    ) {
        let rest = bg.mix(text(), 0.28);
        let acc = if enabled { accent() } else { rest };
        let at = |i: i32| {
            if vertical {
                (lane, cells.1 + i)
            } else {
                (cells.0 + i, lane)
            }
        };
        let over = Self::pointer_in(sk, id, cells).is_some();
        let down = sk.pressed == Some(id);
        if theme::textual() {
            // `━` bars: the part up to the knob in the primary color, the rest a dim shade; the knob a light block.
            let t = theme::tx();
            let rest = bg.mix(t.fg, 0.16);
            for i in 0..len {
                let (c, r) = at(i);
                let filled = if vertical { i >= knob } else { i <= knob };
                let fg = if !filled {
                    rest
                } else if !enabled {
                    bg.mix(t.fg, 0.35)
                } else {
                    t.primary
                };
                self.set(c, r, if vertical { '┃' } else { '━' }, fg, bg, 0);
            }
            let (c, r) = at(knob.clamp(0, (len - 1).max(0)));
            let fg = if !enabled {
                rest
            } else if down {
                t.accent
            } else if over {
                t.primary.mix(Rgb(255, 255, 255), 0.45)
            } else {
                t.fg
            };
            self.set(c, r, '●', fg, bg, attr::BOLD);
            return;
        }
        for i in 0..len {
            let (c, r) = at(i);
            let filled = if vertical { i >= knob } else { i <= knob };
            self.mark(
                c,
                r,
                if vertical { '┃' } else { '━' },
                if filled { acc } else { rest },
                0,
            );
        }
        let (c, r) = at(knob.clamp(0, (len - 1).max(0)));
        let fg = if !enabled {
            rest
        } else if down {
            accent().mix(Rgb(0, 0, 0), 0.2)
        } else if over {
            accent().mix(Rgb(255, 255, 255), 0.35)
        } else {
            accent()
        };
        self.mark(c, r, '●', fg, attr::BOLD);
    }

    // ----- progress -----

    fn skin_progress(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let vertical = pstr(app, id, "Orientation").contains("Vertical");
        let (min, max, pos) = (
            pint(app, id, "Min").unwrap_or(0),
            pint(app, id, "Max").unwrap_or(100),
            pint(app, id, "Position").unwrap_or(0),
        );
        let marquee = pstr(app, id, "Style").contains("Marquee");
        // (The form's color around the control: what the control painted itself is the bar.)
        let parent_bg = self.outer_bg((c0, r0, c1, r1));
        let enabled = app.is_enabled(id);
        let track = parent_bg.mix(text(), 0.14);
        let fill = if enabled {
            accent()
        } else {
            parent_bg.mix(text(), 0.30)
        };
        let len = if vertical { r1 - r0 } else { c1 - c0 };
        let eighths = (len * 8) as i64;
        let (from, to) = if marquee {
            let w = (eighths / 4).max(8);
            let x = (sk.tick as i64 * 6) % eighths.max(1);
            (x, (x + w).min(eighths))
        } else {
            let frac = if max > min {
                (pos - min).clamp(0, max - min) as f64 / (max - min) as f64
            } else {
                0.0
            };
            (0, (frac * eighths as f64).round() as i64)
        };
        let lane_rows: Vec<i32> = if vertical {
            (c0..c1).collect()
        } else {
            (r0..r1).collect()
        };
        // The bar is the middle row of a taller control, the whole of a one-row control.
        let lane = lane_rows[lane_rows.len() / 2];
        if theme::textual() && !vertical {
            self.tx_progress(
                sk,
                (c0, r0, c1, r1),
                lane,
                from,
                to,
                eighths,
                marquee,
                enabled,
                parent_bg,
            );
            return;
        }
        // Without a percentage in it the bar is thin: a half cell high (wide), on the cell by cell.
        let thin = vertical || !pbool(app, id, "BarShowText") || marquee;
        for i in 0..len {
            let (c, r) = if vertical {
                (lane, r1 - 1 - i)
            } else {
                (c0 + i, lane)
            };
            let cell_from = i as i64 * 8;
            let covered = (to.min(cell_from + 8) - from.max(cell_from)).max(0);
            if thin {
                self.set(
                    c,
                    r,
                    if vertical { '▐' } else { '▄' },
                    if covered >= 4 { fill } else { track },
                    parent_bg,
                    0,
                );
                continue;
            }
            let (ch, fg, bgc) = if covered >= 8 {
                (' ', fill, fill)
            } else if covered <= 0 {
                (' ', fill, track)
            } else if vertical {
                (
                    ['▁', '▂', '▃', '▄', '▅', '▆', '▇'][(covered - 1) as usize],
                    fill,
                    track,
                )
            } else if from <= cell_from {
                (
                    ['▏', '▎', '▍', '▌', '▋', '▊', '▉'][(covered - 1) as usize],
                    fill,
                    track,
                )
            } else {
                (
                    ['▕', '▕', '▕', '▐', '▐', '▐', '▐'][(covered - 1) as usize],
                    fill,
                    track,
                )
            };
            self.set(c, r, ch, fg, bgc, 0);
        }
        // The ends are half cells, so the bar is a rounded pill.
        if len >= 3 {
            let (first, last) = (to > 0 && from <= 0, to >= eighths);
            if vertical {
                self.set(
                    lane,
                    r1 - 1,
                    '▗',
                    if first { fill } else { track },
                    parent_bg,
                    0,
                );
                self.set(lane, r0, '▝', if last { fill } else { track }, parent_bg, 0);
            } else if thin {
                self.set(
                    c0,
                    lane,
                    '▗',
                    if first { fill } else { track },
                    parent_bg,
                    0,
                );
                self.set(
                    c1 - 1,
                    lane,
                    '▖',
                    if last { fill } else { track },
                    parent_bg,
                    0,
                );
            } else {
                self.set(
                    c0,
                    lane,
                    '▐',
                    if first { fill } else { track },
                    parent_bg,
                    0,
                );
                self.set(
                    c1 - 1,
                    lane,
                    '▌',
                    if last { fill } else { track },
                    parent_bg,
                    0,
                );
            }
        }
        // The rows above and below (the columns beside) stay the form's.
        if !vertical && r1 - r0 > 1 {
            for r in r0..r1 {
                if r != lane {
                    self.wipe((c0, r, c1, r + 1), parent_bg);
                }
            }
        }
        if vertical && c1 - c0 > 1 {
            for c in c0..c1 {
                if c != lane {
                    self.wipe((c, r0, c + 1, r1), parent_bg);
                }
            }
        }
        if !marquee && !vertical && pbool(app, id, "BarShowText") && len >= 6 {
            let s = format!(
                "{}%",
                ((to as f64 / eighths.max(1) as f64) * 100.0).round() as i32
            );
            let at = c0 + (len - s.len() as i32) / 2;
            for (k, ch) in s.chars().enumerate() {
                let c = at + k as i32;
                let on = ((c - c0) as i64 * 8) < to;
                let bg = if on { fill } else { track };
                self.set(
                    c,
                    lane,
                    ch,
                    readable(bg),
                    bg,
                    if enabled { attr::BOLD } else { 0 },
                );
            }
        }
    }

    /// Textual's progress bar: a `━` line, the done part in the primary color (shading toward the accent in 24-bit
    /// color, the success color when complete) ending on a half cell `╸`, the rest a dim shade; the percentage after it.
    #[allow(clippy::too_many_arguments)]
    fn tx_progress(
        &mut self,
        sk: &Skin,
        (c0, r0, c1, r1): Cells,
        lane: i32,
        from: i64,
        to: i64,
        eighths: i64,
        marquee: bool,
        enabled: bool,
        parent_bg: Rgb,
    ) {
        let _ = sk;
        let t = theme::tx();
        let len = c1 - c0;
        let label = !marquee && len >= 14;
        let bar = if label { len - 5 } else { len };
        // The done part, in halves of a cell, over the bar's length.
        let scale = |v: i64| (v as f64 / eighths.max(1) as f64 * (bar * 2) as f64).round() as i32;
        let (a, b) = (scale(from), scale(to));
        let complete = !marquee && to >= eighths;
        let done = if !enabled {
            parent_bg.mix(t.fg, 0.35)
        } else if complete {
            t.success
        } else {
            t.primary
        };
        let rest = parent_bg.mix(t.fg, 0.16);
        for r in r0..r1 {
            self.wipe((c0, r, c1, r + 1), parent_bg);
        }
        for i in 0..bar {
            let (h0, h1) = (i * 2, i * 2 + 2);
            let on = (b.min(h1) - a.max(h0)).max(0);
            // (24-bit color: the done part brightens along its length.)
            let shade = if self.truecolor && enabled && !complete && b > 2 {
                done.mix(t.lift(t.primary, 0.45), (i * 2) as f32 / b.max(1) as f32)
            } else {
                done
            };
            let (ch, fg) = match on {
                2 => ('━', shade),
                1 if a > h0 => ('╺', shade),
                1 => ('╸', shade),
                _ => ('━', rest),
            };
            self.set(c0 + i, lane, ch, fg, parent_bg, 0);
        }
        if label {
            let s = format!(
                "{:>4}%",
                ((to as f64 / eighths.max(1) as f64) * 100.0).round() as i32
            );
            let s = &s[s.len() - 4..];
            self.put_text(c1 - 4, lane, s, if enabled { t.fg } else { t.muted }, 0, 4);
        }
    }

    /// The color around a control: the cell beside it (what its parent shows).
    fn outer_bg(&self, (c0, r0, c1, r1): Cells) -> Rgb {
        [(c0 - 1, r0), (c1, r0), (c0, r0 - 1), (c0, r1)]
            .into_iter()
            .find_map(|(c, r)| self.grid.get(c, r).map(|x| x.bg))
            .unwrap_or(rgb_of(Color::BTN_FACE))
    }

    fn skin_spinner(&mut self, sk: &Skin, _app: &App, _id: ComponentId, (c0, r0, c1, r1): Cells) {
        let bg = self.bg_at(c0, r0);
        self.wipe((c0, r0, c1, r1), bg);
        let (c, r) = ((c0 + c1 - 1) / 2, (r0 + r1 - 1) / 2);
        self.mark(
            c,
            r,
            SPINNER[(sk.tick % SPINNER.len() as u64) as usize],
            accent(),
            attr::BOLD,
        );
    }

    // ----- splitter -----

    fn skin_splitter(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let bg = self.bg_at(c0, r0);
        self.wipe((c0, r0, c1, r1), bg);
        let vertical_bar = (c1 - c0) <= (r1 - r0);
        let over = Self::is_hot(sk, id);
        let grabbed = sk.pressed == Some(id);
        let fg = if grabbed {
            accent()
        } else if over && app.is_enabled(id) {
            accent().mix(bg, 0.2)
        } else {
            bg.mix(text(), 0.30)
        };
        let heavy = over || grabbed;
        if vertical_bar {
            let c = (c0 + c1 - 1) / 2;
            for r in r0..r1 {
                self.mark(c, r, if heavy { '┃' } else { '│' }, fg, 0);
            }
            if heavy && r1 - r0 >= 3 {
                self.mark(c, (r0 + r1 - 1) / 2, '┇', readable(bg), attr::BOLD);
            }
        } else {
            let r = (r0 + r1 - 1) / 2;
            for c in c0..c1 {
                self.mark(c, r, if heavy { '━' } else { '─' }, fg, 0);
            }
            if heavy && c1 - c0 >= 3 {
                self.mark((c0 + c1 - 1) / 2, r, '┅', readable(bg), attr::BOLD);
            }
        }
    }

    // ----- pills: switch, chip, badge -----

    /// A pill `◖██◗` of `n` cells on `bg`, with a knob.
    fn pill(&mut self, col: i32, row: i32, n: i32, track: Rgb, bg: Rgb, knob: Option<(i32, Rgb)>) {
        self.set(col, row, '▐', track, bg, 0);
        for i in 1..n - 1 {
            self.set(col + i, row, ' ', track, track, 0);
        }
        self.set(col + n - 1, row, '▌', track, bg, 0);
        if let Some((k, fg)) = knob {
            self.set(col + k, row, '●', fg, track, attr::BOLD);
        }
    }

    fn skin_switch(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let on = pstr(app, id, "State").ends_with("On");
        let bg = self.bg_at(c0, r0);
        let row = (r0 + r1 - 1) / 2;
        let left = pstr(app, id, "Alignment").contains("Left");
        // The control draws "[ =O]" at the right (left aligned) or at the left; find it.
        let want = if on { "[ =O]" } else { "[O= ]" };
        let mut at = if left { c1 - 5 } else { c0 };
        for c in c0..=(c1 - 5).max(c0) {
            let s: String = (0..5)
                .map(|i| self.grid.get(c + i, row).map_or(' ', |x| x.ch))
                .collect();
            if s == want {
                at = c;
                break;
            }
        }
        let over = Self::is_hot(sk, id) && app.is_enabled(id);
        let mut track = if !app.is_enabled(id) {
            bg.mix(text(), 0.15)
        } else if on {
            if over {
                accent().mix(Rgb(255, 255, 255), 0.12)
            } else {
                accent()
            }
        } else if over {
            bg.mix(text(), 0.42)
        } else {
            bg.mix(text(), 0.32)
        };
        let knob = if on { 4 - 1 } else { 1 };
        let mut fg = if sk.pressed == Some(id) {
            Rgb(210, 210, 210)
        } else {
            Rgb(255, 255, 255)
        };
        if theme::textual() {
            // Textual's switch: the success color when on, a panel with a quiet knob when off.
            let t = theme::tx();
            track = if !app.is_enabled(id) {
                t.panel.mix(bg, 0.5)
            } else if on {
                t.lift(t.success, if over { 0.12 } else { 0.0 })
            } else {
                t.lift(t.panel, if over { 0.12 } else { 0.0 })
            };
            if !on {
                fg = t.muted;
            }
        }
        self.pill(at, row, 5, track, bg, Some((knob, fg)));
    }

    fn skin_chip(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let caption = pstr(app, id, "Caption");
        let checked = pbool(app, id, "Checked");
        let closable = pbool(app, id, "Closable");
        let parent = self.bg_at(c0, r0);
        let row = (r0 + r1 - 1) / 2;
        let body = caption.clone();
        let w = (text_width(&body) as i32 + 2 + if closable { 2 } else { 0 })
            .min(c1 - c0)
            .max(3);
        let over = Self::is_hot(sk, id) && app.is_enabled(id);
        let base = if checked {
            accent()
        } else {
            parent.mix(text(), 0.12)
        };
        let face = if sk.pressed == Some(id) {
            base.mix(Rgb(0, 0, 0), 0.2)
        } else if over {
            if checked {
                base.mix(Rgb(255, 255, 255), 0.12)
            } else {
                hot(base)
            }
        } else {
            base
        };
        self.wipe((c0, r0, c1, r1), parent);
        self.set(c0, row, '▐', face, parent, 0);
        for i in 1..w - 1 {
            self.set(c0 + i, row, ' ', readable(face), face, 0);
        }
        self.set(c0 + w - 1, row, '▌', face, parent, 0);
        let fg = if app.is_enabled(id) {
            readable(face)
        } else {
            face.mix(text(), 0.5)
        };
        self.put_text(
            c0 + 1,
            row,
            &body,
            fg,
            if checked { attr::BOLD } else { 0 },
            w - 2 - if closable { 2 } else { 0 },
        );
        if closable {
            self.set(c0 + w - 3, row, '×', fg, face, 0);
        }
    }

    fn skin_badge(&mut self, _sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let t = pstr(app, id, "Text");
        let count = pint(app, id, "Count").unwrap_or(0);
        let label = if !t.is_empty() {
            t
        } else if count > 0 {
            count.to_string()
        } else {
            String::new()
        };
        let parent = self.bg_at(c0, r0);
        let row = (r0 + r1 - 1) / 2;
        // (The control's own "(7)" can be a cell wider than the control.)
        self.wipe((c0, r0, c1 + 1, r1), parent);
        let red = Rgb(214, 48, 49);
        if label.is_empty() {
            self.mark(c0, row, '●', red, attr::BOLD);
            return;
        }
        let w = (text_width(&label) as i32 + 2).min(c1 - c0).max(3);
        self.set(c0, row, '▐', red, parent, 0);
        for i in 1..w - 1 {
            self.set(c0 + i, row, ' ', Rgb(255, 255, 255), red, 0);
        }
        self.set(c0 + w - 1, row, '▌', red, parent, 0);
        self.put_text(c0 + 1, row, &label, Rgb(255, 255, 255), attr::BOLD, w - 2);
    }

    // ----- combo box -----

    /// The drop-down arrow at the right edge of the field.
    fn skin_combo(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        if c1 - c0 < 5 {
            return;
        }
        let row = (r0 + r1 - 1) / 2;
        let bg = self.bg_at(c1 - 1, row);
        let enabled = app.is_enabled(id);
        let over = Self::pointer_in(sk, id, (c1 - 2, r0, c1, r1)).is_some();
        let fg = if !enabled {
            bg.mix(text(), 0.4)
        } else if over {
            accent()
        } else {
            bg.mix(text(), 0.7)
        };
        self.set(c1 - 1, row, '▾', fg, bg, 0);
    }

    // ----- status bar -----

    fn skin_statusbar(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        (c0, r0, c1, r1): Cells,
    ) {
        let Some(sb) = app.get::<crate::comctrls::StatusBar>(id) else {
            return;
        };
        let base = self.bg_at(c0, r0);
        let bar = if theme::textual() {
            theme::tx().panel
        } else {
            base.mix(text(), 0.06)
        };
        let pointer = Self::pointer_in(sk, id, (c0, r0, c1, r1));
        let rects = sb.panel_rects();
        self.recolor((c0, r0, c1, r1), &mut |cell| cell.bg = bar);
        let n = rects.len();
        for (i, r) in rects.iter().enumerate() {
            let (a, _, b, _) = snap_cells(r.offset(bounds.left, bounds.top));
            if pointer.is_some_and(|(c, _)| c >= a && c < b) && n > 1 {
                self.recolor((a, r0, b, r1), &mut |cell| cell.bg = hot(bar));
            }
            if i + 1 < n && b > c0 && b < c1 {
                for r in r0..r1 {
                    // The control's own '|' becomes a rule; where it drew none, one is added.
                    let bars: Vec<i32> = (b - 2..=b + 1)
                        .filter(|c| self.grid.get(*c, r).is_some_and(|x| x.ch == '|'))
                        .collect();
                    for at in if bars.is_empty() { vec![b - 1] } else { bars } {
                        if self
                            .grid
                            .get(at, r)
                            .is_some_and(|c| c.ch == ' ' || c.ch == '|')
                        {
                            self.mark(at, r, '│', bar.mix(text(), 0.28), 0);
                        }
                    }
                }
            }
        }
    }

    // ----- the Material controls -----

    fn skin_material(&mut self, sk: &Skin, app: &App, id: ComponentId, cells: Cells, class: &str) {
        super::material::skin(self, sk, app, id, cells, class);
    }
}

// What the Material forms need from the canvas.
impl CellCanvas<'_> {
    pub(super) fn k_body(&self, cells: Cells) -> Rgb {
        self.body_of(cells)
    }
    pub(super) fn k_bg(&self, col: i32, row: i32) -> Rgb {
        self.bg_at(col, row)
    }
    pub(super) fn k_set(&mut self, col: i32, row: i32, ch: char, fg: Rgb, bg: Rgb, attrs: u8) {
        self.set(col, row, ch, fg, bg, attrs);
    }
    pub(super) fn k_mark(&mut self, col: i32, row: i32, ch: char, fg: Rgb, attrs: u8) {
        self.mark(col, row, ch, fg, attrs);
    }
    pub(super) fn k_wipe(&mut self, cells: Cells, bg: Rgb) {
        self.wipe(cells, bg);
    }
    pub(super) fn k_text(
        &mut self,
        col: i32,
        row: i32,
        s: &str,
        fg: Rgb,
        attrs: u8,
        max: i32,
    ) -> i32 {
        self.put_text(col, row, s, fg, attrs, max)
    }
    pub(super) fn k_pill(
        &mut self,
        col: i32,
        row: i32,
        n: i32,
        track: Rgb,
        bg: Rgb,
        knob: Option<(i32, Rgb)>,
    ) {
        self.pill(col, row, n, track, bg, knob);
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn k_slider(
        &mut self,
        sk: &Skin,
        id: ComponentId,
        enabled: bool,
        cells: Cells,
        len: i32,
        knob: i32,
        bg: Rgb,
    ) {
        let lane = cells.1 + (cells.3 - cells.1 - 1) / 2;
        self.draw_slider(sk, id, enabled, cells, false, lane, len, knob, bg);
    }
    /// A frame of rounded box drawing, the top edge broken by `label`.
    pub(super) fn k_frame(&mut self, (c0, r0, c1, r1): Cells, fg: Rgb, label: &str, label_fg: Rgb) {
        if c1 - c0 < 2 || r1 - r0 < 2 {
            return;
        }
        let g = |m| box_glyph(m, FrameStyle::Rounded);
        for c in c0 + 1..c1 - 1 {
            self.mark(c, r0, g(4 | 8), fg, 0);
            self.mark(c, r1 - 1, g(4 | 8), fg, 0);
        }
        for r in r0 + 1..r1 - 1 {
            self.mark(c0, r, g(1 | 2), fg, 0);
            self.mark(c1 - 1, r, g(1 | 2), fg, 0);
        }
        self.mark(c0, r0, g(2 | 8), fg, 0);
        self.mark(c1 - 1, r0, g(2 | 4), fg, 0);
        self.mark(c0, r1 - 1, g(1 | 8), fg, 0);
        self.mark(c1 - 1, r1 - 1, g(1 | 4), fg, 0);
        if !label.is_empty() && c1 - c0 > 6 {
            let w = (text_width(label) as i32).min(c1 - c0 - 6);
            let bg = self.bg_at(c0 + 2, r0 + 1);
            for c in c0 + 2..c0 + 4 + w {
                self.set(c, r0, ' ', fg, bg, 0);
            }
            self.put_text(c0 + 3, r0, label, label_fg, 0, w);
        }
    }
}

pub(super) fn k_prop_str(app: &App, id: ComponentId, name: &str) -> String {
    pstr(app, id, name)
}
pub(super) fn k_prop_bool(app: &App, id: ComponentId, name: &str) -> bool {
    pbool(app, id, name)
}
pub(super) fn k_prop_float(app: &App, id: ComponentId, name: &str) -> Option<f64> {
    pfloat(app, id, name)
}
pub(super) fn k_prop_int(app: &App, id: ComponentId, name: &str) -> Option<i64> {
    pint(app, id, name)
}
pub(super) fn k_accent() -> Rgb {
    accent()
}
pub(super) fn k_text() -> Rgb {
    text()
}
