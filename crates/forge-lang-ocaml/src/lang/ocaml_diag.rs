//! OCaml's compiler messages (ocamlc, ocamlopt, ocamlfind, and dune, which prints them unchanged):
//!
//! ```text
//! File "bin/main.ml", line 3, characters 10-15:
//! 3 | let x = foo 1
//!               ^^^^^
//! Error: Unbound value foo
//! ```
//!
//! A message is a `File "...", line N, characters A-B:` header, the source excerpt, then the
//! message itself (`Error: ...`, `Error (warning 27 [unused-var-strict]): ...`, `Warning 8
//! [partial-match]: ...`, `Alert deprecated: ...`), which may go on over several lines.  The
//! columns are 0-based byte offsets in OCaml; messages here are 1-based like every other language's (still bytes:
//! `dune_step` makes them characters with the source line).

use std::path::{Path, PathBuf};

use super::BuildMessage;

#[derive(Clone, Debug)]
struct Header {
    file: PathBuf,
    line: usize,
    column: usize,
    end_column: usize,
}

/// What one line of output was.
#[derive(Clone, Debug, PartialEq)]
pub enum Diag {
    /// The message starts here (its first line is the text); [`Diag::More`] lines may follow.
    Message(BuildMessage),
    /// A further line of the last message.
    More(String),
    /// Anything else (the header, the excerpt, dune's status lines).
    Other,
}

/// Reads compiler output line by line.
#[derive(Clone, Debug)]
pub struct DiagParser {
    dir: PathBuf,
    pending: Option<Header>,
    open: bool,
    /// A message whose first line ends in the middle of a sentence (`... was expected of type`): it is given with
    /// the next line, so the type that follows is in its text.
    held: Option<BuildMessage>,
    /// The folder dune announced with `Entering directory '...'`: the paths that follow are relative to it.
    base: Option<PathBuf>,
}

impl DiagParser {
    pub fn new(dir: &Path) -> Self {
        DiagParser {
            dir: dir.to_path_buf(),
            pending: None,
            open: false,
            held: None,
            base: None,
        }
    }

    /// The message still held when the output ends.
    pub fn finish(&mut self) -> Option<BuildMessage> {
        self.held.take()
    }

    pub fn feed(&mut self, raw: &str) -> Diag {
        let line = raw.trim_end();
        if let Some(d) = line
            .strip_prefix("Entering directory '")
            .and_then(|r| r.strip_suffix('\''))
        {
            self.base = Some(PathBuf::from(d));
            return Diag::Other;
        }
        if let Some(h) = parse_header(self.base.as_deref().unwrap_or(&self.dir), line) {
            self.pending = Some(h);
            self.open = false;
            return self.held.take().map_or(Diag::Other, Diag::Message);
        }
        if let Some(mut m) = self.held.take() {
            if line.trim().is_empty() {
                self.pending = None;
                self.open = false;
                return Diag::Message(m);
            }
            m.text.push(' ');
            m.text.push_str(line.trim());
            return Diag::Message(m);
        }
        let Some(h) = self.pending.clone() else {
            return Diag::Other;
        };
        if !self.open {
            return match parse_message_start(line) {
                Some((level, text)) => {
                    self.open = true;
                    let m = BuildMessage {
                        level: level.into(),
                        text,
                        file: Some(h.file),
                        line: h.line,
                        column: h.column + 1,
                        detail: String::new(),
                    };
                    if ends_open(&m.text) {
                        self.held = Some(m);
                        return Diag::Other;
                    }
                    Diag::Message(m)
                }
                None => Diag::Other,
            };
        }
        if line.trim().is_empty() {
            self.pending = None;
            self.open = false;
            return Diag::Other;
        }
        Diag::More(line.trim().to_string())
    }

    /// The end column of the last header (0-based, exclusive); for tools that underline a range.
    pub fn end_column(&self) -> Option<usize> {
        self.pending.as_ref().map(|h| h.end_column)
    }
}

/// Whether a message's first line stops in the middle of a sentence: the compiler wrapped it, and the rest is the next line.
fn ends_open(text: &str) -> bool {
    let t = text.trim_end();
    ["of type", "has type", " but", " with", " and", ":", ","]
        .iter()
        .any(|s| t.ends_with(s))
}

/// `File "x.ml", line 3, characters 4-9:` (also `lines 3-5`, and no characters at all).
fn parse_header(dir: &Path, line: &str) -> Option<Header> {
    let rest = line.strip_prefix("File \"")?;
    let (path, rest) = rest.split_once('"')?;
    let rest = rest.strip_prefix(", ")?.strip_suffix(':')?;
    let (lines, chars) = match rest.split_once(", characters ") {
        Some((l, c)) => (l, Some(c)),
        None => (rest, None),
    };
    let first = lines
        .strip_prefix("lines ")
        .or_else(|| lines.strip_prefix("line "))?;
    let n: usize = first.split('-').next()?.trim().parse().ok()?;
    let (a, b) = match chars.and_then(|c| c.split_once('-')) {
        Some((a, b)) => (a.trim().parse().unwrap_or(0), b.trim().parse().unwrap_or(0)),
        None => (0, 0),
    };
    let p = Path::new(path);
    let file = if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    };
    Some(Header {
        file,
        line: n,
        column: a,
        end_column: b,
    })
}

/// The level and text of the first line of a message.
fn parse_message_start(line: &str) -> Option<(&'static str, String)> {
    if let Some(r) = line.strip_prefix("Error (warning ") {
        // Error (warning 27 [unused-var-strict]): unused variable y.
        let (what, text) = r.split_once("): ")?;
        return Some(("error", format!("{} (warning {what})", text.trim())));
    }
    if let Some(r) = line.strip_prefix("Error: ") {
        return Some(("error", r.trim().to_string()));
    }
    if line == "Error:" {
        return Some(("error", String::new()));
    }
    if let Some(r) = line.strip_prefix("Warning ") {
        // Warning 8 [partial-match]: this pattern-matching is not exhaustive.
        let (what, text) = r.split_once(": ")?;
        return Some(("warning", format!("{} (warning {what})", text.trim())));
    }
    if let Some(r) = line.strip_prefix("Alert ") {
        let (what, text) = r.split_once(": ")?;
        return Some(("warning", format!("{} (alert {what})", text.trim())));
    }
    None
}

/// The messages of a whole output, each with its continuation lines in the text (joined by a space) and the
/// header, excerpt and message lines in `detail`.
pub fn parse_output(dir: &Path, output: &str) -> Vec<BuildMessage> {
    let mut parser = DiagParser::new(dir);
    let mut out: Vec<BuildMessage> = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    for line in output.lines() {
        if line.starts_with("File \"") {
            block.clear();
        }
        block.push(line);
        match parser.feed(line) {
            Diag::Message(m) => out.push(m),
            Diag::More(t) => {
                if let Some(m) = out.last_mut() {
                    m.text.push(' ');
                    m.text.push_str(&t);
                }
            }
            Diag::Other => {}
        }
        if let Some(m) = out.last_mut()
            && (m.detail.is_empty() || block.first().is_some_and(|f| f.starts_with("File \"")))
        {
            m.detail = block.join("\n");
        }
    }
    // A message held for its next line when the output ended first.
    if let Some(mut m) = parser.finish() {
        m.detail = block.join("\n");
        out.push(m);
    }
    out
}

/// `ocamlfind: Package `x' not found` and the likes, which have no place.
pub fn parse_tool_error(line: &str) -> Option<BuildMessage> {
    let t = line.trim();
    let text = t.strip_prefix("ocamlfind: ").or_else(|| {
        t.strip_prefix("Error: ")
            .filter(|r| r.contains("Library") || r.contains("not found"))
    })?;
    Some(BuildMessage {
        level: "error".into(),
        text: text.to_string(),
        file: None,
        line: 0,
        column: 0,
        detail: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNBOUND: &str = "File \"bin/main.ml\", line 3, characters 10-15:\n3 | let x = foo 1\n              ^^^^^\nError: Unbound value foo\n";

    #[test]
    fn an_unbound_value_error_becomes_one_message_with_position_and_caret_detail() {
        crate::register();
        let m = parse_output(Path::new("/p"), UNBOUND);
        assert_eq!(m.len(), 1);
        assert_eq!(
            (
                m[0].level.as_str(),
                m[0].text.as_str(),
                m[0].line,
                m[0].column
            ),
            ("error", "Unbound value foo", 3, 11)
        );
        assert_eq!(m[0].file, Some(PathBuf::from("/p/bin/main.ml")));
        assert!(m[0].detail.contains("^^^^^"));
    }

    #[test]
    fn a_message_over_several_lines() {
        crate::register();
        let out = "File \"lib/a.ml\", line 5, characters 18-19:\n5 |   print_endline 3\n                      ^\nError: This expression has type int but an expression was expected of type\n         string\n\nFile \"lib/b.ml\", line 1, characters 0-3:\n1 | let\n    ^^^\nError: Syntax error\n";
        let m = parse_output(Path::new("/p"), out);
        assert_eq!(m.len(), 2);
        assert_eq!(
            m[0].text,
            "This expression has type int but an expression was expected of type string"
        );
        assert_eq!(
            (m[1].file.clone(), m[1].text.as_str()),
            (Some(PathBuf::from("/p/lib/b.ml")), "Syntax error")
        );
    }

    #[test]
    fn warnings_and_warnings_as_errors() {
        crate::register();
        let out = "File \"bin/main.ml\", line 2, characters 6-7:\n2 | let f x y = x\n          ^\nError (warning 27 [unused-var-strict]): unused variable y.\n\nFile \"bin/main.ml\", lines 4-6, characters 2-10:\n4 | ..match o with\n5 |   | Some x -> x\n6 |   ..\nWarning 8 [partial-match]: this pattern-matching is not exhaustive.\nHere is an example of a case that is not matched:\nNone\n\nFile \"x.ml\", line 9, characters 2-9:\n9 |   foo ()\n      ^^^^^^^\nAlert deprecated: module Stdlib.Pervasives\nUse Stdlib instead.\n";
        let m = parse_output(Path::new("/p"), out);
        assert_eq!(m.len(), 3);
        assert_eq!(
            (m[0].level.as_str(), m[0].text.as_str()),
            (
                "error",
                "unused variable y. (warning 27 [unused-var-strict])"
            )
        );
        assert_eq!(
            (m[1].level.as_str(), m[1].line, m[1].column),
            ("warning", 4, 3)
        );
        assert_eq!(
            m[1].text,
            "this pattern-matching is not exhaustive. (warning 8 [partial-match]) Here is an example of a case that is not matched: None"
        );
        assert_eq!(
            (m[2].level.as_str(), m[2].text.as_str()),
            (
                "warning",
                "module Stdlib.Pervasives (alert deprecated) Use Stdlib instead."
            )
        );
    }

    #[test]
    fn a_header_without_characters_and_a_dune_file_error() {
        crate::register();
        let out = "File \"_none_\", line 1:\nError: Cannot find x\nFile \"dune\", line 3, characters 20-29:\n3 |  (libraries nosuchlib))\n                 ^^^^^^^^^\nError: Library \"nosuchlib\" not found.\n-> required by library \"app\" in _build/default/dune\n";
        let m = parse_output(Path::new("/p"), out);
        assert_eq!(m.len(), 2);
        assert_eq!(
            (m[0].line, m[0].column, m[0].text.as_str()),
            (1, 1, "Cannot find x")
        );
        assert_eq!(m[1].file, Some(PathBuf::from("/p/dune")));
        assert!(m[1].text.starts_with("Library \"nosuchlib\" not found."));
    }

    #[test]
    fn dune_messages_follow_entering_directory() {
        crate::register();
        let m = parse_output(
            Path::new("/p"),
            "Entering directory '/ws/sub'\nFile \"a.ml\", line 2, characters 0-1:\n2 | x\n    ^\nError: boom",
        );
        assert_eq!(m[0].file, Some(PathBuf::from("/ws/sub/a.ml")));
    }

    #[test]
    fn a_held_message_at_the_end_of_the_output_is_kept() {
        crate::register();
        let m = parse_output(
            Path::new("/p"),
            "File \"a.ml\", line 2, characters 0-1:\n2 | x\n    ^\nError: Some unbound names:",
        );
        assert_eq!(
            (m.len(), m[0].text.as_str(), m[0].line),
            (1, "Some unbound names:", 2)
        );
        assert!(m[0].detail.contains("Error: Some unbound names:"));
    }

    #[test]
    fn streaming_gives_the_message_at_its_first_line() {
        crate::register();
        let mut p = DiagParser::new(Path::new("/p"));
        let kinds: Vec<Diag> = UNBOUND.lines().map(|l| p.feed(l)).collect();
        assert!(matches!(kinds[0], Diag::Other) && matches!(kinds[1], Diag::Other));
        assert!(matches!(&kinds[3], Diag::Message(m) if m.text == "Unbound value foo"));
        assert_eq!(p.feed("Error: stray"), Diag::More("Error: stray".into()));
        let mut q = DiagParser::new(Path::new("/p"));
        let wrapped: Vec<Diag> = "File \"a.ml\", line 1, characters 40-42:\n1 | x\n    ^^\nError: The constant \"42\" has type \"int\" but an expression was expected of type\n         \"string\"".lines().map(|l| q.feed(l)).collect();
        assert!(
            matches!(&wrapped[3], Diag::Other),
            "held until the next line"
        );
        assert!(
            matches!(&wrapped[4], Diag::Message(m) if m.text.ends_with("expected of type \"string\""))
        );
        assert_eq!(
            p.feed("Done: 0 targets"),
            Diag::More("Done: 0 targets".into())
        );
        assert_eq!(p.feed(""), Diag::Other);
        assert_eq!(
            p.feed("Done"),
            Diag::Other,
            "after a blank line nothing is part of the message"
        );
        assert!(parse_tool_error("ocamlfind: Package `foo' not found").is_some());
        assert!(parse_tool_error("hello").is_none());
    }
}
