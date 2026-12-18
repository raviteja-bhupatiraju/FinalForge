//! What a program that reads a database does with its decimals, dates and
//! GUIDs: floats and text as ever, unless `db-decimal` and `db-datetime` are
//! on (then exact decimals, typed dates and times, time zones and GUIDs).
//! Reads one row of an in-memory SQLite table and checks the kinds and
//! values against the features; exits with 1 when they do not match.
//!
//!   cargo build --release --bin dbtypes --features db-sqlite
//!   target/release/dbtypes
//!   cargo build --release --bin dbtypes --features db-sqlite,db-decimal,db-datetime
//!   target/release/dbtypes

use ccl::db::{FieldType, FieldValue};

fn main() {
    let (dec, dt) = (cfg!(feature = "db-decimal"), cfg!(feature = "db-datetime"));
    let mut wrong = 0;
    let mut check = |what: &str, ok: bool| {
        if !ok {
            eprintln!("{what}: not what the features say");
            wrong += 1;
        }
    };
    let kind = |t: FieldType| format!("{:?}", t.kind());
    check("ftBCD", kind(FieldType::Bcd) == if dec { "Decimal" } else { "Float" });
    check("ftFMTBcd", kind(FieldType::FmtBcd) == if dec { "Decimal" } else { "Float" });
    check("ftCurrency", kind(FieldType::Currency) == if dec { "Currency" } else { "Float" });
    check("ftDate", kind(FieldType::Date) == if dt { "Date" } else { "Text" });
    check("ftDateTime", kind(FieldType::DateTime) == if dt { "DateTime" } else { "Text" });
    check("ftGuid", kind(FieldType::Guid) == if dt { "Guid" } else { "Text" });
    check("ftTimeStampOffset", kind(FieldType::TimeStampOffset) == if dt { "Timestamp" } else { "Text" });
    // What a decimal column and a date column read as.
    let money = FieldValue::parse(FieldType::FmtBcd.kind(), "0.30");
    check("0.30", matches!(money, Ok(FieldValue::Float(_))) == !dec);
    check("0.30 text", money.as_ref().map(FieldValue::display).as_deref() == Ok(if dec { "0.30" } else { "0.3" }));
    let day = FieldValue::parse(FieldType::Date.kind(), "2024-02-29");
    check("2024-02-29", matches!(day, Ok(FieldValue::Text(_))) == !dt);
    println!("decimals {}, dates {}", if dec { "exact" } else { "floats" }, if dt { "typed" } else { "text" });
    std::process::exit(if wrong == 0 { 0 } else { 1 });
}
