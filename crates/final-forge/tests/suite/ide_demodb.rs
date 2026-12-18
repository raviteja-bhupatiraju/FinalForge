//! The sample database (Harbor Foods): made from the IDE's embedded script in
//! a real SQLite file, its data, constraints, view and triggers; read
//! back through CCL's schema reader (foreign keys, the composite key, the
//! self-reference); added to the Database Explorer by the command, which
//! can make a data module from it, with no path of this machine in the
//! definition; reset is repeatable.  The PostgreSQL and MySQL scripts are
//! only cut into statements here: they have never been run against a server.

use ccl::db::schema::{Schema, TableKind};
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::DefScope;
use final_forge::designer::dbmodule::{ConnectionSpec, DbEngine};
use final_forge::designer::ide::features::dbexplorer::DbExplorerFeature;
use final_forge::designer::ide::features::demodb::{self, Flavor};
use final_forge::designer::ide::features::{self, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rs_demodb_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The sample made in `d`.
fn made(d: &std::path::Path) -> std::path::PathBuf {
    let file = d.join("harborfoods.db");
    let mut app = App::headless();
    let n = demodb::create_database(&mut app, &file).unwrap();
    assert!(n >= 40, "{n} statements");
    file
}

/// The first value of `sql` on the database `file`.
fn scalar(file: &std::path::Path, sql: &str) -> String {
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    let q = app.create::<ccl::db::sqlite::SQLiteQuery>(None);
    app.get_dyn_mut(q.id())
        .unwrap()
        .set_prop("Connection", Value::Ref(Some(c.id())))
        .unwrap();
    app.get_dyn_mut(q.id())
        .unwrap()
        .set_prop("SQL", Value::List(vec![sql.to_string()]))
        .unwrap();
    app.open_data_set(q).unwrap();
    let core = ccl::db::data_set(&app, q.id()).unwrap();
    core.records()
        .next()
        .map(|r| r.values[0].display())
        .unwrap_or_default()
}

/// Runs `sql` on the database `file`.
fn run(file: &std::path::Path, sql: &str) -> Result<(), String> {
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    app[c].execute(sql).map(|_| ()).map_err(|e| e.to_string())
}

fn schema_of(file: &std::path::Path) -> Schema {
    let mut app = App::headless();
    let spec = ConnectionSpec {
        engine: DbEngine::Sqlite,
        database: file.display().to_string(),
        ..Default::default()
    };
    spec.schema(&mut app).unwrap()
}

#[test]
fn the_sample_database_is_made_with_its_data() {
    final_forge::register_languages();
    let d = dir("data");
    let file = made(&d);
    for (table, rows) in [
        ("regions", 4),
        ("territories", 16),
        ("employees", 9),
        ("employee_territories", 20),
        ("categories", 8),
        ("suppliers", 12),
        ("products", 40),
        ("shippers", 3),
        ("customer_segments", 4),
        ("customers", 30),
        ("orders", 250),
        ("order_details", 625),
    ] {
        assert_eq!(
            scalar(&file, &format!("SELECT count(*) FROM {table}")),
            rows.to_string(),
            "{table}"
        );
    }
    // The orders are spread over customers, employees and the two years.
    assert_eq!(
        scalar(&file, "SELECT count(DISTINCT customer_id) FROM orders"),
        "30"
    );
    assert_eq!(
        scalar(&file, "SELECT count(DISTINCT employee_id) FROM orders"),
        "9"
    );
    assert!(
        scalar(
            &file,
            "SELECT count(DISTINCT substr(order_date, 1, 4)) FROM orders"
        )
        .parse::<i32>()
        .unwrap()
            >= 2
    );
    // Every order's total is the sum of its lines (the view says the same).
    assert_eq!(
        scalar(
            &file,
            "SELECT count(*) FROM orders o JOIN order_totals t ON t.order_id = o.order_id WHERE o.order_total <> t.total"
        ),
        "0"
    );
    assert_eq!(scalar(&file, "SELECT count(*) FROM order_totals"), "250");
    assert!(
        scalar(&file, "SELECT count(*) FROM sales_by_category")
            .parse::<i32>()
            .unwrap()
            >= 16
    );
    // The manager column of the self-reference works.
    assert_eq!(
        scalar(
            &file,
            "SELECT manager FROM employee_sales WHERE employee_id = 6"
        ),
        "Marcus Lindqvist"
    );
    // The data is the same every time.
    let again = made(&dir("data2"));
    assert_eq!(
        scalar(&file, "SELECT round(sum(order_total), 2) FROM orders"),
        scalar(&again, "SELECT round(sum(order_total), 2) FROM orders")
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_constraints_hold() {
    final_forge::register_languages();
    let d = dir("checks");
    let file = made(&d);
    for (what, sql) in [
        (
            "a repeated line of an order",
            "INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount) VALUES (1, 4, 1, 1, 0)",
        ),
        (
            "a negative price",
            "INSERT INTO products (product_id, product_name, supplier_id, category_id, unit_price) VALUES (99, 'x', 1, 1, -1)",
        ),
        (
            "a discount over 100%",
            "UPDATE order_details SET discount = 2 WHERE order_id = 1",
        ),
        (
            "a zero quantity",
            "UPDATE order_details SET quantity = 0 WHERE order_id = 1",
        ),
        (
            "a country twice in the region list",
            "INSERT INTO regions (region_id, region_name) VALUES (9, 'Coastal')",
        ),
        (
            "shipping before ordering",
            "UPDATE orders SET shipped_date = '2000-01-01' WHERE order_id = 1",
        ),
        (
            "a discontinued flag of 2",
            "UPDATE products SET discontinued = 2 WHERE product_id = 1",
        ),
    ] {
        assert!(run(&file, sql).is_err(), "{what} must be refused");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_triggers_keep_the_totals_and_log_price_changes() {
    final_forge::register_languages();
    let d = dir("triggers");
    let file = made(&d);
    let total = |o: i32| {
        scalar(
            &file,
            &format!("SELECT order_total FROM orders WHERE order_id = {o}"),
        )
    };
    let sum = |o: i32| {
        scalar(
            &file,
            &format!(
                "SELECT round(sum(unit_price * quantity * (1 - discount)), 2) FROM order_details WHERE order_id = {o}"
            ),
        )
    };
    let before = total(2);
    // A line more: the total follows.  (Order 2 has two lines; product 40 is not among them.)
    run(&file, "INSERT INTO order_details (order_id, product_id, unit_price, quantity, discount) VALUES (2, 40, 6.00, 10, 0)").unwrap();
    assert_ne!(total(2), before);
    assert_eq!(
        total(2).parse::<f64>().unwrap(),
        sum(2).parse::<f64>().unwrap()
    );
    run(
        &file,
        "UPDATE order_details SET quantity = 20 WHERE order_id = 2 AND product_id = 40",
    )
    .unwrap();
    assert_eq!(
        total(2).parse::<f64>().unwrap(),
        sum(2).parse::<f64>().unwrap()
    );
    run(
        &file,
        "DELETE FROM order_details WHERE order_id = 2 AND product_id = 40",
    )
    .unwrap();
    assert_eq!(total(2), before);
    // A price change is logged; setting the same price is not.
    assert_eq!(
        scalar(&file, "SELECT count(*) FROM product_price_history"),
        "0"
    );
    run(
        &file,
        "UPDATE products SET unit_price = 19.50 WHERE product_id = 1",
    )
    .unwrap();
    run(
        &file,
        "UPDATE products SET unit_price = 19.50 WHERE product_id = 1",
    )
    .unwrap();
    assert_eq!(
        scalar(&file, "SELECT count(*) FROM product_price_history"),
        "1"
    );
    assert_eq!(
        scalar(
            &file,
            "SELECT old_price || ' -> ' || new_price FROM product_price_history"
        ),
        "16 -> 19.5"
    );
    // Deleting an order takes its lines with it.
    run(&file, "DELETE FROM orders WHERE order_id = 3").unwrap();
    assert_eq!(
        scalar(
            &file,
            "SELECT count(*) FROM order_details WHERE order_id = 3"
        ),
        "0"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_schema_reader_sees_the_keys_the_views_and_the_indexes() {
    final_forge::register_languages();
    let d = dir("schema");
    let file = made(&d);
    let s = schema_of(&file);
    let tables: Vec<&str> = s
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::Table)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(tables.len(), 13, "{tables:?}");
    let views: Vec<&str> = s
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::View)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(views.len(), 3, "{views:?}");
    // The composite keys.
    assert_eq!(
        s.table("order_details").unwrap().primary_key,
        ["order_id", "product_id"]
    );
    assert_eq!(
        s.table("employee_territories").unwrap().primary_key,
        ["employee_id", "territory_id"]
    );
    // Foreign keys: orders has three, order_details two, employees one to itself.
    let refs = |t: &str| -> Vec<String> {
        let mut v: Vec<String> = s
            .table(t)
            .unwrap()
            .foreign_keys
            .iter()
            .map(|f| {
                format!(
                    "{}->{}.{}",
                    f.columns.join(","),
                    f.ref_table,
                    f.ref_columns.join(",")
                )
            })
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        refs("orders"),
        [
            "customer_id->customers.customer_id",
            "employee_id->employees.employee_id",
            "shipper_id->shippers.shipper_id"
        ]
    );
    assert_eq!(
        refs("order_details"),
        [
            "order_id->orders.order_id",
            "product_id->products.product_id"
        ]
    );
    assert_eq!(refs("employees"), ["reports_to->employees.employee_id"]);
    let all = s.relationships();
    assert!(all.len() >= 13, "{} relationships", all.len());
    // Indexes beyond the keys.
    let idx: Vec<&str> = s
        .table("orders")
        .unwrap()
        .indexes
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert!(
        idx.contains(&"idx_orders_customer") && idx.contains(&"idx_orders_date"),
        "{idx:?}"
    );
    let _ = std::fs::remove_dir_all(&d);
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

fn run_command(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            IdeCommand::Ext(final_forge::designer::ide::features::ExtCommand(id)),
        )
    });
}

#[test]
fn the_command_adds_the_sample_to_the_explorer_and_a_data_module_comes_from_it() {
    final_forge::register_languages();
    let d = dir("explorer");
    let file = d.join("Samples").join("harborfoods.db");
    demodb::set_sample_place(Some(file.clone()));
    let (mut app, ide) = ide();
    run_command(&mut app, ide, demodb::ADD);
    assert!(file.is_file(), "the file is made where the rule says");
    let defs = with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, _, _| f.definitions())
        .unwrap();
    assert_eq!(defs.len(), 1);
    assert_eq!(
        (
            defs[0].0.name.as_str(),
            defs[0].0.engine.as_str(),
            defs[0].1
        ),
        ("Harbor Foods", "sqlite", DefScope::User)
    );
    // Its tables show when it opens.
    with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.load_schema(ide, app, "Harbor Foods")
    });
    let rows =
        with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, _, app| f.tree_rows(app))
            .unwrap();
    for t in [
        "customers",
        "orders",
        "order_details",
        "employees",
        "order_totals",
    ] {
        assert!(
            rows.iter().any(|r| r == &format!("    {t}")),
            "{t} in {rows:?}"
        );
    }
    assert!(
        rows.iter().any(|r| r.starts_with("      order_id : ")
            && r.contains("[PK, FK \u{2192} orders.order_id]")),
        "the composite key's columns are marked: {rows:?}"
    );
    // The views and triggers show in folders of their own, with counts.
    for g in ["  Tables (", "  Views (", "  Triggers ("] {
        assert!(rows.iter().any(|r| r.starts_with(g)), "{g} in {rows:?}");
    }
    assert!(
        rows.iter().any(|r| r == "    sales_by_category")
            && rows
                .iter()
                .any(|r| r == "    order_details_total_insert  (on order_details)"),
        "{rows:?}"
    );
    // A second Add leaves the file as it is (a change of the user's stays).
    run(
        &file,
        "UPDATE customers SET company_name = 'Changed' WHERE customer_id = 'AMBER'",
    )
    .unwrap();
    run_command(&mut app, ide, demodb::ADD);
    assert_eq!(
        scalar(
            &file,
            "SELECT company_name FROM customers WHERE customer_id = 'AMBER'"
        ),
        "Changed"
    );
    assert_eq!(
        with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, _, _| f.definitions())
            .unwrap()
            .len(),
        1,
        "one definition, not two"
    );
    // Create Data Module: the tables and the lookups between them.
    let report = with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.create_data_module(ide, app, "Harbor Foods")
    })
    .unwrap()
    .expect("the module is made");
    assert!(report.added_data_sets.len() >= 13, "{report:?}");
    // The data diagram of the module: a box for each table, the foreign keys as lines.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ViewDataDiagram));
    let view = app[ide]
        .data_diagram_tab()
        .map(|t| t.view)
        .expect("the Data Diagram tab");
    let scene = app[view].scene().clone();
    for t in [
        "CustomersTable",
        "OrdersTable",
        "OrderDetailsTable",
        "EmployeesTable",
        "ProductsTable",
    ] {
        assert!(
            scene.index_of(t).is_some(),
            "{t} in the diagram: {:?}",
            scene
                .nodes
                .iter()
                .map(|n| n.key.clone())
                .collect::<Vec<_>>()
        );
    }
    assert!(
        scene.edges.len() >= 13,
        "{} lines for the foreign keys",
        scene.edges.len()
    );
    demodb::set_sample_place(None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_sample_connection_stores_no_machine_path_and_the_tour_names_its_commands() {
    final_forge::register_languages();
    // Without a test place: the rule, no path of this machine.
    demodb::set_sample_place(None);
    let def = demodb::sample_definition();
    assert_eq!(def.database, demodb::LOCATION);
    assert!(
        def.database.starts_with("$(AppData)/")
            && !def.database.contains(':')
            && !def.database.contains('\\'),
        "{}",
        def.database
    );
    let file = dir("rule").join("connections.toml");
    final_forge::designer::conndefs::write(&file, &[def]).unwrap();
    let toml = std::fs::read_to_string(&file).unwrap();
    assert!(toml.contains("$(AppData)/"), "{toml}");
    for home in ["/home/", "C:\\", "C:/Users"] {
        assert!(!toml.contains(home), "{toml}");
    }
    // The tour names the connection and the commands that exist.
    let tour = demodb::tour_text();
    assert!(
        tour.contains("**Harbor Foods**")
            && tour.contains("Reset Sample Database")
            && tour.contains("Show Sample Database Script")
    );
}

#[test]
fn reset_makes_it_again_and_can_be_repeated() {
    final_forge::register_languages();
    let d = dir("reset");
    let file = d.join("harborfoods.db");
    let mut app = App::headless();
    demodb::create_database(&mut app, &file).unwrap();
    run(&file, "DELETE FROM order_details; DELETE FROM orders; INSERT INTO regions (region_id, region_name) VALUES (50, 'Extra')").unwrap();
    assert_eq!(scalar(&file, "SELECT count(*) FROM orders"), "0");
    for _ in 0..2 {
        demodb::create_database(&mut app, &file).unwrap();
        assert_eq!(scalar(&file, "SELECT count(*) FROM orders"), "250");
        assert_eq!(scalar(&file, "SELECT count(*) FROM regions"), "4");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_server_scripts_are_cut_into_whole_statements() {
    final_forge::register_languages();
    // Never run against a server: only that they are cut where the tools would cut them.
    let pg = Flavor::Postgres.script();
    let statements = demodb::split_script(&pg, Flavor::Postgres);
    assert!(
        statements
            .iter()
            .any(|s| s.starts_with("CREATE FUNCTION customer_sales")
                && s.contains("$$")
                && s.matches("$$").count() == 2),
        "the function is one statement"
    );
    assert!(statements.iter().any(
        |s| s.starts_with("CREATE FUNCTION refresh_order_total") && s.contains("RETURN NULL;")
    ));
    assert_eq!(
        statements
            .iter()
            .filter(|s| s.starts_with("CREATE TRIGGER"))
            .count(),
        2
    );
    let my = Flavor::MySql.script();
    let statements = demodb::split_script(&my, Flavor::MySql);
    assert!(
        statements
            .iter()
            .any(|s| s.starts_with("CREATE PROCEDURE customer_sales") && s.ends_with("END")),
        "the procedure is one statement"
    );
    assert_eq!(
        statements
            .iter()
            .filter(|s| s.starts_with("CREATE TRIGGER"))
            .count(),
        4
    );
    assert!(
        statements
            .iter()
            .all(|s| !s.to_ascii_uppercase().starts_with("DELIMITER"))
    );
    // The same reference data in all three scripts.
    for f in Flavor::ALL {
        let text = f.script();
        assert!(
            text.contains("('AMBER', 'Amberline Grocers'") && text.contains("(35, 'Smoked Salmon'"),
            "{f:?}"
        );
    }
}
