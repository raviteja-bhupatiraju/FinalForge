//! The database server engines against real servers: PostgreSQL
//! (`CCL_TEST_PG`), MySQL/MariaDB (`CCL_TEST_MYSQL`), both as
//! `host=... port=... dbname=... user=... password=...`, and ODBC
//! (`CCL_TEST_ODBC`, connection strings separated by `||`).  The tests are `#[ignore]`d: set
//! the variable and run them with `--run-ignored`.  Each test works in tables
//! of its own (named after the process) and drops them.  On Windows the
//! ODBC test also reads CSV files through the Access Text driver when it
//! is installed (no server needed).
#![cfg(all(feature = "db-postgres", feature = "db-mysql", feature = "db-odbc"))]

use ccl::db::schema::{self, Schema, TableKind};
use ccl::db::transaction;
use ccl::db::{self, DataOp, FieldKind, FieldValue};
use ccl::prelude::*;

/// `key=value key=value` (values may be `'quoted'`).
fn settings(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let Some((k, v)) = rest.split_once('=') else {
            break;
        };
        let v = v.trim_start();
        let (value, after) = if let Some(q) = v.strip_prefix('\'') {
            let end = q.find('\'').unwrap_or(q.len());
            (q[..end].to_string(), q.get(end + 1..).unwrap_or(""))
        } else {
            let end = v.find(char::is_whitespace).unwrap_or(v.len());
            (v[..end].to_string(), &v[end..])
        };
        out.push((k.trim().to_ascii_lowercase(), value));
        rest = after.trim_start();
    }
    out
}

fn setting<'a>(s: &'a [(String, String)], keys: &[&str]) -> &'a str {
    s.iter()
        .find(|(k, _)| keys.contains(&k.as_str()))
        .map_or("", |(_, v)| v.as_str())
}

/// A server connection component from `CCL_TEST_*` settings.
fn server_connection(app: &mut App, class: &str, env: &str) -> ComponentId {
    let s = settings(env);
    let mut c = app.classes.construct(class).unwrap();
    c.set_prop("HostName", Value::Str(setting(&s, &["host"]).into()))
        .unwrap();
    c.set_prop(
        "Port",
        Value::Int(setting(&s, &["port"]).parse().unwrap_or(0)),
    )
    .unwrap();
    c.set_prop(
        "DatabaseName",
        Value::Str(setting(&s, &["dbname", "database"]).into()),
    )
    .unwrap();
    c.set_prop("UserName", Value::Str(setting(&s, &["user"]).into()))
        .unwrap();
    c.set_prop("Password", Value::Str(setting(&s, &["password"]).into()))
        .unwrap();
    c.set_prop("SslMode", Value::Ident("smDisable".into()))
        .unwrap();
    app.insert_boxed(c, None)
}

fn table(app: &mut App, class: &str, conn: ComponentId, name: &str) -> ComponentId {
    let mut c = app.classes.construct(class).unwrap();
    c.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
    c.set_prop("TableName", Value::Str(name.into())).unwrap();
    let id = app.insert_boxed(c, None);
    app.open_data_set(id).unwrap();
    id
}

fn query(app: &mut App, class: &str, conn: ComponentId, sql: &str) -> Result<ComponentId, String> {
    let mut c = app.classes.construct(class).unwrap();
    c.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
    c.set_prop("SQL", Value::List(vec![sql.into()])).unwrap();
    let id = app.insert_boxed(c, None);
    app.open_data_set(id).map(|_| id)
}

/// The records of dataset `id`, as shown.
fn records(app: &App, id: ComponentId) -> Vec<Vec<FieldValue>> {
    db::data_set(app, id)
        .unwrap()
        .records()
        .map(|r| r.values[..db::data_set(app, id).unwrap().stored_field_count()].to_vec())
        .collect()
}

fn rows_of(app: &mut App, qclass: &str, conn: ComponentId, sql: &str) -> Vec<Vec<FieldValue>> {
    let q = query(app, qclass, conn, sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    let r = records(app, q);
    app.destroy(q);
    r
}

fn count(app: &mut App, qclass: &str, conn: ComponentId, table: &str) -> i64 {
    rows_of(app, qclass, conn, &format!("SELECT COUNT(*) FROM {table}"))[0][0].as_integer()
}

fn text(s: &str) -> FieldValue {
    FieldValue::Text(s.into())
}

/// Insert, edit, `NULL`, delete and a server error through a table with
/// columns `id` (filled in by the server unless `explicit_ids`), `name`
/// (not null), `price` (decimal), `ok` (boolean) and `note` (default
/// `n/a`).
fn crud(
    app: &mut App,
    conn: ComponentId,
    tclass: &str,
    qclass: &str,
    name: &str,
    explicit_ids: bool,
) {
    let t = table(app, tclass, conn, name);
    assert!(
        db::data_set(app, t).unwrap().can_modify(),
        "{tclass}: a table with a primary key is writable"
    );
    for (i, (n, price, ok)) in [("pen", 1.5, true), ("ink", 4.25, false)]
        .into_iter()
        .enumerate()
    {
        db::apply(app, t, DataOp::Append).unwrap();
        if explicit_ids {
            db::set_value(app, t, "id", FieldValue::Integer(i as i64 + 1)).unwrap();
        }
        db::set_value(app, t, "name", text(n)).unwrap();
        db::set_value(app, t, "price", FieldValue::Float(price)).unwrap();
        db::set_value(app, t, "ok", FieldValue::Boolean(ok)).unwrap();
        db::apply(app, t, DataOp::Post).unwrap_or_else(|e| panic!("{tclass} insert: {e}"));
        let ds = db::data_set(app, t).unwrap();
        assert!(
            !ds.get("id").is_null(),
            "{tclass}: the key the server gave is read back"
        );
        assert_eq!(
            ds.get("note"),
            text("n/a"),
            "{tclass}: the default the server filled in is read back"
        );
    }
    // Edit the first, NULL the second's price.
    db::apply(app, t, DataOp::First).unwrap();
    db::set_value(app, t, "price", FieldValue::Float(2.5)).unwrap();
    db::apply(app, t, DataOp::Post).unwrap();
    db::apply(app, t, DataOp::Last).unwrap();
    db::set_value(app, t, "price", FieldValue::Null).unwrap();
    db::set_value(app, t, "note", text("it's \"quoted\"")).unwrap();
    db::apply(app, t, DataOp::Post).unwrap();
    let got = rows_of(
        app,
        qclass,
        conn,
        &format!("SELECT name, price, ok, note FROM {name} ORDER BY id"),
    );
    assert_eq!(
        got,
        [
            vec![
                text("pen"),
                FieldValue::Float(2.5),
                FieldValue::Boolean(true),
                text("n/a")
            ],
            vec![
                text("ink"),
                FieldValue::Null,
                FieldValue::Boolean(false),
                text("it's \"quoted\"")
            ]
        ],
        "{tclass}"
    );
    // A NOT NULL column left NULL: the server's message, the record kept.
    db::apply(app, t, DataOp::First).unwrap();
    db::set_value(app, t, "name", FieldValue::Null).unwrap();
    let e = db::apply(app, t, DataOp::Post).unwrap_err();
    assert!(e.to_ascii_lowercase().contains("null"), "{tclass}: {e}");
    db::apply(app, t, DataOp::Cancel).unwrap();
    // Refresh reads what the server has; delete the last record.
    db::apply(app, t, DataOp::Refresh).unwrap();
    assert_eq!(db::data_set(app, t).unwrap().record_count(), 2);
    db::apply(app, t, DataOp::Last).unwrap();
    db::apply(app, t, DataOp::Delete).unwrap();
    assert_eq!(count(app, qclass, conn, name), 1, "{tclass}: deleted");
    app.destroy(t);
}

/// A transaction rolled back leaves `name` as it was; one committed keeps
/// its change.
fn transactions(app: &mut App, conn: ComponentId, qclass: &str, name: &str, insert: &str) {
    let before = count(app, qclass, conn, name);
    transaction::start_transaction(app, conn).unwrap();
    assert!(
        transaction::connection(app, conn)
            .unwrap()
            .connection()
            .in_transaction()
    );
    transaction::exec_sql(app, conn, &format!("DELETE FROM {name}")).unwrap();
    assert_eq!(
        count(app, qclass, conn, name),
        0,
        "the transaction sees its own change"
    );
    transaction::rollback(app, conn, false).unwrap();
    assert_eq!(count(app, qclass, conn, name), before, "rolled back");
    transaction::start_transaction(app, conn).unwrap();
    transaction::exec_sql(app, conn, insert).unwrap();
    transaction::commit(app, conn, false).unwrap();
    assert_eq!(count(app, qclass, conn, name), before + 1, "committed");
}

/// The parent/child tables' keys as every engine must report them.
fn check_relationships(s: &Schema, parent: &str, child: &str) {
    check_keys(s, parent, child, true, true);
}

/// `cascade`: the engine has `ON DELETE CASCADE`; `unique`: the driver
/// reports a unique index as unique (MariaDB's ODBC driver does not for a
/// nullable column).
fn check_keys(s: &Schema, parent: &str, child: &str, cascade: bool, unique: bool) {
    let p = s.table(parent).unwrap_or_else(|| {
        panic!(
            "{parent} is in the schema: {:?}",
            s.tables.iter().map(|t| &t.name).collect::<Vec<_>>()
        )
    });
    let c = s.table(child).unwrap();
    assert_eq!(p.kind, TableKind::Table);
    assert_eq!(p.primary_key, ["id"]);
    assert_eq!(
        c.primary_key,
        ["parent_id", "line_no"],
        "a composite primary key in key order"
    );
    let fk = c
        .foreign_keys
        .iter()
        .find(|f| f.ref_table.eq_ignore_ascii_case(parent))
        .unwrap_or_else(|| panic!("{child} refers to {parent}: {:?}", c.foreign_keys));
    assert_eq!(
        (fk.columns.as_slice(), fk.ref_columns.as_slice()),
        (&["parent_id".to_string()][..], &["id".to_string()][..])
    );
    if cascade {
        assert_eq!(fk.on_delete, "CASCADE");
    }
    let rel = s.relationships();
    assert!(
        rel.iter()
            .any(|r| r.from_table.ends_with(child) && r.to_table.ends_with(parent)),
        "{rel:?}"
    );
    let label = c.column("label").unwrap();
    assert!(label.nullable && label.kind == FieldKind::Text);
    let qty = c.column("qty").unwrap();
    assert!(
        !qty.nullable
            && qty.kind == FieldKind::Integer
            && qty.default.as_deref().is_some_and(|d| d.contains('1')),
        "{qty:?}"
    );
    assert!(
        c.indexes
            .iter()
            .any(|i| (i.unique || !unique) && i.columns == ["label"]),
        "the unique index: {:?}",
        c.indexes
    );
    assert!(
        c.indexes
            .iter()
            .all(|i| i.columns.iter().all(|col| c.column(col).is_some())),
        "only the table's own indexes: {:?}",
        c.indexes
    );
}

// ---- the embedded engines -------------------------------------------------------

#[test]
fn embedded_engines_read_their_schema() {
    let mut app = App::headless();
    let app = &mut app;
    let ddl = "CREATE TABLE parent (id INTEGER PRIMARY KEY, name VARCHAR(40) NOT NULL);
               CREATE TABLE child (parent_id INTEGER NOT NULL REFERENCES parent (id) ON DELETE CASCADE, line_no SMALLINT NOT NULL, label TEXT UNIQUE,
                 qty INTEGER NOT NULL DEFAULT 1, PRIMARY KEY (parent_id, line_no));
               CREATE VIEW names AS SELECT name FROM parent;";
    let lite = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[lite].execute(ddl).unwrap();
    let s = schema::of_connection(app, lite.id()).unwrap();
    check_relationships(&s, "parent", "child");
    assert!(
        s.table("parent")
            .unwrap()
            .column("id")
            .unwrap()
            .auto_increment,
        "INTEGER PRIMARY KEY is the rowid"
    );
    assert_eq!(s.table("names").unwrap().kind, TableKind::View);
}

// ---- PostgreSQL ---------------------------------------------------------------

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn postgresql_server() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    // These check floats and text; the typed versions are `db_types`'.
    if cfg!(any(feature = "db-decimal", feature = "db-datetime")) {
        println!(
            "postgresql_server: skipped (db-decimal / db-datetime change what it checks: see db_types)"
        );
        return;
    }
    let mut app = App::headless();
    let app = &mut app;
    let conn = server_connection(app, "PostgreSQLConnection", &env);
    transaction::connect(app, conn).unwrap();
    let pid = std::process::id();
    let (t, p, c, ty, en) = (
        format!("ccl_t_{pid}"),
        format!("ccl_p_{pid}"),
        format!("ccl_c_{pid}"),
        format!("ccl_types_{pid}"),
        format!("ccl_mood_{pid}"),
    );
    let drop = format!("DROP TABLE IF EXISTS {t}, {c}, {p}, {ty}; DROP TYPE IF EXISTS {en}");
    transaction::exec_sql(app, conn, &drop).unwrap();
    transaction::exec_sql(
        app,
        conn,
        &format!(
            "CREATE TABLE {t} (id serial PRIMARY KEY, name text NOT NULL, price numeric(10,2), ok boolean, note text DEFAULT 'n/a');
             CREATE TABLE {p} (id integer PRIMARY KEY, name varchar(40) NOT NULL);
             CREATE TABLE {c} (parent_id integer NOT NULL REFERENCES {p} (id) ON DELETE CASCADE, line_no smallint NOT NULL, label text UNIQUE, qty integer NOT NULL DEFAULT 1, PRIMARY KEY (parent_id, line_no));
             CREATE TYPE {en} AS ENUM ('sad', 'ok', 'happy');
             CREATE TABLE {ty} (id serial PRIMARY KEY, i2 smallint, i8 bigint, f4 real, num numeric(12,4), flag boolean, txt text, ch char(3), d date, tm time, tz timetz,
               ts timestamp, tstz timestamptz, iv interval, raw bytea, js json, jsb jsonb, uid uuid, mood {en}, ints integer[], money_col money);
             INSERT INTO {ty} (i2, i8, f4, num, flag, txt, ch, d, tm, tz, ts, tstz, iv, raw, js, jsb, uid, mood, ints, money_col) VALUES
               (-2, 9000000000, 1.5, 12345678.1234, true, 'héllo', 'abc', '2024-02-29', '13:45:30', '13:45:30+02', '2024-02-29 13:45:30.5', '2024-02-29 13:45:30+00',
                '1 day 02:00:00', '\\x00ff10', '{{\"a\": 1}}', '{{\"b\": [1, 2]}}', 'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11', 'happy', '{{1,2,3}}', 12.34);
             INSERT INTO {ty} DEFAULT VALUES"
        ),
    )
    .unwrap();
    crud(app, conn, "PostgreSQLTable", "PostgreSQLQuery", &t, false);
    transactions(
        app,
        conn,
        "PostgreSQLQuery",
        &t,
        &format!("INSERT INTO {t} (name) VALUES ('tx')"),
    );
    // Types, and a row of NULLs.
    let got = rows_of(
        app,
        "PostgreSQLQuery",
        conn,
        &format!(
            "SELECT i2, i8, f4, num, flag, txt, ch, d, tm, tz, ts, tstz, iv, raw, js, jsb, uid, mood, ints, money_col FROM {ty} ORDER BY id"
        ),
    );
    let want = vec![
        FieldValue::Integer(-2),
        FieldValue::Integer(9_000_000_000),
        FieldValue::Float(1.5),
        FieldValue::Float(12345678.1234),
        FieldValue::Boolean(true),
        text("héllo"),
        text("abc"),
        text("2024-02-29"),
        text("13:45:30"),
        text("13:45:30+02"),
        text("2024-02-29 13:45:30.5"),
        text("2024-02-29 13:45:30+00"),
        text("1 day 02:00:00"),
        FieldValue::Blob(vec![0, 255, 16]),
        text("{\"a\": 1}"),
        text("{\"b\": [1, 2]}"),
        text("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"),
        text("happy"),
        text("{1,2,3}"),
        FieldValue::Float(12.34),
    ];
    assert_eq!(got[0], want);
    assert!(
        got[1].iter().all(FieldValue::is_null),
        "NULLs: {:?}",
        got[1]
    );
    // Every type written back through a table (as text the server converts).
    let tt = table(app, "PostgreSQLTable", conn, &ty);
    db::apply(app, tt, DataOp::First).unwrap();
    for (f, v) in [
        ("d", text("2025-01-31")),
        ("uid", text("00000000-0000-0000-0000-000000000001")),
        ("mood", text("sad")),
        ("raw", FieldValue::Blob(vec![1, 2])),
        ("num", FieldValue::Float(0.5)),
        ("ints", text("{4,5}")),
        ("jsb", text("{\"c\": true}")),
    ] {
        db::set_value(app, tt, f, v).unwrap();
    }
    db::apply(app, tt, DataOp::Post).unwrap();
    let back = rows_of(
        app,
        "PostgreSQLQuery",
        conn,
        &format!("SELECT d, uid, mood, raw, num, ints, jsb FROM {ty} ORDER BY id LIMIT 1"),
    );
    assert_eq!(
        back[0],
        [
            text("2025-01-31"),
            text("00000000-0000-0000-0000-000000000001"),
            text("sad"),
            FieldValue::Blob(vec![1, 2]),
            FieldValue::Float(0.5),
            text("{4,5}"),
            text("{\"c\": true}")
        ]
    );
    app.destroy(tt);
    // Parameters: typed values, NULL, a master's field.
    let q = app.create::<ccl::db::postgres::PostgreSQLQuery>(None);
    app[q].connection = Some(conn);
    app[q].set_sql(vec![format!("SELECT name FROM {t} WHERE price >= :min OR (CAST(:n AS text) IS NULL AND name = :name) ORDER BY id")]);
    assert_eq!(app[q].params.len(), 3);
    app[q].param_by_name("min").set_value(2.0);
    app[q].param_by_name("name").set_value("tx");
    app.open_data_set(q.id()).unwrap();
    assert_eq!(records(app, q.id()), [vec![text("pen")], vec![text("tx")]]);
    // ExecSQL with parameters.
    let x = app.create::<ccl::db::postgres::PostgreSQLQuery>(None);
    app[x].connection = Some(conn);
    app[x].set_sql(vec![format!("UPDATE {t} SET price = price * :f")]);
    app[x].param_by_name("f").set_value(2);
    let n = app
        .with_taken_as::<ccl::db::postgres::PostgreSQLQuery, _>(x, |app, q| q.exec_sql(app))
        .unwrap()
        .unwrap();
    assert_eq!(n, 2);
    // Server errors carry their SQLSTATE.
    let e = transaction::exec_sql(
        app,
        conn,
        &format!("INSERT INTO {p} VALUES (1, 'a'); INSERT INTO {p} VALUES (1, 'b')"),
    )
    .unwrap_err();
    assert!(e.contains("23505"), "{e}");
    let e = query(
        app,
        "PostgreSQLQuery",
        conn,
        "SELECT * FROM no_such_table_here",
    )
    .unwrap_err();
    assert!(
        e.contains("42P01") && e.contains("no_such_table_here"),
        "{e}"
    );
    // The schema: tables, keys, relationships, indexes.
    let s = schema::of_connection(app, conn).unwrap();
    check_relationships(&s, &p, &c);
    let tinfo = s.table(&t).unwrap();
    assert_eq!(tinfo.schema, "public");
    let id = tinfo.column("id").unwrap();
    assert!(id.auto_increment && !id.nullable && id.kind == FieldKind::Integer);
    assert_eq!(tinfo.column("price").unwrap().data_type, "numeric(10,2)");
    // A float, or with `db-decimal` an exact decimal: a number that is no integer.
    let price = tinfo.column("price").unwrap().kind;
    assert!(
        price.is_numeric() && price != FieldKind::Integer,
        "{price:?}"
    );
    assert!(
        s.table(&ty)
            .unwrap()
            .column("mood")
            .is_some_and(|m| m.kind == FieldKind::Text && m.data_type == en)
    );
    assert!(
        tinfo
            .indexes
            .iter()
            .any(|i| i.primary && i.columns == ["id"])
    );
    let dbs = schema::list(app, conn, "databases").unwrap();
    assert!(
        dbs.iter()
            .any(|d| d == setting(&settings(&env), &["dbname", "database"])),
        "{dbs:?}"
    );
    transaction::exec_sql(app, conn, &drop).unwrap();
    println!(
        "postgresql_server: passed against {}",
        setting(&settings(&env), &["host"])
    );
}

// ---- MySQL / MariaDB ------------------------------------------------------------

#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn mysql_server() {
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    // These check floats and text; the typed versions are `db_types`'.
    if cfg!(any(feature = "db-decimal", feature = "db-datetime")) {
        println!(
            "mysql_server: skipped (db-decimal / db-datetime change what it checks: see db_types)"
        );
        return;
    }
    let mut app = App::headless();
    let app = &mut app;
    let conn = server_connection(app, "MySQLConnection", &env);
    transaction::connect(app, conn).unwrap();
    let pid = std::process::id();
    let (t, p, c, ty) = (
        format!("ccl_t_{pid}"),
        format!("ccl_p_{pid}"),
        format!("ccl_c_{pid}"),
        format!("ccl_types_{pid}"),
    );
    let drop = format!("DROP TABLE IF EXISTS {t}, {c}, {p}, {ty}");
    transaction::exec_sql(app, conn, &drop).unwrap();
    transaction::exec_sql(
        app,
        conn,
        &format!(
            "CREATE TABLE {t} (id int AUTO_INCREMENT PRIMARY KEY, name varchar(40) NOT NULL, price decimal(10,2), ok tinyint(1), note varchar(40) DEFAULT 'n/a') ENGINE=InnoDB;
             CREATE TABLE {p} (id int PRIMARY KEY, name varchar(40) NOT NULL) ENGINE=InnoDB;
             CREATE TABLE {c} (parent_id int NOT NULL, line_no smallint NOT NULL, label varchar(40) NULL UNIQUE, qty int NOT NULL DEFAULT 1, PRIMARY KEY (parent_id, line_no),
               CONSTRAINT fk_{c} FOREIGN KEY (parent_id) REFERENCES {p} (id) ON DELETE CASCADE) ENGINE=InnoDB;
             CREATE TABLE {ty} (id int AUTO_INCREMENT PRIMARY KEY, i1 tinyint, i8 bigint, u8 bigint unsigned, f4 float, f8 double, num decimal(12,4), flag tinyint(1), b1 bit(1),
               txt text, ch char(3), d date, tm time, dt datetime(3), ts timestamp NULL, y year, raw blob, js json, st enum('new','paid'), sets set('a','b','c'));
             INSERT INTO {ty} (i1, i8, u8, f4, f8, num, flag, b1, txt, ch, d, tm, dt, ts, y, raw, js, st, sets) VALUES
               (-1, 9000000000, 18000000000000000000, 1.5, 2.25, 12345678.1234, 1, b'1', 'héllo', 'abc', '2024-02-29', '-30:15:00', '2024-02-29 13:45:30.500', '2024-02-29 13:45:30', 2024, x'00ff10', '{{\"a\": 1}}', 'paid', 'a,c');
             INSERT INTO {ty} () VALUES ()"
        ),
    )
    .unwrap();
    crud(app, conn, "MySQLTable", "MySQLQuery", &t, false);
    transactions(
        app,
        conn,
        "MySQLQuery",
        &t,
        &format!("INSERT INTO {t} (name) VALUES ('tx')"),
    );
    // Types through the text protocol (no parameters) and the binary one.
    let want = vec![
        FieldValue::Integer(-1),
        FieldValue::Integer(9_000_000_000),
        // Beyond i64: every digit, as text (this build has no decimals).
        text("18000000000000000000"),
        FieldValue::Float(1.5),
        FieldValue::Float(2.25),
        FieldValue::Float(12345678.1234),
        FieldValue::Boolean(true),
        FieldValue::Boolean(true),
        text("héllo"),
        text("abc"),
        text("2024-02-29"),
        text("-30:15:00"),
        text("2024-02-29 13:45:30.5"),
        text("2024-02-29 13:45:30"),
        FieldValue::Integer(2024),
        FieldValue::Blob(vec![0, 255, 16]),
        text("{\"a\": 1}"),
        text("paid"),
        text("a,c"),
    ];
    let cols = "i1, i8, u8, f4, f8, num, flag, b1, txt, ch, d, tm, dt, ts, y, raw, js, st, sets";
    let got = rows_of(
        app,
        "MySQLQuery",
        conn,
        &format!("SELECT {cols} FROM {ty} ORDER BY id"),
    );
    assert_eq!(got[0], want, "text protocol");
    assert!(
        got[1].iter().all(FieldValue::is_null),
        "NULLs: {:?}",
        got[1]
    );
    let q = app.create::<ccl::db::mysql::MySQLQuery>(None);
    app[q].connection = Some(conn);
    app[q].set_sql(vec![format!(
        "SELECT {cols} FROM {ty} WHERE id >= :first ORDER BY id"
    )]);
    app[q].param_by_name("first").set_value(1);
    app.open_data_set(q.id()).unwrap();
    let got = records(app, q.id());
    assert_eq!(got[0], want, "binary protocol");
    assert!(got[1].iter().all(FieldValue::is_null));
    // Parameters with text and NULL.
    let q2 = app.create::<ccl::db::mysql::MySQLQuery>(None);
    app[q2].connection = Some(conn);
    app[q2].set_sql(vec![format!(
        "SELECT name FROM {t} WHERE price >= :min OR (:n IS NULL AND name = :name) ORDER BY id"
    )]);
    app[q2].param_by_name("min").set_value(2.0);
    app[q2].param_by_name("name").set_value("tx");
    app.open_data_set(q2.id()).unwrap();
    assert_eq!(records(app, q2.id()), [vec![text("pen")], vec![text("tx")]]);
    let e = transaction::exec_sql(
        app,
        conn,
        &format!("INSERT INTO {p} VALUES (1, 'a'); INSERT INTO {p} VALUES (1, 'b')"),
    )
    .unwrap_err();
    assert!(e.contains("1062") && e.contains("23000"), "{e}");
    let s = schema::of_connection(app, conn).unwrap();
    check_relationships(&s, &p, &c);
    let tinfo = s.table(&t).unwrap();
    assert!(tinfo.column("id").is_some_and(|c| c.auto_increment));
    assert_eq!(tinfo.column("ok").unwrap().kind, FieldKind::Boolean);
    assert_eq!(
        tinfo
            .column("note")
            .unwrap()
            .default
            .as_deref()
            .map(|d| d.trim_matches('\'')),
        Some("n/a")
    );
    assert!(
        tinfo
            .indexes
            .iter()
            .any(|i| i.primary && i.columns == ["id"])
    );
    let dbs = schema::list(app, conn, "databases").unwrap();
    assert!(
        dbs.iter()
            .any(|d| d == setting(&settings(&env), &["dbname", "database"])),
        "{dbs:?}"
    );
    transaction::exec_sql(app, conn, &drop).unwrap();
    println!(
        "mysql_server: passed against {}",
        setting(&settings(&env), &["host"])
    );
}

// ---- ODBC ------------------------------------------------------------------------

fn odbc_connection(app: &mut App, cs: &str) -> ComponentId {
    let c = app.create::<ccl::db::odbc::ODBCConnection>(None);
    app[c].set_connection_string(cs);
    c.id()
}

#[test]
#[ignore = "needs CCL_TEST_ODBC"]
fn odbc_data_sources() {
    let env = std::env::var("CCL_TEST_ODBC").expect("CCL_TEST_ODBC is not set");
    // These check floats and text; the typed versions are `db_types`'.
    if cfg!(any(feature = "db-decimal", feature = "db-datetime")) {
        println!(
            "odbc_data_sources: skipped (db-decimal / db-datetime change what it checks: see db_types)"
        );
        return;
    }
    for cs in env.split("||").map(str::trim).filter(|s| !s.is_empty()) {
        let mut app = App::headless();
        let app = &mut app;
        let conn = odbc_connection(app, cs);
        transaction::connect(app, conn).unwrap_or_else(|e| panic!("connecting: {e}"));
        let pid = std::process::id();
        let (t, p, c) = (
            format!("ccl_ot_{pid}"),
            format!("ccl_op_{pid}"),
            format!("ccl_oc_{pid}"),
        );
        for x in [&c, &p, &t] {
            let _ = transaction::exec_sql(app, conn, &format!("DROP TABLE {x}"));
        }
        // Standard SQL every server takes.
        transaction::exec_sql(
            app,
            conn,
            &format!(
                "CREATE TABLE {t} (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(40) NOT NULL, price DECIMAL(10,2), ok SMALLINT, note VARCHAR(40) DEFAULT 'n/a');
                 CREATE TABLE {p} (id INTEGER NOT NULL PRIMARY KEY, name VARCHAR(40) NOT NULL);
                 CREATE TABLE {c} (parent_id INTEGER NOT NULL, line_no SMALLINT NOT NULL, label VARCHAR(40) UNIQUE, qty INTEGER DEFAULT 1 NOT NULL,
                   PRIMARY KEY (parent_id, line_no), FOREIGN KEY (parent_id) REFERENCES {p} (id) ON DELETE CASCADE)"
            ),
        )
        .unwrap();
        // ODBC has no boolean everywhere: `ok` is a SMALLINT here.
        let tb = table(app, "ODBCTable", conn, &t);
        assert!(
            db::data_set(app, tb).unwrap().can_modify(),
            "the driver reports the primary key"
        );
        for (id, n, price) in [(1, "pen", Some(1.5)), (2, "ink", None)] {
            db::apply(app, tb, DataOp::Append).unwrap();
            db::set_value(app, tb, "id", FieldValue::Integer(id)).unwrap();
            db::set_value(app, tb, "name", text(n)).unwrap();
            db::set_value(
                app,
                tb,
                "price",
                price.map_or(FieldValue::Null, FieldValue::Float),
            )
            .unwrap();
            db::apply(app, tb, DataOp::Post).unwrap_or_else(|e| panic!("insert: {e}"));
            assert_eq!(
                db::data_set(app, tb).unwrap().get("note"),
                text("n/a"),
                "read back by key"
            );
        }
        db::apply(app, tb, DataOp::First).unwrap();
        db::set_value(app, tb, "price", FieldValue::Float(2.5)).unwrap();
        db::set_value(app, tb, "ok", FieldValue::Integer(1)).unwrap();
        db::apply(app, tb, DataOp::Post).unwrap();
        let got = rows_of(
            app,
            "ODBCQuery",
            conn,
            &format!("SELECT id, name, price, ok FROM {t} ORDER BY id"),
        );
        assert_eq!(
            got,
            [
                vec![
                    FieldValue::Integer(1),
                    text("pen"),
                    FieldValue::Float(2.5),
                    FieldValue::Integer(1)
                ],
                vec![
                    FieldValue::Integer(2),
                    text("ink"),
                    FieldValue::Null,
                    FieldValue::Null
                ]
            ]
        );
        db::apply(app, tb, DataOp::Last).unwrap();
        db::apply(app, tb, DataOp::Delete).unwrap();
        assert_eq!(count(app, "ODBCQuery", conn, &t), 1);
        // Parameters.
        let q = app.create::<ccl::db::odbc::ODBCQuery>(None);
        app[q].connection = Some(conn);
        app[q].set_sql(vec![format!(
            "SELECT name FROM {t} WHERE price > :min AND name = :name"
        )]);
        app[q].param_by_name("min").set_value(1.0);
        app[q].param_by_name("name").set_value("pen");
        app.open_data_set(q.id()).unwrap();
        assert_eq!(records(app, q.id()), [vec![text("pen")]]);
        transactions(
            app,
            conn,
            "ODBCQuery",
            &t,
            &format!("INSERT INTO {t} (id, name) VALUES (9, 'tx')"),
        );
        let e = transaction::exec_sql(
            app,
            conn,
            &format!("INSERT INTO {t} (id, name) VALUES (9, 'again')"),
        )
        .unwrap_err();
        assert!(e.contains("23"), "the SQLSTATE of a key violation: {e}");
        let s = schema::of_connection(app, conn).unwrap();
        check_keys(&s, &p, &c, true, false);
        assert!(
            s.table(&t)
                .unwrap()
                .column("price")
                .is_some_and(|c| c.kind.is_numeric() && c.kind != FieldKind::Integer && c.nullable)
        );
        for x in [&c, &p, &t] {
            transaction::exec_sql(app, conn, &format!("DROP TABLE {x}")).unwrap();
        }
        println!(
            "odbc_data_sources: passed for {}",
            cs.split(';')
                .find(|kv| !kv.to_ascii_uppercase().starts_with("PWD"))
                .unwrap_or("")
        );
    }
}

/// Windows' Access Text driver reads a folder of CSV files: ODBC with no
/// server.
#[test]
#[cfg(windows)]
#[ignore = "external: the Microsoft Access Text ODBC driver"]
fn odbc_text_driver_on_windows() {
    const DRIVER: &str = "Microsoft Access Text Driver (*.txt, *.csv)";
    let app = &mut App::headless();
    let drivers = ccl::db::engine::list("odbc", &[], "drivers").unwrap();
    assert!(
        drivers.iter().any(|d| d == DRIVER),
        "no {DRIVER}; drivers: {drivers:?}"
    );
    let dir = std::env::temp_dir().join(format!("ccl_odbc_text_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("people.csv"),
        "name,age\nAda,36\nAlan,41\nGrace,85\n",
    )
    .unwrap();
    let conn = odbc_connection(app, &format!("Driver={{{DRIVER}}};DBQ={}", dir.display()));
    transaction::connect(app, conn).unwrap();
    let q = app.create::<ccl::db::odbc::ODBCQuery>(None);
    app[q].connection = Some(conn);
    app[q].set_sql(vec![
        "SELECT name, age FROM people.csv WHERE age > :min ORDER BY age".into(),
    ]);
    app[q].param_by_name("min").set_value(40);
    app.open_data_set(q.id()).unwrap();
    assert_eq!(
        records(app, q.id()),
        [
            vec![text("Alan"), FieldValue::Integer(41)],
            vec![text("Grace"), FieldValue::Integer(85)]
        ]
    );
    let s = schema::of_connection(app, conn).unwrap();
    let t = s
        .tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case("people.csv"))
        .unwrap_or_else(|| panic!("{:?}", s.tables));
    assert_eq!(
        t.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["name", "age"]
    );
    app.destroy(q);
    transaction::disconnect(app, conn).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_connections_hide_their_passwords() {
    let mut app = App::headless();
    let c = app.create::<ccl::db::postgres::PostgreSQLConnection>(None);
    app[c].set_password("s3cret-value");
    app[c].set_host_name("localhost");
    assert!(
        !format!("{:?}", app[c]).contains("s3cret"),
        "Debug shows no password"
    );
    let m = app.create::<ccl::db::mysql::MySQLConnection>(None);
    app[m].set_password("s3cret-value");
    assert!(!format!("{:?}", app[m]).contains("s3cret"));
    // Connecting to nothing fails with a message naming the place, not the password.
    app[m].set_host_name("127.0.0.1");
    app[m].set_port(1);
    app[m].connect_timeout = 2;
    let e = transaction::connect(&mut app, m.id()).unwrap_err();
    assert!(e.contains("127.0.0.1:1") && !e.contains("s3cret"), "{e}");
    let rfm = "object Db: PostgreSQLConnection\n  HostName = 'db.example'\n  Port = 6543\n  DatabaseName = 'shop'\n  UserName = 'app'\n  PasswordEnv = 'SHOP_DB_PASSWORD'\n  SslMode = smRequire\nend\n";
    let id = ccl::rfm::load(&mut app, rfm).unwrap().root.unwrap();
    let pg = app
        .get::<ccl::db::postgres::PostgreSQLConnection>(id)
        .unwrap();
    assert_eq!(
        (
            pg.host_name.as_str(),
            pg.port,
            pg.database_name.as_str(),
            pg.password_env.as_str(),
            pg.ssl_mode
        ),
        (
            "db.example",
            6543,
            "shop",
            "SHOP_DB_PASSWORD",
            ccl::db::server::SslMode::Require
        )
    );
}

/// What the driver shows of each value is what PostgreSQL itself writes, and what it reads back.
#[test]
#[ignore = "needs CCL_TEST_PG"]
fn postgresql_values_are_shown_as_the_server_writes_them() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    let mut app = App::headless();
    let app = &mut app;
    let conn = server_connection(app, "PostgreSQLConnection", &env);
    transaction::connect(app, conn).unwrap();
    let ty = format!("zz_pair_{}", std::process::id());
    transaction::exec_sql(
        app,
        conn,
        &format!(
            "DROP TYPE IF EXISTS {ty} CASCADE; CREATE TYPE {ty} AS (n integer, t text); \
             DROP TYPE IF EXISTS {ty}_o; CREATE TYPE {ty}_o AS (k integer, p {ty})"
        ),
    )
    .unwrap();
    let pair = [
        format!("ROW(1, 'a \"b\", c\\')::{ty}"),
        format!("ROW(NULL, '')::{ty}"),
        format!("ARRAY[ROW(1, 'x y')::{ty}]"),
        format!("ROW(2, ROW(1, 'in (side)'))::{ty}_o"),
    ];
    let values = [
        "0.1::float4",
        "int4range(1, 10)",
        "int8range(NULL, 5)",
        "numrange(1.5, 2.50, '(]')",
        "'empty'::int4range",
        "daterange('2024-01-01', NULL)",
        "tsrange('2024-01-01', '2024-02-01 10:30')",
        "ARRAY[int4range(1, 3), NULL]",
        "'{[1,3), [5,9)}'::int4multirange",
        "ROW(1, true, NULL, 2.5)",
        "'08:00:2b:01:02:03'::macaddr",
        "'08:00:2b:01:02:03:04:05'::macaddr8",
        "to_tsvector('simple', 'a fat cat sat on a mat')",
        "setweight('it''s:3 b\\\\c:1,2'::tsvector, 'B')",
        "'(1.5,-2)'::point",
        "'[(1,2),(3,4)]'::lseg",
        "'((1,2),(3,4))'::box",
        "'((1,2),(3,4))'::path",
        "'[(1,2),(3,4)]'::path",
        "'((0,0),(1,0),(1,1))'::polygon",
        "'<(1,2),3.25>'::circle",
        "'{1,-1,0}'::line",
        "ARRAY['((1,1),(0,0))'::box, '((2,2),(1,1))'::box]",
        "ARRAY['(1,2)'::point]",
    ];
    for v in values.into_iter().chain(pair.iter().map(String::as_str)) {
        let r = rows_of(
            app,
            "PostgreSQLQuery",
            conn,
            &format!("SELECT {v}, ({v})::text"),
        );
        assert_eq!(r[0][0].display(), r[0][1].display(), "{v}");
    }
    transaction::exec_sql(app, conn, &format!("DROP TYPE {ty}_o; DROP TYPE {ty}")).unwrap();
}

/// Moves `rows` records into a table in a schema of its own, with values of every kind.
fn batch_move(app: &mut App, conn: ComponentId, qclass: &str, schema: &str, engine: &str) {
    use ccl::db::batchmove::{self, BatchMove, BatchMoveMode, ReaderKind, WriterKind};
    let table = format!("{schema}.zz_moved");
    let (blob, stamp) = match engine {
        "mysql" => ("varbinary(10)", "datetime"),
        _ => ("bytea", "timestamp"),
    };
    transaction::exec_sql(app, conn, &format!("DROP TABLE IF EXISTS {table}")).unwrap();
    transaction::exec_sql(
        app,
        conn,
        &format!(
            "CREATE TABLE {table} (id integer PRIMARY KEY, name varchar(40) NOT NULL, ok boolean, \
             raw {blob}, price numeric(10,2), at {stamp}, big bigint)"
        ),
    )
    .unwrap();
    let source = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[source].set_database_name(":memory:");
    transaction::exec_sql(
        app,
        source.id(),
        "CREATE TABLE s (id integer, name text, ok boolean, raw blob, price real, at text, big integer);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250)
         INSERT INTO s SELECT i, 'it''s :p0 \\ ' || i, i % 2, x'00ff10', i + 0.25, '2024-02-29 13:45:30', 9000000000 + i FROM n;
         UPDATE s SET ok = NULL, raw = NULL, price = NULL, at = NULL, big = NULL WHERE id = 7;
         UPDATE s SET name = NULL WHERE id IN (120, 121)",
    )
    .unwrap();
    let mv = app.create::<BatchMove>(None);
    app[mv].reader = ReaderKind::Sql;
    app[mv].source_connection = Some(source.id());
    app[mv].source_sql = vec!["SELECT * FROM s ORDER BY id".into()];
    app[mv].writer = WriterKind::Sql;
    app[mv].dest_connection = Some(conn);
    app[mv].dest_table_name = table.clone();
    app[mv].key_fields = "id".into();
    let moved = |app: &mut App, mode: BatchMoveMode, max_errors: i32| {
        app[mv].mode = mode;
        app[mv].max_errors = max_errors;
        batchmove::execute(app, mv.id())
    };
    let count = |app: &mut App| {
        let r = rows_of(app, qclass, conn, &format!("SELECT count(*) FROM {table}"));
        r[0][0].as_integer()
    };
    assert!(
        moved(app, BatchMoveMode::Append, 0)
            .unwrap_err()
            .contains("record 120")
    );
    assert_eq!((app[mv].counts.inserted, count(app)), (0, 0));
    let c = moved(app, BatchMoveMode::EmptyAppend, -1).unwrap();
    assert_eq!((c.read, c.inserted, c.errors), (250, 248, 2));
    assert_eq!(count(app), 248);
    let sql = format!("SELECT name, ok, raw, at, big FROM {table} WHERE id IN (7, 8) ORDER BY id");
    let r = rows_of(app, qclass, conn, &sql);
    assert_eq!(r[0][0], text("it's :p0 \\ 7"));
    assert!(r[0][1..].iter().all(FieldValue::is_null), "{r:?}");
    assert_eq!(r[1][2], FieldValue::Blob(vec![0, 255, 16]));
    assert_eq!(r[1][3].display(), "2024-02-29 13:45:30");
    assert_eq!(r[1][4].as_integer(), 9_000_000_008);
    transaction::exec_sql(app, source.id(), "DELETE FROM s WHERE id IN (120, 121)").unwrap();
    assert_eq!(
        moved(app, BatchMoveMode::AppendUpdate, 0).unwrap().updated,
        248
    );
    assert_eq!(moved(app, BatchMoveMode::Delete, 0).unwrap().deleted, 248);
    assert_eq!(count(app), 0);
    transaction::exec_sql(app, conn, &format!("DROP TABLE {table}")).unwrap();
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn batch_moves_into_postgresql() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    let mut app = App::headless();
    let conn = server_connection(&mut app, "PostgreSQLConnection", &env);
    batch_move(&mut app, conn, "PostgreSQLQuery", "public", "postgres");
}

#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn batch_moves_into_mysql() {
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    let mut app = App::headless();
    let conn = server_connection(&mut app, "MySQLConnection", &env);
    batch_move(&mut app, conn, "MySQLQuery", "ccl_test", "mysql");
}

/// Through a PostgreSQL driver (the first of `CCL_TEST_ODBC`).
#[test]
#[ignore = "needs CCL_TEST_ODBC"]
fn batch_moves_bind_their_values_through_odbc() {
    let env = std::env::var("CCL_TEST_ODBC").expect("CCL_TEST_ODBC is not set");
    let mut app = App::headless();
    let conn = odbc_connection(&mut app, env.split("||").next().unwrap().trim());
    transaction::exec_sql(&mut app, conn, "DROP TABLE IF EXISTS public.zz_odbc").unwrap();
    transaction::exec_sql(
        &mut app,
        conn,
        "CREATE TABLE public.zz_odbc (id integer PRIMARY KEY, name text, ok boolean, raw bytea)",
    )
    .unwrap();
    use ccl::db::batchmove::{self, BatchMove, ReaderKind, WriterKind};
    let source = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[source].set_database_name(":memory:");
    let mv = app.create::<BatchMove>(None);
    app[mv].reader = ReaderKind::Sql;
    app[mv].source_connection = Some(source.id());
    app[mv].source_sql = vec![
        "SELECT 1 AS id, 'it''s :p0 \\' AS name, x'00ff10' AS raw UNION ALL SELECT 2, NULL, NULL"
            .into(),
    ];
    app[mv].writer = WriterKind::Sql;
    app[mv].dest_connection = Some(conn);
    app[mv].dest_table_name = "public.zz_odbc".into();
    assert_eq!(batchmove::execute(&mut app, mv.id()).unwrap().inserted, 2);
    let r = rows_of(
        &mut app,
        "ODBCQuery",
        conn,
        "SELECT name, raw FROM public.zz_odbc ORDER BY id",
    );
    assert_eq!(
        r[0],
        [text("it's :p0 \\"), FieldValue::Blob(vec![0, 255, 16])]
    );
    assert!(r[1].iter().all(FieldValue::is_null), "{r:?}");
    transaction::exec_sql(&mut app, conn, "DROP TABLE public.zz_odbc").unwrap();
}

/// A statement with `;` inside, through ODBC: as it is, also with another terminator.
#[test]
#[ignore = "needs CCL_TEST_ODBC"]
fn scripts_through_odbc_run_statement_by_statement() {
    let env = std::env::var("CCL_TEST_ODBC").expect("CCL_TEST_ODBC is not set");
    let mut app = App::headless();
    let app = &mut app;
    let conn = odbc_connection(app, env.split("||").next().unwrap().trim());
    let script = app.create::<transaction::SQLScript>(None);
    let run = |app: &mut App, terminator: &str, lines: &[&str]| {
        app.with_taken_as::<transaction::SQLScript, _>(script, |app, s| {
            s.data_base = Some(conn);
            s.terminator = terminator.into();
            s.script = lines.iter().map(|l| l.to_string()).collect();
            s.execute(app)
        })
        .unwrap()
        .unwrap()
    };
    run(
        app,
        ";",
        &[
            "DROP TABLE IF EXISTS zz_s; CREATE TABLE zz_s (a integer); /* a; comment */",
            "DROP FUNCTION IF EXISTS zz_f();",
            "CREATE FUNCTION zz_f() RETURNS integer LANGUAGE sql",
            "BEGIN ATOMIC SELECT 1; SELECT 2; END;",
            "INSERT INTO zz_s VALUES (zz_f())",
        ],
    );
    run(
        app,
        "GO",
        &[
            "CREATE RULE zz_r AS ON DELETE TO zz_s DO INSTEAD",
            "(INSERT INTO zz_s VALUES (10); INSERT INTO zz_s VALUES (11))",
            "GO",
            "DELETE FROM zz_s",
        ],
    );
    let r = rows_of(app, "ODBCQuery", conn, "SELECT a FROM zz_s ORDER BY a");
    assert_eq!(r, [[2.into()], [10.into()], [11.into()]]);
    run(app, ";", &["DROP TABLE zz_s; DROP FUNCTION zz_f()"]);
}

/// `CmdExecTimeout` also holds on a connection that comes back from the pool (its session is
/// reset there).
#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn a_mysql_connection_of_the_pool_keeps_its_time_limit() {
    let env = std::env::var("CCL_TEST_MYSQL").expect("CCL_TEST_MYSQL is not set");
    let mut app = App::headless();
    let app = &mut app;
    let conn = server_connection(app, "MySQLConnection", &env);
    {
        let c = app
            .get_mut::<ccl::db::mysql::MySQLConnection>(conn)
            .unwrap();
        c.conn_mut().pooled = true;
        c.conn_mut().cmd_exec_timeout = 1500;
    }
    let mut connections = Vec::new();
    for _ in 0..2 {
        transaction::connect(app, conn).unwrap();
        let r = rows_of(
            app,
            "MySQLQuery",
            conn,
            "SELECT @@SESSION.max_execution_time, CONNECTION_ID()",
        );
        assert_eq!(r[0][0].as_integer(), 1500);
        connections.push(r[0][1].clone());
        transaction::disconnect(app, conn).unwrap();
    }
    assert_eq!(connections[0], connections[1], "the pool's");
}
