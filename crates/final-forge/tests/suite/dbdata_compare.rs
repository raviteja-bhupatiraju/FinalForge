//! Comparing two tables by key and the script that makes them alike.

use crate::support_ff_ide_a_d_dbdata::{dir, open};
use final_forge::dbdata::Db;
use final_forge::dbdata::compare::{
    CompareSpec, Direction, SyncOptions, compare_queries, sync_script,
};
use final_forge::dbdata::no_report;
use final_forge::sqltools::dialect::Dialect;

// ---- compare ----------------------------------------------------------------------------------

#[test]
fn two_tables_are_compared_by_key_and_the_script_makes_them_alike() {
    final_forge::register_languages();
    let d = dir("compare");
    let mut l = open(&d.join("l.db"));
    let mut r = open(&d.join("r.db"));
    for db in [&mut l, &mut r] {
        db.exec("CREATE TABLE t (id integer PRIMARY KEY, name text, qty real, extra text)")
            .unwrap();
    }
    l.exec("INSERT INTO t VALUES (1, 'one', 1.0, 'x'), (2, 'two', 2, NULL), (3, 'three', 3, 'y'), (4, 'only left', 4, 'z')").unwrap();
    r.exec("INSERT INTO t VALUES (1, 'one', 1, 'x'), (2, 'TWO', 2, NULL), (3, 'three', 30, 'y'), (5, 'only right', 5, 'q')").unwrap();
    let spec = CompareSpec {
        left_sql: "SELECT * FROM t ORDER BY id".into(),
        right_sql: "SELECT * FROM t ORDER BY id".into(),
        key: vec!["id".into()],
    };
    let diff = compare_queries(&mut l, &mut r, &spec, &mut no_report()).unwrap();
    assert_eq!(diff.same, 1, "1.0 and 1 are the same number");
    assert_eq!(diff.only_left.len(), 1);
    assert_eq!(diff.only_right.len(), 1);
    assert_eq!(diff.changed.len(), 2);
    assert_eq!(
        diff.changed[0].columns,
        [1],
        "only the name differs in row 2"
    );
    assert!(diff.summary().contains("1 only on the left"));
    // Make the right like the left (deleting what the left lacks).
    let script = sync_script(
        &diff,
        "t",
        Dialect::Sqlite,
        &SyncOptions {
            direction: Direction::RightLikeLeft,
            insert: true,
            update: true,
            delete: true,
        },
    );
    assert_eq!(script.len(), 4, "{script:?}");
    for s in &script {
        r.exec(s).unwrap();
    }
    let after = compare_queries(&mut l, &mut r, &spec, &mut no_report()).unwrap();
    assert!(after.is_equal(), "{}", after.summary());
    // Make the left like the right, without deleting.
    r.exec("UPDATE t SET name = 'changed' WHERE id = 1")
        .unwrap();
    r.exec("INSERT INTO t VALUES (7, 'new', 7, 'n')").unwrap();
    let diff = compare_queries(&mut l, &mut r, &spec, &mut no_report()).unwrap();
    let script = sync_script(
        &diff,
        "t",
        Dialect::Sqlite,
        &SyncOptions {
            direction: Direction::LeftLikeRight,
            insert: true,
            update: true,
            delete: false,
        },
    );
    assert_eq!(script.len(), 2);
    for s in &script {
        l.exec(s).unwrap();
    }
    assert!(
        compare_queries(&mut l, &mut r, &spec, &mut no_report())
            .unwrap()
            .is_equal()
    );
    // A key is required, and must exist on both sides.
    let none = CompareSpec {
        key: vec![],
        ..spec.clone()
    };
    assert!(compare_queries(&mut l, &mut r, &none, &mut no_report()).is_err());
    let bad = CompareSpec {
        key: vec!["nope".into()],
        ..spec
    };
    assert!(
        compare_queries(&mut l, &mut r, &bad, &mut no_report())
            .unwrap_err()
            .contains("nope")
    );
    let _ = std::fs::remove_dir_all(d);
}
