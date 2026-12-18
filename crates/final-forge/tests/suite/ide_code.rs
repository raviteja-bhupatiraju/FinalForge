//! The IDE's code side, headless: code tabs (open, edit, save, close),
//! the Projects tree, build messages and search results that open code,
//! handler stubs that go through an open tab, and the find bar.

use std::path::{Path, PathBuf};

use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::build::BuildEvent;
use final_forge::designer::codegen::BuildMessage;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::workspace::SearchHit;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// A small project folder with a CRLF source file.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\r\n    let answer = 42;\r\n    println!(\"{answer}\");\r\n}\r\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), "pub fn run() {}\n").unwrap();
    dir
}

fn tab_caption(app: &App, ide: Handle<Ide>, i: usize) -> String {
    let page = app[ide].docs[i].page;
    app[page].caption().to_string()
}

#[test]
fn a_code_tab_opens_edits_saves_and_closes() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("tab");
    let main = dir.join("src/main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(1, 8))
        ))
        .unwrap()
    );
    assert_eq!(app[ide].docs.len(), 1);
    let editor = app[ide].docs[0].editor;
    assert_eq!(
        app[editor].line_text(1),
        "    let answer = 42;",
        "CRLF is read as plain lines"
    );
    assert_eq!(app[editor].caret(), TextPos::new(1, 8));
    assert_eq!(tab_caption(&app, ide, 0), "main.rs");
    // Opening again brings the same tab forward.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    assert_eq!(app[ide].docs.len(), 1);

    // An edit marks the tab; saving writes the file with its CRLF line ends.
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    app.pump(2);
    assert!(app[editor].modified());
    assert!(
        tab_caption(&app, ide, 0).ends_with('\u{25CF}'),
        "{}",
        tab_caption(&app, ide, 0)
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    assert!(!app[editor].modified());
    assert_eq!(tab_caption(&app, ide, 0), "main.rs");
    let saved = std::fs::read_to_string(&main).unwrap();
    assert!(saved.contains("let xanswer = 42;\r\n"), "{saved:?}");

    // Ctrl+F4 closes it (no question: nothing is unsaved).
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseTab));
    assert!(app[ide].docs.is_empty());
    assert!(!app.has(editor));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_projects_tree_lists_the_folder_and_opens_files() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("tree");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let tv = app[ide].explorer.unwrap();
    let names: Vec<String> = app[tv]
        .items()
        .iter_depth_first()
        .map(|(n, _)| app[tv].items().get(n).unwrap().text.clone())
        .collect();
    assert_eq!(names[1..], ["src", "lib.rs", "main.rs", "Cargo.toml"]);
    let lib = app[tv].items().find("lib.rs").unwrap();
    app[tv].set_selected(Some(lib));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.explorer_open(app));
    assert!(app[ide].docs.iter().any(|d| d.path.ends_with("lib.rs")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_project_opened_by_path_fills_the_projects_tree() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("bypath");
    std::fs::write(
        dir.join("src/main_form.rfm"),
        "object MainForm: Form\n  Caption = 'Main'\nend\n",
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    app.pump(3);
    let tv = app[ide].explorer.unwrap();
    let names: Vec<String> = app[tv]
        .items()
        .iter_depth_first()
        .map(|(n, _)| app[tv].items().get(n).unwrap().text.clone())
        .collect();
    assert!(
        names.len() > 1 && names.iter().any(|n| n == "main_form.rfm"),
        "{names:?}"
    );
    // And it shows them (a tree refilled after a clear painted no rows).
    let mut rec = ccl::package::Recorder::new(None, std::ptr::null_mut());
    let info = ccl::controls::PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 220, 230),
    };
    app.control(tv.id())
        .unwrap()
        .paint_with_app(&app, &mut rec, &info);
    assert!(rec.commands.contains("main_form.rfm"), "{}", rec.commands);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn messages_and_search_results_open_the_code_at_their_line() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("msgs");
    let main = dir.join("src/main.rs");
    let m = BuildMessage {
        level: "error[E0425]".into(),
        text: "cannot find value".into(),
        file: Some(main.clone()),
        line: 3,
        column: 15,
        detail: String::new(),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.build_event(app, BuildEvent::Message(m)));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_message(app, 0));
    let editor = app[ide].docs[0].editor;
    assert_eq!(app[editor].caret(), TextPos::new(2, 14));

    let hits = vec![SearchHit {
        path: dir.join("src/lib.rs"),
        line: 1,
        column: 8,
        len: 3,
        line_text: "pub fn run() {}".into(),
    }];
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_search_results(app, "run", &dir, hits));
    // The results are a tree of files and matches in the Search Results pane.
    let rows = app[ide].search_view_rows(&app);
    assert_eq!(rows.len(), 3, "header, file, hit: {rows:?}");
    assert!(rows[0].starts_with("run: 1 result in 1 file"), "{rows:?}");
    assert!(rows[2].contains("pub fn run() {}"), "{rows:?}");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.search_view_act(app, 1, "open"));
    let lib = app[ide]
        .docs
        .iter()
        .find(|d| d.path.ends_with("lib.rs"))
        .unwrap()
        .editor;
    assert_eq!(app[lib].caret(), TextPos::new(0, 7));
    // Back returns to main.rs where the jump came from.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.navigate(app, true));
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_doc(app))
        .flatten()
        .unwrap();
    assert!(app[ide].docs[active].path.ends_with("main.rs"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_find_bar_finds_as_you_type_and_replaces() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("find");
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Replace));
    let (find, replace) = app
        .with_taken_as::<Ide, _>(ide, |_, i| i.find_bar_edits())
        .flatten()
        .unwrap();
    app[find].set_text("answer");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.find_changed(app));
    assert_eq!(app[editor].search_matches().len(), 2);
    app[replace].set_text("value");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.replace_every(app));
    assert!(
        app[editor].text().contains("let value = 42;") && app[editor].text().contains("{value}")
    );
    // One undo step brings both back.
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.undo(app));
    assert_eq!(app[editor].text().matches("answer").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_handler_stub_goes_through_the_open_unit_tab() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_unit_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rfm = dir.join("unit1.rfm");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.command(app, "new Button 40 40");
        i.save(app, &rfm.to_string_lossy())
    });
    // F12 opens the (new) code file in a tab.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    let unit = dir.join("unit1.rs");
    let doc = app[ide]
        .docs
        .iter()
        .position(|d| Path::new(&d.path) == unit)
        .expect("the unit is open");
    let editor = app[ide].docs[doc].editor;
    // An unsaved edit in the tab survives the IDE adding a handler.
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(0, 0), false);
        e.insert_text(app, "// mine\n");
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "handler OnClick"));
    let text = app[editor].text();
    assert!(text.starts_with("// mine\n"), "{text}");
    assert!(text.contains("fn button1_click"), "{text}");
    assert!(
        text.contains("    fn button1_click(&mut self, sender: &mut Button) {"),
        "a method of the form view, with the typed sender: {text}"
    );
    assert!(
        text.contains("    pub Form1 in \"unit1.rfm\" {\n        Button1: Button,\n    }\n}"),
        "the form's controls as fields: {text}"
    );
    assert!(text.contains("#[ccl::handlers]\nimpl Form1 {"), "{text}");
    // The caret waits inside the new handler's body.
    let at = app[editor].caret();
    assert!(
        app[editor]
            .line_text(at.line - 1)
            .contains("fn button1_click"),
        "{at:?}"
    );
    assert_eq!(
        (app[editor].line_text(at.line + 1).trim(), at.col),
        ("}", 8)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_output_pane_can_be_copied_by_line_or_whole() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.run_event(
            app,
            final_forge::designer::build::RunEvent::Stdout("first\nsecond".into()),
        )
    });
    let out = app[ide].output.unwrap();
    assert_eq!(app[out].items().len(), 2, "a row per line");
    app[out].set_item_index(1);
    app.set_focus(out.id());
    app.key_down(
        VirtualKey::from_char('C'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    assert_eq!(app.clipboard_text(), "second");
    app.key_down(
        VirtualKey::from_char('C'),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(app.clipboard_text().replace("\r\n", "\n"), "first\nsecond");
    // The right-click menu has the same.
    let menu = app[out].popup_menu().expect("a context menu");
    let captions: Vec<String> = app
        .get::<ccl::menus::PopupMenu>(menu)
        .unwrap()
        .items()
        .iter()
        .map(|i| {
            app.get::<ccl::menus::MenuItem>(*i)
                .unwrap()
                .caption()
                .to_string()
        })
        .collect();
    assert!(
        captions.iter().any(|c| c.starts_with("&Copy"))
            && captions.iter().any(|c| c.starts_with("Copy &All")),
        "{captions:?}"
    );
}

#[test]
fn save_all_saves_the_project_too() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_saveall_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    // A project made before apps took CCL lean.
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nccl = { path = \"C:/code/CCL\" }\n").unwrap();
    let rfm = dir.join("src").join("unit1.rfm");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.command(app, "new Edit 40 40");
        i.save(app, &rfm.to_string_lossy());
        i.execute(app, IdeCommand::SaveAll);
    });
    assert!(
        dir.join("src/main.rs").exists(),
        "the program that runs the form"
    );
    assert!(dir.join("src/unit1.rs").exists(), "the unit");
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("default-features = false"), "{manifest}");
    let status = app[ide].last_message.clone();
    assert!(
        status.starts_with("Saved project ") && status.contains("main.rs"),
        "{status}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_about_opens_and_closes_with_ok() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(vec!["click OkButton".to_string()]).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::About));
    assert_eq!(app.top_level_forms().len(), 1, "the About box is gone");
}

#[test]
fn open_project_loads_its_form_and_shows_the_folder() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_openproj_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]
name = \"p\"
version = \"0.1.0\"
",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {}
",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/unit1.rfm"),
        "object MainForm: Form
  object Edit1: Edit
  end
end
",
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let root = app[ide].design_root.unwrap();
    assert_eq!(
        app.get_dyn(root).unwrap().name(),
        "MainForm",
        "{}",
        app[ide].last_message
    );
    assert_eq!(app[ide].project_root.as_deref(), Some(dir.as_path()));
    let tv = app[ide].explorer.unwrap();
    assert!(app[tv].items().find("unit1.rfm").is_some());
    assert!(
        app[ide].last_message.starts_with("Opened project"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_opened_project_takes_ccl_from_ccl_path() {
    final_forge::register_languages();
    // Made on another machine: its CCL path is not this one's.
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_cclpath_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"p\"\nversion = \"0.1.0\"\n\n[dependencies]\nccl = { path = \"Q:/elsewhere/FinalForge\", default-features = false }\npython4rust = { path = \"Q:/elsewhere/FinalForge/packages/python\" }\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let ccl = final_forge::designer::codegen::ccl_path();
    assert!(
        manifest.contains(&format!(
            "ccl = {{ path = \"{ccl}/crates/ccl\", default-features = false }}"
        )) && manifest.contains(&format!(
            "python4rust = {{ path = \"{ccl}/packages/python\" }}"
        )),
        "{manifest}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opened_projects_are_remembered_for_reopen() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let base = std::env::temp_dir().join(format!("ccl_ide_code_recent_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let settings = base.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let mut dirs = Vec::new();
    for name in ["alpha", "beta"] {
        let dir = base.join(name);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
        dirs.push(dir);
    }
    assert_eq!(
        app[ide].recent_projects(),
        &[dirs[1].clone(), dirs[0].clone()],
        "most recent first"
    );
    let saved = std::fs::read_to_string(&settings).unwrap();
    assert!(saved.contains("beta") && saved.contains("alpha"), "{saved}");
    // The status bar's build configuration is remembered too.
    let config = app[ide].build_config.unwrap();
    assert_eq!(app[config].text(), "Debug");
    app.set_focus(config.id());
    app.key_down(VirtualKey::DOWN, ShiftState::default());
    assert_eq!(app[config].text(), "Release");
    assert!(app[ide].release_build());
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("config=release")
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleRelease));
    assert_eq!(app[config].text(), "Debug", "the box follows the setting");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleRelease));
    // Reopening the first brings it to the top; a vanished project drops out.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reopen(app, &dirs[0]));
    assert_eq!(app[ide].recent_projects()[0], dirs[0]);
    // The language server of beta stops in the background; it may still
    // hold the folder.
    final_forge::lsp::reap_servers(std::time::Duration::from_secs(5));
    // Under load its children may let go a little later.
    let mut tries = 0;
    while let Err(e) = std::fs::remove_dir_all(&dirs[1]) {
        tries += 1;
        assert!(tries < 50, "{e}");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reopen(app, &dirs[1]));
    assert_eq!(app[ide].recent_projects(), &[dirs[0].clone()]);
    let _ = std::fs::remove_dir_all(&base);
}

/// Craw projects (`craw.toml`), and the Cargo.toml of Android Rust, CCL form, packages/ and Python4Rust
/// projects, complete like any manifest.
#[test]
fn crates_complete_in_every_manifest_kind() {
    crates_complete_in("Cargo.toml", "[package]\nname = \"p\"\n\n[dependencies]\n");
    crates_complete_in("craw.toml", "[project]\nname = \"p\"\n\n[dependencies]\n");
    for sub in [
        "android/rust",
        "packages/util",
        "python/native",
        "src-tauri",
    ] {
        crates_complete_in(
            &format!("{sub}/Cargo.toml"),
            "[package]\nname = \"p\"\n\n[dependencies]\n",
        );
    }
}

fn crates_complete_in(file: &str, text: &str) {
    final_forge::register_languages();
    use final_forge::designer::ide::CratesQuery;
    let (mut app, ide) = ide();
    let dir = project("crates");
    let manifest = dir.join(file);
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(&manifest, text).unwrap();
    app[ide].crates.fetch = Some(std::sync::Arc::new(|q: &CratesQuery| {
        Some(match q {
            CratesQuery::Search(_) => r#"{"crates":[{"name":"serde","max_stable_version":"1.0.228","description":"Serialization"},{"name":"serde_json","max_stable_version":"1.0.145"}]}"#.to_string(),
            CratesQuery::Versions(_) => "{\"vers\":\"1.0.227\",\"yanked\":false}\n{\"vers\":\"1.0.228\",\"yanked\":false}\n".to_string(),
        })
    }));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &manifest, Some(TextPos::new(4, 0)))
    });
    let editor = app[ide].docs[0].editor;
    app.set_focus(editor.id());
    let wait = |app: &mut App| {
        for _ in 0..100 {
            app.pump(1);
            if app[editor].completion_visible() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    app.type_text("se");
    wait(&mut app);
    assert_eq!(app[editor].completion_labels(), vec!["serde", "serde_json"]);
    app.key_down(VirtualKey::RETURN, ShiftState::default());
    assert_eq!(
        app[editor].line_text(4),
        "serde = \"1.0.228\"",
        "a crate comes with its latest version"
    );
    // In the quotes: the versions, newest first.
    let line = app[editor].line_text(4);
    app[editor].set_caret(TextPos::new(4, line.len() - 1), false);
    app.key_down(VirtualKey::BACK, ShiftState::default());
    wait(&mut app);
    assert_eq!(app[editor].completion_labels()[..2], ["1.0.228", "1.0.227"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_form_text_completes_and_lints() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let memo = app[ide].rfm_memo.unwrap();
    let (pages, page) = (app[ide].editor_pages.unwrap(), app[ide].rfm_page.unwrap());
    app.with_taken_as::<PageControl, _>(pages, |app, p| p.select_page(app, Some(page.id())));
    app.pump(2);
    app.with_taken_as::<ccl::extra::CodeEdit, _>(memo, |app, e| {
        e.set_text("object Form1: Form\n  object Button1: Button\n    \n  end\nend\n");
        e.set_caret(TextPos::new(2, 4), false);
        let _ = app;
    });
    app.set_focus(memo.id());
    app.type_text("Capt");
    app.pump(2);
    assert_eq!(
        app[memo].completion_labels().first().map(String::as_str),
        Some("Caption")
    );
    app.key_down(VirtualKey::RETURN, ShiftState::default());
    app.pump(2);
    assert_eq!(app[memo].line_text(2), "    Caption = ");
    // A wrong value is marked as it is typed.
    app.type_text("Maybe\n");
    app.with_taken_as::<ccl::extra::CodeEdit, _>(memo, |app, e| {
        e.insert_text(app, "\n    Default = Maybe")
    });
    // The lint runs a moment after typing stops (on an idle tick): wait for it.
    for _ in 0..100 {
        app.pump(1);
        if !app[memo].diagnostics().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let d = app[memo].diagnostics();
    assert!(
        d.iter()
            .any(|d| d.message.contains("Default cannot be Maybe")),
        "{d:?}"
    );
}

#[test]
fn lock_controls_freezes_the_selection() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Button 40 40"));
    let button = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            let root = i.design_root.unwrap();
            app.find::<Button>(root, "Button1").unwrap()
        })
        .unwrap();
    let left = app[button].left();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::LockControls));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "move 8 0"));
    assert_eq!(app[button].left(), left, "locked");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::LockControls));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "move 8 0"));
    assert_eq!(app[button].left(), left + 8, "unlocked");
}

#[test]
fn revert_restores_the_file_and_close_all_closes_every_tab() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("delphi");
    for f in ["src/main.rs", "src/lib.rs"] {
        let p = dir.join(f);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p, None));
    }
    let editor = app[ide].docs[1].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.insert_text(app, "junk "));
    app[editor].set_modified(false); // no question in the test
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Revert));
    assert_eq!(app[editor].text(), "pub fn run() {}\n");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseAll));
    assert!(app[ide].docs.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn f11_toggles_focus_between_the_object_inspector_and_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let grid = app[ide].inspector.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleInspector));
    assert_eq!(app.focused(), Some(grid.id()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleInspector));
    assert_ne!(app.focused(), Some(grid.id()));
}

#[test]
fn run_parameters_split_like_a_command_line() {
    final_forge::register_languages();
    use final_forge::designer::ide::split_args;
    assert_eq!(
        split_args(r#"--name "a b" -v  x"#),
        ["--name", "a b", "-v", "x"]
    );
    assert_eq!(
        split_args(r#""" y"#),
        ["", "y"],
        "an empty quoted argument stays"
    );
    assert!(split_args("   ").is_empty());
}

#[test]
fn inlay_hints_toggle_applies_to_open_code_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("closeproj");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    let editor = app[ide].docs[0].editor;
    assert!(app[editor].show_inlay_hints());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleInlayHints));
    assert!(!app[editor].show_inlay_hints());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleInlayHints));
    assert!(app[editor].show_inlay_hints());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn close_project_empties_the_ide_and_says_so() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("closeproj2");
    let main = dir.join("src").join("main.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    assert!(app[ide].docs.is_empty());
    assert_eq!(app[ide].project_root, None);
    let root = app[ide].design_root.unwrap();
    assert_eq!(app.get_dyn(root).unwrap().name(), "Form1");
    assert!(
        app[ide].last_message.starts_with("Closed the project"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn key_mappings_drive_the_menus_and_the_tool_bar_hints() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert_eq!(
        app[ide]
            .shortcut_of(IdeCommand::ToggleInlayHints)
            .to_string(),
        "Ctrl+Alt+I"
    );
    // Quick Fix is Ctrl+1 as in Eclipse, the editor layer's default profile.
    assert_eq!(
        app[ide].shortcut_of(IdeCommand::QuickFix).to_string(),
        "Ctrl+1"
    );
    let tb = app[ide].toolbar.unwrap();
    let hints = |app: &App| {
        app[tb]
            .ctl()
            .children()
            .iter()
            .filter_map(|c| app.control(*c).map(|c| c.ctl().hint().to_string()))
            .collect::<Vec<_>>()
    };
    assert!(
        hints(&app)
            .iter()
            .any(|h| h.starts_with("Inlay type hints") && h.ends_with("(Ctrl+Alt+I)")),
        "{:?}",
        hints(&app)
    );
    assert!(
        hints(&app)
            .iter()
            .any(|h| h.starts_with("Run the project (F9); Ctrl+F9 compiles it")),
        "{:?}",
        hints(&app)
    );
    let k = ShortCut::parse("Ctrl+Shift+I").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_shortcuts(app, &[(IdeCommand::ToggleInlayHints, k)])
    });
    assert_eq!(app[ide].shortcut_of(IdeCommand::ToggleInlayHints), k);
    assert!(
        hints(&app).iter().any(|h| h.ends_with("(Ctrl+Shift+I)")),
        "{:?}",
        hints(&app)
    );
}

#[test]
fn an_unsaved_form_is_materialised_in_the_scratch_project() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ProgramReset));
    let scratch = Ide::scratch_dir();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.in_scratch_project(app))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    assert!(
        scratch.join("Cargo.toml").is_file() && scratch.join("src").join("unit1.rfm").is_file()
    );
    assert_eq!(app[ide].project_root.as_deref(), Some(scratch.as_path()));
}

/// The temporary project is not kept when it is closed: its folder is emptied (a Cargo project's `target` stays for the next build).
#[test]
fn closing_a_scratch_project_empties_its_folder() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_empty_application(app))
            .unwrap(),
        "{}",
        app[ide].last_message
    );
    let scratch = Ide::scratch_dir();
    assert!(scratch.join("Cargo.toml").is_file() && scratch.join("src").is_dir());
    std::fs::create_dir_all(scratch.join("target").join("debug")).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    app.pump(2);
    assert!(
        !scratch.join("Cargo.toml").exists() && !scratch.join("src").exists(),
        "the closed project's files are gone"
    );
    assert!(
        scratch.join("target").is_dir(),
        "a Cargo project's build cache stays"
    );
    assert!(app[ide].project_root.is_none());
}

/// A project with one form (`form1.rfm` and its unit).
fn form_project(name: &str) -> PathBuf {
    let dir = project(name);
    std::fs::write(dir.join("src/form1.rfm"), "object Form1: Form\n  Left = 0\n  Top = 0\n  Width = 400\n  Height = 300\n  Caption = 'Form1'\n  object Button1: Button\n    Left = 20\n    Top = 20\n    Width = 80\n    Height = 24\n    Caption = 'Go'\n  end\nend\n").unwrap();
    std::fs::write(dir.join("src/form1.rs"), "// unit\nfn f() {}\n").unwrap();
    dir
}

/// Whether anything of a form shows: its pages and canvas, the Structure rows, the selector.
fn form_visible(app: &App, ide: Handle<Ide>) -> bool {
    let i = &app[ide];
    let shows = |id: ComponentId| app.is_showing(id);
    let tree = i.structure.unwrap();
    shows(i.design_page.unwrap().id())
        || shows(i.host.unwrap().id())
        || shows(i.design_scroll.unwrap().id())
        || shows(i.rfm_page.unwrap().id())
        || shows(tree.id())
        || app[tree].items().count() > 0
        || !app[i.selector.unwrap()].items().is_empty()
}

#[test]
fn close_project_leaves_nothing_of_a_form_and_forms_come_back_every_time() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_project("closeform");
    let rfm = dir.join("src/form1.rfm");
    let (design, rfm_page) = (app[ide].design_page.unwrap(), app[ide].rfm_page.unwrap());
    let tree = app[ide].structure.unwrap();
    assert!(form_visible(&app, ide), "the blank form shows at startup");
    for round in 0..3 {
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
                .unwrap()
        );
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, &rfm.to_string_lossy()))
                .unwrap(),
            "round {round}"
        );
        app.pump(2);
        assert!(
            app.is_showing(design.id()) && app.is_showing(app[ide].host.unwrap().id()),
            "round {round}: the canvas shows with a form"
        );
        assert!(
            app.is_showing(tree.id()) && app[tree].items().count() >= 2,
            "round {round}: Structure lists the form and Button1"
        );
        assert!(app[app[ide].selector.unwrap()].items().len() >= 2);
        assert!(
            !app.is_showing(app[ide].empty_editor.unwrap().id())
                && !app.is_showing(app[ide].empty_structure.unwrap().id())
        );
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
        app.pump(2);
        assert!(
            !form_visible(&app, ide),
            "round {round}: Close Project leaves nothing of a form"
        );
        assert!(!app[design].tab_visible() && !app[rfm_page].tab_visible());
        assert!(
            !app[design].ctl.visible(),
            "the design page is hidden itself, not only its tab"
        );
        // The hints are labels, not tree rows.
        assert!(
            app.is_showing(app[ide].empty_structure.unwrap().id())
                && app.is_showing(app[ide].empty_editor.unwrap().id())
        );
        assert_eq!(app[ide].form.caption(), "Final Forge");
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
        assert!(
            app[ide].last_message.starts_with("No form is open"),
            "{}",
            app[ide].last_message
        );
        // New Form brings everything back, and closing again removes it.
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::New));
        app.pump(2);
        assert!(
            app.is_showing(design.id())
                && app.is_showing(app[ide].host.unwrap().id())
                && app.is_showing(tree.id())
                && app[tree].items().count() >= 1,
            "round {round}: New Form"
        );
        assert!(!app.is_showing(app[ide].empty_editor.unwrap().id()));
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
        assert!(!form_visible(&app, ide), "round {round}: closed again");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_designer_never_shows_without_a_form() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = form_project("noform");
    let (main, lib) = (dir.join("src/main.rs"), dir.join("src/lib.rs"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // A code tab open, then Close All and closing the last tab of a closed project.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &lib, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    assert!(!form_visible(&app, ide));
    // Opening a code file in a closed project: its tab only, no designer behind it.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.pump(2);
    assert!(
        !form_visible(&app, ide),
        "a file opened with no form shows only its tab"
    );
    assert!(app.is_showing(app[ide].docs[0].page.id()));
    assert!(
        !app.is_showing(app[ide].empty_editor.unwrap().id()),
        "the empty-state label gives way to the file"
    );
    // Closing the last tab: the empty state, still no designer.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_doc(app, 0, false));
    app.pump(2);
    assert!(!form_visible(&app, ide) && app.is_showing(app[ide].empty_editor.unwrap().id()));
    // Close All with no form.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &lib, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseAll));
    app.pump(2);
    assert!(app[ide].docs.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lone_file_opens_without_the_blank_forms_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_lone_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "hello\n").unwrap();
    let (design, rfm) = (app[ide].design_page.unwrap(), app[ide].rfm_page.unwrap());
    assert!(
        app[design].tab_visible() && app[rfm].tab_visible(),
        "the blank form shows at startup"
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &file, None))
            .unwrap()
    );
    assert!(
        !app[design].tab_visible() && !app[rfm].tab_visible(),
        "only the file's tab stays"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::New));
    assert!(
        app[design].tab_visible() && app[rfm].tab_visible(),
        "a new form brings its tabs back"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every file under `dir` outside `target/`, with its size.
fn files_of(dir: &Path) -> Vec<(PathBuf, u64)> {
    fn walk(d: &Path, out: &mut Vec<(PathBuf, u64)>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push((
                    p.clone(),
                    std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0),
                ));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, &mut v);
    v.sort();
    v
}

#[test]
fn opening_and_running_a_plain_project_writes_no_files_nobody_asked_for() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("nostray");
    let before = files_of(&dir);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    app.sync();
    assert_eq!(files_of(&dir), before, "opening wrote files");
    assert!(!dir.join(".forge").exists());
    for cmd in [
        IdeCommand::Compile,
        IdeCommand::RunApp,
        IdeCommand::Run,
        IdeCommand::Ext(final_forge::designer::ide::ExtCommand(
            final_forge::designer::ide::features::debug::START,
        )),
    ] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
        app.sync();
        let after = files_of(&dir);
        // (Cargo.lock is the build tool's own.)
        let new: Vec<_> = after
            .iter()
            .filter(|f| !before.contains(f) && !f.0.ends_with("Cargo.lock"))
            .collect();
        assert!(new.is_empty(), "{cmd:?} wrote {new:?}");
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    let after: Vec<_> = files_of(&dir)
        .into_iter()
        .filter(|f| !f.0.ends_with("Cargo.lock"))
        .collect();
    assert_eq!(after, before, "closing wrote files");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Runs a tool of the IDE and returns its answer (most answer at once; a
/// walk of the project, `list_files` and `search`, answers from a worker
/// while the app is pumped).
fn tool(
    app: &mut App,
    ide: Handle<Ide>,
    name: &str,
    args: serde_json::Value,
) -> Result<String, String> {
    let out = std::rc::Rc::new(std::cell::RefCell::new(None));
    let o = out.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool(
            app,
            name,
            &args,
            Box::new(move |_, r| *o.borrow_mut() = Some(r)),
        )
    });
    let t0 = std::time::Instant::now();
    while out.borrow().is_none() {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(30),
            "an answer from {name}"
        );
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    out.borrow_mut().take().unwrap()
}

#[test]
fn the_ai_tools_make_a_project_and_edit_it_through_the_editor() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_tools_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let made = tool(
        &mut app,
        ide,
        "new_project",
        serde_json::json!({"template": "console", "folder": dir.display().to_string()}),
    )
    .unwrap();
    assert!(made.contains("Console Application"), "{made}");
    assert_eq!(app[ide].project_root.as_deref(), Some(dir.as_path()));
    let files = tool(&mut app, ide, "list_files", serde_json::json!({})).unwrap();
    assert!(
        files.contains("src/main.rs") && files.contains("Cargo.toml"),
        "{files}"
    );
    // An edit goes through the editor (undoable there) and is saved.
    let r = tool(&mut app, ide, "edit_file", serde_json::json!({"path": "src/main.rs", "old_text": "println!(\"Hello, {}!\", args.name);", "new_text": "println!(\"Hi, {}!\", args.name);"})).unwrap();
    assert!(r.starts_with("Edited"), "{r}");
    let main = dir.join("src").join("main.rs");
    assert!(std::fs::read_to_string(&main).unwrap().contains("Hi, {}!"));
    let i = app[ide].docs.iter().position(|d| d.path == main).unwrap();
    let editor = app[ide].docs[i].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.undo(app));
    assert!(
        app[editor].text().contains("Hello, {}!"),
        "undo brings the old text back"
    );
    // Not found, and outside the project, are errors.
    assert!(
        tool(
            &mut app,
            ide,
            "edit_file",
            serde_json::json!({"path": "src/main.rs", "old_text": "nope", "new_text": "x"})
        )
        .is_err()
    );
    assert!(
        tool(
            &mut app,
            ide,
            "read_file",
            serde_json::json!({"path": "../../etc/passwd"})
        )
        .unwrap_err()
        .contains("outside the project")
    );
    // A new file, then deleted (undoable in the Projects tree).
    tool(
        &mut app,
        ide,
        "write_file",
        serde_json::json!({"path": "src/util.rs", "content": "pub fn two() -> i32 { 2 }\n"}),
    )
    .unwrap();
    assert!(
        tool(
            &mut app,
            ide,
            "read_file",
            serde_json::json!({"path": "src/util.rs"})
        )
        .unwrap()
        .contains("    1\tpub fn two()")
    );
    tool(
        &mut app,
        ide,
        "delete_path",
        serde_json::json!({"path": "src/util.rs"}),
    )
    .unwrap();
    assert!(!dir.join("src/util.rs").exists());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.project_undo(app));
    assert!(
        dir.join("src/util.rs").exists(),
        "{}",
        app[ide].last_message
    );
    let state = tool(&mut app, ide, "get_ide_state", serde_json::json!({})).unwrap();
    assert!(state.contains("Designing: no form"), "{state}");
    let hits = tool(
        &mut app,
        ide,
        "search",
        serde_json::json!({"query": "fn two"}),
    )
    .unwrap();
    assert!(hits.contains("src/util.rs:1:"), "{hits}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project of another language gets its own language session: without
/// its server its files are highlighted only and the status bar says so;
/// a path set in Tools > Options > Languages is the one used.
#[test]
fn a_language_without_its_server_is_highlighted_only() {
    final_forge::register_languages();
    use final_forge::lang::ToolPaths;
    let dir = std::env::temp_dir().join(format!("ccl_ide_code_zig_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("build.zig"), "const std = @import(\"std\");\n").unwrap();
    std::fs::write(dir.join("src/main.zig"), "pub fn main() void {}\n").unwrap();
    let (mut app, ide) = ide();
    let missing = |what: &str| {
        dir.join(format!("no-{what}{}", std::env::consts::EXE_SUFFIX))
            .display()
            .to_string()
    };
    let zls = ToolPaths {
        toolchain: String::new(),
        server: missing("zls"),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_language_paths(app, "zig", zls);
        i.set_project_root(app, Some(dir.clone()));
        i.open_file(app, &dir.join("src/main.zig"), None);
    });
    let sb = app[ide].status.unwrap();
    // The language server reports in its own panel (after the features').
    let lsp = app[ide].lsp_status_panel();
    assert_eq!(app[sb].panel_text(lsp), "Zig: syntax only");
    let editor = app[ide].docs[0].editor;
    assert_eq!(app[editor].language(), ccl::extra::CodeLanguage::Zig);

    // A Cargo project with rust-analyzer set to a missing program.
    let rust = project("lang_rust");
    let ra = ToolPaths {
        toolchain: String::new(),
        server: missing("rust-analyzer"),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_language_paths(app, "rust", ra);
        i.set_project_root(app, Some(rust.clone()));
    });
    assert_eq!(
        app[sb].panel_text(app[ide].lsp_status_panel()),
        "rust-analyzer not found"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&rust);
}

#[test]
fn the_stop_button_and_program_reset_are_enabled_only_while_a_job_runs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let tb = app[ide].toolbar.unwrap();
    let stop = |app: &App| {
        let id = app[tb]
            .ctl()
            .children()
            .iter()
            .copied()
            .find(|c| {
                app.control(*c)
                    .is_some_and(|c| c.ctl().hint().starts_with("Stop the running build"))
            })
            .expect("a Stop tool button");
        let c = app.control(id).unwrap().ctl();
        (c.enabled(), c.hint().to_string())
    };
    let (on, hint) = stop(&app);
    assert!(!on, "nothing is running");
    assert!(hint.ends_with("(Ctrl+F2)"), "{hint}");
    assert!(!app[ide].job_active());
    // A job is running: Stop is enabled; when it ends, Stop is disabled again.
    app[ide].building = true;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.sync_stop_command(app));
    assert!(stop(&app).0, "a job runs");
    app[ide].building = false;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.sync_stop_command(app));
    assert!(!stop(&app).0, "the job ended");
}
