//! The UI review's suggestions: the Design tabs only for projects with a form, the Projects pane's
//! help with no project open.

use ccl::comctrls::TabSheet;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(name: &str, form: bool) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_uisuggest_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    if form {
        std::fs::write(
            dir.join("src/unit1.rfm"),
            "object Form1: Form\n  Width = 300\n  Height = 200\nend\n",
        )
        .unwrap();
    }
    dir
}

fn design_tab_shown(app: &App, ide: Handle<Ide>) -> bool {
    let page = app[ide].design_page.unwrap();
    app.get::<TabSheet>(page.id()).unwrap().tab_visible()
}

#[test]
fn only_a_project_with_a_form_has_the_design_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let console = project("console", false);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &console))
            .unwrap()
    );
    app.pump(2);
    assert!(
        !design_tab_shown(&app, ide),
        "a console project has no Design tab"
    );
    let with_form = project("form", true);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &with_form))
            .unwrap()
    );
    app.pump(2);
    assert!(design_tab_shown(&app, ide), "a project with a form has one");
    let _ = std::fs::remove_dir_all(&console);
    let _ = std::fs::remove_dir_all(&with_form);
}

#[test]
fn the_projects_pane_says_what_to_do_until_a_project_is_open() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert!(
        app[ide].explorer_hint_shown(&app),
        "no project: the help shows"
    );
    let dir = project("hint", false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    app.pump(2);
    assert!(
        !app[ide].explorer_hint_shown(&app),
        "a project is open: the tree shows"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
