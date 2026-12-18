//! Document text kept by the client for position-encoding conversion,
//! semantic-token decoding and incremental-sync diffs.

use std::borrow::Cow;
use std::sync::Arc;

use ccl::extra::codeedit::{TextPos, map_pos};
use lsp_types::{Position, SemanticTokens, SemanticTokensLegend};

/// A position in the editor's coordinates: zero-based line and column,
/// where columns count Unicode scalar values (chars).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharPos {
    /// Zero-based line (lines are separated by `\n`).
    pub line: u32,
    /// Zero-based column in chars.
    pub col: u32,
}

impl CharPos {
    /// Shorthand constructor.
    pub fn new(line: u32, col: u32) -> CharPos {
        CharPos { line, col }
    }
}

/// A half-open range of [`CharPos`]itions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CharRange {
    /// Inclusive start.
    pub start: CharPos,
    /// Exclusive end.
    pub end: CharPos,
}

impl CharRange {
    /// Shorthand constructor.
    pub fn new(start: CharPos, end: CharPos) -> CharRange {
        CharRange { start, end }
    }
}

/// One semantic token in editor coordinates; [`DecodedTokens`] knows the names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedToken {
    /// Zero-based line.
    pub line: u32,
    /// Start column in chars.
    pub start_col: u32,
    /// Length in chars.
    pub len: u32,
    /// Index of the token's type in the server's legend.
    pub token_type: u32,
    /// One bit per modifier of the server's legend.
    pub modifiers: u32,
}

/// A document's semantic tokens and the server's legend, which names their types and modifiers.
#[derive(Clone, Debug, Default)]
pub struct DecodedTokens {
    pub tokens: Vec<DecodedToken>,
    pub legend: Arc<SemanticTokensLegend>,
}

impl DecodedTokens {
    /// The type of `t` (`"function"`, `"keyword"`...; its number when the legend has none).
    pub fn type_name(&self, t: &DecodedToken) -> Cow<'_, str> {
        match self.legend.token_types.get(t.token_type as usize) {
            Some(name) => Cow::Borrowed(name.as_str()),
            None => Cow::Owned(t.token_type.to_string()),
        }
    }

    /// The modifiers of `t` (`"declaration"`, `"mutable"`...).
    pub fn modifier_names(&self, t: &DecodedToken) -> Vec<String> {
        (0..u32::BITS)
            .filter(|bit| t.modifiers & (1 << bit) != 0)
            .map(|bit| {
                self.legend
                    .token_modifiers
                    .get(bit as usize)
                    .map_or_else(|| format!("#{bit}"), |m| m.as_str().to_string())
            })
            .collect()
    }

    /// The bit of the modifier `name` in [`DecodedToken::modifiers`] (0: the server has no such modifier).
    pub fn modifier_bit(&self, name: &str) -> u32 {
        self.legend
            .token_modifiers
            .iter()
            .position(|m| m.as_str() == name)
            .and_then(|i| 1u32.checked_shl(i as u32))
            .unwrap_or(0)
    }
}

/// The negotiated `positionEncoding`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Columns count UTF-8 bytes.
    Utf8,
    /// Columns count UTF-16 code units (the LSP default).
    Utf16,
    /// Columns count chars: conversions are the identity.
    Utf32,
}

impl Encoding {
    pub(crate) fn from_kind(kind: Option<&lsp_types::PositionEncodingKind>) -> Encoding {
        match kind.map(|k| k.as_str()) {
            Some("utf-8") => Encoding::Utf8,
            Some("utf-32") => Encoding::Utf32,
            _ => Encoding::Utf16,
        }
    }

    /// How many columns `c` takes.
    fn width(self, c: char) -> usize {
        match self {
            Encoding::Utf8 => c.len_utf8(),
            Encoding::Utf16 => c.len_utf16(),
            Encoding::Utf32 => 1,
        }
    }
}

/// A place in a line, counted three ways.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    bytes: usize,
    chars: usize,
    /// Columns in the server's encoding.
    units: usize,
}

impl Place {
    /// The place `units` columns into `line`, or the line's end; inside a character: its start.
    /// Walks on from `self` (which must not be past it).
    fn advance(self, line: &str, units: usize, enc: Encoding) -> Place {
        let mut p = self;
        for c in line[p.bytes..].chars() {
            let w = enc.width(c);
            if p.units + w > units {
                break;
            }
            p = Place {
                bytes: p.bytes + c.len_utf8(),
                chars: p.chars + 1,
                units: p.units + w,
            };
        }
        p
    }
}

/// A document's text and where its lines start; a position is converted by walking its line.
///
/// Lines are split at `\n` only (like rustc and rust-analyzer), not at the
/// extra Unicode separators.
#[derive(Clone, Debug)]
pub(crate) struct DocText {
    pub text: String,
    /// Byte offset where each line starts.
    line_starts: Vec<usize>,
}

impl DocText {
    pub fn new(text: &str) -> DocText {
        let mut line_starts = vec![0];
        line_starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'\n')
                .map(|(i, _)| i + 1),
        );
        DocText {
            text: text.to_string(),
            line_starts,
        }
    }

    /// `line` without its terminator (empty past the end of the text).
    fn line(&self, line: u32) -> &str {
        let line = line as usize;
        let Some(&start) = self.line_starts.get(line) else {
            return "";
        };
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(self.text.len(), |&n| n - 1);
        let line = &self.text[start..end];
        line.strip_suffix('\r').unwrap_or(line)
    }

    /// Editor position -> LSP position in `enc`, clamped into the text
    /// (rust-analyzer rejects positions past the end of a line or file).
    pub fn to_lsp(&self, pos: CharPos, enc: Encoding) -> Position {
        let last = self.line_starts.len() as u32 - 1;
        let pos = if pos.line > last {
            CharPos::new(last, u32::MAX)
        } else {
            pos
        };
        let character: usize = self
            .line(pos.line)
            .chars()
            .take(pos.col as usize)
            .map(|c| enc.width(c))
            .sum();
        Position::new(pos.line, character as u32)
    }

    /// LSP position in `enc` -> editor position (columns past the line end
    /// clamp to it; offsets inside a char round down).
    pub fn pos_from_lsp(&self, pos: Position, enc: Encoding) -> CharPos {
        if enc == Encoding::Utf32 {
            return CharPos::new(pos.line, pos.character);
        }
        let place = Place::default().advance(self.line(pos.line), pos.character as usize, enc);
        CharPos::new(pos.line, place.chars as u32)
    }

    /// Converts a byte offset into `text` (on a char boundary) to an editor position.
    pub fn pos_of_byte(&self, byte: usize) -> CharPos {
        let line = self.line_starts.partition_point(|&s| s <= byte) - 1;
        let col = self.text[self.line_starts[line]..byte].chars().count();
        CharPos::new(line as u32, col as u32)
    }
}

/// The single edited region between `old` and `new`: `(start, old_end,
/// new_end)` byte offsets, or `None` when the texts are equal. Boundaries
/// stay on char boundaries and never split a `\r\n`.
pub(crate) fn diff(old: &str, new: &str) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    let mut start = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
    while start > 0
        && (!old.is_char_boundary(start) || !new.is_char_boundary(start) || ob[start - 1] == b'\r')
    {
        start -= 1;
    }
    let max_suffix = (ob.len() - start).min(nb.len() - start);
    let mut suffix = ob
        .iter()
        .rev()
        .zip(nb.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while suffix > 0
        && (!old.is_char_boundary(ob.len() - suffix)
            || !new.is_char_boundary(nb.len() - suffix)
            || ob[ob.len() - suffix] == b'\n')
    {
        suffix -= 1;
    }
    Some((start, ob.len() - suffix, nb.len() - suffix))
}

/// A change sent to a server: `start..old_end` became `start..new_end`, in its columns.
pub(crate) struct SentChange {
    start: TextPos,
    old_end: TextPos,
    new_end: TextPos,
}

impl SentChange {
    /// The region [`diff`] found between `old` and `new`.
    pub fn new(old: &DocText, new: &DocText, region: (usize, usize, usize), enc: Encoding) -> Self {
        let (start, old_end, new_end) = whole_lines(&old.text, &new.text, region);
        let at = |d: &DocText, byte| text_pos(d.to_lsp(d.pos_of_byte(byte), enc));
        SentChange {
            start: at(old, start),
            old_end: at(old, old_end),
            new_end: at(new, new_end),
        }
    }

    /// Where `p` is after the change (as the editor moves its own diagnostics).
    pub fn map(&self, p: Position) -> Position {
        let p = map_pos(text_pos(p), self.start, self.old_end, self.new_end);
        Position::new(p.line as u32, p.col as u32)
    }
}

fn text_pos(p: Position) -> TextPos {
    TextPos::new(p.line as usize, p.character as usize)
}

/// Inserted or deleted lines as whole lines: [`diff`] lets the region begin inside a line when the next one
/// begins alike (`let x;` put before `let y;`), and what is on that next line would seem to be before it.
fn whole_lines(old: &str, new: &str, region: (usize, usize, usize)) -> (usize, usize, usize) {
    let (start, old_end, new_end) = region;
    let (text, end) = match (start == old_end, start == new_end) {
        (true, false) => (new, new_end),
        (false, true) => (old, old_end),
        _ => return region,
    };
    let text = text.as_bytes();
    let line = text[..start]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |n| n + 1);
    let back = start - line;
    let moved = end - back;
    if moved > line && text[moved - 1] == b'\n' && text[line..start] == text[moved..end] {
        (line, old_end - back, new_end - back)
    } else {
        region
    }
}

/// Decodes the relative semantic-token stream into editor coordinates.
/// `doc` is needed unless `enc` is UTF-32.
pub(crate) fn decode_tokens(
    tokens: &SemanticTokens,
    doc: Option<&DocText>,
    enc: Encoding,
) -> Vec<DecodedToken> {
    let mut out = Vec::with_capacity(tokens.data.len());
    let (mut line, mut start) = (0u32, 0u32);
    // The last token's start: the next one of its line goes on from there.
    let (mut text, mut at) = (doc.map_or("", |d| d.line(0)), Place::default());
    for t in &tokens.data {
        // Saturating: a server's bogus deltas must not overflow (and panic).
        if t.delta_line > 0 {
            line = line.saturating_add(t.delta_line);
            start = t.delta_start;
            (text, at) = (doc.map_or("", |d| d.line(line)), Place::default());
        } else {
            start = start.saturating_add(t.delta_start);
        }
        let end = start.saturating_add(t.length);
        let (start_col, end_col) = if enc == Encoding::Utf32 || doc.is_none() {
            (start, end)
        } else {
            at = at.advance(text, start as usize, enc);
            (
                at.chars as u32,
                at.advance(text, end as usize, enc).chars as u32,
            )
        };
        out.push(DecodedToken {
            line,
            start_col,
            len: end_col.saturating_sub(start_col),
            token_type: t.token_type,
            modifiers: t.token_modifiers_bitset,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{SemanticToken, SemanticTokenModifier, SemanticTokenType};

    #[test]
    fn utf16_and_utf8_conversions() {
        // 😀 is 2 UTF-16 units / 4 bytes, 日本 are 1 unit / 3 bytes each.
        let d = DocText::new("fn a() {}\r\nlet s = \"😀日本\"; x\n\nlast");
        let x = CharPos::new(1, 15);
        assert_eq!(d.to_lsp(x, Encoding::Utf16), Position::new(1, 16));
        assert_eq!(d.to_lsp(x, Encoding::Utf8), Position::new(1, 22));
        assert_eq!(d.to_lsp(x, Encoding::Utf32), Position::new(1, 15));
        assert_eq!(d.pos_from_lsp(Position::new(1, 16), Encoding::Utf16), x);
        assert_eq!(d.pos_from_lsp(Position::new(1, 22), Encoding::Utf8), x);
        // After the emoji: char 10 = utf16 11.
        assert_eq!(
            d.pos_from_lsp(Position::new(1, 11), Encoding::Utf16),
            CharPos::new(1, 10)
        );
        // Inside the surrogate pair rounds down to the emoji.
        assert_eq!(
            d.pos_from_lsp(Position::new(1, 10), Encoding::Utf16),
            CharPos::new(1, 9)
        );
        // Past the end clamps to the line end, before "\r\n".
        assert_eq!(
            d.to_lsp(CharPos::new(0, 99), Encoding::Utf16),
            Position::new(0, 9)
        );
        assert_eq!(
            d.pos_from_lsp(Position::new(0, 99), Encoding::Utf16),
            CharPos::new(0, 9)
        );
        assert_eq!(
            d.pos_from_lsp(Position::new(2, 5), Encoding::Utf16),
            CharPos::new(2, 0)
        );
        assert_eq!(
            d.to_lsp(CharPos::new(3, 4), Encoding::Utf16),
            Position::new(3, 4)
        );
        assert_eq!(
            d.to_lsp(CharPos::new(3, 9), Encoding::Utf32),
            Position::new(3, 4)
        );
        assert_eq!(
            d.to_lsp(CharPos::new(7, 0), Encoding::Utf16),
            Position::new(3, 4)
        );
        // Past the last line clamps to EOF.
        assert_eq!(
            d.pos_from_lsp(Position::new(9, 0), Encoding::Utf16),
            CharPos::new(9, 0)
        );
        assert_eq!(d.pos_of_byte(33), x);
    }

    /// Every position of a text with astral characters and CRLF, in every encoding, against a plain count.
    #[test]
    fn every_position_converts_both_ways_in_every_encoding() {
        let text =
            "a\u{1F600}b\r\n\u{65E5}\u{672C}\u{1F680}\u{1F680}x\r\n\r\ne\u{301}\tz\nlast\u{1F600}";
        let d = DocText::new(text);
        let mut line_start = 0;
        for (n, raw) in text.split('\n').enumerate() {
            let line = raw.trim_end_matches('\r');
            let n = n as u32;
            for (enc, width) in [
                (Encoding::Utf8, char::len_utf8 as fn(char) -> usize),
                (Encoding::Utf16, char::len_utf16),
                (Encoding::Utf32, |_| 1),
            ] {
                let mut unit = 0;
                for (col, c) in line.chars().enumerate() {
                    let pos = CharPos::new(n, col as u32);
                    assert_eq!(d.to_lsp(pos, enc), Position::new(n, unit as u32));
                    // Every unit inside a character belongs to it.
                    for u in unit..unit + width(c) {
                        assert_eq!(
                            d.pos_from_lsp(Position::new(n, u as u32), enc),
                            pos,
                            "{enc:?}"
                        );
                    }
                    unit += width(c);
                }
                let end = CharPos::new(n, line.chars().count() as u32);
                assert_eq!(d.to_lsp(end, enc), Position::new(n, unit as u32));
                assert_eq!(
                    d.to_lsp(CharPos::new(n, 999), enc),
                    Position::new(n, unit as u32)
                );
                assert_eq!(d.pos_from_lsp(Position::new(n, unit as u32), enc), end);
                if enc != Encoding::Utf32 {
                    assert_eq!(d.pos_from_lsp(Position::new(n, u32::MAX), enc), end);
                }
            }
            for (col, (i, _)) in line.char_indices().enumerate() {
                assert_eq!(d.pos_of_byte(line_start + i), CharPos::new(n, col as u32));
            }
            line_start += raw.len() + 1;
        }
        assert_eq!(d.pos_of_byte(text.len()), CharPos::new(4, 5));
    }

    #[test]
    fn diff_finds_single_edit() {
        assert_eq!(diff("abc", "abc"), None);
        assert_eq!(diff("hello world", "hello brave world"), Some((6, 6, 12)));
        assert_eq!(diff("a😀b", "a😁b"), Some((1, 5, 5)));
        // Never splits CRLF.
        assert_eq!(diff("a\r\nb", "a\r\n\r\nb"), Some((3, 3, 5)));
        assert_eq!(diff("a\nb", "a\r\nb"), Some((1, 2, 3)));
        assert_eq!(diff("a\r\nb", "a\rx\r\nb"), Some((1, 1, 3)));
        assert_eq!(diff("aaa", "aa"), Some((2, 3, 2)));
    }

    #[test]
    fn decodes_semantic_tokens() {
        let legend = SemanticTokensLegend {
            token_types: vec![
                SemanticTokenType::KEYWORD,
                SemanticTokenType::FUNCTION,
                SemanticTokenType::STRING,
            ],
            token_modifiers: vec![
                SemanticTokenModifier::DECLARATION,
                SemanticTokenModifier::STATIC,
            ],
        };
        let d = DocText::new("fn main() {\n    let s = \"😀\"; f();\n}");
        let tok = |dl, ds, len, ty, m| SemanticToken {
            delta_line: dl,
            delta_start: ds,
            length: len,
            token_type: ty,
            token_modifiers_bitset: m,
        };
        // UTF-16: "😀" string is 4 units long (quotes + surrogate pair); `f` at unit 18.
        let toks = SemanticTokens {
            result_id: None,
            data: vec![
                tok(0, 0, 2, 0, 0),
                tok(0, 3, 4, 1, 0b11),
                tok(1, 12, 4, 2, 0),
                tok(0, 6, 1, 1, 0),
            ],
        };
        let decoded = DecodedTokens {
            tokens: decode_tokens(&toks, Some(&d), Encoding::Utf16),
            legend: Arc::new(legend),
        };
        let out = &decoded.tokens;
        assert_eq!(
            out[0],
            DecodedToken {
                line: 0,
                start_col: 0,
                len: 2,
                token_type: 0,
                modifiers: 0
            }
        );
        assert_eq!(decoded.type_name(&out[0]), "keyword");
        assert_eq!(decoded.type_name(&out[1]), "function");
        assert_eq!(decoded.modifier_names(&out[0]), Vec::<String>::new());
        assert_eq!(decoded.modifier_names(&out[1]), ["declaration", "static"]);
        assert_eq!(out[1].modifiers & decoded.modifier_bit("static"), 0b10);
        assert_eq!(decoded.modifier_bit("mutable"), 0);
        // What the legend does not name.
        let odd = DecodedToken {
            token_type: 9,
            modifiers: 1 << 31,
            ..out[0]
        };
        assert_eq!(decoded.type_name(&odd), "9");
        assert_eq!(decoded.modifier_names(&odd), ["#31"]);
        assert_eq!((out[2].line, out[2].start_col, out[2].len), (1, 12, 3));
        assert_eq!((out[3].line, out[3].start_col, out[3].len), (1, 17, 1));
    }

    /// Tokens are decoded along their line; each must land where a conversion of its own puts it, overlapping
    /// tokens, offsets inside a character and tokens past the line's or the text's end included.
    #[test]
    fn tokens_land_where_single_conversions_do() {
        let d = DocText::new("a\u{1F600}b \u{65E5}\u{672C}\u{1F680}c\r\n\u{1F680}xy\n");
        let tok = |dl, ds, len| SemanticToken {
            delta_line: dl,
            delta_start: ds,
            length: len,
            token_type: 0,
            token_modifiers_bitset: 0,
        };
        let data = vec![
            tok(0, 0, 1),
            tok(0, 1, 5),
            tok(0, 1, 2),
            tok(0, 3, 4),
            tok(0, 3, 90),
            tok(0, 90, 2),
            tok(0, u32::MAX, u32::MAX),
            tok(1, 2, 2),
            tok(0, 0, 1),
            tok(1, 0, 3),
            tok(7, 1, 1),
        ];
        let toks = SemanticTokens {
            result_id: None,
            data,
        };
        for enc in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            let (mut line, mut start) = (0u32, 0u32);
            for (t, got) in toks.data.iter().zip(decode_tokens(&toks, Some(&d), enc)) {
                start = if t.delta_line > 0 { 0 } else { start }.saturating_add(t.delta_start);
                line += t.delta_line;
                let from = d.pos_from_lsp(Position::new(line, start), enc).col;
                let to = d
                    .pos_from_lsp(Position::new(line, start.saturating_add(t.length)), enc)
                    .col;
                assert_eq!(
                    (got.line, got.start_col, got.len),
                    (line, from, to - from),
                    "{enc:?} {t:?}"
                );
            }
        }
    }
}
