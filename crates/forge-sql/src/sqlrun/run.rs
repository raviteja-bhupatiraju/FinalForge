//! Running SQL on a connection component: a statement that returns rows
//! becomes a [`ResultSet`] (a page of it, the next page on "fetch more"),
//! one that does not reports the rows it changed.  Transactions are the
//! connection's own (`AutoCommit` off is the editor's manual mode).
//!
//! The engines of the IDE live on the UI thread (the data package keeps
//! its connections per thread), so a statement runs there and cannot be
//! interrupted; a script is run statement by statement with the window
//! alive between them, and Cancel stops it before the next one.

use std::time::Instant;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::FieldKind;
use ccl::reflect::Value;

use super::result::{Cell, ColKind, Column, ResultSet, Source};
use super::shape::{Shape, statement_shape};
use crate::dbspec::{ConnectionSpec, DbEngine};
use crate::sqltools::dialect::Dialect;

/// What a statement did.
#[derive(Clone, Debug)]
pub enum Outcome {
    Rows(ResultSet),
    /// A statement without rows: the rows it changed (when the engine counts them).
    Done {
        affected: usize,
        millis: u128,
    },
}

/// The first word of `sql`, lower case, past blanks and comments.
pub fn first_word(sql: &str) -> String {
    first_word_for(sql, Dialect::Generic)
}

/// [`first_word`] for the comments of `d`.
pub fn first_word_for(sql: &str, d: Dialect) -> String {
    super::shape::first_word_for(sql, d)
}

/// Whether `sql` returns rows (is opened as a query) rather than executed.
pub fn returns_rows(sql: &str) -> bool {
    returns_rows_for(sql, Dialect::Generic)
}

/// [`returns_rows`] for the dialect `d`: `INSERT ... RETURNING`, `CALL` and `EXEC` give rows
/// (SQL-21).
pub fn returns_rows_for(sql: &str, d: Dialect) -> bool {
    matches!(statement_shape(sql, d), Shape::Rows { .. })
}

/// Whether a result page can be cut with `LIMIT` (a plain `SELECT`/`WITH`).
pub(crate) fn can_wrap(sql: &str) -> bool {
    can_wrap_for(sql, Dialect::Generic)
}

/// [`can_wrap`] for the dialect `d`: not a data-modifying `WITH`, `SELECT ... INTO`, `FOR UPDATE`
/// or a statement with its own `LIMIT`.
pub(crate) fn can_wrap_for(sql: &str, d: Dialect) -> bool {
    statement_shape(sql, d) == (Shape::Rows { wrappable: true })
}

/// A result set (without its sql, offset and time) from the fields and rows an engine gave.
pub(crate) fn result_set(fields: &[ccl::db::Field], rows: &[ccl::db::Row]) -> ResultSet {
    let columns = fields
        .iter()
        .map(|f| Column {
            name: f.name.clone(),
            kind: col_kind(f.kind),
        })
        .collect();
    let rows = rows
        .iter()
        .map(|row| {
            row.values
                .iter()
                .map(|v| {
                    if v.is_null() {
                        Cell::null()
                    } else {
                        Cell::text(v.display())
                    }
                })
                .collect()
        })
        .collect();
    ResultSet {
        columns,
        rows,
        ..Default::default()
    }
}

fn col_kind(k: FieldKind) -> ColKind {
    if k.is_numeric() {
        return ColKind::Number;
    }
    match k {
        FieldKind::Text => ColKind::Text,
        FieldKind::Boolean => ColKind::Bool,
        FieldKind::Blob => ColKind::Blob,
        _ => ColKind::Other,
    }
}

/// A connection component for `spec`, connected.  `manual`: no
/// auto-commit (a transaction is open until Commit or Rollback).
pub fn connect(app: &mut App, spec: &ConnectionSpec, manual: bool) -> Result<ComponentId, String> {
    let id = spec.make(app)?;
    if manual && let Some(c) = app.get_dyn_mut(id) {
        let _ = c.set_prop("AutoCommit", Value::Bool(false));
    }
    if let Err(e) = ccl::db::transaction::connect(app, id) {
        app.destroy(id);
        return Err(e);
    }
    Ok(id)
}

/// Closes and frees the connection (an open transaction is rolled back by the engine).
pub fn disconnect(app: &mut App, conn: ComponentId) {
    let _ = ccl::db::transaction::disconnect(app, conn);
    app.destroy(conn);
}

/// Whether the connection has a transaction open.
pub fn in_transaction(app: &App, conn: ComponentId) -> bool {
    ccl::db::transaction::transaction_depth(app, conn) > 0
}

pub fn commit(app: &mut App, conn: ComponentId) -> Result<(), String> {
    if !in_transaction(app, conn) {
        return Ok(());
    }
    ccl::db::transaction::commit(app, conn, false)
}

pub fn rollback(app: &mut App, conn: ComponentId) -> Result<(), String> {
    if !in_transaction(app, conn) {
        return Ok(());
    }
    ccl::db::transaction::rollback(app, conn, false)
}

/// Switches between auto-commit and manual commit on a connected
/// connection: manual starts a transaction at once, auto commits what is open.
pub fn set_manual(app: &mut App, conn: ComponentId, manual: bool) -> Result<(), String> {
    if let Some(c) = app.get_dyn_mut(conn) {
        let _ = c.set_prop("AutoCommit", Value::Bool(!manual));
    }
    if manual {
        if !in_transaction(app, conn) {
            ccl::db::transaction::start_transaction(app, conn)?;
        }
        Ok(())
    } else {
        commit(app, conn)
    }
}

/// Runs the statement `sql`.  A row-returning one gives the page of at
/// most `limit` rows from row `offset` (`more` set when there are more).
pub fn run_statement(
    app: &mut App,
    conn: ComponentId,
    engine: DbEngine,
    sql: &str,
    limit: usize,
    offset: usize,
) -> Result<Outcome, String> {
    let sql = sql.trim().trim_end_matches(';').trim_end();
    if sql.is_empty() {
        return Err("there is nothing to run".into());
    }
    let started = Instant::now();
    let d = engine.dialect();
    if !returns_rows_for(sql, d) {
        let n = ccl::db::transaction::exec_sql(app, conn, sql)?;
        return Ok(Outcome::Done {
            affected: n,
            millis: started.elapsed().as_millis(),
        });
    }
    let mut result = if can_wrap_for(sql, d) {
        let wrapped = page_of(sql, d, limit, offset);
        match open(app, conn, engine, &wrapped) {
            Ok(r) => r,
            Err(e) if runs_unpaged_after(engine, &e) => {
                open_all(app, conn, engine, sql, limit, offset)?
            }
            Err(e) => return Err(e),
        }
    } else {
        open_all(app, conn, engine, sql, limit, offset)?
    };
    if result.rows.len() > limit {
        result.rows.truncate(limit);
        result.more = true;
    }
    result.sql = sql.to_string();
    result.offset = offset;
    result.millis = started.elapsed().as_millis();
    Ok(Outcome::Rows(result))
}

/// The statement for the rows `offset..offset + limit + 1` of `sql` (one more than the page, to
/// know whether there is a next one).
pub(crate) fn page_of(sql: &str, d: Dialect, limit: usize, offset: usize) -> String {
    crate::dbdata::viewer::page_sql(d, sql, limit.saturating_add(1), offset)
}

/// Whether the paged form of a statement failed with `e` for being paged, so that the statement
/// is run as it is.  Any other failure is the statement's own: it is not run a second time
/// (SQL-22).  PostgreSQL takes every paged form, and its failed statement aborts an open
/// transaction: the second try would hide the real error.
pub(crate) fn runs_unpaged_after(engine: DbEngine, e: &str) -> bool {
    match engine {
        DbEngine::Postgres => false,
        // The driver may be any database's, and each words its refusal its own way.
        DbEngine::Odbc => {
            e != super::session::cancelled_text() && !e.to_ascii_lowercase().contains("timeout")
        }
        DbEngine::Sqlite | DbEngine::MySql => super::session::derived_table_refusal(e),
    }
}

/// The statement as it is, its rows `offset..offset + limit + 1` kept.
fn open_all(
    app: &mut App,
    conn: ComponentId,
    engine: DbEngine,
    sql: &str,
    limit: usize,
    offset: usize,
) -> Result<ResultSet, String> {
    let mut r = open(app, conn, engine, sql)?;
    if offset > 0 {
        r.rows.drain(..offset.min(r.rows.len()));
    }
    r.rows.truncate(limit + 1);
    Ok(r)
}

/// Opens `sql` as a query on `conn` and takes its fields and rows.
fn open(
    app: &mut App,
    conn: ComponentId,
    engine: DbEngine,
    sql: &str,
) -> Result<ResultSet, String> {
    let class = engine.query_class();
    let mut q = app
        .classes
        .construct(&class)
        .ok_or_else(|| format!("the {} engine is not here", engine.caption()))?;
    q.set_prop("Connection", Value::Ref(Some(conn)))
        .map_err(|e| format!("{e:?}"))?;
    q.set_prop(
        "SQL",
        Value::List(sql.lines().map(str::to_string).collect()),
    )
    .map_err(|e| format!("{e:?}"))?;
    let q = app.insert_boxed(q, None);
    let opened = app.open_data_set(q);
    let out = opened.and_then(|()| {
        let ds = app
            .get_dyn(q)
            .and_then(|c| c.as_data_set())
            .ok_or("not a dataset")?;
        let core = ds.core();
        Ok(result_set(core.fields(), core.rows()))
    });
    app.destroy(q);
    out
}

/// The `EXPLAIN` statement for `sql` on `engine` (`analyze` also runs it).
pub fn explain_sql(engine: DbEngine, sql: &str, analyze: bool) -> Result<String, String> {
    let sql = sql.trim().trim_end_matches(';').trim_end();
    Ok(match engine {
        DbEngine::Sqlite => {
            if analyze {
                return Err(
                    "SQLite has no EXPLAIN ANALYZE: it shows the plan (EXPLAIN QUERY PLAN)".into(),
                );
            }
            format!("EXPLAIN QUERY PLAN {sql}")
        }
        DbEngine::Postgres => {
            if analyze {
                format!("EXPLAIN (ANALYZE, BUFFERS) {sql}")
            } else {
                format!("EXPLAIN {sql}")
            }
        }
        DbEngine::MySql => {
            if analyze {
                format!("EXPLAIN ANALYZE {sql}")
            } else {
                format!("EXPLAIN {sql}")
            }
        }
        DbEngine::Odbc => {
            return Err("an ODBC source has no common EXPLAIN: ask the driver's database".into());
        }
    })
}

/// A plan as text: SQLite's `id, parent, notused, detail` rows as an indented
/// tree, other engines' plan lines as they are.
pub fn plan_text(engine: DbEngine, r: &ResultSet) -> String {
    let col = |name: &str| r.column_index(name);
    if engine == DbEngine::Sqlite
        && let (Some(id), Some(parent), Some(detail)) = (col("id"), col("parent"), col("detail"))
    {
        let parse = |c: &Cell| c.text.trim().parse::<i64>().unwrap_or(0);
        let mut depth_of: Vec<(i64, usize)> = Vec::new();
        let mut out = String::new();
        for row in &r.rows {
            let (i, p) = (parse(&row[id]), parse(&row[parent]));
            let depth = depth_of
                .iter()
                .find(|(x, _)| *x == p)
                .map_or(0, |(_, d)| d + 1);
            depth_of.push((i, depth));
            out.push_str(&format!("{}{}\n", "  ".repeat(depth), row[detail].text));
        }
        return out;
    }
    // One plan line per row (PostgreSQL), MySQL's table as text.
    if r.columns.len() == 1 {
        return r
            .rows
            .iter()
            .map(|row| row.last().map_or(String::new(), |c| c.text.clone()))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut out = r
        .columns
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>()
        .join("\t");
    for row in &r.rows {
        out.push('\n');
        out.push_str(&row.iter().map(|c| c.shown()).collect::<Vec<_>>().join("\t"));
    }
    out
}

/// The primary key of the table `sql` reads, when the result can be edited:
/// the table's key columns must all be in the result.
pub fn editable_source(
    app: &mut App,
    conn: ComponentId,
    engine: DbEngine,
    sql: &str,
    result: &ResultSet,
) -> Option<Source> {
    let _ = engine;
    let table = super::edit::single_table(sql)?;
    let schema = ccl::db::schema::of_connection(app, conn).ok()?;
    editable_source_of(&schema, &table, result)
}

/// [`editable_source`] on a schema already read (SQL-08: a window keeps the schema of its
/// connection instead of reading the catalog after every `SELECT`).
pub fn editable_source_in(
    schema: &ccl::db::schema::Schema,
    sql: &str,
    result: &ResultSet,
) -> Option<Source> {
    let table = super::edit::single_table(sql)?;
    editable_source_of(schema, &table, result)
}

fn editable_source_of(
    schema: &ccl::db::schema::Schema,
    table: &str,
    result: &ResultSet,
) -> Option<Source> {
    let info = table_for(schema, table)?;
    // Every column of the result must be a column of the table: a name that only looks like
    // one (an alias) would put another column's values under a key's name (SQL-03).
    if result.columns.iter().any(|c| {
        !info
            .columns
            .iter()
            .any(|x| x.name.eq_ignore_ascii_case(&c.name))
    }) {
        return None;
    }
    if info.primary_key.is_empty()
        || !info
            .primary_key
            .iter()
            .all(|k| result.column_index(k).is_some())
    {
        return None;
    }
    Some(Source::new(table.to_string(), info))
}

/// The parts of a table name as written (`"a.b"`, `main.t`, `[dbo].[t]`), unquoted: parts are
/// separated by `.` outside quotes, a doubled quote character inside a quoted part is one.
pub fn name_parts(written: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = written.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    if q != ']' && chars.peek() == Some(&q) {
                        cur.push(q);
                        chars.next();
                    } else {
                        quote = None;
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '`' => quote = Some(c),
                '[' => quote = Some(']'),
                '.' => parts.push(std::mem::take(&mut cur)),
                c => cur.push(c),
            },
        }
    }
    parts.push(cur);
    parts
}

/// The table of `schema` that the name `written` in a statement means: with a schema part it
/// is that schema's; without one, the only table of the name, else the one in the default
/// schema (none, `public`, `main`, `dbo`); `None` when still ambiguous.
fn table_for<'a>(
    schema: &'a ccl::db::schema::Schema,
    written: &str,
) -> Option<&'a ccl::db::schema::TableInfo> {
    let parts = name_parts(written);
    let bare = parts.last()?;
    let wanted_schema = match parts.len() {
        0 | 1 => None,
        2 => Some(parts[0].as_str()),
        n => Some(parts[n - 2].as_str()),
    };
    let named: Vec<&ccl::db::schema::TableInfo> = schema
        .tables
        .iter()
        .filter(|t| {
            t.name.eq_ignore_ascii_case(bare) && matches!(t.kind, ccl::db::schema::TableKind::Table)
        })
        .collect();
    match wanted_schema {
        Some(s) => named.into_iter().find(|t| t.schema.eq_ignore_ascii_case(s)),
        None => match named.len() {
            0 => None,
            1 => Some(named[0]),
            _ => {
                let default: Vec<_> = named
                    .into_iter()
                    .filter(|t| {
                        ["", "public", "main", "dbo"]
                            .iter()
                            .any(|d| t.schema.eq_ignore_ascii_case(d))
                    })
                    .collect();
                (default.len() == 1).then(|| default[0])
            }
        },
    }
}

/// The primary key of the table `written` in `schema` (SQL-07).
pub fn key_for(schema: &ccl::db::schema::Schema, written: &str) -> Option<Vec<String>> {
    table_for(schema, written).map(|t| t.primary_key.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_odbc_source_gets_the_page_form_of_the_data_viewer() {
        let d = DbEngine::Odbc.dialect();
        let p = page_of("SELECT a FROM t", d, 10, 20);
        assert!(!p.contains("LIMIT"), "{p}");
        assert!(
            p.ends_with("ORDER BY 1 OFFSET 20 ROWS FETCH NEXT 11 ROWS ONLY"),
            "{p}"
        );
        assert_eq!(
            page_of("SELECT a FROM t ORDER BY a", d, 10, 0),
            "SELECT a FROM t ORDER BY a\nOFFSET 0 ROWS FETCH NEXT 11 ROWS ONLY"
        );
    }

    #[test]
    fn what_an_odbc_driver_refuses_is_run_as_it_is_and_what_was_stopped_is_not() {
        let odbc = DbEngine::Odbc;
        assert!(runs_unpaged_after(odbc, "syntax error near OFFSET"));
        assert!(!runs_unpaged_after(odbc, "Query timeout expired"));
        assert!(!runs_unpaged_after(
            odbc,
            crate::sqlrun::session::cancelled_text()
        ));
        assert!(!runs_unpaged_after(DbEngine::Sqlite, "syntax error"));
        assert!(!runs_unpaged_after(
            DbEngine::Postgres,
            "duplicate column name"
        ));
    }

    #[test]
    fn returns_rows_tells_queries_from_commands() {
        for s in [
            "select 1",
            "  -- c\n SELECT 1",
            "/* x */ with a as (select 1) select * from a",
            "(select 1)",
            "values (1)",
            "show tables",
            "explain select 1",
            "pragma table_info(t)",
            "PRAGMA user_version",
        ] {
            assert!(returns_rows(s), "{s}");
        }
        for s in [
            "insert into t values (1)",
            "update t set a = 1",
            "delete from t",
            "create table t (a int)",
            "pragma foreign_keys = on",
            "drop table t",
            "begin",
            "commit",
            "",
        ] {
            assert!(!returns_rows(s), "{s}");
        }
        assert_eq!(first_word("  /* x */ -- y\n  Select 1"), "select");
    }

    #[test]
    fn only_a_plain_select_is_cut_into_pages() {
        assert!(can_wrap("select * from t"));
        assert!(can_wrap("with a as (select 1 limit 1) select * from a"));
        assert!(!can_wrap("select * from t limit 5"));
        assert!(!can_wrap("select * from t order by a LIMIT 5 offset 2"));
        assert!(!can_wrap("pragma table_info(t)"));
        assert!(
            can_wrap("select 'limit' as a, (select 1 limit 1) from t"),
            "a LIMIT in a string or a subquery is not the statement's"
        );
        assert!(
            can_wrap("select * from big -- no limit here\nwhere x = 1"),
            "nor one in a comment"
        );
        assert!(!can_wrap("select * from t /* don't */\nLIMIT\n10"));
    }

    fn table(schema: &str, name: &str, pk: &[&str]) -> ccl::db::schema::TableInfo {
        ccl::db::schema::TableInfo {
            schema: schema.into(),
            name: name.into(),
            kind: ccl::db::schema::TableKind::Table,
            columns: Vec::new(),
            primary_key: pk.iter().map(|s| s.to_string()).collect(),
            foreign_keys: Vec::new(),
            indexes: Vec::new(),
        }
    }

    #[test]
    fn names_split_into_unquoted_parts() {
        // SQL-07
        assert_eq!(name_parts("main.t"), ["main", "t"]);
        assert_eq!(name_parts("\"Order Details\""), ["Order Details"]);
        assert_eq!(name_parts("\"a.b\""), ["a.b"]);
        assert_eq!(name_parts("[dbo].[t]"), ["dbo", "t"]);
        assert_eq!(name_parts("`a``b`.c"), ["a`b", "c"]);
    }

    #[test]
    fn the_key_of_the_right_schema_is_chosen() {
        // SQL-07
        let schema = ccl::db::schema::Schema {
            tables: vec![
                table("archive", "orders", &["id", "version"]),
                table("public", "orders", &["id"]),
                table("public", "solo", &["k"]),
                table("a", "dup", &["x"]),
                table("b", "dup", &["y"]),
            ],
        };
        assert_eq!(
            key_for(&schema, "archive.orders").unwrap(),
            ["id", "version"]
        );
        assert_eq!(key_for(&schema, "public.orders").unwrap(), ["id"]);
        assert_eq!(
            key_for(&schema, "orders").unwrap(),
            ["id"],
            "the default schema wins"
        );
        assert_eq!(key_for(&schema, "solo").unwrap(), ["k"]);
        assert_eq!(key_for(&schema, "dup"), None, "ambiguous: not editable");
        assert_eq!(key_for(&schema, "nowhere.orders"), None);
    }

    #[test]
    fn explain_is_per_engine() {
        assert_eq!(
            explain_sql(DbEngine::Sqlite, "select 1;", false).unwrap(),
            "EXPLAIN QUERY PLAN select 1"
        );
        assert!(explain_sql(DbEngine::Sqlite, "select 1", true).is_err());
        assert_eq!(
            explain_sql(DbEngine::Postgres, "select 1", true).unwrap(),
            "EXPLAIN (ANALYZE, BUFFERS) select 1"
        );
        assert_eq!(
            explain_sql(DbEngine::MySql, "select 1", false).unwrap(),
            "EXPLAIN select 1"
        );
        assert!(explain_sql(DbEngine::Odbc, "select 1", false).is_err());
    }

    #[test]
    fn a_sqlite_plan_is_a_tree() {
        let r = ResultSet {
            columns: ["id", "parent", "notused", "detail"]
                .iter()
                .map(|n| Column {
                    name: n.to_string(),
                    kind: ColKind::Text,
                })
                .collect(),
            rows: [
                ("2", "0", "SCAN a"),
                ("5", "2", "SEARCH b USING INDEX"),
                ("9", "0", "USE TEMP B-TREE"),
            ]
            .iter()
            .map(|(i, p, d)| {
                vec![
                    Cell::text(*i),
                    Cell::text(*p),
                    Cell::text("0"),
                    Cell::text(*d),
                ]
            })
            .collect(),
            ..Default::default()
        };
        assert_eq!(
            plan_text(DbEngine::Sqlite, &r),
            "SCAN a\n  SEARCH b USING INDEX\nUSE TEMP B-TREE\n"
        );
    }
}
