//! Before-launch steps and compound run configurations (`features/runcfg/sequence.rs`,
//! `workflow::runconfig`): a failing task stops the launch and is named, a passing one lets the
//! program start, a compound starts both programs and Stop ends both, and workspace trust is
//! honored.  The file format and the plan are covered by the unit tests of `runconfig.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runcfg::{RunConfigFeature, STOP_ALL};
use final_forge::designer::ide::features::trust::TrustFeature;
use final_forge::designer::ide::features::{self, ExtCommand};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::workflow::runconfig::{self, RunConfig, RunConfigs};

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

fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A project with two binaries that print a line and then wait.
fn project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_runseq_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/bin")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"seq_demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() { println!(\"main ran\"); }\n",
    )
    .unwrap();
    for n in ["a", "b"] {
        std::fs::write(
            dir.join(format!("src/bin/{n}.rs")),
            format!("fn main() {{ println!(\"up-{n}\"); std::thread::sleep(std::time::Duration::from_secs(120)); }}\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.join(".rust-studio")).unwrap();
    std::fs::write(
        dir.join(".rust-studio/tasks.toml"),
        "[[task]]\nname = \"boom\"\ncommand = \"cargo --no-such-flag-for-the-test\"\n\n[[task]]\nname = \"fine\"\ncommand = \"cargo --version\"\n",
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

fn save(dir: &Path, configs: Vec<RunConfig>) {
    runconfig::save(
        dir,
        &RunConfigs {
            configs,
            active: String::new(),
            ..Default::default()
        },
    )
    .unwrap();
}

fn lines(app: &App, list: Option<Handle<ListBox>>) -> Vec<String> {
    list.map(|o| app[o].items().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn wait(app: &mut App, secs: u64, what: &str, done: impl Fn(&App) -> bool) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(app) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run(app: &mut App, ide: Handle<Ide>, name: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<RunConfigFeature, _>(app, |f, ide, app| {
            f.reload(ide, app);
            let c = f.configs.by_name(name).cloned().expect("configuration");
            f.run_config(ide, app, c);
        })
    });
}

#[test]
#[ignore = "external: cargo"]
fn a_failing_before_step_stops_the_launch_and_is_named() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = project("fail");
    let mut c = RunConfig::new("guarded");
    c.bin = "a".into();
    c.before = vec!["task:boom".into()];
    save(&dir, vec![c]);
    open(&mut app, ide, &dir);
    run(&mut app, ide, "guarded");
    wait(&mut app, 120, "the failure", |app| {
        lines(app, app[ide].messages)
            .iter()
            .any(|l| l.contains("task:boom") && l.contains("was not started"))
    });
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert!(f.launches.is_empty(), "the program must not start");
    assert!(!f.sequence_running());
    assert!(
        app[ide].last_message.contains("task:boom"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: cargo"]
fn a_passing_before_step_lets_the_program_start() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = project("pass");
    let mut c = RunConfig::new("guarded");
    c.bin = "a".into();
    c.before = vec!["task:fine".into()];
    save(&dir, vec![c]);
    open(&mut app, ide, &dir);
    run(&mut app, ide, "guarded");
    wait(&mut app, 600, "the program", |app| {
        lines(app, app[ide].output).iter().any(|l| l == "up-a")
    });
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert_eq!(f.launches.len(), 1);
    // Stop (Ctrl+F2) ends it.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ProgramReset));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: cargo"]
fn a_compound_starts_both_and_stop_all_ends_both() {
    assert!(cargo_here(), "cargo is not on this machine");
    let (mut app, ide) = ide();
    let dir = project("compound");
    let (mut a, mut b) = (RunConfig::new("a"), RunConfig::new("b"));
    a.bin = "a".into();
    b.bin = "b".into();
    let mut both = RunConfig::new("both");
    both.compound = vec!["a".into(), "b".into()];
    both.before = vec!["task:fine".into()];
    save(&dir, vec![a, b, both]);
    open(&mut app, ide, &dir);
    run(&mut app, ide, "both");
    wait(&mut app, 600, "both programs", |app| {
        let out = lines(app, app[ide].output);
        out.iter().any(|l| l == "[a] up-a") && out.iter().any(|l| l == "[b] up-b")
    });
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert_eq!(f.launches.len(), 2);
    assert_eq!(f.running_members(), 2);
    assert!(!f.sequence_running());
    // Ctrl+F2 stops them all.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ProgramReset));
    assert_eq!(
        app[ide]
            .feature::<RunConfigFeature>()
            .unwrap()
            .running_members(),
        0
    );
    // And so does the palette command, after starting them again.
    run(&mut app, ide, "both");
    wait(&mut app, 600, "both programs again", |app| {
        app[ide]
            .feature::<RunConfigFeature>()
            .unwrap()
            .running_members()
            == 2
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(STOP_ALL)))
    });
    assert_eq!(
        app[ide]
            .feature::<RunConfigFeature>()
            .unwrap()
            .running_members(),
        0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_loop_of_steps_is_reported_not_run() {
    let (mut app, ide) = ide();
    let dir = project("loop");
    let (mut a, mut b) = (RunConfig::new("a"), RunConfig::new("b"));
    a.before = vec!["config:b".into()];
    b.before = vec!["config:a".into()];
    save(&dir, vec![a, b]);
    open(&mut app, ide, &dir);
    run(&mut app, ide, "a");
    assert!(
        app[ide].last_message.contains("loop"),
        "{}",
        app[ide].last_message
    );
    assert!(
        app[ide]
            .feature::<RunConfigFeature>()
            .unwrap()
            .launches
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restricted_mode_refuses_the_whole_chain() {
    let (mut app, ide) = ide();
    let dir = project("trust");
    let mut c = RunConfig::new("guarded");
    c.bin = "a".into();
    c.before = vec!["task:fine".into()];
    save(&dir, vec![c]);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_trust_all(app, false));
    open(&mut app, ide, &dir);
    run(&mut app, ide, "guarded");
    let t = app[ide].feature::<TrustFeature>().unwrap();
    assert!(!t.refusals.is_empty(), "the refusal is recorded");
    let f = app[ide].feature::<RunConfigFeature>().unwrap();
    assert!(!f.sequence_running(), "no step started");
    assert!(f.launches.is_empty());
    assert!(!app[ide].building);
    let _ = std::fs::remove_dir_all(&dir);
}
