//! Asking the terminal what it is: probes written once at start, in raw mode, and the answers read straight from
//! the console before the event reader (crossterm) takes the input over.  The questions end with a DA1 sentinel,
//! which every terminal that answers anything answers last, so the wait ends when it arrives; a terminal that
//! answers nothing costs `TIMEOUT` and the table of known terminals decides.

use std::io::Write;
use std::time::{Duration, Instant};

use super::cell::Rgb;

/// How long a terminal that does not answer is waited for.
pub const TIMEOUT: Duration = Duration::from_millis(150);

/// The wait for the answers: 150 ms, 1000 ms over ssh, `CCL_TUI_PROBE_MS=<n>` overrides both (XPLAT-15).
pub fn timeout_for(override_ms: Option<&str>, over_ssh: bool) -> Duration {
    if let Some(n) = override_ms.and_then(|v| v.trim().parse::<u64>().ok()) {
        return Duration::from_millis(n.min(10_000));
    }
    if over_ssh {
        Duration::from_millis(1000)
    } else {
        TIMEOUT
    }
}

fn timeout() -> Duration {
    let ms = std::env::var("CCL_TUI_PROBE_MS").ok();
    let ssh = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
    timeout_for(ms.as_deref(), ssh)
}

/// How long after an unfinished probe the answers that come late are kept away from the program.
pub const LATE_WINDOW: Duration = Duration::from_secs(3);

/// Drops the key events that are the late answer to a probe (the reply arrives after the wait gave up and the
/// input reader takes it for typing): `ESC ] ... ESC \`, `ESC [ ... c`, `ESC P ...`, `ESC _ ...`.
#[derive(Default)]
pub struct LateReplies {
    until: Option<Instant>,
    state: Late,
    count: usize,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Late {
    #[default]
    Idle,
    /// After a bare ESC: the next character tells what follows.
    Opened,
    Csi,
    Str,
}

impl LateReplies {
    /// Starts watching for late answers until `now + LATE_WINDOW`.
    pub fn arm(&mut self, now: Instant) {
        self.until = Some(now + LATE_WINDOW);
        self.state = Late::Idle;
    }
    /// Whether this key press belongs to a late answer (and is to be dropped).
    pub fn takes(
        &mut self,
        now: Instant,
        code: crossterm::event::KeyCode,
        mods: crossterm::event::KeyModifiers,
    ) -> bool {
        use crossterm::event::{KeyCode, KeyModifiers};
        let Some(until) = self.until else {
            return false;
        };
        if now > until {
            self.until = None;
            self.state = Late::Idle;
            return false;
        }
        let alt = mods.contains(KeyModifiers::ALT);
        let kind_of = |c: char| match c {
            '[' => Some(Late::Csi),
            ']' | 'P' | '_' => Some(Late::Str),
            _ => None,
        };
        match self.state {
            Late::Idle => {
                let start = match code {
                    KeyCode::Esc => Some(Late::Opened),
                    KeyCode::Char(c) if alt => kind_of(c),
                    _ => None,
                };
                match start {
                    Some(st) => {
                        self.state = st;
                        self.count = 0;
                        true
                    }
                    None => false,
                }
            }
            Late::Opened => {
                self.count += 1;
                match code {
                    KeyCode::Char(c) => self.state = kind_of(c).unwrap_or(Late::Idle),
                    _ => self.state = Late::Idle,
                }
                true
            }
            st => {
                self.count += 1;
                let ends = match (st, code) {
                    (Late::Csi, KeyCode::Char(c)) => {
                        if c == 'c' {
                            // The DA1 sentinel: nothing more is coming.
                            self.until = None;
                        }
                        ('@'..='~').contains(&c)
                    }
                    (Late::Str, KeyCode::Char('\\')) => true,
                    (Late::Str, KeyCode::Char('g')) => mods.contains(KeyModifiers::CONTROL),
                    _ => false,
                };
                if ends || self.count >= 64 {
                    self.state = Late::Idle;
                }
                true
            }
        }
    }
}

/// The probes: DA1 is last.  DECRQM for synchronized output, grapheme clusters, theme notifications, focus events,
/// win32-input-mode and bracketed paste; the kitty keyboard flags; the background color; the cell size in pixels;
/// the terminal's name and version; a kitty graphics query.
pub fn probes() -> &'static [u8] {
    b"\x1b[?2026$p\x1b[?2027$p\x1b[?2031$p\x1b[?1004$p\x1b[?9001$p\x1b[?2004$p\x1b[?u\x1b]11;?\x1b\\\x1b[16t\x1b[>q\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c"
}

/// Whether the DA1 sentinel's answer (`CSI ? ... c`) is in `bytes`: everything before it has been answered.
pub fn replies_done(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 <= bytes.len() {
        if bytes[i] == 0x1b && bytes[i + 1] == b'[' && bytes[i + 2] == b'?' {
            let mut j = i + 3;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b';') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'c' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// The cell size in pixels from the reply to `CSI 16 t` (`CSI 6 ; height ; width t`).
pub fn parse_cell_px(bytes: &[u8]) -> Option<(i32, i32)> {
    let s = String::from_utf8_lossy(bytes);
    let i = s.find("\x1b[6;")?;
    let rest = &s[i + 4..];
    let end = rest.find('t')?;
    let mut it = rest[..end].split(';').map(str::parse::<i32>);
    let (h, w) = (it.next()?.ok()?, it.next()?.ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

/// The terminal's background from the reply to `OSC 11 ; ?` (`OSC 11 ; rgb:RRRR/GGGG/BBBB`).
pub fn parse_background(bytes: &[u8]) -> Option<Rgb> {
    let s = String::from_utf8_lossy(bytes);
    let i = s.find("\x1b]11;rgb:")?;
    let rest = &s[i + 9..];
    let end = rest.find(['\x07', '\x1b']).unwrap_or(rest.len());
    let mut it = rest[..end].split('/').map(|h| {
        let h = h.trim();
        let v = u32::from_str_radix(h, 16).ok()?;
        // 1 to 4 hex digits: scale to 8 bits.
        let max = (1u32 << (4 * h.len().clamp(1, 4))) - 1;
        Some((v * 255 / max) as u8)
    });
    Some(Rgb(it.next()??, it.next()??, it.next()??))
}

/// One key record of win32-input-mode (`CSI Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`).  The mode is detected
/// (`Features::win32_input`) but not switched on yet, so only the tests use the parser for now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Win32Key {
    pub vk: u16,
    pub scan: u16,
    pub ch: u32,
    pub down: bool,
    /// The control key state (`dwControlKeyState`).
    pub state: u32,
    pub repeat: u16,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Win32Key {
    pub const RIGHT_ALT: u32 = 0x1;
    pub const LEFT_ALT: u32 = 0x2;
    pub const RIGHT_CTRL: u32 = 0x4;
    pub const LEFT_CTRL: u32 = 0x8;
    pub const SHIFT: u32 = 0x10;

    pub fn shift(&self) -> bool {
        self.state & Self::SHIFT != 0
    }
    pub fn ctrl(&self) -> bool {
        self.state & (Self::LEFT_CTRL | Self::RIGHT_CTRL) != 0
    }
    pub fn alt(&self) -> bool {
        self.state & (Self::LEFT_ALT | Self::RIGHT_ALT) != 0
    }
    /// AltGr arrives as right Alt with Ctrl: a plain character.
    pub fn alt_gr(&self) -> bool {
        self.state & Self::RIGHT_ALT != 0 && self.ctrl() && self.ch >= 0x20
    }
}

/// The records in `bytes` and what is left over (an incomplete record, or text that is not a record).
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_win32_input(bytes: &[u8]) -> (Vec<Win32Key>, Vec<u8>) {
    let mut keys = Vec::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b
            && bytes.get(i + 1) == Some(&b'[')
            && let Some(end) = bytes[i + 2..]
                .iter()
                .position(|b| !(b.is_ascii_digit() || *b == b';'))
            && bytes[i + 2 + end] == b'_'
        {
            let nums: Vec<u32> = std::str::from_utf8(&bytes[i + 2..i + 2 + end])
                .unwrap_or("")
                .split(';')
                .map(|n| n.parse().unwrap_or(0))
                .collect();
            if nums.len() >= 4 {
                keys.push(Win32Key {
                    vk: nums[0] as u16,
                    scan: nums[1] as u16,
                    ch: nums[2],
                    down: nums[3] != 0,
                    state: nums.get(4).copied().unwrap_or(0),
                    repeat: nums.get(5).copied().unwrap_or(1).max(1) as u16,
                });
            }
            i += 3 + end;
            continue;
        }
        rest.push(bytes[i]);
        i += 1;
    }
    (keys, rest)
}

/// Writes `probes()` and reads the answers until the sentinel or `TIMEOUT`.  Empty where the console cannot be read
/// this way.  The terminal must be in raw mode.
pub fn ask() -> Vec<u8> {
    if input_pending() {
        // The user already typed: asking would swallow it, and the table of known terminals decides.
        return Vec::new();
    }
    let mut out = std::io::stdout();
    if out.write_all(probes()).is_err() || out.flush().is_err() {
        return Vec::new();
    }
    let start = Instant::now();
    let mut got = Vec::new();
    read_replies(&mut got, start, timeout());
    got
}

#[cfg(unix)]
fn input_pending() -> bool {
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid pollfd; a zero timeout does not wait.
    unsafe { libc::poll(&mut fd, 1, 0) > 0 }
}

#[cfg(not(unix))]
fn input_pending() -> bool {
    false
}

#[cfg(windows)]
fn read_replies(got: &mut Vec<u8>, start: Instant, limit: Duration) {
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_INPUT, GetConsoleMode, GetNumberOfConsoleInputEvents, GetStdHandle,
        INPUT_RECORD, KEY_EVENT, ReadConsoleInputW, STD_INPUT_HANDLE, SetConsoleMode,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(h, &mut mode) == 0 {
            return;
        }
        SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_INPUT);
        let mut units: Vec<u16> = Vec::new();
        while start.elapsed() < limit && !replies_done(got) {
            let left = limit.saturating_sub(start.elapsed()).as_millis() as u32;
            if WaitForSingleObject(h, left.max(1)) != WAIT_OBJECT_0 {
                continue;
            }
            let mut n = 0u32;
            if GetNumberOfConsoleInputEvents(h, &mut n) == 0 || n == 0 {
                continue;
            }
            let mut recs: Vec<INPUT_RECORD> = vec![std::mem::zeroed(); n.min(256) as usize];
            let mut read = 0u32;
            if ReadConsoleInputW(h, recs.as_mut_ptr(), recs.len() as u32, &mut read) == 0 {
                break;
            }
            for r in &recs[..read as usize] {
                if r.EventType as u32 == KEY_EVENT as u32 {
                    let k = r.Event.KeyEvent;
                    if k.bKeyDown != 0 && k.uChar.UnicodeChar != 0 {
                        units.push(k.uChar.UnicodeChar);
                    }
                }
            }
            got.clear();
            got.extend(String::from_utf16_lossy(&units).bytes());
        }
        SetConsoleMode(h, mode);
    }
}

#[cfg(unix)]
fn read_replies(got: &mut Vec<u8>, start: Instant, limit: Duration) {
    // stdin is in raw mode: poll and read the bytes.
    while start.elapsed() < limit && !replies_done(got) {
        let left = limit.saturating_sub(start.elapsed()).as_millis() as i32;
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid pollfd, and a buffer that outlives the read.
        let ready = unsafe { libc::poll(&mut fd, 1, left.max(1)) };
        if ready <= 0 {
            continue;
        }
        let mut buf = [0u8; 512];
        let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            break;
        }
        got.extend_from_slice(&buf[..n as usize]);
    }
}

#[cfg(not(any(windows, unix)))]
fn read_replies(_got: &mut Vec<u8>, _start: Instant, _limit: Duration) {}
