//! Syntax colors of OCaml's build files: line scanners (no tree-sitter grammar), cheap per line and incremental through
//! the line-end `state`.
//!
//! * [`DuneHighlighter`] for `dune`, `dune-project`, `dune-workspace(.*)` and `dune.inc`: S-expressions.  Parentheses,
//!   stanza names (`(library`, `(executable`, `(rule`) as keywords, other field names (`(name`, `(libraries`) as
//!   properties, actions (`run`, `with-stdout-to`) as control keywords, `%{var}` / `${var}` variables, `:standard` and
//!   `:include` markers, `\` set difference, strings (multi-line, escapes, `{|raw|}`), numbers, `;` line comments,
//!   `#| ... |#` nested block comments and `#;` datum comments (state carries all of these across lines).
//! * [`OpamHighlighter`] for `*.opam`, `opam`, `*.opam.locked`: `field: value`, `section { ... }`, `[ lists ]`,
//!   `{ filters }`, strings (`"""` across lines, `%{var}%`), `#` and `(* *)` comments.

use ccl::extra::codeedit::{Highlighter, Token, TokenKind};

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        out.push(Token { start, end, kind });
    }
}

/// The highlighter for the build file `path` (`None`: not one of OCaml's build files).
pub fn highlighter_for(path: &std::path::Path) -> Option<Box<dyn Highlighter>> {
    match super::ocaml::dune_file_kind(path)? {
        "opam" => Some(Box::new(OpamHighlighter)),
        _ => Some(Box::new(DuneHighlighter)),
    }
}

// ---- dune --------------------------------------------------------------------------------------

/// Stanzas and top-level `dune-project` / `dune-workspace` forms.
const STANZAS: &[&str] = &[
    "library",
    "executable",
    "executables",
    "test",
    "tests",
    "rule",
    "alias",
    "install",
    "env",
    "include_subdirs",
    "data_only_dirs",
    "dirs",
    "vendored_dirs",
    "subdir",
    "copy_files",
    "copy_files#",
    "documentation",
    "menhir",
    "ocamllex",
    "ocamlyacc",
    "mdx",
    "coq.theory",
    "foreign_library",
    "toplevel",
    "deprecated_library_name",
    "plugin",
    "generate_sites_module",
    "cram",
    "include",
    "lang",
    "using",
    "package",
    "generate_opam_files",
    "context",
    "profile",
    "env-vars",
    "pps",
    "library_flags",
    "inline_tests",
    "build",
    "formatting",
    "dialect",
    "opam_file_location",
    "implicit_transitive_deps",
    "wrapped_executables",
    "executables_implicit_empty_intf",
    "accept_alternative_dune_file_name",
    "expand_aliases_in_sandbox",
    "subst",
    "version",
    "name",
    "allow_empty",
];
/// Words that only appear as the head of an action or of a filter (`and`, `or`, `run`, ...).
const ACTIONS: &[&str] = &[
    "run",
    "with-stdout-to",
    "with-stderr-to",
    "with-outputs-to",
    "with-stdin-from",
    "progn",
    "echo",
    "cat",
    "copy",
    "copy#",
    "system",
    "bash",
    "diff",
    "diff?",
    "cmp",
    "write-file",
    "setenv",
    "ignore-stdout",
    "ignore-stderr",
    "ignore-outputs",
    "chdir",
    "pipe-stdout",
    "pipe-stderr",
    "pipe-outputs",
    "withenv",
    "no-infer",
    "when",
    "if",
    "unless",
    "select",
    "mkdir",
    "concurrent",
    "rm",
    "remove-tree",
    "and",
    "or",
    "not",
    "dynamic-run",
    "pipe",
    "cram",
];
/// The fields that are keywords of the language rather than stanza data: the heads `name` and `version` stay properties.
fn is_stanza(word: &str) -> bool {
    !matches!(
        word,
        "name" | "version" | "build" | "profile" | "cram" | "include" | "package" | "pps"
    ) && STANZAS.contains(&word)
}

const BLOCK_MASK: u32 = 0xFF;
const IN_STRING: u32 = 1 << 8;
const IN_RAW: u32 = 1 << 9;
const DC_SHIFT: u32 = 10;
const DC_MASK: u32 = 0xFF;
const PENDING: u32 = 1 << 18;
/// A hash of the open raw string's tag (0: `{|`), as the state cannot hold the tag itself.
const TAG_SHIFT: u32 = 19;
const TAG_MASK: u32 = 0x1FFF;

/// The state's hash of a raw string tag: 0 only for the empty tag.
fn tag_hash(tag: &[char]) -> u32 {
    if tag.is_empty() {
        return 0;
    }
    let h = tag.iter().fold(0x811C_9DC5u32, |h, c| {
        (h ^ *c as u32).wrapping_mul(0x0100_0193)
    });
    ((h ^ (h >> 13) ^ (h >> 26)) & TAG_MASK).max(1)
}

fn is_tag_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// How a raw string's closing `|tag}` is recognized: by the tag on the line that opened it, by its hash on later lines.
#[derive(Clone, Copy)]
enum RawTag<'a> {
    Exact(&'a [char]),
    Hash(u32),
}

/// Scans a block comment from `i` (inside it, `depth` > 0 open); the index after its end, or the line's.
fn block_end(chars: &[char], mut i: usize, depth: &mut u32) -> usize {
    while i < chars.len() {
        if chars[i] == '#' && chars.get(i + 1) == Some(&'|') {
            *depth = (*depth + 1).min(BLOCK_MASK);
            i += 2;
        } else if chars[i] == '|' && chars.get(i + 1) == Some(&'#') {
            *depth -= 1;
            i += 2;
            if *depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    chars.len()
}

/// The `%{...}` / `${...}` variable at `i`: the index after its `}` (`None`: not one, or never closed).
fn variable_end(chars: &[char], i: usize) -> Option<usize> {
    if matches!(chars.get(i), Some('%' | '$')) && chars.get(i + 1) == Some(&'{') {
        let close = chars[i + 2..].iter().position(|c| *c == '}')?;
        Some(i + 2 + close + 1)
    } else {
        None
    }
}

/// Scans the rest of a string from `i`; the index after the closing quote (`None`: the line ends inside it).
/// A raw string ends at `|tag}`; the others at `"`.  Escapes and variables are tokens of their own.
fn string_body(
    chars: &[char],
    mut i: usize,
    raw: bool,
    tag: RawTag<'_>,
    out: &mut Vec<Token>,
) -> Option<usize> {
    let mut run = i;
    while i < chars.len() {
        let c = chars[i];
        if raw {
            if c == '|' {
                let mut j = i + 1;
                while j < chars.len() && is_tag_char(chars[j]) {
                    j += 1;
                }
                let found = &chars[i + 1..j];
                let same = match tag {
                    RawTag::Exact(t) => found == t,
                    RawTag::Hash(h) => tag_hash(found) == h,
                };
                if same && chars.get(j) == Some(&'}') {
                    let end = j + 1;
                    push(out, run, end, TokenKind::String);
                    return Some(end);
                }
            }
            i += 1;
            continue;
        }
        if c == '"' {
            push(out, run, i + 1, TokenKind::String);
            return Some(i + 1);
        }
        if c == '\\' {
            push(out, run, i, TokenKind::String);
            let mut end = (i + 2).min(chars.len());
            // `\xhh` and `\ddd` are four characters.
            if chars
                .get(i + 1)
                .is_some_and(|c| *c == 'x' || c.is_ascii_digit())
            {
                end = (i + 4).min(chars.len());
            } else if chars.get(i + 1) == Some(&'u') && chars.get(i + 2) == Some(&'{') {
                end = chars[i..]
                    .iter()
                    .position(|c| *c == '}')
                    .map_or(chars.len(), |p| i + p + 1);
            }
            push(out, i, end, TokenKind::Escape);
            i = end;
            run = i;
            continue;
        }
        if let Some(end) = variable_end(chars, i) {
            push(out, run, i, TokenKind::String);
            push(out, i, end, TokenKind::Variable);
            i = end;
            run = i;
            continue;
        }
        i += 1;
    }
    push(out, run, chars.len(), TokenKind::String);
    None
}

fn is_number(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit())
        && word
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_' | '~' | '+'))
}

fn classify_dune(word: &str, head: bool) -> TokenKind {
    if head {
        if is_stanza(word) {
            return TokenKind::Keyword;
        }
        if ACTIONS.contains(&word) {
            return TokenKind::ControlKeyword;
        }
        if matches!(word, ">=" | "<=" | "<" | ">" | "=" | "<>" | "!=") {
            return TokenKind::Operator;
        }
        if !word.starts_with(':') && !word.starts_with('-') {
            return TokenKind::Property;
        }
    }
    if word == "\\" {
        TokenKind::Operator
    } else if (word.starts_with(':') && word.len() > 1) || word == "true" || word == "false" {
        TokenKind::Constant
    } else if is_number(word) {
        TokenKind::Number
    } else if word.starts_with('-') && word.len() > 1 {
        TokenKind::Attribute
    } else {
        TokenKind::Value
    }
}

/// `dune`, `dune-project`, `dune-workspace` and `dune.inc` files.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuneHighlighter;

fn dune_delim(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '"' | ';')
}

impl Highlighter for DuneHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut out = Vec::new();
        let mut block = state & BLOCK_MASK;
        let (mut string, mut raw) = (state & IN_STRING != 0, state & IN_RAW != 0);
        let mut dc = (state >> DC_SHIFT) & DC_MASK;
        let mut pending = state & PENDING != 0;
        let mut tag = (state >> TAG_SHIFT) & TAG_MASK;
        let mut head = false;
        let mut i = 0;
        if block > 0 {
            i = block_end(&chars, 0, &mut block);
            push(&mut out, 0, i, TokenKind::Comment);
        } else if string || raw {
            let before = out.len();
            match string_body(&chars, 0, raw, RawTag::Hash(tag), &mut out) {
                Some(end) => {
                    i = end;
                    string = false;
                    raw = false;
                }
                None => i = n,
            }
            if dc > 0 {
                out.truncate(before);
                push(&mut out, 0, i, TokenKind::Comment);
            }
        }
        while i < n {
            let c = chars[i];
            let start = i;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == ';' {
                push(&mut out, i, n, TokenKind::Comment);
                break;
            }
            if c == '#' && chars.get(i + 1) == Some(&'|') {
                block = 1;
                i = block_end(&chars, i + 2, &mut block);
                push(&mut out, start, i, TokenKind::Comment);
                continue;
            }
            if c == '#' && chars.get(i + 1) == Some(&';') {
                if dc == 0 {
                    pending = true;
                }
                i += 2;
                push(&mut out, start, i, TokenKind::Comment);
                continue;
            }
            let commented = dc > 0 || pending;
            if c == '(' || c == ')' {
                i += 1;
                if c == '(' {
                    if pending && dc == 0 {
                        pending = false;
                        dc = 1;
                    } else if dc > 0 {
                        dc = (dc + 1).min(DC_MASK);
                    }
                    head = !commented;
                } else {
                    dc = dc.saturating_sub(1);
                    head = false;
                }
                push(
                    &mut out,
                    start,
                    i,
                    if commented {
                        TokenKind::Comment
                    } else {
                        TokenKind::Punctuation
                    },
                );
                continue;
            }
            head_reset(&mut pending, dc);
            let was_head = std::mem::replace(&mut head, false);
            // Strings: "...", {|...|}, {tag|...|tag}.
            let raw_tag = (c == '{').then(|| {
                let mut j = i + 1;
                while j < n && is_tag_char(chars[j]) {
                    j += 1;
                }
                (chars.get(j) == Some(&'|')).then_some((j, chars[i + 1..j].to_vec()))
            });
            if c == '"' || matches!(raw_tag, Some(Some(_))) {
                let (body, is_raw, tag_chars) = match raw_tag {
                    Some(Some((j, t))) => (j + 1, true, t),
                    _ => (i + 1, false, Vec::new()),
                };
                let before = out.len();
                let end = string_body(&chars, body, is_raw, RawTag::Exact(&tag_chars), &mut out);
                // The opening delimiter belongs to the string.
                match out.get_mut(before) {
                    Some(t) if t.start == body && t.kind == TokenKind::String => t.start = start,
                    _ => out.insert(
                        before,
                        Token {
                            start,
                            end: body,
                            kind: TokenKind::String,
                        },
                    ),
                }
                if end.is_none() {
                    string = !is_raw;
                    raw = is_raw;
                    tag = tag_hash(&tag_chars);
                }
                i = end.unwrap_or(n);
                if commented {
                    out.truncate(before);
                    push(&mut out, start, i, TokenKind::Comment);
                }
                continue;
            }
            // An atom, with `%{variables}` inside.
            let mut end = i;
            while end < n && !dune_delim(chars[end]) {
                end = variable_end(&chars, end).unwrap_or(end + 1);
            }
            if end == i {
                end = i + 1;
            }
            i = end;
            if commented {
                push(&mut out, start, end, TokenKind::Comment);
                continue;
            }
            let mut j = start;
            while j < end {
                if let Some(v) = variable_end(&chars, j) {
                    push(&mut out, j, v, TokenKind::Variable);
                    j = v;
                    continue;
                }
                let mut k = j;
                while k < end && variable_end(&chars, k).is_none() {
                    k += 1;
                }
                let word: String = chars[j..k].iter().collect();
                push(&mut out, j, k, classify_dune(&word, was_head && j == start));
                j = k;
            }
        }
        let state = block.min(BLOCK_MASK)
            | if string { IN_STRING } else { 0 }
            | if raw { IN_RAW } else { 0 }
            | (dc << DC_SHIFT)
            | if pending { PENDING } else { 0 }
            | if raw { tag << TAG_SHIFT } else { 0 };
        (out, state)
    }
}

/// A datum comment applies to one datum: an atom or string ends it (a `(` starts the nested count instead).
fn head_reset(pending: &mut bool, dc: u32) {
    if dc == 0 {
        *pending = false;
    }
}

// ---- opam --------------------------------------------------------------------------------------

const O_TRIPLE: u32 = 1;
const O_COMMENT_SHIFT: u32 = 1;
const O_COMMENT_MASK: u32 = 0xF;
const O_BRACE_SHIFT: u32 = 5;
const O_BRACKET_SHIFT: u32 = 13;
const O_DEPTH_MASK: u32 = 0xFF;

/// `*.opam`, `opam` and `*.opam.locked` files.
#[derive(Clone, Copy, Debug, Default)]
pub struct OpamHighlighter;

fn opam_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | ':' | '/')
}

/// Scans a string body from `i`; the index after the closing quote (`None`: the line ends inside the string).
fn opam_string(chars: &[char], mut i: usize, triple: bool, out: &mut Vec<Token>) -> Option<usize> {
    let mut run = i;
    while i < chars.len() {
        let c = chars[i];
        if c == '"'
            && (!triple || (chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'"')))
        {
            let end = i + if triple { 3 } else { 1 };
            push(out, run, end, TokenKind::String);
            return Some(end);
        }
        if c == '\\' && !triple {
            push(out, run, i, TokenKind::String);
            let end = (i + 2).min(chars.len());
            push(out, i, end, TokenKind::Escape);
            i = end;
            run = i;
            continue;
        }
        if c == '%'
            && chars.get(i + 1) == Some(&'{')
            && let Some(p) = (i + 2..chars.len().saturating_sub(1))
                .find(|&p| chars[p] == '}' && chars[p + 1] == '%')
        {
            push(out, run, i, TokenKind::String);
            push(out, i, p + 2, TokenKind::Variable);
            i = p + 2;
            run = i;
            continue;
        }
        i += 1;
    }
    push(out, run, chars.len(), TokenKind::String);
    None
}

impl Highlighter for OpamHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut out = Vec::new();
        let mut triple = state & O_TRIPLE != 0;
        let mut comment = (state >> O_COMMENT_SHIFT) & O_COMMENT_MASK;
        let mut braces = (state >> O_BRACE_SHIFT) & O_DEPTH_MASK;
        let mut brackets = (state >> O_BRACKET_SHIFT) & O_DEPTH_MASK;
        let mut i = 0;
        if triple {
            match opam_string(&chars, 0, true, &mut out) {
                Some(end) => {
                    i = end;
                    triple = false;
                }
                None => i = n,
            }
        }
        let mut first = true;
        while i < n {
            let start = i;
            let c = chars[i];
            if comment > 0 {
                while i < n && comment > 0 {
                    if chars[i] == '(' && chars.get(i + 1) == Some(&'*') {
                        comment = (comment + 1).min(O_COMMENT_MASK);
                        i += 2;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&')') {
                        comment -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                push(&mut out, start, i, TokenKind::Comment);
                continue;
            }
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '#' {
                push(&mut out, i, n, TokenKind::Comment);
                break;
            }
            if c == '(' && chars.get(i + 1) == Some(&'*') {
                comment = 1;
                i += 2;
                while i < n && comment > 0 {
                    if chars[i] == '(' && chars.get(i + 1) == Some(&'*') {
                        comment = (comment + 1).min(O_COMMENT_MASK);
                        i += 2;
                    } else if chars[i] == '*' && chars.get(i + 1) == Some(&')') {
                        comment -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                push(&mut out, start, i, TokenKind::Comment);
                continue;
            }
            let at_top = brackets == 0;
            let was_first = std::mem::replace(&mut first, false);
            if c == '"' {
                let t = chars.get(i + 1) == Some(&'"') && chars.get(i + 2) == Some(&'"');
                let body = i + if t { 3 } else { 1 };
                let before = out.len();
                let end = opam_string(&chars, body, t, &mut out);
                match out.get_mut(before) {
                    Some(tok) if tok.start == body && tok.kind == TokenKind::String => {
                        tok.start = start
                    }
                    _ => out.insert(
                        before,
                        Token {
                            start,
                            end: body,
                            kind: TokenKind::String,
                        },
                    ),
                }
                if end.is_none() {
                    triple = t;
                }
                i = end.unwrap_or(n);
                continue;
            }
            if matches!(c, '{' | '}' | '[' | ']' | '(' | ')' | ',') {
                match c {
                    '{' => braces = (braces + 1).min(O_DEPTH_MASK),
                    '}' => braces = braces.saturating_sub(1),
                    '[' | '(' => brackets = (brackets + 1).min(O_DEPTH_MASK),
                    ']' | ')' => brackets = brackets.saturating_sub(1),
                    _ => {}
                }
                i += 1;
                push(&mut out, start, i, TokenKind::Punctuation);
                continue;
            }
            if matches!(c, '&' | '|' | '!' | '=' | '<' | '>' | '~' | '^' | '?') {
                while i < n
                    && matches!(
                        chars[i],
                        '&' | '|' | '!' | '=' | '<' | '>' | '~' | '^' | '?'
                    )
                {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Operator);
                continue;
            }
            if opam_word_char(c) {
                while i < n && opam_word_char(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let rest = chars[i..].iter().find(|c| !c.is_whitespace());
                // `field:` and `section {` at the start of an item.
                let is_field = at_top
                    && was_first
                    && start == chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
                if is_field && word.ends_with(':') {
                    push(&mut out, start, i - 1, TokenKind::Property);
                    push(&mut out, i - 1, i, TokenKind::Punctuation);
                } else if is_field && rest == Some(&':') {
                    push(&mut out, start, i, TokenKind::Property);
                    let colon = chars[i..]
                        .iter()
                        .position(|c| *c == ':')
                        .map_or(i, |p| i + p);
                    push(&mut out, colon, colon + 1, TokenKind::Punctuation);
                    i = colon + 1;
                } else if is_field && rest == Some(&'{') {
                    push(&mut out, start, i, TokenKind::Property);
                } else if word == "true" || word == "false" {
                    push(&mut out, start, i, TokenKind::Constant);
                } else if is_number(&word) {
                    push(&mut out, start, i, TokenKind::Number);
                } else {
                    push(
                        &mut out,
                        start,
                        i,
                        if braces > 0 {
                            TokenKind::Variable
                        } else {
                            TokenKind::Value
                        },
                    );
                }
                continue;
            }
            i += 1;
            push(&mut out, start, i, TokenKind::Value);
        }
        let state = u32::from(triple)
            | (comment << O_COMMENT_SHIFT)
            | (braces << O_BRACE_SHIFT)
            | (brackets << O_BRACKET_SHIFT);
        (out, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind as K;

    /// The text and kind of each token of `text` (lines joined by the states).
    fn lex(h: &dyn Highlighter, text: &str) -> Vec<(String, TokenKind)> {
        let mut state = 0;
        let mut all = Vec::new();
        for line in text.lines() {
            let (toks, next) = h.highlight_line(line, state);
            state = next;
            let chars: Vec<char> = line.chars().collect();
            let mut last = 0;
            for t in toks {
                assert!(
                    t.start >= last && t.end > t.start && t.end <= chars.len(),
                    "bad token {t:?} in {line:?}"
                );
                assert!(t.kind != K::Text, "unknown token {t:?} in {line:?}");
                last = t.end;
                all.push((chars[t.start..t.end].iter().collect(), t.kind));
            }
        }
        all
    }
    fn has(toks: &[(String, TokenKind)], text: &str, kind: TokenKind) -> bool {
        toks.iter().any(|(t, k)| t == text && *k == kind)
    }

    #[test]
    fn dune_stanza() {
        let t = lex(
            &DuneHighlighter,
            "(library\n (name foo)\n (public_name my.foo)\n (libraries base %{lib:x} str)\n (preprocess (pps ppx_deriving.show))\n (flags (:standard -w +a-4)))\n",
        );
        assert!(has(&t, "library", K::Keyword));
        assert!(has(&t, "name", K::Property));
        assert!(has(&t, "foo", K::Value));
        assert!(has(&t, "libraries", K::Property));
        assert!(has(&t, "%{lib:x}", K::Variable));
        assert!(has(&t, ":standard", K::Constant));
        assert!(has(&t, "-w", K::Attribute));
        assert!(has(&t, "(", K::Punctuation));
    }

    #[test]
    fn dune_rule_actions_and_strings() {
        let t = lex(
            &DuneHighlighter,
            "(rule\n (targets a.ml)\n (action (with-stdout-to %{targets} (run ./gen.exe \"a\\n\\\"q\\\" %{x}\"))))\n",
        );
        assert!(has(&t, "rule", K::Keyword));
        assert!(has(&t, "with-stdout-to", K::ControlKeyword));
        assert!(has(&t, "run", K::ControlKeyword));
        assert!(has(&t, "\\n", K::Escape));
        assert!(has(&t, "\\\"", K::Escape));
        assert!(has(&t, "%{x}", K::Variable));
    }

    #[test]
    fn dune_comments_span_lines() {
        let t = lex(
            &DuneHighlighter,
            "; line\n#| block\n #| nested |#\n still |# (name a)\n#;(dropped\n (nested)) (kept)\n#; atom (kept2)\n",
        );
        assert!(has(&t, "; line", K::Comment));
        assert!(has(&t, " still |#", K::Comment));
        assert!(has(&t, "name", K::Property));
        assert!(has(&t, "(nested)", K::Comment) || has(&t, "(", K::Comment));
        assert!(has(&t, "kept", K::Property));
        assert!(has(&t, "atom", K::Comment));
        assert!(has(&t, "kept2", K::Property));
        assert!(!has(&t, "dropped", K::Property));
    }

    #[test]
    fn dune_multiline_strings() {
        let t = lex(&DuneHighlighter, "(echo \"a\n b\" ) (x {|raw \" )|})\n");
        assert!(has(&t, " b\"", K::String));
        assert!(has(&t, "{|raw \" )|}", K::String));
    }

    #[test]
    fn dune_tagged_raw_string_keeps_its_tag_across_lines() {
        let t = lex(
            &DuneHighlighter,
            "(x {foo|a |}\n b |} |bar} still |foo} (name q))\n",
        );
        assert!(has(&t, " b |} |bar} still |foo}", K::String), "{t:?}");
        assert!(has(&t, "name", K::Property));
        // An untagged one does not end at a tagged close.
        let t = lex(&DuneHighlighter, "(x {|a\n |foo} |} (name q))\n");
        assert!(has(&t, " |foo} |}", K::String), "{t:?}");
        assert!(has(&t, "name", K::Property));
    }

    #[test]
    fn dune_project_forms() {
        let t = lex(
            &DuneHighlighter,
            "(lang dune 3.10)\n(name hm)\n(generate_opam_files true)\n(package (name hm) (depends (ocaml (>= 4.14)) dune))\n",
        );
        assert!(has(&t, "lang", K::Keyword));
        assert!(has(&t, "3.10", K::Number));
        assert!(has(&t, "true", K::Constant));
        assert!(has(&t, "generate_opam_files", K::Keyword));
        assert!(has(&t, ">=", K::Operator));
    }

    #[test]
    fn opam_file() {
        let src = "opam-version: \"2.0\"\n# comment\nname: \"x\"\ndepends: [\n  \"ocaml\" {>= \"4.14\" & with-test}\n  \"dune\" {build}\n]\nbuild: [\"dune\" \"build\" \"-p\" name \"-j\" jobs]\ndescription: \"\"\"\nmulti %{name}% line\n\"\"\"\nurl {\n  src: \"https://x/y.tgz\"\n}\navailable: os != \"win32\"\n";
        let t = lex(&OpamHighlighter, src);
        assert!(has(&t, "opam-version", K::Property));
        assert!(has(&t, "# comment", K::Comment));
        assert!(has(&t, "\"4.14\"", K::String));
        assert!(has(&t, "with-test", K::Variable));
        assert!(has(&t, ">=", K::Operator));
        assert!(has(&t, "&", K::Operator));
        assert!(has(&t, "url", K::Property));
        assert!(has(&t, "src", K::Property));
        assert!(has(&t, "available", K::Property));
        assert!(has(&t, "%{name}%", K::Variable));
        assert!(!has(&t, "multi", K::Property));
        assert!(has(&t, "os", K::Value));
    }

    #[test]
    fn highlighter_for_names() {
        for n in [
            "dune",
            "dune-project",
            "dune-workspace",
            "dune-workspace.ci",
            "dune.inc",
            "x.opam",
            "x.opam.locked",
            "opam",
        ] {
            assert!(highlighter_for(std::path::Path::new(n)).is_some(), "{n}");
        }
        assert!(highlighter_for(std::path::Path::new("a.ml")).is_none());
    }
}
