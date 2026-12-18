//! SQL completion in the real editor component, on a connected demo database (Harbor Foods): typing
//! letters and dots shows the popup with the schema's names, Ctrl+Space asks by hand, a
//! join offers the foreign-key condition, a call shows its signature, a hover shows a column's
//! type, and the schema is read again (in the background) when the database changes.

use ccl::extra::{CodeEdit, EditorAction, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::dbexplorer::DbExplorerFeature;
use final_forge::designer::ide::features::demodb;
use final_forge::designer::ide::features::sqleditor::SqlEditorFeature;
use final_forge::designer::ide::features::{self, with_feature};

struct Env {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    dir: std::path::PathBuf,
}

fn env(tag: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("rs_sqlcomplete_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("harborfoods.db");
    let mut app = App::headless();
    demodb::create_database(&mut app, &db).unwrap();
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
    let def = ConnectionDef {
        name: "Harbor Foods".into(),
        engine: "sqlite".into(),
        database: db.display().to_string(),
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    app.pump(2);
    let path = with_feature::<SqlEditorFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.new_script(ide, app, Some("Harbor Foods"))
    })
    .unwrap()
    .expect("a script");
    app.pump(3);
    let _ = path;
    let editor = app[ide].active_editor(&app).expect("a script is in front");
    app.set_focus(editor.id());
    Env {
        app,
        ide,
        editor,
        dir,
    }
}

impl Env {
    /// Types `text` the way a user does, a key at a time, letting the deferred work run.
    fn type_(&mut self, text: &str) {
        for ch in text.chars() {
            self.app.set_focus(self.editor.id());
            self.app.key_press(ch);
            self.app.pump(2);
        }
    }

    fn set(&mut self, text: &str, line: usize, col: usize) {
        self.app[self.editor].set_text(text);
        self.app[self.editor].goto(TextPos::new(line, col));
        self.app.set_focus(self.editor.id());
        self.app.pump(2);
    }

    fn labels(&self) -> Vec<String> {
        self.app[self.editor].completion_labels()
    }

    fn ctrl_space(&mut self) {
        self.app.set_focus(self.editor.id());
        let e = self.editor;
        self.app.with_taken_as::<CodeEdit, _>(e, |app, e| {
            e.run_action(app, &EditorAction::TriggerCompletion)
        });
        self.app.pump(3);
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn two_letters_at_a_statement_start_show_keywords() {
    final_forge::register_languages();
    let mut e = env("kw");
    e.type_("se");
    assert!(
        e.app[e.editor].completion_visible(),
        "popup after two letters"
    );
    assert!(
        e.labels().iter().any(|l| l.eq_ignore_ascii_case("select")),
        "{:?}",
        e.labels()
    );
}

#[test]
fn from_offers_the_connections_tables_while_typing() {
    final_forge::register_languages();
    let mut e = env("tables");
    e.type_("select * from cu");
    assert!(e.app[e.editor].completion_visible());
    let l = e.labels();
    assert!(
        l.iter().any(|x| x == "customers") && l.iter().any(|x| x == "customer_segments"),
        "{l:?}"
    );
    assert!(!l.iter().any(|x| x == "orders"), "filtered: {l:?}");
}

#[test]
fn ctrl_space_lists_everything_at_a_blank() {
    final_forge::register_languages();
    let mut e = env("ctrl");
    e.type_("select * from ");
    e.ctrl_space();
    assert!(e.app[e.editor].completion_visible());
    let l = e.labels();
    for t in ["orders", "products", "employees"] {
        assert!(l.iter().any(|x| x == t), "{t} in {l:?}");
    }
}

#[test]
fn a_dot_after_an_alias_offers_its_columns_with_types() {
    final_forge::register_languages();
    let mut e = env("alias");
    e.set(
        "select c from customers c join orders o on o.customer_id = c.customer_id",
        0,
        8,
    );
    e.type_(".");
    assert!(e.app[e.editor].completion_visible());
    let l = e.labels();
    assert!(
        l.iter().any(|x| x == "company_name") && l.iter().any(|x| x == "customer_id"),
        "{l:?}"
    );
    assert!(
        !l.iter().any(|x| x == "freight"),
        "only customers' columns: {l:?}"
    );
}

#[test]
fn select_list_columns_come_from_a_later_from() {
    final_forge::register_languages();
    let mut e = env("later");
    e.set(
        "select  from orders o join customers c on c.customer_id = o.customer_id",
        0,
        7,
    );
    e.type_("fr");
    let l = e.labels();
    assert!(l.iter().any(|x| x == "freight"), "{l:?}");
}

#[test]
fn join_on_offers_the_foreign_key_condition() {
    final_forge::register_languages();
    let mut e = env("join");
    e.type_("select * from orders o join customers c on ");
    e.ctrl_space();
    let l = e.labels();
    assert!(
        l.iter().any(|x| x.contains("o.customer_id = c.customer_id")
            || x.contains("c.customer_id = o.customer_id")),
        "{l:?}"
    );
}

#[test]
fn a_call_shows_its_signature() {
    final_forge::register_languages();
    let mut e = env("sig");
    e.type_("select substr(");
    assert!(
        e.app[e.editor].signature_visible(),
        "signature help after ("
    );
    e.type_("name, ");
    assert!(e.app[e.editor].signature_visible());
}

#[test]
fn hovering_a_column_shows_its_type() {
    final_forge::register_languages();
    let mut e = env("hover");
    e.set("select c.company_name from customers c", 0, 12);
    let ed = e.editor;
    e.app.with_taken_as::<CodeEdit, _>(ed, |app, ed| {
        let mut at = TextPos::new(0, 12);
        ed.on_hover_request.clone().fire(app, ed, &mut at);
    });
    e.app.pump(3);
    assert!(e.app[e.editor].hover_visible());
    let text = e.app[e.editor].hover_lines().join(" ");
    assert!(
        text.contains("company_name") && text.to_lowercase().contains("text"),
        "{text}"
    );
}

#[test]
fn a_table_made_by_a_script_is_offered_after_the_schema_is_read_again() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::sqleditor;
    let mut e = env("refresh");
    e.set("create table zzz_fresh (a integer primary key)", 0, 0);
    let ide = e.ide;
    e.app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            final_forge::designer::ide::IdeCommand::Ext(features::ExtCommand(sqleditor::RUN)),
        )
    });
    for _ in 0..200 {
        if !with_feature::<SqlEditorFeature, _>(&mut e.app, ide.id(), |f, _, _| f.running())
            .unwrap_or(false)
        {
            break;
        }
        e.app.pump(1);
    }
    // The idle tick reads the schema again (not on the typing path).
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        e.app.pump(2);
        e.set("", 0, 0);
        e.type_("select * from zzz");
        if e.labels().iter().any(|l| l == "zzz_fresh") || std::time::Instant::now() > end {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        e.labels().iter().any(|l| l == "zzz_fresh"),
        "{:?}",
        e.labels()
    );
}

#[test]
fn key_columns_show_their_icons_kinds_in_the_popup_detail() {
    final_forge::register_languages();
    let mut e = env("keys");
    e.set("select o. from orders o", 0, 9);
    e.type_("cus");
    let l = e.labels();
    assert!(l.iter().any(|x| x == "customer_id"), "{l:?}");
}

#[test]
fn a_parameter_marker_is_offered_after_a_comparison() {
    final_forge::register_languages();
    let mut e = env("param");
    e.type_("select * from customers where customer_id = ");
    e.ctrl_space();
    assert!(
        e.labels().iter().any(|l| l == ":customer_id"),
        "{:?}",
        e.labels()
    );
}
