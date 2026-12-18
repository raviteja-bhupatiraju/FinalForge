//! Complete Current Statement (IntelliJ's Ctrl+Shift+Enter), as a pure text
//! function: the caret's line gets its open brackets closed and its
//! terminator, and the caret goes to the next line (inside a new block for a
//! line that opens one).  Which terminator and block form a language has is
//! a small table of families; a language without a row only gets its
//! brackets closed and a new line.

/// How a language ends a statement and opens a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Braces; `;` ends a statement (Rust, C, C++, Zig, JavaScript, TypeScript).
    Semicolon,
    /// Braces, no terminator (Go).
    Braces,
    /// A line ending in `:` opens an indented block (Python).
    Colon,
    /// Indentation blocks opened by `:` or `=` (Nim).
    Nim,
    /// Anything else: brackets only.
    Plain,
}

/// The family of the IDE's language id.
pub fn family_of(lang: &str) -> Family {
    match lang {
        "rust" | "zig" | "c" | "cpp" | "c++" | "javascript" | "typescript" | "java" | "csharp"
        | "php" => Family::Semicolon,
        "go" => Family::Braces,
        "python" => Family::Colon,
        "nim" => Family::Nim,
        _ => Family::Plain,
    }
}

/// The lines that replace the caret's line, and where the caret goes in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    pub lines: Vec<String>,
    /// `(index into lines, column)`.
    pub caret: (usize, usize),
}

const BRACE_HEADERS: &[&str] = &[
    "if",
    "else",
    "for",
    "while",
    "loop",
    "match",
    "switch",
    "fn",
    "func",
    "function",
    "impl",
    "struct",
    "enum",
    "trait",
    "mod",
    "unsafe",
    "try",
    "catch",
    "finally",
    "do",
    "class",
    "interface",
    "namespace",
    "union",
];
const BRACE_MODIFIERS: &[&str] = &[
    "pub", "async", "const", "export", "static", "public", "private", "extern", "default",
    "abstract", "inline", "comptime",
];
const COLON_HEADERS: &[&str] = &[
    "if", "elif", "else", "for", "while", "def", "class", "with", "try", "except", "finally",
    "async", "match", "case",
];
const NIM_HEADERS: &[&str] = &[
    "if",
    "elif",
    "else",
    "when",
    "of",
    "case",
    "for",
    "while",
    "block",
    "try",
    "except",
    "finally",
    "proc",
    "func",
    "method",
    "iterator",
    "template",
    "macro",
    "converter",
    "type",
];

/// What the scan of a line found: its code, a trailing comment, the
/// brackets still open.
struct Scan {
    code: String,
    comment: String,
    open: Vec<char>,
}

/// Scans `line`; `None` when a closing bracket matches nothing.
fn scan(line: &str, family: Family, lang: &str) -> Option<Scan> {
    let chars: Vec<char> = line.chars().collect();
    let hash_comment = matches!(family, Family::Colon | Family::Nim);
    let single_is_string = matches!(lang, "python" | "javascript" | "typescript" | "php");
    let mut open = Vec::new();
    let mut i = 0;
    let mut end = chars.len();
    while i < chars.len() {
        let c = chars[i];
        match c {
            '/' if !hash_comment && chars.get(i + 1) == Some(&'/') => {
                end = i;
                break;
            }
            '#' if hash_comment => {
                end = i;
                break;
            }
            '"' | '`' => {
                i = skip_quoted(&chars, i, c);
                continue;
            }
            '\'' if single_is_string => {
                i = skip_quoted(&chars, i, c);
                continue;
            }
            '\'' => {
                // A character literal, not a lifetime.
                i = match (chars.get(i + 1), chars.get(i + 2)) {
                    (Some('\\'), _) => skip_quoted(&chars, i, c),
                    (Some(_), Some('\'')) => i + 3,
                    _ => i + 1,
                };
                continue;
            }
            '(' | '[' | '{' => open.push(c),
            ')' | ']' | '}' => {
                let want = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                if open.pop() != Some(want) {
                    return None;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let code: String = chars[..end].iter().collect();
    let comment: String = chars[end..].iter().collect();
    Some(Scan {
        code: code.trim_end().to_string(),
        comment,
        open,
    })
}

/// The index after the string that starts at `from`.
fn skip_quoted(chars: &[char], from: usize, quote: char) -> usize {
    let mut i = from + 1;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            c if c == quote => return i + 1,
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

fn closer(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        _ => '}',
    }
}

/// The closers of `open`, innermost first.
fn closers(open: &[char]) -> String {
    open.iter().rev().map(|c| closer(*c)).collect()
}

/// Whether the line's first keyword (modifiers skipped) opens a block.
fn is_header(code: &str, headers: &[&str], modifiers: &[&str]) -> bool {
    let body = code.trim_start().trim_start_matches('}').trim_start();
    body.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .take(4)
        .find(|w| !modifiers.contains(w))
        .is_some_and(|w| headers.contains(&w))
}

fn continues(code: &str) -> bool {
    code.ends_with([',', '=', '+', '-', '*', '/', '&', '|', '.', '?', '\\'])
        && !["->", "++", "--"].iter().any(|op| code.ends_with(op))
}

/// The leading white space of `line`.
pub fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// Completes the statement on `line` (the text of the caret's line);
/// `unit` is one indent level.  `None` when there is nothing to complete
/// (a blank line, an attribute) or the brackets of the line do not match.
pub fn complete(line: &str, lang: &str, unit: &str) -> Option<Completed> {
    let family = family_of(lang);
    let scan = scan(line, family, lang)?;
    let code = scan.code.clone();
    if code.trim().is_empty() || code.trim_start().starts_with("#[") {
        return None;
    }
    let indent = indent_of(line).to_string();
    let inner = format!("{indent}{unit}");
    let with_comment = |code: String| {
        if scan.comment.is_empty() {
            code
        } else {
            format!("{code} {}", scan.comment)
        }
    };
    let block = |header: String, tail: String| Completed {
        caret: (1, inner.chars().count()),
        lines: vec![
            with_comment(header),
            inner.clone(),
            format!("{indent}{tail}"),
        ],
    };
    let next = |code: String| Completed {
        caret: (1, indent.chars().count()),
        lines: vec![with_comment(code), indent.clone()],
    };
    let indented = |code: String| Completed {
        caret: (1, inner.chars().count()),
        lines: vec![with_comment(code), inner.clone()],
    };
    match family {
        Family::Semicolon | Family::Braces => {
            let semicolon = family == Family::Semicolon;
            // A line that ends in an unmatched `{` opens its block.
            if code.ends_with('{') && scan.open.last() == Some(&'{') {
                let rest = &scan.open[..scan.open.len() - 1];
                let end = if !rest.is_empty() && semicolon {
                    ";"
                } else {
                    ""
                };
                return Some(block(code, format!("}}{}{end}", closers(rest))));
            }
            let closed = format!(
                "{code}{}",
                scan.open
                    .iter()
                    .rev()
                    .map(|c| if *c == '{' {
                        " }".to_string()
                    } else {
                        closer(*c).to_string()
                    })
                    .collect::<String>()
            );
            if scan.open.is_empty() && closed.ends_with([';', '}', '{']) {
                return Some(next(closed));
            }
            if continues(&closed) {
                return Some(indented(closed));
            }
            if is_header(&closed, BRACE_HEADERS, BRACE_MODIFIERS) {
                return Some(block(format!("{closed} {{"), "}".into()));
            }
            Some(next(if semicolon && !closed.ends_with(',') {
                format!("{closed};")
            } else {
                closed
            }))
        }
        Family::Colon | Family::Nim => {
            let closed = format!("{code}{}", closers(&scan.open));
            let nim = family == Family::Nim;
            let headers = if nim { NIM_HEADERS } else { COLON_HEADERS };
            if closed.ends_with(':') || (nim && closed.ends_with('=')) {
                return Some(indented(closed));
            }
            if is_header(&closed, headers, &[]) {
                return Some(indented(format!("{closed}:")));
            }
            Some(next(closed))
        }
        Family::Plain => Some(next(format!("{code}{}", closers(&scan.open)))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &str, lang: &str) -> Vec<String> {
        complete(l, lang, "    ").unwrap().lines
    }

    #[test]
    fn rust_statement_gets_brackets_and_semicolon() {
        assert_eq!(
            lines("    let x = foo(bar(1, 2", "rust"),
            ["    let x = foo(bar(1, 2));", "    "]
        );
        assert_eq!(
            complete("let v = vec![1, 2", "rust", "    ").unwrap().caret,
            (1, 0)
        );
    }

    #[test]
    fn rust_header_opens_a_block() {
        let c = complete("    if x > 1", "rust", "    ").unwrap();
        assert_eq!(c.lines, ["    if x > 1 {", "        ", "    }"]);
        assert_eq!(c.caret, (1, 8));
        assert_eq!(
            lines("pub fn run(a: u8", "rust"),
            ["pub fn run(a: u8) {", "    ", "}"]
        );
    }

    #[test]
    fn an_open_brace_is_closed_below_with_the_rest() {
        assert_eq!(
            lines("    foo(bar, {", "rust"),
            ["    foo(bar, {", "        ", "    });"]
        );
        assert_eq!(
            lines("    if a {", "rust"),
            ["    if a {", "        ", "    }"]
        );
    }

    #[test]
    fn finished_and_continued_lines_are_left_alone() {
        assert_eq!(lines("    let x = 1;", "rust"), ["    let x = 1;", "    "]);
        assert_eq!(
            lines("    let x = a +", "rust"),
            ["    let x = a +", "        "]
        );
        assert!(complete("   ", "rust", "    ").is_none());
        assert!(complete("foo(]", "rust", "    ").is_none());
    }

    #[test]
    fn strings_comments_and_lifetimes_hide_brackets() {
        assert_eq!(lines("x = foo(\"(\"", "rust"), ["x = foo(\"(\");", ""]);
        assert_eq!(lines("x = f(1 // (", "rust"), ["x = f(1); // (", ""]);
        assert_eq!(
            lines("fn f<'a>(x: &'a str", "rust"),
            ["fn f<'a>(x: &'a str) {", "    ", "}"]
        );
        assert_eq!(lines("let c = ('(', 1", "rust"), ["let c = ('(', 1);", ""]);
    }

    #[test]
    fn go_has_no_semicolon_and_python_gets_a_colon() {
        assert_eq!(lines("\tx := f(1", "go"), ["\tx := f(1)", "\t"]);
        assert_eq!(
            lines("for i := 0; i < 3; i++", "go"),
            ["for i := 0; i < 3; i++ {", "    ", "}"]
        );
        assert_eq!(
            lines("    if x == (1", "python"),
            ["    if x == (1):", "        "]
        );
        assert_eq!(lines("x = foo(1  # c", "python"), ["x = foo(1) # c", ""]);
        assert_eq!(
            lines("proc go(a: int): int =", "nim"),
            ["proc go(a: int): int =", "    "]
        );
    }

    #[test]
    fn unknown_languages_only_close_brackets() {
        assert_eq!(lines("f (g [1", "haskell"), ["f (g [1])", ""]);
    }
}
