//! The terminal look of the standard controls, drawn over what each control painted (after `skin.rs`'s cell forms):
//! one frame color for every frame, an accent ring on the frame of the control with the keyboard focus (an accent bar
//! on a field that has none), a thumb on the frame of a list that scrolls, faces for tall buttons.
//!
//! The surface levels are the form (level 0), the fields and lists (below it) and the raised faces (above it); the
//! accent is the style's highlight, the outline is the text color a third of the way to the surface it is on.

use super::canvas::{CELL, CellCanvas, box_glyph, box_mask, rgb_of, snap_cells};
use super::cell::*;
use super::skin::{Skin, hot, k_accent, k_prop_bool, k_prop_str, k_text, readable};
use super::theme;
use crate::app::App;
use crate::component::ComponentId;
use crate::types::{Color, Rect};

type Cells = (i32, i32, i32, i32);

/// The color of a frame on `bg`.
pub(super) fn outline(bg: Rgb) -> Rgb {
    bg.mix(readable(bg), 0.30)
}

impl CellCanvas<'_> {
    fn std_bg(&self, col: i32, row: i32) -> Rgb {
        self.k_bg(col, row)
    }

    fn std_recolor(&mut self, (c0, r0, c1, r1): Cells, f: &mut dyn FnMut(&mut Cell)) {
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

    /// The cells of the frame of `cells` (the glyphs of box drawing on its edge).
    fn frame_cells_of(&self, (c0, r0, c1, r1): Cells) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let is_box = |g: &Grid, c: i32, r: i32| {
            g.get(c, r)
                .is_some_and(|x| x.ch != ' ' && box_mask(x.ch) != 0)
        };
        for c in c0..c1 {
            for r in [r0, r1 - 1] {
                if is_box(self.grid, c, r) {
                    out.push((c, r));
                }
            }
        }
        for r in r0 + 1..r1 - 1 {
            for c in [c0, c1 - 1] {
                if is_box(self.grid, c, r) {
                    out.push((c, r));
                }
            }
        }
        out
    }

    /// Whether the control is framed by box drawing (its top left cell is a corner: a line going down and one right).
    pub(super) fn is_framed(&self, (c0, r0, c1, r1): Cells) -> bool {
        c1 - c0 >= 2
            && r1 - r0 >= 2
            && self
                .grid
                .get(c0, r0)
                .is_some_and(|c| c.ch != ' ' && box_mask(c.ch) & 10 == 10)
    }

    /// Colors the frame of `cells`.
    fn paint_frame(&mut self, cells: Cells, fg: Rgb) {
        for (c, r) in self.frame_cells_of(cells) {
            if self.in_clip(c, r)
                && let Some(cell) = self.grid.get_mut(c, r)
            {
                cell.fg = fg;
                cell.attrs &= !attr::DIM;
            }
        }
    }

    /// The thumb of a list on its frame (or on its last column when it has none): `top` of `total` rows, `view` shown.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_thumb(
        &mut self,
        sk: &Skin,
        id: ComponentId,
        cells: Cells,
        first_row: i32,
        top: usize,
        view: usize,
        total: usize,
        focused: bool,
    ) {
        let (c0, r0, c1, r1) = cells;
        let framed = self.is_framed(cells);
        let col = c1 - 1;
        let (a, b) = if framed { (r0 + 1, r1 - 1) } else { (r0, r1) };
        let a = a.max(first_row);
        let len = b - a;
        if len < 2 || view == 0 || total <= view {
            return;
        }
        let n = ((len as i64 * view as i64 + total as i64 / 2) / total as i64).clamp(1, len as i64)
            as i32;
        let travel = (total - view) as i64;
        let at = (((len - n) as i64 * top.min(total - view) as i64 + travel / 2) / travel) as i32;
        self.thumbs.push(super::thumb::ThumbHit {
            id,
            col,
            a,
            len,
            n,
            at,
            top: top.min(total - view),
            view,
            total,
        });
        let bg = self.std_bg(c0, r0);
        let over = sk.pointer.is_some_and(|(pc, pr)| {
            sk.under == Some(id) && pc >= c1 - 2 && pc < c1 && pr >= a && pr < b
        });
        if theme::textual() {
            // In the right edge: the edge's own thin line, the thumb a half cell wide on it, its ends to the half
            // row (`skin_textual.rs` colors the line with the edge).
            let t = theme::tx();
            let outside = if framed {
                self.grid.get(c1, a).map_or(t.bg, |x| x.bg)
            } else {
                self.std_bg(col, a)
            };
            let thumb = t.thumb(outside, over, focused);
            let size = ((len as i64 * 2 * view as i64 + total as i64 / 2) / total as i64)
                .clamp(2, len as i64 * 2) as i32;
            let from = (((len * 2 - size) as i64 * top.min(total - view) as i64 + travel / 2)
                / travel) as i32;
            for (i, r) in (a..b).enumerate() {
                let (h0, h1) = (i as i32 * 2, i as i32 * 2 + 2);
                let on = |h: i32| h >= from && h < from + size;
                let (ch, fg) = match (on(h0), on(h1 - 1)) {
                    (true, true) => ('▌', thumb),
                    (true, false) => ('▘', thumb),
                    (false, true) => ('▖', thumb),
                    _ => ('▎', t.edge(outside)),
                };
                if self.in_clip(col, r) {
                    self.put_cell(
                        col,
                        r,
                        Cell {
                            ch,
                            fg,
                            bg: outside,
                            attrs: 0,
                            width: 1,
                            link: 0,
                            ul: None,
                        },
                    );
                }
            }
            return;
        }
        let fg = if over {
            k_accent()
        } else if focused {
            k_accent().mix(readable(bg), 0.45)
        } else {
            bg.mix(readable(bg), 0.55)
        };
        for i in 0..n {
            let r = a + at + i;
            if self.in_clip(col, r) {
                self.grid.put(col, r, '┃', fg, attr::BOLD);
            }
        }
    }

    /// The cells of a control that is framed: a frame's top edge sits half a row up (`cells_of` of the canvas), so on
    /// a control that does not start on a row the frame can begin a row above the cells a fill covers.
    pub(super) fn frame_of(&self, bounds: Rect, cells: Cells) -> Cells {
        if self.is_framed(cells) || bounds.height() < CELL.cy {
            return cells;
        }
        let up = (
            cells.0,
            (bounds.top + CELL.cy / 2 - 5).div_euclid(CELL.cy),
            cells.2,
            cells.3,
        );
        if up.1 < cells.1 && self.is_framed(up) {
            up
        } else {
            cells
        }
    }

    /// Called after control `id` of `class` painted and got its cell form (`skin.rs`).
    pub(super) fn skin_standard(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
        class: &str,
    ) {
        let cells = self.frame_of(bounds, cells);
        self.std_ellipsis(app, id, cells, class);
        let enabled = app.is_enabled(id);
        let focused = sk.focused == Some(id) && enabled;
        let textual = theme::textual();
        match class {
            // (The Textual theme's buttons and one-row fields are drawn by `skin_textual.rs`.)
            "Button" | "BitBtn" if textual => {}
            "Button" | "BitBtn" => self.std_button(sk, app, id, cells, focused),
            "ScrollBox" => {
                self.std_ring_quiet(cells);
                self.std_scroll_box(sk, app, id, bounds, cells);
            }
            "TabSheet" => self.std_sheet(cells),
            "ToolBar" => {
                let bg = self.std_bg(cells.0, cells.1);
                let bar = if textual {
                    theme::tx().panel
                } else {
                    bg.mix(readable(bg), 0.06)
                };
                self.std_recolor(cells, &mut |cell| cell.bg = bar);
            }
            "ToolButton" => self.std_tool_button(sk, app, id, cells),
            "CheckBox" | "RadioButton" => self.std_mark(cells),
            "Panel" | "Bevel" | "GroupBox" | "RadioGroup" | "CheckGroup" | "TabControl" => {
                self.std_ring_quiet(cells)
            }
            "Edit" | "MaskEdit" | "LabeledEdit" | "ButtonedEdit" | "ComboBox" | "ColorBox"
            | "SearchBox" | "NumberBox" | "DateEdit" | "TimeEdit" | "CalcEdit" | "EditButton"
            | "FileNameEdit" | "DirectoryEdit" | "ValidateEdit" | "ListFilterEdit"
            | "ListViewFilterEdit" | "TreeFilterEdit" | "DateTimePicker" | "DomainUpDown"
            | "ComboBoxEx" => {
                if self.is_framed(cells) {
                    self.std_ring(cells, focused);
                } else if !textual {
                    self.std_field(sk, id, cells, focused, enabled);
                }
            }
            "CodeEdit" | "RichView" | "MarkdownView" => {
                if self.is_framed(cells) {
                    self.std_ring(cells, focused);
                }
            }
            "Memo" | "ListBox" | "CheckListBox" | "TreeView" | "ListView" | "StringGrid"
            | "DrawGrid" => {
                if self.is_framed(cells) {
                    self.std_ring(cells, focused);
                }
                self.std_scroll(sk, app, id, cells, class, focused);
                if matches!(class, "StringGrid" | "DrawGrid") {
                    self.std_grid(app, id, bounds, cells, class);
                }
            }
            _ => {}
        }
    }

    /// The mark of a check box or a radio button sits on the same surface as its caption (it is not a tile of its own).
    fn std_mark(&mut self, (c0, r0, c1, r1): Cells) {
        if c1 - c0 < 4 {
            return;
        }
        for row in r0..r1 {
            let face = self.std_bg(c1 - 1, row);
            self.std_recolor((c0, row, c0 + 3, row + 1), &mut |cell| cell.bg = face);
        }
    }

    /// Text that is cut at the edge of a button, a label or a list row ends in an ellipsis.
    fn std_ellipsis(&mut self, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells, class: &str) {
        let width = c1 - c0;
        match class {
            "Button" | "BitBtn" | "Label" => {
                let caption: String = k_prop_str(app, id, "Caption").replace('&', "");
                let wrap = k_prop_bool(app, id, "WordWrap");
                let need = text_width(&caption) as i32;
                if caption.is_empty()
                    || wrap
                    || need <= width - if class == "Label" { 0 } else { 2 }
                    || caption.contains('\n')
                {
                    return;
                }
                let row = (r0 + r1 - 1) / 2;
                let Some(sample) = (c0..c1).find_map(|c| {
                    self.grid
                        .get(c, row)
                        .filter(|x| x.ch != ' ' && box_mask(x.ch) == 0)
                        .copied()
                }) else {
                    return;
                };
                let button = class != "Label";
                let room = (width - if button { 2 } else { 0 }).max(2) as usize;
                let mut shown = String::new();
                let mut w = 0;
                for ch in caption.chars() {
                    let cw = char_width(ch);
                    if w + cw > room - 1 {
                        break;
                    }
                    shown.push(ch);
                    w += cw;
                }
                shown.push('…');
                w += 1;
                let start = if button {
                    c0 + (width - w as i32) / 2
                } else {
                    c0
                };
                // The row is blanked where the cut text was, then written again.
                for c in c0..c1 {
                    if self.in_clip(c, row)
                        && self.grid.get(c, row).is_some_and(|x| box_mask(x.ch) == 0)
                    {
                        self.grid.put(c, row, ' ', sample.fg, 0);
                    }
                }
                for (k, ch) in shown.chars().enumerate() {
                    let c = start + k as i32;
                    if self.in_clip(c, row) {
                        self.grid
                            .put(c, row, ch, sample.fg, sample.attrs & !attr::UNDERLINE);
                    }
                }
            }
            "ListBox" | "CheckListBox" => {
                let framed_rows = self.is_framed((c0, r0, c1, r1));
                let inner = if framed_rows {
                    (c0 + 1, r0 + 1, c1 - 1, r1 - 1)
                } else {
                    (c0, r0, c1, r1)
                };
                let (top, items): (usize, Vec<String>) = if class == "ListBox" {
                    match app.get::<crate::stdctrls::ListBox>(id) {
                        Some(l) => (
                            l.top_index().max(0) as usize,
                            l.items().iter().map(|s| s.to_string()).collect(),
                        ),
                        None => return,
                    }
                } else {
                    match app.get::<crate::checklst::CheckListBox>(id) {
                        Some(l) => (
                            l.top_index(),
                            l.items().iter().map(|s| s.to_string()).collect(),
                        ),
                        None => return,
                    }
                };
                let inner_w = inner.2 - inner.0;
                let start = if class == "ListBox" { 1 } else { 4 };
                for row in inner.1..inner.3 {
                    let Some(text) = items.get(top + (row - inner.1) as usize) else {
                        break;
                    };
                    if text_width(text) as i32 > inner_w - start && self.in_clip(inner.2 - 1, row) {
                        let fg = self.grid.get(inner.2 - 2, row).map_or(k_text(), |x| x.fg);
                        self.grid.put(inner.2 - 1, row, '…', fg, 0);
                        // (The cut text runs on over the frame's cell: the frame is put back.)
                        if framed_rows
                            && self
                                .grid
                                .get(inner.2, row)
                                .is_some_and(|x| box_mask(x.ch) == 0)
                        {
                            let line = outline(self.std_bg(inner.2 - 1, row));
                            self.grid.put(inner.2, row, '│', line, 0);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// An empty list says so, quietly.
    fn std_empty(&mut self, cells: Cells, first_row: i32) {
        let (c0, r0, c1, r1) = cells;
        let framed = self.is_framed(cells);
        let (ic0, ic1, ir1) = if framed {
            (c0 + 1, c1 - 1, r1 - 1)
        } else {
            (c0, c1, r1)
        };
        let row = first_row.max(if framed { r0 + 1 } else { r0 });
        if ic1 - ic0 < 12 || row >= ir1 {
            return;
        }
        let bg = self.std_bg(ic0, row);
        let fg = bg.mix(readable(bg), 0.45);
        for (k, ch) in "No items".chars().enumerate() {
            let c = ic0 + 1 + k as i32;
            if self.in_clip(c, row) {
                self.grid.put(c, row, ch, fg, attr::ITALIC);
            }
        }
    }

    fn std_ring_quiet(&mut self, cells: Cells) {
        let inside = self.std_bg(
            (cells.0 + 1).min(cells.2 - 1),
            (cells.1 + 1).min(cells.3 - 1),
        );
        self.paint_frame(cells, outline(inside));
    }

    /// The frame of a field or a list: quiet, the accent while it has the focus.
    fn std_ring(&mut self, cells: Cells, focused: bool) {
        let inside = self.std_bg(cells.0 + 1, cells.1 + 1);
        let fg = if focused { k_accent() } else { outline(inside) };
        self.paint_frame(cells, fg);
    }

    /// The body of a tab sheet is a framed page under its tabs.
    fn std_sheet(&mut self, (c0, r0, c1, r1): Cells) {
        if c1 - c0 < 3 || r1 - r0 < 3 {
            return;
        }
        let fg = outline(self.std_bg(c0 + 1, r0 + 1));
        let style = self.style;
        let g = |m| box_glyph(m, style);
        let (u, d, l, r) = (1u8, 2u8, 4u8, 8u8);
        let mut marks: Vec<(i32, i32, char)> = Vec::new();
        for c in c0 + 1..c1 - 1 {
            marks.push((c, r0, g(l | r)));
            marks.push((c, r1 - 1, g(l | r)));
        }
        for row in r0 + 1..r1 - 1 {
            marks.push((c0, row, g(u | d)));
            marks.push((c1 - 1, row, g(u | d)));
        }
        marks.push((c0, r0, g(d | r)));
        marks.push((c1 - 1, r0, g(d | l)));
        marks.push((c0, r1 - 1, g(u | r)));
        marks.push((c1 - 1, r1 - 1, g(u | l)));
        for (c, row, ch) in marks {
            if self.in_clip(c, row) {
                self.grid.put(c, row, ch, fg, 0);
            }
        }
    }

    /// A tool button: flat on the bar, lifted under the pointer, the accent while it is pressed or down.
    fn std_tool_button(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let style = k_prop_str(app, id, "Style");
        if style.contains("Divider") || style.contains("Separator") || !app.is_enabled(id) {
            return;
        }
        let under = self.std_bg(c0, r0);
        let bar = under.mix(readable(under), 0.06);
        let down = k_prop_bool(app, id, "Down");
        let over = Self::std_over(sk, id, (c0, r0, c1, r1));
        let acc = k_accent();
        let face = if sk.pressed == Some(id) && over {
            bar.mix(acc, 0.45)
        } else if down {
            bar.mix(acc, 0.30)
        } else if over {
            hot(bar).mix(acc, 0.10)
        } else {
            bar
        };
        self.std_recolor((c0, r0, c1, r1), &mut |cell| cell.bg = face);
    }

    /// The scroll bars of a scroll box, thin ones inside its frame.
    fn std_scroll_box(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
    ) {
        let Some(sb) = app.get::<crate::forms::ScrollBox>(id) else {
            return;
        };
        let bg = self.std_bg(cells.0 + 1, cells.1 + 1);
        for horizontal in [false, true] {
            let Some((track, thumb)) = sb.bar_rects(horizontal) else {
                continue;
            };
            let t = snap_cells(track.offset(bounds.left, bounds.top));
            let th = snap_cells(thumb.offset(bounds.left, bounds.top));
            let over = sk.pointer.is_some_and(|(c, r)| {
                sk.under == Some(id) && c >= th.0 && c < th.2 && r >= th.1 && r < th.3
            });
            let thumb_fg = if over {
                k_accent()
            } else {
                bg.mix(readable(bg), 0.55)
            };
            let line = outline(bg);
            if theme::textual() {
                // A slim lane in the middle of the track, the thumb placed to the eighth of a cell.
                let tx = theme::tx();
                let track_c = bg.mix(tx.fg, 0.06);
                let thumb_c = tx.thumb(track_c, over, false);
                let cells: Vec<(i32, i32)> = if horizontal {
                    (t.0..t.2).map(|c| (c, (t.1 + t.3 - 1) / 2)).collect()
                } else {
                    (t.1..t.3).map(|r| ((t.0 + t.2 - 1) / 2, r)).collect()
                };
                let (a, b) = if horizontal {
                    (thumb.left, thumb.right)
                } else {
                    (thumb.top, thumb.bottom)
                };
                let unit = if horizontal { CELL.cx } else { CELL.cy };
                // (The track's cells start where its rectangle snaps to.)
                let snap0 = if horizontal {
                    t.0 * CELL.cx - bounds.left
                } else {
                    t.1 * CELL.cy - bounds.top
                };
                let to8 = |px: i32| ((px - snap0) * 8 + unit / 2) / unit;
                for row in t.1..t.3 {
                    for col in t.0..t.2 {
                        if self.in_clip(col, row) {
                            self.put_cell(
                                col,
                                row,
                                Cell {
                                    ch: ' ',
                                    fg: line,
                                    bg,
                                    attrs: 0,
                                    width: 1,
                                    link: 0,
                                    ul: None,
                                },
                            );
                        }
                    }
                }
                super::skin_textual::lane(
                    self,
                    &cells,
                    !horizontal,
                    to8(a),
                    to8(b).max(to8(a) + 8),
                    track_c,
                    thumb_c,
                    bg,
                );
                continue;
            }
            for row in t.1..t.3 {
                for col in t.0..t.2 {
                    if !self.in_clip(col, row) {
                        continue;
                    }
                    // One cell wide (high): the middle one of the track.
                    let on_lane = if horizontal {
                        row == (t.1 + t.3 - 1) / 2
                    } else {
                        col == (t.0 + t.2 - 1) / 2
                    };
                    let in_thumb = col >= th.0 && col < th.2 && row >= th.1 && row < th.3;
                    self.put_cell(
                        col,
                        row,
                        Cell {
                            ch: ' ',
                            fg: line,
                            bg,
                            attrs: 0,
                            width: 1,
                            link: 0,
                            ul: None,
                        },
                    );
                    if on_lane {
                        let (ch, fg, at) = if in_thumb {
                            (if horizontal { '━' } else { '┃' }, thumb_fg, attr::BOLD)
                        } else {
                            (if horizontal { '─' } else { '│' }, line, 0)
                        };
                        self.grid.put(col, row, ch, fg, at);
                    }
                }
            }
        }
    }

    /// A grid: the fixed rows and columns are a quiet band, the columns are told apart by rules.
    fn std_grid(&mut self, app: &App, id: ComponentId, bounds: Rect, cells: Cells, class: &str) {
        let inner = if self.is_framed(cells) {
            (cells.0 + 1, cells.1 + 1, cells.2 - 1, cells.3 - 1)
        } else {
            cells
        };
        if inner.2 - inner.0 < 2 || inner.3 - inner.1 < 1 {
            return;
        }
        let mut body = self.std_bg(inner.2 - 1, inner.3 - 1);
        if class == "DrawGrid" {
            // A draw grid that nothing draws is an empty grid on the window color: no stray fills.
            body = rgb_of(Color::WINDOW);
            self.std_recolor(inner, &mut |cell| {
                if cell.ch == ' ' {
                    cell.bg = body;
                }
            });
        }
        let textual = theme::textual();
        let band = if textual {
            theme::tx().panel
        } else {
            body.mix(readable(body), 0.09)
        };
        let rule = if textual {
            body.mix(theme::tx().fg, 0.12)
        } else {
            outline(body)
        };
        let (fixed_rows, fixed_cols, left_col, header, firsts): (
            usize,
            usize,
            usize,
            Rect,
            Vec<Rect>,
        ) = match class {
            "DrawGrid" => match app.get::<crate::grids::DrawGrid>(id) {
                Some(g) => (
                    g.fixed_rows(),
                    g.fixed_cols(),
                    g.left_col(),
                    g.cell_rect(0, 0),
                    (0..g.col_count()).map(|c| g.cell_rect(c, 0)).collect(),
                ),
                None => return,
            },
            _ => match app.get::<crate::grids::StringGrid>(id) {
                Some(g) => (
                    g.fixed_rows(),
                    g.fixed_cols(),
                    g.left_col(),
                    g.cell_rect(0, 0),
                    (0..g.col_count()).map(|c| g.cell_rect(c, 0)).collect(),
                ),
                None => return,
            },
        };
        let row_h = snap_cells(header.offset(bounds.left, bounds.top));
        let header_h = fixed_rows as i32 * (row_h.3 - row_h.1);
        let hr = (inner.1 + header_h).min(inner.3);
        let mut seen: Vec<(i32, i32)> = Vec::new();
        for (c, top) in firsts.iter().enumerate() {
            if c >= fixed_cols && c < left_col {
                continue;
            }
            let a = snap_cells(top.offset(bounds.left, bounds.top));
            if a.0 >= inner.2 || a.2 <= inner.0 {
                continue;
            }
            seen.push((a.0.max(inner.0), a.2.min(inner.2)));
        }
        if fixed_rows > 0 {
            self.std_recolor((inner.0, inner.1, inner.2, hr), &mut |cell| {
                if cell.bg != k_accent() {
                    cell.bg = band;
                }
                cell.attrs |= attr::BOLD;
            });
        }
        for (i, (c0, c1)) in seen.iter().enumerate() {
            if i < fixed_cols {
                self.std_recolor((*c0, hr, *c1, inner.3), &mut |cell| {
                    if cell.bg == body {
                        cell.bg = band;
                    }
                });
            }
            // The rule is the last cell of the column, where it is blank.
            if i + 1 < seen.len() && *c1 > inner.0 && *c1 - 1 < inner.2 {
                for row in inner.1..inner.3 {
                    let blank = self.grid.get(*c1 - 1, row).is_some_and(|c| c.ch == ' ');
                    if blank && self.in_clip(*c1 - 1, row) {
                        self.grid.put(*c1 - 1, row, '│', rule, 0);
                    }
                }
            }
        }
    }

    /// A field without a frame: lifted under the pointer, an accent bar on its left edge and a tint while focused.
    fn std_field(
        &mut self,
        sk: &Skin,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        focused: bool,
        enabled: bool,
    ) {
        if c1 - c0 < 3 {
            return;
        }
        let over = enabled && Self::std_over(sk, id, (c0, r0, c1, r1));
        let acc = k_accent();
        if focused {
            // (The button of an edit box is a key cap of its own: `skin_data.rs`.)
            let face = rgb_of(Color::BTN_FACE);
            self.std_recolor((c0, r0, c1, r1), &mut |cell| {
                if cell.bg != face {
                    cell.bg = cell.bg.mix(acc, 0.10);
                }
            });
            for r in r0..r1 {
                let blank = self.grid.get(c0, r).is_some_and(|c| c.ch == ' ');
                if blank && self.in_clip(c0, r) {
                    self.grid.put(c0, r, '▎', acc, 0);
                }
            }
        } else if over {
            let face = rgb_of(Color::BTN_FACE);
            self.std_recolor((c0, r0, c1, r1), &mut |cell| {
                if cell.bg != face {
                    cell.bg = hot(cell.bg);
                }
            });
        }
    }

    fn std_over(sk: &Skin, id: ComponentId, (c0, r0, c1, r1): Cells) -> bool {
        sk.pointer
            .is_some_and(|(c, r)| sk.under == Some(id) && c >= c0 && c < c1 && r >= r0 && r < r1)
    }

    /// A button taller than a row is a filled face like the one-row ones, not a frame.
    fn std_button(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        focused: bool,
    ) {
        if r1 - r0 < 2 || c1 - c0 < 3 {
            return;
        }
        let inside = self.std_bg(c0 + 1, r0 + 1);
        let acc = k_accent();
        let mut face = if inside.lum() > 128 {
            inside.mix(Rgb(0, 0, 0), 0.09)
        } else {
            inside.mix(Rgb(255, 255, 255), 0.10)
        };
        if focused || (k_prop_bool(app, id, "Default") && app.is_enabled(id)) {
            face = face.mix(acc, 0.30);
        }
        if app.is_enabled(id) {
            if sk.pressed == Some(id) && Self::std_over(sk, id, (c0, r0, c1, r1)) {
                face = face.mix(Rgb(0, 0, 0), 0.25);
            } else if Self::std_over(sk, id, (c0, r0, c1, r1)) {
                face = hot(face);
            }
        }
        let text = k_text();
        self.std_recolor((c0, r0, c1, r1), &mut |cell| {
            if cell.ch != ' ' && box_mask(cell.ch) != 0 {
                cell.ch = ' ';
            }
            cell.bg = face;
            if cell.ch == ' ' {
                cell.fg = text;
            }
            if focused {
                cell.attrs |= attr::BOLD;
            }
        });
    }

    /// The thumb of a scrolling list.
    fn std_scroll(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        cells: Cells,
        class: &str,
        focused: bool,
    ) {
        let framed = self.is_framed(cells);
        let (_, r0, _, r1) = cells;
        let inner_rows = if framed {
            (r1 - r0 - 2).max(0)
        } else {
            r1 - r0
        } as usize;
        let first = if framed { r0 + 1 } else { r0 };
        match class {
            "ListBox" => {
                if let Some(l) = app.get::<crate::stdctrls::ListBox>(id) {
                    if l.count() == 0 {
                        self.std_empty(cells, first);
                    }
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first,
                        l.top_index().max(0) as usize,
                        inner_rows,
                        l.count(),
                        focused,
                    );
                }
            }
            "CheckListBox" => {
                if let Some(l) = app.get::<crate::checklst::CheckListBox>(id) {
                    if l.items().is_empty() {
                        self.std_empty(cells, first);
                    }
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first,
                        l.top_index(),
                        inner_rows,
                        l.items().len(),
                        focused,
                    );
                }
            }
            "TreeView" => {
                if let Some(t) = app.get::<crate::comctrls::TreeView>(id) {
                    if t.items().visible_rows().is_empty() {
                        self.std_empty(cells, first);
                    }
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first,
                        t.top_index(),
                        inner_rows,
                        t.items().visible_rows().len(),
                        focused,
                    );
                }
            }
            "ListView" => {
                if let Some(l) = app.get::<crate::comctrls::ListView>(id) {
                    let header = k_prop_str(app, id, "ViewStyle").contains("Report")
                        && k_prop_bool(app, id, "ShowColumnHeaders");
                    let rows = inner_rows.saturating_sub(usize::from(header));
                    if l.item_count() == 0 {
                        self.std_empty(cells, first + i32::from(header));
                    }
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first + i32::from(header),
                        l.top_index(),
                        rows,
                        l.item_count(),
                        focused,
                    );
                }
            }
            "Memo" => {
                if let Some(m) = app.get::<crate::stdctrls::Memo>(id) {
                    let (top, view, total) = m.scroll_state();
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first,
                        top,
                        view.min(inner_rows),
                        total,
                        focused,
                    );
                }
            }
            "StringGrid" => {
                if let Some(g) = app.get::<crate::grids::StringGrid>(id) {
                    let fixed = g.fixed_rows();
                    let rows = inner_rows.saturating_sub(fixed);
                    self.paint_thumb(
                        sk,
                        id,
                        cells,
                        first + fixed as i32,
                        g.top_row().saturating_sub(fixed),
                        g.visible_row_count().min(rows),
                        g.row_count().saturating_sub(fixed),
                        focused,
                    );
                }
            }
            _ => {}
        }
    }
}
