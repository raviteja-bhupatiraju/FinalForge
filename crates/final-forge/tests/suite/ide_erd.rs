//! The Data Diagram: a data module's tables, views and queries as an
//! entity relationship diagram (columns with their keys and types, the
//! foreign keys from row to row with crow's feet, a query's lines to the
//! tables it reads), its layout kept in the module's diagram file, and its
//! place in the IDE (View > Data Diagram, queries made from a table or a
//! relationship).

use ccl::db::schema::{self, Schema};
use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::dbmodule::{
    self as dm, ConnectionSpec, DbEngine, DbSnapshot, ErdFile, GenOptions,
};
use final_forge::designer::erd;
use final_forge::designer::ide::{ErdAction, Ide, IdeCommand};
use final_forge::designer::uml::scene::{EdgeKind, NodeKind, Scene};
use final_forge::designer::uml::view::DiagramView;
use final_forge::designer::wizards::{self, Wizard};

const SHOP: &[&str] = &[
    "CREATE TABLE categories (id INTEGER PRIMARY KEY, name VARCHAR(60) NOT NULL, parent_id INTEGER REFERENCES categories(id))",
    "CREATE TABLE products (id INTEGER PRIMARY KEY, sku VARCHAR(20) NOT NULL, name VARCHAR(120) NOT NULL, category_id INTEGER REFERENCES categories(id), price NUMERIC(10,2) NOT NULL DEFAULT 0, in_stock BOOLEAN NOT NULL DEFAULT 1)",
    "CREATE TABLE customers (id INTEGER PRIMARY KEY, name VARCHAR(80) NOT NULL, email VARCHAR(120), created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP)",
    "CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL REFERENCES customers(id) ON DELETE CASCADE, ordered_on DATE NOT NULL, status VARCHAR(12) NOT NULL DEFAULT 'new', note TEXT)",
    "CREATE TABLE order_items (order_id INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE, line_no INTEGER NOT NULL, product_id INTEGER NOT NULL REFERENCES products(id), quantity INTEGER NOT NULL, unit_price NUMERIC(10,2) NOT NULL, PRIMARY KEY (order_id, line_no))",
    "CREATE VIEW order_totals AS SELECT o.id AS order_id, c.name AS customer, SUM(i.quantity * i.unit_price) AS total FROM orders o JOIN customers c ON c.id = o.customer_id JOIN order_items i ON i.order_id = o.id GROUP BY o.id, c.name",
];

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl-erd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A SQLite file with the shop's tables in `dir`.
fn shop_db(app: &mut App, dir: &std::path::Path) -> String {
    let path = dir.join("shop.db").display().to_string();
    let _ = std::fs::remove_file(&path);
    let conn = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app.get_dyn_mut(conn.id())
        .unwrap()
        .set_prop("DatabaseName", Value::Str(path.clone()))
        .unwrap();
    for sql in SHOP {
        ccl::db::transaction::exec_sql(app, conn.id(), sql).unwrap();
    }
    let _ = ccl::db::transaction::disconnect(app, conn.id());
    app.destroy(conn.id());
    path
}

/// The shop's datasets, fields, lookups and links generated on `root`;
/// the database as read.
fn generate(app: &mut App, root: ComponentId, db: &str) -> Schema {
    let conn = dm::ensure_connection(
        app,
        root,
        &ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: db.into(),
            ..Default::default()
        },
    )
    .unwrap();
    let s = schema::of_connection(app, conn).unwrap();
    let _ = ccl::db::transaction::disconnect(app, conn);
    dm::generate(app, root, conn, &s, &GenOptions::all(&s)).unwrap();
    s
}

/// A headless data module with the shop generated on it.
fn shop(tag: &str) -> (App, ComponentId, Schema, std::path::PathBuf) {
    let dir = temp_dir(tag);
    let mut app = App::headless();
    let root = ccl::rfm::load(&mut app, "object ShopData: DataModule\nend\n")
        .unwrap()
        .root
        .unwrap();
    let db = shop_db(&mut app, &dir);
    let s = generate(&mut app, root, &db);
    (app, root, s, dir)
}

fn file_of(s: &Schema) -> ErdFile {
    let mut f = ErdFile::new("ShopData");
    f.schema = Some(DbSnapshot::of(s));
    f
}

fn scene(app: &App, root: ComponentId, f: &ErdFile) -> Scene {
    erd::erd_scene(app, root, f, app.metrics())
}

fn rows(s: &Scene, key: &str) -> Vec<String> {
    let n = &s.nodes[s.index_of(key).unwrap_or_else(|| {
        panic!(
            "no box {key}: {:?}",
            s.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
        )
    })];
    n.compartments
        .iter()
        .flatten()
        .map(|r| r.text.clone())
        .collect()
}

fn row<'a>(s: &'a Scene, key: &str, port: &str) -> &'a final_forge::designer::uml::scene::Row {
    let n = &s.nodes[s.index_of(key).unwrap()];
    let (c, r) = n
        .port_row(port)
        .unwrap_or_else(|| panic!("no row {key}.{port}"));
    &n.compartments[c][r]
}

/// The rows (`Box.port`) an edge's ends are anchored at.
fn ends(s: &Scene, key: &str) -> (String, String) {
    let e = s
        .edges
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| {
            panic!(
                "no line {key}: {:?}",
                s.edges.iter().map(|e| &e.key).collect::<Vec<_>>()
            )
        });
    let at = |n: usize, r: Option<(usize, usize)>| {
        r.map(|(c, i)| {
            format!(
                "{}.{}",
                s.nodes[n].key,
                s.nodes[n].compartments[c][i]
                    .port
                    .clone()
                    .unwrap_or_default()
            )
        })
        .unwrap_or_else(|| format!("{}.<box>", s.nodes[n].key))
    };
    (at(e.from, e.from_row), at(e.to, e.to_row))
}

#[test]
fn tables_show_their_columns_keys_and_types() {
    final_forge::register_languages();
    let (app, root, s, dir) = shop("columns");
    let sc = scene(&app, root, &file_of(&s));
    let keys: Vec<&str> = sc.nodes.iter().map(|n| n.key.as_str()).collect();
    for k in [
        "CategoriesTable",
        "ProductsTable",
        "CustomersTable",
        "OrdersTable",
        "OrderItemsTable",
        "OrderTotalsView",
    ] {
        assert!(keys.contains(&k), "{keys:?}");
    }
    let p = &sc.nodes[sc.index_of("ProductsTable").unwrap()];
    assert_eq!(p.title, "products", "the table's name is the title");
    assert_eq!(
        p.tags.as_deref(),
        Some("ProductsTable"),
        "the dataset's name under it"
    );
    assert_eq!(
        p.stereotype.as_deref(),
        Some("SQLiteTable"),
        "its class gives the glyph"
    );
    assert_eq!(p.kind, NodeKind::Table);
    assert_eq!(
        &rows(&sc, "ProductsTable")[..6],
        ["id", "sku", "name", "category_id", "price", "in_stock"]
    );
    let id = row(&sc, "ProductsTable", "id").column.unwrap();
    assert!(id.pk && !id.fk && !id.nullable);
    let cat = row(&sc, "ProductsTable", "category_id");
    assert!(cat.column.unwrap().fk && cat.column.unwrap().nullable && !cat.column.unwrap().pk);
    assert_eq!(
        row(&sc, "ProductsTable", "price").detail.as_deref(),
        Some("numeric(10,2)")
    );
    assert_eq!(
        row(&sc, "ProductsTable", "sku").detail.as_deref(),
        Some("varchar(20)")
    );
    // The composite key: both columns.
    for c in ["order_id", "line_no"] {
        assert!(row(&sc, "OrderItemsTable", c).column.unwrap().pk, "{c}");
    }
    assert!(row(&sc, "OrderItemsTable", "order_id").column.unwrap().fk);
    // A view: its own kind (header color, badge).
    let v = &sc.nodes[sc.index_of("OrderTotalsView").unwrap()];
    assert_eq!(v.kind, NodeKind::View);
    assert_eq!(
        final_forge::designer::uml::erd_paint::badge(v),
        Some("VIEW")
    );
    assert_eq!(
        rows(&sc, "OrderTotalsView")[..3],
        ["order_id", "customer", "total"]
    );
    // Lookup fields: dimmed italics.
    let look = sc.nodes[sc.index_of("OrdersTable").unwrap()].compartments[0]
        .iter()
        .find(|r| r.text == "customer_name")
        .expect("the lookup field's row");
    assert!(look.italic && look.dim);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn foreign_keys_run_from_the_referencing_row_to_the_referenced_one() {
    final_forge::register_languages();
    let (app, root, s, dir) = shop("edges");
    let sc = scene(&app, root, &file_of(&s));
    assert_eq!(
        ends(&sc, "ProductsTable.category_id->CategoriesTable"),
        (
            "ProductsTable.category_id".into(),
            "CategoriesTable.id".into()
        )
    );
    assert_eq!(
        ends(&sc, "OrdersTable.customer_id->CustomersTable"),
        ("OrdersTable.customer_id".into(), "CustomersTable.id".into())
    );
    assert_eq!(
        ends(&sc, "OrderItemsTable.order_id->OrdersTable"),
        ("OrderItemsTable.order_id".into(), "OrdersTable.id".into())
    );
    assert_eq!(
        ends(&sc, "OrderItemsTable.product_id->ProductsTable"),
        (
            "OrderItemsTable.product_id".into(),
            "ProductsTable.id".into()
        )
    );
    let fk = |k: &str| {
        sc.edges
            .iter()
            .find(|e| e.key.as_deref() == Some(k))
            .unwrap()
    };
    assert!(
        sc.edges
            .iter()
            .filter(|e| e.kind == EdgeKind::ForeignKey)
            .count()
            >= 5
    );
    // A nullable foreign key: zero or one at the referenced side.
    assert_eq!(
        fk("ProductsTable.category_id->CategoriesTable")
            .multiplicity
            .as_deref(),
        Some("0..1")
    );
    assert_eq!(
        fk("OrdersTable.customer_id->CustomersTable")
            .multiplicity
            .as_deref(),
        Some("1")
    );
    // The self reference: a loop at the box's side, from row to row.
    let selfref = fk("CategoriesTable.parent_id->CategoriesTable");
    assert_eq!(selfref.from, selfref.to);
    assert_eq!(
        ends(&sc, "CategoriesTable.parent_id->CategoriesTable"),
        (
            "CategoriesTable.parent_id".into(),
            "CategoriesTable.id".into()
        )
    );
    let ((x0, _, r0), (x1, _, r1)) = sc.link_ends(selfref).unwrap();
    assert!(!r0 && !r1 && x0 == x1, "both ends at the left side");
    let c = sc.link_curve(selfref).unwrap();
    assert!(c[1].0 < x0 - 30.0, "it loops out: {c:?}");
    // Masters left of their details.
    let x = |k: &str| sc.nodes[sc.index_of(k).unwrap()].pos.x;
    assert!(x("CategoriesTable") < x("ProductsTable") && x("ProductsTable") < x("OrderItemsTable"));
    assert!(x("CustomersTable") < x("OrdersTable") && x("OrdersTable") < x("OrderItemsTable"));
    // Nothing overlaps.
    for (i, a) in sc.nodes.iter().enumerate() {
        for b in &sc.nodes[i + 1..] {
            assert!(
                a.rect().intersect(&b.rect()).is_empty(),
                "{} overlaps {}",
                a.key,
                b.key
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_composite_key_lights_all_its_columns() {
    final_forge::register_languages();
    // order_lines refers to order_items by both key columns.
    let (mut app, root, _, dir) = shop("composite");
    let db = dir.join("shop.db").display().to_string();
    let conn = dm::connections(&app, root)[0];
    ccl::db::transaction::exec_sql(&mut app, conn, "CREATE TABLE shipments (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, line_no INTEGER NOT NULL, shipped_on DATE, FOREIGN KEY (order_id, line_no) REFERENCES order_items(order_id, line_no))").unwrap();
    let _ = ccl::db::transaction::disconnect(&mut app, conn);
    let s = generate(&mut app, root, &db);
    let sc = scene(&app, root, &file_of(&s));
    let key = "ShipmentsTable.order_id,line_no->OrderItemsTable";
    assert_eq!(
        ends(&sc, key),
        (
            "ShipmentsTable.order_id".into(),
            "OrderItemsTable.order_id".into()
        ),
        "anchored at the first column"
    );
    let e = sc
        .edges
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap();
    let n = &sc.nodes[e.from];
    assert_eq!(
        e.from_rows
            .iter()
            .map(|&(c, r)| n.compartments[c][r].text.as_str())
            .collect::<Vec<_>>(),
        ["order_id", "line_no"]
    );
    assert_eq!(e.to_rows.len(), 2);
    assert_eq!(
        erd::parse_relationship_key(key).unwrap().1,
        ["order_id", "line_no"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_database_no_longer_has_is_drawn_in_red() {
    final_forge::register_languages();
    let (app, root, s, dir) = shop("missing");
    let mut f = file_of(&s);
    let snap = f.schema.as_mut().unwrap();
    snap.tables
        .iter_mut()
        .find(|t| t.name == "orders")
        .unwrap()
        .columns
        .retain(|c| c.name != "note");
    snap.tables.retain(|t| t.name != "customers");
    let sc = scene(&app, root, &f);
    let note = row(&sc, "OrdersTable", "note");
    assert!(note.column.unwrap().missing, "a field whose column is gone");
    assert_eq!(note.detail.as_deref(), Some("not in database"));
    let c = &sc.nodes[sc.index_of("CustomersTable").unwrap()];
    assert!(c.alert, "a table gone from the database");
    assert_eq!(
        final_forge::designer::uml::erd_paint::badge(c),
        Some("MISSING")
    );
    assert!(!sc.nodes[sc.index_of("ProductsTable").unwrap()].alert);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_snapshot_links_and_lookups_stand_in() {
    final_forge::register_languages();
    let (app, root, _s, dir) = shop("nosnap");
    let sc = scene(&app, root, &ErdFile::new("ShopData"));
    // Primary keys from pfInKey.
    assert!(row(&sc, "OrderItemsTable", "line_no").column.unwrap().pk);
    // The master-detail link and the lookup field.
    assert_eq!(
        ends(&sc, "OrderItemsTable.order_id->OrdersTable"),
        ("OrderItemsTable.order_id".into(), "OrdersTable.id".into())
    );
    assert_eq!(
        ends(&sc, "OrdersTable.customer_id->CustomersTable"),
        ("OrdersTable.customer_id".into(), "CustomersTable.id".into())
    );
    assert!(row(&sc, "OrdersTable", "customer_id").column.unwrap().fk);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_query_box_shows_its_fields_and_the_tables_it_reads() {
    final_forge::register_languages();
    let (mut app, root, s, dir) = shop("query");
    let items = app.find_component(root, "OrderItemsTable").unwrap();
    let (q, _) =
        dm::query_from_relationship(&mut app, root, &s, items, &["product_id".to_string()])
            .unwrap();
    let qname = app.get_dyn(q).unwrap().name().to_string();
    let sc = scene(&app, root, &file_of(&s));
    let n = &sc.nodes[sc.index_of(&qname).unwrap()];
    assert_eq!(n.kind, NodeKind::Query);
    assert_eq!(
        final_forge::designer::uml::erd_paint::badge(n),
        Some("QUERY")
    );
    let reads: Vec<String> = sc
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Reads && e.from == sc.index_of(&qname).unwrap())
        .map(|e| sc.nodes[e.to].key.clone())
        .collect();
    assert_eq!(reads, ["OrderItemsTable", "ProductsTable"]);
    // Lines from box to box curve too (hit testing finds them).
    let e = sc.edges.iter().find(|e| e.kind == EdgeKind::Reads).unwrap();
    assert!(sc.link_curve(e).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn moved_boxes_stay_where_they_were_put() {
    final_forge::register_languages();
    let (app, root, s, dir) = shop("layout");
    let module = dir.join("src").join("shop_data.rfm");
    let path = dm::erd_path(Some(&dir), Some(&module)).unwrap();
    let mut f = file_of(&s);
    f.positions.insert("OrdersTable".into(), (900, 640));
    f.zoom = 1.25;
    f.save(&path).unwrap();
    let back = ErdFile::load(&path).unwrap();
    assert_eq!(back, f, "positions, zoom and the snapshot round-trip");
    let sc = scene(&app, root, &back);
    let o = &sc.nodes[sc.index_of("OrdersTable").unwrap()];
    assert_eq!(o.pos, Point::new(900, 640));
    assert!(
        sc.nodes
            .iter()
            .filter(|n| n.key != "OrdersTable")
            .all(|n| n.pos.y > 640 + o.size.cy),
        "new boxes go below the placed ones"
    );
    // Same input, same drawing.
    assert_eq!(scene(&app, root, &back), sc);
    let _ = std::fs::remove_dir_all(&dir);
}

fn ide_with_shop(tag: &str) -> (App, Handle<Ide>, std::path::PathBuf) {
    let dir = temp_dir(tag);
    wizards::mdi_application(&dir).unwrap();
    let module = wizards::add_unit_to_project(&dir, Wizard::DataModule).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.command(app, &format!("open {}", module.display()))
    });
    let root = app[ide].design_root.unwrap();
    let db = shop_db(&mut app, &dir);
    let s = generate(&mut app, root, &db);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let mut f = i.load_erd_file(app);
        f.schema = Some(DbSnapshot::of(&s));
        i.save_erd_file(app, &f);
        i.refresh(app);
    });
    (app, ide, dir)
}

#[test]
fn the_ide_opens_the_diagram_and_makes_queries_from_it() {
    final_forge::register_languages();
    final_forge::designer::ide::features::set_extra_features(None);
    let (mut app, ide, dir) = ide_with_shop("ide");
    let root = app[ide].design_root.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ViewDataDiagram));
    let view = app[ide]
        .data_diagram_tab()
        .map(|t| t.view)
        .expect("the Data Diagram tab");
    let s = app[view].scene().clone();
    assert!(s.index_of("OrderItemsTable").is_some());
    assert_eq!(
        ends(&s, "OrderItemsTable.product_id->ProductsTable").1,
        "ProductsTable.id"
    );
    // A click on a box selects its dataset in the Object Inspector (rows do
    // not start lines).
    let p = app[view].row_point("ProductsTable", "name", 40).unwrap();
    app.with_taken_as::<DiagramView, _>(view, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x,
                y: p.y,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x,
                y: p.y,
            },
        );
    });
    app.process_messages();
    let products = app.find_component(root, "ProductsTable").unwrap();
    assert_eq!(app[app[ide].inspector.unwrap()].targets(), [products]);
    // A box dragged by a row moves, and stays across refreshes.
    let before = app[view].scene().nodes[app[view].scene().index_of("ProductsTable").unwrap()].pos;
    app.with_taken_as::<DiagramView, _>(view, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x,
                y: p.y,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: p.x + 40,
                y: p.y + 60,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: p.x + 80,
                y: p.y + 120,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x + 80,
                y: p.y + 120,
            },
        );
    });
    app.process_messages();
    let f = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.load_erd_file(app))
        .unwrap();
    let moved = f
        .positions
        .get("ProductsTable")
        .copied()
        .expect("remembered");
    assert_ne!(Point::new(moved.0, moved.1), before);
    assert!(f.schema.is_some(), "the rest of the file is kept");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh(app));
    let s = app[view].scene().clone();
    assert_eq!(
        s.nodes[s.index_of("ProductsTable").unwrap()].pos,
        Point::new(moved.0, moved.1)
    );
    // New Query from Relationship: the JOIN, one undo step, drawn at once.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.data_diagram_action(
            app,
            ErdAction::QueryFromRelationship("OrderItemsTable.product_id->ProductsTable".into()),
        )
    });
    let query = dm::query_data_sets(&app, root)
        .into_iter()
        .next()
        .expect("a query");
    let sql = app
        .get_dyn(query)
        .unwrap()
        .get_prop("SQL")
        .map(|v| match v {
            Value::List(l) => l.join("\n"),
            v => v.to_text(),
        })
        .unwrap();
    assert!(
        sql.contains("JOIN products") && sql.contains("FROM order_items"),
        "{sql}"
    );
    let qname = app.get_dyn(query).unwrap().name().to_string();
    let s = app[view].scene().clone();
    assert_eq!(
        s.nodes[s.index_of(&qname).expect("the query's box")].kind,
        NodeKind::Query
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "undo"));
    let root = app[ide].design_root.unwrap();
    assert!(
        dm::query_data_sets(&app, root).is_empty(),
        "undone in one step"
    );
    assert!(app[view].scene().index_of(&qname).is_none());
    // New Query from Table.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.data_diagram_action(app, ErdAction::QueryFromTable("CustomersTable".into()))
    });
    let query = dm::query_data_sets(&app, root)
        .into_iter()
        .next()
        .expect("a query of the table");
    assert!(
        app.get_dyn(query)
            .unwrap()
            .get_prop("SQL")
            .unwrap()
            .to_text()
            .contains("customers")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The press that selects a table makes the page refresh the scene (it
/// selects the dataset in the inspector): that must not cancel the drag.
#[test]
fn a_table_drags_on_the_first_press_and_a_tiny_move_is_a_click() {
    final_forge::register_languages();
    final_forge::designer::ide::features::set_extra_features(None);
    let (mut app, ide, dir) = ide_with_shop("erddrag");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ViewDataDiagram));
    let view = app[ide]
        .data_diagram_tab()
        .map(|t| t.view)
        .expect("the Data Diagram tab");
    let pos = |app: &App, k: &str| {
        let s = app[view].scene();
        s.nodes[s.index_of(k).unwrap()].pos
    };
    let title = |app: &App, k: &str| {
        let v = &app[view];
        let n = &v.scene().nodes[v.scene().index_of(k).unwrap()];
        v.to_client(Point::new(n.pos.x + 20, n.pos.y + 6))
    };
    let ev = |app: &mut App, f: &dyn Fn(&mut DiagramView, &mut App)| {
        app.with_taken_as::<DiagramView, _>(view, |app, v| f(v, app))
    };
    let down = |app: &mut App, p: Point, shift: ShiftState| {
        ev(app, &|v, app| {
            v.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift,
                    x: p.x,
                    y: p.y,
                },
            )
        })
    };
    let mv = |app: &mut App, p: Point| {
        ev(app, &|v, app| {
            v.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: p.x,
                    y: p.y,
                },
            )
        })
    };
    let up = |app: &mut App, p: Point| {
        ev(app, &|v, app| {
            v.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: p.x,
                    y: p.y,
                },
            )
        })
    };
    let zoom = app[view].zoom();
    // Press on an unselected table, let the page react, then drag.
    let before = pos(&app, "CustomersTable");
    let p = title(&app, "CustomersTable");
    assert!(app[view].selected_keys().is_empty());
    down(&mut app, p, ShiftState::default());
    app.process_messages();
    for k in 1..=4 {
        mv(&mut app, Point::new(p.x + 24 * k, p.y + 16 * k));
        app.process_messages();
    }
    up(&mut app, Point::new(p.x + 96, p.y + 64));
    app.process_messages();
    let after = pos(&app, "CustomersTable");
    let (dx, dy) = (after.x - before.x, after.y - before.y);
    assert!(
        (dx as f64 - 96.0 / zoom).abs() <= 8.0 && (dy as f64 - 64.0 / zoom).abs() <= 8.0,
        "{before:?} -> {after:?} at {zoom}"
    );
    assert_eq!(app[view].selected_keys(), ["CustomersTable"]);
    // A tiny move is a click: the table stays, and is selected.
    let p = title(&app, "ProductsTable");
    let before = pos(&app, "ProductsTable");
    down(&mut app, p, ShiftState::default());
    app.process_messages();
    mv(&mut app, Point::new(p.x + 2, p.y + 1));
    up(&mut app, Point::new(p.x + 2, p.y + 1));
    app.process_messages();
    assert_eq!(pos(&app, "ProductsTable"), before);
    assert_eq!(app[view].selected_keys(), ["ProductsTable"]);
    // Shift+click extends; dragging a selected table moves the selection.
    let shift = ShiftState::of(&[ShiftKey::Shift]);
    let q = title(&app, "CustomersTable");
    down(&mut app, q, shift);
    up(&mut app, q);
    app.process_messages();
    assert_eq!(app[view].selected_keys().len(), 2);
    let (c0, p0) = (pos(&app, "CustomersTable"), pos(&app, "ProductsTable"));
    down(&mut app, q, ShiftState::default());
    app.process_messages();
    mv(&mut app, Point::new(q.x + 40, q.y + 40));
    app.process_messages();
    mv(&mut app, Point::new(q.x + 80, q.y + 80));
    up(&mut app, Point::new(q.x + 80, q.y + 80));
    app.process_messages();
    let (c1, p1) = (pos(&app, "CustomersTable"), pos(&app, "ProductsTable"));
    assert!(
        ((c1.x - c0.x) - (p1.x - p0.x)).abs() <= 8 && ((c1.y - c0.y) - (p1.y - p0.y)).abs() <= 8,
        "the selection moves together (grid snapped): {c0:?}->{c1:?} {p0:?}->{p1:?}"
    );
    assert_ne!(c1, c0);
    // Empty space pans.
    let s0 = app[view].scroll_point();
    let e = Point::new(2, 2);
    down(&mut app, e, ShiftState::default());
    app.process_messages();
    mv(&mut app, Point::new(40, 30));
    up(&mut app, Point::new(40, 30));
    assert_ne!(app[view].scroll_point(), s0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures of the diagram at 192 DPI (a 200 % screen), light and dark,
/// drawn by GDI into a bitmap as a window would show them:
/// `ERD_SHOTS=<folder> cargo test -p final-forge --test suite erd_pictures
/// -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes ERD pictures into $ERD_SHOTS"]
fn erd_pictures() {
    final_forge::register_languages();
    use final_forge::designer::uml::links::LinkPaint;
    use final_forge::designer::uml::view::{colors, paint_scene_ex};
    let Ok(dir) = std::env::var("ERD_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, root, s, tmp) = shop("pictures");
    let items = app.find_component(root, "OrderItemsTable").unwrap();
    dm::query_from_relationship(&mut app, root, &s, items, &["product_id".to_string()]).unwrap();
    let mut f = file_of(&s);
    // A field the database no longer has.
    f.schema
        .as_mut()
        .unwrap()
        .tables
        .iter_mut()
        .find(|t| t.name == "orders")
        .unwrap()
        .columns
        .retain(|c| c.name != "note");
    let sc = scene(&app, root, &f);
    let b = sc.bounds();
    let (w, h) = (b.width() + 64, b.height() + 64);
    let hov = sc
        .edges
        .iter()
        .position(|e| e.key.as_deref() == Some("OrderItemsTable.order_id->OrdersTable"));
    let products = sc.index_of("ProductsTable").unwrap();
    let shoot = |app: &mut App,
                 name: &str,
                 extra: LinkPaint,
                 hover: Option<(usize, Option<(usize, usize)>)>,
                 sel: &[usize]| {
        let _ = app;
        let png = final_forge::designer::uml::export::render_png(w, h, Some(192), |c| {
            c.fill_rect(Rect::new(0, 0, w, h), ccl::styles::adapt(colors::BACK));
            paint_scene_ex(
                c,
                &sc,
                1.0,
                Point::new(b.left - 32, b.top - 32),
                sel,
                hover,
                Rect::new(0, 0, w, h),
                &extra,
            );
        })
        .unwrap();
        std::fs::write(dir.join(name), png).unwrap();
    };
    shoot(
        &mut app,
        "erd_light_192.png",
        LinkPaint::default(),
        None,
        &[],
    );
    shoot(
        &mut app,
        "erd_hover_192.png",
        LinkPaint {
            hover_edge: hov,
            ..Default::default()
        },
        Some((products, None)),
        &[],
    );
    ccl::styles::bundled::register_all();
    let dark = final_forge::designer::ide::features::theme::dark_style();
    assert!(
        ccl::styles::StyleManager::set_style(&mut app, dark),
        "{dark}"
    );
    shoot(
        &mut app,
        "erd_dark_192.png",
        LinkPaint::default(),
        None,
        &[],
    );
    shoot(
        &mut app,
        "erd_dark_hover_192.png",
        LinkPaint {
            hover_edge: hov,
            ..Default::default()
        },
        Some((products, None)),
        &[products],
    );
    ccl::styles::StyleManager::set_style(&mut app, "Native");
    let _ = std::fs::remove_dir_all(&tmp);
}
