//! The Database Explorer: connection definitions listed with their
//! tables, columns (keys marked) and foreign keys, read from a real
//! SQLite database; Create Data Module; drags onto a data module (the
//! connection, a table) and onto a form (a table as a bound grid, columns
//! as bound controls), each one undo step; a form's reference to a data
//! module's component (`ShopData.CustomersSource`); no development path
//! in a module's `.rfm` when CCL keeps the connection by definition.

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::dbmodule as dm;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::dbexplorer::{DbExplorerFeature, DbItem};
use final_forge::designer::ide::features::{self, with_feature};

const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, email text);
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id) ON DELETE CASCADE, note text);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', NULL);
INSERT INTO orders (id, customer_id, note) VALUES (1, 1, 'first');
";

fn shop_db(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_dbexplorer_{}_{tag}", std::process::id()));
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

fn with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut DbExplorerFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<DbExplorerFeature, _>(app, ide.id(), f)
        .expect("the Database Explorer is installed")
}

fn add_shop(app: &mut App, ide: Handle<Ide>, file: &std::path::Path) {
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: file.display().to_string(),
        ..Default::default()
    };
    with(app, ide, |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
}

/// The IDE's client point of `p` on the designed root.
fn on_designer(app: &App, ide: Handle<Ide>, p: Point) -> Point {
    let root = app[ide].design_root.unwrap();
    let o = app.client_to_form(root, Point::new(0, 0));
    Point::new(o.x + p.x, o.y + p.y)
}

fn names(app: &App, root: ComponentId) -> Vec<String> {
    let mut v: Vec<String> = app
        .registry
        .owned_by(root)
        .iter()
        .filter_map(|id| app.get_dyn(*id).map(|c| c.name().to_string()))
        .collect();
    v.sort();
    v
}

fn reference(app: &App, id: ComponentId, prop: &str) -> String {
    let r = app
        .get_dyn(id)
        .unwrap()
        .get_prop(prop)
        .unwrap_or(Value::Nil)
        .as_ref()
        .flatten();
    r.map(|r| {
        final_forge::designer::inspector::ref_name(
            app,
            app.get_dyn(id).unwrap().base().owner().unwrap(),
            r,
        )
    })
    .unwrap_or_default()
}

#[test]
fn the_explorer_lists_the_database_and_creates_a_data_module() {
    final_forge::register_languages();
    let file = shop_db("list");
    let (mut app, ide) = ide();
    add_shop(&mut app, ide, &file);
    let rows = with(&mut app, ide, |f, _, app| f.tree_rows(app));
    assert_eq!(
        rows,
        ["Shop"],
        "the tables are read when the connection opens"
    );
    with(&mut app, ide, |f, ide, app| f.load_schema(ide, app, "Shop"));
    let rows = with(&mut app, ide, |f, _, app| f.tree_rows(app));
    assert!(rows.iter().any(|r| r == "    customers"), "{rows:?}");
    // The type is what the database reports (recent SQLite stores standard type names in upper case).
    let lower: Vec<String> = rows.iter().map(|r| r.to_lowercase()).collect();
    assert!(
        lower
            .iter()
            .any(|r| r.starts_with("      id : integer") && r.contains("[pk]")),
        "{rows:?}"
    );
    assert!(
        lower
            .iter()
            .any(|r| r.starts_with("      customer_id : integer not null")
                && r.contains("fk \u{2192} customers.id")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r == "      \u{2192} customers (customer_id \u{2192} id)"),
        "{rows:?}"
    );
    // The filter keeps the tables (or columns) that match.
    let filter = with(&mut app, ide, |f, _, _| f.filter_box()).unwrap();
    app[filter].set_text("email");
    with(&mut app, ide, |f, ide, app| f.refresh_tree(ide, app));
    let rows = with(&mut app, ide, |f, _, app| f.tree_rows(app));
    assert!(
        rows.iter().any(|r| r == "    customers") && !rows.iter().any(|r| r == "    orders"),
        "{rows:?}"
    );
    app[filter].set_text("");
    // Create Data Module: the module, its connection, every table.
    let rep = with(&mut app, ide, |f, ide, app| {
        f.create_data_module(ide, app, "Shop")
    })
    .unwrap();
    assert_eq!(rep.added_data_sets.len(), 2, "{rep:?}");
    let root = app[ide].design_root.unwrap();
    assert!(final_forge::designer::is_data_module(&app, root));
    let n = names(&app, root);
    assert!(
        n.contains(&"CustomersTable".to_string()) && n.contains(&"OrdersSource".to_string()),
        "{n:?}"
    );
    // The streamed module: by definition, without the development file,
    // once CCL has the definition properties.
    let surface = app[ide].surface.unwrap();
    let rfm = app[surface].snapshot(&app);
    let conn = dm::connections(&app, root)[0];
    if app.get_dyn(conn).unwrap().has_prop("ConnectionDefName") {
        assert!(rfm.contains("ConnectionDefName = 'Shop'"), "{rfm}");
        assert!(
            rfm.contains("DatabaseLocation = '$(AppData)/"),
            "forward slashes, valid on every platform: {rfm}"
        );
        assert!(!rfm.contains("$(AppData)\\"), "{rfm}");
        assert!(
            !rfm.contains(&file.display().to_string()),
            "no development path: {rfm}"
        );
    } else {
        eprintln!("CCL has no ConnectionDefName yet: the module keeps DatabaseName");
    }
    // The definitions survive a restart (kept beside the settings file
    // in the program; for the session here).
    assert_eq!(with(&mut app, ide, |f, _, _| f.definitions()).len(), 1);
    with(&mut app, ide, |f, ide, app| {
        f.remove_definition(ide, app, "Shop")
    });
    assert!(with(&mut app, ide, |f, _, app| f.tree_rows(app)).is_empty());
}

#[test]
fn drags_onto_a_data_module_and_a_form_are_one_undo_step_each() {
    final_forge::register_languages();
    let file = shop_db("drag");
    let (mut app, ide) = ide();
    add_shop(&mut app, ide, &file);
    // A form first: a table as a grid, then columns as bound controls.
    let form = app[ide].design_root.unwrap();
    assert!(
        !final_forge::designer::is_data_module(&app, form),
        "the IDE starts with a form"
    );
    let at = on_designer(&app, ide, Point::new(16, 16));
    let made = with(&mut app, ide, |f, ide, app| {
        f.drop_items(
            ide,
            app,
            &[DbItem::Table("Shop".into(), "customers".into())],
            at,
        )
    })
    .unwrap();
    let form = app[ide].design_root.unwrap();
    let grid = made[0];
    assert_eq!(app.get_dyn(grid).unwrap().class_name(), "DBGrid");
    assert_eq!(reference(&app, grid, "DataSource"), "CustomersSource");
    let n = names(&app, form);
    assert!(
        n.contains(&"CustomersTable".to_string()) && n.contains(&"ShopConnection".to_string()),
        "{n:?}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "undo"))
        .unwrap();
    let form = app[ide].design_root.unwrap();
    assert!(
        !names(&app, form)
            .iter()
            .any(|n| n == "CustomersTable" || n.starts_with("DBGrid")),
        "one undo step: {:?}",
        names(&app, form)
    );
    let at = on_designer(&app, ide, Point::new(16, 200));
    let cols = [
        DbItem::Column("Shop".into(), "customers".into(), "name".into()),
        DbItem::Column("Shop".into(), "customers".into(), "email".into()),
    ];
    let made = with(&mut app, ide, |f, ide, app| {
        f.drop_items(ide, app, &cols, at)
    })
    .unwrap();
    assert_eq!(made.len(), 2);
    let form = app[ide].design_root.unwrap();
    let n = names(&app, form);
    assert!(
        n.iter().filter(|x| x.starts_with("Bind")).count() == 2
            && n.contains(&"CustomersTable".to_string()),
        "{n:?}"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "undo"))
        .unwrap();
    let form = app[ide].design_root.unwrap();
    assert!(
        !names(&app, form)
            .iter()
            .any(|x| x.starts_with("Bind") || x == "CustomersTable"),
        "one undo step: {:?}",
        names(&app, form)
    );
    // Off the designer: nothing.
    assert!(
        with(&mut app, ide, |f, ide, app| f.drop_items(
            ide,
            app,
            &cols,
            Point::new(-500, -500)
        ))
        .is_err()
    );

    // A data module: the connection, then a table with its link.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.design_new_data_module(app, "ShopData"));
    let at = on_designer(&app, ide, Point::new(24, 24));
    with(&mut app, ide, |f, ide, app| {
        f.drop_items(ide, app, &[DbItem::Connection("Shop".into())], at)
    })
    .unwrap();
    let root = app[ide].design_root.unwrap();
    assert_eq!(names(&app, root), ["ShopConnection"]);
    let place = |app: &App, root: ComponentId, name: &str| {
        let id = app
            .registry
            .owned_by(root)
            .into_iter()
            .find(|id| app.get_dyn(*id).is_some_and(|c| c.name() == name))
            .unwrap();
        app.get_dyn(id).unwrap().base().design_position()
    };
    let connection_at = place(&app, root, "ShopConnection");
    assert_ne!(connection_at, Point::default(), "the connection is placed");
    with(&mut app, ide, |f, ide, app| {
        f.drop_items(
            ide,
            app,
            &[DbItem::Table("Shop".into(), "orders".into())],
            at,
        )
    })
    .unwrap();
    let root = app[ide].design_root.unwrap();
    assert!(
        names(&app, root).contains(&"OrdersTable".to_string()),
        "{:?}",
        names(&app, root)
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "undo"))
        .unwrap();
    let root = app[ide].design_root.unwrap();
    assert_eq!(names(&app, root), ["ShopConnection"], "one undo step");
    assert_eq!(
        place(&app, root, "ShopConnection"),
        connection_at,
        "undo puts the connection back where it was"
    );
    // Add All Tables (the module's context menu).
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            final_forge::designer::ide::IdeCommand::Ext(final_forge::designer::ide::ExtCommand(
                final_forge::designer::ide::features::dbexplorer::ADD_ALL_TABLES,
            )),
        )
    });
    let root = app[ide].design_root.unwrap();
    let n = names(&app, root);
    assert!(
        n.contains(&"OrdersTable".to_string()) && n.contains(&"CustomersTable".to_string()),
        "{n:?}"
    );
}

#[test]
fn a_form_refers_to_a_data_modules_components() {
    final_forge::register_languages();
    let file = shop_db("module");
    let mut app = App::headless();
    // A data module (loaded beside the designed form, as the designer does).
    let module = app.create::<ccl::forms::DataModule>(None);
    app.get_dyn_mut(module.id())
        .unwrap()
        .base_mut()
        .set_name("ShopData");
    let conn = app.create::<ccl::db::sqlite::SQLiteConnection>(Some(module.id()));
    app[conn].set_database_name(file.display().to_string());
    app.get_dyn_mut(conn.id())
        .unwrap()
        .base_mut()
        .set_name("ShopConnection");
    let table = app.classes.construct("SQLiteTable").unwrap();
    let table = app.insert_boxed(table, Some(module.id()));
    app.get_dyn_mut(table)
        .unwrap()
        .base_mut()
        .set_name("CustomersTable");
    let _ = app
        .get_dyn_mut(table)
        .unwrap()
        .set_prop("Connection", Value::Ref(Some(conn.id())));
    let _ = app
        .get_dyn_mut(table)
        .unwrap()
        .set_prop("TableName", Value::Str("customers".into()));
    let src = app.create::<ccl::db::DataSource>(Some(module.id()));
    app.get_dyn_mut(src.id())
        .unwrap()
        .base_mut()
        .set_name("CustomersSource");
    app[src].set_data_set(Some(table));
    // The form: a grid bound to the module's data source by name.
    let form = app.create_form::<Form>();
    app.get_dyn_mut(form.id())
        .unwrap()
        .base_mut()
        .set_name("Form1");
    let grid = app.create_control::<ccl::db::DBGrid>(Some(form.id()), form.id());
    final_forge::designer::inspector::apply(
        &mut app,
        form.id(),
        grid.id(),
        "DataSource",
        "ShopData.CustomersSource",
    )
    .unwrap();
    assert_eq!(
        app.get_dyn(grid.id())
            .unwrap()
            .get_prop("DataSource")
            .unwrap()
            .as_ref()
            .flatten(),
        Some(src.id())
    );
    assert_eq!(
        final_forge::designer::inspector::ref_name(&app, form.id(), src.id()),
        "ShopData.CustomersSource"
    );
    assert_eq!(
        final_forge::designer::inspector::ref_name(&app, form.id(), grid.id()),
        app.get_dyn(grid.id()).unwrap().name()
    );
    assert!(
        final_forge::designer::inspector::apply(
            &mut app,
            form.id(),
            grid.id(),
            "DataSource",
            "ShopData.Nothing"
        )
        .is_err()
    );
}

/// The IDE opens before the program attaches its settings file: the user's
/// definitions beside the file are read when it is attached, so a restart
/// lists what was saved.
#[test]
fn saved_connections_are_listed_again_after_a_restart() {
    final_forge::register_languages();
    let file = shop_db("restart");
    let dir = std::env::temp_dir().join(format!("rs_dbexplorer_settings_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.txt");
    let (mut app, first) = ide();
    app.with_taken_as::<Ide, _>(first, |app, i| i.use_settings_file(app, settings.clone()));
    add_shop(&mut app, first, &file);
    assert!(
        dir.join("connections.toml").is_file(),
        "saved beside the settings"
    );
    // A second IDE (a restart): empty until the settings file is attached, as in the program.
    let (mut app2, ide2) = ide();
    assert!(with(&mut app2, ide2, |f, _, _| f.definitions()).is_empty());
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, settings.clone()));
    let defs = with(&mut app2, ide2, |f, _, _| f.definitions());
    assert_eq!(
        defs.iter()
            .map(|(d, s)| (d.name.as_str(), *s))
            .collect::<Vec<_>>(),
        [("Shop", DefScope::User)]
    );
    assert_eq!(
        with(&mut app2, ide2, |f, _, app| f.tree_rows(app)),
        ["Shop"],
        "the tree shows it, no Refresh needed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Opens `conn`'s node as a click on its button does: the tree is busy while its `OnExpanding`
/// runs, so the explorer reads the database once the tree is back.
fn click_expand(app: &mut App, ide: Handle<Ide>, conn: &str, open: bool) {
    let (t, node) = with(app, ide, |f, _, _| {
        f.tree_node(&DbItem::Connection(conn.into()))
    })
    .expect("the connection's node");
    app.with_taken_as::<ccl::comctrls::TreeView, _>(t, |app, tv| tv.set_expanded(app, node, open));
}

/// The data package is not loaded (the owner's Windows IDE could not find it): opening a
/// connection shows why, under the connection, instead of a node that never opens; and once the
/// package is loaded the connection reads (the failure is not remembered).
#[test]
fn a_connection_without_its_engine_opens_to_say_why_and_how_to_fix_it() {
    final_forge::register_languages();
    if ccl::db::engine::available("odbc") {
        println!("this build has the ODBC engine: skipped");
        return;
    }
    let packages = final_forge::designer::packages::set_data_package_problem;
    let (mut app, ide) = ide();
    packages(Some(
        "ccl_data.dll could not be loaded: the specified module could not be found".into(),
    ));
    let def = ConnectionDef {
        name: "Warehouse".into(),
        engine: "odbc".into(),
        dsn: "Warehouse".into(),
        ..Default::default()
    };
    with(&mut app, ide, |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    click_expand(&mut app, ide, "Warehouse", true);
    let rows = with(&mut app, ide, |f, _, app| f.visible_tree_rows(app));
    let why = rows
        .iter()
        .find(|r| r.starts_with("  (could not be read"))
        .unwrap_or_else(|| panic!("the reason shows under the connection: {rows:?}"));
    assert!(why.contains("no odbc engine"), "{why}");
    assert!(
        why.contains("ccl_data.dll could not be loaded"),
        "the real load error: {why}"
    );
    assert!(why.contains("Component > "), "what to do: {why}");
    // The package's state changed: opening it again reads again (nothing stale is kept).
    packages(Some("the data package is uninstalled".into()));
    click_expand(&mut app, ide, "Warehouse", false);
    click_expand(&mut app, ide, "Warehouse", true);
    let rows = with(&mut app, ide, |f, _, app| f.visible_tree_rows(app));
    assert!(
        rows.iter()
            .any(|r| r.starts_with("  (could not be read") && r.contains("uninstalled")),
        "{rows:?}"
    );
    packages(None);
}

#[test]
fn connection_probe_allows_ui_work_and_retries_a_replaced_definition() {
    use final_forge::designer::ide::features::dbexplorer;
    use final_forge::designer::ide::{ExtCommand, IdeCommand};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let (mut app, ide) = ide();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (accepted, connected) = mpsc::channel();
    let (release, held) = mpsc::channel();
    std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        accepted.send(()).unwrap();
        // A synchronous connect on the UI thread cannot reach the release.
        held.recv_timeout(Duration::from_secs(10)).unwrap();
        drop(socket);
    });
    let name = "Probe fixture";
    let start = |app: &mut App| {
        with(app, ide, |f, _, app| {
            assert!(f.select_item(app, &DbItem::Connection(name.into())));
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(dbexplorer::TEST)));
        });
    };
    with(&mut app, ide, |f, i, app| {
        f.add_definition(
            i,
            app,
            ConnectionDef {
                name: name.into(),
                engine: "postgres".into(),
                host: "127.0.0.1".into(),
                port,
                database: "probe".into(),
                user: "probe".into(),
                ssl_mode: "smDisable".into(),
                ..Default::default()
            },
            DefScope::User,
        );
    });
    start(&mut app);
    connected
        .recv_timeout(Duration::from_secs(5))
        .expect("worker reached the server");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(dbexplorer::SHOW)));
    });
    with(&mut app, ide, |f, i, app| f.remove_definition(i, app, name));
    assert!(
        app[ide]
            .feature::<DbExplorerFeature>()
            .unwrap()
            .definition(name)
            .is_none()
    );
    release
        .send(())
        .expect("the probe was still waiting while the IDE processed the deletion");

    let db = shop_db("probe_retry");
    let missing = db.with_file_name("missing.db");
    let set_file = |app: &mut App, file: &std::path::Path| {
        with(app, ide, |f, i, app| {
            f.add_definition(
                i,
                app,
                ConnectionDef {
                    name: name.into(),
                    engine: "sqlite".into(),
                    database: file.display().to_string(),
                    ..Default::default()
                },
                DefScope::User,
            )
        });
    };
    let wait_message = |app: &mut App, text: &str| {
        let start = Instant::now();
        while !app[ide].notifications.iter().any(|n| n.text.contains(text)) {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{}",
                app[ide].last_message
            );
            app.pump(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    set_file(&mut app, &missing);
    start(&mut app);
    wait_message(&mut app, "does not exist");
    assert!(!missing.exists());
    set_file(&mut app, &db);
    start(&mut app);
    wait_message(&mut app, "Probe fixture: connected.");
    let _ = std::fs::remove_dir_all(db.parent().unwrap());
}
