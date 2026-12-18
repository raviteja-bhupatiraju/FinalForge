//! `Terminal`: a terminal emulator control (an xterm-compatible VT
//! parser and screen, drawn like the code editor) running a shell or any
//! program on a pseudo terminal: ConPTY on Windows, a Unix pty elsewhere.
//! Needs the `terminal` feature.
//!
//! What it does: 16, 256 and 24-bit colors, bold/italic/underline/
//! inverse, the cursor (block, bar, underline; blinking), scrollback with
//! the wheel and the scroll bar, mouse selection (double click: a word,
//! triple: a line) with copy (Ctrl+C with a selection, Ctrl+Shift+C) and
//! paste (Ctrl+V, Ctrl+Shift+V, Shift+Insert; bracketed when the program
//! asks), resizing (the program hears of it), the alternate screen of
//! full-screen programs, DEC line drawing, and links: Ctrl+Click on a
//! `path:line:col` (compiler messages) or a URL fires
//! [`Terminal::on_link_click`].
//!
//! ```ignore
//! let t = app.create_control::<Terminal>(Some(form), panel);
//! app[t].ctl.set_align(Align::Client);
//! app.with_taken_as::<Terminal, _>(t, |app, t| t.start(app, &PtyCommand::new("pwsh.exe")))?;
//! ```

mod links;
mod pty;
mod screen;
#[cfg(test)]
mod tests;
mod vt;

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::Component;
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::types::*;

pub use links::{TermLink, find_links};
pub use pty::{Pty, PtyCommand};
pub use screen::{
    Cell as TermCell, CursorShape, MouseMode, Row as TermRow, Screen, TermColor, attr, xterm_color,
};
pub use vt::{Parser, Perform};

/// The colors of a [`Terminal`].
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTheme {
    pub background: (u8, u8, u8),
    pub foreground: (u8, u8, u8),
    pub cursor: (u8, u8, u8),
    pub selection: (u8, u8, u8),
    pub link: (u8, u8, u8),
    /// The 16 ANSI colors (black, red, green, yellow, blue, magenta, cyan,
    /// white, then the bright ones).
    pub ansi: [(u8, u8, u8); 16],
}

impl TerminalTheme {
    /// VS Code's dark terminal colors.
    pub fn dark() -> Self {
        TerminalTheme {
            background: (0x1E, 0x1E, 0x1E),
            foreground: (0xCC, 0xCC, 0xCC),
            cursor: (0xAE, 0xAF, 0xAD),
            selection: (0x26, 0x4F, 0x78),
            link: (0x4D, 0xAA, 0xFC),
            ansi: [
                (0x00, 0x00, 0x00),
                (0xCD, 0x31, 0x31),
                (0x0D, 0xBC, 0x79),
                (0xE5, 0xE5, 0x10),
                (0x24, 0x72, 0xC8),
                (0xBC, 0x3F, 0xBC),
                (0x11, 0xA8, 0xCD),
                (0xE5, 0xE5, 0xE5),
                (0x66, 0x66, 0x66),
                (0xF1, 0x4C, 0x4C),
                (0x23, 0xD1, 0x8B),
                (0xF5, 0xF5, 0x43),
                (0x3B, 0x8E, 0xEA),
                (0xD6, 0x70, 0xD6),
                (0x29, 0xB8, 0xDB),
                (0xE5, 0xE5, 0xE5),
            ],
        }
    }

    /// VS Code's light terminal colors.
    pub fn light() -> Self {
        TerminalTheme {
            background: (0xFF, 0xFF, 0xFF),
            foreground: (0x33, 0x33, 0x33),
            cursor: (0x33, 0x33, 0x33),
            selection: (0xAD, 0xD6, 0xFF),
            link: (0x00, 0x66, 0xBF),
            ansi: [
                (0x00, 0x00, 0x00),
                (0xCD, 0x31, 0x31),
                (0x00, 0xBC, 0x00),
                (0x94, 0x98, 0x00),
                (0x04, 0x51, 0xA5),
                (0xBC, 0x05, 0xBC),
                (0x05, 0x98, 0xBC),
                (0x55, 0x55, 0x55),
                (0x66, 0x66, 0x66),
                (0xCD, 0x31, 0x31),
                (0x14, 0xCE, 0x14),
                (0xB5, 0xBA, 0x00),
                (0x04, 0x51, 0xA5),
                (0xBC, 0x05, 0xBC),
                (0x05, 0x98, 0xBC),
                (0xA5, 0xA5, 0xA5),
            ],
        }
    }
}

impl Default for TerminalTheme {
    fn default() -> Self {
        TerminalTheme::dark()
    }
}

/// A place in the terminal's text: an absolute line (scrollback lines
/// keep their numbers while older ones are dropped) and a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct TermPos {
    pub line: u64,
    pub col: usize,
}

/// `on_link_click` arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalLinkArgs {
    pub link: TermLink,
    /// The program's working directory when the shell reported it
    /// (`OSC 7`), for relative paths.
    pub cwd: Option<String>,
}

/// How long one [`Terminal::pump`] shows output (past it, until the piece
/// taken is done) before input and painting get their turn.
const PUMP_TIME: Duration = Duration::from_millis(8);

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

fn blend(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// The bytes a key sends (`None`: not a terminal key).
pub fn encode_key(key: VirtualKey, shift: ShiftState, app_cursor: bool) -> Option<Vec<u8>> {
    let s = shift.contains(ShiftKey::Shift);
    let c = shift.contains(ShiftKey::Ctrl);
    let a = shift.contains(ShiftKey::Alt);
    // xterm's modifier parameter: 1 + shift + 2 alt + 4 ctrl.
    let m = 1 + s as u8 + 2 * a as u8 + 4 * c as u8;
    let csi = |fin: char| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[1;{m}{fin}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{fin}").into_bytes()
        } else {
            format!("\x1b[{fin}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[{n};{m}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    Some(match key {
        VirtualKey::UP => csi('A'),
        VirtualKey::DOWN => csi('B'),
        VirtualKey::RIGHT => csi('C'),
        VirtualKey::LEFT => csi('D'),
        VirtualKey::HOME => csi('H'),
        VirtualKey::END => csi('F'),
        VirtualKey::INSERT => tilde(2),
        VirtualKey::DELETE => tilde(3),
        VirtualKey::PRIOR => tilde(5),
        VirtualKey::NEXT => tilde(6),
        VirtualKey::RETURN => {
            if a {
                b"\x1b\r".to_vec()
            } else {
                b"\r".to_vec()
            }
        }
        VirtualKey::TAB => {
            if s {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        VirtualKey::BACK => match (c, a) {
            (true, _) => vec![0x08],
            (false, true) => b"\x1b\x7f".to_vec(),
            _ => vec![0x7f],
        },
        VirtualKey::ESCAPE => vec![0x1b],
        VirtualKey(k) if (0x70..=0x7B).contains(&k) => {
            let f = k - 0x70 + 1;
            match f {
                1..=4 => {
                    let fin = b"PQRS"[f as usize - 1] as char;
                    if m > 1 {
                        format!("\x1b[1;{m}{fin}").into_bytes()
                    } else {
                        format!("\x1bO{fin}").into_bytes()
                    }
                }
                _ => tilde([15, 17, 18, 19, 20, 21, 23, 24][f as usize - 5]),
            }
        }
        VirtualKey::SPACE if c => vec![0],
        VirtualKey(k) if c && !a && (b'A' as u16..=b'Z' as u16).contains(&k) => {
            vec![(k as u8) - b'A' + 1]
        }
        VirtualKey::OEM_4 if c && !a => vec![0x1b],
        VirtualKey::OEM_5 if c && !a => vec![0x1c],
        VirtualKey::OEM_6 if c && !a => vec![0x1d],
        VirtualKey(k)
            if a && !c
                && ((b'A' as u16..=b'Z' as u16).contains(&k)
                    || (b'0' as u16..=b'9' as u16).contains(&k)) =>
        {
            let ch = k as u8 as char;
            let ch = if (b'A' as u16..=b'Z' as u16).contains(&k) && !s {
                ch.to_ascii_lowercase()
            } else {
                ch
            };
            vec![0x1b, ch as u8]
        }
        _ => return None,
    })
}

/// `Terminal`.
pub struct Terminal {
    pub ctl: ControlBase,
    screen: Screen,
    parser: Parser,
    pty: Option<Pty>,
    /// Queues a pump on the UI thread.
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
    /// A pump is already queued on the UI thread.
    queued: Arc<AtomicBool>,
    exit_code: Option<i32>,
    /// Lines scrolled back from the live screen.
    view_back: usize,
    /// Anchor and caret of the selection.
    sel: Option<(TermPos, TermPos)>,
    /// Selecting by characters (1), words (2) or lines (3).
    drag: Option<u8>,
    /// The character, word or line the drag started on (the selection
    /// always keeps it, whichever way the mouse goes).
    drag_origin: (TermPos, TermPos),
    last_click: Option<(Instant, Point, u8)>,
    theme: TerminalTheme,
    char_w: Cell<f64>,
    line_h: Cell<i32>,
    coarse: Cell<bool>,
    mouse: Option<Point>,
    ctrl_down: bool,
    /// The link under the mouse while Ctrl is held: (screen row, link).
    hover_link: Option<(usize, TermLink)>,
    blink_epoch: Instant,
    blink_on: bool,
    /// Keys left to the application (menu shortcuts of the IDE).
    pass_keys: Vec<ShortCut>,
    last_title: String,
    /// Copy the selection when the mouse button is released.
    pub copy_on_select: bool,
    /// Points added to the font's size by Ctrl+wheel (zoom); `0` is the font as set.
    zoom: i32,
    /// The title changed (`title()`).
    pub on_title_changed: Event<()>,
    /// The program ended: its exit code (-1 when unknown; on Unix 128 plus
    /// the signal that ended it).
    pub on_terminated: Event<i32>,
    /// A key was pressed after the program ended (and `dead_key_events` is
    /// on): `true` for Enter.  The key is not typed anywhere.
    pub on_dead_key: Event<bool>,
    /// Report keys after the program ended through `on_dead_key`.
    pub dead_key_events: bool,
    /// Ctrl+Click on a link.
    pub on_link_click: Event<TerminalLinkArgs>,
    pub on_bell: Event<()>,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("cols", &self.screen.cols())
            .field("rows", &self.screen.rows())
            .field("running", &self.is_running())
            .finish()
    }
}

impl Default for Terminal {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(480, 200);
        ctl.tab_stop = true;
        ctl.parent_color = false;
        ctl.cursor = Cursor::IBeam;
        let theme = TerminalTheme::dark();
        ctl.color = rgb(theme.background);
        ctl.set_font(Font {
            name: if cfg!(windows) {
                "Consolas".into()
            } else {
                "Monospace".into()
            },
            size: 10,
            ..Font::default()
        });
        Terminal {
            ctl,
            screen: Screen::new(80, 24),
            parser: Parser::new(),
            pty: None,
            notify: None,
            queued: Arc::default(),
            exit_code: None,
            view_back: 0,
            sel: None,
            drag: None,
            drag_origin: (TermPos::default(), TermPos::default()),
            last_click: None,
            theme,
            char_w: Cell::new(8.0),
            line_h: Cell::new(16),
            coarse: Cell::new(false),
            mouse: None,
            ctrl_down: false,
            hover_link: None,
            blink_epoch: Instant::now(),
            blink_on: true,
            pass_keys: Vec::new(),
            last_title: String::new(),
            copy_on_select: false,
            zoom: 0,
            on_title_changed: Event::new(),
            on_terminated: Event::new(),
            on_dead_key: Event::new(),
            dead_key_events: false,
            on_link_click: Event::new(),
            on_bell: Event::new(),
        }
    }
}

impl Terminal {
    // ---- the program ---------------------------------------------------------

    /// Starts `cmd` on a pseudo terminal the size of the control; its
    /// output shows as it arrives.  A program still running is ended.
    pub fn start(&mut self, app: &mut App, cmd: &PtyCommand) -> std::io::Result<()> {
        self.kill();
        self.measure_app(app);
        self.fit_screen();
        self.exit_code = None;
        self.screen.host_repaints = cfg!(windows);
        // A free-standing terminal (tests) is pumped by its owner.
        let id = self.ctl.base.try_id();
        let sender = app.sender();
        let queued = self.queued.clone();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let Some(id) = id else { return };
            if !queued.swap(true, Ordering::AcqRel) {
                let queued = queued.clone();
                sender.queue(move |app| {
                    queued.store(false, Ordering::Release);
                    app.with_taken_as::<Terminal, _>(id, |app, t| t.pump(app));
                });
            }
        });
        let read = notify.clone();
        let pty = Pty::spawn(
            cmd,
            self.screen.cols() as u16,
            self.screen.rows() as u16,
            Box::new(move || read()),
        )?;
        self.pty = Some(pty);
        self.notify = Some(notify);
        self.ctl.invalidate();
        Ok(())
    }

    /// Takes output read so far onto the screen, for a few milliseconds:
    /// the rest waits for another call, queued here (the reader thread
    /// queues the first; tests call it).  Fires `on_title_changed`, `on_bell`
    /// and `on_terminated`.
    pub fn pump(&mut self, app: &mut App) {
        let start = Instant::now();
        let exited = loop {
            let Some(pty) = &self.pty else { return };
            let (data, exited) = pty.take_output();
            if data.is_empty() {
                break exited;
            }
            self.feed(&data);
            if exited.is_some() || start.elapsed() >= PUMP_TIME {
                break exited;
            }
        };
        self.flush_replies();
        if self.pty.as_ref().is_some_and(|p| p.pending() > 0)
            && let Some(notify) = &self.notify
        {
            notify();
        }
        if self.screen.bell {
            self.screen.bell = false;
            crate::fire!(self.on_bell, app, self, &mut ());
        }
        if self.screen.title != self.last_title {
            self.last_title = self.screen.title.clone();
            crate::fire!(self.on_title_changed, app, self, &mut ());
        }
        if let Some(code) = exited
            && self.exit_code.is_none()
        {
            self.exit_code = Some(code);
            let mut c = code;
            crate::fire!(self.on_terminated, app, self, &mut c);
            self.ctl.invalidate();
        }
    }

    /// Shows `bytes` as if the program had written them.
    pub fn feed(&mut self, bytes: &[u8]) {
        let before = self.screen.scrollback_len();
        let first = self.screen.first_line();
        self.parser.advance(&mut self.screen, bytes);
        // Scrolled back: the view stays on the same text.
        if self.view_back > 0 {
            let grown =
                (self.screen.first_line() - first) as usize + self.screen.scrollback_len() - before;
            self.view_back = (self.view_back + grown).min(self.screen.scrollback_len());
        }
        self.blink_epoch = Instant::now();
        self.blink_on = true;
        self.ctl.invalidate();
    }

    fn flush_replies(&mut self) {
        if self.screen.replies.is_empty() {
            return;
        }
        let r = std::mem::take(&mut self.screen.replies);
        if let Some(p) = &mut self.pty {
            let _ = p.write(&r);
        }
    }

    /// Sends `bytes` to the program (as typed).
    pub fn write_input(&mut self, bytes: &[u8]) {
        if let Some(p) = &mut self.pty {
            let _ = p.write(bytes);
        }
    }

    /// Types `text` (`\n` becomes Enter).
    pub fn send_text(&mut self, text: &str) {
        let t = text.replace("\r\n", "\r").replace('\n', "\r");
        self.write_input(t.as_bytes());
    }

    /// Pastes `text`: bracketed when the program asked for it, so a shell
    /// does not run pasted lines one by one.
    pub fn paste_text(&mut self, text: &str) {
        let t = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.screen.bracketed_paste {
            let t = t.replace("\x1b[201~", "");
            self.write_input(format!("\x1b[200~{t}\x1b[201~").as_bytes());
        } else {
            self.write_input(t.as_bytes());
        }
        self.scroll_to_bottom();
    }

    /// Ends the program (and closes its pseudo terminal).
    pub fn kill(&mut self) {
        self.notify = None;
        if let Some(mut p) = self.pty.take() {
            p.kill();
        }
    }

    pub fn is_running(&self) -> bool {
        self.pty.as_ref().is_some_and(|p| p.is_running()) && self.exit_code.is_none()
    }

    /// The exit code once the program ended.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    /// The program's process id.
    pub fn pid(&self) -> Option<u32> {
        self.pty.as_ref().map(|p| p.pid())
    }

    /// The window title the program set.
    pub fn title(&self) -> &str {
        &self.screen.title
    }

    /// The directory the shell reported (`OSC 7`).
    pub fn cwd(&self) -> Option<&str> {
        self.screen.cwd.as_deref()
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Everything shown and in the scrollback, as text.
    pub fn text(&self) -> String {
        self.screen.all_text()
    }

    /// The last rows of [`text`](Self::text), as many as have about `cells`
    /// cells (of a full-screen program: its screen).
    pub fn last_text(&self, cells: usize) -> String {
        let first = if self.screen.alternate() {
            self.screen.scrollback_len()
        } else {
            0
        };
        let mut from = self.screen.line_count();
        let mut room = cells;
        while from > first
            && let Some(left) =
                room.checked_sub(self.screen.line(from - 1).map_or(0, |r| r.cells.len()))
        {
            room = left;
            from -= 1;
        }
        self.screen.text_from(from)
    }

    /// Clears the screen and the scrollback; the line the cursor is on
    /// (the shell's prompt) stays, at the top.
    pub fn clear(&mut self) {
        self.screen.clear_keeping_cursor_line();
        self.view_back = 0;
        self.sel = None;
        self.ctl.invalidate();
    }

    pub fn theme(&self) -> &TerminalTheme {
        &self.theme
    }

    pub fn set_theme(&mut self, t: TerminalTheme) {
        self.ctl.color = rgb(t.background);
        self.theme = t;
        self.ctl.invalidate();
    }

    /// Keys the terminal leaves to the application (its menu and action
    /// shortcuts) instead of sending them to the program.
    pub fn set_pass_keys(&mut self, keys: Vec<ShortCut>) {
        self.pass_keys = keys;
    }

    /// The scrollback kept, in lines.
    pub fn set_scrollback(&mut self, lines: usize) {
        self.screen.max_scrollback = lines;
    }

    // ---- view ------------------------------------------------------------------

    pub fn scroll_to_bottom(&mut self) {
        if self.view_back != 0 {
            self.view_back = 0;
            self.ctl.invalidate();
        }
    }

    /// Scrolls the view back (`n > 0`) or forward through the history.
    pub fn scroll_by(&mut self, n: isize) {
        let max = if self.screen.alternate() {
            0
        } else {
            self.screen.scrollback_len()
        } as isize;
        let v = (self.view_back as isize + n).clamp(0, max) as usize;
        if v != self.view_back {
            self.view_back = v;
            self.ctl.invalidate();
        }
    }

    /// Lines scrolled back from the live screen.
    pub fn view_back(&self) -> usize {
        self.view_back
    }

    /// The history-plus-screen line index shown in view row `r`.
    fn line_at_row(&self, r: usize) -> usize {
        let base = if self.screen.alternate() {
            self.screen.scrollback_len()
        } else {
            self.screen.scrollback_len() - self.view_back.min(self.screen.scrollback_len())
        };
        base + r
    }

    fn abs(&self, idx: usize) -> u64 {
        self.screen.first_line() + idx as u64
    }

    // ---- selection ------------------------------------------------------------------

    /// The selected text (wrapped rows joined).
    pub fn selected_text(&self) -> String {
        let Some((a, b)) = self.sel else {
            return String::new();
        };
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let first = self.screen.first_line();
        let mut out = String::new();
        let mut line = a.line.max(first);
        while line <= b.line {
            let Some(row) = self.screen.line((line - first) as usize) else {
                break;
            };
            let from = if line == a.line { a.col } else { 0 };
            let to = if line == b.line {
                b.col
            } else {
                row.cells.len()
            };
            let s = row.text_of(from..to);
            if line == b.line || row.wrapped {
                out.push_str(if line == b.line && !row.wrapped && to >= row.cells.len() {
                    s.trim_end()
                } else {
                    &s
                });
            } else {
                out.push_str(s.trim_end());
            }
            if line != b.line && !row.wrapped {
                out.push('\n');
            }
            line += 1;
        }
        out
    }

    pub fn has_selection(&self) -> bool {
        self.sel.is_some_and(|(a, b)| a != b)
    }

    /// Selects from `a` to `b` (absolute lines).
    pub fn select(&mut self, a: TermPos, b: TermPos) {
        self.sel = Some((a, b));
        self.ctl.invalidate();
    }

    pub fn select_all(&mut self) {
        // To the end of the last line with text.
        let mut last = self.screen.line_count().saturating_sub(1);
        while last > 0 && self.screen.line(last).is_some_and(|r| r.text().is_empty()) {
            last -= 1;
        }
        self.sel = Some((
            TermPos {
                line: self.abs(0),
                col: 0,
            },
            TermPos {
                line: self.abs(last),
                col: self.screen.cols(),
            },
        ));
        self.ctl.invalidate();
    }

    pub fn clear_selection(&mut self) {
        if self.sel.take().is_some() {
            self.ctl.invalidate();
        }
    }

    /// Copies the selection to the clipboard; whether there was one.
    pub fn copy(&mut self, app: &mut App) -> bool {
        if !self.has_selection() {
            return false;
        }
        let t = self.selected_text();
        app.set_clipboard_text(&t);
        true
    }

    /// Pastes the clipboard.
    pub fn paste(&mut self, app: &mut App) {
        let t = app.clipboard_text();
        if !t.is_empty() {
            self.paste_text(&t);
        }
    }

    fn is_selected(&self, line: u64, col: usize) -> bool {
        let Some((a, b)) = self.sel else { return false };
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let p = TermPos { line, col };
        a != b && p >= a && p < b
    }

    // ---- geometry -------------------------------------------------------------------

    pub(crate) fn measure(&self, m: &dyn TextMetrics, font: &Font) {
        let font = &monospace_of(m, &self.zoomed(font));
        let coarse = m.character_cell().is_some();
        const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000";
        let w = m.text_width(ZEROS, font) as f64 / ZEROS.len() as f64;
        self.char_w.set(w.max(1.0));
        let h = m.text_height(font).max(1);
        self.line_h.set(if coarse { h } else { h + 1 });
        self.coarse.set(coarse);
    }

    /// `font` with the zoom added to its size.
    fn zoomed(&self, font: &Font) -> Font {
        if self.zoom == 0 {
            return font.clone();
        }
        let base = if font.size > 0 { font.size } else { 10 };
        Font {
            size: (base + self.zoom).clamp(5, 48),
            ..font.clone()
        }
    }

    /// The current zoom in points (Ctrl+wheel).
    pub fn zoom(&self) -> i32 {
        self.zoom
    }

    /// Zooms the text by `steps` points (negative: out); `0` as an argument of [`Self::reset_zoom`] goes back.
    pub fn zoom_by(&mut self, app: &mut App, steps: i32) {
        let before = self.zoom;
        self.zoom = (self.zoom + steps).clamp(-5, 38);
        if self.zoom != before {
            self.measure_app(app);
            self.fit_screen();
            self.ctl.invalidate();
        }
    }

    /// Back to the font as set.
    pub fn reset_zoom(&mut self, app: &mut App) {
        if self.zoom != 0 {
            self.zoom = 0;
            self.measure_app(app);
            self.fit_screen();
            self.ctl.invalidate();
        }
    }

    fn measure_app(&self, app: &App) {
        let Some(id) = self.ctl.base.try_id() else {
            return;
        };
        let font = app.effective_font(id);
        self.measure(app.metrics(), &font);
    }

    /// The text area (left of the scroll bar).
    fn text_rect(&self) -> Rect {
        Rect::new(0, 0, self.ctl.width(), self.ctl.height())
    }

    /// The size in characters that fits the control.
    pub fn fit_size(&self) -> (usize, usize) {
        let r = self.text_rect();
        let pad = if self.coarse.get() { 0 } else { 4 };
        let cols = ((r.width() - pad) as f64 / self.char_w.get())
            .floor()
            .max(2.0) as usize;
        let rows = ((r.height() - pad) / self.line_h.get().max(1)).max(1) as usize;
        (cols, rows)
    }

    fn fit_screen(&mut self) {
        let (c, r) = self.fit_size();
        if (c, r) != (self.screen.cols(), self.screen.rows()) {
            self.resize_screen(c, r);
            self.ctl.invalidate();
        }
    }

    /// Resizes the screen to `cols` x `rows` (tests; the control fits
    /// itself to its size otherwise).
    pub fn resize_screen(&mut self, cols: usize, rows: usize) {
        if self.screen.alternate() {
            // Its program draws it again: what was selected is gone.
            self.sel = None;
        }
        // The selection and the last line of the view scrolled back stay on
        // their text.
        let first = self.screen.first_line();
        let place = |p: TermPos| (p.line.saturating_sub(first) as usize, p.col);
        let (a, b) = self.sel.unwrap_or_default();
        let (o0, o1) = self.drag_origin;
        let last = (self.screen.line_count() - 1).saturating_sub(self.view_back);
        let mut places = [place(a), place(b), place(o0), place(o1), (last, 0)];
        self.screen.resize_tracking(cols, rows, &mut places);
        let [a, b, o0, o1, (last, _)] = places;
        let pos = |(line, col): (usize, usize)| TermPos {
            line: self.screen.first_line() + line as u64,
            col,
        };
        if self.sel.is_some() {
            self.sel = Some((pos(a), pos(b)));
        }
        self.drag_origin = (pos(o0), pos(o1));
        if self.view_back > 0 {
            self.view_back = (self.screen.line_count() - 1)
                .saturating_sub(last)
                .min(self.screen.scrollback_len());
        }
        if let Some(p) = &mut self.pty {
            p.resize(cols as u16, rows as u16);
        }
    }

    fn origin(&self) -> Point {
        if self.coarse.get() {
            Point::new(0, 0)
        } else {
            Point::new(2, 2)
        }
    }

    /// The view row and column at client point `p` (clamped).
    fn cell_at(&self, p: Point) -> (usize, usize) {
        let o = self.origin();
        let row = ((p.y - o.y).max(0) / self.line_h.get().max(1)) as usize;
        let col = (((p.x - o.x).max(0) as f64) / self.char_w.get()).round() as usize;
        (row.min(self.screen.rows() - 1), col.min(self.screen.cols()))
    }

    /// The text position at client point `p`.
    pub fn pos_at(&self, p: Point) -> TermPos {
        let (r, c) = self.cell_at(p);
        TermPos {
            line: self.abs(self.line_at_row(r)),
            col: c,
        }
    }

    fn row_text(&self, idx: usize) -> String {
        self.screen
            .line(idx)
            .map(|r| r.text_of(0..r.cells.len()))
            .unwrap_or_default()
    }

    /// The column (in characters of `row_text`) of cell `col` on line `idx`.
    fn char_index(&self, idx: usize, col: usize) -> usize {
        self.screen
            .line(idx)
            .map(|r| r.cells.iter().take(col).map(|c| r.chars_of(c)).sum())
            .unwrap_or(col)
    }

    fn cell_index(&self, idx: usize, ch: usize) -> usize {
        let Some(r) = self.screen.line(idx) else {
            return ch;
        };
        let mut n = 0;
        for (i, c) in r.cells.iter().enumerate() {
            n += r.chars_of(c);
            if n > ch {
                return i;
            }
        }
        r.cells.len()
    }

    /// The link at client point `p`: its view row and the link (cells).
    pub fn link_at(&self, p: Point) -> Option<(usize, TermLink)> {
        let o = self.origin();
        let r = ((p.y - o.y).max(0) / self.line_h.get().max(1)) as usize;
        if r >= self.screen.rows() {
            return None;
        }
        let col = ((p.x - o.x).max(0) as f64 / self.char_w.get()).floor() as usize;
        let idx = self.line_at_row(r);
        // A link may continue on a wrapped row: search the logical line,
        // up to four rows either side (a long wrapped line, say minified
        // output, is not scanned whole on every Ctrl press or mouse move).
        let mut first = idx;
        while first > 0
            && idx - first < 4
            && self.screen.line(first - 1).is_some_and(|row| row.wrapped)
        {
            first -= 1;
        }
        let mut text = String::new();
        let mut starts = Vec::new();
        let mut nchars = 0;
        let mut k = first;
        loop {
            starts.push((k, nchars));
            let t = self.row_text(k);
            nchars += t.chars().count();
            text.push_str(&t);
            if !self.screen.line(k).is_some_and(|row| row.wrapped) || k > idx + 4 {
                break;
            }
            k += 1;
        }
        let base = starts.iter().find(|(i, _)| *i == idx).map(|(_, s)| *s)?;
        let at = base + self.char_index(idx, col);
        find_links(&text)
            .into_iter()
            .find(|l| at >= l.start && at < l.end)
            .map(|mut l| {
                // Back to cells of this row for painting.
                let s = l.start.saturating_sub(base);
                let e = l
                    .end
                    .saturating_sub(base)
                    .min(self.row_text(idx).chars().count());
                l.start = self.cell_index(idx, s);
                l.end = self.cell_index(idx, e);
                (r, l)
            })
    }

    fn word_bounds(&self, pos: TermPos) -> (TermPos, TermPos) {
        // The line may have left the scrollback since (a drag's anchor).
        let Some(row) = pos
            .line
            .checked_sub(self.screen.first_line())
            .and_then(|i| self.screen.line(i as usize))
        else {
            return (pos, pos);
        };
        let word = |c: char| c.is_alphanumeric() || "_-./\\:~@+".contains(c);
        let n = row.cells.len().max(self.screen.cols());
        let col = pos.col.min(n - 1);
        if !word(row.cell(col).ch) {
            return (
                pos,
                TermPos {
                    line: pos.line,
                    col: (col + 1).min(n),
                },
            );
        }
        let mut a = col;
        while a > 0 && word(row.cell(a - 1).ch) {
            a -= 1;
        }
        let mut b = col;
        while b < n && word(row.cell(b).ch) {
            b += 1;
        }
        (
            TermPos {
                line: pos.line,
                col: a,
            },
            TermPos {
                line: pos.line,
                col: b,
            },
        )
    }

    // ---- input ----------------------------------------------------------------------

    fn handle_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        if matches!(key, VirtualKey::SHIFT | VirtualKey::CONTROL)
            || key.0 == 0x12
            || key.0 == 0x5B
            || key.0 == 0x5C
        {
            if key == VirtualKey::CONTROL {
                self.ctrl_down = true;
                self.update_hover_link();
            }
            return false;
        }
        if self
            .pass_keys
            .iter()
            .any(|k| k.key == Some(key) && k.shift == shift)
        {
            return false;
        }
        if self.dead_key_events && self.exit_code.is_some() && !self.is_running() {
            let ctrl_alt = shift.contains(ShiftKey::Ctrl) || shift.contains(ShiftKey::Alt);
            if !ctrl_alt {
                let mut enter = key == VirtualKey::RETURN;
                crate::fire!(self.on_dead_key, app, self, &mut enter);
                return true;
            }
        }
        let s = shift.contains(ShiftKey::Shift);
        let c = shift.contains(ShiftKey::Ctrl);
        let a = shift.contains(ShiftKey::Alt);
        // Copy, paste and scrolling stay with the terminal.
        match key {
            k if c && !a && k == VirtualKey::from_char('C') && (s || self.has_selection()) => {
                self.copy(app);
                if !s {
                    self.clear_selection();
                }
                return true;
            }
            k if c && !a && k == VirtualKey::from_char('V') => {
                self.paste(app);
                return true;
            }
            VirtualKey::INSERT if s && !c && !a => {
                self.paste(app);
                return true;
            }
            VirtualKey::INSERT if c && !s && !a => {
                self.copy(app);
                return true;
            }
            VirtualKey::PRIOR | VirtualKey::NEXT if s && !c && !a && !self.screen.alternate() => {
                let n = self.screen.rows().saturating_sub(1).max(1) as isize;
                self.scroll_by(if key == VirtualKey::PRIOR { n } else { -n });
                return true;
            }
            VirtualKey::HOME | VirtualKey::END if s && c && !a && !self.screen.alternate() => {
                if key == VirtualKey::HOME {
                    self.scroll_by(isize::MAX / 2);
                } else {
                    self.scroll_to_bottom();
                }
                return true;
            }
            _ => {}
        }
        // Ctrl+Alt is AltGr: its character arrives as a key press.
        if c && a {
            return false;
        }
        let Some(bytes) = encode_key(key, shift, self.screen.app_cursor) else {
            return false;
        };
        if !self.is_running() {
            return true;
        }
        self.clear_selection();
        self.scroll_to_bottom();
        self.write_input(&bytes);
        true
    }

    fn type_char(&mut self, ch: char) {
        if !self.is_running() {
            return;
        }
        self.clear_selection();
        self.scroll_to_bottom();
        let mut b = [0u8; 4];
        let s = ch.encode_utf8(&mut b);
        self.write_input(s.as_bytes());
    }

    fn update_hover_link(&mut self) {
        let new = if self.ctrl_down {
            self.mouse.and_then(|p| self.link_at(p))
        } else {
            None
        };
        if new != self.hover_link {
            self.hover_link = new;
            self.ctl.set_cursor(if self.hover_link.is_some() {
                Cursor::HandPoint
            } else {
                Cursor::IBeam
            });
            self.ctl.invalidate();
        }
    }

    /// Reports a mouse event to a program that asked for them; `true` when
    /// it was reported (`button`: 0 left, 1 middle, 2 right, 3 release, 32+
    /// motion, 64/65 wheel).
    fn report_mouse(&mut self, button: u8, p: Point, release: bool, shift: ShiftState) -> bool {
        if self.screen.mouse == MouseMode::Off
            || shift.contains(ShiftKey::Shift)
            || !self.is_running()
        {
            return false;
        }
        let (r, c) = self.cell_at(p);
        let c = c.min(self.screen.cols() - 1);
        let mods = 4 * shift.contains(ShiftKey::Shift) as u8
            + 8 * shift.contains(ShiftKey::Alt) as u8
            + 16 * shift.contains(ShiftKey::Ctrl) as u8;
        if self.screen.mouse_sgr {
            let seq = format!(
                "\x1b[<{};{};{}{}",
                button + mods,
                c + 1,
                r + 1,
                if release { 'm' } else { 'M' }
            );
            self.write_input(seq.as_bytes());
        } else {
            // X10 encoding: raw bytes (not UTF-8), positions capped at 223.
            let b = if release { 3 } else { button } + mods + 32;
            self.write_input(&[
                0x1b,
                b'[',
                b'M',
                b,
                (c + 33).min(255) as u8,
                (r + 33).min(255) as u8,
            ]);
        }
        true
    }

    fn on_mouse_down(&mut self, app: &mut App, args: &MouseArgs) {
        self.measure_app(app);
        let p = Point::new(args.x, args.y);
        self.mouse = Some(p);
        let btn = match args.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => 0,
        };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        if ctrl
            && args.button == MouseButton::Left
            && let Some((_, link)) = self.link_at(p)
        {
            let mut a = TerminalLinkArgs {
                link,
                cwd: self.screen.cwd.clone(),
            };
            crate::fire!(self.on_link_click, app, self, &mut a);
            return;
        }
        if self.report_mouse(btn, p, false, args.shift) {
            return;
        }
        match args.button {
            MouseButton::Left => {}
            MouseButton::Middle => {
                self.paste(app);
                return;
            }
            _ => return,
        }
        let now = Instant::now();
        let count = match self.last_click {
            Some((t, q, n))
                if now.duration_since(t) < Duration::from_millis(500)
                    && (q.x - p.x).abs() <= 4
                    && (q.y - p.y).abs() <= 4 =>
            {
                (n % 3) + 1
            }
            _ => 1,
        };
        self.last_click = Some((now, p, count));
        let pos = self.pos_at(p);
        if args.shift.contains(ShiftKey::Shift)
            && let Some((a, _)) = self.sel
        {
            self.sel = Some((a, pos));
            self.drag = Some(1);
            self.drag_origin = (a, a);
            self.ctl.invalidate();
            return;
        }
        let origin = match count {
            2 => self.word_bounds(pos),
            3 => (
                TermPos {
                    line: pos.line,
                    col: 0,
                },
                TermPos {
                    line: pos.line + 1,
                    col: 0,
                },
            ),
            _ => (pos, pos),
        };
        self.sel = Some(origin);
        self.drag = Some(count);
        self.drag_origin = origin;
        self.ctl.invalidate();
    }

    fn drag_to(&mut self, p: Point) {
        let (Some(unit), Some(_)) = (self.drag, self.sel) else {
            return;
        };
        let pos = self.pos_at(p);
        // From the unit the drag started on (not the selection's anchor,
        // which moves to its far end when dragging backwards).
        let (o0, o1) = self.drag_origin;
        let (a, c) = match unit {
            2 => {
                let (w0, w1) = self.word_bounds(pos);
                if pos < o0 { (o1, w0) } else { (o0, w1) }
            }
            3 => {
                if pos.line < o0.line {
                    (
                        o1,
                        TermPos {
                            line: pos.line,
                            col: 0,
                        },
                    )
                } else {
                    (
                        o0,
                        TermPos {
                            line: pos.line + 1,
                            col: 0,
                        },
                    )
                }
            }
            _ => (o0, pos),
        };
        if self.sel != Some((a, c)) {
            self.sel = Some((a, c));
            self.ctl.invalidate();
        }
    }

    // ---- painting -------------------------------------------------------------------

    fn color_rgb(&self, c: TermColor, fg: bool, bold: bool) -> (u8, u8, u8) {
        match c {
            TermColor::Default => {
                if fg {
                    self.theme.foreground
                } else {
                    self.theme.background
                }
            }
            TermColor::Indexed(n) => {
                // Bold brightens the eight basic colors, as xterm does.
                let n = if bold && fg && n < 8 { n + 8 } else { n };
                self.screen.palette_overrides[n as usize]
                    .unwrap_or_else(|| xterm_color(n, &self.theme.ansi))
            }
            TermColor::Rgb(r, g, b) => (r, g, b),
        }
    }

    /// The colors a cell is drawn with: (foreground, background).
    fn cell_colors(&self, cell: &TermCell, selected: bool) -> ((u8, u8, u8), (u8, u8, u8)) {
        let bold = cell.flags & attr::BOLD != 0;
        let mut fg = self.color_rgb(cell.fg, true, bold);
        let mut bg = self.color_rgb(cell.bg, false, false);
        if cell.flags & attr::INVERSE != 0 {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags & attr::DIM != 0 {
            fg = blend(fg, bg, 0.4);
        }
        if cell.flags & attr::HIDDEN != 0 {
            fg = bg;
        }
        if selected {
            bg = self.theme.selection;
        }
        (fg, bg)
    }

    fn paint_terminal(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        // A terminal draws one character per cell: with a proportional font the letters would sit in cells of
        // the wrong width (gaps in words), so it takes a fixed-width one whatever the setting says.
        let info = &PaintInfo {
            font: monospace_of(&*c, &self.zoomed(&info.font)),
            ..info.clone()
        };
        self.measure(c, &info.font);
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let back = self.theme.background;
        c.fill_rect(Rect::new(0, 0, w, h), rgb(back));
        let o = self.origin();
        let (cw, lh) = (self.char_w.get(), self.line_h.get());
        let coarse = self.coarse.get();
        let text_dy = if coarse {
            0
        } else {
            (lh - c.text_height(&info.font)) / 2
        };
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut italic = info.font.clone();
        italic.style.include(FontStyle::Italic);
        let x_of = |col: usize| o.x + (col as f64 * cw).round() as i32;
        let rows = self.screen.rows();
        let mut s = String::new();
        for r in 0..rows {
            let idx = self.line_at_row(r);
            let Some(row) = self.screen.line(idx) else {
                continue;
            };
            let abs = self.abs(idx);
            let y = o.y + r as i32 * lh;
            // Backgrounds, in runs, to the right edge (a selection covers the
            // blanks a history row does not keep).
            let n = row.cells.len().max(self.screen.cols());
            let mut i = 0;
            while i < n {
                let (_, bg) = self.cell_colors(&row.cell(i), self.is_selected(abs, i));
                let mut j = i + 1;
                while j < n && self.cell_colors(&row.cell(j), self.is_selected(abs, j)).1 == bg {
                    j += 1;
                }
                if bg != back {
                    // The last column reaches the edge.
                    let x1 = if j == n { w } else { x_of(j) };
                    c.fill_rect(Rect::new(x_of(i), y, x1, y + lh), rgb(bg));
                }
                i = j;
            }
            // Text, in runs of one style.
            let n = row.cells.len();
            let mut i = 0;
            while i < n {
                let cell = row.cells[i];
                let marks = row.marks_of(&cell);
                if cell.flags & attr::WIDE_SPACER != 0 || (cell.ch == ' ' && marks.is_empty()) {
                    i += 1;
                    continue;
                }
                let style =
                    cell.flags & (attr::BOLD | attr::ITALIC | attr::UNDERLINE | attr::STRIKE);
                let (fg, _) = self.cell_colors(&cell, self.is_selected(abs, i));
                let mut j = i + 1;
                s.clear();
                s.push(cell.ch);
                s.push_str(marks);
                // Wide characters and those with marks are drawn one by one at their cell.
                let alone = cell.flags & attr::WIDE != 0 || !marks.is_empty();
                if !alone {
                    while j < n {
                        let d = row.cells[j];
                        if d.flags & (attr::WIDE | attr::WIDE_SPACER) != 0
                            || !row.marks_of(&d).is_empty()
                            || d.flags
                                & (attr::BOLD | attr::ITALIC | attr::UNDERLINE | attr::STRIKE)
                                != style
                            || self.cell_colors(&d, self.is_selected(abs, j)).0 != fg
                        {
                            break;
                        }
                        s.push(d.ch);
                        j += 1;
                    }
                } else if cell.flags & attr::WIDE != 0 {
                    j = (i + 2).min(n);
                }
                // A cell grid has no font faces: the styles go to the canvas as flags (it draws them as cell attributes).
                let cell_font;
                let font = if coarse {
                    cell_font = styled(&info.font, style);
                    &cell_font
                } else if style & attr::BOLD != 0 {
                    &bold
                } else if style & attr::ITALIC != 0 {
                    &italic
                } else {
                    &info.font
                };
                let trimmed = s.trim_end();
                if !trimmed.is_empty() {
                    // Characters at exact cell positions (the font's advance
                    // may differ a little from the cell width): pieces of up
                    // to 16 characters keep the drift invisible.
                    let piece_len = if alone { usize::MAX } else { 16 };
                    let mut k = 0;
                    let mut rest = trimmed;
                    while !rest.is_empty() {
                        let end = rest
                            .char_indices()
                            .nth(piece_len)
                            .map_or(rest.len(), |(b, _)| b);
                        let piece = &rest[..end];
                        if !piece.trim().is_empty() {
                            c.text_out(Point::new(x_of(i + k), y + text_dy), piece, font, rgb(fg));
                        }
                        k += piece_len;
                        rest = &rest[end..];
                    }
                }
                if style & attr::UNDERLINE != 0 && !coarse {
                    c.line(
                        Point::new(x_of(i), y + lh - 2),
                        Point::new(x_of(j), y + lh - 2),
                        rgb(fg),
                        PenStyle::Solid,
                    );
                }
                if style & attr::STRIKE != 0 && !coarse {
                    c.line(
                        Point::new(x_of(i), y + lh / 2),
                        Point::new(x_of(j), y + lh / 2),
                        rgb(fg),
                        PenStyle::Solid,
                    );
                }
                i = j;
            }
            // The Ctrl+hover link.
            if let Some((lr, l)) = &self.hover_link
                && *lr == r
                && !coarse
            {
                c.line(
                    Point::new(x_of(l.start), y + lh - 1),
                    Point::new(x_of(l.end), y + lh - 1),
                    rgb(self.theme.link),
                    PenStyle::Solid,
                );
            }
        }
        // The cursor (on the live screen only).
        if self.view_back == 0 && self.screen.cursor_visible && self.exit_code.is_none() {
            let (cr, cc) = self.screen.cursor();
            let x = x_of(cc);
            let y = o.y + cr as i32 * lh;
            let row = self.screen.row(cr);
            let cell = row.cells[cc];
            let wide = cell.flags & attr::WIDE != 0;
            let x1 = x_of(cc + if wide { 2 } else { 1 });
            let col = rgb(self.theme.cursor);
            let blink = !self.screen.cursor_blink || self.blink_on || !info.focused;
            if !info.focused {
                c.frame_rect(Rect::new(x, y, x1, y + lh), col);
            } else if blink {
                match self.screen.cursor_shape {
                    CursorShape::Block => {
                        c.fill_rect(Rect::new(x, y, x1, y + lh), col);
                        let text = row.text_of(cc..cc + 1);
                        if !text.trim().is_empty() {
                            c.text_out(
                                Point::new(x, y + text_dy),
                                &text,
                                &info.font,
                                rgb(self.theme.background),
                            );
                        }
                    }
                    CursorShape::Bar => c.fill_rect(Rect::new(x, y, x + 2, y + lh), col),
                    CursorShape::Underline => {
                        c.fill_rect(Rect::new(x, y + lh - 2, x1, y + lh), col)
                    }
                }
            }
        }
        // Scrolled back: a hint where the live screen is.
        if self.view_back > 0 && !coarse {
            let s = format!("\u{2193} {} more line(s)", self.view_back);
            let tw = c.text_width(&s, &info.font) + 12;
            let r = Rect::new(w - tw - 8, h - lh - 8, w - 8, h - 4);
            c.fill_rect(
                r,
                rgb(blend(self.theme.background, self.theme.foreground, 0.15)),
            );
            c.text_out(
                Point::new(
                    r.left + 6,
                    r.top + (r.height() - c.text_height(&info.font)) / 2,
                ),
                &s,
                &info.font,
                rgb(self.theme.foreground),
            );
        }
    }
}

crate::impl_component!(Terminal, class = "Terminal", control = ctl);

impl Component for Terminal {
    fn wants_idle(&self) -> bool {
        self.ctl.focused || self.drag.is_some()
    }
    fn idle(&mut self, _app: &mut App) {
        if self.ctl.focused && self.screen.cursor_blink {
            let on = (self.blink_epoch.elapsed().as_millis() / 530).is_multiple_of(2);
            if on != self.blink_on {
                self.blink_on = on;
                self.ctl.invalidate();
            }
        }
        // Dragging past the edge scrolls.
        if let (Some(_), Some(p)) = (self.drag, self.mouse) {
            if p.y < 0 {
                self.scroll_by(1);
                self.drag_to(p);
            } else if p.y >= self.ctl.height() {
                self.scroll_by(-1);
                self.drag_to(p);
            }
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.kill();
    }
}

impl Control for Terminal {
    fn native_kind(&self) -> NativeKind {
        NativeKind::ScrollBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn text_input_rect(&self) -> Option<Rect> {
        if self.view_back != 0 || self.exit_code.is_some() {
            return None;
        }
        let (cr, cc) = self.screen.cursor();
        let o = self.origin();
        let x = o.x + (cc as f64 * self.char_w.get()).round() as i32;
        let y = o.y + cr as i32 * self.line_h.get();
        Some(Rect::new(x, y, x + 1, y + self.line_h.get()))
    }
    fn wants_key(&self, _key: VirtualKey, _shift: ShiftState) -> bool {
        // Tab, Enter and Escape belong to the program.
        true
    }
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        let total = self.screen.line_count() as i32;
        let page = self.screen.rows() as i32;
        let v =
            (!self.screen.alternate() && self.screen.scrollback_len() > 0).then(|| ScrollBarInfo {
                range: total,
                page,
                position: total - page - self.view_back as i32,
            });
        (None, v)
    }
    fn scroll(&mut self, _app: &mut App, args: ScrollArgs) {
        if args.horizontal {
            return;
        }
        let page = self.screen.rows().saturating_sub(1).max(1) as isize;
        match args.code {
            ScrollCode::LineUp => self.scroll_by(1),
            ScrollCode::LineDown => self.scroll_by(-1),
            ScrollCode::PageUp => self.scroll_by(page),
            ScrollCode::PageDown => self.scroll_by(-page),
            ScrollCode::Track(p) => {
                let top = self.screen.line_count() as i32 - self.screen.rows() as i32;
                let back = (top - p).max(0) as usize;
                self.view_back = back.min(self.screen.scrollback_len());
                self.ctl.invalidate();
            }
            ScrollCode::Top => self.scroll_by(isize::MAX / 2),
            ScrollCode::Bottom => self.scroll_to_bottom(),
        }
    }
    fn resize(&mut self, app: &mut App) {
        self.measure_app(app);
        self.fit_screen();
        crate::fire!(self.ctl.on_resize, app, self, &mut ());
    }
    fn font_changed(&mut self, app: &mut App) {
        self.measure_app(app);
        self.fit_screen();
        self.ctl.invalidate();
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let notches = (args.delta.abs() / 120).max(1) as isize;
        let up = args.delta > 0;
        if args.shift.contains(ShiftKey::Ctrl) {
            // Ctrl+wheel zooms the text, like the editor's.
            self.zoom_by(
                app,
                if up {
                    notches as i32
                } else {
                    -(notches as i32)
                },
            );
            args.handled = true;
            return;
        }
        if self.screen.alternate() && self.is_running() {
            // Full-screen programs: wheel reports, or arrow keys.
            if let Some(p) = self.mouse
                && self.screen.mouse != MouseMode::Off
            {
                for _ in 0..notches {
                    self.report_mouse(if up { 64 } else { 65 }, p, false, ShiftState::default());
                }
            } else {
                let k = if up { VirtualKey::UP } else { VirtualKey::DOWN };
                if let Some(b) = encode_key(k, ShiftState::default(), self.screen.app_cursor) {
                    for _ in 0..notches * 3 {
                        self.write_input(&b);
                    }
                }
            }
        } else {
            self.scroll_by(if up { notches * 3 } else { -notches * 3 });
        }
        args.handled = true;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        self.on_mouse_down(app, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        self.mouse = Some(p);
        self.ctrl_down = args.shift.contains(ShiftKey::Ctrl);
        if self.drag.is_some() {
            self.drag_to(p);
            return;
        }
        self.update_hover_link();
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        let was = self.drag.take();
        if was.is_none() && self.screen.mouse != MouseMode::Off {
            // (X10 reporting says "released" with button 3; SGR names the button.)
            let btn = match args.button {
                MouseButton::Middle => 1,
                MouseButton::Right => 2,
                _ => 0,
            };
            self.report_mouse(btn, Point::new(args.x, args.y), true, args.shift);
        }
        if was.is_some() && self.copy_on_select && self.has_selection() {
            self.copy(app);
        }
        if self.sel.is_some_and(|(a, b)| a == b) {
            self.sel = None;
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.mouse = None;
        if self.hover_link.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if self.handle_key(app, key, args.shift) {
            args.key = None;
        }
    }
    fn key_up(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_up, app, self, args);
        if args.key == Some(VirtualKey::CONTROL) {
            self.ctrl_down = false;
            self.update_hover_link();
        }
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        self.type_char(ch);
        args.ch = None;
    }
    fn do_enter(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_enter, app, self, &mut ());
        if self.screen.focus_events {
            self.write_input(b"\x1b[I");
        }
        self.blink_epoch = Instant::now();
        self.ctl.invalidate();
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        if self.screen.focus_events {
            self.write_input(b"\x1b[O");
        }
        self.ctrl_down = false;
        self.hover_link = None;
        self.ctl.invalidate();
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_terminal(c, info);
    }
}

crate::published! {
    impl Terminal {
        @base ctl;
    }
}

/// `font` with the styles of a cell's `flags` (bold, italic, underline, strike) set.
fn styled(font: &Font, flags: u16) -> Font {
    let mut f = font.clone();
    for (flag, style) in [
        (attr::BOLD, FontStyle::Bold),
        (attr::ITALIC, FontStyle::Italic),
        (attr::UNDERLINE, FontStyle::Underline),
        (attr::STRIKE, FontStyle::StrikeOut),
    ] {
        if flags & flag != 0 {
            f.style.include(style);
        }
    }
    f
}

/// `font` when all its characters have one width; else the first fixed-width family the system has (a terminal
/// draws one character per cell, so a proportional font leaves gaps in words).
pub fn monospace_of(m: &dyn TextMetrics, font: &Font) -> Font {
    let fixed = |f: &Font| {
        let (narrow, wide) = (m.text_width("iiiiiiiiii", f), m.text_width("WWWWWWWWWW", f));
        narrow > 0 && narrow == wide
    };
    if m.character_cell().is_some() || fixed(font) {
        return font.clone();
    }
    for name in [
        "Cascadia Mono",
        "Cascadia Code",
        "Consolas",
        "Lucida Console",
        "Courier New",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Menlo",
        "Monaco",
        "Noto Sans Mono",
        "Monospace",
        "monospace",
    ] {
        let f = Font {
            name: name.into(),
            ..font.clone()
        };
        if fixed(&f) {
            return f;
        }
    }
    font.clone()
}
