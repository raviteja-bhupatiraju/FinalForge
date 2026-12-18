//! The single-root IDE (docs/multi-root-design.md): `Ide::project_root` after opening a project, the
//! Projects tree and Quick Open file list, the language server panel, the build configuration, the source
//! control repository, the recent list, session restore, MCP `list_files` / `get_ide_state` and the paths
//! Problems shows. A window with one root behaves as it always did.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::{self, with_feature};
use final_forge::designer::ide::tools::ToolReply;
use final_forge::designer::workspace;
use serde_json::{Value, json};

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
    // Not under the system's temporary folder: it may sit inside a repository.
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_roots_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small Cargo crate: two sources, a README, an ignored `target` folder.
fn crate_dir(parent: &Path, name: &str) -> PathBuf {
    let dir = parent.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "mod util;\nfn main() { util::hello(); }\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/util.rs"), "pub fn hello() {}\n").unwrap();
    std::fs::write(dir.join("README.md"), "# demo\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
    std::fs::write(dir.join("target/junk.txt"), "x").unwrap();
    dir
}

fn rel_files(root: &Path, files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|f| workspace::relative(root, f).replace('\\', "/"))
        .collect()
}

fn call(app: &mut App, ide: Handle<Ide>, name: &str, args: Value) -> Result<String, String> {
    let out = Arc::new(Mutex::new(None));
    let o = out.clone();
    let reply: ToolReply = Box::new(move |_, r| *o.lock().unwrap() = Some(r));
    let name = name.to_string();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.call_tool_guarded(
            app,
            final_forge::designer::ide::features::assistant::Caller::Mcp,
            &name,
            &args,
            reply,
        )
    });
    let t0 = Instant::now();
    while out.lock().unwrap().is_none() && t0.elapsed() < Duration::from_secs(20) {
        app.pump(1);
    }
    out.lock().unwrap().take().expect("the tool answered")
}

#[test]
fn opening_a_project_makes_it_the_project_root() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert_eq!(app[ide].project_root(), None, "nothing is open at first");
    let b = base("root");
    let dir = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert_eq!(app[ide].project_root(), Some(dir.as_path()));
    // The main file opens (a project without a form).
    assert!(app[ide].doc_index(&dir.join("src/main.rs")).is_some());
    // The Projects tree: one root node (the folder name in capitals) holding the entries.
    let tv = app[ide].explorer.unwrap();
    let names: Vec<String> = app[tv]
        .items()
        .iter_depth_first()
        .map(|(n, _)| app[tv].items().get(n).unwrap().text.clone())
        .collect();
    assert_eq!(names[0], "ALPHA");
    assert_eq!(names[1], "src");
    assert_eq!(
        app[tv]
            .items()
            .iter_depth_first()
            .filter(|(n, _)| app[tv].items().get(*n).unwrap().parent().is_none())
            .count(),
        1,
        "a single top-level node"
    );
    // A second project replaces the first: one root at a time.
    let other = crate_dir(&b, "beta");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &other))
            .unwrap()
    );
    assert_eq!(app[ide].project_root(), Some(other.as_path()));
    assert!(
        app[ide].doc_index(&dir.join("src/main.rs")).is_none(),
        "the old project's tabs closed"
    );
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn the_project_tree_and_quick_open_list_the_root_relative_files() {
    final_forge::register_languages();
    let b = base("tree");
    let dir = crate_dir(&b, "alpha");
    let files = workspace::project_files(&dir);
    let rel = rel_files(&dir, &files);
    assert!(
        rel.contains(&"src/main.rs".to_string())
            && rel.contains(&"src/util.rs".to_string())
            && rel.contains(&"README.md".to_string()),
        "{rel:?}"
    );
    assert!(
        !rel.iter().any(|f| f.starts_with("target/")),
        "build output is left out: {rel:?}"
    );
    // The tree: top-level entries are relative to the root, folders before files.
    let tree = workspace::project_tree(&dir);
    let top: Vec<(&str, bool)> = tree
        .iter()
        .filter(|e| e.depth == 0)
        .map(|e| (e.name.as_str(), e.is_dir))
        .collect();
    assert!(
        top.contains(&("src", true))
            && top.contains(&("README.md", false))
            && top.contains(&("Cargo.toml", false)),
        "{top:?}"
    );
    assert!(!top.iter().any(|(n, _)| *n == "target"), "{top:?}");
    // Quick Open: the index of the root, ranked by the fuzzy matcher.
    let indexed = final_forge::perf::index::files(&dir);
    assert_eq!(rel_files(&dir, &indexed), rel);
    let ranked = workspace::fuzzy_rank("utl", &rel, true);
    assert_eq!(rel[ranked[0].0], "src/util.rs");
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_cargo_project_gets_the_rust_analyzer_panel_and_a_bare_folder_does_not() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("lsp");
    let dir = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let status = app[ide].status.unwrap();
    let panel = app[ide].lsp_status_panel();
    let text = app[status].panels().get(panel).unwrap().text.clone();
    assert!(
        text.starts_with("rust-analyzer"),
        "the Rust session is the project's: {text:?}"
    );
    // A folder without a manifest: no language server, and it says so.
    let bare = b.join("notes");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::write(bare.join("a.txt"), "x").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(bare.clone())));
    let text = app[status]
        .panels()
        .get(app[ide].lsp_status_panel())
        .unwrap()
        .text
        .clone();
    assert_eq!(text, "No Cargo.toml: no rust-analyzer");
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn the_build_configuration_is_debug_by_default() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("cfg");
    let dir = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert_eq!(app[ide].build_profile(), "dev");
    let config = app[ide].build_config.unwrap();
    assert_eq!(app[config].text(), "Debug");
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn source_control_follows_the_one_project() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("scm");
    let dir = crate_dir(&b, "alpha");
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let repo =
            with_feature::<ScmFeature, _>(&mut app, ide.id(), |s, _, _| s.repo.clone()).unwrap();
        if let Some(r) = repo {
            assert!(workspace::same_path(&r, &dir), "{r:?}");
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "no repository found"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    // Another project: the pane follows it (no repository there).
    let plain = base("scm2").join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(plain.clone())));
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let repo =
            with_feature::<ScmFeature, _>(&mut app, ide.id(), |s, _, _| s.repo.clone()).unwrap();
        if repo.is_none() {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the old repository stayed"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
    let _ = std::fs::remove_dir_all(plain.parent().unwrap());
}

#[test]
fn recent_projects_and_the_session_come_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("session");
    let settings = b.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    for d in [&a, &c] {
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, d))
                .unwrap()
        );
    }
    assert_eq!(
        app[ide].recent_projects(),
        &[c.clone(), a.clone()],
        "most recent first"
    );
    let util = c.join("src/util.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &util, None));
    app.pump(3);
    final_forge::lsp::reap_servers(Duration::from_secs(5));

    let saved = std::fs::read_to_string(&settings).unwrap();
    assert!(
        saved.contains("feature.session.") && saved.contains("util.rs"),
        "the tabs are saved with the session: {saved}"
    );
    // A new window (a new run): the last project and its tabs come back.
    let (mut app2, ide2) = ide_new();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, settings.clone()));
    assert!(
        app2.with_taken_as::<Ide, _>(ide2, |app, i| i.restore_session(app))
            .unwrap()
    );
    assert_eq!(app2[ide2].project_root(), Some(c.as_path()));
    assert!(
        app2[ide2].doc_index(&c.join("src/main.rs")).is_some(),
        "the project's main file is open"
    );
    // The tabs are read before the project opens (opening it opens src/main.rs, which used to rewrite the saved
    // tabs first: a project with a main file came back with that one tab; fixed in step 3 of the roots work).
    assert!(
        app2[ide2].doc_index(&util).is_some(),
        "the tab that was open comes back"
    );
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    app2.with_taken_as::<Ide, _>(ide2, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

fn ide_new() -> (App, Handle<Ide>) {
    ide()
}

#[test]
fn mcp_lists_the_project_files_and_reports_the_project() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let b = base("mcp");
    let dir = crate_dir(&b, "alpha");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let files = call(&mut app, ide, "list_files", json!({})).unwrap();
    let lines: Vec<&str> = files.lines().collect();
    assert!(
        lines.contains(&"src/main.rs")
            && lines.contains(&"src/util.rs")
            && lines.contains(&"Cargo.toml"),
        "{files}"
    );
    assert!(!lines.iter().any(|l| l.starts_with("target/")), "{files}");
    // A sub folder: still relative to the project root.
    let sub = call(&mut app, ide, "list_files", json!({ "dir": "src" })).unwrap();
    assert_eq!(
        sub.lines().collect::<Vec<_>>(),
        vec!["src/main.rs", "src/util.rs"]
    );
    // The state names the project.
    let state = call(&mut app, ide, "get_ide_state", json!({})).unwrap();
    assert!(state.contains(&dir.display().to_string()), "{state}");
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn problems_show_paths_relative_to_the_project_root() {
    final_forge::register_languages();
    // Problems and Messages print `workspace::relative(project_root, file)`: forward slashes inside the
    // root, the whole path outside it.
    let b = base("problems");
    let dir = crate_dir(&b, "alpha");
    assert_eq!(
        workspace::relative(&dir, &dir.join("src").join("main.rs")).replace('\\', "/"),
        "src/main.rs"
    );
    let outside = b.join("other").join("x.rs");
    let shown = workspace::relative(&dir, &outside);
    assert!(
        Path::new(&shown).is_absolute() || shown.contains("other"),
        "{shown}"
    );
    let _ = std::fs::remove_dir_all(&b);
}

#[test]
fn a_single_project_is_one_implicit_root_and_the_active_one() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert!(app[ide].roots().is_empty() && app[ide].active_root().is_none());
    let b = base("one");
    let (a, c) = (crate_dir(&b, "alpha"), crate_dir(&b, "beta"));
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &a))
            .unwrap()
    );
    let roots: Vec<PathBuf> = app[ide].roots().iter().map(|r| r.path.clone()).collect();
    assert_eq!(roots, std::slice::from_ref(&a));
    assert_eq!(
        app[ide].active_root().map(|r| r.path.clone()),
        Some(a.clone())
    );
    assert_eq!(
        app[ide].active_root().map(|r| r.display_name()).as_deref(),
        Some("alpha")
    );
    assert!(
        app[ide].workspace().implicit
            && app[ide].workspace().file.is_none()
            && !app[ide].workspace().is_multi()
    );
    assert_eq!(
        app[ide]
            .root_of(&a.join("src/main.rs"))
            .map(|r| r.path.clone()),
        Some(a.clone())
    );
    assert!(app[ide].root_of(&c.join("src/main.rs")).is_none());
    // The folder path (Open Folder) and the next project replace it: still exactly one root, and it is project_root.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(c.clone())));
    assert_eq!(
        app[ide]
            .roots()
            .iter()
            .map(|r| r.path.clone())
            .collect::<Vec<_>>(),
        std::slice::from_ref(&c)
    );
    assert_eq!(
        app[ide].project_root(),
        app[ide].active_root().map(|r| r.path.as_path())
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, None));
    assert!(app[ide].roots().is_empty());
    final_forge::lsp::reap_servers(Duration::from_secs(5));
    // (Close first: a watched folder deleted under it would disturb the other tests' file index.)
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_project_root(app, None));
    let _ = std::fs::remove_dir_all(&b);
}
