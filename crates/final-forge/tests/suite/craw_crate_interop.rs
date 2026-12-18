//! The Craw "Rust Interop" template uses crates.io crates (`sha2`, `regex` under `[dependencies]` of craw.toml), through the
//! IDE: New Items makes the project, Build (Debug and Release) compiles it with `craw build` (Cargo downloads and builds the
//! crates), and the program runs on CCL's text widgetset (`CCL_WIDGETSET=text`, commands on stdin) and clicks the Crates button.
//! The button's handler calls the crates from `src/rust/helpers.rs`, from an inline `rust:` expression and from Craw, and
//! prints what the label shows.
//!
//! Needs the Craw tools (a `craw` that builds dependencies), Rust, crates.io and minutes, so it is ignored:
//! `cargo test -p final-forge --test suite craw_crate_template_builds -- --ignored --nocapture`

use std::path::PathBuf;

use crate::support_ide::{new_ide, pump_until, scratch_in};
use ccl::prelude::*;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::craw::{self as craw_lang};
use final_forge::lang::craw_modes::{RunMode, set_run_mode};

const KEY: &str = "craw_rust_interop";
/// SHA-256 of the form's default text, "hello craw hello rust": its first 12 hex digits, 4 words, 6 vowels.
const EXPECTED: &str = "sha256 1ca5ed5cf685..., 4 words, 6 vowels";

fn scratch(tag: &str) -> PathBuf {
    scratch_in("rs-crawcrate", tag, "interop")
}

fn wizard() -> Wizard {
    final_forge::register_languages();
    Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(KEY))
        .expect("New Items offers the Craw Rust Interop project")
}

/// Waits (a condition, not a sleep) for `done`, pumping the IDE.

#[test]
fn the_template_lists_crates_and_uses_them_from_rust_and_craw() {
    let dir = scratch("make");
    let (mut app, ide) = new_ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard(), &dir))
        .unwrap()
        .unwrap();
    let project = std::fs::read_to_string(dir.join("craw.toml")).unwrap();
    assert!(
        project.contains("[dependencies]")
            && project.contains("sha2 = ")
            && project.contains("regex = "),
        "{project}"
    );
    let helpers = std::fs::read_to_string(dir.join("src/rust/helpers.rs")).unwrap();
    assert!(helpers.contains("sha2::") && helpers.contains("regex::"));
    let main = std::fs::read_to_string(dir.join("main.craw")).unwrap();
    assert!(main.contains("regex::Regex") && main.contains("sha256_hex(text)"));
    assert!(
        std::fs::read_to_string(dir.join("main.crawform"))
            .unwrap()
            .contains("crates_label: Label")
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: needs the Craw tools, Rust and crates.io (Cargo downloads sha2 and regex; minutes)"]
fn craw_crate_template_builds_in_debug_and_release_and_runs() {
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
    let program = craw_lang::program_of(&dir.join("main.craw"));
    let launcher = dir.join(".craw").join("main-interpreted");
    // Debug as F9 has it by default (the interpreter: the build writes a launcher), Debug compiled with `craw build --debug`,
    // and Release (always compiled).
    for (config, mode, tag) in [
        ("dev", "", "debug-interpreted"),
        ("dev", "compiled", "debug"),
        ("release", "", "release"),
    ] {
        let program = if mode.is_empty() && config == "dev" {
            launcher.clone()
        } else {
            program.clone()
        };
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_build_config(app, config);
            i.set_feature_setting(app, "craw.run_mode", mode);
            set_run_mode(RunMode::parse(mode));
            i.clear_messages(app);
        });
        let _ = std::fs::remove_file(&program);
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
        assert!(
            program.is_file()
                && !app[ide]
                    .build_messages
                    .iter()
                    .flatten()
                    .any(|m| m.is_error()),
            "{tag} build failed: {:?}\n{:?}",
            app[ide].last_message,
            app[ide].messages.map(|lb| app[lb]
                .items()
                .iter()
                .map(|s| s.chars().take(160).collect::<String>())
                .collect::<Vec<_>>())
        );
        if tag != "debug-interpreted" {
            assert!(
                dir.join(".craw").join(format!("deps-{tag}")).is_dir(),
                "{tag}: the crates were not built by Cargo"
            );
        }
        let mut env = craw_lang::run_env_in("", &dir);
        env.retain(|(k, _)| k != "CCL_WIDGETSET");
        // The text widgetset reads commands from stdin: click the Crates button, then quit.
        let mut child = std::process::Command::new(&program)
            .current_dir(&dir)
            .envs(env)
            .env("CCL_WIDGETSET", "text")
            .env("CRAW_UI_WIDGETSET", "text")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("the program starts");
        std::io::Write::write_all(
            &mut child.stdin.take().unwrap(),
            b"click crates_button\nquit\n",
        )
        .unwrap();
        let out = child.wait_with_output().unwrap();
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert!(out.status.success(), "{tag}: {stdout}\n{stderr}");
        assert!(
            stdout.contains(EXPECTED),
            "{tag}: the Crates button did not use the crates\n{stdout}\n{stderr}"
        );
        println!("{tag}: built and ran {}: {EXPECTED}", program.display());
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
