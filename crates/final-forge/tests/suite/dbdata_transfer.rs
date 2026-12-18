//! Copying tables to another database in the order their foreign keys ask for.

use crate::support_ff_ide_a_d_dbdata::{cells, defs, dir, one, open, shop};
use final_forge::dbdata::Db;
use final_forge::dbdata::compare::{CompareSpec, compare_queries};
use final_forge::dbdata::transfer::{TransferPlan, transfer};
use final_forge::dbdata::{CANCELLED, Progress, no_report};

#[test]
fn tables_are_copied_to_another_database_in_the_order_their_keys_ask_for() {
    final_forge::register_languages();
    let d = dir("transfer");
    let mut src = shop(&d.join("src.db"));
    let tables = defs(&d.join("src.db"));
    assert_eq!(tables.len(), 2);
    // orders comes first in the file: its parent must be created before it.
    let mut plan = TransferPlan::same_names(&tables);
    plan.batch = 2;
    let mut dst = open(&d.join("dst.db"));
    let r = transfer(&mut src, &mut dst, &plan, &mut no_report()).unwrap();
    let mut done: Vec<(String, usize)> = r.tables.clone();
    done.sort();
    assert_eq!(
        done,
        [("customers".to_string(), 3), ("orders".to_string(), 3)]
    );
    assert_eq!(r.tables[0].0, "customers", "the parent first");
    for t in ["customers", "orders"] {
        let spec = CompareSpec {
            left_sql: format!("SELECT * FROM {t} ORDER BY id"),
            right_sql: format!("SELECT * FROM {t} ORDER BY id"),
            key: vec!["id".into()],
        };
        let diff = compare_queries(&mut src, &mut dst, &spec, &mut no_report()).unwrap();
        assert!(diff.is_equal(), "{t}: {}", diff.summary());
    }
    // The foreign keys came along and are enforced.
    assert!(dst.exec("INSERT INTO orders VALUES (9, 77, 0, 1)").is_err());
    assert!(
        !cells(&mut dst, "PRAGMA index_list(orders)").is_empty(),
        "the index was made"
    );
    // Copying again into the existing tables, emptied first.
    let mut again = TransferPlan::same_names(&tables);
    again.create = false;
    again.truncate = true;
    let r = transfer(&mut src, &mut dst, &again, &mut no_report()).unwrap();
    assert_eq!(r.tables.iter().map(|t| t.1).sum::<usize>(), 6);
    assert_eq!(one(&mut dst, "SELECT count(*) FROM customers"), "3");
    // A rename and a cancel.
    let mut renamed = TransferPlan::same_names(&tables[..1]);
    renamed.tables[0].target = "people_copy".into();
    let mut dst2 = open(&d.join("dst2.db"));
    transfer(&mut src, &mut dst2, &renamed, &mut no_report()).unwrap();
    assert_eq!(one(&mut dst2, "SELECT count(*) FROM people_copy"), "3");
    let mut dst3 = open(&d.join("dst3.db"));
    let err = transfer(
        &mut src,
        &mut dst3,
        &TransferPlan::same_names(&tables),
        &mut |_: &Progress| false,
    )
    .unwrap_err();
    assert_eq!(err, CANCELLED);
    assert!(
        cells(
            &mut dst3,
            "SELECT name FROM sqlite_master WHERE name = 'customers'"
        )
        .is_empty(),
        "the table being copied was rolled back, its creation too"
    );
    let _ = std::fs::remove_dir_all(d);
}
