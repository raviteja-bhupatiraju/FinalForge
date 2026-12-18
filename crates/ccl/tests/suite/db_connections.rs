//! FireDAC's connection features, wave 2 (`fd-conn`): nested
//! transactions (savepoints), isolation levels, `AutoCommit`, a dataset's
//! `UpdateTransaction`, typed errors, SQLite's `Params` (PRAGMAs) and
//! `CmdExecTimeout`, tracing (`db-trace`), the login prompt
//! (`db-login`), and connection recovery (`db-reconnect`, against
//! PostgreSQL with `CCL_TEST_PG` and MySQL with `CCL_TEST_MYSQL`).
#![cfg(feature = "db-sqlite")]

use ccl::db::transaction::{self, TxIsolation};
use ccl::db::{self, DataOp, DbErrorKind};
use ccl::prelude::*;

fn temp_db(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ccl_dbconn_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.db"))
        .to_string_lossy()
        .into_owned()
}

/// The first value of the first row of `sql` on connection `conn`.
fn value(app: &mut App, conn: ComponentId, sql: &str) -> String {
    let q = app.create::<ccl::db::sqlite::SQLiteQuery>(None);
    app[q].connection = Some(conn);
    app[q].sql = vec![sql.into()];
    app.open_data_set(q).unwrap();
    let v = db::data_set(app, q.id())
        .unwrap()
        .records()
        .next()
        .map(|r| r.values[0].display())
        .unwrap_or_default();
    app.destroy(q.id());
    v
}

fn sqlite(app: &mut App, file: &str) -> ComponentId {
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file);
    c.id()
}

#[test]
fn transactions_nest_with_savepoints_and_take_an_isolation_level() {
    let mut app = App::headless();
    let app = &mut app;
    let conn = sqlite(app, &temp_db("nest"));
    transaction::exec_sql(app, conn, "create table t (id integer primary key)").unwrap();
    transaction::start_transaction(app, conn).unwrap();
    transaction::exec_sql(app, conn, "insert into t values (1)").unwrap();
    // A nested transaction: a savepoint; rolled back, its row goes.
    transaction::start_transaction(app, conn).unwrap();
    assert_eq!(transaction::transaction_depth(app, conn), 2);
    transaction::exec_sql(app, conn, "insert into t values (2)").unwrap();
    transaction::rollback(app, conn, false).unwrap();
    assert_eq!(transaction::transaction_depth(app, conn), 1);
    // Another, committed: its row stays.
    transaction::start_transaction(app, conn).unwrap();
    transaction::exec_sql(app, conn, "insert into t values (3)").unwrap();
    transaction::commit(app, conn, false).unwrap();
    transaction::commit(app, conn, false).unwrap();
    assert_eq!(transaction::transaction_depth(app, conn), 0);
    assert_eq!(
        value(
            app,
            conn,
            "select group_concat(id) from (select id from t order by id)"
        ),
        "1,3"
    );
    // Nesting off: as before, an error.
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(conn)
        .unwrap()
        .conn_mut()
        .nested_transactions = false;
    transaction::start_transaction(app, conn).unwrap();
    assert!(
        transaction::start_transaction(app, conn)
            .unwrap_err()
            .contains("already active")
    );
    transaction::rollback(app, conn, false).unwrap();
    // The isolation level each engine is asked for.
    assert_eq!(
        transaction::begin_statements("postgres", TxIsolation::Serializable),
        ["BEGIN TRANSACTION ISOLATION LEVEL SERIALIZABLE"]
    );
    assert_eq!(
        transaction::begin_statements("postgres", TxIsolation::Snapshot),
        ["BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ"]
    );
    assert_eq!(
        transaction::begin_statements("mysql", TxIsolation::ReadCommitted),
        [
            "SET TRANSACTION ISOLATION LEVEL READ COMMITTED",
            "BEGIN TRANSACTION"
        ]
    );
    assert_eq!(
        transaction::begin_statements("odbc", TxIsolation::Snapshot),
        [
            "SET TRANSACTION ISOLATION LEVEL SNAPSHOT",
            "BEGIN TRANSACTION"
        ]
    );
    assert_eq!(
        transaction::begin_statements("sqlite", TxIsolation::DirtyRead),
        ["PRAGMA read_uncommitted = 1", "BEGIN TRANSACTION"]
    );
    // SQLite runs the level's statements.
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(conn)
        .unwrap()
        .conn_mut()
        .isolation = TxIsolation::DirtyRead;
    transaction::start_transaction(app, conn).unwrap();
    transaction::commit(app, conn, false).unwrap();
    // Streamed.
    let rfm = "object Db: SQLiteConnection\n  TxIsolation = xiSerializable\n  AutoCommit = False\n  NestedTransactions = False\n  CmdExecTimeout = 2500\nend\n";
    let id = ccl::rfm::load(app, rfm).unwrap().root.unwrap();
    let c = app
        .get::<ccl::db::sqlite::SQLiteConnection>(id)
        .unwrap()
        .conn();
    assert_eq!(
        (
            c.isolation,
            c.auto_commit,
            c.nested_transactions,
            c.cmd_exec_timeout
        ),
        (TxIsolation::Serializable, false, false, 2500)
    );
}

#[test]
fn without_auto_commit_the_connection_is_always_in_a_transaction() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("autocommit");
    let conn = sqlite(app, &file);
    transaction::exec_sql(app, conn, "create table t (id integer)").unwrap();
    transaction::disconnect(app, conn).unwrap();
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(conn)
        .unwrap()
        .conn_mut()
        .auto_commit = false;
    transaction::connect(app, conn).unwrap();
    assert!(
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .in_transaction()
    );
    transaction::exec_sql(app, conn, "insert into t values (1)").unwrap();
    // A rollback ends it, and the next one starts.
    transaction::rollback(app, conn, false).unwrap();
    assert!(
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .in_transaction()
    );
    transaction::exec_sql(app, conn, "insert into t values (2)").unwrap();
    transaction::commit(app, conn, false).unwrap();
    assert!(
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .in_transaction()
    );
    // Another connection sees only what was committed.
    let other = sqlite(app, &file);
    assert_eq!(value(app, other, "select group_concat(id) from t"), "2");
}

#[test]
fn a_tables_writes_go_in_its_update_transaction() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("updtx");
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  object Db: SQLiteConnection\n  end\n  object Tx: SQLTransaction\n    DataBase = Db\n  end\n  object T: SQLiteTable\n    Connection = Db\n    TableName = 'items'\n    UpdateTransaction = Tx\n  end\nend\n";
    ccl::rfm::load_into(app, f, rfm).unwrap();
    let conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f.id(), "Db")
        .unwrap();
    app[conn].set_database_name(&file);
    app[conn]
        .execute("create table items (id integer primary key, name text unique)")
        .unwrap();
    let t = app.find_component(f.id(), "T").unwrap();
    app.open_data_set(t).unwrap();
    // The post starts the transaction, writes and commits it.
    db::apply(app, t, DataOp::Insert).unwrap();
    db::set_text(app, t, "id", "1").unwrap();
    db::set_text(app, t, "name", "pen").unwrap();
    db::apply(app, t, DataOp::Post).unwrap();
    assert!(
        !transaction::connection(app, conn.id())
            .unwrap()
            .connection()
            .in_transaction(),
        "committed"
    );
    let other = sqlite(app, &file);
    assert_eq!(value(app, other, "select name from items"), "pen");
    // Begun by the program: the post writes inside it and leaves it open.
    let tx = app.find::<ccl::db::SQLTransaction>(f.id(), "Tx").unwrap();
    app.with_taken_as::<ccl::db::SQLTransaction, _>(tx, |app, t| t.start_transaction(app))
        .unwrap()
        .unwrap();
    db::apply(app, t, DataOp::Insert).unwrap();
    db::set_text(app, t, "id", "2").unwrap();
    db::set_text(app, t, "name", "ink").unwrap();
    db::apply(app, t, DataOp::Post).unwrap();
    assert!(
        transaction::connection(app, conn.id())
            .unwrap()
            .connection()
            .in_transaction()
    );
    app.with_taken_as::<ccl::db::SQLTransaction, _>(tx, |app, t| t.rollback(app))
        .unwrap()
        .unwrap();
    assert_eq!(value(app, other, "select count(*) from items"), "1");
    // A failed post (a duplicate) is rolled back, and its kind is known.
    let kinds = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let k = kinds.clone();
    app.get_mut::<ccl::db::sqlite::SQLiteTable>(t)
        .unwrap()
        .on_post_error
        .set(move |_, _, a: &mut ccl::db::DataSetErrorArgs| k.borrow_mut().push(a.kind));
    db::apply(app, t, DataOp::Insert).unwrap();
    db::set_text(app, t, "id", "3").unwrap();
    db::set_text(app, t, "name", "pen").unwrap();
    assert!(db::apply(app, t, DataOp::Post).is_err());
    assert_eq!(*kinds.borrow(), [DbErrorKind::UKViolated]);
    assert_eq!(db::last_error_kind(), DbErrorKind::UKViolated);
    assert!(
        !transaction::connection(app, conn.id())
            .unwrap()
            .connection()
            .in_transaction(),
        "rolled back"
    );
}

#[test]
fn errors_carry_their_kind() {
    let mut app = App::headless();
    let app = &mut app;
    let conn = sqlite(app, ":memory:");
    transaction::exec_sql(
        app,
        conn,
        "create table p (id integer primary key); create table c (p integer references p(id))",
    )
    .unwrap();
    transaction::exec_sql(app, conn, "pragma foreign_keys = on").unwrap();
    transaction::exec_sql(app, conn, "insert into p values (1)").unwrap();
    let kind = |app: &mut App, sql: &str| {
        assert!(transaction::exec_sql(app, conn, sql).is_err(), "{sql}");
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .last_error_kind()
    };
    assert_eq!(
        kind(app, "insert into p values (1)"),
        DbErrorKind::UKViolated
    );
    assert_eq!(
        kind(app, "insert into c values (9)"),
        DbErrorKind::FKViolated
    );
    assert_eq!(
        kind(app, "select * from nowhere"),
        DbErrorKind::ObjNotExists
    );
    assert_eq!(kind(app, "selec 1"), DbErrorKind::Syntax);
    assert_eq!(db::last_error_kind(), DbErrorKind::Syntax);
}

#[test]
fn sqlite_params_are_pragmas_and_the_timeout_waits_for_locks() {
    let mut app = App::headless();
    let app = &mut app;
    let rfm = "object Db: SQLiteConnection\n  Params.Strings = (\n    'foreign_keys=ON'\n    'cache_size=-4000'\n  )\n  CmdExecTimeout = 1500\nend\n";
    let conn = ccl::rfm::load(app, rfm).unwrap().root.unwrap();
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(conn)
        .unwrap()
        .set_database_name(temp_db("pragmas"));
    assert_eq!(value(app, conn, "pragma foreign_keys"), "1");
    assert_eq!(value(app, conn, "pragma cache_size"), "-4000");
    assert_eq!(value(app, conn, "pragma busy_timeout"), "1500");
    // Not a PRAGMA: an error naming it.
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(conn)
        .unwrap()
        .set_params(vec!["journal_mode=WAL; drop table x".into()]);
    let e = transaction::exec_sql(app, conn, "select 1").unwrap_err();
    assert!(e.contains("not a PRAGMA"), "{e}");
}

#[cfg(feature = "db-trace")]
#[test]
fn tracing_sees_opens_statements_and_writes() {
    use ccl::db::trace::{self, TraceKind};
    let mut app = App::headless();
    let app = &mut app;
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let s = seen.clone();
    let hook = trace::add_trace_hook(move |e| {
        s.borrow_mut()
            .push((e.kind, e.sql.clone(), e.rows, e.error.clone()))
    });
    let conn = sqlite(app, &temp_db("trace"));
    transaction::exec_sql(
        app,
        conn,
        "create table t (id integer primary key, name text)",
    )
    .unwrap();
    let t = app.create::<ccl::db::sqlite::SQLiteTable>(None);
    app[t].connection = Some(conn);
    app[t].table_name = "t".into();
    app.open_data_set(t).unwrap();
    db::apply(app, t.id(), DataOp::Insert).unwrap();
    db::set_text(app, t.id(), "id", "1").unwrap();
    db::apply(app, t.id(), DataOp::Post).unwrap();
    let _ = transaction::exec_sql(app, conn, "select * from nowhere");
    trace::remove_trace_hook(hook);
    let seen = seen.borrow();
    let kinds: Vec<TraceKind> = seen.iter().map(|e| e.0).collect();
    for k in [
        TraceKind::Execute,
        TraceKind::Open,
        TraceKind::Load,
        TraceKind::Insert,
    ] {
        assert!(kinds.contains(&k), "{k:?} in {kinds:?}");
    }
    assert!(
        seen.iter()
            .any(|e| e.1 == "create table t (id integer primary key, name text)")
    );
    assert!(
        seen.iter()
            .any(|e| e.0 == TraceKind::Open && e.1 == "table t")
    );
    assert!(
        seen.iter()
            .any(|e| e.3.as_deref().is_some_and(|m| m.contains("no such table")))
    );
    // A TraceFile writes them to a file.
    let dir = std::env::temp_dir().join(format!("ccl-trace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("trace.log");
    let rfm = format!(
        "object Trace: TraceFile\n  FileName = '{}'\n  Active = True\nend\n",
        file.to_string_lossy().replace('\'', "''")
    );
    let tf = ccl::rfm::load(app, &rfm).unwrap().root.unwrap();
    transaction::exec_sql(app, conn, "update t set name = 'x'").unwrap();
    app.destroy(tf);
    transaction::exec_sql(app, conn, "update t set name = 'not traced'").unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("[execute] sqlite") && text.contains("update t set name = 'x'"),
        "{text}"
    );
    assert!(!text.contains("not traced"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "db-login")]
#[test]
fn the_login_prompt_answers_before_connecting() {
    use ccl::db::login;
    let mut app = App::headless();
    let app = &mut app;
    // A server that is not there: the answer is taken, then connecting fails.
    let m = app.create::<ccl::db::mysql::MySQLConnection>(None);
    app[m].set_host_name("127.0.0.1");
    app[m].set_port(1);
    app[m].connect_timeout = 2;
    app[m].set_user_name("guest");
    app[m].conn_mut().login_prompt = true;
    let asked = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let a = asked.clone();
    login::set_login_answer(Some(Box::new(move |name, user| {
        *a.borrow_mut() = format!("{name}/{user}");
        Some(("alice".into(), "pw".into()))
    })));
    let e = transaction::connect(app, m.id()).unwrap_err();
    assert!(e.contains("127.0.0.1:1"), "{e}");
    assert_eq!(app[m].user_name, "alice");
    assert_eq!(app[m].password.expose(), "pw");
    assert!(asked.borrow().ends_with("/guest"), "{}", asked.borrow());
    // OnLogin answers instead of the prompt.
    app[m]
        .conn_mut()
        .on_login
        .set(|_, _, a: &mut login::LoginArgs| {
            (a.user_name, a.password, a.handled) = ("bob".into(), "secret".into(), true);
        });
    asked.borrow_mut().clear();
    let _ = transaction::connect(app, m.id());
    assert_eq!(app[m].user_name, "bob");
    assert!(asked.borrow().is_empty(), "the prompt was not shown");
    // Canceled: no connection is tried.
    app[m].conn_mut().on_login = ccl::event::Event::new();
    login::set_login_answer(Some(Box::new(|_, _| None)));
    assert_eq!(
        transaction::connect(app, m.id()).unwrap_err(),
        login::LOGIN_CANCELLED
    );
    login::set_login_answer(None);
    // File databases ask for nothing.
    let s = sqlite(app, ":memory:");
    app.get_mut::<ccl::db::sqlite::SQLiteConnection>(s)
        .unwrap()
        .conn_mut()
        .login_prompt = true;
    transaction::connect(app, s).unwrap();
}

/// A server connection from `CCL_TEST_PG` / `CCL_TEST_MYSQL`
/// (`host=... port=... dbname=... user=... password=...`).
#[cfg(feature = "db-reconnect")]
fn server(app: &mut App, class: &str, env: &str) -> ComponentId {
    let s: Vec<(String, String)> = env
        .split_whitespace()
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let get = |keys: &[&str]| {
        s.iter()
            .find(|(k, _)| keys.contains(&k.as_str()))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let mut c = app.classes.construct(class).unwrap();
    c.set_prop("HostName", Value::Str(get(&["host"]))).unwrap();
    c.set_prop("Port", Value::Int(get(&["port"]).parse().unwrap_or(0)))
        .unwrap();
    c.set_prop("DatabaseName", Value::Str(get(&["dbname", "database"])))
        .unwrap();
    c.set_prop("UserName", Value::Str(get(&["user"]))).unwrap();
    c.set_prop("Password", Value::Str(get(&["password"])))
        .unwrap();
    c.set_prop("SslMode", Value::Ident("smDisable".into()))
        .unwrap();
    c.set_prop("AutoReconnect", Value::Bool(true)).unwrap();
    app.insert_boxed(c, None)
}

#[cfg(feature = "db-reconnect")]
fn conn(app: &mut App, id: ComponentId) -> &mut ccl::db::transaction::ConnectionCore {
    let c = app.get_dyn_mut(id).unwrap();
    if c.downcast_ref::<ccl::db::postgres::PostgreSQLConnection>()
        .is_some()
    {
        return c
            .downcast_mut::<ccl::db::postgres::PostgreSQLConnection>()
            .unwrap()
            .conn_mut();
    }
    c.downcast_mut::<ccl::db::mysql::MySQLConnection>()
        .unwrap()
        .conn_mut()
}

/// A lost connection (killed by a second one) is opened again: a
/// statement outside a transaction runs; one inside it fails, and the
/// connection is honest about the transaction being gone.
#[cfg(feature = "db-reconnect")]
fn recovers(app: &mut App, class: &str, env: &str, my_id: &str, kill: &dyn Fn(&str) -> String) {
    let a = server(app, class, env);
    let b = server(app, class, env);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (e1, e2) = (events.clone(), events.clone());
    conn(app, a)
        .on_lost
        .set(move |_, _, _| e1.borrow_mut().push("lost"));
    conn(app, a)
        .on_restored
        .set(move |_, _, _| e2.borrow_mut().push("restored"));
    transaction::connect(app, a).unwrap();
    let q = |app: &mut App, sql: &str| -> String {
        let mut c = app
            .classes
            .construct(&class.replace("Connection", "Query"))
            .unwrap();
        c.set_prop("Connection", Value::Ref(Some(a))).unwrap();
        c.set_prop("SQL", Value::List(vec![sql.into()])).unwrap();
        let id = app.insert_boxed(c, None);
        app.open_data_set(id).unwrap();
        let v = db::data_set(app, id)
            .unwrap()
            .records()
            .next()
            .map(|r| r.values[0].display())
            .unwrap_or_default();
        app.destroy(id);
        v
    };
    let pid = q(app, my_id);
    transaction::exec_sql(app, b, &kill(&pid)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    transaction::exec_sql(app, a, "select 1").unwrap();
    assert_eq!(*events.borrow(), ["lost", "restored"]);
    // In a transaction: the statement fails, the transaction is gone.
    events.borrow_mut().clear();
    transaction::start_transaction(app, a).unwrap();
    let pid = q(app, my_id);
    transaction::exec_sql(app, b, &kill(&pid)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let e = transaction::exec_sql(app, a, "select 1").unwrap_err();
    assert_eq!(e, ccl::db::reconnect::LOST_TRANSACTION);
    assert!(
        !transaction::connection(app, a)
            .unwrap()
            .connection()
            .in_transaction()
    );
    assert_eq!(*events.borrow(), ["lost", "restored"]);
    transaction::exec_sql(app, a, "select 1").unwrap();
}

#[cfg(feature = "db-reconnect")]
#[test]
#[ignore = "needs CCL_TEST_PG"]
fn postgresql_connections_recover() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    let mut app = App::headless();
    recovers(
        &mut app,
        "PostgreSQLConnection",
        &env,
        "select pg_backend_pid()",
        &|pid| format!("select pg_terminate_backend({pid})"),
    );
}

#[cfg(feature = "db-reconnect")]
#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn mysql_connections_recover() {
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    let mut app = App::headless();
    recovers(
        &mut app,
        "MySQLConnection",
        &env,
        "select connection_id()",
        &|pid| format!("kill {pid}"),
    );
}
