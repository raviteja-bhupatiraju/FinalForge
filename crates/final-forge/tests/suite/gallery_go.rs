//! The Go "Skia / Material Gallery" template through the IDE: made with New Items, the Skia window as the
//! Run target, then built in Debug and in Release with the IDE's own Compile command (what F9 starts), and the
//! program run headless on Skia with a script (screenshot, click `FilledButton`, screenshot, quit).
//!
//! The first test needs no toolchain.  The build test is `#[ignore]`d: it needs Go, a C compiler and Rust (the CCL
//! runtime is built with Skia, minutes the first time; `FINAL_FORGE_RUNTIME_DIR` keeps it).
//! `cargo nextest run -p final-forge --test suite gallery_go --run-ignored all`

use std::path::{Path, PathBuf};

use crate::support_cargo::cargo_here;
use crate::support_ide::{new_ide, pump_until, scratch_in};
use ccl::prelude::*;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::Language;
use final_forge::lang::go::Go;
use final_forge::workflow::android::RunTarget;

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-galgo", name, "gallery")
}

fn wizard() -> Wizard {
    final_forge::register_languages();
    Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some("go_skia_gallery"))
        .expect("the go_skia_gallery wizard")
}

fn read(dir: &Path, f: &str) -> String {
    std::fs::read_to_string(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"))
}

#[test]
fn the_template_is_the_gallery_with_go_handlers_and_asks_for_skia() {
    let w = wizard();
    assert_eq!(w.title(), "Go: Skia / Material Gallery");
    let dir = scratch("text");
    let rfm = Go.create_from_template("go_skia_gallery", &dir).unwrap();
    let form = std::fs::read_to_string(&rfm).unwrap();
    for c in ["MdAppBar", "MdNavBar", "MdButton", "MdSwitch"] {
        assert!(form.contains(c), "{c}");
    }
    assert!(
        form.contains("OnClick = FilledButtonClick") && form.contains("OnSelect = NavSelect"),
        "{form}"
    );
    let unit = read(&dir, "unit1.go");
    for h in ["FilledButtonClick", "DarkSwitchChange", "NavSelect"] {
        assert!(unit.contains(&format!(") {h}(form *Form1")), "{h}: {unit}");
    }
    assert!(
        unit.contains("form.AppBar.SetCaption(") && unit.contains("MaterialDark(sender.On())"),
        "{unit}"
    );
    assert!(unit.contains("\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\""));
    assert_eq!(read(&dir, "ccl-widgetset").trim(), "skia");
    assert!(read(&dir, "main.go").contains("ccl.Options{WidgetSet: \"skia\"}"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn toolchain() -> bool {
    let ok = |c: &str, a: &str| {
        std::process::Command::new(c)
            .arg(a)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    ok("go", "version") && ok("gcc", "--version") && cargo_here()
}

/// Compile through the IDE; returns the build messages that are errors.
fn compile(app: &mut App, ide: Handle<Ide>) -> Vec<String> {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    pump_until(app, 1500, "the build", |app| !app[ide].building);
    app[ide]
        .build_messages
        .iter()
        .flatten()
        .filter(|m| m.is_error())
        .map(|m| format!("{m:?}"))
        .collect()
}

fn output(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .output
        .map(|lb| {
            app[lb]
                .items()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

#[test]
#[ignore = "external: builds the CCL runtime with Skia and the Go program in Debug and Release"]
fn the_gallery_builds_in_debug_and_release_and_runs_headless_on_skia() {
    assert!(toolchain(), "go, gcc or cargo missing");
    let w = wizard();
    let dir = scratch("build");
    let (mut app, ide) = new_ide();
    let msg = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, w, &dir))
        .unwrap()
        .unwrap();
    eprintln!("{msg}");
    app.sync();
    // The Run target: the Skia window.
    let selected = with_feature::<RunTargetFeature, _>(&mut app, ide.id(), |f, i, app| {
        f.select(i, app, RunTarget::Skia);
        f.current(i, Some(&dir))
    })
    .expect("the run target feature");
    assert_eq!(selected, RunTarget::Skia);

    let mut sizes = Vec::new();
    for profile in ["debug", "release"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, profile));
        let errors = compile(&mut app, ide);
        assert!(
            errors.is_empty(),
            "{profile}: {errors:?}\n{}",
            output(&app, ide)
        );
        // F9's build goes to bin/ (`bin/debug/` is the debugger's own).
        let exe = final_forge::lang::go::program_of(&dir, false);
        assert!(
            exe.is_file(),
            "{profile}: {} missing\n{}",
            exe.display(),
            output(&app, ide)
        );
        let size = std::fs::metadata(&exe).unwrap().len();
        eprintln!("{profile}: built {} ({size} bytes)", exe.display());
        sizes.push(size);
        // Keep the Debug program: the Release build replaces it.
        std::fs::copy(&exe, dir.join(format!("gallery-{profile}"))).unwrap();
    }
    assert!(
        sizes[1] < sizes[0],
        "Release strips symbols (-s -w): {sizes:?}"
    );

    // Headless Skia: the program asks for "skia"; for the test it asks for the in-memory one.
    let main = dir.join("main.go");
    let text = std::fs::read_to_string(&main).unwrap();
    std::fs::write(
        &main,
        text.replace("WidgetSet: \"skia\"", "WidgetSet: \"skia-headless\""),
    )
    .unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, "debug"));
    let errors = compile(&mut app, ide);
    assert!(errors.is_empty(), "{errors:?}\n{}", output(&app, ide));
    let exe = final_forge::lang::go::program_of(&dir, false);
    let (a, b) = (dir.join("before.png"), dir.join("after.png"));
    let script = format!(
        "wait 300; shot {}; click FilledButton; wait 300; shot {}; quit",
        a.display(),
        b.display()
    );
    let run = std::process::Command::new(&exe)
        .current_dir(&dir)
        .env("CCL_WIDGETSET", "skia-headless")
        .env("CCL_SKIA_SIZE", "411x740@1")
        .env("CCL_SKIA_SCRIPT", script)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    let (sa, sb) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    assert!(sa.len() > 1000 && sb.len() > 1000);
    assert_ne!(
        sa, sb,
        "the click on FilledButton changed the app bar title"
    );
    if std::env::var_os("RS_GO_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
