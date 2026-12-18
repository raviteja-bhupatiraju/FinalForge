//! Exporting records as CSV, JSON, HTML and XML, and the parallel sort and export.
#![cfg(feature = "db-csv")]

use super::db_support::{PEOPLE, add_people, form, temp};
use ccl::db;
use ccl::prelude::*;

#[test]
fn records_export_as_csv_json_html_and_xml() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    add_people(&mut app, people);
    db::append_record(
        &mut app,
        people,
        &[Some(5.into()), Some("O'Neil, \"Tip\"".into()), None],
    )
    .unwrap();
    let o = db::export::ExportOptions::default();
    let csv = db::export::export_data_set(&app, people, db::ExportFormat::Csv, &o).unwrap();
    assert!(csv.starts_with("id,name,age\r\n1,Ada,36\r\n"), "{csv}");
    assert!(csv.contains("5,\"O'Neil, \"\"Tip\"\"\",\r\n"), "{csv}");
    let json = db::export::export_data_set(&app, people, db::ExportFormat::Json, &o).unwrap();
    assert!(
        json.contains("{\"id\": 1, \"name\": \"Ada\", \"age\": 36}")
            && json.contains("\"age\": null"),
        "{json}"
    );
    let parsed = db::memory::parse_records(&json).unwrap();
    assert_eq!(parsed.1.len(), 5, "the JSON reads back");
    let html = db::export::export_data_set(&app, people, db::ExportFormat::Html, &o).unwrap();
    assert!(
        html.contains("<th>name</th>") && html.contains("<td>Grace</td>"),
        "{html}"
    );
    let xml = db::export::export_data_set(&app, people, db::ExportFormat::Xml, &o).unwrap();
    assert!(
        xml.contains("<record><id>1</id><name>Ada</name><age>36</age></record>")
            && xml.contains("<age/>"),
        "{xml}"
    );
    // The component writes a file.
    let file = temp("out.csv", "");
    let ex = app.create::<db::DataSetExporter>(Some(f));
    app[ex].data_set = Some(people);
    app[ex].file_name = file.to_string_lossy().to_string();
    app[ex].delimiter = ";".into();
    app[ex].execute(&app).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("id;name;age")
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Before/after of the parallel sort and export (`cargo test --release -- --ignored par_bench --nocapture`).
/// The serial run is the same code with the worker limit at 1; both must give the same bytes.
#[test]
#[ignore = "tool: prints sort and export timings of a 300000-row set (cargo test --release -- --ignored par_bench --nocapture)"]
fn par_bench_sort_and_export_of_a_big_set() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    let n: i64 = std::env::var("PAR_ROWS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300_000);
    for i in 0..n {
        let name = format!("name{:06}", (i * 7919) % 100_003);
        db::append_record(
            &mut app,
            people,
            &[
                Some(i.into()),
                Some(name.into()),
                Some(((i * 31) % 90).into()),
            ],
        )
        .unwrap();
    }
    let o = db::export::ExportOptions::default();
    let mut out = Vec::new();
    for limit in [1usize, 0] {
        ccl::par::set_worker_limit(limit);
        let t = std::time::Instant::now();
        db::with_data_set(&mut app, people, |_, ds| {
            ds.core_mut().set_index_field_names("name");
            Ok(())
        })
        .unwrap();
        let sort_ms = t.elapsed().as_secs_f64() * 1e3;
        let t = std::time::Instant::now();
        let csv = db::export::export_data_set(&app, people, db::ExportFormat::Csv, &o).unwrap();
        let csv_ms = t.elapsed().as_secs_f64() * 1e3;
        let t = std::time::Instant::now();
        let json = db::export::export_data_set(&app, people, db::ExportFormat::Json, &o).unwrap();
        let json_ms = t.elapsed().as_secs_f64() * 1e3;
        println!(
            "workers={} rows={n} sort {sort_ms:.1} ms, csv {csv_ms:.1} ms, json {json_ms:.1} ms",
            ccl::par::workers()
        );
        out.push((csv, json));
        db::with_data_set(&mut app, people, |_, ds| {
            ds.core_mut().set_index_field_names("");
            Ok(())
        })
        .unwrap();
    }
    ccl::par::set_worker_limit(0);
    assert!(out[0] == out[1], "parallel export differs from serial");
}

/// A set big enough for the parallel export path gives the same bytes as the serial one.
#[test]
fn a_big_export_is_the_same_serial_and_parallel() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    for i in 0..20_000i64 {
        let row = [
            Some(i.into()),
            Some(format!("name{}", (i * 7919) % 1009).into()),
            Some((i % 90).into()),
        ];
        db::append_record(&mut app, people, &row).unwrap();
    }
    let o = db::export::ExportOptions::default();
    let export = |app: &App, format| db::export::export_data_set(app, people, format, &o).unwrap();
    ccl::par::set_worker_limit(1);
    let serial = (
        export(&app, db::ExportFormat::Csv),
        export(&app, db::ExportFormat::Json),
    );
    ccl::par::set_worker_limit(0);
    let parallel = (
        export(&app, db::ExportFormat::Csv),
        export(&app, db::ExportFormat::Json),
    );
    assert!(serial.0.len() > 100_000);
    assert!(serial == parallel, "parallel export differs from serial");
}
