//! Which database classes this program carries: each engine's component
//! classes come with the engine's feature (`db-sqlite`, `db-postgres`...),
//! or all of them with `db-classes` (what a tool that designs programs
//! uses).  A class whose feature is off is not registered, and loading an
//! `.rfm` that has one fails with the feature to turn on.  Exits with 1
//! when the classes do not match the features.
//!
//!   cargo build --release --bin dbclasses --features db-sqlite
//!   target/release/dbclasses

use ccl::app::App;

fn main() {
    let any = cfg!(feature = "db-classes");
    // (class, whether its engine feature is on)
    let classes: [(&str, bool); 14] = [
        ("SQLiteConnection", cfg!(feature = "db-sqlite")),
        ("SQLiteTable", cfg!(feature = "db-sqlite")),
        ("SQLiteQuery", cfg!(feature = "db-sqlite")),
        ("CSVDataSet", cfg!(feature = "db-csv")),
        ("ParquetDataSet", cfg!(feature = "db-parquet")),
        ("PostgreSQLConnection", cfg!(feature = "db-postgres")),
        ("PostgreSQLTable", cfg!(feature = "db-postgres")),
        ("PostgreSQLQuery", cfg!(feature = "db-postgres")),
        ("MySQLConnection", cfg!(feature = "db-mysql")),
        ("MySQLTable", cfg!(feature = "db-mysql")),
        ("MySQLQuery", cfg!(feature = "db-mysql")),
        ("ODBCConnection", cfg!(feature = "db-odbc")),
        ("ODBCTable", cfg!(feature = "db-odbc")),
        ("ODBCQuery", cfg!(feature = "db-odbc")),
    ];
    let mut app = App::headless();
    let (mut carried, mut wrong) = (Vec::new(), 0);
    for (class, engine_on) in classes {
        let has = app.classes.construct(class).is_some();
        if has {
            carried.push(class);
        }
        if has != (engine_on || any) {
            eprintln!("{class}: {} but its feature is {}", if has { "registered" } else { "not registered" }, if engine_on || any { "on" } else { "off" });
            wrong += 1;
        }
        if !has {
            // A form with it names the feature to turn on.
            let text = format!("object Probe1: {class}\nend\n");
            match ccl::rfm::load(&mut app, &text) {
                Err(e) if e.to_string().contains("feature of ccl") => {}
                other => {
                    eprintln!("{class}: loading it gave {other:?}, not an error naming the feature");
                    wrong += 1;
                }
            }
        }
    }
    println!("carries {} of {} engine classes: {}", carried.len(), classes.len(), carried.join(", "));
    std::process::exit(if wrong == 0 { 0 } else { 1 });
}
