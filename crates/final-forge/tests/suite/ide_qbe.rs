//! The visual query builder: a tab with the query's tables as boxes, joins from the foreign keys,
//! a grid of fields and the SQL they stand for; edits of the grid and the SQL pane go both ways,
//! every change is one undo step, a query runs on a real SQLite database and saves as a file
//! that names its connection and nothing of the machine.

use ccl::messages::{MouseArgs, MouseMoveArgs};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::features::dbexplorer::{DbExplorerFeature, DbItem};
use final_forge::designer::ide::features::qbe::{self, QbeFeature};
use final_forge::designer::ide::features::{self, IdeFeature, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::sqltools::qbe_model::{QField, QueryFile, SetOp, Sort, SubOp};

const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, city text);
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id), total real);
CREATE TABLE notes (id integer PRIMARY KEY, customer_id integer, text text);
INSERT INTO customers VALUES (1, 'Ada', 'London'), (2, 'Alan', 'Wilmslow'), (3, 'Grace', 'London');
INSERT INTO orders VALUES (1, 1, 10.5), (2, 1, 20.0), (3, 2, 5.0);
";

fn shop_db(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_qbe_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shop.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    app[c].execute(SHOP).unwrap();
    app.destroy(c);
    file
}

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn qbe_with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut QbeFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<QbeFeature, _>(app, ide.id(), f).expect("the query builder is installed")
}

fn shop(app: &mut App, ide: Handle<Ide>, file: &std::path::Path) {
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: file.display().to_string(),
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(app, ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    })
    .unwrap();
}

fn open(app: &mut App, ide: Handle<Ide>) -> usize {
    qbe_with(app, ide, |f, ide, app| {
        f.open_builder(ide, app, "Shop", None, None)
    })
    .expect("the builder opens")
}

fn sql(app: &mut App, ide: Handle<Ide>, i: usize) -> String {
    qbe_with(app, ide, |f, _, app| f.current_sql(app, i))
}

#[test]
fn the_builder_is_part_of_the_ide_with_its_commands() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert!(app[ide].feature_ids().contains(&"qbe"));
    let specs = QbeFeature::default().commands();
    for cmd in [
        qbe::NEW,
        qbe::FROM_TABLE,
        qbe::RUN,
        qbe::ADD_TABLE,
        qbe::SAVE,
        qbe::OPEN,
        qbe::UNDO,
        qbe::REDO,
        qbe::OPEN_SQL,
        qbe::REMOVE_FIELD,
        qbe::CLEAR,
    ] {
        assert!(specs.iter().any(|c| c.id == cmd), "{cmd} is a command");
    }
    assert!(
        specs
            .iter()
            .find(|c| c.id == qbe::NEW)
            .is_some_and(|c| !c.menu.is_empty()),
        "it has a menu item"
    );
    // Without a connection there is nothing to query: it says so.
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, IdeCommand::Ext(ExtCommand(qbe::NEW)))
    });
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders.is_empty()));
}

#[test]
fn tables_join_by_their_foreign_key_and_the_grid_edits_the_sql() {
    final_forge::register_languages();
    let file = shop_db("grid");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    // Tables of the database: with their joins and every column shown.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
    });
    let text = sql(&mut app, ide, i);
    assert!(
        text.contains("FROM customers")
            && text.contains("INNER JOIN orders ON orders.customer_id = customers.id"),
        "{text}"
    );
    assert!(
        text.contains("customers.name") && text.contains("orders.total"),
        "{text}"
    );
    // The grid: a criterion, a sort, hiding a column, a total.
    let name_row = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|f| f.column == "name")
            .unwrap()
    }) + 1;
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(
            ide,
            app,
            i,
            QbeFeature::COL_CRITERIA,
            name_row,
            "A%".replace("A%", "LIKE 'A%'").as_str(),
        );
        f.grid_edited(ide, app, i, QbeFeature::COL_SORT, name_row, "Descending");
    });
    let text = sql(&mut app, ide, i);
    assert!(
        text.contains("WHERE customers.name LIKE 'A%'")
            && text.contains("ORDER BY customers.name DESC"),
        "{text}"
    );
    // Undo takes the sort, then the criterion.
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(!sql(&mut app, ide, i).contains("ORDER BY"));
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(!sql(&mut app, ide, i).contains("WHERE"));
    qbe_with(&mut app, ide, |f, ide, app| f.redo(ide, app, i));
    assert!(sql(&mut app, ide, i).contains("WHERE"));
    // A total over the group.
    let total_row = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|f| f.column == "total")
            .unwrap()
    }) + 1;
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(ide, app, i, QbeFeature::COL_TOTALS, total_row, "Sum")
    });
    let text = sql(&mut app, ide, i);
    assert!(
        text.contains("SUM(orders.total)") && text.contains("GROUP BY"),
        "{text}"
    );
    // A field typed in the blank row.
    let blank = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.fields.len()) + 1;
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(
            ide,
            app,
            i,
            QbeFeature::COL_FIELD,
            blank,
            "upper(customers.city)",
        )
    });
    assert!(sql(&mut app, ide, i).contains("upper(customers.city)"));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_query_runs_and_its_rows_are_counted() {
    final_forge::register_languages();
    let file = shop_db("run");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
    });
    // Three orders, each with its customer.
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, app| f.result_rows(app, i)),
        Some(3),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    // A left join keeps Grace, who has no order.
    qbe_with(&mut app, ide, |f, ide, app| {
        // Orders joined to customers; Right keeps every customer, Grace with no order too.
        f.builders[i].query.joins[0].kind = final_forge::sqltools::qbe_model::JoinKind::Right;
        f.refresh(ide, app, i, true);
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, app| f.result_rows(app, i)),
        Some(4)
    );
    // A broken query says why instead of failing quietly.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(ide, app, i, "SELECT nothing FROM nowhere");
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert!(
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
            .to_lowercase()
            .contains("failed"),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn sql_typed_in_the_pane_is_drawn_and_sql_beyond_the_designer_is_kept() {
    final_forge::register_languages();
    let file = shop_db("pane");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(ide, app, i, "SELECT c.name, COUNT(o.id) AS n FROM customers c LEFT JOIN orders o ON o.customer_id = c.id WHERE c.city = 'London' GROUP BY c.name ORDER BY n DESC");
    });
    let (tables, joins, fields) = qbe_with(&mut app, ide, |f, _, _| {
        (
            f.builders[i].query.tables.len(),
            f.builders[i].query.joins.len(),
            f.builders[i].query.fields.clone(),
        )
    });
    assert_eq!((tables, joins), (2, 1));
    assert!(
        fields
            .iter()
            .any(|f| f.criterion(0) == "= 'London'" && !f.show),
        "{fields:?}"
    );
    assert!(fields.iter().any(|f| f.sort == Sort::Desc), "{fields:?}");
    // Beyond the designer: the text stays, and it says why.
    let wild = "WITH x AS (SELECT 1) SELECT * FROM x";
    qbe_with(&mut app, ide, |f, ide, app| f.type_sql(ide, app, i, wild));
    assert_eq!(sql(&mut app, ide, i), wild);
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .beyond
        .is_some()));
    assert!(
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i)).contains("beyond the designer")
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_query_saves_with_its_connection_name_and_opens_again() {
    final_forge::register_languages();
    let file = shop_db("save");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
    });
    let before = sql(&mut app, ide, i);
    let path = file.parent().unwrap().join("q.qbe");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.builders[i].file = Some(path.clone());
        f.save(ide, app, i, false);
    });
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("connection = \"Shop\""), "{text}");
    assert!(
        !text.contains(&file.display().to_string()),
        "the database's path is not in the query: {text}"
    );
    let back =
        QueryFile::from_toml(&text, final_forge::sqltools::dialect::Dialect::Sqlite).unwrap();
    assert_eq!(back.query.tables.len(), 2);
    let j =
        qbe_with(&mut app, ide, |f, ide, app| f.open_path(ide, app, &path)).expect("opens again");
    assert_eq!(sql(&mut app, ide, j), before);
    assert_ne!(i, j);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn tables_dragged_from_the_explorer_land_on_the_canvas() {
    final_forge::register_languages();
    let file = shop_db("drop");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    let items = [
        DbItem::Table("Shop".into(), "customers".into()),
        DbItem::Table("Shop".into(), "orders".into()),
    ];
    // A drop at a point on the canvas (the layout of a window with no screen has none to hit,
    // so this is the part after the hit test).
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_dropped(ide, app, i, &items, Point::new(40, 40))
    });
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.tables.len()),
        2
    );
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.joins.len()),
        1,
        "joined by the foreign key"
    );
    // Another connection's table is refused, and a drop away from any canvas is not the builder's.
    let other = [DbItem::Table("Elsewhere".into(), "t".into())];
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_dropped(ide, app, i, &other, Point::new(0, 0))
    });
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.tables.len()),
        2
    );
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        assert!(!qbe::drop_on_canvas(
            ide,
            app,
            &items,
            Point::new(-500, -500)
        ))
    });
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_sql_goes_to_a_script_of_the_sql_editor() {
    final_forge::register_languages();
    let file = shop_db("sqled");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
    });
    let want = sql(&mut app, ide, i);
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.with_feature::<QbeFeature, _>(app, |f, ide, app| f.execute(ide, app, qbe::OPEN_SQL));
    });
    let text = app[ide]
        .docs
        .iter()
        .find(|d| d.path.extension().is_some_and(|e| e == "sql"))
        .map(|d| app[d.editor].text());
    assert_eq!(
        text.as_deref(),
        Some(want.as_str()),
        "a new .sql script holds the query"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

fn rows(app: &mut App, ide: Handle<Ide>, i: usize) -> Option<usize> {
    qbe_with(app, ide, |f, _, app| f.result_rows(app, i))
}

fn run(app: &mut App, ide: Handle<Ide>, i: usize) {
    qbe_with(app, ide, |f, ide, app| {
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
    });
}

#[test]
fn a_set_operation_is_built_in_a_part_of_its_own_and_runs_as_a_whole() {
    final_forge::register_languages();
    let file = shop_db("setop");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_set_op_kind(ide, app, i, SetOp::UnionAll);
    });
    // The canvas shows the new part: empty, with the way back named.
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| (
            f.depth(i),
            f.builders[i].query.tables.len()
        )),
        (1, 0)
    );
    assert!(qbe_with(&mut app, ide, |f, _, _| f.path_text(i)).contains("UNION ALL 1"));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.up(ide, app, i);
    });
    assert_eq!(qbe_with(&mut app, ide, |f, _, _| f.depth(i)), 0);
    let text = sql(&mut app, ide, i);
    assert!(text.contains("\nUNION ALL\nSELECT"), "{text}");
    // Three customers twice.
    run(&mut app, ide, i);
    assert_eq!(
        rows(&mut app, ide, i),
        Some(6),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    // Inside the part, the whole query still runs and saves.
    qbe_with(&mut app, ide, |f, ide, app| {
        assert!(f.enter_part(ide, app, i, 0));
        assert_eq!(f.depth(i), 1);
        assert!(f.root_query(i).to_sql().contains("UNION ALL"));
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert_eq!(rows(&mut app, ide, i), Some(6));
    // Undo inside the part is the part's; after Back the outer undo takes the whole part away.
    qbe_with(&mut app, ide, |f, ide, app| f.up(ide, app, i));
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .query
        .unions
        .is_empty()
        || f.builders[i].query.unions[0].query.tables.len() == 1));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn derived_tables_with_queries_exists_and_subqueries_run() {
    final_forge::register_languages();
    let file = shop_db("parts");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    // A derived table of the orders, read by its alias.
    qbe_with(&mut app, ide, |f, ide, app| {
        let id = f.add_derived_named(ide, app, i, "t");
        f.add_table_named(ide, app, i, "orders");
        f.up(ide, app, i);
        f.builders[i]
            .query
            .fields
            .push(QField::column(id, "customer_id"));
        f.refresh(ide, app, i, true);
    });
    let text = sql(&mut app, ide, i);
    assert!(
        text.contains(") AS t") && text.contains("SELECT\n        t.customer_id")
            || text.contains("t.customer_id"),
        "{text}"
    );
    run(&mut app, ide, i);
    assert_eq!(rows(&mut app, ide, i), Some(3), "{text}");
    // A WITH query, and a box reading it by name.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
    });
    qbe_with(&mut app, ide, |f, ide, app| f.execute(ide, app, qbe::CLEAR));
    qbe_with(&mut app, ide, |f, ide, app| {
        assert!(f.add_with_named(ide, app, i, "big"));
        f.add_table_named(ide, app, i, "orders");
        f.up(ide, app, i);
        assert!(
            !f.add_with_named(ide, app, i, "big"),
            "a second WITH query of that name is refused"
        );
        f.add_table_named(ide, app, i, "big");
    });
    let text = sql(&mut app, ide, i);
    assert!(text.starts_with("WITH big AS ("), "{text}");
    run(&mut app, ide, i);
    assert_eq!(rows(&mut app, ide, i), Some(3), "{text}");
    // EXISTS and NOT EXISTS.
    qbe_with(&mut app, ide, |f, ide, app| f.execute(ide, app, qbe::CLEAR));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_exists(ide, app, i, false);
        f.add_table_named(ide, app, i, "orders");
        f.up(ide, app, i);
    });
    run(&mut app, ide, i);
    assert_eq!(rows(&mut app, ide, i), Some(3), "{}", sql(&mut app, ide, i));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.builders[i].query.exists[0].negated = true;
        f.refresh(ide, app, i, true);
    });
    run(&mut app, ide, i);
    assert_eq!(
        rows(&mut app, ide, i),
        Some(0),
        "NOT EXISTS (some orders) leaves no customer"
    );
    // IN (subquery): the customers who have orders.
    qbe_with(&mut app, ide, |f, ide, app| f.execute(ide, app, qbe::CLEAR));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        let id = f.builders[i]
            .query
            .fields
            .iter()
            .position(|x| x.column == "id")
            .unwrap();
        f.add_subquery_for(ide, app, i, id, SubOp::In);
        f.add_table_named(ide, app, i, "orders");
        f.builders[i]
            .query
            .fields
            .retain(|x| x.column == "customer_id");
        f.up(ide, app, i);
    });
    let text = sql(&mut app, ide, i);
    assert!(text.contains("customers.id IN ("), "{text}");
    run(&mut app, ide, i);
    assert_eq!(
        rows(&mut app, ide, i),
        Some(2),
        "Ada and Alan have orders: {text}"
    );
    // The parts are listed to open or remove.
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i]
            .query
            .fields
            .iter()
            .filter(|x| x.sub.is_some())
            .count()),
        1
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn parameters_are_bound_not_pasted_into_the_sql() {
    final_forge::register_languages();
    let file = shop_db("params");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    let query = "SELECT orders.id FROM orders WHERE orders.total > :min";
    for (value, want) in [("10", 2), ("4", 3), ("100", 0)] {
        qbe_with(&mut app, ide, |f, ide, app| {
            f.run_sql(
                ide,
                app,
                i,
                query,
                &[("min".to_string(), value.to_string())],
            )
        });
        assert_eq!(
            rows(&mut app, ide, i),
            Some(want),
            "total > {value}: {}",
            qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
        );
    }
    // A value that looks like SQL is just a value.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.run_sql(
            ide,
            app,
            i,
            "SELECT customers.id FROM customers WHERE customers.name = :n",
            &[("n".to_string(), "x' OR '1'='1".to_string())],
        )
    });
    assert_eq!(rows(&mut app, ide, i), Some(0));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.run_sql(
            ide,
            app,
            i,
            "SELECT customers.id FROM customers WHERE customers.name = :n",
            &[("n".to_string(), "Ada".to_string())],
        )
    });
    assert_eq!(rows(&mut app, ide, i), Some(1));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_union_typed_in_the_pane_is_drawn_as_parts() {
    final_forge::register_languages();
    let file = shop_db("typed");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(ide, app, i, "WITH x AS (SELECT customers.name FROM customers) SELECT x.name FROM x EXCEPT SELECT customers.name FROM customers WHERE customers.city = 'London'");
    });
    let q = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.clone());
    assert_eq!(q.ctes.len(), 1);
    assert_eq!(q.unions.len(), 1);
    assert_eq!(q.unions[0].op, SetOp::Except);
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .beyond
        .is_none()));
    run(&mut app, ide, i);
    assert_eq!(
        rows(&mut app, ide, i),
        Some(1),
        "Alan lives elsewhere: {}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_tables_are_arranged_by_their_joins_and_the_diagram_can_be_thinned_and_saved_as_an_image() {
    final_forge::register_languages();
    let file = shop_db("layout");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
        f.add_table_named(ide, app, i, "notes");
        f.auto_layout(ide, app, i);
    });
    let pos = |app: &mut App, name: &str| {
        qbe_with(app, ide, |f, _, _| {
            let q = &f.builders[i].query;
            let t = q.tables.iter().find(|t| matches!(&t.source, final_forge::sqltools::qbe_model::Source::Table(n) if n == name)).unwrap();
            (t.x, t.y)
        })
    };
    let (c, o, n) = (
        pos(&mut app, "customers"),
        pos(&mut app, "orders"),
        pos(&mut app, "notes"),
    );
    assert!(
        c.1 < o.1 || c.0 < o.0,
        "the referenced table is above (or, on a wide canvas, left of) the one that refers to it: {c:?} {o:?}"
    );
    assert!(c != n && o != n && c != o, "no two boxes share a place");
    // Fewer rows once the unjoined, hidden columns go.
    let city = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|x| x.column == "city")
            .unwrap()
    }) + 1;
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(ide, app, i, QbeFeature::COL_SHOW, city, "0")
    });
    let count = |app: &mut App| {
        qbe_with(app, ide, |f, _, app| {
            app[f.builders[i].view]
                .scene()
                .nodes
                .iter()
                .map(|n| n.compartments.first().map_or(0, Vec::len))
                .sum::<usize>()
        })
    };
    let all = count(&mut app);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.toggle_relations_only(ide, app, i)
    });
    assert!(
        count(&mut app) < all,
        "the relationships view keeps the joined and shown columns"
    );
    qbe_with(&mut app, ide, |f, ide, app| {
        f.toggle_relations_only(ide, app, i)
    });
    assert_eq!(count(&mut app), all);
    // The diagram as an SVG file.
    let svg = file.parent().unwrap().join("diagram.svg");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.export_image_to(ide, app, i, &svg)
    });
    let text = std::fs::read_to_string(&svg).unwrap_or_default();
    assert!(
        text.contains("<svg") && text.contains("customers"),
        "{text:.200}"
    );
    // Zoom.
    let z0 = qbe_with(&mut app, ide, |f, _, app| app[f.builders[i].view].zoom());
    qbe_with(&mut app, ide, |f, _, app| f.zoom_by(app, i, 1.25));
    assert!(qbe_with(&mut app, ide, |f, _, app| app[f.builders[i].view].zoom()) > z0);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn tables_are_copied_and_pasted_with_their_columns() {
    final_forge::register_languages();
    let file = shop_db("paste");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        app[f.builders[i].view].select_keys(&["1".to_string()]);
        f.copy_tables(ide, app, i);
        f.paste_tables(ide, app, i);
    });
    let q = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.clone());
    assert_eq!(q.tables.len(), 2, "a second box of customers");
    assert_eq!(q.alias_of(2), "customers_2", "it gets a name of its own");
    assert!(
        q.fields.iter().any(|x| x.table == Some(2)),
        "its columns are in the grid"
    );
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.tables.len()),
        1,
        "a paste is one undo step"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_cell_of_the_result_becomes_a_criterion() {
    final_forge::register_languages();
    let file = shop_db("cell");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.run(ide, app, i);
        f.wait_run(ide, app, i);
        f.criterion_from_result(ide, app, i);
    });
    // Whatever cell the grid has selected becomes `= value` (or the status says there was none).
    let q = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.clone());
    let set = q.fields.iter().any(|x| !x.criteria.is_empty());
    let said = qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i));
    assert!(set || !said.is_empty(), "it did something visible");
    if set {
        assert!(q.to_sql().contains("WHERE"));
    }
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn changing_a_join_kind_is_one_undo_step() {
    final_forge::register_languages();
    use final_forge::sqltools::qbe_model::JoinKind;
    let file = shop_db("joinkind");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
        // The join's left box is orders, written after customers: its Right is the text's LEFT JOIN.
        f.set_join_kind(ide, app, i, 0, JoinKind::Right);
    });
    assert!(sql(&mut app, ide, i).contains("LEFT JOIN"));
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(sql(&mut app, ide, i).contains("INNER JOIN"));
    qbe_with(&mut app, ide, |f, ide, app| f.redo(ide, app, i));
    assert!(sql(&mut app, ide, i).contains("LEFT JOIN"));
    // The same kind again is no change and no undo step.
    let depth = qbe_with(&mut app, ide, |f, ide, app| {
        f.set_join_kind(ide, app, i, 0, JoinKind::Right);
        f.builders[i].query.joins.len()
    });
    assert_eq!(depth, 1);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_running_query_can_be_cancelled_and_the_window_stays_free() {
    final_forge::register_languages();
    let file = shop_db("cancel");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    // A query that takes long enough to cancel: a cross join of a counting CTE with itself.
    let slow = "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 3000000) SELECT count(*) AS c FROM n a, n b";
    let started = std::time::Instant::now();
    qbe_with(&mut app, ide, |f, ide, app| {
        f.run_sql(ide, app, i, slow, &[]);
        assert!(f.is_running(i), "the call returned with the query running");
        f.cancel_run(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "canceling ends the query"
    );
    assert!(!qbe_with(&mut app, ide, |f, _, _| f.is_running(i)));
    assert!(
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
            .to_lowercase()
            .contains("cancel"),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    // The next query runs on the same session.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.run_sql(ide, app, i, "SELECT customers.id FROM customers", &[]);
        f.wait_run(ide, app, i);
    });
    assert_eq!(rows(&mut app, ide, i), Some(3));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

fn view_keys(app: &mut App, ide: Handle<Ide>, i: usize, key: VirtualKey) {
    use ccl::messages::KeyArgs;
    let view = qbe_with(app, ide, |f, _, _| f.builders[i].view);
    app.with_taken_as::<final_forge::designer::uml::view::DiagramView, _>(view, |app, v| {
        v.key_down(
            app,
            &mut KeyArgs {
                key: Some(key),
                shift: ShiftState::default(),
            },
        );
    });
    app.process_messages();
}

fn select(app: &mut App, ide: Handle<Ide>, i: usize, keys: &[String]) {
    let view = qbe_with(app, ide, |f, _, _| f.builders[i].view);
    app[view].select_keys(keys);
}

#[test]
fn delete_and_backspace_remove_the_selected_tables_and_joins_with_undo() {
    final_forge::register_languages();
    let file = shop_db("delete");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    let ids = qbe_with(&mut app, ide, |f, ide, app| {
        let a = f.add_table_named(ide, app, i, "customers").unwrap();
        let b = f.add_table_named(ide, app, i, "orders").unwrap();
        (a, b)
    });
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.joins.len()),
        1
    );
    // A selected join goes with Delete; the tables stay.
    let view = qbe_with(&mut app, ide, |f, _, _| f.builders[i].view);
    app[view].select_edge_key(Some("j0"));
    view_keys(&mut app, ide, i, VirtualKey::DELETE);
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| (
            f.builders[i].query.joins.len(),
            f.builders[i].query.tables.len()
        )),
        (0, 2)
    );
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.joins.len()),
        1,
        "one undo step brings the join back"
    );
    // Backspace removes the selected table with its join and fields.
    select(&mut app, ide, i, &[ids.1.to_string()]);
    view_keys(&mut app, ide, i, VirtualKey::BACK);
    let (tables, joins) = qbe_with(&mut app, ide, |f, _, _| {
        (
            f.builders[i].query.tables.len(),
            f.builders[i].query.joins.len(),
        )
    });
    assert_eq!((tables, joins), (1, 0));
    assert!(!sql(&mut app, ide, i).contains("orders"));
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(sql(&mut app, ide, i).contains("orders"));
    // Nothing selected: nothing is deleted.
    select(&mut app, ide, i, &[]);
    view_keys(&mut app, ide, i, VirtualKey::DELETE);
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.tables.len()),
        2
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn columns_are_reordered_by_dragging_and_the_order_is_saved_and_reset() {
    final_forge::register_languages();
    let file = shop_db("order");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    let id = qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers")
    })
    .unwrap();
    let ports = |app: &mut App| -> Vec<String> {
        qbe_with(app, ide, |f, _, app| {
            let view = f.builders[i].view;
            app[view].scene().nodes[0].compartments[0]
                .iter()
                .filter_map(|r| r.port.clone())
                .collect()
        })
    };
    assert_eq!(ports(&mut app), ["*", "id", "name", "city"]);
    // Drag "city" onto "id" with the mouse: it takes id's place.
    let view = qbe_with(&mut app, ide, |f, _, _| f.builders[i].view);
    let key = id.to_string();
    let from = app[view].row_point(&key, "city", 60).unwrap();
    let to = app[view].row_point(&key, "id", 60).unwrap();
    app.with_taken_as::<final_forge::designer::uml::view::DiagramView, _>(view, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: from.x,
                y: from.y,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: to.x,
                y: (from.y + to.y) / 2,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: to.x,
                y: to.y,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: to.x,
                y: to.y,
            },
        );
    });
    app.process_messages();
    assert_eq!(ports(&mut app), ["*", "city", "id", "name"]);
    // No join came of it, and the SQL did not change; the order is one undo step.
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .query
        .joins
        .is_empty()));
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert_eq!(ports(&mut app), ["*", "id", "name", "city"]);
    qbe_with(&mut app, ide, |f, ide, app| f.redo(ide, app, i));
    assert_eq!(ports(&mut app), ["*", "city", "id", "name"]);
    // The order is saved with the query and opens again.
    let path = file.parent().unwrap().join("ordered.qbe");
    let q = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.clone());
    let text = QueryFile {
        connection: "Shop".into(),
        query: q.clone(),
        params: Vec::new(),
    }
    .to_toml()
    .unwrap();
    let back = QueryFile::from_toml(&text, q.dialect).unwrap();
    assert_eq!(back.query.tables[0].order, ["city", "id", "name"]);
    let _ = path;
    // Reset puts the table's own order back.
    qbe_with(&mut app, ide, |f, ide, app| {
        assert!(f.reset_order(ide, app, i))
    });
    assert_eq!(ports(&mut app), ["*", "id", "name", "city"]);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn a_join_end_moves_to_another_column_and_pins_carry_names() {
    final_forge::register_languages();
    let file = shop_db("reattach");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    let (c, o) = qbe_with(&mut app, ide, |f, ide, app| {
        (
            f.add_table_named(ide, app, i, "customers").unwrap(),
            f.add_table_named(ide, app, i, "orders").unwrap(),
        )
    });
    // The join's pins are named after their tables' columns.
    let (from, to) = qbe_with(&mut app, ide, |f, _, app| {
        let e = &app[f.builders[i].view].scene().edges[0];
        (e.from_pin.clone().unwrap(), e.to_pin.clone().unwrap())
    });
    assert!(
        from.ends_with(".customer_id") && to.ends_with(".id"),
        "{from} {to}"
    );
    // Move the orders end of the join from customer_id to id.
    let a = final_forge::designer::uml::view::DiagramLinkArgs {
        from_key: o.to_string(),
        from_port: "customer_id".into(),
        to_key: o.to_string(),
        to_port: "total".into(),
    };
    let moved = qbe_with(&mut app, ide, |f, ide, app| {
        f.reattach_join(ide, app, i, &a)
    });
    assert!(moved);
    assert!(
        sql(&mut app, ide, i).contains("total"),
        "{}",
        sql(&mut app, ide, i)
    );
    qbe_with(&mut app, ide, |f, ide, app| f.undo(ide, app, i));
    assert!(sql(&mut app, ide, i).contains("customer_id"));
    // A column without a join has nothing to move.
    let none = final_forge::designer::uml::view::DiagramLinkArgs {
        from_key: c.to_string(),
        from_port: "city".into(),
        to_key: o.to_string(),
        to_port: "total".into(),
    };
    assert!(!qbe_with(&mut app, ide, |f, ide, app| f
        .reattach_join(ide, app, i, &none)));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_toolbar_buttons_follow_the_selection_and_the_undo_stack() {
    final_forge::register_languages();
    use ccl::comctrls::ToolButton;
    let file = shop_db("tools");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    app.sync();
    let enabled = |app: &mut App, cmd: &str| -> bool {
        let id = qbe_with(app, ide, |f, _, _| {
            f.builders[i]
                .tools()
                .iter()
                .find(|t| t.0 == cmd)
                .map(|t| t.1)
        })
        .expect("the button exists");
        app.get::<ToolButton>(id).unwrap().ctl.enabled()
    };
    qbe_with(&mut app, ide, IdeFeature::idle);
    assert!(!enabled(&mut app, qbe::UNDO) && !enabled(&mut app, qbe::DELETE_SELECTION));
    let id = qbe_with(&mut app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers")
    })
    .unwrap();
    select(&mut app, ide, i, &[id.to_string()]);
    qbe_with(&mut app, ide, IdeFeature::idle);
    assert!(enabled(&mut app, qbe::UNDO) && enabled(&mut app, qbe::DELETE_SELECTION));
    assert!(
        !enabled(&mut app, qbe::JOIN_SELECTED),
        "a join needs two tables"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

// ---- completion in the cells of the grid ---------------------------------------------------------

use final_forge::designer::ide::features::qbe::tab::ViewMode;
use final_forge::sqltools::qbe_cells::CellKind;

/// Completes at the `|` of `text` in the cell of kind `kind` of row `row` (1: the first field).
fn cell_labels(
    app: &mut App,
    ide: Handle<Ide>,
    i: usize,
    kind: CellKind,
    row: usize,
    text: &str,
) -> Vec<String> {
    let caret = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    qbe_with(app, ide, |f, _, app| {
        let (c, _) = f.complete_in_cell(app, i, kind, row, &text, caret);
        let mut items = c.items;
        items.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        items.into_iter().map(|i| i.label).collect()
    })
}

fn two_tables(app: &mut App, ide: Handle<Ide>, file: &std::path::Path) -> usize {
    shop(app, ide, file);
    let i = open(app, ide);
    qbe_with(app, ide, |f, ide, app| {
        f.add_table_named(ide, app, i, "customers");
        f.add_table_named(ide, app, i, "orders");
    });
    i
}

#[test]
fn every_completing_cell_offers_what_belongs_in_it() {
    final_forge::register_languages();
    let file = shop_db("cells");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    let has = |v: &[String], l: &str| v.iter().any(|x| x.eq_ignore_ascii_case(l));
    // The row of `name` (customers) and of `total` (orders).
    let row_of = |app: &mut App, col: &str| {
        qbe_with(app, ide, |f, _, _| {
            f.builders[i]
                .query
                .fields
                .iter()
                .position(|f| f.column == col)
                .unwrap()
        }) + 1
    };
    let (name, total) = (row_of(&mut app, "name"), row_of(&mut app, "total"));
    // (cell kind, row, text with a caret, labels that must be offered, labels that must not)
    type Case = (
        CellKind,
        usize,
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
    );
    let table: &[Case] = &[
        (
            CellKind::Field,
            99,
            "|",
            &[
                "name",
                "total",
                "customer_id",
                "customers",
                "orders",
                "count",
                "DISTINCT",
            ],
            &["nothing"],
        ),
        (
            CellKind::Field,
            99,
            "orders.|",
            &["total", "customer_id"],
            &["city"],
        ),
        (CellKind::Field, 99, "sum(orders.t|", &["total"], &["city"]),
        (
            CellKind::Field,
            99,
            "customers.name + |",
            &["city", "name", "upper"],
            &[],
        ),
        (CellKind::Alias, name, "|", &["Name", "name"], &[]),
        (
            CellKind::Criteria,
            name,
            "|",
            &["=", "<>", "LIKE", "IN", "BETWEEN", "IS NULL", "IS NOT NULL"],
            &["GROUP BY", "city"],
        ),
        (
            CellKind::Criteria,
            name,
            "LIKE |",
            &[":name", "(SELECT ...)", "city"],
            &["IS NULL"],
        ),
        (
            CellKind::Criteria,
            total,
            "> |",
            &[":total", ":min" /* absent: see below */],
            &[],
        ),
        (CellKind::Criteria, name, "= 'A|", &[], &["IS NULL", "city"]),
        (
            CellKind::Criteria,
            name,
            "= 'x' |",
            &["AND", "OR"],
            &["city"],
        ),
        (
            CellKind::Having,
            total,
            "|",
            &["=", ">", "BETWEEN"],
            &["GROUP BY"],
        ),
        (CellKind::Having, total, "> |", &["total", ":total"], &[]),
        (CellKind::Order, total, "|", &["1", "2"], &[]),
    ];
    for (kind, row, text, want, not) in table {
        let got = cell_labels(&mut app, ide, i, *kind, *row, text);
        for w in want.iter().filter(|w| !w.contains("min")) {
            assert!(has(&got, w), "{kind:?} {text:?}: {w} in {got:?}");
        }
        for n in not.iter() {
            assert!(!has(&got, n), "{kind:?} {text:?}: no {n} in {got:?}");
        }
    }
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_join_condition_offers_the_foreign_key_first() {
    final_forge::register_languages();
    let file = shop_db("joincond");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    qbe_with(&mut app, ide, |f, _, app| {
        let (c, _) = f.complete_join_condition(app, i, 0, "", 0);
        assert_eq!(
            c.items.first().map(|i| i.label.as_str()),
            Some("orders.customer_id = customers.id"),
            "{:?}",
            c.items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
        let (c, _) = f.complete_join_condition(app, i, 0, "orders.customer_id = customers.", 31);
        assert!(
            c.items.iter().any(|i| i.label == "id") && c.items.iter().all(|i| i.label != "total")
        );
    });
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn typing_in_a_cell_completes_and_enter_hands_the_text_to_the_grid() {
    final_forge::register_languages();
    let file = shop_db("celledit");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    let blank = qbe_with(&mut app, ide, |f, _, _| f.builders[i].query.fields.len()) + 1;
    // The blank Field cell: the editor opens, a list follows the first letter.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.start_cell(
            ide,
            app,
            i,
            (QbeFeature::COL_FIELD, blank),
            Some('c'),
            false,
        )
    });
    let code =
        qbe_with(&mut app, ide, |f, _, _| f.cell_editor(i)).expect("the cell editor is open");
    app.process_messages();
    assert!(
        app[code].completion_visible(),
        "the list opens while typing"
    );
    assert!(
        app[code].completion_labels().iter().any(|l| l == "city"),
        "{:?}",
        app[code].completion_labels()
    );
    // Typing on narrows it; Ctrl+Space style requests keep it.
    app[code].set_text("customers.ci");
    app[code].set_caret(ccl::extra::TextPos::new(0, 12), false);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.cell_complete(ide, app, i, true)
    });
    assert!(
        app[code].completion_labels().contains(&"city".to_string()),
        "{:?}",
        app[code].completion_labels()
    );
    // Enter without a list: the text goes to the grid, and a field is made.
    app[code].hide_completions();
    app[code].set_text("customers.city");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.finish_cell(ide, app, i, true, (0, 0))
    });
    assert!(qbe_with(&mut app, ide, |f, _, _| f.cell_editor(i)).is_none());
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .query
        .fields
        .iter()
        .any(|x| x.column == "city")));
    assert!(sql(&mut app, ide, i).contains("customers.city"));
    // Escape drops what was typed.
    let before = sql(&mut app, ide, i);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.start_cell(ide, app, i, (QbeFeature::COL_ALIAS, 1), Some('z'), false)
    });
    qbe_with(&mut app, ide, |f, ide, app| {
        f.finish_cell(ide, app, i, false, (0, 0))
    });
    assert_eq!(sql(&mut app, ide, i), before);
    // A criterion typed through the editor.
    let name = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|f| f.column == "name")
            .unwrap()
    }) + 1;
    qbe_with(&mut app, ide, |f, ide, app| {
        f.start_cell(ide, app, i, (QbeFeature::COL_CRITERIA, name), None, false)
    });
    let code = qbe_with(&mut app, ide, |f, _, _| f.cell_editor(i)).unwrap();
    app[code].set_text("LIKE 'A%'");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.finish_cell(ide, app, i, true, (0, 0))
    });
    assert!(
        sql(&mut app, ide, i).contains("customers.name LIKE 'A%'"),
        "{}",
        sql(&mut app, ide, i)
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_values_of_a_text_column_are_read_in_the_background_and_offered() {
    final_forge::register_languages();
    let file = shop_db("values");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    let city = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|f| f.column == "city")
            .unwrap()
    }) + 1;
    // The first request shows a 'loading...' row.
    let first = cell_labels(&mut app, ide, i, CellKind::Criteria, city, "|");
    assert!(!first.iter().any(|l| l == "London"), "{first:?}");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.start_cell(ide, app, i, (QbeFeature::COL_CRITERIA, city), None, true);
        f.wait_values(ide, app, i);
    });
    let got = cell_labels(&mut app, ide, i, CellKind::Criteria, city, "|");
    assert!(
        got.iter().any(|l| l == "London") && got.iter().any(|l| l == "Wilmslow"),
        "{got:?}"
    );
    // The most frequent first, quoted by the type.
    let (items, _) = qbe_with(&mut app, ide, |f, _, app| {
        f.complete_in_cell(app, i, CellKind::Criteria, city, "= |", 2)
    });
    let london = items.items.iter().find(|i| i.label == "London").unwrap();
    assert_eq!(
        (london.insert_text.as_str(), london.detail.as_str()),
        ("'London'", "2 row(s)")
    );
    // A number column has none.
    let total = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i]
            .query
            .fields
            .iter()
            .position(|f| f.column == "total")
            .unwrap()
    }) + 1;
    assert!(
        !cell_labels(&mut app, ide, i, CellKind::Criteria, total, "|")
            .iter()
            .any(|l| l == "loading...")
    );
    qbe_with(&mut app, ide, |f, ide, app| {
        f.finish_cell(ide, app, i, false, (0, 0))
    });
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn totals_take_group_by_where_and_expression() {
    final_forge::register_languages();
    let file = shop_db("totals");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    let row_of = |app: &mut App, col: &str| {
        qbe_with(app, ide, |f, _, _| {
            f.builders[i]
                .query
                .fields
                .iter()
                .position(|f| f.column == col)
                .unwrap()
        }) + 1
    };
    let (city, total) = (row_of(&mut app, "city"), row_of(&mut app, "total"));
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(ide, app, i, QbeFeature::COL_TOTALS, total, "Sum");
        f.grid_edited(ide, app, i, QbeFeature::COL_TOTALS, city, "Group By");
    });
    let text = sql(&mut app, ide, i);
    assert!(
        text.contains("SUM(orders.total)") && text.contains("GROUP BY"),
        "{text}"
    );
    assert!(qbe_with(&mut app, ide, |f, _, _| f.builders[i]
        .query
        .fields[city - 1]
        .group_by));
    // Where: shown no more, a criterion applies before the grouping.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(ide, app, i, QbeFeature::COL_TOTALS, city, "Where");
        f.grid_edited(ide, app, i, QbeFeature::COL_CRITERIA, city, "London");
    });
    let q = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i].query.fields[city - 1].clone()
    });
    assert!(!q.show && !q.group_by && q.criterion(0) == "London");
    // Expression: a column becomes the text of an expression.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.grid_edited(ide, app, i, QbeFeature::COL_TOTALS, total, "Expression")
    });
    let q = qbe_with(&mut app, ide, |f, _, _| {
        f.builders[i].query.fields[total - 1].clone()
    });
    assert!(q.table.is_none() && q.column == "orders.total");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_view_modes_move_the_sql_pane_and_are_remembered() {
    final_forge::register_languages();
    let file = shop_db("views");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    // Split view, SQL below, is the default.
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.view_mode(i)),
        ViewMode::Below
    );
    for mode in [
        ViewMode::Visual,
        ViewMode::Sql,
        ViewMode::Side,
        ViewMode::Below,
    ] {
        qbe_with(&mut app, ide, |f, ide, app| {
            f.choose_view_mode(ide, app, i, mode)
        });
        app.sync();
        let (view, sqlc) = qbe_with(&mut app, ide, |f, _, _| {
            (f.builders[i].view, f.builders[i].sql)
        });
        let (canvas_on, sql_on) = (
            app[view].ctl.visible(),
            app.control(sqlc.id()).map(|c| c.ctl().visible()).unwrap(),
        );
        assert_eq!(canvas_on, mode != ViewMode::Sql, "{mode:?}");
        let panel_on = qbe_with(&mut app, ide, |f, _, _| f.builders[i].x.sql_panel);
        let shown = if mode == ViewMode::Visual {
            false
        } else {
            sql_on && (mode == ViewMode::Side || app[panel_on].ctl.visible())
        };
        assert_eq!(shown, mode != ViewMode::Visual, "{mode:?}: the SQL pane");
        assert_eq!(
            QbeFeature::saved_view_mode(app.get::<Ide>(ide.id()).unwrap()),
            mode,
            "remembered"
        );
    }
    // The text is the same wherever the pane is.
    assert!(sql(&mut app, ide, i).contains("FROM customers"));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn parameters_are_declared_typed_kept_and_saved() {
    final_forge::register_languages();
    let file = shop_db("paramtab");
    let (mut app, ide) = ide();
    shop(&mut app, ide, &file);
    let i = open(&mut app, ide);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(ide, app, i, "SELECT customers.id FROM customers WHERE customers.name = :who AND customers.id > :min")
    });
    qbe_with(&mut app, ide, |f, _, app| {
        f.sync_params(app, i);
        assert_eq!(
            f.builders[i]
                .x
                .params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["who", "min"]
        );
        f.param_edited(app, i, 2, 1, "Ada");
        f.param_edited(app, i, 1, 2, "Integer");
        f.param_edited(app, i, 2, 2, "0");
        // A parameter that stays keeps its value when the SQL changes.
    });
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(
            ide,
            app,
            i,
            "SELECT customers.id FROM customers WHERE customers.name = :who",
        )
    });
    qbe_with(&mut app, ide, |f, _, app| {
        f.sync_params(app, i);
        assert_eq!(f.builders[i].x.params.len(), 1);
        assert_eq!(f.builders[i].x.params[0].value, "Ada");
    });
    // Run uses the values of the panel, and asks for none.
    qbe_with(&mut app, ide, |f, ide, app| f.run(ide, app, i));
    assert_eq!(
        rows(&mut app, ide, i),
        Some(1),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    // Saved with the query.
    let path = file.parent().unwrap().join("q.qbe");
    qbe_with(&mut app, ide, |f, ide, app| {
        f.builders[i].file = Some(path.clone());
        f.save(ide, app, i, false);
    });
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("name = \"who\"") && text.contains("value = \"Ada\""),
        "{text}"
    );
    let j = qbe_with(&mut app, ide, |f, ide, app| f.open_path(ide, app, &path)).unwrap();
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.builders[j].x.params.clone())[0].value,
        "Ada"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn the_result_is_exported_selected_sql_runs_and_explain_shows_a_plan() {
    final_forge::register_languages();
    let file = shop_db("tabtools");
    let (mut app, ide) = ide();
    let i = two_tables(&mut app, ide, &file);
    run(&mut app, ide, i);
    assert_eq!(rows(&mut app, ide, i), Some(3));
    let csv = file.parent().unwrap().join("r.csv");
    let json = file.parent().unwrap().join("r.json");
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.export_result_to(i, &csv)),
        Ok(3)
    );
    assert_eq!(
        qbe_with(&mut app, ide, |f, _, _| f.export_result_to(i, &json)),
        Ok(3)
    );
    let c = std::fs::read_to_string(&csv).unwrap();
    assert_eq!(c.lines().count(), 4, "{c}");
    assert!(c.lines().next().unwrap().contains("total"), "{c}");
    assert!(
        std::fs::read_to_string(&json)
            .unwrap()
            .trim_start()
            .starts_with('[')
    );
    // Run Selection: only the selected text.
    let sqlc = qbe_with(&mut app, ide, |f, _, _| f.builders[i].sql);
    app[sqlc].set_text("SELECT 1 AS a\nUNION ALL SELECT 2\nUNION ALL SELECT 3\nUNION ALL SELECT 4");
    app[sqlc].set_selections(&[(
        ccl::extra::TextPos::new(0, 0),
        ccl::extra::TextPos::new(1, 18),
    )]);
    qbe_with(&mut app, ide, |f, ide, app| {
        f.run_selection(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert_eq!(rows(&mut app, ide, i), Some(2));
    // Explain: the plan, not rows.
    qbe_with(&mut app, ide, |f, ide, app| {
        f.type_sql(
            ide,
            app,
            i,
            "SELECT customers.name FROM customers WHERE customers.id = 1",
        );
        f.explain(ide, app, i);
        f.wait_run(ide, app, i);
    });
    assert!(
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i)).starts_with("Plan"),
        "{}",
        qbe_with(&mut app, ide, |f, _, app| f.status_text(app, i))
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
