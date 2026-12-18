//! Cached updates and update options (FireDAC's model) on SQLite:
//! `ApplyUpdates` all or nothing and resumable, `MaxErrors`, keys filled
//! in, `UpdateStatus`, `UndoLastChange`, `RevertRecord`, `FilterChanges`,
//! `OnUpdateRecord`/`OnUpdateError`/`Reconcile`, `UpdateMode`,
//! `RefreshMode`, `UpdateTableName` on a query, `UpdateSQL`, saved deltas
//! and the `SchemaAdapter`.
#![cfg(feature = "db-sqlite")]

use ccl::db::{
    self, DataOp, FieldValue, UpdateAction, UpdateErrorArgs, UpdateRecordArgs, UpdateRecordType,
    UpdateRecordTypes, UpdateStatus,
};
use ccl::prelude::*;

use super::db_support::texts;

fn db_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_dbu_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.db"))
}

/// A form with `Db` (an SQLite file made with `ddl`), the components of
/// `body`, and `Q`, a query to read the database with.
fn form(app: &mut App, file: &std::path::Path, ddl: &str, body: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object Db: SQLiteConnection\n    DatabaseName = '{}'\n  end\n{body}  object Q: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select 1')\n  end\nend\n",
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

/// The rows of `sql` in the database, each `a|b|c`.
fn rows(app: &mut App, f: ComponentId, sql: &str) -> Vec<String> {
    let q = app.find_component(f, "Q").unwrap();
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop("Active", Value::Bool(false))
        .unwrap();
    app.idle();
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop("SQL", Value::List(vec![sql.to_string()]))
        .unwrap();
    app.open_data_set(q).unwrap();
    let core = db::data_set(app, q).unwrap();
    core.records()
        .map(|r| {
            r.values
                .iter()
                .map(FieldValue::display)
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

fn table(name: &str, table: &str, extra: &str) -> String {
    format!(
        "  object {name}: SQLiteTable\n    Connection = Db\n    TableName = '{table}'\n{extra}  end\n"
    )
}

const ITEMS: &str =
    "create table items (id integer primary key, name text unique, qty integer default 1);
insert into items (name, qty) values ('pen', 2), ('ink', 5);";

#[test]
fn apply_updates_is_all_or_nothing_resumable_and_fills_keys_in() {
    let file = db_file("apply");
    let mut app = App::headless();
    let f = form(
        &mut app,
        &file,
        ITEMS,
        &table("Items", "items", "    CachedUpdates = True\n"),
    );
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items).unwrap();
    // A change, a new record and one that breaks the UNIQUE name.
    db::set_text(&mut app, items, "qty", "3").unwrap();
    db::append_record(&mut app, items, &[None, Some("nib".into()), None]).unwrap();
    db::append_record(&mut app, items, &[None, Some("ink".into()), None]).unwrap();
    assert_eq!(db::data_set(&app, items).unwrap().change_count(), 3);
    // MaxErrors 0 (ApplyUpdates): the failure rolls everything back.
    let e = db::apply_updates(&mut app, items).unwrap_err();
    assert!(e.to_ascii_lowercase().contains("unique"), "{e}");
    assert_eq!(
        rows(&mut app, f, "select name, qty from items order by id"),
        ["pen|2", "ink|5"],
        "nothing written"
    );
    assert_eq!(
        db::data_set(&app, items).unwrap().change_count(),
        3,
        "all still pending"
    );
    // MaxErrors -1: the good ones go, the bad one stays pending with its error.
    assert_eq!(db::apply_updates_max(&mut app, items, -1).unwrap(), 1);
    assert_eq!(
        rows(&mut app, f, "select name, qty from items order by id"),
        ["pen|3", "ink|5", "nib|1"]
    );
    let core = db::data_set(&app, items).unwrap();
    assert_eq!(core.change_count(), 1);
    // The new record has its key and the default from the database.
    let names = texts(&app, items, "name");
    let nib = names.iter().position(|n| n == "nib").unwrap();
    let ids = texts(&app, items, "id");
    assert_eq!(
        (ids[nib].as_str(), texts(&app, items, "qty")[nib].as_str()),
        ("3", "1")
    );
    // Corrected and applied again: only the failed record is written.
    db::apply(&mut app, items, DataOp::Last).unwrap();
    assert_eq!(
        db::data_set(&app, items).unwrap().update_status(),
        UpdateStatus::Inserted
    );
    assert!(
        db::data_set(&app, items)
            .unwrap()
            .row_error()
            .is_some_and(|e| e.to_ascii_lowercase().contains("unique"))
    );
    db::set_text(&mut app, items, "name", "quill").unwrap();
    db::apply_updates(&mut app, items).unwrap();
    assert!(!db::data_set(&app, items).unwrap().updates_pending());
    assert_eq!(
        rows(&mut app, f, "select name from items order by id"),
        ["pen", "ink", "nib", "quill"]
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn statuses_undo_revert_and_filter_changes() {
    let file = db_file("status");
    let mut app = App::headless();
    let f = form(
        &mut app,
        &file,
        ITEMS,
        &table("Items", "items", "    CachedUpdates = True\n"),
    );
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items).unwrap();
    let status = |app: &App| db::data_set(app, items).unwrap().update_status();
    assert_eq!(status(&app), UpdateStatus::Unmodified);
    db::set_text(&mut app, items, "qty", "9").unwrap();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    assert_eq!(status(&app), UpdateStatus::Modified);
    db::append_record(&mut app, items, &[None, Some("nib".into()), None]).unwrap();
    assert_eq!(status(&app), UpdateStatus::Inserted);
    db::apply(&mut app, items, DataOp::First).unwrap();
    db::apply(&mut app, items, DataOp::Next).unwrap();
    db::apply(&mut app, items, DataOp::Delete).unwrap();
    assert_eq!(texts(&app, items, "name"), ["pen", "nib"]);
    assert_eq!(
        db::data_set(&app, items).unwrap().deleted_records().len(),
        1
    );
    // FilterChanges: only the changed and new ones.
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop(
            "FilterChanges",
            Value::Set(vec!["rtModified".into(), "rtInserted".into()]),
        )
        .unwrap();
    assert_eq!(
        db::data_set(&app, items).unwrap().filter_changes(),
        UpdateRecordTypes::of(&[UpdateRecordType::Modified, UpdateRecordType::Inserted])
    );
    app.idle();
    assert_eq!(texts(&app, items, "name"), ["pen", "nib"]);
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop("FilterChanges", Value::Set(vec!["rtInserted".into()]))
        .unwrap();
    assert_eq!(texts(&app, items, "name"), ["nib"]);
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop(
            "FilterChanges",
            Value::Set(vec![
                "rtModified".into(),
                "rtInserted".into(),
                "rtUnmodified".into(),
            ]),
        )
        .unwrap();
    // UndoLastChange: the delete comes back, then the insert goes.
    assert!(db::undo_last_change(&mut app, items).unwrap());
    assert_eq!(texts(&app, items, "name"), ["pen", "ink", "nib"]);
    assert!(db::undo_last_change(&mut app, items).unwrap());
    assert_eq!(texts(&app, items, "name"), ["pen", "ink"]);
    // RevertRecord: pen's qty as it was; nothing pending any more.
    db::apply(&mut app, items, DataOp::First).unwrap();
    assert_eq!(texts(&app, items, "qty"), ["9", "5"]);
    db::revert_record(&mut app, items).unwrap();
    assert_eq!(texts(&app, items, "qty"), ["2", "5"]);
    assert!(!db::data_set(&app, items).unwrap().updates_pending());
    assert!(
        !db::undo_last_change(&mut app, items).unwrap(),
        "nothing left to undo"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn update_events_and_reconcile() {
    let file = db_file("events");
    let mut app = App::headless();
    let f = form(
        &mut app,
        &file,
        ITEMS,
        &table("Items", "items", "    CachedUpdates = True\n"),
    );
    let items = app
        .find::<ccl::db::sqlite::SQLiteTable>(f, "Items")
        .unwrap();
    app.open_data_set(items).unwrap();
    // OnUpdateRecord writes "ink"'s change itself (here: not at all) and
    // skips nothing else; OnUpdateError skips the duplicate.
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let s = seen.clone();
    app[items]
        .on_update_record
        .set(move |_, _, a: &mut UpdateRecordArgs| {
            let name = a
                .values
                .iter()
                .find(|(n, _)| n == "name")
                .map(|(_, v)| v.display())
                .unwrap_or_default();
            s.borrow_mut().push(format!("{}:{name}", a.kind));
            if name == "INK" {
                a.action = UpdateAction::Applied;
            }
        });
    app[items]
        .on_update_error
        .set(|_, _, a: &mut UpdateErrorArgs| a.action = UpdateAction::Skip);
    db::apply(&mut app, items.id(), DataOp::Next).unwrap();
    db::set_text(&mut app, items.id(), "name", "INK").unwrap();
    db::append_record(&mut app, items.id(), &[None, Some("pen".into()), None]).unwrap();
    assert_eq!(
        db::apply_updates_max(&mut app, items.id(), 0).unwrap(),
        0,
        "a skipped failure is no error"
    );
    assert_eq!(*seen.borrow(), ["ukModify:INK", "ukInsert:pen"]);
    assert_eq!(
        rows(&mut app, f, "select name from items order by id"),
        ["pen", "ink"],
        "INK was 'applied' by the handler, pen skipped"
    );
    let core = db::data_set(&app, items.id()).unwrap();
    assert_eq!(core.change_count(), 1, "the skipped insert is pending");
    // Reconcile: the default (raSkip) keeps it; Cancel takes it away.
    app[items].on_update_error.clear();
    assert!(db::apply_updates_max(&mut app, items.id(), -1).unwrap() == 1);
    app[items]
        .on_reconcile_error
        .set(|_, _, a: &mut ccl::db::ReconcileErrorArgs| {
            a.action = ccl::db::ReconcileAction::Cancel
        });
    assert_eq!(db::reconcile(&mut app, items.id()).unwrap(), 0);
    assert_eq!(texts(&app, items.id(), "name"), ["pen", "INK"]);
    assert!(!db::data_set(&app, items.id()).unwrap().updates_pending());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn update_mode_finds_concurrent_changes_and_refresh_mode_reads_back() {
    let file = db_file("mode");
    let mut app = App::headless();
    let ddl = "create table items (id integer primary key, name text, qty integer, stamp integer default 0);
insert into items (name, qty) values ('pen', 2), ('ink', 5);
create trigger touch after update of qty on items begin update items set stamp = stamp + 1 where id = new.id; end;";
    let f = form(
        &mut app,
        &file,
        ddl,
        &table(
            "Items",
            "items",
            "    UpdateMode = upWhereChanged\n    KeyFields = 'id'\n",
        ),
    );
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items).unwrap();
    // Someone else changes pen's qty: our change of it finds no record.
    let conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f, "Db")
        .unwrap();
    app[conn]
        .execute("update items set qty = 7 where name = 'pen'")
        .unwrap();
    db::set_text(&mut app, items, "qty", "3").unwrap();
    let e = db::apply(&mut app, items, DataOp::Post).unwrap_err();
    assert!(e.contains("another user changed or deleted it"), "{e}");
    db::apply(&mut app, items, DataOp::Cancel).unwrap();
    // Changing another field does not care about qty.
    db::set_text(&mut app, items, "name", "biro").unwrap();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    assert_eq!(
        rows(&mut app, f, "select name, qty from items where id = 1"),
        ["biro|7"]
    );
    // RefreshMode rmAll: the trigger's stamp is read back after a post.
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop("UpdateMode", Value::Ident("upWhereKeyOnly".into()))
        .unwrap();
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop("RefreshMode", Value::Ident("rmAll".into()))
        .unwrap();
    db::apply(&mut app, items, DataOp::Refresh).unwrap();
    db::apply(&mut app, items, DataOp::Last).unwrap();
    db::set_text(&mut app, items, "qty", "6").unwrap();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    assert_eq!(
        texts(&app, items, "stamp"),
        ["1", "1"],
        "ink's stamp from the trigger (pen's from the other user's change)"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_query_is_written_to_its_update_table() {
    let file = db_file("query");
    let mut app = App::headless();
    let body = "  object Names: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id, name from items order by id')\n    UpdateTableName = 'items'\n    KeyFields = 'id'\n  end\n";
    let f = form(&mut app, &file, ITEMS, body);
    let q = app.find_component(f, "Names").unwrap();
    app.open_data_set(q).unwrap();
    assert!(
        db::data_set(&app, q).unwrap().can_modify(),
        "writable with UpdateTableName"
    );
    db::set_text(&mut app, q, "name", "biro").unwrap();
    db::apply(&mut app, q, DataOp::Post).unwrap();
    db::append_record(&mut app, q, &[None, Some("nib".into())]).unwrap();
    db::apply(&mut app, q, DataOp::Last).unwrap();
    assert_eq!(
        texts(&app, q, "id"),
        ["1", "2", "3"],
        "the new key read back (RETURNING)"
    );
    db::apply(&mut app, q, DataOp::Delete).unwrap();
    assert_eq!(
        rows(&mut app, f, "select name from items order by id"),
        ["biro", "ink"]
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[cfg(feature = "db-updatesql")]
#[test]
fn update_sql_writes_with_its_own_statements() {
    let file = db_file("updatesql");
    let mut app = App::headless();
    let ddl = "create table items (id integer primary key, name text, deleted integer default 0);
insert into items (name) values ('pen'), ('ink');";
    let body = "  object Live: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id, name from items where deleted = 0 order by id')\n  end\n  object Writer: UpdateSQL\n    DataSet = Live\n    ModifySQL.Strings = (\n      'update items set name = upper(:NEW_name) where id = :OLD_id')\n    DeleteSQL.Strings = (\n      'update items set deleted = 1 where id = :OLD_id')\n    InsertSQL.Strings = (\n      'insert into items (name) values (:name)')\n  end\n";
    let f = form(&mut app, &file, ddl, body);
    let q = app.find_component(f, "Live").unwrap();
    app.open_data_set(q).unwrap();
    assert!(db::data_set(&app, q).unwrap().can_modify());
    db::set_text(&mut app, q, "name", "biro").unwrap();
    db::apply(&mut app, q, DataOp::Post).unwrap();
    db::apply(&mut app, q, DataOp::Last).unwrap();
    db::apply(&mut app, q, DataOp::Delete).unwrap();
    db::append_record(&mut app, q, &[None, Some("nib".into())]).unwrap();
    assert_eq!(
        rows(&mut app, f, "select name, deleted from items order by id"),
        ["BIRO|0", "ink|1", "nib|0"],
        "a soft delete"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[cfg(feature = "db-delta")]
#[test]
fn saved_changes_are_applied_later() {
    let file = db_file("delta");
    let mut app = App::headless();
    let f = form(
        &mut app,
        &file,
        ITEMS,
        &table("Items", "items", "    CachedUpdates = True\n"),
    );
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items).unwrap();
    db::set_text(&mut app, items, "qty", "4").unwrap();
    db::append_record(&mut app, items, &[None, Some("nib".into()), None]).unwrap();
    db::apply(&mut app, items, DataOp::First).unwrap();
    db::apply(&mut app, items, DataOp::Next).unwrap();
    db::apply(&mut app, items, DataOp::Delete).unwrap();
    for ext in ["json", "xml", "delta"] {
        let path = file.with_extension(ext);
        db::delta::save_delta_to_file(&app, items, path.to_str().unwrap()).unwrap();
    }
    // Offline: closed, opened again, the saved changes loaded and applied.
    db::cancel_updates(&mut app, items).unwrap();
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop("Active", Value::Bool(false))
        .unwrap();
    app.idle();
    app.open_data_set(items).unwrap();
    db::delta::load_delta_from_file(
        &mut app,
        items,
        file.with_extension("xml").to_str().unwrap(),
    )
    .unwrap();
    let core = db::data_set(&app, items).unwrap();
    assert_eq!((core.change_count(), core.deleted_records().len()), (3, 1));
    db::apply_updates(&mut app, items).unwrap();
    assert_eq!(
        rows(&mut app, f, "select name, qty from items order by id"),
        ["pen|4", "nib|1"]
    );
    // The other forms load the same changes.
    for ext in ["json", "delta"] {
        let text = std::fs::read(file.with_extension(ext)).unwrap();
        let d = db::delta::Delta::from_bytes(&text).unwrap();
        assert_eq!((d.records.len(), d.deleted.len()), (2, 1), "{ext}");
    }
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_schema_adapter_applies_master_and_detail_in_order() {
    let file = db_file("adapter");
    let mut app = App::headless();
    let ddl = "pragma foreign_keys = on;
create table orders (id integer primary key, who text);
create table lines (id integer primary key, order_id integer not null references orders(id), what text);
insert into orders values (1, 'ada'); insert into lines values (1, 1, 'pen');";
    let body = format!(
        "{}{}  object Both: SchemaAdapter\n    DataSets = 'Orders;Lines'\n  end\n",
        table("Orders", "orders", "    CachedUpdates = True\n"),
        table("Lines", "lines", "    CachedUpdates = True\n")
    );
    let f = form(&mut app, &file, ddl, &body);
    let conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f, "Db")
        .unwrap();
    app[conn].execute("pragma foreign_keys = on").unwrap();
    let (orders, lines) = (
        app.find_component(f, "Orders").unwrap(),
        app.find_component(f, "Lines").unwrap(),
    );
    app.open_data_set(orders).unwrap();
    app.open_data_set(lines).unwrap();
    // A new order with a new line; the old order and its line deleted.
    db::append_record(&mut app, orders, &[Some(2.into()), Some("grace".into())]).unwrap();
    db::append_record(
        &mut app,
        lines,
        &[Some(2.into()), Some(2.into()), Some("ink".into())],
    )
    .unwrap();
    db::apply(&mut app, orders, DataOp::First).unwrap();
    db::apply(&mut app, orders, DataOp::Delete).unwrap();
    db::apply(&mut app, lines, DataOp::First).unwrap();
    db::apply(&mut app, lines, DataOp::Delete).unwrap();
    let both = app.find::<ccl::db::SchemaAdapter>(f, "Both").unwrap();
    app.with_taken_as::<ccl::db::SchemaAdapter, _>(both, |app, a| a.apply_updates(app))
        .unwrap()
        .unwrap();
    assert_eq!(
        rows(
            &mut app,
            f,
            "select o.who, l.what from orders o join lines l on l.order_id = o.id"
        ),
        ["grace|ink"]
    );
    assert!(
        !db::data_set(&app, orders).unwrap().updates_pending()
            && !db::data_set(&app, lines).unwrap().updates_pending()
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
