//! The IDE shell's file handling (review findings SHELL-01 to SHELL-17): a failed save of the form
//! does not drop it, Save As in a code tab, saving over an outside change, binary files, a
//! canceled project switch, the Projects tree's renames.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::project_tree::FileOp;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards;

/// An IDE whose message dialogs are answered `answer` and whose file dialogs `files`.
fn make_ide(answer: Option<ModalResult>, files: Vec<String>) -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.answers.extend(files);
    ws.prompt_answer = answer;
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ff_shell_core_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A folder with a manifest and the given files under `src`.
fn folder(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = dir(tag);
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::write(
        d.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    for (name, text) in files {
        std::fs::write(d.join("src").join(name), text).unwrap();
    }
    d
}

fn with_ide<R>(app: &mut App, ide: Handle<Ide>, f: impl FnOnce(&mut App, &mut Ide) -> R) -> R {
    app.with_taken_as::<Ide, _>(ide, f)
        .expect("the IDE is there")
}

fn form_file(app: &mut App, ide: Handle<Ide>) -> Option<String> {
    with_ide(app, ide, |app, i| {
        i.with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
    })
}

fn set_text(app: &mut App, ide: Handle<Ide>, i: usize, text: &str) {
    let e = app[ide].docs[i].editor;
    app[e].set_text(text);
    app[e].set_modified(true);
}

fn set_mtime_ahead(path: &Path) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(30))
        .unwrap();
}

#[test]
fn confirm_discard_keeps_the_form_when_the_save_fails() {
    final_forge::register_languages();
    let (mut app, ide) = make_ide(Some(ModalResult::Yes), vec![]);
    let d = dir("s01");
    wizards::application(&d).unwrap();
    assert!(with_ide(&mut app, ide, |app, i| i.open_project_dir(app, &d)));
    let rfm = PathBuf::from(form_file(&mut app, ide).expect("the form is loaded"));
    with_ide(&mut app, ide, |app, i| {
        i.with_surface(app, |_, s| s.designer.modified = true)
    });
    // A folder where the file was: the write fails on every platform.
    std::fs::remove_file(&rfm).unwrap();
    std::fs::create_dir(&rfm).unwrap();
    let ok = with_ide(&mut app, ide, |app, i| i.confirm_discard(app));
    assert!(!ok, "a failed save must not let the form go");
    let modified = with_ide(&mut app, ide, |app, i| {
        i.with_surface(app, |_, s| s.designer.modified)
    });
    assert_eq!(modified, Some(true));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn save_as_in_a_code_tab_writes_the_code_file() {
    final_forge::register_languages();
    let d = folder("s05", &[("a.rs", "fn f() {}\n")]);
    let (a, b) = (d.join("src/a.rs"), d.join("src/b.rs"));
    let (mut app, ide) = make_ide(Some(ModalResult::Yes), vec![b.display().to_string()]);
    with_ide(&mut app, ide, |app, i| {
        i.open_folder_dir(app, &d);
        i.open_file(app, &a, None);
    });
    set_text(&mut app, ide, 0, "fn g() {}\n");
    let before = form_file(&mut app, ide);
    with_ide(&mut app, ide, |app, i| i.execute(app, IdeCommand::SaveAs));
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "fn g() {}\n");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "fn f() {}\n");
    assert_eq!(app[ide].docs[0].name(), "b.rs");
    assert_eq!(form_file(&mut app, ide), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn saving_over_an_outside_change_asks_first() {
    final_forge::register_languages();
    let d = dir("s08");
    let p = d.join("note.txt");
    std::fs::write(&p, "mine\n").unwrap();
    // No: the file on disk stays.
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "edited here\n");
    std::fs::write(&p, "outside\n").unwrap();
    set_mtime_ahead(&p);
    let saved = with_ide(&mut app, ide, |app, i| i.save_doc(app, 0));
    assert!(!saved);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "outside\n");
    // Yes: the text here wins.
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "edited here\n");
    std::fs::write(&p, "outside again\n").unwrap();
    set_mtime_ahead(&p);
    assert!(with_ide(&mut app, ide, |app, i| i.save_doc(app, 0)));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "edited here\n");
    let _ = std::fs::remove_dir_all(&d);
}

fn ide_yes() -> (App, Handle<Ide>) {
    make_ide(Some(ModalResult::Yes), vec![])
}

#[test]
fn f9_keeps_a_conflicted_form_unit_dirty_and_does_not_start_a_build() {
    final_forge::register_languages();
    let root = dir("build_conflicted_unit");
    wizards::application(&root).unwrap();
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    assert!(with_ide(&mut app, ide, |app, i| i.open_project_dir(app, &root)));
    let unit = PathBuf::from(form_file(&mut app, ide).unwrap()).with_extension("rs");
    let index = with_ide(&mut app, ide, |app, i| {
        i.set_trust_all(app, true);
        i.settings.set_tool_paths(
            "rust",
            final_forge::lang::ToolPaths {
                toolchain: std::env::current_exe().unwrap().display().to_string(),
                server: String::new(),
            },
        );
        assert!(i.open_file(app, &unit, None));
        i.doc_index(&unit).unwrap()
    });
    set_text(&mut app, ide, index, "// my pending edits\n");
    std::fs::write(&unit, "// external edits\n").unwrap();
    set_mtime_ahead(&unit);
    with_ide(&mut app, ide, |app, i| {
        i.doc_changed_on_disk(app, index);
        assert!(i.disk_bar_text(&unit).is_some());
        i.run_app(app);
    });
    assert!(!app[ide].building);
    assert!(app[ide].last_message.contains(&unit.display().to_string()));
    let editor = app[ide].docs[index].editor;
    assert!(app[editor].modified());
    assert_eq!(app[editor].text(), "// my pending edits\n");
    assert_eq!(
        std::fs::read_to_string(unit).unwrap(),
        "// external edits\n"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn deployment_answers_once_when_a_required_file_cannot_be_saved() {
    use final_forge::deploy::settings::Target;
    use final_forge::designer::ide::installer_ui::deploying;
    use std::cell::RefCell;
    use std::rc::Rc;

    final_forge::register_languages();
    let root = folder("deploy_conflict", &[("main.rs", "fn main() {}\n")]);
    let file = root.join("src/main.rs");
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    with_ide(&mut app, ide, |app, i| {
        i.open_folder_dir(app, &root);
        i.open_file(app, &file, None);
    });
    let index = app[ide].doc_index(&file).unwrap();
    set_text(&mut app, ide, index, "// unsaved\n");
    std::fs::write(&file, "// outside\n").unwrap();
    set_mtime_ahead(&file);
    let replies = Rc::new(RefCell::new(Vec::new()));
    with_ide(&mut app, ide, |app, i| {
        i.doc_changed_on_disk(app, index);
        let (project, settings) = i.deployment_settings(app).unwrap();
        let received = replies.clone();
        assert!(!i.start_deployment(
            app,
            project,
            settings,
            vec![Target::Zip],
            Some(Box::new(move |_, reply| received.borrow_mut().push(reply)))
        ));
    });
    assert!(!deploying());
    assert!(matches!(replies.borrow().as_slice(), [Err(e)] if e.contains("main.rs")));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "// outside\n");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_view_tab_saves_with_the_files_line_end() {
    final_forge::register_languages();
    let d = dir("s09");
    let p = d.join("crlf.txt");
    std::fs::write(&p, "a\r\nb\r\n").unwrap();
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| {
        i.open_file(app, &p, None);
        i.split_editor(app, 0, false);
    });
    assert_eq!(app[ide].docs.len(), 2);
    // LF chosen on the first tab (what the status bar's line-end item does).
    with_ide(&mut app, ide, |_, i| {
        i.docs[0].format.eol = final_forge::designer::textfile::Eol::Lf;
        i.share_doc_state(0);
    });
    let view = app[ide]
        .docs
        .iter()
        .position(|d| d.view)
        .expect("a view tab");
    set_text(&mut app, ide, view, "a\nb\nc\n");
    assert!(with_ide(&mut app, ide, |app, i| i.save_doc(app, view)));
    let bytes = std::fs::read(&p).unwrap();
    assert!(!bytes.contains(&b'\r'), "{bytes:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_cancelled_project_switch_keeps_the_modified_mark() {
    final_forge::register_languages();
    let a = folder("s10a", &[("a.rs", "fn a() {}\n")]);
    let b = folder("s10b", &[("bad.rfm", "this is not a form\n")]);
    // No to "Save changes".
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    with_ide(&mut app, ide, |app, i| {
        i.open_folder_dir(app, &a);
        i.open_file(app, &a.join("src/a.rs"), None);
    });
    set_text(&mut app, ide, 0, "fn edited() {}\n");
    let opened = with_ide(&mut app, ide, |app, i| i.open_project_dir(app, &b));
    assert!(!opened, "the form of the new project does not load");
    assert_eq!(app[ide].docs.len(), 1, "the tab stays open");
    let e = app[ide].docs[0].editor;
    assert!(app[e].modified(), "and keeps its modified mark");
    let _ = std::fs::remove_dir_all(&a);
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_failed_flush_does_not_reload_over_the_edits() {
    final_forge::register_languages();
    let d = dir("s11");
    let p = d.join("unit.rs");
    std::fs::write(&p, "fn a() {}\n").unwrap();
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "fn edited() {}\n");
    std::fs::remove_file(&p).unwrap();
    std::fs::create_dir(&p).unwrap();
    let flushed = with_ide(&mut app, ide, |app, i| i.flush_doc(app, &p));
    assert!(!flushed);
    let e = app[ide].docs[0].editor;
    assert!(app[e].modified());
    assert_eq!(app[e].text(), "fn edited() {}\n");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_binary_file_is_not_previewed() {
    final_forge::register_languages();
    let d = dir("s12");
    let p = d.join("app.bin");
    std::fs::write(&p, [0x4D, 0x5A, 0, 0, 3]).unwrap();
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    let opened = with_ide(&mut app, ide, |app, i| i.open_file_preview(app, &p));
    assert!(!opened);
    assert!(app[ide].docs.is_empty());
    // Opening it for real asks; No keeps it closed, Yes opens it.
    assert!(!with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None)));
    let (mut app, ide) = ide_yes();
    assert!(with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None)));
    // UTF-16 text has NULs too, and opens without a question.
    let u = d.join("wide.txt");
    std::fs::write(&u, [0xFF, 0xFE, b'a', 0, b'b', 0]).unwrap();
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    assert!(with_ide(&mut app, ide, |app, i| i.open_file(app, &u, None)));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_legacy_encoding_is_not_saved_with_escapes_unasked() {
    final_forge::register_languages();
    let d = dir("s06");
    let p = d.join("old.txt");
    // Not valid UTF-8: opens as Windows 1252.
    std::fs::write(&p, b"caf\xE9\n").unwrap();
    // Yes: saved as UTF-8 instead.
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "caf\u{e9} \u{2192}\n");
    assert!(with_ide(&mut app, ide, |app, i| i.save_doc(app, 0)));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "caf\u{e9} \u{2192}\n");
    // Cancel: nothing is written.
    std::fs::write(&p, b"caf\xE9\n").unwrap();
    let (mut app, ide) = make_ide(Some(ModalResult::Cancel), vec![]);
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "caf\u{e9} \u{2192}\n");
    assert!(!with_ide(&mut app, ide, |app, i| i.save_doc(app, 0)));
    assert_eq!(std::fs::read(&p).unwrap(), b"caf\xE9\n");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn mixed_line_ends_are_not_unified_unasked() {
    final_forge::register_languages();
    let d = dir("s07");
    let p = d.join("mixed.txt");
    std::fs::write(&p, "a\r\nb\nc\r\n").unwrap();
    let (mut app, ide) = make_ide(Some(ModalResult::No), vec![]);
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "a\nb\nc\nd\n");
    assert!(!with_ide(&mut app, ide, |app, i| i.save_doc(app, 0)));
    assert_eq!(std::fs::read(&p).unwrap(), b"a\r\nb\nc\r\n");
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    set_text(&mut app, ide, 0, "a\nb\nc\nd\n");
    assert!(with_ide(&mut app, ide, |app, i| i.save_doc(app, 0)));
    assert_eq!(std::fs::read(&p).unwrap(), b"a\r\nb\r\nc\r\nd\r\n");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn renaming_the_open_form_in_the_tree_retargets_the_designer() {
    final_forge::register_languages();
    let (mut app, ide) = ide_yes();
    let d = dir("s16");
    wizards::application(&d).unwrap();
    assert!(with_ide(&mut app, ide, |app, i| i.open_project_dir(app, &d)));
    let old = PathBuf::from(form_file(&mut app, ide).expect("loaded"));
    let new = old.with_file_name("renamed.rfm");
    let op = FileOp {
        label: "Rename".into(),
        moves: vec![(old.clone(), new.clone())],
    };
    assert!(with_ide(&mut app, ide, |app, i| i.project_op(app, op, false)));
    assert_eq!(form_file(&mut app, ide), Some(new.display().to_string()));
    // Saving writes the new file only.
    with_ide(&mut app, ide, |app, i| {
        i.with_surface(app, |_, s| s.designer.modified = true);
        i.execute(app, IdeCommand::Save);
    });
    assert!(new.exists() && !old.exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn renaming_a_file_changes_its_language() {
    final_forge::register_languages();
    let d = folder("s16b", &[("notes.txt", "fn main() {}\n")]);
    let (old, new) = (d.join("src/notes.txt"), d.join("src/notes.rs"));
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| {
        i.open_folder_dir(app, &d);
        i.open_file(app, &old, None);
    });
    let op = FileOp {
        label: "Rename".into(),
        moves: vec![(old, new.clone())],
    };
    assert!(with_ide(&mut app, ide, |app, i| i.project_op(app, op, false)));
    let e = app[ide].docs[0].editor;
    assert_eq!(app[e].language(), ccl::extra::CodeLanguage::Rust);
    assert_eq!(app[ide].docs[0].path, new);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn search_results_arrive_after_a_modal_dialog() {
    final_forge::register_languages();
    let d = folder("s14", &[("a.rs", "fn needle() {}\n")]);
    let (mut app, ide) = ide_yes();
    with_ide(&mut app, ide, |app, i| i.open_folder_dir(app, &d));
    let req = final_forge::designer::ide::code::FindRequest {
        query: "needle".into(),
        ..Default::default()
    };
    // The search runs while the IDE is busy in a dialog (taken out of the registry): its result
    // is delivered when the IDE is back, not dropped.
    with_ide(&mut app, ide, |app, i| {
        i.search_project(app, d.clone(), req)
    });
    app.with_taken_as::<Ide, _>(ide, |app, _| {
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.pump(1);
        }
    });
    app.pump(3);
    assert!(
        !app[ide].last_message.starts_with("Searching"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&d);
}

fn prompts(app: &mut App) -> Vec<String> {
    app.widgetset_as::<TextWidgetset>().unwrap().prompts.clone()
}

fn pump_for(app: &mut App, ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A new application in `tag` with its form loaded: the folder and the form's file.
fn form_project(app: &mut App, ide: Handle<Ide>, tag: &str) -> (PathBuf, PathBuf) {
    let d = dir(tag);
    let rfm = wizards::application(&d).unwrap();
    assert!(with_ide(app, ide, |app, i| i.open_project_dir(app, &d)));
    assert_eq!(form_file(app, ide), Some(rfm.display().to_string()));
    (d, rfm)
}

/// Adds a button to the designed form and leaves it selected.
fn add_button(app: &mut App, ide: Handle<Ide>) {
    with_ide(app, ide, |app, i| {
        i.with_surface(app, |app, s| {
            s.add_component(app, "Button", Point::new(16, 16))
        })
        .flatten()
        .expect("a button");
        i.command(app, "select Button1");
    });
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn saving_a_form_over_an_outside_change_asks_first() {
    final_forge::register_languages();
    for (answer, overwritten) in [(ModalResult::No, false), (ModalResult::Yes, true)] {
        let (mut app, ide) = make_ide(Some(answer), vec![]);
        let (d, rfm) = form_project(&mut app, ide, "form_outside");
        add_button(&mut app, ide);
        let outside = read(&rfm).replace("'Form1'", "'Outside'");
        std::fs::write(&rfm, &outside).unwrap();
        set_mtime_ahead(&rfm);
        let path = rfm.display().to_string();
        let saved = with_ide(&mut app, ide, |app, i| i.save(app, &path));
        assert_eq!(saved, overwritten);
        assert_eq!(read(&rfm) != outside, overwritten);
        assert!(
            prompts(&mut app)
                .iter()
                .any(|p| p.contains("changed on disk")),
            "{:?}",
            prompts(&mut app)
        );
        // The form's own save is not an outside change.
        if overwritten {
            let asked = prompts(&mut app).len();
            with_ide(&mut app, ide, |app, i| i.command(app, "move 8,8"));
            assert!(with_ide(&mut app, ide, |app, i| i.save(app, &path)));
            assert_eq!(prompts(&mut app).len(), asked);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn saving_a_form_keeps_versions_in_the_local_history() {
    final_forge::register_languages();
    let (mut app, ide) = ide_yes();
    let cfg = dir("form_history_cfg");
    with_ide(&mut app, ide, |app, i| {
        i.use_settings_file(app, cfg.join("settings.txt"))
    });
    let (d, rfm) = form_project(&mut app, ide, "form_history");
    let before = read(&rfm);
    add_button(&mut app, ide);
    assert!(with_ide(&mut app, ide, |app, i| i
        .save(app, &rfm.display().to_string())));
    let dir = final_forge::designer::ide::features::history::history_dir(&app[ide], &rfm).unwrap();
    let versions: Vec<String> = final_forge::designer::ide::features::history::versions_in(&dir)
        .iter()
        .map(|(_, p)| read(p))
        .collect();
    assert_eq!(
        versions,
        [read(&rfm), before],
        "the saved form, and the file as it was"
    );
    let _ = (std::fs::remove_dir_all(&d), std::fs::remove_dir_all(&cfg));
}

/// The captions of the editor tabs of the first group.
fn tab_captions(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let pages = app[ide].editor_pages.unwrap();
    app[pages]
        .pages(app)
        .into_iter()
        .map(|p| app[Handle::<TabSheet>::from_id(p)].caption().to_string())
        .collect()
}

/// A form's saves are in the local history (docs: form-designer, "Local history"): with the Design page
/// active, Compare with a Version shows a version against the form and Restore a Version puts it back
/// into the designer, unsaved and undoable, leaving the file as it is.
#[test]
fn local_history_compares_and_restores_a_form() {
    final_forge::register_languages();
    final_forge::designer::ide::features::set_extra_features(None);
    // Each quick pick: the second row (the older version), then Enter.
    let ws = TextWidgetset::scripted(["key Down", "key Enter", "key Down", "key Enter"]).silent();
    let mut app = App::new(Box::new(ws));
    app.widgetset_as::<TextWidgetset>().unwrap().prompt_answer = Some(ModalResult::Yes);
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let cfg = dir("form_history_restore_cfg");
    with_ide(&mut app, ide, |app, i| {
        i.use_settings_file(app, cfg.join("settings.txt"))
    });
    let (d, rfm) = form_project(&mut app, ide, "form_history_restore");
    add_button(&mut app, ide);
    assert!(with_ide(&mut app, ide, |app, i| i
        .save(app, &rfm.display().to_string())));
    let saved = read(&rfm);
    assert!(saved.to_lowercase().contains("button1"), "{saved}");
    with_ide(&mut app, ide, |app, i| i.show_design_page(app));
    let has_button = |app: &mut App| {
        let root = app[ide].design_root.unwrap();
        app.find_component(root, "Button1").is_some()
    };

    let tabs = tab_captions(&app, ide).len();
    let run = |app: &mut App, cmd: &'static str| {
        with_ide(app, ide, |app, i| {
            i.execute(
                app,
                IdeCommand::Ext(final_forge::designer::ide::features::ExtCommand(cmd)),
            )
        });
        app.sync();
    };
    run(&mut app, "History.Compare");
    assert_ne!(app[ide].last_message, "Open a code file first.");
    let name = rfm.file_name().unwrap().to_string_lossy().to_string();
    assert_eq!(
        tab_captions(&app, ide).len(),
        tabs + 1,
        "{:?}",
        tab_captions(&app, ide)
    );
    assert!(
        tab_captions(&app, ide)
            .iter()
            .any(|c| *c == format!("{name} \u{2194} diff")),
        "{:?}",
        tab_captions(&app, ide)
    );

    with_ide(&mut app, ide, |app, i| i.show_design_page(app));
    assert!(has_button(&mut app));
    run(&mut app, "History.Restore");
    assert!(
        !has_button(&mut app),
        "the version before the button is in the designer: {}",
        app[ide].last_message
    );
    let modified = with_ide(&mut app, ide, |app, i| {
        i.with_surface(app, |_, s| s.designer.modified)
    });
    assert_eq!(modified, Some(true), "restored, not saved");
    assert_eq!(read(&rfm), saved, "the file is written only by a save");
    with_ide(&mut app, ide, |app, i| i.command(app, "undo"));
    assert!(has_button(&mut app), "Undo takes the restore back");
    let _ = (std::fs::remove_dir_all(&d), std::fs::remove_dir_all(&cfg));
}

/// `(the button's handler, the unit)` with what the user typed elsewhere in it.
fn handler_state(app: &mut App, ide: Handle<Ide>, unit: &Path) -> (String, String) {
    let root = app[ide].design_root.unwrap();
    let b = app.find_component(root, "Button1").unwrap();
    let h = app
        .get_dyn(b)
        .and_then(|c| c.get_path("OnClick"))
        .and_then(|v| v.as_method().flatten())
        .unwrap_or_default();
    (h, read(unit))
}

#[test]
fn undoing_a_handler_rename_or_removal_restores_its_code() {
    final_forge::register_languages();
    let (mut app, ide) = ide_yes();
    let (d, rfm) = form_project(&mut app, ide, "handler_undo");
    let unit = rfm.with_extension("rs");
    let exec = |app: &mut App, cmd| {
        with_ide(app, ide, |app, i| {
            i.show_design_page(app);
            app.set_focus(i.surface.unwrap().id());
            i.execute(app, cmd);
        })
    };
    let set = |app: &mut App, name: &str| {
        with_ide(app, ide, |app, i| {
            i.command(app, "select Button1");
            i.inspector_edit(app, "OnClick", name)
        })
    };
    // Typed by the user, between the edit and its undo.
    let typed = |app: &mut App, line: &str| {
        let i = app[ide].doc_index(&unit).expect("the unit is open");
        let t = app[app[ide].docs[i].editor].text();
        set_text(app, ide, i, &format!("{line}\n{t}"));
    };
    add_button(&mut app, ide);
    with_ide(&mut app, ide, |app, i| {
        i.create_event_handler(app, "OnClick")
    });
    let (first, stub) = handler_state(&mut app, ide, &unit);
    assert!(stub.contains(&format!("fn {first}(")), "{stub}");

    set(&mut app, "go_now");
    let (_, code) = handler_state(&mut app, ide, &unit);
    assert!(
        code.contains("fn go_now(") && !code.contains(&first),
        "{code}"
    );
    typed(&mut app, "// first note");
    exec(&mut app, IdeCommand::Undo);
    let (h, code) = handler_state(&mut app, ide, &unit);
    assert_eq!(h, first);
    assert_eq!(
        code,
        format!("// first note\n{stub}"),
        "the name is back, the note stays"
    );
    exec(&mut app, IdeCommand::Redo);
    let (h, code) = handler_state(&mut app, ide, &unit);
    assert_eq!(h, "go_now");
    assert!(
        code.contains("fn go_now(") && code.contains("// first note"),
        "{code}"
    );
    exec(&mut app, IdeCommand::Undo);

    // The empty handler goes with its event, and comes back with it.
    let (_, stub) = handler_state(&mut app, ide, &unit);
    set(&mut app, "");
    let (_, code) = handler_state(&mut app, ide, &unit);
    assert!(!code.contains(&first), "{code}");
    typed(&mut app, "// second note");
    exec(&mut app, IdeCommand::Undo);
    let (h, code) = handler_state(&mut app, ide, &unit);
    assert_eq!(
        (h, code),
        (first.clone(), format!("// second note\n{stub}"))
    );
    exec(&mut app, IdeCommand::Redo);
    let (_, code) = handler_state(&mut app, ide, &unit);
    assert!(
        !code.contains(&first) && code.contains("// second note"),
        "{code}"
    );

    // Nothing left to match: the code is the user's, and the user is told.
    let i = app[ide].doc_index(&unit).unwrap();
    set_text(&mut app, ide, i, "// rewritten\n");
    exec(&mut app, IdeCommand::Undo);
    let (h, code) = handler_state(&mut app, ide, &unit);
    assert_eq!(
        (h.as_str(), code.as_str()),
        (first.as_str(), "// rewritten\n")
    );
    assert!(
        app[ide].last_message.contains(&first) && app[ide].last_message.contains("not changed"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&d);
}

fn auto_save_notes(app: &App, ide: Handle<Ide>) -> usize {
    app[ide]
        .notifications
        .iter()
        .filter(|n| n.source == "Auto Save")
        .map(|n| n.count as usize)
        .sum()
}

fn auto_saving_ide(answer: ModalResult) -> (App, Handle<Ide>) {
    let (mut app, ide) = make_ide(Some(answer), vec![]);
    with_ide(&mut app, ide, |app, i| {
        i.set_feature_setting(app, "files.auto_save_delay", "200");
        i.set_feature_setting(app, "files.auto_save", "afterDelay");
    });
    (app, ide)
}

#[cfg(unix)]
#[test]
fn a_failing_auto_save_tells_once_and_never_asks() {
    use std::os::unix::fs::PermissionsExt;
    final_forge::register_languages();
    let d = dir("autosave_fail");
    let p = d.join("note.txt");
    std::fs::write(&p, "on disk\n").unwrap();
    let mode = |m: u32| {
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(m)).unwrap();
    };
    let (mut app, ide) = auto_saving_ide(ModalResult::No);
    with_ide(&mut app, ide, |app, i| i.open_file(app, &p, None));
    mode(0o555);
    set_text(&mut app, ide, 0, "edited\n");
    pump_for(&mut app, 900);
    let (asked, told) = (prompts(&mut app), auto_save_notes(&app, ide));
    // Another text: tried, and told, once more.
    set_text(&mut app, ide, 0, "edited again\n");
    pump_for(&mut app, 900);
    let told_again = auto_save_notes(&app, ide);
    mode(0o755);
    set_text(&mut app, ide, 0, "edited at last\n");
    pump_for(&mut app, 900);
    assert!(asked.is_empty(), "{asked:?}");
    assert_eq!((told, told_again), (1, 2));
    assert_eq!(read(&p), "edited at last\n");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn auto_save_does_not_answer_for_the_user() {
    final_forge::register_languages();
    let d = dir("autosave_ask");
    let (outside, mixed) = (d.join("outside.txt"), d.join("mixed.txt"));
    std::fs::write(&outside, "mine\n").unwrap();
    std::fs::write(&mixed, "a\r\nb\nc\n").unwrap();
    let (mut app, ide) = auto_saving_ide(ModalResult::Yes);
    with_ide(&mut app, ide, |app, i| {
        i.open_file(app, &outside, None);
        i.open_file(app, &mixed, None);
    });
    set_text(&mut app, ide, 0, "edited here\n");
    set_text(&mut app, ide, 1, "a\nb\nc\nd\n");
    std::fs::write(&outside, "theirs\n").unwrap();
    set_mtime_ahead(&outside);
    pump_for(&mut app, 1200);
    assert_eq!(prompts(&mut app), Vec::<String>::new());
    assert_eq!(read(&outside), "theirs\n");
    assert_eq!(std::fs::read(&mixed).unwrap(), b"a\r\nb\nc\n");
    assert!(
        app[app[ide].docs[0].editor].modified(),
        "the text is still there to be saved"
    );
    assert_eq!(auto_save_notes(&app, ide), 2, "each file once");
    let _ = std::fs::remove_dir_all(&d);
}
