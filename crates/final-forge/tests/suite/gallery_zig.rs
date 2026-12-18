//! The "Zig: Skia / Material Gallery" template through the IDE's own paths: the project made as New Items makes
//! it, the Run target set to the Skia window, Debug and Release built and run as F9 does (the CCL runtime is
//! built once with Skia and Material), then the program run headless on Skia with a script: a screenshot, a
//! click on the filled button (its handler writes the app bar's title), another screenshot.
//!
//! Slow and needs Zig, Rust and the network (Skia's prebuilt binaries): run with
//! `cargo test -p final-forge --test suite gallery_zig -- --ignored`.

use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::runtarget::RunTargetFeature;
use final_forge::designer::ide::features::with_feature;
use final_forge::designer::ide::tools::project_templates;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::workflow::android::RunTarget;

fn ide() -> (App, Handle<Ide>) {
    static ONCE: Once = Once::new();
    // No real adb in the tests (set before the first IDE is made).
    ONCE.call_once(|| unsafe {
        std::env::set_var("FINAL_FORGE_ANDROID_DETECT", "0");
        // skia-bindings runs `curl`: the shim is the real executable (a test binary cannot act as curl).
        std::env::set_var("FINAL_FORGE_CURL_EXE", env!("CARGO_BIN_EXE_final-forge"));
    });
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let settings = std::env::temp_dir()
        .join(format!("ff_gallery_zig_settings_{}", std::process::id()))
        .join("settings.txt");
    let _ = std::fs::remove_dir_all(settings.parent().unwrap());
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings));
    (app, ide)
}

fn output(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .output
        .map(|o| {
            app[o]
                .items()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// The Messages pane (compiler errors and warnings), one per line.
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

fn tool_here(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// F9 in the IDE on the open project with `profile` ("dev" or "release"): the program the Skia target would start.
fn build_and_launch(
    app: &mut App,
    ide: Handle<Ide>,
    profile: &str,
) -> (PathBuf, Vec<(String, String)>, Vec<String>) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_build_config(app, profile));
    with_feature::<RunTargetFeature, _>(app, ide.id(), |f, _, _| f.launches.clear());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    let t0 = Instant::now();
    loop {
        app.pump(1);
        let launched = with_feature::<RunTargetFeature, _>(app, ide.id(), |f, _, _| {
            f.launches.first().cloned()
        });
        if let Some(l) = launched.flatten() {
            return (l.program, l.env, l.args);
        }
        assert!(
            t0.elapsed() < Duration::from_secs(2400)
                && (app[ide].building || t0.elapsed() < Duration::from_secs(5)),
            "no program was started for {profile}; status: {:?}\n{}\n{}",
            app[ide].last_message,
            messages(app, ide),
            output(app, ide)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs the program headless on Skia with `script`; the screenshots are in `dir`.
fn run_headless(exe: &Path, dir: &Path, script: &str) -> String {
    let out = std::process::Command::new(exe)
        .current_dir(dir)
        .env("CCL_WIDGETSET", "skia-headless")
        .env("CCL_SKIA_SIZE", "411x740@1")
        .env("CCL_SKIA_SCRIPT", script)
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
#[ignore = "external: builds the CCL runtime with Skia and two Zig programs (minutes, needs Zig, Rust and the network)"]
fn the_zig_gallery_builds_in_debug_and_release_and_its_handler_runs_on_skia() {
    assert!(tool_here("zig"), "zig not found");
    let (mut app, ide) = ide();
    let wizard = project_templates()
        .into_iter()
        .find(|(k, _)| *k == "zig_skia_gallery")
        .expect("the template is in New Items")
        .1;
    let dir = std::env::temp_dir()
        .join(format!("ff-gallery-zig-{}", std::process::id()))
        .join("gallery");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let made = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, wizard, &dir))
        .unwrap();
    app.sync();
    made.unwrap_or_else(|e| panic!("making the project: {e}"));
    with_feature::<RunTargetFeature, _>(&mut app, ide.id(), |f, i, app| {
        f.dry_run = true;
        f.select(i, app, RunTarget::Skia);
    })
    .expect("the run target feature");

    for profile in ["dev", "release"] {
        let (exe, env, args) = build_and_launch(&mut app, ide, profile);
        assert!(exe.is_file(), "{profile}: {}", exe.display());
        assert!(args.contains(&"--widgetset=skia".to_string()), "{args:?}");
        assert!(
            env.contains(&("CCL_WIDGETSET".to_string(), "skia".to_string())),
            "{env:?}"
        );
        let (before, after) = (
            dir.join(format!("{profile}-0.png")),
            dir.join(format!("{profile}-1.png")),
        );
        let script = format!(
            "wait 400; shot {}; click filledButton; wait 300; shot {}; quit",
            before.display(),
            after.display()
        );
        run_headless(&exe, &dir, &script);
        let (a, b) = (
            std::fs::read(&before).unwrap(),
            std::fs::read(&after).unwrap(),
        );
        assert!(a.len() > 1000, "{profile}: a screenshot");
        assert_ne!(a, b, "{profile}: the click changed the app bar's title");
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.close_project_now(app));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
