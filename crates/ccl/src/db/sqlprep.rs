//! SQL preprocessing, as FireDAC's (CCL's `db-macros` feature): a query's
//! macros (`&name` with its `DataType`, `!name` as written) and escape
//! sequences, turned into the engine's own SQL before the statement runs.
//!
//! Escape sequences (outside quotes and comments):
//! - `{fn NAME(args)}`: a function under its engine's name (`CONCAT`,
//!   `UCASE`, `LCASE`, `LENGTH`, `SUBSTRING`, `LEFT`, `RIGHT`, `IFNULL`,
//!   `MOD`, `NOW`, `CURDATE`, `CURTIME`, `YEAR`, `MONTH`, `DAYOFMONTH`;
//!   others as written);
//! - `{d 'YYYY-MM-DD'}`, `{t 'hh:mm:ss'}`, `{ts 'YYYY-MM-DD hh:mm:ss'}`:
//!   date and time literals;
//! - `{id name}`: a quoted identifier;
//! - `{oj ...}` (an outer join), `{escape 'c'}` (a `LIKE` escape);
//! - `{IF engine[, engine...]} ... {FI}`: SQL kept only for those engines
//!   (`sqlite`, `duckdb`, `postgres`, `mysql`, `odbc`; `!engine` negates).
//!
//! ODBC drivers translate `{fn}`, `{d}`, `{t}`, `{ts}`, `{oj}` and
//! `{escape}` themselves: they are left for the driver.

use super::params::{Macro, MacroDataType};

/// `sql` for `engine`: macros substituted, then escape sequences turned
/// into the engine's SQL.
pub fn preprocess(engine: &str, sql: &str, macros: &[Macro]) -> Result<String, String> {
    let substituted = substitute(engine, sql, macros)?;
    escapes(engine, &substituted)
}

/// An engine's quoted identifier (`a.b` quotes each part).
fn quote_ident(engine: &str, name: &str) -> String {
    name.split('.')
        .map(|part| match engine {
            "mysql" => format!("`{}`", part.replace('`', "``")),
            _ => format!("\"{}\"", part.replace('"', "\"\"")),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// A string literal; MySQL also reads `\` as an escape in one, so it is
/// doubled there (else a value ending in `\` would end the literal early).
fn quote_str(engine: &str, s: &str) -> String {
    let s = if engine == "mysql" {
        s.replace('\\', "\\\\")
    } else {
        s.to_string()
    };
    format!("'{}'", s.replace('\'', "''"))
}

/// A macro's value as SQL.
fn macro_sql(engine: &str, m: &Macro) -> Result<String, String> {
    let v = m.value.trim();
    let bad = |what: &str| format!("macro {}: {:?} is not {what}", m.name, m.value);
    Ok(match m.data_type {
        MacroDataType::Raw => m.value.clone(),
        MacroDataType::String => quote_str(engine, &m.value),
        MacroDataType::Identifier => quote_ident(engine, v),
        MacroDataType::Integer => v.parse::<i64>().map_err(|_| bad("an integer"))?.to_string(),
        MacroDataType::Float => v
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .ok_or_else(|| bad("a number"))?
            .to_string(),
        MacroDataType::Boolean => {
            let b = match v.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => true,
                "false" | "0" | "no" => false,
                _ => return Err(bad("a boolean")),
            };
            match (engine, b) {
                ("sqlite", b) => u8::from(b).to_string(),
                (_, true) => "TRUE".into(),
                (_, false) => "FALSE".into(),
            }
        }
        MacroDataType::Date => literal(engine, "d", &quote_str(engine, v)),
        MacroDataType::Time => literal(engine, "t", &quote_str(engine, v)),
        MacroDataType::DateTime => literal(engine, "ts", &quote_str(engine, v)),
    })
}

/// The macros of `sql` replaced (those with a value; the others stay as
/// written).
fn substitute(engine: &str, sql: &str, macros: &[Macro]) -> Result<String, String> {
    if macros.iter().all(|m| m.value.is_empty()) {
        return Ok(sql.to_string());
    }
    let c: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            q @ ('\'' | '"' | '`') => {
                let start = i;
                i += 1;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
                i = (i + 1).min(c.len());
                out.extend(&c[start..i]);
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                let start = i;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                out.extend(&c[start..i]);
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let start = i;
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(c.len());
                out.extend(&c[start..i]);
            }
            mark @ ('&' | '!')
                if c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_')
                    && (i == 0
                        || !(c[i - 1].is_alphanumeric()
                            || c[i - 1] == '_'
                            || c[i - 1] == mark)) =>
            {
                let start = i + 1;
                let mut j = start;
                while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                    j += 1;
                }
                let name: String = c[start..j].iter().collect();
                match macros
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case(&name) && !m.value.is_empty())
                {
                    Some(m) if mark == '!' => out.push_str(&m.value),
                    Some(m) => out.push_str(&macro_sql(engine, m)?),
                    None => out.extend(&c[i..j]),
                }
                i = j;
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// Whether an `{IF ...}` condition holds for `engine`.
fn condition(engine: &str, cond: &str) -> bool {
    let canonical = |n: &str| -> String {
        match n.trim().to_ascii_lowercase().as_str() {
            "pg" | "postgresql" | "postgres" => "postgres".into(),
            "mariadb" | "mysql" => "mysql".into(),
            "sqlite" | "sqlite3" => "sqlite".into(),
            other => other.to_string(),
        }
    };
    cond.split(',').any(|n| {
        let n = n.trim();
        match n.strip_prefix('!') {
            Some(rest) => canonical(rest) != engine,
            None => canonical(n) == engine,
        }
    })
}

/// A date (`d`), time (`t`) or timestamp (`ts`) literal; `quoted` is the
/// SQL string (`'2024-02-29'`).
fn literal(engine: &str, kind: &str, quoted: &str) -> String {
    let word = match kind {
        "d" => "DATE",
        "t" => "TIME",
        _ => "TIMESTAMP",
    };
    match engine {
        "sqlite" => quoted.to_string(),
        "odbc" => format!("{{{kind} {quoted}}}"),
        _ => format!("{word} {quoted}"),
    }
}

/// `args` split at its top-level commas.
fn split_args(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut cur, mut quote) = (0i32, String::new(), None::<char>);
    for ch in args.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => {
                quote = None;
                cur.push(c);
            }
            (Some(_), c) => cur.push(c),
            (None, c @ ('\'' | '"' | '`')) => {
                quote = Some(c);
                cur.push(c);
            }
            (None, '(') => {
                depth += 1;
                cur.push('(');
            }
            (None, ')') => {
                depth -= 1;
                cur.push(')');
            }
            (None, ',') if depth == 0 => out.push(std::mem::take(&mut cur).trim().to_string()),
            (None, c) => cur.push(c),
        }
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// `{fn NAME(args)}` in `engine`'s SQL; `None` when it is not a call.
fn function(engine: &str, body: &str) -> Option<String> {
    let open = body.find('(')?;
    let close = body.rfind(')').filter(|&c| c > open)?;
    let name = body[..open].trim().to_ascii_uppercase();
    let a = split_args(&body[open + 1..close]);
    let all = a.join(", ");
    let arg = |i: usize| a.get(i).cloned().unwrap_or_default();
    let sqlite = engine == "sqlite";
    let part = |unit: &str, fmt: &str| match engine {
        "sqlite" => format!("CAST(strftime('{fmt}', {}) AS INTEGER)", arg(0)),
        "mysql" => format!("{unit}({})", arg(0)),
        _ => format!("EXTRACT({unit} FROM {})", arg(0)),
    };
    Some(match name.as_str() {
        "CONCAT" if sqlite => format!("({})", a.join(" || ")),
        "UCASE" => format!("UPPER({all})"),
        "LCASE" => format!("LOWER({all})"),
        "LENGTH" if engine == "mysql" => format!("CHAR_LENGTH({all})"),
        "SUBSTRING" if sqlite => format!("substr({all})"),
        "LEFT" if sqlite => format!("substr({}, 1, {})", arg(0), arg(1)),
        "RIGHT" if sqlite => format!("substr({}, -({}))", arg(0), arg(1)),
        "IFNULL" if matches!(engine, "postgres" | "duckdb") => format!("COALESCE({all})"),
        "MOD" if matches!(engine, "sqlite" | "duckdb") => format!("(({}) % ({}))", arg(0), arg(1)),
        "NOW" if sqlite => "datetime('now')".into(),
        "CURDATE" => match engine {
            "sqlite" => "date('now')".into(),
            "mysql" => "CURDATE()".into(),
            _ => "CURRENT_DATE".into(),
        },
        "CURTIME" => match engine {
            "sqlite" => "time('now')".into(),
            "mysql" => "CURTIME()".into(),
            _ => "CURRENT_TIME".into(),
        },
        "YEAR" => part("YEAR", "%Y"),
        "MONTH" => part("MONTH", "%m"),
        "DAYOFMONTH" => match engine {
            "mysql" => format!("DAYOFMONTH({})", arg(0)),
            _ => part("DAY", "%d"),
        },
        _ => format!("{}({all})", body[..open].trim()),
    })
}

/// The text of the brace group starting at `c[i]` (a `{`), and the index
/// after its `}` (nested groups and quotes inside are kept).
fn brace_group(c: &[char], i: usize) -> Option<(String, usize)> {
    let (mut depth, mut j, mut quote) = (0usize, i, None::<char>);
    while j < c.len() {
        match (quote, c[j]) {
            (Some(q), ch) if ch == q => quote = None,
            (Some(_), _) => {}
            (None, ch @ ('\'' | '"' | '`')) => quote = Some(ch),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    return Some((c[i + 1..j].iter().collect(), j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// The escape sequences of `sql` in `engine`'s SQL.
fn escapes(engine: &str, sql: &str) -> Result<String, String> {
    let c: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    // `{IF}` nesting: whether each level's text is kept.
    let mut keep: Vec<bool> = Vec::new();
    let on = |keep: &[bool]| keep.iter().all(|k| *k);
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            q @ ('\'' | '"' | '`') => {
                let start = i;
                i += 1;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
                i = (i + 1).min(c.len());
                if on(&keep) {
                    out.extend(&c[start..i]);
                }
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                let start = i;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                if on(&keep) {
                    out.extend(&c[start..i]);
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let start = i;
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(c.len());
                if on(&keep) {
                    out.extend(&c[start..i]);
                }
            }
            '{' => {
                let Some((body, next)) = brace_group(&c, i) else {
                    return Err("an escape sequence has no closing }".into());
                };
                i = next;
                let t = body.trim();
                let (word, rest) = t
                    .split_once(char::is_whitespace)
                    .map_or((t, ""), |(w, r)| (w, r.trim()));
                match word.to_ascii_lowercase().as_str() {
                    "if" => keep.push(condition(engine, rest)),
                    "fi" => {
                        if keep.pop().is_none() {
                            return Err("{FI} without {IF}".into());
                        }
                    }
                    _ if !on(&keep) => {}
                    "fn" if engine == "odbc" => {
                        out.push_str(&format!("{{fn {}}}", escapes(engine, rest)?))
                    }
                    "fn" => {
                        let inner = escapes(engine, rest)?;
                        out.push_str(&function(engine, &inner).unwrap_or(inner));
                    }
                    k @ ("d" | "t" | "ts") => out.push_str(&literal(engine, k, rest)),
                    "id" => out.push_str(&quote_ident(
                        engine,
                        rest.trim_matches(|ch| ch == '"' || ch == '`'),
                    )),
                    "oj" if engine == "odbc" => {
                        out.push_str(&format!("{{oj {}}}", escapes(engine, rest)?))
                    }
                    "oj" => out.push_str(&escapes(engine, rest)?),
                    "escape" if engine == "odbc" => out.push_str(&format!("{{escape {rest}}}")),
                    "escape" => out.push_str(&format!("ESCAPE {rest}")),
                    // Not an escape sequence (a JSON literal's braces...): as written.
                    _ => {
                        out.push('{');
                        out.push_str(&body);
                        out.push('}');
                    }
                }
            }
            ch => {
                if on(&keep) {
                    out.push(ch);
                }
                i += 1;
            }
        }
    }
    if !keep.is_empty() {
        return Err("{IF} without {FI}".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str, data_type: MacroDataType, value: &str) -> Macro {
        Macro {
            name: name.into(),
            data_type,
            value: value.into(),
        }
    }

    #[test]
    fn macros_take_their_data_type() {
        let ms = [
            m("tab", MacroDataType::Identifier, "sales.orders"),
            m("cond", MacroDataType::Raw, "total > 10"),
            m("who", MacroDataType::String, "O'Brien"),
            m("empty", MacroDataType::Raw, ""),
        ];
        let sql =
            "select * from &tab where !cond and name = &who and x = '&tab' -- &tab\n and &empty";
        assert_eq!(
            preprocess("postgres", sql, &ms).unwrap(),
            "select * from \"sales\".\"orders\" where total > 10 and name = 'O''Brien' and x = '&tab' -- &tab\n and &empty"
        );
        assert_eq!(
            preprocess("mysql", "select * from &tab", &ms).unwrap(),
            "select * from `sales`.`orders`"
        );
        assert!(
            preprocess(
                "sqlite",
                "select &n",
                &[m("n", MacroDataType::Integer, "x")]
            )
            .unwrap_err()
            .contains("not an integer")
        );
        assert_eq!(
            preprocess(
                "sqlite",
                "select &b, a != 1 && 2",
                &[m("b", MacroDataType::Boolean, "true")]
            )
            .unwrap(),
            "select 1, a != 1 && 2"
        );
        assert_eq!(
            preprocess(
                "duckdb",
                "where d = &d",
                &[m("d", MacroDataType::Date, "2024-02-29")]
            )
            .unwrap(),
            "where d = DATE '2024-02-29'"
        );
        // MySQL reads a backslash as an escape: it cannot end the literal.
        assert_eq!(
            preprocess(
                "mysql",
                "x = &who",
                &[m("who", MacroDataType::String, "a\\' or 1=1 -- ")]
            )
            .unwrap(),
            "x = 'a\\\\'' or 1=1 -- '"
        );
        assert!(
            preprocess(
                "sqlite",
                "select &f",
                &[m("f", MacroDataType::Float, "inf")]
            )
            .is_err()
        );
        // Macros in block comments stay as written.
        assert_eq!(
            preprocess("sqlite", "/* &tab */ select 1", &ms).unwrap(),
            "/* &tab */ select 1"
        );
    }

    #[test]
    fn escape_sequences_become_each_engines_sql() {
        let sql = "select {fn CONCAT({fn UCASE(a)}, b)}, {fn IFNULL(c, 0)}, {fn MOD(n, 2)} from {id my table} where d = {d '2024-02-29'} and j = '{fn x}'";
        assert_eq!(
            preprocess("sqlite", sql, &[]).unwrap(),
            "select (UPPER(a) || b), IFNULL(c, 0), ((n) % (2)) from \"my table\" where d = '2024-02-29' and j = '{fn x}'"
        );
        assert_eq!(
            preprocess("postgres", sql, &[]).unwrap(),
            "select CONCAT(UPPER(a), b), COALESCE(c, 0), MOD(n, 2) from \"my table\" where d = DATE '2024-02-29' and j = '{fn x}'"
        );
        assert_eq!(
            preprocess(
                "mysql",
                "select {fn LENGTH(s)}, {fn YEAR(d)} from {id t}",
                &[]
            )
            .unwrap(),
            "select CHAR_LENGTH(s), YEAR(d) from `t`"
        );
        assert_eq!(
            preprocess("duckdb", "select {fn YEAR(d)}, {fn CURDATE()}", &[]).unwrap(),
            "select EXTRACT(YEAR FROM d), CURRENT_DATE"
        );
        // ODBC drivers translate the standard ones themselves.
        assert_eq!(
            preprocess(
                "odbc",
                "select {fn UCASE(a)} where d = {d '2024-01-02'}",
                &[]
            )
            .unwrap(),
            "select {fn UCASE(a)} where d = {d '2024-01-02'}"
        );
        // Conditional SQL, nested; JSON braces left alone.
        let cond = "select 1{IF sqlite, duckdb} + 1{FI}{IF !sqlite} + 2{IF mysql} + 3{FI}{FI} as x, '{\"a\": 1}' as j";
        assert_eq!(
            preprocess("sqlite", cond, &[]).unwrap(),
            "select 1 + 1 as x, '{\"a\": 1}' as j"
        );
        assert_eq!(
            preprocess("mysql", cond, &[]).unwrap(),
            "select 1 + 2 + 3 as x, '{\"a\": 1}' as j"
        );
        assert_eq!(
            preprocess("postgres", cond, &[]).unwrap(),
            "select 1 + 2 as x, '{\"a\": 1}' as j"
        );
        assert!(
            preprocess("sqlite", "select {IF sqlite} 1", &[])
                .unwrap_err()
                .contains("without {FI}")
        );
        assert_eq!(
            preprocess("postgres", "x like 'a!%' {escape '!'}", &[]).unwrap(),
            "x like 'a!%' ESCAPE '!'"
        );
        // A call whose `)` comes before its `(` is left as written, not a panic.
        assert_eq!(preprocess("postgres", "{fn x)(}", &[]).unwrap(), "x)(");
    }
}
