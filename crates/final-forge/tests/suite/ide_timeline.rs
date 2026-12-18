//! The Timeline page, format on type, and the save options in Tools > Options > Editor, headless.

use std::path::{Path, PathBuf};

use ccl::extra::CodeEdit;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::timeline::{Entry, TimelineFeature};
use final_forge::designer::ide::features::{ExtCommand, with_feature};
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

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_timeline_{name}_{}", std::process::id()));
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
    app.pump(2);
}

fn entries(app: &mut App, ide: Handle<Ide>) -> Vec<Entry> {
    with_feature::<TimelineFeature, _>(app, ide.id(), |f, _, _| f.entries.clone())
        .expect("the timeline feature is installed")
}

/// Pumps until the worker has answered (FEATB-12: the list is read off the UI thread).
fn wait_for(app: &mut App, ide: Handle<Ide>, n: usize) {
    for _ in 0..500 {
        app.pump(1);
        if entries(app, ide).len() >= n {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!(
        "the timeline never listed {n} versions: {:?}",
        entries(app, ide)
    );
}

#[test]
fn the_timeline_lists_the_versions_of_the_active_file_and_restores_one() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("versions");
    let settings = dir.join("cfg/settings.txt");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let f = dir.join("src/t.txt");
    std::fs::write(&f, "one\n").unwrap();
    // The history keeps the as-opened version of project files only (FEATA-21).
    app[ide].project_root = Some(dir.clone());
    open(&mut app, ide, &f);
    let editor = app[ide].docs[0].editor;
    for text in ["two", "three"] {
        app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
            e.select_all();
            e.insert_text(app, text);
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
        app.pump(3);
    }
    run(&mut app, ide, "Timeline.Show");
    wait_for(&mut app, ide, 3);
    let list = entries(&mut app, ide);
    assert_eq!(
        list.iter()
            .filter(|e| matches!(e, Entry::Local { .. }))
            .count(),
        3,
        "as opened, and each save: {list:?}"
    );
    // The oldest (the file as it was opened) is the last row; picking it and restoring brings "one" back.
    with_feature::<TimelineFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.select(app, list.len() - 1);
        ide.execute(app, IdeCommand::Ext(ExtCommand("Timeline.Restore")));
    });
    app.pump(2);
    assert_eq!(app[editor].text().trim(), "one");
    // Undo brings the saved text back.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.undo(app));
    assert_eq!(app[editor].text().trim(), "three");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_timeline_follows_the_active_file_and_is_empty_without_one() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("follow");
    let settings = dir.join("cfg/settings.txt");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let (a, b) = (dir.join("src/a.txt"), dir.join("src/b.txt"));
    std::fs::write(&a, "a\n").unwrap();
    std::fs::write(&b, "b\n").unwrap();
    app[ide].project_root = Some(dir.clone());
    open(&mut app, ide, &a);
    open(&mut app, ide, &b);
    // FEATB-12: nothing is read while the page is hidden.
    assert!(
        entries(&mut app, ide).is_empty(),
        "the_timeline_is_idle_while_hidden"
    );
    run(&mut app, ide, "Timeline.Show");
    wait_for(&mut app, ide, 1);
    let path =
        with_feature::<TimelineFeature, _>(&mut app, ide.id(), |f, _, _| f.path.clone()).unwrap();
    assert_eq!(path.as_deref(), Some(b.as_path()));
    assert_eq!(entries(&mut app, ide).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn format_on_type_and_the_timeline_are_commands_with_menu_items() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let ide = &app[ide];
    assert!(
        ide.feature_ids().contains(&"timeline"),
        "{:?}",
        ide.feature_ids()
    );
    for id in ["Editor.FormatOnType", "Timeline.Show"] {
        assert!(
            ide.command_menu_item(IdeCommand::Ext(ExtCommand(id)))
                .is_some(),
            "{id} has a menu item"
        );
    }
    assert!(ide.page("timeline").is_some(), "the Timeline page exists");
}

#[test]
fn surround_wraps_each_selection_and_one_undo_takes_it_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = folder("surround");
    let f = dir.join("src/s.txt");
    std::fs::write(&f, "word and more\n").unwrap();
    open(&mut app, ide, &f);
    let editor = app[ide].docs[0].editor;
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.select_all();
        assert!(e.surround_selections(app, "(", ")"));
    });
    assert_eq!(app[editor].text(), "(word and more\n)");
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.undo(app));
    assert_eq!(app[editor].text(), "word and more\n");
    let _ = std::fs::remove_dir_all(&dir);
}
