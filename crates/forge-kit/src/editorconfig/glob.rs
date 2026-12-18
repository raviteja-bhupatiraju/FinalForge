//! EditorConfig section globs, matched by hand (the format's globs differ
//! from shell and `.gitignore` globs):
//!
//! | Pattern | Matches |
//! | --- | --- |
//! | `*` | any string of characters except `/` |
//! | `**` | any string of characters |
//! | `?` | any single character except `/` |
//! | `[seq]` / `[!seq]` | one character of / not of `seq` (`a-z` ranges); a bracket holding a `/` is literal text |
//! | `{s1,s2,s3}` | any of the comma separated strings (they nest and may hold globs) |
//! | `{n1..n2}` | any integer between the two numbers (signed) |
//! | `\x` | the character `x` |
//!
//! A pattern without a `/` matches at every directory level below the
//! `.editorconfig`; one with a `/` is anchored at that file's directory
//! (a leading `/` is allowed and means the same).  `/**/` also matches a
//! single `/`, so `src/**/mod.rs` finds `src/mod.rs`.  Matching is case
//! sensitive on every system.

use std::collections::HashSet;

/// One element of a flat (alternative-free) pattern.
#[derive(Clone, Debug, PartialEq)]
enum Node {
    Lit(char),
    /// `?`
    Any,
    /// `*`
    Star,
    /// `**`
    StarStar,
    /// The `**/` of `/**/`: zero or more whole directory levels, so it
    /// is empty or ends with a `/`.
    Dirs,
    Class {
        negated: bool,
        items: Vec<(char, char)>,
    },
    Range(i64, i64),
}

/// A compiled section pattern.
#[derive(Clone, Debug)]
pub struct Glob {
    /// The flat patterns the braces expanded to; any matching is a match.
    alts: Vec<Vec<Node>>,
}

/// More alternatives than this and the pattern is dropped (it would
/// take longer to match than any section is worth).
const MAX_ALTERNATIVES: usize = 4096;

impl Glob {
    /// Compiles the text between a section's brackets.  `None`: the
    /// pattern is empty or expands to too many alternatives.
    pub fn new(pattern: &str) -> Option<Glob> {
        if pattern.is_empty() {
            return None;
        }
        let chars: Vec<char> = pattern.chars().collect();
        let (anchored, body) = match chars.split_first() {
            Some(('/', rest)) => (true, rest.to_vec()),
            _ => (chars.contains(&'/'), chars),
        };
        let mut alts = expand(&body)?;
        // The text is matched with a `/` in front: an anchored pattern
        // starts with it, any other starts with `**/`.
        for alt in &mut alts {
            let mut full = if anchored {
                vec![Node::Lit('/')]
            } else {
                vec![Node::StarStar, Node::Lit('/')]
            };
            full.append(alt);
            *alt = full;
        }
        Some(Glob { alts })
    }

    /// Whether the file at `rel` (relative to the `.editorconfig`'s
    /// directory, `/` separated) matches.
    pub fn is_match(&self, rel: &str) -> bool {
        let text: Vec<char> = std::iter::once('/').chain(rel.chars()).collect();
        self.alts.iter().any(|p| matches(p, &text))
    }
}

/// The flat patterns of `chars`: braces multiply.
fn expand(chars: &[char]) -> Option<Vec<Vec<Node>>> {
    let mut out: Vec<Vec<Node>> = vec![Vec::new()];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // What this step appends: several alternatives, or one node.
        let mut choices: Option<Vec<Vec<Node>>> = None;
        let mut node: Option<Node> = None;
        match c {
            '\\' if i + 1 < chars.len() => {
                node = Some(Node::Lit(chars[i + 1]));
                i += 1;
            }
            '?' => node = Some(Node::Any),
            '*' => {
                if chars.get(i + 1) == Some(&'*') {
                    // `/**/`: the directory levels in between may be none.
                    let dirs = (i == 0 || (chars[i - 1] == '/' && !is_escaped(chars, i - 1)))
                        && chars.get(i + 2) == Some(&'/');
                    i += 1;
                    if dirs {
                        // The `/` after is part of the node.
                        i += 1;
                        node = Some(Node::Dirs);
                    } else {
                        node = Some(Node::StarStar);
                    }
                    while chars.get(i + 1) == Some(&'*') {
                        i += 1;
                    }
                } else {
                    node = Some(Node::Star);
                }
            }
            '[' => {
                if let Some((class, end)) = parse_class(chars, i) {
                    node = Some(class);
                    i = end;
                } else {
                    node = Some(Node::Lit('['));
                }
            }
            '{' => match find_close(chars, i) {
                Some(close) => {
                    let inner = &chars[i + 1..close];
                    let parts = split_top_level(inner);
                    if parts.len() > 1 {
                        let mut all = Vec::new();
                        for p in parts {
                            all.extend(expand(p)?);
                            if all.len() > MAX_ALTERNATIVES {
                                return None;
                            }
                        }
                        choices = Some(all);
                    } else if let Some((lo, hi)) = parse_range(inner) {
                        node = Some(Node::Range(lo.min(hi), lo.max(hi)));
                    } else {
                        // A single choice: the braces are text.
                        let mut all = Vec::new();
                        for mut e in expand(inner)? {
                            e.insert(0, Node::Lit('{'));
                            e.push(Node::Lit('}'));
                            all.push(e);
                        }
                        choices = Some(all);
                    }
                    i = close;
                }
                None => node = Some(Node::Lit('{')),
            },
            other => node = Some(Node::Lit(other)),
        }
        i += 1;
        match (node, choices) {
            (Some(n), _) => {
                for o in &mut out {
                    o.push(n.clone());
                }
            }
            (None, Some(ch)) => {
                if out.len().saturating_mul(ch.len()) > MAX_ALTERNATIVES {
                    return None;
                }
                let mut next = Vec::with_capacity(out.len() * ch.len());
                for o in &out {
                    for c in &ch {
                        let mut v = o.clone();
                        v.extend(c.iter().cloned());
                        next.push(v);
                    }
                }
                out = next;
            }
            (None, None) => {}
        }
    }
    Some(out)
}

/// Whether `chars[i]` is preceded by an odd number of backslashes.
fn is_escaped(chars: &[char], i: usize) -> bool {
    chars[..i].iter().rev().take_while(|c| **c == '\\').count() % 2 == 1
}

/// The `}` that closes the `{` at `open`, if any.
fn find_close(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `inner` split at the commas that are not nested or escaped.
fn split_top_level(inner: &[char]) -> Vec<&[char]> {
    let mut parts = Vec::new();
    let (mut depth, mut start, mut i) = (0usize, 0, 0);
    while i < inner.len() {
        match inner[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&inner[start..]);
    parts
}

/// `n1..n2` (integers, `-` allowed).
fn parse_range(inner: &[char]) -> Option<(i64, i64)> {
    let s: String = inner.iter().collect();
    let (a, b) = s.split_once("..")?;
    let num = |t: &str| {
        let digits = t.strip_prefix('-').unwrap_or(t);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse::<i64>().ok()
    };
    Some((num(a)?, num(b)?))
}

/// The class starting at `chars[open] == '['` and the index of its `]`.
/// `None`: not a class (unterminated, empty, or holding a `/`).
fn parse_class(chars: &[char], open: usize) -> Option<(Node, usize)> {
    let mut i = open + 1;
    let negated = chars.get(i) == Some(&'!');
    if negated {
        i += 1;
    }
    let first = i;
    let mut items: Vec<(char, char)> = Vec::new();
    loop {
        let c = *chars.get(i)?;
        if c == ']' && i > first {
            break;
        }
        if c == '/' {
            return None;
        }
        let lo = if c == '\\' {
            i += 1;
            *chars.get(i)?
        } else {
            c
        };
        // A range `a-z` (the `-` last or first is a plain dash).
        if chars.get(i + 1) == Some(&'-')
            && chars.get(i + 2).is_some_and(|n| *n != ']')
            && chars[i + 2] != '/'
        {
            let mut hi = chars[i + 2];
            let mut next = i + 3;
            if hi == '\\' {
                hi = *chars.get(i + 3)?;
                next = i + 4;
            }
            items.push((lo, hi));
            i = next;
        } else {
            items.push((lo, lo));
            i += 1;
        }
    }
    Some((Node::Class { negated, items }, i))
}

/// Whether `pat` matches all of `text` (memoized backtracking: the
/// failed `(pattern, text)` positions are remembered).
fn matches(pat: &[Node], text: &[char]) -> bool {
    fn go(
        pat: &[Node],
        text: &[char],
        p: usize,
        t: usize,
        dead: &mut HashSet<(usize, usize)>,
    ) -> bool {
        if p == pat.len() {
            return t == text.len();
        }
        if dead.contains(&(p, t)) {
            return false;
        }
        let ok = match &pat[p] {
            Node::Lit(c) => text.get(t) == Some(c) && go(pat, text, p + 1, t + 1, dead),
            Node::Any => {
                text.get(t).is_some_and(|c| *c != '/') && go(pat, text, p + 1, t + 1, dead)
            }
            Node::Star => {
                let mut k = t;
                loop {
                    if go(pat, text, p + 1, k, dead) {
                        break true;
                    }
                    if k < text.len() && text[k] != '/' {
                        k += 1;
                    } else {
                        break false;
                    }
                }
            }
            Node::StarStar => (t..=text.len()).any(|k| go(pat, text, p + 1, k, dead)),
            Node::Dirs => (t..=text.len())
                .filter(|k| *k == t || text[*k - 1] == '/')
                .any(|k| go(pat, text, p + 1, k, dead)),
            Node::Class { negated, items } => text.get(t).is_some_and(|c| {
                *c != '/'
                    && (items.iter().any(|(lo, hi)| lo <= c && c <= hi) != *negated)
                    && go(pat, text, p + 1, t + 1, dead)
            }),
            Node::Range(lo, hi) => {
                // An optional `-`, then digits; every length that fits.
                let mut k = t;
                if text.get(k) == Some(&'-') {
                    k += 1;
                }
                let digits_from = k;
                while text.get(k).is_some_and(char::is_ascii_digit) {
                    k += 1;
                }
                (digits_from + 1..=k).rev().any(|end| {
                    let s: String = text[t..end].iter().collect();
                    s.parse::<i64>().is_ok_and(|n| *lo <= n && n <= *hi)
                        && go(pat, text, p + 1, end, dead)
                })
            }
        };
        if !ok {
            dead.insert((p, t));
        }
        ok
    }
    go(pat, text, 0, 0, &mut HashSet::new())
}
