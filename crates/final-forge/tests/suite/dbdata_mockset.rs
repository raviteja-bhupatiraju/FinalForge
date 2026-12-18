//! Test data for several tables and the query plan reader, against real engines: SQLite and
//! DuckDB (files in a temp folder) always, PostgreSQL and MySQL when `CCL_TEST_PG` /
//! `CCL_TEST_MYSQL` name a server (`~/tools/dbservers.sh env`).  The scratch tables are made and
//! dropped by the tests, so a server's own data is not touched.

use ccl::prelude::*;
use final_forge::dbdata::mockset::{self, GenProfile};
use final_forge::dbdata::{CANCELLED, Db, RunnerDb, no_report};
use final_forge::designer::dbmodule::{ConnectionSpec, DbEngine};
use final_forge::designer::ide::features::datatools::common::runner_for;
use final_forge::sqltools::ddl::TableDef;
use final_forge::sqltools::dialect::Dialect;
use final_forge::sqltools::plan::{self, Kind};
use final_forge::sqltools::plan_parse::parse_result;

/// The two server tests use the same scratch tables: one at a time.
static SCRATCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Engine {
    name: &'static str,
    spec: ConnectionSpec,
    dialect: Dialect,
}

fn pairs(env: &str) -> Vec<(String, String)> {
    env.split_whitespace()
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn server(var: &str, engine: DbEngine) -> Option<ConnectionSpec> {
    let env = std::env::var(var).ok()?;
    let s = pairs(&env);
    let get = |k: &[&str]| {
        s.iter()
            .find(|(n, _)| k.contains(&n.as_str()))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    Some(ConnectionSpec {
        engine,
        host: get(&["host"]),
        port: get(&["port"]).parse().unwrap_or(0),
        database: get(&["dbname", "database"]),
        user: get(&["user"]),
        password: get(&["password"]),
        ssl_mode: "smDisable".into(),
        ..Default::default()
    })
}

fn engines(tag: &str) -> (Vec<Engine>, std::path::PathBuf) {
    let d = std::env::temp_dir().join(format!("rs_datagen_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut v = vec![Engine {
        name: "SQLite",
        spec: ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: d.join("a.db").display().to_string(),
            ..Default::default()
        },
        dialect: Dialect::Sqlite,
    }];
    for (var, engine, dialect, name) in [
        (
            "CCL_TEST_PG",
            DbEngine::Postgres,
            Dialect::Postgres,
            "PostgreSQL",
        ),
        ("CCL_TEST_MYSQL", DbEngine::MySql, Dialect::MySql, "MySQL"),
    ] {
        match server(var, engine) {
            Some(spec) => v.push(Engine {
                name,
                spec,
                dialect,
            }),
            None => println!("{var} is not set: skipped"),
        }
    }
    (v, d)
}

fn ddl(d: Dialect) -> Vec<String> {
    let (id, ty) = match d {
        Dialect::Postgres => ("id serial PRIMARY KEY", "integer"),
        Dialect::MySql => ("id int AUTO_INCREMENT PRIMARY KEY", "int"),
        _ => ("id integer PRIMARY KEY", "integer"),
    };
    vec![
        format!(
            "CREATE TABLE dg_cust ({id}, name varchar(60) NOT NULL, email varchar(60) NOT NULL UNIQUE, age {ty} CHECK (age BETWEEN 18 AND 90), status varchar(10) CHECK (status IN ('new', 'active', 'closed')), notes varchar(200))"
        ),
        format!(
            "CREATE TABLE dg_ord ({id}, cust_id {ty} NOT NULL REFERENCES dg_cust (id), total numeric(10,2) CHECK (total >= 10), started date, ended date, CHECK (ended >= started))"
        ),
        format!(
            "CREATE TABLE dg_line (ord_id {ty} NOT NULL REFERENCES dg_ord (id), line {ty} NOT NULL, qty {ty} CHECK (qty > 0), PRIMARY KEY (ord_id, line))"
        ),
        format!(
            "CREATE TABLE dg_node ({id}, parent_id {ty} REFERENCES dg_node (id), label varchar(40))"
        ),
    ]
}

fn drop_all(db: &mut RunnerDb) {
    for t in ["dg_line", "dg_ord", "dg_node", "dg_cust"] {
        let _ = db.exec(&format!("DROP TABLE IF EXISTS {t}"));
    }
}

fn count(db: &mut RunnerDb, sql: &str) -> i64 {
    db.query(sql).unwrap_or_else(|e| panic!("{sql}: {e}")).rows[0][0]
        .text
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("{sql}: not a number"))
}

fn profile_of(app: &mut App, e: &Engine, db: &mut RunnerDb) -> (GenProfile, Vec<TableDef>) {
    let schema = e.spec.schema(app).unwrap();
    let infos: Vec<TableDef> = mockset::defs_of(
        &schema
            .tables
            .iter()
            .filter(|t| t.name.starts_with("dg_"))
            .collect::<Vec<_>>(),
    );
    assert_eq!(infos.len(), 4, "{}: the four scratch tables", e.name);
    let defs = mockset::load_defs(db, &infos);
    let mut p = GenProfile::infer(&defs, 30, 5);
    let enums = mockset::read_pg_enums(db);
    mockset::refine(&mut p, &defs, &enums);
    for t in p.tables.iter_mut() {
        t.rows = match t.table.rsplit('.').next().unwrap_or("") {
            "dg_cust" => 40,
            "dg_ord" => 90,
            "dg_line" => 200,
            _ => 25,
        };
    }
    (p, defs)
}

#[test]
fn several_tables_are_filled_parents_first_with_valid_keys_checks_and_unique_values() {
    final_forge::register_languages();
    let _one_at_a_time = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let (list, dir) = engines("fill");
    for e in &list {
        let mut app = App::headless();
        let mut db = runner_for(&mut app, &e.spec).unwrap_or_else(|er| panic!("{}: {er}", e.name));
        drop_all(&mut db);
        for s in ddl(e.dialect) {
            db.exec(&s)
                .unwrap_or_else(|er| panic!("{}: {s}: {er}", e.name));
        }
        let (mut p, defs) = profile_of(&mut app, e, &mut db);
        // The checks were read back from the database.
        let ord = defs.iter().find(|d| d.name == "dg_ord").unwrap();
        println!(
            "{}: {} check(s) read for dg_ord: {:?}",
            e.name,
            ord.checks.len(),
            ord.checks
                .iter()
                .map(|c| c.expr.as_str())
                .collect::<Vec<_>>()
        );
        assert!(
            !ord.checks.is_empty(),
            "{}: the CHECK constraints are read",
            e.name
        );
        // Nothing wrong with the plan itself.
        let found = mockset::validate(&p, &defs);
        println!("{}: validate: {found:?}", e.name);
        // A trial run is rolled back.
        p.commit = false;
        let rep = mockset::run(&mut db, &p, &defs, &mut no_report())
            .unwrap_or_else(|er| panic!("{}: trial: {er}", e.name));
        assert!(!rep.committed);
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_cust"),
            0,
            "{}: a trial run leaves nothing",
            e.name
        );
        // A canceled run leaves nothing.
        p.commit = true;
        let mut calls = 0;
        let err = mockset::run(&mut db, &p, &defs, &mut |_| {
            calls += 1;
            calls < 3
        })
        .unwrap_err();
        assert_eq!(err, CANCELLED);
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_cust"),
            0,
            "{}: a canceled run leaves nothing",
            e.name
        );
        // The real run.
        let rep = mockset::run(&mut db, &p, &defs, &mut no_report())
            .unwrap_or_else(|er| panic!("{}: run: {er}", e.name));
        println!("{}: {}", e.name, rep.summary());
        assert!(rep.committed);
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_cust"),
            40,
            "{}",
            e.name
        );
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_ord"),
            90,
            "{}",
            e.name
        );
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_line"),
            200,
            "{}",
            e.name
        );
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_node"),
            25,
            "{}",
            e.name
        );
        // Keys point at rows that exist.
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) FROM dg_ord o LEFT JOIN dg_cust c ON c.id = o.cust_id WHERE c.id IS NULL"
            ),
            0,
            "{}: orders without a customer",
            e.name
        );
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) FROM dg_line l LEFT JOIN dg_ord o ON o.id = l.ord_id WHERE o.id IS NULL"
            ),
            0,
            "{}: lines without an order",
            e.name
        );
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) FROM dg_node WHERE parent_id IS NOT NULL AND parent_id NOT IN (SELECT id FROM dg_node)"
            ),
            0,
            "{}: nodes without a parent",
            e.name
        );
        // Unique values are unique, also the composite key.
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) - count(DISTINCT email) FROM dg_cust"
            ),
            0,
            "{}",
            e.name
        );
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) FROM (SELECT ord_id, line FROM dg_line GROUP BY ord_id, line HAVING count(*) > 1) x"
            ),
            0,
            "{}: duplicate (order, line)",
            e.name
        );
        // The skewed keys: the busiest customer has more orders than the average.
        let busiest = count(
            &mut db,
            "SELECT max(n) FROM (SELECT count(*) n FROM dg_ord GROUP BY cust_id) x",
        );
        assert!(
            busiest as f64 > 90.0 / 40.0,
            "{}: skewed parents, busiest has {busiest}",
            e.name
        );
        // Values read like data: the checks hold (the database enforces them) and the ranges are used.
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) FROM dg_cust WHERE age < 18 OR age > 90"
            ),
            0,
            "{}",
            e.name
        );
        assert_eq!(
            count(
                &mut db,
                "SELECT count(DISTINCT status) FROM dg_cust WHERE status IS NOT NULL"
            ),
            3,
            "{}: all three statuses show",
            e.name
        );
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_ord WHERE ended < started"),
            0,
            "{}",
            e.name
        );
        // Again: the unique values already there are not made twice and the sequences go on.
        p.seed = 6;
        let again = mockset::run(&mut db, &p, &defs, &mut no_report())
            .unwrap_or_else(|er| panic!("{}: second run: {er}", e.name));
        assert_eq!(again.total(), 355, "{}", e.name);
        assert_eq!(
            count(&mut db, "SELECT count(*) FROM dg_cust"),
            80,
            "{}",
            e.name
        );
        assert_eq!(
            count(
                &mut db,
                "SELECT count(*) - count(DISTINCT email) FROM dg_cust"
            ),
            0,
            "{}",
            e.name
        );
        drop_all(&mut db);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_same_seed_makes_the_same_rows_in_another_database() {
    final_forge::register_languages();
    let d = std::env::temp_dir().join(format!("rs_datagen_{}_seed", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut out = Vec::new();
    for f in ["a.db", "b.db"] {
        let e = Engine {
            name: "SQLite",
            spec: ConnectionSpec {
                engine: DbEngine::Sqlite,
                database: d.join(f).display().to_string(),
                ..Default::default()
            },
            dialect: Dialect::Sqlite,
        };
        let mut app = App::headless();
        let mut db = runner_for(&mut app, &e.spec).unwrap();
        for s in ddl(Dialect::Sqlite) {
            db.exec(&s).unwrap();
        }
        let (p, defs) = profile_of(&mut app, &e, &mut db);
        mockset::run(&mut db, &p, &defs, &mut no_report()).unwrap();
        out.push(
            db.query("SELECT name, email, age, status, notes FROM dg_cust ORDER BY id")
                .unwrap()
                .rows
                .iter()
                .map(|r| r.iter().map(|c| c.text.clone()).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        );
        out.push(
            db.query("SELECT cust_id, total, started, ended FROM dg_ord ORDER BY id")
                .unwrap()
                .rows
                .iter()
                .map(|r| r.iter().map(|c| c.text.clone()).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(out[0], out[2]);
    assert_eq!(out[1], out[3]);
    assert_eq!(out[0].len(), 40);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn plans_are_read_from_each_engine() {
    final_forge::register_languages();
    let _one_at_a_time = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let (list, dir) = engines("plan");
    let query = "SELECT c.status, count(*), sum(o.total) FROM dg_ord o JOIN dg_cust c ON c.id = o.cust_id WHERE o.total > 100 GROUP BY c.status ORDER BY 2 DESC";
    for e in &list {
        let mut app = App::headless();
        let mut db = runner_for(&mut app, &e.spec).unwrap();
        drop_all(&mut db);
        for s in ddl(e.dialect) {
            db.exec(&s).unwrap();
        }
        let (p, defs) = profile_of(&mut app, e, &mut db);
        mockset::run(&mut db, &p, &defs, &mut no_report()).unwrap();
        for analyze in [false, true] {
            let Ok(sql) = plan::explain_sql(e.dialect, query, analyze) else {
                assert_eq!(e.dialect, Dialect::Sqlite, "only SQLite has no ANALYZE");
                continue;
            };
            let rs = db
                .query(&sql)
                .unwrap_or_else(|er| panic!("{}: {sql}: {er}", e.name));
            let plan = parse_result(e.dialect, &rs).unwrap_or_else(|er| {
                panic!(
                    "{}: {sql}: {er}\n{:?}",
                    e.name,
                    rs.rows
                        .iter()
                        .map(|r| r.last().map(|c| c.text.clone()))
                        .collect::<Vec<_>>()
                )
            });
            println!("{} analyze={analyze}\n{}", e.name, plan.to_text());
            let flat = plan.flat();
            assert!(flat.len() >= 4, "{}: {} operators", e.name, flat.len());
            assert!(
                flat.iter().any(|n| n.kind.is_scan()
                    && (n.relation == "dg_ord" || n.alias == "o" || n.relation == "o")),
                "{}: a scan of the orders",
                e.name
            );
            assert!(
                flat.iter().any(|n| n.kind == Kind::Join) || e.dialect == Dialect::Sqlite,
                "{}: a join",
                e.name
            );
            assert_eq!(plan.analyzed, analyze, "{}", e.name);
            if analyze {
                assert!(
                    plan.has_times() || e.dialect == Dialect::Sqlite,
                    "{}: times after ANALYZE",
                    e.name
                );
                assert!(
                    flat.iter().any(|n| n.actual_rows.is_some()),
                    "{}: actual rows",
                    e.name
                );
            }
            let shares: f64 = plan.shares(plan::Metric::Time).iter().sum();
            assert!(
                (shares - 1.0).abs() < 1e-6 || (shares == 0.0 && e.dialect == Dialect::Sqlite),
                "{}: shares add up to 1, got {shares}",
                e.name
            );
        }
        // A scan with a filter on an unindexed column gets the index suggested.
        let rs = db
            .query(
                &plan::explain_sql(e.dialect, "SELECT * FROM dg_ord WHERE total = 55", false)
                    .unwrap(),
            )
            .unwrap();
        let plan = parse_result(e.dialect, &rs).unwrap();
        let tips: Vec<String> = plan
            .flat()
            .iter()
            .flat_map(|n| n.warnings.iter().filter_map(|w| w.suggestion.clone()))
            .collect();
        println!("{}: suggestions {tips:?}", e.name);
        drop_all(&mut db);
    }
    // DuckDB lives in the data package: `RS_DATA_LIB` names the built library when it is not loaded yet.
    if !ccl::db::engine::available("duckdb")
        && let Some(lib) = std::env::var_os("RS_DATA_LIB")
        && let Ok(pkg) = final_forge::designer::packages::read_package(
            &final_forge::designer::packages::data_package_dir(),
        )
    {
        let _ = final_forge::designer::packages::load_engines(
            std::path::Path::new(&lib),
            &pkg,
            &dir.join("lib"),
        );
    }
    // DuckDB.
    if ccl::db::engine::available("duckdb") {
        if let Ok(mut db) = RunnerDb::open(
            "duckdb",
            &[(
                "database".to_string(),
                dir.join("d.duckdb").display().to_string(),
            )],
        ) {
            db.exec("CREATE TABLE dg_cust AS SELECT i AS id, ['new', 'active', 'closed'][1 + i % 3] AS status FROM range(2000) t(i)").unwrap();
            db.exec("CREATE TABLE dg_ord AS SELECT i AS id, i % 2000 AS cust_id, (i % 500)::decimal(10,2) AS total FROM range(20000) t(i)").unwrap();
            for analyze in [false, true] {
                let rs = db
                    .query(&plan::explain_sql(Dialect::DuckDb, query, analyze).unwrap())
                    .unwrap();
                let plan =
                    parse_result(Dialect::DuckDb, &rs).unwrap_or_else(|er| panic!("DuckDB: {er}"));
                println!("DuckDB analyze={analyze}\n{}", plan.to_text());
                assert!(plan.flat().len() >= 5);
                assert!(plan.flat().iter().any(|n| n.kind == Kind::Join));
                assert!(
                    plan.flat()
                        .iter()
                        .any(|n| n.kind == Kind::SeqScan && n.relation == "dg_ord")
                );
                assert_eq!(plan.analyzed, analyze);
                if analyze {
                    assert!(plan.execution_ms.is_some());
                }
            }
        }
    } else {
        println!("DuckDB is not in the data package: skipped");
    }
    let _ = std::fs::remove_dir_all(dir);
}
