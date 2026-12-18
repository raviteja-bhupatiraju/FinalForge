//! The Test Explorer (`features/test_explorer.rs`) on a real cargo
//! project: tests found in the sources at once, run with `cargo test`,
//! their results in the tree, the editor's gutter and the page's badge,
//! failures with their message and place, Run Failed, and Refresh's
//! exact list (doc tests included).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::test_explorer::TestsFeature;
use final_forge::designer::ide::features::{self, GutterGlyph};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::testing::{TestKind, TestStatus};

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

const LIB: &str = "/// Adds.
///
/// ```
/// assert_eq!(rs_te_sample::add(1, 2), 3);
/// ```
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

pub mod inner {
    #[cfg(test)]
    mod tests {
        #[test]
        fn deep() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds() {
        assert_eq!(add(2, 2), 4);
    }

    #[test]
    fn fails() {
        println!(\"some output\");
        assert_eq!(add(2, 2), 5, \"math is broken\");
    }

    #[test]
    #[ignore]
    fn ignored() {}

    #[test]
    fn panics() {
        panic!(\"boom\");
    }
}
";

fn project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_test_explorer_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"rs_te_sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), LIB).unwrap();
    std::fs::write(dir.join("tests/it.rs"), "#[test]\nfn integration_ok() {}\n").unwrap();
    dir
}

fn feature(app: &App, ide: Handle<Ide>) -> &TestsFeature {
    app[ide]
        .feature::<TestsFeature>()
        .expect("the test explorer is installed")
}

/// Pumps until `done` holds (or panics after `secs`).
fn wait(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    done: impl Fn(&TestsFeature) -> bool,
) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(feature(app, ide)) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}; log:\n{}",
            feature(app, ide).log
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn status(app: &App, ide: Handle<Ide>, id: &str) -> TestStatus {
    feature(app, ide).tree.status(id)
}

fn run(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    let before = feature(app, ide).runs_done;
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
    wait(app, ide, 600, cmd, |f| f.runs_done > before);
}

#[test]
fn tests_are_found_run_and_marked() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("run");
    let lib = dir.join("src").join("lib.rs");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // The scan finds the #[test] functions at once (no build).
    wait(&mut app, ide, 60, "the scan", |f| {
        f.tree.items.len() >= 6 && !f.is_discovering()
    });
    let f = feature(&app, ide);
    let ids: Vec<&str> = f.tree.items.iter().map(|i| i.id.as_str()).collect();
    for id in [
        "rs_te_sample/lib/tests::adds",
        "rs_te_sample/lib/tests::fails",
        "rs_te_sample/lib/inner::tests::deep",
        "rs_te_sample/test:it/integration_ok",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    let fails = f.tree.items.iter().find(|i| i.label == "fails").unwrap();
    assert_eq!((fails.line, fails.lens_line), (27, 26));
    assert!(
        f.tree
            .items
            .iter()
            .find(|i| i.label == "ignored")
            .unwrap()
            .ignored
    );
    assert_eq!(
        f.tree
            .items
            .iter()
            .find(|i| i.label == "adds")
            .unwrap()
            .groups,
        ["rs_te_sample", "lib", "tests"]
    );
    // The gutter marks every test with a Run glyph, the lens is above.
    let d = app[ide]
        .decorations_of(&app, &lib, "tests")
        .expect("lib.rs is marked");
    assert_eq!(
        d.gutter
            .iter()
            .filter(|m| m.glyph == GutterGlyph::Run)
            .count(),
        5
    );
    assert!(
        d.virtual_lines
            .iter()
            .any(|v| v.line == 26 && v.text.contains("Run Test")),
        "{:?}",
        d.virtual_lines
    );

    // Run All: cargo test.
    run(&mut app, ide, "Test.RunAll");
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/tests::adds"),
        TestStatus::Passed
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/inner::tests::deep"),
        TestStatus::Passed
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/tests::fails"),
        TestStatus::Failed
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/tests::panics"),
        TestStatus::Failed
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/tests::ignored"),
        TestStatus::Ignored
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/test:it/integration_ok"),
        TestStatus::Passed
    );
    let f = feature(&app, ide);
    // The doc test was not in the scan: the run reported it.
    let doc = f
        .tree
        .items
        .iter()
        .find(|i| i.kind == TestKind::Doc)
        .expect("the doc test is discovered by the run");
    assert_eq!(f.tree.status(&doc.id), TestStatus::Passed);
    assert_eq!(
        doc.groups[..2],
        ["rs_te_sample".to_string(), "doc tests".to_string()]
    );
    // The failure: message, output, place.
    let r = f.tree.result("rs_te_sample/lib/tests::fails").unwrap();
    assert!(
        r.message.contains("math is broken") && r.message.contains("left: 4"),
        "{}",
        r.message
    );
    assert!(r.output.contains("some output"));
    let (p, line) = r.location.clone().expect("where it failed");
    assert!(same(&p, &lib), "{}", p.display());
    assert_eq!(line, 29);
    // The tab counts the failures; the gutter shows the results.
    let page = app[ide].page("tests").unwrap();
    assert_eq!(app[page].caption(), "Test Explorer (2)");
    let d = app[ide].decorations_of(&app, &lib, "tests").unwrap();
    assert!(
        d.ghost
            .iter()
            .any(|g| g.line == 29 && g.text.contains("math is broken")),
        "{:?}",
        d.ghost
    );
    let red = d.gutter.iter().find(|m| m.line == 27).unwrap().color;
    let green = d.gutter.iter().find(|m| m.line == 22).unwrap().color;
    assert_ne!(red, green);

    // Run Failed runs only the two failures.
    run(&mut app, ide, "Test.RunFailed");
    let log = feature(&app, ide).log.clone();
    assert!(
        log.contains("--exact")
            && log.contains("tests::fails")
            && !log.contains("test tests::adds ..."),
        "{log}"
    );
    assert_eq!(
        status(&app, ide, "rs_te_sample/lib/tests::adds"),
        TestStatus::Passed,
        "results of tests not run are kept"
    );

    // Fix the failures; save re-scans; the run is green.
    let fixed = LIB
        .replace(
            "assert_eq!(add(2, 2), 5, \"math is broken\")",
            "assert_eq!(add(2, 2), 4)",
        )
        .replace("panic!(\"boom\");", "");
    std::fs::write(&lib, fixed).unwrap();
    run(&mut app, ide, "Test.RunAll");
    assert_eq!(feature(&app, ide).tree.counts().failed, 0);
    assert_eq!(app[page].caption(), "Test Explorer");

    // Refresh lists the tests exactly (cargo test -- --list).
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Test.Refresh")))
    });
    wait(&mut app, ide, 600, "the list", |f| !f.is_discovering());
    let f = feature(&app, ide);
    assert!(
        f.tree.items.iter().any(|i| i.kind == TestKind::Doc),
        "{:?}",
        f.tree.items.iter().map(|i| &i.id).collect::<Vec<_>>()
    );
    assert_eq!(
        f.tree.items.iter().filter(|i| i.file.is_some()).count(),
        f.tree.items.len(),
        "listed tests keep their places"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_project_the_explorer_says_what_to_do() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let f = feature(&app, ide);
    assert!(f.tree.items.is_empty());
    assert!(f.details_text(&app).contains("Open a project"));
    // The Test menu is there, with its keys.
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for n in [
        "Test: Run All Tests",
        "Test: Run Failed Tests",
        "Test: Run Test at Cursor",
        "View: Tool Windows: Test Explorer",
    ] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
    assert_eq!(
        app[ide]
            .shortcut_of(IdeCommand::Ext(ExtCommand("Test.RunAll")))
            .to_string(),
        "Shift+Alt+T"
    );
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
    n(a) == n(b)
}

/// FEATB-03: the code lens "Debug" builds the project, so Restricted Mode refuses it.
#[test]
fn debug_lens_is_refused_in_restricted_mode() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    let dir = project("restricted");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    wait(&mut app, ide, 60, "the source scan", |f| {
        !f.tree.items.is_empty()
    });
    assert!(!app[ide].workspace_trusted());
    let path = dir.join("src/lib.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(
            app,
            &features::IdeEvent::VirtualLineClicked {
                path: &path,
                line: 0,
                layer: features::test_explorer::LAYER,
                tag: (1 << 3) | 2,
                part: Some(1),
            },
        )
    });
    assert!(
        app[ide].last_message.contains("Restricted Mode"),
        "{}",
        app[ide].last_message
    );
    assert!(
        !feature(&app, ide).is_debugging(),
        "no build for the debugger was started"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn refresh_background_cancel_and_project_switch_release_the_listing() {
    use final_forge::designer::ide::features::bgtasks;
    use std::os::unix::fs::PermissionsExt;

    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("cancel");
    let tool = dir.join("list-driver");
    std::fs::write(&tool, "#!/bin/sh\ncase \" $* \" in *' --list '*) ;; *) exit 1;; esac\necho $$ >> listing.pids\necho 'stale_only: test'\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &dir));
        let mut paths = i.settings.tool_paths("rust");
        paths.toolchain = tool.display().to_string();
        i.settings.set_tool_paths("rust", paths);
    });
    let pids = || -> Vec<String> {
        std::fs::read_to_string(dir.join("listing.pids"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    let refresh = |app: &mut App| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand("Test.Refresh")))
        });
    };
    let alive = |pid: &str| Path::new("/proc").join(pid).exists();
    wait(&mut app, ide, 10, "source scan", |f| {
        !f.is_discovering() && !f.tree.items.is_empty()
    });
    refresh(&mut app);
    wait(&mut app, ide, 10, "first listing", |_| pids().len() == 1);
    let first = pids().remove(0);
    refresh(&mut app);
    wait(&mut app, ide, 10, "replacement listing", |_| {
        pids().len() == 2 && !alive(&first)
    });
    assert!(feature(&app, ide).is_discovering());
    let label = format!(
        "Finding tests ({})",
        app[ide].project_root.as_ref().unwrap().display()
    );
    let task = bgtasks::snapshot()
        .into_iter()
        .find(|t| t.label == label && t.cancellable)
        .unwrap();
    assert!(bgtasks::cancel(task.id));
    let second = pids().remove(1);
    wait(&mut app, ide, 10, "canceled listing", |f| {
        !f.is_discovering() && !alive(&second)
    });
    assert!(
        feature(&app, ide)
            .tree
            .items
            .iter()
            .any(|i| i.label == "adds")
    );
    assert!(
        !feature(&app, ide)
            .tree
            .items
            .iter()
            .any(|i| i.label == "stale_only")
    );
    refresh(&mut app);
    wait(&mut app, ide, 10, "last listing", |_| pids().len() == 3);
    let third = pids().remove(2);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_project(app));
    wait(&mut app, ide, 10, "close project", |f| {
        !f.is_discovering() && !alive(&third)
    });
    assert!(feature(&app, ide).tree.items.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_run_goes_on_while_another_root_is_active() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (a, b) = (project("roota"), project("rootb"));
    // Packages of their own: with a shared `CARGO_TARGET_DIR`, equal names would share one test binary.
    for (dir, name) in [(&a, "rs_te_roota"), (&b, "rs_te_rootb")] {
        let manifest = dir.join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(&manifest, text.replace("rs_te_sample", name)).unwrap();
    }
    std::fs::write(
        a.join("src/lib.rs"),
        "#[test]\nfn slow() {\n    std::thread::sleep(std::time::Duration::from_secs(2));\n}\n",
    )
    .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &a));
        assert!(i.add_root_folder(app, &b));
    });
    let has = |f: &TestsFeature, label: &str| f.tree.items.iter().any(|i| i.label == label);
    wait(&mut app, ide, 60, "the scan", |f| {
        has(f, "slow") && !f.is_discovering()
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Test.RunAll")))
    });
    assert!(feature(&app, ide).is_running());

    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &b.join("src/lib.rs"), None);
        assert_eq!(i.project_root(), Some(b.as_path()));
    });
    assert!(feature(&app, ide).is_running(), "the run was stopped");
    wait(&mut app, ide, 600, "the run", |f| f.runs_done > 0);
    let f = feature(&app, ide);
    assert!(
        has(f, "slow"),
        "its results show until something is asked of the other root"
    );
    assert_eq!(f.tree.counts().failed, 0);
    assert!(f.tree.counts().passed >= 1, "{}", f.log);

    // The next command is about the active root.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Test.RunFile")))
    });
    wait(&mut app, ide, 60, "the other root's tests", |f| {
        has(f, "adds") && !has(f, "slow")
    });
    for dir in [a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
