//! The IDE's database tools against real PostgreSQL and MySQL servers:
//! the schema reader on a real catalog (keys, views, indexes), the table
//! designer's DDL created, altered, reversed and rolled back on the
//! server, a schema compared and migrated between two databases, the SQL
//! editor's EXPLAIN in each engine's format, `sqltools` completion and
//! inspections on the server's catalog, and the Harbor Foods sample scripts
//! (never run before these tests) loaded statement by statement.
//!
//! They run when `CCL_TEST_PG` / `CCL_TEST_MYSQL` name a server
//! (`host=... port=... dbname=... user=... password=...`) holding the shop
//! of `crates/final-forge/tests/fixtures/shop-*.sql` (`~/tools/dbservers.sh seed`); unset,
//! the tests are ignored (`--run-ignored`) and fail at once.  The user needs the right to create databases.

use ccl::db::schema::{Schema, TableKind};
use ccl::prelude::*;
use final_forge::designer::dbmodule::{ConnectionSpec, DbEngine};
use final_forge::designer::ide::features::demodb::{Flavor, split_script};
use final_forge::sqlrun::run::{self, Outcome};
use final_forge::sqltools::ddl::{self, ColumnDef, ForeignKeyDef, IndexDef, Match, TableDef};
use final_forge::sqltools::dialect::Dialect;
use final_forge::sqltools::resolve::Catalog;
use final_forge::sqltools::{complete, inspect, schemadiff};

struct Server {
    var: &'static str,
    engine: DbEngine,
    dialect: Dialect,
    flavor: Flavor,
    spec: ConnectionSpec,
}

fn pairs(env: &str) -> Vec<(String, String)> {
    env.split_whitespace()
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn spec_of(engine: DbEngine, env: &str, database: Option<&str>) -> ConnectionSpec {
    let s = pairs(env);
    let get = |k: &[&str]| {
        s.iter()
            .find(|(n, _)| k.contains(&n.as_str()))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    ConnectionSpec {
        engine,
        host: get(&["host"]),
        port: get(&["port"]).parse().unwrap_or(0),
        database: database
            .map(str::to_string)
            .unwrap_or_else(|| get(&["dbname", "database"])),
        user: get(&["user"]),
        password: get(&["password"]),
        ssl_mode: "smDisable".into(),
        ..Default::default()
    }
}

/// The servers named by the environment.
fn servers() -> Vec<Server> {
    let mut v = Vec::new();
    for (var, engine, dialect, flavor) in [
        (
            "CCL_TEST_PG",
            DbEngine::Postgres,
            Dialect::Postgres,
            Flavor::Postgres,
        ),
        (
            "CCL_TEST_MYSQL",
            DbEngine::MySql,
            Dialect::MySql,
            Flavor::MySql,
        ),
    ] {
        if let Ok(env) = std::env::var(var) {
            v.push(Server {
                var,
                engine,
                dialect,
                flavor,
                spec: spec_of(engine, &env, None),
            });
        }
    }
    assert!(!v.is_empty(), "set CCL_TEST_PG and/or CCL_TEST_MYSQL");
    v
}

fn connect(app: &mut App, spec: &ConnectionSpec) -> ComponentId {
    run::connect(app, spec, false).unwrap_or_else(|e| panic!("connecting: {e}"))
}

fn exec(app: &mut App, conn: ComponentId, sql: &str) -> Result<usize, String> {
    ccl::db::transaction::exec_sql(app, conn, sql)
}

/// The rows of `sql` as text.
fn rows(app: &mut App, conn: ComponentId, engine: DbEngine, sql: &str) -> Vec<Vec<String>> {
    match run::run_statement(app, conn, engine, sql, 1000, 0)
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
    {
        Outcome::Rows(r) => r
            .rows
            .iter()
            .map(|row| row.iter().map(|c| c.text.clone()).collect())
            .collect(),
        Outcome::Done { .. } => Vec::new(),
    }
}

fn one(app: &mut App, conn: ComponentId, engine: DbEngine, sql: &str) -> String {
    rows(app, conn, engine, sql)
        .first()
        .and_then(|r| r.first())
        .cloned()
        .unwrap_or_default()
}

fn table<'a>(s: &'a Schema, var: &str, name: &str) -> &'a ccl::db::schema::TableInfo {
    s.tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| {
            panic!(
                "{var}: no table {name} in {:?}",
                s.tables
                    .iter()
                    .map(|t| t.qualified_name())
                    .collect::<Vec<_>>()
            )
        })
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn the_shop_is_read_with_its_keys_indexes_and_views() {
    final_forge::register_languages();
    for s in servers() {
        let mut app = App::headless();
        let schema = s.spec.schema(&mut app).unwrap();
        let v = s.var;
        let items = table(&schema, v, "order_items");
        assert_eq!(
            items.primary_key,
            ["order_id", "line_no"],
            "{v}: the composite key, in key order"
        );
        assert!(
            items.foreign_keys.iter().any(|f| f.ref_table == "orders"
                && f.columns == ["order_id"]
                && f.ref_columns == ["id"]
                && f.on_delete.eq_ignore_ascii_case("CASCADE")),
            "{v}: {:?}",
            items.foreign_keys
        );
        assert!(
            items
                .foreign_keys
                .iter()
                .any(|f| f.ref_table == "products" && f.columns == ["product_id"]),
            "{v}"
        );
        let cats = table(&schema, v, "categories");
        assert!(
            cats.foreign_keys.iter().any(|f| f.ref_table == "categories"
                && f.columns == ["parent_id"]
                && f.on_delete.eq_ignore_ascii_case("SET NULL")),
            "{v}: the self-reference {:?}",
            cats.foreign_keys
        );
        assert_eq!(
            table(&schema, v, "order_totals").kind,
            TableKind::View,
            "{v}"
        );
        assert!(
            table(&schema, v, "customers")
                .indexes
                .iter()
                .any(|i| i.unique && i.columns == ["email"]),
            "{v}: {:?}",
            table(&schema, v, "customers").indexes
        );
        let price = table(&schema, v, "products").column("price").unwrap();
        assert!(
            price.data_type.to_ascii_lowercase().contains("numeric")
                || price.data_type.to_ascii_lowercase().contains("decimal"),
            "{v}: {}",
            price.data_type
        );
        assert!(
            !price.nullable && price.default.is_some(),
            "{v}: NOT NULL DEFAULT 0"
        );
        let status = table(&schema, v, "orders")
            .column("status")
            .unwrap()
            .default
            .clone()
            .unwrap_or_default();
        assert!(
            status.starts_with("'new'"),
            "{v}: a string default is read as SQL: {status}"
        );
        println!(
            "{v}: the shop's schema read ({} tables and views)",
            schema.tables.len()
        );
    }
}

/// A table for the designer tests, named for this run.
fn designed(name: &str) -> TableDef {
    let mut t = TableDef::new(name);
    let mut id = ColumnDef::new("id", "integer");
    id.nullable = false;
    id.auto_increment = true;
    let mut label = ColumnDef::new("label", "varchar(40)");
    label.nullable = false;
    let mut qty = ColumnDef::new("qty", "integer");
    qty.default = Some("0".into());
    let customer = ColumnDef::new("customer_id", "integer");
    t.columns = vec![id, label, qty, customer];
    t.primary_key = vec!["id".into()];
    t.indexes = vec![IndexDef {
        name: format!("{name}_label_ux"),
        columns: vec!["label".into()],
        unique: true,
        ..Default::default()
    }];
    t.foreign_keys = vec![ForeignKeyDef {
        name: format!("{name}_cust_fk"),
        columns: vec!["customer_id".into()],
        ref_table: "customers".into(),
        ref_columns: vec!["id".into()],
        on_delete: "SET NULL".into(),
        ..Default::default()
    }];
    t
}

/// MySQL makes an index of its own for a foreign key (named like the key): not part of the design.
fn real_changes(table: &str, changes: Vec<ddl::Change>) -> Vec<ddl::Change> {
    changes.into_iter().filter(|c| !matches!(c, ddl::Change::DropIndex { index, .. } if index.name == format!("{table}_cust_fk"))).collect()
}

fn read_back(app: &mut App, spec: &ConnectionSpec, name: &str) -> Option<TableDef> {
    let schema = spec.schema(app).unwrap();
    ddl::defs_of(&schema)
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn the_table_designers_ddl_creates_alters_and_reverses_on_the_server() {
    final_forge::register_languages();
    for s in servers() {
        let (v, d) = (s.var, s.dialect);
        let mut app = App::headless();
        let conn = connect(&mut app, &s.spec);
        let name = format!("zz_dd_{}", std::process::id());
        let _ = exec(&mut app, conn, &ddl::drop_table(d, &name));
        // Create: the statements the designer writes.
        let t = designed(&name);
        for stmt in ddl::create_table(d, &t) {
            exec(&mut app, conn, &stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let made = read_back(&mut app, &s.spec, &name)
            .unwrap_or_else(|| panic!("{v}: the table was not made"));
        assert_eq!(
            made.columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["id", "label", "qty", "customer_id"],
            "{v}"
        );
        assert_eq!(made.primary_key, ["id"], "{v}");
        assert!(
            made.columns[0].auto_increment,
            "{v}: the key counts by itself"
        );
        assert!(
            !made.columns[1].nullable && made.columns[2].default.is_some(),
            "{v}"
        );
        assert!(
            made.indexes
                .iter()
                .any(|i| i.unique && i.columns == ["label"]),
            "{v}: {:?}",
            made.indexes
        );
        assert!(
            made.foreign_keys.iter().any(|f| f.ref_table == "customers"
                && f.columns == ["customer_id"]
                && f.on_delete.eq_ignore_ascii_case("SET NULL")),
            "{v}: {:?}",
            made.foreign_keys
        );
        // What the designer drew is what the server holds: no difference found.
        let mut want = t.clone().settled();
        want.schema = made.schema.clone();
        let drift = real_changes(&name, ddl::diff_table(&made, &want, Match::ByName));
        assert!(
            drift.is_empty(),
            "{v}: the server's table differs from the design: {drift:?}"
        );

        // Alter: a new column, a longer label, an index, a check.
        let mut new = made.clone();
        let mut note = ColumnDef::new("note", "text");
        note.nullable = true;
        new.columns.push(note);
        new.columns[1].data_type = "varchar(80)".into();
        new.indexes.push(IndexDef {
            name: format!("{name}_qty_ix"),
            columns: vec!["qty".into()],
            ..Default::default()
        });
        let changes = ddl::diff_table(&made, &new, Match::ByOriginal);
        assert!(changes.len() >= 3, "{v}: {changes:?}");
        let script = ddl::script(d, std::slice::from_ref(&made), &changes);
        for stmt in &script.statements {
            exec(&mut app, conn, stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let altered = read_back(&mut app, &s.spec, &name).unwrap();
        assert!(altered.column("note").is_some(), "{v}");
        assert!(
            altered.column("label").unwrap().data_type.contains("80"),
            "{v}: {}",
            altered.column("label").unwrap().data_type
        );
        assert!(altered.indexes.iter().any(|i| i.columns == ["qty"]), "{v}");

        // Reverse: the inverse changes take the table back.
        let after = ddl::apply_all(std::slice::from_ref(&made), &changes);
        let inverse: Vec<ddl::Change> = changes.iter().rev().map(ddl::Change::inverse).collect();
        for stmt in ddl::script(d, &after, &inverse).statements {
            exec(&mut app, conn, &stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let restored = read_back(&mut app, &s.spec, &name).unwrap();
        let drift = real_changes(&name, ddl::diff_table(&made, &restored, Match::ByName));
        assert!(
            drift.is_empty(),
            "{v}: the reverse script did not restore the table: {drift:?}"
        );

        // Rollback: a script that fails halfway.  PostgreSQL's DDL is transactional; MySQL's is not.
        let other = format!("{name}_rb");
        let _ = exec(&mut app, conn, &ddl::drop_table(d, &other));
        run::set_manual(&mut app, conn, true).unwrap();
        exec(
            &mut app,
            conn,
            &format!("CREATE TABLE {other} (id integer PRIMARY KEY)"),
        )
        .unwrap();
        assert!(
            exec(
                &mut app,
                conn,
                &format!("ALTER TABLE {other} ADD COLUMN x nosuchtype")
            )
            .is_err()
        );
        run::rollback(&mut app, conn).unwrap();
        let left = read_back(&mut app, &s.spec, &other).is_some();
        assert_eq!(
            left,
            !ddl::transactional_ddl(d),
            "{v}: transactional_ddl says {} and the server {}",
            ddl::transactional_ddl(d),
            if left {
                "kept the table"
            } else {
                "rolled it back"
            }
        );
        run::set_manual(&mut app, conn, false).unwrap();
        let _ = exec(&mut app, conn, &ddl::drop_table(d, &other));
        exec(&mut app, conn, &ddl::drop_table(d, &name)).unwrap();
        println!(
            "{v}: designer DDL created, altered, reversed (transactional DDL: {})",
            ddl::transactional_ddl(d)
        );
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn a_schema_is_compared_and_migrated_between_two_databases() {
    final_forge::register_languages();
    for s in servers() {
        let (v, d) = (s.var, s.dialect);
        let mut app = App::headless();
        let admin_db = if s.engine == DbEngine::Postgres {
            "postgres"
        } else {
            ""
        };
        let admin = connect(
            &mut app,
            &spec_of(s.engine, &std::env::var(s.var).unwrap(), Some(admin_db)),
        );
        let db_b = format!(
            "zz_diff_{}_{}",
            if s.engine == DbEngine::Postgres {
                "pg"
            } else {
                "my"
            },
            std::process::id()
        );
        let _ = exec(&mut app, admin, &format!("DROP DATABASE IF EXISTS {db_b}"));
        exec(&mut app, admin, &format!("CREATE DATABASE {db_b}")).unwrap();
        let b_spec = spec_of(s.engine, &std::env::var(s.var).unwrap(), Some(&db_b));

        // B starts as a dump of the shop's tables (the dump script is under test too).
        let mut shop = s.spec.schema(&mut app).unwrap();
        shop.tables.retain(|t| {
            t.kind == TableKind::Table
                && [
                    "categories",
                    "products",
                    "customers",
                    "orders",
                    "order_items",
                ]
                .contains(&t.name.as_str())
        });
        assert_eq!(shop.tables.len(), 5, "{v}");
        let b = connect(&mut app, &b_spec);
        for stmt in schemadiff::dump(d, d, &shop, &Default::default()).statements {
            exec(&mut app, b, &stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let b_schema = b_spec.schema(&mut app).unwrap();
        let same = schemadiff::diff(&b_schema, d, &shop, d);
        assert!(
            same.is_empty(),
            "{v}: the dump differs from its source: {:?}",
            same.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
        );

        // A (the shop) gains a column and a table; B is migrated.
        let (a_table, a_col) = (
            format!("zz_new_{}", std::process::id()),
            format!("zz_col_{}", std::process::id()),
        );
        let a = connect(&mut app, &s.spec);
        exec(
            &mut app,
            a,
            &format!("ALTER TABLE customers ADD COLUMN {a_col} varchar(30)"),
        )
        .unwrap();
        exec(&mut app, a, &format!("CREATE TABLE {a_table} (id integer PRIMARY KEY, customer_id integer REFERENCES customers (id))")).unwrap();
        let mut a_shop = s.spec.schema(&mut app).unwrap();
        a_shop.tables.retain(|t| {
            t.kind == TableKind::Table
                && [
                    "categories",
                    "products",
                    "customers",
                    "orders",
                    "order_items",
                    a_table.as_str(),
                ]
                .contains(&t.name.as_str())
        });
        let diff = schemadiff::diff(&b_schema, d, &a_shop, d);
        assert!(!diff.is_empty(), "{v}: the changes were not found");
        let texts: Vec<String> = diff.entries.iter().map(|e| e.text()).collect();
        assert!(
            texts.iter().any(|t| t.contains(&a_col)) && texts.iter().any(|t| t.contains(&a_table)),
            "{v}: {texts:?}"
        );
        let migration = schemadiff::full_migration(d, &diff);
        for stmt in &migration.up.statements {
            exec(&mut app, b, stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let b_after = b_spec.schema(&mut app).unwrap();
        let rest = schemadiff::diff(&b_after, d, &a_shop, d);
        assert!(
            rest.is_empty(),
            "{v}: after the migration B still differs: {:?}",
            rest.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
        );
        // The reverse script takes B back to where it was.
        for stmt in &migration.down.statements {
            exec(&mut app, b, stmt).unwrap_or_else(|e| panic!("{v}: {stmt}: {e}"));
        }
        let b_back = b_spec.schema(&mut app).unwrap();
        let undone = schemadiff::diff(&b_back, d, &shop, d);
        assert!(
            undone.is_empty(),
            "{v}: the reverse migration: {:?}",
            undone.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
        );

        exec(&mut app, a, &ddl::drop_table(d, &a_table)).unwrap();
        exec(
            &mut app,
            a,
            &format!("ALTER TABLE customers DROP COLUMN {a_col}"),
        )
        .unwrap();
        ccl::db::transaction::disconnect(&mut app, b).unwrap();
        exec(&mut app, admin, &format!("DROP DATABASE {db_b}")).unwrap();
        println!("{v}: dump, compare, migrate and reverse between two databases");
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn explain_shows_the_plan_in_each_engines_format() {
    final_forge::register_languages();
    for s in servers() {
        let v = s.var;
        let mut app = App::headless();
        let conn = connect(&mut app, &s.spec);
        let sql = "SELECT c.name, count(*) FROM customers c JOIN orders o ON o.customer_id = c.id GROUP BY c.name";
        for analyze in [false, true] {
            let explain = run::explain_sql(s.engine, sql, analyze).unwrap();
            match run::run_statement(&mut app, conn, s.engine, &explain, 500, 0) {
                Ok(Outcome::Rows(r)) => {
                    let text = run::plan_text(s.engine, &r);
                    assert!(!text.trim().is_empty(), "{v}: an empty plan for {explain}");
                    // A plan names tables or their aliases (MySQL's tree says `scan on o`): a scan or a lookup is in it.
                    let lower = text.to_ascii_lowercase();
                    assert!(
                        lower.contains("scan") || lower.contains("lookup"),
                        "{v}: {explain}\n{text}"
                    );
                    println!("{v}: {explain} -> {} lines", text.lines().count());
                }
                Ok(Outcome::Done { .. }) => panic!("{v}: {explain} returned no rows"),
                // MariaDB has no EXPLAIN ANALYZE of this form: the message says so, the editor shows it.
                Err(e) if analyze && s.engine == DbEngine::MySql => {
                    println!("{v}: {explain} refused: {e}")
                }
                Err(e) => panic!("{v}: {explain}: {e}"),
            }
        }
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn completion_and_inspections_work_on_the_servers_catalog() {
    final_forge::register_languages();
    for s in servers() {
        let v = s.var;
        let mut app = App::headless();
        let schema = s.spec.schema(&mut app).unwrap();
        let cat = Catalog::new(&schema, s.dialect);
        let text = "SELECT c. FROM customers c";
        let at = text.find("c.").unwrap() + 2;
        let c = complete::complete(text, at, &cat);
        let labels: Vec<&str> = c.items.iter().map(|i| i.label.as_str()).collect();
        assert!(
            ["id", "name", "email", "created_at"]
                .iter()
                .all(|l| labels.contains(l)),
            "{v}: {labels:?}"
        );
        assert!(
            c.items
                .iter()
                .any(|i| i.label == "email" && !i.detail.is_empty()),
            "{v}: the column's type is shown"
        );
        let from = complete::complete("SELECT * FROM ord", 17, &cat);
        // A table in the server's own schema is offered schema-qualified (`public.orders`): see the report.
        let bare = |l: &str| l.rsplit('.').next().unwrap_or(l).to_string();
        assert!(
            from.items.iter().any(|i| bare(&i.label) == "orders")
                && from.items.iter().any(|i| bare(&i.label) == "order_items"),
            "{v}: {:?}",
            from.items
                .iter()
                .map(|i| (i.label.clone(), i.insert_text.clone()))
                .collect::<Vec<_>>()
        );
        let join = "SELECT * FROM orders o JOIN customers c ON ";
        let on = complete::complete(join, join.len(), &cat);
        assert!(
            on.items
                .iter()
                .any(|i| i.insert_text.contains("customer_id") && i.insert_text.contains("c.id")),
            "{v}: a join condition from the foreign key: {:?}",
            on.items.iter().map(|i| &i.insert_text).collect::<Vec<_>>()
        );
        let bad = inspect::inspect(
            "SELECT nope FROM customers; SELECT * FROM nowhere_at_all; UPDATE orders SET status = 'x'",
            &cat,
        );
        let codes: Vec<&str> = bad.iter().map(|d| d.code).collect();
        for want in ["unknown-column", "unknown-table", "missing-where"] {
            assert!(codes.contains(&want), "{v}: {want} in {codes:?}");
        }
        let clean = inspect::inspect(
            "SELECT c.name, o.status FROM customers c JOIN orders o ON o.customer_id = c.id WHERE o.status = 'paid'",
            &cat,
        );
        assert!(
            clean.is_empty(),
            "{v}: a correct query has no marks: {:?}",
            clean
                .iter()
                .map(|d| (d.code, d.message.clone()))
                .collect::<Vec<_>>()
        );
        println!(
            "{v}: completion and inspections on {} tables",
            schema.tables.len()
        );
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG or CCL_TEST_MYSQL"]
fn the_harbor_foods_scripts_load_statement_by_statement_and_behave() {
    final_forge::register_languages();
    for s in servers() {
        let (v, d) = (s.var, s.dialect);
        let mut app = App::headless();
        let admin_db = if s.engine == DbEngine::Postgres {
            "postgres"
        } else {
            ""
        };
        let admin = connect(
            &mut app,
            &spec_of(s.engine, &std::env::var(s.var).unwrap(), Some(admin_db)),
        );
        let db_n = format!(
            "zz_nw_{}_{}",
            if s.engine == DbEngine::Postgres {
                "pg"
            } else {
                "my"
            },
            std::process::id()
        );
        let _ = exec(&mut app, admin, &format!("DROP DATABASE IF EXISTS {db_n}"));
        exec(&mut app, admin, &format!("CREATE DATABASE {db_n}")).unwrap();
        let spec = spec_of(s.engine, &std::env::var(s.var).unwrap(), Some(&db_n));
        let conn = connect(&mut app, &spec);
        let statements = split_script(&s.flavor.script(), s.flavor);
        assert!(
            statements.len() >= 30,
            "{v}: {} statements",
            statements.len()
        );
        for (i, stmt) in statements.iter().enumerate() {
            exec(&mut app, conn, stmt)
                .unwrap_or_else(|e| panic!("{v}: statement {i}: {e}\n{stmt}"));
        }
        let n = |app: &mut App, sql: &str| one(app, conn, s.engine, sql);
        assert_eq!(
            (
                n(&mut app, "SELECT count(*) FROM orders"),
                n(&mut app, "SELECT count(*) FROM order_details")
            ),
            ("250".into(), "625".into()),
            "{v}"
        );
        // The triggers keep the order total in step with its lines.
        let before = n(
            &mut app,
            "SELECT order_total FROM orders WHERE order_id = 1",
        );
        exec(&mut app, conn, "INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount) SELECT 1, product_id, 10, 3, 0 FROM products WHERE product_id NOT IN (SELECT product_id FROM order_details WHERE order_id = 1) LIMIT 1").unwrap();
        let during: f64 = n(
            &mut app,
            "SELECT order_total FROM orders WHERE order_id = 1",
        )
        .parse()
        .unwrap();
        assert!(
            (during - before.parse::<f64>().unwrap() - 30.0).abs() < 0.005,
            "{v}: {before} -> {during}"
        );
        exec(
            &mut app,
            conn,
            "DELETE FROM order_details WHERE order_id = 1 AND unit_price = 10 AND quantity = 3",
        )
        .unwrap();
        assert_eq!(
            n(
                &mut app,
                "SELECT order_total FROM orders WHERE order_id = 1"
            ),
            before,
            "{v}: the delete trigger"
        );
        // The schema reader sees the keys the script declares.
        let schema = spec.schema(&mut app).unwrap();
        assert_eq!(
            table(&schema, v, "order_details").primary_key.len(),
            2,
            "{v}"
        );
        assert!(
            table(&schema, v, "employees")
                .foreign_keys
                .iter()
                .any(|f| f.ref_table == "employees"),
            "{v}: the self-reference"
        );
        assert!(
            schema
                .tables
                .iter()
                .filter(|t| t.kind == TableKind::View)
                .count()
                >= 3,
            "{v}"
        );
        let _ = d;
        ccl::db::transaction::disconnect(&mut app, conn).unwrap();
        exec(&mut app, admin, &format!("DROP DATABASE {db_n}")).unwrap();
        println!(
            "{v}: Harbor Foods loaded ({} statements) and its triggers behave",
            statements.len()
        );
    }
}
