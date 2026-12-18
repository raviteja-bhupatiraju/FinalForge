//! Exact decimals (`db-decimal`) and typed dates, times, time zones and
//! GUIDs (`db-datetime`), FireDAC's `ftFMTBcd`, `ftDate`, `ftTimeStampOffset`
//! and `ftGuid`, against SQLite files: values keep every digit and
//! their zone through reading, editing, filtering, sorting, parameters, the
//! bridge's and the engine parameters' text forms, `DisplayFormat` and `.rfm`
//! streaming.  PostgreSQL and MySQL run when `CCL_TEST_PG` / `CCL_TEST_MYSQL`
//! name a server.  Run with `--features db-decimal,db-datetime`.
#![cfg(all(feature = "db-sqlite", feature = "db-decimal", feature = "db-datetime"))]

use ccl::db::temporal::{Date, DateTime, Time};
use ccl::db::{self, DataOp, Decimal, FieldKind, FieldValue, Guid, Timestamp};
use ccl::prelude::*;

fn db_file(name: &str, ext: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_types_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.{ext}"))
}

fn d(s: &str) -> FieldValue {
    FieldValue::Decimal(Decimal::parse(s).unwrap())
}

fn core(app: &App, id: ComponentId) -> &db::DataSetCore {
    db::data_set(app, id).unwrap()
}

/// A form with `Db` (an SQLite file made with `ddl`) and `body`.
fn sqlite_form(app: &mut App, name: &str, ddl: &str, body: &str) -> ComponentId {
    let file = db_file(name, "db");
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object Db: SQLiteConnection\n    DatabaseName = '{}'\n  end\n{body}end\n",
        file.display()
    );
    let r = ccl::rfm::load_into(app, f, &rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f.id(), "Db")
        .unwrap();
    app[conn].execute(ddl).unwrap();
    app.show_form(f);
    app.idle();
    f.id()
}

/// A table dataset `name` on table `table` with `props`.
fn table(name: &str, table: &str, props: &str) -> String {
    format!(
        "  object {name}: SQLiteTable\n    Connection = Db\n    TableName = '{table}'\n{props}    Active = True\n  end\n"
    )
}

/// The first field of each record of `t`, in the order it shows them.
fn firsts(app: &App, t: ComponentId) -> Vec<i64> {
    let c = core(app, t);
    c.records().map(|r| r.values[0].as_integer()).collect()
}

// ---- decimals -------------------------------------------------------------

/// `price` is `DECIMAL(10,2)` (a float to SQLite), `big` a decimal in a TEXT
/// column (every digit kept), `cash` money.
const DECIMALS: &str =
    "create table t (id integer primary key, price decimal(10,2), big decimal text, cash money);
insert into t values (1, 12.5, '1234567890123456789012345678.123456789', 3.1);
insert into t values (2, 0.1, '1234567890123456789012345.2', null);
insert into t values (3, 0.2, '1234567890123456789012345.1', 7);";

#[test]
fn decimals_are_read_exactly_and_shown_with_their_scale() {
    let mut app = App::headless();
    let f = sqlite_form(&mut app, "dec_read", DECIMALS, &table("T", "t", ""));
    let t = app.find_component(f, "T").unwrap();
    let c = core(&app, t);
    let kinds: Vec<FieldKind> = c.fields().iter().map(|x| x.kind).collect();
    assert_eq!(
        kinds,
        [
            FieldKind::Integer,
            FieldKind::Decimal,
            FieldKind::Decimal,
            FieldKind::Currency
        ]
    );
    // 12.5 in a DECIMAL(10,2) column is 12.50; the 30-digit text is whole.
    assert_eq!(c.get("price").display(), "12.50");
    assert_eq!(
        c.get("big").display(),
        "1234567890123456789012345678.123456789"
    );
    assert_eq!(
        c.get("cash").display(),
        "3.10",
        "a currency shows two decimals"
    );
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(core(&app, t).get("price").display(), "0.10");
    assert!(core(&app, t).get("cash").is_null());
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(core(&app, t).get("cash").display(), "7.00");
    // The sum is exact where floats are not (12.5 + 0.1 + 0.2).
    let sum = Decimal::sum(core(&app, t).records().map(|r| r.values[1].as_decimal())).unwrap();
    assert_eq!(sum.to_string(), "12.80");
    // `Sum` and `Avg` of the column are exact too (the average has four more decimals).
    assert_eq!(
        core(&app, t).aggregate("price", db::Aggregate::Sum),
        d("12.80")
    );
    assert_eq!(
        core(&app, t)
            .aggregate("price", db::Aggregate::Avg)
            .display(),
        "4.266667"
    );
    assert_eq!(
        core(&app, t).aggregate("price", db::Aggregate::Max),
        d("12.5")
    );
    assert_eq!(
        core(&app, t)
            .aggregate("price", db::Aggregate::Min)
            .display(),
        "0.10"
    );
    assert_eq!(core(&app, t).get("price").as_float(), 0.2);
    assert_eq!(
        core(&app, t).get("big").as_decimal().to_string(),
        "1234567890123456789012345.1"
    );
}

#[test]
fn decimals_filter_and_sort_by_value_not_by_float() {
    let mut app = App::headless();
    let body = format!(
        "{}{}{}",
        table("Sorted", "t", "    IndexFieldNames = 'big'\n"),
        table(
            "Exact",
            "t",
            "    Filter = 'big = ''1234567890123456789012345.1'''\n    Filtered = True\n"
        ),
        table(
            "Price",
            "t",
            "    Filter = 'price = 0.1'\n    Filtered = True\n"
        ),
    );
    let f = sqlite_form(&mut app, "dec_sort", DECIMALS, &body);
    let sorted = app.find_component(f, "Sorted").unwrap();
    // `...45.1` < `...45.2` (the same float) < the 30-digit one.
    assert_eq!(firsts(&app, sorted), [3, 2, 1]);
    let exact = app.find_component(f, "Exact").unwrap();
    assert_eq!(
        firsts(&app, exact),
        [3],
        "one record, though both are the same float"
    );
    let price = app.find_component(f, "Price").unwrap();
    assert_eq!(firsts(&app, price), [2], "0.10 equals the literal 0.1");
}

#[test]
fn decimals_are_edited_and_written_back_exactly() {
    let mut app = App::headless();
    let f = sqlite_form(&mut app, "dec_edit", DECIMALS, &table("T", "t", ""));
    let t = app.find_component(f, "T").unwrap();
    db::apply(&mut app, t, DataOp::Append).unwrap();
    db::set_value(
        &mut app,
        t,
        "price",
        FieldValue::parse(FieldKind::Decimal, "7.15").unwrap(),
    )
    .unwrap();
    db::set_value(&mut app, t, "big", d("-0.000000000000000000000000000001")).unwrap();
    db::set_value(
        &mut app,
        t,
        "cash",
        FieldValue::parse(FieldKind::Currency, "19.99999").unwrap(),
    )
    .unwrap();
    db::apply(&mut app, t, DataOp::Post).unwrap();
    db::apply(&mut app, t, DataOp::Refresh).unwrap();
    db::apply(&mut app, t, DataOp::Last).unwrap();
    let c = core(&app, t);
    assert_eq!(c.get("price").display(), "7.15");
    assert_eq!(c.get("big").display(), "-0.000000000000000000000000000001");
    // A currency keeps four decimals, rounded.
    assert_eq!(c.get("cash").display(), "20.00");
    // Typed text: a decimal field takes what is typed, and says what is wrong.
    assert!(FieldValue::parse(FieldKind::Decimal, "12,5").is_err());
    assert_eq!(
        FieldValue::parse(FieldKind::Decimal, "").unwrap(),
        FieldValue::Null
    );
    // The accessors read other types as far as they can.
    assert_eq!(FieldValue::Integer(3).as_decimal().to_string(), "3");
    assert_eq!(FieldValue::Float(0.1).as_decimal().to_string(), "0.1");
    assert_eq!(
        FieldValue::Text("1.50".into()).as_decimal().to_string(),
        "1.50"
    );
    assert_eq!(FieldValue::Null.as_decimal().to_string(), "0");
    assert_eq!(
        FieldValue::Float(3.14158).as_currency().to_string(),
        "3.1416"
    );
}

#[test]
fn decimal_parameters_bind_exactly() {
    let mut app = App::headless();
    let body = "  object Q: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id from t where big = :b')\n  end\n";
    let f = sqlite_form(&mut app, "dec_params", DECIMALS, body);
    let q = app.find::<ccl::db::sqlite::SQLiteQuery>(f, "Q").unwrap();
    app[q]
        .param_by_name("b")
        .set_value(Decimal::parse("1234567890123456789012345.2").unwrap());
    app.open_data_set(q).unwrap();
    assert_eq!(
        firsts(&app, q.id()),
        [2],
        "not the record with the same float, 45.1"
    );
    app[q]
        .param_by_name("b")
        .set_value(Decimal::parse("1234567890123456789012345678.123456789").unwrap());
    db::apply(&mut app, q.id(), DataOp::Refresh).unwrap();
    assert_eq!(firsts(&app, q.id()), [1]);
}

// ---- dates, times, zones and GUIDs ------------------------------------------------

/// Dates as SQLite keeps them: ISO text, a Unix time (integer seconds), a
/// Julian day (a float).
const TIMES: &str = "create table e (id integer primary key, d date, t time, dt datetime, ts timestamptz, g guid);
insert into e values (1, '2024-02-29', '13:45:30.5', '2024-02-29 23:59:59.999999', '2024-02-29 13:45:30+02:00', 'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11');
insert into e values (2, '1969-12-31', '00:00:00', '1969-12-31 23:59:59', '2024-03-01 00:30:00Z', null);
insert into e values (3, null, null, 1709214330, 2460370.5, null);
insert into e values (4, null, null, null, '2024-03-01 02:00:00+03:00', null);";

#[test]
fn dates_times_zones_and_guids_are_typed() {
    let mut app = App::headless();
    let f = sqlite_form(&mut app, "times_read", TIMES, &table("T", "e", ""));
    let t = app.find_component(f, "T").unwrap();
    let c = core(&app, t);
    let kinds: Vec<FieldKind> = c.fields().iter().map(|x| x.kind).collect();
    assert_eq!(
        kinds,
        [
            FieldKind::Integer,
            FieldKind::Date,
            FieldKind::Time,
            FieldKind::DateTime,
            FieldKind::Timestamp,
            FieldKind::Guid
        ]
    );
    assert_eq!(
        c.get("d"),
        FieldValue::Date(Date::parse("2024-02-29").unwrap())
    );
    assert_eq!(c.get("t").display(), "13:45:30.5");
    assert_eq!(c.get("dt").display(), "2024-02-29 23:59:59.999999");
    // The zone it was written with is kept; it is the same instant as UTC.
    assert_eq!(c.get("ts").display(), "2024-02-29 13:45:30+02:00");
    let FieldValue::Timestamp(ts) = c.get("ts") else {
        panic!("not a timestamp")
    };
    assert_eq!(ts.utc().to_string(), "2024-02-29 11:45:30");
    assert_eq!(ts, ts.to_utc());
    assert_eq!(c.get("g").display(), "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11");
    assert_eq!(
        c.get("g").as_guid(),
        Some(Guid::parse("{A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11}").unwrap())
    );
    // Before 1970.
    db::apply(&mut app, t, DataOp::Next).unwrap();
    let c = core(&app, t);
    assert_eq!(c.get("d"), FieldValue::Date(Date(-1)));
    assert_eq!(c.get("ts").display(), "2024-03-01 00:30:00+00:00");
    // A Unix time and a Julian day, SQLite's two other ways.
    db::apply(&mut app, t, DataOp::Next).unwrap();
    let c = core(&app, t);
    assert_eq!(c.get("dt").display(), "2024-02-29 13:45:30");
    assert_eq!(c.get("ts").display(), "2024-03-01 00:00:00+00:00");
    assert!(c.get("d").is_null());
    // The CCL's date and time for a picker.
    let dt = c.get("dt").as_date_time().unwrap();
    assert_eq!(
        (
            dt.date.year,
            dt.date.month,
            dt.date.day,
            dt.time.hour,
            dt.time.minute
        ),
        (2024, 2, 29, 13, 45)
    );
}

#[test]
fn moments_compare_by_instant_across_zones() {
    let mut app = App::headless();
    // 15:00 at +05:00 is 10:00 UTC: 11:45 UTC on the 29th is after it, though
    // its text sorts before.
    let body = format!(
        "{}{}{}{}",
        table("ByInstant", "e", "    IndexFieldNames = 'ts'\n"),
        table(
            "After",
            "e",
            "    Filter = 'ts > ''2024-02-29 15:00:00+05:00'''\n    Filtered = True\n"
        ),
        table(
            "Dates",
            "e",
            "    Filter = 'd >= ''2024-01-01'''\n    Filtered = True\n"
        ),
        table(
            "Early",
            "e",
            "    Filter = 'dt < ''1970-01-01'''\n    Filtered = True\n"
        ),
    );
    let f = sqlite_form(&mut app, "times_cmp", TIMES, &body);
    let by = app.find_component(f, "ByInstant").unwrap();
    // 11:45Z Feb 29, 23:00Z Feb 29 (the +03:00 one), 00:00Z, 00:30Z; 12 NULL first.
    assert_eq!(firsts(&app, by), [1, 4, 3, 2]);
    let after = app.find_component(f, "After").unwrap();
    assert_eq!(firsts(&app, after), [1, 2, 3, 4]);
    let dates = app.find_component(f, "Dates").unwrap();
    assert_eq!(firsts(&app, dates), [1]);
    let early = app.find_component(f, "Early").unwrap();
    assert_eq!(firsts(&app, early), [2]);
}

#[test]
fn typed_moments_are_edited_and_written_back_with_their_zone() {
    let mut app = App::headless();
    let f = sqlite_form(&mut app, "times_edit", TIMES, &table("T", "e", ""));
    let t = app.find_component(f, "T").unwrap();
    db::apply(&mut app, t, DataOp::Append).unwrap();
    db::set_value(
        &mut app,
        t,
        "d",
        FieldValue::parse(FieldKind::Date, "2000-02-29").unwrap(),
    )
    .unwrap();
    db::set_value(
        &mut app,
        t,
        "t",
        FieldValue::Time(Time::parse("23:59:59.000001").unwrap()),
    )
    .unwrap();
    db::set_value(
        &mut app,
        t,
        "dt",
        FieldValue::DateTime(DateTime::parse("2024-03-01 00:00:00.000001").unwrap()),
    )
    .unwrap();
    db::set_value(
        &mut app,
        t,
        "ts",
        FieldValue::Timestamp(Timestamp::parse("2024-03-01 08:00:00-05:30").unwrap()),
    )
    .unwrap();
    db::set_value(
        &mut app,
        t,
        "g",
        FieldValue::parse(FieldKind::Guid, "{00000000-0000-4000-8000-000000000001}").unwrap(),
    )
    .unwrap();
    db::apply(&mut app, t, DataOp::Post).unwrap();
    db::apply(&mut app, t, DataOp::Refresh).unwrap();
    db::apply(&mut app, t, DataOp::Last).unwrap();
    let c = core(&app, t);
    assert_eq!(c.get("d").display(), "2000-02-29");
    assert_eq!(c.get("t").display(), "23:59:59.000001");
    assert_eq!(c.get("dt").display(), "2024-03-01 00:00:00.000001");
    assert_eq!(
        c.get("ts").display(),
        "2024-03-01 08:00:00-05:30",
        "the zone it was written with"
    );
    assert_eq!(c.get("g").display(), "00000000-0000-4000-8000-000000000001");
    assert!(FieldValue::parse(FieldKind::Date, "2023-02-29").is_err());
    assert!(FieldValue::parse(FieldKind::Guid, "nope").is_err());
}

#[test]
fn date_and_guid_parameters_bind_typed() {
    let mut app = App::headless();
    let body = "  object Q: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id from e where d = :d')\n  end\n  object G: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id from e where g = :g')\n  end\n";
    let f = sqlite_form(&mut app, "times_params", TIMES, body);
    let q = app.find::<ccl::db::sqlite::SQLiteQuery>(f, "Q").unwrap();
    app[q]
        .param_by_name("d")
        .set_value(Date::parse("1969-12-31").unwrap());
    app.open_data_set(q).unwrap();
    assert_eq!(firsts(&app, q.id()), [2]);
    let g = app.find::<ccl::db::sqlite::SQLiteQuery>(f, "G").unwrap();
    app[g]
        .param_by_name("g")
        .set_value(Guid::parse("a0eebc999c0b4ef8bb6d6bb9bd380a11").unwrap());
    app.open_data_set(g).unwrap();
    assert_eq!(firsts(&app, g.id()), [1]);
}

// ---- the text forms ----------------------------------------------------------------

#[test]
fn typed_values_round_trip_through_every_text_form() {
    let values = vec![
        FieldValue::Null,
        FieldValue::Integer(-3),
        FieldValue::Text("plain".into()),
        d("123456789012345678901234567890123456.78"),
        d("-0.0000001"),
        FieldValue::Date(Date::parse("0001-01-01").unwrap()),
        FieldValue::Time(Time::parse("838:59:59").unwrap()),
        FieldValue::DateTime(DateTime::parse("2024-02-29 23:59:59.999999").unwrap()),
        FieldValue::Timestamp(Timestamp::parse("2024-02-29 13:45:30.5+02:00").unwrap()),
        FieldValue::Guid(Guid::parse("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11").unwrap()),
    ];
    // The engines' parameters.
    for v in &values {
        assert_eq!(&db::params::decode(&db::params::encode(v)), v, "{v:?}");
    }
    // The data package's bridge.
    let mut w = db::bridge::Writer(Vec::new());
    w.values(&values);
    let back = db::bridge::Reader::new(&w.0).values().unwrap();
    assert_eq!(back, values);
    // A timestamp keeps its zone through the bridge (equality is by instant).
    let FieldValue::Timestamp(ts) = &back[8] else {
        panic!("not a timestamp")
    };
    assert_eq!(ts.offset, 120);
    // JSON and the delta's forms (a MemDataSet, through its JSON text).
    for v in &values {
        let json = db::memory::json_value(v);
        assert!(
            json.starts_with('"') || matches!(v, FieldValue::Null | FieldValue::Integer(_)),
            "{json}"
        );
    }
}

#[test]
fn a_memdataset_keeps_typed_values_in_its_json_and_binary_files() {
    let fields = vec![
        db::Field::new("n", FieldKind::Decimal),
        db::Field::new("c", FieldKind::Currency),
        db::Field::new("d", FieldKind::Date),
        db::Field::new("t", FieldKind::Time),
        db::Field::new("dt", FieldKind::DateTime),
        db::Field::new("ts", FieldKind::Timestamp),
        db::Field::new("g", FieldKind::Guid),
    ];
    let first = vec![
        d("12345678901234567890123456.12345678"),
        d("3.10"),
        FieldValue::Date(Date::parse("2024-02-29").unwrap()),
        FieldValue::Time(Time::parse("13:45:30.5").unwrap()),
        FieldValue::DateTime(DateTime::parse("2024-02-29 23:59:59.999999").unwrap()),
        FieldValue::Timestamp(Timestamp::parse("2024-02-29 13:45:30-05:30").unwrap()),
        FieldValue::Guid(Guid::parse("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11").unwrap()),
    ];
    let rows = vec![
        db::Row {
            key: None,
            values: first.clone(),
        },
        db::Row {
            key: None,
            values: vec![FieldValue::Null; 7],
        },
    ];
    let mut m = db::MemDataSet::default();
    m.load_records(fields.clone(), rows).unwrap();
    let json = m.to_json();
    for t in [
        "ftFMTBcd",
        "ftCurrency",
        "ftDate",
        "ftTime",
        "ftDateTime",
        "ftTimeStampOffset",
        "ftGuid",
    ] {
        assert!(json.contains(t), "{t} in {json}");
    }
    let (mut from_json, mut from_binary) = (db::MemDataSet::default(), db::MemDataSet::default());
    from_json.load_from_json(&json).unwrap();
    from_binary.load_from_binary(&m.to_binary()).unwrap();
    for (name, copy) in [("json", &from_json), ("binary", &from_binary)] {
        let kinds: Vec<FieldKind> = copy.data().fields().iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            fields.iter().map(|f| f.kind).collect::<Vec<_>>(),
            "{name}"
        );
        let got: Vec<Vec<FieldValue>> = copy.data().records().map(|r| r.values.clone()).collect();
        assert_eq!(got[0], first, "{name}");
        assert!(got[1].iter().all(FieldValue::is_null), "{name}");
        // The zone it was written with, not only the instant.
        assert_eq!(got[0][5].display(), "2024-02-29 13:45:30-05:30", "{name}");
        assert_eq!(
            got[0][0].display(),
            "12345678901234567890123456.12345678",
            "{name}"
        );
    }
}

#[test]
fn display_formats_show_decimals_and_dates_the_way_delphi_does() {
    let mut pf = db::PersistentField::for_field(&db::Field::new("price", FieldKind::Decimal));
    assert_eq!(
        pf.alignment,
        Alignment::RightJustify,
        "numbers right, as Delphi"
    );
    pf.display_format = "#,##0.00".into();
    // Exact: more digits than a float has.
    assert_eq!(
        pf.display(&d("12345678901234567890.125")),
        "12,345,678,901,234,567,890.13"
    );
    assert_eq!(pf.display(&d("-0.004")), "0.00");
    pf.display_format = "dd.mm.yyyy".into();
    assert_eq!(
        pf.display(&FieldValue::Date(Date::parse("2024-02-29").unwrap())),
        "29.02.2024"
    );
    assert_eq!(pf.display(&FieldValue::Null), "");
    // The field types that name them.
    assert_eq!(db::FieldType::FmtBcd.kind(), FieldKind::Decimal);
    assert_eq!(db::FieldType::Bcd.kind(), FieldKind::Decimal);
    assert_eq!(db::FieldType::Currency.kind(), FieldKind::Currency);
    assert_eq!(db::FieldType::Date.kind(), FieldKind::Date);
    assert_eq!(db::FieldType::TimeStampOffset.kind(), FieldKind::Timestamp);
    assert_eq!(db::FieldType::Guid.kind(), FieldKind::Guid);
    assert_eq!(
        db::FieldType::of_kind(FieldKind::Decimal),
        db::FieldType::FmtBcd
    );
}

#[test]
fn persistent_field_types_stream_in_the_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  object Db: SQLiteConnection\n    DatabaseName = ':memory:'\n  end\n  object T: SQLiteTable\n    Connection = Db\n    TableName = 't'\n    Fields = <\n      item\n        FieldName = 'price'\n        DataType = ftFMTBcd\n        DisplayFormat = '#,##0.00'\n      end\n      item\n        FieldName = 'seen'\n        DataType = ftTimeStampOffset\n      end\n      item\n        FieldName = 'uid'\n        DataType = ftGuid\n      end>\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let text = ccl::rfm::write(&app, f);
    for want in [
        "DataType = ftFMTBcd",
        "DataType = ftTimeStampOffset",
        "DataType = ftGuid",
        "DisplayFormat = '#,##0.00'",
    ] {
        assert!(text.contains(want), "{want} in\n{text}");
    }
}

// ---- servers (when a test server is named) -------------------------------------------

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

/// Makes a table of every type on a server, reads it as typed values and
/// writes a typed value back.
fn server_types(env_name: &str, conn_class: &str, table_class: &str, ddl: &[&str], numeric: &str) {
    let Ok(env) = std::env::var(env_name) else {
        println!("{conn_class} types: skipped ({env_name} is not set)");
        return;
    };
    let mut app = App::headless();
    let conn = server_connection(&mut app, conn_class, &env);
    for sql in ddl {
        ccl::db::transaction::exec_sql(&mut app, conn, sql)
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    let mut c = app.classes.construct(table_class).unwrap();
    c.set_prop("Connection", Value::Ref(Some(conn))).unwrap();
    c.set_prop("TableName", Value::Str("ccl_types".into()))
        .unwrap();
    let t = app.insert_boxed(c, None);
    app.open_data_set(t).unwrap();
    let c = core(&app, t);
    assert_eq!(
        c.get(numeric).display(),
        "12345678901234567890123456.1234567890"
    );
    assert_eq!(c.get("d").display(), "2024-02-29");
    assert_eq!(c.get("tm").display(), "13:45:30.5");
    assert_eq!(c.get("ts").display(), "2024-02-29 23:59:59.999999");
    db::apply(&mut app, t, DataOp::Append).unwrap();
    db::set_value(&mut app, t, "id", FieldValue::Integer(2)).unwrap();
    db::set_value(&mut app, t, numeric, d("-0.0000000001")).unwrap();
    db::apply(&mut app, t, DataOp::Post).unwrap();
    db::apply(&mut app, t, DataOp::Refresh).unwrap();
    db::apply(&mut app, t, DataOp::Last).unwrap();
    assert_eq!(core(&app, t).get(numeric).display(), "-0.0000000001");
}

#[cfg(feature = "db-postgres")]
#[test]
fn postgresql_types() {
    server_types(
        "CCL_TEST_PG",
        "PostgreSQLConnection",
        "PostgreSQLTable",
        &[
            "DROP TABLE IF EXISTS ccl_types",
            "CREATE TABLE ccl_types (id integer PRIMARY KEY, n numeric(38,10), d date, tm time, ts timestamp, tz timestamptz, g uuid, m money)",
            "INSERT INTO ccl_types VALUES (1, 12345678901234567890123456.1234567890, '2024-02-29', '13:45:30.5', '2024-02-29 23:59:59.999999', '2024-02-29 13:45:30+02', 'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11', 12.34)",
        ],
        "n",
    );
}

#[cfg(feature = "db-mysql")]
#[test]
fn mysql_types() {
    server_types(
        "CCL_TEST_MYSQL",
        "MySQLConnection",
        "MySQLTable",
        &[
            "DROP TABLE IF EXISTS ccl_types",
            "CREATE TABLE ccl_types (id integer PRIMARY KEY, n decimal(38,10), d date, tm time(1), ts datetime(6))",
            "INSERT INTO ccl_types VALUES (1, 12345678901234567890123456.1234567890, '2024-02-29', '13:45:30.5', '2024-02-29 23:59:59.999999')",
        ],
        "n",
    );
}
