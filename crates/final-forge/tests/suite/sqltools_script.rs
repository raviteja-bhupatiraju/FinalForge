//! Running a DDL script in one transaction: a script that fails halfway is rolled back.

use crate::support_ff_ide_a_d_sqltools::{SHOP, app, db, schema};
use final_forge::designer::ide::features::dbdesigner::script;
use final_forge::sqltools::ddl;
use final_forge::sqltools::dialect::Dialect;

#[test]
fn a_script_that_fails_halfway_is_rolled_back() {
    final_forge::register_languages();
    let (spec, dir) = db("rollback", SHOP);
    let mut app = app();
    let sc = ddl::Script {
        statements: vec![
            "CREATE TABLE a (id integer)".into(),
            "ALTER TABLE customers ADD COLUMN x integer".into(),
            "CREATE TABLE a (id integer)".into(),
        ],
        risks: Vec::new(),
    };
    let r = script::run(&mut app, &spec, Dialect::Sqlite, &sc).unwrap();
    assert!(!r.done && r.rolled_back, "{r:?}");
    assert_eq!(r.executed, 2);
    assert!(
        r.failed.as_ref().unwrap().1.contains("already exists"),
        "{r:?}"
    );
    let s = schema(&mut app, &spec);
    assert!(s.table("a").is_none(), "nothing the script did is left");
    assert!(s.table("customers").unwrap().column("x").is_none());
    assert!(script::report_text(&r).contains("rolled back"));
    let _ = std::fs::remove_dir_all(dir);
}
