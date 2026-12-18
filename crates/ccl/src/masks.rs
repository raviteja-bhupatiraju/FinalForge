//! File-name masks (Lazarus `masks.pas`): `matches_mask("Report1.txt",
//! "report?.*")`, `matches_mask_list("main.rs", "*.rs;*.toml")`.
//!
//! A mask is matched against the whole name: `*` is any run of characters,
//! `?` exactly one, `[abc]` / `[a-z]` one of a set and `[!a-z]` one not in
//! it.  Matching ignores case unless asked otherwise; `*.*` matches every
//! name, with or without a dot, as on Windows.

/// One element of a parsed mask.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    Char(char),
    Any,
    Star,
    /// `[...]`: `(ranges, negated)`.
    Set(Vec<(char, char)>, bool),
}

/// A parsed mask (`TMask`), to match many names against.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    parts: Vec<Part>,
    case_sensitive: bool,
}

impl Mask {
    /// Parses `mask`; matching ignores case.
    pub fn new(mask: &str) -> Self {
        Self::with_case(mask, false)
    }
    /// Parses `mask`, matching with or without case.
    pub fn with_case(mask: &str, case_sensitive: bool) -> Self {
        let fold = |c: char| if case_sensitive { c } else { lower(c) };
        // `*.*` is "everything" (also names without an extension).
        let mask = if mask == "*.*" { "*" } else { mask };
        let mut parts = Vec::new();
        let chars: Vec<char> = mask.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '*' => {
                    if parts.last() != Some(&Part::Star) {
                        parts.push(Part::Star);
                    }
                }
                '?' => parts.push(Part::Any),
                '[' => match chars[i + 1..].iter().position(|c| *c == ']') {
                    // `[]` or an unclosed `[` is a literal bracket.
                    Some(end) if end > 0 => {
                        let body = &chars[i + 1..i + 1 + end];
                        let (negated, body) = match body.first() {
                            Some('!') if body.len() > 1 => (true, &body[1..]),
                            _ => (false, body),
                        };
                        let mut ranges = Vec::new();
                        let mut k = 0;
                        while k < body.len() {
                            if k + 2 < body.len() && body[k + 1] == '-' {
                                let (a, b) = (fold(body[k]), fold(body[k + 2]));
                                ranges.push((a.min(b), a.max(b)));
                                k += 3;
                            } else {
                                ranges.push((fold(body[k]), fold(body[k])));
                                k += 1;
                            }
                        }
                        parts.push(Part::Set(ranges, negated));
                        i += end + 1;
                    }
                    _ => parts.push(Part::Char('[')),
                },
                c => parts.push(Part::Char(fold(c))),
            }
            i += 1;
        }
        Mask {
            parts,
            case_sensitive,
        }
    }
    /// `Matches`: whether the whole of `name` fits the mask.
    pub fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = if self.case_sensitive {
            name.chars().collect()
        } else {
            name.chars().map(lower).collect()
        };
        // Greedy matching with one backtrack point (the last `*`): linear
        // in practice, never exponential.
        let (mut p, mut n) = (0, 0);
        let mut star: Option<(usize, usize)> = None;
        while n < name.len() {
            match self.parts.get(p) {
                Some(Part::Star) => {
                    star = Some((p, n));
                    p += 1;
                    continue;
                }
                Some(part) if one(part, name[n]) => {
                    p += 1;
                    n += 1;
                    continue;
                }
                _ => {}
            }
            match star {
                Some((sp, sn)) => {
                    p = sp + 1;
                    n = sn + 1;
                    star = Some((sp, sn + 1));
                }
                None => return false,
            }
        }
        self.parts[p..].iter().all(|x| *x == Part::Star)
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn one(part: &Part, c: char) -> bool {
    match part {
        Part::Char(x) => *x == c,
        Part::Any => true,
        Part::Star => false,
        Part::Set(ranges, negated) => {
            ranges.iter().any(|(a, b)| (*a..=*b).contains(&c)) != *negated
        }
    }
}

/// `MatchesMask`: whether `name` fits `mask` (case ignored).
pub fn matches_mask(name: &str, mask: &str) -> bool {
    Mask::new(mask).matches(name)
}

/// `MatchesMaskList`: whether `name` fits one of the `;`-separated masks
/// (`"*.rs;*.toml"`).  Blank masks are skipped; an empty list matches
/// nothing.
pub fn matches_mask_list(name: &str, masks: &str) -> bool {
    matches_mask_list_with(name, masks, ';', false)
}

/// [`matches_mask_list`] with another separator and case sensitivity.
pub fn matches_mask_list_with(
    name: &str,
    masks: &str,
    separator: char,
    case_sensitive: bool,
) -> bool {
    masks
        .split(separator)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .any(|m| Mask::with_case(m, case_sensitive).matches(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_sets_and_lists() {
        assert!(matches_mask("Report1.TXT", "report?.txt"));
        assert!(!matches_mask("Report12.txt", "report?.txt"));
        assert!(matches_mask("main.rs", "*.rs"));
        assert!(matches_mask("Makefile", "*.*"));
        assert!(matches_mask("a.b.c", "*.c"));
        assert!(!matches_mask("a.b.c", "*.b"));
        assert!(matches_mask("img7.png", "img[0-9].png"));
        assert!(!matches_mask("imgx.png", "img[0-9].png"));
        assert!(matches_mask("imgx.png", "img[!0-9].png"));
        assert!(matches_mask("aXbXc", "a*b*c"));
        assert!(matches_mask("", "*"));
        assert!(!matches_mask("x", ""));
        assert!(!Mask::with_case("Main.rs", true).matches("main.rs"));
        assert!(matches_mask_list("Cargo.toml", "*.rs;*.toml"));
        assert!(matches_mask_list("lib.rs", " *.rs ; *.toml "));
        assert!(!matches_mask_list("notes.md", "*.rs;*.toml"));
        assert!(!matches_mask_list("x", ""));
        assert!(matches_mask("[x", "[x"));
    }
}
