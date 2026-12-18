//! Exporting a table or query: every text format, SQL export with the create statement,
//! encodings with their marks, paging through a big table with cancel, and Excel workbooks.

use crate::support_ff_ide_a_d_dbdata::{big, cells, dir, export, open, people};
use final_forge::dbdata::Db;
use final_forge::dbdata::formats::{Enc, ExportOptions, Fmt, LineEnd, export_file, export_query};
use final_forge::dbdata::{CANCELLED, Progress, import, no_report};
use final_forge::sqltools::ddl::{ColumnDef, TableDef};
use final_forge::sqltools::dialect::Dialect;

#[test]
fn every_text_format_writes_what_the_table_holds() {
    final_forge::register_languages();
    let d = dir("fmt");
    let mut db = people(&d.join("a.db"));
    let mut o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
    let csv = export(&mut db, &o);
    assert!(
        csv.starts_with(
            "id,name,note,score,active\n1,Ada Lovelace,\"first, \"\"quoted\"\"\",9.5,1\n"
        ),
        "{csv}"
    );
    assert!(csv.contains("\"two\nlines\""));
    o.null_text = "NULL".into();
    o.delimiter = ';';
    o.line_end = LineEnd::CrLf;
    o.header = false;
    let csv2 = export(&mut db, &o);
    assert!(
        csv2.starts_with("1;Ada Lovelace;\"first, \"\"quoted\"\"\";9.5;1\r\n2;Alan Turing;NULL;8"),
        "{csv2}"
    );
    let tsv = export(&mut db, &ExportOptions::new(Fmt::Tsv, Dialect::Sqlite));
    assert!(
        tsv.contains("1\tAda Lovelace\t") && tsv.contains("two lines"),
        "{tsv}"
    );
    let json = export(&mut db, &ExportOptions::new(Fmt::Json, Dialect::Sqlite));
    let v: serde_json::Value =
        serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}: {json}"));
    assert_eq!(v.as_array().unwrap().len(), 3);
    assert_eq!(v[0]["score"], serde_json::json!(9.5));
    assert!(v[1]["note"].is_null() && v[2]["score"].is_null());
    assert_eq!(v[2]["name"], "Zo\u{eb} M\u{fc}ller");
    let lines = export(
        &mut db,
        &ExportOptions::new(Fmt::JsonLines, Dialect::Sqlite),
    );
    assert_eq!(lines.lines().count(), 3);
    for l in lines.lines() {
        serde_json::from_str::<serde_json::Value>(l).unwrap();
    }
    let mut xo = ExportOptions::new(Fmt::Xml, Dialect::Sqlite);
    xo.table = "people".into();
    let xml = export(&mut db, &xo);
    assert!(
        xml.contains("<people>")
            && xml.contains("<row><id>1</id><name>Ada Lovelace</name>")
            && xml.contains("<note nil=\"true\"/>")
            && xml.trim_end().ends_with("</people>"),
        "{xml}"
    );
    let html = export(&mut db, &ExportOptions::new(Fmt::Html, Dialect::Sqlite));
    assert!(
        html.contains("<th>name</th>")
            && html.contains("<td>Ada Lovelace</td>")
            && html.contains("&quot;quoted&quot;"),
        "{html}"
    );
    let md = export(&mut db, &ExportOptions::new(Fmt::Markdown, Dialect::Sqlite));
    assert!(
        md.starts_with(
            "| id | name | note | score | active |\n| ---: | --- | --- | ---: | ---: |\n"
        ),
        "{md}"
    );
    let mut so = ExportOptions::new(Fmt::SqlInsert, Dialect::Sqlite);
    so.table = "people".into();
    so.batch = 2;
    let sql = export(&mut db, &so);
    assert_eq!(
        sql.matches("INSERT INTO people").count(),
        2,
        "three rows in batches of two: {sql}"
    );
    assert!(sql.contains("'first, \"quoted\"'") && sql.contains("NULL"));
    // The script loads into another database and gives the same rows.
    let mut other = open(&d.join("b.db"));
    other.exec("CREATE TABLE people (id integer PRIMARY KEY, name text NOT NULL, note text, score real, active integer)").unwrap();
    for s in final_forge::sqlrun::split::split(&sql) {
        other.exec(&s.text).unwrap();
    }
    assert_eq!(
        cells(&mut other, "SELECT * FROM people ORDER BY id"),
        cells(&mut db, "SELECT * FROM people ORDER BY id")
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn sql_export_can_carry_the_create_and_the_encodings_are_written_with_their_marks() {
    final_forge::register_languages();
    let d = dir("enc");
    let mut db = people(&d.join("a.db"));
    let mut so = ExportOptions::new(Fmt::SqlInsert, Dialect::Sqlite);
    so.table = "people".into();
    so.include_ddl = true;
    let mut def = TableDef::new("people");
    def.columns = vec![
        ColumnDef::new("id", "INTEGER"),
        ColumnDef::new("name", "TEXT"),
    ];
    def.primary_key = vec!["id".into()];
    so.def = Some(def);
    let sql = export(&mut db, &so);
    assert!(sql.starts_with("CREATE TABLE people"), "{sql}");
    let mut o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
    for (enc, mark) in [
        (Enc::Utf8Bom, vec![0xEF, 0xBB, 0xBF]),
        (Enc::Utf16Le, vec![0xFF, 0xFE]),
    ] {
        o.encoding = enc;
        let path = d.join(format!("{enc:?}.csv"));
        export_file(
            &mut db,
            "SELECT * FROM people ORDER BY id",
            &o,
            &path,
            &mut no_report(),
        )
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&mark), "{enc:?}");
        assert_eq!(
            bytes
                .windows(mark.len())
                .filter(|w| *w == mark.as_slice())
                .count(),
            1,
            "the mark once, not on every page"
        );
        let back = import::decode(&bytes);
        assert!(back.contains("Zo\u{eb} M\u{fc}ller"), "{enc:?}: {back}");
    }
    o.encoding = Enc::Windows1252;
    let path = d.join("w.csv");
    export_file(
        &mut db,
        "SELECT * FROM people ORDER BY id",
        &o,
        &path,
        &mut no_report(),
    )
    .unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.contains(&0xEB), "\u{eb} is one byte in Windows-1252");
    assert!(import::decode(&bytes).contains("Zo\u{eb} M\u{fc}ller"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn export_pages_through_a_big_table_and_can_be_cancelled() {
    final_forge::register_languages();
    let d = dir("pages");
    let mut db = open(&d.join("a.db"));
    big(&mut db);
    let mut o = ExportOptions::new(Fmt::Csv, Dialect::Sqlite);
    o.page = 700;
    let mut out = Vec::new();
    let mut calls = 0;
    let r = export_query(
        &mut db,
        "SELECT * FROM big ORDER BY id",
        &o,
        &mut out,
        &mut |_: &Progress| {
            calls += 1;
            true
        },
    )
    .unwrap();
    assert_eq!(r.rows, 10_000);
    assert_eq!(String::from_utf8(out).unwrap().lines().count(), 10_001);
    assert_eq!(calls, 15, "ten thousand rows in pages of 700");
    let mut out = Vec::new();
    let err = export_query(
        &mut db,
        "SELECT * FROM big ORDER BY id",
        &o,
        &mut out,
        &mut |p: &Progress| p.done < 1400,
    )
    .unwrap_err();
    assert_eq!(err, CANCELLED);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_workbook_is_written_and_read_back() {
    final_forge::register_languages();
    let d = dir("xlsx");
    let mut db = people(&d.join("a.db"));
    let path = d.join("p.xlsx");
    let r = export_file(
        &mut db,
        "SELECT * FROM people ORDER BY id",
        &ExportOptions::new(Fmt::Xlsx, Dialect::Sqlite),
        &path,
        &mut no_report(),
    )
    .unwrap();
    assert_eq!(r.rows, 3);
    let t = import::read_file(&path, true).unwrap();
    assert_eq!(t.columns, ["id", "name", "note", "score", "active"]);
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[0][1].as_deref(), Some("Ada Lovelace"));
    assert_eq!(t.rows[0][2].as_deref(), Some("first, \"quoted\""));
    assert_eq!(t.rows[0][3].as_deref(), Some("9.5"));
    assert_eq!(t.rows[1][2], None, "NULL is an empty cell");
    assert_eq!(t.rows[2][1].as_deref(), Some("Zo\u{eb} M\u{fc}ller"));
    assert_eq!(
        import::xlsx_sheets(&std::fs::read(&path).unwrap()).unwrap(),
        ["Result"]
    );
    // Parquet is DuckDB's.
    let err = export_file(
        &mut db,
        "SELECT * FROM people",
        &ExportOptions::new(Fmt::Parquet, Dialect::Sqlite),
        &d.join("p.parquet"),
        &mut no_report(),
    )
    .unwrap_err();
    assert!(err.contains("DuckDB"), "{err}");
    let _ = std::fs::remove_dir_all(d);
}
