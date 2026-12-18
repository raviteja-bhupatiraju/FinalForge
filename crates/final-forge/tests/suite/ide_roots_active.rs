//! The active root of a workspace follows the active tab and the Projects tree, and switching it closes nothing
//! (docs/multi-root-design.md, step 5 of the order).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::comctrls::StatusBar;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::{self, with_feature};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::designer::workspace::same_path;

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
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    assert!(ok);
    dir
}

fn repo_is(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let repo = with_feature::<ScmFeature, _>(app, ide.id(), |s, _, _| s.repo.clone()).unwrap();
        if repo.as_deref().is_some_and(|r| same_path(r, dir)) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the repository of {} never showed (now {repo:?})",
            dir.display()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn root_panel(app: &App, ide: Handle<Ide>) -> String {
    let status: Handle<StatusBar> = app[ide].status.unwrap();
    let i = app[status]
        .panel_by_id("workspace.root")
        .expect("the root panel exists");
    app[status].panels().get(i).unwrap().text.clone()
}

#[test]
fn the_active_root_follows_the_tab_and_nothing_closes() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsact_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert_eq!(root_panel(&app, ide), "", "one root: no root indicator");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    assert_eq!(root_panel(&app, ide), "alpha");
    repo_is(&mut app, ide, &a);

    // A tab of the second root: it becomes the active root; the first root's tab stays open.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &c.join("src/util.rs"), None));
    assert_eq!(
        app[ide].project_root(),
        Some(c.as_path()),
        "{}",
        app[ide].last_message
    );
    assert_eq!(
        app[ide].active_root().map(|r| r.display_name()).as_deref(),
        Some("beta")
    );
    assert!(
        app[ide].doc_index(&a.join("src/main.rs")).is_some(),
        "the first root's tab did not close"
    );
    assert_eq!(root_panel(&app, ide), "beta");
    assert_eq!(app[ide].roots().len(), 2);
    repo_is(&mut app, ide, &c);

    // Back to a tab of the first.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &a.join("src/main.rs"), None));
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert_eq!(root_panel(&app, ide), "alpha");
    repo_is(&mut app, ide, &a);

    // The Projects tree: a click in the other root's node.
    let tv = app[ide].explorer.unwrap();
    let beta = app[tv].items().find("beta").unwrap();
    app[tv].set_selected(Some(beta));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.explorer_preview(app));
    assert_eq!(app[ide].project_root(), Some(c.as_path()));

    // The command and a file outside every root.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, &a))
            .unwrap()
    );
    assert_eq!(app[ide].project_root(), Some(a.as_path()));
    assert!(
        !app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, &b))
            .unwrap(),
        "not a root"
    );
    let outside = b.join("loose.txt");
    std::fs::write(&outside, "x").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &outside, None));
    assert_eq!(
        app[ide].project_root(),
        Some(a.as_path()),
        "a file in no root keeps the active root"
    );

    // One root again: the indicator goes.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Workspace.RemoveFolder")))
    });
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.remove_root_folder(app, &c))
            .unwrap()
    );
    assert_eq!(root_panel(&app, ide), "");
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn each_root_keeps_its_own_run_configurations() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::runcfg::RunConfigFeature;
    let (mut app, ide) = ide();
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsrun_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    // Saved configurations, one in each root's own file.
    for (dir, name) in [(&a, "serve alpha"), (&c, "serve beta")] {
        std::fs::create_dir_all(dir.join(".rust-studio")).unwrap();
        std::fs::write(
            dir.join(".rust-studio/run.toml"),
            format!("[[configuration]]\nname = \"{name}\"\n"),
        )
        .unwrap();
    }
    let names = |app: &mut App| {
        with_feature::<RunConfigFeature, _>(app, ide.id(), |f, _, _| {
            f.configs
                .configs
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.add_root_folder(app, &c))
            .unwrap()
    );
    assert!(
        names(&mut app).iter().any(|n| n == "serve alpha")
            && !names(&mut app).iter().any(|n| n == "serve beta"),
        "{:?}",
        names(&mut app)
    );
    // The active root changes: the list is the other root's (nothing closed, nothing lost).
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_active_root(app, &c))
            .unwrap()
    );
    assert!(
        names(&mut app).iter().any(|n| n == "serve beta")
            && !names(&mut app).iter().any(|n| n == "serve alpha"),
        "{:?}",
        names(&mut app)
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn an_editor_closed_in_one_root_comes_back_from_another() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_rootsclosed_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&b);
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    let util = a.join("src/util.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &a));
        assert!(i.add_root_folder(app, &c));
        i.open_file(app, &util, None);
        let d = i.doc_index(&util).unwrap();
        i.close_doc(app, d, false);
        i.open_file(app, &c.join("src/util.rs"), None);
        assert_eq!(i.project_root(), Some(c.as_path()));
        i.execute(app, IdeCommand::Ext(ExtCommand("Files.ReopenClosed")));
        assert!(i.doc_index(&util).is_some(), "{}", i.last_message);
    });
    let _ = std::fs::remove_dir_all(&b);
}
