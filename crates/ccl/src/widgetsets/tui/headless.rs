//! A host with no terminal: the screen stays in memory, input is queued by the test.  Events are handed out
//! one per `pump`, so a menu or a dialog that runs its own loop sees the events after the one that opened it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::cell::*;
use super::host::*;
use crate::types::{MouseButton, ShiftKey, ShiftState, VirtualKey};

#[derive(Default)]
struct Shared {
    events: VecDeque<TermEvent>,
    grid: Option<Grid>,
    cursor: Option<CursorState>,
    title: String,
    clipboard: String,
    bells: u32,
    frames: u64,
    size: (usize, usize),
    /// The escape sequences a real terminal would have been sent.
    ansi: Vec<u8>,
    encoder: Option<Encoder>,
    pointer: String,
    features: Option<super::features::Features>,
    progress: Option<u8>,
    notes: Vec<(String, String)>,
    depth: Option<ColorDepth>,
    glyphs: Option<super::term_compat::Glyphs>,
    /// The "terminal" shows only ASCII (as with `CCL_TUI_ASCII=1`): `Caps::unicode` is off.
    ascii: bool,
    /// Every frame shown, while recording.
    recorded: Option<Vec<Grid>>,
}

/// Feeds a [`HeadlessHost`] and reads what it showed.
#[derive(Clone)]
pub struct HeadlessHandle(Arc<Mutex<Shared>>);

impl HeadlessHandle {
    fn s(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.0.lock().unwrap()
    }
    pub fn push(&self, ev: TermEvent) {
        self.s().events.push_back(ev);
    }
    /// Events not yet taken by the widgetset.
    pub fn pending(&self) -> usize {
        self.s().events.len()
    }
    /// A key pressed and released.
    pub fn key(&self, key: VirtualKey, shift: ShiftState) {
        self.push(TermEvent::Key {
            key,
            shift,
            ch: None,
            release: false,
        });
        self.push(TermEvent::Key {
            key,
            shift,
            ch: None,
            release: true,
        });
    }
    /// `Ctrl+<letter>`.
    pub fn ctrl(&self, c: char) {
        let mut shift = ShiftState::empty();
        shift.include(ShiftKey::Ctrl);
        self.key(VirtualKey::from_char(c), shift);
    }
    /// A character typed.
    pub fn type_char(&self, c: char) {
        let key = if c.is_ascii_alphanumeric() || c == ' ' {
            VirtualKey::from_char(c)
        } else {
            VirtualKey(0)
        };
        let mut shift = ShiftState::empty();
        if c.is_ascii_uppercase() {
            shift.include(ShiftKey::Shift);
        }
        self.push(TermEvent::Key {
            key,
            shift,
            ch: Some(c),
            release: false,
        });
        self.push(TermEvent::Key {
            key,
            shift,
            ch: Some(c),
            release: true,
        });
    }
    pub fn type_text(&self, text: &str) {
        text.chars().for_each(|c| self.type_char(c));
    }
    fn mouse(&self, kind: MouseKind, col: i32, row: i32) {
        self.push(TermEvent::Mouse {
            kind,
            col,
            row,
            shift: ShiftState::empty(),
        });
    }
    pub fn mouse_move(&self, col: i32, row: i32) {
        self.mouse(MouseKind::Move, col, row);
    }
    pub fn mouse_down(&self, col: i32, row: i32) {
        self.mouse(MouseKind::Down(MouseButton::Left), col, row);
    }
    pub fn mouse_up(&self, col: i32, row: i32) {
        self.mouse(MouseKind::Up(MouseButton::Left), col, row);
    }
    pub fn mouse_drag(&self, col: i32, row: i32) {
        self.mouse(MouseKind::Drag(MouseButton::Left), col, row);
    }
    /// A left click: the pointer moves there, presses and releases.
    pub fn click(&self, col: i32, row: i32) {
        self.mouse_move(col, row);
        self.mouse_down(col, row);
        self.mouse_up(col, row);
    }
    pub fn right_click(&self, col: i32, row: i32) {
        self.mouse_move(col, row);
        self.mouse(MouseKind::Down(MouseButton::Right), col, row);
        self.mouse(MouseKind::Up(MouseButton::Right), col, row);
    }
    /// The wheel at a cell; `dy` > 0 scrolls up.
    pub fn wheel(&self, col: i32, row: i32, dy: i32) {
        self.mouse_move(col, row);
        self.mouse(MouseKind::Wheel { dx: 0, dy }, col, row);
    }
    pub fn paste(&self, text: &str) {
        self.push(TermEvent::Paste(text.to_string()));
    }
    pub fn focus(&self, focused: bool) {
        self.push(TermEvent::Focus(focused));
    }
    /// Changes the size of the terminal, as the user's resize does.
    pub fn resize(&self, cols: usize, rows: usize) {
        let mut s = self.s();
        s.size = (cols, rows);
        s.events.push_back(TermEvent::Resize { cols, rows });
    }

    /// Starts keeping every frame shown (for a look at what a modal dialog or a menu showed on its way).
    pub fn record(&self) {
        self.s().recorded = Some(Vec::new());
    }
    /// The frames kept since `record`.
    pub fn recorded(&self) -> Vec<Grid> {
        self.s().recorded.clone().unwrap_or_default()
    }
    /// What characters the "terminal" shows (the default is all of Unicode).
    pub fn set_glyphs(&self, g: super::term_compat::Glyphs) {
        self.s().glyphs = Some(g);
    }
    /// A terminal that has Unicode (the default) or one that shows ASCII only, as `CCL_TUI_ASCII=1` says: the
    /// controls keep their plain cell forms and the frame is folded to ASCII.
    pub fn set_unicode(&self, on: bool) {
        let mut s = self.s();
        s.ascii = !on;
        s.glyphs = if on {
            None
        } else {
            Some(super::term_compat::Glyphs::Ascii)
        };
    }
    /// The last frame.
    pub fn grid(&self) -> Option<Grid> {
        self.s().grid.clone()
    }
    /// The screen as text: a line per row, trailing blanks cut.
    pub fn screen(&self) -> String {
        self.s().grid.as_ref().map(Grid::text).unwrap_or_default()
    }
    /// Row `row` as text.
    pub fn row(&self, row: usize) -> String {
        self.s()
            .grid
            .as_ref()
            .filter(|g| row < g.rows)
            .map(|g| g.row_text(row))
            .unwrap_or_default()
    }
    pub fn cell(&self, col: usize, row: usize) -> Option<Cell> {
        self.s()
            .grid
            .as_ref()
            .filter(|g| col < g.cols && row < g.rows)
            .map(|g| *g.at(col, row))
    }
    /// The cell where `text` first appears on the screen (its first character).
    pub fn find(&self, text: &str) -> Option<(usize, usize)> {
        let s = self.s();
        let g = s.grid.as_ref()?;
        for r in 0..g.rows {
            let line: Vec<char> = (0..g.cols)
                .filter(|c| g.at(*c, r).width != 0)
                .map(|c| g.at(c, r).ch)
                .collect();
            // Columns of the characters (wide ones take two).
            let mut cols = Vec::new();
            for c in 0..g.cols {
                if g.at(c, r).width != 0 {
                    cols.push(c);
                }
            }
            let needle: Vec<char> = text.chars().collect();
            if needle.is_empty() || line.len() < needle.len() {
                continue;
            }
            if let Some(i) =
                (0..=line.len() - needle.len()).find(|i| line[*i..*i + needle.len()] == needle[..])
            {
                return Some((cols[i], r));
            }
        }
        None
    }
    /// Clicks on the first character of `text` on the screen.
    pub fn click_text(&self, text: &str) -> bool {
        match self.find(text) {
            Some((c, r)) => {
                self.click(c as i32, r as i32);
                true
            }
            None => false,
        }
    }
    /// The backgrounds of the last frame, one letter per distinct color (in order of appearance), and the legend.
    pub fn color_map(&self) -> String {
        let s = self.s();
        let Some(g) = s.grid.as_ref() else {
            return String::new();
        };
        let mut seen: Vec<Rgb> = Vec::new();
        let mut out = String::new();
        for r in 0..g.rows {
            let mut line = String::new();
            for c in 0..g.cols {
                let bg = g.at(c, r).bg;
                let i = seen.iter().position(|x| *x == bg).unwrap_or_else(|| {
                    seen.push(bg);
                    seen.len() - 1
                });
                line.push((b'a' + (i % 26) as u8) as char);
            }
            out.push_str(&line);
            out.push('\n');
        }
        for (i, c) in seen.iter().enumerate() {
            out.push_str(&format!(
                "{} = #{:02x}{:02x}{:02x}\n",
                (b'a' + (i % 26) as u8) as char,
                c.0,
                c.1,
                c.2
            ));
        }
        out
    }
    pub fn cursor(&self) -> Option<CursorState> {
        self.s().cursor
    }
    pub fn title(&self) -> String {
        self.s().title.clone()
    }
    pub fn clipboard(&self) -> String {
        self.s().clipboard.clone()
    }
    /// Sets what the "terminal" can do.
    pub fn set_features(&self, f: super::features::Features) {
        let mut s = self.s();
        if let Some(e) = s.encoder.as_mut() {
            e.set_features(f.clone());
        }
        s.features = Some(f);
    }
    /// The taskbar progress last asked for.
    pub fn progress(&self) -> Option<u8> {
        self.s().progress
    }
    /// The notifications sent, (title, body).
    pub fn notifications(&self) -> Vec<(String, String)> {
        self.s().notes.clone()
    }
    /// The pointer shape last asked for.
    pub fn pointer(&self) -> String {
        self.s().pointer.clone()
    }
    pub fn bells(&self) -> u32 {
        self.s().bells
    }
    pub fn frames(&self) -> u64 {
        self.s().frames
    }
    /// The size of the terminal.
    pub fn size(&self) -> (usize, usize) {
        self.s().size
    }
    /// The escape sequences written since the last call.
    pub fn take_ansi(&self) -> Vec<u8> {
        std::mem::take(&mut self.s().ansi)
    }
}

/// A host that keeps the screen in memory.
pub struct HeadlessHost {
    shared: Arc<Mutex<Shared>>,
    caps: Caps,
}

impl HeadlessHost {
    pub fn new(cols: usize, rows: usize) -> (HeadlessHost, HeadlessHandle) {
        let caps = Caps {
            depth: ColorDepth::True,
            sync: true,
            unicode: true,
            osc52: true,
        };
        let mut enc = Encoder::new(caps.clone());
        let mut f = super::features::Features::none();
        f.hyperlinks = true;
        f.styled_underline = true;
        enc.set_features(f);
        let shared = Arc::new(Mutex::new(Shared {
            size: (cols, rows),
            encoder: Some(enc),
            ..Shared::default()
        }));
        (
            HeadlessHost {
                shared: shared.clone(),
                caps,
            },
            HeadlessHandle(shared),
        )
    }
}

impl TermHost for HeadlessHost {
    fn name(&self) -> &'static str {
        "headless"
    }
    fn size(&self) -> (usize, usize) {
        self.shared.lock().unwrap().size
    }
    fn present(&mut self, grid: &Grid, cursor: Option<CursorState>) {
        let mut s = self.shared.lock().unwrap();
        let mut out = Vec::new();
        // What the terminal shows: the frame adapted to its colors and characters.
        let mut grid = grid.clone();
        let (depth, glyphs) = (
            s.depth.unwrap_or(self.caps.depth),
            s.glyphs.unwrap_or(super::term_compat::Glyphs::Full),
        );
        super::term_compat::adapt(&mut grid, depth, glyphs);
        if let Some(e) = s.encoder.as_mut() {
            e.frame(&grid, cursor, &mut out);
        }
        s.ansi.extend_from_slice(&out);
        if let Some(r) = s.recorded.as_mut() {
            r.push(grid.clone());
        }
        s.grid = Some(grid);
        s.cursor = cursor;
        s.frames += 1;
    }
    fn pump(&mut self, _timeout: Option<Duration>, out: &mut Vec<TermEvent>) {
        if let Some(e) = self.shared.lock().unwrap().events.pop_front() {
            out.push(e);
        }
    }
    fn set_title(&mut self, title: &str) {
        self.shared.lock().unwrap().title = title.to_string();
    }
    fn set_clipboard(&mut self, text: &str) -> bool {
        self.shared.lock().unwrap().clipboard = text.to_string();
        true
    }
    fn set_depth(&mut self, depth: ColorDepth) {
        let mut s = self.shared.lock().unwrap();
        s.depth = Some(depth);
        if let Some(e) = s.encoder.as_mut() {
            e.set_depth(depth);
        }
    }
    fn set_pointer(&mut self, name: &str) {
        self.shared.lock().unwrap().pointer = name.to_string();
    }
    fn features(&self) -> super::features::Features {
        self.shared
            .lock()
            .unwrap()
            .features
            .clone()
            .unwrap_or_else(|| {
                let mut f = super::features::Features::none();
                f.hyperlinks = true;
                f.styled_underline = true;
                f.progress = true;
                f.notify = super::features::Notify::Osc9;
                f
            })
    }
    fn set_progress(&mut self, percent: Option<u8>) {
        self.shared.lock().unwrap().progress = percent;
    }
    fn notify(&mut self, title: &str, body: &str) {
        self.shared
            .lock()
            .unwrap()
            .notes
            .push((title.to_string(), body.to_string()));
    }
    fn caps(&self) -> Caps {
        let mut c = self.caps.clone();
        let s = self.shared.lock().unwrap();
        if let Some(d) = s.depth {
            c.depth = d;
        }
        c.unicode = c.unicode && !s.ascii;
        c
    }
    fn bell(&mut self) {
        self.shared.lock().unwrap().bells += 1;
    }
    fn unattended(&self) -> bool {
        true
    }
}
