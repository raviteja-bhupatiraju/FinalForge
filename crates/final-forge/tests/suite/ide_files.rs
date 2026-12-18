//! Files the way VS Code treats them, headless: tabs stay tabs, files save
//! in the encoding and with the line ends they had, the status bar says so,
//! the save options tidy the text, editors come back (Reopen Closed Editor,
//! the last session), local history keeps versions.

use std::path::{Path, PathBuf};

use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// Another IDE, from a test that has a handle named `ide` already.
fn fresh() -> (App, Handle<Ide>) {
    ide()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_files_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    dir
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None))
            .unwrap(),
        "{path:?}"
    );
    // The events about the new tab come on the next tick.
    app.pump(2);
}

/// The text of the status bar item `id`.
fn status_item(app: &App, ide: Handle<Ide>, id: &str) -> String {
    let i = app[ide]
        .status_item_index(id)
        .unwrap_or_else(|| panic!("no status item {id}"));
    app[app[ide].status.unwrap()].panel_text(i).to_string()
}

#[test]
fn tabs_encodings_and_line_ends_survive_a_save() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("roundtrip");
    // A Makefile with tabs and CRLF, UTF-8 with a byte order mark.
    let make = dir.join("Makefile");
    std::fs::write(
        &make,
        b"\xEF\xBB\xBFall:\r\n\tcc -o x x.c\r\n\t\techo caf\xC3\xA9\r\n",
    )
    .unwrap();
    // A Windows 1252 file and a UTF-16 one.
    let latin = dir.join("src/latin.txt");
    std::fs::write(&latin, b"caf\xE9\n").unwrap();
    let utf16 = dir.join("src/wide.txt");
    let mut bytes = vec![0xFF, 0xFE];
    for u in "wide\n".encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&utf16, &bytes).unwrap();

    open(&mut app, ide, &make);
    let editor = app[ide].docs[0].editor;
    assert_eq!(
        app[editor].text(),
        "all:\n\tcc -o x x.c\n\t\techo caf\u{e9}\n",
        "the tabs stay, the mark and CRLF are not text"
    );
    assert_eq!(app[editor].line_text(2), "\t\techo caf\u{e9}");
    // The Makefile indents with tabs: the Tab key writes one.
    assert!(!app[editor].insert_spaces());
    run(&mut app, ide, "Files.ReopenClosed"); // nothing closed yet: harmless
    app[editor].set_caret(TextPos::new(1, 0), false);
    app.set_focus(editor.id());
    app.key_down(VirtualKey::TAB, ShiftState::default());
    app.key_press('#');
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    assert_eq!(
        std::fs::read(&make).unwrap(),
        b"\xEF\xBB\xBFall:\r\n\t#\tcc -o x x.c\r\n\t\techo caf\xC3\xA9\r\n"
    );

    open(&mut app, ide, &latin);
    let editor = app[ide].docs[1].editor;
    assert_eq!(
        app[editor].text(),
        "caf\u{e9}\n",
        "read as Windows 1252, not as replacement characters"
    );
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(0, 4), false);
        e.insert_text(app, "!");
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    assert_eq!(std::fs::read(&latin).unwrap(), b"caf\xE9!\n");

    open(&mut app, ide, &utf16);
    let editor = app[ide].docs[2].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(0, 4), false);
        e.insert_text(app, "r");
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    let mut want = vec![0xFF, 0xFE];
    for u in "wider\n".encode_utf16() {
        want.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(std::fs::read(&utf16).unwrap(), want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_status_bar_says_how_the_file_is_indented_encoded_and_ended() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("status");
    let rs = dir.join("src/a.rs");
    std::fs::write(&rs, "fn a() {\r\n  if x {\r\n    y();\r\n  }\r\n}\r\n").unwrap();
    let go = dir.join("src/b.go");
    std::fs::write(&go, "package b\n").unwrap();
    open(&mut app, ide, &rs);
    assert_eq!(
        status_item(&app, ide, "files.indent"),
        "Spaces: 2",
        "detected from the lines"
    );
    assert_eq!(status_item(&app, ide, "files.encoding"), "UTF-8");
    assert_eq!(status_item(&app, ide, "files.eol"), "CRLF");
    // A Go file has no indented line: tabs by the language.
    open(&mut app, ide, &go);
    assert_eq!(status_item(&app, ide, "files.indent"), "Tab Size: 4");
    assert_eq!(status_item(&app, ide, "files.eol"), "LF");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_options_tidy_the_text() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("tidy");
    let f = dir.join("src/t.txt");
    std::fs::write(&f, "a  \nb\t\nc").unwrap();
    open(&mut app, ide, &f);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "files.trim_trailing_whitespace", "true");
        i.set_feature_setting(app, "files.insert_final_newline", "true");
    });
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "xa\nb\nc\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closed_editors_come_back_and_the_group_commands_close_tabs() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("tabs");
    let names = ["a.rs", "b.rs", "c.rs", "d.rs"];
    for n in names {
        std::fs::write(dir.join("src").join(n), format!("// {n}\n")).unwrap();
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    for n in names {
        open(&mut app, ide, &dir.join("src").join(n));
    }
    assert_eq!(app[ide].docs.len(), 4);
    // Close the active one (d) and bring it back.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseTab));
    assert_eq!(app[ide].docs.len(), 3);
    run(&mut app, ide, "Files.ReopenClosed");
    assert_eq!(app[ide].docs.len(), 4);
    assert!(app[ide].docs.iter().any(|d| d.name() == "d.rs"));
    // Close Others keeps the active tab only.
    run(&mut app, ide, "Files.CloseOthers");
    assert_eq!(app[ide].docs.len(), 1);
    assert_eq!(app[ide].docs[0].name(), "d.rs");
    // Several back, one by one, the latest first.
    run(&mut app, ide, "Files.ReopenClosed");
    run(&mut app, ide, "Files.ReopenClosed");
    assert_eq!(app[ide].docs.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_project_and_its_tabs_come_back_on_start() {
    final_forge::register_languages();
    let dir = folder("session");
    let settings = dir.join("settings.txt");
    let (a, b) = (dir.join("src/a.rs"), dir.join("src/b.rs"));
    std::fs::write(&a, "fn a() {}\nfn aa() {}\n").unwrap();
    std::fs::write(&b, "fn b() {}\nfn bb() {}\n").unwrap();
    {
        let (mut app, ide) = ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
        open(&mut app, ide, &a);
        open(&mut app, ide, &b);
        let editor = app[ide].docs[1].editor;
        app[editor].set_caret(TextPos::new(1, 3), false);
        // The caret is saved with the session when tabs change.
        open(&mut app, ide, &a);
        open(&mut app, ide, &b);
    }
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    let docs: Vec<String> = app[ide].docs.iter().map(|d| d.name()).collect();
    assert_eq!(docs, ["a.rs", "b.rs"]);
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_doc(app))
        .unwrap()
        .unwrap();
    assert_eq!(
        app[ide].docs[active].name(),
        "b.rs",
        "the tab that was in front"
    );
    // Off: nothing restored.
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, settings.clone());
        i.set_feature_setting(app, "files.restore_session", "false");
    });
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert!(app[ide].docs.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sample_as_the_last_project_starts_the_empty_application() {
    final_forge::register_languages();
    let dir = folder("sample-last");
    let settings = dir.join("settings.txt");
    // The last project open was the scratch one (a new application nobody saved): not an app of
    // the user's, like the samples and tutorials (those are covered by a unit test on the paths).
    let sample = Ide::scratch_dir();
    std::fs::create_dir_all(&sample).unwrap();
    std::fs::write(&settings, format!("recent={}\n", sample.display())).unwrap();
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.in_scratch_project(app))
            .unwrap(),
        "the empty application, in the scratch folder"
    );
    assert!(
        Ide::scratch_dir().join("Cargo.toml").is_file(),
        "the application project was made"
    );
    // A project of the user's comes back as it was.
    let (mut app, ide) = fresh();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"mine\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(&settings, format!("recent={}\n", dir.display())).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.in_scratch_project(app))
            .unwrap()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fresh_installation_starts_with_nothing_open() {
    final_forge::register_languages();
    let dir = folder("fresh-install");
    let settings = dir.join("settings.txt");
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    // No project was ever opened: no empty application, no sample, no files.
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert!(app[ide].docs.is_empty());
    assert!(app[ide].project_root.is_none());
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.in_scratch_project(app))
            .unwrap()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restoring_a_project_with_several_forms_asks_nothing() {
    final_forge::register_languages();
    let dir = folder("many-forms");
    let settings = dir.join("settings.txt");
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    for n in ["a", "b", "c"] {
        std::fs::write(
            dir.join(format!("src/{n}.rfm")),
            format!("object Form1: TForm\n  Caption = '{n}'\nend\n"),
        )
        .unwrap();
    }
    std::fs::write(&settings, format!("recent={}\n", dir.display())).unwrap();
    let (mut app, ide) = fresh();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    // (A "choose the form" dialog would be modal here and never answered.)
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert_eq!(app[ide].project_root.as_deref(), Some(dir.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_save_keeps_a_version() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("history");
    let settings = dir.join("cfg/settings.txt");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let f = dir.join("src/h.txt");
    std::fs::write(&f, "one\n").unwrap();
    // The history keeps the as-opened version of project files only (FEATA-21).
    app[ide].project_root = Some(dir.clone());
    open(&mut app, ide, &f);
    let editor = app[ide].docs[0].editor;
    for text in ["two", "three"] {
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
            e.select_all();
            e.insert_text(app, text);
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    }
    // Closing the IDE waits for the versions still being written.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.shutdown(app));
    let versions: usize = std::fs::read_dir(dir.join("cfg/history"))
        .unwrap()
        .flatten()
        .map(|d| std::fs::read_dir(d.path()).unwrap().count())
        .sum();
    assert_eq!(versions, 3, "as opened, and each save");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_history_that_cannot_be_written_is_told_once() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("history_fails");
    let settings = dir.join("cfg/settings.txt");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    // A file where the history's folder should be.
    std::fs::write(dir.join("cfg/history"), "in the way").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let f = dir.join("src/h.txt");
    std::fs::write(&f, "one\n").unwrap();
    open(&mut app, ide, &f);
    let editor = app[ide].docs[0].editor;
    for text in ["two", "three"] {
        app.with_taken_as::<ccl::extra::CodeEdit, _>(editor, |app, e| {
            e.select_all();
            e.insert_text(app, text);
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while std::time::Instant::now() < end {
            app.pump(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    assert_eq!(
        std::fs::read_to_string(&f).unwrap(),
        "three",
        "the file itself is saved"
    );
    let told: u32 = app[ide]
        .notifications
        .iter()
        .filter(|n| n.source == "Local History")
        .map(|n| n.count)
        .sum();
    assert_eq!(told, 1);
    let _ = std::fs::remove_dir_all(&dir);
}
