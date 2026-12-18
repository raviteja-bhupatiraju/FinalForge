//! Where a database is: connection definitions (`ConnectionDefName`), the
//! run-time location rule (`DatabaseLocation` / `FileLocation` with
//! placeholders), the location prompt (`LocationPrompt`) and
//! `ActiveStoredUsage`.
#![cfg(feature = "db-sqlite")]

use std::path::PathBuf;

use ccl::component::ComponentStateFlag;
use ccl::db::sqlite::SQLiteConnection;
use ccl::db::{self, ConnectionDef, location};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

/// A fresh folder of the test's own.
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ccl_dbloc_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A database file with table `items` of `rows` rows.
fn database(path: &std::path::Path, rows: usize) {
    let mut app = App::headless();
    let c = app.create::<SQLiteConnection>(None);
    app[c].set_database_name(path.to_string_lossy());
    let values: Vec<String> = (0..rows).map(|i| format!("('item{i}')")).collect();
    app[c]
        .execute(&format!(
            "create table items (name text); insert into items values {};",
            values.join(", ")
        ))
        .unwrap();
}

/// A form with connection `Db` (the `.rfm` lines `props`) and table
/// `Items` on it.
fn form(app: &mut App, props: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object Db: SQLiteConnection\n{props}  end\n  object Items: SQLiteTable\n    Connection = Db\n    TableName = 'items'\n  end\nend\n"
    );
    ccl::rfm::load_into(app, f, &rfm).unwrap();
    f.id()
}

fn count(app: &mut App, f: ComponentId) -> Result<usize, String> {
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items)?;
    Ok(db::data_set(app, items).unwrap().record_count())
}

#[test]
fn a_connection_definition_fills_the_connection_and_set_properties_win() {
    let d = dir("defs");
    let (dev, run) = (d.join("dev.db"), d.join("run.db"));
    database(&dev, 1);
    database(&run, 3);
    db::add_definition(
        ConnectionDef::new("DbLocShop", "sqlite").with("DatabaseName", run.to_string_lossy()),
    );
    // Run time: the definition's file.
    let mut app = App::headless();
    let f = form(&mut app, "    ConnectionDefName = 'DbLocShop'\n");
    assert_eq!(count(&mut app, f).unwrap(), 3);
    // A set DatabaseName wins over the definition.
    let mut app = App::headless();
    let f = form(
        &mut app,
        &format!(
            "    ConnectionDefName = 'DbLocShop'\n    DatabaseName = '{}'\n",
            dev.display()
        ),
    );
    assert_eq!(count(&mut app, f).unwrap(), 1);
    // Designing: the IDE's definition (the development database) wins.
    db::set_design_definitions(vec![
        ConnectionDef::new("DbLocShop", "sqlite").with("DatabaseName", dev.to_string_lossy()),
    ]);
    let mut app = App::headless();
    let f = form(&mut app, "    ConnectionDefName = 'DbLocShop'\n");
    let c = app.find::<SQLiteConnection>(f, "Db").unwrap();
    app.get_dyn_mut(c.id())
        .unwrap()
        .base_mut()
        .state
        .include(ComponentStateFlag::Designing);
    let file = ccl::db::transaction::connection(&app, c.id())
        .unwrap()
        .engine_params()
        .unwrap()
        .into_iter()
        .find(|(k, _)| k == "database")
        .unwrap()
        .1;
    assert_eq!(PathBuf::from(file), dev);
    db::set_design_definitions(Vec::new());
    // An unknown definition, or one of another engine, says so.
    let mut app = App::headless();
    let f = form(&mut app, "    ConnectionDefName = 'DbLocNope'\n");
    let e = count(&mut app, f).unwrap_err();
    assert!(
        e.contains("'DbLocNope'") && e.contains("no such connection definition"),
        "{e}"
    );
    db::add_definition(ConnectionDef::new("DbLocPg", "postgresql"));
    let mut app = App::headless();
    let f = form(&mut app, "    ConnectionDefName = 'DbLocPg'\n");
    assert!(count(&mut app, f).unwrap_err().contains("not sqlite"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_location_rule_wins_at_run_time_and_names_a_bad_placeholder() {
    let d = dir("rule");
    let named = d.join("named.db");
    database(&named, 2);
    // `$(Temp)` and a sub-folder: the rule's file, not DatabaseName's.
    let rel = d
        .strip_prefix(std::env::temp_dir())
        .unwrap()
        .join("rule.db");
    database(&std::env::temp_dir().join(&rel), 4);
    let mut app = App::headless();
    let f = form(
        &mut app,
        &format!(
            "    DatabaseName = '{}'\n    DatabaseLocation = '$(Temp)/{}'\n",
            named.display(),
            rel.to_string_lossy().replace('\\', "/")
        ),
    );
    assert_eq!(count(&mut app, f).unwrap(), 4);
    let c = app.find::<SQLiteConnection>(f, "Db").unwrap();
    assert_eq!(
        app[c].location().location,
        format!("$(Temp)/{}", rel.to_string_lossy().replace('\\', "/"))
    );
    // No rule: DatabaseName.
    let mut app = App::headless();
    let f = form(
        &mut app,
        &format!("    DatabaseName = '{}'\n", named.display()),
    );
    assert_eq!(count(&mut app, f).unwrap(), 2);
    // A placeholder that does not exist is named.
    let mut app = App::headless();
    let f = form(&mut app, "    DatabaseLocation = '$(Nowhere)/x.db'\n");
    let e = count(&mut app, f).unwrap_err();
    assert!(e.contains("$(Nowhere)"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_location_prompt_asks_remembers_and_can_be_declined() {
    let d = dir("prompt");
    let chosen = d.join("chosen.db");
    database(&chosen, 5);
    location::set_remember_file(Some(d.join("connections.ini")));
    let missing = d.join("missing.db").to_string_lossy().replace('\\', "/");
    let props = format!("    DatabaseLocation = '{missing}'\n    LocationPrompt = lpIfMissing\n");
    // The rule's file is missing: the open dialog asks; the choice is used
    // and remembered.
    let mut app = App::headless();
    app.widgetset_as::<NoGui>().unwrap().file_answer =
        Some(vec![chosen.to_string_lossy().into_owned()]);
    let f = form(&mut app, &props);
    assert_eq!(count(&mut app, f).unwrap(), 5);
    assert!(
        app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .iter()
            .any(|l| l.starts_with("filedialog open")),
        "the dialog was shown"
    );
    assert_eq!(
        location::remembered("Db").map(PathBuf::from),
        Some(chosen.clone())
    );
    // Next run: the remembered file, without asking.
    let mut app = App::headless();
    let f = form(&mut app, &props);
    assert_eq!(count(&mut app, f).unwrap(), 5);
    assert!(
        !app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .iter()
            .any(|l| l.starts_with("filedialog")),
        "not asked again"
    );
    // lpAlways asks each run; declining fails the open, saying why.
    let mut app = App::headless();
    app.widgetset_as::<NoGui>().unwrap().file_answer = None;
    let f = form(
        &mut app,
        &format!("    DatabaseLocation = '{missing}'\n    LocationPrompt = lpAlways\n"),
    );
    let e = count(&mut app, f).unwrap_err();
    assert!(e.contains("Db: no database file was chosen"), "{e}");
    location::set_remember_file(None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn active_stored_usage_drops_a_streamed_connected_at_run_time() {
    let d = dir("usage");
    let file = d.join("shop.db");
    database(&file, 1);
    // Design time only: the running program does not connect.
    let mut app = App::headless();
    let f = form(
        &mut app,
        &format!(
            "    DatabaseName = '{}'\n    ActiveStoredUsage = [auDesignTime]\n    Connected = True\n",
            file.display()
        ),
    );
    app.idle();
    let c = app.find::<SQLiteConnection>(f, "Db").unwrap();
    assert!(!app[c].conn().connected());
    // The default (both): it connects, as before.
    let mut app = App::headless();
    let f = form(
        &mut app,
        &format!(
            "    DatabaseName = '{}'\n    Connected = True\n",
            file.display()
        ),
    );
    app.idle();
    let c = app.find::<SQLiteConnection>(f, "Db").unwrap();
    assert!(app[c].conn().connected());
    let _ = std::fs::remove_dir_all(&d);
}
