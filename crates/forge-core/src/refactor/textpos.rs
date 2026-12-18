//! LSP positions and text edits on a string.
//!
//! Lines end at `\n`, `\r\n` or a lone `\r` (the LSP's rule); a column
//! counts UTF-8 bytes, UTF-16 code units or chars (the negotiated
//! [`Encoding`]) from the line's start.  A line past the end is the end of
//! the text and a column past the end of its line is the line's end (the
//! LSP says so too); a column inside a character is an error.

use std::fmt;
use std::path::PathBuf;

use lsp_types::{Position, TextEdit};

use crate::lsp::Encoding;

/// Why a plan cannot be applied.  Nothing has been changed when one of
/// these comes back from resolving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// Edits `a` and `b` (indexes into the file's edits) overlap.
    Overlap { a: usize, b: usize },
    /// An edit whose end is before its start.
    BadRange { edit: usize },
    /// A column inside a character.
    SplitChar { line: u32, character: u32 },
    /// The file changed since the server computed its edit.
    Version {
        path: PathBuf,
        expected: i32,
        actual: i32,
    },
    /// A file the plan edits, renames or deletes is not there.
    Missing(PathBuf),
    /// A file the plan creates or renames onto is there already.
    Exists(PathBuf),
    /// Something the plan asks that cannot be undone, or is not supported.
    Unsupported(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Overlap { a, b } => write!(f, "edits {} and {} overlap", a + 1, b + 1),
            EditError::BadRange { edit } => write!(f, "edit {} ends before it starts", edit + 1),
            EditError::SplitChar { line, character } => write!(
                f,
                "position {}:{} is inside a character",
                line + 1,
                character
            ),
            EditError::Version {
                path,
                expected,
                actual,
            } => write!(
                f,
                "{} changed since the edit was computed (version {expected}, now {actual})",
                path.display()
            ),
            EditError::Missing(p) => write!(f, "{} does not exist", p.display()),
            EditError::Exists(p) => write!(f, "{} exists already", p.display()),
            EditError::Unsupported(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for EditError {}

/// Where the lines of a text are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineIndex {
    /// Byte offset of each line's first char.
    starts: Vec<usize>,
    /// Byte offset of each line's end (before its line break).
    ends: Vec<usize>,
    len: usize,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let b = text.as_bytes();
        let mut starts = vec![0];
        let mut ends = Vec::new();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'\n' => {
                    ends.push(i);
                    starts.push(i + 1);
                }
                b'\r' => {
                    ends.push(i);
                    if b.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                    starts.push(i + 1);
                }
                _ => {}
            }
            i += 1;
        }
        ends.push(b.len());
        LineIndex {
            starts,
            ends,
            len: b.len(),
        }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// The byte range of line `line` without its line break.
    pub fn line_range(&self, line: usize) -> (usize, usize) {
        let l = line.min(self.starts.len() - 1);
        (self.starts[l], self.ends[l])
    }

    /// The line holding byte `at`.
    pub fn line_of(&self, at: usize) -> usize {
        self.starts.partition_point(|s| *s <= at).saturating_sub(1)
    }

    /// The byte offset of `pos`.
    pub fn offset(&self, text: &str, pos: Position, enc: Encoding) -> Result<usize, EditError> {
        if pos.line as usize >= self.starts.len() {
            return Ok(self.len);
        }
        let (start, end) = self.line_range(pos.line as usize);
        let mut units = 0u32;
        for (i, c) in text[start..end].char_indices() {
            if units >= pos.character {
                return if units == pos.character {
                    Ok(start + i)
                } else {
                    Err(EditError::SplitChar {
                        line: pos.line,
                        character: pos.character,
                    })
                };
            }
            units += unit_len(c, enc);
        }
        if units < pos.character {
            // Past the line's end: the end.
            return Ok(end);
        }
        if units == pos.character {
            Ok(end)
        } else {
            Err(EditError::SplitChar {
                line: pos.line,
                character: pos.character,
            })
        }
    }

    /// The position of byte `at` (on a char boundary).
    pub fn position(&self, text: &str, at: usize, enc: Encoding) -> Position {
        let line = self.line_of(at);
        let (start, _) = self.line_range(line);
        let character = text[start..at.max(start)]
            .chars()
            .map(|c| unit_len(c, enc))
            .sum();
        Position {
            line: line as u32,
            character,
        }
    }

    /// `(line, column in chars)` of byte `at`: the editor's coordinates.
    pub fn char_pos(&self, text: &str, at: usize) -> (u32, u32) {
        let p = self.position(text, at, Encoding::Utf32);
        (p.line, p.character)
    }
}

fn unit_len(c: char, enc: Encoding) -> u32 {
    match enc {
        Encoding::Utf8 => c.len_utf8() as u32,
        Encoding::Utf16 => c.len_utf16() as u32,
        Encoding::Utf32 => 1,
    }
}

/// The line break a text uses (the first one), `\n` when it has none.
pub fn detect_eol(text: &str) -> &'static str {
    match text.find(['\r', '\n']) {
        Some(i) if text[i..].starts_with("\r\n") => "\r\n",
        Some(i) if text[i..].starts_with('\r') => "\r",
        _ => "\n",
    }
}

/// `s` with every line break (`\n`, `\r\n`, `\r`) as `eol`.
pub fn normalize_eol(s: &str, eol: &str) -> String {
    if !s.contains(['\r', '\n']) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push_str(eol);
            }
            '\n' => out.push_str(eol),
            c => out.push(c),
        }
    }
    out
}

/// One edit as byte offsets in the text it was resolved against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByteEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
    /// Its index among the edits it came from.
    pub index: usize,
}

/// One edit as the editor takes it: `(line, char column)` positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharEdit {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub text: String,
}

/// The edits as byte ranges, sorted (equal places keep their order), their
/// new text with the document's line breaks.  Overlapping edits are an
/// error; so is an edit that ends before it starts.
pub fn resolve_edits(
    text: &str,
    edits: &[TextEdit],
    enc: Encoding,
) -> Result<Vec<ByteEdit>, EditError> {
    let idx = LineIndex::new(text);
    let eol = detect_eol(text);
    let mut out = Vec::with_capacity(edits.len());
    for (i, e) in edits.iter().enumerate() {
        let start = idx.offset(text, e.range.start, enc)?;
        let end = idx.offset(text, e.range.end, enc)?;
        if end < start {
            return Err(EditError::BadRange { edit: i });
        }
        out.push(ByteEdit {
            start,
            end,
            text: normalize_eol(&e.new_text, eol),
            index: i,
        });
    }
    out.sort_by_key(|e| (e.start, e.end, e.index));
    let mut reach = 0usize;
    let mut last = 0usize;
    for (n, e) in out.iter().enumerate() {
        if n > 0 && e.start < reach {
            let (a, b) = (out[last].index, e.index);
            return Err(EditError::Overlap {
                a: a.min(b),
                b: a.max(b),
            });
        }
        if e.end >= reach {
            reach = e.end;
            last = n;
        }
    }
    Ok(out)
}

/// Applies resolved edits (sorted, not overlapping) to the text they were
/// resolved against.
pub fn apply_resolved(text: &str, edits: &[ByteEdit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in edits {
        out.push_str(&text[at..e.start]);
        out.push_str(&e.text);
        at = e.end;
    }
    out.push_str(&text[at..]);
    out
}

/// `text` with `edits` applied.
pub fn apply_edits(text: &str, edits: &[TextEdit], enc: Encoding) -> Result<String, EditError> {
    Ok(apply_resolved(text, &resolve_edits(text, edits, enc)?))
}

/// The edits for the editor (positions in chars).
pub fn char_edits(text: &str, edits: &[ByteEdit]) -> Vec<CharEdit> {
    let idx = LineIndex::new(text);
    edits
        .iter()
        .map(|e| CharEdit {
            start: idx.char_pos(text, e.start),
            end: idx.char_pos(text, e.end),
            text: e.text.clone(),
        })
        .collect()
}
