//! Debugger step filters (`features/stepfilter.rs`, `features/debug.rs`): Step Into that lands in
//! library code (outside the workspace roots, or matching `skipFiles`) steps out again, user
//! frames are left alone, the option turns it off, the Call Stack dims skipped frames and the
//! limit stops a frame that keeps stepping into library code.  The scripted adapter enters
//! library frames for a Step Into on a line marked `fake:lib=N`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::debug::{self, fake};
use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
use final_forge::designer::ide::features::stepfilter;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

const MAIN: &str = "fn main() {\n    let x = 42; // fake:lib=2\n    let v = vec![1, 2, 3];\n    let y = x + 1; // plain\n    println!(\"{y}\");\n}\n";

fn with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App) -> R,
) -> R {
    features::with_feature::<DebugFeature, _>(app, ide.id(), f).expect("the debug feature")
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
}

fn wait_for(
    app: &mut App,
    ide: Handle<Ide>,
    what: &str,
    cond: impl Fn(&DebugFeature, &App) -> bool,
) {
    let t = Instant::now();
    loop {
        app.pump(2);
        with(app, ide, |f, ide, app| f.poll(ide, app));
        if cond(app[ide].feature::<DebugFeature>().unwrap(), app) {
            return;
        }
        if t.elapsed() > Duration::from_secs(10) {
            let f = app[ide].feature::<DebugFeature>().unwrap();
            panic!(
                "timed out waiting for {what}; phase {:?}; status {:?}; stack {:?}",
                f.phase,
                app[ide].last_message,
                f.stack_rows(app)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A project whose breakpoint (on 1-based `line`) the scripted adapter stops at; paused there.
fn paused_at(
    tag: &str,
    main: &str,
    line: usize,
    before: impl FnOnce(&Path),
) -> (App, Handle<Ide>, PathBuf) {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let dir = std::env::temp_dir().join(format!("ff_stepfilter_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{tag}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    )
    .unwrap();
    let file = dir.join("src").join("main.rs");
    std::fs::write(&file, main).unwrap();
    before(&dir);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &file,
            Some(TextPos::new(line - 1, 4))
        ))
        .unwrap()
    );
    exec(&mut app, ide, dbg::TOGGLE_BP);
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        )
    });
    wait_for(&mut app, ide, "the first stop", |f, app| {
        f.phase == Phase::Paused && !f.stack_rows(app).is_empty()
    });
    (app, ide, dir)
}

fn step_into_and_settle(app: &mut App, ide: Handle<Ide>, what: &str) {
    exec(app, ide, dbg::STEP_INTO);
    wait_for(app, ide, what, |f, app| {
        f.phase == Phase::Paused && !f.stack_rows(app).is_empty()
    });
    // Skipped steps are a chain of stops: give it time to end.
    for _ in 0..60 {
        app.pump(2);
        with(app, ide, |f, ide, app| f.poll(ide, app));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn top_frame(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .feature::<DebugFeature>()
        .unwrap()
        .stack_rows(app)
        .into_iter()
        .find(|r| r.contains(':') && r.starts_with(['>', ' ']))
        .unwrap_or_default()
}

#[test]
fn step_into_library_code_steps_out_and_says_so() {
    let (mut app, ide, dir) = paused_at("sf1", MAIN, 2, |_| {});
    step_into_and_settle(&mut app, ide, "the filtered step");
    let f = app[ide].feature::<DebugFeature>().unwrap();
    let rows = f.stack_rows(&app);
    assert!(
        !rows.iter().any(|r| r.contains("serde::de::visit")),
        "no library frame is left: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r.contains("fake::main") && r.contains("main.rs:2")),
        "{rows:?}"
    );
    assert_eq!(f.step_filter.last_skipped, 2);
    assert!(
        app[ide].last_message.contains("Skipped 2 library frames"),
        "{}",
        app[ide].last_message
    );
    // The frame without source is dimmed.
    assert!(
        f.dimmed_stack_rows(&app)
            .iter()
            .any(|r| r.contains("std::rt::lang_start")),
        "{:?}",
        f.dimmed_stack_rows(&app)
    );
    assert!(
        !f.dimmed_stack_rows(&app)
            .iter()
            .any(|r| r.contains("fake::main"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_frames_are_unaffected() {
    let (mut app, ide, dir) = paused_at("sf2", MAIN, 4, |_| {});
    step_into_and_settle(&mut app, ide, "a step in user code");
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.step_filter.last_skipped, 0);
    assert!(
        top_frame(&app, ide).contains("fake::main"),
        "{:?}",
        f.stack_rows(&app)
    );
    assert!(
        !app[ide].last_message.contains("Skipped"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turning_the_option_off_restores_entering_library_frames() {
    let (mut app, ide, dir) = paused_at("sf3", MAIN, 2, |_| {});
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, stepfilter::SET_SKIP_LIBS, "false")
    });
    step_into_and_settle(&mut app, ide, "the unfiltered step");
    let f = app[ide].feature::<DebugFeature>().unwrap();
    let rows = f.stack_rows(&app);
    assert!(
        rows.iter().any(|r| r.contains("serde::de::visit_1")),
        "{rows:?}"
    );
    assert_eq!(f.step_filter.last_skipped, 0);
    assert!(f.dimmed_stack_rows(&app).is_empty(), "nothing is dimmed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_limit_stops_a_frame_that_keeps_stepping_into_library_code() {
    let main = MAIN.replace("fake:lib=2", "fake:lib=30");
    let (mut app, ide, dir) = paused_at("sf4", &main, 2, |_| {});
    step_into_and_settle(&mut app, ide, "the limited step");
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.step_filter.last_skipped, stepfilter::LIMIT);
    assert!(f.step_filter.limit_hit);
    let rows = f.stack_rows(&app);
    assert!(
        rows.iter().any(|r| r.contains("serde::de::visit_9")),
        "{rows:?}"
    );
    assert!(
        app[ide].last_message.contains("still library code"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn skip_files_patterns_skip_frames_even_with_libraries_allowed() {
    // The patterns live in .forge/debug.json beside the breakpoints, which must keep them.
    let (mut app, ide, dir) = paused_at("sf5", MAIN, 2, |dir| {
        std::fs::create_dir_all(dir.join(".forge")).unwrap();
        std::fs::write(
            dir.join(".forge/debug.json"),
            "{\"skipFiles\": [\"**/serde-1.0.200/**\"]}",
        )
        .unwrap();
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, stepfilter::SET_SKIP_LIBS, "false")
    });
    let saved = std::fs::read_to_string(dir.join(".forge/debug.json")).unwrap();
    assert!(
        saved.contains("skipFiles") && saved.contains("breakpoints"),
        "{saved}"
    );
    step_into_and_settle(&mut app, ide, "the pattern step");
    let f = app[ide].feature::<DebugFeature>().unwrap();
    assert_eq!(f.step_filter.last_skipped, 2, "{:?}", f.stack_rows(&app));
    assert!(top_frame(&app, ide).contains("fake::main"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_toggle_command_flips_the_setting() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(stepfilter::skip_libraries(&app[ide]), "on by default");
    exec(&mut app, ide, stepfilter::TOGGLE);
    assert!(!stepfilter::skip_libraries(&app[ide]));
    exec(&mut app, ide, stepfilter::TOGGLE);
    assert!(stepfilter::skip_libraries(&app[ide]));
}
