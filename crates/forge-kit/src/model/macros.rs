//! A bounded `macro_rules!` expander, for modeling only: it turns an
//! invocation of a declarative macro the project defines into the tokens
//! (and so the item text) it stands for, so the types such macros generate
//! enter the code model.  It is deliberately loose (non-identifier
//! fragments are balanced token runs up to the next literal of the
//! matcher, hygiene is ignored) and never panics: anything it does not
//! understand gives `None`.
//!
//! Limits: expansion depth is bounded by the caller (see
//! [`MAX_DEPTH`]), one expansion yields at most [`MAX_TOKENS`] tokens, and
//! the reader allows [`MAX_EXPANSIONS`] expansions per file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

/// How deep macros may invoke macros.
pub const MAX_DEPTH: usize = 8;
/// The most tokens one expansion may produce.
pub const MAX_TOKENS: usize = 200_000;
/// The most expansions the model makes for one file.
pub const MAX_EXPANSIONS: usize = 400;
/// The deepest bracket nesting the tokenizer accepts.
const MAX_NEST: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delim {
    Paren,
    Bracket,
    Brace,
}

impl Delim {
    fn open(self) -> char {
        match self {
            Delim::Paren => '(',
            Delim::Bracket => '[',
            Delim::Brace => '{',
        }
    }
    fn close(self) -> char {
        match self {
            Delim::Paren => ')',
            Delim::Bracket => ']',
            Delim::Brace => '}',
        }
    }
}

/// A token tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Tt {
    Ident(String),
    Punct(char),
    /// A number, string or character literal, as written.
    Lit(String),
    /// `'a`, with its quote.
    Life(String),
    Group(Delim, Vec<Token>),
}

/// A token tree and whether white space preceded it in its source.
#[derive(Clone, Debug)]
pub struct Token {
    pub tt: Tt,
    pub sp: bool,
}

impl PartialEq for Token {
    fn eq(&self, o: &Token) -> bool {
        self.tt == o.tt
    }
}

impl Token {
    fn new(tt: Tt, sp: bool) -> Token {
        Token { tt, sp }
    }
    fn is_punct(&self, c: char) -> bool {
        self.tt == Tt::Punct(c)
    }
    fn is_ident(&self, s: &str) -> bool {
        matches!(&self.tt, Tt::Ident(i) if i == s)
    }
}

// ---------------------------------------------------------------- tokenizer

struct Lexer<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Tokenizes `text` into token trees; `None` when brackets do not balance
/// or a literal is not closed.
pub fn tokenize(text: &str) -> Option<Vec<Token>> {
    let mut lx = Lexer {
        s: text.as_bytes(),
        text,
        i: 0,
    };
    let (v, closer) = lx.list(0)?;
    if closer.is_some() {
        return None;
    }
    Some(v)
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.text[self.i..].chars().next()
    }

    fn peek_at(&self, off: usize) -> Option<char> {
        self.text.get(self.i + off..)?.chars().next()
    }

    /// Tokens up to a closing bracket (returned) or the end.
    fn list(&mut self, depth: usize) -> Option<(Vec<Token>, Option<char>)> {
        if depth > MAX_NEST {
            return None;
        }
        let mut out: Vec<Token> = Vec::new();
        let mut sp = false;
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.i += c.len_utf8();
                sp = true;
                continue;
            }
            if c == '/' && self.peek_at(1) == Some('/') {
                while let Some(c) = self.peek() {
                    if c == '\n' {
                        break;
                    }
                    self.i += c.len_utf8();
                }
                sp = true;
                continue;
            }
            if c == '/' && self.peek_at(1) == Some('*') {
                self.block_comment()?;
                sp = true;
                continue;
            }
            match c {
                '(' | '[' | '{' => {
                    self.i += 1;
                    let d = match c {
                        '(' => Delim::Paren,
                        '[' => Delim::Bracket,
                        _ => Delim::Brace,
                    };
                    let (inner, closer) = self.list(depth + 1)?;
                    if closer != Some(d.close()) {
                        return None;
                    }
                    out.push(Token::new(Tt::Group(d, inner), sp));
                }
                ')' | ']' | '}' => {
                    self.i += 1;
                    return Some((out, Some(c)));
                }
                '"' => {
                    let a = self.i;
                    self.string(0)?;
                    out.push(Token::new(Tt::Lit(self.text[a..self.i].to_string()), sp));
                }
                '\'' => {
                    let t = self.quote()?;
                    out.push(Token::new(t, sp));
                }
                c if c.is_ascii_digit() => {
                    let a = self.i;
                    while let Some(c) = self.peek() {
                        if is_ident_char(c)
                            || (c == '.' && self.peek_at(1).is_some_and(|d| d.is_ascii_digit()))
                        {
                            self.i += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                    out.push(Token::new(Tt::Lit(self.text[a..self.i].to_string()), sp));
                }
                c if is_ident_start(c) => {
                    let t = self.ident_or_prefixed()?;
                    out.push(Token::new(t, sp));
                }
                c => {
                    self.i += c.len_utf8();
                    out.push(Token::new(Tt::Punct(c), sp));
                }
            }
            sp = false;
        }
        Some((out, None))
    }

    fn block_comment(&mut self) -> Option<()> {
        let mut depth = 0usize;
        while self.i < self.s.len() {
            if self.s[self.i] == b'/' && self.s.get(self.i + 1) == Some(&b'*') {
                depth += 1;
                self.i += 2;
            } else if self.s[self.i] == b'*' && self.s.get(self.i + 1) == Some(&b'/') {
                depth -= 1;
                self.i += 2;
                if depth == 0 {
                    return Some(());
                }
            } else {
                self.i += 1;
            }
        }
        None
    }

    /// At an opening `"`: skips the string (`hashes` > 0: a raw string).
    fn string(&mut self, hashes: usize) -> Option<()> {
        self.i += 1;
        while self.i < self.s.len() {
            match self.s[self.i] {
                b'\\' if hashes == 0 => self.i += 2,
                b'"' => {
                    self.i += 1;
                    if hashes == 0 {
                        return Some(());
                    }
                    let n = self.s[self.i..]
                        .iter()
                        .take(hashes)
                        .take_while(|b| **b == b'#')
                        .count();
                    if n == hashes {
                        self.i += hashes;
                        return Some(());
                    }
                }
                _ => self.i += 1,
            }
        }
        None
    }

    /// At `'`: a character literal or a lifetime.
    fn quote(&mut self) -> Option<Tt> {
        let a = self.i;
        let next = self.peek_at(1)?;
        if next == '\\' {
            // '\n', '\u{..}'
            self.i += 2;
            while let Some(c) = self.peek() {
                self.i += c.len_utf8();
                if c == '\'' {
                    return Some(Tt::Lit(self.text[a..self.i].to_string()));
                }
            }
            return None;
        }
        let after = self
            .text
            .get(self.i + 1 + next.len_utf8()..)?
            .chars()
            .next();
        if after == Some('\'') {
            self.i += 2 + next.len_utf8();
            return Some(Tt::Lit(self.text[a..self.i].to_string()));
        }
        if is_ident_start(next) {
            self.i += 1;
            while let Some(c) = self.peek() {
                if is_ident_char(c) {
                    self.i += c.len_utf8();
                } else {
                    break;
                }
            }
            return Some(Tt::Life(self.text[a..self.i].to_string()));
        }
        None
    }

    fn ident_or_prefixed(&mut self) -> Option<Tt> {
        let a = self.i;
        let rest = &self.text[self.i..];
        for prefix in ["br", "cr", "b", "c", "r"] {
            let Some(after) = rest.strip_prefix(prefix) else {
                continue;
            };
            let raw = prefix.ends_with('r');
            let hashes = if raw {
                after.bytes().take_while(|b| *b == b'#').count()
            } else {
                0
            };
            let tail = &after[hashes..];
            if tail.starts_with('"') {
                self.i += prefix.len() + hashes;
                self.string(hashes)?;
                return Some(Tt::Lit(self.text[a..self.i].to_string()));
            }
            if prefix == "b" && after.starts_with('\'') {
                self.i += 1;
                let Tt::Lit(l) = self.quote()? else {
                    return None;
                };
                return Some(Tt::Lit(format!("b{l}")));
            }
            if prefix == "r" && hashes == 1 && tail.chars().next().is_some_and(is_ident_start) {
                // r#ident
                self.i += 2;
                while let Some(c) = self.peek() {
                    if is_ident_char(c) {
                        self.i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                return Some(Tt::Ident(self.text[a..self.i].to_string()));
            }
        }
        while let Some(c) = self.peek() {
            if is_ident_char(c) {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
        Some(Tt::Ident(self.text[a..self.i].to_string()))
    }
}

/// Source text of `toks` (one line; the tokens' spacing is kept).
pub fn render(toks: &[Token]) -> String {
    let mut out = String::new();
    render_into(toks, &mut out);
    out
}

fn render_into(toks: &[Token], out: &mut String) {
    for t in toks {
        let start = out.len();
        match &t.tt {
            Tt::Ident(s) | Tt::Lit(s) | Tt::Life(s) => out.push_str(s),
            Tt::Punct(c) => out.push(*c),
            Tt::Group(d, inner) => {
                out.push(d.open());
                render_into(inner, out);
                out.push(d.close());
            }
        }
        // Space before this token when it had one, or when it would fuse with the previous word.
        let first = out[start..].chars().next();
        let prev = out[..start].chars().next_back();
        let fuse = prev.is_some_and(|p| is_ident_char(p) || p == '\'' || p == '"')
            && first.is_some_and(|f| is_ident_char(f) || f == '\'' || f == '"');
        if (t.sp || fuse) && start > 0 {
            out.insert(start, ' ');
        }
    }
}

// ---------------------------------------------------------------- macros

#[derive(Clone, Debug)]
enum M {
    Tok(Tt),
    Group(Delim, Vec<M>),
    Frag(String, String),
    Rep(Vec<M>, Option<Tt>, char),
}

/// A `macro_rules!` definition: its rules, matcher and transcriber.
#[derive(Clone, Debug)]
pub struct MacroDef {
    pub name: String,
    rules: Vec<(Vec<M>, Vec<Token>)>,
}

/// The macros by name.
pub type MacroTable = HashMap<String, Arc<MacroDef>>;

fn is_rep_op(t: &Token) -> Option<char> {
    match t.tt {
        Tt::Punct(c @ ('*' | '+' | '?')) => Some(c),
        _ => None,
    }
}

fn parse_matcher(toks: &[Token]) -> Option<Vec<M>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if t.is_punct('$') {
            match toks.get(i + 1).map(|t| &t.tt) {
                Some(Tt::Group(Delim::Paren, inner)) => {
                    let inner = parse_matcher(inner)?;
                    let after = toks.get(i + 2)?;
                    if let Some(op) = is_rep_op(after) {
                        out.push(M::Rep(inner, None, op));
                        i += 3;
                    } else {
                        let op = is_rep_op(toks.get(i + 3)?)?;
                        out.push(M::Rep(inner, Some(after.tt.clone()), op));
                        i += 4;
                    }
                }
                Some(Tt::Ident(name)) => {
                    if toks.get(i + 2)?.is_punct(':')
                        && let Tt::Ident(kind) = &toks.get(i + 3)?.tt
                    {
                        out.push(M::Frag(name.clone(), kind.clone()));
                        i += 4;
                    } else {
                        return None;
                    }
                }
                _ => return None,
            }
            continue;
        }
        match &t.tt {
            Tt::Group(d, inner) => out.push(M::Group(*d, parse_matcher(inner)?)),
            tt => out.push(M::Tok(tt.clone())),
        }
        i += 1;
    }
    Some(out)
}

/// Every `macro_rules! name { ... }` in `text` (at any nesting).
pub fn collect_defs(text: &str) -> Vec<MacroDef> {
    if !text.contains("macro_rules") {
        return Vec::new();
    }
    let Some(toks) = tokenize(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    defs_in(&toks, &mut out);
    out
}

fn defs_in(toks: &[Token], out: &mut Vec<MacroDef>) {
    let mut i = 0;
    while i < toks.len() {
        if toks[i].is_ident("macro_rules")
            && toks.get(i + 1).is_some_and(|t| t.is_punct('!'))
            && let Some(Token {
                tt: Tt::Ident(name),
                ..
            }) = toks.get(i + 2)
            && let Some(Token {
                tt: Tt::Group(_, body),
                ..
            }) = toks.get(i + 3)
        {
            if let Some(def) = parse_rules(name, body) {
                out.push(def);
            }
            i += 4;
            continue;
        }
        if let Tt::Group(_, inner) = &toks[i].tt {
            defs_in(inner, out);
        }
        i += 1;
    }
}

fn parse_rules(name: &str, body: &[Token]) -> Option<MacroDef> {
    let mut rules = Vec::new();
    let mut i = 0;
    while i < body.len() {
        if body[i].is_punct(';') {
            i += 1;
            continue;
        }
        let Tt::Group(_, matcher) = &body[i].tt else {
            return None;
        };
        if !(body.get(i + 1)?.is_punct('=') && body.get(i + 2)?.is_punct('>')) {
            return None;
        }
        let Tt::Group(_, trans) = &body.get(i + 3)?.tt else {
            return None;
        };
        rules.push((parse_matcher(matcher)?, trans.clone()));
        i += 4;
    }
    if rules.is_empty() {
        return None;
    }
    Some(MacroDef {
        name: name.to_string(),
        rules,
    })
}

// ---------------------------------------------------------------- matching

#[derive(Clone, Debug)]
enum Binding {
    Leaf(Vec<Token>),
    Seq(Vec<Binding>),
}

type Binds = HashMap<String, Binding>;

#[derive(Clone, Debug)]
enum Stop {
    Tok(Tt),
    Delim(Delim),
}

fn is_stop(t: &Token, stops: &[Stop]) -> bool {
    stops.iter().any(|s| match (s, &t.tt) {
        (Stop::Tok(a), b) => a == b,
        (Stop::Delim(d), Tt::Group(e, _)) => d == e,
        _ => false,
    })
}

/// What can follow the pattern items `rest` (literal tokens), else
/// `inherited`.
fn follow(rest: &[M], inherited: &[Stop]) -> Vec<Stop> {
    match rest.first() {
        None => inherited.to_vec(),
        Some(M::Tok(t)) => vec![Stop::Tok(t.clone())],
        Some(M::Group(d, _)) => vec![Stop::Delim(*d)],
        Some(M::Frag(..)) => Vec::new(),
        Some(M::Rep(inner, _, op)) => {
            let mut v = follow(inner, &[]);
            if *op != '+' {
                v.extend(follow(&rest[1..], inherited));
            }
            v
        }
    }
}

fn names_of(pat: &[M], out: &mut Vec<String>) {
    for m in pat {
        match m {
            M::Frag(n, _) => out.push(n.clone()),
            M::Group(_, p) | M::Rep(p, _, _) => names_of(p, out),
            M::Tok(_) => {}
        }
    }
}

fn frag_len(kind: &str, input: &[Token], stops: &[Stop]) -> Option<usize> {
    let first = input.first();
    match kind {
        "ident" => matches!(first?.tt, Tt::Ident(_)).then_some(1),
        "lifetime" => matches!(first?.tt, Tt::Life(_)).then_some(1),
        "tt" => first.map(|_| 1),
        "block" => matches!(first?.tt, Tt::Group(Delim::Brace, _)).then_some(1),
        "literal" => {
            let neg = usize::from(first?.is_punct('-'));
            let t = input.get(neg)?;
            (matches!(t.tt, Tt::Lit(_)) || t.is_ident("true") || t.is_ident("false"))
                .then_some(neg + 1)
        }
        "vis" => {
            if first.is_some_and(|t| t.is_ident("pub")) {
                let has_paren = matches!(
                    input.get(1).map(|t| &t.tt),
                    Some(Tt::Group(Delim::Paren, _))
                );
                Some(1 + usize::from(has_paren))
            } else {
                Some(0)
            }
        }
        "item" => {
            let mut n = 0;
            while let Some(t) = input.get(n) {
                n += 1;
                if t.is_punct(';') || matches!(t.tt, Tt::Group(Delim::Brace, _)) {
                    break;
                }
            }
            (n > 0).then_some(n)
        }
        _ => {
            // expr, ty, path, pat, stmt, meta, ...: a balanced run (groups are single tokens)
            // up to the next literal the matcher wants, or the fragment's own terminators.
            let generic = matches!(kind, "ty" | "path");
            let mut angle = 0usize;
            let mut n = 0;
            while let Some(t) = input.get(n) {
                if angle == 0 {
                    if is_stop(t, stops) {
                        break;
                    }
                    let fat_arrow =
                        t.is_punct('=') && input.get(n + 1).is_some_and(|x| x.is_punct('>'));
                    let own = match kind {
                        "expr" => t.is_punct(',') || t.is_punct(';') || fat_arrow,
                        "ty" | "path" => {
                            t.is_punct(',') || t.is_punct(';') || t.is_punct('=') || t.is_punct('|')
                        }
                        "pat" | "pat_param" => {
                            t.is_punct(',') || fat_arrow || t.is_ident("if") || t.is_ident("in")
                        }
                        _ => t.is_punct(',') || t.is_punct(';'),
                    };
                    if own {
                        break;
                    }
                }
                if generic {
                    if t.is_punct('<') {
                        angle += 1;
                    } else if t.is_punct('>')
                        && angle > 0
                        && !(n > 0 && input[n - 1].is_punct('-') && !t.sp)
                    {
                        angle -= 1;
                    }
                }
                n += 1;
            }
            (n > 0).then_some(n)
        }
    }
}

/// Matches `pat` against the start of `input`; the tokens consumed.
fn match_list(pat: &[M], input: &[Token], inherited: &[Stop], binds: &mut Binds) -> Option<usize> {
    let mut p = 0;
    for (i, m) in pat.iter().enumerate() {
        match m {
            M::Tok(t) => {
                if input.get(p).map(|x| &x.tt) != Some(t) {
                    return None;
                }
                p += 1;
            }
            M::Group(d, inner) => {
                let Some(Token {
                    tt: Tt::Group(d2, g),
                    ..
                }) = input.get(p)
                else {
                    return None;
                };
                if d != d2 {
                    return None;
                }
                if match_list(inner, g, &[], binds)? != g.len() {
                    return None;
                }
                p += 1;
            }
            M::Frag(name, kind) => {
                let stops = follow(&pat[i + 1..], inherited);
                let n = frag_len(kind, &input[p..], &stops)?;
                binds.insert(name.clone(), Binding::Leaf(input[p..p + n].to_vec()));
                p += n;
            }
            M::Rep(inner, sep, op) => {
                let after = follow(&pat[i + 1..], inherited);
                let mut inner_stops = after;
                if let Some(s) = sep {
                    inner_stops.push(Stop::Tok(s.clone()));
                }
                let mut names = Vec::new();
                names_of(inner, &mut names);
                let mut iters: Vec<Binds> = Vec::new();
                loop {
                    if *op == '?' && iters.len() == 1 {
                        break;
                    }
                    if p >= input.len() {
                        break;
                    }
                    let start = p;
                    if !iters.is_empty()
                        && let Some(s) = sep
                    {
                        if input[p].tt == *s {
                            p += 1;
                        } else {
                            break;
                        }
                    }
                    let mut b = Binds::new();
                    match match_list(inner, &input[p..], &inner_stops, &mut b) {
                        Some(n) if n > 0 || p > start => {
                            p += n;
                            iters.push(b);
                        }
                        _ => {
                            p = start;
                            break;
                        }
                    }
                    if p == start {
                        break;
                    }
                }
                if *op == '+' && iters.is_empty() {
                    return None;
                }
                for n in names {
                    let seq = iters.iter().filter_map(|b| b.get(&n).cloned()).collect();
                    binds.insert(n, Binding::Seq(seq));
                }
            }
        }
    }
    Some(p)
}

// ---------------------------------------------------------------- transcription

type Scope<'a> = HashMap<&'a str, &'a Binding>;

fn used_names<'t>(toks: &'t [Token], out: &mut Vec<&'t str>) {
    let mut i = 0;
    while i < toks.len() {
        match &toks[i].tt {
            Tt::Punct('$') => {
                if let Some(Tt::Ident(n)) = toks.get(i + 1).map(|t| &t.tt) {
                    out.push(n);
                    i += 1;
                }
            }
            Tt::Group(_, inner) => used_names(inner, out),
            _ => {}
        }
        i += 1;
    }
}

fn transcribe(
    toks: &[Token],
    scope: &Scope,
    out: &mut Vec<Token>,
    budget: &mut usize,
) -> Option<()> {
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        if t.is_punct('$') {
            match toks.get(i + 1).map(|t| &t.tt) {
                Some(Tt::Ident(name)) if name == "crate" => {
                    *budget = budget.checked_sub(1)?;
                    out.push(Token::new(Tt::Ident("crate".into()), t.sp));
                    i += 2;
                    continue;
                }
                Some(Tt::Ident(name)) => {
                    match scope.get(name.as_str()) {
                        Some(Binding::Leaf(v)) => {
                            *budget = budget.checked_sub(v.len())?;
                            for (k, x) in v.iter().enumerate() {
                                let mut x = x.clone();
                                if k == 0 {
                                    x.sp = t.sp;
                                }
                                out.push(x);
                            }
                        }
                        Some(Binding::Seq(_)) => return None,
                        None => {
                            // Not ours (a nested macro's own variable): keep it.
                            *budget = budget.checked_sub(2)?;
                            out.push(t.clone());
                            out.push(toks[i + 1].clone());
                        }
                    }
                    i += 2;
                    continue;
                }
                Some(Tt::Group(Delim::Paren, inner)) => {
                    let (sep, op_at) = match toks.get(i + 2) {
                        Some(x) if is_rep_op(x).is_some() => (None, i + 2),
                        Some(x) => (Some(x.clone()), i + 3),
                        None => return None,
                    };
                    toks.get(op_at).and_then(is_rep_op)?;
                    let mut names = Vec::new();
                    used_names(inner, &mut names);
                    let mut count: Option<usize> = None;
                    for n in &names {
                        if let Some(Binding::Seq(s)) = scope.get(*n) {
                            count = Some(match count {
                                Some(c) if c != s.len() => return None,
                                _ => s.len(),
                            });
                        }
                    }
                    for k in 0..count? {
                        if k > 0
                            && let Some(s) = &sep
                        {
                            *budget = budget.checked_sub(1)?;
                            out.push(s.clone());
                        }
                        let mut sc = scope.clone();
                        for n in &names {
                            if let Some(Binding::Seq(s)) = scope.get(*n) {
                                sc.insert(*n, &s[k]);
                            }
                        }
                        transcribe(inner, &sc, out, budget)?;
                    }
                    i = op_at + 1;
                    continue;
                }
                _ => {}
            }
        }
        match &t.tt {
            Tt::Group(d, inner) => {
                *budget = budget.checked_sub(1)?;
                let mut v = Vec::new();
                transcribe(inner, scope, &mut v, budget)?;
                out.push(Token::new(Tt::Group(*d, v), t.sp));
            }
            _ => {
                *budget = budget.checked_sub(1)?;
                out.push(t.clone());
            }
        }
        i += 1;
    }
    Some(())
}

/// The tokens an invocation `def!(args)` stands for; `None` when no rule
/// matches, the macro is malformed or an expansion limit is hit.
pub fn expand(def: &MacroDef, args: &[Token]) -> Option<Vec<Token>> {
    for (matcher, trans) in &def.rules {
        let mut binds = Binds::new();
        if match_list(matcher, args, &[], &mut binds) != Some(args.len()) {
            continue;
        }
        let scope: Scope = binds.iter().map(|(k, v)| (k.as_str(), v)).collect();
        let mut out = Vec::new();
        let mut budget = MAX_TOKENS;
        transcribe(trans, &scope, &mut out, &mut budget)?;
        return Some(out);
    }
    None
}

// ---------------------------------------------------------------- crate-wide table

type Stamp = (Option<SystemTime>, u64);

struct CrateEntry {
    checked: Instant,
    files: HashMap<PathBuf, (Stamp, Vec<Arc<MacroDef>>)>,
    table: Arc<MacroTable>,
}

fn crate_dir_of(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .take(12)
        .find(|d| d.join("Cargo.toml").is_file())
        .map(Path::to_path_buf)
}

fn list_rs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 12 || out.len() > 4000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            list_rs(&p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The `macro_rules!` definitions of all files of the crate `file` belongs
/// to (its `src` folder), read from disk and remembered while the files do
/// not change.  Empty when `file` is not in a Cargo crate.
pub fn crate_macros(file: &Path) -> Arc<MacroTable> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CrateEntry>>> = OnceLock::new();
    let empty = || Arc::new(MacroTable::new());
    let Some(dir) = crate_dir_of(file) else {
        return empty();
    };
    let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() else {
        return empty();
    };
    if let Some(e) = cache.get(&dir)
        && e.checked.elapsed().as_secs() < 2
    {
        return e.table.clone();
    }
    let mut paths = Vec::new();
    list_rs(&dir.join("src"), 0, &mut paths);
    paths.sort();
    let mut old = cache.remove(&dir).map(|e| e.files).unwrap_or_default();
    let mut files = HashMap::new();
    let mut table = MacroTable::new();
    for p in paths {
        let meta = std::fs::metadata(&p).ok();
        let stamp: Stamp = (
            meta.as_ref().and_then(|m| m.modified().ok()),
            meta.as_ref().map_or(0, |m| m.len()),
        );
        let defs = match old.remove(&p) {
            Some((s, d)) if s == stamp => d,
            _ => std::fs::read(&p)
                .map(|b| {
                    collect_defs(&String::from_utf8_lossy(&b))
                        .into_iter()
                        .map(Arc::new)
                        .collect()
                })
                .unwrap_or_default(),
        };
        for d in &defs {
            table.insert(d.name.clone(), d.clone());
        }
        files.insert(p, (stamp, defs));
    }
    let table = Arc::new(table);
    cache.insert(
        dir,
        CrateEntry {
            checked: Instant::now(),
            files,
            table: table.clone(),
        },
    );
    table
}

// ---------------------------------------------------------------- wrapper macros

const ITEM_WORDS: [&str; 8] = [
    "struct", "enum", "union", "trait", "type", "impl", "fn", "mod",
];

fn has_item_word(toks: &[Token]) -> bool {
    toks.iter().any(|t| match &t.tt {
        Tt::Ident(i) => ITEM_WORDS.contains(&i.as_str()) || i == "use",
        Tt::Group(_, g) => has_item_word(g),
        _ => false,
    })
}

/// The item tokens inside the invocation of a macro that is not defined
/// by the project and merely wraps items (`bitflags!`, `cfg_if!`, ...);
/// `None` when the arguments hold no item text.  `cfg_if!` is flattened
/// (all branches are kept) and `struct Name: Ty { consts }` (bitflags)
/// becomes `struct Name(Ty);`.
pub fn wrapper_tokens(name: &str, args: &[Token]) -> Option<Vec<Token>> {
    if !has_item_word(args) {
        return None;
    }
    let flat: Vec<Token> = if name == "cfg_if" {
        let mut out = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let t = &args[i];
            if t.is_ident("if") || t.is_ident("else") {
                i += 1;
            } else if t.is_punct('#')
                && matches!(
                    args.get(i + 1).map(|t| &t.tt),
                    Some(Tt::Group(Delim::Bracket, _))
                )
            {
                i += 2;
            } else if let Tt::Group(Delim::Brace, inner) = &t.tt {
                out.extend(inner.iter().cloned());
                i += 1;
            } else {
                out.push(t.clone());
                i += 1;
            }
        }
        out
    } else {
        args.to_vec()
    };
    Some(fix_flag_structs(&flat))
}

/// `ccl::form! { pub Name in "file.rfm" { Button1: Button, ... } }` makes the form's struct: its components are
/// the fields.  Returns `pub struct Name { pub Button1: Button, ... }`.
pub fn form_tokens(args: &[Token]) -> Option<Vec<Token>> {
    let at = args.iter().position(|t| t.is_ident("in"))?;
    let name = args.get(at.checked_sub(1)?)?;
    if !matches!(name.tt, Tt::Ident(_)) {
        return None;
    }
    let Tt::Group(Delim::Brace, components) = &args
        .iter()
        .skip(at + 1)
        .find(|t| matches!(t.tt, Tt::Group(Delim::Brace, _)))?
        .tt
    else {
        return None;
    };
    let word = |w: &str| Token::new(Tt::Ident(w.to_string()), true);
    let mut fields = Vec::new();
    for field in components
        .split(|t| t.is_punct(','))
        .filter(|f| !f.is_empty())
    {
        fields.push(word("pub"));
        fields.extend(field.iter().cloned());
        fields.push(Token::new(Tt::Punct(','), false));
    }
    Some(vec![
        word("pub"),
        word("struct"),
        name.clone(),
        Token::new(Tt::Group(Delim::Brace, fields), true),
    ])
}

fn fix_flag_structs(toks: &[Token]) -> Vec<Token> {
    let mut out = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        if toks[i].is_ident("struct")
            && matches!(toks.get(i + 1).map(|t| &t.tt), Some(Tt::Ident(_)))
            && toks.get(i + 2).is_some_and(|t| t.is_punct(':'))
            && let Some(rel) = toks[i + 3..]
                .iter()
                .position(|t| matches!(t.tt, Tt::Group(Delim::Brace, _)))
        {
            out.push(toks[i].clone());
            out.push(toks[i + 1].clone());
            let mut ty = toks[i + 3..i + 3 + rel].to_vec();
            if let Some(f) = ty.first_mut() {
                f.sp = false;
            }
            out.push(Token::new(Tt::Group(Delim::Paren, ty), false));
            out.push(Token::new(Tt::Punct(';'), false));
            i += 4 + rel;
            continue;
        }
        out.push(toks[i].clone());
        i += 1;
    }
    out
}
