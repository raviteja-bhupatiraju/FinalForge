//! Storage engines: what opens a dataset's records.  The dataset
//! components only hold properties (`DatabaseName`, `TableName`, `SQL`,
//! `FileName`, ...); an engine (`sqlite`, `duckdb`, `parquet`, `csv`,
//! and the servers `postgres`, `mysql`, `odbc`) turns them into a
//! [`Backend`], and reads a database's [`Schema`].
//!
//! A program has the engines of the `db-*` features it was built with.
//! Final Forge has none of its own: the data package, a library it loads
//! at start-up, provides them (through [`super::bridge`]), so the IDE is
//! not built with SQLite, DuckDB and Arrow inside it.

use std::cell::RefCell;
use std::rc::Rc;

use super::Backend;
use super::schema::Schema;

/// What an engine is asked to open: `kind` (`table`, `query`, `file`),
/// `database`, `table`, `sql`, `file`, `separator`, `header`, and
/// `connection`, the key of a connection its datasets share.
pub type Params = Vec<(String, String)>;

/// The value of `key` in `params` (empty when missing).
pub fn param<'a>(params: &'a [(String, String)], key: &str) -> &'a str {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// Something that has engines: the ones built in, or a loaded library.
pub trait Engines {
    /// The engines it has (`sqlite`, `duckdb`, ...).
    fn names(&self) -> Vec<String>;
    /// Opens a dataset's storage.
    fn open(&self, engine: &str, params: &[(String, String)]) -> Result<Box<dyn Backend>, String>;
    /// Runs statements that return no rows; the rows they changed, when
    /// the engine counts them.
    fn execute(
        &self,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
    ) -> Result<usize, String>;
    /// Closes the shared connection `key` (its component is gone).
    fn release(&self, _engine: &str, _key: &str) {}
    /// The database's tables, views, keys and indexes.
    fn schema(&self, engine: &str, _params: &[(String, String)]) -> Result<Schema, String> {
        Err(format!("the {engine} engine reads no schema"))
    }
    /// Names the server lists (`databases`, `schemas`; ODBC: `dsns`,
    /// `drivers`).
    fn list(
        &self,
        engine: &str,
        _params: &[(String, String)],
        what: &str,
    ) -> Result<Vec<String>, String> {
        Err(format!("the {engine} engine lists no {what}"))
    }
    /// Runs one statement once per row of `rows`, the row's values for
    /// the parameters `names` (`db-array-dml`); the rows changed.  This
    /// default runs it row by row through [`Engines::execute`]; engines
    /// prepare it once.
    #[cfg(feature = "db-array-dml")]
    fn execute_many(
        &self,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
        names: &[String],
        rows: &[Vec<super::FieldValue>],
    ) -> Result<usize, String> {
        let mut n = 0;
        for row in rows {
            let mut p = params.to_vec();
            p.extend(
                names
                    .iter()
                    .zip(row)
                    .map(|(name, v)| (format!("param:{name}"), super::params::encode(v))),
            );
            n += self.execute(engine, &p, sql)?;
        }
        Ok(n)
    }
    /// Starts listening for the server's events `names` on listener `key`
    /// (its own connection; `db-events`).
    #[cfg(feature = "db-events")]
    fn listen(
        &self,
        engine: &str,
        _params: &[(String, String)],
        _key: &str,
        _names: &[String],
    ) -> Result<(), String> {
        Err(format!(
            "the {engine} engine has no events (PostgreSQL's LISTEN/NOTIFY has)"
        ))
    }
    /// The events listener `key` received since the last call: `(name,
    /// payload)`.
    #[cfg(feature = "db-events")]
    fn poll_events(&self, engine: &str, _key: &str) -> Result<Vec<(String, String)>, String> {
        Err(format!("the {engine} engine has no events"))
    }
    /// Stops listener `key`.
    #[cfg(feature = "db-events")]
    fn unlisten(&self, _engine: &str, _key: &str) {}
    /// Whether the engine opened shared connection `key` again since the
    /// last call (it was lost: a transaction it had is gone).
    fn reconnected(&self, _engine: &str, _key: &str) -> bool {
        false
    }
    /// For a library: the calls any thread may make to run cancellable
    /// statements (`db-async`).  The built-in engines need none.
    #[cfg(feature = "db-async")]
    fn job_link(&self) -> Option<super::bridge::RemoteLink> {
        None
    }
}

thread_local! {
    /// The installed providers, by name (the data package's crate name).
    static PROVIDERS: RefCell<Vec<(String, Rc<dyn Engines>)>> = RefCell::new(Vec::new());
    /// The shared connections this program's engines opened again after
    /// losing them, not asked about yet.
    static RECONNECTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// An engine opened shared connection `key` again (it was lost).
pub fn note_reconnected(key: &str) {
    RECONNECTED.with(|r| {
        let mut r = r.borrow_mut();
        if !r.iter().any(|k| k == key) {
            r.push(key.to_string());
        }
    });
}

fn take_reconnected(key: &str) -> bool {
    RECONNECTED.with(|r| {
        let mut r = r.borrow_mut();
        let before = r.len();
        r.retain(|k| k != key);
        r.len() != before
    })
}

/// Whether `engine` opened connection `key` again since the last call.
pub fn reconnected(engine: &str, key: &str) -> bool {
    provider(engine).is_some_and(|p| p.reconnected(engine, key))
}

/// Adds `provider` (replacing one of the same name).
pub fn install(name: &str, provider: Rc<dyn Engines>) {
    PROVIDERS.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|(n, _)| n != name);
        p.push((name.to_string(), provider));
    });
}

/// Removes provider `name`; datasets it opened keep working until closed.
pub fn uninstall(name: &str) -> bool {
    PROVIDERS.with(|p| {
        let mut p = p.borrow_mut();
        let before = p.len();
        p.retain(|(n, _)| n != name);
        p.len() != before
    })
}

/// The provider of `engine`: built in first, then the installed ones.
fn provider(engine: &str) -> Option<Rc<dyn Engines>> {
    if Native.names().iter().any(|n| n == engine) {
        return Some(Rc::new(Native));
    }
    PROVIDERS.with(|p| {
        p.borrow()
            .iter()
            .rev()
            .find(|(_, e)| e.names().iter().any(|n| n == engine))
            .map(|(_, e)| e.clone())
    })
}

/// Whether some provider has `engine`.
pub fn available(engine: &str) -> bool {
    provider(engine).is_some()
}

fn missing(engine: &str) -> String {
    format!(
        "there is no {engine} engine: build the program with CCL's db-{engine} feature (Final Forge: install the data package)"
    )
}

/// Opens a dataset's storage with `engine`.
pub fn open(engine: &str, params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
    // `db-async`: what a dataset would open is asked for, or the records
    // a worker read are put in the storage it opens.
    #[cfg(feature = "db-async")]
    if let Some(r) = super::async_exec::open_hook(engine, params) {
        return r;
    }
    #[cfg(feature = "db-trace")]
    if super::trace::tracing() {
        let b = super::trace::traced(
            super::trace::TraceKind::Open,
            engine,
            params,
            "",
            |_| None,
            || {
                provider(engine)
                    .ok_or_else(|| missing(engine))?
                    .open(engine, params)
            },
        )?;
        return Ok(super::trace::TracingBackend::wrap(b, engine, params));
    }
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .open(engine, params)
}

/// Runs statements with `engine`.
pub fn execute(engine: &str, params: &[(String, String)], sql: &str) -> Result<usize, String> {
    // `db-async`: what a statement would run is asked for.
    #[cfg(feature = "db-async")]
    if let Some(r) = super::async_exec::execute_hook(engine, params, sql) {
        return r;
    }
    #[cfg(feature = "db-trace")]
    if super::trace::tracing() {
        return super::trace::traced(
            super::trace::TraceKind::Execute,
            engine,
            params,
            sql,
            |n| Some(*n),
            || {
                provider(engine)
                    .ok_or_else(|| missing(engine))?
                    .execute(engine, params, sql)
            },
        );
    }
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .execute(engine, params, sql)
}

/// Closes shared connection `key` of `engine`, wherever it is open.
pub fn release(engine: &str, key: &str) {
    // The worker thread that ran its commands goes with it.
    #[cfg(feature = "db-async")]
    super::async_exec::release_worker(key);
    if let Some(p) = provider(engine) {
        p.release(engine, key);
    }
}

/// The schema of the database `params` reach with `engine`.
pub fn schema(engine: &str, params: &[(String, String)]) -> Result<Schema, String> {
    #[cfg(feature = "db-trace")]
    if super::trace::tracing() {
        return super::trace::traced(
            super::trace::TraceKind::Metadata,
            engine,
            params,
            "schema",
            |s: &Schema| Some(s.tables.len()),
            || {
                provider(engine)
                    .ok_or_else(|| missing(engine))?
                    .schema(engine, params)
            },
        );
    }
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .schema(engine, params)
}

/// What `engine` lists (`databases`, `schemas`, `dsns`, `drivers`).
pub fn list(engine: &str, params: &[(String, String)], what: &str) -> Result<Vec<String>, String> {
    #[cfg(feature = "db-trace")]
    if super::trace::tracing() {
        return super::trace::traced(
            super::trace::TraceKind::Metadata,
            engine,
            params,
            &format!("list {what}"),
            |v: &Vec<String>| Some(v.len()),
            || {
                provider(engine)
                    .ok_or_else(|| missing(engine))?
                    .list(engine, params, what)
            },
        );
    }
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .list(engine, params, what)
}

/// Runs `sql` once per row of `rows` with `engine` (`db-array-dml`).
#[cfg(feature = "db-array-dml")]
pub fn execute_many(
    engine: &str,
    params: &[(String, String)],
    sql: &str,
    names: &[String],
    rows: &[Vec<super::FieldValue>],
) -> Result<usize, String> {
    #[cfg(feature = "db-trace")]
    if super::trace::tracing() {
        return super::trace::traced(
            super::trace::TraceKind::ExecuteMany,
            engine,
            params,
            sql,
            |n| Some(*n),
            || {
                provider(engine)
                    .ok_or_else(|| missing(engine))?
                    .execute_many(engine, params, sql, names, rows)
            },
        );
    }
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .execute_many(engine, params, sql, names, rows)
}

/// Listens for events `names` of the server `params` reach (`db-events`).
#[cfg(feature = "db-events")]
pub fn listen(
    engine: &str,
    params: &[(String, String)],
    key: &str,
    names: &[String],
) -> Result<(), String> {
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .listen(engine, params, key, names)
}

/// The events listener `key` received (`db-events`).
#[cfg(feature = "db-events")]
pub fn poll_events(engine: &str, key: &str) -> Result<Vec<(String, String)>, String> {
    provider(engine)
        .ok_or_else(|| missing(engine))?
        .poll_events(engine, key)
}

/// Stops listener `key` (`db-events`).
#[cfg(feature = "db-events")]
pub fn unlisten(engine: &str, key: &str) {
    if let Some(p) = provider(engine) {
        p.unlisten(engine, key);
    }
}

// ---------------------------------------------------------------------------
// `db-async`: what a worker thread needs from an engine
// ---------------------------------------------------------------------------

/// Stops the command a worker thread is running (any thread may call it;
/// shared, so it is called after the lock it is kept under is released).
#[cfg(feature = "db-async")]
pub type CancelFn = std::sync::Arc<dyn Fn() + Send + Sync>;

/// A connection moved between threads (a worker opens it, the UI thread
/// takes it over).
#[cfg(feature = "db-async")]
pub type Detached = Box<dyn std::any::Any + Send>;

/// Whether `engine` is one of this program's own (a worker thread reaches
/// only those: the data package's engines live on the UI thread).
#[cfg(feature = "db-async")]
fn is_native(engine: &str) -> bool {
    Native.names().iter().any(|n| n == engine)
}

#[cfg(feature = "db-async")]
fn not_native(engine: &str) -> String {
    if available(engine) {
        format!(
            "the {engine} engine runs in the data package, on the UI thread: its commands block"
        )
    } else {
        missing(engine)
    }
}

/// Whether commands of `params` can run on a worker thread (`db-async`):
/// the engine is built in and the connection can be reached from another
/// thread (an in-memory SQLite database cannot).  Otherwise why not.
#[cfg(feature = "db-async")]
#[allow(unused_variables)]
pub(crate) fn async_check(engine: &str, params: &[(String, String)]) -> Result<(), String> {
    if !is_native(engine) {
        return Err(not_native(engine));
    }
    if param(params, "connection").is_empty() {
        return Err("the dataset has no connection component: its commands block".into());
    }
    match engine {
        #[cfg(feature = "db-sqlite")]
        "sqlite" => super::sqlite::native::async_check(params),
        #[cfg(feature = "db-postgres")]
        "postgres" => Ok(()),
        #[cfg(feature = "db-mysql")]
        "mysql" => Ok(()),
        #[cfg(feature = "db-odbc")]
        "odbc" => Ok(()),
        _ => Err(format!(
            "the {engine} engine has nothing to run on a worker thread"
        )),
    }
}

/// On the UI thread, before a job starts: what the worker needs from the
/// UI thread's connection (DuckDB lends a clone of its database; the
/// others open a connection of their own).
#[cfg(feature = "db-async")]
#[allow(unused_variables)]
pub(crate) fn async_lend(
    engine: &str,
    params: &[(String, String)],
) -> Result<Option<Detached>, String> {
    Ok(None)
}

/// On the worker thread, before a command: the worker's connection for
/// the key is there, and the way to cancel what it runs (`None`: the
/// engine cannot cancel).
#[cfg(feature = "db-async")]
#[allow(unused_variables)]
pub(crate) fn async_accept(
    engine: &str,
    params: &[(String, String)],
    lent: Option<Detached>,
) -> Result<Option<CancelFn>, String> {
    match engine {
        #[cfg(feature = "db-sqlite")]
        "sqlite" => super::sqlite::native::async_accept(params),
        #[cfg(feature = "db-postgres")]
        "postgres" => super::postgres::native::async_accept(params),
        #[cfg(feature = "db-mysql")]
        "mysql" => super::mysql::native::async_accept(params),
        #[cfg(feature = "db-odbc")]
        "odbc" => super::odbc::native::async_accept(params),
        _ => Err(format!(
            "the {engine} engine has nothing to run on a worker thread"
        )),
    }
}

/// On a worker thread: a new connection to the database of `params`, for
/// the UI thread to take over ([`async_adopt`]).
#[cfg(feature = "db-async")]
#[allow(unused_variables)]
pub(crate) fn async_detach(engine: &str, params: &[(String, String)]) -> Result<Detached, String> {
    if !is_native(engine) {
        return Err(not_native(engine));
    }
    match engine {
        #[cfg(feature = "db-sqlite")]
        "sqlite" => super::sqlite::native::async_detach(params),
        #[cfg(feature = "db-postgres")]
        "postgres" => super::postgres::native::async_detach(params),
        #[cfg(feature = "db-mysql")]
        "mysql" => super::mysql::native::async_detach(params),
        #[cfg(feature = "db-odbc")]
        "odbc" => super::odbc::native::async_detach(params),
        _ => Err(format!(
            "the {engine} engine opens no connection of its own"
        )),
    }
}

/// On the UI thread: connection `key` is the one a worker opened.
#[cfg(feature = "db-async")]
#[allow(unused_variables)]
pub(crate) fn async_adopt(engine: &str, key: &str, conn: Detached) -> Result<(), String> {
    match engine {
        #[cfg(feature = "db-sqlite")]
        "sqlite" => super::sqlite::native::async_adopt(key, conn),
        #[cfg(feature = "db-postgres")]
        "postgres" => super::postgres::native::async_adopt(key, conn),
        #[cfg(feature = "db-mysql")]
        "mysql" => super::mysql::native::async_adopt(key, conn),
        #[cfg(feature = "db-odbc")]
        "odbc" => super::odbc::native::async_adopt(key, conn),
        _ => Err(format!(
            "the {engine} engine opens no connection of its own"
        )),
    }
}

// ---------------------------------------------------------------------------
// `db-async`: statements run on a thread of the caller's, and canceled
// ---------------------------------------------------------------------------

/// What a job gave.
#[cfg(feature = "db-async")]
#[derive(Clone, Debug)]
pub enum JobOutput {
    /// The fields and rows of a statement that returns rows.
    Rows(Vec<super::Field>, Vec<super::Row>),
    /// The rows a statement changed.
    Affected(usize),
}

#[cfg(feature = "db-async")]
fn cancels() -> &'static std::sync::Mutex<std::collections::HashMap<u64, CancelFn>> {
    static CANCELS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<u64, CancelFn>>,
    > = std::sync::OnceLock::new();
    CANCELS.get_or_init(Default::default)
}

/// Runs `sql` as job `job` with this program's own engine, on the calling
/// thread and its connection for the `connection` key of `params` (made
/// when the thread has none); [`native_cancel_job`] stops it from any thread.
#[cfg(feature = "db-async")]
pub(crate) fn native_run_job(
    job: u64,
    engine: &str,
    params: &[(String, String)],
    sql: &str,
    query: bool,
) -> Result<JobOutput, String> {
    if !is_native(engine) {
        return Err(not_native(engine));
    }
    if param(params, "connection").is_empty() {
        return Err("a job needs a connection key".into());
    }
    let cancel = async_accept(engine, params, None)?;
    if let Some(c) = cancel {
        cancels()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job, c);
    }
    let r = if query {
        let mut p: Params = params
            .iter()
            .filter(|(k, _)| k != "kind" && k != "sql")
            .cloned()
            .collect();
        p.push(("kind".into(), "query".into()));
        p.push(("sql".into(), sql.to_string()));
        Native
            .open(engine, &p)
            .and_then(|mut b| b.load())
            .map(|(f, r)| JobOutput::Rows(f, r))
    } else {
        Native.execute(engine, params, sql).map(JobOutput::Affected)
    };
    cancels()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&job);
    r
}

/// Tells the engine to stop job `job`; whether it is running with a way to cancel.
#[cfg(feature = "db-async")]
pub(crate) fn native_cancel_job(job: u64) -> bool {
    let cancel = cancels()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&job)
        .cloned();
    match cancel {
        Some(cancel) => {
            cancel();
            true
        }
        None => false,
    }
}

/// Where cancellable statements run: this program's own engines, or the
/// data package's (called from the worker's thread).
#[cfg(feature = "db-async")]
#[derive(Clone, Copy)]
pub enum JobLink {
    Native,
    Remote(super::bridge::RemoteLink),
}

#[cfg(feature = "db-async")]
impl JobLink {
    /// Runs `sql` as job `job` on the calling thread's connection (see [`native_run_job`]).
    pub fn run(
        &self,
        job: u64,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
        query: bool,
    ) -> Result<JobOutput, String> {
        match self {
            JobLink::Native => native_run_job(job, engine, params, sql, query),
            JobLink::Remote(r) => r.run_job(job, engine, params, sql, query),
        }
    }

    /// Cancels job `job` (any thread).  A cancel before the statement starts is lost: send it again.
    pub fn cancel(&self, job: u64) -> bool {
        match self {
            JobLink::Native => native_cancel_job(job),
            JobLink::Remote(r) => r.cancel_job(job),
        }
    }

    /// Closes the calling thread's connection `key`.
    pub fn release(&self, engine: &str, key: &str) {
        match self {
            JobLink::Native => Native.release(engine, key),
            JobLink::Remote(r) => r.release(engine, key),
        }
    }
}

/// The link for running cancellable statements of `engine` (on the UI
/// thread: the link is then used from any thread).
#[cfg(feature = "db-async")]
pub fn job_link(engine: &str) -> Result<JobLink, String> {
    if is_native(engine) {
        return Ok(JobLink::Native);
    }
    match provider(engine) {
        Some(p) => match p.job_link() {
            Some(l) if l.supports_jobs() => Ok(JobLink::Remote(l)),
            Some(_) => Err("the data package was built without db-async: update it (Final Forge's data package must be the one that came with this version)".into()),
            None => Err(format!("the {engine} engine cannot run a statement on a worker thread")),
        },
        None => Err(missing(engine)),
    }
}

/// The engines this program was built with.
pub struct Native;

impl Engines for Native {
    fn names(&self) -> Vec<String> {
        let mut v: Vec<&str> = Vec::new();
        if cfg!(feature = "db-csv") {
            v.push("csv");
        }
        if cfg!(feature = "db-sqlite") {
            v.push("sqlite");
        }
        if cfg!(feature = "db-parquet") {
            v.push("parquet");
        }
        if cfg!(feature = "db-postgres") {
            v.push("postgres");
        }
        if cfg!(feature = "db-mysql") {
            v.push("mysql");
        }
        if cfg!(feature = "db-odbc") {
            v.push("odbc");
        }
        v.into_iter().map(str::to_string).collect()
    }

    #[allow(unused_variables)]
    fn open(&self, engine: &str, params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        match engine {
            #[cfg(feature = "db-csv")]
            "csv" => super::csv::native::open(params),
            #[cfg(feature = "db-sqlite")]
            "sqlite" => super::sqlite::native::open(params),
            #[cfg(feature = "db-parquet")]
            "parquet" => super::parquet::native::open(params),
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::open(params),
            #[cfg(feature = "db-mysql")]
            "mysql" => super::mysql::native::open(params),
            #[cfg(feature = "db-odbc")]
            "odbc" => super::odbc::native::open(params),
            _ => Err(missing(engine)),
        }
    }

    #[allow(unused_variables)]
    fn execute(
        &self,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
    ) -> Result<usize, String> {
        match engine {
            #[cfg(feature = "db-sqlite")]
            "sqlite" => super::sqlite::native::execute(params, sql),
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::execute(params, sql),
            #[cfg(feature = "db-mysql")]
            "mysql" => super::mysql::native::execute(params, sql),
            #[cfg(feature = "db-odbc")]
            "odbc" => super::odbc::native::execute(params, sql),
            _ => Err(format!("the {engine} engine runs no statements")),
        }
    }

    #[allow(unused_variables)]
    fn schema(&self, engine: &str, params: &[(String, String)]) -> Result<Schema, String> {
        match engine {
            #[cfg(feature = "db-sqlite")]
            "sqlite" => super::sqlite::native::schema(params),
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::schema(params),
            #[cfg(feature = "db-mysql")]
            "mysql" => super::mysql::native::schema(params),
            #[cfg(feature = "db-odbc")]
            "odbc" => super::odbc::native::schema(params),
            _ => Err(format!("the {engine} engine reads no schema")),
        }
    }

    #[allow(unused_variables)]
    fn list(
        &self,
        engine: &str,
        params: &[(String, String)],
        what: &str,
    ) -> Result<Vec<String>, String> {
        match engine {
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::list(params, what),
            #[cfg(feature = "db-mysql")]
            "mysql" => super::mysql::native::list(params, what),
            #[cfg(feature = "db-odbc")]
            "odbc" => super::odbc::native::list(params, what),
            _ => Err(format!("the {engine} engine lists no {what}")),
        }
    }

    #[cfg(feature = "db-array-dml")]
    #[allow(unused_variables)]
    fn execute_many(
        &self,
        engine: &str,
        params: &[(String, String)],
        sql: &str,
        names: &[String],
        rows: &[Vec<super::FieldValue>],
    ) -> Result<usize, String> {
        match engine {
            #[cfg(feature = "db-sqlite")]
            "sqlite" => super::sqlite::native::execute_many(params, sql, names, rows),
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::execute_many(params, sql, names, rows),
            #[cfg(feature = "db-mysql")]
            "mysql" => super::mysql::native::execute_many(params, sql, names, rows),
            // ODBC: row by row (the driver prepares as it can).
            _ => {
                let mut n = 0;
                for row in rows {
                    let mut p = params.to_vec();
                    p.extend(
                        names
                            .iter()
                            .zip(row)
                            .map(|(name, v)| (format!("param:{name}"), super::params::encode(v))),
                    );
                    n += self.execute(engine, &p, sql)?;
                }
                Ok(n)
            }
        }
    }

    #[cfg(feature = "db-events")]
    #[allow(unused_variables)]
    fn listen(
        &self,
        engine: &str,
        params: &[(String, String)],
        key: &str,
        names: &[String],
    ) -> Result<(), String> {
        match engine {
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::listen(params, key, names),
            _ => Err(format!(
                "the {engine} engine has no events (PostgreSQL's LISTEN/NOTIFY has)"
            )),
        }
    }

    #[cfg(feature = "db-events")]
    #[allow(unused_variables)]
    fn poll_events(&self, engine: &str, key: &str) -> Result<Vec<(String, String)>, String> {
        match engine {
            #[cfg(feature = "db-postgres")]
            "postgres" => super::postgres::native::poll_events(key),
            _ => Err(format!("the {engine} engine has no events")),
        }
    }

    #[cfg(feature = "db-events")]
    #[allow(unused_variables)]
    fn unlisten(&self, engine: &str, key: &str) {
        #[cfg(feature = "db-postgres")]
        if engine == "postgres" {
            super::postgres::native::unlisten(key);
        }
    }

    fn reconnected(&self, _engine: &str, key: &str) -> bool {
        take_reconnected(key)
    }

    #[allow(unused_variables)]
    fn release(&self, engine: &str, key: &str) {
        #[cfg(feature = "db-sqlite")]
        if engine == "sqlite" {
            super::sqlite::native::release(key);
        }
        #[cfg(feature = "db-postgres")]
        if engine == "postgres" {
            super::postgres::native::release(key);
        }
        #[cfg(feature = "db-mysql")]
        if engine == "mysql" {
            super::mysql::native::release(key);
        }
        #[cfg(feature = "db-odbc")]
        if engine == "odbc" {
            super::odbc::native::release(key);
        }
    }
}
