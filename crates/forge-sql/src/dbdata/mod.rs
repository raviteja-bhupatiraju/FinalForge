//! The Database Explorer's data tools, free of windows so that they are tested headless:
//! browsing a table page by page ([`viewer`]), exporting ([`formats`]) and importing
//! ([`import`]) data, copying tables between databases ([`transfer`]), comparing two tables
//! and making the script that brings one to the other ([`compare`]), generating test data
//! ([`mock`]), profiling columns ([`profile`]) and small value utilities ([`util`]).
//!
//! Everything talks to a database through [`Db`]: a blocking `query` and `exec`.  The windows
//! give it a [`RunnerDb`] (a connection of its own on a thread of its own, see
//! `ccl::db::runner`) and keep their messages going between the pages the tools ask for, so
//! a long copy never freezes the IDE and can be canceled from the progress callback.

pub mod compare;
pub mod formats;
pub mod import;
pub mod mock;
pub mod mockset;
pub mod profile;
pub mod transfer;
pub mod util;
pub mod viewer;

use std::time::Duration;

use ccl::db::FieldKind;
use ccl::db::engine::JobOutput;
use ccl::db::runner::{Run, StatementRunner};

use crate::sqlrun::result::{Cell, ColKind, ResultSet};
use crate::sqltools::dialect::Dialect;

/// The message of an operation that the user stopped.
pub const CANCELLED: &str = "canceled";

/// What a long operation reports now and then; it answers `false` to stop.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
    pub note: String,
}

/// The callback of a long operation: `false` cancels it.
pub type Report<'a> = &'a mut dyn FnMut(&Progress) -> bool;

/// The statement that opens a transaction in dialect `d`.
pub(crate) fn begin_sql(d: Dialect) -> &'static str {
    if d == Dialect::MySql {
        "START TRANSACTION"
    } else {
        "BEGIN"
    }
}

/// Why the `COMMIT` a user asked for failed.
pub struct CommitError {
    /// The transaction is still open, with all its work.
    pub open: bool,
    pub text: String,
}

/// Commits the transaction a user drives, each statement sent through `exec`.  SQLite keeps one
/// it could not commit (a lock, a deferred key): it stays open, to be mended and committed
/// again.  Elsewhere none is open after a failure.
pub fn commit_by_user(
    d: Dialect,
    exec: &mut dyn FnMut(&str) -> Result<(), String>,
) -> Result<(), CommitError> {
    let Err(e) = exec("COMMIT") else {
        return Ok(());
    };
    // Some errors (a full disk) end the transaction in SQLite too: only an open one refuses `BEGIN`.
    let open =
        d == Dialect::Sqlite && exec("BEGIN").is_err_and(|e| e.contains("within a transaction"));
    if !open {
        let _ = exec("ROLLBACK");
    }
    let text = if !open {
        crate::sqlrun::session::rolled_back_text(e)
    } else {
        format!("{e} (the transaction is still open: commit it again or roll it back)")
    };
    Err(CommitError { open, text })
}

/// Commits a transaction the program itself began; one that cannot be is rolled back, so that
/// none is open either way.
pub fn commit_or_roll_back(db: &mut dyn Db) -> Result<(), String> {
    db.exec("COMMIT").map(drop).map_err(|e| {
        let _ = db.exec("ROLLBACK");
        crate::sqlrun::session::rolled_back_text(e)
    })
}

/// A callback that never cancels (tests, short operations).
pub fn no_report() -> impl FnMut(&Progress) -> bool {
    |_| true
}

/// A database, as the tools use it.
pub trait Db {
    fn dialect(&self) -> Dialect;
    /// Runs a statement that returns rows.
    fn query(&mut self, sql: &str) -> Result<ResultSet, String>;
    /// Runs a statement that does not; the rows it changed.
    fn exec(&mut self, sql: &str) -> Result<usize, String>;

    /// Calls `each` with the rows of the query `sql`, `page` rows at a time (the query as it is
    /// when it cannot be cut), until it says `false` or the rows end.  The query should have an
    /// `ORDER BY` for the pages to fit.
    fn for_each_page(
        &mut self,
        sql: &str,
        page: usize,
        each: &mut dyn FnMut(&ResultSet) -> bool,
    ) -> Result<(), String> {
        let sql = sql.trim().trim_end_matches(';').trim_end().to_string();
        if !crate::sqlrun::run::returns_rows(&sql) || !wrappable(&sql) {
            let rs = self.query(&sql)?;
            each(&rs);
            return Ok(());
        }
        // A page of no rows would never reach the end.
        let page = page.max(1);
        let mut offset = 0usize;
        loop {
            let wrapped = viewer::page_sql(self.dialect(), &sql, page, offset);
            let rs = match self.query(&wrapped) {
                Ok(rs) => rs,
                // An ODBC source need not be SQL Server: when it refuses the paged form, the
                // statement as it is (SQL-09).
                Err(_) if offset == 0 && self.dialect() == Dialect::Generic => {
                    let rs = self.query(&sql)?;
                    each(&rs);
                    return Ok(());
                }
                Err(e) => return Err(e),
            };
            let n = rs.rows.len();
            if n > 0 && !each(&rs) {
                return Ok(());
            }
            if n < page {
                return Ok(());
            }
            offset += page;
        }
    }

    /// [`for_each_page`](Db::for_each_page) inside a read transaction, so that the pages are
    /// cut from one snapshot where the engine has them (PostgreSQL repeatable read, MySQL
    /// consistent snapshot, SQLite and DuckDB a transaction); the transaction always ends
    /// (SQL-10).  When the connection is already in a transaction the `BEGIN` fails and the
    /// pages are read in that one.
    fn for_each_page_consistent(
        &mut self,
        sql: &str,
        page: usize,
        each: &mut dyn FnMut(&ResultSet) -> bool,
    ) -> Result<(), String> {
        let started = self.begin_snapshot();
        let r = self.for_each_page(sql, page, each);
        if started {
            let _ = self.exec("COMMIT");
        }
        r
    }

    /// Opens the read transaction of [`for_each_page_consistent`](Db::for_each_page_consistent);
    /// whether one was opened (and so has to be committed).
    fn begin_snapshot(&mut self) -> bool {
        let begin = match self.dialect() {
            Dialect::Postgres => Some("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ"),
            Dialect::MySql => Some("START TRANSACTION WITH CONSISTENT SNAPSHOT"),
            Dialect::Sqlite | Dialect::DuckDb => Some("BEGIN"),
            Dialect::Generic => None,
        };
        begin.is_some_and(|b| self.exec(b).is_ok())
    }

    /// Keyset paging (SQL-10): the rows of `select` (a `SELECT` without `ORDER BY` or `LIMIT`)
    /// in the order of the unique key `key` (unquoted column names of the result), `page` rows at
    /// a time, each page starting after the last key of the one before
    /// (`WHERE (k1, k2) > (v1, v2)`), so a page costs the same however deep it is.  Runs in a
    /// snapshot like [`for_each_page_consistent`](Db::for_each_page_consistent).  Engines without
    /// row values (ODBC) page by offset on the same order.
    fn for_each_page_keyed(
        &mut self,
        select: &str,
        key: &[String],
        page: usize,
        each: &mut dyn FnMut(&ResultSet) -> bool,
    ) -> Result<(), String> {
        let d = self.dialect();
        let order = key
            .iter()
            .map(|k| d.quote_ident(k, false))
            .collect::<Vec<_>>()
            .join(", ");
        if key.is_empty() || d == Dialect::Generic {
            let sql = if key.is_empty() {
                select.to_string()
            } else {
                format!("SELECT * FROM (\n{select}\n) AS rs_key ORDER BY {order}")
            };
            return self.for_each_page_consistent(&sql, page, each);
        }
        let started = self.begin_snapshot();
        let r = (|| -> Result<(), String> {
            let page = page.max(1);
            let mut last: Option<Vec<String>> = None;
            loop {
                let sql = match &last {
                    None => format!("{select}\nORDER BY {order}\nLIMIT {page}"),
                    Some(vals) => format!(
                        "SELECT * FROM (\n{select}\n) AS rs_key WHERE ({order}) > ({})\nORDER BY {order}\nLIMIT {page}",
                        vals.join(", ")
                    ),
                };
                let rs = self.query(&sql)?;
                let n = rs.rows.len();
                if n > 0 && !each(&rs) {
                    return Ok(());
                }
                if n < page {
                    return Ok(());
                }
                let Some(row) = rs.rows.last() else {
                    return Ok(());
                };
                let mut vals = Vec::with_capacity(key.len());
                for k in key {
                    let at = rs
                        .columns
                        .iter()
                        .position(|c| c.name.eq_ignore_ascii_case(k));
                    match at.and_then(|i| row.get(i).map(|c| (c, rs.columns[i].kind))) {
                        Some((c, kind)) if !c.null => vals.push(literal(d, c, kind)),
                        _ => {
                            return Err(format!(
                                "key column {k} is missing or NULL: the rows cannot be paged by it"
                            ));
                        }
                    }
                }
                last = Some(vals);
            }
        })();
        if started {
            let _ = self.exec("COMMIT");
        }
        r
    }
}

/// Whether the key column of declared type `decl` can be paged by comparing its text: whole
/// numbers, uuids and plain text (not floats, dates, bytes or types the text does not carry whole).
pub fn keyset_type(decl: &str) -> bool {
    let first = decl
        .trim()
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or("")
        .to_string();
    matches!(
        first.as_str(),
        "int"
            | "integer"
            | "bigint"
            | "smallint"
            | "tinyint"
            | "mediumint"
            | "int2"
            | "int4"
            | "int8"
            | "serial"
            | "bigserial"
            | "smallserial"
            | "uuid"
            | "text"
            | "varchar"
    )
}

/// Whether a statement can be a derived table (a plain `SELECT`/`WITH` without its own limit).
fn wrappable(sql: &str) -> bool {
    // Its own `LIMIT` on any line (not one in a string, a comment or a subquery).
    crate::sqlrun::run::can_wrap(sql)
}

/// A connection of its own on a thread of its own.
pub struct RunnerDb {
    runner: StatementRunner,
    dialect: Dialect,
    /// How long one statement may take.
    pub limit: Duration,
}

impl RunnerDb {
    /// A database for `engine` (`"sqlite"`, `"duckdb"`, `"postgres"`, `"mysql"`, `"odbc"`) and a
    /// connection component's `engine_params`.  Call it on the UI thread.
    pub fn open(engine: &str, params: &[(String, String)]) -> Result<RunnerDb, String> {
        Ok(RunnerDb {
            runner: StatementRunner::new(engine, params)?,
            dialect: Dialect::from_engine(engine),
            limit: Duration::from_secs(900),
        })
    }

    pub fn runner(&self) -> &StatementRunner {
        &self.runner
    }

    /// Starts a statement without waiting for it (a window that keeps its messages going polls the run).
    pub fn start(&self, sql: &str, query: bool) -> Run {
        self.runner.run(sql, query)
    }

    fn finish(&self, run: Run) -> Result<JobOutput, String> {
        run.wait(self.limit).unwrap_or_else(|| {
            self.runner.cancel();
            Err("the statement did not finish in time".into())
        })
    }
}

impl RunnerDb {
    /// Runs `sql` (rows back) keeping a window's messages going: `pump` is called about every
    /// millisecond while the statement runs and answers `false` to cancel it.
    pub fn query_pumped(
        &mut self,
        sql: &str,
        pump: &mut dyn FnMut() -> bool,
    ) -> Result<ResultSet, String> {
        let run = self.runner.run(sql, true);
        match self.wait_pumped(&run, pump)? {
            JobOutput::Rows(f, rows) => Ok(crate::sqlrun::run::result_set(&f, &rows)),
            JobOutput::Affected(_) => Ok(ResultSet::default()),
        }
    }

    /// [`query_pumped`](RunnerDb::query_pumped) for a statement without rows.
    pub fn exec_pumped(
        &mut self,
        sql: &str,
        pump: &mut dyn FnMut() -> bool,
    ) -> Result<usize, String> {
        let run = self.runner.run(sql, false);
        match self.wait_pumped(&run, pump)? {
            JobOutput::Affected(n) => Ok(n),
            JobOutput::Rows(_, rows) => Ok(rows.len()),
        }
    }

    fn wait_pumped(&self, run: &Run, pump: &mut dyn FnMut() -> bool) -> Result<JobOutput, String> {
        let started = std::time::Instant::now();
        let mut cancelled = false;
        loop {
            if let Some(r) = run.poll() {
                return if cancelled { Err(CANCELLED.into()) } else { r };
            }
            if !cancelled && !pump() {
                cancelled = true;
                self.runner.cancel();
            }
            if started.elapsed() > self.limit {
                self.runner.cancel();
                return Err("the statement did not finish in time".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Db for RunnerDb {
    fn dialect(&self) -> Dialect {
        self.dialect
    }

    fn query(&mut self, sql: &str) -> Result<ResultSet, String> {
        let run = self.runner.run(sql, true);
        match self.finish(run)? {
            JobOutput::Rows(f, rows) => Ok(crate::sqlrun::run::result_set(&f, &rows)),
            JobOutput::Affected(_) => Ok(ResultSet::default()),
        }
    }

    fn exec(&mut self, sql: &str) -> Result<usize, String> {
        let run = self.runner.run(sql, false);
        match self.finish(run)? {
            JobOutput::Affected(n) => Ok(n),
            JobOutput::Rows(_, rows) => Ok(rows.len()),
        }
    }
}

/// How a field kind is shown and quoted.
pub fn col_kind(k: FieldKind) -> ColKind {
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

/// The column kind a declared type (`varchar(20)`, `bigint`) has.
pub fn kind_of_decl(decl: &str) -> ColKind {
    col_kind(ccl::db::schema::kind_of_type(decl))
}

/// `name` (maybe `schema.table`) quoted for `d`, each part.
pub fn quote_name(d: Dialect, name: &str) -> String {
    let (schema, table) = ccl::db::schema::split_table_name(name);
    if schema.is_empty() {
        d.quote_ident(&table, false)
    } else {
        format!(
            "{}.{}",
            d.quote_ident(&schema, false),
            d.quote_ident(&table, false)
        )
    }
}

/// A value as a literal of dialect `d`.
pub fn literal(d: Dialect, c: &Cell, kind: ColKind) -> String {
    if c.null {
        return "NULL".into();
    }
    match kind {
        ColKind::Number if c.text.trim().parse::<f64>().is_ok_and(f64::is_finite) => {
            c.text.trim().to_string()
        }
        ColKind::Bool => match c.text.trim().to_ascii_lowercase().as_str() {
            "true" | "t" | "1" | "yes" | "y" => bool_literal(d, true),
            "false" | "f" | "0" | "no" | "n" => bool_literal(d, false),
            _ => text_literal(d, &c.text),
        },
        // Bytes written as hex (`0x...`, `\x...`, `X'...'`) go in as bytes.
        // Anything else is the placeholder a result shows for bytes it does not hold: never
        // data (SQL-01).
        ColKind::Blob => match blob_hex(&c.text) {
            Some(hex) => blob_literal(d, &hex),
            None => placeholder_literal(&c.text),
        },
        _ => text_literal(d, &c.text),
    }
}

/// Whether `c` is the size text (`(12 bytes)`) a result shows for a binary value instead of its
/// bytes: not data, and never to be written as one.
pub fn is_blob_placeholder(c: &Cell, kind: ColKind) -> bool {
    kind == ColKind::Blob && !c.null && blob_hex(&c.text).is_none()
}

/// `NULL` with the placeholder in a comment, for a binary value that is not known (SQL-01).
pub fn placeholder_literal(text: &str) -> String {
    format!("NULL /* {} */", text.replace("*/", "* /"))
}

/// A boolean of dialect `d`.  SQL Server (what an ODBC source mostly is) has no `TRUE`: the
/// quoted word converts to its `bit`, and PostgreSQL takes it too.
pub fn bool_literal(d: Dialect, b: bool) -> String {
    let w = if b { "TRUE" } else { "FALSE" };
    if d == Dialect::Generic {
        format!("'{w}'")
    } else {
        w.into()
    }
}

/// The hex digits (lower case) of bytes written as `0x...`, `\x...` or `X'...'`; `None` for any
/// other text.
pub fn blob_hex(text: &str) -> Option<String> {
    let t = text.trim();
    let digits = match t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .or_else(|| t.strip_prefix("\\x"))
    {
        Some(r) => r,
        None => t
            .strip_prefix("X'")
            .or_else(|| t.strip_prefix("x'"))
            .and_then(|r| r.strip_suffix('\''))?,
    };
    (digits.len().is_multiple_of(2) && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| digits.to_ascii_lowercase())
}

/// Bytes (`hex`: their hex digits) as a literal of dialect `d`: `X'..'` (SQLite, MySQL),
/// `decode('..', 'hex')` (PostgreSQL, whatever its string settings), `'\x..'::BLOB` (DuckDB),
/// `0x..` (SQL Server through ODBC).
pub fn blob_literal(d: Dialect, hex: &str) -> String {
    match d {
        Dialect::Sqlite | Dialect::MySql => format!("X'{hex}'"),
        Dialect::Postgres => format!("decode('{hex}', 'hex')"),
        Dialect::DuckDb => format!(
            "'{}'::BLOB",
            hex.as_bytes()
                .chunks(2)
                .map(|p| format!("\\x{}", String::from_utf8_lossy(p)))
                .collect::<String>()
        ),
        Dialect::Generic => format!("0x{hex}"),
    }
}

/// An expression of dialect `d` that gives the bytes of `col` (a quoted name) as hex digits,
/// NULL staying NULL; `None` where the dialect is not known well enough to have one.
pub fn hex_expr(d: Dialect, col: &str) -> Option<String> {
    match d {
        // SQLite's hex(NULL) is ''.
        Dialect::Sqlite => Some(format!(
            "CASE WHEN {col} IS NULL THEN NULL ELSE hex({col}) END"
        )),
        Dialect::MySql => Some(format!("HEX({col})")),
        Dialect::Postgres => Some(format!("encode({col}, 'hex')")),
        Dialect::DuckDb => Some(format!("hex({col})")),
        Dialect::Generic => None,
    }
}

/// `'text'` with the quotes (and, where the dialect has them, the backslashes) doubled.
pub fn text_literal(d: Dialect, text: &str) -> String {
    let mut t = text.replace('\'', "''");
    if d.backslash_escapes() {
        t = t.replace('\\', "\\\\");
    }
    format!("'{t}'")
}

/// The `n`th cell of a row, or NULL.
pub fn cell(row: &[Cell], n: usize) -> Cell {
    row.get(n).cloned().unwrap_or_else(Cell::null)
}

/// A database that only records what it is asked, for the tests of the tools.
#[cfg(test)]
pub(crate) mod testdb {
    use super::*;

    pub struct Rec {
        pub d: Dialect,
        pub log: Vec<String>,
        /// A statement containing this text fails.
        pub fail_on: Option<&'static str>,
    }

    impl Rec {
        pub fn new(d: Dialect) -> Rec {
            Rec {
                d,
                log: Vec::new(),
                fail_on: None,
            }
        }
    }

    impl Db for Rec {
        fn dialect(&self) -> Dialect {
            self.d
        }
        fn query(&mut self, sql: &str) -> Result<ResultSet, String> {
            self.log.push(sql.to_string());
            Ok(ResultSet::default())
        }
        fn exec(&mut self, sql: &str) -> Result<usize, String> {
            self.log.push(sql.to_string());
            match self.fail_on {
                Some(f) if sql.contains(f) => Err("boom".into()),
                _ => Ok(1),
            }
        }
    }

    #[test]
    fn pages_are_read_in_one_snapshot_that_always_ends() {
        // SQL-10
        let mut db = Rec::new(Dialect::Postgres);
        db.for_each_page_consistent("SELECT * FROM t", 10, &mut |_| true)
            .unwrap();
        assert_eq!(
            db.log.first().unwrap(),
            "BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ"
        );
        assert_eq!(db.log.last().unwrap(), "COMMIT");
        assert!(db.log.len() >= 3);
        let mut my = Rec::new(Dialect::MySql);
        my.for_each_page_consistent("SELECT * FROM t", 10, &mut |_| true)
            .unwrap();
        assert_eq!(
            my.log.first().unwrap(),
            "START TRANSACTION WITH CONSISTENT SNAPSHOT"
        );
        let mut odbc = Rec::new(Dialect::Generic);
        odbc.for_each_page_consistent("SELECT * FROM t", 10, &mut |_| true)
            .unwrap();
        assert!(odbc.log.iter().all(|l| l != "BEGIN" && l != "COMMIT"));
    }
}
