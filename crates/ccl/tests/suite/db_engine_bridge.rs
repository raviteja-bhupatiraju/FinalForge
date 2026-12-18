//! The engines as Final Forge uses them: through the data package's C interface (this test binary exports it, as the package does).
#![cfg(all(feature = "db-csv", feature = "db-sqlite"))]

use ccl::db::FieldValue;
use ccl::db::bridge::Remote;
use ccl::db::engine::Engines;

use super::db_support::temp;

ccl::data_engines_package!();

fn params(p: &[(&str, &str)]) -> Vec<(String, String)> {
    p.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn tables_and_queries_open_read_and_write_across_the_interface() {
    assert_eq!(ccl_db_abi(), ccl::db::bridge::ABI);
    // SAFETY: this binary's own exports, of this interface.
    let remote = unsafe { Remote::new(ccl_db_call, ccl_db_free, Box::new(())) }.unwrap();
    let names = remote.names();
    for e in ["csv", "sqlite", "parquet"] {
        assert!(names.iter().any(|n| n == e), "{names:?}");
    }
    // SQLite: statements, then a table read, changed and read again.
    let file = temp("bridge.db", "");
    std::fs::remove_file(&file).unwrap();
    let db = file.to_string_lossy().to_string();
    let changed = remote
        .execute(
            "sqlite",
            &params(&[("database", &db)]),
            "create table t (name text, n integer); insert into t values ('a', 1), ('b', 2);",
        )
        .unwrap();
    assert_eq!(changed, 2);
    let mut table = remote
        .open(
            "sqlite",
            &params(&[("kind", "table"), ("database", &db), ("table", "t")]),
        )
        .unwrap();
    let (fields, rows) = table.load().unwrap();
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["name", "n"]
    );
    assert_eq!(rows.len(), 2);
    assert!(table.writable() && !table.whole_table());
    table
        .update(
            &fields,
            &rows[0],
            &[FieldValue::Text("a2".into()), FieldValue::Integer(10)],
        )
        .unwrap();
    let key = table
        .insert(&fields, &[FieldValue::Text("c".into()), FieldValue::Null])
        .unwrap();
    assert_eq!(key, Some(3), "the new rowid comes back");
    table.delete(&fields, &rows[1]).unwrap();
    let (_, rows) = table.load().unwrap();
    assert_eq!(
        rows.iter().map(|r| r.values.clone()).collect::<Vec<_>>(),
        [
            vec![FieldValue::Text("a2".into()), FieldValue::Integer(10)],
            vec![FieldValue::Text("c".into()), FieldValue::Null]
        ]
    );
    drop(table);
    // The schema comes across too.
    let s = remote
        .schema("sqlite", &params(&[("database", &db)]))
        .unwrap();
    assert_eq!(
        s.table("t")
            .unwrap()
            .columns
            .iter()
            .map(|c| c.data_type.to_ascii_lowercase())
            .collect::<Vec<_>>(),
        ["text", "integer"]
    );
    assert!(remote.list("sqlite", &[], "databases").is_err());
    // Errors come across as text.
    let mut missing = remote
        .open(
            "sqlite",
            &params(&[("kind", "table"), ("database", &db), ("table", "nope")]),
        )
        .unwrap();
    assert!(missing.load().unwrap_err().contains("no table nope"));
    assert!(remote.open("oracle", &[]).is_err());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
