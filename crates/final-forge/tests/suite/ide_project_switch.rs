//! Opening another project closes or resets everything bound to the old one: the Bindings
//! Designer and Data Diagram tabs, the query builders, the Refactor Preview, the old project's
//! code tabs and registered windows (`designer/ide/project_scope.rs`).  Unsaved work is asked
//! about first.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::ide::features::dbexplorer::DbExplorerFeature;
use final_forge::designer::ide::features::qbe::QbeFeature;
use final_forge::designer::ide::features::refactor_ui::RefactorFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::{self, Wizard};

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rs_projswitch_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn shop_db(dir: &std::path::Path) -> std::path::PathBuf {
    let file = dir.join("shop.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    app[c]
        .execute("CREATE TABLE customers (id integer PRIMARY KEY, name text);")
        .unwrap();
    app.destroy(c);
    file
}

fn make_ide(answer: Option<ModalResult>) -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.prompt_answer = answer;
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// Project A open, with the Bindings Designer, the Data Diagram, a query builder, a Refactor Preview
/// and a modeless window; the second project B beside it.
struct Setup {
    a: std::path::PathBuf,
    b: std::path::PathBuf,
    window: ComponentId,
    main: std::path::PathBuf,
}

fn open_everything(app: &mut App, ide: Handle<Ide>, tag: &str, query: bool) -> Setup {
    let (a, b) = (dir(&format!("{tag}_a")), dir(&format!("{tag}_b")));
    wizards::mdi_application(&a).unwrap();
    wizards::todo_sample(&b).unwrap();
    let module = wizards::add_unit_to_project(&a, Wizard::DataModule).unwrap();
    let db = shop_db(&a);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.command(app, &format!("open {}", module.display()))
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::ViewBindingsDesigner);
        i.execute(app, IdeCommand::ViewDataDiagram);
    });
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: db.display().to_string(),
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(app, ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    })
    .unwrap();
    if query {
        with_feature::<QbeFeature, _>(app, ide.id(), |f, ide, app| {
            f.open_builder(ide, app, "Shop", Some("customers"), None)
        })
        .flatten()
        .expect("a query builder");
    }
    let main = a.join("src").join("main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    with_feature::<RefactorFeature, _>(app, ide.id(), |f, ide, app| {
        f.preview_replace(ide, app, "Rename", &main, (0, 0, 2), "xx")
    })
    .unwrap();
    // A modeless window bound to the project.
    let w = app.create_form::<ccl::forms::Form>().id();
    app.with_taken_as::<Ide, _>(ide, |_, i| i.bind_window_to_project(w));
    Setup {
        a,
        b,
        window: w,
        main,
    }
}

fn state(app: &mut App, ide: Handle<Ide>) -> (bool, bool, usize, bool) {
    let qbe = with_feature::<QbeFeature, _>(app, ide.id(), |f, _, _| f.builder_count()).unwrap();
    let preview =
        with_feature::<RefactorFeature, _>(app, ide.id(), |f, _, _| f.has_preview()).unwrap();
    (
        app[ide].bindings_tab().is_some(),
        app[ide].data_diagram_tab().is_some(),
        qbe,
        preview,
    )
}

#[test]
fn opening_another_project_closes_what_belonged_to_the_old_one() {
    final_forge::register_languages();
    // The query was never saved: the question is answered No (give it up).
    let (mut app, ide) = make_ide(Some(ModalResult::No));
    let s = open_everything(&mut app, ide, "switch", true);
    assert_eq!(
        state(&mut app, ide),
        (true, true, 1, true),
        "everything is open for project A"
    );
    assert!(app[ide].doc_index(&s.main).is_some());
    assert!(app.exists(s.window));

    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &s.b))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    app.process_messages();

    assert_eq!(
        state(&mut app, ide),
        (false, false, 0, false),
        "Bindings, Data Diagram, query builders and the Refactor Preview are gone"
    );
    assert!(
        app[ide].doc_index(&s.main).is_none(),
        "the old project's code tab closed"
    );
    assert!(
        !app.exists(s.window),
        "the registered modeless window closed"
    );
    assert_eq!(
        app[ide].project_root().map(|p| p.to_path_buf()),
        Some(s.b.clone())
    );
    // The tabs open again for the new project's form.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::ViewBindingsDesigner)
    });
    assert!(app[ide].bindings_tab().is_some());
    for d in [&s.a, &s.b] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn the_same_folder_again_drops_the_stale_plan_and_keeps_the_forms_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = make_ide(Some(ModalResult::No));
    let s = open_everything(&mut app, ide, "reload", true);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &s.b))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::ViewBindingsDesigner)
    });
    with_feature::<RefactorFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.preview_replace(
            ide,
            app,
            "Rename",
            &s.b.join("src").join("main.rs"),
            (0, 0, 2),
            "xx",
        )
    })
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &s.b))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    app.process_messages();
    let (bindings, _, _, preview) = state(&mut app, ide);
    assert!(bindings, "the form's Bindings tab is kept and refreshed");
    assert!(
        !preview,
        "a plan made against the files read before is dropped"
    );
    for d in [&s.a, &s.b] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn cancelling_the_save_question_keeps_the_project_and_its_windows() {
    final_forge::register_languages();
    let (mut app, ide) = make_ide(Some(ModalResult::Cancel));
    let s = open_everything(&mut app, ide, "cancel", true);
    // A code tab with edits not saved, and a query not saved: asked about, Cancel stops the switch.
    let e = app[ide].docs[app[ide].doc_index(&s.main).unwrap()].editor;
    app[e].set_text("// edited\nfn main() {}\n");
    app[e].set_modified(true);
    let opened = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &s.b))
        .unwrap();
    assert!(!opened, "canceled");
    assert_eq!(
        app[ide].project_root().map(|p| p.to_path_buf()),
        Some(s.a.clone())
    );
    assert_eq!(state(&mut app, ide), (true, true, 1, true));
    assert!(app[ide].doc_index(&s.main).is_some());
    for d in [&s.a, &s.b] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn yes_saves_the_old_projects_edits_before_it_closes() {
    final_forge::register_languages();
    let (mut app, ide) = make_ide(Some(ModalResult::Yes));
    let s = open_everything(&mut app, ide, "save", false);
    let e = app[ide].docs[app[ide].doc_index(&s.main).unwrap()].editor;
    app[e].set_text("// kept\nfn main() {}\n");
    app[e].set_modified(true);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &s.b))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    assert!(
        std::fs::read_to_string(&s.main)
            .unwrap()
            .starts_with("// kept"),
        "saved by the question"
    );
    assert!(app[ide].doc_index(&s.main).is_none());
    assert_eq!(state(&mut app, ide), (false, false, 0, false));
    for d in [&s.a, &s.b] {
        let _ = std::fs::remove_dir_all(d);
    }
}
