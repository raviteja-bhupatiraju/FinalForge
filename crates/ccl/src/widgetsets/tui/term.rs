//! The real terminal: crossterm for raw mode, mouse, key, focus and resize events (on Windows through the
//! console API, elsewhere by parsing VT input), our own VT output.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    KeyboardEnhancementFlags, MouseButton as CtButton, MouseEventKind, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{self, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{cursor, execute};

use super::cell::*;
use super::features::{self, Features, Notify};
use super::host::*;
use crate::types::{MouseButton, ShiftKey, ShiftState, VirtualKey};

/// The terminal is in our hands (raw mode, alternate screen): to give back, also from a panic hook.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static KEYBOARD_ENHANCED: AtomicBool = AtomicBool::new(false);
/// A panic that was survived may have written its report onto the screen: draw all of it again (XPLAT-13).
static REPAINT: AtomicBool = AtomicBool::new(false);
static HOOK: std::sync::Once = std::sync::Once::new();
static UI_THREAD: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// Whether a panic ends the terminal session: only one on the UI thread that nothing catches.  A recovered
/// panic, or one on a worker thread, leaves the program running in the terminal (XPLAT-13).
pub fn hook_should_restore(is_ui_thread: bool, catching: bool) -> bool {
    is_ui_thread && !catching
}

/// Gives the terminal back: normal screen, cursor, mouse, line mode.  Safe to call twice.
pub fn restore_terminal() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = std::io::stdout();
    if KEYBOARD_ENHANCED.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        out,
        DisableFocusChange,
        DisableBracketedPaste,
        DisableMouseCapture
    );
    let _ = out.write_all(b"\x1b[0m\x1b[0 q\x1b[?7h\x1b[?2026l");
    let _ = out.write_all(b"\x1b]9;4;0;0\x07\x1b[?2027l");
    let _ = execute!(out, cursor::Show, LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
    let _ = out.flush();
}

static LOG: std::sync::OnceLock<Option<Mutex<std::fs::File>>> = std::sync::OnceLock::new();
static TRACE: std::sync::OnceLock<Option<Mutex<std::fs::File>>> = std::sync::OnceLock::new();
static GRID: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();

/// `CCL_TUI_GRID=file`: the last frame as handed to the encoder (a line `cols rows` and the cursor's column and row when it is shown, then one line per cell:
/// code point, foreground and background as `rrggbb`, attributes, width), for a test that replays the written
/// bytes in a terminal emulator and compares.
fn dump_grid(grid: &Grid, cursor: Option<CursorState>) {
    let Some(path) = GRID.get_or_init(|| std::env::var_os("CCL_TUI_GRID").map(Into::into)) else {
        return;
    };
    let mut s = match cursor {
        Some(c) => format!(
            "{} {} {} {}
",
            grid.cols, grid.rows, c.col, c.row
        ),
        None => format!(
            "{} {}
",
            grid.cols, grid.rows
        ),
    };
    for c in &grid.cells {
        s.push_str(&format!(
            "{} {:02x}{:02x}{:02x} {:02x}{:02x}{:02x} {} {}
",
            c.ch as u32, c.fg.0, c.fg.1, c.fg.2, c.bg.0, c.bg.1, c.bg.2, c.attrs, c.width
        ));
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// `CCL_TUI_TRACE=file`: the events the terminal delivered, one per line.
fn trace(ev: &TermEvent) {
    if let Some(log) = TRACE.get_or_init(|| {
        std::env::var_os("CCL_TUI_TRACE")
            .and_then(|p| std::fs::File::create(p).ok())
            .map(Mutex::new)
    }) && let Ok(mut f) = log.lock()
    {
        let _ = writeln!(f, "{ev:?}");
    }
}

enum Msg {
    Event(Event),
    Wake,
    Gone,
}

/// A terminal driven through crossterm.
pub struct CrosstermHost {
    enc: Encoder,
    caps: Caps,
    size: (usize, usize),
    rx: Receiver<Msg>,
    tx: Sender<Msg>,
    /// Release events arrive (the kitty keyboard protocol): else a release is made up after each press.
    releases: bool,
    last_title: String,
    last_pointer: String,
    last_progress: Option<u8>,
    features: Features,
    /// The characters the terminal shows (`term_compat`).
    glyphs: super::term_compat::Glyphs,
    /// Answers to the start-up probes that arrive late (a slow link): not typing.
    late: super::probe::LateReplies,
}

impl CrosstermHost {
    /// Takes over the terminal.  `Err` when standard input and output are not a terminal.
    pub fn new() -> Result<CrosstermHost, String> {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            return Err("standard input and output are not a terminal".into());
        }
        #[cfg(unix)]
        sig::save_termios();
        terminal::enable_raw_mode().map_err(|e| format!("raw mode: {e}"))?;
        // From here on everything that fails gives the terminal back (XPLAT-14).
        ACTIVE.store(true, Ordering::SeqCst);
        match Self::start() {
            Ok(host) => {
                #[cfg(unix)]
                sig::install();
                Ok(host)
            }
            Err(e) => {
                restore_terminal();
                Err(e)
            }
        }
    }

    fn start() -> Result<CrosstermHost, String> {
        let caps = Caps::detect();
        let mut features = Features::detect();
        let mut out = std::io::stdout();
        // (On Windows this also turns on VT processing, which our own sequences need.)
        execute!(
            out,
            EnterAlternateScreen,
            cursor::Hide,
            terminal::Clear(ClearType::All)
        )
        .map_err(|e| e.to_string())?;
        // A panic that ends the program leaves the terminal usable and its message readable.
        let _ = UI_THREAD.set(std::thread::current().id());
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let ui = UI_THREAD.get() == Some(&std::thread::current().id());
                if hook_should_restore(ui, crate::fault::catching()) {
                    restore_terminal();
                } else if ACTIVE.load(Ordering::SeqCst) {
                    REPAINT.store(true, Ordering::SeqCst);
                }
                previous(info);
            }));
        });
        let _ = execute!(
            out,
            EnableMouseCapture,
            EnableBracketedPaste,
            EnableFocusChange
        );
        let _ = out.write_all(b"\x1b[?7l");
        // The kitty keyboard protocol, where the terminal has it: unambiguous keys and key releases.
        // Ask the terminal what it is (the table of known terminals decides when it does not answer).
        let mut late = super::probe::LateReplies::default();
        if std::env::var("CCL_TUI_PROBE").map_or(true, |v| v != "0") {
            let replies = super::probe::ask();
            if !replies.is_empty() && !super::probe::replies_done(&replies) {
                // The answers were not all in: the rest is kept out of the program when it comes (XPLAT-15).
                late.arm(std::time::Instant::now());
            }
            if !replies.is_empty() {
                features.apply_replies(&replies);
                if let Ok(v) = std::env::var("CCL_TUI_FEATURES") {
                    features.apply_overrides(&v);
                }
            }
        }
        // On Windows the console reports key releases itself.
        let mut releases = cfg!(windows);
        if terminal::supports_keyboard_enhancement().unwrap_or(false)
            && execute!(
                out,
                PushKeyboardEnhancementFlags(
                    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                )
            )
            .is_ok()
        {
            KEYBOARD_ENHANCED.store(true, Ordering::SeqCst);
            releases = true;
        }
        super::keyfall::set_lacking(KEYBOARD_ENHANCED.load(Ordering::SeqCst), cfg!(windows));
        crate::widgetset::set_shortcut_display(super::keyfall::shown);
        let _ = out.flush();
        let (tx, rx) = channel();
        let reader = tx.clone();
        std::thread::Builder::new()
            .name("ccl-tui-input".into())
            .spawn(move || {
                while let Ok(ev) = crossterm::event::read() {
                    // The Windows console has no bracketed paste: a paste is a burst of key events.
                    let mut batch = vec![ev];
                    while cfg!(windows)
                        && batch.len() < 8192
                        && crossterm::event::poll(Duration::ZERO).unwrap_or(false)
                        && let Ok(e) = crossterm::event::read()
                    {
                        batch.push(e);
                    }
                    for ev in paste_runs(batch) {
                        if reader.send(Msg::Event(ev)).is_err() {
                            return;
                        }
                    }
                }
                let _ = reader.send(Msg::Gone);
            })
            .map_err(|e| e.to_string())?;
        let size = terminal::size()
            .map(|(c, r)| (c as usize, r as usize))
            .unwrap_or((80, 24));
        let mut enc = Encoder::new(caps.clone());
        enc.set_features(features.clone());
        if features.grapheme {
            Self::write(b"\x1b[?2027h");
        }
        let glyphs = super::term_compat::Glyphs::from_env(caps.unicode, |k| std::env::var(k).ok());
        Ok(CrosstermHost {
            enc,
            caps,
            size,
            rx,
            tx,
            releases,
            last_title: String::new(),
            last_pointer: String::new(),
            last_progress: None,
            features,
            glyphs,
            late,
        })
    }

    fn write(bytes: &[u8]) {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(bytes);
        let _ = out.flush();
        // `CCL_TUI_LOG=file`: the bytes written to the terminal, for a look at what a frame costs.
        if let Some(log) = LOG.get_or_init(|| {
            std::env::var_os("CCL_TUI_LOG")
                .and_then(|p| std::fs::File::create(p).ok())
                .map(Mutex::new)
        }) && let Ok(mut f) = log.lock()
        {
            let _ = f.write_all(bytes);
        }
    }

    fn translate(&mut self, msg: Msg, out: &mut Vec<TermEvent>) {
        match msg {
            Msg::Wake => {}
            Msg::Gone => out.push(TermEvent::Quit),
            Msg::Event(ev) => match ev {
                Event::Key(k) => {
                    if k.kind != KeyEventKind::Release
                        && self
                            .late
                            .takes(std::time::Instant::now(), k.code, k.modifiers)
                    {
                        return;
                    }
                    let Some((key, shift, ch)) = map_key(k.code, k.modifiers) else {
                        return;
                    };
                    match k.kind {
                        KeyEventKind::Press | KeyEventKind::Repeat => {
                            out.push(TermEvent::Key {
                                key,
                                shift,
                                ch,
                                release: false,
                            });
                            if !self.releases {
                                out.push(TermEvent::Key {
                                    key,
                                    shift,
                                    ch,
                                    release: true,
                                });
                            }
                        }
                        KeyEventKind::Release => {
                            if self.releases {
                                out.push(TermEvent::Key {
                                    key,
                                    shift,
                                    ch,
                                    release: true,
                                });
                            }
                        }
                    }
                }
                Event::Mouse(m) => {
                    let shift = map_mods(m.modifiers);
                    let btn = |b: CtButton| match b {
                        CtButton::Left => MouseButton::Left,
                        CtButton::Right => MouseButton::Right,
                        CtButton::Middle => MouseButton::Middle,
                    };
                    let kind = match m.kind {
                        MouseEventKind::Down(b) => MouseKind::Down(btn(b)),
                        MouseEventKind::Up(b) => MouseKind::Up(btn(b)),
                        MouseEventKind::Drag(b) => MouseKind::Drag(btn(b)),
                        MouseEventKind::Moved => MouseKind::Move,
                        MouseEventKind::ScrollUp => MouseKind::Wheel { dx: 0, dy: 1 },
                        MouseEventKind::ScrollDown => MouseKind::Wheel { dx: 0, dy: -1 },
                        MouseEventKind::ScrollLeft => MouseKind::Wheel { dx: -1, dy: 0 },
                        MouseEventKind::ScrollRight => MouseKind::Wheel { dx: 1, dy: 0 },
                    };
                    out.push(TermEvent::Mouse {
                        kind,
                        col: m.column as i32,
                        row: m.row as i32,
                        shift,
                    });
                }
                Event::Paste(s) => out.push(TermEvent::Paste(s)),
                Event::FocusGained => {
                    // Whatever happened while away: draw it all again.
                    self.enc.invalidate();
                    out.push(TermEvent::Focus(true));
                }
                Event::FocusLost => out.push(TermEvent::Focus(false)),
                Event::Resize(c, r) => {
                    self.size = (c as usize, r as usize);
                    self.enc.invalidate();
                    out.push(TermEvent::Resize {
                        cols: c as usize,
                        rows: r as usize,
                    });
                }
            },
        }
    }
}

/// The text a key event types (`\n` for Enter, `\t` for Tab), when it is plain typing.
fn typed(ev: &Event) -> Option<char> {
    let Event::Key(k) = ev else { return None };
    if k.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    match k.code {
        KeyCode::Char(c) if !c.is_control() => Some(c),
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        _ => None,
    }
}

/// Events that arrived together, with each run of typed keys that is a paste (eight or more, with a line break or
/// a tab in it, or twenty-four or more) made one `Paste`.  A person does not type that fast.
pub fn paste_runs(events: Vec<Event>) -> Vec<Event> {
    let mut out = Vec::with_capacity(events.len());
    let mut i = 0;
    while i < events.len() {
        let mut j = i;
        let mut text = String::new();
        let mut presses = 0;
        // Key releases between the presses belong to the run.
        while j < events.len() {
            match (&events[j], typed(&events[j])) {
                (Event::Key(k), Some(c)) if k.kind != KeyEventKind::Release => {
                    text.push(c);
                    presses += 1;
                }
                (Event::Key(k), Some(_)) if k.kind == KeyEventKind::Release => {}
                _ => break,
            }
            j += 1;
        }
        let breaks = text.contains(['\n', '\t']);
        if presses >= 8 && (breaks || presses >= 24) {
            out.push(Event::Paste(text));
            i = j;
        } else {
            out.push(events[i].clone());
            i += 1;
        }
    }
    out
}

/// The modifiers as CCL's shift state.
pub fn map_mods(m: KeyModifiers) -> ShiftState {
    let mut s = ShiftState::empty();
    if m.contains(KeyModifiers::SHIFT) {
        s.include(ShiftKey::Shift);
    }
    if m.contains(KeyModifiers::CONTROL) {
        s.include(ShiftKey::Ctrl);
    }
    if m.contains(KeyModifiers::ALT) {
        s.include(ShiftKey::Alt);
    }
    if m.contains(KeyModifiers::SUPER) || m.contains(KeyModifiers::META) {
        s.include(ShiftKey::Meta);
    }
    s
}

/// A key as CCL sees it: the virtual key (0: none), the modifiers and the character it types.  `None` for keys
/// CCL has no use for.
pub fn map_key(
    code: KeyCode,
    mods: KeyModifiers,
) -> Option<(VirtualKey, ShiftState, Option<char>)> {
    let mut mods = mods;
    let (key, ch) = match code {
        KeyCode::Char(c) => {
            // AltGr arrives as Ctrl+Alt: a plain character (but not an ASCII letter or digit: that is Ctrl+Alt+key,
            // a shortcut, and AltGr does not type them).
            if mods.contains(KeyModifiers::CONTROL)
                && mods.contains(KeyModifiers::ALT)
                && !c.is_control()
                && !c.is_ascii_alphanumeric()
            {
                mods.remove(KeyModifiers::CONTROL | KeyModifiers::ALT);
            }
            // A letter typed with Shift is capital, the key is the same.
            let key = if c.is_ascii_alphanumeric() || c == ' ' {
                VirtualKey::from_char(c)
            } else {
                // Punctuation: the OEM key, when there is one (a `!` has none: it is Shift+1, typed text).
                let k = VirtualKey::from_char(c);
                if (0xBA..=0xDE).contains(&k.0) {
                    k
                } else {
                    VirtualKey(0)
                }
            };
            (key, Some(c))
        }
        KeyCode::Enter => (VirtualKey::RETURN, None),
        KeyCode::Backspace => (VirtualKey::BACK, None),
        KeyCode::Tab => (VirtualKey::TAB, None),
        KeyCode::BackTab => {
            mods |= KeyModifiers::SHIFT;
            (VirtualKey::TAB, None)
        }
        KeyCode::Esc => (VirtualKey::ESCAPE, None),
        KeyCode::Left => (VirtualKey::LEFT, None),
        KeyCode::Right => (VirtualKey::RIGHT, None),
        KeyCode::Up => (VirtualKey::UP, None),
        KeyCode::Down => (VirtualKey::DOWN, None),
        KeyCode::Home => (VirtualKey::HOME, None),
        KeyCode::End => (VirtualKey::END, None),
        KeyCode::PageUp => (VirtualKey::PRIOR, None),
        KeyCode::PageDown => (VirtualKey::NEXT, None),
        KeyCode::Delete => (VirtualKey::DELETE, None),
        KeyCode::Insert => (VirtualKey::INSERT, None),
        KeyCode::Menu => (VirtualKey(0x5D), None),
        KeyCode::F(n) if (1..=24).contains(&n) => (VirtualKey(0x6F + n as u16), None),
        _ => return None,
    };
    Some((key, map_mods(mods), ch))
}

impl TermHost for CrosstermHost {
    fn name(&self) -> &'static str {
        "terminal"
    }
    fn size(&self) -> (usize, usize) {
        self.size
    }
    fn caps(&self) -> Caps {
        self.caps.clone()
    }
    fn present(&mut self, grid: &Grid, cursor: Option<CursorState>) {
        if REPAINT.swap(false, Ordering::SeqCst) {
            self.enc.invalidate();
        }
        let mut buf = Vec::with_capacity(4096);
        if super::term_compat::needed(self.caps.depth, self.glyphs) {
            let mut g = grid.clone();
            super::term_compat::adapt(&mut g, self.caps.depth, self.glyphs);
            self.enc.frame(&g, cursor, &mut buf);
            dump_grid(&g, cursor);
        } else {
            self.enc.frame(grid, cursor, &mut buf);
            dump_grid(grid, cursor);
        }
        if !buf.is_empty() {
            Self::write(&buf);
        }
    }
    fn pump(&mut self, timeout: Option<Duration>, out: &mut Vec<TermEvent>) {
        let first = match timeout {
            Some(t) if t.is_zero() => self.rx.try_recv().ok(),
            Some(t) => self.rx.recv_timeout(t).ok(),
            None => self.rx.recv().ok(),
        };
        let Some(first) = first else { return };
        let from = out.len();
        self.translate(first, out);
        while let Ok(m) = self.rx.try_recv() {
            self.translate(m, out);
        }
        out[from..].iter().for_each(trace);
    }
    fn set_title(&mut self, title: &str) {
        if self.last_title != title {
            self.last_title = title.to_string();
            Self::write(&osc_title(title));
        }
    }
    fn set_clipboard(&mut self, text: &str) -> bool {
        if self.caps.osc52 {
            Self::write(&osc52_set(text));
            return true;
        }
        false
    }
    fn bell(&mut self) {
        Self::write(b"\x07");
    }
    fn set_depth(&mut self, depth: ColorDepth) {
        self.caps.depth = depth;
        self.enc.set_depth(depth);
    }
    fn features(&self) -> Features {
        self.features.clone()
    }
    fn set_progress(&mut self, percent: Option<u8>) {
        if self.features.progress && self.last_progress != percent {
            self.last_progress = percent;
            Self::write(&features::osc_progress(percent));
        }
    }
    fn notify(&mut self, title: &str, body: &str) {
        if self.features.notify != Notify::None {
            Self::write(&features::osc_notify(self.features.notify, title, body));
        }
    }
    fn set_pointer(&mut self, name: &str) {
        if self.features.pointer && self.last_pointer != name {
            self.last_pointer = name.to_string();
            Self::write(&super::features::osc_pointer(name));
        }
    }
    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let tx = Mutex::new(self.tx.clone());
        Some(Arc::new(move || {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(Msg::Wake);
            }
        }))
    }
    fn dark_mode(&self) -> Option<bool> {
        if let Some((r, g, b)) = self.features.background {
            return Some(Rgb(r, g, b).lum() < 128);
        }
        // COLORFGBG is "fg;bg" palette indexes (rxvt, Konsole, some others); a dark background is 0-6 or 8.
        let v = std::env::var("COLORFGBG").ok()?;
        let bg: u32 = v.rsplit(';').next()?.parse().ok()?;
        Some(bg <= 6 || bg == 8)
    }
    fn terminate(&mut self) {
        restore_terminal();
    }
}

impl Drop for CrosstermHost {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// Giving the terminal back on SIGTERM and SIGHUP, and at `process::exit` (XPLAT-14).
#[cfg(unix)]
mod sig {
    use super::*;
    use std::sync::{Once, OnceLock};

    static SAVED: OnceLock<libc::termios> = OnceLock::new();
    static INSTALL: Once = Once::new();
    /// What `restore_terminal` writes, as one string, for a handler that may not allocate.
    const RESTORE: &[u8] = b"\x1b[?1004l\x1b[?2004l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1015l\x1b[?1006l\x1b[0m\x1b[0 q\x1b[?7h\x1b[?2026l\x1b[?25h\x1b[?1049l";

    pub fn save_termios() {
        // SAFETY: tcgetattr fills a plain struct.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) == 0 {
                let _ = SAVED.set(t);
            }
        }
    }

    extern "C" fn on_signal(sig: libc::c_int) {
        if ACTIVE.swap(false, Ordering::SeqCst) {
            // SAFETY: write and tcsetattr are async-signal-safe; the buffers are static.
            unsafe {
                if KEYBOARD_ENHANCED.load(Ordering::SeqCst) {
                    let pop = b"\x1b[<u";
                    libc::write(1, pop.as_ptr().cast(), pop.len());
                }
                libc::write(1, RESTORE.as_ptr().cast(), RESTORE.len());
                if let Some(t) = SAVED.get() {
                    libc::tcsetattr(0, libc::TCSANOW, t);
                }
            }
        }
        // SAFETY: back to the default action, so the exit status is the signal's.
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
    }

    extern "C" fn at_exit() {
        restore_terminal();
    }

    pub fn install() {
        INSTALL.call_once(|| {
            // SAFETY: handlers are only put where the disposition is still the default.
            unsafe {
                for sig in [libc::SIGTERM, libc::SIGHUP] {
                    let mut old: libc::sigaction = std::mem::zeroed();
                    if libc::sigaction(sig, std::ptr::null(), &mut old) == 0
                        && old.sa_sigaction == libc::SIG_DFL
                    {
                        libc::signal(sig, on_signal as extern "C" fn(libc::c_int) as usize);
                    }
                }
                libc::atexit(at_exit);
            }
        });
    }
}
