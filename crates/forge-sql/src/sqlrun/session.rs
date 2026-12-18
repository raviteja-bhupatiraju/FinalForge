//! A SQL session: one database connection on a thread of its own, so that
//! a statement runs without freezing the window and can be canceled, and
//! so that a manual transaction (`BEGIN` ... `COMMIT`) lives on that one
//! connection.
//!
//! The window starts a statement ([`SqlSession::start`]), keeps the
//! program's messages going and asks [`SqlSession::poll`] on idle;
//! [`SqlSession::cancel`] stops what runs.  The query builder and any other
//! tool can use it the same way.  [`SqlSession::run_wait`] is the blocking
//! form for short statements (it still pumps the program's messages).
//!
//! The connection component of the window ([`super::run::connect`]) stays
//! for reading the schema; the statements never go through it.

use std::time::{Duration, Instant};

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::engine::JobOutput;
use ccl::db::runner::{CANCELLED, Run, StatementRunner};

use super::result::ResultSet;
use super::run::{self, Outcome};
use super::shape::{TxEffect, tx_effect};
use crate::dbdata::commit_by_user;
use crate::dbspec::DbEngine;

/// How the statement that runs was sent.
enum Phase {
    /// A statement that returns no rows.
    Exec,
    /// A page of a `SELECT` (the database may refuse its form: then the statement as it is).
    Wrapped,
    /// The statement as it is, a page kept.
    Full,
}

struct Active {
    run: Run,
    phase: Phase,
    /// The statement, as written.
    sql: String,
    limit: usize,
    offset: usize,
    started: Instant,
}

pub struct SqlSession {
    runner: StatementRunner,
    engine: DbEngine,
    manual: bool,
    in_tx: bool,
    /// What the window should tell the user about the last statement (SQL-20).
    notice: Option<String>,
    active: Option<Active>,
}

/// The message of a statement that was canceled.
pub fn cancelled_text() -> &'static str {
    CANCELLED
}

/// The most rows a statement that cannot be paged may return (DB-13).
const FULL_ROW_LIMIT: usize = 200_000;

impl SqlSession {
    /// A session for the connection component `conn` (its engine and
    /// parameters; the session's connection is its own).  `manual`: a
    /// transaction is open until Commit or Rollback.
    pub fn new(
        app: &App,
        conn: ComponentId,
        engine: DbEngine,
        manual: bool,
    ) -> Result<SqlSession, String> {
        let c = ccl::db::transaction::connection(app, conn).ok_or("the connection is gone")?;
        let runner = StatementRunner::new(c.engine(), &c.engine_params()?)?;
        let mut s = SqlSession {
            runner,
            engine,
            manual: false,
            in_tx: false,
            notice: None,
            active: None,
        };
        if manual {
            // Blocking on purpose: the window does not exist yet (SQL-37).
            s.begin_blocking()?;
            s.manual = true;
        }
        Ok(s)
    }

    pub fn engine(&self) -> DbEngine {
        self.engine
    }

    /// Manual commit is on.
    pub fn manual(&self) -> bool {
        self.manual
    }

    /// A transaction is open.
    pub fn in_transaction(&self) -> bool {
        self.in_tx
    }

    /// What the last statement did that the user should know (MySQL committed the open
    /// transaction), once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// A statement is running.
    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    /// How long the statement that runs has been running.
    pub fn elapsed(&self) -> Option<Duration> {
        self.active.as_ref().map(|a| a.started.elapsed())
    }

    fn wait(&self, run: &Run) -> Result<JobOutput, String> {
        run.wait(Duration::from_secs(120))
            .unwrap_or_else(|| Err("the statement did not finish in two minutes".into()))
    }

    fn exec_blocking(&self, sql: &str) -> Result<usize, String> {
        match self.wait(&self.runner.run(sql, false))? {
            JobOutput::Affected(n) => Ok(n),
            JobOutput::Rows(_, rows) => Ok(rows.len()),
        }
    }

    fn begin_blocking(&mut self) -> Result<(), String> {
        for sql in ccl::db::transaction::begin_statements(
            self.runner.engine(),
            ccl::db::transaction::TxIsolation::Unspecified,
        ) {
            self.exec_blocking(&sql)?;
        }
        self.in_tx = true;
        Ok(())
    }

    /// [`exec_blocking`](SqlSession::exec_blocking) with the program's messages going while the
    /// engine works, no fixed limit (DB-12): a commit that waits for a lock keeps the window alive.
    fn exec_pumped(&self, app: &mut App, sql: &str) -> Result<usize, String> {
        let run = self.runner.run(sql, false);
        let out = loop {
            if let Some(r) = run.poll() {
                break r?;
            }
            app.process_messages();
            std::thread::sleep(Duration::from_millis(1));
        };
        match out {
            JobOutput::Affected(n) => Ok(n),
            JobOutput::Rows(_, rows) => Ok(rows.len()),
        }
    }

    fn begin_pumped(&mut self, app: &mut App) -> Result<(), String> {
        for sql in ccl::db::transaction::begin_statements(
            self.runner.engine(),
            ccl::db::transaction::TxIsolation::Unspecified,
        ) {
            self.exec_pumped(app, &sql)?;
        }
        self.in_tx = true;
        Ok(())
    }

    /// Starts `sql` (a script's statement).  A row-returning one gives a page of at most `limit` rows from row `offset`.
    pub fn start(&mut self, sql: &str, limit: usize, offset: usize) -> Result<(), String> {
        if self.active.is_some() {
            return Err("a statement is running: cancel it first".into());
        }
        let sql = sql.trim().trim_end_matches(';').trim_end().to_string();
        if sql.is_empty() {
            return Err("there is nothing to run".into());
        }
        let started = Instant::now();
        let d = self.engine.dialect();
        let (run, phase) = if !run::returns_rows_for(&sql, d) {
            (self.runner.run(&sql, false), Phase::Exec)
        } else if run::can_wrap_for(&sql, d) {
            let paged = run::page_of(&sql, d, limit, offset);
            (self.runner.run(&paged, true), Phase::Wrapped)
        } else {
            (self.runner.run(&sql, true), Phase::Full)
        };
        self.active = Some(Active {
            run,
            phase,
            sql,
            limit,
            offset,
            started,
        });
        Ok(())
    }

    /// On idle: the outcome of the statement, when it has finished.
    pub fn poll(&mut self) -> Option<Result<Outcome, String>> {
        let a = self.active.as_mut()?;
        let mut r = a.run.poll()?;
        let a = self.active.take()?;
        let millis = a.started.elapsed().as_millis();
        if r.is_ok() && !matches!(a.phase, Phase::Wrapped) {
            self.note_transaction(&a.sql);
        }
        // PostgreSQL ends (or has aborted) the transaction of a COMMIT that fails; the other
        // engines keep it open, to be mended and committed again.
        if let Err(e) = &mut r
            && self.in_tx
            && self.engine == DbEngine::Postgres
            && tx_effect(&a.sql, self.engine.dialect()) == TxEffect::End
        {
            let _ = self.exec_blocking("ROLLBACK");
            self.after_end();
            *e = rolled_back_text(std::mem::take(e));
        }
        match (r, a.phase) {
            // A statement that gave a result set (`INSERT ... RETURNING`) shows it.
            (Ok(JobOutput::Rows(f, rows)), Phase::Exec) if !f.is_empty() => Some(Ok(finish_page(
                run::result_set(&f, &rows),
                &a.sql,
                a.limit,
                a.offset,
                millis,
            ))),
            (Ok(JobOutput::Affected(n)), _) => Some(Ok(Outcome::Done {
                affected: n,
                millis,
            })),
            (Ok(JobOutput::Rows(_, rows)), Phase::Exec) => Some(Ok(Outcome::Done {
                affected: rows.len(),
                millis,
            })),
            // DB-13: a statement that cannot be paged is read whole by the engine; past this many
            // rows the cells are not built (until the engines can stop reading early).
            (Ok(JobOutput::Rows(_, rows)), Phase::Full) if rows.len() > FULL_ROW_LIMIT => {
                Some(Err(format!(
                    "the result has more than {FULL_ROW_LIMIT} rows and this statement cannot be paged: add a LIMIT"
                )))
            }
            (Ok(JobOutput::Rows(f, rows)), phase) => {
                let mut rs = run::result_set(&f, &rows);
                if matches!(phase, Phase::Full) && a.offset > 0 {
                    rs.rows.drain(..a.offset.min(rs.rows.len()));
                }
                Some(Ok(finish_page(rs, &a.sql, a.limit, a.offset, millis)))
            }
            (Err(e), Phase::Wrapped) if run::runs_unpaged_after(self.engine, &e) => {
                let run = self.runner.run(&a.sql, true);
                self.active = Some(Active {
                    run,
                    phase: Phase::Full,
                    sql: a.sql,
                    limit: a.limit,
                    offset: a.offset,
                    started: a.started,
                });
                None
            }
            (Err(e), _) => Some(Err(e)),
        }
    }

    /// Follows the transaction state through a `BEGIN`, `COMMIT` or `ROLLBACK` the user ran
    /// (SQL-20).
    fn note_transaction(&mut self, sql: &str) {
        match tx_effect(sql, self.engine.dialect()) {
            TxEffect::None => {}
            TxEffect::Begin => self.in_tx = true,
            TxEffect::End => self.after_end(),
            TxEffect::ImplicitCommit => {
                if self.in_tx {
                    self.notice =
                        Some("MySQL committed the open transaction with this statement".into());
                    self.after_end();
                }
            }
        }
    }

    /// The transaction ended: in manual mode the next one starts.
    fn after_end(&mut self) {
        self.in_tx = false;
        if self.manual {
            // On failure the state stays "no transaction", which is the truth.
            let _ = self.begin_blocking();
        }
    }

    /// Cancels the statement that runs (it reports [`cancelled_text`]).  Whether there was one.
    pub fn cancel(&mut self) -> bool {
        self.active.is_some() && self.runner.cancel()
    }

    /// Runs `sql` and waits for the outcome, the program's messages going meanwhile (short statements).
    pub fn run_wait(
        &mut self,
        app: &mut App,
        sql: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Outcome, String> {
        self.start(sql, limit, offset)?;
        loop {
            if let Some(r) = self.poll() {
                return r;
            }
            app.process_messages();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Runs the statements as one unit, all or none: in the open transaction
    /// when there is one (the caller commits; a savepoint undoes the unit alone when a
    /// statement fails, except on ODBC, which has no portable one), else in a transaction of
    /// their own.  The rows they changed, or the index of the statement that failed and why
    /// (nothing of the unit was written).
    pub fn run_unit(
        &mut self,
        app: &mut App,
        statements: &[String],
    ) -> Result<usize, (usize, String)> {
        self.run_unit_checked(app, statements, &[])
    }

    /// [`run_unit`](SqlSession::run_unit) that also checks the statements with `expect_one[i]`
    /// (the `UPDATE` and `DELETE` of a grid edit): each must have changed exactly one row, else
    /// the unit fails as for an engine error (SQL-04).  The check is made on SQLite, PostgreSQL
    /// and MySQL only: an ODBC driver may report 0 or -1.
    pub fn run_unit_checked(
        &mut self,
        app: &mut App,
        statements: &[String],
        expect_one: &[bool],
    ) -> Result<usize, (usize, String)> {
        const SAVEPOINT: &str = "forge_edit";
        let own = !self.in_tx;
        let savepoint = !own && self.engine != DbEngine::Odbc;
        if own {
            self.begin_pumped(app).map_err(|e| (0, e))?;
        } else if savepoint {
            self.exec_pumped(app, &format!("SAVEPOINT {SAVEPOINT}"))
                .map_err(|e| (0, e))?;
        }
        let check = self.engine != DbEngine::Odbc;
        let mut total = 0;
        for (i, s) in statements.iter().enumerate() {
            let failed = match self.run_wait(app, s, usize::MAX / 4, 0) {
                Ok(Outcome::Done { affected, .. }) => {
                    if check && expect_one.get(i).copied().unwrap_or(false) && affected != 1 {
                        Some(crate::dbdata::viewer::not_one_row_text(affected))
                    } else {
                        total += affected;
                        None
                    }
                }
                Ok(Outcome::Rows(_)) => None,
                Err(e) => Some(e),
            };
            if let Some(mut e) = failed {
                if own {
                    let _ = self.exec_pumped(app, "ROLLBACK");
                    self.in_tx = false;
                } else if savepoint {
                    let _ = self.exec_pumped(app, &format!("ROLLBACK TO SAVEPOINT {SAVEPOINT}"));
                    let _ = self.exec_pumped(app, &format!("RELEASE SAVEPOINT {SAVEPOINT}"));
                } else {
                    e.push_str(" (the earlier statements of this edit are still in the open transaction: roll it back to undo them)");
                }
                return Err((i, e));
            }
        }
        if own {
            self.commit_or_roll_back(app)
                .map_err(|e| (statements.len().saturating_sub(1), e))?;
        } else if savepoint {
            let _ = self.exec_pumped(app, &format!("RELEASE SAVEPOINT {SAVEPOINT}"));
        }
        Ok(total)
    }

    /// Commits; in manual mode a new transaction starts.  On SQLite a transaction that could not
    /// be committed stays open.
    pub fn commit(&mut self, app: &mut App) -> Result<(), String> {
        self.end(app, "COMMIT")
    }

    /// Rolls back; in manual mode a new transaction starts.
    pub fn rollback(&mut self, app: &mut App) -> Result<(), String> {
        self.end(app, "ROLLBACK")
    }

    fn end(&mut self, app: &mut App, sql: &str) -> Result<(), String> {
        if !self.in_tx {
            return Ok(());
        }
        let ended = if sql == "COMMIT" {
            let d = self.engine.dialect();
            match commit_by_user(d, &mut |s| self.exec_pumped(app, s).map(drop)) {
                Err(e) if e.open => return Err(e.text),
                r => r.map_err(|e| e.text),
            }
        } else {
            self.exec_pumped(app, sql).map(drop)
        };
        self.in_tx = false;
        let begun = if self.manual {
            self.begin_pumped(app)
        } else {
            Ok(())
        };
        ended.and(begun)
    }

    /// `COMMIT` of a unit's own transaction; one that fails is rolled back, so that none is open
    /// either way (some engines have ended it, others keep it).
    fn commit_or_roll_back(&mut self, app: &mut App) -> Result<(), String> {
        let r = self.exec_pumped(app, "COMMIT");
        if r.is_err() {
            let _ = self.exec_pumped(app, "ROLLBACK");
        }
        self.in_tx = false;
        r.map(drop).map_err(rolled_back_text)
    }

    /// Switches between auto-commit and manual commit: manual starts a
    /// transaction at once, auto-commit commits what is open.
    pub fn set_manual(&mut self, app: &mut App, manual: bool) -> Result<(), String> {
        if manual {
            if !self.in_tx {
                self.begin_pumped(app)?;
            }
            self.manual = true;
            Ok(())
        } else {
            self.manual = false;
            let r = self.commit(app);
            // A transaction that stayed open is still the user's to end.
            self.manual = self.in_tx;
            r
        }
    }
}

/// The error of a `COMMIT` that failed, with what became of the transaction (the message of a
/// cancel is compared, so it stays as it is).
pub(crate) fn rolled_back_text(e: String) -> String {
    if e == CANCELLED {
        e
    } else {
        format!("{e} (the transaction was rolled back)")
    }
}

/// Whether an error is a server refusing the paged statement as a derived table (duplicate
/// column names, an `ORDER BY` inside it), not a failure of the statement itself.
pub(crate) fn derived_table_refusal(e: &str) -> bool {
    let e = e.to_ascii_lowercase();
    e.contains("duplicate column")
        || (e.contains("ambiguous") && e.contains("column"))
        || e.contains("derived table")
        || e.contains("order by clause is invalid")
}

fn finish_page(mut rs: ResultSet, sql: &str, limit: usize, offset: usize, millis: u128) -> Outcome {
    if rs.rows.len() > limit {
        rs.rows.truncate(limit);
        rs.more = true;
    }
    rs.sql = sql.to_string();
    rs.offset = offset;
    rs.millis = millis;
    Outcome::Rows(rs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbspec::ConnectionSpec;

    /// A session on a fresh SQLite file holding `t (id integer primary key, v text not null)`.
    fn open(tag: &str, manual: bool) -> (App, SqlSession, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("forge_sql_session_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.db");
        let mut app = App::headless();
        let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
        app[c].set_database_name(file.display().to_string());
        app[c]
            .execute("CREATE TABLE t (id integer PRIMARY KEY, v text NOT NULL); INSERT INTO t VALUES (1, 'a')")
            .unwrap();
        app.destroy(c);
        let spec = ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: file.display().to_string(),
            ..Default::default()
        };
        let conn = run::connect(&mut app, &spec, false).expect("connects");
        let s = SqlSession::new(&app, conn, DbEngine::Sqlite, manual).expect("a session");
        (app, s, dir)
    }

    fn count(app: &mut App, s: &mut SqlSession) -> String {
        match s.run_wait(app, "SELECT count(*) FROM t", 10, 0).unwrap() {
            Outcome::Rows(r) => r.rows[0][0].text.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_typed_commit_ends_the_transaction_state_and_manual_mode_begins_again() {
        // SQL-20
        let (mut app, mut s, dir) = open("tx_manual", true);
        assert!(s.in_transaction());
        s.run_wait(&mut app, "INSERT INTO t VALUES (2, 'b')", 10, 0)
            .unwrap();
        s.run_wait(&mut app, "COMMIT", 10, 0).unwrap();
        // A new transaction was opened: this insert is undone by the rollback.
        assert!(s.in_transaction());
        s.run_wait(&mut app, "INSERT INTO t VALUES (3, 'c')", 10, 0)
            .unwrap();
        s.rollback(&mut app).unwrap();
        assert_eq!(count(&mut app, &mut s), "2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_typed_begin_is_followed_in_auto_commit_mode() {
        // SQL-20
        let (mut app, mut s, dir) = open("tx_auto", false);
        assert!(!s.in_transaction());
        s.run_wait(&mut app, "BEGIN", 10, 0).unwrap();
        assert!(s.in_transaction());
        // A grid edit now joins the user's transaction instead of starting its own.
        s.run_unit(&mut app, &["INSERT INTO t VALUES (2, 'b')".to_string()])
            .unwrap();
        assert!(s.in_transaction());
        s.run_wait(&mut app, "ROLLBACK", 10, 0).unwrap();
        assert!(!s.in_transaction());
        assert_eq!(count(&mut app, &mut s), "1");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_update_that_changes_no_row_fails_the_unit_and_nothing_is_written() {
        // SQL-04
        let (mut app, mut s, dir) = open("one_row", false);
        let statements = [
            "INSERT INTO t VALUES (2, 'b')".to_string(),
            "UPDATE t SET v = 'x' WHERE id = 99".to_string(),
        ];
        let e = s
            .run_unit_checked(&mut app, &statements, &[false, true])
            .unwrap_err();
        assert_eq!(e.0, 1);
        assert!(e.1.contains("expected to change 1 row"), "{}", e.1);
        assert_eq!(count(&mut app, &mut s), "1", "the insert was rolled back");
        // The same unit without the check passes (the old behavior of `run_unit`).
        assert!(s.run_unit(&mut app, &statements).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_unit_in_a_manual_transaction_leaves_nothing_of_itself_behind() {
        // SQL-06
        let (mut app, mut s, dir) = open("savepoint", true);
        s.run_wait(&mut app, "INSERT INTO t VALUES (5, 'mine')", 10, 0)
            .unwrap();
        let statements = [
            "INSERT INTO t VALUES (2, 'b')".to_string(),
            "INSERT INTO t VALUES (3, NULL)".to_string(),
        ];
        assert!(s.run_unit(&mut app, &statements).is_err());
        s.commit(&mut app).unwrap();
        // The user's own earlier work is committed, the failed unit's first insert is not.
        assert_eq!(count(&mut app, &mut s), "2");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A child table whose key is checked at `COMMIT`.
    fn deferred_child(app: &mut App, s: &mut SqlSession) {
        s.run_wait(
            app,
            "CREATE TABLE c (t integer REFERENCES t (id) DEFERRABLE INITIALLY DEFERRED)",
            10,
            0,
        )
        .unwrap();
    }

    /// Another connection to the session's file that keeps it from being written until `COMMIT`.
    fn reader(dir: &std::path::Path) -> crate::dbdata::RunnerDb {
        use crate::dbdata::{Db, RunnerDb};
        let file = dir.join("t.db").display().to_string();
        let mut db = RunnerDb::open("sqlite", &[("database".to_string(), file)]).unwrap();
        db.exec("BEGIN").unwrap();
        db.query("SELECT * FROM t").unwrap();
        db
    }

    #[test]
    fn a_commit_refused_by_a_lock_keeps_the_work_to_be_committed_again() {
        use crate::dbdata::Db;
        let (mut app, mut s, dir) = open("commit_locked", true);
        s.run_wait(&mut app, "PRAGMA busy_timeout = 50", 10, 0)
            .unwrap();
        s.run_wait(&mut app, "INSERT INTO t VALUES (2, 'b')", 10, 0)
            .unwrap();
        let mut other = reader(&dir);
        let e = s.commit(&mut app).unwrap_err();
        assert!(e.contains("locked") && e.contains("still open"), "{e}");
        assert!(s.in_transaction());
        assert_eq!(count(&mut app, &mut s), "2", "the row is still there");
        // Leaving manual mode commits too: refused, the mode stays.
        assert!(s.set_manual(&mut app, false).is_err());
        assert!(s.manual() && s.in_transaction());
        other.exec("COMMIT").unwrap();
        s.commit(&mut app).unwrap();
        s.rollback(&mut app).unwrap();
        assert_eq!(count(&mut app, &mut s), "2", "it was committed");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_commit_refused_by_a_deferred_key_can_be_mended_and_committed() {
        let (mut app, mut s, dir) = open("commit_manual", true);
        deferred_child(&mut app, &mut s);
        s.commit(&mut app).unwrap();
        s.run_wait(&mut app, "INSERT INTO t VALUES (2, 'b')", 10, 0)
            .unwrap();
        s.run_wait(&mut app, "INSERT INTO c VALUES (99)", 10, 0)
            .unwrap();
        let e = s.commit(&mut app).unwrap_err();
        assert!(e.contains("FOREIGN KEY") && e.contains("still open"), "{e}");
        assert!(s.in_transaction());
        s.run_wait(&mut app, "UPDATE c SET t = 2", 10, 0).unwrap();
        s.commit(&mut app).unwrap();
        assert!(s.in_transaction(), "manual mode begins the next one");
        s.rollback(&mut app).unwrap();
        assert_eq!(count(&mut app, &mut s), "2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_commit_that_fails_on_a_server_is_rolled_back_and_manual_mode_begins_again() {
        let (mut app, mut s, dir) = open("commit_server", true);
        deferred_child(&mut app, &mut s);
        s.commit(&mut app).unwrap();
        s.engine = DbEngine::Postgres;
        s.run_wait(&mut app, "INSERT INTO c VALUES (99)", 10, 0)
            .unwrap();
        s.run_wait(&mut app, "INSERT INTO t VALUES (2, 'b')", 10, 0)
            .unwrap();
        let e = s.commit(&mut app).unwrap_err();
        assert!(e.contains("rolled back"), "{e}");
        assert!(s.in_transaction(), "the next one is open");
        assert_eq!(count(&mut app, &mut s), "1", "nothing of it is left");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_unit_refused_by_a_lock_can_be_run_again() {
        use crate::dbdata::Db;
        let (mut app, mut s, dir) = open("unit_locked", false);
        s.run_wait(&mut app, "PRAGMA busy_timeout = 50", 10, 0)
            .unwrap();
        let unit = ["INSERT INTO t VALUES (2, 'b')".to_string()];
        let mut other = reader(&dir);
        let e = s.run_unit(&mut app, &unit).unwrap_err();
        assert!(
            e.1.contains("locked") && e.1.contains("rolled back"),
            "{}",
            e.1
        );
        assert!(!s.in_transaction());
        other.exec("COMMIT").unwrap();
        s.run_unit(&mut app, &unit).unwrap();
        assert_eq!(count(&mut app, &mut s), "2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_unit_whose_commit_fails_leaves_no_transaction_behind() {
        let (mut app, mut s, dir) = open("commit_unit", false);
        deferred_child(&mut app, &mut s);
        let e = s
            .run_unit(&mut app, &["INSERT INTO c VALUES (99)".to_string()])
            .unwrap_err();
        assert!(e.1.contains("FOREIGN KEY"), "{}", e.1);
        assert!(!s.in_transaction());
        // The next unit has a transaction of its own again.
        s.run_unit(&mut app, &["INSERT INTO t VALUES (2, 'b')".to_string()])
            .unwrap();
        assert!(!s.in_transaction());
        assert_eq!(count(&mut app, &mut s), "2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_typed_commit_that_fails_on_postgres_ends_the_transaction() {
        let (mut app, mut s, dir) = open("commit_typed", false);
        deferred_child(&mut app, &mut s);
        // The rules of PostgreSQL on a SQLite file: there a failed COMMIT has ended the transaction.
        s.engine = DbEngine::Postgres;
        s.run_wait(&mut app, "BEGIN", 10, 0).unwrap();
        s.run_wait(&mut app, "INSERT INTO c VALUES (99)", 10, 0)
            .unwrap();
        assert!(s.run_wait(&mut app, "COMMIT", 10, 0).is_err());
        assert!(!s.in_transaction());
        s.run_unit(&mut app, &["INSERT INTO t VALUES (2, 'b')".to_string()])
            .unwrap();
        assert!(!s.in_transaction());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_page_form_the_odbc_driver_refuses_falls_back_to_the_statement() {
        let (mut app, mut s, dir) = open("odbc_page", false);
        s.run_wait(
            &mut app,
            "INSERT INTO t VALUES (2, 'b'), (3, 'c'), (4, 'd'), (5, 'e')",
            10,
            0,
        )
        .unwrap();
        // SQLite has no `FETCH NEXT`: the refusal of a driver that is not SQL Server's.
        s.engine = DbEngine::Odbc;
        match s.run_wait(&mut app, "SELECT id FROM t ORDER BY id", 2, 2) {
            Ok(Outcome::Rows(r)) => {
                let ids: Vec<&str> = r.rows.iter().map(|x| x[0].text.as_str()).collect();
                assert_eq!(ids, ["3", "4"]);
                assert!(r.more);
            }
            other => panic!("{other:?}"),
        }
        let e = s
            .run_wait(&mut app, "SELECT nope FROM t", 2, 0)
            .unwrap_err();
        assert!(e.contains("nope"), "the statement's own error: {e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_a_derived_table_refusal_is_retried_unwrapped() {
        // SQL-22
        assert!(derived_table_refusal("Duplicate column name 'id'"));
        assert!(derived_table_refusal(
            "The ORDER BY clause is invalid in views, inline functions, derived tables"
        ));
        assert!(!derived_table_refusal("no such table: nope"));
        assert!(!derived_table_refusal(
            "canceling statement due to statement timeout"
        ));
    }
}
