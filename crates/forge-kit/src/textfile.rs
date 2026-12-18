//! Text files as the editor sees them: the character encoding (UTF-8,
//! with or without a byte order mark, UTF-16 and the legacy code pages
//! `encoding_rs` knows), the line end sequence and the indentation, so a
//! file saves the way it was read.
//!
//! The editor holds text with `\n` line ends and no byte order mark;
//! [`decode`] reads a file into that and says how the file was, and
//! [`encode`] writes the text back the same way (or the way the user
//! changed it).

use std::path::Path;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

/// A line end sequence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Eol {
    #[default]
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::CrLf => "CRLF",
            Eol::Cr => "CR",
        }
    }

    /// The characters of the line end.
    pub fn text(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }

    pub const ALL: [Eol; 3] = [Eol::Lf, Eol::CrLf, Eol::Cr];
}

/// How a file is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFormat {
    pub encoding: &'static Encoding,
    /// A byte order mark opens the file (kept for UTF-8; UTF-16 always has
    /// one when written).
    pub bom: bool,
    pub eol: Eol,
}

impl Default for TextFormat {
    fn default() -> Self {
        TextFormat {
            encoding: UTF_8,
            bom: false,
            eol: Eol::Lf,
        }
    }
}

impl TextFormat {
    /// `UTF-8`, `UTF-8 with BOM`, `UTF-16 LE`, `Windows 1252`...
    pub fn encoding_label(&self) -> String {
        label_of(self.encoding, self.bom)
    }
}

/// The name of `encoding` for people (a menu item, the status bar).
pub fn label_of(encoding: &'static Encoding, bom: bool) -> String {
    if encoding == UTF_8 {
        return if bom { "UTF-8 with BOM" } else { "UTF-8" }.to_string();
    }
    if encoding == UTF_16LE {
        return "UTF-16 LE".to_string();
    }
    if encoding == UTF_16BE {
        return "UTF-16 BE".to_string();
    }
    CHOICES
        .iter()
        .find(|(_, label)| Encoding::for_label(label.as_bytes()).is_some_and(|e| e == encoding))
        .map_or_else(
            || encoding.name().to_string(),
            |(name, _)| (*name).to_string(),
        )
}

/// The encodings offered by Reopen with Encoding and Save with Encoding:
/// `(name, WHATWG label)`.
pub const CHOICES: &[(&str, &str)] = &[
    ("UTF-8", "utf-8"),
    ("UTF-16 LE", "utf-16le"),
    ("UTF-16 BE", "utf-16be"),
    ("Western (Windows 1252)", "windows-1252"),
    ("Western (ISO 8859-15)", "iso-8859-15"),
    ("Central European (Windows 1250)", "windows-1250"),
    ("Cyrillic (Windows 1251)", "windows-1251"),
    ("Cyrillic (KOI8-R)", "koi8-r"),
    ("Greek (Windows 1253)", "windows-1253"),
    ("Turkish (Windows 1254)", "windows-1254"),
    ("Hebrew (Windows 1255)", "windows-1255"),
    ("Arabic (Windows 1256)", "windows-1256"),
    ("Baltic (Windows 1257)", "windows-1257"),
    ("Vietnamese (Windows 1258)", "windows-1258"),
    ("Japanese (Shift JIS)", "shift_jis"),
    ("Japanese (EUC-JP)", "euc-jp"),
    ("Korean (EUC-KR)", "euc-kr"),
    ("Chinese Simplified (GBK)", "gbk"),
    ("Chinese Simplified (GB18030)", "gb18030"),
    ("Chinese Traditional (Big5)", "big5"),
];

/// A file read.
#[derive(Clone, Debug)]
pub struct Decoded {
    /// The text, with `\n` line ends.
    pub text: String,
    pub format: TextFormat,
    /// The file is not valid in its encoding: some characters became
    /// U+FFFD (saving would lose them).
    pub lossy: bool,
    /// The file was not UTF-8 and is shown as Windows 1252.
    pub guessed: bool,
    /// The file has line breaks of other kinds than the three line ends
    /// (form feed, vertical tab, NEL, U+2028, U+2029): the editor shows
    /// them as line ends, so saving writes them so.
    pub unusual_breaks: bool,
    /// The file mixes line end sequences: saving makes them one.
    pub mixed_eol: bool,
}

/// The line end sequence `text` mostly has (LF without any), and whether
/// it has more than one kind.
pub fn detect_eol(text: &str) -> (Eol, bool) {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                    crlf += 1;
                } else {
                    cr += 1;
                }
            }
            '\n' => lf += 1,
            _ => {}
        }
    }
    let kinds = [crlf, lf, cr].iter().filter(|n| **n > 0).count();
    // The most frequent wins; a tie keeps LF, then CRLF.
    let eol = if crlf > lf && crlf >= cr {
        Eol::CrLf
    } else if cr > lf && cr > crlf {
        Eol::Cr
    } else {
        Eol::Lf
    };
    (eol, kinds > 1)
}

/// The text as the editor wants it: `\r\n` and `\r` are `\n`.
pub fn normalize_eol(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn has_unusual_breaks(text: &str) -> bool {
    text.contains(['\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
}

/// Reads `bytes`: a byte order mark decides, else valid UTF-8 is UTF-8,
/// else the file is taken as Windows 1252 (every byte is a character, so
/// saving writes the same bytes back).
pub fn decode(bytes: &[u8]) -> Decoded {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return finish(
            String::from_utf8_lossy(rest).into_owned(),
            UTF_8,
            true,
            std::str::from_utf8(rest).is_err(),
            false,
        );
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (t, bad) = UTF_16LE.decode_without_bom_handling(rest);
        return finish(t.into_owned(), UTF_16LE, true, bad, false);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (t, bad) = UTF_16BE.decode_without_bom_handling(rest);
        return finish(t.into_owned(), UTF_16BE, true, bad, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(t) => finish(t.to_string(), UTF_8, false, false, false),
        Err(_) => {
            let (t, bad) = WINDOWS_1252.decode_without_bom_handling(bytes);
            finish(t.into_owned(), WINDOWS_1252, false, bad, true)
        }
    }
}

/// Reads `bytes` as `encoding` (Reopen with Encoding).
pub fn decode_as(bytes: &[u8], encoding: &'static Encoding) -> Decoded {
    let (bom_len, bom) = if encoding == UTF_8 && bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        (3, true)
    } else if (encoding == UTF_16LE && bytes.starts_with(&[0xFF, 0xFE]))
        || (encoding == UTF_16BE && bytes.starts_with(&[0xFE, 0xFF]))
    {
        (2, true)
    } else {
        (0, false)
    };
    let (t, bad) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
    finish(t.into_owned(), encoding, bom, bad, false)
}

fn finish(
    text: String,
    encoding: &'static Encoding,
    bom: bool,
    lossy: bool,
    guessed: bool,
) -> Decoded {
    let (eol, mixed_eol) = detect_eol(&text);
    let unusual_breaks = has_unusual_breaks(&text);
    Decoded {
        text: normalize_eol(&text),
        format: TextFormat { encoding, bom, eol },
        lossy,
        guessed,
        unusual_breaks,
        mixed_eol,
    }
}

/// Reads the file at `path`.
pub fn read(path: &Path) -> std::io::Result<Decoded> {
    Ok(decode(&std::fs::read(path)?))
}

/// The bytes of `text` (`\n` line ends) as a file of format `format`.
pub fn encode(text: &str, format: &TextFormat) -> Vec<u8> {
    let text = match format.eol {
        Eol::Lf => std::borrow::Cow::Borrowed(text),
        e => std::borrow::Cow::Owned(text.replace('\n', e.text())),
    };
    let mut out = Vec::with_capacity(text.len() + 3);
    if format.encoding == UTF_16LE || format.encoding == UTF_16BE {
        let le = format.encoding == UTF_16LE;
        // UTF-16 files carry their byte order mark.
        let unit = |u: u16, out: &mut Vec<u8>| {
            out.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() })
        };
        unit(0xFEFF, &mut out);
        for u in text.encode_utf16() {
            unit(u, &mut out);
        }
        return out;
    }
    if format.encoding == UTF_8 {
        if format.bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(text.as_bytes());
        return out;
    }
    let (bytes, _, _) = format.encoding.encode(&text);
    out.extend_from_slice(&bytes);
    out
}

/// Like [`encode`], but `Err` when a legacy encoding cannot hold a character of `text`
/// (`encode` would write `&#NNNN;` there).
#[allow(clippy::result_unit_err)] // the only failure is "a character does not fit"
pub fn try_encode(text: &str, format: &TextFormat) -> Result<Vec<u8>, ()> {
    if format.encoding != UTF_8 && format.encoding != UTF_16LE && format.encoding != UTF_16BE {
        let text = match format.eol {
            Eol::Lf => std::borrow::Cow::Borrowed(text),
            e => std::borrow::Cow::Owned(text.replace('\n', e.text())),
        };
        let (_, _, unmappable) = format.encoding.encode(&text);
        if unmappable {
            return Err(());
        }
    }
    Ok(encode(text, format))
}

/// Writes `bytes` to `path` without a window in which the file is truncated: a temporary
/// file beside it, flushed, then renamed over it (the original's permissions are kept).
/// A symbolic link is written through to its target.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    ccl::fsutil::write_atomic(path, bytes)
}

/// The first character of `text` that `format`'s encoding cannot hold (`encode` would write it as
/// a `&#NNNN;` escape); `None` for UTF-8 and UTF-16, and when everything fits.
pub fn unencodable(text: &str, format: &TextFormat) -> Option<char> {
    if format.encoding == UTF_8 || format.encoding == UTF_16LE || format.encoding == UTF_16BE {
        return None;
    }
    let (_, _, bad) = format.encoding.encode(text);
    if !bad {
        return None;
    }
    text.chars().find(|c| {
        let mut b = [0u8; 4];
        format.encoding.encode(c.encode_utf8(&mut b)).2
    })
}

/// Whether `bytes` (the start of a file is enough) look like a binary file: a NUL among the first
/// 8000 bytes, unless a UTF-16 byte order mark opens it.
pub fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    bytes.iter().take(8000).any(|b| *b == 0)
}

/// The encoding named `name` (a [`CHOICES`] name or a WHATWG label).
pub fn encoding_named(name: &str) -> Option<&'static Encoding> {
    CHOICES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, l)| Encoding::for_label(l.as_bytes()))
        .or_else(|| Encoding::for_label(name.as_bytes()))
}

/// How a file is indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indent {
    /// Tabs (not spaces) start the indented lines.
    pub tabs: bool,
    /// The width of one level: the spaces per level, or the tab's width.
    pub size: usize,
}

/// The indentation `text` uses, VS Code's way: lines that start with a tab
/// count for tabs; for spaces the most common difference between the
/// indent of a line and of the one before it (2, 3, 4, 6 or 8) is the
/// size.  `None` when the lines tell nothing (no indented lines).
pub fn detect_indent(text: &str) -> Option<Indent> {
    let mut tab_lines = 0usize;
    let mut space_lines = 0usize;
    let mut diffs = [0usize; 9];
    let mut prev = 0usize;
    for line in text.lines().take(10_000) {
        if line.trim().is_empty() {
            continue;
        }
        let spaces = line.chars().take_while(|c| *c == ' ').count();
        if line.starts_with('\t') {
            tab_lines += 1;
            prev = 0;
            continue;
        }
        if spaces >= 2 {
            space_lines += 1;
        }
        let d = spaces.abs_diff(prev);
        if (2..=8).contains(&d) {
            diffs[d] += 1;
        }
        prev = spaces;
    }
    if tab_lines == 0 && space_lines == 0 {
        return None;
    }
    if tab_lines > space_lines {
        return Some(Indent {
            tabs: true,
            size: 0,
        });
    }
    // The size: the commonest difference; a smaller one that divides a
    // commoner larger one wins (2 over 4 when both show up a lot).
    let best = (2..=8).max_by_key(|d| (diffs[*d], std::cmp::Reverse(*d)))?;
    (diffs[best] > 0).then_some(Indent {
        tabs: false,
        size: best,
    })
}

/// `text` with the indentation of each line rewritten: tabs to spaces
/// (`to_tabs` false) or runs of `size` spaces to tabs.
pub fn convert_indent(text: &str, to_tabs: bool, size: usize) -> String {
    let size = size.max(1);
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let blanks: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let rest = &line[blanks.len()..];
        let mut width = 0;
        for c in blanks.chars() {
            width += if c == '\t' { size - width % size } else { 1 };
        }
        if to_tabs {
            out.push_str(&"\t".repeat(width / size));
            out.push_str(&" ".repeat(width % size));
        } else {
            out.push_str(&" ".repeat(width));
        }
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unencodable_finds_the_first_character() {
        let w = TextFormat {
            encoding: WINDOWS_1252,
            bom: false,
            eol: Eol::Lf,
        };
        assert_eq!(unencodable("a\u{2192}b", &w), Some('\u{2192}'));
        assert_eq!(unencodable("a\u{e9}b", &w), None);
        assert_eq!(unencodable("a\u{2192}b", &TextFormat::default()), None);
    }

    #[test]
    fn looks_binary_spots_nul_bytes_but_not_utf16() {
        assert!(looks_binary(&[0x4D, 0x5A, 0, 0, 3]));
        assert!(!looks_binary(&[0xFF, 0xFE, b'a', 0]));
        assert!(!looks_binary(b""));
        assert!(!looks_binary(b"plain text"));
    }

    #[test]
    fn line_ends_are_found_and_kept() {
        assert_eq!(detect_eol("a\r\nb\r\nc\n"), (Eol::CrLf, true));
        assert_eq!(detect_eol("a\nb\nc"), (Eol::Lf, false));
        assert_eq!(detect_eol("a\rb\rc"), (Eol::Cr, false));
        assert_eq!(detect_eol("one line"), (Eol::Lf, false));
        assert_eq!(normalize_eol("a\r\nb\rc\n"), "a\nb\nc\n");
        let f = TextFormat {
            eol: Eol::CrLf,
            ..Default::default()
        };
        assert_eq!(encode("a\nb\n", &f), b"a\r\nb\r\n");
    }

    #[test]
    fn utf8_with_and_without_a_mark() {
        let d = decode(b"\xEF\xBB\xBFh\xC3\xA9llo\r\n");
        assert_eq!(d.text, "héllo\n");
        assert!(d.format.bom && d.format.eol == Eol::CrLf && !d.lossy && !d.guessed);
        assert_eq!(encode(&d.text, &d.format), b"\xEF\xBB\xBFh\xC3\xA9llo\r\n");
        let d = decode("héllo".as_bytes());
        assert!(!d.format.bom);
        assert_eq!(d.format.encoding_label(), "UTF-8");
        assert_eq!(encode(&d.text, &d.format), "héllo".as_bytes());
    }

    #[test]
    fn utf16_round_trips_with_its_mark() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "a\r\nü".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let d = decode(&bytes);
        assert_eq!(d.text, "a\nü");
        assert_eq!(d.format.encoding, UTF_16LE);
        assert_eq!(d.format.encoding_label(), "UTF-16 LE");
        assert_eq!(encode(&d.text, &d.format), bytes);
        let mut be = vec![0xFE, 0xFF];
        for u in "x".encode_utf16() {
            be.extend_from_slice(&u.to_be_bytes());
        }
        assert_eq!(decode(&be).text, "x");
    }

    #[test]
    fn a_file_that_is_not_utf8_keeps_its_bytes() {
        // Windows 1252: é is 0xE9, the euro 0x80.
        let bytes = b"caf\xE9 \x80 5\n";
        let d = decode(bytes);
        assert!(d.guessed && !d.lossy);
        assert_eq!(d.text, "café € 5\n");
        assert_eq!(d.format.encoding_label(), "Western (Windows 1252)");
        assert_eq!(encode(&d.text, &d.format), bytes);
        // The same bytes read as another code page, and written as UTF-8.
        let koi = decode_as(
            b"\xF0\xD2\xC9\xD7\xC5\xD4",
            encoding_named("Cyrillic (KOI8-R)").unwrap(),
        );
        assert_eq!(koi.text, "Привет");
        let utf8 = TextFormat::default();
        assert_eq!(encode(&koi.text, &utf8), "Привет".as_bytes());
    }

    #[test]
    fn invalid_bytes_are_reported_as_lossy() {
        let d = decode_as(b"a\xFFb", UTF_8);
        assert!(d.lossy);
        assert!(d.text.contains('\u{FFFD}'));
    }

    #[test]
    fn unusual_breaks_and_mixed_ends_are_flagged() {
        let d = decode(b"a\x0Cb\r\nc\nd");
        assert!(d.unusual_breaks && d.mixed_eol);
        assert!(!decode(b"plain\ntext\n").unusual_breaks);
    }

    #[test]
    fn indentation_is_detected() {
        let spaces4 = "fn a() {\n    if x {\n        y();\n    }\n}\n";
        assert_eq!(
            detect_indent(spaces4),
            Some(Indent {
                tabs: false,
                size: 4
            })
        );
        let spaces2 = "a:\n  b:\n    c: 1\n  d: 2\n";
        assert_eq!(
            detect_indent(spaces2),
            Some(Indent {
                tabs: false,
                size: 2
            })
        );
        let tabs = "all:\n\tcc x\n\tcc y\n\t\tz\n";
        assert_eq!(
            detect_indent(tabs),
            Some(Indent {
                tabs: true,
                size: 0
            })
        );
        assert_eq!(detect_indent("a\nb\n"), None);
    }

    #[test]
    fn indentation_converts_both_ways() {
        assert_eq!(
            convert_indent("\tx\n\t\ty\n  z", false, 4),
            "    x\n        y\n  z"
        );
        assert_eq!(
            convert_indent("    x\n        y\n      z\nw", true, 4),
            "\tx\n\t\ty\n\t  z\nw"
        );
        assert_eq!(convert_indent(" \tx", false, 4), "    x");
    }
}
