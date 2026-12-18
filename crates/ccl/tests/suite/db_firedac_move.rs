//! FireDAC-style data movement: `BatchMove` between datasets, files and
//! SQLite tables (modes, mappings, commit count, errors), and `LocalSQL`
//! over in-memory datasets.
#![cfg(all(feature = "db-batchmove", feature = "db-localsql"))]

use ccl::db::batchmove::{self, BatchMove, BatchMoveMode, ReaderKind, WriterKind};
use ccl::db::{self, FieldValue, MemDataSet};
use ccl::prelude::*;

use super::db_support::texts;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ccl_fdmove_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn form(app: &mut App, rfm: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    app.idle();
    app.idle();
    f.id()
}

const DATA: &str = "object Form1: Form
  object Customers: MemDataSet
    FieldDefs = <
      item
        Name = 'id'
        DataType = ftInteger
      end
      item
        Name = 'name'
      end>
    Active = True
  end
  object Orders: MemDataSet
    FieldDefs = <
      item
        Name = 'customer'
        DataType = ftInteger
      end
      item
        Name = 'total'
        DataType = ftFloat
      end>
    Active = True
  end
  object Local: LocalSQL
    DataSets.Strings = (
      'Customers'
      'o=Orders')
  end
  object Totals: LocalSQLQuery
    LocalSQL = Local
    SQL.Strings = (
      'select c.name, sum(o.total) as total'
      'from o join Customers c on c.id = o.customer'
      'group by c.name order by c.name')
  end
  object Result: MemDataSet
  end
  object Move: BatchMove
  end
end
";

fn fill(app: &mut App, f: ComponentId) -> (ComponentId, ComponentId) {
    let c = app.find_component(f, "Customers").unwrap();
    let o = app.find_component(f, "Orders").unwrap();
    for (id, name) in [(1, "Ada"), (2, "Bo")] {
        db::append_record(app, c, &[Some(FieldValue::Integer(id)), Some(name.into())]).unwrap();
    }
    for (cust, total) in [(1, 10.0), (1, 5.5), (2, 2.0)] {
        db::append_record(
            app,
            o,
            &[
                Some(FieldValue::Integer(cust)),
                Some(FieldValue::Float(total)),
            ],
        )
        .unwrap();
    }
    (c, o)
}

#[test]
fn local_sql_joins_and_groups_in_memory_datasets() {
    let mut app = App::headless();
    let f = form(&mut app, DATA);
    fill(&mut app, f);
    let local = app.find_component(f, "Local").unwrap();
    // As a dataset.
    let q = app.find_component(f, "Totals").unwrap();
    app.open_data_set(q).unwrap();
    assert_eq!(texts(&app, q, "name"), ["Ada", "Bo"]);
    assert_eq!(texts(&app, q, "total"), ["15.5", "2"]);
    // Into a MemDataSet.
    let result = app.find_component(f, "Result").unwrap();
    db::localsql::query_into(
        &mut app,
        local,
        "select count(*) as n from o where total > 3",
        result,
    )
    .unwrap();
    assert_eq!(texts(&app, result, "n"), ["2"]);
    assert!(app.get::<MemDataSet>(result).unwrap().active());
    // A dataset that is not there is named.
    app.get_mut::<db::localsql::LocalSQL>(local)
        .unwrap()
        .data_sets
        .push("Nope".into());
    assert!(
        db::localsql::query(&app, local, "select 1")
            .unwrap_err()
            .contains("Nope")
    );
}

#[test]
fn batch_move_writes_tables_with_modes_mappings_commits_and_errors() {
    let d = dir("tables");
    let file = d.join("shop.db");
    let mut app = App::headless();
    let rfm = DATA.replace(
        "  object Move: BatchMove\n  end\n",
        &format!("  object Db: SQLiteConnection\n    DatabaseName = '{}'\n  end\n  object Move: BatchMove\n  end\n", file.display()),
    );
    let f = form(&mut app, &rfm);
    let (customers, _) = fill(&mut app, f);
    let conn = app.find_component(f, "Db").unwrap();
    db::transaction::exec_sql(
        &mut app,
        conn,
        "create table people (code integer primary key, full_name text not null)",
    )
    .unwrap();
    let mv = app.find_component(f, "Move").unwrap();
    let setup = |app: &mut App, mode: BatchMoveMode| {
        let b = app.get_mut::<BatchMove>(mv).unwrap();
        b.reader = ReaderKind::DataSet;
        b.source_data_set = Some(customers);
        b.writer = WriterKind::Sql;
        b.dest_connection = Some(conn);
        b.dest_table_name = "people".into();
        b.mappings = vec!["code=id".into(), "full_name=name".into()];
        b.key_fields = "code".into();
        b.commit_count = 1;
        b.mode = mode;
    };
    setup(&mut app, BatchMoveMode::Append);
    let c = batchmove::execute(&mut app, mv).unwrap();
    assert_eq!((c.read, c.inserted), (2, 2));
    // Changed names and a new customer: append-update.
    db::apply(&mut app, customers, db::DataOp::First).unwrap();
    db::set_text(&mut app, customers, "name", "Ada L.").unwrap();
    db::apply(&mut app, customers, db::DataOp::Post).unwrap();
    db::append_record(
        &mut app,
        customers,
        &[Some(FieldValue::Integer(3)), Some("Cy".into())],
    )
    .unwrap();
    setup(&mut app, BatchMoveMode::AppendUpdate);
    let c = batchmove::execute(&mut app, mv).unwrap();
    assert_eq!((c.inserted, c.updated), (1, 2));
    // The table, read back with the SQL reader into a MemDataSet.
    let result = app.find_component(f, "Result").unwrap();
    {
        let b = app.get_mut::<BatchMove>(mv).unwrap();
        b.reader = ReaderKind::Sql;
        b.source_connection = Some(conn);
        b.source_sql = vec!["select code, full_name from people order by code".into()];
        b.writer = WriterKind::Json;
        b.dest_file_name = d.join("people.json").to_string_lossy().to_string();
        b.mappings.clear();
        b.mode = BatchMoveMode::Append;
    }
    batchmove::execute(&mut app, mv).unwrap();
    app.with_taken_as::<MemDataSet, _>(result, |_, m| {
        m.load_from_file(&d.join("people.json").to_string_lossy())
    })
    .unwrap()
    .unwrap();
    assert_eq!(texts(&app, result, "full_name"), ["Ada L.", "Bo", "Cy"]);
    // A record that fails (NOT NULL): MaxErrors 0 stops and rolls back...
    db::append_record(&mut app, customers, &[Some(FieldValue::Integer(4)), None]).unwrap();
    setup(&mut app, BatchMoveMode::EmptyAppend);
    app.get_mut::<BatchMove>(mv).unwrap().commit_count = 0;
    assert!(
        batchmove::execute(&mut app, mv)
            .unwrap_err()
            .contains("record 4")
    );
    let count = |app: &mut App| {
        batchmove::read_sql(app, conn, "select count(*) as n from people")
            .unwrap()
            .rows[0][0]
            .as_integer()
    };
    assert_eq!(count(&mut app), 3, "rolled back: the old rows are there");
    // ...MaxErrors -1 skips it and goes on.
    setup(&mut app, BatchMoveMode::EmptyAppend);
    {
        let b = app.get_mut::<BatchMove>(mv).unwrap();
        b.commit_count = 0;
        b.max_errors = -1;
    }
    let c = batchmove::execute(&mut app, mv).unwrap();
    assert_eq!((c.inserted, c.errors), (3, 1));
    assert_eq!(app.get::<BatchMove>(mv).unwrap().errors[0].0, 3);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn batch_move_reads_text_with_progress_and_can_be_stopped() {
    let d = dir("text");
    let csv = d.join("in.csv");
    std::fs::write(&csv, "id;name\n1;Ada\n2;Bo\n3;Cy\n").unwrap();
    let mut app = App::headless();
    let f = form(&mut app, DATA);
    let customers = app.find_component(f, "Customers").unwrap();
    let mv = app.find_component(f, "Move").unwrap();
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    {
        let b = app.get_mut::<BatchMove>(mv).unwrap();
        b.reader = ReaderKind::Text;
        b.source_file_name = csv.to_string_lossy().to_string();
        b.text_delimiter = ";".into();
        b.dest_data_set = Some(customers);
        b.progress_every = 1;
        let s = seen.clone();
        b.on_progress
            .add(move |_, _, a: &mut batchmove::BatchMoveProgressArgs| {
                s.borrow_mut().push(a.read);
                a.abort = a.read == 2;
            });
    }
    assert!(
        batchmove::execute(&mut app, mv)
            .unwrap_err()
            .contains("stopped")
    );
    assert_eq!(*seen.borrow(), [1, 2]);
    assert_eq!(texts(&app, customers, "name"), ["Ada", "Bo"]);
    let _ = std::fs::remove_dir_all(&d);
}
