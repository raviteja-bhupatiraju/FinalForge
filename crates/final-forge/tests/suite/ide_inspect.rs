//! Inspections (`features/inspect.rs`): ignore a diagnostic by code, in a file or at a line, inline
//! `forge-ignore` markers, the suppressed count and toggle, restore, persistence, and the
//! cancellable whole-project analysis (trust gated, listed in Background Tasks).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::codegen::BuildMessage;
use final_forge::designer::ide::features::bgtasks;
use final_forge::designer::ide::features::inspect::{self, InspectFeature};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn new_ide() -> (App, Handle<Ide>) {
    ide()
}

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    // Never the real settings file.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "ff-inspect-settings-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = dir.join("settings.ini");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings));
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_inspect_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"inspect_demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    dir
}

fn open(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir))
            .unwrap()
    );
    app.pump(1);
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
    app.idle();
}

fn msg(file: &Path, level: &str, text: &str, line: usize) -> Option<BuildMessage> {
    Some(BuildMessage {
        level: level.into(),
        text: text.into(),
        file: Some(file.to_path_buf()),
        line,
        column: 1,
        detail: String::new(),
    })
}

fn rows(app: &App, ide: Handle<Ide>) -> String {
    app[ide].problem_rows(app).join("\n")
}

fn select(app: &mut App, ide: Handle<Ide>, text: &str) {
    let ok = app.with_taken_as::<Ide, _>(ide, |app, i| i.select_problem_row(app, text));
    assert_eq!(ok, Some(true), "no row with {text}: {}", rows(app, ide));
}

fn seed(app: &mut App, ide: Handle<Ide>, file: &Path) {
    // Through the IDE's own clear and one idle pass: the Problems list follows the messages' count, and
    // an asynchronous message of the opened project (three notes, say) must not equal the three seeded ones.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.clear_messages(app));
    app.idle();
    app[ide]
        .build_messages
        .push(msg(file, "error[E0425]", "cannot find value `x`", 1));
    app[ide]
        .build_messages
        .push(msg(file, "warning[unused]", "unused variable `a`", 2));
    app[ide]
        .build_messages
        .push(msg(file, "warning", "something odd", 3));
    app.idle();
}

const SOURCE: &str = "fn main() {\n    let a = x;\n    odd();\n}\n";

#[test]
fn ignore_by_code_and_line_restore_and_persistence() {
    let dir = temp("rules");
    let file = dir.join("src/main.rs");
    std::fs::write(&file, SOURCE).unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &dir);
    seed(&mut app, ide, &file);
    let before = rows(&app, ide);
    assert!(
        before.contains("E0425")
            && before.contains("unused variable")
            && before.contains("something odd"),
        "{before}"
    );
    assert!(
        !app[ide].problem_note(&app).contains("suppressed"),
        "nothing ignored: no change"
    );

    // By code: the row and the counters go, the note counts it.
    select(&mut app, ide, "E0425");
    run(&mut app, ide, inspect::IGNORE_CODE);
    app.idle();
    let after = rows(&app, ide);
    assert!(
        !after.contains("E0425") && after.contains("unused variable"),
        "{after}"
    );
    assert!(
        app[ide].problem_note(&app).contains("1 suppressed"),
        "{}",
        app[ide].problem_note(&app)
    );
    // Filtering still works on what is left.
    assert!(dir.join(".forge/problems.json").is_file());
    let json = std::fs::read_to_string(dir.join(".forge/problems.json")).unwrap();
    assert!(json.contains("E0425"), "{json}");

    // A line (the one without a code).
    select(&mut app, ide, "something odd");
    run(&mut app, ide, inspect::IGNORE_LINE);
    app.idle();
    assert!(!rows(&app, ide).contains("something odd"));
    assert!(app[ide].problem_note(&app).contains("2 suppressed"));

    // It survives a restart: a new IDE reads the same project's list.
    drop(app);
    let (mut app, ide) = new_ide();
    open(&mut app, ide, &dir);
    seed(&mut app, ide, &file);
    let again = rows(&app, ide);
    assert!(
        !again.contains("E0425") && !again.contains("something odd"),
        "{again}"
    );
    assert!(again.contains("unused variable"), "{again}");

    // The toggle lists them under a collapsed node; Restore brings one back.
    run(&mut app, ide, inspect::TOGGLE_SUPPRESSED);
    let listed = rows(&app, ide);
    assert!(
        listed.contains("Suppressed (2)") && listed.contains("E0425"),
        "{listed}"
    );
    select(&mut app, ide, "E0425");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.problem_restore_enabled(app)) == Some(true),
        "restore is offered on a suppressed problem"
    );
    select(&mut app, ide, "unused variable");
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.problem_restore_enabled(app)) == Some(false),
        "restore is not offered on a problem that is not suppressed"
    );
    select(&mut app, ide, "E0425");
    run(&mut app, ide, inspect::RESTORE);
    app.idle();
    run(&mut app, ide, inspect::TOGGLE_SUPPRESSED);
    let restored = rows(&app, ide);
    assert!(
        restored.contains("E0425") && !restored.contains("something odd"),
        "{restored}"
    );
    assert_eq!(
        app[ide].feature::<InspectFeature>().unwrap().rules().len(),
        1,
        "only the line rule is left"
    );
    // Clear the list: the file goes and everything is back.
    run(&mut app, ide, inspect::RESTORE_ALL);
    app.idle();
    assert!(rows(&app, ide).contains("something odd"));
    assert!(!dir.join(".forge/problems.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_code_in_one_file_only() {
    let dir = temp("file");
    let a = dir.join("src/main.rs");
    let b = dir.join("src/other.rs");
    std::fs::write(&a, SOURCE).unwrap();
    std::fs::write(&b, SOURCE).unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &dir);
    app[ide]
        .build_messages
        .push(msg(&a, "error[E0425]", "cannot find value `x`", 1));
    app[ide]
        .build_messages
        .push(msg(&b, "error[E0425]", "cannot find value `x`", 1));
    app.idle();
    assert_eq!(rows(&app, ide).matches("E0425").count(), 2);
    select(&mut app, ide, "E0425");
    run(&mut app, ide, inspect::IGNORE_IN_FILE);
    app.idle();
    assert_eq!(
        rows(&app, ide).matches("E0425").count(),
        1,
        "{}",
        rows(&app, ide)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_markers_suppress_a_line_or_the_next() {
    let dir = temp("inline");
    let file = dir.join("src/main.rs");
    std::fs::write(
        &file,
        "fn main() {\n    let a = x; // forge-ignore: E0425\n    // forge-ignore-next-line\n    odd();\n    more(); // forge-ignore: other\n}\n",
    )
    .unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &dir);
    app[ide]
        .build_messages
        .push(msg(&file, "error[E0425]", "cannot find value `x`", 2));
    app[ide]
        .build_messages
        .push(msg(&file, "warning", "odd thing", 4));
    app[ide].build_messages.push(msg(
        &file,
        "warning[w1]",
        "kept: other code on a marked line",
        5,
    ));
    app.idle();
    let r = rows(&app, ide);
    assert!(!r.contains("E0425") && !r.contains("odd thing"), "{r}");
    assert!(r.contains("kept"), "{r}");
    assert!(app[ide].problem_note(&app).contains("2 suppressed"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn wait_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(240);
    while Instant::now() < end {
        app.pump(2);
        app.idle();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {what}");
}

#[test]
#[ignore = "external: cargo check"]
fn whole_project_analysis_fills_problems() {
    assert!(cargo_here(), "cargo is installed");
    let dir = temp("analyze");
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let unused_thing = 1;\n}\n",
    )
    .unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &dir);
    assert!(!rows(&app, ide).contains("unused variable"));
    run(&mut app, ide, inspect::ANALYZE);
    assert!(app[ide].feature::<InspectFeature>().unwrap().running());
    assert!(
        bgtasks::snapshot()
            .iter()
            .any(|t| t.label.contains("Analyze project") && t.cancellable),
        "listed in Background Tasks"
    );
    wait_until(&mut app, "the analysis", |app| {
        !app[ide].feature::<InspectFeature>().unwrap().running()
    });
    assert!(app[ide].feature::<InspectFeature>().unwrap().analyzed);
    app.idle();
    let r = rows(&app, ide);
    assert!(
        r.contains("unused variable") && r.contains("main.rs"),
        "{r}"
    );
    assert!(r.contains("[cargo check]"), "{r}");
    // Clearing takes them off again.
    run(&mut app, ide, inspect::CLEAR_ANALYSIS);
    app.idle();
    assert!(!rows(&app, ide).contains("unused variable"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn analysis_is_cancellable() {
    let dir = temp("cancel");
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    let (mut app, ide) = ide();
    open(&mut app, ide, &dir);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, inspect::COMMAND_SETTING, "sleep 60")
    });
    run(&mut app, ide, inspect::ANALYZE);
    assert!(app[ide].feature::<InspectFeature>().unwrap().running());
    let started = Instant::now();
    run(&mut app, ide, inspect::CANCEL_ANALYSIS);
    wait_until(&mut app, "the cancel", |app| {
        !app[ide].feature::<InspectFeature>().unwrap().running()
    });
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the checker was killed"
    );
    assert!(!app[ide].feature::<InspectFeature>().unwrap().analyzed);
    assert!(
        bgtasks::snapshot()
            .iter()
            .all(|t| !t.label.contains("Analyze project"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restricted_mode_refuses_the_analysis() {
    let dir = temp("trust");
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    open(&mut app, ide, &dir);
    run(&mut app, ide, inspect::ANALYZE);
    assert!(
        !app[ide].feature::<InspectFeature>().unwrap().running(),
        "nothing ran"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
