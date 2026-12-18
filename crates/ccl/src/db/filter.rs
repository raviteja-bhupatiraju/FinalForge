//! `Filter` expressions, as Delphi's datasets take them:
//! `(country = 'NO') and not (age < 18)`, `name like 'A%'`,
//! `name = 'Gr*'` (a partial match, unless `foNoPartialCompare`),
//! `price is not null`, `id in (1, 2, 3)`.  Field names are bare,
//! `[in brackets]` or `"quoted"`; literals are `'text'`, numbers, `True`,
//! `False` and `NULL`.  Also used by `FindFirst`/`FindNext` and a field's
//! `CustomConstraint`.

use std::cmp::Ordering;

use super::{Field, FieldValue};

crate::ccl_enum! {
    /// `TFilterOption`.
    pub enum FilterOption {
        CaseInsensitive => "foCaseInsensitive",
        NoPartialCompare => "foNoPartialCompare",
    }
}
pub type FilterOptions = crate::types::EnumSet<FilterOption>;

/// A comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A parsed filter: fields are indices into the dataset's fields.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Field(usize),
    Lit(FieldValue),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Cmp(CmpOp, Box<Expr>, Box<Expr>),
    /// `x like 'pattern'` (`%` any run, `_` one character); negated.
    Like(Box<Expr>, Box<Expr>, bool),
    /// `x is null`; negated (`is not null`).
    IsNull(Box<Expr>, bool),
    /// `x in (a, b)`; negated.
    In(Box<Expr>, Vec<Expr>, bool),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
}

fn lex(text: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '\'' {
            let mut s = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None => return Err("a text has no closing quote".into()),
                    Some('\'') if c.get(i + 1) == Some(&'\'') => {
                        s.push('\'');
                        i += 2;
                    }
                    Some('\'') => {
                        i += 1;
                        break;
                    }
                    Some(x) => {
                        s.push(*x);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(s));
        } else if ch == '[' || ch == '"' {
            let close = if ch == '[' { ']' } else { '"' };
            let start = i + 1;
            let end = c[start..]
                .iter()
                .position(|x| *x == close)
                .ok_or("a field name has no closing bracket")?
                + start;
            out.push(Tok::Ident(c[start..end].iter().collect()));
            i = end + 1;
        } else if ch.is_ascii_digit()
            || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
            || (ch == '-'
                && c.get(i + 1)
                    .is_some_and(|d| d.is_ascii_digit() || *d == '.')
                && !matches!(
                    out.last(),
                    Some(Tok::Ident(_) | Tok::Str(_) | Tok::Num(_) | Tok::RParen)
                ))
        {
            let start = i;
            i += 1;
            while i < c.len()
                && (c[i].is_ascii_digit()
                    || c[i] == '.'
                    || c[i] == 'e'
                    || c[i] == 'E'
                    || ((c[i] == '-' || c[i] == '+') && matches!(c[i - 1], 'e' | 'E')))
            {
                i += 1;
            }
            out.push(Tok::Num(c[start..i].iter().collect()));
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            let op = match two.as_str() {
                "<>" => Some("<>"),
                "!=" => Some("<>"),
                "<=" => Some("<="),
                ">=" => Some(">="),
                _ => None,
            };
            if let Some(op) = op {
                out.push(Tok::Op(op));
                i += 2;
                continue;
            }
            out.push(match ch {
                '=' => Tok::Op("="),
                '<' => Tok::Op("<"),
                '>' => Tok::Op(">"),
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                ',' => Tok::Comma,
                _ => return Err(format!("unexpected '{ch}'")),
            });
            i += 1;
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: Vec<Tok>,
    at: usize,
    fields: &'a [Field],
    /// Parentheses and `not`s open: bounded, so a filter of `((((...`
    /// cannot overflow the stack.
    depth: usize,
}

/// The deepest nesting of parentheses and `not`s a filter may have.
const MAX_DEPTH: usize = 200;

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn keyword(&self, k: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(w)) if w.eq_ignore_ascii_case(k))
    }
    fn eat_keyword(&mut self, k: &str) -> bool {
        let yes = self.keyword(k);
        self.at += usize::from(yes);
        yes
    }
    fn expect(&mut self, t: Tok) -> Result<(), String> {
        if self.peek() == Some(&t) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!("expected {t:?}"))
        }
    }
    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.eat_keyword("or") {
            e = Expr::Or(Box::new(e), Box::new(self.and()?));
        }
        Ok(e)
    }
    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.not()?;
        while self.eat_keyword("and") {
            e = Expr::And(Box::new(e), Box::new(self.not()?));
        }
        Ok(e)
    }
    fn not(&mut self) -> Result<Expr, String> {
        if self.eat_keyword("not") {
            let e = self.nested(Self::not)?;
            return Ok(Expr::Not(Box::new(e)));
        }
        self.cmp()
    }
    /// `parse` one level deeper.
    fn nested(&mut self, parse: fn(&mut Self) -> Result<Expr, String>) -> Result<Expr, String> {
        if self.depth >= MAX_DEPTH {
            return Err("the filter is nested too deeply".into());
        }
        self.depth += 1;
        let r = parse(self);
        self.depth -= 1;
        r
    }
    fn cmp(&mut self) -> Result<Expr, String> {
        let left = self.operand()?;
        if self.eat_keyword("is") {
            let negated = self.eat_keyword("not");
            if !self.eat_keyword("null") {
                return Err("expected NULL after IS".into());
            }
            return Ok(Expr::IsNull(Box::new(left), negated));
        }
        let negated = self.eat_keyword("not");
        if self.eat_keyword("like") {
            return Ok(Expr::Like(
                Box::new(left),
                Box::new(self.operand()?),
                negated,
            ));
        }
        if self.eat_keyword("in") {
            self.expect(Tok::LParen)?;
            let mut items = vec![self.operand()?];
            while self.peek() == Some(&Tok::Comma) {
                self.at += 1;
                items.push(self.operand()?);
            }
            self.expect(Tok::RParen)?;
            return Ok(Expr::In(Box::new(left), items, negated));
        }
        if negated {
            return Err("expected LIKE or IN after NOT".into());
        }
        let op = match self.peek() {
            Some(Tok::Op(o)) => match *o {
                "=" => CmpOp::Eq,
                "<>" => CmpOp::Ne,
                "<" => CmpOp::Lt,
                "<=" => CmpOp::Le,
                ">" => CmpOp::Gt,
                _ => CmpOp::Ge,
            },
            _ => return Ok(left),
        };
        self.at += 1;
        Ok(Expr::Cmp(op, Box::new(left), Box::new(self.operand()?)))
    }
    fn operand(&mut self) -> Result<Expr, String> {
        let t = self.peek().cloned().ok_or("the filter ends too soon")?;
        self.at += 1;
        Ok(match t {
            Tok::LParen => {
                let e = self.nested(Self::or)?;
                self.expect(Tok::RParen)?;
                e
            }
            Tok::Str(s) => Expr::Lit(FieldValue::Text(s)),
            Tok::Num(n) => Expr::Lit(
                n.parse::<i64>()
                    .map(FieldValue::Integer)
                    .or_else(|_| n.parse::<f64>().map(FieldValue::Float))
                    .map_err(|_| format!("'{n}' is not a number"))?,
            ),
            Tok::Ident(w) if w.eq_ignore_ascii_case("true") => Expr::Lit(FieldValue::Boolean(true)),
            Tok::Ident(w) if w.eq_ignore_ascii_case("false") => {
                Expr::Lit(FieldValue::Boolean(false))
            }
            Tok::Ident(w) if w.eq_ignore_ascii_case("null") => Expr::Lit(FieldValue::Null),
            Tok::Ident(w) => Expr::Field(
                self.fields
                    .iter()
                    .position(|f| f.name.eq_ignore_ascii_case(&w))
                    .ok_or_else(|| format!("there is no field {w}"))?,
            ),
            t => return Err(format!("unexpected {t:?}")),
        })
    }
}

/// Parses `text` over `fields`.
pub fn parse(text: &str, fields: &[Field]) -> Result<Expr, String> {
    let mut p = Parser {
        toks: lex(text)?,
        at: 0,
        fields,
        depth: 0,
    };
    let e = p.or()?;
    if p.at < p.toks.len() {
        return Err(format!("unexpected {:?}", p.toks[p.at]));
    }
    Ok(e)
}

/// The number in `v`, if it is one (or text that reads as one).
fn number(v: &FieldValue) -> Option<f64> {
    match v {
        FieldValue::Integer(i) => Some(*i as f64),
        FieldValue::Float(f) => Some(*f),
        FieldValue::Text(t) => t.trim().parse().ok(),
        #[cfg(feature = "db-decimal")]
        FieldValue::Decimal(d) => Some(d.to_f64()),
        _ => None,
    }
}

/// Two values one of which is a decimal, as decimals (an integer, a float
/// by its shortest text, or text that reads as a number): compared exactly.
#[cfg(feature = "db-decimal")]
fn decimal_pair(
    a: &FieldValue,
    b: &FieldValue,
) -> Option<(crate::db::Decimal, crate::db::Decimal)> {
    let as_decimal = |v: &FieldValue| match v {
        FieldValue::Decimal(d) => Some(*d),
        FieldValue::Integer(i) => Some(crate::db::Decimal::from_i64(*i)),
        FieldValue::Float(f) => crate::db::Decimal::from_f64(*f),
        FieldValue::Text(t) => crate::db::Decimal::parse(t).ok(),
        _ => None,
    };
    if !matches!(a, FieldValue::Decimal(_)) && !matches!(b, FieldValue::Decimal(_)) {
        return None;
    }
    Some((as_decimal(a)?, as_decimal(b)?))
}

/// Two values one of which is a date, time, timestamp or GUID, compared as
/// such (the other may be text that reads as one: `hired > '2020-01-01'`).
#[cfg(feature = "db-datetime")]
fn temporal_compare(a: &FieldValue, b: &FieldValue) -> Option<Ordering> {
    use crate::db::temporal::{Guid, Time, Timestamp};
    // Moments, as microseconds since 1970 in UTC (a date is its midnight, a
    // date and time with no zone is taken as UTC).
    let moment = |v: &FieldValue, other_is_moment: bool| -> Option<i64> {
        match v {
            FieldValue::Date(d) => Some(d.midnight().0),
            FieldValue::DateTime(d) => Some(d.0),
            FieldValue::Timestamp(t) => Some(t.micros),
            FieldValue::Text(t) if other_is_moment => Timestamp::parse(t).ok().map(|t| t.micros),
            _ => None,
        }
    };
    let is_moment = |v: &FieldValue| {
        matches!(
            v,
            FieldValue::Date(_) | FieldValue::DateTime(_) | FieldValue::Timestamp(_)
        )
    };
    if is_moment(a) || is_moment(b) {
        return Some(moment(a, is_moment(b))?.cmp(&moment(b, is_moment(a))?));
    }
    match (a, b) {
        (FieldValue::Time(x), FieldValue::Time(y)) => Some(x.cmp(y)),
        (FieldValue::Time(x), FieldValue::Text(t)) => Time::parse(t).ok().map(|y| x.cmp(&y)),
        (FieldValue::Text(t), FieldValue::Time(y)) => Time::parse(t).ok().map(|x| x.cmp(y)),
        (FieldValue::Guid(x), FieldValue::Guid(y)) => Some(x.cmp(y)),
        (FieldValue::Guid(x), FieldValue::Text(t)) => Guid::parse(t).ok().map(|y| x.cmp(&y)),
        (FieldValue::Text(t), FieldValue::Guid(y)) => Guid::parse(t).ok().map(|x| x.cmp(y)),
        _ => None,
    }
}

/// Orders two values the way a sort or a filter compares them: `NULL`
/// first, numbers as numbers, text by `case_insensitive`.
pub fn compare(a: &FieldValue, b: &FieldValue, case_insensitive: bool) -> Ordering {
    use FieldValue::*;
    #[cfg(feature = "db-decimal")]
    if let Some((x, y)) = decimal_pair(a, b) {
        return x.cmp(&y);
    }
    #[cfg(feature = "db-datetime")]
    if let Some(o) = temporal_compare(a, b) {
        return o;
    }
    match (a, b) {
        (Null, Null) => Ordering::Equal,
        (Null, _) => Ordering::Less,
        (_, Null) => Ordering::Greater,
        (Boolean(x), Boolean(y)) => x.cmp(y),
        (Integer(x), Integer(y)) => x.cmp(y),
        (Text(x), Text(y)) => {
            if case_insensitive {
                x.to_lowercase().cmp(&y.to_lowercase())
            } else {
                x.cmp(y)
            }
        }
        _ => match (number(a), number(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            _ => {
                let (x, y) = (a.display(), b.display());
                if case_insensitive {
                    x.to_lowercase().cmp(&y.to_lowercase())
                } else {
                    x.cmp(&y)
                }
            }
        },
    }
}

/// [`compare`] made a total order, for sorting: values of different kinds
/// order by kind (`NULL`, numbers, booleans, text, moments, times, GUIDs,
/// BLOBs) instead of being coerced.  Coercing text that reads as a number
/// is not transitive (`2 < '10' < '1a' < 2`), and the standard sort may
/// panic on a comparison that is not a total order: a column of mixed
/// types (SQLite's are dynamic) must still sort.
pub fn sort_compare(a: &FieldValue, b: &FieldValue, case_insensitive: bool) -> Ordering {
    use FieldValue::*;
    let rank = |v: &FieldValue| -> u8 {
        match v {
            Null => 0,
            Integer(_) | Float(_) => 1,
            #[cfg(feature = "db-decimal")]
            Decimal(_) => 1,
            Boolean(_) => 2,
            Text(_) => 3,
            #[cfg(feature = "db-datetime")]
            Date(_) | DateTime(_) | Timestamp(_) => 4,
            #[cfg(feature = "db-datetime")]
            Time(_) => 5,
            #[cfg(feature = "db-datetime")]
            Guid(_) => 6,
            Blob(_) => 7,
        }
    };
    match rank(a).cmp(&rank(b)) {
        Ordering::Equal => compare(a, b, case_insensitive),
        o => o,
    }
}

/// SQL `LIKE`: `%` any run of characters, `_` one.
pub fn like(text: &str, pattern: &str, case_insensitive: bool) -> bool {
    let (t, p): (Vec<char>, Vec<char>) = if case_insensitive {
        (
            text.to_lowercase().chars().collect(),
            pattern.to_lowercase().chars().collect(),
        )
    } else {
        (text.chars().collect(), pattern.chars().collect())
    };
    // Iterative wildcard match with backtracking to the last `%`.
    let (mut ti, mut pi, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '_' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '%' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '%')
}

impl Expr {
    /// The expression's value for a record (`value(i)`: field `i`);
    /// `NULL` when unknown.
    pub fn eval(&self, value: &dyn Fn(usize) -> FieldValue, options: FilterOptions) -> FieldValue {
        let ci = options.contains(FilterOption::CaseInsensitive);
        let truth = |e: &Expr| e.eval(value, options);
        match self {
            Expr::Field(i) => value(*i),
            Expr::Lit(v) => v.clone(),
            Expr::Not(e) => match truth(e) {
                FieldValue::Boolean(b) => FieldValue::Boolean(!b),
                _ => FieldValue::Null,
            },
            Expr::And(a, b) => match (truth(a), truth(b)) {
                (FieldValue::Boolean(false), _) | (_, FieldValue::Boolean(false)) => {
                    FieldValue::Boolean(false)
                }
                (FieldValue::Boolean(true), FieldValue::Boolean(true)) => FieldValue::Boolean(true),
                _ => FieldValue::Null,
            },
            Expr::Or(a, b) => match (truth(a), truth(b)) {
                (FieldValue::Boolean(true), _) | (_, FieldValue::Boolean(true)) => {
                    FieldValue::Boolean(true)
                }
                (FieldValue::Boolean(false), FieldValue::Boolean(false)) => {
                    FieldValue::Boolean(false)
                }
                _ => FieldValue::Null,
            },
            Expr::Cmp(op, a, b) => {
                let (x, y) = (truth(a), truth(b));
                if x.is_null() || y.is_null() {
                    return FieldValue::Null;
                }
                // `name = 'Gr*'`: a partial (prefix) match.
                if let (CmpOp::Eq | CmpOp::Ne, FieldValue::Text(pat)) = (op, &y)
                    && pat.ends_with('*')
                    && !options.contains(FilterOption::NoPartialCompare)
                {
                    let prefix = &pat[..pat.len() - 1];
                    let text = x.display();
                    let hit = if ci {
                        text.to_lowercase().starts_with(&prefix.to_lowercase())
                    } else {
                        text.starts_with(prefix)
                    };
                    return FieldValue::Boolean(hit == (*op == CmpOp::Eq));
                }
                let o = compare(&x, &y, ci);
                FieldValue::Boolean(match op {
                    CmpOp::Eq => o == Ordering::Equal,
                    CmpOp::Ne => o != Ordering::Equal,
                    CmpOp::Lt => o == Ordering::Less,
                    CmpOp::Le => o != Ordering::Greater,
                    CmpOp::Gt => o == Ordering::Greater,
                    CmpOp::Ge => o != Ordering::Less,
                })
            }
            Expr::Like(a, p, negated) => {
                let (x, p) = (truth(a), truth(p));
                if x.is_null() || p.is_null() {
                    return FieldValue::Null;
                }
                FieldValue::Boolean(like(&x.display(), &p.display(), ci) != *negated)
            }
            Expr::IsNull(a, negated) => FieldValue::Boolean(truth(a).is_null() != *negated),
            Expr::In(a, items, negated) => {
                let x = truth(a);
                if x.is_null() {
                    return FieldValue::Null;
                }
                let hit = items
                    .iter()
                    .any(|i| compare(&x, &truth(i), ci) == Ordering::Equal);
                FieldValue::Boolean(hit != *negated)
            }
        }
    }

    /// Whether a record passes (`NULL` does not).
    pub fn accepts(&self, value: &dyn Fn(usize) -> FieldValue, options: FilterOptions) -> bool {
        self.eval(value, options) == FieldValue::Boolean(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::FieldKind;

    fn fields() -> Vec<Field> {
        vec![
            Field::new("name", FieldKind::Text),
            Field::new("age", FieldKind::Integer),
            Field::new("Home Town", FieldKind::Text),
            Field::new("ok", FieldKind::Boolean),
        ]
    }

    fn test(text: &str, row: &[FieldValue], options: FilterOptions) -> bool {
        let e = parse(text, &fields()).unwrap();
        e.accepts(&|i| row[i].clone(), options)
    }

    #[test]
    fn filters_evaluate() {
        use FieldValue::*;
        let ada = [
            Text("Ada".into()),
            Integer(36),
            Text("London".into()),
            Boolean(true),
        ];
        let none = FilterOptions::empty();
        assert!(test("age > 30", &ada, none));
        assert!(test("age >= 36 and name = 'Ada'", &ada, none));
        assert!(!test("not (age >= 36)", &ada, none));
        assert!(test(
            "name = 'ada' or age < 0",
            &ada,
            FilterOptions::of(&[FilterOption::CaseInsensitive])
        ));
        assert!(!test("name = 'ada'", &ada, none));
        assert!(test("name = 'A*'", &ada, none));
        assert!(!test(
            "name = 'A*'",
            &ada,
            FilterOptions::of(&[FilterOption::NoPartialCompare])
        ));
        assert!(test("[Home Town] like 'Lon%'", &ada, none));
        assert!(test("name not like '_x%'", &ada, none));
        assert!(test("age in (1, 36, -2)", &ada, none));
        assert!(test("ok = true and age <> 35.5", &ada, none));
        assert!(
            test("age = '36'", &ada, none),
            "text that reads as a number"
        );
        let null = [Null, Null, Null, Null];
        assert!(test("age is null", &null, none));
        assert!(!test("age > 1", &null, none));
        assert!(!test("not (age > 1)", &null, none), "unknown stays unknown");
        assert!(parse("nope = 1", &fields()).is_err());
        assert!(parse("age = 'x", &fields()).is_err());
        assert!(parse("age = 1 1", &fields()).is_err());
        assert!(
            parse(
                &format!("{}age = 1{}", "(".repeat(100_000), ")".repeat(100_000)),
                &fields()
            )
            .unwrap_err()
            .contains("deeply")
        );
        assert!(parse(&format!("{}age = 1", "not ".repeat(100_000)), &fields()).is_err());
        assert!(
            parse(
                &format!("{}age = 1{}", "(".repeat(50), ")".repeat(50)),
                &fields()
            )
            .is_ok()
        );
    }

    #[test]
    fn sorting_mixed_kinds_is_a_total_order() {
        use FieldValue::*;
        let (two, ten, one_a) = (Integer(2), Text("10".into()), Text("1a".into()));
        // `compare` coerces and goes round in a circle; the sort order does not.
        let lt = |a: &FieldValue, b: &FieldValue| sort_compare(a, b, false) == Ordering::Less;
        assert!(lt(&two, &ten) && lt(&ten, &one_a) && lt(&two, &one_a));
        let mut v = vec![
            Text("b".into()),
            Integer(3),
            Null,
            Float(1.5),
            Text("10".into()),
            Boolean(true),
            Integer(-1),
        ];
        v.sort_by(|a, b| sort_compare(a, b, true));
        assert_eq!(
            v,
            [
                Null,
                Integer(-1),
                Float(1.5),
                Integer(3),
                Boolean(true),
                Text("10".into()),
                Text("b".into())
            ]
        );
    }

    #[test]
    fn like_patterns() {
        assert!(like("abcabd", "%abd", false));
        assert!(like("abc", "a_c", false));
        assert!(!like("abc", "a_", false));
        assert!(like("ABC", "a%", true));
        assert!(like("", "%", false));
    }
}
