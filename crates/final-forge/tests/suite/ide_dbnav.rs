//! The Database Explorer as a navigator (DBeaver's): folders of connections, connection types and
//! flags, groups of triggers and sequences, favorites, the wildcard filter, imports (DBeaver's
//! data-sources.json), the read-only and manual-commit flags honored by the SQL editor, the
//! catalog queries and the link with the SQL editor, headless against a real SQLite file.

use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{self, ConnectionDef, DefScope};
use final_forge::designer::ide::features::dbexplorer::icons::{Ic, Role};
use final_forge::designer::ide::features::dbexplorer::{
    DbExplorerFeature, DbItem, catalog, interchange,
};
use final_forge::designer::ide::features::sqleditor::SqlEditorFeature;
use final_forge::designer::ide::features::{self, ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};

const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, email text);
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id), note text);
CREATE INDEX idx_orders_note ON orders (note);
CREATE VIEW order_notes AS SELECT id, note FROM orders;
CREATE TRIGGER audit AFTER INSERT ON customers BEGIN SELECT 1; END;
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', NULL);
INSERT INTO orders (id, customer_id, note) VALUES (1, 1, 'first');
";

struct Env {
    app: App,
    ide: Handle<Ide>,
    db: PathBuf,
    dir: PathBuf,
}

fn env(tag: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("rs_dbnav_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("shop.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(db.display().to_string());
    app[c].execute(SHOP).unwrap();
    app.destroy(c);
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    Env { app, ide, db, dir }
}

impl Env {
    fn def(&self, name: &str) -> ConnectionDef {
        ConnectionDef {
            name: name.into(),
            engine: "sqlite".into(),
            database: self.db.display().to_string(),
            ..Default::default()
        }
    }

    fn add(&mut self, def: ConnectionDef) {
        with_feature::<DbExplorerFeature, _>(&mut self.app, self.ide.id(), |f, ide, app| {
            f.add_definition(ide, app, def, DefScope::User)
        });
        self.app.pump(2);
    }

    fn explorer<R>(
        &mut self,
        f: impl FnOnce(&mut DbExplorerFeature, &mut Ide, &mut App) -> R,
    ) -> R {
        with_feature::<DbExplorerFeature, _>(&mut self.app, self.ide.id(), f)
            .expect("the Database Explorer is installed")
    }

    fn rows(&mut self) -> Vec<String> {
        self.explorer(|f, _, app| f.tree_rows(app))
    }

    fn open(&mut self, name: &str) {
        let name = name.to_string();
        self.explorer(move |f, ide, app| f.load_schema(ide, app, &name));
    }

    fn command(&mut self, id: &'static str) {
        self.app.with_taken_as::<Ide, _>(self.ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(id)))
        });
        self.app.pump(3);
    }

    fn sql<R>(&mut self, f: impl FnOnce(&mut SqlEditorFeature, &mut Ide, &mut App) -> R) -> R {
        with_feature::<SqlEditorFeature, _>(&mut self.app, self.ide.id(), f)
            .expect("the SQL editor is installed")
    }

    fn script(&mut self, conn: &str, text: &str) {
        let conn = conn.to_string();
        self.sql(move |f, ide, app| f.new_script(ide, app, Some(&conn)))
            .expect("a script");
        self.app.pump(3);
        let editor = self.app[self.ide]
            .active_editor(&self.app)
            .expect("a script is in front");
        self.app[editor].set_text(text);
        self.app.pump(1);
    }

    fn run(&mut self) {
        self.command("SqlEditor.RunScript");
        for _ in 0..300 {
            if !self.sql(|f, _, _| f.running()) {
                return;
            }
            self.app.pump(1);
        }
        panic!("the script never finished");
    }

    fn customers(&self) -> usize {
        let mut app = App::headless();
        let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
        app[c].set_database_name(self.db.display().to_string());
        let q = app.create::<ccl::db::sqlite::SQLiteQuery>(None);
        {
            let q = app.get_dyn_mut(q.id()).unwrap();
            q.set_prop("Connection", ccl::reflect::Value::Ref(Some(c.id())))
                .unwrap();
            q.set_prop(
                "SQL",
                ccl::reflect::Value::List(vec!["SELECT COUNT(*) FROM customers".to_string()]),
            )
            .unwrap();
        }
        app.open_data_set(q.id()).unwrap();
        let ds = app.get_dyn(q.id()).and_then(|c| c.as_data_set()).unwrap();
        ds.core().rows()[0].values[0].display().parse().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn connections_sit_in_folders_wear_their_type_and_keep_their_flags() {
    final_forge::register_languages();
    let mut e = env("folders");
    let shop = ConnectionDef {
        folder: "Team/Shop".into(),
        kind: "Production".into(),
        color: "#112233".into(),
        read_only: true,
        init_sql: "PRAGMA foreign_keys = ON".into(),
        ssh_host: "bastion".into(),
        ssh_port: 2222,
        ..e.def("Live")
    };
    let scratch = ConnectionDef {
        folder: "Team".into(),
        ..e.def("Scratch")
    };
    e.add(shop.clone());
    e.add(scratch);
    e.add(e.def("Loose"));
    let rows = e.rows();
    assert_eq!(
        rows,
        [
            "Team",
            "  Shop",
            "    Live  [Production]",
            "  Scratch",
            "Loose"
        ],
        "folders come first and nest, the kind shows: {rows:?}"
    );
    // The flags are in the user's file, in CCL's format, and come back.
    let file = e.dir.join("connections.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    for key in [
        "IdeFolder = \"Team/Shop\"",
        "IdeKind = \"Production\"",
        "IdeColor = \"#112233\"",
        "IdeReadOnly = \"true\"",
        "SshHost = \"bastion\"",
        "SshPort = \"2222\"",
    ] {
        assert!(text.contains(key), "{key} in {text}");
    }
    let back = conndefs::read(&file)
        .into_iter()
        .find(|d| d.name == "Live")
        .unwrap();
    assert_eq!(back, shop);
    assert_eq!(
        back.color_rgb(),
        Some((0x11, 0x22, 0x33)),
        "its own color wins over the kind's"
    );
    let p = back.policy();
    assert!(
        p.read_only && p.confirm && p.manual_commit,
        "Production confirms and does not auto-commit: {p:?}"
    );
    assert_eq!(
        ConnectionDef {
            color: String::new(),
            ..back
        }
        .color_rgb(),
        Some((0xC6, 0x28, 0x28)),
        "the kind's color"
    );
    // The wizard edits only the engine's own parameters: the explorer's settings stay.
    let spec_def = ConnectionDef::of_spec("Live", &shop.spec().unwrap()).with_extras_of(&shop);
    assert_eq!(
        (
            spec_def.folder.as_str(),
            spec_def.kind.as_str(),
            spec_def.read_only
        ),
        ("Team/Shop", "Production", true)
    );
}

#[test]
fn triggers_indexes_and_the_catalog_show_in_the_tree() {
    final_forge::register_languages();
    let mut e = env("catalog");
    let d = e.def("Shop");
    e.add(d);
    e.open("Shop");
    let rows = e.rows();
    assert!(
        rows.iter().any(|r| r == "  Triggers (1)")
            && rows.iter().any(|r| r == "    audit  (on customers)"),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r == "      index idx_orders_note (note)"),
        "an index is a child of its table: {rows:?}"
    );
    // The catalog itself, as the queries read it.
    let def = e.def("Shop");
    let cat = e.explorer(|_, _, app| catalog::read(app, &def));
    assert_eq!(
        cat.triggers,
        [("audit".to_string(), "customers".to_string())]
    );
    assert!(
        cat.sequences.is_empty() && cat.routines.is_empty(),
        "SQLite has none: {cat:?}"
    );
    let view = e.explorer(|_, _, app| catalog::view_definition(app, &def, "order_notes"));
    assert!(
        view.to_uppercase().starts_with("CREATE VIEW ORDER_NOTES"),
        "{view}"
    );
    let (count, _) = e.explorer(|_, _, app| catalog::statistics(app, &def, "customers"));
    assert_eq!(count, Some(2));
    // A filter keeps the catalog entries that match, and the connection that holds them.
    let filter = e.explorer(|f, _, _| f.filter_box()).unwrap();
    e.app[filter].set_text("audit");
    e.explorer(|f, ide, app| f.refresh_tree(ide, app));
    let rows = e.rows();
    assert!(
        rows.iter().any(|r| r == "    audit  (on customers)")
            && !rows.iter().any(|r| r.contains("idx_orders_note")),
        "{rows:?}"
    );
}

#[test]
fn the_filter_takes_wildcards_and_plain_text() {
    final_forge::register_languages();
    let mut e = env("wild");
    let d = e.def("Shop");
    e.add(d);
    e.open("Shop");
    let filter = e.explorer(|f, _, _| f.filter_box()).unwrap();
    for (text, customers, orders) in [
        ("*omers", true, false),
        ("*ers", true, true),
        ("c?stomers", true, false),
        ("ord", false, true),
        ("zzz", false, false),
        ("", true, true),
    ] {
        e.app[filter].set_text(text);
        e.explorer(|f, ide, app| f.refresh_tree(ide, app));
        let rows = e.rows();
        assert_eq!(
            rows.iter().any(|r| r == "    customers"),
            customers,
            "{text}: {rows:?}"
        );
        assert_eq!(
            rows.iter().any(|r| r == "    orders"),
            orders,
            "{text}: {rows:?}"
        );
    }
}

#[test]
fn favourites_are_listed_first_and_toggled_off_again() {
    final_forge::register_languages();
    let mut e = env("fav");
    let d = e.def("Shop");
    e.add(d);
    e.open("Shop");
    assert!(e.explorer(|f, _, app| {
        f.select_item(app, &DbItem::Table("Shop".into(), "customers".into()))
    }));
    e.command("DbExplorer.ToggleFavorite");
    let rows = e.rows();
    assert_eq!(rows[0], "Favorites", "{rows:?}");
    assert_eq!(rows[1], "  customers  (Shop)", "{rows:?}");
    // It is kept with the settings.
    assert!(
        std::fs::read_to_string(e.dir.join("settings.txt"))
            .unwrap()
            .contains("dbexplorer.favorites")
    );
    assert!(e.explorer(|f, _, app| {
        f.select_item(app, &DbItem::Table("Shop".into(), "customers".into()))
    }));
    e.command("DbExplorer.ToggleFavorite");
    assert!(!e.rows().iter().any(|r| r == "Favorites"), "{:?}", e.rows());
}

#[test]
fn dbeavers_connections_are_imported_with_names_that_never_clash() {
    final_forge::register_languages();
    let mut e = env("import");
    e.add(e.def("Shop (prod)"));
    let json = r#"{"connections": {
        "a": {"provider": "postgresql", "driver": "postgres-jdbc", "name": "Shop (prod)", "folder": "Team", "configuration": {"host": "h", "port": "5432", "database": "shop", "type": "prod"}},
        "b": {"provider": "oracle", "name": "Legacy", "configuration": {}}}}"#;
    let imported = interchange::import_dbeaver(json).unwrap();
    assert_eq!((imported.defs.len(), imported.skipped.len()), (1, 1));
    e.explorer(|f, ide, app| {
        f.add_imported(ide, app, imported.defs.clone(), imported.skipped.clone())
    });
    let names: Vec<String> = e
        .explorer(|f, _, _| f.definitions())
        .into_iter()
        .map(|(d, _)| d.name)
        .collect();
    assert_eq!(
        names,
        ["Shop (prod)", "Shop (prod) 2"],
        "the existing one is not replaced"
    );
    let rows = e.rows();
    assert!(
        rows.iter().any(|r| r == "Team")
            && rows.iter().any(|r| r == "  Shop (prod) 2  [Production]"),
        "{rows:?}"
    );
}

#[test]
fn a_read_only_connection_refuses_writes() {
    final_forge::register_languages();
    let mut e = env("readonly");
    e.add(ConnectionDef {
        read_only: true,
        ..e.def("Ro")
    });
    e.script("Ro", "DELETE FROM customers;");
    e.run();
    assert_eq!(e.customers(), 2, "nothing was deleted");
    let log = e.sql(|f, _, _| f.message_log().join("\n"));
    assert!(log.contains("read-only"), "{log}");
    // Reading is fine on the same connection.
    e.script("Ro", "SELECT * FROM customers;");
    e.run();
    assert_eq!(e.sql(|f, _, _| f.current_results().len()), 1);
}

#[test]
fn a_manual_commit_connection_waits_for_commit_and_runs_its_init_sql() {
    final_forge::register_languages();
    let mut e = env("manual");
    e.add(ConnectionDef {
        manual_commit: true,
        init_sql: "PRAGMA foreign_keys = ON".into(),
        ..e.def("Manual")
    });
    e.script(
        "Manual",
        "INSERT INTO customers (id, name) VALUES (9, 'Zed');",
    );
    e.run();
    assert!(
        e.sql(|f, _, app| f.transaction_open(app)),
        "a connection that does not auto-commit keeps its transaction open"
    );
    assert_eq!(
        e.customers(),
        2,
        "not visible to another connection until Commit"
    );
    // The init statement ran on the session's own connection: foreign keys are on there.
    e.script("Manual", "PRAGMA foreign_keys;");
    e.run();
    let on = e.sql(|f, _, _| f.current_results()[0].rows[0][0].shown().to_string());
    assert_eq!(on, "1", "init SQL");
}

#[test]
fn the_script_in_front_selects_its_connection_in_the_tree() {
    final_forge::register_languages();
    let mut e = env("link");
    e.add(e.def("Alpha"));
    e.add(e.def("Beta"));
    e.open("Beta");
    e.explorer(|f, _, app| f.select_item(app, &DbItem::Connection("Alpha".into())));
    e.script("Beta", "SELECT 1;");
    e.app.pump(4);
    let selected = e.explorer(|f, _, app| f.selected_item(app));
    assert_eq!(
        selected,
        Some(DbItem::Connection("Beta".into())),
        "link with editor"
    );
}

#[test]
fn the_navigator_commands_are_registered() {
    final_forge::register_languages();
    let mut e = env("commands");
    let ids = e.explorer(|f, _, _| {
        final_forge::designer::ide::features::IdeFeature::commands(f)
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
    });
    for id in [
        "DbExplorer.Properties",
        "DbExplorer.Rename",
        "DbExplorer.DropObject",
        "DbExplorer.GenerateSql",
        "DbExplorer.FindInDatabase",
        "DbExplorer.SearchData",
        "DbExplorer.ServerInfo",
        "DbExplorer.ImportDBeaver",
        "DbExplorer.ExportConnections",
        "DbExplorer.ConnectionSettings",
    ] {
        assert!(ids.contains(&id), "{id}");
    }
}

#[test]
fn objects_sit_in_category_folders_with_counts_and_pictures() {
    final_forge::register_languages();
    let mut e = env("categories");
    let d = e.def("Shop");
    e.add(d);
    e.open("Shop");
    let rows = e.rows();
    let at = |name: &str| {
        rows.iter()
            .position(|r| r == name)
            .unwrap_or_else(|| panic!("{name} in {rows:?}"))
    };
    // Tables (2), then Views (1), Indexes (1), Triggers (1); no Sequences or Routines (SQLite has none: hidden).
    let order = [
        "  Tables (2)",
        "  Views (1)",
        "  Indexes (1)",
        "  Triggers (1)",
    ]
    .map(at);
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{rows:?}");
    assert!(
        !rows
            .iter()
            .any(|r| r.contains("Sequences") || r.contains("Routines")),
        "empty categories are hidden: {rows:?}"
    );
    assert!(
        rows[at("  Views (1)") + 1] == "    order_notes"
            && rows[at("  Tables (2)") + 1] == "    customers",
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.trim() == "order_notes  (view)"),
        "the folder says it, not a suffix"
    );
    // The pictures: engine, folders, table vs view, trigger, index.
    let imgs = e.explorer(|f, _, app| f.tree_images(app));
    let img = |text: &str| {
        imgs.iter()
            .find(|(t, _, _)| t.starts_with(text))
            .unwrap_or_else(|| panic!("{text} in {imgs:?}"))
            .clone()
    };
    assert_eq!(img("Shop").1, Ic::Sqlite.index());
    assert_eq!(img("Tables (2)").1, Ic::TablesFolder.index());
    assert_eq!(img("Views (1)").1, Ic::ViewsFolder.index());
    assert_eq!(img("customers").1, Ic::Table.index());
    assert_eq!(img("order_notes").1, Ic::View.index());
    assert_ne!(Ic::Table.index(), Ic::View.index());
    assert_eq!(img("audit").1, Ic::Trigger.index());
    assert_eq!(img("idx_orders_note").1, Ic::Index.index());
    // Columns: a data-type glyph and a role mark.
    assert_eq!(
        (img("id : ").1, img("id : ").2),
        (Ic::TInt.index(), Role::PrimaryKey.index()),
        "{imgs:?}"
    );
    assert_eq!(img("name : ").1, Ic::TText.index());
    assert_eq!(img("name : ").2, Role::NotNull.index());
    assert_eq!(img("email : ").2, Role::Nullable.index());
    assert_eq!(img("note : ").2, Role::Indexed.index());
    assert_eq!(img("customer_id : ").2, Role::ForeignKey.index());
}

#[test]
fn a_folders_open_state_is_remembered_over_a_refresh_and_the_tooltip_says_what_a_column_is() {
    final_forge::register_languages();
    let mut e = env("openstate");
    let d = e.def("Shop");
    e.add(d);
    e.open("Shop");
    assert!(
        e.explorer(|f, _, _| f.group_open("Shop", "Tables"))
            && !e.explorer(|f, _, _| f.group_open("Shop", "Trigger")),
        "Tables start open, the others closed"
    );
    let node = e.explorer(|f, _, app| f.group_node_of(app, "Trigger"));
    e.explorer(|f, _, _| f.group_toggled(node.unwrap(), true));
    let node = e
        .explorer(|f, _, app| f.group_node_of(app, "Tables"))
        .unwrap();
    e.explorer(|f, _, _| f.group_toggled(node, false));
    e.explorer(|f, ide, app| f.refresh_tree(ide, app));
    assert!(
        e.explorer(|f, _, _| f.group_open("Shop", "Trigger"))
            && !e.explorer(|f, _, _| f.group_open("Shop", "Tables"))
    );
    // Tooltips: type, nullability, role.
    let tip = e.explorer(|f, _, app| {
        f.tooltip_for(
            app,
            &DbItem::Column("Shop".into(), "customers".into(), "name".into()),
        )
    });
    assert!(
        tip.contains("Type: ") && tip.contains("Not null") && tip.contains("not null"),
        "{tip}"
    );
    let tip = e.explorer(|f, _, app| {
        f.tooltip_for(
            app,
            &DbItem::Column("Shop".into(), "customers".into(), "email".into()),
        )
    });
    assert!(tip.contains("Nullable"), "{tip}");
    let tip = e.explorer(|f, _, app| {
        f.tooltip_for(app, &DbItem::Table("Shop".into(), "order_notes".into()))
    });
    assert!(tip.starts_with("View order_notes"), "{tip}");
}
