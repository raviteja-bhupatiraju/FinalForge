//! The data layer's server features against real servers, which the
//! SQLite tests can only imitate: errors classified by their
//! SQLSTATE or error number (unique, foreign key, missing object, syntax,
//! locked, deadlock), nested transactions as savepoints, the isolation
//! level the server really takes, a statement prepared once and run for
//! many rows (`db-array-dml`), a query read in windows (`db-fetch`), a
//! reconnect after the server killed the session.
//!
//! PostgreSQL runs when `CCL_TEST_PG` names a server and MySQL when
//! `CCL_TEST_MYSQL` does (`host=... port=... dbname=... user=...
//! password=...`); the tests that need a server are `#[ignore]`d: run them with `--run-ignored`.  `~/tools/dbservers.sh`
//! on the build server starts both.

#![cfg(any(feature = "db-postgres", feature = "db-mysql"))]

use ccl::db::transaction;
use ccl::db::{self, DbErrorKind};
use ccl::prelude::*;
use ccl::reflect::Value;

/// `(class, query class, env var, engine)` of each server engine compiled in.
fn engines() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        #[cfg(feature = "db-postgres")]
        (
            "PostgreSQLConnection",
            "PostgreSQLQuery",
            "CCL_TEST_PG",
            "postgres",
        ),
        #[cfg(feature = "db-mysql")]
        ("MySQLConnection", "MySQLQuery", "CCL_TEST_MYSQL", "mysql"),
    ]
}

fn connection(app: &mut App, class: &str, env: &str) -> ComponentId {
    connection_at(app, class, env, None)
}

fn connection_at(app: &mut App, class: &str, env: &str, isolation: Option<&str>) -> ComponentId {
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
    if let Some(level) = isolation {
        c.set_prop("TxIsolation", Value::Ident(level.into()))
            .unwrap();
    }
    let id = app.insert_boxed(c, None);
    transaction::connect(app, id).unwrap_or_else(|e| panic!("connecting to {class}: {e}"));
    id
}

/// The first value of `sql`, as text.
fn value(app: &mut App, query_class: &str, conn: ComponentId, sql: &str) -> String {
    let mut q = app.classes.construct(query_class).unwrap();
    q.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
    q.set_prop("SQL", Value::List(vec![sql.to_string()]))
        .unwrap();
    let q = app.insert_boxed(q, None);
    app.open_data_set(q).unwrap();
    let v = db::data_set(app, q)
        .unwrap()
        .records()
        .next()
        .map(|r| r.values[0].display())
        .unwrap_or_default();
    app.destroy(q);
    v
}

fn kind_of(app: &mut App, conn: ComponentId, sql: &str) -> DbErrorKind {
    let e = transaction::exec_sql(app, conn, sql).expect_err(sql);
    let k = transaction::connection(app, conn)
        .unwrap()
        .connection()
        .last_error_kind();
    assert_eq!(
        ccl::db::errors::classify(&e),
        k,
        "the message classifies the same way: {e}"
    );
    k
}

/// The ignored tests below run the engines whose variable is set, and need at least one.
fn need_one_server() {
    assert!(
        engines().iter().any(|e| std::env::var(e.2).is_ok()),
        "set CCL_TEST_PG and/or CCL_TEST_MYSQL"
    );
}

#[test]
#[ignore = "needs CCL_TEST_PG and/or CCL_TEST_MYSQL"]
fn servers_errors_are_classified_by_their_state_or_number() {
    need_one_server();
    for (class, _, var, _) in engines() {
        let Ok(env) = std::env::var(var) else {
            continue;
        };
        let mut app = App::headless();
        let app = &mut app;
        let conn = connection(app, class, &env);
        let pid = std::process::id();
        let (p, c) = (format!("zz_ek_p_{pid}"), format!("zz_ek_c_{pid}"));
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {c}"));
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {p}"));
        transaction::exec_sql(app, conn, &format!("CREATE TABLE {p} (id integer PRIMARY KEY, name varchar(10) NOT NULL, age integer CHECK (age >= 0))")).unwrap();
        transaction::exec_sql(
            app,
            conn,
            &format!("CREATE TABLE {c} (p integer REFERENCES {p} (id))"),
        )
        .unwrap();
        transaction::exec_sql(app, conn, &format!("INSERT INTO {p} VALUES (1, 'a', 5)")).unwrap();
        assert_eq!(
            kind_of(app, conn, &format!("INSERT INTO {p} VALUES (1, 'b', 5)")),
            DbErrorKind::UKViolated,
            "{var}: unique"
        );
        assert_eq!(
            kind_of(app, conn, &format!("INSERT INTO {c} VALUES (9)")),
            DbErrorKind::FKViolated,
            "{var}: foreign key, no master"
        );
        transaction::exec_sql(app, conn, &format!("INSERT INTO {c} VALUES (1)")).unwrap();
        assert_eq!(
            kind_of(app, conn, &format!("DELETE FROM {p} WHERE id = 1")),
            DbErrorKind::FKViolated,
            "{var}: foreign key, a master with details"
        );
        assert_eq!(
            kind_of(app, conn, &format!("INSERT INTO {p} VALUES (2, NULL, 1)")),
            DbErrorKind::ConstraintViolated,
            "{var}: NOT NULL"
        );
        assert_eq!(
            kind_of(app, conn, &format!("INSERT INTO {p} VALUES (3, 'c', -1)")),
            DbErrorKind::ConstraintViolated,
            "{var}: CHECK"
        );
        assert_eq!(
            kind_of(app, conn, "SELECT * FROM zz_nowhere_at_all"),
            DbErrorKind::ObjNotExists,
            "{var}: table"
        );
        assert_eq!(
            kind_of(app, conn, &format!("SELECT nope FROM {p}")),
            DbErrorKind::ObjNotExists,
            "{var}: column"
        );
        assert_eq!(
            kind_of(app, conn, "SELEC 1"),
            DbErrorKind::Syntax,
            "{var}: syntax"
        );
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE {c}"));
        transaction::exec_sql(app, conn, &format!("DROP TABLE {p}")).unwrap();
        println!("{var}: errors classified");
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG and/or CCL_TEST_MYSQL"]
fn a_lock_wait_and_a_deadlock_are_told_apart() {
    need_one_server();
    for (class, query, var, engine) in engines() {
        let Ok(env) = std::env::var(var) else {
            continue;
        };
        let mut app = App::headless();
        let app = &mut app;
        let (a, b) = (connection(app, class, &env), connection(app, class, &env));
        let t = format!("zz_lock_{}_{engine}", std::process::id());
        let _ = transaction::exec_sql(app, a, &format!("DROP TABLE IF EXISTS {t}"));
        transaction::exec_sql(
            app,
            a,
            &format!("CREATE TABLE {t} (id integer PRIMARY KEY, n integer) ENGINE_CLAUSE").replace(
                " ENGINE_CLAUSE",
                if engine == "mysql" {
                    " ENGINE=InnoDB"
                } else {
                    ""
                },
            ),
        )
        .unwrap();
        transaction::exec_sql(app, a, &format!("INSERT INTO {t} VALUES (1, 0), (2, 0)")).unwrap();
        // A holds row 1; B waits for it and gives up: the row is locked.
        transaction::start_transaction(app, a).unwrap();
        transaction::exec_sql(app, a, &format!("UPDATE {t} SET n = 1 WHERE id = 1")).unwrap();
        transaction::exec_sql(
            app,
            b,
            if engine == "postgres" {
                "SET lock_timeout = '300ms'"
            } else {
                "SET SESSION innodb_lock_wait_timeout = 1"
            },
        )
        .unwrap();
        let started = std::time::Instant::now();
        assert_eq!(
            kind_of(app, b, &format!("UPDATE {t} SET n = 2 WHERE id = 1")),
            DbErrorKind::RecordLocked,
            "{var}: a lock wait that timed out"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{var}: it waited the server's {:?}, not for ever",
            started.elapsed()
        );
        transaction::rollback(app, a, false).unwrap();
        // A serialization failure (PostgreSQL) / deadlock (both): B read what A then changed.
        if engine == "postgres" {
            transaction::exec_sql(app, a, "SET default_transaction_isolation = 'serializable'")
                .unwrap();
            transaction::exec_sql(app, b, "SET default_transaction_isolation = 'serializable'")
                .unwrap();
            transaction::start_transaction(app, a).unwrap();
            transaction::start_transaction(app, b).unwrap();
            assert_eq!(
                value(app, query, a, &format!("SELECT sum(n) FROM {t}")),
                "0"
            );
            assert_eq!(
                value(app, query, b, &format!("SELECT sum(n) FROM {t}")),
                "0"
            );
            transaction::exec_sql(app, a, &format!("UPDATE {t} SET n = 1 WHERE id = 1")).unwrap();
            transaction::exec_sql(app, b, &format!("UPDATE {t} SET n = 1 WHERE id = 2")).unwrap();
            transaction::commit(app, a, false).unwrap();
            let e = transaction::commit(app, b, false);
            if let Err(msg) = e {
                assert_eq!(
                    ccl::db::errors::classify(&msg),
                    DbErrorKind::Deadlock,
                    "{var}: {msg}"
                );
            } else {
                println!("{var}: the serializable pair committed (no conflict raised)");
            }
            let _ = transaction::rollback(app, b, false);
        } else {
            // A deadlock: each holds one row and wants the other's.
            transaction::start_transaction(app, a).unwrap();
            transaction::start_transaction(app, b).unwrap();
            transaction::exec_sql(app, a, &format!("UPDATE {t} SET n = 1 WHERE id = 1")).unwrap();
            transaction::exec_sql(app, b, &format!("UPDATE {t} SET n = 1 WHERE id = 2")).unwrap();
            // B waits for A's row (and times out here: one thread cannot also run A's wait).
            assert_eq!(
                kind_of(app, b, &format!("UPDATE {t} SET n = 2 WHERE id = 1")),
                DbErrorKind::RecordLocked,
                "{var}: waiting on the other"
            );
            let _ = transaction::rollback(app, a, false);
            let _ = transaction::rollback(app, b, false);
        }
        transaction::exec_sql(app, a, &format!("DROP TABLE {t}")).unwrap();
        println!("{var}: lock waits told apart");
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG and/or CCL_TEST_MYSQL"]
fn nested_transactions_are_savepoints_and_the_isolation_level_is_the_servers() {
    need_one_server();
    for (class, query, var, engine) in engines() {
        let Ok(env) = std::env::var(var) else {
            continue;
        };
        let mut app = App::headless();
        let app = &mut app;
        let conn = connection_at(app, class, &env, Some("xiSerializable"));
        let t = format!("zz_sp_{}_{engine}", std::process::id());
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {t}"));
        transaction::exec_sql(
            app,
            conn,
            &format!(
                "CREATE TABLE {t} (id integer PRIMARY KEY){}",
                if engine == "mysql" {
                    " ENGINE=InnoDB"
                } else {
                    ""
                }
            ),
        )
        .unwrap();
        transaction::start_transaction(app, conn).unwrap();
        transaction::exec_sql(app, conn, &format!("INSERT INTO {t} VALUES (1)")).unwrap();
        transaction::start_transaction(app, conn).unwrap();
        assert_eq!(transaction::transaction_depth(app, conn), 2, "{var}");
        transaction::exec_sql(app, conn, &format!("INSERT INTO {t} VALUES (2)")).unwrap();
        // An error inside the nested one, rolled back to its savepoint, leaves the outer usable.
        assert!(transaction::exec_sql(app, conn, &format!("INSERT INTO {t} VALUES (2)")).is_err());
        transaction::rollback(app, conn, false).unwrap();
        assert_eq!(transaction::transaction_depth(app, conn), 1);
        transaction::exec_sql(app, conn, &format!("INSERT INTO {t} VALUES (3)")).unwrap();
        transaction::commit(app, conn, false).unwrap();
        assert_eq!(
            value(app, query, conn, &format!("SELECT count(*) FROM {t}")),
            "2",
            "{var}: 1 and 3 stayed, 2 went with its savepoint"
        );
        // The level asked for is the level the server reports.
        transaction::start_transaction(app, conn).unwrap();
        let level = if engine == "postgres" {
            value(app, query, conn, "SHOW transaction_isolation")
        } else {
            // MySQL's @@transaction_isolation is the session's; the running transaction's is InnoDB's, once it has begun.
            transaction::exec_sql(app, conn, &format!("INSERT INTO {t} VALUES (10)")).unwrap();
            value(
                app,
                query,
                conn,
                "SELECT trx_isolation_level FROM information_schema.innodb_trx WHERE trx_mysql_thread_id = connection_id()",
            )
        };
        assert!(
            level
                .to_ascii_lowercase()
                .replace(['-', '_'], " ")
                .contains("serializable"),
            "{var}: {level}"
        );
        transaction::rollback(app, conn, false).unwrap();
        transaction::exec_sql(app, conn, &format!("DROP TABLE {t}")).unwrap();
        println!("{var}: savepoints and isolation");
    }
}

#[cfg(feature = "db-array-dml")]
#[test]
#[ignore = "needs CCL_TEST_PG and/or CCL_TEST_MYSQL"]
fn one_prepared_statement_runs_for_many_rows() {
    need_one_server();
    use ccl::db::FieldValue;
    for (class, query, var, engine) in engines() {
        let Ok(env) = std::env::var(var) else {
            continue;
        };
        let mut app = App::headless();
        let app = &mut app;
        let conn = connection(app, class, &env);
        let t = format!("zz_arr_{}_{engine}", std::process::id());
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {t}"));
        transaction::exec_sql(app, conn, &format!("CREATE TABLE {t} (id integer PRIMARY KEY, name varchar(20), score double precision)")).unwrap();
        let mut q = app.classes.construct(query).unwrap();
        q.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
        q.set_prop(
            "SQL",
            Value::List(vec![format!(
                "INSERT INTO {t} (id, name, score) VALUES (:id, :name, :score)"
            )]),
        )
        .unwrap();
        let q = app.insert_boxed(q, None);
        let rows: Vec<Vec<FieldValue>> = (1..=500)
            .map(|i| {
                vec![
                    FieldValue::Integer(i),
                    if i % 50 == 0 {
                        FieldValue::Null
                    } else {
                        FieldValue::Text(format!("n{i}"))
                    },
                    FieldValue::Float(i as f64 / 4.0),
                ]
            })
            .collect();
        let n = array_insert(app, query, q, &rows);
        assert_eq!(n, 500, "{var}");
        assert_eq!(
            value(app, query, conn, &format!("SELECT count(*) FROM {t}")),
            "500"
        );
        assert_eq!(
            value(
                app,
                query,
                conn,
                &format!("SELECT count(*) FROM {t} WHERE name IS NULL")
            ),
            "10",
            "{var}: NULLs went in as NULL"
        );
        assert_eq!(
            value(app, query, conn, &format!("SELECT sum(score) FROM {t}"))
                .parse::<f64>()
                .unwrap(),
            (1..=500).map(|i| i as f64 / 4.0).sum::<f64>(),
            "{var}"
        );
        // A failing row: nothing of the batch stays.
        let mut bad = rows.clone();
        bad.push(vec![
            FieldValue::Integer(7),
            FieldValue::Text("dup".into()),
            FieldValue::Float(0.0),
        ]);
        let _ = transaction::exec_sql(app, conn, &format!("DELETE FROM {t}"));
        let r = array_insert_result(app, query, q, &bad);
        assert!(r.is_err(), "{var}: the duplicate key is an error");
        assert_eq!(
            value(app, query, conn, &format!("SELECT count(*) FROM {t}")),
            "0",
            "{var}: a failed batch leaves no rows (all or none, as SQLite's)"
        );
        println!("{var}: array DML of 500 rows, all or none");
        transaction::exec_sql(app, conn, &format!("DROP TABLE {t}")).unwrap();
    }
}

#[cfg(feature = "db-array-dml")]
fn array_insert(
    app: &mut App,
    query: &str,
    q: ComponentId,
    rows: &[Vec<ccl::db::FieldValue>],
) -> usize {
    array_insert_result(app, query, q, rows).unwrap_or_else(|e| panic!("array insert: {e}"))
}

#[cfg(feature = "db-array-dml")]
fn array_insert_result(
    app: &mut App,
    query: &str,
    q: ComponentId,
    rows: &[Vec<ccl::db::FieldValue>],
) -> Result<usize, String> {
    #[cfg(feature = "db-postgres")]
    if query == "PostgreSQLQuery" {
        for n in ["id", "name", "score"] {
            app.get_mut::<ccl::db::postgres::PostgreSQLQuery>(q)
                .unwrap()
                .param_by_name(n);
        }
        return app
            .with_taken_as::<ccl::db::postgres::PostgreSQLQuery, _>(q, |app, q| {
                q.execute_array(app, rows)
            })
            .unwrap();
    }
    #[cfg(feature = "db-mysql")]
    if query == "MySQLQuery" {
        for n in ["id", "name", "score"] {
            app.get_mut::<ccl::db::mysql::MySQLQuery>(q)
                .unwrap()
                .param_by_name(n);
        }
        return app
            .with_taken_as::<ccl::db::mysql::MySQLQuery, _>(q, |app, q| q.execute_array(app, rows))
            .unwrap();
    }
    Err(format!("no {query}"))
}

#[cfg(feature = "db-fetch")]
#[test]
#[ignore = "needs CCL_TEST_PG and/or CCL_TEST_MYSQL"]
fn a_server_query_is_read_a_rowset_at_a_time() {
    need_one_server();
    for (class, query, var, engine) in engines() {
        let Ok(env) = std::env::var(var) else {
            continue;
        };
        let mut app = App::headless();
        let app = &mut app;
        let conn = connection(app, class, &env);
        let t = format!("zz_fetch_{}_{engine}", std::process::id());
        let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {t}"));
        transaction::exec_sql(
            app,
            conn,
            &format!("CREATE TABLE {t} (id integer PRIMARY KEY, name varchar(20))"),
        )
        .unwrap();
        for chunk in (1..=95).collect::<Vec<i64>>().chunks(40) {
            let values: Vec<String> = chunk.iter().map(|i| format!("({i}, 'row {i}')")).collect();
            transaction::exec_sql(
                app,
                conn,
                &format!("INSERT INTO {t} VALUES {}", values.join(", ")),
            )
            .unwrap();
        }
        let mut q = app.classes.construct(query).unwrap();
        q.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
        q.set_prop(
            "SQL",
            Value::List(vec![format!("SELECT id, name FROM {t} ORDER BY id")]),
        )
        .unwrap();
        q.set_path("FetchOptions.Mode", Value::Ident("fmOnDemand".into()))
            .unwrap();
        q.set_path("FetchOptions.RowsetSize", Value::Int(20))
            .unwrap();
        let q = app.insert_boxed(q, None);
        app.open_data_set(q).unwrap();
        let first = db::data_set(app, q).unwrap();
        assert_eq!(
            (first.record_count(), first.more_to_fetch()),
            (20, true),
            "{var}: the first rowset only"
        );
        db::apply(app, q, db::DataOp::Last).unwrap();
        let all = db::data_set(app, q).unwrap();
        assert_eq!(
            (all.record_count(), all.more_to_fetch()),
            (95, false),
            "{var}: Last reads the rest"
        );
        assert_eq!(all.record(94).unwrap().values[0].display(), "95");
        transaction::exec_sql(app, conn, &format!("DROP TABLE {t}")).unwrap();
        println!("{var}: fetched on demand");
    }
}

// ---- canceling and timing out a statement that runs on the server ------------------------

#[cfg(feature = "db-async")]
mod cancel {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use ccl::db::async_exec::{self, ExecuteErrorArgs};

    fn pump_until(app: &mut App, what: &str, secs: u64, mut done: impl FnMut(&App) -> bool) {
        let t = Instant::now();
        while !done(app) {
            assert!(
                t.elapsed() < Duration::from_secs(secs),
                "timed out waiting for {what}"
            );
            app.pump(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs a minute-long `sleep` on `conn` (asynchronous) as a dataset's open, cancels it (or
    /// lets `CmdExecTimeout` do it) and returns what `OnExecuteError` said.
    macro_rules! long_statement {
        ($app:expr, $conn_ty:ty, $query_ty:ty, $env:expr, $class:expr, $sleep:expr, $timeout_ms:expr, $abort:expr) => {{
            let app: &mut App = $app;
            let mut c = app.classes.construct($class).unwrap();
            let s: Vec<(String, String)> = $env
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
            c.set_prop("CmdExecMode", Value::Ident("amAsync".into()))
                .unwrap();
            if $timeout_ms > 0 {
                c.set_prop("CmdExecTimeout", Value::Int($timeout_ms))
                    .unwrap();
            }
            let conn = app.insert_boxed(c, None);
            let errors: Rc<RefCell<Vec<ExecuteErrorArgs>>> = Rc::default();
            let e = errors.clone();
            app.get_mut::<$conn_ty>(conn)
                .unwrap()
                .conn_mut()
                .on_execute_error
                .set(move |_, _, a: &mut ExecuteErrorArgs| e.borrow_mut().push(a.clone()));
            let q = app.create::<$query_ty>(None);
            app[q].connection = Some(conn);
            app[q].sql = vec![$sleep.into()];
            let started = Instant::now();
            app[q].set_active(true);
            app.pump(1);
            if $abort {
                pump_until(app, "the statement to be running", 10, |_| {
                    async_exec::executing(q.id())
                });
                std::thread::sleep(Duration::from_millis(300));
                assert!(
                    async_exec::abort_job(app, q.id()),
                    "there was a job to abort"
                );
            }
            pump_until(app, "the statement to end with an error", 30, |_| {
                !errors.borrow().is_empty()
            });
            let took = started.elapsed();
            let a = errors.borrow()[0].clone();
            // The connection is usable afterwards (the server did not keep the sleeper).
            let again = app.create::<$query_ty>(None);
            app[again].connection = Some(conn);
            app[again].sql = vec!["SELECT 1".into()];
            app[again].set_active(true);
            pump_until(app, "the next statement", 30, |app| {
                db::data_set(app, again.id()).is_some_and(|d| d.active())
            });
            (a, took)
        }};
    }

    #[cfg(feature = "db-postgres")]
    #[test]
    #[ignore = "needs CCL_TEST_PG"]
    fn postgresql_cancels_and_times_out_a_running_statement() {
        let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
        let mut app = App::headless();
        let (a, took) = long_statement!(
            &mut app,
            ccl::db::postgres::PostgreSQLConnection,
            ccl::db::postgres::PostgreSQLQuery,
            env,
            "PostgreSQLConnection",
            "SELECT pg_sleep(60)",
            0,
            true
        );
        assert_eq!(a.error_kind, DbErrorKind::Cancelled, "{}", a.message);
        assert!(
            took < Duration::from_secs(15),
            "the cancel reached the server: {took:?}"
        );
        let (a, took) = long_statement!(
            &mut app,
            ccl::db::postgres::PostgreSQLConnection,
            ccl::db::postgres::PostgreSQLQuery,
            env,
            "PostgreSQLConnection",
            "SELECT pg_sleep(60)",
            1000,
            false
        );
        assert_eq!(a.error_kind, DbErrorKind::Timeout, "{}", a.message);
        assert!(
            took < Duration::from_secs(15),
            "CmdExecTimeout of 1 s: {took:?}"
        );
    }

    #[cfg(feature = "db-mysql")]
    #[test]
    #[ignore = "needs CCL_TEST_MYSQL"]
    fn mysql_cancels_and_times_out_a_running_statement() {
        let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
        let mut app = App::headless();
        let (a, took) = long_statement!(
            &mut app,
            ccl::db::mysql::MySQLConnection,
            ccl::db::mysql::MySQLQuery,
            env,
            "MySQLConnection",
            "SELECT SLEEP(60)",
            0,
            true
        );
        // MySQL's SLEEP returns 1 when interrupted by KILL QUERY: the statement "succeeds"; the
        // job was canceled all the same.
        assert_eq!(a.error_kind, DbErrorKind::Cancelled, "{}", a.message);
        assert!(
            took < Duration::from_secs(15),
            "KILL QUERY reached the server: {took:?}"
        );
        let (a, took) = long_statement!(
            &mut app,
            ccl::db::mysql::MySQLConnection,
            ccl::db::mysql::MySQLQuery,
            env,
            "MySQLConnection",
            "SELECT SLEEP(60)",
            1000,
            false
        );
        assert_eq!(a.error_kind, DbErrorKind::Timeout, "{}", a.message);
        assert!(
            took < Duration::from_secs(15),
            "CmdExecTimeout of 1 s: {took:?}"
        );
    }
}

#[cfg(all(
    feature = "db-storedproc",
    feature = "db-mysql",
    feature = "db-metainfo"
))]
#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn mysql_stored_functions_and_procedures_are_called_with_their_parameters() {
    use ccl::db::metainfo::{MetaInfoKind, MetaInfoQuery};
    use ccl::db::storedproc::StoredProc;
    use ccl::db::{FieldValue, ParamType};
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    let mut app = App::headless();
    let c = connection(&mut app, "MySQLConnection", &env);
    let pid = std::process::id();
    let (f, pr) = (format!("zz_tax_{pid}"), format!("zz_split_{pid}"));
    let _ = transaction::exec_sql(&mut app, c, &format!("DROP FUNCTION IF EXISTS {f}"));
    let _ = transaction::exec_sql(&mut app, c, &format!("DROP PROCEDURE IF EXISTS {pr}"));
    transaction::exec_sql(&mut app, c, &format!("CREATE FUNCTION {f}(amount DECIMAL(10,2)) RETURNS DECIMAL(10,2) DETERMINISTIC RETURN amount * 0.2")).unwrap();
    transaction::exec_sql(&mut app, c, &format!("CREATE PROCEDURE {pr}(IN total INT, OUT half INT, INOUT n INT) BEGIN SET half = total DIV 2; SET n = n + 1; END")).unwrap();

    let fp = app.create::<StoredProc>(None);
    app[fp].connection = Some(c);
    app[fp].stored_proc_name = f.clone();
    app.with_taken_as::<StoredProc, _>(fp.id(), |app, p| p.prepare(app))
        .unwrap()
        .unwrap();
    // MySQL lists the return value first (position 0), PostgreSQL last: the set is what counts.
    let mut declared = app[fp]
        .params
        .iter()
        .map(|p| (p.name.clone(), p.param_type))
        .collect::<Vec<_>>();
    declared.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        declared,
        [
            ("Result".to_string(), ParamType::Result),
            ("amount".to_string(), ParamType::Input)
        ]
    );
    app[fp].param_by_name("amount").set_value(50i64);
    app.with_taken_as::<StoredProc, _>(fp.id(), |app, p| p.exec_proc(app))
        .unwrap()
        .unwrap();
    let result = app[fp].find_param("Result").unwrap().value.clone();
    assert!(
        result
            .display()
            .parse::<f64>()
            .is_ok_and(|x| (x - 10.0).abs() < 1e-9),
        "{result:?}"
    );

    let pp = app.create::<StoredProc>(None);
    app[pp].connection = Some(c);
    app[pp].stored_proc_name = pr.clone();
    app.with_taken_as::<StoredProc, _>(pp.id(), |app, p| p.prepare(app))
        .unwrap()
        .unwrap();
    app[pp].param_by_name("total").set_value(9i64);
    app[pp].param_by_name("n").set_value(41i64);
    app.with_taken_as::<StoredProc, _>(pp.id(), |app, p| p.exec_proc(app))
        .unwrap()
        .unwrap();
    let out = (
        app[pp].find_param("half").unwrap().value.display(),
        app[pp].find_param("n").unwrap().value.display(),
    );
    assert_eq!(
        out,
        ("4".to_string(), "42".to_string()),
        "OUT and INOUT parameters"
    );

    let m = app.create::<MetaInfoQuery>(None);
    app[m].connection = Some(c);
    app[m].meta_info_kind = MetaInfoKind::Procs;
    app[m].wildcard = format!("zz_%_{pid}");
    app.open_data_set(m.id()).unwrap();
    let d = db::data_set(&app, m.id()).unwrap();
    let names: Vec<String> = d
        .records()
        .filter_map(|r| {
            r.values
                .iter()
                .find(|v| matches!(v, FieldValue::Text(t) if t.starts_with("zz_")))
                .map(|v| v.display())
        })
        .collect();
    assert!(names.contains(&f) && names.contains(&pr), "{names:?}");
    transaction::exec_sql(&mut app, c, &format!("DROP FUNCTION {f}")).unwrap();
    transaction::exec_sql(&mut app, c, &format!("DROP PROCEDURE {pr}")).unwrap();
}
