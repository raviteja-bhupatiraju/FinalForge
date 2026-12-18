//! Workspaces: the `.code-workspace` file opens and saves, folders are added and removed, the recent list and the
//! next start bring the window back (docs/multi-root-design.md, step 4 of the order).

use std::path::{Path, PathBuf};
use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, features};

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

fn base(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsws_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn crate_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("src/util.rs"), "pub fn hello() {}\n").unwrap();
    dir
}

fn plain_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    dir
}

fn top(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let tv = app[ide].explorer.unwrap();
    let items = app[tv].items();
    items
        .iter_depth_first()
        .filter(|(n, _)| items.get(*n).unwrap().parent().is_none())
        .map(|(n, _)| items.get(n).unwrap().text.clone())
        .collect()
}

fn roots(app: &App, ide: Handle<Ide>) -> Vec<PathBuf> {
    app[ide].roots().iter().map(|r| r.path.clone()).collect()
}

fn reap() {
    final_forge::lsp::reap_servers(Duration::from_secs(5));
}

#[test]
fn a_workspace_file_opens_its_folders_and_saves_back() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("file");
    let (a, c, notes) = (
        crate_dir(&b, "alpha"),
        crate_dir(&b, "beta"),
        plain_dir(&b, "notes"),
    );
    let file = b.join("team.code-workspace");
    std::fs::write(&file, r#"{
        // VS Code wrote this
        "folders": [ { "path": "alpha", "name": "Alpha" }, { "path": "beta" }, { "path": "notes" }, ],
        "settings": { "editor.tabSize": 2 },
        "finalForge": { "version": 1, "active": "beta" },
    }"#)
    .unwrap();
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_workspace_file(app, &file))
    );
    assert_eq!(roots(&app, ide), [a.clone(), c.clone(), notes.clone()]);
    assert_eq!(
        app[ide].project_root(),
        Some(c.as_path()),
        "the active root is the project"
    );
    assert_eq!(top(&app, ide), ["Alpha", "beta", "notes"]);
    assert_eq!(app[ide].workspace().file.as_deref(), Some(file.as_path()));
    assert!(app[ide].recent_workspaces().contains(&file));

    // Another folder joins; the file is saved under a new name and reads back the same.
    let extra = plain_dir(&b, "docs");
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &extra))
    );
    let copy = b.join("sub").join("copy");
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.save_workspace_as(app, &copy))
    );
    let saved = b.join("sub").join("copy.code-workspace");
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(
        text.contains("\"../alpha\"")
            && text.contains("\"../docs\"")
            && text.contains("\"name\": \"Alpha\""),
        "{text}"
    );
    assert!(
        text.contains("editor.tabSize"),
        "VS Code's settings are kept: {text}"
    );
    let (mut app2, ide2) = self::ide();
    assert_eq!(
        Some(true),
        app2.with_taken_as::<Ide, _>(ide2, |app, i| i.open_workspace_file(app, &saved))
    );
    assert_eq!(roots(&app2, ide2), [a, c.clone(), notes, extra]);
    assert_eq!(app2[ide2].project_root(), Some(c.as_path()));
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    app2.with_taken_as::<Ide, _>(ide2, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_bad_or_empty_workspace_leaves_the_window_as_it_was() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("bad");
    let a = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    let bad = b.join("bad.code-workspace");
    std::fs::write(&bad, "this is not json").unwrap();
    assert_eq!(
        Some(false),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_workspace_file(app, &bad))
    );
    assert!(
        app[ide]
            .last_message
            .starts_with("Could not open the workspace"),
        "{}",
        app[ide].last_message
    );
    let gone = b.join("gone.code-workspace");
    std::fs::write(&gone, r#"{"folders":[{"path":"nowhere"}]}"#).unwrap();
    assert_eq!(
        Some(false),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_workspace_file(app, &gone))
    );
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert_eq!(roots(&app, ide), [a]);
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn folders_are_removed_the_active_one_hands_over_to_its_neighbor() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("remove");
    let (a, c, d) = (
        crate_dir(&b, "alpha"),
        crate_dir(&b, "beta"),
        plain_dir(&b, "docs"),
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    for x in [&c, &d] {
        assert_eq!(
            Some(true),
            app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, x))
        );
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/util.rs"), None));
    assert_eq!(
        app[ide].project_root(),
        Some(c.as_path()),
        "the tab's root is the active one"
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, &a))
            .unwrap()
    );
    // Not the active one: its tabs close, the project stays.
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.remove_root_folder(app, &c))
    );
    assert_eq!(roots(&app, ide), [a.clone(), d.clone()]);
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert!(app[ide].doc_index(&c.join("src/util.rs")).is_none());
    assert!(c.is_dir(), "the files stay on disk");
    // The active one: the next root becomes the project; the other root's tab stays open.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &d.join("notes.txt"), None));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, &a))
            .unwrap()
    );
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.remove_root_folder(app, &a))
    );
    assert_eq!(roots(&app, ide), std::slice::from_ref(&d));
    assert_eq!(app[ide].project_root(), Some(d.as_path()));
    assert!(app[ide].doc_index(&d.join("notes.txt")).is_some());
    // The last one closes the project.
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.remove_root_folder(app, &d))
    );
    assert!(app[ide].project_root().is_none() && app[ide].roots().is_empty());
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn open_project_and_close_workspace_make_it_a_single_root_window_again() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("single");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
    );
    assert!(app[ide].workspace().is_multi());
    // Open Project of another folder replaces the whole workspace.
    let d = crate_dir(&b, "gamma");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &d))
            .unwrap()
    );
    assert_eq!(roots(&app, ide), [d]);
    assert!(app[ide].workspace().implicit);
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Workspace.Close")))
    });
    assert!(app[ide].roots().is_empty() && app[ide].project_root().is_none());
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn recent_workspaces_are_listed_and_reopen_the_folders() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("recent");
    let settings = b.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
    );
    let file = b.join("w.code-workspace");
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.save_workspace_as(app, &file))
    );
    assert_eq!(app[ide].recent_workspaces(), std::slice::from_ref(&file));
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("recent_ws=")
    );
    // Another project, then back through Reopen.
    let d = crate_dir(&b, "gamma");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &d))
            .unwrap()
    );
    assert!(!app[ide].workspace().is_multi());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reopen(app, &file));
    assert_eq!(roots(&app, ide), [a, c]);
    // A workspace file that has gone drops out of the list.
    std::fs::remove_file(&file).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reopen(app, &file));
    assert!(app[ide].recent_workspaces().is_empty());
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn the_next_start_brings_back_the_workspace_and_the_tabs_of_every_root() {
    final_forge::register_languages();
    let b = base("restore");
    let settings = b.join("settings.txt");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    let file = b.join("w.code-workspace");
    {
        let (mut app, ide) = self::ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
                .unwrap()
        );
        assert_eq!(
            Some(true),
            app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
        );
        assert_eq!(
            Some(true),
            app.with_taken_as::<Ide, _>(ide, |app, i| i.save_workspace_as(app, &file))
        );
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/util.rs"), None));
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a.join("src/util.rs"), None));
        app.pump(3);
        reap();
    }
    let (mut app, ide) = self::ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.restore_session(app))
    );
    assert_eq!(roots(&app, ide), [a.clone(), c.clone()]);
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert!(
        app[ide].doc_index(&a.join("src/util.rs")).is_some()
            && app[ide].doc_index(&c.join("src/util.rs")).is_some(),
        "tabs of both roots: {:?}",
        app[ide]
            .docs
            .iter()
            .map(|d| d.path.clone())
            .collect::<Vec<_>>()
    );
    reap();

    // An unsaved workspace comes back too; a single project after it forgets the workspace.
    let (mut app, ide) = self::ide();
    let settings2 = b.join("settings2.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings2.clone()));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
    );
    let (mut app2, ide2) = self::ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, settings2.clone()));
    assert_eq!(
        Some(true),
        app2.with_taken_as::<Ide, _>(ide2, |app, i| i.restore_session(app))
    );
    assert_eq!(roots(&app2, ide2), [a.clone(), c.clone()]);
    assert!(app2[ide2].workspace().file.is_none());
    let (mut app3, ide3) = self::ide();
    app3.with_taken_as::<Ide, _>(ide3, |app, i| i.use_settings_file(app, settings2.clone()));
    assert!(
        app3.with_taken_as::<Ide, _>(ide3, |app, i| i.open_project_dir(app, &c))
            .unwrap()
    );
    let (mut app4, ide4) = self::ide();
    app4.with_taken_as::<Ide, _>(ide4, |app, i| i.use_settings_file(app, settings2.clone()));
    assert_eq!(
        Some(true),
        app4.with_taken_as::<Ide, _>(ide4, |app, i| i.restore_session(app))
    );
    assert_eq!(roots(&app4, ide4), [c], "a single project again");
    reap();
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    app2.with_taken_as::<Ide, _>(ide2, |app, ide| ide.set_project_root(app, None));
    app3.with_taken_as::<Ide, _>(ide3, |app, ide| ide.set_project_root(app, None));
    app4.with_taken_as::<Ide, _>(ide4, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_workspace_file_can_set_tab_width_and_format_on_save_per_root() {
    final_forge::register_languages();
    let (mut app, ide) = self::ide();
    let b = base("settings");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    let file = b.join("s.code-workspace");
    std::fs::write(&file, r#"{
        "folders": [ { "path": "alpha" }, { "path": "beta" } ],
        "settings": { "editor.tabSize": 2 },
        "rustStudio": { "roots": { "beta": { "settings": { "editor.tabSize": 8, "editor.formatOnSave": true } } } }
    }"#)
    .unwrap();
    assert_eq!(
        Some(true),
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_workspace_file(app, &file))
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a.join("src/util.rs"), None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/util.rs"), None));
    let width =
        |app: &App, p: &Path| app[app[ide].docs[app[ide].doc_index(p).unwrap()].editor].tab_width();
    assert_eq!(
        width(&app, &a.join("src/util.rs")),
        2,
        "the workspace's setting"
    );
    assert_eq!(
        width(&app, &c.join("src/util.rs")),
        8,
        "the root's own setting wins"
    );
    assert_eq!(
        app[ide].root_setting(&c.join("src/util.rs"), "editor.formatOnSave"),
        Some(&serde_json::json!(true))
    );
    assert_eq!(
        app[ide].root_setting(&a.join("src/util.rs"), "editor.formatOnSave"),
        None
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    reap();
    let _ = std::fs::remove_dir_all(&b);
}
