//! A VT500-style escape sequence parser (Paul Williams' state machine,
//! trimmed to what xterm-compatible programs send): UTF-8 text, C0
//! controls, `ESC` sequences, `CSI` sequences with `;` parameters and `:`
//! sub-parameters, and `OSC` strings.  `DCS`, `SOS`, `PM` and `APC`
//! strings are skipped.  C1 controls are not recognized (in UTF-8 their
//! bytes belong to characters).

/// What the parser found.
pub trait Perform {
    /// A character to show.
    fn print(&mut self, c: char);
    /// A C0 control (`\n`, `\r`, `\x08`, `\x07`...).
    fn execute(&mut self, byte: u8);
    /// `CSI` [`private`] params [intermediates] `action`.  `params` holds
    /// one group per `;`-separated parameter; a group has more than one
    /// value when `:` sub-parameters were given.  A missing value is 0.
    fn csi(&mut self, params: &[Vec<u16>], private: Option<u8>, intermediates: &[u8], action: char);
    /// `ESC` [intermediates] `byte`.
    fn esc(&mut self, intermediates: &[u8], byte: u8);
    /// `OSC` string, split at `;`.
    fn osc(&mut self, params: &[&[u8]]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    Osc,
    /// `DCS`, `SOS`, `PM`, `APC`: skipped up to `ST` (or `BEL`).
    Skip,
}

const MAX_PARAMS: usize = 32;
/// Intermediate bytes kept for one `ESC`/`CSI` sequence (real ones use one
/// or two).
const MAX_INTERMEDIATES: usize = 4;
const MAX_OSC: usize = 4096;

/// The parser; feed it bytes with [`Parser::advance`].
#[derive(Debug)]
pub struct Parser {
    state: State,
    params: Vec<Vec<u16>>,
    /// Digits seen for the current value.
    private: Option<u8>,
    intermediates: Vec<u8>,
    osc: Vec<u8>,
    /// `ESC` seen inside a string: `\` ends it.
    string_esc: bool,
    utf8: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
}

impl Default for Parser {
    fn default() -> Self {
        Parser {
            state: State::Ground,
            params: Vec::new(),
            private: None,
            intermediates: Vec::new(),
            osc: Vec::new(),
            string_esc: false,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
        }
    }
}

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses `bytes`, calling `p` for what they hold.  A sequence split
    /// between calls continues in the next.
    pub fn advance(&mut self, p: &mut dyn Perform, bytes: &[u8]) {
        for &b in bytes {
            self.byte(p, b);
        }
    }

    fn clear(&mut self) {
        self.params.clear();
        self.private = None;
        self.intermediates.clear();
    }

    fn byte(&mut self, p: &mut dyn Perform, b: u8) {
        // A UTF-8 sequence in progress (text only comes in the ground state).
        if self.utf8_need > 0 {
            if b & 0xC0 == 0x80 {
                self.utf8[self.utf8_len] = b;
                self.utf8_len += 1;
                if self.utf8_len == self.utf8_need {
                    let c = std::str::from_utf8(&self.utf8[..self.utf8_len])
                        .ok()
                        .and_then(|s| s.chars().next())
                        .unwrap_or('\u{FFFD}');
                    self.utf8_need = 0;
                    self.utf8_len = 0;
                    p.print(c);
                }
                return;
            }
            // Broken sequence: a replacement, then this byte afresh.
            self.utf8_need = 0;
            self.utf8_len = 0;
            p.print('\u{FFFD}');
        }
        match self.state {
            State::Osc | State::Skip => return self.string_byte(p, b),
            _ => {}
        }
        // Anywhere outside strings: CAN and SUB cancel, ESC restarts.
        match b {
            0x18 | 0x1A => {
                self.state = State::Ground;
                p.execute(b);
                return;
            }
            0x1B => {
                self.clear();
                self.state = State::Escape;
                return;
            }
            _ => {}
        }
        match self.state {
            State::Ground => match b {
                0x00..=0x1F => p.execute(b),
                0x7F => {}
                0x20..=0x7E => p.print(b as char),
                0xC2..=0xDF => self.start_utf8(b, 2),
                0xE0..=0xEF => self.start_utf8(b, 3),
                0xF0..=0xF4 => self.start_utf8(b, 4),
                _ => p.print('\u{FFFD}'),
            },
            State::Escape => match b {
                0x00..=0x1F => p.execute(b),
                0x20..=0x2F => {
                    self.intermediates.push(b);
                    self.state = State::EscapeIntermediate;
                }
                b'[' => {
                    self.clear();
                    self.state = State::CsiEntry;
                }
                b']' => {
                    self.osc.clear();
                    self.string_esc = false;
                    self.state = State::Osc;
                }
                b'P' | b'X' | b'^' | b'_' => {
                    self.string_esc = false;
                    self.state = State::Skip;
                }
                0x30..=0x7E => {
                    p.esc(&[], b);
                    self.state = State::Ground;
                }
                // DEL is ignored inside sequences (VT500).
                0x7F => {}
                _ => self.state = State::Ground,
            },
            State::EscapeIntermediate => match b {
                0x00..=0x1F => p.execute(b),
                // Past the limit the sequence matches nothing anyway: the
                // bytes are not kept (an endless run must not grow memory).
                0x20..=0x2F => {
                    if self.intermediates.len() < MAX_INTERMEDIATES {
                        self.intermediates.push(b);
                    }
                }
                0x30..=0x7E => {
                    let i = std::mem::take(&mut self.intermediates);
                    p.esc(&i, b);
                    self.state = State::Ground;
                }
                0x7F => {}
                _ => self.state = State::Ground,
            },
            State::CsiEntry | State::CsiParam => match b {
                0x00..=0x1F => p.execute(b),
                b'0'..=b'9' => {
                    if self.params.is_empty() {
                        self.params.push(vec![0]);
                    }
                    let g = self.params.last_mut().unwrap();
                    let v = g.last_mut().unwrap();
                    *v = v.saturating_mul(10).saturating_add((b - b'0') as u16);
                    self.state = State::CsiParam;
                }
                b';' => {
                    if self.params.is_empty() {
                        self.params.push(vec![0]);
                    }
                    if self.params.len() < MAX_PARAMS {
                        self.params.push(vec![0]);
                    } else {
                        self.state = State::CsiIgnore;
                        return;
                    }
                    self.state = State::CsiParam;
                }
                b':' => {
                    if self.params.is_empty() {
                        self.params.push(vec![0]);
                    }
                    let g = self.params.last_mut().unwrap();
                    if g.len() < 8 {
                        g.push(0);
                    }
                    self.state = State::CsiParam;
                }
                b'<'..=b'?' if self.state == State::CsiEntry => {
                    self.private = Some(b);
                    self.state = State::CsiParam;
                }
                b'<'..=b'?' => self.state = State::CsiIgnore,
                0x20..=0x2F => {
                    self.intermediates.push(b);
                    self.state = State::CsiIntermediate;
                }
                0x40..=0x7E => self.dispatch_csi(p, b),
                _ => {}
            },
            State::CsiIntermediate => match b {
                0x00..=0x1F => p.execute(b),
                0x20..=0x2F if self.intermediates.len() < MAX_INTERMEDIATES => {
                    self.intermediates.push(b)
                }
                0x20..=0x2F => self.state = State::CsiIgnore,
                0x40..=0x7E => self.dispatch_csi(p, b),
                0x7F => {}
                _ => self.state = State::CsiIgnore,
            },
            State::CsiIgnore => match b {
                0x00..=0x1F => p.execute(b),
                0x40..=0x7E => self.state = State::Ground,
                _ => {}
            },
            State::Osc | State::Skip => unreachable!(),
        }
    }

    fn start_utf8(&mut self, b: u8, n: usize) {
        self.utf8[0] = b;
        self.utf8_len = 1;
        self.utf8_need = n;
    }

    fn dispatch_csi(&mut self, p: &mut dyn Perform, b: u8) {
        p.csi(&self.params, self.private, &self.intermediates, b as char);
        self.state = State::Ground;
        self.clear();
    }

    /// A byte of an OSC (or skipped) string: `BEL` or `ESC \` end it.
    fn string_byte(&mut self, p: &mut dyn Perform, b: u8) {
        if self.string_esc {
            self.string_esc = false;
            if b == b'\\' {
                self.end_string(p);
                return;
            }
            // Any other byte after ESC: the string is abandoned and the
            // escape sequence starts.
            self.state = State::Escape;
            self.clear();
            self.byte(p, b);
            return;
        }
        match b {
            0x07 => self.end_string(p),
            0x1B => self.string_esc = true,
            0x18 | 0x1A => self.state = State::Ground,
            _ if self.state == State::Osc && self.osc.len() < MAX_OSC => self.osc.push(b),
            _ => {}
        }
    }

    fn end_string(&mut self, p: &mut dyn Perform) {
        if self.state == State::Osc {
            let data = std::mem::take(&mut self.osc);
            let parts: Vec<&[u8]> = data.splitn(16, |c| *c == b';').collect();
            p.osc(&parts);
        }
        self.state = State::Ground;
    }
}

/// The value of parameter `i` (sub-parameters ignored); `default` when it
/// is missing or 0.
pub fn param(params: &[Vec<u16>], i: usize, default: u16) -> u16 {
    match params.get(i).and_then(|g| g.first()) {
        Some(&v) if v != 0 => v,
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Perform for Log {
        fn print(&mut self, c: char) {
            match self.0.last_mut() {
                Some(s) if s.starts_with('"') => s.push(c),
                _ => self.0.push(format!("\"{c}")),
            }
        }
        fn execute(&mut self, b: u8) {
            self.0.push(format!("x{b:02x}"));
        }
        fn csi(&mut self, params: &[Vec<u16>], private: Option<u8>, inter: &[u8], action: char) {
            let ps: Vec<String> = params
                .iter()
                .map(|g| {
                    g.iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(":")
                })
                .collect();
            self.0.push(format!(
                "csi{}{}{}{action}",
                private.map(|c| (c as char).to_string()).unwrap_or_default(),
                ps.join(";"),
                String::from_utf8_lossy(inter)
            ));
        }
        fn esc(&mut self, inter: &[u8], b: u8) {
            self.0.push(format!(
                "esc{}{}",
                String::from_utf8_lossy(inter),
                b as char
            ));
        }
        fn osc(&mut self, params: &[&[u8]]) {
            let ps: Vec<String> = params
                .iter()
                .map(|p| String::from_utf8_lossy(p).to_string())
                .collect();
            self.0.push(format!("osc{}", ps.join("|")));
        }
    }

    fn parse(chunks: &[&[u8]]) -> Vec<String> {
        let mut p = Parser::new();
        let mut log = Log::default();
        for c in chunks {
            p.advance(&mut log, c);
        }
        log.0
    }

    #[test]
    fn text_controls_and_csi() {
        assert_eq!(
            parse(&[b"ab\r\n\x1b[1;31mc\x1b[0m"]),
            ["\"ab", "x0d", "x0a", "csi1;31m", "\"c", "csi0m"]
        );
        assert_eq!(
            parse(&[b"\x1b[?1049h\x1b[2J\x1b[H"]),
            ["csi?1049h", "csi2J", "csiH"]
        );
        assert_eq!(parse(&[b"\x1b[38:2::10:20:30m"]), ["csi38:2:0:10:20:30m"]);
        assert_eq!(parse(&[b"\x1b[ q", b"\x1b(0"]), ["csi q", "esc(0"]);
    }

    #[test]
    fn sequences_split_between_reads() {
        assert_eq!(
            parse(&[b"\x1b[3", b"8;5;20", b"0mx"]),
            ["csi38;5;200m", "\"x"]
        );
        assert_eq!(
            parse(&[
                "h\u{e9}".as_bytes()[..2].as_ref(),
                &"h\u{e9}".as_bytes()[2..],
                "\u{4e2d}".as_bytes()
            ]),
            ["\"h\u{e9}\u{4e2d}"]
        );
    }

    #[test]
    fn osc_ends_with_bel_or_st_and_dcs_is_skipped() {
        assert_eq!(parse(&[b"\x1b]0;my title\x07z"]), ["osc0|my title", "\"z"]);
        assert_eq!(parse(&[b"\x1b]2;t\x1b\\z"]), ["osc2|t", "\"z"]);
        assert_eq!(parse(&[b"\x1bPq#0;2;0;0;0\x1b\\ok"]), ["\"ok"]);
    }

    #[test]
    fn del_inside_a_sequence_is_ignored() {
        assert_eq!(
            parse(&[b"\x1b\x7f7\x1b[1\x7fm\x1b[ \x7fqz"]),
            ["esc7", "csi1m", "csi q", "\"z"]
        );
    }

    #[test]
    fn bad_utf8_becomes_replacement_characters() {
        assert_eq!(parse(&[b"a\xffb\xc3("]), ["\"a\u{FFFD}b\u{FFFD}("]);
    }
}
