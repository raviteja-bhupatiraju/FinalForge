//! Geometry (gutter, text area, minimap, overview ruler), the mapping
//! between positions and pixels (with inlay hints and wide characters),
//! and painting.

use std::rc::Rc;

use unicode_width::UnicodeWidthChar;

use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::types::*;

use super::buffer::*;
use super::highlight::{TokenKind, Underlines, kinds_to_tokens};
use super::*;

/// What is drawn for `ch`: a tab is a blank, the line breaks other software
/// knows (form feed, U+2028, ...) a visible dot (EDITOR-01).
fn draw_char(ch: char) -> char {
    if ch == '\t' {
        ' '
    } else if is_foreign_break(ch) {
        '\u{00B7}'
    } else {
        ch
    }
}

/// Where the parts of the control are, in client coordinates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Geom {
    /// The glyph margin (diagnostic icons).
    pub glyph: Rect,
    pub numbers: Rect,
    /// Fold chevrons.
    pub fold: Rect,
    pub text: Rect,
    pub minimap: Option<Rect>,
    pub ruler: Option<Rect>,
    pub hbar: bool,
    pub vbar: bool,
    /// The x of column 0 (scrolled).
    pub text_x: i32,
}

/// The style of inline ghost text: its color (`None`: the hints' one) and whether italic.
pub(crate) type GhostStyle = (Option<Color>, bool);

/// An inlay hint or inline ghost text to place on a line: column, pad
/// before, width, pad after, label, ghost style (`None`: a hint).
type HintItem = (usize, f64, f64, f64, String, Option<GhostStyle>);

/// One inlay hint placed on a line.
#[derive(Clone, Debug)]
pub(crate) struct HintBox {
    /// Where the hint's space starts (relative to column 0).
    pub x: f64,
    pub pad_l: f64,
    /// The width of the tinted box.
    pub w: f64,
    pub label: String,
    /// Inline ghost text (its color, `None`: the hints' one, and whether
    /// italic) rather than a hint: drawn without the hint's box.
    pub ghost: Option<GhostStyle>,
}

/// The horizontal layout of one line.
#[derive(Clone, Debug, Default)]
pub(crate) struct LineGeom {
    /// The caret x of each column `0..=len` (before hints at that column).
    pub caret_x: Vec<f64>,
    /// Where each character is drawn (after hints at its column).
    pub char_x: Vec<f64>,
    pub hints: Vec<HintBox>,
    /// The end of the line, after hints at its end.
    pub end_x: f64,
}

const MINIMAP_LINE: i32 = 2;

/// Word wrap's row index: how many rows the lines before each line take
/// (folds not counted), for one text version and width.
#[derive(Debug, Default)]
pub(crate) struct WrapIndex {
    key: Option<(u64, i64, u64, usize)>,
    /// `prefix[l]`: the rows of lines `0..l`; one more entry than lines.
    prefix: Vec<usize>,
}

impl WrapIndex {
    pub(crate) fn clear(&mut self) {
        self.key = None;
        self.prefix.clear();
    }
}

/// Where a line of `n` characters breaks to fit `width` pixels: the start
/// column of each row (after a space when there is one, else where the
/// width ends).  `x(i)` is the x of column `i`.
pub(crate) fn wrap_breaks(
    chars: &[char],
    n: usize,
    width: f64,
    indent: f64,
    x: impl Fn(usize) -> f64,
) -> Vec<usize> {
    let mut segs = vec![0];
    let mut start = 0;
    loop {
        // Rows after the first start at the line's indentation.
        let width = if start == 0 { width } else { width - indent };
        if start >= n || x(n) - x(start) <= width {
            break;
        }
        let mut e = start + 1;
        while e < n && x(e + 1) - x(start) <= width {
            e += 1;
        }
        let mut k = e;
        while k > start + 1 && chars[k - 1] != ' ' {
            k -= 1;
        }
        if k <= start + 1 {
            k = e;
        }
        segs.push(k);
        start = k;
    }
    segs
}

/// Token kinds of some lines, valid for one (text version, semantic tokens, syntax tree).
pub(super) struct KindsCache {
    key: (u64, u64, u64),
    lines: Vec<usize>,
    kinds: Rc<Vec<(Vec<TokenKind>, Underlines)>>,
}

/// The cells `c` takes (`one_per_char`: one each, the text widgetset's grid).
#[inline]
fn cell_width(c: char, one_per_char: bool) -> usize {
    if one_per_char || c.is_ascii() || is_foreign_break(c) {
        1
    } else {
        c.width().unwrap_or(1)
    }
}

/// Places `hints` (sorted by column) between the characters of `text`:
/// the x of every caret position and character, `cw` pixels a cell, tabs
/// to stops of `tw` cells.
fn layout_line(text: &str, hints: &[HintItem], cw: f64, tw: usize, one_per_char: bool) -> LineGeom {
    let len = text.chars().count();
    let mut g = LineGeom {
        caret_x: Vec::with_capacity(len + 1),
        char_x: Vec::with_capacity(len),
        hints: Vec::new(),
        end_x: 0.0,
    };
    let mut x = 0.0;
    let mut vcol = 0usize;
    let mut hi = 0;
    let place = |g: &mut LineGeom, x: &mut f64, h: &HintItem| {
        let (_, pl, w, pr, label, ghost) = h.clone();
        g.hints.push(HintBox {
            x: *x,
            pad_l: pl,
            w,
            label,
            ghost,
        });
        *x += pl + w + pr;
    };
    let mut chars = text.chars();
    for col in 0..=len {
        g.caret_x.push(x);
        while hi < hints.len() && hints[hi].0 <= col {
            place(&mut g, &mut x, &hints[hi]);
            hi += 1;
        }
        if col < len {
            g.char_x.push(x);
            let c = chars.next().unwrap_or(' ');
            let cells = if c == '\t' {
                tw - vcol % tw
            } else {
                cell_width(c, one_per_char)
            };
            vcol += cells;
            x += cw * cells as f64;
        }
    }
    // Hints past the end of the line.
    for h in &hints[hi..] {
        place(&mut g, &mut x, h);
    }
    g.end_x = x;
    g
}

/// The smaller font the virtual lines are drawn in: one point smaller than the text's (on a grid of cells, the
/// text's own).
pub(crate) fn small_font(font: &Font, coarse: bool) -> Font {
    let mut small = font.clone();
    if !coarse {
        small.size = (font.size - 1).max(6);
    }
    small
}

impl CodeEdit {
    // ---- metrics ---------------------------------------------------------

    pub(crate) fn measure(&self, m: &dyn TextMetrics, font: &Font) {
        let coarse = m.character_cell().is_some();
        // A long run measures the advance to a hundredth of a pixel.
        let advance = |f: &Font| m.text_width(&"0".repeat(100), f) as f64 / 100.0;
        let w = advance(font);
        self.char_wf.set(w.max(1.0));
        // Measured, not scaled from the text's: at 2x a font one point smaller is hardly narrower.
        self.small_wf
            .set(advance(&small_font(font, coarse)).max(1.0));
        self.char_w.set((w.round() as i32).max(1));
        let h = m.text_height(font).max(1);
        let classic = h + 3;
        self.line_h.set(if coarse {
            h
        } else if self.line_height_pct > 0 {
            // Always room for the glyphs, never absurd.
            ((h as i64 * self.line_height_pct.clamp(100, 300) as i64 + 50) / 100) as i32
        } else {
            classic
        });
        self.coarse.set(coarse);
        self.whole_cells.set(m.whole_cells());
        // On a grid of cells the editor has a frame, a cell wide (and high when there are rows for it).
        self.frame_inset.set(crate::extra::cell_frame(
            m,
            self.ctl.width(),
            self.ctl.height(),
            0,
        ));
    }

    /// On a grid of whole cells the text starts on a cell edge wherever the control is: the terminal draws text from
    /// the next cell edge, so an offset text origin put the caret and clicks a cell off the drawn characters.
    fn snap_text_to_cells(&self, c: &dyn Canvas) {
        let phase = if self.whole_cells.get() {
            let (glyph_w, numbers_w, fold_w, _, _) = self.side_widths();
            (-(c.origin().x + glyph_w + numbers_w + fold_w)).rem_euclid(self.char_w.get())
        } else {
            0
        };
        self.cell_phase.set(phase);
    }

    /// The size inside the frame (the whole control on pixels).
    pub(crate) fn inner_size(&self) -> (i32, i32) {
        let (ix, iy) = self.frame_inset.get();
        (self.ctl.width() - 2 * ix, self.ctl.height() - 2 * iy)
    }

    /// The width of the scroll bar the editor draws itself: none inside a frame (the thumb is on the frame).
    pub(crate) fn bar_size(&self) -> i32 {
        if self.frame_inset.get() == (0, 0) {
            self.scroll_bar_size
        } else {
            0
        }
    }

    pub(crate) fn measure_app(&self, app: &App) {
        // A free-standing editor (tests) keeps its last measures.
        let Some(id) = self.ctl.base.try_id() else {
            return;
        };
        // The font as painted.  Not `app.effective_font(id)` alone: during
        // input the editor is taken out of the registry, and that is the
        // default font then, not the editor's (clicks landed lines off).
        let font = match self.paint_font.borrow().clone() {
            Some(f) => f,
            None if !self.ctl.parent_font => self.ctl.font().clone(),
            None => match self.ctl.parent() {
                Some(p) if p != id => app.effective_font(p),
                _ => app.effective_font(id),
            },
        };
        let font = self.zoomed_font(&font);
        self.measure(app.metrics(), &font);
    }

    /// `f` with the zoom applied.
    pub(crate) fn zoomed_font(&self, f: &Font) -> Font {
        let mut f = f.clone();
        f.size = (f.size + self.zoom).max(5);
        f
    }

    // ---- word wrap -------------------------------------------------------------

    /// The width lines wrap at, in pixels (the text area beside a vertical
    /// scroll bar).
    pub(crate) fn wrap_width(&self) -> f64 {
        let (glyph_w, numbers_w, fold_w, ruler_w, mm_w) = self.side_widths();
        let w = self.inner_size().0
            - glyph_w
            - numbers_w
            - fold_w
            - ruler_w
            - mm_w
            - self.bar_size()
            - if self.coarse.get() { 0 } else { 8 }
            // On whole cells the text starts this far right (0 elsewhere).
            - self.cell_phase.get();
        (w as f64).max(self.char_wf.get() * 10.0)
    }

    /// Where `line` wraps: the start column of each of its rows.
    pub fn wrap_segments(&self, line: usize) -> Vec<usize> {
        if !self.word_wrap {
            return vec![0];
        }
        let width = self.wrap_width();
        let cwf = self.char_wf.get();
        // Tabs and wide characters take more than one cell each (EDITOR-11).
        let n = self.line_cells(line);
        if (n as f64) * cwf <= width && !self.has_inline_items(line) {
            return vec![0];
        }
        let text = self.line_text(line);
        let chars: Vec<char> = text.chars().collect();
        let indent = self.wrap_indent_of(&text, width);
        if self.plain_text(&text) && !self.has_inline_items(line) {
            return wrap_breaks(&chars, chars.len(), width, indent, |i| i as f64 * cwf);
        }
        let g = self.line_geom(line, &text);
        let end = g.end_x;
        let n = chars.len();
        wrap_breaks(&chars, n, width, indent, |i| {
            if i >= n { end } else { g.caret_x[i] }
        })
    }

    /// How far the continuation rows of a line with `text` are indented:
    /// its indentation (none when that takes half the width).
    fn wrap_indent_of(&self, text: &str, width: f64) -> f64 {
        let n = leading_cols(text, self.tab_width);
        let x = n as f64 * self.char_wf.get();
        if x * 2.0 > width { 0.0 } else { x }
    }

    /// The indentation of `line`'s continuation rows (word wrap).
    pub(crate) fn wrap_indent(&self, line: usize) -> f64 {
        if !self.word_wrap {
            return 0.0;
        }
        self.wrap_indent_of(&self.line_text(line), self.wrap_width())
    }

    /// The rows before each line (word wrap), computed when the text or
    /// the width changed.
    pub(crate) fn wrap_prefix(&self) -> std::cell::Ref<'_, Vec<usize>> {
        let key = {
            let d = self.d();
            (
                d.version(),
                (self.wrap_width() * 100.0) as i64,
                self.char_wf.get().to_bits(),
                if self.show_inlay_hints {
                    d.inlay_hints.len()
                } else {
                    0
                } ^ d.inline_ghost_weight().rotate_left(17),
            )
        };
        if self.wrap.borrow().key != Some(key) {
            let n = self.line_count();
            let mut prefix = Vec::with_capacity(n + 1);
            let mut acc = 0;
            for l in 0..n {
                prefix.push(acc);
                acc += self.wrap_segments(l).len();
            }
            prefix.push(acc);
            let mut w = self.wrap.borrow_mut();
            w.key = Some(key);
            w.prefix = prefix;
        }
        std::cell::Ref::map(self.wrap.borrow(), |w| &w.prefix)
    }

    /// The wrapped row of its line that `p` is on (0 without word wrap).
    pub(crate) fn wrap_seg_of(&self, p: TextPos) -> usize {
        if !self.word_wrap {
            return 0;
        }
        let segs = self.wrap_segments(p.line);
        segs.partition_point(|&a| a <= p.col).saturating_sub(1)
    }

    /// The gutter parts, the overview ruler and the minimap widths.
    fn side_widths(&self) -> (i32, i32, i32, i32, i32) {
        let w = self.inner_size().0;
        let cw = self.char_w.get();
        let coarse = self.coarse.get();
        let digits = self.line_count().max(99).to_string().len() as i32;
        // The glyph margin is a click target (breakpoints): at least a
        // line high, so a glyph fits square and is easy to hit.
        let glyph_w = if coarse {
            cw
        } else {
            (cw * 2).max(self.line_h.get())
        };
        let numbers_w = if !self.show_line_numbers {
            0
        } else if coarse {
            (digits + 1) * cw
        } else {
            digits * cw + cw
        };
        let fold_w = if !self.show_folding {
            0
        } else if coarse {
            cw
        } else {
            cw * 2
        };
        let gutter = glyph_w + numbers_w + fold_w;
        let ruler_w = if coarse { cw } else { 14 };
        let mm_w = if self.show_minimap && !coarse {
            90.min(((w - gutter) / 5).max(0))
        } else {
            0
        };
        (glyph_w, numbers_w, fold_w, ruler_w, mm_w)
    }

    /// Whether `text` has every character in its own (one) cell: no tab,
    /// and ASCII or the text widgetset's grid.
    pub(crate) fn plain_text(&self, text: &str) -> bool {
        (text.is_ascii() || self.one_cell_per_char()) && !text.contains('\t')
    }

    /// Every character one cell: a grid of character cells that is not the terminal's (whose wide characters take
    /// two cells and combining marks none).
    fn one_cell_per_char(&self) -> bool {
        self.coarse.get() && !self.whole_cells.get()
    }

    fn cell_w(&self, c: char) -> usize {
        cell_width(c, self.one_cell_per_char())
    }

    /// The visual column Up/Down keeps for `col` of `text`: tabs to their stops, characters one cell, on the
    /// terminal the cells they take there.
    pub(crate) fn wanted_col(&self, text: &str, col: usize) -> usize {
        if self.whole_cells.get() {
            visual_col_by(text, col, self.tab_width, |c| self.cell_w(c))
        } else {
            visual_col(text, col, self.tab_width)
        }
    }

    /// The column of `text` at the visual column `want` (see [`Self::wanted_col`]).
    pub(crate) fn col_at_wanted(&self, text: &str, want: usize) -> usize {
        if self.whole_cells.get() {
            col_of_visual_by(text, want, self.tab_width, |c| self.cell_w(c))
        } else {
            col_of_visual(text, want, self.tab_width)
        }
    }

    // ---- geometry ------------------------------------------------------------

    /// The width of line `i` in characters (a line with tabs is as wide as they make it).
    pub(crate) fn line_width(&self, i: usize) -> usize {
        self.line_cells(i)
    }

    /// The cells `line` takes: its length, or with tabs (to their tab stops) and wide
    /// characters their visual width. No allocation for a line of plain ASCII.
    fn line_cells(&self, line: usize) -> usize {
        self.line_cells_in(&self.d().rope, line)
    }

    /// [`line_cells`](Self::line_cells) of `rope` (one borrow of the
    /// document for a loop over many lines).
    fn line_cells_in(&self, rope: &Rope, line: usize) -> usize {
        let len = line_len(rope, line);
        if len == 0 || line >= rope.len_lines() {
            return len;
        }
        if rope
            .line(line)
            .chunks()
            .all(|c| c.is_ascii() && !c.contains('\t'))
        {
            return len;
        }
        let tw = self.tab_width.max(1);
        let mut v = 0;
        for c in line_string(rope, line).chars() {
            v += if c == '\t' {
                tw - v % tw
            } else {
                self.cell_w(c)
            };
        }
        v
    }

    /// The longest line, in characters (cached per version, and kept up to date through edits).
    pub(crate) fn longest_line(&self) -> usize {
        let d = self.d();
        let (v, n) = self.longest.get();
        if v == d.version() {
            return n;
        }
        let n = (0..d.line_count())
            .map(|i| self.line_cells_in(&d.rope, i))
            .max()
            .unwrap_or(0);
        self.longest.set((d.version(), n));
        n
    }

    fn content_width(&self) -> i32 {
        if self.word_wrap {
            return 0;
        }
        (self.longest_line() as f64 * self.char_wf.get()) as i32 + self.char_w.get() * 2
    }

    pub(crate) fn geom(&self) -> Geom {
        let (w, h) = self.inner_size();
        let coarse = self.coarse.get();
        let (glyph_w, numbers_w, fold_w, ruler_w, mm_w) = self.side_widths();
        let gutter = glyph_w + numbers_w + fold_w;
        let lh = self.line_h.get().max(1);
        let content_h = self.row_count() as i32 * lh;
        let avail_w = |v: bool| w - gutter - ruler_w - mm_w - if v { self.bar_size() } else { 0 };
        let avail_h = |hb: bool| h - if hb { self.bar_size() } else { 0 };
        let mut vbar = content_h > avail_h(false);
        let mut hbar = self.content_width() > avail_w(vbar);
        if hbar && !vbar {
            vbar = content_h > avail_h(true);
        }
        if vbar && !hbar {
            hbar = self.content_width() > avail_w(true);
        }
        let right = (w - if vbar { self.bar_size() } else { 0 }).max(gutter);
        let bottom = (h - if hbar { self.bar_size() } else { 0 }).max(0);
        let ruler = (ruler_w > 0).then(|| Rect::new(right - ruler_w, 0, right, bottom));
        let mm_right = right - ruler_w;
        let minimap = (mm_w > 0).then(|| Rect::new(mm_right - mm_w, 0, mm_right, bottom));
        let text_right = (mm_right - mm_w).max(gutter);
        let text = Rect::new(gutter, 0, text_right, bottom);
        Geom {
            glyph: Rect::new(0, 0, glyph_w, bottom),
            numbers: Rect::new(glyph_w, 0, glyph_w + numbers_w, bottom),
            fold: Rect::new(glyph_w + numbers_w, 0, gutter, bottom),
            text,
            minimap,
            ruler,
            hbar,
            vbar,
            text_x: text.left + if coarse { 0 } else { 4 } + self.cell_phase.get() - self.left_px,
        }
    }

    pub(crate) fn visible_rows(&self) -> usize {
        (self.geom().text.height() / self.line_h.get().max(1)).max(1) as usize
    }

    pub(crate) fn max_top_row(&self) -> usize {
        self.row_count().saturating_sub(self.visible_rows())
    }

    pub(crate) fn native_scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        let g = self.geom();
        (
            g.hbar.then_some(ScrollBarInfo {
                range: self.content_width(),
                page: g.text.width(),
                position: self.left_px,
            }),
            g.vbar.then_some(ScrollBarInfo {
                range: self.row_count() as i32,
                page: self.visible_rows() as i32,
                position: self.top_row as i32,
            }),
        )
    }

    pub(crate) fn on_scroll(&mut self, args: ScrollArgs) {
        if args.horizontal {
            let cw = self.char_w.get();
            let page = self.geom().text.width();
            let max = (self.content_width() - page).max(0);
            self.left_px = match args.code {
                ScrollCode::LineUp => self.left_px - cw * 2,
                ScrollCode::LineDown => self.left_px + cw * 2,
                ScrollCode::PageUp => self.left_px - page,
                ScrollCode::PageDown => self.left_px + page,
                ScrollCode::Track(p) => p,
                ScrollCode::Top => 0,
                ScrollCode::Bottom => max,
            }
            .clamp(0, max);
            self.left_px = self.whole_cell_scroll(self.left_px);
            self.ctl.invalidate();
        } else {
            let page = self.visible_rows() as isize;
            match args.code {
                ScrollCode::LineUp => self.scroll_by_rows(-1),
                ScrollCode::LineDown => self.scroll_by_rows(1),
                ScrollCode::PageUp => self.scroll_by_rows(-page),
                ScrollCode::PageDown => self.scroll_by_rows(page),
                ScrollCode::Track(p) => {
                    self.top_row = (p.max(0) as usize).min(self.max_top_row());
                    self.ctl.invalidate();
                }
                ScrollCode::Top => self.scroll_by_rows(isize::MIN / 2),
                ScrollCode::Bottom => self.scroll_by_rows(isize::MAX / 2),
            }
        }
    }

    // ---- lines and x --------------------------------------------------------

    /// The inlay hints on `line` (when shown).
    fn hints_on_line<'a>(&self, d: &'a CodeDoc, line: usize) -> &'a [InlayHint] {
        if !self.show_inlay_hints {
            return &[];
        }
        d.hints_on_line(line)
    }

    /// Whether `line` has something between its characters: inlay hints
    /// or inline ghost text.
    pub(crate) fn has_inline_items(&self, line: usize) -> bool {
        let d = self.d();
        !self.hints_on_line(&d, line).is_empty() || d.inline_ghosts_at(line).next().is_some()
    }

    /// The pad before, box width and pad after of a hint.
    fn hint_metrics(&self, h: &InlayHint) -> (f64, f64, f64) {
        let cw = self.char_wf.get();
        let n = h.label.chars().count() as f64;
        if self.coarse.get() {
            let p = |b: bool| if b { cw } else { 0.0 };
            (p(h.padding_left), n * cw, p(h.padding_right))
        } else {
            let p = |b: bool| if b { (cw / 2.0).round() } else { 0.0 };
            (
                p(h.padding_left),
                (n * cw * 0.9).round() + 6.0,
                p(h.padding_right),
            )
        }
    }

    /// The inlay hints and the inline ghost texts of `line`, by column.
    fn inline_items(&self, line: usize) -> Vec<HintItem> {
        let cw = self.char_wf.get();
        let d = self.d();
        let mut items: Vec<HintItem> = self
            .hints_on_line(&d, line)
            .iter()
            .map(|h| {
                let (pl, w, pr) = self.hint_metrics(h);
                (h.pos.col, pl, w, pr, h.label.clone(), None)
            })
            .collect();
        for gt in d.inline_ghosts_at(line) {
            let w: f64 = gt.text.chars().map(|c| cw * self.cell_w(c) as f64).sum();
            items.push((
                gt.col.unwrap_or(usize::MAX),
                0.0,
                w,
                0.0,
                gt.text.clone(),
                Some((gt.color, gt.italic)),
            ));
        }
        items.sort_by_key(|i| i.0);
        items
    }

    /// Lays out `line` (its text given) horizontally.
    pub(crate) fn line_geom(&self, line: usize, text: &str) -> LineGeom {
        let hints = self.inline_items(line);
        layout_line(
            text,
            &hints,
            self.char_wf.get(),
            self.tab_width.max(1),
            // On the terminal an ASCII line is one cell a character: one test for the line, not one per character
            // of a megabyte line.
            self.one_cell_per_char() || (self.whole_cells.get() && text.is_ascii()),
        )
    }

    /// The x of position `p` relative to column 0.
    pub(crate) fn x_of(&self, p: TextPos) -> f64 {
        if self.word_wrap {
            let text = self.line_text(p.line);
            let g = self.line_geom(p.line, &text);
            let segs = self.wrap_segments(p.line);
            let (_, shift) = self.wrap_place(&segs, &g, p.col, self.wrap_indent(p.line));
            return g.caret_x[p.col.min(g.caret_x.len() - 1)] - shift;
        }
        let text = self.line_text(p.line);
        if !self.has_inline_items(p.line) && self.plain_text(&text) {
            return p.col.min(text.chars().count()) as f64 * self.char_wf.get();
        }
        let g = self.line_geom(p.line, &text);
        g.caret_x[p.col.min(g.caret_x.len() - 1)]
    }

    /// Scrolls horizontally so that `p` is visible.
    pub(crate) fn reveal_x(&mut self, p: TextPos) {
        if self.word_wrap {
            self.left_px = 0;
            return;
        }
        let g = self.geom();
        let cw = self.char_w.get();
        let x = self.x_of(p).round() as i32;
        let w = g.text.width() - 8;
        if x < self.left_px {
            self.left_px = (x - 4 * cw).max(0);
        } else if x > self.left_px + w - cw {
            self.left_px = x - w + 4 * cw;
        }
        self.left_px = self.whole_cell_scroll(self.left_px.max(0));
    }

    /// A horizontal scroll offset the text can be shown at: whole cells on a grid of whole cells (rounded down, so
    /// the text stays on the cell edges), any pixel otherwise.
    fn whole_cell_scroll(&self, px: i32) -> i32 {
        if self.whole_cells.get() {
            px - px.rem_euclid(self.char_w.get())
        } else {
            px
        }
    }

    /// `col_at_x` for column selections (word wrap: the first row).
    pub(crate) fn col_at_x_pub(&self, line: usize, x: f64) -> usize {
        if self.word_wrap {
            return self.wrapped_col_at_x(line, 0, x);
        }
        self.col_at_x(line, x)
    }

    /// The column of `line` nearest to x (relative to column 0).
    fn col_at_x(&self, line: usize, x: f64) -> usize {
        let text = self.line_text(line);
        if self.plain_text(&text) && !self.has_inline_items(line) {
            let n = text.chars().count();
            let col = (x / self.char_wf.get().max(0.001) - 0.5).ceil();
            return (col.max(0.0) as usize).min(n);
        }
        let g = self.line_geom(line, &text);
        let mut best = 0;
        let mut bd = f64::MAX;
        for (i, cx) in g.caret_x.iter().enumerate() {
            let d = (cx - x).abs();
            if d < bd {
                bd = d;
                best = i;
            }
        }
        crate::graphemes::snap_boundary(&text, best)
    }

    /// The text position nearest to the client point `p`.
    pub fn point_to_pos(&self, p: Point) -> TextPos {
        let g = self.geom();
        let lh = self.line_h.get().max(1);
        let row = if p.y < 0 {
            self.top_row.saturating_sub(1 + (-p.y / lh) as usize)
        } else {
            self.top_row + (p.y / lh) as usize
        };
        let row = row.min(self.row_count() - 1);
        if self.word_wrap {
            let (line, seg) = self.row_line_seg(row);
            return TextPos::new(
                line,
                self.wrapped_col_at_x(line, seg, (p.x - g.text_x) as f64),
            );
        }
        let line = self.row_to_line(row);
        let x = (p.x - g.text_x) as f64;
        TextPos::new(line, self.col_at_x(line, x))
    }

    /// The column nearest to `x` (relative to the row start) on wrapped
    /// row `seg` of `line`.
    pub(crate) fn wrapped_col_at_x(&self, line: usize, seg: usize, x: f64) -> usize {
        let text = self.line_text(line);
        let g = self.line_geom(line, &text);
        let segs = self.wrap_segments(line);
        let seg = seg.min(segs.len() - 1);
        let a = segs[seg];
        let len = g.caret_x.len() - 1;
        // The last column of a row is before the first character of the next.
        let b = if seg + 1 < segs.len() {
            segs[seg + 1].saturating_sub(1).max(a)
        } else {
            len
        };
        let indent = if seg > 0 { self.wrap_indent(line) } else { 0.0 };
        let x = x + g.caret_x[a.min(len)] - indent;
        let best = (a..=b.min(len))
            .min_by(|i, j| {
                (g.caret_x[*i] - x)
                    .abs()
                    .total_cmp(&(g.caret_x[*j] - x).abs())
            })
            .unwrap_or(a);
        crate::graphemes::snap_boundary(&text, best).max(a)
    }

    /// The character under `p` (not past the end of its line).
    pub(crate) fn char_pos_at(&self, p: Point) -> Option<TextPos> {
        let g = self.geom();
        if !g.text.contains(p) {
            return None;
        }
        let lh = self.line_h.get().max(1);
        let row = self.top_row + (p.y / lh) as usize;
        if row >= self.row_count() {
            return None;
        }
        let (line, seg) = if self.word_wrap {
            self.row_line_seg(row)
        } else {
            (self.row_to_line(row), 0)
        };
        let text = self.line_text(line);
        if seg == 0 && self.plain_text(&text) && !self.has_inline_items(line) {
            let x = (p.x - g.text_x) as f64;
            let col = (x / self.char_wf.get().max(0.001)).floor();
            return (x >= 0.0 && (col as usize) < text.chars().count())
                .then(|| TextPos::new(line, col as usize));
        }
        let lg = self.line_geom(line, &text);
        let shift = if seg > 0 {
            lg.caret_x[self.wrap_segments(line)[seg].min(lg.caret_x.len() - 1)]
                - self.wrap_indent(line)
        } else {
            0.0
        };
        let x = (p.x - g.text_x) as f64 + shift;
        let cw = self.char_wf.get();
        let next = |i: usize| lg.char_x.get(i + 1).copied().unwrap_or(lg.end_x);
        lg.char_x
            .iter()
            .zip(text.chars())
            .enumerate()
            .position(|(i, (cx, c))| {
                x >= *cx
                    && x < *cx
                        + if c == '\t' {
                            next(i) - *cx
                        } else {
                            cw * self.cell_w(c) as f64
                        }
            })
            .map(|i| TextPos::new(line, i))
    }

    /// The client point of the top-left of position `p` (`None` when
    /// scrolled out of view).
    pub fn pos_to_point(&self, p: TextPos) -> Option<Point> {
        let p = self.clamp(p);
        if self.is_line_hidden(p.line) {
            return None;
        }
        let row = self.line_to_row(p.line) + self.wrap_seg_of(p);
        if row < self.top_row || row > self.top_row + self.visible_rows() {
            return None;
        }
        let g = self.geom();
        Some(Point::new(
            g.text_x + self.x_of(p).round() as i32,
            (row - self.top_row) as i32 * self.line_h.get(),
        ))
    }

    // ---- highlighting -----------------------------------------------------------

    /// Per-character token kinds of lines `first..=last`, semantic tokens
    /// applied; plus the underlined (mutable) spans per line.
    pub(crate) fn line_kinds(
        &self,
        first: usize,
        last: usize,
    ) -> (Vec<Vec<TokenKind>>, Vec<Underlines>) {
        self.d().line_kinds(first, last)
    }

    /// The tokens of line `line` (for tests and tools).
    pub fn line_tokens(&self, line: usize) -> Vec<Token> {
        let (k, _) = self.line_kinds(line, line);
        k.first().map(|k| kinds_to_tokens(k)).unwrap_or_default()
    }

    /// The lines shown, top to bottom (folded lines skipped).
    pub(crate) fn shown_lines(&self, extra: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let n = self.line_count();
        let mut line = self.row_to_line(self.top_row);
        for _ in 0..self.visible_rows() + extra {
            if line >= n {
                break;
            }
            out.push(line);
            match self.next_visible(line, false) {
                Some(l) => line = l,
                None => break,
            }
        }
        out
    }

    /// The y of each of `lines` (shown, ascending) relative to the top
    /// row: virtual lines take rows above their line.
    pub(crate) fn line_ys(&self, lines: &[usize], lh: i32) -> Vec<i32> {
        if self.d().vrows.is_empty() && !self.word_wrap {
            return (0..lines.len() as i32).map(|r| r * lh).collect();
        }
        lines
            .iter()
            .map(|&l| (self.line_to_row(l) as i64 - self.top_row as i64) as i32 * lh)
            .collect()
    }

    /// Kinds for `lines` (ascending), computed per contiguous run; the last two answers (view and
    /// minimap) are kept for the same text, so a caret blink does not run the queries again.
    fn kinds_for(&self, lines: &[usize]) -> Rc<Vec<(Vec<TokenKind>, Underlines)>> {
        let key = {
            let d = self.d();
            (
                d.version(),
                d.semantic_rev,
                d.syntax.as_ref().map_or(0, |s| s.rev()),
            )
        };
        if let Some(hit) = self
            .kinds_cache
            .borrow()
            .iter()
            .find(|k| k.key == key && k.lines == lines)
        {
            return hit.kinds.clone();
        }
        let kinds = Rc::new(self.compute_kinds(lines));
        let mut cache = self.kinds_cache.borrow_mut();
        if cache.len() >= 2 {
            cache.remove(0);
        }
        cache.push(KindsCache {
            key,
            lines: lines.to_vec(),
            kinds: kinds.clone(),
        });
        kinds
    }

    fn compute_kinds(&self, lines: &[usize]) -> Vec<(Vec<TokenKind>, Underlines)> {
        let d = self.d();
        let mut out = Vec::with_capacity(lines.len());
        let mut i = 0;
        while i < lines.len() {
            let mut j = i;
            while j + 1 < lines.len() && lines[j + 1] == lines[j] + 1 {
                j += 1;
            }
            let (k, u) = d.line_kinds(lines[i], lines[j]);
            out.extend(k.into_iter().zip(u));
            i = j + 1;
        }
        out
    }

    fn indent_of(text: &str, tab_width: usize) -> Option<usize> {
        let blanks = text.chars().take_while(|c| is_blank(*c)).count();
        (blanks < text.chars().count()).then(|| leading_cols(text, tab_width))
    }

    /// The indent of a line of `rope` for guides (a blank line takes the
    /// smaller indent of its neighbors).
    fn guide_indent(&self, rope: &Rope, line: usize) -> usize {
        if let Some(n) = self.rope_indent(rope, line) {
            return n;
        }
        let up = (0..line)
            .rev()
            .take(200)
            .find_map(|l| self.rope_indent(rope, l))
            .unwrap_or(0);
        let down = (line + 1..rope.len_lines())
            .take(200)
            .find_map(|l| self.rope_indent(rope, l))
            .unwrap_or(0);
        up.min(down)
    }

    /// [`Self::indent_of`] read off the rope: no string per line (the
    /// active guide asks this of up to thousands of lines per paint).
    fn rope_indent(&self, rope: &Rope, line: usize) -> Option<usize> {
        if line >= rope.len_lines() {
            return None;
        }
        let tw = self.tab_width.max(1);
        let mut v = 0;
        for c in rope.line(line).chars() {
            if !is_blank(c) {
                return (c != '\n').then_some(v);
            }
            v += cells_at(c, v, tw, 1);
        }
        None
    }

    // ---- painting ---------------------------------------------------------------

    pub(crate) fn paint_editor(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.measure(c, &info.font);
        let (ix, iy) = self.frame_inset.get();
        if (ix, iy) == (0, 0) {
            return self.paint_editor_inside(c, info);
        }
        // A grid of cells: the editor's surface, a frame (the skin colors it) and the editor inside it.
        let whole = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(whole, self.paint_theme().background);
        c.frame_rect(whole, Color::System(SystemColor::BtnShadow));
        let old = c.set_origin(c.origin().offset(ix, iy));
        let (iw, ih) = self.inner_size();
        let clip = c.set_clip(Some(Rect::new(0, 0, iw, ih)));
        self.paint_editor_inside(c, info);
        c.set_clip(clip);
        c.set_origin(old);
    }

    fn paint_editor_inside(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        if self.paint_font.borrow().as_ref() != Some(&info.font) {
            *self.paint_font.borrow_mut() = Some(info.font.clone());
        }
        // Ctrl+wheel zoom: everything is drawn (and measured) larger.
        let zoomed;
        let info = if self.zoom != 0 {
            zoomed = PaintInfo {
                font: self.zoomed_font(&info.font),
                ..info.clone()
            };
            &zoomed
        } else {
            info
        };
        self.measure(c, &info.font);
        self.snap_text_to_cells(c);
        c.set_ligatures(self.ligatures);
        let t = self.paint_theme();
        let (w, h) = self.inner_size();
        let g = self.geom();
        let (cw, cwf, lh) = (self.char_w.get(), self.char_wf.get(), self.line_h.get());
        let coarse = self.coarse.get();
        let pending = self.completion_pending_tint_at(std::time::Instant::now());
        c.fill_rect(Rect::new(0, 0, w, h), t.background);
        let lines = self.shown_lines(1);
        if lines.is_empty() {
            return;
        }
        // The document, read through the whole paint.
        let doc = self.d();
        let kinds = self.kinds_for(&lines);
        let texts: Vec<String> = lines.iter().map(|l| doc.line_text(*l)).collect();
        let geoms: Vec<LineGeom> = lines
            .iter()
            .zip(&texts)
            .map(|(l, s)| self.line_geom(*l, s))
            .collect();
        // The y of each line's first row (virtual lines take rows above
        // theirs, wrapped lines rows below).
        let ys = self.line_ys(&lines, lh);
        let segs: Vec<Vec<usize>> = lines
            .iter()
            .map(|l| {
                if self.word_wrap {
                    self.wrap_segments(*l)
                } else {
                    vec![0]
                }
            })
            .collect();
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut italic = info.font.clone();
        italic.style.include(FontStyle::Italic);
        let small = small_font(&info.font, false);
        let text_dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        let my_sels = doc.view_sels(self.view);
        let my_primary = doc.view_primary(self.view);
        let primary = my_sels[my_primary];
        let caret = primary.caret;
        let sel_ranges: Vec<TextRange> = my_sels
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.range())
            .collect();

        // Occurrences of the selected text.
        let occ_text =
            if !primary.is_empty() && primary.range().is_single_line() && my_sels.len() == 1 {
                let s = self.selected_text();
                (!s.trim().is_empty() && s.chars().count() <= 200).then_some(s)
            } else {
                None
            };
        // Bracket pair at the caret.
        let brackets: Vec<TextPos> = {
            let mut v = Vec::new();
            if let Some(o) = self.bracket_partner(caret) {
                v = vec![caret, o];
            } else if caret.col > 0 {
                let b = TextPos::new(caret.line, caret.col - 1);
                if let Some(o) = self.bracket_partner(b) {
                    v = vec![b, o];
                }
            }
            v
        };
        // Brackets colored by nesting level: (line, col, level).
        let pair_colors: Vec<(usize, usize, usize)> = if self.bracket_pair_colors && !coarse {
            self.bracket_levels(lines[0], *lines.last().unwrap())
        } else {
            Vec::new()
        };
        // The active indent guide: the level left of the caret's block.
        let active_guide = if self.show_indent_guides && !coarse {
            let tw = self.tab_width.max(1);
            let lvl = self.guide_indent(&doc.rope, caret.line) / tw;
            if lvl > 0 {
                let need = lvl * tw;
                let mut a = caret.line;
                while a > 0 && a + 2000 > caret.line && self.guide_indent(&doc.rope, a - 1) >= need
                {
                    a -= 1;
                }
                let mut b = caret.line;
                while b + 1 < doc.line_count()
                    && b < caret.line + 2000
                    && self.guide_indent(&doc.rope, b + 1) >= need
                {
                    b += 1;
                }
                Some((lvl - 1, a, b))
            } else {
                None
            }
        } else {
            None
        };

        let old_clip = c.set_clip(Some(g.text));
        // One row of a line: its segment `seg` (word wrap) at `y`, the
        // line's x shifted left by `shift` pixels.
        let paint_row = |c: &mut dyn Canvas, r: usize, y: i32, seg: usize, shift: f64| {
            let line = lines[r];
            let text = &texts[r];
            let tx = g.text_x as f64 - shift;
            let xr = |x: f64| (tx + x).round() as i32;
            // Decorations: the line's background and its virtual lines.
            if let Some(bg) = doc.line_background(line) {
                c.fill_rect(Rect::new(g.text.left, y, g.text.right, y + lh), bg);
            }
            if seg == 0 && !doc.vrows.is_empty() {
                let vls = doc.virtual_lines_above(line);
                let n = vls.len() as i32;
                let x = xr(self.indent_x(line));
                for (i, (_, vl)) in vls.iter().enumerate() {
                    let vy = y - (n - i as i32) * lh;
                    let sh = c.text_height(&small);
                    let dy = if coarse { 0 } else { (lh - sh) / 2 };
                    c.text_out(
                        Point::new(x, vy + dy),
                        &vl.text,
                        if coarse { &info.font } else { &small },
                        vl.color.unwrap_or(t.inlay_foreground),
                    );
                }
            }
            let lg = &geoms[r];
            let len = lg.char_x.len();
            let cx = |col: usize| xr(lg.caret_x[col.min(len)]);
            let range_x = |a: usize, b: usize| -> (i32, i32) {
                let x0 = if a < len {
                    xr(lg.char_x[a])
                } else {
                    xr(lg.caret_x[len])
                };
                (x0, cx(b).max(x0 + 2))
            };
            if let Some((tinted, step)) = pending
                && tinted == line
            {
                c.fill_rect(
                    Rect::new(g.text.left, y, g.text.right, y + lh),
                    pending_tint::tint_color(t, t.background, step),
                );
            }
            // The caret's line.
            if self.highlight_current_line && coarse && line == caret.line && primary.is_empty() {
                // On a grid of cells the caret's line is a band.
                let band = match pending {
                    Some((tinted, step)) if tinted == line => {
                        pending_tint::tint_color(t, t.current_line_band(), step)
                    }
                    _ => t.current_line_band(),
                };
                c.fill_rect(Rect::new(g.text.left, y, g.text.right, y + lh), band);
            }
            if self.highlight_current_line && !coarse && line == caret.line && primary.is_empty() {
                c.frame_rect(
                    Rect::new(g.text.left, y, g.text.right, y + lh),
                    t.current_line,
                );
                c.frame_rect(
                    Rect::new(g.text.left + 1, y + 1, g.text.right - 1, y + lh - 1),
                    t.current_line,
                );
            }
            // Find matches.
            if let Some(s) = &doc.search {
                let lo = s.matches.partition_point(|m| m.end.line < line);
                for (i, m) in s.matches.iter().enumerate().skip(lo) {
                    if m.start.line > line {
                        break;
                    }
                    let a = if m.start.line == line { m.start.col } else { 0 };
                    let b = if m.end.line == line {
                        m.end.col
                    } else {
                        len + 1
                    };
                    let (x0, x1) = range_x(a, b.min(len));
                    let x1 = if b > len { x1 + cw / 2 } else { x1 };
                    let col = if s.current == Some(i) {
                        t.find_match_current
                    } else {
                        t.find_match
                    };
                    c.fill_rect(Rect::new(x0, y, x1, y + lh), col);
                }
            }
            // Document highlights and selection occurrences.
            for (rg, k) in &doc.highlights {
                if rg.start.line <= line && rg.end.line >= line {
                    let a = if rg.start.line == line {
                        rg.start.col
                    } else {
                        0
                    };
                    let b = if rg.end.line == line { rg.end.col } else { len };
                    let (x0, x1) = range_x(a, b);
                    let col = if *k == HighlightKind::Write {
                        t.word_highlight_strong
                    } else {
                        t.word_highlight
                    };
                    c.fill_rect(Rect::new(x0, y, x1, y + lh), col);
                }
            }
            if let Some(o) = &occ_text {
                let n = o.chars().count();
                let mut start = 0;
                while let Some(bi) = text[start..].find(o.as_str()) {
                    let b = start + bi;
                    let col = text[..b].chars().count();
                    let rg = TextRange::on_line(line, col, col + n);
                    if rg != primary.range() {
                        let (x0, x1) = range_x(col, col + n);
                        c.fill_rect(Rect::new(x0, y, x1, y + lh), t.selection_highlight);
                    }
                    start = b + o.len().max(1);
                    if start >= text.len() {
                        break;
                    }
                }
            }
            for b in &brackets {
                if b.line == line && b.col < len {
                    let (x0, x1) = range_x(b.col, b.col + 1);
                    // A grid of cells has no thin frame, and the dark pair color is a tint of the background:
                    // a plain highlight there.
                    let fill = if coarse {
                        t.word_highlight
                    } else {
                        t.bracket_match
                    };
                    c.fill_rect(Rect::new(x0, y, x1, y + lh), fill);
                    if !coarse {
                        c.frame_rect(Rect::new(x0, y, x1, y + lh), t.bracket_match_border);
                    }
                }
            }
            // Selections (past the end of a line: the line break).
            for rg in &sel_ranges {
                if rg.start.line <= line && rg.end.line >= line {
                    let a = if rg.start.line == line {
                        rg.start.col
                    } else {
                        0
                    };
                    let (b, eol) = if rg.end.line == line {
                        (rg.end.col, false)
                    } else {
                        (len, true)
                    };
                    let x0 = if a == 0 { xr(0.0) } else { range_x(a, b).0 };
                    let mut x1 = if b >= len {
                        xr(lg.end_x.max(lg.caret_x[len]))
                    } else {
                        cx(b)
                    };
                    if eol {
                        x1 += (cwf / 2.0).round().max(1.0) as i32;
                    }
                    let col = if info.focused {
                        t.selection
                    } else {
                        t.selection_inactive
                    };
                    if x1 > x0 {
                        c.fill_rect(Rect::new(x0, y, x1, y + lh), col);
                    }
                }
            }
            // Indent guides.
            if self.show_indent_guides && !coarse && seg == 0 {
                let tw = self.tab_width.max(1);
                let ind = self.guide_indent(&doc.rope, line);
                let levels = ind / tw;
                for k in 0..levels {
                    let col = k * tw;
                    if Self::indent_of(text, self.tab_width).is_some_and(|n| n <= col) {
                        continue;
                    }
                    let x = xr(col as f64 * cwf);
                    let active =
                        active_guide.is_some_and(|(lvl, a, b)| lvl == k && line >= a && line <= b);
                    c.line(
                        Point::new(x, y),
                        Point::new(x, y + lh),
                        if active {
                            t.indent_guide_active
                        } else {
                            t.indent_guide
                        },
                        PenStyle::Solid,
                    );
                }
            }
            // Rulers: where the line should end.
            if !self.rulers.is_empty() && !coarse && seg == 0 {
                for &col in &self.rulers {
                    let x = xr(col as f64 * cwf);
                    if x > g.text.left && x < g.text.right {
                        c.line(
                            Point::new(x, y),
                            Point::new(x, y + lh),
                            t.indent_guide,
                            PenStyle::Solid,
                        );
                    }
                }
            }
            // The text.
            let (kl, under) = &kinds[r];
            let chars: Vec<char> = text.chars().collect();
            let ascii = text.is_ascii();
            let lo = pair_colors.partition_point(|p| p.0 < line);
            let hi = pair_colors.partition_point(|p| p.0 <= line);
            let pairs = &pair_colors[lo..hi];
            let pair_at = |i: usize| {
                pairs
                    .binary_search_by_key(&i, |p| p.1)
                    .ok()
                    .map(|k| pairs[k].2)
            };
            // Only the columns in view (and of this row, with word wrap) are drawn: a one-line
            // megabyte file is not passed whole to `text_out` (EDITOR-02).
            let row_lo = segs[r].get(seg).copied().unwrap_or(0);
            let row_hi = segs[r].get(seg + 1).copied().unwrap_or(len);
            let first_col = lg
                .char_x
                .partition_point(|x| xr(*x) + cw * 2 < g.text.left)
                .max(row_lo);
            let last_col = lg
                .char_x
                .partition_point(|x| xr(*x) <= g.text.right)
                .min(row_hi);
            for tok in kinds_to_tokens(kl) {
                if tok.start >= chars.len() || tok.start >= last_col {
                    break;
                }
                let end = tok.end.min(chars.len());
                if end <= first_col {
                    continue;
                }
                let (tok_from, tok_to) = (tok.start.max(first_col), end.min(last_col));
                let linked = self.link.is_some_and(|l| {
                    l.start.line == line && tok.start < l.end.col && end > l.start.col
                });
                let style = t.token_style(tok.kind);
                let font = if style.bold && !coarse {
                    &bold
                } else if style.italic && !coarse {
                    &italic
                } else {
                    &info.font
                };
                let color = if linked {
                    t.link
                } else if info.enabled {
                    style.color
                } else {
                    Color::GRAY_TEXT
                };
                // Draw in pieces where the x grid is irregular (hints, wide
                // characters) so every character sits at its column; a
                // colored bracket is a piece of its own.
                let mut i = tok_from;
                while i < tok_to {
                    if let Some(level) = pair_at(i) {
                        let col = if linked || !info.enabled {
                            color
                        } else {
                            t.bracket_pairs[level % t.bracket_pairs.len()]
                        };
                        c.text_out(
                            Point::new(xr(lg.char_x[i]), y + text_dy),
                            chars[i].encode_utf8(&mut [0u8; 4]),
                            font,
                            col,
                        );
                        i += 1;
                        continue;
                    }
                    let mut j = i + 1;
                    // A zero-width character (combining mark, ZWJ, variation selector) stays in the
                    // piece of its base, so the font can shape the cluster (EDITOR-12).
                    let continues = |j: usize| {
                        let step = lg.char_x[j] - lg.char_x[j - 1];
                        ((step - cwf).abs() < 0.01 && (ascii || self.cell_w(chars[j - 1]) == 1))
                            || (!ascii
                                && chars[j - 1] != '\t'
                                && (step - self.cell_w(chars[j - 1]) as f64 * cwf).abs() < 0.01
                                && (self.cell_w(chars[j]) == 0 || self.cell_w(chars[j - 1]) == 0))
                    };
                    while j < tok_to && continues(j) && pair_at(j).is_none() {
                        j += 1;
                    }
                    let piece: String = chars[i..j].iter().map(|ch| draw_char(*ch)).collect();
                    if !piece.trim().is_empty() {
                        c.text_out(
                            Point::new(xr(lg.char_x[i]), y + text_dy),
                            &piece,
                            font,
                            color,
                        );
                    }
                    i = j;
                }
            }
            // Tag chips (TODO, FIXME...) inside comments: the word again, bold, on a tinted chip.
            if !self.tag_chips.chips.is_empty() && !coarse {
                let (m_lo, m_hi) = (first_col.saturating_sub(64), (last_col + 64).min(len));
                let found = if m_lo < m_hi && m_hi <= kl.len() {
                    self.tag_chips.find(&chars[m_lo..m_hi], &kl[m_lo..m_hi])
                } else {
                    Vec::new()
                };
                for (a, b, k) in found.into_iter().map(|(a, b, k)| (a + m_lo, b + m_lo, k)) {
                    if b > lg.char_x.len() {
                        continue;
                    }
                    let (x0, x1) = range_x(a, b);
                    let chip = &self.tag_chips.chips[k];
                    let bg = crate::graphics::blend_colors(t.background, chip.color, 0.26);
                    let fg = crate::styles::design::ensure_contrast(chip.color, bg, 4.5);
                    c.fill_rect(Rect::new(x0 - 1, y + 1, x1 + 1, y + lh - 1), bg);
                    let word: String = chars[a..b].iter().collect();
                    c.text_out(Point::new(xr(lg.char_x[a]), y + text_dy), &word, &bold, fg);
                }
            }
            // Whitespace: a dot per space.
            if self.show_whitespace && !coarse {
                let d = (cwf / 6.0).round().clamp(1.0, 2.0) as i32;
                // "Boundary": only the indentation and the trailing blanks.
                let (first_word, last_word) = if self.whitespace_boundary {
                    (
                        chars
                            .iter()
                            .position(|ch| !ch.is_whitespace())
                            .unwrap_or(chars.len()),
                        chars
                            .iter()
                            .rposition(|ch| !ch.is_whitespace())
                            .map_or(0, |p| p + 1),
                    )
                } else {
                    (usize::MAX, 0)
                };
                for (i, ch) in chars.iter().enumerate().take(last_col).skip(first_col) {
                    if self.whitespace_boundary && i >= first_word && i < last_word {
                        continue;
                    }
                    if *ch == ' ' {
                        let x = xr(lg.char_x[i] + cwf / 2.0);
                        let yy = y + lh / 2;
                        c.fill_rect(
                            Rect::new(x - d / 2, yy - d / 2, x - d / 2 + d, yy - d / 2 + d),
                            t.whitespace,
                        );
                    } else if *ch == '\t' {
                        // An arrow across the tab.
                        let end = lg.char_x.get(i + 1).copied().unwrap_or(lg.end_x);
                        let (x0, x1, yy) = (
                            xr(lg.char_x[i] + cwf * 0.25),
                            xr(end - cwf * 0.25),
                            y + lh / 2,
                        );
                        if x1 > x0 {
                            c.line(
                                Point::new(x0, yy),
                                Point::new(x1, yy),
                                t.whitespace,
                                PenStyle::Solid,
                            );
                            c.line(
                                Point::new(x1, yy),
                                Point::new(x1 - d * 2, yy - d * 2),
                                t.whitespace,
                                PenStyle::Solid,
                            );
                            c.line(
                                Point::new(x1, yy),
                                Point::new(x1 - d * 2, yy + d * 2),
                                t.whitespace,
                                PenStyle::Solid,
                            );
                        }
                    }
                }
            }
            // Inlay hints.
            for hb in &lg.hints {
                let x0 = xr(hb.x + hb.pad_l);
                if let Some((color, it)) = hb.ghost {
                    let font = if it && !coarse { &italic } else { &info.font };
                    c.text_out(
                        Point::new(x0, y + text_dy),
                        &hb.label,
                        font,
                        color.unwrap_or(t.inlay_foreground),
                    );
                } else if coarse {
                    c.text_out(Point::new(x0, y), &hb.label, &info.font, t.inlay_foreground);
                } else {
                    c.fill_rect(
                        Rect::new(x0, y + 1, x0 + hb.w.round() as i32, y + lh - 1),
                        t.inlay_background,
                    );
                    let sh = c.text_height(&small);
                    c.text_out(
                        Point::new(x0 + 3, y + (lh - sh) / 2),
                        &hb.label,
                        &small,
                        t.inlay_foreground,
                    );
                }
            }
            if !coarse {
                // Mutable bindings underlined.
                for (a, b) in under {
                    let (x0, x1) = range_x(*a, *b);
                    c.line(
                        Point::new(x0, y + lh - 2),
                        Point::new(x1, y + lh - 2),
                        t.token_style(kl.get(*a).copied().unwrap_or(TokenKind::Variable))
                            .color,
                        PenStyle::Solid,
                    );
                }
                // The Ctrl+hover link.
                if let Some(l) = self.link.filter(|l| l.start.line == line) {
                    let (x0, x1) = range_x(l.start.col, l.end.col);
                    c.line(
                        Point::new(x0, y + lh - 2),
                        Point::new(x1, y + lh - 2),
                        t.link,
                        PenStyle::Solid,
                    );
                }
            }
            // Diagnostics (on a character grid the canvas turns the zigzag into colored curly underlines).
            self.paint_range_marks(c, line, y, lh, len, &range_x, lg, tx);
            self.paint_squiggles(c, line, y, lh, len, &range_x, lg, tx);
            // A folded range: the marker after the line.
            let folded = doc.is_folded(line);
            if folded {
                let x0 = xr(lg.end_x) + if coarse { cw } else { cw / 2 };
                if coarse {
                    c.text_out(Point::new(x0, y), "...", &info.font, t.fold_marker);
                } else {
                    c.fill_rect(
                        Rect::new(x0, y + 2, x0 + cw * 2, y + lh - 2),
                        t.folded_background,
                    );
                    c.text_out(
                        Point::new(
                            x0 + (cw - c.text_width("\u{22EF}", &info.font) / 2).max(0) / 2,
                            y + text_dy,
                        ),
                        "\u{22EF}",
                        &info.font,
                        t.fold_marker,
                    );
                }
            }
            // Ghost text after the end of the line (after the fold marker).
            let mut tail_x = xr(lg.end_x) + cw * if folded { 5 } else { 2 };
            if !doc.decorations.is_empty() {
                for gt in doc.ghost_texts_at(line).filter(|g| g.col.is_none()) {
                    let font = if gt.italic && !coarse {
                        &italic
                    } else {
                        &info.font
                    };
                    c.text_out(
                        Point::new(tail_x, y + text_dy),
                        &gt.text,
                        font,
                        gt.color.unwrap_or(t.inlay_foreground),
                    );
                    tail_x += c.text_width(&gt.text, font) + cw * 2;
                }
            }
            // Error lens: the worst diagnostic's message, dimmed, after the line.
            if self.error_lens && !self.word_wrap && !doc.diagnostics.is_empty() {
                let lo = doc
                    .diagnostics
                    .partition_point(|d| d.range.start.line < line);
                let worst = doc.diagnostics[lo..]
                    .iter()
                    .take_while(|d| d.range.start.line == line)
                    .filter(|d| d.severity != DiagnosticSeverity::Hint)
                    .min_by_key(|d| d.severity as u8);
                if let Some(d) = worst {
                    let room = ((g.text.right - tail_x) / cw.max(1)) as usize;
                    let msg: String = d
                        .message
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(room.saturating_sub(2))
                        .collect();
                    if room > 6 && !msg.is_empty() {
                        let sev = t.severity_color(d.severity);
                        let w = c.text_width(&msg, &italic);
                        c.fill_rect(
                            Rect::new(
                                tail_x - cw / 2,
                                y,
                                (tail_x + w + cw / 2).min(g.text.right),
                                y + lh,
                            ),
                            crate::graphics::blend_colors(t.background, sev, 0.12),
                        );
                        c.text_out(
                            Point::new(tail_x, y + text_dy),
                            &msg,
                            &italic,
                            crate::graphics::blend_colors(t.background, sev, 0.75),
                        );
                    }
                }
            }
        };
        for r in 0..lines.len() {
            let segs = &segs[r];
            if segs.len() <= 1 {
                paint_row(c, r, ys[r], 0, 0.0);
                continue;
            }
            // Word wrap: each segment on its own row, clipped to its part.
            let lg = &geoms[r];
            let len = lg.char_x.len();
            let indent = self.wrap_indent(lines[r]);
            for (s, &start) in segs.iter().enumerate() {
                let y = ys[r] + s as i32 * lh;
                if y >= g.text.bottom {
                    break;
                }
                if y + lh <= 0 {
                    continue;
                }
                let shift = lg.caret_x[start.min(len)] - if s > 0 { indent } else { 0.0 };
                let last = s + 1 == segs.len();
                let right = if last {
                    g.text.right
                } else {
                    (g.text_x as f64 + lg.caret_x[segs[s + 1].min(len)] - shift).round() as i32 + 1
                };
                c.set_clip(Some(Rect::new(
                    g.text.left,
                    y.max(g.text.top),
                    right.min(g.text.right),
                    (y + lh).min(g.text.bottom),
                )));
                paint_row(c, r, y, s, shift);
            }
            c.set_clip(Some(g.text));
        }
        // Carets.
        let blink = self.blink_on || coarse;
        if info.focused && blink {
            for (i, s) in my_sels.iter().enumerate() {
                let p = s.caret;
                let Some(r) = lines.iter().position(|l| *l == p.line) else {
                    continue;
                };
                if coarse && i != my_primary {
                    continue;
                }
                let lg = &geoms[r];
                let (seg, shift) = self.wrap_place(&segs[r], lg, p.col, self.wrap_indent(p.line));
                let x = (g.text_x as f64 + lg.caret_x[p.col.min(lg.caret_x.len() - 1)] - shift)
                    .round() as i32;
                let y = ys[r] + seg as i32 * lh;
                let col = if i == my_primary {
                    t.caret
                } else {
                    t.secondary_caret
                };
                if coarse {
                    // (A grid of cells shows its caret as the terminal's cursor: a short line is reported, not drawn.)
                    c.line(
                        Point::new(x, y),
                        Point::new(x, y + lh - 1),
                        col,
                        PenStyle::Solid,
                    );
                } else if self.extras.overwrite {
                    c.frame_rect(Rect::new(x, y, x + self.char_w.get().max(3), y + lh), col);
                } else {
                    c.fill_rect(Rect::new(x, y, x + 2, y + lh), col);
                }
            }
        }
        // Where dragged text would land.
        if let Some(Drag::MoveText {
            moved: true, to, ..
        }) = self.drag
            && let Some(pt) = self.pos_to_point(to)
        {
            c.fill_rect(Rect::new(pt.x, pt.y, pt.x + 2, pt.y + lh), t.caret);
        }
        c.set_clip(old_clip);

        self.paint_gutter(c, info, &g, &lines);
        if self.sticky_scroll && !coarse {
            self.paint_sticky(c, info, &g);
        }
        if let Some(mm) = g.minimap {
            self.paint_minimap(c, mm);
        }
        if let Some(ru) = g.ruler {
            self.paint_ruler(c, ru);
        }
        // Character widgetsets have no native scroll bars: draw them (inside a frame the thumb is on the frame).
        if coarse && self.frame_inset.get() == (0, 0) {
            if g.vbar {
                let track = Rect::new(g.text.right, 0, w, g.text.bottom);
                c.fill_rect(track, Color::BTN_FACE);
                let total = self.row_count().max(1) as i32;
                let th = (track.height() * self.visible_rows() as i32 / total).max(1);
                let ty = track.height() * self.top_row as i32 / total;
                c.fill_rect(
                    Rect::new(track.left, ty, track.right, ty + th),
                    Color::System(SystemColor::BtnShadow),
                );
            }
            if g.hbar {
                c.fill_rect(
                    Rect::new(g.text.left, g.text.bottom, g.text.right, h),
                    Color::BTN_FACE,
                );
            }
        }
        self.paint_popups(c, info, &g);
    }

    /// The segment of a wrapped line that column `col` is on, and the x
    /// (relative to column 0) where that segment starts.
    pub(crate) fn wrap_place(
        &self,
        segs: &[usize],
        lg: &LineGeom,
        col: usize,
        indent: f64,
    ) -> (usize, f64) {
        if segs.len() <= 1 {
            return (0, 0.0);
        }
        let s = segs.partition_point(|&a| a <= col).saturating_sub(1);
        let x = lg.caret_x[segs[s].min(lg.caret_x.len() - 1)];
        (s, if s > 0 { x - indent } else { x })
    }

    /// The headers pinned by sticky scroll (outermost first): the scopes
    /// (fold ranges) the line under them is inside.
    pub fn sticky_lines(&self) -> Vec<usize> {
        if !self.sticky_scroll || self.d().folds.is_empty() {
            return Vec::new();
        }
        let max = (self.visible_rows() / 3).clamp(1, 5);
        let doc = self.d();
        let scopes_at = |line: usize| -> Vec<usize> {
            let mut v: Vec<usize> = doc
                .folds
                .iter()
                .filter(|f| f.start < line && f.end > line && self.is_scope_header(f.start))
                .map(|f| f.start)
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        // The headers cover rows: the line that decides them is the one
        // below the headers.
        let mut out: Vec<usize> = Vec::new();
        for _ in 0..4 {
            let below = self.row_to_line(self.top_row + out.len());
            let mut v = scopes_at(below);
            v.truncate(max);
            if v == out {
                break;
            }
            out = v;
        }
        // A header shown at its own row anyway is not repeated.
        let n = out.len();
        out.retain(|l| self.line_to_row(*l) < self.top_row + n);
        out
    }

    /// Whether `line` opens a scope worth pinning (not a comment or an
    /// import block).
    fn is_scope_header(&self, line: usize) -> bool {
        let text = self.line_text(line);
        let t = text.trim_start();
        if t.is_empty() {
            return false;
        }
        if let Some(lc) = self.line_comment_token()
            && t.starts_with(lc)
        {
            return false;
        }
        !(t.starts_with("/*")
            || t.starts_with('*')
            || t.starts_with("use ")
            || t.starts_with("import ")
            || t.starts_with("#include")
            || t.starts_with("#["))
    }

    fn paint_sticky(&self, c: &mut dyn Canvas, info: &PaintInfo, g: &Geom) {
        let lines = self.sticky_lines();
        if lines.is_empty() {
            return;
        }
        let t = self.paint_theme();
        let lh = self.line_h.get();
        let cwf = self.char_wf.get();
        let text_dy = (lh - c.text_height(&info.font)) / 2;
        let bottom = lines.len() as i32 * lh;
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut italic = info.font.clone();
        italic.style.include(FontStyle::Italic);
        c.fill_rect(Rect::new(0, 0, g.text.right, bottom), t.sticky_background);
        let old = c.set_clip(Some(Rect::new(g.text.left, 0, g.text.right, bottom)));
        let tx = if self.word_wrap {
            g.text.left as f64 + 4.0
        } else {
            g.text_x as f64
        };
        for (i, &line) in lines.iter().enumerate() {
            let y = i as i32 * lh;
            let (k, _) = self.line_kinds(line, line);
            let text = self.line_text(line);
            let chars: Vec<char> = text.chars().collect();
            let tab_line = text.contains('\t');
            let lg = tab_line.then(|| self.line_geom(line, &text));
            for tok in kinds_to_tokens(&k[0]) {
                let end = tok.end.min(chars.len());
                if tok.start >= end {
                    continue;
                }
                let piece: String = chars[tok.start..end]
                    .iter()
                    .map(|ch| draw_char(*ch))
                    .collect();
                if piece.trim().is_empty() {
                    continue;
                }
                let style = t.token_style(tok.kind);
                let font = if style.bold {
                    &bold
                } else if style.italic {
                    &italic
                } else {
                    &info.font
                };
                let x = lg
                    .as_ref()
                    .map_or(tok.start as f64 * cwf, |lg| lg.char_x[tok.start]);
                c.text_out(
                    Point::new((tx + x).round() as i32, y + text_dy),
                    &piece,
                    font,
                    style.color,
                );
            }
        }
        c.set_clip(old);
        // The line numbers, and the edge under the headers.
        if self.show_line_numbers {
            let cw = self.char_w.get();
            let mut n = String::new();
            for (i, &line) in lines.iter().enumerate() {
                n.clear();
                let _ = std::fmt::Write::write_fmt(&mut n, format_args!("{}", line + 1));
                let x = g.numbers.right - cw / 2 - c.text_width(&n, &info.font);
                c.text_out(
                    Point::new(x, i as i32 * lh + text_dy),
                    &n,
                    &info.font,
                    t.line_number,
                );
            }
        }
        // Their glyphs (breakpoints), which stay clickable there.
        if g.glyph.width() > 0 {
            let hint_line = self.gutter_hint_line();
            for (i, &line) in lines.iter().enumerate() {
                let r = Rect::new(
                    g.glyph.left,
                    i as i32 * lh,
                    g.glyph.right,
                    (i as i32 + 1) * lh,
                );
                for (_, m) in self.d().gutter_marks_at(line) {
                    if !matches!(m.glyph, GutterGlyph::Bar | GutterGlyph::Wedge) {
                        Self::paint_gutter_glyph(c, r, m, &info.font);
                    }
                }
                if hint_line == Some(line)
                    && let Some(h) = &self.gutter_hint
                {
                    Self::paint_gutter_glyph(c, r, h, &info.font);
                }
            }
        }
        c.line(
            Point::new(0, bottom),
            Point::new(g.text.right, bottom),
            t.sticky_border,
            PenStyle::Solid,
        );
    }

    /// Brackets of lines `first..=last` with their nesting levels:
    /// `(line, col, level)`, sorted (tree-sitter languages only).
    pub(crate) fn bracket_levels(&self, first: usize, last: usize) -> Vec<(usize, usize, usize)> {
        let d = self.d();
        let Some(tree) = d.syntax.as_ref().and_then(|s| s.tree()) else {
            return Vec::new();
        };
        let last = last.min(d.line_count().saturating_sub(1));
        let a = d.rope.line_to_byte(first);
        let b = if last + 1 < d.line_count() {
            d.rope.line_to_byte(last + 1)
        } else {
            d.rope.len_bytes()
        };
        let mut out = Vec::new();
        for (byte, level) in highlight::bracket_levels(tree, a, b) {
            let ch = d.rope.byte_to_char(byte);
            let p = d.to_pos(ch);
            out.push((p.line, p.col, level));
        }
        out.sort_unstable();
        out
    }

    /// The range marks of `line`: an underline per segment at the line's foot, in its role's color and style (on a
    /// character canvas, where a line becomes an underline, dotted is a broken underline and wavy a solid one).
    #[allow(clippy::too_many_arguments)]
    fn paint_range_marks(
        &self,
        c: &mut dyn Canvas,
        line: usize,
        y: i32,
        lh: i32,
        len: usize,
        range_x: &dyn Fn(usize, usize) -> (i32, i32),
        lg: &LineGeom,
        tx: f64,
    ) {
        let segs = self.d().mark_segments(line, len);
        if segs.is_empty() {
            return;
        }
        let t = self.paint_theme();
        let base = y + lh - 1;
        let cw = self.char_w.get();
        for s in segs {
            let (x0, x1) = if s.start >= len {
                let x0 = (lg.end_x + tx).round() as i32;
                (x0, x0 + cw.max(4))
            } else {
                range_x(s.start, s.end.min(len))
            };
            let color = t.mark_color(s.color);
            let coarse = self.coarse.get();
            match s.style {
                // A cell canvas has no dotted or wavy underline: dotted is every other cell, wavy is solid.
                super::MarkStyle::Dotted if coarse => {
                    for x in (x0..x1).step_by(2 * cw.max(1) as usize) {
                        c.line(
                            Point::new(x, base),
                            Point::new((x + cw).min(x1), base),
                            color,
                            PenStyle::Solid,
                        )
                    }
                }
                super::MarkStyle::Dotted => c.line(
                    Point::new(x0, base),
                    Point::new(x1, base),
                    color,
                    PenStyle::Dot,
                ),
                super::MarkStyle::Wavy if !coarse => {
                    let (mut x, mut up) = (x0, true);
                    while x < x1 {
                        let nx = (x + 2).min(x1);
                        let (ya, yb) = if up {
                            (base, base - 2)
                        } else {
                            (base - 2, base)
                        };
                        c.line(
                            Point::new(x, ya),
                            Point::new(nx, yb),
                            color,
                            PenStyle::Solid,
                        );
                        up = !up;
                        x = nx;
                    }
                }
                super::MarkStyle::Solid | super::MarkStyle::Wavy => c.line(
                    Point::new(x0, base),
                    Point::new(x1, base),
                    color,
                    PenStyle::Solid,
                ),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_squiggles(
        &self,
        c: &mut dyn Canvas,
        line: usize,
        y: i32,
        lh: i32,
        len: usize,
        range_x: &dyn Fn(usize, usize) -> (i32, i32),
        lg: &LineGeom,
        tx: f64,
    ) {
        // Sorted by start only: a diagnostic starting earlier can still
        // reach this line, so there is no binary search on the end.
        let doc = self.d();
        for d in &doc.diagnostics {
            if d.range.start.line > line {
                break;
            }
            if d.range.end.line < line {
                continue;
            }
            let a = if d.range.start.line == line {
                d.range.start.col.min(len)
            } else {
                0
            };
            let b = if d.range.end.line == line {
                d.range.end.col.min(len)
            } else {
                len
            };
            let (mut x0, mut x1) = if a < b { range_x(a, b) } else { range_x(a, a) };
            if a >= b {
                // An empty range: a short mark.
                let cw = self.char_w.get();
                if a >= len {
                    x0 = ((lg.end_x + tx).round() as i32).max(x0);
                }
                x1 = x0 + cw.max(4);
            }
            let color = self.paint_theme().severity_color(d.severity);
            let base = y + lh - 3;
            if d.severity == DiagnosticSeverity::Hint {
                if self.coarse.get() {
                    continue;
                }
                let mut x = x0;
                for _ in 0..3 {
                    c.fill_rect(Rect::new(x, base + 1, x + 2, base + 3), color);
                    x += 3;
                }
                continue;
            }
            let mut x = x0;
            let mut up = true;
            while x < x1 {
                let nx = (x + 2).min(x1);
                let (ya, yb) = if up {
                    (base + 2, base)
                } else {
                    (base, base + 2)
                };
                c.line(
                    Point::new(x, ya),
                    Point::new(nx, yb),
                    color,
                    PenStyle::Solid,
                );
                up = !up;
                x = nx;
            }
        }
    }

    fn paint_gutter(&self, c: &mut dyn Canvas, info: &PaintInfo, g: &Geom, lines: &[usize]) {
        let t = self.paint_theme();
        let gw = g.fold.right;
        if gw <= 0 {
            return;
        }
        let (cw, lh) = (self.char_w.get(), self.line_h.get());
        let coarse = self.coarse.get();
        c.fill_rect(Rect::new(0, 0, gw, g.text.bottom), t.gutter_background);
        let caret_line = self.caret().line;
        let text_dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        let mouse_in_gutter = self.mouse.is_some_and(|p| p.x < gw && p.y < g.text.bottom);
        let ys = self.line_ys(lines, lh);
        let hint_line = if coarse {
            None
        } else {
            self.gutter_hint_line()
        };
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let doc = self.d();
        // The fold range under the mouse: a bracket in the fold column.
        if !coarse
            && self.show_folding
            && let Some(m) = self
                .mouse
                .filter(|m| m.x >= g.fold.left && m.x < g.fold.right && m.y >= 0)
        {
            let line = self.point_to_pos(Point::new(g.text.left, m.y)).line;
            let fold = doc
                .folds
                .iter()
                .filter(|f| !f.folded && f.start <= line && line <= f.end)
                .max_by_key(|f| f.start)
                .copied();
            if let Some(f) = fold {
                let row_y =
                    |l: usize| (self.line_to_row(l) as i64 - self.top_row as i64) as i32 * lh;
                let (y0, y1) = (row_y(f.start) + lh, row_y(f.end) + lh / 2 + 1);
                let x = g.fold.left + g.fold.width() / 2;
                if y1 > y0 {
                    c.line(
                        Point::new(x, y0.max(0)),
                        Point::new(x, y1.min(g.text.bottom)),
                        t.fold_marker,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(x, y1),
                        Point::new(g.fold.right - 2, y1),
                        t.fold_marker,
                        PenStyle::Solid,
                    );
                }
            }
        }
        let mut n = String::new();
        for (r, &line) in lines.iter().enumerate() {
            let y = ys[r];
            if self.show_line_numbers {
                n.clear();
                let _ = std::fmt::Write::write_fmt(&mut n, format_args!("{}", line + 1));
                let active = line == caret_line;
                let color = if active && coarse {
                    Color::HIGHLIGHT
                } else if active {
                    t.line_number_active
                } else {
                    t.line_number
                };
                let font = if active { &bold } else { &info.font };
                let x = g.numbers.right - if coarse { cw } else { cw / 2 } - c.text_width(&n, font);
                c.text_out(Point::new(x, y + text_dy), &n, font, color);
            }
            // The worst diagnostic on the line.
            if !coarse {
                // Diagnostics are sorted by start.
                let lo = doc
                    .diagnostics
                    .partition_point(|d| d.range.start.line < line);
                let worst = doc.diagnostics[lo..]
                    .iter()
                    .take_while(|d| d.range.start.line == line)
                    .map(|d| d.severity as u8)
                    .min();
                if let Some(s) = worst {
                    let sev = match s {
                        0 => DiagnosticSeverity::Error,
                        1 => DiagnosticSeverity::Warning,
                        2 => DiagnosticSeverity::Info,
                        _ => DiagnosticSeverity::Hint,
                    };
                    // A character in the dot's own color (the borrow explainer's `?`) could not be read on it: it
                    // stands for the diagnostic instead.
                    let color = t.severity_color(sev);
                    let replaced = doc
                        .gutter_marks_at(line)
                        .iter()
                        .any(|(_, m)| matches!(m.glyph, GutterGlyph::Char(_)) && m.color == color);
                    if sev != DiagnosticSeverity::Hint && !replaced {
                        let sz = (lh / 2).clamp(4, 10);
                        let x = g.glyph.left + (g.glyph.width() - sz) / 2;
                        let yy = y + (lh - sz) / 2;
                        c.fill_rect(
                            Rect::new(x + 1, yy, x + sz - 1, yy + sz),
                            t.severity_color(sev),
                        );
                        c.fill_rect(
                            Rect::new(x, yy + 1, x + sz, yy + sz - 1),
                            t.severity_color(sev),
                        );
                    }
                }
            }
            if coarse {
                // The marks of a grid of cells: a dot for the worst diagnostic, then the decorations' glyphs.
                let lo = doc
                    .diagnostics
                    .partition_point(|d| d.range.start.line < line);
                let worst = doc.diagnostics[lo..]
                    .iter()
                    .take_while(|d| d.range.start.line == line)
                    .map(|d| d.severity as u8)
                    .min();
                if let Some(s) = worst.filter(|s| *s <= 2) {
                    let sev = match s {
                        0 => DiagnosticSeverity::Error,
                        1 => DiagnosticSeverity::Warning,
                        _ => DiagnosticSeverity::Info,
                    };
                    c.text_out(
                        Point::new(g.glyph.left, y),
                        "●",
                        &info.font,
                        t.severity_color(sev),
                    );
                }
                for (_, m) in doc.gutter_marks_at(line) {
                    c.text_out(
                        Point::new(g.glyph.left, y),
                        &cell_mark(m.glyph).to_string(),
                        &info.font,
                        m.color,
                    );
                }
            }
            // Decoration marks, over the diagnostic.
            if !coarse && !doc.decorations.is_empty() {
                for (_, m) in doc.gutter_marks_at(line) {
                    let r = if matches!(m.glyph, GutterGlyph::Bar | GutterGlyph::Wedge) {
                        Rect::new(g.glyph.left, y, g.numbers.right, y + lh)
                    } else {
                        Rect::new(g.glyph.left, y, g.glyph.right, y + lh)
                    };
                    Self::paint_gutter_glyph(c, r, m, &info.font);
                }
            }
            // The hint under the mouse: a click adds a glyph here.
            if hint_line == Some(line)
                && let Some(h) = &self.gutter_hint
            {
                Self::paint_gutter_glyph(
                    c,
                    Rect::new(g.glyph.left, y, g.glyph.right, y + lh),
                    h,
                    &info.font,
                );
            }
            // A dragged mark where it would be dropped.
            if !coarse && let Some((_, m)) = self.dragged_mark().filter(|(to, _)| *to == line) {
                Self::paint_gutter_glyph(
                    c,
                    Rect::new(g.glyph.left, y, g.glyph.right, y + lh),
                    m,
                    &info.font,
                );
            }
            // Fold chevrons.
            if self.show_folding
                && let Ok(i) = doc.folds.binary_search_by_key(&line, |f| f.start)
            {
                let f = &doc.folds[i];
                if coarse {
                    c.text_out(
                        Point::new(g.fold.left, y),
                        if f.folded { "▸" } else { "▾" },
                        &info.font,
                        t.fold_marker,
                    );
                } else if f.folded || mouse_in_gutter {
                    let cx = g.fold.left + g.fold.width() / 2;
                    let cy = y + lh / 2;
                    let s = (lh / 5).clamp(2, 4);
                    if f.folded {
                        c.line(
                            Point::new(cx - s / 2, cy - s),
                            Point::new(cx + s / 2 + 1, cy),
                            t.fold_marker,
                            PenStyle::Solid,
                        );
                        c.line(
                            Point::new(cx + s / 2 + 1, cy),
                            Point::new(cx - s / 2, cy + s + 1),
                            t.fold_marker,
                            PenStyle::Solid,
                        );
                    } else {
                        c.line(
                            Point::new(cx - s, cy - s / 2),
                            Point::new(cx, cy + s / 2 + 1),
                            t.fold_marker,
                            PenStyle::Solid,
                        );
                        c.line(
                            Point::new(cx, cy + s / 2 + 1),
                            Point::new(cx + s + 1, cy - s / 2 - 1),
                            t.fold_marker,
                            PenStyle::Solid,
                        );
                    }
                }
            }
        }
    }

    /// The first display row the minimap shows.
    pub(crate) fn minimap_first_row(&self, mm: Rect) -> usize {
        let rows_fit = (mm.height() / MINIMAP_LINE).max(1) as usize;
        let total = self.row_count();
        if total <= rows_fit {
            return 0;
        }
        let maxtop = self.max_top_row().max(1);
        (self.top_row * (total - rows_fit) + maxtop / 2) / maxtop
    }

    /// The minimap slider: (top y, height) inside `mm`.
    pub(crate) fn minimap_slider(&self, mm: Rect) -> (i32, i32) {
        let first = self.minimap_first_row(mm) as i32;
        let y = mm.top + (self.top_row as i32 - first) * MINIMAP_LINE;
        (y, self.visible_rows() as i32 * MINIMAP_LINE)
    }

    /// The top row for the slider at `y` (its top edge).
    pub(crate) fn minimap_row_for_slider(&self, mm: Rect, y: i32) -> usize {
        let rows_fit = (mm.height() / MINIMAP_LINE).max(1) as usize;
        let total = self.row_count();
        let max = self.max_top_row();
        if max == 0 {
            return 0;
        }
        let track = (mm.height() - self.visible_rows() as i32 * MINIMAP_LINE).max(1);
        if total <= rows_fit {
            return (((y - mm.top) / MINIMAP_LINE).max(0) as usize).min(max);
        }
        (((y - mm.top).clamp(0, track) as usize) * max / track as usize).min(max)
    }

    fn paint_minimap(&self, c: &mut dyn Canvas, mm: Rect) {
        let t = self.paint_theme();
        c.fill_rect(mm, t.background);
        let (sy, sh) = self.minimap_slider(mm);
        // The viewport slider: tinted with the selection's accent, stronger under the mouse, with an edge.
        let hovered = self.mouse.is_some_and(|p| mm.contains(p));
        let sl = Rect::new(mm.left, sy.max(mm.top), mm.right, (sy + sh).min(mm.bottom));
        c.fill_rect(
            sl,
            crate::graphics::blend_colors(
                t.minimap_slider,
                t.selection,
                if hovered { 0.55 } else { 0.3 },
            ),
        );
        c.fill_rect(
            Rect::new(sl.left, sl.top, sl.left + 2, sl.bottom),
            crate::graphics::blend_colors(
                t.minimap_slider,
                t.caret,
                if hovered { 0.8 } else { 0.45 },
            ),
        );
        let first_row = self.minimap_first_row(mm);
        let rows = (mm.height() / MINIMAP_LINE) as usize;
        let mut lines = Vec::with_capacity(rows);
        let mut line = self.row_to_line(first_row);
        for _ in 0..rows {
            if line >= self.line_count() {
                break;
            }
            lines.push(line);
            match self.next_visible(line, false) {
                Some(l) => line = l,
                None => break,
            }
        }
        let kinds = self.kinds_for(&lines);
        let maxc = (mm.width() - 4).max(0) as usize;
        // Lines with problems, find matches and the caret: tinted.
        let rows_of = |l: usize| lines.binary_search(&l).ok();
        let doc = self.d();
        if let Some(st) = &doc.search {
            for m in &st.matches {
                if let Some(r) = rows_of(m.start.line) {
                    let y = mm.top + r as i32 * MINIMAP_LINE;
                    c.fill_rect(
                        Rect::new(mm.left, y, mm.right, y + MINIMAP_LINE),
                        t.find_match,
                    );
                }
            }
        }
        for d in &doc.diagnostics {
            if matches!(
                d.severity,
                DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            ) && let Some(r) = rows_of(d.range.start.line)
            {
                let y = mm.top + r as i32 * MINIMAP_LINE;
                c.fill_rect(
                    Rect::new(mm.left, y, mm.left + 3, y + MINIMAP_LINE),
                    t.severity_color(d.severity),
                );
            }
        }
        if let Some(r) = rows_of(self.caret().line) {
            let y = mm.top + r as i32 * MINIMAP_LINE;
            c.fill_rect(
                Rect::new(mm.left, y, mm.right, y + MINIMAP_LINE),
                t.current_line,
            );
        }
        for (r, (k, _)) in kinds.iter().enumerate() {
            let text = doc.line_text(lines[r]);
            let chars: Vec<char> = text.chars().collect();
            let y = mm.top + r as i32 * MINIMAP_LINE;
            // A tab is several columns wide.
            let vx = |i: usize| {
                if text.contains('\t') {
                    visual_col(&text, i, self.tab_width) as i32
                } else {
                    i as i32
                }
            };
            for tok in kinds_to_tokens(k) {
                let mut i = tok.start;
                while i < tok.end.min(maxc) {
                    if chars.get(i).is_some_and(|c| c.is_whitespace()) {
                        i += 1;
                        continue;
                    }
                    let mut j = i;
                    while j < tok.end.min(maxc) && !chars.get(j).is_some_and(|c| c.is_whitespace())
                    {
                        j += 1;
                    }
                    let x = mm.left + 2 + vx(i);
                    c.fill_rect(
                        Rect::new(x, y, mm.left + 2 + vx(j), y + MINIMAP_LINE - 1),
                        t.token_style(tok.kind).color,
                    );
                    i = j;
                }
            }
        }
    }

    /// The overview ruler on a grid of cells: one cell wide, a cell per mark, the worst diagnostic over the caret
    /// over the matches of a search.
    fn paint_ruler_cells(&self, c: &mut dyn Canvas, ru: Rect) {
        let t = self.paint_theme();
        let lh = self.line_h.get().max(1);
        let total = self.row_count().max(1) as i64;
        let rows = (ru.height() / lh).max(1) as i64;
        let doc = self.d();
        let mark = |c: &mut dyn Canvas, line: usize, color: Color| {
            let y = ru.top + (self.line_to_row(line) as i64 * rows / total) as i32 * lh;
            c.fill_rect(Rect::new(ru.left, y, ru.right, y + lh), color);
        };
        c.fill_rect(ru, t.background);
        for m in doc.search.iter().flat_map(|s| &s.matches) {
            mark(
                c,
                m.start.line,
                crate::graphics::blend_colors(t.background, t.overview_find, 0.6),
            );
        }
        for s in doc.view_sels(self.view) {
            mark(c, s.caret.line, t.overview_selection);
        }
        let mut shown: Vec<_> = doc
            .diagnostics
            .iter()
            .filter(|d| d.severity != DiagnosticSeverity::Hint)
            .collect();
        shown.sort_by_key(|d| std::cmp::Reverse(d.severity as u8));
        for d in shown {
            mark(c, d.range.start.line, t.severity_color(d.severity));
        }
    }

    fn paint_ruler(&self, c: &mut dyn Canvas, ru: Rect) {
        if self.coarse.get() {
            return self.paint_ruler_cells(c, ru);
        }
        let t = self.paint_theme();
        c.fill_rect(ru, t.background);
        c.line(
            Point::new(ru.left, ru.top),
            Point::new(ru.left, ru.bottom),
            t.overview_border,
            PenStyle::Solid,
        );
        let total = self.row_count().max(1) as i64;
        let hgt = ru.height().max(1) as i64;
        let y_of = |line: usize| ru.top + ((self.line_to_row(line) as i64 * hgt) / total) as i32;
        let w = ru.width();
        let doc = self.d();
        if let Some(s) = &doc.search {
            let mut last_y = i32::MIN;
            for m in &s.matches {
                let y = y_of(m.start.line);
                if y != last_y {
                    c.fill_rect(
                        Rect::new(ru.left + 1, y, ru.left + 1 + w / 3, y + 2),
                        t.overview_find,
                    );
                    last_y = y;
                }
            }
        }
        for s in doc.view_sels(self.view) {
            let y = y_of(s.caret.line);
            c.fill_rect(
                Rect::new(ru.left + w / 3, y, ru.left + 2 * w / 3, y + 2),
                t.overview_selection,
            );
        }
        for d in doc.diagnostics.iter().rev() {
            if d.severity == DiagnosticSeverity::Hint {
                continue;
            }
            let y = y_of(d.range.start.line);
            c.fill_rect(
                Rect::new(ru.left + 2 * w / 3, y, ru.right, y + 3),
                t.severity_color(d.severity),
            );
        }
        for (_, d) in &doc.decorations {
            for m in &d.overview {
                let y = y_of(m.line);
                let (a, b) = match m.lane {
                    OverviewLane::Left => (ru.left + 1, ru.left + w / 3),
                    OverviewLane::Center => (ru.left + w / 3, ru.left + 2 * w / 3),
                    OverviewLane::Right => (ru.left + 2 * w / 3, ru.right),
                    OverviewLane::Full => (ru.left + 1, ru.right),
                };
                c.fill_rect(Rect::new(a, y, b, y + 3), m.color);
            }
        }
    }
}

/// The symbol a grid of cells draws for a gutter glyph.
fn cell_mark(glyph: GutterGlyph) -> char {
    match glyph {
        GutterGlyph::Dot => '●',
        GutterGlyph::Ring => '○',
        GutterGlyph::Diamond => '◆',
        GutterGlyph::Arrow => '►',
        GutterGlyph::Run => '▶',
        GutterGlyph::Square => '■',
        GutterGlyph::Bar => '▎',
        GutterGlyph::Wedge => '▁',
        GutterGlyph::Char(ch) => ch,
    }
}
