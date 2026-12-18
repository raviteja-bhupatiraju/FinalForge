//! OCaml highlighting without a grammar: a small line-based lexer, used when the tree-sitter grammar
//! (`code-editor-ocaml`, about 9 MB of parse tables for the implementation and interface grammars) is not
//! built in.  It knows nested comments (`(* (* *) *)`, `(** doc *)`), strings with escapes (also over
//! several lines), characters, numbers, attributes and extension nodes (`[@@deriving show]`, `[%expect]`),
//! keywords, module paths, constructors, type variables and labels.  The language server's semantic tokens
//! refine it.

use super::highlight::{Highlighter, Token, TokenKind};

/// The state between lines: bits 0..15 the comment depth, bit 16 inside a string, bit 17 the comment is a doc comment.
const IN_STRING: u32 = 1 << 16;
const DOC: u32 = 1 << 17;

const KEYWORDS: &[&str] = &[
    "and",
    "as",
    "assert",
    "asr",
    "begin",
    "class",
    "constraint",
    "end",
    "exception",
    "external",
    "functor",
    "fun",
    "function",
    "in",
    "include",
    "inherit",
    "initializer",
    "land",
    "lazy",
    "let",
    "lor",
    "lsl",
    "lsr",
    "lxor",
    "method",
    "mod",
    "module",
    "mutable",
    "new",
    "nonrec",
    "object",
    "of",
    "open",
    "or",
    "private",
    "rec",
    "sig",
    "struct",
    "type",
    "val",
    "virtual",
];
const CONTROL: &[&str] = &[
    "do", "done", "downto", "else", "for", "if", "match", "then", "to", "try", "when", "while",
    "with",
];
const BUILTIN_TYPES: &[&str] = &[
    "int",
    "float",
    "string",
    "bool",
    "unit",
    "char",
    "list",
    "option",
    "array",
    "ref",
    "bytes",
    "exn",
    "int32",
    "int64",
    "nativeint",
    "result",
    "lazy_t",
    "format",
];

/// OCaml's line-based highlighter.
#[derive(Clone, Copy, Debug, Default)]
pub struct OcamlHighlighter;

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

fn is_op_char(c: char) -> bool {
    "!$%&*+-/:<=>?@^|~#.".contains(c)
}

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        out.push(Token { start, end, kind });
    }
}

impl Highlighter for OcamlHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut out: Vec<Token> = Vec::new();
        let mut depth = state & 0xffff;
        let mut in_string = state & IN_STRING != 0;
        let mut doc = state & DOC != 0;
        let mut i = 0;
        // What the previous word was, to tell `let f x` from `let x = 1`.
        let mut after_let = false;
        while i < n {
            let start = i;
            if depth > 0 {
                // Inside a comment: until the matching `*)`; strings in comments are not special here.
                let kind = if doc {
                    TokenKind::DocComment
                } else {
                    TokenKind::Comment
                };
                while i < n && depth > 0 {
                    if chars[i] == '(' && chars.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&')') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                push(&mut out, start, i, kind);
                if depth == 0 {
                    doc = false;
                }
                continue;
            }
            if in_string {
                let (end, closed) = lex_string(&chars, start, i, &mut out);
                in_string = !closed;
                i = end;
                continue;
            }
            let c = chars[i];
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '(' && chars.get(i + 1) == Some(&'*') && chars.get(i + 2) != Some(&')') {
                doc = chars.get(i + 2) == Some(&'*') && chars.get(i + 3) != Some(&')');
                depth = 1;
                let kind = if doc {
                    TokenKind::DocComment
                } else {
                    TokenKind::Comment
                };
                i += 2;
                while i < n && depth > 0 {
                    if chars[i] == '(' && chars.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&')') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                push(&mut out, start, i, kind);
                if depth == 0 {
                    doc = false;
                }
                continue;
            }
            if c == '"' {
                let (end, closed) = lex_string(&chars, start, i + 1, &mut out);
                in_string = !closed;
                i = end;
                continue;
            }
            if c == '\'' {
                // A character literal 'a', '\n', '\'' , or a type variable 'a.
                let lit_end = if chars.get(i + 1) == Some(&'\\') {
                    chars[i + 2..]
                        .iter()
                        .position(|c| *c == '\'')
                        .map(|p| i + 2 + p + 1)
                } else if chars.get(i + 2) == Some(&'\'')
                    && chars.get(i + 1).is_some_and(|c| *c != '\'')
                {
                    Some(i + 3)
                } else {
                    None
                };
                match lit_end {
                    Some(e) => {
                        push(&mut out, start, e, TokenKind::String);
                        i = e;
                    }
                    None if chars.get(i + 1).is_some_and(|c| is_ident_start(*c)) => {
                        i += 1;
                        while i < n && is_ident(chars[i]) {
                            i += 1;
                        }
                        push(&mut out, start, i, TokenKind::TypeParameter);
                    }
                    None => {
                        i += 1;
                        push(&mut out, start, i, TokenKind::Punctuation);
                    }
                }
                continue;
            }
            if c.is_ascii_digit() {
                i += 1;
                while i < n
                    && (chars[i].is_ascii_alphanumeric()
                        || chars[i] == '_'
                        || (chars[i] == '.'
                            && chars
                                .get(i + 1)
                                .is_some_and(|d| d.is_ascii_digit() || *d == '_')))
                {
                    i += 1;
                }
                // 1. and 1e-3
                if chars.get(i) == Some(&'.') && !chars.get(i + 1).is_some_and(|d| *d == '.') {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Number);
                after_let = false;
                continue;
            }
            if c == '[' && matches!(chars.get(i + 1), Some('@' | '%')) {
                // [@attr ...], [@@attr], [@@@attr], [%ext ...], [%%ext]: through the matching `]` on this line.
                let mut d = 0;
                while i < n {
                    match chars[i] {
                        '[' => d += 1,
                        ']' => {
                            d -= 1;
                            if d == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Attribute);
                continue;
            }
            if is_ident_start(c) {
                i += 1;
                while i < n && is_ident(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let next_non_space = chars[i..].iter().find(|c| !c.is_whitespace()).copied();
                let kind = if c.is_uppercase() {
                    if chars.get(i) == Some(&'.') && chars.get(i + 1).is_some_and(|d| *d != '.') {
                        TokenKind::Namespace
                    } else {
                        TokenKind::EnumMember
                    }
                } else if word == "true" || word == "false" {
                    TokenKind::Constant
                } else if CONTROL.contains(&word.as_str()) {
                    TokenKind::ControlKeyword
                } else if KEYWORDS.contains(&word.as_str()) {
                    TokenKind::Keyword
                } else if BUILTIN_TYPES.contains(&word.as_str()) && !(chars.get(i) == Some(&'.')) {
                    TokenKind::BuiltinType
                } else if after_let {
                    // `let f x = ...` names a function; `let x = ...` or `let x : t = ...` a variable.
                    match next_non_space {
                        Some('=' | ':' | ',') | None => TokenKind::Variable,
                        _ => TokenKind::Function,
                    }
                } else {
                    TokenKind::Text
                };
                after_let = matches!(word.as_str(), "let" | "and" | "val" | "external" | "rec")
                    || (after_let && word == "rec");
                push(&mut out, start, i, kind);
                continue;
            }
            after_let = false;
            if (c == '~' || c == '?') && chars.get(i + 1).is_some_and(|d| is_ident_start(*d)) {
                i += 1;
                while i < n && is_ident(chars[i]) {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Label);
                continue;
            }
            if is_op_char(c) {
                i += 1;
                while i < n && is_op_char(chars[i]) {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Operator);
                continue;
            }
            i += 1;
            push(
                &mut out,
                start,
                i,
                if "()[]{};,`".contains(c) {
                    TokenKind::Punctuation
                } else {
                    TokenKind::Text
                },
            );
        }
        let mut st = depth & 0xffff;
        if in_string {
            st |= IN_STRING;
        }
        if doc && depth > 0 {
            st |= DOC;
        }
        (out, st)
    }
}

/// Lexes a string from `from` (just after its opening quote, or the line's start when it continues) and pushes its
/// tokens, the first beginning at `token_start`.  Returns the index after the string (or the line's end) and whether
/// the closing quote was found.
fn lex_string(
    chars: &[char],
    token_start: usize,
    from: usize,
    out: &mut Vec<Token>,
) -> (usize, bool) {
    let n = chars.len();
    let mut seg = token_start;
    let mut i = from;
    let mut push = |start: usize, end: usize, kind: TokenKind| {
        if end > start {
            out.push(Token { start, end, kind });
        }
    };
    while i < n {
        match chars[i] {
            '"' => {
                push(seg, i + 1, TokenKind::String);
                return (i + 1, true);
            }
            '\\' if i + 1 < n => {
                push(seg, i, TokenKind::String);
                let s = i;
                i += 2;
                let take = match chars[i - 1] {
                    'x' => 2,
                    'o' => 3,
                    c if c.is_ascii_digit() => 2,
                    _ => 0,
                };
                i = (i + take).min(n);
                push(s, i, TokenKind::Escape);
                seg = i;
            }
            _ => i += 1,
        }
    }
    push(seg, n, TokenKind::String);
    (n, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(line: &str, state: u32) -> (Vec<(std::string::String, TokenKind)>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let (t, s) = OcamlHighlighter.highlight_line(line, state);
        (
            t.into_iter()
                .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
                .collect(),
            s,
        )
    }

    #[test]
    fn keywords_names_numbers_and_operators() {
        let (t, s) = kinds("let rec fact n = if n <= 1 then 1 else n * fact (n - 1)", 0);
        assert_eq!(s, 0);
        let get = |w: &str| t.iter().find(|(x, _)| x == w).map(|(_, k)| *k);
        assert_eq!(get("let"), Some(Keyword));
        assert_eq!(get("rec"), Some(Keyword));
        assert_eq!(get("if"), Some(ControlKeyword));
        assert_eq!(get("then"), Some(ControlKeyword));
        assert_eq!(get("<="), Some(Operator));
        assert_eq!(get("1"), Some(Number));
        assert_eq!(t[2], ("fact".to_string(), Function));
    }

    #[test]
    fn modules_constructors_types_attributes_and_labels() {
        let (t, _) = kinds("type t = Some of 'a list [@@deriving show]", 0);
        assert!(
            t.contains(&("Some".to_string(), EnumMember))
                && t.contains(&("'a".to_string(), TypeParameter))
                && t.contains(&("list".to_string(), BuiltinType))
        );
        assert!(t.contains(&("[@@deriving show]".to_string(), Attribute)));
        let (t, _) = kinds("List.map ~f:(fun x -> x) Foo.bar", 0);
        assert!(
            t.contains(&("List".to_string(), Namespace))
                && t.contains(&("~f".to_string(), Label))
                && t.contains(&("Foo".to_string(), Namespace))
        );
        let (t, _) = kinds("let c = 'a' and d = '\\n' and e = true", 0);
        assert!(
            t.contains(&("'a'".to_string(), String))
                && t.contains(&("'\\n'".to_string(), String))
                && t.contains(&("true".to_string(), Constant))
        );
    }

    #[test]
    fn comments_nest_and_continue_over_lines() {
        let (t, s) = kinds("let x = 1 (* a (* b *) c", 0);
        assert_eq!(s, 1, "one level is still open");
        assert_eq!(t.last().unwrap(), &("(* a (* b *) c".to_string(), Comment));
        let (t, s) = kinds("still comment *) let y = 2", s);
        assert_eq!(
            (s, t[0].clone()),
            (0, ("still comment *)".to_string(), Comment))
        );
        assert!(t.contains(&("let".to_string(), Keyword)));
        let (t, _) = kinds("(** The doc. *) let f x = x", 0);
        assert_eq!(t[0], ("(** The doc. *)".to_string(), DocComment));
        let (t, s) = kinds("(**)  let z = 1", 0);
        assert_eq!(s, 0);
        assert!(t.iter().any(|(w, k)| w == "let" && *k == Keyword));
    }

    #[test]
    fn strings_continue_over_lines_and_have_escapes() {
        let (t, s) = kinds("let s = \"abc", 0);
        assert!(s & IN_STRING != 0);
        assert_eq!(t.last().unwrap(), &("\"abc".to_string(), String));
        let (t, s) = kinds("def\" ^ x", s);
        assert_eq!(s, 0);
        assert_eq!(t[0], ("def\"".to_string(), String));
        let (t, _) = kinds("print_string \"a\\n\" ; x", 0);
        assert!(t.iter().any(|(w, k)| w == "x" && *k == Text));
    }
}
