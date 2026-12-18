//! The Haskell "Skia / Material Gallery" template: its files and handlers (always), and, where GHC, cabal and Rust are
//! installed, the IDE's own create-project, Skia run target and build path (Debug and Release) driven the way F9 and
//! Ctrl+F9 do, then the built program run on the headless Skia widgetset with a script (shot, click, shot).
//!
//! The build test takes minutes (CCL's library is built with Skia once; `FINAL_FORGE_RUNTIME_DIR` keeps it).

use std::path::{Path, PathBuf};

use crate::support_ide::{new_ide, pump_until, scratch_in};
use ccl::prelude::*;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::Language;
use final_forge::lang::haskell::Haskell;
use final_forge::workflow::android::RunTarget;

const KEY: &str = "haskell_skia_gallery";

fn scratch(name: &str) -> PathBuf {
    scratch_in("ff-gal-hs", name, "gallery1")
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn the_gallery_template_is_a_designed_form_with_haskell_handlers() {
    final_forge::register_languages();
    let t = Haskell
        .templates()
        .iter()
        .find(|t| t.key == KEY)
        .expect("the gallery template");
    assert_eq!(t.title, "Haskell: Skia / Material Gallery");
    assert!(t.form && t.runs);
    let d = scratch("files");
    let rfm = Haskell.create_from_template(KEY, &d).unwrap();
    assert_eq!(rfm, d.join("src").join("unit1.rfm"));
    let form = std::fs::read_to_string(&rfm).unwrap();
    for needle in [
        "object appBar: MdAppBar",
        "OnClick = filledButtonClick",
        "OnChange = darkSwitchChange",
        "OnSelect = navSelect",
    ] {
        assert!(form.contains(needle), "{needle} in the form");
    }
    let unit = read(&d, "src/Unit1.hs");
    for needle in [
        "filledButtonClick form _sender = do",
        "AppBar.setCaption (appBar form) (\"Filled clicked \" ++ show n ++ \"x\")",
        "darkSwitchChange form _sender = do",
        "R.setMaterialDark",
        "navSelect form _sender args = do",
        "[\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\"] !! i",
        "import Ccl.Args (IndexArgs, indexValue)",
        "import qualified Ccl.MdAppBar as AppBar",
        "{-# NOINLINE clicks #-}",
    ] {
        assert!(unit.contains(needle), "{needle} in\n{unit}");
    }
    assert!(
        !unit.contains("  return ()"),
        "every stub is filled:\n{unit}"
    );
    let main = read(&d, "src/Main.hs");
    assert!(main.contains("newAppWith \"skia\""), "{main}");
    assert_eq!(read(&d, "ccl-widgetset").trim(), "skia");
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}

// ---- through the IDE ------------------------------------------------------------------------

fn output(app: &App, ide: Handle<Ide>) -> String {
    let lines = |lb: Option<Handle<ccl::stdctrls::ListBox>>| {
        lb.map(|lb| {
            app[lb]
                .items()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
    };
    let messages: Vec<String> = app[ide]
        .build_messages
        .iter()
        .flatten()
        .map(|m| format!("{m:?}"))
        .collect();
    format!(
        "{}\n{}",
        lines(app[ide].output).join("\n"),
        messages.join("\n")
    )
}

/// Ctrl+F9 in `config` (the IDE's build path: the same worker as F9's); the program it made.
fn ide_build(app: &mut App, ide: Handle<Ide>, dir: &Path, config: &str) -> PathBuf {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, config));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    pump_until(app, 2400, &format!("the {config} build to start"), |app| {
        app[ide].building || !output(app, ide).trim().is_empty()
    });
    pump_until(app, 2400, &format!("the {config} build to end"), |app| {
        !app[ide].building
    });
    let log = output(app, ide);
    assert!(
        !app[ide]
            .build_messages
            .iter()
            .flatten()
            .any(|m| m.is_error()),
        "{config} build errors:\n{log}"
    );
    let exe = final_forge::lang::haskell::program_of(dir).expect("the program's path");
    assert!(exe.is_file(), "{config}: no {}:\n{log}", exe.display());
    exe
}

/// Runs `exe` on headless Skia with `script`; the program's output.
fn run_headless(exe: &Path, dir: &Path, script: &str) -> String {
    let out = std::process::Command::new(exe)
        .current_dir(dir)
        .env("CCL_SKIA_SIZE", "411x1500@1")
        .env("CCL_SKIA_SCRIPT", script)
        .env_remove("DISPLAY")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    text
}

#[test]
#[ignore = "external: GHC, cabal and Rust; builds CCL with Skia and the program twice (minutes)"]
fn the_ide_builds_the_gallery_in_debug_and_release_and_it_runs_on_headless_skia() {
    assert!(
        final_forge::lang::haskell::find_ghc("").is_some(),
        "ghc is not installed"
    );
    assert!(
        final_forge::lang::haskell::find_tool("cabal", "").is_some()
            && final_forge::designer::toolchain::cargo().is_some(),
        "cabal or cargo is not installed"
    );
    // The Skia runtime's build script runs curl, which the IDE serves with a copy of its own executable: the test binary
    // cannot be that copy.
    unsafe {
        std::env::set_var(
            final_forge::httpcompat::CURL_EXE_VAR,
            env!("CARGO_BIN_EXE_final-forge"),
        )
    };
    let d = scratch("ide");
    let (mut app, ide) = new_ide();
    // New Items > Haskell: Skia / Material Gallery.
    let wizard = Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(KEY))
        .expect("the wizard");
    let made = app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard, &d));
    assert!(made.is_some_and(|r| r.is_ok()), "{}", app[ide].last_message);
    app.sync();
    // Run target: This Computer (Skia window).
    with_feature::<final_forge::designer::ide::features::runtarget::RunTargetFeature, _>(
        &mut app,
        ide.id(),
        |f, i, app| f.select(i, app, RunTarget::Skia),
    )
    .expect("the run target feature");

    let debug = ide_build(&mut app, ide, &d, "dev");
    let debug_size = std::fs::metadata(&debug).unwrap().len();
    let release = ide_build(&mut app, ide, &d, "release");
    let release_size = std::fs::metadata(&release).unwrap().len();
    eprintln!("debug {debug_size} bytes, release {release_size} bytes");

    // The window asks for Skia itself; a headless copy of the program asks for the in-memory screen, built the same way.
    let main = d.join("src").join("Main.hs");
    let text = std::fs::read_to_string(&main).unwrap();
    std::fs::write(
        &main,
        text.replace("newAppWith \"skia\"", "newAppWith \"skia-headless\""),
    )
    .unwrap();
    let exe = ide_build(&mut app, ide, &d, "dev");
    let shots = d.join("shots");
    std::fs::create_dir_all(&shots).unwrap();
    let s = |n: &str| shots.join(n).to_string_lossy().replace('\\', "/");
    let script = format!(
        "wait 300; shot {}; click FilledButton; wait 200; shot {}; click DarkSwitch; wait 600; shot {}; quit",
        s("a.png"),
        s("b.png"),
        s("c.png")
    );
    run_headless(&exe, &d, &script);
    let (a, b, c) = (
        std::fs::read(shots.join("a.png")).expect("first shot"),
        std::fs::read(shots.join("b.png")).expect("second shot"),
        std::fs::read(shots.join("c.png")).expect("third shot"),
    );
    assert!(
        a.len() > 1000 && a != b,
        "FilledButtonClick changes the app bar title"
    );
    assert!(b != c, "DarkSwitchChange changes the Material look");
    if std::env::var_os("RS_HS_KEEP").is_some() {
        eprintln!("kept {}", d.display());
    } else {
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}
