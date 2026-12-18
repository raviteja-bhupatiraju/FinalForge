//! The Nim and C++ "Skia / Material Gallery" templates through the IDE: made from the New Items wizard, the Skia run target chosen,
//! built in Debug and in Release by the IDE's own run command (F9), then the built program is started headless on Skia
//! (`skia-headless` with a script: screenshot, click, tap, quit) and its handlers are checked by what they draw.
//!
//! `cargo nextest run -p final-forge --test suite gallery_nimcpp -- --run-ignored all` (minutes: builds the CCL C ABI with Skia).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::workflow::android::RunTarget;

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

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff-gallery-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn feature<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut RunTargetFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<RunTargetFeature, R>(app, ide.id(), f).expect("the run target feature")
}

/// The Messages pane's lines (the build's progress and its errors).
fn messages(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .messages
        .map(|m| {
            app[m]
                .items()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// Pumps the IDE until `done` holds (or panics after `secs`, showing the Messages pane).
fn wait(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    done: impl Fn(&mut App, Handle<Ide>) -> bool,
) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(app, ide) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}; status: {:?}\n{}",
            app[ide].last_message,
            messages(app, ide)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What F9 started: the program, its arguments and environment (the Run target's launch, not executed).
struct Built {
    dir: PathBuf,
    exe: PathBuf,
    env: Vec<(String, String)>,
    args: Vec<String>,
    log: String,
}

/// Makes the `key` template in a fresh folder through the IDE, chooses the Skia run target, selects `profile` (`dev` or `release`)
/// and runs it (F9, with the launch recorded instead of executed).
fn make_select_and_build(key: &str, tag: &str, profile: &str) -> Built {
    final_forge::register_languages();
    // skia-bindings runs `curl`, which the IDE answers with a copy of its own executable: the test binary cannot, the program can.
    unsafe { std::env::set_var("FINAL_FORGE_CURL_EXE", env!("CARGO_BIN_EXE_final-forge")) };
    let wizard = Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(key))
        .unwrap_or_else(|| panic!("no wizard {key}"));
    let dir = scratch(tag).join("gallery");
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, ide) = ide();
    let made = app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard, &dir));
    made.expect("the IDE")
        .unwrap_or_else(|e| panic!("{key}: {e}"));
    app.sync();
    feature(&mut app, ide, |f, i, app| {
        f.dry_run = true;
        f.select(i, app, RunTarget::Skia);
    });
    assert_eq!(
        app[ide]
            .feature_setting(&final_forge::designer::ide::features::runtarget::setting_key(&dir)),
        Some("skia"),
        "the Skia run target was refused: {}",
        app[ide].last_message
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, profile));
    assert_eq!(app[ide].build_profile(), profile);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    wait(
        &mut app,
        ide,
        3600,
        "the build and the Skia launch",
        |app, ide| {
            !app[ide].building
                && (!feature(app, ide, |f, _, _| f.launches.is_empty())
                    || !app[ide].last_message.starts_with("Building"))
        },
    );
    let log = messages(&app, ide);
    let launches = feature(&mut app, ide, |f, _, _| f.launches.clone());
    let l = launches.first().unwrap_or_else(|| {
        panic!(
            "{key} {profile}: the build did not start the program: {}\n{log}",
            app[ide].last_message
        )
    });
    assert!(log.contains("Success."), "{key} {profile}:\n{log}");
    Built {
        dir,
        exe: l.program.clone(),
        env: l.env.clone(),
        args: l.args.clone(),
        log,
    }
}

/// Runs the built program on the headless Skia screen with `script`; returns its output.
fn run_headless(b: &Built, script: &str) -> String {
    let mut cmd = std::process::Command::new(&b.exe);
    cmd.args(&b.args)
        .current_dir(&b.dir)
        .envs(b.env.iter().cloned())
        .env("CCL_WIDGETSET", "skia-headless")
        .env("CCL_SKIA_SIZE", "411x740@1")
        .env("CCL_SKIA_SCRIPT", script)
        .env_remove("DISPLAY")
        .stdin(std::process::Stdio::null());
    let out = cmd.output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{:?}: {text}", b.exe);
    text
}

fn png_size(p: &Path) -> u64 {
    std::fs::metadata(p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .len()
}

/// The three handlers: the first shot is the gallery, the click on the filled button changes the app bar's title, a tap on the dark
/// switch (the window made tall so the whole stage shows) repaints the Material look, a tap on the navigation bar's third item
/// shows its page name.
fn check_handlers(b: &Built) {
    let shots = b.dir.join("shots");
    std::fs::create_dir_all(&shots).unwrap();
    let s = |n: &str| shots.join(n).display().to_string();
    let script = format!(
        "wait 500; shot {a}; click filledButton; wait 200; shot {c}; resize 411 1400; wait 300; tap 286 768; wait 300; shot {d}; tap 205 1360; wait 300; shot {n}; quit",
        a = s("start.png"),
        c = s("clicked.png"),
        d = s("dark.png"),
        n = s("nav.png"),
    );
    let out = run_headless(b, &script);
    let bytes =
        |n: &str| std::fs::read(shots.join(n)).unwrap_or_else(|e| panic!("{n}: {e}\n{out}"));
    assert!(png_size(&shots.join("start.png")) > 5000, "{out}");
    assert!(!out.contains("no control named"), "{out}");
    assert_ne!(
        bytes("start.png"),
        bytes("clicked.png"),
        "FilledButtonClick drew nothing\n{out}"
    );
    assert_ne!(
        bytes("clicked.png"),
        bytes("dark.png"),
        "DarkSwitchChange drew nothing\n{out}"
    );
    assert_ne!(
        bytes("dark.png"),
        bytes("nav.png"),
        "NavSelect drew nothing\n{out}"
    );
}

fn gallery(key: &str, tag: &str, profile: &str) {
    let b = make_select_and_build(key, tag, profile);
    eprintln!("{key} {profile}: built {}\n{}", b.exe.display(), b.log);
    assert!(
        b.env.contains(&("CCL_WIDGETSET".into(), "skia".into())),
        "{:?}",
        b.env
    );
    check_handlers(&b);
    let _ = std::fs::remove_dir_all(b.dir.parent().unwrap());
}

#[test]
#[ignore = "external: builds the Skia runtime and a Nim program (minutes)"]
fn nim_skia_gallery_builds_and_runs_in_debug() {
    gallery("nim_skia_gallery", "nim-debug", "dev");
}

#[test]
#[ignore = "external: builds the Skia runtime and a Nim program (minutes)"]
fn nim_skia_gallery_builds_and_runs_in_release() {
    gallery("nim_skia_gallery", "nim-release", "release");
}

#[test]
#[ignore = "external: builds the Skia runtime and a C++ program (minutes)"]
fn cpp_skia_gallery_builds_and_runs_in_debug() {
    gallery("cpp_skia_gallery", "cpp-debug", "dev");
}

#[test]
#[ignore = "external: builds the Skia runtime and a C++ program (minutes)"]
fn cpp_skia_gallery_builds_and_runs_in_release() {
    gallery("cpp_skia_gallery", "cpp-release", "release");
}
