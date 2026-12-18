//! The Craw "Skia / Material Gallery" template, through the IDE: New Items makes the project, the Run target is the Skia
//! window, Build (Debug and Release) compiles it with `craw build` against CCL's C library built with Skia, and the built
//! program runs headless on Skia (`CCL_WIDGETSET=skia-headless`) with a script that takes a screenshot, clicks the Filled
//! button, takes another and quits.
//!
//! The build test needs the Craw tools, Rust and minutes (the Skia runtime is built once), so it is ignored:
//! `cargo test -p final-forge --test suite craw_skia_gallery_builds -- --ignored --nocapture`

use std::path::{Path, PathBuf};

use crate::support_ide::{new_ide, pump_until, scratch_in};
use ccl::prelude::*;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand, IdeFeature};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::craw::{self as craw_lang};
use final_forge::lang::craw_modes::{RunMode, set_run_mode};
use final_forge::workflow::android::RunTarget;

const KEY: &str = "craw_skia_gallery";

fn scratch(tag: &str) -> PathBuf {
    scratch_in("rs-crawgal", tag, "gallery")
}

fn wizard() -> Wizard {
    final_forge::register_languages();
    Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(KEY))
        .expect("New Items offers the Craw Skia / Material Gallery")
}

fn messages(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .build_messages
        .iter()
        .flatten()
        .map(|m| format!("{} {}", m.level, m.text))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn new_items_offers_the_craw_gallery_and_makes_its_project() {
    let w = wizard();
    assert_eq!(w.title(), "Craw: Skia / Material Gallery");
    assert!(w.makes_project());
    let dir = scratch("make");
    let (mut app, ide) = new_ide();
    let said = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, w, &dir))
        .unwrap()
        .unwrap();
    assert!(
        said.contains("Made the Craw: Skia / Material Gallery"),
        "{said}"
    );
    for f in [
        "craw.toml",
        "main.craw",
        "main.crawform",
        "ccl-widgetset",
        "README.md",
    ] {
        assert!(dir.join(f).is_file(), "{f}");
    }
    assert!(final_forge::lang::capi::wants_skia(&dir));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// Runs the built program on headless Skia: a screenshot, a click on the Filled button, another screenshot.
fn run_headless(dir: &Path, program: &Path, tag: &str) -> (PathBuf, PathBuf) {
    let (before, after) = (
        dir.join(format!("{tag}-before.png")),
        dir.join(format!("{tag}-after.png")),
    );
    let script = format!(
        "wait 400; shot {}; click FilledButton; wait 300; shot {}; quit",
        before.display(),
        after.display()
    );
    let mut env = craw_lang::run_env_in("", dir);
    env.retain(|(k, _)| k != "CCL_WIDGETSET");
    let out = std::process::Command::new(program)
        .current_dir(dir)
        .envs(env)
        .env("CCL_WIDGETSET", "skia-headless")
        .env("CRAW_UI_WIDGETSET", "skia-headless")
        .env("CCL_SKIA_SIZE", "411x740@1")
        .env("CCL_SKIA_SCRIPT", script)
        .output()
        .expect("the program starts");
    assert!(
        out.status.success(),
        "{tag}: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (before, after)
}

#[test]
#[ignore = "external: needs the Craw tools and Rust; builds CCL's C library with Skia (minutes)"]
fn craw_skia_gallery_builds_in_debug_and_release_and_runs() {
    final_forge::register_languages();
    assert!(
        craw_lang::find_tool("craw", "").is_some(),
        "the Craw tools (craw) are needed"
    );
    let dir = scratch("build");
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard(), &dir))
        .unwrap()
        .unwrap();
    // The Run target: the Skia window of this computer (a launch is recorded, not started).
    with_feature::<RunTargetFeature, _>(&mut app, ide.id(), |f, i, app| {
        f.dry_run = true;
        f.select(i, app, RunTarget::Skia);
    })
    .expect("the run target feature");
    let compiled = craw_lang::program_of(&dir.join("main.craw"));
    let launcher = dir.join(".craw").join("main-interpreted");
    // Debug as F9 has it by default (the interpreter: the build writes a launcher), Debug compiled with `craw build --debug`,
    // and Release (always compiled).
    for (config, mode, tag) in [
        ("dev", "", "debug-interpreted"),
        ("dev", "compiled", "debug-compiled"),
        ("release", "", "release"),
    ] {
        let program = if tag == "debug-interpreted" {
            launcher.clone()
        } else {
            compiled.clone()
        };
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_build_config(app, config);
            i.set_feature_setting(app, "craw.run_mode", mode);
            set_run_mode(RunMode::parse(mode));
            i.clear_messages(app);
        });
        let _ = std::fs::remove_file(&program);
        // The command starts the build on idle; the Messages pane ends with "Success." or "Failed.".
        // (The Messages pane keeps the earlier builds' lines: count the verdicts.)
        let ended = |app: &App| {
            app[ide].messages.map_or(0, |lb| {
                app[lb]
                    .items()
                    .iter()
                    .filter(|l| l.starts_with("Success.") || l.starts_with("Failed."))
                    .count()
            })
        };
        let before = ended(&app);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
        pump_until(&mut app, 1800, &format!("the {tag} build"), |app| {
            ended(app) > before
        });
        let errors = messages(&app, ide);
        assert!(
            program.is_file()
                && !app[ide]
                    .build_messages
                    .iter()
                    .flatten()
                    .any(|m| m.is_error()),
            "{tag} build failed: status {:?}\n{errors}\n{:?}",
            app[ide].last_message,
            app[ide].messages.map(|lb| app[lb]
                .items()
                .iter()
                .map(|s| s.chars().take(110).collect::<String>())
                .collect::<Vec<_>>())
        );
        // F9 on the Skia target would start the program with the Skia widgetset.
        with_feature::<RunTargetFeature, _>(&mut app, ide.id(), |f, i, app| {
            f.launches.clear();
            assert!(f.start_program(i, app, &dir, &program));
            assert!(
                f.launches[0]
                    .env
                    .contains(&("CCL_WIDGETSET".to_string(), "skia".to_string())),
                "{:?}",
                f.launches
            );
        });
        let (before, after) = run_headless(&dir, &program, tag);
        let (a, b) = (
            std::fs::read(&before).unwrap(),
            std::fs::read(&after).unwrap(),
        );
        assert!(
            a.len() > 2000 && b.len() > 2000,
            "{tag}: screenshots are empty"
        );
        assert_ne!(
            a, b,
            "{tag}: the click on the Filled button changed nothing"
        );
        println!(
            "{tag}: built {} and ran headless: {} / {}",
            program.display(),
            before.display(),
            after.display()
        );
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
