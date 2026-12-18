//! The terminal's screen model: a grid of cells with attributes, the
//! cursor, the scroll region, the alternate screen, scrollback, tab stops,
//! the modes programs switch (bracketed paste, application cursor keys,
//! mouse reporting...) and the replies a terminal owes (`DSR`, `DA`).  It
//! implements [`Perform`], so a [`Parser`](super::vt::Parser) drives it.

use std::collections::VecDeque;

use unicode_width::UnicodeWidthChar;

use super::vt::{Perform, param};

/// A cell's color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TermColor {
    /// The terminal's foreground or background.
    #[default]
    Default,
    /// One of the 256 xterm colors (0-15: the ANSI palette).
    Indexed(u8),
    /// A 24-bit color.
    Rgb(u8, u8, u8),
}

/// Cell attributes (bit flags).
pub mod attr {
    pub const BOLD: u16 = 1;
    pub const DIM: u16 = 2;
    pub const ITALIC: u16 = 4;
    pub const UNDERLINE: u16 = 8;
    pub const BLINK: u16 = 16;
    pub const INVERSE: u16 = 32;
    pub const HIDDEN: u16 = 64;
    pub const STRIKE: u16 = 128;
    /// The left half of a double-width character.
    pub const WIDE: u16 = 256;
    /// The right half of a double-width character (no glyph of its own).
    pub const WIDE_SPACER: u16 = 512;
}

/// One character cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: TermColor,
    pub bg: TermColor,
    pub flags: u16,
    /// What goes over the character, in its row's `marks` (from 1; 0:
    /// nothing).  It moves with the cell and goes when the cell is
    /// overwritten.
    marks: u16,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            flags: 0,
            marks: 0,
        }
    }
}

impl Cell {
    /// What fills the last column where a double-width character did not fit:
    /// not part of the text (a `WIDE_SPACER` without its character).
    const FILLER: Cell = Cell {
        ch: ' ',
        fg: TermColor::Default,
        bg: TermColor::Default,
        flags: attr::WIDE_SPACER,
        marks: 0,
    };

    /// Whether the cell looks like one never written (its text color does
    /// not show).
    fn is_default(&self) -> bool {
        self.ch == ' ' && self.bg == TermColor::Default && self.flags == 0 && self.marks == 0
    }

    /// A blank with the background of `pen` (erasing keeps the color).
    fn blank(pen: &Cell) -> Cell {
        Cell {
            ch: ' ',
            fg: pen.fg,
            bg: pen.bg,
            ..Cell::default()
        }
    }
}

/// The marks of a row's cells ([`Cell::marks`]): combining characters,
/// variation selectors and joiners.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Marks(Vec<String>);

/// Bytes of marks one cell keeps (an endless run must not grow memory).
const MAX_MARKS: usize = 64;

/// A row of cells; `wrapped`: the text goes on in the next row (the
/// line was wrapped, not ended).  A row of the history ends at its last
/// cell that is not a default one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
    /// `None` in a row without any (nearly every one).
    marks: Option<Box<Marks>>,
}

impl Row {
    fn new(cols: usize, pen: &Cell) -> Row {
        Row {
            cells: vec![Cell::blank(pen); cols],
            wrapped: false,
            marks: None,
        }
    }

    /// A row without cells yet.
    fn empty(cols: usize) -> Row {
        Row {
            cells: Vec::with_capacity(cols),
            wrapped: false,
            marks: None,
        }
    }

    /// The cells up to the last one with text.
    fn content(&self) -> usize {
        let text = |c: &Cell| (c.ch != ' ' && c.flags & attr::WIDE_SPACER == 0) || c.marks != 0;
        match self.cells.iter().rposition(text) {
            Some(i) if self.cells[i].flags & attr::WIDE != 0 => (i + 2).min(self.cells.len()),
            Some(i) => i + 1,
            None => 0,
        }
    }

    /// Cuts the row to `cols` cells or fills it up.
    fn fit(&mut self, cols: usize) {
        if self.cells.len() > cols {
            self.cells.truncate(cols);
            if let Some(last) = self.cells.last_mut()
                && last.flags & attr::WIDE != 0
            {
                *last = Cell::default();
            }
        }
        self.cells.resize(cols, Cell::default());
    }

    /// Frees what history does not keep.
    fn trim(&mut self) {
        self.cells.truncate(self.kept());
        self.cells.shrink_to_fit();
    }

    /// Cell `col`: a default one past the cells kept.
    pub fn cell(&self, col: usize) -> Cell {
        self.cells.get(col).copied().unwrap_or_default()
    }

    /// How many cells history keeps: a wrapped row all of them (its blanks
    /// are part of the line), another those up to its last one that is not
    /// a default one.
    fn kept(&self) -> usize {
        if self.wrapped {
            return self.cells.len();
        }
        let last = self.cells.iter().rposition(|c| !c.is_default());
        last.map_or(0, |i| i + 1)
    }

    /// The row's text, trailing blanks trimmed.
    pub fn text(&self) -> String {
        let mut s = self.text_of(0..self.cells.len());
        s.truncate(s.trim_end().len());
        s
    }

    /// The text of the cells in `cols` (cut to the row) with their marks.
    pub fn text_of(&self, cols: std::ops::Range<usize>) -> String {
        let mut s = String::with_capacity(cols.len());
        for c in self.cells.iter().take(cols.end).skip(cols.start) {
            if c.flags & attr::WIDE_SPACER == 0 {
                s.push(c.ch);
                s.push_str(self.marks_of(c));
            }
        }
        s
    }

    /// What goes over the character of `cell`, a cell of this row: its
    /// combining characters, variation selectors and joiners.
    pub fn marks_of(&self, cell: &Cell) -> &str {
        match &self.marks {
            Some(m) if cell.marks != 0 => &m.0[cell.marks as usize - 1],
            _ => "",
        }
    }

    /// The characters `cell` adds to the row's text.
    pub(super) fn chars_of(&self, cell: &Cell) -> usize {
        if cell.flags & attr::WIDE_SPACER != 0 {
            0
        } else {
            1 + self.marks_of(cell).chars().count()
        }
    }

    fn add_mark(&mut self, col: usize, c: char) {
        if self.cells[col].marks == 0 {
            self.set_marks(col, String::new());
        }
        let at = self.cells[col].marks as usize;
        if let Some(text) = self.marks.as_mut().and_then(|m| m.0.get_mut(at - 1))
            && text.len() + c.len_utf8() <= MAX_MARKS
        {
            text.push(c);
        }
    }

    /// Gives cell `col`, which has none, the marks `text`.
    fn set_marks(&mut self, col: usize, text: String) {
        let list = &mut self.marks.get_or_insert_default().0;
        // Full of marks whose cells were overwritten: keep those in use.
        if list.len() >= self.cells.len() {
            let mut old = std::mem::take(list);
            for cell in self.cells.iter_mut().filter(|c| c.marks != 0) {
                list.push(std::mem::take(&mut old[cell.marks as usize - 1]));
                cell.marks = list.len() as u16;
            }
        }
        list.push(text);
        self.cells[col].marks = list.len() as u16;
    }
}

/// Cuts `grid` to `rows` rows: the blank ones below row `cursor` first, then
/// the top ones, whose number it returns.
fn cut_rows(grid: &mut Vec<Row>, rows: usize, cursor: usize) -> usize {
    while grid.len() > rows && grid.len() > cursor + 1 && grid[grid.len() - 1].content() == 0 {
        grid.pop();
    }
    let top = grid.len().saturating_sub(rows);
    grid.drain(..top);
    top.min(cursor)
}

/// Wraps rows again to another width, a line (a run of `wrapped` rows and the
/// one after) at a time.
struct Reflow {
    cols: usize,
    out: VecDeque<Row>,
    /// The row being filled, in a line of several rows.
    line: Option<Row>,
    /// How many rows were pushed.
    pushed: usize,
    /// Places in the rows pushed, the cursor first, and where they went.
    from: Vec<(usize, usize)>,
    to: Vec<(usize, usize)>,
}

impl Reflow {
    fn new(cols: usize, rows: usize, points: &[(usize, usize)]) -> Reflow {
        Reflow {
            cols,
            out: VecDeque::with_capacity(rows),
            line: None,
            pushed: 0,
            from: points.to_vec(),
            to: points.to_vec(),
        }
    }

    /// The points in cells `cells` of the row being pushed went to column
    /// `col` (and those after its first cell as far right of it) of the row
    /// being filled.
    fn place(&mut self, cells: std::ops::Range<usize>, col: usize) {
        for (from, to) in self.from.iter().zip(&mut self.to) {
            if from.0 == self.pushed && cells.contains(&from.1) {
                *to = (
                    self.out.len(),
                    col.saturating_add(from.1 - cells.start).min(self.cols),
                );
            }
        }
    }

    fn push(&mut self, mut row: Row) {
        let cols = self.cols;
        let tracked = self.from.iter().any(|p| p.0 == self.pushed);
        let end = if row.wrapped {
            row.cells.len()
        } else {
            // The blanks before the cursor were typed.
            let cursor = self.from[0];
            let typed = if cursor.0 == self.pushed { cursor.1 } else { 0 };
            row.content().max(typed).min(row.cells.len())
        };
        if self.line.is_none() && !row.wrapped && end <= cols {
            // A line of one row that stays one.
            row.cells.truncate(cols);
            self.place(0..usize::MAX, 0);
            self.out.push_back(row);
            self.pushed += 1;
            return;
        }
        let mut dst = self.line.take().unwrap_or_else(|| Row::empty(cols));
        for (i, cell) in row.cells[..end].iter().enumerate() {
            if cell.flags & attr::WIDE_SPACER != 0 {
                // Made again with its character (or left out, where one did
                // not fit at the margin).
                let second = i > 0 && row.cells[i - 1].flags & attr::WIDE != 0;
                self.place(i..i + 1, dst.cells.len() - usize::from(second));
                continue;
            }
            let wide = cell.flags & attr::WIDE != 0;
            if dst.cells.len() + 1 + usize::from(wide) > cols {
                dst.cells.resize(cols, Cell::FILLER);
                dst.wrapped = true;
                self.out
                    .push_back(std::mem::replace(&mut dst, Row::empty(cols)));
            }
            if tracked {
                self.place(i..i + 1, dst.cells.len());
            }
            dst.cells.push(Cell { marks: 0, ..*cell });
            if cell.marks != 0 {
                dst.set_marks(dst.cells.len() - 1, row.marks_of(cell).to_string());
            }
            if wide {
                dst.cells.push(Cell {
                    ch: ' ',
                    flags: cell.flags & !attr::WIDE | attr::WIDE_SPACER,
                    marks: 0,
                    ..*cell
                });
            }
        }
        self.place(end..usize::MAX, dst.cells.len());
        self.line = Some(dst);
        if !row.wrapped {
            self.end_line(false);
        }
        self.pushed += 1;
    }

    /// Ends the line being filled; `wrapped`: it goes on in a row that is not
    /// wrapped with it.
    fn end_line(&mut self, wrapped: bool) {
        if let Some(mut row) = self.line.take() {
            row.wrapped = wrapped;
            self.out.push_back(row);
        }
    }

    /// The row the next cell pushed goes to.
    fn next_row(&self) -> usize {
        let full = self
            .line
            .as_ref()
            .is_some_and(|r| r.cells.len() >= self.cols);
        self.out.len() + usize::from(full)
    }

    /// The rows; `points` are moved with their text.
    fn finish(mut self, points: &mut [(usize, usize)]) -> VecDeque<Row> {
        self.end_line(false);
        for (p, (from, to)) in points.iter_mut().zip(self.from.iter().zip(&self.to)) {
            // Below the rows pushed: as far below them.
            *p = match from.0.checked_sub(self.pushed) {
                Some(below) => (self.out.len() + below, from.1.min(self.cols)),
                None => *to,
            };
        }
        self.out
    }
}

/// How the mouse is reported to the program (`DECSET 1000/1002/1003`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseMode {
    #[default]
    Off,
    /// Presses and releases.
    Click,
    /// And moves with a button down.
    Drag,
    /// And every move.
    Motion,
}

/// The cursor and the pen it writes with.
#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    row: usize,
    col: usize,
    pen: Cell,
    /// At the right margin after a character: the next one wraps first.
    pending_wrap: bool,
    origin: bool,
    /// G0 is the DEC line-drawing set.
    g0_graphics: bool,
    g1_graphics: bool,
    /// SO selected G1.
    shift_out: bool,
}

/// Cursor shapes (`DECSCUSR`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

/// The screen.
#[derive(Clone, Debug)]
pub struct Screen {
    cols: usize,
    rows: usize,
    grid: Vec<Row>,
    /// The other screen's grid (primary while the alternate is shown).
    other: Vec<Row>,
    alt: bool,
    cur: Cursor,
    saved: Option<Cursor>,
    other_saved: Option<Cursor>,
    /// The primary screen's cursor while the alternate one shows (1049).
    alt_cursor: Option<Cursor>,
    top: usize,
    bottom: usize,
    tabs: Vec<bool>,
    /// Lines scrolled off the top of the primary screen, oldest first.
    scrollback: VecDeque<Row>,
    pub max_scrollback: usize,
    /// Lines dropped from the front of the scrollback so far (absolute
    /// line numbers stay valid while history is trimmed).
    dropped: u64,
    pub autowrap: bool,
    pub insert: bool,
    /// LNM: line feed also returns the carriage.
    pub newline_mode: bool,
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub cursor_visible: bool,
    pub cursor_shape: CursorShape,
    pub cursor_blink: bool,
    pub mouse: MouseMode,
    /// SGR mouse encoding (`DECSET 1006`).
    pub mouse_sgr: bool,
    pub focus_events: bool,
    /// The window title (`OSC 0/2`).
    pub title: String,
    /// The working directory a shell reported (`OSC 7`, `OSC 9;9`).
    pub cwd: Option<String>,
    /// Bytes the terminal owes the program (status reports).
    pub replies: Vec<u8>,
    /// A BEL arrived.
    pub bell: bool,
    /// The host (ConPTY) keeps a screen of its own and draws it again from
    /// the top left after a resize: no rows come back from the history then
    /// (they would be drawn over), and the line that starts there wraps
    /// apart from the history, which the host knows nothing of.
    pub host_repaints: bool,
    /// Bumped on every change (for repainting).
    pub version: u64,
    last_char: Option<char>,
    /// Colors set with `OSC 4`, by index (looked up for every painted
    /// cell: a table, not a list).
    pub palette_overrides: [Option<(u8, u8, u8)>; 256],
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Screen {
        let (cols, rows) = (cols.max(2), rows.max(1));
        let pen = Cell::default();
        Screen {
            cols,
            rows,
            grid: (0..rows).map(|_| Row::new(cols, &pen)).collect(),
            other: (0..rows).map(|_| Row::new(cols, &pen)).collect(),
            alt: false,
            cur: Cursor {
                pen,
                ..Cursor::default()
            },
            saved: None,
            other_saved: None,
            alt_cursor: None,
            top: 0,
            bottom: rows - 1,
            tabs: (0..cols).map(|c| c % 8 == 0 && c > 0).collect(),
            scrollback: VecDeque::new(),
            max_scrollback: 10_000,
            dropped: 0,
            autowrap: true,
            insert: false,
            newline_mode: false,
            app_cursor: false,
            app_keypad: false,
            bracketed_paste: false,
            cursor_visible: true,
            cursor_shape: CursorShape::Block,
            cursor_blink: true,
            mouse: MouseMode::Off,
            mouse_sgr: false,
            focus_events: false,
            title: String::new(),
            cwd: None,
            replies: Vec::new(),
            bell: false,
            host_repaints: false,
            version: 0,
            last_char: None,
            palette_overrides: [None; 256],
        }
    }

    // ---- reading ------------------------------------------------------------

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// `(row, col)` of the cursor.
    pub fn cursor(&self) -> (usize, usize) {
        (self.cur.row, self.cur.col.min(self.cols - 1))
    }

    /// Whether the alternate screen (full-screen programs) is shown.
    pub fn alternate(&self) -> bool {
        self.alt
    }

    /// Screen row `r`.
    pub fn row(&self, r: usize) -> &Row {
        &self.grid[r.min(self.rows - 1)]
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// The absolute number of the first scrollback line kept.
    pub fn first_line(&self) -> u64 {
        self.dropped
    }

    /// Line `i` of history plus screen (0: the oldest kept scrollback line).
    pub fn line(&self, i: usize) -> Option<&Row> {
        if i < self.scrollback.len() {
            self.scrollback.get(i)
        } else {
            self.grid.get(i - self.scrollback.len())
        }
    }

    /// Lines of history plus screen.
    pub fn line_count(&self) -> usize {
        self.scrollback.len() + self.rows
    }

    /// The visible text, one string per row (trailing blanks trimmed).
    pub fn screen_text(&self) -> Vec<String> {
        self.grid.iter().map(Row::text).collect()
    }

    /// Everything (scrollback and screen), wrapped rows joined, trailing
    /// empty lines dropped.
    pub fn all_text(&self) -> String {
        self.text_from(0)
    }

    /// [`all_text`](Self::all_text) from line `first` on.
    pub fn text_from(&self, first: usize) -> String {
        let mut out = String::new();
        for i in first..self.line_count() {
            let r = self.line(i).unwrap();
            if r.wrapped {
                // Its blanks are inside the line.
                out.push_str(&r.text_of(0..r.cells.len()));
            } else {
                out.push_str(&r.text());
                out.push('\n');
            }
        }
        out.trim_end_matches('\n').to_string() + "\n"
    }

    // ---- changing size ----------------------------------------------------------

    /// Resizes; see [`resize_tracking`](Self::resize_tracking).
    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.resize_tracking(cols, rows, &mut []);
    }

    /// Resizes.  The lines of the primary screen and the history are wrapped
    /// again to the new width; rows that no longer fit go to the history
    /// (the cursor stays on its text, or in the top row when that went
    /// there), and rows come back from it when there is room.  The alternate
    /// screen is cut or filled up: its program draws it again.  `places`
    /// (line of the history and primary screen, column) move with their text.
    pub fn resize_tracking(&mut self, cols: usize, rows: usize, places: &mut [(usize, usize)]) {
        let (cols, rows) = (cols.max(2), rows.max(1));
        if cols == self.cols && rows == self.rows {
            return;
        }
        let alt = self.alt;
        let (cursor, saved) = if alt {
            std::mem::swap(&mut self.grid, &mut self.other);
            (self.alt_cursor, self.other_saved)
        } else {
            (Some(self.cur), self.saved)
        };
        let history = self.scrollback.len();
        let place = |c: Option<Cursor>| {
            c.map_or((history, 0), |c| {
                (history + c.row, c.col + usize::from(c.pending_wrap))
            })
        };
        let mut points = vec![place(cursor), place(saved)];
        points.extend_from_slice(places);
        self.resize_primary(cols, rows, &mut points);
        places.copy_from_slice(&points[2..]);

        let history = self.scrollback.len();
        let put = |c: &mut Cursor, (line, col): (usize, usize)| {
            c.row = line.saturating_sub(history).min(rows - 1);
            c.col = col.min(cols - 1);
            c.pending_wrap = col >= cols;
        };
        let clamp = |c: &mut Cursor| {
            c.row = c.row.min(rows - 1);
            c.col = c.col.min(cols - 1);
            c.pending_wrap = false;
        };
        if alt {
            self.alt_cursor.iter_mut().for_each(|c| put(c, points[0]));
            self.other_saved.iter_mut().for_each(|c| put(c, points[1]));
            std::mem::swap(&mut self.grid, &mut self.other);
            self.cur.row -= cut_rows(&mut self.grid, rows, self.cur.row);
            self.grid.iter_mut().for_each(|r| r.fit(cols));
            self.grid
                .resize_with(rows, || Row::new(cols, &Cell::default()));
            clamp(&mut self.cur);
            self.saved.iter_mut().for_each(clamp);
        } else {
            put(&mut self.cur, points[0]);
            self.saved.iter_mut().for_each(|c| put(c, points[1]));
            // The alternate screen is cleared whenever it is shown.
            self.other = (0..rows)
                .map(|_| Row::new(cols, &Cell::default()))
                .collect();
            self.other_saved.iter_mut().for_each(clamp);
        }
        self.cols = cols;
        self.rows = rows;
        self.top = 0;
        self.bottom = rows - 1;
        self.tabs = (0..cols).map(|c| c % 8 == 0 && c > 0).collect();
        self.version += 1;
    }

    /// Resizes the primary screen (in `grid`) and the history, moving
    /// `points` with their text; the first one is the cursor.
    fn resize_primary(&mut self, cols: usize, rows: usize, points: &mut [(usize, usize)]) {
        let mut lines = std::mem::take(&mut self.scrollback);
        let mut screen = std::mem::take(&mut self.grid);
        // Where the screen starts in `lines`.
        let mut split = lines.len();
        // The blank rows below the text and the cursor go first.
        let written = screen.iter().rposition(|r| r.content() > 0);
        let used = written.unwrap_or(0).max(points[0].0 - split) + 1;
        let spare = screen.len() - used;
        screen.truncate(used);
        if cols == self.cols {
            lines.extend(screen);
        } else {
            let mut reflow = Reflow::new(cols, lines.len() + used, points);
            lines.into_iter().for_each(|r| reflow.push(r));
            if self.host_repaints {
                reflow.end_line(true);
            }
            split = reflow.next_row();
            screen.into_iter().for_each(|r| reflow.push(r));
            lines = reflow.finish(points);
            split = split.min(points[0].0);
        }
        let shown = lines.len() - split;
        if shown > rows {
            split += shown - rows;
        } else if !self.host_repaints {
            split -= (rows - shown).saturating_sub(spare).min(split);
        }
        self.grid = lines.split_off(split).into();
        self.grid.iter_mut().for_each(|r| r.fit(cols));
        self.grid
            .resize_with(rows, || Row::new(cols, &Cell::default()));
        lines.iter_mut().for_each(Row::trim);
        let evicted = lines.len().saturating_sub(self.max_scrollback);
        lines.drain(..evicted);
        self.dropped += evicted as u64;
        for p in points {
            *p = match p.0.checked_sub(evicted) {
                Some(line) => (line, p.1),
                None => (0, 0),
            };
        }
        self.scrollback = lines;
    }

    /// Forgets the scrollback.
    pub fn clear_scrollback(&mut self) {
        self.dropped += self.scrollback.len() as u64;
        self.scrollback.clear();
        self.version += 1;
    }

    /// Clears the scrollback and the screen except the cursor's row,
    /// which moves to the top (Clear Terminal).
    pub fn clear_keeping_cursor_line(&mut self) {
        self.clear_scrollback();
        if self.alt {
            return;
        }
        let keep = self.grid[self.cur.row].clone();
        let pen = Cell::default();
        for r in &mut self.grid {
            *r = Row::new(self.cols, &pen);
        }
        self.grid[0] = keep;
        self.cur.row = 0;
        self.version += 1;
    }

    /// `RIS`: everything back to the start state (the size and history stay).
    pub fn reset(&mut self) {
        let (c, r) = (self.cols, self.rows);
        let sb = std::mem::take(&mut self.scrollback);
        let (dropped, max) = (self.dropped, self.max_scrollback);
        let host_repaints = self.host_repaints;
        *self = Screen::new(c, r);
        self.scrollback = sb;
        self.dropped = dropped;
        self.max_scrollback = max;
        self.host_repaints = host_repaints;
        self.unlink_above(0);
        self.version += 1;
    }

    // ---- internals ------------------------------------------------------------------

    /// Appends a copy of `r`, as long as its content, to the scrollback;
    /// returns `r` for reuse.
    fn push_scrollback(&mut self, mut r: Row) -> Row {
        if self.max_scrollback == 0 {
            self.dropped += 1;
            return r;
        }
        self.scrollback.push_back(Row {
            cells: r.cells[..r.kept()].to_vec(),
            wrapped: r.wrapped,
            marks: r.marks.take(),
        });
        while self.scrollback.len() > self.max_scrollback {
            self.scrollback.pop_front();
            self.dropped += 1;
        }
        r
    }

    /// Scrolls the region `top..=bottom` up by `n` (the top rows go to
    /// the scrollback when the region is the whole primary screen).
    fn scroll_up(&mut self, n: usize) {
        let (top, bottom) = (self.top, self.bottom);
        let n = n.min(bottom - top + 1);
        let pen = self.cur.pen;
        for _ in 0..n {
            let mut r = self.grid.remove(top);
            if top == 0 && !self.alt {
                r = self.push_scrollback(r);
            }
            r.cells.clear();
            r.cells.resize(self.cols, Cell::blank(&pen));
            r.wrapped = false;
            r.marks = None;
            self.grid.insert(bottom, r);
        }
    }

    fn scroll_down(&mut self, n: usize) {
        let (top, bottom) = (self.top, self.bottom);
        let n = n.min(bottom - top + 1);
        let pen = self.cur.pen;
        for _ in 0..n {
            self.grid.remove(bottom);
            self.grid.insert(top, Row::new(self.cols, &pen));
        }
    }

    fn line_feed(&mut self) {
        self.cur.pending_wrap = false;
        if self.cur.row == self.bottom {
            self.scroll_up(1);
        } else if self.cur.row + 1 < self.rows {
            self.cur.row += 1;
        }
    }

    fn reverse_index(&mut self) {
        self.cur.pending_wrap = false;
        if self.cur.row == self.top {
            self.scroll_down(1);
        } else if self.cur.row > 0 {
            self.cur.row -= 1;
        }
    }

    fn graphics(&self) -> bool {
        if self.cur.shift_out {
            self.cur.g1_graphics
        } else {
            self.cur.g0_graphics
        }
    }

    fn put_char(&mut self, c: char) {
        let c = if self.graphics() { dec_graphics(c) } else { c };
        let w = match c.width() {
            Some(0) => return self.put_mark(c),
            Some(2) => 2,
            _ => 1,
        };
        if self.cur.pending_wrap && self.autowrap {
            self.grid[self.cur.row].wrapped = true;
            self.cur.col = 0;
            self.line_feed();
        }
        if w == 2 && self.cur.col + 1 >= self.cols {
            // No room for both halves: wrap first.
            if self.autowrap {
                self.grid[self.cur.row].cells[self.cur.col] = Cell {
                    bg: self.cur.pen.bg,
                    ..Cell::FILLER
                };
                self.grid[self.cur.row].wrapped = true;
                self.cur.col = 0;
                self.line_feed();
            } else {
                return;
            }
        }
        let cols = self.cols;
        let (row, col) = (self.cur.row, self.cur.col.min(cols - 1));
        if self.insert {
            let r = &mut self.grid[row].cells;
            for _ in 0..w {
                r.insert(col, Cell::default());
                r.pop();
            }
        }
        let pen = self.cur.pen;
        let cells = &mut self.grid[row].cells;
        // Overwriting half of a wide character blanks the other half.
        if cells[col].flags & attr::WIDE_SPACER != 0
            && col > 0
            && cells[col - 1].flags & attr::WIDE != 0
        {
            cells[col - 1] = Cell::blank(&pen);
        }
        if cells[col].flags & attr::WIDE != 0 && col + 1 < cols {
            cells[col + 1] = Cell::blank(&pen);
        }
        if w == 2 && col + 2 < cols && cells[col + 1].flags & attr::WIDE != 0 {
            cells[col + 2] = Cell::blank(&pen);
        }
        cells[col] = Cell {
            ch: c,
            flags: pen.flags | if w == 2 { attr::WIDE } else { 0 },
            ..pen
        };
        if w == 2 && col + 1 < cols {
            cells[col + 1] = Cell {
                ch: ' ',
                flags: pen.flags | attr::WIDE_SPACER,
                ..pen
            };
        }
        let next = col + w;
        if next >= cols {
            self.cur.col = cols - 1;
            self.cur.pending_wrap = true;
            // Whether the line goes on shows with the next character.
            self.grid[row].wrapped = false;
        } else {
            self.cur.col = next;
        }
        self.last_char = Some(c);
    }

    /// A character without a width of its own (a combining mark, a
    /// variation selector, a joiner) goes to the cell before the cursor;
    /// at the start of a row there is none, and it is dropped.
    fn put_mark(&mut self, c: char) {
        let before = if self.cur.pending_wrap {
            Some(self.cur.col)
        } else {
            self.cur.col.checked_sub(1)
        };
        let Some(mut col) = before else { return };
        let row = &mut self.grid[self.cur.row];
        if col > 0 && row.cells[col].flags & attr::WIDE_SPACER != 0 {
            col -= 1;
        }
        row.add_mark(col, c);
    }

    fn erase_cells(&mut self, row: usize, from: usize, to: usize) {
        let pen = self.cur.pen;
        let cells = &mut self.grid[row].cells;
        let to = to.min(cells.len());
        for c in cells.iter_mut().take(to).skip(from) {
            *c = Cell::blank(&pen);
        }
        if to >= self.cols {
            self.grid[row].wrapped = false;
            if from == 0 {
                self.unlink_above(row);
            }
        }
    }

    /// Row `row` is no longer the rest of the line above it.
    fn unlink_above(&mut self, row: usize) {
        if row > 0 {
            self.grid[row - 1].wrapped = false;
        } else if !self.alt
            && let Some(r) = self.scrollback.back_mut()
        {
            r.wrapped = false;
        }
    }

    /// Restores a saved cursor (DECRC), kept on screen and, in origin
    /// mode, inside the scroll region (which may have changed since).
    fn restore_cursor(&mut self, c: Cursor) {
        self.cur = c;
        let (lo, hi) = if c.origin {
            (self.top, self.bottom)
        } else {
            (0, self.rows - 1)
        };
        self.cur.row = c.row.clamp(lo, hi);
        self.cur.col = c.col.min(self.cols - 1);
    }

    fn goto(&mut self, row: usize, col: usize) {
        let (lo, hi) = if self.cur.origin {
            (self.top, self.bottom)
        } else {
            (0, self.rows - 1)
        };
        self.cur.row = (row + lo).clamp(lo, hi);
        self.cur.col = col.min(self.cols - 1);
        self.cur.pending_wrap = false;
    }

    fn set_alternate(&mut self, on: bool, save_cursor: bool, clear: bool) {
        if on == self.alt {
            return;
        }
        if on && save_cursor {
            self.alt_cursor = Some(self.cur);
        }
        std::mem::swap(&mut self.grid, &mut self.other);
        // DECSC/DECRC keep a cursor per screen.
        std::mem::swap(&mut self.saved, &mut self.other_saved);
        self.alt = on;
        if on && clear {
            let pen = Cell::default();
            for r in &mut self.grid {
                *r = Row::new(self.cols, &pen);
            }
        }
        self.top = 0;
        self.bottom = self.rows - 1;
        if !on
            && save_cursor
            && let Some(c) = self.alt_cursor.take()
        {
            self.restore_cursor(c);
        }
    }

    fn sgr(&mut self, params: &[Vec<u16>]) {
        let pen = &mut self.cur.pen;
        if params.is_empty() {
            *pen = Cell::default();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            let g = &params[i];
            let p = g.first().copied().unwrap_or(0);
            match p {
                0 => {
                    *pen = Cell {
                        ch: ' ',
                        ..Cell::default()
                    }
                }
                1 => pen.flags |= attr::BOLD,
                2 => pen.flags |= attr::DIM,
                3 => pen.flags |= attr::ITALIC,
                4 => {
                    // 4:0 is "no underline".
                    if g.get(1) == Some(&0) {
                        pen.flags &= !attr::UNDERLINE;
                    } else {
                        pen.flags |= attr::UNDERLINE;
                    }
                }
                5 | 6 => pen.flags |= attr::BLINK,
                7 => pen.flags |= attr::INVERSE,
                8 => pen.flags |= attr::HIDDEN,
                9 => pen.flags |= attr::STRIKE,
                21 => pen.flags |= attr::UNDERLINE,
                22 => pen.flags &= !(attr::BOLD | attr::DIM),
                23 => pen.flags &= !attr::ITALIC,
                24 => pen.flags &= !attr::UNDERLINE,
                25 => pen.flags &= !attr::BLINK,
                27 => pen.flags &= !attr::INVERSE,
                28 => pen.flags &= !attr::HIDDEN,
                29 => pen.flags &= !attr::STRIKE,
                30..=37 => pen.fg = TermColor::Indexed((p - 30) as u8),
                39 => pen.fg = TermColor::Default,
                40..=47 => pen.bg = TermColor::Indexed((p - 40) as u8),
                49 => pen.bg = TermColor::Default,
                90..=97 => pen.fg = TermColor::Indexed((p - 90 + 8) as u8),
                100..=107 => pen.bg = TermColor::Indexed((p - 100 + 8) as u8),
                38 | 48 | 58 => {
                    let (color, used) = if g.len() > 1 {
                        (extended_color(&g[1..]), 0)
                    } else {
                        extended_color_split(&params[i + 1..])
                    };
                    i += used;
                    if let Some(c) = color {
                        match p {
                            38 => pen.fg = c,
                            48 => pen.bg = c,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn set_mode(&mut self, params: &[Vec<u16>], private: bool, on: bool) {
        for g in params {
            let p = g.first().copied().unwrap_or(0);
            if !private {
                match p {
                    4 => self.insert = on,
                    20 => self.newline_mode = on,
                    _ => {}
                }
                continue;
            }
            match p {
                1 => self.app_cursor = on,
                3 => {
                    // DECCOLM: the size stays; the screen clears.
                    self.erase_display(2);
                    self.goto(0, 0);
                }
                6 => {
                    self.cur.origin = on;
                    self.goto(0, 0);
                }
                7 => self.autowrap = on,
                12 => self.cursor_blink = on,
                25 => self.cursor_visible = on,
                47 | 1047 => self.set_alternate(on, false, on),
                1048 => {
                    if on {
                        self.saved = Some(self.cur);
                    } else if let Some(c) = self.saved {
                        self.restore_cursor(c);
                    }
                }
                1049 => self.set_alternate(on, true, true),
                1000 => self.mouse = if on { MouseMode::Click } else { MouseMode::Off },
                1002 => self.mouse = if on { MouseMode::Drag } else { MouseMode::Off },
                1003 => {
                    self.mouse = if on {
                        MouseMode::Motion
                    } else {
                        MouseMode::Off
                    }
                }
                1004 => self.focus_events = on,
                1006 => self.mouse_sgr = on,
                2004 => self.bracketed_paste = on,
                _ => {}
            }
        }
    }

    fn erase_display(&mut self, mode: u16) {
        let (row, col) = (self.cur.row, self.cur.col);
        match mode {
            0 => {
                self.erase_cells(row, col, self.cols);
                for r in row + 1..self.rows {
                    self.erase_cells(r, 0, self.cols);
                }
            }
            1 => {
                for r in 0..row {
                    self.erase_cells(r, 0, self.cols);
                }
                self.erase_cells(row, 0, col + 1);
            }
            2 => {
                for r in 0..self.rows {
                    self.erase_cells(r, 0, self.cols);
                }
            }
            3 => self.clear_scrollback(),
            _ => {}
        }
    }

    fn report(&mut self, s: &str) {
        self.replies.extend_from_slice(s.as_bytes());
    }
}

/// `5;n` or `2;r;g;b` given as one `:` group (after the 38/48).
fn extended_color(v: &[u16]) -> Option<TermColor> {
    match v.first()? {
        5 => v.get(1).map(|&n| TermColor::Indexed(n.min(255) as u8)),
        2 => {
            // 38:2:<colourspace>:r:g:b, or 38:2:r:g:b.
            let rgb = if v.len() >= 5 { &v[2..5] } else { v.get(1..4)? };
            Some(TermColor::Rgb(
                rgb[0].min(255) as u8,
                rgb[1].min(255) as u8,
                rgb[2].min(255) as u8,
            ))
        }
        _ => None,
    }
}

/// `38;5;n` or `38;2;r;g;b` spread over `;` parameters: the color and how
/// many parameters it took.
fn extended_color_split(rest: &[Vec<u16>]) -> (Option<TermColor>, usize) {
    let v = |i: usize| rest.get(i).and_then(|g| g.first()).copied();
    match v(0) {
        Some(5) => (v(1).map(|n| TermColor::Indexed(n.min(255) as u8)), 2),
        Some(2) => match (v(1), v(2), v(3)) {
            (Some(r), Some(g), Some(b)) => (
                Some(TermColor::Rgb(
                    r.min(255) as u8,
                    g.min(255) as u8,
                    b.min(255) as u8,
                )),
                4,
            ),
            _ => (None, rest.len()),
        },
        _ => (None, 0),
    }
}

/// The DEC special graphics set (line drawing) for `c`.
fn dec_graphics(c: char) -> char {
    match c {
        '`' => '\u{25C6}',
        'a' => '\u{2592}',
        'f' => '\u{00B0}',
        'g' => '\u{00B1}',
        'j' => '\u{2518}',
        'k' => '\u{2510}',
        'l' => '\u{250C}',
        'm' => '\u{2514}',
        'n' => '\u{253C}',
        'o' => '\u{23BA}',
        'p' => '\u{23BB}',
        'q' => '\u{2500}',
        'r' => '\u{23BC}',
        's' => '\u{23BD}',
        't' => '\u{251C}',
        'u' => '\u{2524}',
        'v' => '\u{2534}',
        'w' => '\u{252C}',
        'x' => '\u{2502}',
        'y' => '\u{2264}',
        'z' => '\u{2265}',
        '{' => '\u{03C0}',
        '|' => '\u{2260}',
        '}' => '\u{00A3}',
        '~' => '\u{00B7}',
        c => c,
    }
}

impl Perform for Screen {
    fn print(&mut self, c: char) {
        self.put_char(c);
        self.version += 1;
    }

    fn execute(&mut self, b: u8) {
        match b {
            0x07 => self.bell = true,
            0x08 => {
                if self.cur.pending_wrap {
                    self.cur.pending_wrap = false;
                } else if self.cur.col > 0 {
                    self.cur.col -= 1;
                }
            }
            0x09 => {
                let mut c = self.cur.col + 1;
                while c < self.cols - 1 && !self.tabs[c] {
                    c += 1;
                }
                self.cur.col = c.min(self.cols - 1);
                self.cur.pending_wrap = false;
            }
            0x0A..=0x0C => {
                self.line_feed();
                if self.newline_mode {
                    self.cur.col = 0;
                }
            }
            0x0D => {
                self.cur.col = 0;
                self.cur.pending_wrap = false;
            }
            0x0E => self.cur.shift_out = true,
            0x0F => self.cur.shift_out = false,
            _ => {}
        }
        self.version += 1;
    }

    fn csi(&mut self, params: &[Vec<u16>], private: Option<u8>, inter: &[u8], action: char) {
        self.version += 1;
        let p = |i: usize, d: u16| param(params, i, d) as usize;
        if private == Some(b'?') {
            match action {
                'h' => self.set_mode(params, true, true),
                'l' => self.set_mode(params, true, false),
                'J' => self.erase_display(p(0, 0) as u16),
                'K' => {
                    let row = self.cur.row;
                    match p(0, 0) {
                        0 => self.erase_cells(row, self.cur.col, self.cols),
                        1 => self.erase_cells(row, 0, self.cur.col + 1),
                        _ => self.erase_cells(row, 0, self.cols),
                    }
                }
                'n' if p(0, 0) == 6 => {
                    let s = format!("\x1b[?{};{}R", self.cur.row + 1, self.cur.col + 1);
                    self.report(&s);
                }
                _ => {}
            }
            return;
        }
        if private == Some(b'>') {
            if action == 'c' {
                // Secondary DA: an xterm-like VT220.
                self.report("\x1b[>1;10;0c");
            }
            return;
        }
        if private.is_some() {
            return;
        }
        if inter == b" " && action == 'q' {
            let (shape, blink) = match p(0, 1) {
                0 | 1 => (CursorShape::Block, true),
                2 => (CursorShape::Block, false),
                3 => (CursorShape::Underline, true),
                4 => (CursorShape::Underline, false),
                5 => (CursorShape::Bar, true),
                _ => (CursorShape::Bar, false),
            };
            self.cursor_shape = shape;
            self.cursor_blink = blink;
            return;
        }
        if inter == b"!" && action == 'p' {
            // DECSTR soft reset.
            self.cur.pen = Cell::default();
            self.insert = false;
            self.cur.origin = false;
            self.autowrap = true;
            self.cursor_visible = true;
            self.top = 0;
            self.bottom = self.rows - 1;
            return;
        }
        if !inter.is_empty() {
            return;
        }
        let (row, col) = (self.cur.row, self.cur.col);
        match action {
            '@' => {
                let n = p(0, 1).min(self.cols - col);
                let pen = self.cur.pen;
                let r = &mut self.grid[row].cells;
                for _ in 0..n {
                    r.insert(col, Cell::blank(&pen));
                    r.pop();
                }
            }
            'A' => {
                let lo = if row >= self.top { self.top } else { 0 };
                self.cur.row = row.saturating_sub(p(0, 1)).max(lo);
                self.cur.pending_wrap = false;
            }
            'B' | 'e' => {
                let hi = if row <= self.bottom {
                    self.bottom
                } else {
                    self.rows - 1
                };
                self.cur.row = (row + p(0, 1)).min(hi);
                self.cur.pending_wrap = false;
            }
            'C' | 'a' => {
                self.cur.col = (col + p(0, 1)).min(self.cols - 1);
                self.cur.pending_wrap = false;
            }
            'D' => {
                self.cur.col = col.saturating_sub(p(0, 1));
                self.cur.pending_wrap = false;
            }
            'E' => {
                self.cur.row = (row + p(0, 1)).min(self.bottom.max(row));
                self.cur.col = 0;
                self.cur.pending_wrap = false;
            }
            'F' => {
                self.cur.row =
                    row.saturating_sub(p(0, 1))
                        .max(if row >= self.top { self.top } else { 0 });
                self.cur.col = 0;
                self.cur.pending_wrap = false;
            }
            'G' | '`' => {
                self.cur.col = (p(0, 1) - 1).min(self.cols - 1);
                self.cur.pending_wrap = false;
            }
            'H' | 'f' => self.goto(p(0, 1) - 1, p(1, 1) - 1),
            'I' => {
                for _ in 0..p(0, 1) {
                    self.execute(0x09);
                }
            }
            'J' => self.erase_display(p(0, 0) as u16),
            'K' => match p(0, 0) {
                0 => self.erase_cells(row, col, self.cols),
                1 => self.erase_cells(row, 0, col + 1),
                _ => self.erase_cells(row, 0, self.cols),
            },
            'L' | 'M' => {
                if row < self.top || row > self.bottom {
                    return;
                }
                let n = p(0, 1);
                let saved_top = self.top;
                self.top = row;
                if action == 'L' {
                    self.scroll_down(n);
                } else {
                    // Lines deleted inside the screen never reach history.
                    let alt = self.alt;
                    self.alt = true;
                    self.scroll_up(n);
                    self.alt = alt;
                }
                self.top = saved_top;
                self.cur.col = 0;
                self.cur.pending_wrap = false;
            }
            'P' => {
                let n = p(0, 1).min(self.cols - col);
                let pen = self.cur.pen;
                let r = &mut self.grid[row].cells;
                for _ in 0..n {
                    r.remove(col);
                    r.push(Cell::blank(&pen));
                }
            }
            // Scrolling up with SU sends lines to history only on a full
            // primary screen, like a line feed.
            'S' => self.scroll_up(p(0, 1)),
            'T' => self.scroll_down(p(0, 1)),
            'X' => {
                let n = p(0, 1);
                self.erase_cells(row, col, col + n);
            }
            'Z' => {
                let mut c = col;
                for _ in 0..p(0, 1) {
                    c = c.saturating_sub(1);
                    while c > 0 && !self.tabs[c] {
                        c -= 1;
                    }
                }
                self.cur.col = c;
            }
            'b' => {
                if let Some(ch) = self.last_char {
                    for _ in 0..p(0, 1).min(65535) {
                        self.put_char(ch);
                    }
                }
            }
            'c' => self.report("\x1b[?62;22c"),
            'd' => {
                let c = self.cur.col;
                self.goto(p(0, 1) - 1, c);
            }
            'g' => match p(0, 0) {
                0 => {
                    if col < self.tabs.len() {
                        self.tabs[col] = false;
                    }
                }
                3 => self.tabs.iter_mut().for_each(|t| *t = false),
                _ => {}
            },
            'h' => self.set_mode(params, false, true),
            'l' => self.set_mode(params, false, false),
            'm' => self.sgr(params),
            'n' => match p(0, 0) {
                5 => self.report("\x1b[0n"),
                6 => {
                    let r = if self.cur.origin {
                        self.cur.row.saturating_sub(self.top)
                    } else {
                        self.cur.row
                    };
                    let s = format!("\x1b[{};{}R", r + 1, self.cur.col.min(self.cols - 1) + 1);
                    self.report(&s);
                }
                _ => {}
            },
            'r' => {
                let top = p(0, 1) - 1;
                let bottom = (p(1, self.rows as u16) - 1).min(self.rows - 1);
                if top < bottom {
                    self.top = top;
                    self.bottom = bottom;
                    self.goto(0, 0);
                }
            }
            's' => self.saved = Some(self.cur),
            'u' => {
                if let Some(c) = self.saved {
                    self.restore_cursor(c);
                }
            }
            // Window operations: only the size in characters is reported.
            't' if p(0, 0) == 18 => {
                let s = format!("\x1b[8;{};{}t", self.rows, self.cols);
                self.report(&s);
            }
            _ => {}
        }
    }

    fn esc(&mut self, inter: &[u8], b: u8) {
        self.version += 1;
        match (inter, b) {
            ([], b'7') => self.saved = Some(self.cur),
            ([], b'8') => {
                if let Some(c) = self.saved {
                    self.restore_cursor(c);
                }
            }
            ([], b'D') => self.line_feed(),
            ([], b'E') => {
                self.line_feed();
                self.cur.col = 0;
            }
            ([], b'H') => {
                let c = self.cur.col;
                if c < self.tabs.len() {
                    self.tabs[c] = true;
                }
            }
            ([], b'M') => self.reverse_index(),
            ([], b'c') => self.reset(),
            ([], b'=') => self.app_keypad = true,
            ([], b'>') => self.app_keypad = false,
            ([b'('], c) => self.cur.g0_graphics = c == b'0',
            ([b')'], c) => self.cur.g1_graphics = c == b'0',
            ([b'#'], b'8') => {
                // DECALN: the screen full of E.
                for r in &mut self.grid {
                    for c in &mut r.cells {
                        *c = Cell {
                            ch: 'E',
                            ..Cell::default()
                        };
                    }
                }
            }
            _ => {}
        }
    }

    fn osc(&mut self, params: &[&[u8]]) {
        let Some(code) = params.first().and_then(|p| std::str::from_utf8(p).ok()) else {
            return;
        };
        let arg = |i: usize| {
            params
                .get(i)
                .map(|p| String::from_utf8_lossy(p).to_string())
                .unwrap_or_default()
        };
        match code {
            "0" | "2" => {
                self.title = params[1..]
                    .iter()
                    .map(|p| String::from_utf8_lossy(p).to_string())
                    .collect::<Vec<_>>()
                    .join(";");
                self.version += 1;
            }
            "4" => {
                let mut i = 1;
                while i + 1 < params.len() {
                    if let (Ok(n), Some(c)) = (arg(i).parse::<u8>(), parse_x_color(&arg(i + 1))) {
                        self.palette_overrides[n as usize] = Some(c);
                    }
                    i += 2;
                }
                self.version += 1;
            }
            "7" => {
                // file://host/path
                let u = arg(1);
                if let Some(rest) = u.strip_prefix("file://") {
                    let path = rest.find('/').map(|i| &rest[i..]).unwrap_or(rest);
                    self.cwd = Some(percent_decode(path));
                }
            }
            "9" if arg(1) == "9" => self.cwd = Some(arg(2).trim_matches('"').to_string()),
            _ => {}
        }
    }
}

/// `rgb:rr/gg/bb` or `#rrggbb`.
fn parse_x_color(s: &str) -> Option<(u8, u8, u8)> {
    if let Some(h) = s.strip_prefix('#') {
        if h.len() == 6 {
            let v = u32::from_str_radix(h, 16).ok()?;
            return Some(((v >> 16) as u8, (v >> 8) as u8, v as u8));
        }
        return None;
    }
    let rest = s.strip_prefix("rgb:")?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let comp = |p: &str| -> Option<u8> {
        let v = u32::from_str_radix(p, 16).ok()?;
        Some(match p.len() {
            1 => (v * 17) as u8,
            2 => v as u8,
            3 => (v >> 4) as u8,
            _ => (v >> 8) as u8,
        })
    };
    Some((comp(parts[0])?, comp(parts[1])?, comp(parts[2])?))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// The RGB of xterm color `n` (`base16`: the 16 ANSI colors).
pub fn xterm_color(n: u8, base16: &[(u8, u8, u8); 16]) -> (u8, u8, u8) {
    match n {
        0..=15 => base16[n as usize],
        16..=231 => {
            let i = n - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            (level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        _ => {
            let v = 8 + (n - 232) * 10;
            (v, v, v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::vt::Parser;
    use super::*;

    fn run(cols: usize, rows: usize, input: &str) -> Screen {
        let mut s = Screen::new(cols, rows);
        let mut p = Parser::new();
        p.advance(&mut s, input.as_bytes());
        s
    }

    #[test]
    fn text_wraps_and_scrolls_into_history() {
        let s = run(5, 2, "abcdefg\r\nxy\r\nz");
        assert_eq!(s.screen_text(), ["xy", "z"]);
        assert_eq!(s.scrollback_len(), 2);
        assert_eq!(s.all_text(), "abcdefg\nxy\nz\n");
        assert_eq!(s.cursor(), (1, 1));
    }

    #[test]
    fn cursor_moves_and_erases() {
        let s = run(10, 3, "hello\x1b[1;3HXY\x1b[2;1Hworld\x1b[1D\x1b[K");
        assert_eq!(s.screen_text(), ["heXYo", "worl", ""]);
        let s = run(10, 3, "abc\r\ndef\x1b[H\x1b[J");
        assert_eq!(s.screen_text(), ["", "", ""]);
        let s = run(10, 2, "abcdef\x1b[1;2H\x1b[2P\x1b[1@");
        assert_eq!(s.screen_text(), ["a def", ""]);
    }

    #[test]
    fn colours_and_attributes() {
        let s = run(
            10,
            1,
            "\x1b[1;31ma\x1b[38;5;200mb\x1b[38;2;1;2;3;48;5;4mc\x1b[0md\x1b[38:2::9:8:7me",
        );
        let r = s.row(0);
        assert_eq!(
            (r.cells[0].fg, r.cells[0].flags & attr::BOLD),
            (TermColor::Indexed(1), attr::BOLD)
        );
        assert_eq!(r.cells[1].fg, TermColor::Indexed(200));
        assert_eq!(
            (r.cells[2].fg, r.cells[2].bg),
            (TermColor::Rgb(1, 2, 3), TermColor::Indexed(4))
        );
        assert_eq!((r.cells[3].fg, r.cells[3].flags), (TermColor::Default, 0));
        assert_eq!(r.cells[4].fg, TermColor::Rgb(9, 8, 7));
    }

    #[test]
    fn alternate_screen_keeps_the_primary() {
        let mut s = run(10, 3, "shell$ vim");
        let mut p = Parser::new();
        p.advance(&mut s, b"\x1b[?1049h\x1b[Hfull screen");
        assert!(s.alternate());
        assert_eq!(s.screen_text()[0], "full scree");
        p.advance(&mut s, b"\x1b[?1049l");
        assert!(!s.alternate());
        assert_eq!(s.screen_text()[0], "shell$ vim");
        assert_eq!(s.cursor(), (0, 10 - 1));
    }

    #[test]
    fn scroll_region_and_line_insertion() {
        let s = run(4, 4, "1\r\n2\r\n3\r\n4\x1b[2;3r\x1b[3;1H\n");
        assert_eq!(s.screen_text(), ["1", "3", "", "4"]);
        assert_eq!(s.scrollback_len(), 0);
        let s = run(4, 3, "a\r\nb\r\nc\x1b[2;1H\x1b[L");
        assert_eq!(s.screen_text(), ["a", "", "b"]);
    }

    #[test]
    fn reports_go_back_to_the_program() {
        let s = run(10, 5, "\x1b[3;4H\x1b[6n\x1b[c");
        assert_eq!(String::from_utf8_lossy(&s.replies), "\x1b[3;4R\x1b[?62;22c");
    }

    #[test]
    fn modes_and_title() {
        let s = run(10, 2, "\x1b[?2004h\x1b[?1h\x1b[?25l\x1b]0;cargo build\x07");
        assert!(s.bracketed_paste && s.app_cursor && !s.cursor_visible);
        assert_eq!(s.title, "cargo build");
        let s = run(10, 2, "\x1b(0lqk\x1b(B");
        assert_eq!(s.screen_text()[0], "\u{250C}\u{2500}\u{2510}");
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let s = run(6, 2, "a\u{4e2d}b");
        assert_eq!(s.row(0).text(), "a\u{4e2d}b");
        assert_eq!(s.cursor(), (0, 4));
        assert!(s.row(0).cells[1].flags & attr::WIDE != 0);
    }

    #[test]
    fn marks_stay_with_their_character() {
        // A combining accent, a variation selector, a joiner after a wide
        // character, and an accent on the last column.
        let text = "e\u{301}x \u{2764}\u{fe0f} \u{1f469}\u{200d}\u{1f4bb}a\u{308}";
        let mut s = run(10, 2, text);
        assert_eq!(s.screen_text()[0], text);
        assert_eq!(s.row(0).cells[0].ch, 'e');
        assert_eq!(s.cursor(), (0, 9), "marks take no column");
        let mut p = Parser::new();
        // They move with their cell...
        p.advance(&mut s, b"\x1b[1;1H\x1b[@");
        assert!(s.screen_text()[0].starts_with(" e\u{301}x "));
        p.advance(&mut s, b"\x1b[P");
        assert!(s.screen_text()[0].starts_with("e\u{301}x "));
        // ... go to history with it, and go when it is overwritten.
        p.advance(&mut s, b"o\x1b[2;1He\xcc\x81\r\n\n");
        assert_eq!(
            s.line(0).unwrap().text(),
            format!("o{}", &text[3..text.len() - 3])
        );
        assert_eq!(s.line(1).unwrap().text(), "e\u{301}");
    }

    /// Heap and struct bytes of the history, per row.
    fn history_bytes_per_row(s: &Screen) -> usize {
        let cells: usize = s.scrollback.iter().map(|r| r.cells.capacity()).sum();
        std::mem::size_of::<Row>() + cells * std::mem::size_of::<Cell>() / s.scrollback.len().max(1)
    }

    #[test]
    fn history_rows_end_at_their_last_written_cell() {
        // Lines as a build prints them, on a screen 120 columns wide.
        let out: String = (0..600)
            .map(|i| match i % 4 {
                0 => format!("\x1b[1;32m   Compiling\x1b[0m serde_json v1.0.{i}\r\n"),
                1 => format!("  --> crates/ccl/src/extra/terminal/screen.rs:{i}:9\r\n"),
                2 => "\r\n".to_string(),
                _ => "     = note: `#[warn(unused_variables)]` on by default\r\n".to_string(),
            })
            .collect();
        let s = run(120, 24, &out);
        let bytes = history_bytes_per_row(&s);
        println!("history: {bytes} bytes a row");
        assert!(bytes <= 800, "{bytes} bytes a row");
        assert_eq!(s.line(2).unwrap().cells.len(), 0);
        assert_eq!(s.line(0).unwrap().text(), "   Compiling serde_json v1.0.0");
        assert!(s.line(0).unwrap().cells[3].flags & attr::BOLD != 0);
        // What shows past the text stays: a colored bar, underlined blanks.
        let s = run(20, 1, "a\x1b[44m\x1b[K\x1b[0m\r\nb\x1b[4m  \x1b[0m\r\n\n");
        assert_eq!(s.line(0).unwrap().cells.len(), 20);
        assert_eq!(s.line(1).unwrap().cells.len(), 3);
        // A wrapped row keeps its blanks: they are inside the line.
        let s = run(4, 1, "ab  cd\r\n");
        assert_eq!(s.line(0).unwrap().cells.len(), 4);
    }

    #[test]
    fn endless_marks_do_not_grow() {
        let mut s = run(4, 1, &format!("a{}", "\u{301}".repeat(10_000)));
        assert!(s.row(0).text().len() <= 1 + MAX_MARKS);
        let mut p = Parser::new();
        for _ in 0..1000 {
            p.advance(&mut s, "\rb\u{308}c\u{308}".as_bytes());
        }
        assert_eq!(s.row(0).text(), "b\u{308}c\u{308}");
        assert!(s.row(0).marks.as_ref().unwrap().0.len() <= 4);
        s.resize(6, 1);
        assert!(run(4, 1, "abcd").row(0).marks.is_none());
    }

    #[test]
    fn resize_moves_rows_to_and_from_history() {
        let mut s = run(10, 4, "1\r\n2\r\n3\r\n4");
        s.resize(10, 2);
        assert_eq!(s.screen_text(), ["3", "4"]);
        assert_eq!(s.scrollback_len(), 2);
        s.resize(10, 4);
        assert_eq!(s.screen_text(), ["1", "2", "3", "4"]);
        assert_eq!(s.cursor(), (3, 1));
        s.resize(3, 4);
        assert_eq!(s.cols(), 3);
    }

    fn feed(s: &mut Screen, input: &str) {
        Parser::new().advance(s, input.as_bytes());
    }

    /// The character before the cursor.
    fn before_cursor(s: &Screen) -> char {
        let c = s.cur.col + usize::from(s.cur.pending_wrap);
        s.row(s.cur.row).cells[c - 1].ch
    }

    #[test]
    fn narrowing_and_widening_keeps_every_line() {
        let text = "a long first line\r\nshort\r\n\r\nanother long line here\r\n$ cargo";
        let mut s = run(24, 5, text);
        let before = s.all_text();
        for cols in [7, 3, 2, 11, 40, 24] {
            s.resize(cols, 5);
            assert_eq!(s.all_text(), before, "at {cols} columns");
            assert_eq!(before_cursor(&s), 'o', "at {cols} columns");
            assert!(s.grid.iter().all(|r| r.cells.len() == cols));
        }
        assert_eq!(
            s.screen_text(),
            [
                "a long first line",
                "short",
                "",
                "another long line here",
                "$ cargo"
            ]
        );
        feed(&mut s, " build");
        assert!(s.all_text().ends_with("$ cargo build\n"));
    }

    #[test]
    fn reflow_keeps_styles_wide_characters_and_marks() {
        let mut s = run(8, 2, "ab\x1b[31m\u{4e2d}\u{4e2d}\x1b[0me\u{301}z");
        let before = s.all_text();
        s.resize(3, 2);
        // A wide character that does not fit goes to the next row whole.
        assert_eq!(s.all_text(), before);
        let rows: Vec<String> = (0..4).map(|i| s.line(i).unwrap().text()).collect();
        assert_eq!(rows, ["ab", "\u{4e2d}", "\u{4e2d}e\u{301}", "z"]);
        assert_eq!(s.line(1).unwrap().cells[0].fg, TermColor::Indexed(1));
        s.resize(8, 2);
        assert_eq!(s.screen_text()[0], "ab\u{4e2d}\u{4e2d}e\u{301}z");
    }

    #[test]
    fn the_cursor_stays_on_its_text() {
        // After the blank of a prompt, in the middle of a line, at the margin.
        let mut s = run(10, 3, "0123456789ab\r\n$ ");
        s.resize(5, 3);
        assert_eq!((s.screen_text()[2].as_str(), s.cursor()), ("$", (2, 2)));
        let mut s = run(10, 3, "0123456789ab\x1b[1;7H");
        s.resize(5, 4);
        assert_eq!(s.cursor(), (1, 1));
        feed(&mut s, "X");
        assert_eq!(s.screen_text(), ["01234", "5X789", "ab", ""]);
        let mut s = run(10, 3, "hello");
        s.resize(5, 3);
        feed(&mut s, "!");
        assert_eq!(s.screen_text(), ["hello", "!", ""]);
        assert_eq!(s.all_text(), "hello!\n");
    }

    #[test]
    fn the_primary_screen_reflows_under_the_alternate_one() {
        let mut s = run(10, 3, "one\r\ntwo three\r\n$ vim");
        feed(&mut s, "\x1b[?1049h\x1b[H0123456789\r\nstatus");
        s.resize(5, 2);
        assert_eq!(s.screen_text(), ["01234", "statu"], "cut, not wrapped");
        feed(&mut s, "\x1b[?1049l");
        assert_eq!(s.all_text(), "one\ntwo three\n$ vim\n");
        assert_eq!(before_cursor(&s), 'm');
    }

    #[test]
    fn a_cleared_screen_does_not_join_the_history() {
        // The long line's first half is history when the rest is erased.
        let mut s = run(4, 2, "aaaabbbb\r\nx\x1b[H\x1b[2J$ ");
        assert_eq!(s.line(0).unwrap().text(), "aaaa");
        s.resize(12, 2);
        assert_eq!(s.all_text(), "aaaa\n$\n");
        assert_eq!(s.cursor(), (0, 2));
    }

    /// What ConPTY sends after a resize: its screen, top left to bottom, each
    /// row ended by an erase, rows of one line run on.
    fn conpty_repaint(rows: &[(&str, bool)], cursor: (usize, usize)) -> String {
        let mut s = String::from("\x1b[?25l\x1b[H");
        for (i, (text, wrapped)) in rows.iter().enumerate() {
            s.push_str(text);
            if !wrapped {
                s.push_str("\x1b[K");
                if i + 1 < rows.len() {
                    s.push_str("\r\n");
                }
            }
        }
        s + &format!("\x1b[{};{}H\x1b[?25h", cursor.0 + 1, cursor.1 + 1)
    }

    #[test]
    fn a_host_that_repaints_after_a_resize_duplicates_nothing() {
        let mut s = Screen::new(10, 4);
        s.host_repaints = true;
        feed(
            &mut s,
            "first\r\n0123456789abcdefgh\r\nC:\\>dir\r\nfile\r\nC:\\>",
        );
        let text = "first\n0123456789abcdefgh\nC:\\>dir\nfile\nC:\\>\n";
        assert_eq!(s.all_text(), text);
        // Narrower: the host wraps its own four rows again and shows the last
        // four of them, as this screen does.
        s.resize(6, 4);
        assert_eq!(s.screen_text(), ["C:\\>di", "r", "file", "C:\\>"]);
        let rows = [
            ("C:\\>di", true),
            ("r", false),
            ("file", false),
            ("C:\\>", false),
        ];
        feed(&mut s, &conpty_repaint(&rows, (3, 4)));
        assert_eq!(s.all_text(), text, "after the narrow repaint");
        // Wider, then taller: the host has blank rows below its text.
        let rows = [("C:\\>dir", false), ("file", false), ("C:\\>", false)];
        for height in [4, 8] {
            s.resize(20, height);
            let mut rows = rows.to_vec();
            rows.resize(height, ("", false));
            feed(&mut s, &conpty_repaint(&rows, (2, 4)));
            assert_eq!(s.all_text(), text, "after the repaint of {height} rows");
            assert_eq!(s.cursor(), (2, 4));
        }
    }

    #[test]
    fn a_line_half_in_history_survives_the_hosts_repaint() {
        // The host only knows the rest of the line, as a line of its own.
        let mut s = Screen::new(10, 2);
        s.host_repaints = true;
        feed(&mut s, "0123456789abcdefgh\r\n>");
        for cols in [20, 9, 30] {
            s.resize(cols, 2);
            let rows = [("abcdefgh", false), (">", false)];
            feed(&mut s, &conpty_repaint(&rows, (1, 1)));
            assert_eq!(s.all_text(), "0123456789abcdefgh\n>\n", "at {cols} columns");
        }
    }

    #[test]
    fn a_full_history_reflows_quickly() {
        let line = "the quick brown fox jumps over the lazy dog, again and again. ".repeat(3);
        let mut s = run(200, 50, &format!("{line}\r\n").repeat(12_000));
        assert_eq!(s.scrollback_len(), 10_000);
        let start = std::time::Instant::now();
        s.resize(90, 50);
        s.resize(200, 50);
        let took = start.elapsed();
        println!("10,000 lines of 186 characters, twice: {took:?}");
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    }

    #[test]
    fn clearing_keeps_the_prompt_line() {
        let mut s = run(10, 3, "a\r\nb\r\nc\r\nd\r\n$ ls");
        assert_eq!(s.scrollback_len(), 2);
        s.clear_keeping_cursor_line();
        assert_eq!(s.screen_text(), ["$ ls", "", ""]);
        assert_eq!((s.scrollback_len(), s.cursor()), (0, (0, 4)));
    }

    #[test]
    fn xterm_256_palette_maps_the_cube_and_the_grey_ramp() {
        let base = [(0, 0, 0); 16];
        assert_eq!(xterm_color(16, &base), (0, 0, 0));
        assert_eq!(xterm_color(231, &base), (255, 255, 255));
        assert_eq!(xterm_color(232, &base), (8, 8, 8));
    }
}
