//! FireDAC's `CmdExecMode` (feature `db-async`): a connection runs its
//! datasets' open, its statements and its own opening on a worker thread
//! (`amAsync`, `amNonBlocking`, `amCancelDialog`), with `AfterExecute`,
//! `OnExecuteError`, `AbortJob` and `CmdExecTimeout`, against SQLite
//! files.  Long commands are recursive queries that run for
//! seconds; a test that proves a command did not block does not depend on
//! how fast the machine is (the job is still registered right after it
//! started).
#![cfg(all(feature = "db-sqlite", feature = "db-async"))]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ccl::db::async_exec::{self, CmdExecMode, ExecuteArgs, ExecuteErrorArgs};
use ccl::db::sqlite::{SQLiteConnection, SQLiteQuery};
use ccl::db::{self, DbErrorKind, transaction};
use ccl::prelude::*;

fn temp_db(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ccl_dbasync_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.db"))
        .to_string_lossy()
        .into_owned()
}

/// A SQLite query that takes a while: it counts `n` generated rows.
fn slow_select(n: u64) -> String {
    format!(
        "with recursive c(x) as (select 1 union all select x + 1 from c where x < {n}) select count(*) as n from c"
    )
}

fn sqlite(app: &mut App, file: &str, mode: CmdExecMode) -> ComponentId {
    let c = app.create::<SQLiteConnection>(None);
    app[c].set_database_name(file);
    app[c].conn_mut().cmd_exec_mode = mode;
    c.id()
}

fn query(app: &mut App, conn: ComponentId, sql: &str) -> Handle<SQLiteQuery> {
    let q = app.create::<SQLiteQuery>(None);
    app[q].connection = Some(conn);
    app[q].sql = vec![sql.into()];
    q
}

/// What a connection's events saw.
#[derive(Default)]
struct Seen {
    after: Rc<RefCell<Vec<ExecuteArgs>>>,
    errors: Rc<RefCell<Vec<ExecuteErrorArgs>>>,
}

fn watch(app: &mut App, conn: ComponentId) -> Seen {
    let seen = Seen::default();
    let (a, e) = (seen.after.clone(), seen.errors.clone());
    let c = app.get_mut::<SQLiteConnection>(conn).unwrap().conn_mut();
    c.after_execute
        .set(move |_, _, args: &mut ExecuteArgs| a.borrow_mut().push(args.clone()));
    c.on_execute_error
        .set(move |_, _, args: &mut ExecuteErrorArgs| e.borrow_mut().push(args.clone()));
    seen
}

fn pump_until(app: &mut App, what: &str, secs: u64, mut done: impl FnMut(&App) -> bool) {
    let t = Instant::now();
    while !done(app) {
        assert!(
            t.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn active(app: &App, id: ComponentId) -> bool {
    db::data_set(app, id).is_some_and(|d| d.active())
}

/// The first value of the first record of dataset `id`.
fn first(app: &App, id: ComponentId) -> String {
    db::data_set(app, id)
        .unwrap()
        .records()
        .next()
        .map(|r| r.values[0].display())
        .unwrap_or_default()
}

/// The first value of the first row of `sql` on a connection of its own
/// (blocking).
fn value(app: &mut App, file: &str, sql: &str) -> String {
    let conn = sqlite(app, file, CmdExecMode::Blocking);
    let q = query(app, conn, sql);
    app.open_data_set(q).unwrap();
    let v = first(app, q.id());
    app.destroy(q.id());
    app.destroy(conn);
    v
}

#[test]
fn an_async_connection_opens_a_dataset_on_a_worker_and_calls_back() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("open");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(app, setup, "create table t (id integer)").unwrap();
    let conn = sqlite(app, &file, CmdExecMode::Async);
    let seen = watch(app, conn);
    let q = query(app, conn, &slow_select(6_000_000));
    let opened = Rc::new(Cell::new(0));
    let o = opened.clone();
    app[q].after_open.set(move |_, _, _| o.set(o.get() + 1));
    app[q].set_active(true);
    // The idle cycle starts the job and returns: the dataset is not open
    // and the command is under way, however fast the worker is.
    app.pump(1);
    assert!(async_exec::executing(q.id()), "the job is registered");
    assert!(!active(app, q.id()), "the records are not in yet");
    pump_until(app, "the dataset to open", 120, |app| active(app, q.id()));
    assert_eq!(first(app, q.id()), "6000000");
    assert_eq!(opened.get(), 1, "AfterOpen fired once");
    assert!(!async_exec::executing(q.id()));
    let after = seen.after.borrow();
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!((after[0].kind.as_str(), after[0].rows), ("open", 1));
    assert!(after[0].sql.contains("recursive"), "{}", after[0].sql);
    assert!(seen.errors.borrow().is_empty());
}

#[test]
fn an_async_statement_returns_at_once_and_reports_through_after_execute() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("exec");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(
        app,
        setup,
        "create table t (id integer primary key, n integer)",
    )
    .unwrap();
    let conn = sqlite(app, &file, CmdExecMode::Async);
    let seen = watch(app, conn);
    let q = query(
        app,
        conn,
        "insert into t(n) with recursive c(x) as (select 1 union all select x + 1 from c where x < 300000) select x from c",
    );
    app.with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap()
        .unwrap();
    assert!(async_exec::executing(q.id()));
    // One command at a time per component.
    let again = app
        .with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap();
    assert!(again.unwrap_err().contains("still running"));
    pump_until(app, "AfterExecute", 120, |_| {
        !seen.after.borrow().is_empty()
    });
    {
        let after = seen.after.borrow();
        assert_eq!(
            (after[0].kind.as_str(), after[0].rows),
            ("execute", 300_000)
        );
    }
    assert_eq!(app[q].rows_affected(), 300_000);
    assert!(!async_exec::executing(q.id()));
    // A blocking connection (a connection of its own) sees what was committed.
    assert_eq!(value(app, &file, "select count(*) from t"), "300000");
    // A failing statement: OnExecuteError, with the kind of the error.
    app[q].sql = vec!["insert into nope values (1)".into()];
    app.with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap()
        .unwrap();
    pump_until(app, "OnExecuteError", 60, |_| {
        !seen.errors.borrow().is_empty()
    });
    let errors = seen.errors.borrow();
    assert_eq!(
        (errors[0].kind.as_str(), errors[0].error_kind),
        ("execute", DbErrorKind::ObjNotExists)
    );
    assert!(
        errors[0].message.contains("no such table"),
        "{}",
        errors[0].message
    );
}

#[test]
fn abort_job_cancels_a_long_command() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("abort");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(app, setup, "create table t (id integer)").unwrap();
    let conn = sqlite(app, &file, CmdExecMode::Async);
    let seen = watch(app, conn);
    // Minutes of work, were it not canceled.
    let q = query(app, conn, &slow_select(4_000_000_000));
    app[q].set_active(true);
    app.pump(1);
    assert!(async_exec::executing(q.id()));
    std::thread::sleep(Duration::from_millis(100));
    let t = Instant::now();
    assert!(async_exec::abort_job(app, q.id()));
    pump_until(app, "the canceled command", 30, |_| {
        !seen.errors.borrow().is_empty()
    });
    assert!(t.elapsed() < Duration::from_secs(20), "the command stopped");
    {
        let errors = seen.errors.borrow();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            (
                errors[0].kind.as_str(),
                errors[0].error_kind,
                errors[0].message.as_str()
            ),
            ("open", DbErrorKind::Cancelled, async_exec::CANCELLED)
        );
    }
    assert!(!active(app, q.id()) && !async_exec::executing(q.id()));
    assert_eq!(
        app[q].data().last_error.as_deref(),
        Some(async_exec::CANCELLED)
    );
    // Nothing to abort now.
    assert!(!async_exec::abort_job(app, q.id()));
    // The worker is free again: the same connection opens another dataset.
    let q2 = query(app, conn, &slow_select(1000));
    app[q2].set_active(true);
    pump_until(app, "the next dataset", 60, |app| active(app, q2.id()));
    assert_eq!(first(app, q2.id()), "1000");
}

#[test]
fn cmd_exec_timeout_cancels_a_command_that_runs_too_long() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("timeout");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(app, setup, "create table t (id integer)").unwrap();
    let conn = sqlite(app, &file, CmdExecMode::Async);
    app[Handle::<SQLiteConnection>::from_id(conn)]
        .conn_mut()
        .cmd_exec_timeout = 300;
    let seen = watch(app, conn);
    let q = query(app, conn, &slow_select(4_000_000_000));
    app[q].set_active(true);
    pump_until(app, "the timeout", 60, |_| !seen.errors.borrow().is_empty());
    let errors = seen.errors.borrow();
    assert_eq!(
        errors[0].error_kind,
        DbErrorKind::Timeout,
        "{}",
        errors[0].message
    );
    assert!(
        errors[0].message.contains("timed out"),
        "{}",
        errors[0].message
    );
    assert!(!active(app, q.id()));
}

#[test]
fn a_non_blocking_call_waits_but_the_messages_go_on() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("pump");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(app, setup, "create table t (id integer)").unwrap();
    let conn = sqlite(app, &file, CmdExecMode::NonBlocking);
    let seen = watch(app, conn);
    let q = query(app, conn, &slow_select(30_000_000));
    // Another thread queues work for the UI thread while it waits.
    let flag = Arc::new(AtomicBool::new(false));
    let (sender, f) = (app.sender(), flag.clone());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        sender.queue(move |_| f.store(true, Ordering::SeqCst));
    });
    app.open_data_set(q).unwrap();
    assert!(
        flag.load(Ordering::SeqCst),
        "messages were processed while the call waited"
    );
    assert!(active(app, q.id()));
    assert_eq!(first(app, q.id()), "30000000");
    assert_eq!(seen.after.borrow().len(), 1);
    // `ExecSQL`: the call returns with the result; a failure is its error,
    // unless OnExecuteError takes it.
    app[q].sql = vec!["insert into nope values (1)".into()];
    let failed = app
        .with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap();
    assert!(failed.unwrap_err().contains("no such table"));
    app.get_mut::<SQLiteConnection>(conn)
        .unwrap()
        .conn_mut()
        .on_execute_error
        .set(|_, _, a: &mut ExecuteErrorArgs| a.handled = true);
    let handled = app
        .with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap();
    assert!(handled.is_ok(), "a handler took the error");
    app[q].sql = vec!["insert into t values (7)".into()];
    app.with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.exec_sql_async(app))
        .unwrap()
        .unwrap();
    assert_eq!(app[q].rows_affected(), 1);
    assert_eq!(value(app, &file, "select id from t"), "7");
}

#[test]
fn the_cancel_dialog_closes_when_the_command_ends_and_cancel_stops_it() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("dialog");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(app, setup, "create table t (id integer)").unwrap();
    let conn = sqlite(app, &file, CmdExecMode::CancelDialog);
    // A command that ends: the window closes by itself.
    let q = query(app, conn, &slow_select(2_000_000));
    app.open_data_set(q).unwrap();
    assert_eq!(first(app, q.id()), "2000000");
    // Cancel: the call returns with the canceled error.
    let long = query(app, conn, &slow_select(4_000_000_000));
    let (sender, id) = (app.sender(), long.id());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        sender.queue(move |app| {
            async_exec::abort_job(app, id);
        });
    });
    let err = app.open_data_set(long).unwrap_err();
    assert_eq!(err, async_exec::CANCELLED);
    assert!(!active(app, long.id()));
}

#[test]
fn connected_opens_on_a_worker_and_the_ui_thread_takes_the_connection_over() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("connect");
    let setup = sqlite(app, &file, CmdExecMode::Blocking);
    transaction::exec_sql(
        app,
        setup,
        "create table t (id integer); insert into t values (5)",
    )
    .unwrap();
    let conn = sqlite(app, &file, CmdExecMode::Async);
    let seen = watch(app, conn);
    let connected = Rc::new(Cell::new(0));
    let c = connected.clone();
    app[Handle::<SQLiteConnection>::from_id(conn)]
        .conn_mut()
        .after_connect
        .set(move |_, _, _| c.set(c.get() + 1));
    app[Handle::<SQLiteConnection>::from_id(conn)]
        .conn_mut()
        .set_connected(true);
    app.pump(1);
    let is_connected = |app: &App| {
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .connected()
    };
    assert!(
        !is_connected(app) && async_exec::executing(conn),
        "the worker is connecting"
    );
    pump_until(app, "the connection", 60, is_connected);
    assert_eq!(connected.get(), 1, "AfterConnect fired once");
    assert_eq!(seen.after.borrow()[0].kind, "connect");
    // The connection the worker opened is the UI thread's now.
    app[Handle::<SQLiteConnection>::from_id(conn)]
        .conn_mut()
        .cmd_exec_mode = CmdExecMode::Blocking;
    let q = query(app, conn, "select id from t");
    app.open_data_set(q).unwrap();
    assert_eq!(first(app, q.id()), "5");
    // `Connected := False` while it connects gives the attempt up.
    let other = sqlite(app, &file, CmdExecMode::Async);
    app[Handle::<SQLiteConnection>::from_id(other)]
        .conn_mut()
        .set_connected(true);
    app.pump(1);
    assert!(async_exec::executing(other));
    assert!(async_exec::abort_job(app, other));
    assert!(!async_exec::executing(other));
    pump_until(app, "the abandoned connection to settle", 10, |app| {
        !transaction::connection(app, other)
            .unwrap()
            .connection()
            .connected()
    });
}

#[test]
fn what_cannot_run_on_a_worker_blocks_and_says_why() {
    let mut app = App::headless();
    let app = &mut app;
    // An in-memory database lives in the UI thread's connection.
    let conn = sqlite(app, "", CmdExecMode::Async);
    transaction::exec_sql(
        app,
        conn,
        "create table m (id integer); insert into m values (1), (2)",
    )
    .unwrap();
    let q = query(app, conn, "select count(*) from m");
    app.open_data_set(q).unwrap();
    assert!(active(app, q.id()), "opened at once, on the UI thread");
    assert_eq!(first(app, q.id()), "2");
    assert!(
        async_exec::fallback_reason(conn)
            .unwrap()
            .contains("in-memory")
    );
    // `amBlocking` is as without the feature: no worker, the events still tell.
    let file = temp_db("blocking");
    let c2 = sqlite(app, &file, CmdExecMode::Blocking);
    let seen = watch(app, c2);
    let st = query(app, c2, "create table b (id integer)");
    app.with_taken_as::<SQLiteQuery, _>(st.id(), |app, q| q.exec_sql_async(app))
        .unwrap()
        .unwrap();
    assert!(!async_exec::executing(st.id()));
    assert_eq!(seen.after.borrow().len(), 1);
    assert_eq!(value(app, &file, "select count(*) from b"), "0");
}

#[test]
fn cmd_exec_mode_streams_and_the_inspector_knows_it() {
    let mut app = App::headless();
    let app = &mut app;
    let rfm = "object Db: SQLiteConnection\n  CmdExecMode = amNonBlocking\n  CmdExecTimeout = 1500\nend\n";
    let id = ccl::rfm::load(app, rfm).unwrap().root.unwrap();
    let c = app.get::<SQLiteConnection>(id).unwrap().conn();
    assert_eq!(
        (c.cmd_exec_mode, c.cmd_exec_timeout),
        (CmdExecMode::NonBlocking, 1500)
    );
    // Published: read by name, and the events are among its properties.
    let comp = app.get_dyn(id).unwrap();
    assert!(comp.get_prop("CmdExecMode").is_some());
    let mut props = Vec::new();
    comp.props(&mut props);
    for name in ["CmdExecMode", "AfterExecute", "OnExecuteError"] {
        assert!(props.iter().any(|p| p.name == name), "{name} is published");
    }
    assert_eq!(CmdExecMode::default(), CmdExecMode::Blocking);
}

// XCUT-11
#[test]
fn a_dataset_that_cannot_open_reports_through_on_exception() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("xcut11");
    let conn = sqlite(app, &file, CmdExecMode::Blocking);
    let reported: Rc<RefCell<Vec<String>>> = Rc::default();
    let r = reported.clone();
    app.on_exception
        .add(move |_, e| r.borrow_mut().push(e.message.clone()));
    let q = query(app, conn, "select * from no_such_table");
    app[q].set_active(true);
    app.pump(3);
    let reported = reported.borrow();
    assert!(
        reported
            .iter()
            .any(|m| m.contains("could not open the dataset")),
        "{reported:?}"
    );
}
