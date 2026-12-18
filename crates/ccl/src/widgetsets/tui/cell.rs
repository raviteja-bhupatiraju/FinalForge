//! The cell grid and the way it reaches a terminal: cells (character, colors,
//! attributes), a grid of them, terminal capabilities, and the encoder that
//! turns the difference between two grids into the fewest VT sequences.

use unicode_width::UnicodeWidthChar;

use super::features::{self, Features, ImageRung};

/// A 24-bit color.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Perceived brightness, 0 to 255.
    pub fn lum(self) -> u32 {
        (299 * self.0 as u32 + 587 * self.1 as u32 + 114 * self.2 as u32) / 1000
    }
    /// `self` moved `t` (0 to 1) of the way to `other`.
    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let f = |a: u8, b: u8| {
            (a as f32 + (b as f32 - a as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgb(f(self.0, other.0), f(self.1, other.1), f(self.2, other.2))
    }
    /// Every channel times `f` (a shadow, the dimmed windows behind a dialog).
    pub fn dim(self, f: f32) -> Rgb {
        let g = |a: u8| (a as f32 * f).round().clamp(0.0, 255.0) as u8;
        Rgb(g(self.0), g(self.1), g(self.2))
    }
}

/// Cell attributes.
pub mod attr {
    pub const BOLD: u8 = 1;
    pub const DIM: u8 = 2;
    pub const ITALIC: u8 = 4;
    pub const UNDERLINE: u8 = 8;
    pub const REVERSE: u8 = 16;
    pub const STRIKE: u8 = 32;
    /// A curly underline in the foreground color (a squiggle: errors, spelling).
    pub const CURLY: u8 = 64;
}

/// One character cell.  `width` is 1 for a character, 2 for the first half of a wide one and 0 for its second
/// half (which is not written).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    pub bg: Rgb,
    pub attrs: u8,
    pub width: u8,
    /// A hyperlink: 1 + the index in [`Grid::links`] (0: none).
    pub link: u16,
    /// The color of a curly underline (`attr::CURLY`); the foreground when `None`.
    pub ul: Option<Rgb>,
}

/// An image shown by a pixel protocol over some cells.
#[derive(Clone, PartialEq, Debug)]
pub struct PlacedImage {
    pub col: i32,
    pub row: i32,
    pub cols: i32,
    pub rows: i32,
    /// The pixels for the protocol (scaled to the cells for sixel, as made for kitty).
    pub image: crate::graphics::Image,
}

impl Cell {
    pub fn blank(fg: Rgb, bg: Rgb) -> Cell {
        Cell {
            ch: ' ',
            fg,
            bg,
            attrs: 0,
            width: 1,
            link: 0,
            ul: None,
        }
    }
}

/// The columns a character takes (0: combining, not shown by itself).
pub fn char_width(c: char) -> usize {
    if c == '\t' { 1 } else { c.width().unwrap_or(0) }
}

/// The columns `text` takes.
pub fn text_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// A rectangle of cells.
#[derive(Clone, PartialEq, Debug)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    /// The targets of the hyperlinks.
    pub links: Vec<String>,
    /// Images for a pixel protocol, over the cells.
    pub images: Vec<PlacedImage>,
}

impl Grid {
    pub fn new(cols: usize, rows: usize, fill: Cell) -> Grid {
        Grid {
            cols,
            rows,
            cells: vec![fill; cols * rows],
            links: Vec::new(),
            images: Vec::new(),
        }
    }
    /// The id of hyperlink `url` (added when new).
    pub fn link_id(&mut self, url: &str) -> u16 {
        match self.links.iter().position(|u| u == url) {
            Some(i) => i as u16 + 1,
            None => {
                self.links.push(url.to_string());
                self.links.len() as u16
            }
        }
    }
    pub fn at(&self, col: usize, row: usize) -> &Cell {
        &self.cells[row * self.cols + col]
    }
    pub fn get(&self, col: i32, row: i32) -> Option<&Cell> {
        (col >= 0 && row >= 0 && (col as usize) < self.cols && (row as usize) < self.rows)
            .then(|| &self.cells[row as usize * self.cols + col as usize])
    }
    pub fn get_mut(&mut self, col: i32, row: i32) -> Option<&mut Cell> {
        (col >= 0 && row >= 0 && (col as usize) < self.cols && (row as usize) < self.rows)
            .then(|| &mut self.cells[row as usize * self.cols + col as usize])
    }
    pub fn fill(&mut self, cell: Cell) {
        self.cells.iter_mut().for_each(|c| *c = cell);
    }
    /// A wide character is half overwritten: its other half becomes a blank.
    fn heal(&mut self, col: i32, row: i32) {
        let Some(c) = self.get(col, row).copied() else {
            return;
        };
        if c.width == 0
            && let Some(lead) = self.get_mut(col - 1, row)
        {
            lead.ch = ' ';
            lead.width = 1;
        } else if c.width == 2
            && let Some(tail) = self.get_mut(col + 1, row)
        {
            tail.ch = ' ';
            tail.width = 1;
        }
    }
    /// Puts `ch` at `(col, row)` in `fg` with `attrs`, leaving the background.  Wide characters take two cells.
    pub fn put(&mut self, col: i32, row: i32, ch: char, fg: Rgb, attrs: u8) {
        let w = char_width(ch);
        if w == 0 || self.get(col, row).is_none() {
            return;
        }
        if w == 2 && self.get(col + 1, row).is_none() {
            // No room for the second half: a blank.
            return self.put(col, row, ' ', fg, attrs);
        }
        self.heal(col, row);
        if w == 2 {
            self.heal(col + 1, row);
        }
        let c = self.get_mut(col, row).unwrap();
        *c = Cell {
            ch,
            fg,
            bg: c.bg,
            attrs,
            width: w as u8,
            link: 0,
            ul: None,
        };
        if w == 2 {
            let bg = self.get(col, row).unwrap().bg;
            *self.get_mut(col + 1, row).unwrap() = Cell {
                ch: ' ',
                fg,
                bg,
                attrs,
                width: 0,
                link: 0,
                ul: None,
            };
        }
    }
    /// Copies `src` onto this grid with its top-left corner at `(col, row)`.
    pub fn blit(&mut self, src: &Grid, col: i32, row: i32) {
        for r in 0..src.rows as i32 {
            for c in 0..src.cols as i32 {
                let mut cell = *src.at(c as usize, r as usize);
                if cell.link != 0 {
                    let url = src.links[cell.link as usize - 1].clone();
                    cell.link = self.link_id(&url);
                }
                let (dc, dr) = (col + c, row + r);
                if self.get(dc, dr).is_none() {
                    continue;
                }
                // Not through `put`: the source already holds whole characters; only the seams are healed.
                self.heal(dc, dr);
                *self.get_mut(dc, dr).unwrap() = cell;
            }
        }
        for im in &src.images {
            let mut im = im.clone();
            im.col += col;
            im.row += row;
            self.images.push(im);
        }
        // A wide character cut by the grid's edge.
        for r in 0..src.rows as i32 {
            let last = col + src.cols as i32 - 1;
            if let Some(c) = self.get_mut(last, row + r)
                && c.width == 2
            {
                c.ch = ' ';
                c.width = 1;
            }
            if let Some(c) = self.get_mut(col, row + r)
                && c.width == 0
            {
                c.ch = ' ';
                c.width = 1;
            }
        }
    }
    /// Darkens a rectangle (a shadow, or the windows behind a modal one).
    pub fn dim_rect(&mut self, col: i32, row: i32, cols: i32, rows: i32, f: f32) {
        for r in row..row + rows {
            for c in col..col + cols {
                if let Some(cell) = self.get_mut(c, r) {
                    cell.fg = cell.fg.dim(f);
                    cell.bg = cell.bg.dim(f);
                }
            }
        }
    }
    /// The text of row `row`, trailing blanks cut.
    pub fn row_text(&self, row: usize) -> String {
        let mut s = String::new();
        for c in 0..self.cols {
            let cell = self.at(c, row);
            if cell.width != 0 {
                s.push(cell.ch);
            }
        }
        s.trim_end().to_string()
    }
    /// The whole grid as text, one line per row.
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|r| self.row_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

// ----- capabilities -----

/// How many colors the terminal shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorDepth {
    True,
    Ansi256,
    Ansi16,
    /// Eight colors (`TERM=ansi`, `CCL_TUI_COLORS=8`): no bright ones.
    Ansi8,
    /// `NO_COLOR`, a dumb terminal: no colors; dark cells are shown in reverse video.
    Mono,
}

/// What the terminal can do, from the environment.
#[derive(Clone, Debug)]
pub struct Caps {
    pub depth: ColorDepth,
    /// Synchronized output (`CSI ? 2026 h`): a frame appears at once.
    pub sync: bool,
    /// Box-drawing characters; else `+-|`.
    pub unicode: bool,
    /// The terminal accepts the clipboard through `OSC 52`.
    pub osc52: bool,
}

impl Caps {
    /// From the process environment.
    pub fn detect() -> Caps {
        Caps::from_env(|k| std::env::var(k).ok(), cfg!(windows))
    }

    /// From an environment given as a function (for tests).
    pub fn from_env(env: impl Fn(&str) -> Option<String>, windows: bool) -> Caps {
        let get = |k: &str| env(k).unwrap_or_default();
        let term = get("TERM");
        let colorterm = get("COLORTERM").to_ascii_lowercase();
        let program = get("TERM_PROGRAM");
        let dumb = term == "dumb";
        let no_color = env("NO_COLOR").is_some_and(|v| !v.is_empty());
        let truecolor = colorterm.contains("truecolor")
            || colorterm.contains("24bit")
            || term.contains("direct")
            || term.contains("truecolor")
            || env("WT_SESSION").is_some()
            || ["vscode", "iTerm.app", "WezTerm", "ghostty", "Hyper"].contains(&program.as_str())
            || env("KITTY_WINDOW_ID").is_some()
            || env("ALACRITTY_LOG").is_some()
            // Windows 10 and later consoles take 24-bit color.
            || windows && term.is_empty();
        let depth = if no_color || dumb {
            ColorDepth::Mono
        } else if let Some(d) = env("CCL_TUI_COLORS").and_then(|v| match v.trim() {
            "24" | "true" | "truecolor" => Some(ColorDepth::True),
            "256" => Some(ColorDepth::Ansi256),
            "16" => Some(ColorDepth::Ansi16),
            "8" => Some(ColorDepth::Ansi8),
            "0" | "none" | "mono" => Some(ColorDepth::Mono),
            _ => None,
        }) {
            d
        } else if truecolor {
            ColorDepth::True
        } else if !(term.ends_with("-16color")
            || term.ends_with("-8color")
            || term.ends_with("-mono"))
            && (term.contains("256color")
                || term.starts_with("xterm")
                || term.starts_with("screen")
                || term.starts_with("tmux")
                || term.starts_with("rxvt")
                || windows)
        {
            ColorDepth::Ansi256
        } else if term.ends_with("-16color") || term.ends_with("+16color") {
            ColorDepth::Ansi16
        } else if term.ends_with("-8color") || term.ends_with("+8color") {
            ColorDepth::Ansi8
        } else if term.ends_with("-mono") {
            ColorDepth::Mono
        } else if term == "ansi" || term == "cons25" || term == "pcansi" || term == "xterm-basic" {
            ColorDepth::Ansi8
        } else if term.starts_with("vt") && term[2..].starts_with(|c: char| c.is_ascii_digit())
            || term == "vt52"
        {
            // A VT100 or VT220 has no colors.
            ColorDepth::Mono
        } else if term == "linux" || term.is_empty() {
            ColorDepth::Ansi16
        } else {
            ColorDepth::Ansi256
        };
        let sync = env("CCL_TUI_SYNC").map_or(!dumb && term != "linux", |v| v != "0");
        // Unicode: the locale says so (a terminal in a "C" or Latin-1 locale shows ASCII), `CCL_TUI_UNICODE=1` forces it.
        let utf8 = windows
            || env("CCL_TUI_UNICODE").is_some_and(|v| v != "0")
            || super::term_compat::locale_is_utf8(&env);
        let unicode = !(env("CCL_TUI_ASCII").is_some_and(|v| v != "0") || dumb || !utf8);
        let osc52 = env("CCL_TUI_OSC52").map_or(!dumb && term != "linux", |v| v != "0");
        Caps {
            depth,
            sync,
            unicode,
            osc52,
        }
    }
}

/// The 16 ANSI colors as most terminals show them (xterm).
const ANSI16: [Rgb; 16] = [
    Rgb(0, 0, 0),
    Rgb(205, 0, 0),
    Rgb(0, 205, 0),
    Rgb(205, 205, 0),
    Rgb(0, 0, 238),
    Rgb(205, 0, 205),
    Rgb(0, 205, 205),
    Rgb(229, 229, 229),
    Rgb(127, 127, 127),
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(255, 255, 0),
    Rgb(92, 92, 255),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 255, 255),
];

fn dist(a: Rgb, b: Rgb) -> i32 {
    let (dr, dg, db) = (
        a.0 as i32 - b.0 as i32,
        a.1 as i32 - b.1 as i32,
        a.2 as i32 - b.2 as i32,
    );
    // Weighted: the eye sees green best.
    2 * dr * dr + 4 * dg * dg + 3 * db * db
}

/// The index (0 to 15) of the ANSI color nearest to `c`.
pub fn nearest16(c: Rgb) -> u8 {
    (0..16).min_by_key(|i| dist(c, ANSI16[*i])).unwrap_or(0) as u8
}

/// The index (16 to 255) of the xterm 6x6x6 cube or gray ramp color nearest to `c`.
pub fn nearest256(c: Rgb) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let near = |v: u8| {
        (0..6)
            .min_by_key(|i| (LEVELS[*i] as i32 - v as i32).abs())
            .unwrap_or(0)
    };
    let (r, g, b) = (near(c.0), near(c.1), near(c.2));
    let cube = Rgb(LEVELS[r], LEVELS[g], LEVELS[b]);
    let gray_i = (((c.0 as i32 + c.1 as i32 + c.2 as i32) / 3 - 8 + 5) / 10).clamp(0, 23);
    let gv = (8 + 10 * gray_i) as u8;
    let gray = Rgb(gv, gv, gv);
    if dist(c, gray) < dist(c, cube) {
        232 + gray_i as u8
    } else {
        (16 + 36 * r + 6 * g + b) as u8
    }
}

/// How the cursor looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

/// Where the terminal's cursor goes (a text field's caret).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CursorState {
    pub col: usize,
    pub row: usize,
    pub shape: CursorShape,
}

/// Writes frames as the difference to the last one.
pub struct Encoder {
    caps: Caps,
    prev: Option<Grid>,
    cursor_shown: bool,
    shape: Option<CursorShape>,
    last_cursor: Option<CursorState>,
    features: Features,
}

impl Encoder {
    pub fn new(caps: Caps) -> Encoder {
        Encoder {
            caps,
            prev: None,
            cursor_shown: false,
            shape: None,
            last_cursor: None,
            features: Features::none(),
        }
    }

    pub fn caps(&self) -> &Caps {
        &self.caps
    }

    pub fn set_features(&mut self, f: Features) {
        self.features = f;
        self.invalidate();
    }

    pub fn features(&self) -> &Features {
        &self.features
    }

    /// Changes the color depth; the next frame is written whole.
    pub fn set_depth(&mut self, depth: ColorDepth) {
        self.caps.depth = depth;
        self.invalidate();
    }

    /// The next frame is written whole (the screen was lost: a resize, a suspend).
    pub fn invalidate(&mut self) {
        self.prev = None;
        self.last_cursor = None;
    }

    /// Appends the VT sequences that turn the last frame into `grid`, and place the cursor.
    pub fn frame(&mut self, grid: &Grid, cursor: Option<CursorState>, out: &mut Vec<u8>) {
        let full = self
            .prev
            .as_ref()
            .is_none_or(|p| p.cols != grid.cols || p.rows != grid.rows);
        let mut body: Vec<u8> = Vec::with_capacity(1024);
        let mut pen = Pen::default();
        let mut pos: Option<(usize, usize)> = None;
        if full {
            // Home, and clear what the old size left.
            body.extend_from_slice(b"\x1b[0m\x1b[2J");
            pen.reset();
            pos = None;
        }
        for r in 0..grid.rows {
            let mut c = 0;
            while c < grid.cols {
                let cell = *grid.at(c, r);
                let same = !full && self.prev.as_ref().is_some_and(|p| *p.at(c, r) == cell);
                if same || cell.width == 0 {
                    c += 1;
                    continue;
                }
                // Reach (c, r): by what is already there when it is near, else by moving.
                match pos {
                    Some((pc, pr)) if pr == r && pc <= c && c - pc <= 4 => {
                        for k in pc..c {
                            let gap = *grid.at(k, r);
                            if gap.width != 0 {
                                self.put_cell(&mut body, &mut pen, gap, &grid.links);
                            }
                        }
                    }
                    Some((pc, pr)) if pc == c && pr == r => {}
                    _ => {
                        body.extend_from_slice(format!("\x1b[{};{}H", r + 1, c + 1).as_bytes());
                    }
                }
                self.put_cell(&mut body, &mut pen, cell, &grid.links);
                c += cell.width.max(1) as usize;
                pos = Some((c, r));
                // The cursor is at the right edge: where it is then depends on the terminal.
                if c >= grid.cols {
                    pos = None;
                }
            }
        }
        let rung = self.features.image_rung();
        let pixel = matches!(
            rung,
            ImageRung::Kitty | ImageRung::Sixel | ImageRung::Iterm2
        ) && (!grid.images.is_empty()
            || self.prev.as_ref().is_some_and(|p| !p.images.is_empty()));
        let images_changed =
            pixel && (full || self.prev.as_ref().is_none_or(|p| p.images != grid.images));
        let resend = images_changed || (pixel && rung == ImageRung::Sixel && !body.is_empty());
        if pen.link != 0 {
            body.extend_from_slice(&features::osc8(None));
        }
        if body.is_empty() && !resend && self.last_cursor == cursor {
            self.prev = Some(grid.clone());
            return;
        }
        if self.caps.sync && (!body.is_empty() || resend) {
            out.extend_from_slice(b"[?2026h");
        }
        if self.cursor_shown && !body.is_empty() {
            out.extend_from_slice(b"[?25l");
            self.cursor_shown = false;
        }
        out.extend_from_slice(&body);
        if !body.is_empty() {
            out.extend_from_slice(b"[0m");
        }
        if resend {
            if rung == ImageRung::Kitty {
                out.extend_from_slice(&features::kitty_delete_all());
            }
            for (i, im) in grid.images.iter().enumerate() {
                out.extend_from_slice(format!("[{};{}H", im.row + 1, im.col + 1).as_bytes());
                match rung {
                    ImageRung::Kitty => out.extend_from_slice(&features::kitty_image(
                        &im.image,
                        im.cols,
                        im.rows,
                        i as u32 + 1,
                    )),
                    ImageRung::Iterm2 => out.extend_from_slice(&features::iterm2_image(
                        &features::png_bytes(&im.image),
                        im.cols,
                        im.rows,
                    )),
                    _ => out.extend_from_slice(&features::sixel_image(&im.image)),
                }
            }
        }
        match cursor {
            Some(cs) => {
                if self.shape != Some(cs.shape) {
                    let n = match cs.shape {
                        CursorShape::Block => 1,
                        CursorShape::Underline => 3,
                        CursorShape::Bar => 5,
                    };
                    out.extend_from_slice(format!("[{n} q").as_bytes());
                    self.shape = Some(cs.shape);
                }
                out.extend_from_slice(format!("[{};{}H", cs.row + 1, cs.col + 1).as_bytes());
                if !self.cursor_shown {
                    out.extend_from_slice(b"[?25h");
                    self.cursor_shown = true;
                }
            }
            None => {
                if self.cursor_shown {
                    out.extend_from_slice(b"[?25l");
                    self.cursor_shown = false;
                }
            }
        }
        if self.caps.sync && (!body.is_empty() || resend) {
            out.extend_from_slice(b"[?2026l");
        }
        self.last_cursor = cursor;
        self.prev = Some(grid.clone());
    }

    fn put_cell(&self, out: &mut Vec<u8>, pen: &mut Pen, cell: Cell, links: &[String]) {
        let (mut fg, mut bg, mut attrs) = (cell.fg, cell.bg, cell.attrs);
        if self.caps.depth == ColorDepth::Mono {
            // No colors: what is dark is shown reversed.
            if bg.lum() < 110 {
                attrs |= attr::REVERSE;
            }
            fg = Rgb(0, 0, 0);
            bg = Rgb(255, 255, 255);
        }
        let want = (fg, bg, attrs);
        let ul_changed = attrs & attr::CURLY != 0 && pen.ul != cell.ul;
        pen.ul = cell.ul;
        if pen.cur != Some(want) || ul_changed {
            let mut sgr: Vec<String> = Vec::new();
            let removed = pen.cur.is_some_and(|(_, _, a)| a & !attrs != 0);
            let (mut set_fg, mut set_bg, mut set_attrs) = (true, true, attrs);
            if let Some((cf, cb, ca)) = pen.cur {
                if removed {
                    sgr.push("0".into());
                } else {
                    set_fg = cf != fg;
                    set_bg = cb != bg;
                    set_attrs = attrs & !ca;
                }
            } else {
                sgr.push("0".into());
            }
            if set_attrs & attr::CURLY != 0 || ul_changed {
                if self.features.styled_underline {
                    sgr.push("4:3".into());
                    let u = pen.ul.unwrap_or(fg);
                    sgr.push(format!("58:2::{}:{}:{}", u.0, u.1, u.2));
                } else {
                    sgr.push("4".into());
                }
            }
            for (bit, code) in [
                (attr::BOLD, "1"),
                (attr::DIM, "2"),
                (attr::ITALIC, "3"),
                (attr::UNDERLINE, "4"),
                (attr::REVERSE, "7"),
                (attr::STRIKE, "9"),
            ] {
                if set_attrs & bit != 0 {
                    sgr.push(code.into());
                }
            }
            if self.caps.depth != ColorDepth::Mono {
                if set_fg {
                    sgr.push(self.color_code(fg, true));
                }
                if set_bg {
                    sgr.push(self.color_code(bg, false));
                }
            }
            if !sgr.is_empty() {
                out.extend_from_slice(format!("\x1b[{}m", sgr.join(";")).as_bytes());
            }
            pen.cur = Some(want);
        }
        let link = if self.features.hyperlinks {
            cell.link
        } else {
            0
        };
        if link != pen.link {
            let url = if link == 0 {
                None
            } else {
                links.get(link as usize - 1).map(String::as_str)
            };
            out.extend_from_slice(&features::osc8(url));
            pen.link = link;
        }
        let mut buf = [0u8; 4];
        let ch = if cell.ch.is_control() { ' ' } else { cell.ch };
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    }

    fn color_code(&self, c: Rgb, fg: bool) -> String {
        match self.caps.depth {
            ColorDepth::True => format!("{};2;{};{};{}", if fg { 38 } else { 48 }, c.0, c.1, c.2),
            ColorDepth::Ansi256 => format!("{};5;{}", if fg { 38 } else { 48 }, nearest256(c)),
            _ => {
                let mut i = nearest16(c) as u32;
                if self.caps.depth == ColorDepth::Ansi8 {
                    i %= 8;
                }
                let base = if i < 8 {
                    if fg { 30 } else { 40 }
                } else if fg {
                    90
                } else {
                    100
                };
                format!("{}", base + i % 8)
            }
        }
    }
}

#[derive(Default)]
struct Pen {
    cur: Option<(Rgb, Rgb, u8)>,
    ul: Option<Rgb>,
    link: u16,
}

impl Pen {
    fn reset(&mut self) {
        self.cur = None;
    }
}

/// `OSC 52`: puts `text` on the clipboard of the terminal's user.
pub fn osc52_set(text: &str) -> Vec<u8> {
    let mut v = b"\x1b]52;c;".to_vec();
    v.extend_from_slice(base64(text.as_bytes()).as_bytes());
    v.extend_from_slice(b"\x1b\\");
    v
}

/// `OSC 2`: the window title.
pub fn osc_title(title: &str) -> Vec<u8> {
    let clean: String = title.chars().filter(|c| !c.is_control()).collect();
    format!("\x1b]2;{clean}\x1b\\").into_bytes()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}
