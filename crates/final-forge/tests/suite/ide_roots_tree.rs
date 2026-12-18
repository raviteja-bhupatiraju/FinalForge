//! The Projects tree of a window with several roots (docs/multi-root-design.md, step 3 of the order): one
//! top-level node per root, the single-root tree untouched.

use std::path::PathBuf;
use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, features};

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
        .join(format!("rs_rootstree_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn crate_dir(parent: &std::path::Path, name: &str) -> PathBuf {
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

/// (depth, text) of every node.
fn rows(app: &App, ide: Handle<Ide>) -> Vec<(usize, String)> {
    let tv = app[ide].explorer.unwrap();
    let items = app[tv].items();
    items
        .iter_depth_first()
        .map(|(n, _)| {
            let mut depth = 0;
            let mut p = items.get(n).unwrap().parent();
            while let Some(x) = p {
                depth += 1;
                p = items.get(x).unwrap().parent();
            }
            (depth, items.get(n).unwrap().text.clone())
        })
        .collect()
}

#[test]
fn two_roots_show_as_two_top_level_nodes_and_one_root_as_it_always_did() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("two");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    let single = rows(&app, ide);
    assert_eq!(
        single[0],
        (0, "ALPHA".to_string()),
        "one root: the capitalized project node"
    );

    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap(),
        "not twice"
    );
    let multi = rows(&app, ide);
    let top: Vec<&str> = multi
        .iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t.as_str())
        .collect();
    assert_eq!(
        top,
        ["alpha", "beta"],
        "a node per root, named as the roots are"
    );
    assert!(multi.contains(&(1, "src".to_string())) && multi.contains(&(2, "main.rs".to_string())));
    assert_eq!(
        multi.iter().filter(|(_, t)| t == "src").count(),
        2,
        "each root has its own src"
    );
    // The active root is still the first project; the model has both.
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert_eq!(
        app[ide]
            .roots()
            .iter()
            .map(|r| r.path.clone())
            .collect::<Vec<_>>(),
        [a.clone(), c.clone()]
    );
    assert!(app[ide].workspace().is_multi() && !app[ide].workspace().implicit);

    // A file of the second root opens from the tree.
    let tv = app[ide].explorer.unwrap();
    let util = app[tv]
        .items()
        .iter_depth_first()
        .filter(|(n, _)| app[tv].items().get(*n).unwrap().text == "util.rs")
        .map(|(n, _)| n)
        .last()
        .unwrap();
    app[tv].set_selected(Some(util));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.explorer_open(app));
    assert!(
        app[ide].doc_index(&c.join("src/util.rs")).is_some(),
        "{}",
        app[ide].last_message
    );
    assert_eq!(
        app[ide]
            .root_of(&c.join("src/util.rs"))
            .map(|r| r.display_name())
            .as_deref(),
        Some("beta")
    );

    // A root node is not renamed or deleted from the tree.
    let beta = app[tv].items().find("beta").unwrap();
    app[tv].set_selected(Some(beta));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.explorer_rename(app));
    assert!(
        app[ide].last_message.starts_with("Select a file or folder"),
        "{}",
        app[ide].last_message
    );
    assert!(c.is_dir());

    // Opening a project again is a single-root window again.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &c))
            .unwrap()
    );
    let again = rows(&app, ide);
    assert_eq!(again[0], (0, "BETA".to_string()));
    assert_eq!(again.iter().filter(|(d, _)| *d == 0).count(), 1);
    assert!(!app[ide].workspace().is_multi());
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_window_without_a_project_takes_the_first_added_folder_as_its_project() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("first");
    let a = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &a))
            .unwrap()
    );
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert_eq!(rows(&app, ide)[0], (0, "ALPHA".to_string()));
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &b.join("nothing")))
            .unwrap(),
        "not a folder"
    );
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn paths_are_qualified_with_the_root_name_only_with_two_roots() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("qual");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert_eq!(
        app[ide].root_qualified(&a.join("src/main.rs")),
        None,
        "one root: the project-relative path as ever"
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    assert_eq!(
        app[ide].root_qualified(&c.join("src/util.rs")).as_deref(),
        Some("beta/src/util.rs")
    );
    assert_eq!(
        app[ide].root_qualified(&a.join("src/main.rs")).as_deref(),
        Some("alpha/src/main.rs")
    );
    assert_eq!(
        app[ide].root_qualified(&b.join("loose.txt")),
        None,
        "outside every root"
    );
    assert_eq!(
        app[ide].resolve_qualified("beta/src/util.rs"),
        Some(c.join("src/util.rs"))
    );
    assert_eq!(app[ide].resolve_qualified("nobody/x.rs"), None);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}
