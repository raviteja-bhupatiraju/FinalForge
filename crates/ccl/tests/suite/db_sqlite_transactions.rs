//! SQLite through the data components: parameters, transactions and cached updates.
#![cfg(all(feature = "db-csv", feature = "db-sqlite"))]

use super::db_support::{form, temp, texts};
use ccl::db::{self, DataOp};
use ccl::prelude::*;

#[test]
fn sqlite_parameters_transactions_and_cached_updates() {
    let file = temp("tx.db", "");
    std::fs::remove_file(&file).unwrap();
    let rfm = format!(
        "object Form1: Form
  object Db: SQLiteConnection
    DatabaseName = '{}'
  end
  object Tx: SQLTransaction
    DataBase = Db
  end
  object Q: SQLiteQuery
    Connection = Db
    SQL.Strings = (
      'select name from items where price > :min order by name')
  end
  object Items: SQLiteTable
    Connection = Db
    TableName = 'items'
  end
  object Script: SQLScript
    DataBase = Db
    Script.Strings = (
      'create table items (name text, price real);'
      'insert into items values (''pen'', 1.5);'
      'insert into items values (''ink'', 4.0);')
  end
end
",
        file.display()
    );
    let mut app = App::headless();
    let f = form(&mut app, &rfm);
    let db_conn = app.find_component(f, "Db").unwrap();
    let script = app.find::<ccl::db::SQLScript>(f, "Script").unwrap();
    assert_eq!(
        app.with_taken_as::<ccl::db::SQLScript, _>(script, |app, s| s.execute(app))
            .unwrap(),
        Ok(2)
    );
    // `ParamByName` (the parameter was made from the SQL).
    let q = app.find::<ccl::db::sqlite::SQLiteQuery>(f, "Q").unwrap();
    assert_eq!(app[q].params.len(), 1);
    app[q].param_by_name("min").set_value(2.0);
    app.open_data_set(q).unwrap();
    assert_eq!(texts(&app, q.id(), "name"), ["ink"]);
    app[q].param_by_name("MIN").set_value(1);
    db::apply(&mut app, q.id(), DataOp::Refresh).unwrap();
    assert_eq!(texts(&app, q.id(), "name"), ["ink", "pen"]);
    // `ExecSQL` + `RowsAffected`.
    let exec = app.create::<ccl::db::sqlite::SQLiteQuery>(Some(f));
    app[exec].connection = Some(db_conn);
    app[exec].set_sql(vec!["update items set price = price * :factor".into()]);
    app[exec].param_by_name("factor").set_value(2);
    let n = app
        .with_taken_as::<ccl::db::sqlite::SQLiteQuery, _>(exec, |app, q| q.exec_sql(app))
        .unwrap()
        .unwrap();
    assert_eq!((n, app[exec].rows_affected()), (2, 2));
    // A transaction rolled back leaves the table as it was.
    let tx = app.find::<ccl::db::SQLTransaction>(f, "Tx").unwrap();
    app.with_taken_as::<ccl::db::SQLTransaction, _>(tx, |app, t| t.start_transaction(app))
        .unwrap()
        .unwrap();
    assert!(app[tx].active(&app));
    ccl::db::transaction::exec_sql(&mut app, db_conn, "delete from items").unwrap();
    app.with_taken_as::<ccl::db::SQLTransaction, _>(tx, |app, t| t.rollback(app))
        .unwrap()
        .unwrap();
    assert!(!app[tx].active(&app));
    let items = app.find_component(f, "Items").unwrap();
    app.open_data_set(items).unwrap();
    assert_eq!(
        db::data_set(&app, items).unwrap().record_count(),
        2,
        "rolled back"
    );
    // Cached updates: kept until applied; canceled back.
    app.get_dyn_mut(items)
        .unwrap()
        .set_prop("CachedUpdates", Value::Bool(true))
        .unwrap();
    db::set_text(&mut app, items, "name", "quill").unwrap();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    db::append_record(&mut app, items, &[Some("nib".into()), Some(0.5.into())]).unwrap();
    assert!(db::data_set(&app, items).unwrap().updates_pending());
    let count = |app: &mut App| {
        let c = app
            .get::<ccl::db::sqlite::SQLiteConnection>(db_conn)
            .unwrap();
        let _ = c;
        app.open_data_set(q).unwrap();
        db::apply(app, q.id(), DataOp::Refresh).unwrap();
        texts(app, q.id(), "name")
    };
    assert_eq!(count(&mut app), ["ink", "pen"], "nothing written yet");
    db::cancel_updates(&mut app, items).unwrap();
    assert_eq!(texts(&app, items, "name"), ["pen", "ink"]);
    db::set_text(&mut app, items, "name", "quill").unwrap();
    db::append_record(&mut app, items, &[Some("nib".into()), Some(5.into())]).unwrap();
    db::apply(&mut app, items, DataOp::Last).unwrap();
    db::apply_updates(&mut app, items).unwrap();
    assert!(!db::data_set(&app, items).unwrap().updates_pending());
    assert_eq!(count(&mut app), ["ink", "nib", "quill"]);
    // Streamed.
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("Name = 'min'"), "{text}");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
