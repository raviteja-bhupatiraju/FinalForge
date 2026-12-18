//! Craw's lexical highlighting: a line scanner (no tree-sitter grammar for
//! Craw exists), with the keyword table of Craw's lexer (`src/lexer.rs`,
//! `craw.yaml`).  It gives the colors at once, as you type; `craw lsp`'s
//! semantic tokens refine them (parameters, properties, events, builtins)
//! once the server has analyzed the file.
//!
//! * [`CrawHighlighter`] for `.craw`: keywords, the contextual ones of
//!   components (`component`, `published property`, `event`), strings
//!   (`"..."`, `'...'`, `` `...` ``, `f"..."` with its `{expr}` parts,
//!   triple-quoted ones across lines: state 1 and 2), numbers (`0xFF`,
//!   `1_000`, `1.5e3`), `@decorators`, `rust:` blocks' marker, the pipe,
//!   composition and broadcast operators, and `#` comments.
//! * [`CrawFormHighlighter`] for `.crawform`: `object Name: Class`,
//!   `property = value`, `on Event = handler`.

use ccl::extra::codeedit::{Highlighter, Token, TokenKind};

/// Keywords that steer control flow.
const CONTROL: &[&str] = &[
    "if", "else", "then", "match", "case", "for", "while", "break", "continue", "return", "yield",
    "where", "from", "import", "use",
];
/// The other keywords of Craw's lexer.
const KEYWORDS: &[&str] = &[
    "def",
    "gen",
    "data",
    "class",
    "struct",
    "trait",
    "impl",
    "template",
    "macro",
    "operator",
    "lambda",
    "as",
    "global",
    "nonlocal",
    "extends",
    "with",
    "copyclosure",
    "addpattern",
    "select",
    "orderby",
    "ascending",
    "descending",
    "to",
    "until",
    "and",
    "or",
    "not",
    "notin",
    "is",
    "in",
];
const CONSTANTS: &[&str] = &["True", "False", "None"];
const TYPES: &[&str] = &[
    "Int", "Float", "String", "Bool", "List", "Dict", "Set", "Tuple", "Dynamic",
];
/// What can follow `def`/`gen`-like keywords as the name they declare.
const TYPE_DECLARERS: &[&str] = &[
    "class",
    "data",
    "struct",
    "trait",
    "extends",
    "component",
    "impl",
];

/// Whether `word` is one of Craw's reserved words (the lexer's table).
pub fn is_keyword(word: &str) -> bool {
    CONTROL.contains(&word) || KEYWORDS.contains(&word)
}

/// The words of the editor's completion/keyword list: every keyword and
/// contextual one.
pub fn keywords() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = CONTROL.iter().chain(KEYWORDS).copied().collect();
    v.extend(["component", "published", "property", "event"]);
    v
}

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        out.push(Token { start, end, kind });
    }
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Scans the rest of a quoted string from `i` (just after the opening
/// quote of `quote`, or `quote` tripled when `triple`); returns the index
/// after the closing quote, or `None` when the line ends inside it.
/// Escapes are emitted as their own tokens, f-string `{expr}` parts too.
fn string_body(
    chars: &[char],
    mut i: usize,
    quote: char,
    triple: bool,
    fstring: bool,
    out: &mut Vec<Token>,
) -> Option<usize> {
    let mut run = i;
    loop {
        let Some(&c) = chars.get(i) else {
            push(out, run, i, TokenKind::String);
            return None;
        };
        if c == '\\' && quote != '`' {
            push(out, run, i, TokenKind::String);
            let end = (i + 2).min(chars.len());
            push(out, i, end, TokenKind::Escape);
            i = end;
            run = i;
            continue;
        }
        if fstring && c == '{' {
            if chars.get(i + 1) == Some(&'{') {
                i += 2;
                continue;
            }
            push(out, run, i, TokenKind::String);
            let close = chars[i..]
                .iter()
                .position(|c| *c == '}')
                .map_or(chars.len(), |p| i + p + 1);
            push(out, i, close, TokenKind::Escape);
            i = close;
            run = i;
            continue;
        }
        if c == quote
            && (!triple || (chars.get(i + 1) == Some(&quote) && chars.get(i + 2) == Some(&quote)))
        {
            let end = i + if triple { 3 } else { 1 };
            push(out, run, end, TokenKind::String);
            return Some(end);
        }
        i += 1;
    }
}

/// A number starting at `i`; the index after it.
fn number_end(chars: &[char], i: usize) -> usize {
    let mut j = i;
    if chars[j] == '0'
        && matches!(chars.get(j + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B'))
        && chars.get(j + 2).is_some_and(|c| c.is_ascii_hexdigit())
    {
        j += 2;
        while j < chars.len() && (chars[j].is_ascii_hexdigit() || chars[j] == '_') {
            j += 1;
        }
        return j;
    }
    while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '_') {
        j += 1;
    }
    if chars.get(j) == Some(&'.') && chars.get(j + 1).is_some_and(char::is_ascii_digit) {
        j += 1;
        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '_') {
            j += 1;
        }
    }
    if matches!(chars.get(j), Some('e' | 'E')) {
        let sign = usize::from(matches!(chars.get(j + 1), Some('+' | '-')));
        if chars.get(j + 1 + sign).is_some_and(char::is_ascii_digit) {
            j += 1 + sign;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
        }
    }
    j
}

const OPERATOR_CHARS: &str = "+-*/%=<>~&|^?$∘∩∪≠≤≥∈∉÷×√∑∏±λ";

/// `.craw` files.
#[derive(Clone, Copy, Debug, Default)]
pub struct CrawHighlighter;

/// Highlighter states: 1 and 2 are triple-quoted strings; `RUST_BLOCK + indent` is inside a `rust:` block
/// whose statement is indented by `indent`; `RUST_ITEM + depth` is inside a top-level Rust item (`fn`,
/// `use`...) with `depth` open braces.
const RUST_BLOCK: u32 = 16;
const RUST_ITEM: u32 = 1000;

const RUST_CONTROL: &[&str] = &[
    "if", "else", "match", "for", "while", "loop", "break", "continue", "return", "in",
];
const RUST_KEYWORDS: &[&str] = &[
    "let", "mut", "fn", "pub", "use", "mod", "struct", "enum", "impl", "trait", "type", "const",
    "static", "as", "move", "ref", "where", "unsafe", "async", "await", "dyn", "extern", "crate",
    "super",
];
const RUST_BUILTIN: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64", "bool", "char", "str",
];

/// Highlights `chars[from..to]` as Rust: the colors at once, as you type; `craw lsp`'s semantic tokens (from
/// rust-analyzer) refine them once the shadow crate is analyzed.  Returns the change in open braces.
fn rust_span(chars: &[char], from: usize, to: usize, out: &mut Vec<Token>) -> i32 {
    let mut depth = 0i32;
    let mut i = from;
    let mut prev_word = String::new();
    while i < to {
        let c = chars[i];
        let start = i;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            push(
                out,
                i,
                to,
                if chars.get(i + 2) == Some(&'/') {
                    TokenKind::DocComment
                } else {
                    TokenKind::Comment
                },
            );
            break;
        }
        if c == '"' {
            let before = out.len();
            let end = string_body(chars, i + 1, '"', false, false, out);
            extend_to(out, before, start);
            i = end.unwrap_or(to).min(to);
            prev_word.clear();
            continue;
        }
        if c == '\'' {
            // A lifetime (`'a`) or a character (`'x'`, `'\n'`).
            if chars.get(i + 1).is_some_and(|d| ident_start(*d)) && chars.get(i + 2) != Some(&'\'')
            {
                i += 2;
                while i < to && ident_char(chars[i]) {
                    i += 1;
                }
                push(out, start, i, TokenKind::Lifetime);
            } else {
                i += 1;
                while i < to && chars[i] != '\'' {
                    i += if chars[i] == '\\' { 2 } else { 1 };
                }
                i = (i + 1).min(to);
                push(out, start, i, TokenKind::String);
            }
            continue;
        }
        if c.is_ascii_digit() {
            i = number_end(chars, i);
            // A type suffix (`42i64`, `2.5f64`).
            while i < to && ident_char(chars[i]) {
                i += 1;
            }
            push(out, start, i, TokenKind::Number);
            continue;
        }
        if c == '#' && matches!(chars.get(i + 1), Some('[' | '!')) {
            let close = (i..to).find(|k| chars[*k] == ']').map_or(to, |k| k + 1);
            push(out, start, close, TokenKind::Attribute);
            i = close;
            continue;
        }
        if ident_start(c) {
            while i < to && ident_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let after_dot = start > 0 && chars[start - 1] == '.';
            let next = chars.get(i).copied();
            let kind = if next == Some('!') && chars.get(i + 1) != Some(&'=') {
                i += 1;
                TokenKind::Macro
            } else if after_dot {
                if next == Some('(') {
                    TokenKind::Method
                } else {
                    TokenKind::Field
                }
            } else if RUST_CONTROL.contains(&word.as_str()) {
                TokenKind::ControlKeyword
            } else if RUST_KEYWORDS.contains(&word.as_str()) {
                TokenKind::Keyword
            } else if RUST_BUILTIN.contains(&word.as_str()) {
                TokenKind::BuiltinType
            } else if word == "self" || word == "Self" {
                TokenKind::SelfKeyword
            } else if word == "true"
                || word == "false"
                || word == "None"
                || word == "Some"
                || word == "Ok"
                || word == "Err"
            {
                TokenKind::Constant
            } else if matches!(prev_word.as_str(), "fn") {
                TokenKind::Function
            } else if matches!(
                prev_word.as_str(),
                "struct" | "enum" | "trait" | "type" | "impl"
            ) || word.chars().next().is_some_and(char::is_uppercase)
            {
                TokenKind::Type
            } else if next == Some('(') {
                TokenKind::Function
            } else {
                TokenKind::Text
            };
            if kind != TokenKind::Text {
                push(out, start, i, kind);
            }
            prev_word = word;
            continue;
        }
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        i += 1;
        prev_word.clear();
    }
    depth
}

/// Whether a line starts a top-level Rust item (`fn`, `use`, `extern` or `let` at column 0).
pub(super) fn is_rust_item_line(chars: &[char]) -> bool {
    let line: String = chars.iter().take(8).collect();
    ["fn ", "use ", "extern ", "let "]
        .iter()
        .any(|k| line.starts_with(k))
}

/// The index of the `)` closing the `(` at `open` (`None`: the line ends first).
fn close_paren(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            '"' => {
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += if chars[i] == '\\' { 2 } else { 1 };
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

impl Highlighter for CrawHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        // Inside a top-level Rust item: the line is Rust until its braces close.
        if state >= RUST_ITEM {
            let depth =
                state as i32 - RUST_ITEM as i32 + rust_span(&chars, 0, chars.len(), &mut out);
            return (
                out,
                if depth > 0 {
                    RUST_ITEM + depth as u32
                } else {
                    0
                },
            );
        }
        // Inside a `rust:` block: the indented lines are Rust.
        if state >= RUST_BLOCK {
            let base = (state - RUST_BLOCK) as usize;
            if chars.iter().all(|c| c.is_whitespace()) {
                return (out, state);
            }
            if chars
                .iter()
                .take_while(|c| **c == ' ' || **c == '\t')
                .count()
                > base
            {
                rust_span(&chars, 0, chars.len(), &mut out);
                return (out, state);
            }
        }
        if state != 1 && state != 2 && is_rust_item_line(&chars) {
            let depth = rust_span(&chars, 0, chars.len(), &mut out);
            return (
                out,
                if depth > 0 {
                    RUST_ITEM + depth as u32
                } else {
                    0
                },
            );
        }
        // Inside a triple-quoted string from an earlier line.
        if state == 1 || state == 2 {
            let quote = if state == 1 { '"' } else { '\'' };
            match string_body(&chars, 0, quote, true, false, &mut out) {
                Some(end) => i = end,
                None => return (out, state),
            }
        }
        // The first word of the statement decides the contextual keywords.
        let first_word_at = chars.iter().position(|c| !c.is_whitespace());
        let mut prev_word = String::new();
        let mut same_line_rust = false;
        while i < chars.len() {
            let c = chars[i];
            let start = i;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '#' {
                push(&mut out, i, chars.len(), TokenKind::Comment);
                break;
            }
            // Strings: f"...", "...", '...', `...`, and the triple forms.
            let f =
                c == 'f' && chars.get(i + 1) == Some(&'"') && (i == 0 || !ident_char(chars[i - 1]));
            if f || c == '"' || c == '\'' || c == '`' {
                let q_at = if f { i + 1 } else { i };
                let quote = chars[q_at];
                let triple = quote != '`'
                    && chars.get(q_at + 1) == Some(&quote)
                    && chars.get(q_at + 2) == Some(&quote);
                if f {
                    push(&mut out, i, i + 1, TokenKind::Keyword);
                }
                let body = q_at + if triple { 3 } else { 1 };
                // The opening quote belongs to the string.
                let before = out.len();
                match string_body(&chars, body, quote, triple, f, &mut out) {
                    Some(end) => {
                        // Merge the quote with the first run of the string.
                        extend_to(&mut out, before, q_at);
                        i = end;
                    }
                    None => {
                        extend_to(&mut out, before, q_at);
                        if triple {
                            return (out, if quote == '"' { 1 } else { 2 });
                        }
                        i = chars.len();
                    }
                }
                prev_word.clear();
                continue;
            }
            if c.is_ascii_digit() {
                i = number_end(&chars, i);
                push(&mut out, start, i, TokenKind::Number);
                prev_word.clear();
                continue;
            }
            if c == '@' && chars.get(i + 1).is_some_and(|c| ident_start(*c)) {
                i += 1;
                while i < chars.len() && ident_char(chars[i]) {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Attribute);
                continue;
            }
            // Rust passthrough escapes: ®(...), ⚙(...), 🦀(...).
            if matches!(c, '®' | '⚙' | '🦀') {
                i += 1;
                push(&mut out, start, i, TokenKind::Macro);
                // The parenthesized text is Rust.
                if chars.get(i) == Some(&'(') {
                    let close = close_paren(&chars, i).unwrap_or(chars.len());
                    push(&mut out, i, i + 1, TokenKind::Punctuation);
                    rust_span(&chars, i + 1, close, &mut out);
                    if close < chars.len() {
                        push(&mut out, close, close + 1, TokenKind::Punctuation);
                    }
                    i = (close + 1).min(chars.len());
                } else if c == '🦀' {
                    // The line form: the rest of the line is a Rust statement.
                    rust_span(&chars, i, chars.len(), &mut out);
                    i = chars.len();
                }
                prev_word.clear();
                continue;
            }
            if ident_start(c) {
                while i < chars.len() && ident_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let at_statement_start = Some(start) == first_word_at;
                let next_word = || -> String {
                    let mut j = i;
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    let k = (j..chars.len())
                        .find(|k| !ident_char(chars[*k]))
                        .unwrap_or(chars.len());
                    chars[j..k].iter().collect()
                };
                let after_dot = start > 0 && chars[start - 1] == '.';
                let kind = if after_dot {
                    TokenKind::Field
                } else if word == "rust" && chars.get(i) == Some(&':') {
                    // Code on the `rust:` line itself is Rust too.
                    if chars[i + 1..].iter().any(|c| !c.is_whitespace()) {
                        push(&mut out, start, i, TokenKind::Macro);
                        push(&mut out, i, i + 1, TokenKind::Punctuation);
                        rust_span(&chars, i + 1, chars.len(), &mut out);
                        i = chars.len();
                        same_line_rust = true;
                        continue;
                    }
                    TokenKind::Macro
                } else if CONTEXTUAL.contains(&word.as_str())
                    && is_contextual(&word, at_statement_start, &prev_word, &next_word())
                {
                    // (The next word is collected only for these few: this runs per identifier per keystroke.)
                    TokenKind::Keyword
                } else if CONTROL.contains(&word.as_str()) {
                    TokenKind::ControlKeyword
                } else if KEYWORDS.contains(&word.as_str()) {
                    TokenKind::Keyword
                } else if CONSTANTS.contains(&word.as_str()) {
                    TokenKind::Constant
                } else if TYPES.contains(&word.as_str()) {
                    TokenKind::BuiltinType
                } else if word == "self" {
                    TokenKind::SelfKeyword
                } else if matches!(prev_word.as_str(), "def" | "gen") {
                    TokenKind::Function
                } else if TYPE_DECLARERS.contains(&prev_word.as_str()) {
                    TokenKind::Struct
                } else if prev_word == "event"
                    && at_statement_start_word(&chars, first_word_at, "event")
                {
                    TokenKind::Method
                } else {
                    TokenKind::Text
                };
                if kind != TokenKind::Text {
                    push(&mut out, start, i, kind);
                }
                prev_word = word;
                continue;
            }
            if c == '.' && chars.get(i + 1).is_some_and(|d| "+-*/%=!<>".contains(*d)) {
                // Broadcast operators: .+ .- .* ./ .% .== .!= .< .<= .> .>=
                i += 2;
                while i < chars.len() && "=".contains(chars[i]) {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Operator);
                prev_word.clear();
                continue;
            }
            if OPERATOR_CHARS.contains(c) {
                i += 1;
                while i < chars.len() && OPERATOR_CHARS.contains(chars[i]) {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Operator);
                prev_word.clear();
                continue;
            }
            if "()[]{}:,;.".contains(c) {
                i += 1;
                push(&mut out, start, i, TokenKind::Punctuation);
                if c != '.' && c != ':' {
                    prev_word.clear();
                }
                continue;
            }
            i += 1;
        }
        // A line that ends with `rust:` (or `x = rust:`) opens a block of Rust lines.
        let trimmed = line.trim_end();
        let opens_rust = trimmed.ends_with("rust:")
            && !trimmed.contains('#')
            && trimmed
                .trim_end_matches("rust:")
                .trim_end()
                .chars()
                .last()
                .is_none_or(|c| c == '=' || c == '(' || c == ',');
        if opens_rust || same_line_rust {
            let indent = chars
                .iter()
                .take_while(|c| **c == ' ' || **c == '\t')
                .count();
            return (out, RUST_BLOCK + indent as u32);
        }
        (out, 0)
    }
}

/// For every byte of `text`: whether it is Craw code (not a comment, not a string but for
/// the `{...}` of an f-string, not Rust).
pub(super) fn code_mask(text: &str) -> Vec<bool> {
    let mut mask = vec![false; text.len()];
    let (mut state, mut at) = (0, 0);
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        let chars: Vec<char> = line.chars().collect();
        let indent = chars
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count();
        let in_string = state == 1 || state == 2;
        let rust = state >= RUST_ITEM
            || state >= RUST_BLOCK
                && (indent == chars.len() || indent > (state - RUST_BLOCK) as usize)
            || !in_string && is_rust_item_line(&chars);
        if !rust {
            let code = code_chars(&chars, state);
            for ((i, c), code) in line.char_indices().zip(code) {
                mask[at + i..at + i + c.len_utf8()].fill(code);
            }
        }
        state = CrawHighlighter.highlight_line(line, state).1;
        at += raw.len();
    }
    mask
}

/// [`code_mask`] of one line of Craw that starts in `state`, by character.
fn code_chars(chars: &[char], state: u32) -> Vec<bool> {
    let line: String = chars.iter().collect();
    let mut code = vec![true; chars.len()];
    for t in CrawHighlighter.highlight_line(&line, state).0 {
        match t.kind {
            TokenKind::String | TokenKind::Comment | TokenKind::DocComment => {
                code[t.start..t.end].fill(false);
            }
            TokenKind::Escape if chars[t.start] == '{' => {
                let hole = &chars[t.start + 1..t.end];
                code[t.start + 1..t.end].copy_from_slice(&code_chars(hole, 0));
            }
            TokenKind::Escape => code[t.start..t.end].fill(false),
            // `®(...)`, `🦀 ...` and `rust: ...` hold Rust.
            TokenKind::Macro if !ident_start(chars[t.start]) => {
                let end = close_paren(chars, t.end)
                    .filter(|_| chars.get(t.end) == Some(&'('))
                    .unwrap_or(chars.len());
                code[t.start..end].fill(false);
            }
            TokenKind::Macro if line_is_rust_from(chars, t.start, t.end) => {
                code[t.end..].fill(false);
            }
            _ => {}
        }
    }
    code
}

fn line_is_rust_from(chars: &[char], start: usize, end: usize) -> bool {
    chars[start..end].iter().eq(['r', 'u', 's', 't'].iter()) && chars.get(end) == Some(&':')
}

/// Makes the opening quote at `q_at` part of the string: the first token
/// pushed since `before` starts after it (a string run), or the string
/// starts with an escape, which leaves the quote without a token.
fn extend_to(out: &mut Vec<Token>, before: usize, q_at: usize) {
    match out.get_mut(before) {
        Some(t) if t.start > q_at && t.kind == TokenKind::String => t.start = q_at,
        Some(t) if t.start > q_at => {
            let end = t.start;
            out.insert(
                before,
                Token {
                    start: q_at,
                    end,
                    kind: TokenKind::String,
                },
            );
        }
        _ => {}
    }
}

fn at_statement_start_word(chars: &[char], first: Option<usize>, word: &str) -> bool {
    first.is_some_and(|f| {
        chars[f..]
            .iter()
            .take(word.chars().count())
            .collect::<String>()
            == word
    })
}

/// The words [`is_contextual`] can make keywords.
const CONTEXTUAL: &[&str] = &["component", "published", "property", "event", "get", "set"];

/// The contextual keywords of components (the lexer has none: the parser
/// reads them where a declaration can start).
fn is_contextual(word: &str, at_statement_start: bool, prev: &str, next: &str) -> bool {
    match word {
        "component" => at_statement_start && (next.chars().next().is_some_and(ident_start)),
        "published" => at_statement_start && next == "property",
        "property" => {
            (at_statement_start || prev == "published")
                && next.chars().next().is_some_and(ident_start)
        }
        "event" => at_statement_start && next.chars().next().is_some_and(ident_start),
        "get" | "set" => at_statement_start && prev.is_empty() && next.is_empty(),
        _ => false,
    }
}

/// `.crawform` files: `object Name: Class`, `name = value`, `on Event =
/// handler`, `# comments`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CrawFormHighlighter;

impl Highlighter for CrawFormHighlighter {
    fn highlight_line(&self, line: &str, _state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        let mut first = true;
        let mut role = Role::Name;
        while i < chars.len() {
            let c = chars[i];
            let start = i;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '#' {
                push(&mut out, i, chars.len(), TokenKind::Comment);
                break;
            }
            if c == '"' || c == '\'' {
                let before = out.len();
                let end = string_body(&chars, i + 1, c, false, false, &mut out);
                extend_to(&mut out, before, start);
                i = end.unwrap_or(chars.len());
                continue;
            }
            if c.is_ascii_digit()
                || (c == '-' && chars.get(i + 1).is_some_and(char::is_ascii_digit))
            {
                i = number_end(&chars, i + usize::from(c == '-'));
                push(&mut out, start, i, TokenKind::Number);
                continue;
            }
            if ident_start(c) {
                while i < chars.len() && ident_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let kind = if first && word == "object" {
                    role = Role::ObjectName;
                    TokenKind::Keyword
                } else if first && word == "on" {
                    role = Role::EventName;
                    TokenKind::Keyword
                } else if CONSTANTS.contains(&word.as_str()) {
                    TokenKind::Constant
                } else {
                    match role {
                        Role::ObjectName => {
                            role = Role::Class;
                            TokenKind::Variable
                        }
                        Role::Class => TokenKind::Type,
                        Role::EventName => {
                            role = Role::Value;
                            TokenKind::Method
                        }
                        Role::Name if first => {
                            role = Role::Value;
                            TokenKind::Property
                        }
                        // A reference to another component, or a handler.
                        _ => TokenKind::Value,
                    }
                };
                first = false;
                push(&mut out, start, i, kind);
                continue;
            }
            first = false;
            i += 1;
            let kind = if c == '=' {
                TokenKind::Operator
            } else {
                TokenKind::Punctuation
            };
            if c == ':' && role == Role::ObjectName {
                role = Role::Class;
            }
            push(&mut out, start, i, kind);
        }
        (out, 0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Name,
    ObjectName,
    Class,
    EventName,
    Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(h: &dyn Highlighter, line: &str, state: u32) -> (Vec<(String, TokenKind)>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let (tokens, state) = h.highlight_line(line, state);
        (
            tokens
                .iter()
                .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
                .collect(),
            state,
        )
    }

    fn has(tokens: &[(String, TokenKind)], text: &str, kind: TokenKind) -> bool {
        tokens.iter().any(|(t, k)| t == text && *k == kind)
    }

    #[test]
    fn the_keyword_table_is_the_lexers() {
        crate::register();
        // Words the lexer does not reserve are not keywords.
        for w in ["try", "async", "pass", "let", "fn", "true", "none"] {
            assert!(!is_keyword(w), "{w}");
        }
        for w in [
            "def",
            "gen",
            "data",
            "match",
            "case",
            "copyclosure",
            "addpattern",
            "orderby",
            "notin",
            "lambda",
        ] {
            assert!(is_keyword(w), "{w}");
        }
    }

    #[test]
    fn code_is_coloured_by_its_words() {
        crate::register();
        let (t, state) = kinds(&CrawHighlighter, "def add(a, b = 0x1F):  # sum", 0);
        assert_eq!(state, 0);
        assert!(
            has(&t, "def", TokenKind::Keyword) && has(&t, "add", TokenKind::Function),
            "{t:?}"
        );
        assert!(
            has(&t, "0x1F", TokenKind::Number) && has(&t, "# sum", TokenKind::Comment),
            "{t:?}"
        );
        let (t, _) = kinds(
            &CrawHighlighter,
            "    return [1, 2] |*> add |> print if True else None",
            0,
        );
        assert!(
            has(&t, "return", TokenKind::ControlKeyword)
                && has(&t, "|*>", TokenKind::Operator)
                && has(&t, "True", TokenKind::Constant),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawHighlighter, "data Point(x, y=0)", 0);
        assert!(
            has(&t, "data", TokenKind::Keyword) && has(&t, "Point", TokenKind::Struct),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawHighlighter, "x: Int = 1.5e3 + 1_000", 0);
        assert!(
            has(&t, "Int", TokenKind::BuiltinType)
                && has(&t, "1.5e3", TokenKind::Number)
                && has(&t, "1_000", TokenKind::Number),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawHighlighter, "@memo", 0);
        assert!(has(&t, "@memo", TokenKind::Attribute));
        let (t, _) = kinds(&CrawHighlighter, "rust:", 0);
        assert!(has(&t, "rust", TokenKind::Macro));
    }

    #[test]
    fn components_have_contextual_keywords() {
        crate::register();
        let (t, _) = kinds(&CrawHighlighter, "component Button extends Control:", 0);
        assert!(
            has(&t, "component", TokenKind::Keyword)
                && has(&t, "Button", TokenKind::Struct)
                && has(&t, "extends", TokenKind::Keyword)
                && has(&t, "Control", TokenKind::Struct),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawHighlighter, "    published property caption = \"\"", 0);
        assert!(
            has(&t, "published", TokenKind::Keyword) && has(&t, "property", TokenKind::Keyword),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawHighlighter, "    event Click(sender)", 0);
        assert!(
            has(&t, "event", TokenKind::Keyword) && has(&t, "Click", TokenKind::Method),
            "{t:?}"
        );
        // They are plain names elsewhere.
        let (t, _) = kinds(&CrawHighlighter, "print(event, property)", 0);
        assert!(!t.iter().any(|(_, k)| *k == TokenKind::Keyword), "{t:?}");
        let (t, _) = kinds(&CrawHighlighter, "self.event = 1", 0);
        assert!(
            has(&t, "self", TokenKind::SelfKeyword) && has(&t, "event", TokenKind::Field),
            "{t:?}"
        );
    }

    #[test]
    fn strings_have_escapes_interpolation_and_span_lines() {
        crate::register();
        let (t, state) = kinds(&CrawHighlighter, "s = f\"a {x + 1} b\\n\" + 'c'", 0);
        assert_eq!(state, 0);
        assert!(
            has(&t, "{x + 1}", TokenKind::Escape) && has(&t, "\\n", TokenKind::Escape),
            "{t:?}"
        );
        assert!(has(&t, "'c'", TokenKind::String), "{t:?}");
        // A hash inside a string is no comment.
        let (t, _) = kinds(&CrawHighlighter, "\"a # b\"", 0);
        assert!(!t.iter().any(|(_, k)| *k == TokenKind::Comment), "{t:?}");
        // A triple-quoted string goes on to the next lines and ends there.
        let (_, s1) = kinds(&CrawHighlighter, "doc = \"\"\"first", 0);
        assert_eq!(s1, 1);
        let (t, s2) = kinds(&CrawHighlighter, "middle def if", s1);
        assert_eq!(
            (s2, t.iter().all(|(_, k)| *k == TokenKind::String)),
            (1, true),
            "{t:?}"
        );
        let (t, s3) = kinds(&CrawHighlighter, "end\"\"\" + 1", s2);
        assert_eq!(s3, 0);
        assert!(
            has(&t, "end\"\"\"", TokenKind::String) && has(&t, "1", TokenKind::Number),
            "{t:?}"
        );
    }

    #[test]
    fn forms_are_read_by_their_lines() {
        crate::register();
        let (t, _) = kinds(&CrawFormHighlighter, "object MainForm: Form", 0);
        assert!(
            has(&t, "object", TokenKind::Keyword)
                && has(&t, "MainForm", TokenKind::Variable)
                && has(&t, "Form", TokenKind::Type),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawFormHighlighter, "    caption = \"OK\"  # text", 0);
        assert!(
            has(&t, "caption", TokenKind::Property)
                && has(&t, "\"OK\"", TokenKind::String)
                && has(&t, "# text", TokenKind::Comment),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawFormHighlighter, "    on Click = ok_click", 0);
        assert!(
            has(&t, "on", TokenKind::Keyword)
                && has(&t, "Click", TokenKind::Method)
                && has(&t, "ok_click", TokenKind::Value),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawFormHighlighter, "    target = MainForm", 0);
        assert!(
            has(&t, "target", TokenKind::Property) && has(&t, "MainForm", TokenKind::Value),
            "{t:?}"
        );
        let (t, _) = kinds(&CrawFormHighlighter, "    width = -3.5", 0);
        assert!(has(&t, "-3.5", TokenKind::Number), "{t:?}");
    }

    #[test]
    fn rust_blocks_expressions_and_items_are_highlighted_as_rust() {
        let (t, state) = kinds(&CrawHighlighter, "cores = rust:", 0);
        assert!(has(&t, "rust", TokenKind::Macro), "{t:?}");
        assert_eq!(state, RUST_BLOCK);
        let (t, next) = kinds(
            &CrawHighlighter,
            "    let t = std::thread::available_parallelism().unwrap().get(); // cores",
            state,
        );
        assert!(
            has(&t, "let", TokenKind::Keyword)
                && has(&t, "available_parallelism", TokenKind::Function)
                && has(&t, "unwrap", TokenKind::Method),
            "{t:?}"
        );
        assert!(has(&t, "// cores", TokenKind::Comment), "{t:?}");
        assert_eq!(next, state);
        // A blank line stays inside; the dedented line is Craw again.
        assert_eq!(kinds(&CrawHighlighter, "", state).1, state);
        let (t, after) = kinds(&CrawHighlighter, "print(cores)", state);
        assert_eq!(after, 0);
        assert!(!has(&t, "print", TokenKind::Function), "{t:?}");
        let (t, _) = kinds(
            &CrawHighlighter,
            "val = ®(helpers::checksum(\"a\") + 1i64)",
            0,
        );
        assert!(
            has(&t, "checksum", TokenKind::Function)
                && has(&t, "1i64", TokenKind::Number)
                && has(&t, "\"a\"", TokenKind::String),
            "{t:?}"
        );
        // Same-line code, and a top-level `fn` with a body.
        let (t, state) = kinds(&CrawHighlighter, "rust: println!(\"hi\");", 0);
        assert!(
            has(&t, "println!", TokenKind::Macro) && state >= RUST_BLOCK,
            "{t:?}"
        );
        let (t, state) = kinds(&CrawHighlighter, "fn twice(x: i64) -> i64 {", 0);
        assert!(
            has(&t, "fn", TokenKind::Keyword)
                && has(&t, "twice", TokenKind::Function)
                && has(&t, "i64", TokenKind::BuiltinType),
            "{t:?}"
        );
        assert_eq!(state, RUST_ITEM + 1);
        assert_eq!(kinds(&CrawHighlighter, "    x * 2", state).1, state);
        assert_eq!(kinds(&CrawHighlighter, "}", state).1, 0);
    }
}
