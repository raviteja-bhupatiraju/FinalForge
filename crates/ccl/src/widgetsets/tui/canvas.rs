//! The cell canvas: CCL's `Canvas` over a grid of terminal cells.
//!
//! One cell is 8 x 16 logical pixels, so a form keeps its proportions.  The canvas
//! reports a character cell, so the controls lay out their fine details as they do for
//! the text widgetset (a frame is one cell thick, a check box is `[x]`); what this canvas
//! adds is color and glyphs: rectangles are filled cells, thin strips are half blocks
//! and rules, frames are box-drawing characters (rounded corners on request), text is
//! cells in the control's colors and style, ellipses and polygons are cells (or upper and
//! lower halves of cells) by how much of them the shape covers, and images are half
//! blocks, two pixels to a cell row.

use std::collections::BTreeMap;

use super::cell::*;
use super::features::ImageRung;
use crate::graphics::{Canvas, FillRule, Image, PenStyle, PointF, TextMetrics, path_spans};
use crate::types::{Color, Font, FontStyle, Point, Rect, Size, SystemColor};

/// Logical pixels per cell (8 x 24, owned by [`crate::types::CELL_SIZE`]): a row is as high as the rows of a
/// designed form (a 21 to 25 pixel edit or button is one row), a column as wide as a character.
pub const CELL: Size = crate::types::CELL_SIZE;

/// Measures text in cells.
#[derive(Clone, Copy, Debug, Default)]
pub struct CellMetrics;

impl TextMetrics for CellMetrics {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text_width(text) as i32 * CELL.cx, CELL.cy)
    }
    fn character_cell(&self) -> Option<Size> {
        Some(CELL)
    }
    fn whole_cells(&self) -> bool {
        true
    }
}

/// How frames are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FrameStyle {
    #[default]
    Light,
    Rounded,
    Heavy,
    Double,
    Ascii,
}

impl FrameStyle {
    pub fn parse(s: &str) -> Option<FrameStyle> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "light" | "single" => FrameStyle::Light,
            "round" | "rounded" => FrameStyle::Rounded,
            "heavy" | "thick" => FrameStyle::Heavy,
            "double" => FrameStyle::Double,
            "ascii" => FrameStyle::Ascii,
            _ => return None,
        })
    }
}

// Line masks: up, down, left, right.
const U: u8 = 1;
const D: u8 = 2;
const L: u8 = 4;
const R: u8 = 8;

const LIGHT: [char; 16] = [
    ' ', '╵', '╷', '│', '╴', '┘', '┐', '┤', '╶', '└', '┌', '├', '─', '┴', '┬', '┼',
];
const HEAVY: [char; 16] = [
    ' ', '╹', '╻', '┃', '╸', '┛', '┓', '┫', '╺', '┗', '┏', '┣', '━', '┻', '┳', '╋',
];
const DOUBLE: [char; 16] = [
    ' ', '║', '║', '║', '═', '╝', '╗', '╣', '═', '╚', '╔', '╠', '═', '╩', '╦', '╬',
];
const ASCII: [char; 16] = [
    ' ', '|', '|', '|', '-', '+', '+', '+', '-', '+', '+', '+', '-', '+', '+', '+',
];

/// The glyph for a mask of line ends in `style`.
pub fn box_glyph(mask: u8, style: FrameStyle) -> char {
    let m = (mask & 15) as usize;
    match style {
        FrameStyle::Light => LIGHT[m],
        FrameStyle::Rounded => match mask & 15 {
            x if x == U | L => '╯',
            x if x == D | L => '╮',
            x if x == U | R => '╰',
            x if x == D | R => '╭',
            _ => LIGHT[m],
        },
        FrameStyle::Heavy => HEAVY[m],
        FrameStyle::Double => DOUBLE[m],
        FrameStyle::Ascii => ASCII[m],
    }
}

/// The line ends of a box-drawing glyph (0: not one).
pub fn box_mask(ch: char) -> u8 {
    match ch {
        '╭' => return D | R,
        '╮' => return D | L,
        '╰' => return U | R,
        '╯' => return U | L,
        ' ' => return 0,
        _ => {}
    }
    for table in [&LIGHT, &HEAVY, &DOUBLE, &ASCII] {
        if let Some(i) = table.iter().skip(1).position(|c| *c == ch) {
            return (i + 1) as u8;
        }
    }
    0
}

/// The RGB of a color (system colors by the active style).
pub fn rgb_of(c: Color) -> Rgb {
    let c = if matches!(c, Color::System(SystemColor::Default | SystemColor::None)) {
        Color::BTN_FACE
    } else {
        c
    };
    let (r, g, b) = c.to_rgb_default();
    Rgb(r, g, b)
}

/// A canvas over `grid`.
pub struct CellCanvas<'a> {
    pub grid: &'a mut Grid,
    origin: Point,
    /// The clip with origin (0, 0), in pixels.
    clip: Option<Rect>,
    limit: Option<Rect>,
    /// Where a control drew its caret (a short vertical line), as (column, row).
    pub caret: Option<(i32, i32)>,
    pub style: FrameStyle,
    /// The last one or two row frame (a field, a button): what is filled inside it leaves its brackets.
    guard: Option<(Rect, i32, i32, i32, i32)>,
    /// The end of the last small box (a check box): the caption after it starts one cell on.
    box_end: Option<(i32, i32)>,
    /// The terminal shows colors: controls are filled faces, not brackets.
    pub fancy: bool,
    /// The terminal has more than ASCII: check marks, eighth blocks.
    pub unicode: bool,
    /// The last small frame's cells; the same frame again is the focus rectangle.
    last_compact: Option<(i32, i32, i32, i32)>,
    /// The control being painted has the focus: its text is bold.
    focus: bool,
    /// The cell of a check box's mark.
    tiny_box: Option<(i32, i32)>,
    /// Addresses in text become hyperlinks.
    pub links: bool,
    /// Red underlined text is a squiggle.
    pub curly: bool,
    /// How images are shown, and the pixels of a cell on the screen.
    pub rung: ImageRung,
    pub cell_px: (i32, i32),
    /// 24-bit color: bars get a gradient.
    pub truecolor: bool,
    /// The scroll thumbs painted on frames (`thumb.rs` turns presses on them into scrolling).
    pub thumbs: Vec<super::thumb::ThumbHit>,
    /// The pointer, the focus and the clock, for the hover and cell forms drawn after each control (`skin.rs`).
    pub skin: Option<super::skin::Skin>,
    /// The page controls painted, with the cells of their active tab: their pages draw the tab strip's underline bar
    /// (the Textual theme).
    pub(super) tab_bars: Vec<(crate::component::ComponentId, Option<(i32, i32)>)>,
}

impl<'a> CellCanvas<'a> {
    pub fn new(grid: &'a mut Grid, style: FrameStyle) -> Self {
        CellCanvas {
            grid,
            origin: Point::default(),
            clip: None,
            limit: None,
            caret: None,
            style,
            guard: None,
            box_end: None,
            fancy: true,
            unicode: true,
            last_compact: None,
            focus: false,
            tiny_box: None,
            links: false,
            curly: false,
            rung: ImageRung::Blocks,
            cell_px: (10, 20),
            truecolor: false,
            thumbs: Vec::new(),
            skin: None,
            tab_bars: Vec::new(),
        }
    }

    fn effective_clip(&self) -> Option<Rect> {
        match (self.clip, self.limit) {
            (Some(a), Some(b)) => Some(a.intersect(&b)),
            (a, b) => a.or(b),
        }
    }

    /// A cell belongs to the clip when it is one of the cells the clip snaps to (`snap_cells`: the cells a fill of
    /// the rectangle paints), so a control of an odd size owns exactly the cells its skin wipes and no glyph is
    /// left in a cell it half covers.
    pub(super) fn in_clip(&self, col: i32, row: i32) -> bool {
        if self.grid.get(col, row).is_none() {
            return false;
        }
        let Some(c) = self.effective_clip() else {
            return true;
        };
        if c.width() <= 0 || c.height() <= 0 {
            return false;
        }
        let (c0, r0, c1, r1) = snap_cells(c);
        // (A frame's top edge may sit one row up: see `cells_of`.)
        let r0 = if c.height() >= CELL.cy {
            r0.min((c.top + CELL.cy / 2 - 5).div_euclid(CELL.cy))
        } else {
            r0
        };
        col >= c0 && col < c1 && row >= r0 && row < r1
    }

    fn col_of(&self, x: i32) -> i32 {
        (x + self.origin.x + CELL.cx / 2).div_euclid(CELL.cx)
    }
    fn row_of(&self, y: i32) -> i32 {
        (y + self.origin.y + CELL.cy / 2).div_euclid(CELL.cy)
    }

    /// Sets the background of a cell and clears its glyph.
    fn set_bg(&mut self, col: i32, row: i32, bg: Rgb) {
        if !self.in_clip(col, row) {
            return;
        }
        let blank = Cell {
            ch: ' ',
            fg: self.grid.get(col, row).map_or(bg, |c| c.fg),
            bg,
            attrs: 0,
            width: 1,
            link: 0,
            ul: None,
        };
        self.put_cell(col, row, blank);
    }

    /// Replaces a whole cell, mending a wide character it cuts.
    pub(super) fn put_cell(&mut self, col: i32, row: i32, cell: Cell) {
        // `Grid::put` heals; reuse it for the glyph, then set the rest.
        let Some(old) = self.grid.get(col, row).copied() else {
            return;
        };
        if old.width != 1 {
            self.grid.put(col, row, ' ', old.fg, 0);
        }
        if let Some(c) = self.grid.get_mut(col, row) {
            *c = cell;
        }
    }

    /// A glyph over the background of a cell (a rule, a half block).
    fn glyph(&mut self, col: i32, row: i32, ch: char, fg: Rgb) {
        if self.in_clip(col, row) {
            self.grid.put(col, row, ch, fg, 0);
        }
    }

    fn add_box(&mut self, col: i32, row: i32, mask: u8, fg: Rgb) {
        if !self.in_clip(col, row) {
            return;
        }
        let Some(old) = self.grid.get(col, row).copied() else {
            return;
        };
        let m = mask | box_mask(old.ch);
        self.grid.put(
            col,
            row,
            box_glyph(m, self.style),
            fg,
            old.attrs & !attr::BOLD,
        );
    }

    /// The cells `r` covers, both edges rounded to the nearest cell line, so neighbors that share an edge share a
    /// cell line.  A frame's top edge on the middle of a row goes up (`frame`): a group box's frame is half a row
    /// below its top, where its caption is.
    fn cells_of(&self, r: Rect, frame: bool) -> (i32, i32, i32, i32) {
        let r = r.offset(self.origin.x, self.origin.y);
        // Less than a cell high (wide): the cell its middle is in, not the nearest lines.
        let (c0, c1) = if r.width() < CELL.cx {
            let c = ((r.left + r.right) / 2).div_euclid(CELL.cx);
            (c, c + 1)
        } else {
            let c0 = (r.left + CELL.cx / 2).div_euclid(CELL.cx);
            (
                c0,
                ((r.right + CELL.cx / 2).div_euclid(CELL.cx)).max(c0 + 1),
            )
        };
        // (Up to one and a half rows and not a frame: the row of its middle, so that a 25 px button is not two rows with
        // its caption on the upper one.)
        let (r0, r1) = if r.height() < if frame { CELL.cy } else { CELL.cy * 3 / 2 } {
            let w = ((r.top + r.bottom) / 2).div_euclid(CELL.cy);
            (w, w + 1)
        } else {
            let r0 = (r.top + CELL.cy / 2 - if frame { 5 } else { 0 }).div_euclid(CELL.cy);
            (
                r0,
                ((r.bottom + CELL.cy / 2).div_euclid(CELL.cy)).max(r0 + 1),
            )
        };
        (c0, r0, c1, r1)
    }

    fn frame_cells(&mut self, r: Rect, color: Color, tint: bool) {
        if r.width() <= 0 || r.height() <= 0 || color == Color::NONE {
            return;
        }
        let fg = rgb_of(color);
        let (c0, r0, c1, r1) = self.cells_of(r, true);
        let (cols, rows) = (c1 - c0, r1 - r0);
        if rows >= 3 && cols >= 2 {
            self.add_box(c0, r0, D | R, fg);
            self.add_box(c1 - 1, r0, D | L, fg);
            self.add_box(c0, r1 - 1, U | R, fg);
            self.add_box(c1 - 1, r1 - 1, U | L, fg);
            for c in c0 + 1..c1 - 1 {
                self.add_box(c, r0, L | R, fg);
                self.add_box(c, r1 - 1, L | R, fg);
            }
            for rr in r0 + 1..r1 - 1 {
                self.add_box(c0, rr, U | D, fg);
                self.add_box(c1 - 1, rr, U | D, fg);
            }
        } else if rows >= 3 {
            for rr in r0..r1 {
                self.add_box(c0, rr, U | D, fg);
            }
        } else if cols >= 2 || (rows == 1 && r.width() <= 16 && r.height() <= 16) {
            // A field or a button one or two rows high.
            // A frame inside the last one (inflated by a pixel) is the focus rectangle.
            let same = self
                .last_compact
                .is_some_and(|(a, b, c, d)| c0 >= a && r0 >= b && c1 <= c && r1 <= d);
            self.last_compact = Some((c0, r0, c1, r1));
            self.guard = Some((r.offset(self.origin.x, self.origin.y), c0, c1, r0, r1));
            let tiny = rows == 1 && cols <= 2 && r.width() <= 16 && r.height() <= 16;
            let mid = c1 - 1;
            if self.fancy && !(tiny && !self.unicode) {
                // A filled face: shaded, and the same frame drawn again (the focus rectangle) tinted with the accent.
                if (tint || same) && cols >= 4 {
                    let accent = rgb_of(Color::HIGHLIGHT);
                    for rr in r0..r1 {
                        for c in c0..c1 {
                            if self.in_clip(c, rr)
                                && let Some(cell) = self.grid.get(c, rr).copied()
                            {
                                let bg = if same {
                                    cell.bg.mix(accent, 0.30)
                                } else if cell.bg.lum() > 128 {
                                    cell.bg.mix(Rgb(0, 0, 0), 0.09)
                                } else {
                                    cell.bg.mix(Rgb(255, 255, 255), 0.10)
                                };
                                self.grid.get_mut(c, rr).unwrap().bg = bg;
                            }
                        }
                    }
                    if same {
                        self.focus = true;
                    }
                }
                if tiny {
                    // A check box or a radio button: one mark glyph; the control's `x` / `o` turns it on.
                    self.glyph(mid, r0, '☐', fg);
                    self.tiny_box = Some((r0, mid));
                }
            } else {
                if tint && cols >= 4 && !same {
                    for rr in r0..r1 {
                        for c in c0..c1 {
                            if self.in_clip(c, rr)
                                && let Some(cell) = self.grid.get(c, rr).copied()
                            {
                                let bg = if cell.bg.lum() > 128 {
                                    cell.bg.mix(Rgb(0, 0, 0), 0.07)
                                } else {
                                    cell.bg.mix(Rgb(255, 255, 255), 0.10)
                                };
                                self.grid.get_mut(c, rr).unwrap().bg = bg;
                            }
                        }
                    }
                }
                if tiny {
                    // `[x]`, the mark in the middle cell (the one after the box is free).
                    self.glyph(c0, r0, '[', fg);
                    self.glyph(c0 + 2, r0, ']', fg);
                    self.box_end = Some((r0, c0 + 2));
                } else {
                    for rr in r0..r1 {
                        self.glyph(c0, rr, '[', fg);
                        self.glyph(c1 - 1, rr, ']', fg);
                    }
                }
            }
        }
    }

    /// Cells by the share of their upper and lower half a shape covers; `spans` are (y, x0, x1) in pixels of the
    /// current origin's space.
    fn paint_spans(&mut self, spans: impl IntoIterator<Item = (i32, i32, i32)>, color: Color) {
        if color == Color::NONE {
            return;
        }
        let fg = rgb_of(color);
        let mut cov: BTreeMap<(i32, i32), (u32, u32)> = BTreeMap::new();
        let half = CELL.cy / 2;
        for (y, x0, x1) in spans {
            let (ay, ax0, ax1) = (y + self.origin.y, x0 + self.origin.x, x1 + self.origin.x);
            let row = ay.div_euclid(CELL.cy);
            let bottom = ay.rem_euclid(CELL.cy) >= half;
            let mut x = ax0;
            while x < ax1 {
                let col = x.div_euclid(CELL.cx);
                let next = ((col + 1) * CELL.cx).min(ax1);
                let e = cov.entry((col, row)).or_default();
                if bottom {
                    e.1 += (next - x) as u32
                } else {
                    e.0 += (next - x) as u32
                }
                x = next;
            }
        }
        let need = (CELL.cx * half / 2) as u32;
        for ((col, row), (top, bot)) in cov {
            if !self.in_clip(col, row) {
                continue;
            }
            match (top >= need, bot >= need) {
                (true, true) => self.set_bg(col, row, fg),
                (true, false) => self.glyph(col, row, '▀', fg),
                (false, true) => self.glyph(col, row, '▄', fg),
                _ => {}
            }
        }
    }
}

impl TextMetrics for CellCanvas<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        CellMetrics.text_extent(text, font)
    }
    fn character_cell(&self) -> Option<Size> {
        Some(CELL)
    }
    fn whole_cells(&self) -> bool {
        true
    }
}

impl Canvas for CellCanvas<'_> {
    fn frame_thickness(&self) -> Size {
        CELL
    }

    fn tint_cells(&mut self, r: Rect, color: Color) {
        let bg = rgb_of(color);
        let (c0, r0, c1, r1) = self.cells_of(r, false);
        for row in r0..r1 {
            for col in c0..c1 {
                if let (true, Some(cell)) = (self.in_clip(col, row), self.grid.get_mut(col, row)) {
                    cell.bg = bg;
                    if super::term_compat::contrast(cell.fg, bg) < 4.5 {
                        let ink = [Rgb(255, 255, 255), Rgb(0, 0, 0)];
                        cell.fg = if super::term_compat::contrast(ink[0], bg)
                            >= super::term_compat::contrast(ink[1], bg)
                        {
                            ink[0]
                        } else {
                            ink[1]
                        };
                    }
                }
            }
        }
    }

    fn fill_rect(&mut self, r: Rect, color: Color) {
        if color == Color::NONE || r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let fg = rgb_of(color);
        let (w, h) = (r.width(), r.height());
        let a = r.offset(self.origin.x, self.origin.y);
        if w >= CELL.cx && h < CELL.cy / 2 {
            // A rule or a strip: a line in the middle of the row, or a half block.
            let row = a.top.div_euclid(CELL.cy);
            let mid = (a.top + a.bottom) / 2;
            let top_half = mid.rem_euclid(CELL.cy) < CELL.cy / 2;
            let (c0, c1) = (
                (a.left + CELL.cx / 2).div_euclid(CELL.cx),
                ((a.right + CELL.cx / 2).div_euclid(CELL.cx))
                    .max((a.left + CELL.cx / 2).div_euclid(CELL.cx) + 1),
            );
            let ch = if h <= 2 {
                '─'
            } else if top_half {
                '▀'
            } else {
                '▄'
            };
            // A thin strip along the bottom of a row of text is its underline, one through its middle a strike: the
            // letters get the attribute and are not replaced by a rule.
            let rem = a.top.rem_euclid(CELL.cy);
            let kind = if h > 2 {
                0
            } else if rem > CELL.cy / 2 {
                attr::UNDERLINE
            } else if rem >= CELL.cy * 5 / 12 {
                attr::STRIKE
            } else {
                0
            };
            if kind != 0 {
                let mut marked = false;
                for c in c0..c1 {
                    if self.in_clip(c, row)
                        && let Some(cell) = self.grid.get_mut(c, row)
                        && cell.ch != ' '
                        && box_mask(cell.ch) == 0
                    {
                        cell.attrs |= kind;
                        marked = true;
                    }
                }
                if marked {
                    return;
                }
            }
            for c in c0..c1 {
                self.glyph(c, row, ch, fg);
            }
        } else if h >= CELL.cy && w < CELL.cx / 2 {
            let col = a.left.div_euclid(CELL.cx);
            let (r0, r1) = (
                (a.top + CELL.cy / 2).div_euclid(CELL.cy),
                ((a.bottom + CELL.cy / 2).div_euclid(CELL.cy))
                    .max((a.top + CELL.cy / 2).div_euclid(CELL.cy) + 1),
            );
            let left_half = (a.left + a.right) / 2 % CELL.cx < CELL.cx / 2;
            let ch = if w <= 2 {
                '│'
            } else if left_half {
                '▌'
            } else {
                '▐'
            };
            for rr in r0..r1 {
                self.glyph(col, rr, ch, fg);
            }
        } else if w < CELL.cx && h < CELL.cy {
            // A dot or a small square.
            if w >= 4 && h >= 4 {
                let (col, row) = (
                    ((a.left + a.right) / 2).div_euclid(CELL.cx),
                    ((a.top + a.bottom) / 2).div_euclid(CELL.cy),
                );
                self.glyph(col, row, '▪', fg);
            }
        } else {
            let (c0, r0, c1, r1) = self.cells_of(r, false);
            let guard = self.guard.filter(|(g, ..)| g.intersect(&a) == a);
            // A bar inside a field (a progress bar's fill) ends on an eighth of a cell.
            let eighth = self.fancy
                && self.unicode
                && guard.is_some()
                && r1 - r0 == 1
                && a.right.rem_euclid(CELL.cx) != 0;
            let (c1, part) = if eighth {
                (
                    a.right.div_euclid(CELL.cx).max(c0),
                    a.right.rem_euclid(CELL.cx),
                )
            } else {
                (c1, 0)
            };
            for row in r0..r1 {
                for col in c0..c1 {
                    if !self.fancy
                        && let Some((_, gc0, gc1, gr0, gr1)) = guard
                        && row >= gr0
                        && row < gr1
                        && (col == gc0 || col == gc1 - 1)
                    {
                        continue;
                    }
                    let shade = if self.truecolor
                        && guard.is_some_and(|(_, gc0, ..)| c0 <= gc0)
                        && c1 - c0 > 2
                    {
                        fg.mix(
                            Rgb(255, 255, 255),
                            0.35 * (col - c0) as f32 / (c1 - c0) as f32,
                        )
                    } else {
                        fg
                    };
                    self.set_bg(col, row, shade);
                }
            }
            if eighth && part > 0 {
                self.glyph(
                    c1,
                    r0,
                    ['▏', '▎', '▍', '▌', '▋', '▊', '▉'][(part - 1) as usize],
                    fg,
                );
            }
        }
    }

    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.frame_cells(r, color, true);
    }

    fn raster_cells(&self) -> bool {
        self.fancy && self.unicode
    }

    fn control_painted(
        &mut self,
        app: &crate::app::App,
        id: crate::component::ComponentId,
        bounds: Rect,
    ) {
        self.skin_control(app, id, bounds);
    }

    fn frame_3d(&mut self, r: Rect, raised: bool, _width: i32) {
        // A raised face is shaded when it is a one or two row button; a sunken field is not.
        self.frame_cells(
            r,
            if raised {
                Color::BTN_TEXT
            } else {
                Color::System(SystemColor::BtnShadow)
            },
            raised,
        );
    }

    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        if style == PenStyle::Clear || color == Color::NONE {
            return;
        }
        let fg = rgb_of(color);
        let (dx, dy) = ((to.x - from.x).abs(), (to.y - from.y).abs());
        if dx == 0 && dy == 0 {
            return;
        }
        if dx == 0 {
            if dy < CELL.cy && style == PenStyle::Solid {
                // Shorter than a cell: a caret.
                let (col, row) = (
                    ((from.x + self.origin.x).div_euclid(CELL.cx)),
                    (from.y.min(to.y) + self.origin.y + CELL.cy / 2).div_euclid(CELL.cy),
                );
                self.caret = Some((col, row));
                return;
            }
            let col = (from.x + self.origin.x).div_euclid(CELL.cx);
            let (y0, y1) = (from.y.min(to.y), from.y.max(to.y));
            let (r0, r1) = (self.row_of(y0), self.row_of(y1).max(self.row_of(y0) + 1));
            for row in r0..r1 {
                match style {
                    PenStyle::Dash => self.glyph(col, row, '╎', fg),
                    PenStyle::Dot => self.glyph(col, row, '┊', fg),
                    _ => {
                        // An end that meets a line joins it (`┬`); else the line runs through the cell.
                        let at = box_mask(self.grid.get(col, row).map_or(' ', |c| c.ch));
                        let mask = if row == r0 && r1 - r0 > 1 && at & (L | R) != 0 {
                            D
                        } else if row == r1 - 1 && r1 - r0 > 1 && at & (L | R) != 0 {
                            U
                        } else {
                            U | D
                        };
                        self.add_box(col, row, mask, fg)
                    }
                }
            }
        } else if dy == 0 {
            let row = (from.y + self.origin.y).div_euclid(CELL.cy);
            let (x0, x1) = (from.x.min(to.x), from.x.max(to.x));
            let (c0, c1) = (self.col_of(x0), self.col_of(x1).max(self.col_of(x0) + 1));
            // A short line under text is an underline (the accelerator of a label): the letters it is under get the
            // attribute, whatever way the line's ends round to cells (a cell either side may be the letter).
            // (A longer one along the bottom of a row of text is the underline of a link.)
            let low = (from.y + self.origin.y).rem_euclid(CELL.cy) >= CELL.cy * 2 / 3;
            if style == PenStyle::Solid && (x1 - x0 <= 2 * CELL.cx || low) {
                let is_text = |g: &Grid, col: i32, row: i32| {
                    g.get(col, row).is_some_and(|c| {
                        c.ch != ' ' && box_mask(c.ch) == 0 && !matches!(c.ch, '▀'..='▟')
                    })
                };
                for (shift, up) in [(0, 0), (1, 0), (-1, 0), (0, -1), (1, -1), (-1, -1)] {
                    let r = row + up;
                    let hit: Vec<i32> = (c0 + shift..c1 + shift)
                        .filter(|c| is_text(self.grid, *c, r) && self.in_clip(*c, r))
                        .collect();
                    if !hit.is_empty() {
                        for col in hit {
                            if let Some(c) = self.grid.get_mut(col, r) {
                                c.attrs |= attr::UNDERLINE;
                            }
                        }
                        return;
                    }
                }
            }
            for col in c0..c1 {
                match style {
                    PenStyle::Dash => self.glyph(col, row, '╌', fg),
                    PenStyle::Dot => self.glyph(col, row, '┈', fg),
                    _ => {
                        let at = box_mask(self.grid.get(col, row).map_or(' ', |cell| cell.ch));
                        let mask = if col == c0 && c1 - c0 > 1 && at & (U | D) != 0 {
                            R
                        } else if col == c1 - 1 && c1 - c0 > 1 && at & (U | D) != 0 {
                            L
                        } else {
                            L | R
                        };
                        self.add_box(col, row, mask, fg)
                    }
                }
            }
        } else if dx <= 4 && dy <= 3 {
            // A squiggle segment (the code editor draws its diagnostics as short zigzag lines): a curly
            // underline in that color under the text cell; a terminal without curly underlines gets a plain one
            // and the letters tinted (a slanted line of half blocks would be a red wall).
            // The segment hangs 21..23 of 24 below the text's top; text rows round to the nearest (`row_of`), so
            // measure from the top of the line: the squiggle is on the row of its letters, not the one below.
            let row = self.row_of(from.y.min(to.y) - CELL.cy * 7 / 8);
            let (x0, x1) = (
                from.x.min(to.x) + self.origin.x,
                from.x.max(to.x) + self.origin.x,
            );
            for col in x0.div_euclid(CELL.cx)..=(x1 - 1).max(x0).div_euclid(CELL.cx) {
                if self.in_clip(col, row)
                    && let Some(cell) = self.grid.get_mut(col, row)
                {
                    if self.curly {
                        cell.attrs = (cell.attrs & !attr::UNDERLINE) | attr::CURLY;
                        cell.ul = Some(fg);
                    } else {
                        cell.attrs |= attr::UNDERLINE;
                        if cell.ch != ' ' {
                            cell.fg = cell.fg.mix(fg, 0.6);
                        }
                    }
                }
            }
        } else {
            // A slanted line: Bresenham, each pixel marks the half of the cell it falls in.
            let (mut x, mut y) = (from.x, from.y);
            let (sx, sy) = ((to.x - x).signum(), (to.y - y).signum());
            let mut err = dx - dy;
            let mut last = None;
            loop {
                let (ax, ay) = (x + self.origin.x, y + self.origin.y);
                let mark = (
                    ax.div_euclid(CELL.cx),
                    ay.div_euclid(CELL.cy),
                    ay.rem_euclid(CELL.cy) >= CELL.cy / 2,
                );
                if last != Some(mark) {
                    self.glyph(mark.0, mark.1, if mark.2 { '▄' } else { '▀' }, fg);
                    last = Some(mark);
                }
                if (x, y) == (to.x, to.y) {
                    break;
                }
                let e2 = 2 * err;
                if e2 > -dy {
                    err -= dy;
                    x += sx;
                }
                if e2 < dx {
                    err += dx;
                    y += sy;
                }
            }
        }
    }

    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        if text.is_empty() {
            return;
        }
        let color = if color == Color::DEFAULT {
            if font.color == Color::DEFAULT {
                Color::WINDOW_TEXT
            } else {
                font.color
            }
        } else {
            color
        };
        let fg = rgb_of(color);
        let mut attrs = 0;
        if color == Color::GRAY_TEXT {
            attrs |= attr::DIM;
        }
        if self.focus || font.style.contains(FontStyle::Bold) {
            attrs |= attr::BOLD;
        }
        if font.style.contains(FontStyle::Italic) {
            attrs |= attr::ITALIC;
        }
        if font.style.contains(FontStyle::Underline) {
            attrs |= if self.curly && fg.0 > 170 && fg.1 < 100 && fg.2 < 100 {
                attr::CURLY
            } else {
                attr::UNDERLINE
            };
        }
        if font.style.contains(FontStyle::StrikeOut) {
            attrs |= attr::STRIKE;
        }
        // Text starts on the first cell fully inside its position, so that a small inset lands inside a frame drawn
        // on the cell boundary; its row is the nearest one.
        let mut row = (pos.y + self.origin.y + CELL.cy / 2).div_euclid(CELL.cy);
        let mut col = (pos.x + self.origin.x + CELL.cx - 1).div_euclid(CELL.cx);
        let start_col = col;
        // A control less than a row high owns the row its middle is in; text whose top rounds to the next row (or the
        // one before) is on that row, not cut away by the clip.
        // (Not in a taller one: there a row that is out of the clip is below its last row, and text on it is gone, not
        // moved onto the row above it, over that row's own text.)
        let short = self
            .effective_clip()
            .is_none_or(|c| c.height() < CELL.cy * 3 / 2);
        if short
            && !self.in_clip(start_col, row)
            && let Some(d) = [-1, 1]
                .into_iter()
                .find(|d| self.in_clip(start_col, row + d))
        {
            row += d;
        }
        if let Some((r, c)) = self.tiny_box
            && row == r
            && (col - c).abs() <= 1
            && (text == "x" || text == "o" || text == ".")
        {
            // The mark of a check box or a radio button (`.`: an unchecked radio button).
            let accent = rgb_of(Color::HIGHLIGHT);
            if self.in_clip(c, r) {
                match text {
                    "x" => self.grid.put(c, r, '☑', accent, attr::BOLD),
                    "o" => self.grid.put(c, r, '◉', accent, attr::BOLD),
                    _ => self.grid.put(c, r, '○', rgb_of(Color::BTN_TEXT), 0),
                }
            }
            return;
        }
        if self.box_end == Some((row, col - 1)) {
            col += 1;
            self.box_end = None;
        }
        if self.fancy && self.unicode && matches!(text, "[ ]" | "[x]" | "[-]") {
            // The check mark of a list row (a tree, a list view, a check list box): a glyph in the middle cell.
            let (glyph, mark, attrs) = match text {
                "[x]" => ('☑', rgb_of(Color::HIGHLIGHT), attr::BOLD),
                "[-]" => ('▣', rgb_of(Color::HIGHLIGHT), 0),
                _ => (
                    '☐',
                    fg.mix(self.grid.get(col, row).map_or(fg, |c| c.bg), 0.25),
                    0,
                ),
            };
            if self.in_clip(col + 1, row) {
                self.grid.put(col + 1, row, glyph, mark, attrs);
            }
            return;
        }
        let plain = !self.unicode;
        // Text that is cut by the right edge of its clip ends in an ellipsis in the last cell that shows, not in half
        // a word.
        let total = text_width(text) as i32;
        let mut avail = 0;
        while avail <= total && self.in_clip(col + avail, row) {
            avail += 1;
        }
        let ellipsis_at = (!plain
            && total >= 4
            && avail >= 3
            && total > avail
            && !self.in_clip(col + avail, row))
        .then_some(col + avail - 1);
        for ch in text.chars() {
            let ch = if ch.is_control() {
                ' '
            } else if plain {
                ascii_of(ch)
            } else {
                ch
            };
            let w = char_width(ch) as i32;
            if w == 0 {
                continue;
            }
            if Some(col) == ellipsis_at || ellipsis_at.is_some_and(|e| col + w > e + 1 && col <= e)
            {
                if self.in_clip(col, row) {
                    self.grid.put(col, row, '…', fg, attrs);
                }
                break;
            }
            if self.in_clip(col, row) && (w == 1 || self.in_clip(col + 1, row)) {
                self.grid.put(col, row, ch, fg, attrs);
            }
            col += w;
        }
        if self.links {
            // Addresses in the text are links.
            let mut x = start_col;
            let mut open: Option<(i32, usize)> = None;
            let chars: Vec<char> = text.chars().collect();
            let mut i = 0;
            let mut spans: Vec<(i32, i32, String)> = Vec::new();
            while i < chars.len() {
                let rest: String = chars[i..].iter().take(8).collect();
                if open.is_none() && (rest.starts_with("http://") || rest.starts_with("https://")) {
                    open = Some((x, i));
                }
                if let Some((x0, i0)) = open
                    && (chars[i].is_whitespace() || matches!(chars[i], '"' | '\'' | '<' | '>'))
                {
                    let url: String = chars[i0..i].iter().collect();
                    let trimmed = url.trim_end_matches(['.', ',', ')', ';']);
                    let cut = url.chars().count() - trimmed.chars().count();
                    spans.push((x0, x - cut as i32, trimmed.to_string()));
                    open = None;
                }
                x += char_width(chars[i]) as i32;
                i += 1;
            }
            if let Some((x0, i0)) = open {
                let url: String = chars[i0..].iter().collect();
                let trimmed = url.trim_end_matches(['.', ',', ')', ';']);
                let cut = url.chars().count() - trimmed.chars().count();
                spans.push((x0, x - cut as i32, trimmed.to_string()));
            }
            for (x0, x1, url) in spans {
                let id = self.grid.link_id(&url);
                for c in x0..x1 {
                    if let Some(cell) = self.grid.get_mut(c, row) {
                        cell.link = id;
                    }
                }
            }
        }
    }

    fn underline_span(&mut self, from: Point, width: i32) {
        let row = (from.y + self.origin.y + CELL.cy / 2).div_euclid(CELL.cy);
        let col = (from.x + self.origin.x + CELL.cx - 1).div_euclid(CELL.cx);
        for c in col..col + (width + CELL.cx - 1) / CELL.cx {
            if self.in_clip(c, row)
                && let Some(cell) = self.grid.get_mut(c, row)
            {
                cell.attrs |= attr::UNDERLINE;
            }
        }
    }

    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        // Clips are given (and returned) in the current origin's space, so that saving and restoring one round-trips.
        let r = r.map(|r| r.offset(self.origin.x, self.origin.y));
        std::mem::replace(&mut self.clip, r).map(|o| o.offset(-self.origin.x, -self.origin.y))
    }

    fn set_clip_limit(&mut self, limit: Option<Rect>) -> Option<Rect> {
        // The tree painter sets it for each control: a new control.
        self.guard = None;
        self.box_end = None;
        self.tiny_box = None;
        self.last_compact = None;
        self.focus = false;
        std::mem::replace(&mut self.limit, limit)
    }

    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }

    fn origin(&self) -> Point {
        self.origin
    }

    fn visible_rect(&self) -> Option<Rect> {
        let all = Rect::new(
            0,
            0,
            self.grid.cols as i32 * CELL.cx,
            self.grid.rows as i32 * CELL.cy,
        );
        let v = self.effective_clip().map_or(all, |c| c.intersect(&all));
        Some(v.offset(-self.origin.x, -self.origin.y))
    }

    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let path = vec![
            pts.iter()
                .map(|p| (p.x as f64, p.y as f64))
                .collect::<Vec<PointF>>(),
        ];
        let vis = self.visible_rect();
        let spans = path_spans(&path, FillRule::EvenOdd, vis);
        self.paint_spans(spans, color);
    }

    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let vis = self.visible_rect();
        let spans = path_spans(path, rule, vis);
        self.paint_spans(spans, color);
    }

    fn fill_ellipse(&mut self, r: Rect, color: Color) {
        let (cx, cy) = (
            (r.left + r.right) as f64 / 2.0,
            (r.top + r.bottom) as f64 / 2.0,
        );
        let (rx, ry) = (r.width() as f64 / 2.0, r.height() as f64 / 2.0);
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let mut spans = Vec::new();
        for y in r.top..r.bottom {
            let dy = (y as f64 + 0.5 - cy) / ry;
            let dx = (1.0 - dy * dy).max(0.0).sqrt() * rx;
            spans.push((y, (cx - dx).round() as i32, (cx + dx).round() as i32));
        }
        self.paint_spans(spans, color);
    }

    fn draw_image(&mut self, pos: Point, img: &Image) {
        if img.width <= 0 || img.height <= 0 {
            return;
        }
        let at = pos.offset(self.origin.x, self.origin.y);
        let (col0, row0) = (
            (at.x + CELL.cx / 2).div_euclid(CELL.cx),
            (at.y + CELL.cy / 2).div_euclid(CELL.cy),
        );
        let (cols, rows) = (
            (img.width + CELL.cx - 1) / CELL.cx,
            (img.height + CELL.cy - 1) / CELL.cy,
        );
        let half = CELL.cy / 2;
        // The mean of a block of the image; `None` when it is (nearly) transparent.
        let block = |x0: i32, y0: i32| -> Option<Rgb> {
            let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for y in y0..(y0 + half).min(img.height) {
                for x in x0..(x0 + CELL.cx).min(img.width) {
                    let p = img.pixel(x, y);
                    let al = p >> 24;
                    r += ((p >> 16) & 255) * al;
                    g += ((p >> 8) & 255) * al;
                    b += (p & 255) * al;
                    a += al;
                    n += 1;
                }
            }
            (n > 0 && a * 4 >= n * 255).then(|| {
                Rgb(
                    (r / a.max(1)) as u8,
                    (g / a.max(1)) as u8,
                    (b / a.max(1)) as u8,
                )
            })
        };
        if matches!(
            self.rung,
            ImageRung::Kitty | ImageRung::Sixel | ImageRung::Iterm2
        ) && self.in_clip(col0, row0)
        {
            let image = if self.rung == ImageRung::Sixel {
                let size = Size::new(cols * self.cell_px.0, rows * self.cell_px.1);
                crate::graphics::prepare_image(
                    size,
                    img,
                    Rect::new(0, 0, img.width, img.height),
                    255,
                    crate::graphics::ImageFilter::Bilinear,
                )
                .unwrap_or_else(|| img.clone())
            } else {
                img.clone()
            };
            self.grid.images.push(PlacedImage {
                col: col0,
                row: row0,
                cols,
                rows,
                image,
            });
        }
        for rr in 0..rows {
            for cc in 0..cols {
                let (col, row) = (col0 + cc, row0 + rr);
                if !self.in_clip(col, row) {
                    continue;
                }
                let top = block(cc * CELL.cx, rr * CELL.cy);
                let bot = block(cc * CELL.cx, rr * CELL.cy + half);
                match (top, bot) {
                    (Some(t), Some(b)) => {
                        self.put_cell(
                            col,
                            row,
                            Cell {
                                ch: '▀',
                                fg: t,
                                bg: b,
                                attrs: 0,
                                width: 1,
                                link: 0,
                                ul: None,
                            },
                        );
                    }
                    (Some(t), None) => self.glyph(col, row, '▀', t),
                    (None, Some(b)) => self.glyph(col, row, '▄', b),
                    (None, None) => {}
                }
            }
        }
    }
}

/// What a glyph of the controls (an expander, a spin arrow) is on a terminal that has no more than ASCII.
fn ascii_of(c: char) -> char {
    match c {
        '▾' => 'v',
        '▴' => '^',
        '▸' => '>',
        '◂' => '<',
        '⌕' => '?',
        '⋯' => '.',
        '▦' => '#',
        '◷' => '@',
        '≡' => '=',
        '…' => '~',
        c => c,
    }
}

/// The cells a rectangle (in pixels of the grid) covers, as `(column, row, end column, end row)`: the cells a fill
/// of it paints.
pub fn snap_cells(r: Rect) -> (i32, i32, i32, i32) {
    let (c0, c1) = if r.width() < CELL.cx {
        let c = ((r.left + r.right) / 2).div_euclid(CELL.cx);
        (c, c + 1)
    } else {
        let c0 = (r.left + CELL.cx / 2).div_euclid(CELL.cx);
        (
            c0,
            ((r.right + CELL.cx / 2).div_euclid(CELL.cx)).max(c0 + 1),
        )
    };
    let (r0, r1) = if r.height() < CELL.cy * 3 / 2 {
        let w = ((r.top + r.bottom) / 2).div_euclid(CELL.cy);
        (w, w + 1)
    } else {
        let r0 = (r.top + CELL.cy / 2).div_euclid(CELL.cy);
        (
            r0,
            ((r.bottom + CELL.cy / 2).div_euclid(CELL.cy)).max(r0 + 1),
        )
    };
    (c0, r0, c1, r1)
}
