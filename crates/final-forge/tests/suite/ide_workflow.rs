//! Run configurations, tasks, Clippy, dependencies and docs
//! (`features/{runcfg,lint,deps}.rs`, `workflow/`) on real cargo
//! projects: F9 runs the active configuration (arguments, environment,
//! working folder, an example), a task's compiler messages reach
//! Problems, Clippy's warnings and fixes, Shift+F1's page.  crates.io
//! lookups run only when it can be reached.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::lint::LintFeature;
use final_forge::designer::ide::features::runcfg::RunConfigFeature;
use final_forge::designer::ide::features::{self, IdeEvent};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::workflow::runconfig::{RunConfig, RunConfigs};
use final_forge::workflow::tasks::Task;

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

fn project(tag: &str, main: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_workflow_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"wf_{tag}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\nloud = []\n\n[workspace]\n")).unwrap();
    std::fs::write(dir.join("src/main.rs"), main).unwrap();
    dir
}

/// Pumps until `done` holds (or panics after `secs`).
fn wait(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    done: impl Fn(&App, Handle<Ide>) -> bool,
) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(app, ide) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}; status: {:?}; output: {:?}",
            app[ide].last_message,
            output(app, ide)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn output(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide]
        .output
        .map(|o| app[o].items().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn run(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
}

fn ext(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

const MAIN: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap();
    println!("args={}", args.join("|"));
    println!("env={}", std::env::var("WF_GREETING").unwrap_or_default());
    println!("cwd={}", cwd.file_name().unwrap().to_string_lossy());
    println!("loud={}", cfg!(feature = "loud"));
}
"#;

#[test]
#[ignore = "external: cargo"]
fn f9_runs_the_active_configuration() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = project("run", MAIN);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("examples")).unwrap();
    std::fs::write(
        dir.join("examples/demo.rs"),
        "fn main() { println!(\"demo example ran\"); }\n",
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    // The example is discovered; nothing is active yet.
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert!(
        f.configs.by_name("example: demo").is_some(),
        "{:?}",
        f.configs
    );
    assert!(app[ide].active_run_config().is_none());

    // A configuration, saved in the project and made active.
    let mut c = RunConfig::new("greet");
    c.args = "one \"two words\"".into();
    c.env = vec![("WF_GREETING".into(), "hello".into())];
    c.cwd = "data".into();
    c.features = "loud".into();
    final_forge::workflow::runconfig::save(
        &dir,
        &RunConfigs {
            configs: vec![c],
            active: String::new(),
            ..Default::default()
        },
    )
    .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<RunConfigFeature, _>(app, |f, ide, app| {
            f.reload(ide, app);
            f.set_active(ide, app, "greet");
        })
    });
    assert_eq!(app[ide].active_run_config().unwrap().name, "greet");
    let launch = app[ide].active_launch(&dir).unwrap();
    assert_eq!(launch.args, ["one", "two words"]);
    assert_eq!(launch.cwd, dir.join("data"));

    // F9: Run's build, then the configuration's (features), then the program.
    run(&mut app, ide, IdeCommand::RunApp);
    wait(&mut app, ide, 600, "the configuration's run", |app, i| {
        output(app, i).iter().any(|l| l.starts_with("loud="))
    });
    let out = output(&app, ide).join("\n");
    assert!(out.contains("args=one|two words"), "{out}");
    assert!(out.contains("env=hello"), "{out}");
    assert!(out.contains("cwd=data"), "{out}");
    assert!(out.contains("loud=true"), "{out}");
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert_eq!(f.launches.len(), 1, "one launch, not Run's own too");

    // The example's configuration builds and runs the example.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<RunConfigFeature, _>(app, |f, ide, app| {
            f.set_active(ide, app, "example: demo")
        })
    });
    run(&mut app, ide, ext("Run.RunConfiguration"));
    wait(&mut app, ide, 600, "the example", |app, i| {
        output(app, i)
            .iter()
            .any(|l| l.contains("demo example ran"))
    });

    // Back to the default: F9 runs the project as it is.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<RunConfigFeature, _>(app, |f, ide, app| f.set_active(ide, app, ""))
    });
    assert!(app[ide].active_run_config().is_none());
    wait(&mut app, ide, 60, "the example to end", |app, i| {
        !app[i].building
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: cargo"]
fn a_task_puts_its_compiler_messages_in_problems() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = project("task", "fn main() {\n    let x: i32 = \"text\";\n}\n");
    std::fs::create_dir_all(dir.join(".cargo")).unwrap();
    std::fs::write(dir.join(".cargo/config.toml"), "[alias]\nck = \"check\"\n").unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let tasks: Vec<Task> = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.with_feature::<RunConfigFeature, _>(app, |f, ide, _| f.tasks(ide))
        })
        .flatten()
        .unwrap();
    let alias = tasks
        .iter()
        .find(|t| t.label == "cargo ck")
        .cloned()
        .expect("the alias is a task");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<RunConfigFeature, _>(app, |f, ide, app| f.run_task(ide, app, alias))
    });
    assert!(app[ide].building);
    wait(&mut app, ide, 600, "the task", |app, i| !app[i].building);
    let rows = app[ide].problem_rows(&app).join("\n");
    assert!(rows.contains("E0308") && rows.contains("main.rs"), "{rows}");
    assert!(
        app[ide].last_message.contains("Task cargo ck failed"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: cargo clippy"]
fn clippy_warnings_reach_problems_and_its_fixes_apply_in_the_editor() {
    let has_clippy = std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .args(["clippy", "--version"])
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(has_clippy, "cargo clippy is not installed");
    let (mut app, ide) = ide();
    let dir = project(
        "clippy",
        "fn answer() -> i32 {\n    return 42;\n}\n\nfn main() {\n    println!(\"{}\", answer());\n}\n",
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    run(&mut app, ide, ext("Lint.RunClippy"));
    wait(&mut app, ide, 600, "clippy", |app, i| !app[i].building);
    let rows = app[ide].problem_rows(&app).join("\n");
    assert!(rows.contains("clippy::needless_return"), "{rows}");
    let main = dir.join("src/main.rs");
    assert_eq!(
        app[ide]
            .feature::<LintFeature>()
            .unwrap()
            .fixes_for(&main)
            .len(),
        1
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    run(&mut app, ide, ext("Lint.FixFile"));
    let e = app[ide].editor_of(&main).unwrap();
    assert!(
        app[e].text().contains("fn answer() -> i32 {\n    42\n}"),
        "{}",
        app[e].text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shift_f1_opens_the_symbols_docs() {
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("rs_workflow_docs_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lib.rs");
    std::fs::write(
        &file,
        "use serde::{Deserialize, Serialize};\n\n#[derive(Serialize)]\nstruct S;\n",
    )
    .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<LintFeature, _>(app, |f, _, _| f.no_browser = true);
        i.open_file(app, &file, Some(ccl::extra::TextPos::new(2, 12)));
    });
    run(&mut app, ide, ext("Docs.Symbol"));
    wait(&mut app, ide, 10, "the page", |app, i| {
        app[i]
            .feature::<LintFeature>()
            .is_some_and(|f| !f.opened.is_empty())
    });
    let opened = app[ide].feature::<LintFeature>().unwrap().opened.clone();
    assert_eq!(
        opened,
        ["https://docs.rs/serde/latest/serde/?search=Serialize"]
    );
    run(&mut app, ide, ext("Docs.Std"));
    assert_eq!(
        app[ide]
            .feature::<LintFeature>()
            .unwrap()
            .opened
            .last()
            .unwrap(),
        "rustup doc --std"
    );
    // Zig: a name the file binds into `std` is the docs' qualified name
    // (the release of the Zig in use, `master` without one).
    let zig = dir.join("main.zig");
    std::fs::write(&zig, "const std = @import(\"std\");\nconst mem = std.mem;\ntest {\n    _ = mem.eql(u8, \"a\", \"b\");\n}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &zig, Some(ccl::extra::TextPos::new(3, 13)))
    });
    run(&mut app, ide, ext("Docs.Symbol"));
    let last = app[ide]
        .feature::<LintFeature>()
        .unwrap()
        .opened
        .last()
        .unwrap()
        .clone();
    assert!(
        last.starts_with("https://ziglang.org/documentation/")
            && last.ends_with("/std/#std.mem.eql"),
        "{last}"
    );
    // Nim: the symbol's page once nimlangserver says where it is, else Nim's index.
    let nim = dir.join("a.nim");
    std::fs::write(&nim, "import std/strutils\necho \"a,b\".split(',')\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &nim, Some(ccl::extra::TextPos::new(1, 13)))
    });
    let before = app[ide].feature::<LintFeature>().unwrap().opened.len();
    run(&mut app, ide, ext("Docs.Symbol"));
    wait(&mut app, ide, 10, "the Nim page", |app, i| {
        app[i]
            .feature::<LintFeature>()
            .is_some_and(|f| f.opened.len() > before)
    });
    let last = app[ide]
        .feature::<LintFeature>()
        .unwrap()
        .opened
        .last()
        .unwrap()
        .clone();
    assert!(
        last == "https://nim-lang.org/docs/theindex.html#split"
            || last.starts_with("https://nim-lang.org/docs/strutils.html#split"),
        "{last}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_command_is_in_a_menu_with_its_key_and_clippy_on_save_is_an_option() {
    let (mut app, ide) = ide();
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for n in [
        "Run: Run Active Configuration",
        "Run: Select Run Configuration",
        "Run: Edit Configurations",
        "Run: Run Task",
        "Run: Configure Tasks",
        "Project: Run Clippy",
        "Project: Apply Clippy Fixes in File",
        "Project: Manage Dependencies",
        "Help: Documentation for Symbol",
        "Help: Project Documentation (cargo doc)",
    ] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
    for (id, key) in [
        ("Run.RunTask", "Shift+Ctrl+B"),
        ("Run.SelectConfiguration", "Shift+Alt+F10"),
        ("Lint.RunClippy", "Shift+Alt+C"),
        ("Deps.Manage", "Shift+Alt+D"),
        ("Docs.Symbol", "Shift+F2"),
    ] {
        assert_eq!(
            app[ide].shortcut_of(ext(id)),
            ShortCut::parse(key).unwrap(),
            "{id}"
        );
    }
    // The status bar's box: the default run and the way to the editor.
    // Without a project there is nothing to run.
    run(&mut app, ide, ext("Run.EditConfigurations"));
    assert!(
        app[ide].last_message.contains("open or create one first"),
        "{}",
        app[ide].last_message
    );
    // Tools > Options > Rust: Clippy on save sets rust-analyzer's check command.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "rust.clippy_on_save", "true");
        i.set_feature_setting(app, "rust.clippy_args", "-W clippy::pedantic");
        i.feature_event(app, &IdeEvent::SettingsChanged);
    });
    let s = final_forge::lang::rust::analyzer_settings();
    assert_eq!(s.configuration["check"]["command"], "clippy");
    assert_eq!(
        s.configuration["check"]["extraArgs"],
        serde_json::json!(["--", "-W", "clippy::pedantic"])
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "rust.clippy_on_save", "");
        i.set_feature_setting(app, "rust.clippy_args", "");
        i.feature_event(app, &IdeEvent::SettingsChanged);
    });
    assert_eq!(
        final_forge::lang::rust::analyzer_settings().configuration["check"]["command"],
        "check"
    );
}

#[test]
#[ignore = "external: network (crates.io)"]
fn crates_io_lookups_when_online() {
    let versions =
        final_forge::workflow::deps::fetch_versions("serde").expect("crates.io is reachable");
    let newest = final_forge::workflow::deps::newest(&versions).unwrap();
    assert!(final_forge::workflow::deps::version_key(&newest.version).0 >= vec![1, 0, 0]);
    assert!(
        newest.features.iter().any(|f| f == "derive"),
        "{:?}",
        newest.features
    );
    if let Some(body) =
        final_forge::workflow::http_get(&final_forge::workflow::deps::search_url("serde"))
    {
        let hits = final_forge::workflow::deps::parse_search(&body);
        assert!(
            hits.iter()
                .any(|h| h.name == "serde" && h.downloads > 1_000_000)
        );
    }
}

#[allow(dead_code)]
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .replace('\\', "/")
        .eq_ignore_ascii_case(&b.to_string_lossy().replace('\\', "/"))
}
