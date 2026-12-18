//! FireDAC's connection pooling (`db-pool`): connection components that
//! reach one database share a pool whose connections are reused, bounded,
//! reset when they go back and closed when they expire.  SQLite files
//! headless; PostgreSQL with `CCL_TEST_PG` and MySQL with `CCL_TEST_MYSQL`
//! (`host=... port=... dbname=... user=... password=...`).
#![cfg(all(feature = "db-sqlite", feature = "db-pool"))]

use ccl::db::pool::{self, PoolStats};
use ccl::db::sqlite::{SQLiteConnection, SQLiteQuery};
use ccl::db::{self, conndefs::ConnectionDef, transaction};
use ccl::prelude::*;

fn temp_db(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("ccl_dbpool_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.db"))
        .to_string_lossy()
        .into_owned()
}

/// A pooled connection to `file`: at most `max` connections in the pool,
/// no waiting for a free one (a full pool says so at once).
fn pooled(app: &mut App, file: &str, max: u32) -> ComponentId {
    let c = app.create::<SQLiteConnection>(None);
    app[c].set_database_name(file);
    let core = app[c].conn_mut();
    core.pooled = true;
    core.pool_maximum_items = max;
    core.pool_wait_timeout = 0;
    c.id()
}

fn params(app: &App, id: ComponentId) -> Vec<(String, String)> {
    transaction::connection(app, id)
        .unwrap()
        .engine_params()
        .unwrap()
}

/// What the pool of connection `id`'s database holds.
fn stats(app: &App, id: ComponentId) -> PoolStats {
    pool::stats("sqlite", &params(app, id)).unwrap_or_default()
}

/// The first value of the first row of `sql` on connection `conn`.
fn value(app: &mut App, conn: ComponentId, sql: &str) -> String {
    let q = app.create::<SQLiteQuery>(None);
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

#[test]
fn components_of_one_database_share_a_pool_and_reuse_its_connection() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("share");
    let (a, b) = (pooled(app, &file, 4), pooled(app, &file, 4));
    transaction::connect(app, a).unwrap();
    transaction::exec_sql(app, a, "create table t (id integer primary key, name text)").unwrap();
    transaction::exec_sql(app, a, "insert into t values (1, 'one')").unwrap();
    let s = stats(app, a);
    assert_eq!(
        (s.opened, s.in_use, s.idle, s.reused),
        (1, 1, 0, 0),
        "{s:?}"
    );
    // Disconnected: the connection waits in the pool.
    transaction::disconnect(app, a).unwrap();
    let s = stats(app, a);
    assert_eq!((s.in_use, s.idle), (0, 1), "{s:?}");
    // Another component of the same database takes that very connection.
    transaction::connect(app, b).unwrap();
    let s = stats(app, b);
    assert_eq!(
        (s.opened, s.reused, s.in_use, s.idle),
        (1, 1, 1, 0),
        "{s:?}"
    );
    assert_eq!(value(app, b, "select name from t where id = 1"), "one");
    // Both at once: two connections.
    transaction::connect(app, a).unwrap();
    assert_eq!(stats(app, a).in_use, 2);
    assert_eq!(stats(app, a).opened, 2);
    // A different database is another pool.
    let other = pooled(app, &temp_db("share_other"), 4);
    transaction::connect(app, other).unwrap();
    assert_eq!(stats(app, other).in_use, 1);
    assert_eq!(stats(app, a).in_use, 2);
    for c in [a, b, other] {
        transaction::disconnect(app, c).unwrap();
    }
}

#[test]
fn the_pool_is_bounded_and_says_so() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("bound");
    let (a, b, c) = (
        pooled(app, &file, 2),
        pooled(app, &file, 2),
        pooled(app, &file, 2),
    );
    transaction::connect(app, a).unwrap();
    transaction::connect(app, b).unwrap();
    // The third finds the pool full at once (no wait) and the error names
    // what to change.
    let e = transaction::connect(app, c).unwrap_err();
    assert!(
        e.contains("pool full") && e.contains("PoolMaximumItems") && e.contains("PoolWaitTimeout"),
        "{e}"
    );
    assert!(
        !transaction::connection(app, c)
            .unwrap()
            .connection()
            .connected()
    );
    // One lets go: the third gets in.
    transaction::disconnect(app, a).unwrap();
    transaction::connect(app, c).unwrap();
    assert_eq!(stats(app, c).in_use, 2);
    // With a wait, a connect gives up with the same error after it.
    app.get_mut::<SQLiteConnection>(a)
        .unwrap()
        .conn_mut()
        .pool_wait_timeout = 80;
    let t = std::time::Instant::now();
    let e = transaction::connect(app, a).unwrap_err();
    assert!(
        e.contains("pool full") && t.elapsed() >= std::time::Duration::from_millis(60),
        "{e} after {:?}",
        t.elapsed()
    );
    for id in [b, c] {
        transaction::disconnect(app, id).unwrap();
    }
}

#[test]
fn a_connection_that_goes_back_is_reset() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("reset");
    let (a, b) = (pooled(app, &file, 2), pooled(app, &file, 2));
    transaction::connect(app, a).unwrap();
    transaction::exec_sql(app, a, "create table t (id integer primary key)").unwrap();
    // A transaction left open when the component disconnects.
    transaction::start_transaction(app, a).unwrap();
    transaction::exec_sql(app, a, "insert into t values (1)").unwrap();
    transaction::disconnect(app, a).unwrap();
    // The next component gets the same connection with the transaction
    // rolled back: no row, and it can begin a transaction of its own.
    transaction::connect(app, b).unwrap();
    assert_eq!(stats(app, b).reused, 1);
    assert_eq!(value(app, b, "select count(*) from t"), "0");
    transaction::start_transaction(app, b).unwrap();
    transaction::exec_sql(app, b, "insert into t values (2)").unwrap();
    transaction::commit(app, b, false).unwrap();
    assert_eq!(value(app, b, "select count(*) from t"), "1");
    transaction::disconnect(app, b).unwrap();
}

#[test]
fn idle_connections_expire() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("expire");
    let a = pooled(app, &file, 2);
    {
        let core = app.get_mut::<SQLiteConnection>(a).unwrap().conn_mut();
        core.pool_expire_timeout = 60;
        core.pool_cleanup_timeout = 20;
    }
    transaction::connect(app, a).unwrap();
    transaction::disconnect(app, a).unwrap();
    assert_eq!(stats(app, a).idle, 1);
    // The pool's own thread closes it after PoolExpireTimeout.
    let t = std::time::Instant::now();
    while stats(app, a).idle > 0 && t.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let s = stats(app, a);
    assert_eq!((s.idle, s.discarded), (0, 1), "{s:?}");
    // The next connect opens a new one.
    transaction::connect(app, a).unwrap();
    assert_eq!(stats(app, a).opened, 2);
    transaction::disconnect(app, a).unwrap();
}

#[test]
fn what_cannot_pool_does_not() {
    let mut app = App::headless();
    let app = &mut app;
    // Not pooled: no pool at all.
    let c = app.create::<SQLiteConnection>(None);
    app[c].set_database_name(temp_db("plain"));
    transaction::connect(app, c.id()).unwrap();
    assert!(pool::stats("sqlite", &params(app, c.id())).is_none());
    assert!(!params(app, c.id()).iter().any(|(k, _)| k == "pool"));
    // An in-memory database is the database itself.
    let mem = pooled(app, ":memory:", 2);
    transaction::connect(app, mem).unwrap();
    transaction::exec_sql(app, mem, "create table m (x integer)").unwrap();
    assert!(pool::stats("sqlite", &params(app, mem)).is_none());
    transaction::disconnect(app, mem).unwrap();
}

#[test]
fn a_definition_can_say_pooled_and_a_set_limit_wins() {
    let mut app = App::headless();
    let app = &mut app;
    let file = temp_db("def");
    ccl::db::add_definition(
        ConnectionDef::new("PoolShop", "sqlite")
            .with("DatabaseName", file.as_str())
            .with("Pooled", "True")
            .with("Pool_MaximumItems", "3")
            .with("PoolExpireTimeout", "5000"),
    );
    let c = app.create::<SQLiteConnection>(None);
    app[c].conn_mut().connection_def_name = "PoolShop".into();
    let p = params(app, c.id());
    let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    assert_eq!(get("pool").as_deref(), Some("1"));
    assert_eq!(
        (
            get("pool_max").as_deref(),
            get("pool_expire").as_deref(),
            get("pool_cleanup").as_deref()
        ),
        (Some("3"), Some("5000"), Some("30000"))
    );
    // A limit set on the component wins over the definition's.
    app[c].conn_mut().pool_maximum_items = 7;
    let p = params(app, c.id());
    assert_eq!(
        p.iter()
            .find(|(x, _)| x == "pool_max")
            .map(|(_, v)| v.as_str()),
        Some("7")
    );
    transaction::connect(app, c.id()).unwrap();
    assert_eq!(stats(app, c.id()).in_use, 1);
    transaction::disconnect(app, c.id()).unwrap();
}

#[test]
fn the_pool_properties_stream() {
    let mut app = App::headless();
    let app = &mut app;
    let rfm = "object Db: SQLiteConnection\n  Pooled = True\n  PoolMaximumItems = 8\n  PoolCleanupTimeout = 1000\n  PoolExpireTimeout = 2000\n  PoolWaitTimeout = 500\nend\n";
    let id = ccl::rfm::load(app, rfm).unwrap().root.unwrap();
    let c = app.get::<SQLiteConnection>(id).unwrap().conn();
    assert_eq!(
        (
            c.pooled,
            c.pool_maximum_items,
            c.pool_cleanup_timeout,
            c.pool_expire_timeout,
            c.pool_wait_timeout
        ),
        (true, 8, 1000, 2000, 500)
    );
    // The Object Inspector's property list has them.
    let mut infos = Vec::new();
    app.get_dyn(id).unwrap().props(&mut infos);
    for name in [
        "Pooled",
        "PoolMaximumItems",
        "PoolCleanupTimeout",
        "PoolExpireTimeout",
        "PoolWaitTimeout",
    ] {
        assert!(infos.iter().any(|p| p.name == name), "{name} is published");
    }
}

// ---------------------------------------------------------------------
// The servers
// ---------------------------------------------------------------------

/// A pooled server connection from `CCL_TEST_PG` / `CCL_TEST_MYSQL`.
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
    c.set_prop("Pooled", Value::Bool(true)).unwrap();
    c.set_prop("PoolMaximumItems", Value::Int(2)).unwrap();
    c.set_prop("PoolWaitTimeout", Value::Int(0)).unwrap();
    app.insert_boxed(c, None)
}

fn server_value(app: &mut App, class: &str, conn: ComponentId, sql: &str) -> String {
    let mut c = app
        .classes
        .construct(&class.replace("Connection", "Query"))
        .unwrap();
    c.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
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
}

/// A server pool: the connection comes back to the next component (the
/// same server process), is reset, a dead idle one is replaced, and the
/// maximum holds.
fn server_pool(
    class: &str,
    engine: &str,
    env: &str,
    process_sql: &str,
    set_sql: &str,
    show_sql: &str,
    kill: &dyn Fn(&str) -> String,
) {
    let mut app = App::headless();
    let app = &mut app;
    let (a, b, c) = (
        server(app, class, env),
        server(app, class, env),
        server(app, class, env),
    );
    transaction::connect(app, a).unwrap();
    let first = server_value(app, class, a, process_sql);
    let default = server_value(app, class, a, show_sql);
    transaction::exec_sql(app, a, set_sql).unwrap();
    assert_ne!(
        server_value(app, class, a, show_sql),
        default,
        "the session changed"
    );
    transaction::disconnect(app, a).unwrap();
    // The very same server connection, with its session reset.
    transaction::connect(app, b).unwrap();
    assert_eq!(
        server_value(app, class, b, process_sql),
        first,
        "the pooled connection is reused"
    );
    assert_eq!(
        server_value(app, class, b, show_sql),
        default,
        "its session was reset"
    );
    let p = transaction::connection(app, b)
        .unwrap()
        .engine_params()
        .unwrap();
    assert_eq!(pool::stats(engine, &p).map(|s| s.reused), Some(1));
    // The maximum (2): a second connection, then the third is refused.
    transaction::connect(app, a).unwrap();
    let e = transaction::connect(app, c).unwrap_err();
    assert!(e.contains("pool full"), "{e}");
    transaction::disconnect(app, a).unwrap();
    // The idle connection is killed on the server: the pool notices and
    // opens a new one.
    let killer = {
        let mut k = app.classes.construct(class).unwrap();
        for (name, v) in [
            (
                "HostName",
                p.iter().find(|(k, _)| k == "host").map(|(_, v)| v.clone()),
            ),
            (
                "DatabaseName",
                p.iter()
                    .find(|(k, _)| k == "database")
                    .map(|(_, v)| v.clone()),
            ),
            (
                "UserName",
                p.iter().find(|(k, _)| k == "user").map(|(_, v)| v.clone()),
            ),
            (
                "Password",
                p.iter()
                    .find(|(k, _)| k == "password")
                    .map(|(_, v)| v.clone()),
            ),
        ] {
            k.set_prop(name, Value::Str(v.unwrap_or_default())).unwrap();
        }
        k.set_prop(
            "Port",
            Value::Int(
                p.iter()
                    .find(|(k, _)| k == "port")
                    .and_then(|(_, v)| v.parse().ok())
                    .unwrap_or(0),
            ),
        )
        .unwrap();
        k.set_prop("SslMode", Value::Ident("smDisable".into()))
            .unwrap();
        app.insert_boxed(k, None)
    };
    transaction::disconnect(app, b).unwrap();
    transaction::exec_sql(app, killer, &kill(&first)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    transaction::connect(app, c).unwrap();
    assert_ne!(
        server_value(app, class, c, process_sql),
        first,
        "a new connection replaced the dead one"
    );
    transaction::disconnect(app, c).unwrap();
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn postgresql_connections_pool() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    server_pool(
        "PostgreSQLConnection",
        "postgres",
        &env,
        "select pg_backend_pid()",
        "set work_mem = '9MB'",
        "show work_mem",
        &|pid| format!("select pg_terminate_backend({pid})"),
    );
}

#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn mysql_connections_pool() {
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    server_pool(
        "MySQLConnection",
        "mysql",
        &env,
        "select connection_id()",
        "set @pooled = 7",
        "select ifnull(@pooled, 0)",
        &|id| format!("kill {id}"),
    );
}
