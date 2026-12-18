//! Database components: a dataset from a file, controls bound to its
//! fields both ways, the navigator and the grid.
#![cfg(feature = "db-csv")]

use ccl::db::{self, DBGrid, DBNavigator, DataOp, NavigateButton};
use ccl::prelude::*;

fn temp(name: &str, text: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_db_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

fn form(app: &mut App, file: &std::path::Path) -> ComponentId {
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form
  object People: CSVDataSet
    FileName = '{}'
    Separator = sepTab
    Active = True
  end
  object Source: DataSource
    DataSet = People
  end
  object NameEdit: Edit
    DataSource = Source
    DataField = 'name'
  end
  object Member: CheckBox
    DataSource = Source
    DataField = 'member'
  end
  object Nav: DBNavigator
    DataSource = Source
    ConfirmDelete = False
  end
  object Grid: DBGrid
    DataSource = Source
  end
end
",
        file.display()
    );
    ccl::rfm::load_into(app, f, &rfm).unwrap();
    app.show_form(f);
    app.idle();
    f.id()
}

#[test]
fn a_tsv_file_binds_both_ways_and_is_written_back() {
    let file = temp(
        "people.tsv",
        "name\tage\tmember\nAda\t36\ttrue\nGrace\t85\tfalse\n",
    );
    let mut app = App::headless();
    let f = form(&mut app, &file);
    let people = app.find_component(f, "People").unwrap();
    let edit = app.find::<Edit>(f, "NameEdit").unwrap();
    let member = app.find::<CheckBox>(f, "Member").unwrap();
    let nav = app.find::<DBNavigator>(f, "Nav").unwrap();
    let grid = app.find::<DBGrid>(f, "Grid").unwrap();
    app.idle();

    // Opened, typed, and shown.
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(core.record_count(), 2);
    assert_eq!(
        core.fields()
            .iter()
            .map(|f| (f.name.as_str(), f.kind))
            .collect::<Vec<_>>(),
        [
            ("name", db::FieldKind::Text),
            ("age", db::FieldKind::Integer),
            ("member", db::FieldKind::Boolean)
        ]
    );
    assert_eq!(app[edit].text(), "Ada");
    assert!(app[member].checked());
    assert_eq!(app[grid].grid().cell(1, 0), "name");
    assert_eq!(app[grid].grid().cell(1, 2), "Grace");
    assert!(
        !app[nav].button_enabled(NavigateButton::Prior)
            && app[nav].button_enabled(NavigateButton::Next)
    );

    // The navigator moves the cursor; the controls follow.
    app.with_taken_as::<DBNavigator, _>(nav, |app, n| n.click_button(app, NavigateButton::Next));
    app.idle();
    assert_eq!(app[edit].text(), "Grace");
    assert!(!app[member].checked());
    assert_eq!(app[grid].grid().row(), 2, "the grid follows the cursor");

    // Typing edits the record; moving away posts it, and the file is rewritten.
    app[edit].set_text("Grace Hopper");
    app.idle();
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        db::DataSetState::Edit
    );
    assert!(app[nav].button_enabled(NavigateButton::Post));
    app.with_taken_as::<DBNavigator, _>(nav, |app, n| n.click_button(app, NavigateButton::First));
    app.idle();
    assert_eq!(app[edit].text(), "Ada");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("Grace Hopper\t85\tFalse"), "{saved}");

    // Insert and delete.
    app.with_taken_as::<DBNavigator, _>(nav, |app, n| n.click_button(app, NavigateButton::Insert));
    app.idle();
    assert_eq!(app[edit].text(), "", "a new record is empty");
    app[edit].set_text("Linus");
    app.idle();
    db::apply(&mut app, people, DataOp::Post).unwrap();
    app.idle();
    assert_eq!(db::data_set(&app, people).unwrap().record_count(), 3);
    assert_eq!(app[grid].grid().cell(1, 3), "Linus");
    app.with_taken_as::<DBNavigator, _>(nav, |app, n| n.click_button(app, NavigateButton::Delete));
    app.idle();
    assert_eq!(db::data_set(&app, people).unwrap().record_count(), 2);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Linus"));

    // A value the field cannot take is refused (and the control shows the record again).
    let core = db::data_set(&app, people).unwrap();
    assert!(core.field_index("age").is_some());
    assert!(db::set_text(&mut app, people, "age", "old").is_err());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_grid_edits_cells_and_moves_the_cursor() {
    let file = temp("grid.csv", "id,city\n1,Oslo\n2,Lima\n");
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object T: CSVDataSet\n    FileName = '{}'\n    Active = True\n  end\n  object S: DataSource\n    DataSet = T\n  end\n  object G: DBGrid\n    DataSource = S\n  end\nend\n",
        file.display()
    );
    ccl::rfm::load_into(&mut app, f, &rfm).unwrap();
    app.show_form(f);
    app.idle();
    let t = app.find_component(f.id(), "T").unwrap();
    let grid = app.find::<DBGrid>(f.id(), "G").unwrap();
    app.idle();
    // Selecting row 2 moves the dataset there.
    app.with_taken_as::<DBGrid, _>(grid, |app, g| {
        let r = g.grid().cell_rect(2, 2);
        let mut a = ccl::messages::MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r.left + 3,
            y: r.top + 3,
        };
        g.mouse_down(app, &mut a);
    });
    assert_eq!(db::data_set(&app, t).unwrap().rec_no(), 1);
    assert_eq!(
        db::data_set(&app, t)
            .unwrap()
            .field_by_name("city")
            .unwrap()
            .display(),
        "Lima"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[cfg(feature = "db-sqlite")]
#[test]
fn an_sqlite_table_writes_back_by_rowid_and_a_query_reads() {
    let file = temp("shop.db", "");
    std::fs::remove_file(&file).unwrap();
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object Db: SQLiteConnection\n    DatabaseName = '{}'\n  end\n  object Items: SQLiteTable\n    Connection = Db\n    TableName = 'items'\n  end\n  object Totals: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select count(*) as n, sum(price) as total'\n      'from items')\n  end\n  object S: DataSource\n    DataSet = Items\n  end\n  object Price: Edit\n    DataSource = S\n    DataField = 'price'\n  end\n  object InStock: CheckBox\n    DataSource = S\n    DataField = 'in_stock'\n  end\nend\n",
        file.display()
    );
    ccl::rfm::load_into(&mut app, f, &rfm).unwrap();
    let db_conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f.id(), "Db")
        .unwrap();
    app[db_conn].execute("create table items (name text, price real, in_stock boolean); insert into items values ('pen', 1.5, 1), ('ink', 4.0, 0);").unwrap();
    let items = app.find_component(f.id(), "Items").unwrap();
    let totals = app.find_component(f.id(), "Totals").unwrap();
    app.open_data_set(items).unwrap();
    app.show_form(f);
    app.idle();
    let price = app.find::<Edit>(f.id(), "Price").unwrap();
    let stock = app.find::<CheckBox>(f.id(), "InStock").unwrap();
    assert_eq!(app[price].text(), "1.5");
    assert!(
        app[stock].checked(),
        "a BOOLEAN column is a check box's field"
    );
    // Edit through the controls, post, and the database has it.
    app[price].set_text("2.25");
    app[stock].set_checked(false);
    app.idle();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    app.open_data_set(totals).unwrap();
    let t = db::data_set(&app, totals).unwrap();
    assert_eq!(
        (
            t.field_by_name("n").unwrap().display(),
            t.field_by_name("total").unwrap().display()
        ),
        ("2".to_string(), "6.25".to_string())
    );
    assert!(!t.can_modify(), "a query is read-only");
    // Insert and delete go to the table too.
    db::apply(&mut app, items, DataOp::Insert).unwrap();
    db::set_text(&mut app, items, "name", "nib").unwrap();
    db::apply(&mut app, items, DataOp::Post).unwrap();
    db::apply(&mut app, items, DataOp::First).unwrap();
    db::apply(&mut app, items, DataOp::Delete).unwrap();
    db::apply(&mut app, totals, DataOp::Refresh).unwrap();
    let t = db::data_set(&app, totals).unwrap();
    assert_eq!(
        (
            t.field_by_name("n").unwrap().display(),
            t.field_by_name("total").unwrap().display()
        ),
        ("2".to_string(), "4".to_string())
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[cfg(feature = "db-parquet")]
#[test]
fn a_parquet_file_reads_edits_and_writes_back() {
    use ccl::db::{Backend, Field, FieldKind, FieldValue, Row};
    let file = temp("cities.parquet", "");
    let mut pq = ccl::db::parquet::native::ParquetFile {
        path: file.to_string_lossy().to_string(),
    };
    let fields = vec![
        Field::new("city", FieldKind::Text),
        Field::new("people", FieldKind::Integer),
        Field::new("coastal", FieldKind::Boolean),
    ];
    let row = |c: &str, n: i64, b: bool| Row {
        key: None,
        values: vec![
            FieldValue::Text(c.into()),
            FieldValue::Integer(n),
            FieldValue::Boolean(b),
        ],
    };
    pq.write_all(
        &fields,
        &[row("Oslo", 709_000, true), row("Madrid", 3_300_000, false)],
    )
    .unwrap();

    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object P: ParquetDataSet\n    FileName = '{}'\n  end\n  object S: DataSource\n    DataSet = P\n  end\n  object People: Edit\n    DataSource = S\n    DataField = 'people'\n  end\nend\n",
        file.display()
    );
    ccl::rfm::load_into(&mut app, f, &rfm).unwrap();
    let p = app.find_component(f.id(), "P").unwrap();
    app.open_data_set(p).unwrap();
    app.show_form(f);
    app.idle();
    let edit = app.find::<Edit>(f.id(), "People").unwrap();
    assert_eq!(
        db::data_set(&app, p).unwrap().fields(),
        fields.as_slice(),
        "the column types survive"
    );
    assert_eq!(app[edit].text(), "709000");
    app[edit].set_text("710000");
    app.idle();
    db::apply(&mut app, p, DataOp::Post).unwrap();
    let (_, rows) = pq.load().unwrap();
    assert_eq!(rows[0].values[1], FieldValue::Integer(710_000));
    assert_eq!(rows.len(), 2);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_data_modules_components_serve_other_forms() {
    let file = temp("dm.csv", "item\npen\nink\n");
    let mut app = App::headless();
    let dm = format!(
        "object Data: DataModule\n  object Items: CSVDataSet\n    FileName = '{}'\n    Active = True\n  end\n  object ItemsSource: DataSource\n    DataSet = Items\n  end\nend\n",
        file.display()
    );
    let report = ccl::rfm::load(&mut app, &dm).unwrap();
    let data = report.root.unwrap();
    let f = app.create_form::<Form>();
    let rfm = "object Main: Form\n  object ItemEdit: Edit\n    DataSource = Data.ItemsSource\n    DataField = 'item'\n  end\n  object Nav: DBNavigator\n    DataSource = Data.ItemsSource\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(
        app.main_form(),
        Some(f.id()),
        "a data module is not the main form"
    );
    app.show_form(f);
    app.idle();
    app.idle();
    let edit = app.find::<Edit>(f.id(), "ItemEdit").unwrap();
    assert_eq!(app[edit].text(), "pen");
    let items = app.find_component(data, "Items").unwrap();
    db::apply(&mut app, items, DataOp::Next).unwrap();
    app.idle();
    assert_eq!(app[edit].text(), "ink");
    // Written back with the module's name.
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("DataSource = Data.ItemsSource"), "{text}");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn persistent_fields_and_columns_shape_the_grid() {
    let file = temp(
        "shape.csv",
        "id,name,price,ok\n1,Pen,1234.5,true\n2,Ink,2,false\n",
    );
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object T: CSVDataSet\n    FileName = '{}'\n    Active = True\n    Fields = <\n      item\n        FieldName = 'price'\n        DisplayLabel = 'Price'\n        Alignment = taRightJustify\n        DisplayFormat = '#,##0.00'\n      end\n      item\n        FieldName = 'name'\n        DisplayWidth = 12\n        ReadOnly = True\n      end\n      item\n        FieldName = 'ok'\n        DisplayFormat = 'Yes;No'\n      end\n      item\n        FieldName = 'id'\n        Visible = False\n      end>\n  end\n  object S: DataSource\n    DataSet = T\n  end\n  object G: DBGrid\n    DataSource = S\n  end\nend\n",
        file.display()
    );
    ccl::rfm::load_into(&mut app, f, &rfm).unwrap();
    app.show_form(f);
    app.idle();
    app.idle();
    let t = app.find_component(f.id(), "T").unwrap();
    let grid = app.find::<DBGrid>(f.id(), "G").unwrap();
    // The persistent fields: their order, captions and formats; `id` hidden.
    let g = app.get::<DBGrid>(grid).unwrap();
    assert_eq!(g.titles(), ["Price", "name", "ok"]);
    assert_eq!(g.grid().cell(1, 1), "1,234.50");
    assert_eq!(g.grid().cell(3, 2), "No");
    assert_eq!(g.grid().col_width(2), 12 * 7 + 12);
    assert_eq!(g.grid().col_alignment(1), Alignment::RightJustify);
    // A read-only field takes no edits, from the grid or from code.
    assert!(db::set_text(&mut app, t, "name", "Quill").is_err());
    assert!(db::set_text(&mut app, t, "price", "3").is_ok());
    db::apply(&mut app, t, DataOp::Post).unwrap();
    // Streamed back as written.
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("FieldName = 'price'") && text.contains("DisplayFormat = '#,##0.00'"),
        "{text}"
    );
    // Columns override the fields for the grid.
    app.get_mut::<DBGrid>(grid)
        .unwrap()
        .columns_mut()
        .add()
        .field_name = "ok".into();
    {
        let c = app.get_mut::<DBGrid>(grid).unwrap().columns_mut().add();
        c.field_name = "price".into();
        c.title = "Cost".into();
        c.width = 90;
    }
    app.idle();
    let g = app.get::<DBGrid>(grid).unwrap();
    assert_eq!(g.titles(), ["ok", "Cost"]);
    assert_eq!(
        g.grid().cell(2, 1),
        "3.00",
        "the field's format, under the column's title"
    );
    assert_eq!(g.grid().col_width(2), 90);
    // An item changed through its path is seen too.
    app.get_dyn_mut(grid.id())
        .unwrap()
        .set_path("Columns[1].Visible", Value::Bool(false))
        .unwrap();
    app.idle();
    assert_eq!(app.get::<DBGrid>(grid).unwrap().titles(), ["ok"]);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
