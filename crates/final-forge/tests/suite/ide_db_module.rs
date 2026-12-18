//! Database data modules: the Connect to Database wizard's generation
//! (connection, table datasets, data sources, persistent fields, lookups,
//! master-detail links) against a real SQLite database, and against the
//! PostgreSQL / MySQL test servers when `CCL_TEST_PG` / `CCL_TEST_MYSQL`
//! name them (`host=... port=... dbname=... user=... password=...`;
//! unset: "skipped"); refreshes that only add; one undo step in the IDE;
//! the generated module streamed and run headless; queries made from a
//! table and from a relationship; the wizard's dialog driven without a
//! modal loop.

use ccl::db::{self, DataOp, FieldValue};
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::datamodule::DataModuleDesign;
use final_forge::designer::db_wizard::{WizardDialog, WizardResult};
use final_forge::designer::dbmodule::{self as dm, ConnectionSpec, DbEngine, ErdFile, GenOptions};
use final_forge::designer::fields_editor::{Kind, items};
use final_forge::designer::ide::Ide;

/// The sample shop of the server tests, in SQLite.
const SHOP: &str = "
PRAGMA foreign_keys = ON;
CREATE TABLE categories (
  id integer PRIMARY KEY,
  name varchar(60) NOT NULL UNIQUE,
  parent_id integer REFERENCES categories (id) ON DELETE SET NULL
);
CREATE TABLE products (
  id integer PRIMARY KEY,
  sku char(8) NOT NULL UNIQUE,
  name varchar(100) NOT NULL,
  category_id integer NOT NULL REFERENCES categories (id) ON DELETE RESTRICT,
  price numeric(10,2) NOT NULL DEFAULT 0,
  in_stock boolean NOT NULL DEFAULT 1
);
CREATE TABLE customers (
  id integer PRIMARY KEY,
  name text NOT NULL,
  email text UNIQUE,
  created_at timestamp NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE orders (
  id integer PRIMARY KEY,
  customer_id integer NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
  ordered_on date NOT NULL,
  status varchar(10) NOT NULL DEFAULT 'new',
  note text
);
CREATE TABLE order_items (
  order_id integer NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
  line_no smallint NOT NULL,
  product_id integer NOT NULL REFERENCES products (id),
  quantity integer NOT NULL,
  unit_price numeric(10,2) NOT NULL,
  PRIMARY KEY (order_id, line_no)
);
CREATE VIEW order_totals AS
  SELECT o.id AS order_id, c.name AS customer, sum(i.quantity * i.unit_price) AS total
  FROM orders o JOIN customers c ON c.id = o.customer_id JOIN order_items i ON i.order_id = o.id
  GROUP BY o.id, c.name;
INSERT INTO categories (id, name, parent_id) VALUES (1, 'Hardware', NULL), (2, 'Tools', 1), (3, 'Garden', NULL), (4, 'Fasteners', 1);
INSERT INTO products (id, sku, name, category_id, price, in_stock) VALUES
  (1, 'HM-00001', 'Claw hammer', 2, 19.99, 1), (2, 'SD-00002', 'Screwdriver set', 2, 24.50, 1),
  (3, 'RK-00003', 'Leaf rake', 3, 15.00, 0), (4, 'NL-00004', 'Nails (500)', 4, 6.25, 1);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', 'alan@example.com'), (3, 'Grace Hopper', NULL);
INSERT INTO orders (id, customer_id, ordered_on, status, note) VALUES (1, 1, '2024-04-01', 'paid', 'first order'), (2, 1, '2024-04-15', 'shipped', NULL), (3, 2, '2024-05-01', 'new', NULL);
INSERT INTO order_items VALUES (1, 1, 1, 1, 19.99), (1, 2, 4, 2, 6.25), (2, 1, 2, 1, 24.50), (3, 1, 3, 3, 15.00);
";

/// A fresh SQLite file with [`SHOP`] in it.
fn shop_db(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_dbmodule_{}_{tag}", std::process::id()));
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

fn sqlite_spec(file: &std::path::Path) -> ConnectionSpec {
    ConnectionSpec {
        engine: DbEngine::Sqlite,
        database: file.display().to_string(),
        ..Default::default()
    }
}

/// A designed data module (the IDE's stand-in), on a host form.
fn data_module(app: &mut App) -> (ComponentId, Handle<DesignSurface>) {
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(900, 700);
    let root = app.create::<DataModuleDesign>(None);
    app.get_mut::<DataModuleDesign>(root)
        .unwrap()
        .form
        .ctl
        .base
        .set_name("ShopData");
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(app, surface, root.id());
    app.show_form(host);
    (root.id(), surface)
}

fn find(app: &App, root: ComponentId, name: &str) -> ComponentId {
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn text(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .unwrap()
        .get_prop(prop)
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn reference(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .unwrap()
        .get_prop(prop)
        .unwrap_or(Value::Nil)
        .as_ref()
        .flatten()
        .and_then(|r| app.get_dyn(r))
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

/// The persistent field `name` of dataset `ds`, as streamed.
fn field(app: &App, ds: ComponentId, name: &str) -> Vec<(String, Value)> {
    items(app, ds, Kind::Fields)
        .into_iter()
        .find(|f| {
            f.iter()
                .any(|(k, v)| k == "FieldName" && v.to_text() == name)
        })
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn ftext(f: &[(String, Value)], prop: &str) -> String {
    f.iter()
        .find(|(k, _)| k == prop)
        .map(|(_, v)| v.to_text())
        .unwrap_or_default()
}

fn field_names(app: &App, ds: ComponentId) -> Vec<String> {
    items(app, ds, Kind::Fields)
        .iter()
        .map(|f| ftext(f, "FieldName"))
        .collect()
}

/// Every name of `root`'s components.
fn names(app: &App, root: ComponentId) -> Vec<String> {
    app.registry
        .owned_by(root)
        .iter()
        .filter_map(|id| app.get_dyn(*id).map(|c| c.name().to_string()))
        .collect()
}

/// What generation makes of the shop, whatever the database: checked
/// for SQLite and for the servers.
fn check_shop_module(app: &App, root: ComponentId, conn: &str) {
    for n in [
        "CategoriesTable",
        "CategoriesSource",
        "ProductsTable",
        "ProductsSource",
        "CustomersTable",
        "CustomersSource",
        "OrdersTable",
        "OrdersSource",
        "OrderItemsTable",
        "OrderItemsSource",
        "OrderTotalsView",
        "OrderTotalsSource",
    ] {
        assert!(
            app.find_component(root, n).is_some(),
            "no {n} in {:?}",
            names(app, root)
        );
    }
    let items_t = find(app, root, "OrderItemsTable");
    assert_eq!(reference(app, items_t, "Connection"), conn);
    assert_eq!(text(app, items_t, "TableName"), "order_items");
    assert_eq!(
        reference(app, find(app, root, "OrderItemsSource"), "DataSet"),
        "OrderItemsTable"
    );
    // Fields: labels, keys, required, formats.
    let oi = field(app, items_t, "order_id");
    assert_eq!(ftext(&oi, "DisplayLabel"), "Order ID");
    assert!(ftext(&oi, "ProviderFlags").contains("pfInKey"), "{oi:?}");
    assert!(
        ftext(&field(app, items_t, "line_no"), "ProviderFlags").contains("pfInKey"),
        "the composite key's second column"
    );
    assert!(!ftext(&field(app, items_t, "quantity"), "ProviderFlags").contains("pfInKey"));
    assert_eq!(
        ftext(&field(app, items_t, "unit_price"), "DisplayFormat"),
        "#,##0.00"
    );
    assert_eq!(
        ftext(&field(app, items_t, "unit_price"), "Alignment"),
        "taRightJustify"
    );
    let products = find(app, root, "ProductsTable");
    assert_eq!(
        ftext(&field(app, products, "name"), "Required"),
        "True",
        "NOT NULL without a default"
    );
    assert_ne!(
        ftext(&field(app, products, "price"), "Required"),
        "True",
        "the database fills in its default"
    );
    assert_eq!(ftext(&field(app, products, "sku"), "DisplayWidth"), "8");
    let customers = find(app, root, "CustomersTable");
    assert_ne!(
        ftext(&field(app, customers, "email"), "Required"),
        "True",
        "nullable"
    );
    assert_eq!(
        ftext(&field(app, customers, "id"), "ReadOnly"),
        "True",
        "auto-increment"
    );
    assert_ne!(ftext(&field(app, customers, "id"), "Required"), "True");
    // Lookups: a foreign key whose table has a name.
    let cat = field(app, products, "category_name");
    assert_eq!(
        (
            ftext(&cat, "FieldKind").as_str(),
            ftext(&cat, "LookupDataSet").as_str(),
            ftext(&cat, "KeyFields").as_str(),
            ftext(&cat, "LookupKeyFields").as_str(),
            ftext(&cat, "LookupResultField").as_str()
        ),
        ("fkLookup", "CategoriesTable", "category_id", "id", "name")
    );
    assert_eq!(ftext(&cat, "DisplayLabel"), "Category");
    let pn = field_names(app, products);
    assert_eq!(
        pn.iter().position(|n| n == "category_name"),
        pn.iter().position(|n| n == "category_id").map(|i| i + 1),
        "right after its key: {pn:?}"
    );
    assert!(field_names(app, items_t).contains(&"product_name".to_string()));
    assert!(
        field_names(app, find(app, root, "OrdersTable")).contains(&"customer_name".to_string())
    );
    assert!(
        !field_names(app, find(app, root, "CategoriesTable"))
            .iter()
            .any(|n| n == "parent_name"),
        "no lookup into itself"
    );
    // Master-detail: owned rows only.
    let orders = find(app, root, "OrdersTable");
    assert_eq!(
        (
            reference(app, orders, "MasterSource").as_str(),
            text(app, orders, "MasterFields").as_str()
        ),
        ("CustomersSource", "customer_id=id"),
        "ON DELETE CASCADE"
    );
    assert_eq!(
        (
            reference(app, items_t, "MasterSource").as_str(),
            text(app, items_t, "MasterFields").as_str(),
            text(app, items_t, "IndexFieldNames").as_str()
        ),
        ("OrdersSource", "order_id=id", "order_id;line_no"),
        "part of the key"
    );
    assert_eq!(
        reference(app, products, "MasterSource"),
        "",
        "a lookup table is not filtered"
    );
    assert_eq!(
        reference(app, find(app, root, "CategoriesTable"), "MasterSource"),
        ""
    );
    // A view is read-only.
    let v = find(app, root, "OrderTotalsView");
    assert_eq!(text(app, v, "ReadOnly"), "True");
}

#[test]
fn the_wizard_makes_a_data_module_from_a_sqlite_database() {
    final_forge::register_languages();
    let file = shop_db("gen");
    let mut app = App::headless();
    let (root, _s) = data_module(&mut app);
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    assert_eq!(schema.tables.len(), 6);
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    assert_eq!(app.get_dyn(conn).unwrap().name(), "ShopConnection");
    let rep = dm::generate(&mut app, root, conn, &schema, &GenOptions::all(&schema)).unwrap();
    assert_eq!(rep.added_data_sets.len(), 6, "{rep:?}");
    assert_eq!(
        rep.links,
        [
            ("OrdersTable".to_string(), "CustomersTable".to_string()),
            ("OrderItemsTable".to_string(), "OrdersTable".to_string())
        ]
    );
    assert_eq!(rep.lookups.len(), 3, "{rep:?}");
    check_shop_module(&app, root, "ShopConnection");
    // Components are where the designer can show them, the module big
    // enough for them.
    let w: i64 = text(&app, root, "Width").parse().unwrap();
    for id in app.registry.owned_by(root) {
        let p = app.get_dyn(id).unwrap().base().design_position();
        assert!(
            p.x > 0 && p.y > 0 && (p.x as i64) < w,
            "{} at {p:?}",
            app.get_dyn(id).unwrap().name()
        );
    }
    // The connection is found again, not made twice.
    assert_eq!(dm::ensure_connection(&mut app, root, &spec).unwrap(), conn);
}

#[test]
fn a_refresh_adds_new_tables_and_columns_and_keeps_user_edits() {
    final_forge::register_languages();
    let file = shop_db("refresh");
    let mut app = App::headless();
    let (root, _s) = data_module(&mut app);
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    let mut chosen = GenOptions::all(&schema);
    chosen.tables.retain(|t| t != "order_totals");
    dm::generate(&mut app, root, conn, &schema, &chosen).unwrap();
    let mut erd = ErdFile::new("ShopData");
    erd.schema = Some(dm::DbSnapshot::of(&schema));
    erd.excluded = vec!["order_totals".into()];
    let before = ccl::rfm::write(&app, root);
    // Nothing new: nothing changes (and the view left out stays out).
    let o = dm::refresh_options(&app, root, conn, &schema, Some(&erd));
    assert!(!o.tables.contains(&"order_totals".to_string()), "{o:?}");
    let rep = dm::generate(&mut app, root, conn, &schema, &o).unwrap();
    assert_eq!(rep.summary(), "Up to date with the database.");
    assert_eq!(
        ccl::rfm::write(&app, root),
        before,
        "a refresh with nothing new changes nothing"
    );
    // The user relabels a field and drops a lookup.
    let products = find(&app, root, "ProductsTable");
    let mut list = items(&app, products, Kind::Fields);
    for f in list.iter_mut() {
        if ftext(f, "FieldName") == "name" {
            f.retain(|(k, _)| k != "DisplayLabel");
            f.push(("DisplayLabel".into(), Value::Str("Product".into())));
        }
    }
    list.retain(|f| ftext(f, "FieldName") != "category_name");
    app.get_dyn_mut(products)
        .unwrap()
        .set_prop("Fields", Value::Items(list))
        .unwrap();
    // The database grows a table and a column, and loses one.
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    app[c].execute("ALTER TABLE customers ADD COLUMN phone varchar(20); CREATE TABLE suppliers (id integer PRIMARY KEY, name text NOT NULL); ALTER TABLE orders DROP COLUMN note;").unwrap();
    app.destroy(c);
    let schema2 = spec.schema(&mut app).unwrap();
    let o = dm::refresh_options(&app, root, conn, &schema2, Some(&erd));
    assert!(
        o.tables.contains(&"suppliers".to_string())
            && !o.tables.contains(&"order_totals".to_string()),
        "{o:?}"
    );
    let rep = dm::generate(&mut app, root, conn, &schema2, &o).unwrap();
    assert_eq!(rep.added_data_sets, ["SuppliersTable"]);
    assert_eq!(
        rep.added_fields,
        [("CustomersTable".to_string(), "phone".to_string())]
    );
    assert_eq!(
        rep.missing_fields,
        [("OrdersTable".to_string(), "note".to_string())],
        "flagged, not removed"
    );
    assert!(field_names(&app, find(&app, root, "OrdersTable")).contains(&"note".to_string()));
    assert_eq!(
        ftext(&field(&app, products, "name"), "DisplayLabel"),
        "Product",
        "the user's label stays"
    );
    assert!(
        field_names(&app, products).contains(&"category_name".to_string()),
        "a lookup comes back only as a missing one is added"
    );
    assert_eq!(
        ftext(
            &field(&app, find(&app, root, "CustomersTable"), "phone"),
            "DisplayWidth"
        ),
        "20"
    );
    assert!(
        rep.summary().contains("columns gone: OrdersTable.note"),
        "{}",
        rep.summary()
    );
}

#[test]
fn the_ide_makes_the_module_in_one_undo_step_and_remembers_the_database() {
    final_forge::register_languages();
    final_forge::designer::ide::features::set_extra_features(None);
    let file = shop_db("ide");
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.design_new_data_module(app, "ShopData"));
    let root = app[ide].design_root.unwrap();
    assert!(final_forge::designer::is_data_module(&app, root));
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    let r = WizardResult {
        spec,
        options: GenOptions::all(&schema),
        excluded: vec![],
        schema,
    };
    let rep = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.apply_wizard(app, &r))
        .unwrap()
        .unwrap();
    assert_eq!(rep.added_data_sets.len(), 6);
    let root = app[ide].design_root.unwrap();
    check_shop_module(&app, root, "ShopConnection");
    // The diagram file has the database (in memory: the module is new).
    let f = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.load_erd_file(app))
        .unwrap();
    assert_eq!(f.schema.as_ref().map(|s| s.tables.len()), Some(6));
    // One undo step takes it all away.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "undo"))
        .unwrap();
    let root = app[ide].design_root.unwrap();
    assert!(
        app.registry.owned_by(root).is_empty(),
        "{:?}",
        names(&app, root)
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "redo"))
        .unwrap();
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.registry.owned_by(root).len(), 13);
    // A query dropped on the module: on its connection, with a data source
    // and the SQL of the table picked last.
    let products = find(&app, root, "ProductsTable");
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, products));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh(app));
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_component(app, "SQLiteQuery", Point::new(500, 300))
    })
    .unwrap();
    app.process_messages();
    let root = app[ide].design_root.unwrap();
    let q = find(&app, root, "SQLiteQuery1");
    assert_eq!(reference(&app, q, "Connection"), "ShopConnection");
    assert!(
        text(&app, q, "SQL").contains("FROM products"),
        "{}",
        text(&app, q, "SQL")
    );
    assert_eq!(
        reference(&app, find(&app, root, "SQLiteQuery1Source"), "DataSet"),
        "SQLiteQuery1"
    );
}

#[test]
fn the_generated_module_streams_and_runs_master_detail_headless() {
    final_forge::register_languages();
    let file = shop_db("run");
    let mut app = App::headless();
    let (root, _s) = data_module(&mut app);
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    dm::generate(&mut app, root, conn, &schema, &GenOptions::all(&schema)).unwrap();
    let oi = find(&app, root, "OrderItemsTable");
    let (q, qs) =
        dm::query_from_relationship(&mut app, root, &schema, oi, &["product_id".to_string()])
            .unwrap();
    assert_eq!(app.get_dyn(q).unwrap().name(), "OrderItemsProductsQuery");
    assert_eq!(
        app.get_dyn(qs).unwrap().name(),
        "OrderItemsProductsQuerySource"
    );
    let rfm = ccl::rfm::write(&app, root);
    assert!(rfm.starts_with("object ShopData: DataModule"), "{rfm}");
    for want in [
        "object ShopConnection: SQLiteConnection",
        "object OrderItemsTable: SQLiteTable",
        "MasterFields = 'order_id=id'",
        "IndexFieldNames = 'order_id;line_no'",
        "ProviderFlags = [pfInUpdate, pfInWhere, pfInKey]",
        "LookupDataSet = 'CustomersTable'",
        "FieldKind = fkLookup",
    ] {
        assert!(rfm.contains(want), "no {want} in\n{rfm}");
    }
    // Loaded as a program loads it.
    let mut run = App::headless();
    let dmod = run.create::<ccl::forms::DataModule>(None);
    ccl::rfm::load_into(&mut run, dmod.id(), &rfm).unwrap();
    let r = dmod.id();
    assert_eq!(
        ccl::rfm::write(&run, r),
        rfm,
        "the module streams back as it was"
    );
    let [customers, orders, items_t, products, categories, q] = [
        "CustomersTable",
        "OrdersTable",
        "OrderItemsTable",
        "ProductsTable",
        "CategoriesTable",
        "OrderItemsProductsQuery",
    ]
    .map(|n| find(&run, r, n));
    for id in [categories, products, customers, orders, items_t] {
        run.open_data_set(id).unwrap();
    }
    run.idle();
    let count = |app: &App, id| db::data_set(app, id).unwrap().record_count();
    let get = |app: &App, id, f: &str| db::data_set(app, id).unwrap().get(f);
    assert_eq!(count(&run, customers), 3);
    db::apply(&mut run, customers, DataOp::First).unwrap();
    run.idle();
    assert_eq!(
        get(&run, customers, "name"),
        FieldValue::Text("Ada Lovelace".into())
    );
    assert_eq!(count(&run, orders), 2, "Ada's orders");
    assert_eq!(
        get(&run, orders, "customer_name").display(),
        "Ada Lovelace",
        "the lookup"
    );
    db::apply(&mut run, orders, DataOp::First).unwrap();
    run.idle();
    assert_eq!(count(&run, items_t), 2, "order 1's lines");
    assert_eq!(get(&run, items_t, "product_name").display(), "Claw hammer");
    db::apply(&mut run, customers, DataOp::Next).unwrap();
    run.idle();
    assert_eq!(count(&run, orders), 1, "Alan's order");
    run.idle();
    assert_eq!(count(&run, items_t), 1, "its one line");
    assert_eq!(get(&run, items_t, "product_name").display(), "Leaf rake");
    db::apply(&mut run, customers, DataOp::Last).unwrap();
    run.idle();
    assert_eq!(count(&run, orders), 0, "Grace has none");
    // The relationship query: its lines with the product's columns, for
    // the master's current order.
    db::apply(&mut run, customers, DataOp::First).unwrap();
    run.idle();
    run.open_data_set(q).unwrap();
    run.idle();
    let qc = db::data_set(&run, q).unwrap();
    assert!(
        qc.fields().iter().any(|f| f.name == "sku"),
        "{:?}",
        qc.fields().iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    assert!(
        qc.fields().iter().any(|f| f.name == "name"),
        "the product's name"
    );
    assert_eq!(qc.record_count(), 2, "order 1's lines");
}

#[test]
fn queries_from_a_table_and_a_relationship() {
    final_forge::register_languages();
    let file = shop_db("sql");
    let mut app = App::headless();
    let (root, _s) = data_module(&mut app);
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    dm::generate(&mut app, root, conn, &schema, &GenOptions::all(&schema)).unwrap();
    let oi = find(&app, root, "OrderItemsTable");
    let (q, src) = dm::query_from_table(&mut app, root, &schema, oi).unwrap();
    assert_eq!(app.get_dyn(q).unwrap().class_name(), "SQLiteQuery");
    assert_eq!(
        text(&app, q, "SQL"),
        "SELECT order_id, line_no, product_id, quantity, unit_price\nFROM order_items\nWHERE order_id = :id\nORDER BY order_id, line_no"
    );
    assert_eq!(
        reference(&app, q, "DataSource"),
        "OrdersSource",
        "the master link as a parameter"
    );
    assert_eq!(
        reference(&app, src, "DataSet"),
        app.get_dyn(q).unwrap().name()
    );
    let ot = find(&app, root, "OrdersTable");
    let (j, _) =
        dm::query_from_relationship(&mut app, root, &schema, ot, &["customer_id".to_string()])
            .unwrap();
    let sql = text(&app, j, "SQL");
    assert!(
        sql.contains("FROM orders o\nJOIN customers c ON c.id = o.customer_id"),
        "{sql}"
    );
    assert!(
        sql.contains("c.name AS customer_name") || sql.contains("c.name"),
        "{sql}"
    );
    assert!(sql.contains("WHERE o.customer_id = :id"), "{sql}");
    // The SQL editor's helpers.
    assert_eq!(
        dm::preview_sql(&["select * from t;".into()], 100),
        [
            "SELECT * FROM (",
            "  select * from t",
            ") preview LIMIT 100"
        ]
    );
    assert_eq!(
        dm::preview_sql(&["update t set a = 1".into()], 100),
        ["update t set a = 1"]
    );
    let sel = dm::select_of_data_set(&app, find(&app, root, "OrdersTable")).unwrap();
    assert_eq!(
        sel,
        [
            "SELECT id, customer_id, ordered_on, status, note",
            "FROM orders",
            "WHERE customer_id = :id"
        ]
    );
    let fields = dm::fields_for_result(
        &items(&app, find(&app, root, "OrdersTable"), Kind::Fields),
        &[
            db::Field::new("status", db::FieldKind::Text),
            db::Field::new("item_count", db::FieldKind::Integer),
        ],
    );
    let got: Vec<String> = fields.iter().map(|f| ftext(f, "FieldName")).collect();
    assert_eq!(
        got,
        ["status", "item_count", "customer_name"],
        "kept, new, and the lookup"
    );
}

#[test]
fn the_wizard_dialog_steps_through_database_connection_and_tables() {
    final_forge::register_languages();
    let file = shop_db("dialog");
    let mut app = App::headless();
    let d = WizardDialog::new(&mut app, None);
    assert_eq!(d.step(), 0);
    d.set_engine(&mut app, DbEngine::Sqlite);
    assert!(d.go_next(&mut app));
    assert_eq!(d.step(), 1);
    // Nothing entered: it stays and says why.
    assert!(!d.go_next(&mut app));
    assert!(
        app.get::<Label>(d.result)
            .unwrap()
            .caption()
            .contains("database file")
    );
    d.set_field(&mut app, "DatabaseName", &file.display().to_string());
    d.test_connection(&mut app);
    assert!(
        app.get::<Label>(d.result)
            .unwrap()
            .caption()
            .contains("Connected")
    );
    assert!(d.go_next(&mut app));
    assert_eq!(d.step(), 2);
    let all = d.tables();
    assert_eq!(all.len(), 6);
    assert!(all.iter().all(|t| t.1), "all ticked");
    assert_eq!(
        app.get::<ccl::checklst::CheckListBox>(d.list)
            .unwrap()
            .items()
            .len(),
        6
    );
    // The filter shows some; None unticks those shown only.
    app.get_mut::<ccl::searchbox::SearchBox>(d.filter)
        .unwrap()
        .set_text("order");
    d.fill_list(&mut app);
    assert_eq!(
        app.get::<ccl::checklst::CheckListBox>(d.list)
            .unwrap()
            .items()
            .len(),
        3,
        "orders, order_items, order_totals"
    );
    d.tick_shown(&mut app, Some(false));
    assert_eq!(d.tables().iter().filter(|t| t.1).count(), 3);
    // Select Related ticks what the ticked tables refer to and what refers
    // to them.
    d.tick_only(&mut app, &["order_items"]);
    d.select_related(&mut app);
    let ticked: Vec<String> = d
        .tables()
        .into_iter()
        .filter(|t| t.1)
        .map(|t| t.0)
        .collect();
    assert_eq!(
        ticked,
        [
            "categories",
            "customers",
            "order_items",
            "orders",
            "products"
        ],
        "the view has no keys"
    );
    let r = d.result(&app).unwrap();
    assert_eq!(r.options.tables.len(), 5);
    assert_eq!(r.excluded, ["order_totals"]);
    assert_eq!(r.spec.engine, DbEngine::Sqlite);
    assert!(r.options.lookups && r.options.master_detail && r.options.fields);
    d.go_back(&mut app);
    assert_eq!(d.step(), 1);
    app.destroy(d.form);
}

/// `key=value key=value` settings of `CCL_TEST_*`.
fn settings(text: &str) -> Vec<(String, String)> {
    text.split_whitespace()
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim_matches('\'').to_string()))
        .collect()
}

fn server_spec(engine: DbEngine, env: &str) -> ConnectionSpec {
    let s = settings(env);
    let get = |k: &[&str]| {
        s.iter()
            .find(|(n, _)| k.contains(&n.as_str()))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    ConnectionSpec {
        engine,
        host: get(&["host"]),
        port: get(&["port"]).parse().unwrap_or(0),
        database: get(&["dbname", "database"]),
        user: get(&["user"]),
        password: get(&["password"]),
        ssl_mode: "smDisable".into(),
        ..Default::default()
    }
}

/// The shop on a server: the same module as SQLite's (the server's
/// sample has a `type_samples` table too).
fn server_module(engine: DbEngine, var: &str) {
    let env = std::env::var(var).unwrap_or_else(|_| panic!("set {var}"));
    let mut app = App::headless();
    let (root, _s) = data_module(&mut app);
    let spec = server_spec(engine, &env);
    let schema = spec.schema(&mut app).unwrap();
    let mut o = GenOptions::all(&schema);
    o.tables.retain(|t| {
        [
            "categories",
            "products",
            "customers",
            "orders",
            "order_items",
            "order_totals",
        ]
        .iter()
        .any(|n| t.ends_with(n))
    });
    assert_eq!(
        o.tables.len(),
        6,
        "{:?}",
        schema
            .tables
            .iter()
            .map(|t| t.qualified_name())
            .collect::<Vec<_>>()
    );
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    assert_eq!(app.get_dyn(conn).unwrap().name(), "CclTestConnection");
    let rep = dm::generate(&mut app, root, conn, &schema, &o).unwrap();
    assert_eq!(rep.added_data_sets.len(), 6, "{rep:?}");
    check_shop_module(&app, root, "CclTestConnection");
    // A refresh adds nothing.
    let before = ccl::rfm::write(&app, root);
    let mut erd = ErdFile::new("ShopData");
    erd.schema = Some(dm::DbSnapshot::of(&schema));
    erd.excluded = vec![
        "type_samples".into(),
        "public.type_samples".into(),
        "ccl_test.type_samples".into(),
    ];
    let o2 = dm::refresh_options(&app, root, conn, &schema, Some(&erd));
    dm::generate(&mut app, root, conn, &schema, &o2).unwrap();
    assert_eq!(ccl::rfm::write(&app, root), before);
    // Run headless: Ada's orders.
    let rfm = before;
    let mut run = App::headless();
    let dmod = run.create::<ccl::forms::DataModule>(None);
    ccl::rfm::load_into(&mut run, dmod.id(), &rfm).unwrap();
    let r = dmod.id();
    let [customers, orders] = ["CustomersTable", "OrdersTable"].map(|n| find(&run, r, n));
    run.open_data_set(customers).unwrap();
    run.open_data_set(orders).unwrap();
    run.idle();
    assert!(db::locate(
        &mut run,
        customers,
        "name",
        &[FieldValue::Text("Ada Lovelace".into())],
        Default::default()
    ));
    run.idle();
    assert_eq!(
        db::data_set(&run, orders).unwrap().record_count(),
        2,
        "Ada's orders on {var}"
    );
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn the_wizard_makes_the_module_from_postgresql() {
    final_forge::register_languages();
    server_module(DbEngine::Postgres, "CCL_TEST_PG");
}

#[test]
#[ignore = "needs CCL_TEST_MYSQL"]
fn the_wizard_makes_the_module_from_mysql() {
    final_forge::register_languages();
    server_module(DbEngine::MySql, "CCL_TEST_MYSQL");
}

/// Paints control `id` and its children on `c` (`at`: where its parent's
/// client area starts), as a window would show them.
#[cfg(windows)]
fn paint_tree(
    app: &App,
    id: ComponentId,
    c: &mut dyn ccl::graphics::Canvas,
    at: Point,
    back: Color,
) {
    let Some(k) = app.control(id) else { return };
    let ctl = k.ctl();
    if !ctl.visible() {
        return;
    }
    let b = ctl.bounds();
    let o = Point::new(at.x + b.left, at.y + b.top);
    let color = if ctl.parent_color { back } else { ctl.color() };
    let old = c.set_origin(o);
    let clip = c.set_clip(Some(Rect::new(0, 0, b.width(), b.height())));
    k.paint_with_app(
        app,
        c,
        &ccl::controls::PaintInfo {
            color,
            font: ctl.font().clone(),
            enabled: ctl.enabled(),
            focused: false,
            client: Rect::new(0, 0, b.width(), b.height()),
        },
    );
    c.set_clip(clip);
    c.set_origin(old);
    let co = k.client_origin();
    for ch in ctl.children().to_vec() {
        paint_tree(app, ch, c, Point::new(o.x + co.x, o.y + co.y), color);
    }
}

/// Pictures of the wizard at 192 DPI (a 200 % screen), light and dark,
/// drawn by GDI into a bitmap: `DBMODULE_SHOTS=<folder> cargo test -p
/// final-forge --test suite db_module_pictures -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG pictures to DBMODULE_SHOTS"]
fn db_module_pictures() {
    final_forge::register_languages();
    let dir = std::env::var("DBMODULE_SHOTS").expect("set DBMODULE_SHOTS=<folder>");
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = shop_db("pictures");
    let mut app = App::headless();
    ccl::styles::bundled::register_all();
    for (theme, dark) in [("light", false), ("dark", true)] {
        if dark {
            let style = final_forge::designer::ide::features::theme::dark_style();
            assert!(ccl::styles::StyleManager::set_style(&mut app, style));
        }
        let d = WizardDialog::new(&mut app, None);
        let shoot = |app: &mut App, name: &str| {
            app.sync();
            let f = app.control(d.form).unwrap();
            let (w, h) = (f.client_width(), f.client_height());
            let png = final_forge::designer::uml::export::render_png(w, h, Some(192), |c| {
                let back = ccl::styles::adapt(Color::BTN_FACE);
                c.fill_rect(Rect::new(0, 0, w, h), back);
                for ch in app.control(d.form).unwrap().ctl().children().to_vec() {
                    paint_tree(app, ch, c, Point::new(0, 0), back);
                }
            })
            .unwrap();
            std::fs::write(dir.join(format!("{name}_{theme}_192.png")), png).unwrap();
        };
        shoot(&mut app, "wizard_database");
        d.go_next(&mut app);
        d.set_field(&mut app, "DatabaseName", &file.display().to_string());
        d.test_connection(&mut app);
        shoot(&mut app, "wizard_connection");
        d.go_next(&mut app);
        d.tick_only(
            &mut app,
            &[
                "categories",
                "customers",
                "order_items",
                "orders",
                "products",
            ],
        );
        shoot(&mut app, "wizard_tables");
        app.destroy(d.form);
    }
}

/// The client area of the top-level window titled `title`, as PNG bytes
/// (printed from another thread while this one answers its messages).
#[cfg(windows)]
fn capture_client(app: &mut App, title: &str) -> Vec<u8> {
    use ccl::widgetsets::win32::ffi::*;
    #[link(name = "user32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn PrintWindow(hwnd: HWND, hdc: HDC, flags: u32) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    }
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) } as usize;
    assert!(hwnd != 0, "no window {title}");
    let worker = std::thread::spawn(move || unsafe {
        let hwnd = hwnd as HWND;
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc);
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        let mut org = POINT { x: 0, y: 0 };
        ClientToScreen(hwnd, &mut org);
        let (ox, oy) = (org.x - wr.left, org.y - wr.top);
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(std::ptr::null_mut(), screen);
        let info = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let old = SelectObject(dc, bmp);
        PrintWindow(hwnd, dc, 2);
        GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
        for y in oy..oy + ch {
            for x in ox..ox + cw {
                let p = px[(y * w + x) as usize];
                rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
            }
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, cw as u32, ch as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        out
    });
    while !worker.is_finished() {
        app.process_messages();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    worker.join().unwrap()
}

/// The wizard in a real window off the screen (native controls, at the
/// screen's DPI), each step, light and dark: `DBMODULE_SHOTS=<folder>
/// cargo test -p final-forge --test suite db_module_window_pictures --
/// --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG pictures to DBMODULE_SHOTS"]
fn db_module_window_pictures() {
    final_forge::register_languages();
    let dir = std::env::var("DBMODULE_SHOTS").expect("set DBMODULE_SHOTS=<folder>");
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = shop_db("window");
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    ccl::styles::bundled::register_all();
    for (theme, dark) in [("light", false), ("dark", true)] {
        if dark {
            let style = final_forge::designer::ide::features::theme::dark_style();
            assert!(ccl::styles::StyleManager::set_style(&mut app, style));
        }
        let title = format!("Connect to Database picture {theme}");
        let d = WizardDialog::new(&mut app, None);
        app.get_mut::<Form>(d.form)
            .unwrap()
            .form
            .set_caption(title.clone());
        app.control_mut(d.form)
            .unwrap()
            .ctl_mut()
            .set_position(-30000, -30000);
        app.show_form(d.form);
        app.pump(3);
        let shoot = |app: &mut App, name: &str| {
            app.sync();
            app.pump(3);
            std::fs::write(
                dir.join(format!("window_{name}_{theme}.png")),
                capture_client(app, &title),
            )
            .unwrap();
        };
        shoot(&mut app, "wizard_database");
        d.go_next(&mut app);
        d.set_field(&mut app, "DatabaseName", &file.display().to_string());
        d.test_connection(&mut app);
        shoot(&mut app, "wizard_connection");
        d.go_next(&mut app);
        d.tick_only(
            &mut app,
            &[
                "categories",
                "customers",
                "order_items",
                "orders",
                "products",
            ],
        );
        shoot(&mut app, "wizard_tables");
        app.destroy(d.form);
        app.pump(1);
    }
}

#[test]
fn create_fields_from_a_query_makes_the_persistent_fields_of_its_columns() {
    final_forge::register_languages();
    use final_forge::designer::data_editors::{
        fields_from_query, request_sql_editor, sql_prop, take_script_request, take_visual_request,
    };
    let file = shop_db("fieldsq");
    let mut app = App::headless();
    let (root, surface) = data_module(&mut app);
    let spec = sqlite_spec(&file);
    let schema = spec.schema(&mut app).unwrap();
    let conn = dm::ensure_connection(&mut app, root, &spec).unwrap();
    dm::generate(&mut app, root, conn, &schema, &GenOptions::all(&schema)).unwrap();
    let oi = find(&app, root, "OrderItemsTable");
    let (q, _src) = dm::query_from_table(&mut app, root, &schema, oi).unwrap();
    // The SQL says which columns; the fields follow it (new ones with labels), one undo step.
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop(
            "SQL",
            Value::List(vec![
                "SELECT product_id AS item, quantity * unit_price AS amount FROM order_items"
                    .into(),
            ]),
        )
        .unwrap();
    let n = app
        .with_taken_as::<DesignSurface, _>(surface.id(), |app, s| fields_from_query(app, s, q))
        .unwrap()
        .unwrap();
    assert_eq!(n, 2);
    let names: Vec<String> = items(&app, q, Kind::Fields)
        .iter()
        .map(|f| ftext(f, "FieldName"))
        .collect();
    assert_eq!(names, ["item", "amount"]);
    // Again, with another column: the ones there stay, the one that is gone goes.
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop(
            "SQL",
            Value::List(vec![
                "SELECT quantity * unit_price AS amount, line_no FROM order_items".into(),
            ]),
        )
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface.id(), |app, s| fields_from_query(app, s, q))
        .unwrap()
        .unwrap();
    let names: Vec<String> = items(&app, q, Kind::Fields)
        .iter()
        .map(|f| ftext(f, "FieldName"))
        .collect();
    assert_eq!(names, ["amount", "line_no"]);
    // A query without SQL says so.
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop("SQL", Value::List(vec![]))
        .unwrap();
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface.id(), |app, s| fields_from_query(app, s, q))
            .unwrap()
            .is_err()
    );
    // There is no SQL dialog: the editors of a query and of a one-statement script ask for the Query
    // Editor tab; a script of several statements asks for the SQL script editor.
    assert_eq!(sql_prop(&app, q), "SQL");
    app.get_dyn_mut(q)
        .unwrap()
        .set_prop("SQL", Value::List(vec!["SELECT 1".into()]))
        .unwrap();
    request_sql_editor(&mut app, surface.id(), root, q, "SQL");
    assert!(take_visual_request().is_some() && take_script_request().is_none());
    let script = app.create::<db::SQLScript>(Some(root)).id();
    assert_eq!(sql_prop(&app, script), "Script");
    app.get_dyn_mut(script)
        .unwrap()
        .set_prop("Script", Value::List(vec!["SELECT 1".into()]))
        .unwrap();
    request_sql_editor(&mut app, surface.id(), root, script, "Script");
    assert!(
        take_visual_request().is_some(),
        "one statement: the Query Editor tab"
    );
    app.get_dyn_mut(script)
        .unwrap()
        .set_prop(
            "Script",
            Value::List(vec![
                "CREATE TABLE a (x integer);".into(),
                "INSERT INTO a VALUES (1);".into(),
            ]),
        )
        .unwrap();
    request_sql_editor(&mut app, surface.id(), root, script, "Script");
    assert!(
        take_script_request().is_some() && take_visual_request().is_none(),
        "several statements: the SQL script editor"
    );
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
