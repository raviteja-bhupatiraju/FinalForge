//! Splitting a SQL script into statements (with where each one is, for
//! "run the statement under the caret"), and the placeholders a statement
//! has (`:name`, `?`, `$1`) with their binding as literals.
//!
//! The splitter is the editor's lexer and statement splitter
//! (`sqltools::lexer`, `sqltools::parser::split_statements`): quotes (`'text'`,
//! `"name"`, `` `name` ``, `[name]`), comments (`-- line`, `/* block */`, MySQL's `#`),
//! PostgreSQL's dollar quotes, the `DELIMITER` command and the `BEGIN ... END` body of a
//! trigger or a procedure, where the semicolons belong to the statement.  Whether `\`
//! escapes in a string depends on the dialect.

use crate::sqltools::dialect::Dialect;
use crate::sqltools::lexer::{TokenKind, tokenize};
use crate::sqltools::parser::split_statements;

/// One statement of a script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// Where it starts in the script (a byte offset; leading blanks and
    /// comments are not part of it).
    pub start: usize,
    /// Where it ends (after its `;` when it has one).
    pub end: usize,
    /// Its text, trimmed, without the closing `;`.
    pub text: String,
    /// Its first line (0-based).
    pub line: usize,
}

/// The statements of `sql`, in order (empty ones are dropped), when the dialect is not known:
/// standard strings (no `\` escapes) plus PostgreSQL's `E'...'`.
pub fn split(sql: &str) -> Vec<Statement> {
    split_for(sql, Dialect::Generic)
}

/// The statements of `sql` written in dialect `d`, in order (empty ones are dropped).  Built on
/// the editor's own lexer and splitter, so that what runs is what the editor shows: nested
/// block comments (PostgreSQL, DuckDB), `#` comments (MySQL), `[names]`, the `DELIMITER`
/// command of MySQL scripts and `BEGIN ... END` bodies (SQL-02).
pub fn split_for(sql: &str, d: Dialect) -> Vec<Statement> {
    let toks = tokenize(sql, d);
    let mut out = Vec::new();
    // The line of the last statement start: lines are counted from there on (SQL-32).
    let (mut seen_offset, mut seen_line) = (0usize, 0usize);
    for r in split_statements(sql, &toks, d) {
        if r.directive {
            continue;
        }
        let code = &toks[r.first..r.end];
        let (Some(first), Some(last)) = (
            code.iter().find(|t| !t.is_comment()),
            code.iter().rev().find(|t| !t.is_comment()),
        ) else {
            continue;
        };
        let (start, text_end) = (first.start, last.end);
        seen_line += sql[seen_offset..start]
            .bytes()
            .filter(|c| *c == b'\n')
            .count();
        seen_offset = start;
        out.push(Statement {
            start,
            end: r.terminator.map_or(text_end, |t| t.end),
            text: sql[start..text_end].trim().to_string(),
            line: seen_line,
        });
    }
    out
}

/// The statement the caret (a byte offset) is in or right after, when it
/// is between two: the one before (the usual "run what I just typed").
pub fn statement_at(statements: &[Statement], offset: usize) -> Option<usize> {
    if statements.is_empty() {
        return None;
    }
    if let Some(i) = statements
        .iter()
        .position(|s| offset >= s.start && offset <= s.end)
    {
        return Some(i);
    }
    // In the gap between two statements: the previous; before the first: the first.
    statements.iter().rposition(|s| s.end <= offset).or(Some(0))
}

/// A placeholder of a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placeholder {
    /// `:name`
    Named(String),
    /// `?`: the n-th (0-based).
    Positional(usize),
    /// `$1`: the number.
    Numbered(usize),
}

impl Placeholder {
    /// The placeholder as it is written in a statement (`:name`, `?`, `$1`).
    pub fn source_text(&self) -> String {
        match self {
            Placeholder::Named(n) => format!(":{n}"),
            Placeholder::Positional(_) => "?".into(),
            Placeholder::Numbered(n) => format!("${n}"),
        }
    }

    /// How the prompt names it.
    pub fn label(&self) -> String {
        match self {
            Placeholder::Named(n) => format!(":{n}"),
            Placeholder::Positional(i) => format!("? #{}", i + 1),
            Placeholder::Numbered(n) => format!("${n}"),
        }
    }
}

/// The places of `sql` (in dialect `d`) that are placeholders: `(byte range, placeholder)`.
/// Found among the lexer's tokens, so strings, quoted names and comments never hold one;
/// `@name` (a server variable) and DuckDB's `$name` are not placeholders (SQL-02).
fn scan_placeholders(sql: &str, d: Dialect) -> Vec<(std::ops::Range<usize>, Placeholder)> {
    let b = sql.as_bytes();
    let (mut out, mut n_pos) = (Vec::new(), 0usize);
    for t in tokenize(sql, d) {
        if t.kind != TokenKind::Param {
            continue;
        }
        let text = t.text(sql);
        let range = t.start..t.end;
        match text.as_bytes()[0] {
            b'?' => {
                // PostgreSQL's native parameters are `$1`: its `?`, `?|`, `?&` and `@?` are
                // operators.  In every dialect `?|`, `?&` and `@?` are (SQL-14).
                let operator = d == Dialect::Postgres
                    || matches!(b.get(t.end), Some(b'|' | b'&'))
                    || (t.start > 0 && b[t.start - 1] == b'@');
                if !operator {
                    out.push((range, Placeholder::Positional(n_pos)));
                    n_pos += 1;
                }
            }
            b':' => {
                // `x:y` (an array slice) is no placeholder: a name must not follow a name.
                if t.start == 0
                    || !(b[t.start - 1].is_ascii_alphanumeric() || b[t.start - 1] == b'_')
                {
                    out.push((range, Placeholder::Named(text[1..].to_string())));
                }
            }
            b'$' => {
                // Out of range (`$99999999999`): plain text, not a placeholder.
                if let Ok(n) = text[1..].parse() {
                    out.push((range, Placeholder::Numbered(n)));
                }
            }
            _ => {}
        }
    }
    out
}

/// The distinct placeholders of `sql`, in order of first appearance.
pub fn placeholders(sql: &str) -> Vec<Placeholder> {
    placeholders_for(sql, Dialect::Generic)
}

/// [`placeholders`] of `sql` written in dialect `d`.
pub fn placeholders_for(sql: &str, d: Dialect) -> Vec<Placeholder> {
    let mut seen: Vec<Placeholder> = Vec::new();
    for (_, p) in scan_placeholders(sql, d) {
        if !seen.contains(&p) {
            seen.push(p);
        }
    }
    seen
}

/// `value` (what the user typed in the prompt) as a SQL literal: `NULL`
/// and numbers stay as they are, anything else is a quoted string.
pub fn literal(value: &str) -> String {
    literal_for(value, Dialect::Generic)
}

/// [`literal`] in dialect `d` (MySQL's strings get their backslashes doubled too).
pub fn literal_for(value: &str, d: Dialect) -> String {
    let t = value.trim();
    if t.eq_ignore_ascii_case("null")
        || t.eq_ignore_ascii_case("true")
        || t.eq_ignore_ascii_case("false")
    {
        return t.to_ascii_uppercase();
    }
    // Digits, sign, point and exponent only: `inf`, `infinity` and `NaN` parse too.
    let numeric = !t.is_empty()
        && t.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E'))
        && t.parse::<f64>().is_ok()
        && !(t.len() > 1 && t.starts_with('0') && !t.starts_with("0."))
        && !t.eq_ignore_ascii_case("inf")
        && !t.eq_ignore_ascii_case("nan");
    if numeric {
        return t.to_string();
    }
    crate::dbdata::text_literal(d, value)
}

/// `sql` with every placeholder replaced by its value's literal
/// (`values` hold the user's answers, by placeholder).
pub fn bind(sql: &str, values: &[(Placeholder, String)]) -> String {
    bind_for(sql, values, Dialect::Generic)
}

/// [`bind`] for `sql` written in dialect `d`.
pub fn bind_for(sql: &str, values: &[(Placeholder, String)], d: Dialect) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut last = 0;
    for (range, p) in scan_placeholders(sql, d) {
        out.push_str(&sql[last..range.start]);
        match values.iter().find(|(q, _)| *q == p) {
            Some((_, v)) => out.push_str(&literal_for(v, d)),
            None => out.push_str(&sql[range.clone()]),
        }
        last = range.end;
    }
    out.push_str(&sql[last..]);
    out
}

/// The byte offset of the position `(line, col)` (both 0-based, `col` in
/// characters) in `text`; past the end of a line or of the text it is the
/// end of that line or text.
pub fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let mut start = 0;
    for (n, l) in text.split('\n').enumerate() {
        if n == line {
            let visible = l.strip_suffix('\r').unwrap_or(l);
            return start
                + visible
                    .char_indices()
                    .nth(col)
                    .map_or(visible.len(), |(i, _)| i);
        }
        start += l.len() + 1;
    }
    text.len()
}

/// The position `(line, col)` of the byte `offset` in `text`.
pub fn pos_of(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text[..text.floor_char_boundary(offset)];
    let line = before.bytes().filter(|b| *b == b'\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[line_start..].chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str) -> Vec<String> {
        split(sql).into_iter().map(|s| s.text).collect()
    }

    fn texts_in(sql: &str, d: Dialect) -> Vec<String> {
        split_for(sql, d).into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn a_case_after_a_closed_block_belongs_to_the_routine() {
        let p = "create procedure p(x int) begin begin set d = 0; end; case x when 1 then set d = 1; end case; set d = 2; end";
        assert_eq!(
            texts_in(&format!("{p}; select 1"), Dialect::MySql),
            [p, "select 1"]
        );
    }

    #[test]
    fn statements_are_split_at_semicolons_outside_quotes_and_comments() {
        let sql = "select 1; -- a; comment\nselect 'a;b', \"c;d\" from t; /* x; y */ select 3";
        assert_eq!(
            texts(sql),
            ["select 1", "select 'a;b', \"c;d\" from t", "select 3"]
        );
        assert_eq!(texts(""), Vec::<String>::new());
        assert_eq!(texts(" ;; \n ; "), Vec::<String>::new());
        assert_eq!(
            texts("select 'it''s; fine'; select 2"),
            ["select 'it''s; fine'", "select 2"]
        );
    }

    #[test]
    fn a_trigger_body_and_dollar_quotes_stay_one_statement() {
        let trigger = "CREATE TRIGGER t AFTER INSERT ON a BEGIN INSERT INTO b VALUES (1); UPDATE c SET x = 1; END; select 2";
        let t = texts(trigger);
        assert_eq!(t.len(), 2, "{t:?}");
        assert!(t[0].ends_with("END"));
        let pg = "CREATE FUNCTION f() RETURNS int AS $$ BEGIN RETURN 1; END; $$ LANGUAGE plpgsql; select f()";
        let p = texts_in(pg, Dialect::Postgres);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p[0].contains("RETURN 1;"));
        assert_eq!(
            texts_in("select $tag$ a; b $tag$; select $1", Dialect::Postgres),
            ["select $tag$ a; b $tag$", "select $1"]
        );
        // A CASE ... END in an ordinary statement does not hide the semicolon.
        assert_eq!(
            texts("select case when 1 then 2 end; select 3"),
            ["select case when 1 then 2 end", "select 3"]
        );
    }

    #[test]
    fn end_if_and_end_case_do_not_close_the_body() {
        let proc = "CREATE PROCEDURE p() BEGIN IF a THEN SET x = 1; END IF; WHILE b DO SET y = 2; END WHILE; CASE c WHEN 1 THEN SET z = 3; END CASE; SET w = 4; END; select 2";
        let t = texts(proc);
        assert_eq!(t.len(), 2, "{t:?}");
        assert!(t[0].ends_with("SET w = 4; END"));
        let nested = "CREATE TRIGGER t AFTER INSERT ON a FOR EACH ROW BEGIN BEGIN SET x = 1; END; IF a THEN SET y = 2; END IF; END; select 3";
        assert_eq!(texts(nested).len(), 2, "{:?}", texts(nested));
    }

    #[test]
    fn positions_and_lines_are_where_the_statements_are() {
        let sql = "-- first\nselect 1;\n\n  select 2;";
        let s = split(sql);
        assert_eq!((s[0].line, s[1].line), (1, 3));
        assert_eq!(&sql[s[0].start..s[0].end], "select 1;");
        assert_eq!(&sql[s[1].start..s[1].end], "select 2;");
    }

    #[test]
    fn the_caret_picks_a_statement() {
        let sql = "select 1;\nselect 2;\nselect 3";
        let s = split(sql);
        assert_eq!(statement_at(&s, 3), Some(0));
        assert_eq!(statement_at(&s, sql.find("select 2").unwrap() + 3), Some(1));
        // Right after a semicolon, at the start of a blank line: the one before.
        assert_eq!(statement_at(&s, sql.find('\n').unwrap() + 1), Some(1));
        assert_eq!(statement_at(&s, sql.len()), Some(2));
        assert_eq!(statement_at(&[], 0), None);
    }

    #[test]
    fn placeholders_are_found_outside_strings_and_casts() {
        let sql = "select * from t where a = :id and b = ? and c = :id and d = 'x :no ?' and e = x::int and f = ?";
        assert_eq!(
            placeholders(sql),
            [
                Placeholder::Named("id".into()),
                Placeholder::Positional(0),
                Placeholder::Positional(1)
            ]
        );
        assert_eq!(
            placeholders("select $2, $1, $2"),
            [Placeholder::Numbered(2), Placeholder::Numbered(1)]
        );
        assert!(placeholders("select '?' -- :x\n, 1").is_empty());
        assert_eq!(
            placeholders_for(
                "create function f(int) returns int as $$ begin return $1 + :x; end $$ language plpgsql; select :y",
                Dialect::Postgres
            ),
            [Placeholder::Named("y".into())]
        );
    }

    #[test]
    fn nested_block_comments_stay_comments_in_postgres() {
        // SQL-02
        let sql = "/* a /* b */ DROP TABLE t; */ SELECT 1;";
        assert_eq!(texts_in(sql, Dialect::Postgres), ["SELECT 1"]);
        assert_eq!(texts_in(sql, Dialect::DuckDb), ["SELECT 1"]);
    }

    #[test]
    fn hash_comments_are_comments_in_mysql() {
        // SQL-02
        assert_eq!(
            texts_in("# it's\nselect 1; select 2", Dialect::MySql).len(),
            2
        );
    }

    #[test]
    fn bracket_names_hold_quotes() {
        // SQL-02
        for d in [Dialect::Sqlite, Dialect::Generic] {
            assert_eq!(
                texts_in("SELECT [it's] FROM t; DELETE FROM u;", d),
                ["SELECT [it's] FROM t", "DELETE FROM u"],
                "{d:?}"
            );
        }
    }

    #[test]
    fn delimiter_directive_is_honoured() {
        // SQL-02
        let sql =
            "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; END//\nDELIMITER ;\nSELECT 2;";
        let t = texts_in(sql, Dialect::MySql);
        assert_eq!(t.len(), 2, "{t:?}");
        assert!(t.iter().all(|s| !s.contains("DELIMITER")), "{t:?}");
        assert!(
            t[0].starts_with("CREATE PROCEDURE") && t[0].ends_with("END"),
            "{t:?}"
        );
    }

    #[test]
    fn dollar_in_a_name_is_not_a_quote() {
        // SQL-02
        let t = texts_in(
            "SELECT a$b$ FROM t; DELETE FROM u; SELECT c$b$ FROM v",
            Dialect::MySql,
        );
        assert_eq!(t.len(), 3, "{t:?}");
    }

    #[test]
    fn lines_are_right_in_a_long_script() {
        // SQL-32
        let sql: String = (0..10_000).map(|i| format!("select {i};\n")).collect();
        let s = split(&sql);
        assert_eq!(s.len(), 10_000);
        assert!(s.iter().enumerate().all(|(i, x)| x.line == i));
    }

    #[test]
    fn postgres_question_mark_operators_are_not_placeholders() {
        // SQL-14
        assert_eq!(
            placeholders_for(
                "select d ? 'a', d ?| array['a'], d @? '$.a', $1",
                Dialect::Postgres
            ),
            [Placeholder::Numbered(1)]
        );
        assert_eq!(
            placeholders_for("select ?", Dialect::Sqlite),
            [Placeholder::Positional(0)]
        );
        assert!(placeholders_for("select d ?& e", Dialect::MySql).is_empty());
        assert!(placeholders_for("select 1 # what ?\n", Dialect::MySql).is_empty());
    }

    #[test]
    fn values_become_literals() {
        assert_eq!(literal("42"), "42");
        assert_eq!(literal("4.5"), "4.5");
        assert_eq!(literal("007"), "'007'");
        assert_eq!(literal("O'Brien"), "'O''Brien'");
        assert_eq!(literal(" null "), "NULL");
        assert_eq!(literal(""), "''");
        assert_eq!(literal("nan"), "'nan'");
        assert_eq!(literal("infinity"), "'infinity'");
        assert_eq!(literal("-1.5e3"), "-1.5e3");
        let sql = "select :a, ?, :a, ?";
        let bound = bind(
            sql,
            &[
                (Placeholder::Named("a".into()), "x".into()),
                (Placeholder::Positional(0), "1".into()),
                (Placeholder::Positional(1), "NULL".into()),
            ],
        );
        assert_eq!(bound, "select 'x', 1, 'x', NULL");
        assert_eq!(bind("select :left", &[]), "select :left");
    }

    #[test]
    fn backslashes_escape_only_where_the_dialect_says() {
        let t = |sql: &str, d: Dialect| {
            split_for(sql, d)
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
        };
        // MySQL / MariaDB: `\'` is a quote inside the string, in '...' and "...".
        assert_eq!(
            t(r"select 'a\'; b'; select 2", Dialect::MySql),
            [r"select 'a\'; b'", "select 2"]
        );
        assert_eq!(
            t(r#"select "a\"; b"; select 2"#, Dialect::MySql),
            [r#"select "a\"; b""#, "select 2"]
        );
        assert_eq!(
            t(r"select 'a\\'; select 2", Dialect::MySql),
            [r"select 'a\\'", "select 2"]
        );
        // Standard strings (PostgreSQL, SQLite, SQL Server / ODBC, DuckDB): `\` is a character.
        for d in [
            Dialect::Postgres,
            Dialect::Sqlite,
            Dialect::Generic,
            Dialect::DuckDb,
        ] {
            assert_eq!(
                t(r"select 'C:\'; select 2", d),
                [r"select 'C:\'", "select 2"],
                "{d:?}"
            );
            assert_eq!(
                t(r#"select "a\"; select 2"#, d),
                [r#"select "a\""#, "select 2"],
                "{d:?}"
            );
        }
        assert_eq!(
            texts(r"select 'C:\'; select 2"),
            [r"select 'C:\'", "select 2"]
        );
        // PostgreSQL's E'...' takes them; a name ending in e does not make one.
        assert_eq!(
            t(r"select E'a\'; b'; select 2", Dialect::Postgres),
            [r"select E'a\'; b'", "select 2"]
        );
        assert_eq!(
            t(r"select e'a\'; b'; select 2", Dialect::Generic),
            [r"select e'a\'; b'", "select 2"]
        );
        assert_eq!(
            t(r"select 1 as name'x\'; select 2", Dialect::Postgres).len(),
            2
        );
        // SQLite has no escape strings.
        assert_eq!(
            t(r"select E'a\'; select 2", Dialect::Sqlite),
            [r"select E'a\'", "select 2"]
        );
    }

    #[test]
    fn placeholders_and_literals_follow_the_dialect() {
        assert!(placeholders_for(r"select 'it\'s :x'", Dialect::MySql).is_empty());
        assert_eq!(
            placeholders_for(r"select 'C:\' || :x", Dialect::Sqlite),
            [Placeholder::Named("x".into())]
        );
        assert!(placeholders_for(r"select E'it\'s :x'", Dialect::Postgres).is_empty());
        assert_eq!(literal_for(r"a\", Dialect::MySql), r"'a\\'");
        assert_eq!(literal_for(r"a\", Dialect::Postgres), r"'a\'");
        assert_eq!(
            bind_for(
                "select :a",
                &[(Placeholder::Named("a".into()), r"x\' or 1=1 -- ".into())],
                Dialect::MySql
            ),
            r"select 'x\\'' or 1=1 -- '"
        );
    }

    #[test]
    fn positions_and_offsets_agree() {
        let t = "select 1;\r\nselect \u{e9}, 2;\nx";
        for off in [
            0,
            3,
            9,
            t.find('\u{e9}').unwrap(),
            t.find(", 2").unwrap(),
            t.len(),
        ] {
            let (l, c) = pos_of(t, off);
            assert_eq!(offset_of(t, l, c), off, "{off}");
        }
        assert_eq!(pos_of(t, t.find('2').unwrap()), (1, 10));
        assert_eq!(
            offset_of(t, 0, 99),
            9,
            "past the end of a line: its end, before the \\r"
        );
        assert_eq!(offset_of(t, 9, 0), t.len());
    }
}
