//! What the terminal can do beyond colors: negotiated from the environment and a table of what each known
//! terminal supports, corrected by the terminal's own replies (DA1, XTVERSION, DECRQM, kitty queries) where a
//! host can ask, and by `CCL_TUI_FEATURES=+name,-name`.  A sequence is only sent when its feature is on; a
//! terminal that is not recognized gets none of the optional ones.

use super::cell::{ColorDepth, base64};
use crate::graphics::Image;

/// The terminals with a row in the quirks table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terminal {
    WindowsTerminal,
    Kitty,
    WezTerm,
    Ghostty,
    Foot,
    Konsole,
    ITerm2,
    VsCode,
    Alacritty,
    Unknown,
}

impl Terminal {
    pub fn name(self) -> &'static str {
        match self {
            Terminal::WindowsTerminal => "Windows Terminal",
            Terminal::Kitty => "kitty",
            Terminal::WezTerm => "WezTerm",
            Terminal::Ghostty => "Ghostty",
            Terminal::Foot => "foot",
            Terminal::Konsole => "Konsole",
            Terminal::ITerm2 => "iTerm2",
            Terminal::VsCode => "VS Code",
            Terminal::Alacritty => "Alacritty",
            Terminal::Unknown => "unknown",
        }
    }
}

/// How a notification is sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notify {
    None,
    /// `OSC 9 ; text` (Windows Terminal, ConEmu, iTerm2).
    Osc9,
    /// `OSC 777 ; notify ; title ; body` (foot, VTE).
    Osc777,
    /// kitty's `OSC 99`.
    Osc99,
}

/// The ways an image can reach the screen, best first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageRung {
    Kitty,
    Iterm2,
    Sixel,
    /// Unicode block art: two pixels to a cell.
    Blocks,
    /// A text placeholder.
    None,
}

impl ImageRung {
    pub fn name(self) -> &'static str {
        match self {
            ImageRung::Kitty => "kitty graphics",
            ImageRung::Iterm2 => "iTerm2 inline images",
            ImageRung::Sixel => "sixel",
            ImageRung::Blocks => "block art",
            ImageRung::None => "text placeholder",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Features {
    pub terminal: Terminal,
    /// Synchronized output (`?2026`).
    pub sync: bool,
    /// Grapheme cluster width (`?2027`).
    pub grapheme: bool,
    /// `OSC 8` hyperlinks.
    pub hyperlinks: bool,
    /// `SGR 4:3` curly underlines and `58` underline colors.
    pub styled_underline: bool,
    pub sixel: bool,
    pub kitty_graphics: bool,
    pub iterm2_images: bool,
    /// The kitty keyboard protocol (`CSI > flags u`).
    pub kitty_keyboard: bool,
    /// Windows' `?9001` win32-input-mode.
    pub win32_input: bool,
    /// `OSC 52` clipboard write.
    pub osc52: bool,
    /// kitty's `OSC 5522` clipboard (read with permission).
    pub clipboard_read: bool,
    /// `OSC 9 ; 4` taskbar progress.
    pub progress: bool,
    pub notify: Notify,
    /// `OSC 22` pointer shapes.
    pub pointer: bool,
    /// kitty's text sizing (`OSC 66`).
    pub text_sizing: bool,
    /// `OSC 10` / `OSC 11` color queries (the theme).
    pub theme_query: bool,
    /// Theme change notifications (mode 2031).
    pub theme_notify: bool,
    /// The cell size in pixels, when the terminal said.
    pub cell_px: Option<(i32, i32)>,
    /// The terminal's background color, when it said.
    pub background: Option<(u8, u8, u8)>,
    /// Which of the image rungs was asked for (`CCL_TUI_IMAGES`).
    pub images_override: Option<ImageRung>,
    /// Whether a reply of the terminal has corrected the table.
    pub queried: bool,
}

impl Features {
    /// Nothing optional.
    pub fn none() -> Features {
        Features {
            terminal: Terminal::Unknown,
            sync: false,
            grapheme: false,
            hyperlinks: false,
            styled_underline: false,
            sixel: false,
            kitty_graphics: false,
            iterm2_images: false,
            kitty_keyboard: false,
            win32_input: false,
            osc52: false,
            clipboard_read: false,
            progress: false,
            notify: Notify::None,
            pointer: false,
            text_sizing: false,
            theme_query: false,
            theme_notify: false,
            cell_px: None,
            background: None,
            images_override: None,
            queried: false,
        }
    }

    /// Everything that is safe to say about a terminal from the environment.
    pub fn detect() -> Features {
        let mut f = Features::from_env(|k| std::env::var(k).ok(), cfg!(windows));
        if let Ok(v) = std::env::var("CCL_TUI_FEATURES") {
            f.apply_overrides(&v);
        }
        f
    }

    pub fn from_env(env: impl Fn(&str) -> Option<String>, windows: bool) -> Features {
        let get = |k: &str| env(k).unwrap_or_default();
        let (term, program) = (get("TERM"), get("TERM_PROGRAM"));
        let terminal = if env("WT_SESSION").is_some() {
            Terminal::WindowsTerminal
        } else if env("KITTY_WINDOW_ID").is_some() || term == "xterm-kitty" {
            Terminal::Kitty
        } else if program == "WezTerm" || env("WEZTERM_EXECUTABLE").is_some() {
            Terminal::WezTerm
        } else if program == "ghostty"
            || term == "xterm-ghostty"
            || env("GHOSTTY_RESOURCES_DIR").is_some()
        {
            Terminal::Ghostty
        } else if term.starts_with("foot") {
            Terminal::Foot
        } else if env("KONSOLE_VERSION").is_some() {
            Terminal::Konsole
        } else if program == "iTerm.app" {
            Terminal::ITerm2
        } else if program == "vscode" {
            Terminal::VsCode
        } else if term.starts_with("alacritty") || env("ALACRITTY_LOG").is_some() {
            Terminal::Alacritty
        } else {
            Terminal::Unknown
        };
        let mut f = Features::none();
        f.terminal = terminal;
        let dumb = term == "dumb" || term == "linux";
        f.osc52 = !dumb;
        match terminal {
            // The latest Windows Terminal: sixel (1.22), synchronized output (1.24), hyperlinks, taskbar progress,
            // OSC 9 notifications, OSC 52 write, win32-input-mode; no pointer shapes, no kitty graphics.
            Terminal::WindowsTerminal => {
                f.sync = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.sixel = true;
                f.progress = true;
                f.notify = Notify::Osc9;
                f.win32_input = windows;
                f.theme_query = true;
            }
            Terminal::Kitty => {
                f.sync = true;
                f.grapheme = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.kitty_graphics = true;
                f.kitty_keyboard = true;
                f.clipboard_read = true;
                f.notify = Notify::Osc99;
                f.pointer = true;
                f.text_sizing = true;
                f.theme_query = true;
            }
            Terminal::WezTerm => {
                f.sync = true;
                f.grapheme = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.sixel = true;
                f.kitty_graphics = true;
                f.iterm2_images = true;
                f.kitty_keyboard = true;
                f.notify = Notify::Osc9;
                f.theme_query = true;
            }
            Terminal::Ghostty => {
                f.sync = true;
                f.grapheme = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.kitty_graphics = true;
                f.kitty_keyboard = true;
                f.notify = Notify::Osc99;
                f.pointer = true;
                f.theme_query = true;
            }
            Terminal::Foot => {
                f.sync = true;
                f.grapheme = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.sixel = true;
                f.kitty_keyboard = true;
                f.notify = Notify::Osc777;
                f.pointer = true;
                f.theme_query = true;
            }
            Terminal::Konsole => {
                f.hyperlinks = true;
                f.styled_underline = true;
                f.sixel = true;
                f.theme_query = true;
            }
            Terminal::ITerm2 => {
                f.sync = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.iterm2_images = true;
                f.sixel = true;
                f.notify = Notify::Osc9;
                f.theme_query = true;
            }
            Terminal::VsCode => {
                f.sync = true;
                f.hyperlinks = true;
                f.styled_underline = true;
                f.sixel = true;
            }
            Terminal::Alacritty => {
                f.sync = true;
                f.hyperlinks = true;
                f.styled_underline = true;
            }
            Terminal::Unknown => {
                // Known-safe on every terminal that knows no better: nothing.
                f.sync = !dumb && !term.is_empty();
            }
        }
        if let Some(v) = env("CCL_TUI_IMAGES") {
            f.images_override = match v.trim() {
                "kitty" => Some(ImageRung::Kitty),
                "iterm2" => Some(ImageRung::Iterm2),
                "sixel" => Some(ImageRung::Sixel),
                "blocks" => Some(ImageRung::Blocks),
                "none" => Some(ImageRung::None),
                _ => None,
            };
        }
        f
    }

    /// `+sixel,-hyperlinks`: names as in [`Features::table`].
    pub fn apply_overrides(&mut self, spec: &str) {
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (on, name) = match part.as_bytes()[0] {
                b'+' => (true, &part[1..]),
                b'-' => (false, &part[1..]),
                _ => (true, part),
            };
            match name {
                "sync" => self.sync = on,
                "grapheme" => self.grapheme = on,
                "hyperlinks" => self.hyperlinks = on,
                "underline" | "styled_underline" => self.styled_underline = on,
                "sixel" => self.sixel = on,
                "kitty_graphics" => self.kitty_graphics = on,
                "iterm2" | "iterm2_images" => self.iterm2_images = on,
                "kitty_keyboard" => self.kitty_keyboard = on,
                "win32_input" => self.win32_input = on,
                "osc52" => self.osc52 = on,
                "clipboard_read" => self.clipboard_read = on,
                "progress" => self.progress = on,
                "notify" => {
                    self.notify = if on {
                        if self.notify == Notify::None {
                            Notify::Osc9
                        } else {
                            self.notify
                        }
                    } else {
                        Notify::None
                    }
                }
                "pointer" => self.pointer = on,
                "text_sizing" => self.text_sizing = on,
                "theme_query" => self.theme_query = on,
                _ => {}
            }
        }
    }

    /// Corrects the table with what the terminal answered to the queries (DA1 `CSI c`, XTVERSION `CSI > q`, DECRQM
    /// `CSI ? n $ p`, kitty's `CSI ? u` and graphics query).  Bytes it does not understand are ignored.
    pub fn apply_replies(&mut self, bytes: &[u8]) {
        let s = String::from_utf8_lossy(bytes).to_string();
        // DA1: CSI ? 62 ; 4 ; 22 c - attribute 4 is sixel.
        let mut from = 0;
        while let Some(i) = s[from..].find("[?") {
            let tail = &s[from + i + 3..];
            let n = tail
                .find(|c: char| !(c.is_ascii_digit() || c == ';'))
                .unwrap_or(tail.len());
            if tail[n..].starts_with('c') && n > 0 {
                self.sixel = tail[..n].split(';').any(|a| a == "4");
                self.queried = true;
            }
            from += i + 3;
        }
        // XTVERSION: DCS > | name version ST.
        if let Some(i) = s.find("\x1bP>|") {
            let name = s[i + 4..]
                .split(['\x1b', '\x07'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let t = if name.starts_with("kitty") {
                Some(Terminal::Kitty)
            } else if name.starts_with("wezterm") {
                Some(Terminal::WezTerm)
            } else if name.starts_with("ghostty") {
                Some(Terminal::Ghostty)
            } else if name.starts_with("foot") {
                Some(Terminal::Foot)
            } else if name.starts_with("konsole") {
                Some(Terminal::Konsole)
            } else if name.starts_with("iterm") {
                Some(Terminal::ITerm2)
            } else {
                None
            };
            if let Some(t) = t {
                let keep = self.images_override.take();
                let mut g = Features::none();
                g.terminal = t;
                g.apply_table();
                g.sixel = g.sixel || self.sixel;
                g.images_override = keep;
                *self = g;
            }
            self.queried = true;
        }
        // DECRPM: CSI ? mode ; value $ y (1 set, 2 reset, 0 not recognized, 3/4 permanent).
        let mut rest = s.as_str();
        while let Some(i) = rest.find("\x1b[?") {
            let tail = &rest[i + 3..];
            if let Some(end) = tail.find("$y") {
                let mut it = tail[..end].split(';');
                if let (Some(Ok(mode)), Some(Ok(v))) = (
                    it.next().map(str::parse::<u32>),
                    it.next().map(str::parse::<u32>),
                ) {
                    let known = matches!(v, 1..=4);
                    match mode {
                        2026 => self.sync = known,
                        2027 => self.grapheme = known,
                        2031 => self.theme_notify = known,
                        9001 => self.win32_input = known,
                        _ => {}
                    }
                    self.queried = true;
                }
            }
            rest = &rest[i + 3..];
        }
        // kitty keyboard: CSI ? flags u.  Any of the replies (the DECRPM ones come first, as the queries are sent).
        let mut rest = s.as_str();
        while let Some(i) = rest.find("\x1b[?") {
            let tail = &rest[i + 3..];
            let n = tail
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(tail.len());
            if n > 0 && tail[n..].starts_with('u') {
                self.kitty_keyboard = true;
                self.queried = true;
                break;
            }
            rest = tail;
        }
        if let Some(px) = super::probe::parse_cell_px(bytes) {
            self.cell_px = Some(px);
            self.queried = true;
        }
        if let Some(bg) = super::probe::parse_background(bytes) {
            self.background = Some((bg.0, bg.1, bg.2));
            self.theme_query = true;
            self.queried = true;
        }
        // kitty graphics: APC G i=31;OK ST.
        if s.contains("\x1b_Gi=31;OK") {
            self.kitty_graphics = true;
            self.queried = true;
        }
    }

    fn apply_table(&mut self) {
        let t = self.terminal;
        let name = match t {
            Terminal::Kitty => ("KITTY_WINDOW_ID", "1"),
            Terminal::WezTerm => ("WEZTERM_EXECUTABLE", "1"),
            Terminal::Ghostty => ("GHOSTTY_RESOURCES_DIR", "1"),
            Terminal::Foot => ("TERM", "foot"),
            Terminal::Konsole => ("KONSOLE_VERSION", "1"),
            Terminal::ITerm2 => ("TERM_PROGRAM", "iTerm.app"),
            _ => ("X", "1"),
        };
        let keep = self.terminal;
        *self = Features::from_env(|k| (k == name.0).then(|| name.1.to_string()), false);
        self.terminal = keep;
    }

    /// The best way to show an image now.
    pub fn image_rung(&self) -> ImageRung {
        if let Some(r) = self.images_override {
            return r;
        }
        if self.kitty_graphics {
            ImageRung::Kitty
        } else if self.iterm2_images {
            ImageRung::Iterm2
        } else if self.sixel {
            ImageRung::Sixel
        } else {
            ImageRung::Blocks
        }
    }

    /// The rungs this terminal has, best first.
    pub fn rungs(&self) -> Vec<ImageRung> {
        let mut v = Vec::new();
        if self.kitty_graphics {
            v.push(ImageRung::Kitty);
        }
        if self.iterm2_images {
            v.push(ImageRung::Iterm2);
        }
        if self.sixel {
            v.push(ImageRung::Sixel);
        }
        v.push(ImageRung::Blocks);
        v.push(ImageRung::None);
        v
    }

    /// Name and state of every feature, for a capability table.
    pub fn table(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("sync (2026)", self.sync),
            ("grapheme (2027)", self.grapheme),
            ("hyperlinks (OSC 8)", self.hyperlinks),
            ("curly underline (4:3, 58)", self.styled_underline),
            ("sixel", self.sixel),
            ("kitty graphics", self.kitty_graphics),
            ("iTerm2 images", self.iterm2_images),
            ("kitty keyboard", self.kitty_keyboard),
            ("win32-input-mode", self.win32_input),
            ("clipboard write (OSC 52)", self.osc52),
            ("clipboard read (OSC 5522)", self.clipboard_read),
            ("taskbar progress (OSC 9;4)", self.progress),
            ("notifications", self.notify != Notify::None),
            ("pointer shapes (OSC 22)", self.pointer),
            ("text sizing (OSC 66)", self.text_sizing),
            ("theme query (OSC 11)", self.theme_query),
        ]
    }
}

// ----- sequences -----

/// `OSC 8` open (`url`) or close (`None`).
pub fn osc8(url: Option<&str>) -> Vec<u8> {
    format!("\x1b]8;;{}\x1b\\", clean_url(url.unwrap_or(""))).into_bytes()
}

/// A link target without control characters (they would end the sequence and start another) and at most 2083
/// bytes (XPLAT-18).
pub fn clean_url(url: &str) -> String {
    let mut out = String::new();
    for c in url.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > 2083 {
            break;
        }
        out.push(c);
    }
    out
}

/// `OSC 9 ; 4`: the taskbar progress: `Some(0..=100)` normal, `None` removes it.
pub fn osc_progress(percent: Option<u8>) -> Vec<u8> {
    match percent {
        Some(p) => format!("\x1b]9;4;1;{}\x07", p.min(100)).into_bytes(),
        None => b"\x1b]9;4;0;0\x07".to_vec(),
    }
}

/// A desktop notification the way the terminal takes it.
pub fn osc_notify(how: Notify, title: &str, body: &str) -> Vec<u8> {
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control() && *c != ';')
            .collect::<String>()
    };
    let (t, b) = (clean(title), clean(body));
    match how {
        Notify::None => Vec::new(),
        Notify::Osc9 => format!(
            "\x1b]9;{}\x07",
            if t.is_empty() { b } else { format!("{t}: {b}") }
        )
        .into_bytes(),
        Notify::Osc777 => format!("\x1b]777;notify;{t};{b}\x1b\\").into_bytes(),
        Notify::Osc99 => {
            format!("\x1b]99;i=1:d=0:p=title;{t}\x1b\\\x1b]99;i=1:d=1:p=body;{b}\x1b\\")
                .into_bytes()
        }
    }
}

/// `OSC 22`: a pointer shape.
pub fn osc_pointer(name: &str) -> Vec<u8> {
    // Only CSS cursor names (`[a-z-]`) are sent (XPLAT-18).
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    if !ok {
        return Vec::new();
    }
    format!("\x1b]22;{name}\x1b\\").into_bytes()
}

/// The queries sent once at start (only to a host that can read the replies): DA1, XTVERSION, the modes, the kitty
/// keyboard flags and a kitty graphics query.
pub fn queries() -> &'static [u8] {
    super::probe::probes()
}

/// A PNG of `image`, uncompressed (stored deflate blocks): what iTerm2 takes inline.
pub fn png_bytes(image: &Image) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for b in data {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let (w, h) = (image.width.max(1) as usize, image.height.max(1) as usize);
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let p = image.pixels.get(y * w + x).copied().unwrap_or(0);
            raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// kitty graphics: `image` placed at the cursor over `cols` x `rows` cells, in chunks of at most 4096 base64 bytes.
pub fn kitty_image(image: &Image, cols: i32, rows: i32, id: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity(image.pixels.len() * 4);
    for p in &image.pixels {
        raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
    }
    let data = base64(&raw);
    let mut out = Vec::new();
    let chunks: Vec<&str> = data
        .as_bytes()
        .chunks(4096)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    for (i, c) in chunks.iter().enumerate() {
        let more = i + 1 < chunks.len();
        if i == 0 {
            out.extend_from_slice(
                format!(
                    "\x1b_Ga=T,f=32,s={},v={},c={cols},r={rows},i={id},q=2,m={};{c}\x1b\\",
                    image.width, image.height, more as u8
                )
                .as_bytes(),
            );
        } else {
            out.extend_from_slice(format!("\x1b_Gm={};{c}\x1b\\", more as u8).as_bytes());
        }
    }
    out
}

/// kitty graphics: deletes every image.
pub fn kitty_delete_all() -> Vec<u8> {
    b"\x1b_Ga=d,d=A,q=2\x1b\\".to_vec()
}

/// iTerm2 inline image: a PNG-less raw form is not accepted, so this wraps an already encoded file.
pub fn iterm2_image(file: &[u8], cols: i32, rows: i32) -> Vec<u8> {
    format!(
        "\x1b]1337;File=inline=1;width={cols};height={rows};preserveAspectRatio=0:{}\x07",
        base64(file)
    )
    .into_bytes()
}

/// A sixel picture of `image` (a palette of up to 216 colors: a 6x6x6 cube; transparent pixels are left).
pub fn sixel_image(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width.max(0) as usize, image.height.max(0) as usize);
    let level = |v: u32| ((v + 25) / 51).min(5);
    let index = |p: u32| -> Option<usize> {
        if p >> 24 < 128 {
            return None;
        }
        Some((level((p >> 16) & 255) * 36 + level((p >> 8) & 255) * 6 + level(p & 255)) as usize)
    };
    let mut out = b"\x1bP0;1;0q".to_vec();
    out.extend_from_slice(format!("\"1;1;{w};{h}").as_bytes());
    let mut used = [false; 216];
    for y in 0..h {
        for x in 0..w {
            if let Some(i) = index(image.pixels[y * w + x]) {
                used[i] = true;
            }
        }
    }
    for (i, u) in used.iter().enumerate() {
        if *u {
            let (r, g, b) = (i / 36, (i / 6) % 6, i % 6);
            out.extend_from_slice(format!("#{i};2;{};{};{}", r * 20, g * 20, b * 20).as_bytes());
        }
    }
    let mut y = 0;
    while y < h {
        let band = (h - y).min(6);
        for (color, u) in used.iter().enumerate() {
            if !*u {
                continue;
            }
            let mut line = Vec::with_capacity(w);
            let mut any = false;
            for x in 0..w {
                let mut bits = 0u8;
                for k in 0..band {
                    if index(image.pixels[(y + k) * w + x]) == Some(color) {
                        bits |= 1 << k;
                    }
                }
                any |= bits != 0;
                line.push(63 + bits);
            }
            if any {
                out.extend_from_slice(format!("#{color}").as_bytes());
                // Run-length: !n c
                let mut i = 0;
                while i < line.len() {
                    let mut j = i;
                    while j < line.len() && line[j] == line[i] {
                        j += 1;
                    }
                    if j - i > 3 {
                        out.extend_from_slice(format!("!{}", j - i).as_bytes());
                        out.push(line[i]);
                    } else {
                        out.extend(std::iter::repeat_n(line[i], j - i));
                    }
                    i = j;
                }
                out.push(b'$');
            }
        }
        out.push(b'-');
        y += 6;
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

/// Whether the terminal is told the colors of `depth`: kept for the matrix.
pub fn depth_name(d: ColorDepth) -> &'static str {
    match d {
        ColorDepth::True => "24-bit",
        ColorDepth::Ansi256 => "256",
        ColorDepth::Ansi16 => "16",
        ColorDepth::Ansi8 => "8",
        ColorDepth::Mono => "none",
    }
}
