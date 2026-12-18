//! The OCaml "Skia / Material Gallery" template (`ocaml_skia_gallery`) through the IDE: made by New Items, the Run target set to
//! the Skia window, built in Debug and in Release as Compile (F9's build) builds, and the program run on headless Skia with a
//! script (a shot, a click on the filled button, a shot).  The build needs OCaml with dune, a C compiler and cargo (the CCL
//! runtime with Skia and Material is built once); `RS_ML_KEEP` keeps the project.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::support_ide::scratch_in;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::ocaml as ocamllang;
use final_forge::workflow::android::RunTarget;

const KEY: &str = "ocaml_skia_gallery";

fn ide() -> (App, Handle<Ide>) {
    // The Skia build script runs `curl`: the shim is the IDE's executable (this test binary cannot act as curl).
    static SHIM: std::sync::Once = std::sync::Once::new();
    SHIM.call_once(|| unsafe {
        std::env::set_var(
            forge_core::httpcompat::CURL_EXE_VAR,
            env!("CARGO_BIN_EXE_final-forge"),
        )
    });
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn wizard() -> Wizard {
    Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some(KEY))
        .expect("the template is offered in New Items")
}

fn scratch(tag: &str) -> PathBuf {
    scratch_in("ff-gal-ml", tag, "gallery1")
}

fn finish(dir: &Path) {
    if std::env::var_os("RS_ML_KEEP").is_some() {
        eprintln!("kept {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// New Items > OCaml: Skia / Material Gallery, as the IDE makes it, with the Run target set to the Skia window.
fn make(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    let made = app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard(), dir));
    made.expect("the IDE").unwrap_or_else(|e| panic!("{e}"));
    app.sync();
    with_feature::<RunTargetFeature, _>(app, ide.id(), |f, i, app| {
        f.select(i, app, RunTarget::Skia)
    })
    .expect("the run target feature");
}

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

/// Compile in `config` (`dev` or `release`) and wait for the build to end (on its condition, with a ceiling): the Messages text.
fn compile(app: &mut App, ide: Handle<Ide>, config: &str) -> String {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_build_config(app, config);
        i.execute(app, IdeCommand::Compile)
    });
    let t0 = Instant::now();
    while app[ide].building {
        app.pump(1);
        assert!(
            t0.elapsed() < Duration::from_secs(2400),
            "the {config} build did not end:\n{}",
            messages(app, ide)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    app.pump(1);
    messages(app, ide)
}

#[test]
fn the_template_is_offered_and_made_by_new_items_with_ocaml_handlers() {
    let (mut app, ide) = ide();
    let dir = scratch("make");
    make(&mut app, ide, &dir);
    let ml = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    assert!(ml("bin/unit1.rfm").contains("object appBar: MdAppBar"));
    let unit = ml("bin/unit1.ml");
    for want in [
        "let filled_button_click",
        "let dark_switch_change",
        "let nav_select",
        "Ccl.App.set_material_dark",
    ] {
        assert!(unit.contains(want), "{want}\n{unit}");
    }
    assert!(ml("bin/main.ml").contains("~default:\"skia\""));
    assert_eq!(ml("ccl-widgetset"), "skia\n");
    // The Run target is the Skia window, which the runtime build reads.
    assert_eq!(
        final_forge::workflow::child_env_var("FINAL_FORGE_WIDGETSET").as_deref(),
        Some("skia")
    );
    finish(&dir);
}

/// Runs the program on headless Skia: a shot, a click on the filled button, a shot; the handler changed the app bar's title.
fn run_headless(dir: &Path, exe: &Path) {
    let (a, b) = (dir.join("before.png"), dir.join("after.png"));
    let script = format!(
        "wait 300; shot {}; click filledButton; wait 200; shot {}; quit",
        a.display(),
        b.display()
    );
    let out = std::process::Command::new(exe)
        .current_dir(dir)
        .envs(ocamllang::tool_env(dir))
        .env("CCL_WIDGETSET", "skia-headless")
        .env("CCL_SKIA_SIZE", "411x740@1")
        .env("CCL_SKIA_SCRIPT", script)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{log}");
    let (before, after) = (std::fs::read(&a), std::fs::read(&b));
    assert!(
        before.as_ref().is_ok_and(|b| b.len() > 1000),
        "no first shot: {log}"
    );
    assert!(
        after.as_ref().is_ok_and(|b| b.len() > 1000),
        "no second shot: {log}"
    );
    assert_ne!(
        before.unwrap(),
        after.unwrap(),
        "the click changed nothing: the handler did not run ({log})"
    );
}

#[test]
#[ignore = "external: builds the CCL runtime with Skia and the project with OCaml (dune), minutes"]
fn the_gallery_builds_in_debug_and_release_through_the_ide_and_runs_headless() {
    let probe = std::env::temp_dir();
    let Some(_) = ocamllang::find_tool("dune", &probe, "") else {
        panic!("no dune: this test needs OCaml with dune");
    };
    let (mut app, ide) = ide();
    let dir = scratch("build");
    make(&mut app, ide, &dir);
    for config in ["dev", "release"] {
        let log = compile(&mut app, ide, config);
        eprintln!("--- {config}\n{log}");
        assert!(log.contains("Success. 0 error(s)"), "{config}:\n{log}");
        let exe = ocamllang::program_of(&dir).expect("the program");
        assert!(exe.is_file(), "{config}: {}", exe.display());
        run_headless(&dir, &exe);
    }
    finish(&dir);
}
