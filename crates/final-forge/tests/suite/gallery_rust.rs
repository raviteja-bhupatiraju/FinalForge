//! The Rust "Skia / Material Gallery" template: its designed form and handlers, and the IDE building it for the
//! Skia run target in Debug and Release (the IDE's own New Items, Run Target and Build paths, driven from here).

use std::path::{Path, PathBuf};

use crate::support_ide::pump_until;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::workflow::android::RunTarget;

fn template() -> Wizard {
    final_forge::register_languages();
    Wizard::all()
        .into_iter()
        .find(|w| w.key() == Some("rust_skia_gallery"))
        .expect("the Rust gallery template is listed in New Items")
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff-gal-rust-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_rust_gallery_template_is_a_designed_form_with_handlers() {
    let w = template();
    assert_eq!(w.title(), "Rust: Skia / Material Gallery");
    let dir = scratch("files");
    let rfm = final_forge::lang::by_id("rust")
        .unwrap()
        .create_from_template("rust_skia_gallery", &dir)
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&rfm).unwrap(),
        final_forge::lang::common::gallery_rfm(true)
    );
    let unit = std::fs::read_to_string(rfm.with_extension("rs")).unwrap();
    for h in [
        "fn filled_button_click(",
        "fn dark_switch_change(",
        "fn nav_select(",
        "CLICKS.set(n)",
        "ccl::material::install(self, dark)",
        "PAGES.get(*args)",
        "args: &mut usize",
    ] {
        assert!(unit.contains(h), "{h}\n{unit}");
    }
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("\"material\""), "{manifest}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn messages(app: &App, ide: Handle<Ide>) -> String {
    let lines = |h: Option<Handle<ListBox>>| -> Vec<String> {
        h.map(|o| app[o].items().iter().map(|s| s.to_string()).collect())
            .unwrap_or_default()
    };
    format!(
        "status: {}\nmessages: {}\noutput: {}",
        app[ide].last_message,
        lines(app[ide].messages).join("\n"),
        lines(app[ide].output).join("\n")
    )
}

/// Builds the project open in the IDE with its Compile command in configuration `profile` and returns the program.
fn compile(app: &mut App, ide: Handle<Ide>, dir: &Path, profile: &str) -> PathBuf {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, profile));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Compile));
    pump_until(app, 3600, &format!("the {profile} build"), |app| {
        !app[ide].job_active()
    });
    let name = final_forge::designer::codegen::package_name(dir);
    let dirname = if profile == "dev" { "debug" } else { profile };
    // `CARGO_TARGET_DIR` (the build server sets one per lane) moves cargo's output out of the project.
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| dir.join("target"), PathBuf::from);
    let exe = target
        .join(dirname)
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        exe.is_file(),
        "{} was not built\n{}",
        exe.display(),
        messages(app, ide)
    );
    exe
}

/// New Items > Rust: Skia / Material Gallery, Run Target: Skia window, then Debug and Release builds through the IDE.
/// `cargo test -p final-forge --test suite rust_gallery_builds_debug_and_release_for_skia -- --ignored`
#[test]
#[ignore = "external: builds Skia with cargo twice (minutes, needs the network)"]
fn rust_gallery_builds_debug_and_release_for_skia() {
    let w = template();
    let dir = scratch("ide");
    // Quick release defaults (no fat LTO) as the build server uses; the project's own profile is otherwise unchanged.
    unsafe {
        std::env::set_var("CARGO_PROFILE_RELEASE_LTO", "thin");
        std::env::set_var("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16");
        std::env::set_var("FINAL_FORGE_ANDROID_DETECT", "0");
        // The Skia build script runs `curl`: the IDE's shim, made from the program (not from this test binary).
        std::env::set_var("FINAL_FORGE_CURL_EXE", env!("CARGO_BIN_EXE_final-forge"));
    }
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let settings = dir.join("settings").join("settings.txt");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    let project = dir.join("gallery");
    std::fs::create_dir_all(&project).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, w, &project))
        .expect("the IDE")
        .unwrap_or_else(|e| panic!("{e}"));
    with_feature::<RunTargetFeature, _>(&mut app, ide.id(), |f, i, app| {
        f.select(i, app, RunTarget::Skia)
    })
    .expect("the run target feature");
    assert!(
        final_forge::workflow::child_env_var("FINAL_FORGE_CCL_FEATURES").as_deref() == Some("skia"),
        "the Skia run target asks for ccl/skia"
    );
    let debug = compile(&mut app, ide, &project, "dev");
    let release = compile(&mut app, ide, &project, "release");
    println!(
        "debug {} bytes, release {} bytes",
        debug.metadata().unwrap().len(),
        release.metadata().unwrap().len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
