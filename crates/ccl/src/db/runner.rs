//! A statement runner (feature `db-async`): a thread of its own with one
//! database connection, which runs statements one after the other without
//! blocking the caller and can cancel the one that is running.
//!
//! This is what a SQL editor needs.  All its statements, `BEGIN` and
//! `COMMIT` too, go through the same thread, so they share the connection
//! and its transaction.  The caller starts a statement ([`StatementRunner::run`]),
//! keeps the program's messages going, and asks the [`Run`] whether it is
//! done; [`StatementRunner::cancel`] stops it (SQLite and DuckDB interrupt,
//! PostgreSQL cancel request, MySQL `KILL QUERY`).
//!
//! The engines may be this program's own or a loaded data package's
//! ([`super::engine::job_link`]); the runner does not care which.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::engine::{JobLink, JobOutput, Params};

/// The error a canceled statement reports (the engines word it their own ways).
pub const CANCELLED: &str = "the statement was canceled";

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);
static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// Checks a disposable component's parameters on the calling worker and releases its connection.
pub fn probe(link: JobLink, engine: &str, params: &[(String, String)]) -> Result<(), String> {
    let key = params
        .iter()
        .find(|(k, _)| k == "connection")
        .ok_or("a connection probe needs a connection key")?;
    let job = NEXT_JOB.fetch_add(1, Ordering::SeqCst);
    let result = link.run(job, engine, params, "", false);
    link.release(engine, &key.1);
    result.map(|_| ())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct State {
    job: u64,
    started: Instant,
    cancelled: AtomicBool,
    done: (Mutex<bool>, Condvar),
    result: Mutex<Option<Result<JobOutput, String>>>,
}

impl State {
    fn finish(&self, r: Result<JobOutput, String>) {
        *lock(&self.result) = Some(r);
        let (m, cv) = &self.done;
        *lock(m) = true;
        cv.notify_all();
    }

    fn is_done(&self) -> bool {
        *lock(&self.done.0)
    }
}

/// A statement that was started: ask whether it is done.
#[derive(Clone)]
pub struct Run {
    state: Arc<State>,
}

impl Run {
    /// The result, once, when the statement is done.
    pub fn poll(&self) -> Option<Result<JobOutput, String>> {
        if !self.state.is_done() {
            return None;
        }
        lock(&self.state.result).take()
    }

    pub fn is_done(&self) -> bool {
        self.state.is_done()
    }

    /// How long it has been running.
    pub fn elapsed(&self) -> Duration {
        self.state.started.elapsed()
    }

    /// Waits for the result (on a thread that may block).
    pub fn wait(&self, limit: Duration) -> Option<Result<JobOutput, String>> {
        let (m, cv) = &self.state.done;
        let guard = lock(m);
        let (guard, _) = cv
            .wait_timeout_while(guard, limit, |done| !*done)
            .unwrap_or_else(|e| e.into_inner());
        let done = *guard;
        drop(guard);
        if done {
            lock(&self.state.result).take()
        } else {
            None
        }
    }
}

enum Msg {
    Run {
        state: Arc<State>,
        sql: String,
        query: bool,
    },
}

/// One connection on a thread of its own.
pub struct StatementRunner {
    engine: String,
    params: Params,
    key: String,
    link: JobLink,
    tx: Option<mpsc::Sender<Msg>>,
    current: Arc<Mutex<Option<Arc<State>>>>,
}

impl StatementRunner {
    /// A runner for `engine` and the connection `params` (a connection
    /// component's `engine_params`): the runner's connection is its own, not
    /// the component's.  Call it on the UI thread.
    pub fn new(engine: &str, params: &[(String, String)]) -> Result<StatementRunner, String> {
        Self::with_link(super::engine::job_link(engine)?, engine, params)
    }

    fn with_link(
        link: JobLink,
        engine: &str,
        params: &[(String, String)],
    ) -> Result<StatementRunner, String> {
        let key = format!("runner{}", NEXT_KEY.fetch_add(1, Ordering::SeqCst));
        let mut params: Params = params.to_vec();
        params.retain(|(k, _)| k != "connection");
        params.insert(0, ("connection".into(), key.clone()));
        let (tx, rx) = mpsc::channel::<Msg>();
        let current: Arc<Mutex<Option<Arc<State>>>> = Arc::default();
        let (e, p, k) = (engine.to_string(), params.clone(), key.clone());
        std::thread::Builder::new()
            .name("ccl-db-runner".into())
            .spawn(move || {
                while let Ok(Msg::Run { state, sql, query }) = rx.recv() {
                    if state.cancelled.load(Ordering::SeqCst) {
                        state.finish(Err(CANCELLED.into()));
                        continue;
                    }
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        link.run(state.job, &e, &p, &sql, query)
                    }))
                    .unwrap_or_else(|_| Err("the runner thread panicked".into()));
                    // Canceled: whatever the engine says, the caller meant this.
                    let r = if state.cancelled.load(Ordering::SeqCst) && r.is_err() {
                        Err(CANCELLED.into())
                    } else {
                        r
                    };
                    state.finish(r);
                }
                // The runner is gone: its connection goes (an open transaction is rolled back).
                link.release(&e, &k);
            })
            .map_err(|e| format!("could not start the runner thread: {e}"))?;
        Ok(StatementRunner {
            engine: engine.to_string(),
            params,
            key,
            link,
            tx: Some(tx),
            current,
        })
    }

    pub fn engine(&self) -> &str {
        &self.engine
    }

    /// The parameters of the runner's connection (its own key in `connection`).
    pub fn params(&self) -> &[(String, String)] {
        &self.params
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Starts `sql` (`query`: it returns rows).  Statements run in the order they were started.
    pub fn run(&self, sql: &str, query: bool) -> Run {
        let state = Arc::new(State {
            job: NEXT_JOB.fetch_add(1, Ordering::SeqCst),
            started: Instant::now(),
            cancelled: AtomicBool::new(false),
            done: (Mutex::new(false), Condvar::new()),
            result: Mutex::new(None),
        });
        *lock(&self.current) = Some(state.clone());
        let sent = self.tx.as_ref().is_some_and(|tx| {
            tx.send(Msg::Run {
                state: state.clone(),
                sql: sql.to_string(),
                query,
            })
            .is_ok()
        });
        if !sent {
            state.finish(Err("the runner thread is gone".into()));
        }
        Run { state }
    }

    /// Whether a statement is running.
    pub fn busy(&self) -> bool {
        lock(&self.current).as_ref().is_some_and(|s| !s.is_done())
    }

    /// Cancels the statement that is running, if any.  The engines only stop
    /// what runs, so the cancel is sent again, with growing pauses, until the
    /// statement is done.  Whether there was one.
    pub fn cancel(&self) -> bool {
        let Some(state) = lock(&self.current).clone().filter(|s| !s.is_done()) else {
            return false;
        };
        state.cancelled.store(true, Ordering::SeqCst);
        let link = self.link;
        let _ = std::thread::Builder::new()
            .name("ccl-db-cancel".into())
            .spawn(move || {
                let (m, cv) = &state.done;
                for ms in [5u64, 10, 20, 40, 80, 160, 320]
                    .into_iter()
                    .chain(std::iter::repeat_n(500, 120))
                {
                    link.cancel(state.job);
                    let guard = lock(m);
                    let (guard, _) = cv
                        .wait_timeout_while(guard, Duration::from_millis(ms), |done| !*done)
                        .unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        return;
                    }
                }
            });
        true
    }
}

impl Drop for StatementRunner {
    fn drop(&mut self) {
        self.cancel();
        // The thread ends after its last statement and releases the connection.
        self.tx = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "db-sqlite")]
    fn runner() -> (StatementRunner, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "ccl_runner_{}_{}",
            std::process::id(),
            NEXT_KEY.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.db");
        let params = vec![
            ("database".to_string(), file.display().to_string()),
            ("connection".to_string(), "x".to_string()),
        ];
        (StatementRunner::new("sqlite", &params).unwrap(), dir)
    }

    #[cfg(feature = "db-sqlite")]
    fn finish(run: &Run) -> Result<JobOutput, String> {
        run.wait(Duration::from_secs(20))
            .expect("the statement finished in time")
    }

    #[cfg(feature = "db-sqlite")]
    const BUSY: &str =
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c";

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn statements_run_in_order_on_one_connection() {
        let (r, dir) = runner();
        assert!(matches!(
            finish(&r.run("CREATE TABLE t (a INTEGER)", false)),
            Ok(JobOutput::Affected(_))
        ));
        assert!(matches!(
            finish(&r.run("INSERT INTO t VALUES (1), (2), (3)", false)),
            Ok(JobOutput::Affected(3))
        ));
        match finish(&r.run("SELECT a FROM t ORDER BY a", true)) {
            Ok(JobOutput::Rows(f, rows)) => assert_eq!((f.len(), rows.len()), (1, 3)),
            other => panic!("{other:?}"),
        }
        drop(r);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn a_transaction_belongs_to_the_runner_until_commit_or_rollback() {
        let (r, dir) = runner();
        finish(&r.run("CREATE TABLE t (a INTEGER)", false)).unwrap();
        finish(&r.run("BEGIN TRANSACTION", false)).unwrap();
        finish(&r.run("INSERT INTO t VALUES (1)", false)).unwrap();
        // Another connection to the file does not see the row yet.
        let other = StatementRunner::new("sqlite", r.params()).unwrap();
        let count = |x: &StatementRunner| match finish(&x.run("SELECT count(*) FROM t", true)) {
            Ok(JobOutput::Rows(_, rows)) => rows[0].values[0].display(),
            other => panic!("{other:?}"),
        };
        assert_eq!(count(&other), "0");
        assert_eq!(count(&r), "1", "the runner sees its own change");
        finish(&r.run("ROLLBACK", false)).unwrap();
        assert_eq!(count(&r), "0", "rolled back");
        drop(other);
        drop(r);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn a_busy_statement_is_cancelled_within_a_second() {
        let (r, dir) = runner();
        let run = r.run(BUSY, true);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!run.is_done(), "the statement runs");
        assert!(r.busy());
        let t = Instant::now();
        assert!(r.cancel());
        let out = run.wait(Duration::from_secs(5)).expect("canceled in time");
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        assert_eq!(out.unwrap_err(), CANCELLED);
        // The runner goes on.
        assert!(matches!(
            finish(&r.run("SELECT 1", true)),
            Ok(JobOutput::Rows(..))
        ));
        drop(r);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn a_cancel_that_comes_before_the_statement_starts_still_stops_it() {
        let (r, dir) = runner();
        let run = r.run(BUSY, true);
        assert!(r.cancel());
        assert_eq!(
            run.wait(Duration::from_secs(5))
                .expect("stopped")
                .unwrap_err(),
            CANCELLED
        );
        drop(r);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn dropping_a_running_runner_cancels_it() {
        let (r, dir) = runner();
        let run = r.run(BUSY, true);
        std::thread::sleep(Duration::from_millis(100));
        drop(r);
        assert_eq!(
            run.wait(Duration::from_secs(5))
                .expect("stopped")
                .unwrap_err(),
            CANCELLED
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(feature = "db-sqlite")]
    fn a_statement_through_the_binary_form_is_run_and_cancelled_like_a_native_one() {
        // What the IDE does with the data package: the same calls, serialized.
        let dir = std::env::temp_dir().join(format!("ccl_runner_bridge_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let params = vec![
            (
                "database".to_string(),
                dir.join("t.db").display().to_string(),
            ),
            ("connection".to_string(), "x".to_string()),
        ];
        let r = StatementRunner::with_link(
            JobLink::Remote(super::super::bridge::RemoteLink::in_process()),
            "sqlite",
            &params,
        )
        .unwrap();
        finish(&r.run("CREATE TABLE t (a INTEGER)", false)).unwrap();
        finish(&r.run("INSERT INTO t VALUES (1), (2)", false)).unwrap();
        match finish(&r.run("SELECT a FROM t ORDER BY a", true)) {
            Ok(JobOutput::Rows(f, rows)) => assert_eq!((f.len(), rows.len()), (1, 2)),
            other => panic!("{other:?}"),
        }
        let run = r.run(BUSY, true);
        std::thread::sleep(Duration::from_millis(150));
        let t = Instant::now();
        assert!(r.cancel());
        assert_eq!(
            run.wait(Duration::from_secs(5))
                .expect("canceled in time")
                .unwrap_err(),
            CANCELLED
        );
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        drop(r);
        let _ = std::fs::remove_dir_all(dir);
    }
}
