//! Compiled gettext `.mo` catalogs (feature `i18n-gettext`), with the
//! catalog's own plural rule (`Plural-Forms`).
//!
//! CCL reads the format itself: every table offset and length is checked
//! against the file, and the plural expression is parsed with a nesting
//! limit and evaluated with checked division, so a damaged or hostile file
//! is an error (or the English rule), never a panic.  Strings are UTF-8,
//! what `msgfmt` writes for a UTF-8 `.po`.

use std::collections::HashMap;

use super::catalog::{Catalog, fill};

/// A culture's `.mo` file.
pub struct MoCatalog {
    /// `(context, id)` -> the translation, or its plural forms.
    entries: HashMap<(String, String), Vec<String>>,
    /// The header's `plural=` rule (without one: "one" for 1, else other).
    plural: Option<Expr>,
}

impl std::fmt::Debug for MoCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MoCatalog")
    }
}

impl MoCatalog {
    /// Reads `.mo` data.
    pub fn parse(data: &[u8]) -> Result<MoCatalog, String> {
        let le = match data.get(..4) {
            Some([0xDE, 0x12, 0x04, 0x95]) => true,
            Some([0x95, 0x04, 0x12, 0xDE]) => false,
            _ => return Err("not a .mo file".into()),
        };
        let word = |at: usize| -> Option<usize> {
            let b: [u8; 4] = data.get(at..at.checked_add(4)?)?.try_into().ok()?;
            Some(if le {
                u32::from_le_bytes(b)
            } else {
                u32::from_be_bytes(b)
            } as usize)
        };
        let damaged = || "damaged .mo file".to_string();
        let (n, originals, translations) = match (word(8), word(12), word(16)) {
            (Some(n), Some(o), Some(t)) => (n, o, t),
            _ => return Err(damaged()),
        };
        // Each string takes 8 bytes in each table: a larger count is damage,
        // not a reason to allocate.
        if n > data.len() / 16 {
            return Err(damaged());
        }
        let string = |table: usize, i: usize| -> Option<&[u8]> {
            let at = table.checked_add(i.checked_mul(8)?)?;
            let (len, off) = (word(at)?, word(at.checked_add(4)?)?);
            data.get(off..off.checked_add(len)?)
        };
        let mut entries = HashMap::with_capacity(n);
        let mut plural = None;
        for i in 0..n {
            let (Some(key), Some(value)) = (string(originals, i), string(translations, i)) else {
                return Err(damaged());
            };
            let (key, value) = (String::from_utf8_lossy(key), String::from_utf8_lossy(value));
            // `context \x04 id \0 id_plural`.
            let (context, id) = key.split_once('\u{4}').unwrap_or(("", &key));
            let id = id.split('\0').next().unwrap_or_default();
            if id.is_empty() {
                if context.is_empty() {
                    plural = header_plural(&value);
                }
                continue;
            }
            let forms: Vec<String> = value.split('\0').map(str::to_string).collect();
            if forms.iter().any(|s| !s.is_empty()) {
                entries.insert((context.to_string(), id.to_string()), forms);
            }
        }
        Ok(MoCatalog { entries, plural })
    }
}

impl Catalog for MoCatalog {
    fn get(&self, context: Option<&str>, id: &str) -> Option<String> {
        let first = |c: &str| {
            self.entries
                .get(&(c.to_string(), id.to_string()))
                .and_then(|f| f.first())
                .filter(|s| !s.is_empty())
                .cloned()
        };
        context.and_then(first).or_else(|| first(""))
    }
    fn plural(&self, id: &str, plural: &str, n: i64) -> Option<String> {
        let _ = plural;
        let forms = self.entries.get(&(String::new(), id.to_string()))?;
        let i = match &self.plural {
            Some(e) => e.eval(n.unsigned_abs()).unwrap_or(u64::from(n != 1)),
            None => u64::from(n != 1),
        };
        let i = usize::try_from(i)
            .unwrap_or(usize::MAX)
            .min(forms.len() - 1);
        forms
            .get(i)
            .filter(|s| !s.is_empty())
            .map(|s| fill(s, &[("n", n.to_string())]))
    }
}

/// The `plural=` expression of the header's `Plural-Forms:` line.
fn header_plural(header: &str) -> Option<Expr> {
    let line = header
        .lines()
        .find_map(|l| l.trim().strip_prefix("Plural-Forms:"))?;
    let (_, rule) = line.split_once("plural=")?;
    let rule = rule.split(';').next().unwrap_or_default();
    parse_plural(rule)
}

// ---- the plural expression (C syntax: n, numbers, ! * / % + - < > <= >= == != && || ?:) ----

#[derive(Debug)]
enum Expr {
    N,
    Num(u64),
    Not(Box<Expr>),
    Bin(u8, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// Real rules are a few dozen characters; the limits keep parsing (and
/// evaluating, and dropping) a hostile one shallow.
const MAX_RULE_LEN: usize = 512;
const MAX_DEPTH: u32 = 32;

fn parse_plural(src: &str) -> Option<Expr> {
    if src.len() > MAX_RULE_LEN || !src.is_ascii() {
        return None;
    }
    let mut p = PluralParser {
        s: src.as_bytes(),
        i: 0,
        depth: 0,
    };
    let e = p.ternary()?;
    p.skip();
    (p.i == p.s.len()).then_some(e)
}

struct PluralParser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl PluralParser<'_> {
    fn skip(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    /// Takes `op` when it comes next (not the start of a longer operator).
    fn eat(&mut self, op: &str) -> bool {
        self.skip();
        let rest = &self.s[self.i..];
        let longer = op.len() == 1
            && matches!(
                (op, rest.get(1).copied()),
                ("<" | ">" | "!", Some(b'=')) | ("&", Some(b'&')) | ("|", Some(b'|'))
            );
        if rest.starts_with(op.as_bytes()) && !longer {
            self.i += op.len();
            true
        } else {
            false
        }
    }
    fn nest(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= MAX_DEPTH).then_some(())
    }
    fn ternary(&mut self) -> Option<Expr> {
        self.nest()?;
        let c = self.binary(0)?;
        let e = if self.eat("?") {
            let a = self.ternary()?;
            if !self.eat(":") {
                return None;
            }
            let b = self.ternary()?;
            Expr::If(Box::new(c), Box::new(a), Box::new(b))
        } else {
            c
        };
        self.depth -= 1;
        Some(e)
    }
    /// Binary operators by precedence level (lowest first).
    fn binary(&mut self, level: usize) -> Option<Expr> {
        const LEVELS: [&[(&str, u8)]; 6] = [
            &[("||", b'o')],
            &[("&&", b'a')],
            &[("==", b'='), ("!=", b'!')],
            &[("<=", b'l'), (">=", b'g'), ("<", b'<'), (">", b'>')],
            &[("+", b'+'), ("-", b'-')],
            &[("*", b'*'), ("/", b'/'), ("%", b'%')],
        ];
        let Some(ops) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        'more: loop {
            for &(text, op) in ops.iter() {
                if self.eat(text) {
                    let right = self.binary(level + 1)?;
                    left = Expr::Bin(op, Box::new(left), Box::new(right));
                    continue 'more;
                }
            }
            return Some(left);
        }
    }
    fn unary(&mut self) -> Option<Expr> {
        if self.eat("!") {
            self.nest()?;
            let e = Expr::Not(Box::new(self.unary()?));
            self.depth -= 1;
            return Some(e);
        }
        if self.eat("(") {
            let e = self.ternary()?;
            return self.eat(")").then_some(e);
        }
        self.skip();
        match self.s.get(self.i) {
            Some(b'n') => {
                self.i += 1;
                Some(Expr::N)
            }
            Some(d) if d.is_ascii_digit() => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[start..self.i])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Expr::Num)
            }
            _ => None,
        }
    }
}

impl Expr {
    /// The value for `n`; `None` on division by zero.
    fn eval(&self, n: u64) -> Option<u64> {
        Some(match self {
            Expr::N => n,
            Expr::Num(v) => *v,
            Expr::Not(e) => u64::from(e.eval(n)? == 0),
            Expr::If(c, a, b) => {
                if c.eval(n)? != 0 {
                    a.eval(n)?
                } else {
                    b.eval(n)?
                }
            }
            Expr::Bin(op, a, b) => {
                let x = a.eval(n)?;
                // `&&` and `||` short-circuit, as in C.
                match op {
                    b'a' if x == 0 => return Some(0),
                    b'o' if x != 0 => return Some(1),
                    _ => {}
                }
                let y = b.eval(n)?;
                match op {
                    b'a' | b'o' => u64::from(y != 0),
                    b'=' => u64::from(x == y),
                    b'!' => u64::from(x != y),
                    b'<' => u64::from(x < y),
                    b'>' => u64::from(x > y),
                    b'l' => u64::from(x <= y),
                    b'g' => u64::from(x >= y),
                    b'+' => x.wrapping_add(y),
                    b'-' => x.wrapping_sub(y),
                    b'*' => x.wrapping_mul(y),
                    b'/' => x.checked_div(y)?,
                    _ => x.checked_rem(y)?,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(s: &str, n: u64) -> Option<u64> {
        parse_plural(s)?.eval(n)
    }

    #[test]
    fn plural_rules_evaluate_like_c() {
        let pl = "n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2";
        assert_eq!(
            [1, 2, 5, 22, 112].map(|n| rule(pl, n)),
            [Some(0), Some(1), Some(2), Some(1), Some(2)]
        );
        assert_eq!(rule("n != 1", 1), Some(0));
        assert_eq!(rule("(n > 1)", 2), Some(1));
        assert_eq!(rule("!n", 0), Some(1));
    }

    #[test]
    fn hostile_rules_are_rejected_not_panics() {
        assert_eq!(rule("n%0", 3), None);
        assert_eq!(rule("n/0", 3), None);
        assert!(parse_plural("(").is_none());
        assert!(parse_plural("").is_none());
        assert!(parse_plural("ñ==1").is_none());
        assert!(parse_plural(&"!".repeat(200)).is_none());
        assert!(parse_plural(&format!("{}n{}", "(".repeat(100), ")".repeat(100))).is_none());
        assert!(parse_plural("n ? 1").is_none());
        assert!(parse_plural("n 1").is_none());
    }

    #[test]
    fn damaged_files_are_errors() {
        assert!(MoCatalog::parse(b"").is_err());
        assert!(
            MoCatalog::parse(&[
                0xDE, 0x12, 0x04, 0x95, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0
            ])
            .is_err()
        );
        // One string whose offset points past the end.
        let mut d = vec![
            0xDE, 0x12, 0x04, 0x95, 0, 0, 0, 0, 1, 0, 0, 0, 28, 0, 0, 0, 36, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0,
        ];
        d.extend([5, 0, 0, 0, 0xFF, 0xFF, 0, 0, 5, 0, 0, 0, 0xFF, 0xFF, 0, 0]);
        assert!(MoCatalog::parse(&d).is_err());
    }

    #[test]
    fn header_rule_picks_the_form() {
        // Header plus one plural entry, little-endian.
        let strings: [(&[u8], &[u8]); 2] = [
            (
                b"",
                b"Plural-Forms: nplurals=3; plural=n==1 ? 0 : n<5 ? 1 : 2;\n",
            ),
            (b"{n} file\0{n} files", b"A {n}\0B {n}\0C {n}"),
        ];
        let n = strings.len();
        let (orig, trans) = (28, 28 + 8 * n);
        let mut body = Vec::new();
        let mut tables = Vec::new();
        let base = 28 + 16 * n;
        for side in 0..2 {
            for (k, v) in &strings {
                let s = if side == 0 { *k } else { *v };
                tables.extend((s.len() as u32).to_le_bytes());
                tables.extend(((base + body.len()) as u32).to_le_bytes());
                body.extend_from_slice(s);
                body.push(0);
            }
        }
        let mut d = vec![0xDE, 0x12, 0x04, 0x95, 0, 0, 0, 0];
        for w in [n as u32, orig as u32, trans as u32, 0, 0] {
            d.extend(w.to_le_bytes());
        }
        d.extend(tables);
        d.extend(body);
        let c = MoCatalog::parse(&d).unwrap();
        assert_eq!(c.plural("{n} file", "{n} files", 1).as_deref(), Some("A 1"));
        assert_eq!(c.plural("{n} file", "{n} files", 3).as_deref(), Some("B 3"));
        assert_eq!(c.plural("{n} file", "{n} files", 7).as_deref(), Some("C 7"));
    }
}
