//! Importing data: delimited text and JSON readers, guessed column types, every import mode,
//! error policies, null tokens and date formats, new tables from files, and SQL scripts.

use crate::support_ff_ide_a_d_dbdata::{cells, dir, export, kv, one, open, people, plan, table};
use final_forge::dbdata::Db;
use final_forge::dbdata::compare::{CompareSpec, compare_queries};
use final_forge::dbdata::formats::{ExportOptions, Fmt, export_file};
use final_forge::dbdata::import::{ImportPlan, Mode, OnError, Table, import_table};
use final_forge::dbdata::{CANCELLED, Progress, import, no_report};
use final_forge::sqltools::dialect::Dialect;

// ---- reading files ---------------------------------------------------------------------------

#[test]
fn delimited_text_is_read_with_quotes_newlines_and_any_delimiter() {
    final_forge::register_languages();
    let t = import::read_delimited(
        "id,name,note\r\n1,\"Smith, J\",\"say \"\"hi\"\"\"\r\n2,,\"two\nlines\"\r\n\r\n3,x,\"\"\r\n",
        ',',
        '"',
        true,
    );
    assert_eq!(t.columns, ["id", "name", "note"]);
    assert_eq!(t.rows.len(), 3, "the blank line is not a row");
    assert_eq!(t.rows[0][1].as_deref(), Some("Smith, J"));
    assert_eq!(t.rows[0][2].as_deref(), Some("say \"hi\""));
    assert_eq!(t.rows[1][1], None, "an empty field is no value");
    assert_eq!(t.rows[1][2].as_deref(), Some("two\nlines"));
    assert_eq!(
        t.rows[2][2].as_deref(),
        Some(""),
        "an empty quoted field is the empty text"
    );
    assert_eq!(import::detect_delimiter("a;b;c\n1;2;3\n"), ';');
    assert_eq!(import::detect_delimiter("a\tb\tc\n1\t2\t3\n"), '\t');
    assert_eq!(import::detect_delimiter("a|b\n1|2\n"), '|');
    assert_eq!(
        import::detect_delimiter("a,b;c\n1,2;3\n"),
        ',',
        "the comma is as consistent: the first wins"
    );
    let t = import::read_delimited("1,2\n3,4\n", ',', '"', false);
    assert_eq!(t.columns, ["column1", "column2"]);
    assert_eq!(t.rows.len(), 2);
    let t = import::read_delimited("a,a,,b\n1,2,3,4\n", ',', '"', true);
    assert_eq!(t.columns, ["a", "a_2", "column3", "b"]);
    let t = import::read_delimited("a,b,c\n1,2\n", ',', '"', true);
    assert_eq!(t.rows[0].len(), 3, "short rows are made even");
    // Encodings.
    let mut utf16 = vec![0xFF, 0xFE];
    for u in "a,b\n\u{e9},2\n".encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(import::decode(&utf16), "a,b\n\u{e9},2\n");
    assert_eq!(
        import::decode(&[b'a', 0xE9]),
        "a\u{e9}",
        "not UTF-8: Windows-1252"
    );
    assert_eq!(import::decode(&[0xEF, 0xBB, 0xBF, b'x']), "x");
}

#[test]
fn json_is_read_as_a_table() {
    final_forge::register_languages();
    let t = import::read_json(
        "[{\"a\":1,\"b\":\"x\"},{\"b\":null,\"c\":true},{\"a\":2.5,\"d\":{\"k\":1}}]",
    )
    .unwrap();
    assert_eq!(t.columns, ["a", "b", "c", "d"]);
    assert_eq!(t.rows[0], [Some("1".into()), Some("x".into()), None, None]);
    assert_eq!(t.rows[1][1], None);
    assert_eq!(t.rows[1][2].as_deref(), Some("true"));
    assert_eq!(t.rows[2][3].as_deref(), Some("{\"k\":1}"));
    let lines = import::read_json("{\"a\":1}\n{\"a\":2}\n").unwrap();
    assert_eq!(lines.rows.len(), 2);
    let arrays = import::read_json("[[\"x\",\"y\"],[1,2],[3,4]]").unwrap();
    assert_eq!(arrays.columns, ["x", "y"]);
    assert_eq!(arrays.rows.len(), 2);
    assert!(import::read_json("[1,2]").is_err());
    assert!(import::read_json("{oops").unwrap_err().contains("JSON"));
}

#[test]
fn the_types_of_a_new_table_are_guessed_from_its_values() {
    final_forge::register_languages();
    let t = import::read_delimited(
        "i,b,f,t,d,dt,u,z,m,e,mix\n1,true,1.5,x,2024-01-31,2024-01-31 10:20:30,123e4567-e89b-42d3-a456-426614174000,007,5000000000,,1\n2,false,2,y,2024-02-01,2024-02-01T00:00:00Z,123e4567-e89b-42d3-a456-426614174001,008,1,,abc\n",
        ',',
        '"',
        true,
    );
    let cols = import::infer_columns(&t, Dialect::Postgres, &[]);
    let ty = |n: &str| cols.iter().find(|c| c.name == n).unwrap().data_type.clone();
    assert_eq!(ty("i"), "integer");
    assert_eq!(ty("b"), "boolean");
    assert_eq!(ty("f"), "double precision");
    assert_eq!(ty("t"), "text");
    assert_eq!(ty("d"), "date");
    assert_eq!(ty("dt"), "timestamp");
    assert_eq!(ty("u"), "uuid");
    assert_eq!(
        ty("z"),
        "text",
        "leading zeros are kept: it is a code, not a number"
    );
    assert_eq!(ty("m"), "bigint");
    assert_eq!(ty("e"), "text");
    assert_eq!(ty("mix"), "text");
    assert!(cols.iter().find(|c| c.name == "e").unwrap().nullable);
    assert!(!cols.iter().find(|c| c.name == "i").unwrap().nullable);
    let lite = import::infer_columns(&t, Dialect::Sqlite, &[]);
    assert_eq!(
        lite.iter().find(|c| c.name == "i").unwrap().data_type,
        "INTEGER"
    );
    assert_eq!(
        lite.iter().find(|c| c.name == "f").unwrap().data_type,
        "REAL"
    );
    assert_eq!(
        import::convert_date("31/12/2024", "%d/%m/%Y").as_deref(),
        Some("2024-12-31")
    );
    assert_eq!(
        import::convert_date("12-31-2024 07:08", "%m-%d-%Y %H:%M").as_deref(),
        Some("2024-12-31 07:08:00")
    );
    assert_eq!(import::convert_date("2024/13/01", "%Y/%m/%d"), None);
}

#[test]
fn every_import_mode_does_what_it_says() {
    final_forge::register_languages();
    let d = dir("modes");
    for (mode, want) in [
        (Mode::SkipDuplicates, "1:a|2:b|3:C"),
        (Mode::Upsert, "1:a|2:B|3:C"),
        (Mode::UpdateOnly, "1:a|2:B"),
        (Mode::ReplaceAll, "2:B|3:C"),
    ] {
        let mut db = open(&d.join(format!("{mode:?}.db")));
        kv(&mut db);
        let r = import_table(
            &mut db,
            &table(&[("2", "B"), ("3", "C")]),
            &plan(mode),
            &mut no_report(),
        )
        .unwrap();
        assert_eq!(r.read, 2, "{mode:?}");
        let got: Vec<String> = cells(&mut db, "SELECT id || ':' || v FROM t ORDER BY id")
            .into_iter()
            .map(|r| r[0].clone())
            .collect();
        assert_eq!(got.join("|"), want, "{mode:?}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_import_that_fails_stops_and_rolls_back_or_skips_and_logs() {
    final_forge::register_languages();
    let d = dir("errors");
    let mut db = open(&d.join("a.db"));
    kv(&mut db);
    // Row 1 is fine, row 2 is a duplicate: stop, and nothing stays.
    let err = import_table(
        &mut db,
        &table(&[("3", "C"), ("2", "B")]),
        &plan(Mode::Insert),
        &mut no_report(),
    )
    .unwrap_err();
    assert!(err.starts_with("row 2:"), "{err}");
    assert_eq!(
        one(&mut db, "SELECT count(*) FROM t"),
        "2",
        "the first row was rolled back with the rest"
    );
    // Skip: the bad row is logged, the others are written.
    let mut p = plan(Mode::Insert);
    p.on_error = OnError::Skip;
    let r = import_table(
        &mut db,
        &table(&[("3", "C"), ("2", "B"), ("4", "D")]),
        &p,
        &mut no_report(),
    )
    .unwrap();
    assert_eq!((r.written, r.skipped), (2, 1));
    assert!(r.errors[0].starts_with("row 2:"), "{:?}", r.errors);
    assert_eq!(one(&mut db, "SELECT count(*) FROM t"), "4");
    // Cancel rolls back too.
    let mut db2 = open(&d.join("b.db"));
    kv(&mut db2);
    let err = import_table(
        &mut db2,
        &table(&[("5", "x"), ("6", "y"), ("7", "z")]),
        &plan(Mode::Insert),
        &mut |p: &Progress| p.done < 2,
    )
    .unwrap_err();
    assert_eq!(err, CANCELLED);
    assert_eq!(one(&mut db2, "SELECT count(*) FROM t"), "2");
    // A mode that needs a key says so; an unmapped key is refused.
    let mut p = plan(Mode::Upsert);
    p.key.clear();
    assert!(
        import_table(&mut db2, &table(&[("1", "x")]), &p, &mut no_report())
            .unwrap_err()
            .contains("key")
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn null_tokens_and_date_formats_are_applied() {
    final_forge::register_languages();
    let d = dir("values");
    let mut db = open(&d.join("a.db"));
    db.exec("CREATE TABLE e (id integer PRIMARY KEY, name text, born date)")
        .unwrap();
    let t = Table {
        columns: vec!["id".into(), "name".into(), "born".into()],
        rows: vec![
            vec![
                Some("1".into()),
                Some("NA".into()),
                Some("31/12/1999".into()),
            ],
            vec![Some("2".into()), Some("x".into()), None],
        ],
        ..Table::default()
    };
    let mut p = ImportPlan::new(
        "e",
        vec![(0, "id".into()), (1, "name".into()), (2, "born".into())],
    );
    p.target_types = vec!["integer".into(), "text".into(), "date".into()];
    p.null_tokens = vec!["NA".into()];
    p.date_format = Some("%d/%m/%Y".into());
    import_table(&mut db, &t, &p, &mut no_report()).unwrap();
    assert_eq!(
        cells(&mut db, "SELECT id, name, born FROM e ORDER BY id"),
        [["1", "NULL", "1999-12-31"], ["2", "x", "NULL"]]
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_file_makes_a_new_table_and_exporting_then_importing_gives_the_same_data() {
    final_forge::register_languages();
    let d = dir("roundtrip");
    let mut src = people(&d.join("a.db"));
    let csv = export(&mut src, &ExportOptions::new(Fmt::Csv, Dialect::Sqlite));
    let t = import::read_delimited(&csv, ',', '"', true);
    let mut dst = open(&d.join("b.db"));
    let mut p = ImportPlan::new(
        "people",
        import::ImportPlan::map_by_name(&t.columns, &t.columns),
    );
    p.create = Some(import::new_table_def("people", &t, Dialect::Sqlite, &[]));
    p.target_types = p
        .create
        .as_ref()
        .unwrap()
        .columns
        .iter()
        .map(|c| c.data_type.clone())
        .collect();
    let r = import_table(&mut dst, &t, &p, &mut no_report()).unwrap();
    assert_eq!(r.written, 3);
    let spec = CompareSpec {
        left_sql: "SELECT * FROM people ORDER BY id".into(),
        right_sql: "SELECT * FROM people ORDER BY id".into(),
        key: vec!["id".into()],
    };
    let diff = compare_queries(&mut src, &mut dst, &spec, &mut no_report()).unwrap();
    assert!(diff.is_equal(), "{}", diff.summary());
    assert_eq!(diff.same, 3);
    // The same through JSON and a workbook.
    for fmt in [Fmt::Json, Fmt::JsonLines, Fmt::Xlsx] {
        let path = d.join(format!("p.{}", fmt.extension()));
        export_file(
            &mut src,
            "SELECT * FROM people ORDER BY id",
            &ExportOptions::new(fmt, Dialect::Sqlite),
            &path,
            &mut no_report(),
        )
        .unwrap();
        let t = import::read_file(&path, true).unwrap();
        let mut dst = open(&d.join(format!("c_{}.db", fmt.extension())));
        let mut p = ImportPlan::new("people", ImportPlan::map_by_name(&t.columns, &t.columns));
        p.create = Some(import::new_table_def("people", &t, Dialect::Sqlite, &[]));
        p.target_types = p
            .create
            .as_ref()
            .unwrap()
            .columns
            .iter()
            .map(|c| c.data_type.clone())
            .collect();
        import_table(&mut dst, &t, &p, &mut no_report()).unwrap();
        let diff = compare_queries(&mut src, &mut dst, &spec, &mut no_report()).unwrap();
        assert!(diff.is_equal(), "{fmt:?}: {}", diff.summary());
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_sql_script_is_run_in_one_transaction() {
    final_forge::register_languages();
    let d = dir("script");
    let mut db = open(&d.join("a.db"));
    let script = "CREATE TABLE s (id integer PRIMARY KEY);\nINSERT INTO s VALUES (1);\nINSERT INTO s VALUES (1);\nINSERT INTO s VALUES (2);\n";
    let err =
        import::run_script(&mut db, script, true, OnError::Stop, &mut no_report()).unwrap_err();
    assert!(
        err.contains("statement 3") && err.contains("line 3"),
        "{err}"
    );
    assert_eq!(
        cells(&mut db, "SELECT name FROM sqlite_master WHERE name = 's'").len(),
        0,
        "nothing was kept"
    );
    let r = import::run_script(&mut db, script, true, OnError::Skip, &mut no_report()).unwrap();
    assert_eq!((r.written, r.skipped), (3, 1));
    assert_eq!(one(&mut db, "SELECT count(*) FROM s"), "2");
    let _ = std::fs::remove_dir_all(d);
}
