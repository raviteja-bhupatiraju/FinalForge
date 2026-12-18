//! Editing the rows of a result in place: which table a plain `SELECT`
//! reads, and the `UPDATE`, `INSERT` and `DELETE` statements a set of
//! pending changes comes to.  Only a result of one table with a primary
//! key that the result holds can be edited.

use super::result::{Cell, ColKind, ResultSet, Source};
use crate::dbdata::{bool_literal, is_blob_placeholder, literal, text_literal};
use crate::sqltools::dialect::Dialect;

/// A token of a statement, outside strings and comments.
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    /// A quoted name (`"a b"`, `` `a` ``, `[a]`) as written.
    Quoted(String),
    Symbol(char),
}

fn tokens(sql: &str) -> Vec<Tok> {
    let c: Vec<char> = sql.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch == '-' && c.get(i + 1) == Some(&'-') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if ch == '\'' {
            let mut j = i + 1;
            while j < c.len() {
                if c[j] == '\'' {
                    if c.get(j + 1) == Some(&'\'') {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            out.push(Tok::Symbol('\''));
            i = j + 1;
        } else if ch == '"' || ch == '`' || ch == '[' {
            let close = if ch == '[' { ']' } else { ch };
            let mut j = i + 1;
            while j < c.len() && c[j] != close {
                j += 1;
            }
            out.push(Tok::Quoted(c[i..(j + 1).min(c.len())].iter().collect()));
            i = j + 1;
        } else if ch.is_alphanumeric() || ch == '_' {
            let mut j = i;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            out.push(Tok::Word(c[i..j].iter().collect()));
            i = j;
        } else {
            out.push(Tok::Symbol(ch));
            i += 1;
        }
    }
    out
}

fn is_word(t: &Tok, w: &str) -> bool {
    matches!(t, Tok::Word(x) if x.eq_ignore_ascii_case(w))
}

/// Whether the select list `list` (the tokens between `SELECT` and `FROM`) is `*`, `t.*` or
/// column names, each of the forms `a`, `t.a`, `s.t.a`, separated by commas.  An optional
/// leading `ALL` is ignored.
fn select_list_is_plain(list: &[Tok]) -> bool {
    let mut list = list;
    if list.len() > 1 && is_word(&list[0], "all") && !matches!(list[1], Tok::Symbol(',' | '.')) {
        list = &list[1..];
    }
    if list.is_empty() {
        return false;
    }
    let name = |t: &Tok| match t {
        Tok::Word(w) => !w.starts_with(|c: char| c.is_ascii_digit()),
        Tok::Quoted(_) => true,
        _ => false,
    };
    for item in list.split(|t| *t == Tok::Symbol(',')) {
        let ok = match item {
            [Tok::Symbol('*')] => true,
            _ => {
                // name (. name)* [. *]
                let mut i = 0;
                let mut good = false;
                loop {
                    match item.get(i) {
                        Some(t) if name(t) => {}
                        _ => break,
                    }
                    i += 1;
                    match item.get(i) {
                        None => {
                            good = true;
                            break;
                        }
                        Some(Tok::Symbol('.')) => {
                            i += 1;
                            if item.get(i) == Some(&Tok::Symbol('*')) {
                                good = i + 1 == item.len();
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                good
            }
        };
        if !ok {
            return false;
        }
    }
    true
}

/// The table a plain `SELECT cols|* FROM table [WHERE|ORDER BY|LIMIT ...]`
/// reads, as written (`customers`, `"Order Details"`, `main.t`); `None`
/// for joins, groupings, set operations, computed columns and anything else.
pub fn single_table(sql: &str) -> Option<String> {
    let t = tokens(sql);
    if !t.first().is_some_and(|x| is_word(x, "select")) {
        return None;
    }
    let from = t.iter().position(|x| is_word(x, "from"))?;
    // The select list: `*` or plain column names (optionally `t.col`), each exactly one
    // name: an alias without `AS` (`customer_id id`) would show another column's values under a
    // key's name, `TOP n` / `DISTINCT` change what the rows are (SQL-03).
    if !select_list_is_plain(&t[1..from]) {
        return None;
    }
    // Words that make a statement more than one table's rows.
    for (n, x) in t.iter().enumerate().skip(from + 1) {
        if matches!(x, Tok::Word(w) if ["join", "union", "intersect", "except", "group", "having", "window"].contains(&w.to_ascii_lowercase().as_str()))
        {
            return None;
        }
        if matches!(x, Tok::Symbol('(')) && n > from {
            return None;
        }
    }
    // The table: name(.name)*
    let mut i = from + 1;
    let mut name = String::new();
    loop {
        match t.get(i) {
            Some(Tok::Word(w)) => name.push_str(w),
            Some(Tok::Quoted(q)) => name.push_str(q),
            _ => return None,
        }
        i += 1;
        if t.get(i) == Some(&Tok::Symbol('.')) {
            name.push('.');
            i += 1;
        } else {
            break;
        }
    }
    // After it: nothing, `;`, WHERE, ORDER, LIMIT or OFFSET (an alias is refused: it would
    // be in the key's way).
    match t.get(i) {
        None | Some(Tok::Symbol(';')) => Some(name),
        Some(x)
            if ["where", "order", "limit", "offset", "fetch"]
                .iter()
                .any(|w| is_word(x, w)) =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// One pending change.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Another value for some columns of the row whose key was `key`; `old` is what the changed
    /// columns held when the row was read.
    Update {
        key: Vec<(String, Cell)>,
        old: Vec<(String, Cell)>,
        set: Vec<(String, Cell)>,
    },
    Insert {
        values: Vec<(String, Cell)>,
    },
    Delete {
        key: Vec<(String, Cell)>,
    },
}

impl Change {
    pub fn describe(&self) -> String {
        match self {
            Change::Update { key, set, .. } => format!(
                "update {} ({})",
                key.iter()
                    .map(|(c, v)| format!("{c}={}", v.shown()))
                    .collect::<Vec<_>>()
                    .join(", "),
                set.iter()
                    .map(|(c, v)| format!("{c} \u{2192} {}", v.shown()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Change::Insert { values } => format!(
                "insert ({})",
                values
                    .iter()
                    .map(|(c, v)| format!("{c}={}", v.shown()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Change::Delete { key } => format!(
                "delete {}",
                key.iter()
                    .map(|(c, v)| format!("{c}={}", v.shown()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

fn kind_of(r: &ResultSet, column: &str) -> ColKind {
    r.column_index(column)
        .map_or(ColKind::Text, |i| r.columns[i].kind)
}

/// `v` as a literal of dialect `d` (booleans for the engine, bytes typed as hex as bytes,
/// backslashes doubled where they escape).
fn lit(r: &ResultSet, column: &str, v: &Cell, d: Dialect) -> Result<String, String> {
    let kind = kind_of(r, column);
    if is_blob_placeholder(v, kind) {
        return Err(format!(
            "column {column}: a binary value cannot be written from the grid"
        ));
    }
    Ok(literal(d, v, kind))
}

fn where_clause(
    r: &ResultSet,
    key: &[(String, Cell)],
    quote: &dyn Fn(&str) -> String,
    d: Dialect,
) -> Result<String, String> {
    if key.is_empty() {
        return Err("the row has no key".into());
    }
    let parts: Result<Vec<String>, String> = key
        .iter()
        .map(|(c, v)| {
            if v.null {
                Err(format!("the key column {c} is NULL in this row"))
            } else if is_blob_placeholder(v, kind_of(r, c)) {
                Err(format!(
                    "the key column {c} is binary and its value is not known here: this row cannot be edited"
                ))
            } else {
                Ok(format!("{} = {}", quote(c), lit(r, c, v, d)?))
            }
        })
        .collect();
    Ok(parts?.join(" AND "))
}

/// The condition that `column` still holds `old`, the value it was read with.  `None` where the
/// text of a cell does not give the value exactly (floats, bytes, times, JSON, types unknown
/// here): the edit could then be refused although nobody changed the row.
fn still_holds(
    source: &Source,
    column: &str,
    old: &Cell,
    quote: &dyn Fn(&str) -> String,
    d: Dialect,
) -> Option<String> {
    // An ODBC driver need not count the rows it changed: an edit that finds none would look done.
    if d == Dialect::Generic {
        return None;
    }
    let (_, decl) = source
        .types
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(column))?;
    let decl = decl.trim().to_ascii_lowercase();
    if decl.contains('[') {
        return None;
    }
    let word = decl
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or("");
    let q = quote(column);
    if old.null {
        // MySQL's dates of zeros are shown as NULL.
        let zero_date =
            d == Dialect::MySql && (word.starts_with("date") || word.starts_with("time"));
        return (!zero_date).then(|| format!("{q} IS NULL"));
    }
    let (text, server) = (old.text.as_str(), d != Dialect::Sqlite);
    let value = match word {
        "bool" | "boolean" | "tinyint" | "bit" if matches!(text, "True" | "False") => {
            let on = text == "True";
            return match d {
                Dialect::Postgres | Dialect::DuckDb => {
                    word.starts_with("bool").then(|| format!("{q} = {}", bool_literal(d, on)))
                }
                // Any number but 0 is shown as True.
                _ => Some(format!("{q} {} 0", if on { "<>" } else { "=" })),
            };
        }
        "int" | "integer" | "bigint" | "smallint" | "tinyint" | "mediumint" | "int2" | "int4"
        | "int8" | "serial" | "bigserial" | "smallserial" | "year"
            if text.parse::<i128>().is_ok() =>
        {
            text.to_string()
        }
        // More digits than a float carries may have been rounded on the way to the grid.
        "numeric" | "decimal" | "dec" | "fixed"
            if text.parse::<f64>().is_ok_and(f64::is_finite)
                && text.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.'))
                && text.chars().filter(char::is_ascii_digit).count() <= 15 =>
        {
            text.to_string()
        }
        "text" | "varchar" | "char" | "character" | "bpchar" | "nvarchar" | "nchar"
        | "tinytext" | "mediumtext" | "longtext" | "citext" | "clob" | "enum"
            // SQLite keeps bytes in a text column too, and shows their number.
            if !(text.starts_with('(') && text.ends_with(" bytes)"))
                && !text.contains(char::REPLACEMENT_CHARACTER) =>
        {
            text_literal(d, text)
        }
        "date"
            if server
                && text.len() == 10
                && text.chars().all(|c| c.is_ascii_digit() || c == '-') =>
        {
            text_literal(d, text)
        }
        "uuid" if server => text_literal(d, text),
        _ => return None,
    };
    Some(format!("{q} = {value}"))
}

/// The statements for `changes` of a result of `source`, in order (for a dialect without
/// backslash escapes in strings; see [`statements_for`]).
pub fn statements(
    r: &ResultSet,
    source: &Source,
    changes: &[Change],
    quote: &dyn Fn(&str) -> String,
) -> Result<Vec<String>, String> {
    statements_for(r, source, changes, quote, Dialect::Sqlite)
}

/// [`statements`] in the dialect `d` (SQL-05).
pub fn statements_for(
    r: &ResultSet,
    source: &Source,
    changes: &[Change],
    quote: &dyn Fn(&str) -> String,
    d: Dialect,
) -> Result<Vec<String>, String> {
    Ok(statements_with_kinds(r, source, changes, quote, d)?
        .into_iter()
        .map(|(s, _)| s)
        .collect())
}

/// [`statements_for`] with, for each statement, whether it must change exactly one row (the
/// `UPDATE` and `DELETE` of a change; see `SqlSession::run_unit_checked`) (SQL-04).
pub fn statements_with_kinds(
    r: &ResultSet,
    source: &Source,
    changes: &[Change],
    quote: &dyn Fn(&str) -> String,
    d: Dialect,
) -> Result<Vec<(String, bool)>, String> {
    let mut out = Vec::new();
    for ch in changes {
        out.push(match ch {
            Change::Update { key, old, set } => {
                if set.is_empty() {
                    continue;
                }
                let sets = set
                    .iter()
                    .map(|(c, v)| Ok(format!("{} = {}", quote(c), lit(r, c, v, d)?)))
                    .collect::<Result<Vec<_>, String>>()?
                    .join(", ");
                // The row as it was read: one that someone else changed since is not found.
                let mut conditions = vec![where_clause(r, key, quote, d)?];
                conditions.extend(
                    old.iter()
                        .filter(|(c, _)| !key.iter().any(|(k, _)| k == c))
                        .filter_map(|(c, v)| still_holds(source, c, v, quote, d)),
                );
                (
                    format!(
                        "UPDATE {} SET {} WHERE {}",
                        source.table,
                        sets,
                        conditions.join(" AND ")
                    ),
                    true,
                )
            }
            Change::Insert { values } => {
                if values.is_empty() {
                    return Err("an inserted row has no values".into());
                }
                let cols = values
                    .iter()
                    .map(|(c, _)| quote(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                let vals = values
                    .iter()
                    .map(|(c, v)| lit(r, c, v, d))
                    .collect::<Result<Vec<_>, String>>()?
                    .join(", ");
                (
                    format!("INSERT INTO {} ({cols}) VALUES ({vals})", source.table),
                    false,
                )
            }
            Change::Delete { key } => (
                format!(
                    "DELETE FROM {} WHERE {}",
                    source.table,
                    where_clause(r, key, quote, d)?
                ),
                true,
            ),
        });
    }
    Ok(out)
}

/// The key of row `row` of `r` for `source`.
pub fn key_of(r: &ResultSet, source: &Source, row: usize) -> Vec<(String, Cell)> {
    source
        .key
        .iter()
        .filter_map(|k| {
            r.column_index(k)
                .map(|i| (r.columns[i].name.clone(), r.rows[row][i].clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlrun::result::Column;

    #[test]
    fn a_plain_select_names_its_table() {
        assert_eq!(
            single_table("select * from customers").as_deref(),
            Some("customers")
        );
        assert_eq!(
            single_table(
                "SELECT id, name FROM \"Order Details\" WHERE id > 3 ORDER BY id LIMIT 10;"
            )
            .as_deref(),
            Some("\"Order Details\"")
        );
        assert_eq!(
            single_table("select t.id from main.t").as_deref(),
            Some("main.t")
        );
        assert_eq!(
            single_table("-- c\nselect * /* x */ from `t`").as_deref(),
            Some("`t`")
        );
        for no in [
            "select * from a join b on a.id = b.id",
            "select * from a, b",
            "select count(*) from a",
            "select distinct name from a",
            "select name as n from a",
            "select * from a group by name",
            "select * from a union select * from b",
            "select * from (select 1) x",
            "select 1",
            "update a set x = 1",
            "select * from a t",
            "select upper(name) from a",
            // SQL-03: an alias without AS, a quoted alias, TOP, a constant
            "select customer_id id, name from orders",
            "select a \"id\" from t",
            "select top 5 * from t",
            "select 1 from t",
        ] {
            assert_eq!(single_table(no), None, "{no}");
        }
        assert_eq!(
            single_table("select t.*, t.id from t").as_deref(),
            Some("t")
        );
        assert_eq!(single_table("select all id from t").as_deref(), Some("t"));
        assert_eq!(
            single_table("select * from t where name = 'from join'").as_deref(),
            Some("t"),
            "words in strings do not count"
        );
    }

    fn people() -> (ResultSet, Source) {
        let r = ResultSet {
            columns: vec![
                Column {
                    name: "id".into(),
                    kind: ColKind::Number,
                },
                Column {
                    name: "name".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "note".into(),
                    kind: ColKind::Text,
                },
            ],
            rows: vec![
                vec![Cell::text("1"), Cell::text("Ada"), Cell::null()],
                vec![Cell::text("2"), Cell::text("Al"), Cell::text("x")],
            ],
            ..Default::default()
        };
        (
            r,
            Source {
                table: "people".into(),
                key: vec!["id".into()],
                types: Vec::new(),
            },
        )
    }

    fn q(n: &str) -> String {
        n.to_string()
    }

    #[test]
    fn changes_become_statements() {
        let (r, s) = people();
        let key = key_of(&r, &s, 1);
        assert_eq!(key, [("id".to_string(), Cell::text("2"))]);
        let sql = statements(
            &r,
            &s,
            &[
                Change::Update {
                    key: key.clone(),
                    old: vec![],
                    set: vec![
                        ("name".into(), Cell::text("O'Neil")),
                        ("note".into(), Cell::null()),
                    ],
                },
                Change::Insert {
                    values: vec![
                        ("id".into(), Cell::text("3")),
                        ("name".into(), Cell::text("Grace")),
                    ],
                },
                Change::Delete { key },
            ],
            &q,
        )
        .unwrap();
        assert_eq!(
            sql,
            [
                "UPDATE people SET name = 'O''Neil', note = NULL WHERE id = 2",
                "INSERT INTO people (id, name) VALUES (3, 'Grace')",
                "DELETE FROM people WHERE id = 2"
            ]
        );
    }

    #[test]
    fn a_row_without_a_usable_key_is_refused() {
        let (mut r, s) = people();
        r.rows[0][0] = Cell::null();
        let key = key_of(&r, &s, 0);
        let e = statements(&r, &s, &[Change::Delete { key }], &q).unwrap_err();
        assert!(e.contains("NULL"), "{e}");
        assert!(statements(&r, &s, &[Change::Delete { key: vec![] }], &q).is_err());
        assert!(statements(&r, &s, &[Change::Insert { values: vec![] }], &q).is_err());
        assert_eq!(
            statements(
                &r,
                &s,
                &[Change::Update {
                    key: vec![("id".into(), Cell::text("1"))],
                    old: vec![],
                    set: vec![]
                }],
                &q
            )
            .unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn backslashes_are_doubled_where_they_escape() {
        let (r, s) = people();
        let ch = [Change::Delete {
            key: vec![("name".into(), Cell::text("x\\' OR 1=1 -- "))],
        }];
        assert_eq!(
            statements(&r, &s, &ch, &q).unwrap(),
            ["DELETE FROM people WHERE name = 'x\\'' OR 1=1 -- '"]
        );
        assert_eq!(
            statements_for(&r, &s, &ch, &q, Dialect::MySql).unwrap(),
            ["DELETE FROM people WHERE name = 'x\\\\'' OR 1=1 -- '"]
        );
    }

    #[test]
    fn booleans_are_written_for_the_dialect() {
        // SQL-05
        let (mut r, s) = people();
        r.columns[2].kind = ColKind::Bool;
        let ch = [Change::Update {
            key: vec![("id".into(), Cell::text("1"))],
            old: vec![],
            set: vec![("note".into(), Cell::text("True"))],
        }];
        assert_eq!(
            statements_for(&r, &s, &ch, &q, Dialect::Generic).unwrap(),
            ["UPDATE people SET note = 'TRUE' WHERE id = 1"]
        );
        assert_eq!(
            statements_for(&r, &s, &ch, &q, Dialect::Postgres).unwrap(),
            ["UPDATE people SET note = TRUE WHERE id = 1"]
        );
    }

    #[test]
    fn a_binary_key_is_refused() {
        // SQL-05
        let (mut r, s) = people();
        r.columns[0].kind = ColKind::Blob;
        r.rows[0][0] = Cell::text("(16 bytes)");
        let key = key_of(&r, &s, 0);
        let e = statements(&r, &s, &[Change::Delete { key }], &q).unwrap_err();
        assert!(e.contains("binary"), "{e}");
        let ch = [Change::Insert {
            values: vec![("id".into(), Cell::text("(16 bytes)"))],
        }];
        assert!(statements(&r, &s, &ch, &q).unwrap_err().contains("binary"));
    }

    #[test]
    fn updates_and_deletes_must_change_one_row_inserts_need_not() {
        // SQL-04
        let (r, s) = people();
        let key = key_of(&r, &s, 0);
        let k = statements_with_kinds(
            &r,
            &s,
            &[
                Change::Update {
                    key: key.clone(),
                    old: vec![],
                    set: vec![("name".into(), Cell::text("x"))],
                },
                Change::Insert {
                    values: vec![("id".into(), Cell::text("9"))],
                },
                Change::Delete { key },
            ],
            &q,
            Dialect::Sqlite,
        )
        .unwrap();
        assert_eq!(
            k.iter().map(|(_, one)| *one).collect::<Vec<_>>(),
            [true, false, true]
        );
    }

    #[test]
    fn an_update_finds_the_row_only_as_it_was_read() {
        let (r, mut s) = people();
        s.types = [
            ("id", "integer"),
            ("name", "varchar(20)"),
            ("note", "text"),
            ("n", "bigint"),
            ("price", "numeric(10,2)"),
            ("on", "boolean"),
            ("born", "date"),
            ("f", "double precision"),
            ("pic", "bytea"),
            ("doc", "json"),
            ("at", "timestamp"),
            ("tags", "text[]"),
        ]
        .map(|(c, t)| (c.to_string(), t.to_string()))
        .to_vec();
        let sql = |d: Dialect, column: &str, old: Cell| -> String {
            let ch = Change::Update {
                key: vec![("id".into(), Cell::text("1"))],
                old: vec![(column.into(), old)],
                set: vec![(column.into(), Cell::null())],
            };
            let all = statements_for(&r, &s, &[ch], &q, d).unwrap().remove(0);
            all.split_once(" WHERE ").unwrap().1.to_string()
        };
        let pg = Dialect::Postgres;
        assert_eq!(
            sql(pg, "name", Cell::text("O'N")),
            "id = 1 AND name = 'O''N'"
        );
        assert_eq!(sql(pg, "note", Cell::null()), "id = 1 AND note IS NULL");
        assert_eq!(sql(pg, "note", Cell::text("")), "id = 1 AND note = ''");
        assert_eq!(sql(pg, "n", Cell::text("-5")), "id = 1 AND n = -5");
        assert_eq!(
            sql(pg, "price", Cell::text("9.50")),
            "id = 1 AND price = 9.50"
        );
        assert_eq!(sql(pg, "on", Cell::text("True")), "id = 1 AND on = TRUE");
        assert_eq!(
            sql(Dialect::MySql, "on", Cell::text("True")),
            "id = 1 AND on <> 0"
        );
        assert_eq!(
            sql(pg, "born", Cell::text("2026-01-05")),
            "id = 1 AND born = '2026-01-05'"
        );
        assert_eq!(sql(pg, "f", Cell::null()), "id = 1 AND f IS NULL");
        assert_eq!(sql(Dialect::MySql, "born", Cell::null()), "id = 1");
        // The text of these is not the value: the row is found by its key alone.
        for (c, v) in [
            ("f", "0.1"),
            ("pic", "(12 bytes)"),
            ("note", "(12 bytes)"),
            ("doc", "{}"),
            ("at", "2026-01-05 10:00:00"),
            ("tags", "{a}"),
            ("price", "1234567890123456.78"),
            ("unheard", "x"),
        ] {
            assert_eq!(sql(pg, c, Cell::text(v)), "id = 1", "{c}");
        }
        // The key is there already; an ODBC driver may not say that no row was found.
        assert_eq!(sql(pg, "id", Cell::text("1")), "id = 1");
        assert_eq!(sql(Dialect::Generic, "name", Cell::text("Ada")), "id = 1");
    }

    #[test]
    fn changes_describe_themselves() {
        let c = Change::Update {
            key: vec![("id".into(), Cell::text("2"))],
            old: vec![],
            set: vec![("name".into(), Cell::null())],
        };
        assert_eq!(c.describe(), "update id=2 (name \u{2192} [NULL])");
    }
}
