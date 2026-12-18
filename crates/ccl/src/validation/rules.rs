//! Model-side validation rules (`System.ComponentModel.DataAnnotations`):
//! `Required`, `Range`, `Length`, `Regex`, `Email`, `Url`, `Compare`.
//!
//! Rules are written as text, the same in every place they are declared:
//!
//! * on an [`observable!`](crate::observable) row: `#[validate(required,
//!   range(0, 120))] age, set_age: i64 => Age: Int;`
//! * on a `Binding` in an `.rfm`: `ValidationRules = 'required; length(1,
//!   40)'`
//! * in code: [`parse_rules`] and [`check_rules`].
//!
//! Items are separated by `,` or `;`:
//!
//! | Rule | Passes when |
//! |---|---|
//! | `required` | the value is not empty (text with something besides blanks) |
//! | `range(min, max)`, `min(n)`, `max(n)` | the number is inside (inclusive) |
//! | `length(max)`, `length(min, max)`, `min_length(n)`, `max_length(n)` | the text's length in characters is inside |
//! | `regex("pattern")` (`pattern(..)`) | the whole text matches (a small regex dialect: `. [] [^] * + ? {m,n} | () ^ $ \d \w \s`) |
//! | `email`, `url` | the text looks like one |
//! | `compare(Other)` | the value equals the object's property `Other` (password confirmation) |
//!
//! Only `required` rejects an empty value; the other rules pass it (as
//! DataAnnotations does), so optional fields can still carry a format.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::reflect::{Reflect, Value};

/// One rule (see the module documentation for the text form).
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Required,
    /// Inclusive bounds; `f64::NEG_INFINITY` / `f64::INFINITY` for none.
    Range(f64, f64),
    /// Inclusive bounds on the number of characters.
    Length(usize, usize),
    /// The whole text must match.
    Regex(String),
    Email,
    Url,
    /// Equal to this other property of the object.
    Compare(String),
}

fn is_empty(v: &Value) -> bool {
    match v {
        Value::Nil => true,
        Value::Str(s) | Value::Ident(s) | Value::RefName(s) => s.trim().is_empty(),
        Value::Ref(r) => r.is_none(),
        Value::Set(l) | Value::List(l) => l.is_empty(),
        Value::Items(i) => i.is_empty(),
        Value::Method(m) => m.is_none(),
        Value::Picture(p) => p.is_none(),
        _ => false,
    }
}

/// A bound as written in a message: whole numbers without a fraction.
pub(crate) fn fmt_num(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

impl Rule {
    /// Checks `value` (about to be written to property `prop` of `obj`, if
    /// known); `Err` with a message naming the property.
    pub fn check(
        &self,
        prop: &str,
        obj: Option<&dyn Reflect>,
        value: &Value,
    ) -> Result<(), String> {
        if is_empty(value) {
            return match self {
                Rule::Required => Err(format!("{prop} is required.")),
                Rule::Compare(other) => match obj.and_then(|o| o.get_prop(other)) {
                    Some(v) if !is_empty(&v) => Err(format!("{prop} must match {other}.")),
                    _ => Ok(()),
                },
                _ => Ok(()),
            };
        }
        let text = value.to_text();
        match self {
            Rule::Required => Ok(()),
            Rule::Range(lo, hi) => {
                let n = value.as_float().or_else(|| text.trim().parse::<f64>().ok());
                match n {
                    None => Err(format!("{prop} must be a number.")),
                    Some(n) if n < *lo || n > *hi => Err(match (lo.is_finite(), hi.is_finite()) {
                        (true, true) => format!(
                            "{prop} must be between {} and {}.",
                            fmt_num(*lo),
                            fmt_num(*hi)
                        ),
                        (true, false) => format!("{prop} must be at least {}.", fmt_num(*lo)),
                        _ => format!("{prop} must be at most {}.", fmt_num(*hi)),
                    }),
                    _ => Ok(()),
                }
            }
            Rule::Length(lo, hi) => {
                let n = text.chars().count();
                if n < *lo || n > *hi {
                    Err(if *hi == usize::MAX {
                        format!("{prop} must have at least {lo} characters.")
                    } else if *lo == 0 {
                        format!("{prop} must have at most {hi} characters.")
                    } else {
                        format!("{prop} must have {lo} to {hi} characters.")
                    })
                } else {
                    Ok(())
                }
            }
            Rule::Regex(p) => match regex_match(p, &text) {
                Ok(true) => Ok(()),
                Ok(false) => Err(format!("{prop} is not in the expected format.")),
                Err(e) => Err(format!("{prop}: bad pattern ({e}).")),
            },
            Rule::Email => {
                if is_email(text.trim()) {
                    Ok(())
                } else {
                    Err(format!("{prop} is not a valid e-mail address."))
                }
            }
            Rule::Url => {
                if is_url(text.trim()) {
                    Ok(())
                } else {
                    Err(format!("{prop} is not a valid URL."))
                }
            }
            Rule::Compare(other) => {
                let o = obj
                    .and_then(|o| o.get_prop(other))
                    .map(|v| v.to_text())
                    .unwrap_or_default();
                if o == text {
                    Ok(())
                } else {
                    Err(format!("{prop} must match {other}."))
                }
            }
        }
    }
}

/// Whether `s` looks like an e-mail address (`name@host.tld`, no blanks).
pub fn is_email(s: &str) -> bool {
    let Some((local, domain)) = s.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !s.chars().any(|c| c.is_whitespace() || c == ',' || c == ';')
        && !local.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

/// Whether `s` is an absolute `http`, `https` or `ftp` URL with a host.
pub fn is_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let Some(rest) = ["http://", "https://", "ftp://"]
        .iter()
        .find_map(|p| lower.strip_prefix(p))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    !host.is_empty()
        && !s.chars().any(char::is_whitespace)
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || ".-:[]".contains(c))
}

// ---- parsing ---------------------------------------------------------------

/// Splits `s` at top-level `,`/`;` (not inside parentheses or quotes).
fn split_top(s: &str, seps: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut esc = false;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' && q == '"' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '(' => {
                depth += 1;
                cur.push(c);
            }
            ')' => {
                depth -= 1;
                cur.push(c);
            }
            c if depth == 0 && seps.contains(&c) => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// An argument: a quoted string (`"..."` with Rust escapes, `r"..."`,
/// `'...'` with `''` for a quote) or a bare word/number.
fn unquote(a: &str) -> String {
    let a = a.trim();
    if let Some(inner) = a.strip_prefix("r\"").and_then(|r| r.strip_suffix('"')) {
        return inner.to_string();
    }
    if let Some(inner) = a.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        let mut out = String::new();
        let mut it = inner.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(o) => out.push(o),
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    if let Some(inner) = a.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    a.to_string()
}

fn num(a: &str) -> Result<f64, String> {
    let t = unquote(a).replace(' ', "");
    t.parse::<f64>()
        .map_err(|_| format!("'{a}' is not a number"))
}

/// Parses rule text (`required, range(0, 120); email`).
pub fn parse_rules(text: &str) -> Result<Vec<Rule>, String> {
    let mut out = Vec::new();
    for item in split_top(text, &[',', ';']) {
        let (name, args) = match item.find('(') {
            Some(i) if item.ends_with(')') => (
                item[..i].trim().to_ascii_lowercase(),
                split_top(&item[i + 1..item.len() - 1], &[',']),
            ),
            _ => (item.trim().to_ascii_lowercase(), Vec::new()),
        };
        let name = name.replace('_', "");
        let n = args.len();
        let rule = match (name.as_str(), n) {
            ("required", 0) => Rule::Required,
            ("range", 2) => Rule::Range(num(&args[0])?, num(&args[1])?),
            ("min", 1) => Rule::Range(num(&args[0])?, f64::INFINITY),
            ("max", 1) => Rule::Range(f64::NEG_INFINITY, num(&args[0])?),
            ("length" | "stringlength", 1) | ("maxlength", 1) => {
                Rule::Length(0, num(&args[0])? as usize)
            }
            ("length" | "stringlength", 2) => {
                Rule::Length(num(&args[0])? as usize, num(&args[1])? as usize)
            }
            ("minlength", 1) => Rule::Length(num(&args[0])? as usize, usize::MAX),
            ("regex" | "pattern" | "regularexpression", 1) => {
                let p = unquote(&args[0]);
                compile_regex(&p).map_err(|e| format!("regex '{p}': {e}"))?;
                Rule::Regex(p)
            }
            ("email" | "emailaddress", 0) => Rule::Email,
            ("url", 0) => Rule::Url,
            ("compare", 1) => Rule::Compare(unquote(&args[0])),
            _ => return Err(format!("unknown rule '{item}'")),
        };
        out.push(rule);
    }
    Ok(out)
}

/// A parsed rule text, or why it does not parse.
type Parsed = Result<Rc<[Rule]>, String>;

thread_local! {
    /// Parsed `#[validate(..)]` texts, by the address of their (static)
    /// text: each row is parsed once.
    static PARSED: RefCell<HashMap<usize, Parsed>> = RefCell::new(HashMap::new());
}

/// Checks `value` for property `prop` of `obj` against the rule text
/// `rules` (what `#[validate(..)]` rows of [`observable!`](crate::observable)
/// call); the first failure's message.  A rule text that does not parse
/// fails with the parse error (so a typo shows at the first edit).
pub fn check_rules(
    rules: &'static str,
    prop: &str,
    obj: &dyn Reflect,
    value: &Value,
) -> Result<(), String> {
    let key = rules.as_ptr() as usize ^ rules.len().rotate_left(48);
    let parsed = PARSED.with(|p| {
        p.borrow_mut()
            .entry(key)
            .or_insert_with(|| parse_rules(rules).map(Rc::from))
            .clone()
    });
    check_all(&parsed?, prop, Some(obj), value)
}

/// Checks `value` against every rule; the first failure's message.
pub fn check_all(
    rules: &[Rule],
    prop: &str,
    obj: Option<&dyn Reflect>,
    value: &Value,
) -> Result<(), String> {
    for r in rules {
        r.check(prop, obj, value)?;
    }
    Ok(())
}

/// Every property of an [`Observable`](crate::binding::Observable) checked
/// against its current value (`Validator.TryValidateObject`): the
/// properties that fail, with their messages.
#[cfg(feature = "binding")]
pub fn validate_object(obj: &dyn crate::binding::Observable) -> Vec<(String, String)> {
    let mut props = Vec::new();
    obj.props(&mut props);
    props
        .iter()
        .filter_map(|p| {
            let v = obj.get_prop(p.name)?;
            obj.validate_property(p.name, &v)
                .err()
                .map(|e| (p.name.to_string(), e))
        })
        .collect()
}

// ---- a small regular expression matcher -------------------------------------

#[derive(Clone, Debug)]
enum ClassItem {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

#[derive(Clone, Debug)]
enum Node {
    Char(char),
    Any,
    Class(Vec<ClassItem>, bool),
    Start,
    End,
    Group(Vec<Vec<Node>>),
    Repeat(Box<Node>, usize, usize),
}

fn class_hit(item: &ClassItem, c: char) -> bool {
    match *item {
        ClassItem::Range(a, b) => (a..=b).contains(&c),
        ClassItem::Digit(neg) => c.is_ascii_digit() != neg,
        ClassItem::Word(neg) => (c.is_alphanumeric() || c == '_') != neg,
        ClassItem::Space(neg) => c.is_whitespace() != neg,
    }
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    /// Groups open around `i`.
    depth: usize,
}

/// The deepest nesting of `(...)` a pattern may have (parsing, compiling
/// and dropping the tree recurse once per level).
const MAX_NESTING: usize = 100;

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn alt(&mut self) -> Result<Vec<Vec<Node>>, String> {
        let mut alts = vec![self.seq()?];
        while self.peek() == Some('|') {
            self.i += 1;
            alts.push(self.seq()?);
        }
        Ok(alts)
    }
    fn seq(&mut self) -> Result<Vec<Node>, String> {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom()?;
            out.push(self.quant(atom)?);
        }
        Ok(out)
    }
    fn number(&mut self) -> Option<usize> {
        let st = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.s[st..self.i].iter().collect::<String>().parse().ok()
    }
    fn quant(&mut self, atom: Node) -> Result<Node, String> {
        let (lo, hi) = match self.peek() {
            Some('*') => (0, usize::MAX),
            Some('+') => (1, usize::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let save = self.i;
                self.i += 1;
                let lo = self.number();
                let hi = if self.peek() == Some(',') {
                    self.i += 1;
                    self.number().unwrap_or(usize::MAX)
                } else {
                    lo.unwrap_or(0)
                };
                match (lo, self.peek()) {
                    (Some(lo), Some('}')) if lo <= hi => (lo, hi),
                    _ => {
                        self.i = save;
                        return Ok(atom);
                    }
                }
            }
            _ => return Ok(atom),
        };
        self.i += 1;
        if self.peek() == Some('?') {
            // Lazy quantifiers match the same whole texts.
            self.i += 1;
        }
        if matches!(atom, Node::Start | Node::End) {
            return Err("nothing to repeat".into());
        }
        Ok(Node::Repeat(Box::new(atom), lo, hi))
    }
    fn escape(&mut self) -> Result<Result<char, ClassItem>, String> {
        let c = self.peek().ok_or("trailing \\")?;
        self.i += 1;
        Ok(match c {
            'd' => Err(ClassItem::Digit(false)),
            'D' => Err(ClassItem::Digit(true)),
            'w' => Err(ClassItem::Word(false)),
            'W' => Err(ClassItem::Word(true)),
            's' => Err(ClassItem::Space(false)),
            'S' => Err(ClassItem::Space(true)),
            'n' => Ok('\n'),
            't' => Ok('\t'),
            'r' => Ok('\r'),
            c => Ok(c),
        })
    }
    fn atom(&mut self) -> Result<Node, String> {
        let c = self.peek().ok_or("unexpected end")?;
        self.i += 1;
        Ok(match c {
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '(' => {
                if self.s[self.i..].starts_with(&['?', ':']) {
                    self.i += 2;
                }
                self.depth += 1;
                if self.depth > MAX_NESTING {
                    return Err("groups nested too deeply".into());
                }
                let alts = self.alt()?;
                self.depth -= 1;
                if self.peek() != Some(')') {
                    return Err("missing )".into());
                }
                self.i += 1;
                Node::Group(alts)
            }
            '[' => {
                let neg = self.peek() == Some('^');
                if neg {
                    self.i += 1;
                }
                let mut items = Vec::new();
                let mut first = true;
                loop {
                    let c = self.peek().ok_or("missing ]")?;
                    if c == ']' && !first {
                        self.i += 1;
                        break;
                    }
                    first = false;
                    self.i += 1;
                    let lo = if c == '\\' {
                        match self.escape()? {
                            Ok(ch) => ch,
                            Err(item) => {
                                items.push(item);
                                continue;
                            }
                        }
                    } else {
                        c
                    };
                    if self.peek() == Some('-') && self.s.get(self.i + 1).is_some_and(|n| *n != ']')
                    {
                        self.i += 1;
                        let mut hi = self.peek().ok_or("missing ]")?;
                        self.i += 1;
                        if hi == '\\' {
                            hi = self.escape()?.map_err(|_| "bad range")?;
                        }
                        items.push(ClassItem::Range(lo, hi));
                    } else {
                        items.push(ClassItem::Range(lo, lo));
                    }
                }
                Node::Class(items, neg)
            }
            '\\' => match self.escape()? {
                Ok(ch) => Node::Char(ch),
                Err(item) => Node::Class(vec![item], false),
            },
            '*' | '+' | '?' => return Err("nothing to repeat".into()),
            c => Node::Char(c),
        })
    }
}

fn parse_regex(p: &str) -> Result<Vec<Vec<Node>>, String> {
    let chars: Vec<char> = p.chars().collect();
    let mut ps = Parser {
        s: &chars,
        i: 0,
        depth: 0,
    };
    let alts = ps.alt()?;
    if ps.i != chars.len() {
        return Err("unbalanced )".into());
    }
    Ok(alts)
}

// The pattern is compiled to a small program and run as a Pike VM (a set
// of threads advanced one character at a time): time O(text x program),
// no recursion, so a long text cannot overflow the stack and nested
// quantifiers cannot take exponential time.

#[derive(Clone, Debug)]
enum Inst {
    Char(char),
    Any,
    Class(Vec<ClassItem>, bool),
    Start,
    End,
    /// Continue at both (a thread each).
    Split(usize, usize),
    Jump(usize),
    Match,
}

/// The most instructions a pattern may compile to (`{m,n}` copies its
/// atom; this bounds the work per character).
const MAX_PROGRAM: usize = 10_000;

struct Compiler {
    prog: Vec<Inst>,
    /// Nodes compiled so far: an empty group repeated (`(){999999999}`)
    /// emits nothing, so the program size alone would not stop it.
    work: usize,
}

impl Compiler {
    fn emit(&mut self, i: Inst) -> Result<usize, String> {
        if self.prog.len() >= MAX_PROGRAM {
            return Err("pattern too large".into());
        }
        self.prog.push(i);
        Ok(self.prog.len() - 1)
    }
    fn patch_split(&mut self, at: usize, second: usize) {
        if let Inst::Split(_, b) = &mut self.prog[at] {
            *b = second;
        }
    }
    fn alts(&mut self, alts: &[Vec<Node>]) -> Result<(), String> {
        let mut jumps = Vec::new();
        for (k, a) in alts.iter().enumerate() {
            if k + 1 < alts.len() {
                let split = self.emit(Inst::Split(self.prog.len() + 1, 0))?;
                self.seq(a)?;
                jumps.push(self.emit(Inst::Jump(0))?);
                let next = self.prog.len();
                self.patch_split(split, next);
            } else {
                self.seq(a)?;
            }
        }
        let end = self.prog.len();
        for j in jumps {
            self.prog[j] = Inst::Jump(end);
        }
        Ok(())
    }
    fn seq(&mut self, seq: &[Node]) -> Result<(), String> {
        seq.iter().try_for_each(|n| self.node(n))
    }
    fn node(&mut self, n: &Node) -> Result<(), String> {
        self.work += 1;
        if self.work > 10 * MAX_PROGRAM {
            return Err("pattern too large".into());
        }
        match n {
            Node::Char(c) => self.emit(Inst::Char(*c)).map(drop),
            Node::Any => self.emit(Inst::Any).map(drop),
            Node::Class(items, neg) => self.emit(Inst::Class(items.clone(), *neg)).map(drop),
            Node::Start => self.emit(Inst::Start).map(drop),
            Node::End => self.emit(Inst::End).map(drop),
            Node::Group(alts) => self.alts(alts),
            Node::Repeat(inner, lo, hi) => {
                for _ in 0..*lo {
                    self.node(inner)?;
                }
                if *hi == usize::MAX {
                    let top = self.emit(Inst::Split(self.prog.len() + 1, 0))?;
                    self.node(inner)?;
                    self.emit(Inst::Jump(top))?;
                    let out = self.prog.len();
                    self.patch_split(top, out);
                } else {
                    let mut splits = Vec::new();
                    for _ in *lo..*hi {
                        splits.push(self.emit(Inst::Split(self.prog.len() + 1, 0))?);
                        self.node(inner)?;
                    }
                    let out = self.prog.len();
                    for s in splits {
                        self.patch_split(s, out);
                    }
                }
                Ok(())
            }
        }
    }
}

fn compile_regex(p: &str) -> Result<Vec<Inst>, String> {
    let alts = parse_regex(p)?;
    let mut c = Compiler {
        prog: Vec::new(),
        work: 0,
    };
    c.alts(&alts)?;
    c.emit(Inst::Match)?;
    Ok(c.prog)
}

/// Adds the thread at `pc` (and every thread its splits and jumps and
/// satisfied assertions lead to) to `list`, once per position (`seen`).
fn add_thread(
    prog: &[Inst],
    list: &mut Vec<usize>,
    seen: &mut [usize],
    stack: &mut Vec<usize>,
    pc: usize,
    pos: usize,
    len: usize,
) {
    stack.push(pc);
    while let Some(pc) = stack.pop() {
        if seen[pc] == pos {
            continue;
        }
        seen[pc] = pos;
        match prog[pc] {
            Inst::Jump(t) => stack.push(t),
            Inst::Split(a, b) => {
                stack.push(b);
                stack.push(a);
            }
            Inst::Start => {
                if pos == 0 {
                    stack.push(pc + 1);
                }
            }
            Inst::End => {
                if pos == len {
                    stack.push(pc + 1);
                }
            }
            _ => list.push(pc),
        }
    }
}

/// Whether the whole of `text` matches `pattern` (the dialect of the
/// module documentation); `Err` for a pattern that does not parse.
pub fn regex_match(pattern: &str, text: &str) -> Result<bool, String> {
    let prog = compile_regex(pattern)?;
    let t: Vec<char> = text.chars().collect();
    let len = t.len();
    let mut seen = vec![usize::MAX; prog.len()];
    let (mut cur, mut next, mut stack) = (Vec::new(), Vec::new(), Vec::new());
    add_thread(&prog, &mut cur, &mut seen, &mut stack, 0, 0, len);
    for (pos, &c) in t.iter().enumerate() {
        if cur.is_empty() {
            return Ok(false);
        }
        for &pc in &cur {
            let hit = match &prog[pc] {
                Inst::Char(x) => *x == c,
                Inst::Any => c != '\n',
                Inst::Class(items, neg) => items.iter().any(|i| class_hit(i, c)) != *neg,
                _ => false,
            };
            if hit {
                add_thread(
                    &prog,
                    &mut next,
                    &mut seen,
                    &mut stack,
                    pc + 1,
                    pos + 1,
                    len,
                );
            }
        }
        std::mem::swap(&mut cur, &mut next);
        next.clear();
    }
    Ok(cur.iter().any(|&pc| matches!(prog[pc], Inst::Match)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_nesting_is_an_error_not_a_stack_overflow() {
        let nest = |n: usize| format!("{}a{}", "(".repeat(n), ")".repeat(n));
        assert_eq!(regex_match(&nest(MAX_NESTING), "a"), Ok(true));
        assert!(regex_match(&nest(MAX_NESTING + 1), "a").is_err());
        assert!(regex_match(&nest(1_000_000), "a").is_err());
    }
}
