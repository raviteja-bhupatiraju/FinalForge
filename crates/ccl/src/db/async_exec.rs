//! Asynchronous commands (feature `db-async`, FireDAC's
//! `ResourceOptions.CmdExecMode`): a connection can run what its datasets
//! and statements ask on a worker thread, so a slow query does not freeze
//! the window.
//!
//! `CmdExecMode` (a connection's property; its datasets and queries follow
//! it):
//!
//! * `amBlocking` (the default): as without this feature.
//! * `amAsync`: `Active := True`, `ExecSQL` ([`exec_query`]), `Connected := True`
//!   and [`exec_sql`] start the command and return at once; the result
//!   arrives on the UI thread as `AfterOpen` (a dataset) and the
//!   connection's `AfterExecute` or `OnExecuteError`.
//! * `amNonBlocking`: the call waits for the result, but the program's
//!   messages are processed meanwhile (the window stays alive; a button
//!   can [`abort_job`]).
//! * `amCancelDialog`: as `amNonBlocking`, with a small window that has a
//!   Cancel button.
//!
//! [`abort_job`] (FireDAC's `AbortJob`) cancels the command of a
//! component: PostgreSQL with a cancel request, MySQL with `KILL QUERY`,
//! SQLite and DuckDB with their interrupt.  ODBC cannot: the command runs
//! on, its result is dropped.  `CmdExecTimeout` (milliseconds) cancels a
//! command that takes longer, with the error kind `ekCmdTimeout`.
//!
//! # What runs where
//!
//! A worker thread has a connection of its own to the database (one per
//! connection component, kept while the component lives).  So an
//! asynchronous command is not part of the program's open transaction and
//! does not see its uncommitted changes.  An in-memory SQLite database
//! lives in one connection and a dataset without a connection component
//! has no key to share: their commands block (see [`fallback_reason`]), as
//! do the engines of the data package (Final Forge's designer).
//!
//! A dataset opened asynchronously reads its records on the worker; the
//! UI thread then makes the storage as always (it opens the connection
//! there: set `Connected := True` first and it is a connection already
//! open) and puts the records in.  Refresh, writes and the other
//! operations run on the UI thread as before.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::engine::{self, CancelFn, Detached, Params};
use super::errors::{self, DbErrorKind};
use super::transaction::{self, Connection};
use super::{Backend, DataSet, DataSetEvent, Field, FieldValue, Row};
use crate::app::{App, AppSender};
use crate::component::ComponentId;
use crate::types::*;

crate::ccl_enum! {
    /// `CmdExecMode`: how a connection's commands run (FireDAC's
    /// `TFDStanAsyncMode`).
    #[derive(Default)]
    pub enum CmdExecMode {
        /// On the UI thread; the call returns with the result.
        #[default]
        Blocking => "amBlocking",
        /// On a worker; the call waits, the program's messages go on.
        NonBlocking => "amNonBlocking",
        /// As `amNonBlocking`, with a window that has a Cancel button.
        CancelDialog => "amCancelDialog",
        /// On a worker; the call returns at once, the result is an event.
        Async => "amAsync",
    }
}

/// `AfterExecute`: a command of an asynchronous mode finished.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExecuteArgs {
    /// `open` (a dataset), `execute` (a statement) or `connect`.
    pub kind: String,
    /// The dataset or query (its name), when it has one here.
    pub data_set: String,
    pub sql: String,
    /// The records read (`open`) or the rows changed (`execute`).
    pub rows: usize,
    pub elapsed_ms: u64,
}

/// `OnExecuteError`: a command of an asynchronous mode failed; set
/// `handled` to take the error (otherwise it is reported as a blocking
/// command's is: `ExecSQL` fails, a dataset stays closed with its
/// `last_error`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExecuteErrorArgs {
    pub kind: String,
    pub data_set: String,
    pub sql: String,
    pub message: String,
    pub error_kind: DbErrorKind,
    pub handled: bool,
}

/// What `AbortJob` leaves as the error.
pub const CANCELLED: &str = "the command was canceled (AbortJob)";

// ---------------------------------------------------------------------------
// A job, as the worker and the UI thread see it
// ---------------------------------------------------------------------------

/// What a job reads, runs or opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Open,
    Exec,
    Connect,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Open => "open",
            Kind::Exec => "execute",
            Kind::Connect => "connect",
        }
    }
}

/// What a worker brings back.
enum Outcome {
    Rows(Vec<Field>, Vec<Row>),
    Affected(usize),
    Connection(Detached),
}

/// Why a job was stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Abort,
    Timeout(u32),
}

/// Sets `RowsAffected` of a query from a result that arrives later.
type OnAffected = Box<dyn FnOnce(&mut App, usize)>;

/// What the UI thread and the worker share about one job.
struct Shared {
    why: Mutex<Option<Why>>,
    aborted: AtomicBool,
    cancel: Mutex<Option<CancelFn>>,
    done: (Mutex<bool>, Condvar),
    outcome: Mutex<Option<Result<Outcome, String>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn new() -> Arc<Shared> {
        Arc::new(Shared {
            why: Mutex::new(None),
            aborted: AtomicBool::new(false),
            cancel: Mutex::new(None),
            done: (Mutex::new(false), Condvar::new()),
            outcome: Mutex::new(None),
        })
    }

    fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    fn why(&self) -> Option<Why> {
        *lock(&self.why)
    }

    /// Stops the job: its flag is set (a job not started does not start)
    /// and the engine's cancel is called when the worker has one.
    /// Whether the engine could be told (otherwise the command runs on).
    fn abort(self: &Arc<Self>, why: Why) -> bool {
        {
            let mut w = lock(&self.why);
            if w.is_none() {
                *w = Some(why);
            }
        }
        self.aborted.store(true, Ordering::SeqCst);
        // Called with the lock released: a cancel may take a while (a
        // connection of its own) and must not hold up the worker.
        let cancel = lock(&self.cancel).clone();
        let told = match cancel {
            Some(cancel) => {
                cancel();
                true
            }
            None => false,
        };
        if told {
            self.keep_cancelling();
        }
        told
    }

    /// A cancel that comes before the statement has started is lost (the
    /// engines only stop what runs): it is sent again, with growing
    /// pauses, until the job is done.
    fn keep_cancelling(self: &Arc<Self>) {
        let me = self.clone();
        let _ = std::thread::Builder::new()
            .name("ccl-db-cancel".into())
            .spawn(move || {
                let (m, cv) = &me.done;
                for ms in [10u64, 20, 40, 80, 160, 320]
                    .into_iter()
                    .chain(std::iter::repeat_n(500, 120))
                {
                    let guard = lock(m);
                    let (guard, _) = cv
                        .wait_timeout_while(guard, Duration::from_millis(ms), |done| !*done)
                        .unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        return;
                    }
                    drop(guard);
                    let cancel = lock(&me.cancel).clone();
                    if let Some(cancel) = cancel {
                        cancel();
                    }
                }
            });
    }

    fn finish(&self, r: Result<Outcome, String>) {
        *lock(&self.outcome) = Some(r);
        let (m, cv) = &self.done;
        *lock(m) = true;
        cv.notify_all();
    }

    /// The error an aborted or timed out job reports instead of the
    /// engine's (SQLite says "interrupted", PostgreSQL "canceling
    /// statement due to user request", ...).
    fn mapped(&self, r: Result<Outcome, String>) -> Result<Outcome, String> {
        // Also when a read answered "fine" after the cancel reached it (MySQL's `SLEEP` returns
        // normally when `KILL QUERY` interrupts it): rows read by a canceled job are not used.
        // A statement that did run (`Affected`) stays a success: its changes are made.
        let cancelled_read = matches!(r, Ok(Outcome::Rows(..)));
        match (&r, self.why()) {
            (Err(_), Some(Why::Abort)) => Err(CANCELLED.into()),
            (Err(_), Some(Why::Timeout(ms))) => Err(timeout_message(ms)),
            (_, Some(Why::Abort)) if cancelled_read => Err(CANCELLED.into()),
            (_, Some(Why::Timeout(ms))) if cancelled_read => Err(timeout_message(ms)),
            _ => r,
        }
    }
}

fn timeout_message(ms: u32) -> String {
    format!("the command timed out after {ms} ms (CmdExecTimeout) and was canceled")
}

/// Who waits for a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiter {
    /// Nobody: the result is applied when it arrives (`amAsync`).
    None,
    /// The call pumps messages until the job is ready.
    Pump,
    /// The call shows a window (`amCancelDialog`).
    Dialog(ComponentId),
}

/// A job on the UI thread's side.
struct UiJob {
    id: u64,
    kind: Kind,
    /// The dataset, query or connection that asked.
    target: ComponentId,
    /// The connection component (its mode, its events).
    conn: Option<ComponentId>,
    name: String,
    sql: String,
    key: String,
    shared: Arc<Shared>,
    started: Instant,
    waiter: Waiter,
    /// The result is in `shared` (the waiter takes it).
    ready: bool,
    /// Given up: the error.  A late result is dropped.
    abandoned: Option<String>,
    /// Sets `RowsAffected` of the query when the result arrives later.
    on_affected: Option<OnAffected>,
}

thread_local! {
    static JOBS: RefCell<Vec<UiJob>> = const { RefCell::new(Vec::new()) };
    /// The worker threads, by connection key.
    static WORKERS: RefCell<HashMap<String, mpsc::Sender<Task>>> = RefCell::new(HashMap::new());
    /// Why a connection's commands block (the last one).
    static FALLBACKS: RefCell<Vec<(ComponentId, String)>> = const { RefCell::new(Vec::new()) };
    static HOOK: RefCell<Hook> = const { RefCell::new(Hook::None) };
}

static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

type Task = Box<dyn FnOnce() + Send>;

/// Whether component `id` has a command running.
pub fn executing(id: ComponentId) -> bool {
    busy(id)
}

pub(crate) fn busy(id: ComponentId) -> bool {
    JOBS.with(|j| j.borrow().iter().any(|x| x.target == id))
}

/// Why the commands of connection `id` block instead of running on a
/// worker (an in-memory database, an engine of the data package, ...);
/// `None` when they run asynchronously or have not been asked to.
pub fn fallback_reason(id: ComponentId) -> Option<String> {
    FALLBACKS.with(|f| {
        f.borrow()
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, w)| w.clone())
    })
}

fn note_fallback(conn: ComponentId, why: String) {
    FALLBACKS.with(|f| {
        let mut f = f.borrow_mut();
        if f.iter().any(|(c, w)| *c == conn && *w == why) {
            return;
        }
        f.retain(|(c, _)| *c != conn);
        eprintln!("db-async: {why}");
        f.push((conn, why));
    });
}

// ---------------------------------------------------------------------------
// Worker threads
// ---------------------------------------------------------------------------

fn spawn_worker() -> Result<mpsc::Sender<Task>, String> {
    let (tx, rx) = mpsc::channel::<Task>();
    std::thread::Builder::new()
        .name("ccl-db-worker".into())
        .spawn(move || {
            while let Ok(task) = rx.recv() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
            }
            // The thread's own connections close here, while the runtime they need still exists.
            #[cfg(feature = "db-postgres")]
            super::postgres::native::close_thread_connections();
        })
        .map_err(|e| format!("could not start a worker thread: {e}"))?;
    Ok(tx)
}

/// Runs `task` on the worker of connection `key`, in turn after what it
/// ran before (a database connection runs one command at a time).
fn submit(key: &str, task: Task) -> Result<(), String> {
    if key.is_empty() {
        let tx = spawn_worker()?;
        return tx
            .send(task)
            .map_err(|_| "the worker thread is gone".to_string());
    }
    WORKERS.with(|w| {
        let mut w = w.borrow_mut();
        let task = match w.get(key) {
            Some(tx) => match tx.send(task) {
                Ok(()) => return Ok(()),
                // The thread ended: another one.
                Err(e) => e.0,
            },
            None => task,
        };
        let tx = spawn_worker()?;
        tx.send(task)
            .map_err(|_| "the worker thread is gone".to_string())?;
        w.insert(key.to_string(), tx);
        Ok(())
    })
}

/// The connection `key` is closed: its worker ends after its last command
/// (and takes the worker's own connection with it).
pub(crate) fn release_worker(key: &str) {
    let _ = WORKERS.try_with(|w| w.borrow_mut().remove(key));
}

/// A watchdog for `CmdExecTimeout`: stops the job when it runs longer.
fn watchdog(shared: Arc<Shared>, ms: u32, job: u64, sender: AppSender) {
    let spawned = std::thread::Builder::new()
        .name("ccl-db-timeout".into())
        .spawn(move || {
            let (m, cv) = &shared.done;
            let guard = lock(m);
            let (guard, waited) = cv
                .wait_timeout_while(guard, Duration::from_millis(u64::from(ms)), |done| !*done)
                .unwrap_or_else(|e| e.into_inner());
            if waited.timed_out() && !*guard {
                drop(guard);
                // An engine that cannot cancel: the UI thread gives the job up.
                if !shared.abort(Why::Timeout(ms)) {
                    sender.queue(move |app| abandon(app, job, timeout_message(ms)));
                }
            }
        });
    let _ = spawned;
}

// ---------------------------------------------------------------------------
// The hooks of `engine::open` and `engine::execute`
// ---------------------------------------------------------------------------

/// What `engine::open` and `engine::execute` do besides running.
enum Hook {
    None,
    /// Asking what a dataset opens: the first `open` is remembered.
    CaptureOpen(Option<(String, Params)>),
    /// Asking what a statement runs.
    CaptureExecute(Option<(String, Params, String)>),
    /// Opening a dataset whose records a worker read.
    Preload(Option<(Vec<Field>, Vec<Row>)>),
}

/// A storage that was only asked about.
struct Asked;

impl Backend for Asked {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        Err("this storage was only asked about".into())
    }
}

/// A storage whose first `load` gives the records a worker read.
struct Preloaded {
    inner: Box<dyn Backend>,
    rows: Option<(Vec<Field>, Vec<Row>)>,
}

impl Backend for Preloaded {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        match self.rows.take() {
            Some(r) => Ok(r),
            None => self.inner.load(),
        }
    }
    fn writable(&self) -> bool {
        self.inner.writable()
    }
    fn whole_table(&self) -> bool {
        self.inner.whole_table()
    }
    fn reloads(&self) -> bool {
        self.inner.reloads()
    }
    fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
        self.inner.write_all(fields, rows)
    }
    fn update(&mut self, fields: &[Field], old: &Row, new: &[FieldValue]) -> Result<(), String> {
        self.inner.update(fields, old, new)
    }
    fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
        self.inner.insert(fields, new)
    }
    fn insert_returning(
        &mut self,
        fields: &[Field],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        self.inner.insert_returning(fields, new)
    }
    fn delete(&mut self, fields: &[Field], row: &Row) -> Result<(), String> {
        self.inner.delete(fields, row)
    }
    fn begin_batch(&mut self) -> Result<bool, String> {
        self.inner.begin_batch()
    }
    fn end_batch(&mut self, commit: bool) -> Result<(), String> {
        self.inner.end_batch(commit)
    }
    fn refresh_row(
        &mut self,
        fields: &[Field],
        row: &Row,
    ) -> Result<Option<Vec<FieldValue>>, String> {
        self.inner.refresh_row(fields, row)
    }
    fn key_fields(&self) -> Vec<String> {
        self.inner.key_fields()
    }
    #[cfg(feature = "db-fetch")]
    fn open_cursor(
        &mut self,
        spec: &super::fetch::FetchSpec,
    ) -> Result<Option<super::fetch::OpenedCursor>, String> {
        self.inner.open_cursor(spec)
    }
    #[cfg(feature = "db-fetch")]
    fn fetch_blob(
        &mut self,
        fields: &[Field],
        row: &Row,
        field: usize,
    ) -> Result<FieldValue, String> {
        self.inner.fetch_blob(fields, row, field)
    }
}

/// `engine::open`'s first look: asked about a storage, or given the
/// records a worker read.  `None`: it opens as always.
pub(crate) fn open_hook(
    engine: &str,
    params: &[(String, String)],
) -> Option<Result<Box<dyn Backend>, String>> {
    enum Act {
        Asked,
        Preload(Vec<Field>, Vec<Row>),
    }
    let act = HOOK.with(|h| {
        let mut h = h.borrow_mut();
        match &mut *h {
            Hook::CaptureOpen(seen) => {
                if seen.is_none() {
                    *seen = Some((engine.to_string(), params.to_vec()));
                }
                Some(Act::Asked)
            }
            Hook::Preload(rows) => {
                let r = rows.take();
                *h = Hook::None;
                r.map(|(f, r)| Act::Preload(f, r))
            }
            _ => None,
        }
    })?;
    match act {
        Act::Asked => Some(Ok(Box::new(Asked))),
        // The storage as always (the hook is off now), around the records.
        Act::Preload(fields, rows) => Some(engine::open(engine, params).map(|inner| {
            Box::new(Preloaded {
                inner,
                rows: Some((fields, rows)),
            }) as Box<dyn Backend>
        })),
    }
}

/// `engine::execute`'s first look: asked about a statement.
pub(crate) fn execute_hook(
    engine: &str,
    params: &[(String, String)],
    sql: &str,
) -> Option<Result<usize, String>> {
    HOOK.with(|h| match &mut *h.borrow_mut() {
        Hook::CaptureExecute(seen) => {
            if seen.is_none() {
                *seen = Some((engine.to_string(), params.to_vec(), sql.to_string()));
            }
            Some(Ok(0))
        }
        _ => None,
    })
}

/// Whether a dataset is only being asked what it opens: a storage that
/// does its work as it is made (LocalSQL's) says it is not ready, the work
/// is done once, when the dataset opens.
#[cfg(feature = "db-localsql-component")]
pub(crate) fn capturing() -> bool {
    HOOK.with(|h| matches!(&*h.borrow(), Hook::CaptureOpen(_)))
}

fn with_hook<R>(hook: Hook, f: impl FnOnce() -> R) -> (R, Hook) {
    HOOK.with(|h| *h.borrow_mut() = hook);
    let r = f();
    let hook = HOOK.with(|h| std::mem::replace(&mut *h.borrow_mut(), Hook::None));
    (r, hook)
}

/// What opening a dataset would ask of the engine: the engine and its
/// parameters (`None`: it asks nothing, or `make` failed).
fn capture_open(
    make: impl FnOnce() -> Result<Box<dyn Backend>, String>,
) -> Option<(String, Params)> {
    match with_hook(Hook::CaptureOpen(None), make) {
        (Ok(_), Hook::CaptureOpen(seen)) => seen,
        _ => None,
    }
}

/// What a statement would ask of the engine: engine, parameters, SQL.
fn capture_execute(
    run: impl FnOnce() -> Result<usize, String>,
) -> Result<(String, Params, String), String> {
    match with_hook(Hook::CaptureExecute(None), run) {
        (Err(e), _) => Err(e),
        (Ok(_), Hook::CaptureExecute(Some(seen))) => Ok(seen),
        _ => Err("the statement runs nothing".into()),
    }
}

// ---------------------------------------------------------------------------
// Starting a job
// ---------------------------------------------------------------------------

/// What a job is.
struct Spec {
    kind: Kind,
    target: ComponentId,
    conn: ComponentId,
    name: String,
    engine: String,
    params: Params,
    sql: String,
    mode: CmdExecMode,
    timeout_ms: u32,
    on_affected: Option<OnAffected>,
}

/// The connection component whose key is `key`.
fn connection_by_key(app: &App, key: &str) -> Option<ComponentId> {
    if key.is_empty() {
        return None;
    }
    app.registry
        .iter()
        .map(|(id, _)| id)
        .find(|id| transaction::connection(app, *id).is_some_and(|c| c.connection().key == key))
}

/// A connection's mode and timeout.
fn mode_of(app: &App, conn: ComponentId) -> Option<(CmdExecMode, u32)> {
    transaction::connection(app, conn).map(|c| {
        (
            c.connection().cmd_exec_mode,
            c.connection().cmd_exec_timeout,
        )
    })
}

fn name_of(app: &App, id: ComponentId) -> String {
    app.get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

/// Starts the job of `spec` on the worker of its connection.  The window
/// of `amCancelDialog` is made first (its id is the waiter's).
fn launch(app: &mut App, spec: Spec) -> Result<u64, String> {
    let waiter = match spec.mode {
        CmdExecMode::Async | CmdExecMode::Blocking => Waiter::None,
        CmdExecMode::NonBlocking => Waiter::Pump,
        CmdExecMode::CancelDialog => Waiter::Dialog(build_dialog(app, &spec)),
    };
    let fail = |app: &mut App, e: String| -> Result<u64, String> {
        if let Waiter::Dialog(f) = waiter {
            app.destroy(f);
        }
        Err(e)
    };
    let lent = match if spec.kind == Kind::Connect {
        Ok(None)
    } else {
        engine::async_lend(&spec.engine, &spec.params)
    } {
        Ok(l) => l,
        Err(e) => return fail(app, e),
    };
    let id = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
    let shared = Shared::new();
    let key = super::engine::param(&spec.params, "connection").to_string();
    let sender = app.sender();
    JOBS.with(|j| {
        j.borrow_mut().push(UiJob {
            id,
            kind: spec.kind,
            target: spec.target,
            conn: Some(spec.conn),
            name: spec.name.clone(),
            sql: spec.sql.clone(),
            key: key.clone(),
            shared: shared.clone(),
            started: Instant::now(),
            waiter,
            ready: false,
            abandoned: None,
            on_affected: spec.on_affected,
        })
    });
    let work = {
        let (kind, engine, params, sql, shared, sender) = (
            spec.kind,
            spec.engine,
            spec.params,
            spec.sql,
            shared.clone(),
            sender.clone(),
        );
        move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_on_worker(kind, &engine, &params, &sql, lent, &shared)
            }))
            .unwrap_or_else(|_| Err("the worker thread panicked".into()));
            let r = shared.mapped(r);
            shared.finish(r);
            sender.queue(move |app| complete(app, id));
        }
    };
    if let Err(e) = submit(&key, Box::new(work)) {
        JOBS.with(|j| j.borrow_mut().retain(|x| x.id != id));
        return fail(app, e);
    }
    if spec.timeout_ms > 0 {
        watchdog(shared, spec.timeout_ms, id, sender);
    }
    Ok(id)
}

/// What the worker does (on its own thread).
fn run_on_worker(
    kind: Kind,
    engine: &str,
    params: &[(String, String)],
    sql: &str,
    lent: Option<Detached>,
    shared: &Shared,
) -> Result<Outcome, String> {
    if shared.aborted() {
        return Err(CANCELLED.into());
    }
    if kind == Kind::Connect {
        return engine::async_detach(engine, params).map(Outcome::Connection);
    }
    let cancel = engine::async_accept(engine, params, lent)?;
    *lock(&shared.cancel) = cancel;
    // Aborted meanwhile: the command is not started, or is canceled at once.
    if shared.aborted() {
        let cancel = lock(&shared.cancel).take();
        if let Some(c) = cancel {
            c();
        }
        return Err(CANCELLED.into());
    }
    let r = match kind {
        Kind::Open => engine::open(engine, params)
            .and_then(|mut b| b.load())
            .map(|(f, r)| Outcome::Rows(f, r)),
        _ => engine::execute(engine, params, sql).map(Outcome::Affected),
    };
    *lock(&shared.cancel) = None;
    r
}

// ---------------------------------------------------------------------------
// The result arrives
// ---------------------------------------------------------------------------

/// The UI thread hears that job `id` finished.
fn complete(app: &mut App, id: u64) {
    enum Next {
        Ignore,
        Wake(Waiter),
        Apply(UiJob),
    }
    let next = JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let Some(i) = j.iter().position(|x| x.id == id) else {
            return Next::Ignore;
        };
        if j[i].waiter == Waiter::None {
            return Next::Apply(j.remove(i));
        }
        j[i].ready = true;
        Next::Wake(j[i].waiter)
    });
    match next {
        Next::Ignore | Next::Wake(Waiter::Pump | Waiter::None) => {}
        Next::Wake(Waiter::Dialog(f)) => close_dialog(app, f),
        Next::Apply(job) => {
            let result = take_outcome(&job);
            apply(app, job, result);
        }
    }
}

fn take_outcome(job: &UiJob) -> Result<Outcome, String> {
    if let Some(e) = &job.abandoned {
        return Err(e.clone());
    }
    lock(&job.shared.outcome)
        .take()
        .unwrap_or_else(|| Err("the command ended without a result".into()))
}

/// Gives job `id` up: its error is `message`, a later result is dropped.
fn abandon(app: &mut App, id: u64, message: String) {
    enum Next {
        Ignore,
        Wake(Waiter),
        Apply(UiJob),
    }
    let next = JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let Some(i) = j.iter().position(|x| x.id == id) else {
            return Next::Ignore;
        };
        if j[i].ready || j[i].abandoned.is_some() {
            return Next::Ignore;
        }
        j[i].abandoned = Some(message);
        if j[i].waiter == Waiter::None {
            return Next::Apply(j.remove(i));
        }
        Next::Wake(j[i].waiter)
    });
    match next {
        Next::Ignore | Next::Wake(Waiter::Pump | Waiter::None) => {}
        Next::Wake(Waiter::Dialog(f)) => close_dialog(app, f),
        Next::Apply(job) => {
            let result = take_outcome(&job);
            apply(app, job, result);
        }
    }
}

/// `AbortJob`: stops the command component `id` is running: a dataset's
/// or query's own, or (a connection) every command of the connection.
/// Whether there was one.
pub fn abort_job(app: &mut App, id: ComponentId) -> bool {
    let found: Vec<(u64, Arc<Shared>)> = JOBS.with(|j| {
        j.borrow()
            .iter()
            .filter(|x| (x.target == id || x.conn == Some(id)) && x.abandoned.is_none() && !x.ready)
            .map(|x| (x.id, x.shared.clone()))
            .collect()
    });
    for (job, shared) in &found {
        // An engine that cannot cancel (or a job not started): given up here.
        if !shared.abort(Why::Abort) {
            abandon(app, *job, CANCELLED.into());
        }
    }
    !found.is_empty()
}

/// Waits for job `id` (the call pumps the program's messages).
fn wait_ready(app: &mut App, id: u64) {
    loop {
        let over = JOBS.with(|j| {
            j.borrow()
                .iter()
                .find(|x| x.id == id)
                .is_none_or(|x| x.ready || x.abandoned.is_some())
        });
        if over {
            break;
        }
        app.process_messages();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Waits for job `id` as its waiter does: pumping, or with the window.
fn wait(app: &mut App, id: u64) {
    let waiter = JOBS.with(|j| {
        j.borrow()
            .iter()
            .find(|x| x.id == id)
            .map(|x| (x.waiter, x.target, x.ready || x.abandoned.is_some()))
    });
    match waiter {
        Some((Waiter::Dialog(form), target, false)) => {
            if app.show_modal(form) == ModalResult::Cancel {
                abort_job(app, target);
            }
            app.destroy(form);
            wait_ready(app, id);
        }
        Some((Waiter::Dialog(form), _, true)) => app.destroy(form),
        _ => wait_ready(app, id),
    }
}

/// The job's result, after the wait.
fn finished(id: u64) -> Option<(UiJob, Result<Outcome, String>)> {
    let job = JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let i = j.iter().position(|x| x.id == id)?;
        Some(j.remove(i))
    })?;
    let result = take_outcome(&job);
    Some((job, result))
}

// ---------------------------------------------------------------------------
// The window of `amCancelDialog`
// ---------------------------------------------------------------------------

fn build_dialog(app: &mut App, spec: &Spec) -> ComponentId {
    use crate::forms::Form;
    use crate::stdctrls::{Button, Label};
    let f = app.create::<Form>(None);
    let fid = f.id();
    {
        let form = &mut app[f];
        form.form.set_caption("Executing");
        form.form.set_border_style(FormBorderStyle::Dialog);
        form.form.set_position(Position::MainFormCenter);
        form.form.ctl.set_size(360, 110);
    }
    let what: String = spec
        .sql
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(52)
        .collect();
    let text = match spec.kind {
        Kind::Connect => "Connecting to the database...".to_string(),
        _ if what.is_empty() => "Running the command...".to_string(),
        _ => format!("Running: {what}"),
    };
    let label = app.create_control::<Label>(Some(fid), fid);
    app[label].set_caption(text.as_str());
    app[label].ctl.set_position(12, 14);
    let b = app.create_named::<Button>(Some(fid), "Cancel");
    app.set_parent(b.id(), Some(fid));
    app[b].set_caption("Cancel");
    app[b].cancel = true;
    app[b].modal_result = ModalResult::Cancel;
    app[b].ctl.set_bounds(272, 46, 76, 25);
    fid
}

fn close_dialog(app: &mut App, form: ComponentId) {
    if let Some(f) = app.form_mut(form) {
        f.set_modal_result(ModalResult::Ok);
    }
}

// ---------------------------------------------------------------------------
// The events
// ---------------------------------------------------------------------------

fn after_event(app: &mut App, c: &mut dyn Connection, job: &UiJob, rows: usize) {
    let mut a = ExecuteArgs {
        kind: job.kind.name().into(),
        data_set: job.name.clone(),
        sql: job.sql.clone(),
        rows,
        elapsed_ms: job.started.elapsed().as_millis() as u64,
    };
    crate::fire!(
        c.connection_mut().after_execute,
        app,
        c.as_component_mut(),
        &mut a
    );
}

/// `OnExecuteError`; whether a handler took the error.
fn error_event(app: &mut App, c: &mut dyn Connection, job: &UiJob, message: &str) -> bool {
    let mut a = ExecuteErrorArgs {
        kind: job.kind.name().into(),
        data_set: job.name.clone(),
        sql: job.sql.clone(),
        message: message.to_string(),
        error_kind: errors::note(message),
        handled: false,
    };
    crate::fire!(
        c.connection_mut().on_execute_error,
        app,
        c.as_component_mut(),
        &mut a
    );
    a.handled
}

fn fire_after(app: &mut App, job: &UiJob, rows: usize) {
    if let Some(conn) = job.conn {
        let _ = transaction::with_connection(app, conn, |app, c| {
            after_event(app, c, job, rows);
            Ok(())
        });
    }
}

fn fire_error(app: &mut App, job: &UiJob, message: &str) -> bool {
    let Some(conn) = job.conn else { return false };
    transaction::with_connection(app, conn, |app, c| Ok(error_event(app, c, job, message)))
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Applying a result
// ---------------------------------------------------------------------------

/// A result of an `amAsync` job: on the component that asked.
fn apply(app: &mut App, job: UiJob, result: Result<Outcome, String>) {
    match job.kind {
        Kind::Open => {
            let target = job.target;
            let _ = super::with_data_set(app, target, |app, ds| {
                finish_open(app, ds, &job, result);
                Ok(())
            });
        }
        Kind::Exec => {
            let _ = finish_exec(app, job, result);
        }
        Kind::Connect => {
            let target = job.target;
            let _ = transaction::with_connection(app, target, |app, c| {
                if let Err(e) = finish_connect(app, c, &job, result)
                    && e != super::ABORTED
                {
                    app.handle_exception(format!("could not connect: {e}"));
                }
                Ok(())
            });
        }
    }
}

/// A dataset opened by a worker: its records in, `AfterOpen`.
fn finish_open(app: &mut App, ds: &mut dyn DataSet, job: &UiJob, result: Result<Outcome, String>) {
    // Closed again while the worker read.
    if !ds.core().want_active {
        return;
    }
    let result = match result {
        Ok(Outcome::Rows(fields, rows)) => {
            let count = rows.len();
            let (opened, _) = with_hook(Hook::Preload(Some((fields, rows))), || {
                ds.make_backend(app).and_then(|b| ds.core_mut().open(b))
            });
            opened.map(|()| count)
        }
        Ok(_) => Err("the worker brought no records".to_string()),
        Err(e) => Err(e),
    };
    match result {
        Ok(count) => {
            super::sync_master(app, ds);
            super::settle(app, ds);
            ds.fire_after(app, DataSetEvent::AfterOpen);
            fire_after(app, job, count);
        }
        Err(e) => {
            let core = ds.core_mut();
            core.want_active = false;
            core.last_error = Some(e.clone());
            if !fire_error(app, job, &e) {
                app.handle_exception(format!("could not open the dataset: {e}"));
            }
        }
    }
}

/// The result of a statement: `RowsAffected`, the events.  `Ok(rows)` or
/// the error (not when a handler took it).
fn finish_exec(
    app: &mut App,
    mut job: UiJob,
    result: Result<Outcome, String>,
) -> Result<Option<usize>, String> {
    match result {
        Ok(Outcome::Affected(n)) => {
            if let Some(set) = job.on_affected.take() {
                set(app, n);
            }
            // A statement of the connection itself: its `RowsAffected`.
            if job.conn == Some(job.target) {
                let _ = transaction::with_connection(app, job.target, |_, c| {
                    c.connection_mut().rows_affected = n;
                    Ok(())
                });
            }
            fire_after(app, &job, n);
            Ok(Some(n))
        }
        Ok(_) => Err("the worker brought no row count".into()),
        Err(e) => {
            job.on_affected = None;
            if fire_error(app, &job, &e) {
                Ok(None)
            } else {
                Err(e)
            }
        }
    }
}

/// A connection a worker opened: taken over, then as `Connected := True`
/// always ends.
fn finish_connect(
    app: &mut App,
    c: &mut dyn Connection,
    job: &UiJob,
    result: Result<Outcome, String>,
) -> Result<(), String> {
    let r = match result {
        Ok(Outcome::Connection(conn)) => engine::async_adopt(c.engine(), &job.key, conn)
            .and_then(|()| transaction::connected(app, c)),
        Ok(_) => Err("the worker brought no connection".to_string()),
        Err(e) => Err(e),
    };
    match r {
        Ok(()) => {
            after_event(app, c, job, 0);
            Ok(())
        }
        Err(e) => {
            c.connection_mut().set_connected(false);
            if error_event(app, c, job, &e) {
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

/// A dataset opens (`sync_active`): in an asynchronous mode its records
/// are read on a worker.  Whether this took over (`false`: open it as
/// always).
pub(crate) fn open_dataset(app: &mut App, ds: &mut dyn DataSet) -> bool {
    let (id, _) = ds.ids();
    if busy(id) {
        return true;
    }
    // A rowset at a time is quick to open: nothing to wait for.
    #[cfg(feature = "db-fetch")]
    if ds.fetch_options().mode != super::fetch::FetchMode::All {
        return false;
    }
    // No connection of the program runs commands on a worker: nothing to
    // ask about.
    if !app
        .registry
        .iter()
        .any(|(c, _)| mode_of(app, c).is_some_and(|(m, _)| m != CmdExecMode::Blocking))
    {
        return false;
    }
    let Some((engine, params)) = capture_open(|| ds.make_backend(app)) else {
        return false;
    };
    let Some(conn) = connection_by_key(app, super::engine::param(&params, "connection")) else {
        return false;
    };
    let Some((mode, timeout_ms)) = mode_of(app, conn) else {
        return false;
    };
    if mode == CmdExecMode::Blocking {
        return false;
    }
    if let Err(why) = engine::async_check(&engine, &params) {
        note_fallback(conn, why);
        return false;
    }
    let name = name_of(app, id);
    // A query's SQL, or the table it reads.
    let what = match super::engine::param(&params, "sql") {
        "" => super::engine::param(&params, "table").to_string(),
        sql => sql.to_string(),
    };
    let spec = Spec {
        kind: Kind::Open,
        target: id,
        conn,
        name,
        engine,
        params,
        sql: what,
        mode,
        timeout_ms,
        on_affected: None,
    };
    let job = match launch(app, spec) {
        Ok(j) => j,
        Err(e) => {
            note_fallback(conn, e);
            return false;
        }
    };
    if mode == CmdExecMode::Async {
        return true;
    }
    wait(app, job);
    if let Some((job, result)) = finished(job) {
        finish_open(app, ds, &job, result);
    }
    true
}

/// `Connected := True` in an asynchronous mode (`open_connection`, after
/// its `BeforeConnect` and login): the connection opens on a worker.
/// `Ok(true)`: done or under way (`amAsync`); `Ok(false)`: open it as
/// always.
pub(crate) fn connect_hook(app: &mut App, c: &mut dyn Connection) -> Result<bool, String> {
    let mode = c.connection().cmd_exec_mode;
    if mode == CmdExecMode::Blocking {
        return Ok(false);
    }
    let Some(id) = c.connection().base.try_id() else {
        return Ok(false);
    };
    let params = c.engine_params()?;
    let engine = c.engine().to_string();
    if let Err(why) = engine::async_check(&engine, &params) {
        note_fallback(id, why);
        return Ok(false);
    }
    // A connection that opens for the UI thread: an in-memory database is
    // one the UI thread opens itself (it is not asked for here).
    let timeout_ms = c.connection().cmd_exec_timeout;
    let spec = Spec {
        kind: Kind::Connect,
        target: id,
        conn: id,
        name: c.connection().base.name().to_string(),
        engine,
        params,
        sql: String::new(),
        mode,
        timeout_ms,
        on_affected: None,
    };
    let job = match launch(app, spec) {
        Ok(j) => j,
        Err(e) => {
            note_fallback(id, e);
            return Ok(false);
        }
    };
    if mode == CmdExecMode::Async {
        return Ok(true);
    }
    wait(app, job);
    match finished(job) {
        Some((job, result)) => finish_connect(app, c, &job, result).map(|()| true),
        None => Ok(true),
    }
}

/// `ExecSQL` of a query component following its connection's
/// `CmdExecMode` (the components' `exec_sql_async`).  `run` is the
/// component's blocking `exec_sql`.
///
/// `Ok(Some(rows))`: the statement ran (blocking or waited for): `RowsAffected`
/// is `rows`.  `Ok(None)`: under way (`amAsync`; the result is
/// `AfterExecute`), or a handler of `OnExecuteError` took the error.
pub fn exec_query(
    app: &mut App,
    query: ComponentId,
    name: &str,
    mut run: impl FnMut(&App) -> Result<usize, String>,
    on_affected: OnAffected,
) -> Result<Option<usize>, String> {
    if busy(query) {
        return Err("a command of this component is still running (AbortJob stops it)".into());
    }
    let (engine, params, sql) = capture_execute(|| run(&*app))?;
    let conn = connection_by_key(app, super::engine::param(&params, "connection"));
    let Some((mode, timeout_ms)) = conn.and_then(|c| mode_of(app, c)) else {
        return run(&*app).map(Some);
    };
    let conn = conn.unwrap_or(query);
    let mut spec = Spec {
        kind: Kind::Exec,
        target: query,
        conn,
        name: name.to_string(),
        engine,
        params,
        sql,
        mode,
        timeout_ms,
        on_affected: Some(on_affected),
    };
    if mode != CmdExecMode::Blocking
        && let Err(why) = engine::async_check(&spec.engine, &spec.params)
    {
        note_fallback(conn, why);
        spec.mode = CmdExecMode::Blocking;
    }
    if spec.mode == CmdExecMode::Blocking {
        return blocking_exec(app, spec, |app| run(&*app));
    }
    let mode = spec.mode;
    let job = launch(app, spec)?;
    if mode == CmdExecMode::Async {
        return Ok(None);
    }
    wait(app, job);
    match finished(job) {
        Some((job, result)) => finish_exec(app, job, result),
        None => Ok(None),
    }
}

/// A statement as a blocking connection runs it, with the events.
fn blocking_exec(
    app: &mut App,
    spec: Spec,
    run: impl FnOnce(&mut App) -> Result<usize, String>,
) -> Result<Option<usize>, String> {
    let job = UiJob {
        id: 0,
        kind: spec.kind,
        target: spec.target,
        conn: Some(spec.conn),
        name: spec.name,
        sql: spec.sql,
        key: String::new(),
        shared: Shared::new(),
        started: Instant::now(),
        waiter: Waiter::None,
        ready: true,
        abandoned: None,
        on_affected: None,
    };
    match run(app) {
        Ok(n) => {
            fire_after(app, &job, n);
            Ok(Some(n))
        }
        Err(e) => {
            if fire_error(app, &job, &e) {
                Ok(None)
            } else {
                Err(e)
            }
        }
    }
}

/// `ExecuteDirect` on connection `id` following its `CmdExecMode`: `sql`
/// runs (several statements allowed, as the engine takes them).  Results
/// as [`exec_query`]'s; `RowsAffected` is the connection's.
pub fn exec_sql(app: &mut App, id: ComponentId, sql: &str) -> Result<Option<usize>, String> {
    if busy(id) {
        return Err("a command of this connection is still running (AbortJob stops it)".into());
    }
    let (mode, timeout_ms, engine, params, name) = {
        let c = transaction::connection(app, id).ok_or("not a connection")?;
        (
            c.connection().cmd_exec_mode,
            c.connection().cmd_exec_timeout,
            c.engine().to_string(),
            c.engine_params()?,
            c.connection().base.name().to_string(),
        )
    };
    let mut spec = Spec {
        kind: Kind::Exec,
        target: id,
        conn: id,
        name,
        engine,
        params,
        sql: sql.to_string(),
        mode,
        timeout_ms,
        on_affected: None,
    };
    if mode != CmdExecMode::Blocking
        && let Err(why) = engine::async_check(&spec.engine, &spec.params)
    {
        note_fallback(id, why);
        spec.mode = CmdExecMode::Blocking;
    }
    if spec.mode == CmdExecMode::Blocking {
        let sql = spec.sql.clone();
        return blocking_exec(app, spec, |app| transaction::exec_sql(app, id, &sql));
    }
    let mode = spec.mode;
    let job = launch(app, spec)?;
    if mode == CmdExecMode::Async {
        return Ok(None);
    }
    wait(app, job);
    match finished(job) {
        Some((job, result)) => finish_exec(app, job, result),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Polls `cond` every 2 ms until it holds; panics after `timeout`.
    fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) {
        let t = Instant::now();
        while !cond() {
            assert!(
                t.elapsed() < timeout,
                "condition not met within {timeout:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn modes_have_their_names() {
        use crate::types::EnumValue;
        assert_eq!(CmdExecMode::default(), CmdExecMode::Blocking);
        assert_eq!(CmdExecMode::Async.ident(), "amAsync");
        assert_eq!(CmdExecMode::CancelDialog.ident(), "amCancelDialog");
    }

    #[test]
    fn an_abort_calls_the_engine_s_cancel_and_maps_the_error() {
        let shared = Shared::new();
        // No cancel yet: the job is told, the caller must give it up.
        assert!(!shared.abort(Why::Abort));
        assert!(shared.aborted());
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        *lock(&shared.cancel) = Some(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(shared.abort(Why::Timeout(50)));
        assert!(calls.load(Ordering::SeqCst) >= 1);
        // The first reason stays; the engine's own error is replaced.
        assert_eq!(shared.why(), Some(Why::Abort));
        assert!(matches!(shared.mapped(Err("interrupted".into())), Err(e) if e == CANCELLED));
        assert!(
            shared.mapped(Ok(Outcome::Affected(3))).is_ok(),
            "a statement that ran stays a success"
        );
        assert!(
            matches!(shared.mapped(Ok(Outcome::Rows(Vec::new(), Vec::new()))), Err(e) if e == CANCELLED),
            "rows a canceled job read are dropped"
        );
        // Sent again until the job is done (the first can come too early).
        let before = calls.load(Ordering::SeqCst);
        wait_until(Duration::from_secs(5), || {
            calls.load(Ordering::SeqCst) > before
        });
        shared.finish(Err("interrupted".into()));
        assert_eq!(errors::classify(CANCELLED), DbErrorKind::Cancelled);
        assert_eq!(errors::classify(&timeout_message(50)), DbErrorKind::Timeout);
    }

    #[test]
    fn a_watchdog_stops_a_job_that_runs_too_long_and_leaves_a_finished_one() {
        let (app_tx, _rx) = {
            let app = App::headless();
            (app.sender(), ())
        };
        // Runs too long: aborted by the timeout.
        let shared = Shared::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        *lock(&shared.cancel) = Some(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        watchdog(shared.clone(), 30, 1, app_tx.clone());
        wait_until(Duration::from_secs(5), || calls.load(Ordering::SeqCst) >= 1);
        assert_eq!(shared.why(), Some(Why::Timeout(30)));
        shared.finish(Err("interrupted".into()));
        // Done in time: left alone.
        let shared = Shared::new();
        watchdog(shared.clone(), 60, 2, app_tx);
        shared.finish(Ok(Outcome::Affected(1)));
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(shared.why(), None);
        assert!(!shared.aborted());
    }
}
