//! WSL targets, the profiler and code coverage (`features/{wsl,profiler,
//! coverage}.rs`, `remote/`, `profile/`, `coverage/`): their commands,
//! keys and pages; a profile shown as hot functions, a call tree, a flame
//! graph and heat marks; coverage as line marks and a file list; then,
//! where the tools are installed, real runs: the built-in sampler on a
//! busy program (Windows), the tests with coverage (llvm-tools or
//! cargo-llvm-cov), and a project built, run and debugged inside WSL
//! (skipped when WSL or its toolchain is absent).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::coverage::{Coverage, parse_lcov};
use final_forge::designer::ide::features::coverage::{self as cov, CoverageFeature};
use final_forge::designer::ide::features::debug::{DebugFeature, Phase};
use final_forge::designer::ide::features::profiler::{self as prf, ProfilerFeature};
use final_forge::designer::ide::features::wsl::{self as wslf, WslFeature};
use final_forge::designer::ide::features::{self, GutterGlyph};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::profile::{Frame, Profile};
use final_forge::remote::{Target, wsl};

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

fn project(tag: &str, main: &str, lib: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_rpc_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), format!("[package]\nname = \"rpc_{tag}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n")).unwrap();
    std::fs::write(dir.join("src/main.rs"), main).unwrap();
    if let Some(l) = lib {
        std::fs::write(dir.join("src/lib.rs"), l).unwrap();
    }
    dir
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
}

fn wait(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    done: impl Fn(&App, Handle<Ide>) -> bool,
) {
    let t0 = Instant::now();
    loop {
        app.pump(1);
        if done(app, ide) {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(secs),
            "timed out waiting for {what}; status: {:?}; messages: {:?}",
            app[ide].last_message,
            messages(app, ide)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn messages(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide]
        .messages
        .map(|m| app[m].items().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn output(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide]
        .output
        .map(|o| app[o].items().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn remote_profile_and_coverage_commands_keys_and_pages_are_registered() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let names: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    for n in [
        "Run: Profile",
        "Run: Profile with samply",
        "Run: Stop Profiling",
        "Run: Select Target (Local or WSL)",
        "Test: Run Tests with Coverage",
        "Test: Show Coverage in Editor",
        "Test: Clear Coverage",
        "View: Tool Windows: Analysis Windows: Profiler",
        "View: Tool Windows: Analysis Windows: Coverage",
        "Tools: WSL Toolchains",
        "WSL: Build and Run in WSL",
        "Profiler: Clear the Hot-Line Marks",
    ] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
    for (id, key) in [
        (prf::PROFILE, "Alt+F9"),
        (wslf::SELECT_TARGET, "Shift+Alt+F9"),
        (cov::RUN, "Shift+Alt+U"),
    ] {
        assert_eq!(
            app[ide].shortcut_of(IdeCommand::Ext(ExtCommand(id))),
            ShortCut::parse(key).unwrap(),
            "{id}"
        );
    }
    assert!(app[ide].page(prf::PAGE).is_some() && app[ide].page(cov::PAGE).is_some());
}

#[test]
fn profile_and_coverage_without_a_project_say_what_to_do_and_the_marks_toggle() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    exec(&mut app, ide, prf::PROFILE);
    assert!(
        app[ide].last_message.contains("Open a project"),
        "{}",
        app[ide].last_message
    );
    exec(&mut app, ide, cov::RUN);
    assert!(
        app[ide].last_message.contains("Open a project"),
        "{}",
        app[ide].last_message
    );
    exec(&mut app, ide, prf::STOP);
    assert!(
        app[ide].last_message.contains("Nothing is being profiled"),
        "{}",
        app[ide].last_message
    );
    // Coverage in the editor is on by default; the command toggles it.
    assert!(app[ide].command_checked(&app, IdeCommand::Ext(ExtCommand(cov::SHOW_MARKS))));
    exec(&mut app, ide, cov::SHOW_MARKS);
    assert!(!app[ide].command_checked(&app, IdeCommand::Ext(ExtCommand(cov::SHOW_MARKS))));
    exec(&mut app, ide, cov::SHOW_MARKS);
    assert_eq!(app[ide].active_target(), Target::Local);
}

fn frame(f: &str, file: &Path, line: u32) -> Frame {
    Frame {
        function: f.into(),
        module: "app.exe".into(),
        file: Some(file.to_path_buf()),
        line,
    }
}

#[test]
fn a_profile_shows_hot_functions_a_call_tree_a_flame_graph_and_heat_marks() {
    final_forge::register_languages();
    let main_src = "fn main() {\n    work();\n}\n\nfn work() {\n    for i in 0..10 {\n        hot(i);\n    }\n}\n\nfn hot(i: u64) -> u64 {\n    i * 2\n}\n";
    let dir = project("prof", main_src, None);
    let main = dir.join("src").join("main.rs");
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let mut p = Profile {
        tool: "test".into(),
        program: "app.exe".into(),
        interval_ms: 10.0,
        duration: Duration::from_secs(1),
        ..Default::default()
    };
    let mut ix = HashMap::new();
    let std_frame = Frame {
        function: "std::rt::lang_start".into(),
        module: "app.exe".into(),
        file: None,
        line: 0,
    };
    for _ in 0..8 {
        p.add_sample(
            &[
                frame("app::hot", &main, 12),
                frame("app::work", &main, 7),
                frame("app::main", &main, 2),
                std_frame.clone(),
            ],
            &mut ix,
        );
    }
    for _ in 0..2 {
        p.add_sample(
            &[
                frame("app::work", &main, 6),
                frame("app::main", &main, 2),
                std_frame.clone(),
            ],
            &mut ix,
        );
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<ProfilerFeature, _>(app, |f, ide, app| {
            f.show_profile(ide, app, p, Some(&dir))
        })
    });
    let f = app[ide].feature::<ProfilerFeature>().unwrap();
    let hot = f.hot_rows(&app);
    assert!(
        hot[1].contains("80.0%") && hot[1].contains("app::hot") && hot[1].contains("main.rs:12"),
        "{hot:?}"
    );
    let calls = f.call_rows(&app);
    assert!(
        calls
            .iter()
            .any(|r| r.contains("100.0%  std::rt::lang_start")),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|r| r.trim_start().starts_with("80.0%  app::hot")),
        "{calls:?}"
    );
    let flame = f.flame_rects();
    assert_eq!(flame[0].function, "all");
    assert!(
        flame
            .iter()
            .any(|r| r.function == "app::hot" && r.depth == 4),
        "{flame:?}"
    );
    assert_eq!(
        f.flame_frame_count(&app),
        flame.len(),
        "the FlameGraph control holds the same frames"
    );
    // Heat marks on the hot lines, with their share.
    let d = app[ide]
        .decorations_of(&app, &main, prf::LAYER)
        .expect("heat marks");
    let lines: Vec<usize> = d.gutter.iter().map(|g| g.line).collect();
    assert!(lines.contains(&11) && lines.contains(&5), "{lines:?}");
    assert!(d.gutter.iter().all(|g| g.glyph == GutterGlyph::Square));
    assert!(
        d.ghost
            .iter()
            .any(|g| g.line == 11 && g.text.contains("80.0%")),
        "{:?}",
        d.ghost
    );
    // Opening the file keeps them; Clear removes them.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    assert!(app[ide].decorations_of(&app, &main, prf::LAYER).is_some());
    exec(&mut app, ide, prf::CLEAR);
    assert!(
        app[ide]
            .decorations_of(&app, &main, prf::LAYER)
            .is_none_or(|d| d.is_empty())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn coverage_marks_lines_and_lists_files_least_covered_first() {
    final_forge::register_languages();
    let lib =
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\npub fn unused() -> i32 {\n    7\n}\n";
    let dir = project("covshow", "fn main() {}\n", Some(lib));
    let lib_path = dir.join("src").join("lib.rs");
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let lcov = "SF:src/lib.rs\nFNF:2\nFNH:1\nDA:1,2\nDA:2,2\nDA:5,0\nDA:6,0\nend_of_record\nSF:src/main.rs\nDA:1,1\nend_of_record\n";
    let mut c: Coverage = parse_lcov(lcov, &dir, &|p| PathBuf::from(p));
    c.tool = "test".into();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<CoverageFeature, _>(app, |f, ide, app| {
            f.show_coverage(ide, app, c, Some(&dir))
        })
    });
    let rows = app[ide].feature::<CoverageFeature>().unwrap().rows(&app);
    assert!(
        rows[0].contains("60.0%") && rows[0].contains("3 of 5"),
        "{rows:?}"
    );
    assert!(
        rows[1].contains("50.0%")
            && rows[1].contains("lib.rs")
            && rows[1].contains("functions 1/2"),
        "{rows:?}"
    );
    assert!(
        rows[2].contains("100.0%") && rows[2].contains("main.rs"),
        "{rows:?}"
    );
    let d = app[ide]
        .decorations_of(&app, &lib_path, cov::LAYER)
        .expect("coverage marks");
    assert_eq!(d.gutter.len(), 4);
    assert_eq!(d.backgrounds.len(), 4);
    assert_eq!(
        d.overview.iter().map(|o| o.line).collect::<Vec<_>>(),
        [4, 5]
    );
    assert!(
        app[ide].last_message.contains("60.0%"),
        "{}",
        app[ide].last_message
    );
    // Hidden and shown again without running.
    exec(&mut app, ide, cov::SHOW_MARKS);
    assert!(
        app[ide]
            .decorations_of(&app, &lib_path, cov::LAYER)
            .is_none_or(|d| d.is_empty())
    );
    exec(&mut app, ide, cov::SHOW_MARKS);
    assert_eq!(
        app[ide]
            .decorations_of(&app, &lib_path, cov::LAYER)
            .map(|d| d.gutter.len()),
        Some(4)
    );
    exec(&mut app, ide, cov::CLEAR);
    assert!(
        app[ide]
            .decorations_of(&app, &lib_path, cov::LAYER)
            .is_none_or(|d| d.is_empty())
    );
    assert!(
        app[ide]
            .feature::<CoverageFeature>()
            .unwrap()
            .rows(&app)
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

const BUSY: &str = "fn main() {\n    let t0 = std::time::Instant::now();\n    let mut x: u64 = 1;\n    while t0.elapsed().as_millis() < 1200 {\n        x = spin(x);\n    }\n    println!(\"done {x}\");\n}\n\n#[inline(never)]\nfn spin(mut x: u64) -> u64 {\n    for i in 0..50_000u64 {\n        x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(i));\n    }\n    x\n}\n";

/// Run > Profile on a real program: the built-in sampler (Windows) or
/// perf (Linux, when installed).
#[test]
#[ignore = "external: cargo and a profiler (the Windows sampler or perf)"]
fn profiling_a_real_program_finds_its_hot_function() {
    final_forge::register_languages();
    assert!(
        cargo_here()
            && (final_forge::profile::sampler::available()
                || final_forge::lang::find_on_path("perf").is_some()),
        "needs cargo and a profiler"
    );
    let dir = project("busy", BUSY, None);
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    exec(&mut app, ide, prf::PROFILE);
    wait(&mut app, ide, 600, "the profile", |app, i| {
        app[i]
            .feature::<ProfilerFeature>()
            .is_some_and(|f| f.profile.is_some())
            || app[i].last_message.contains("No samples")
    });
    let f = app[ide].feature::<ProfilerFeature>().unwrap();
    let p = f
        .profile
        .as_ref()
        .unwrap_or_else(|| panic!("{}", app[ide].last_message));
    let spin = p
        .hot_functions()
        .into_iter()
        .find(|h| h.function.contains("spin"))
        .expect("spin is hot");
    assert!(
        p.percent(spin.total_samples) > 50.0,
        "{:?}",
        p.hot_functions().iter().take(5).collect::<Vec<_>>()
    );
    assert!(
        spin.file.as_deref().is_some_and(|x| x.ends_with("main.rs")),
        "{:?}",
        spin.file
    );
    let main = dir.join("src").join("main.rs");
    assert!(
        app[ide]
            .decorations_of(&app, &main, prf::LAYER)
            .is_some_and(|d| !d.gutter.is_empty()),
        "heat marks on main.rs"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test > Run Tests with Coverage on a real crate (llvm-tools or
/// cargo-llvm-cov needed).
#[test]
#[ignore = "external: cargo and cargo-llvm-cov (or llvm-tools)"]
fn rust_tests_run_with_coverage() {
    final_forge::register_languages();
    assert!(
        cargo_here()
            && (final_forge::coverage::find_cargo_llvm_cov().is_some()
                || final_forge::coverage::llvm_tool("llvm-cov").is_some()),
        "needs cargo and LLVM coverage tools"
    );
    let lib = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\npub fn never() -> i32 {\n    let x = 6;\n    x + 1\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert_eq!(super::add(2, 3), 5);\n    }\n}\n";
    let dir = project(
        "covrun",
        "fn main() {\n    println!(\"{}\", rpc_covrun::add(1, 2));\n}\n",
        Some(lib),
    );
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    exec(&mut app, ide, cov::RUN);
    wait(&mut app, ide, 900, "the coverage", |app, i| {
        app[i]
            .feature::<CoverageFeature>()
            .is_some_and(|f| f.coverage.is_some())
            || app[i].last_message.contains("not") && !app[i].last_message.contains("Running")
    });
    let f = app[ide].feature::<CoverageFeature>().unwrap();
    let c = f
        .coverage
        .as_ref()
        .unwrap_or_else(|| panic!("{} / {:?}", app[ide].last_message, messages(&app, ide)));
    let libc = c.file(&dir.join("src").join("lib.rs")).unwrap_or_else(|| {
        panic!(
            "lib.rs in {:?}",
            c.files.iter().map(|f| &f.path).collect::<Vec<_>>()
        )
    });
    assert!(
        libc.lines.get(&2).is_some_and(|n| *n > 0),
        "add ran: {:?}",
        libc.lines
    );
    assert_eq!(
        libc.lines.get(&6),
        Some(&0),
        "never did not: {:?}",
        libc.lines
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first WSL distribution with cargo (`None`: skip).
fn wsl_with_cargo() -> Option<String> {
    wsl::distros()
        .into_iter()
        .find(|d| wsl::tools_cached(d).iter().any(|t| t.name == "cargo"))
}

const WSL_MAIN: &str = "fn main() {\n    let unused = 1;\n    let x = 40;\n    let y = x + 2;\n    println!(\"from linux: {} {y}\", std::env::consts::OS);\n}\n";

/// A WSL target: the build's warning reaches Problems at the Windows
/// file, F9 runs the program inside the distribution, and the debugger
/// (GDB in WSL) stops at a breakpoint given and shown as Windows paths.
#[test]
#[ignore = "external: a WSL distribution with cargo and gdb"]
fn a_wsl_target_builds_runs_and_debugs_inside_the_distribution() {
    final_forge::register_languages();
    let distro = wsl_with_cargo().expect("a WSL distribution with cargo");
    let dir = project("wsl", WSL_MAIN, None);
    let main = dir.join("src").join("main.rs");
    let (mut app, ide) = ide();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    let d2 = distro.clone();
    let root = dir.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<WslFeature, _>(app, |f, ide, app| {
            f.set_target(ide, app, &root, Target::Wsl(d2))
        })
    });
    assert_eq!(app[ide].active_target(), Target::Wsl(distro.clone()));
    let saved = std::fs::read_to_string(final_forge::workflow::runconfig::file_of(&dir)).unwrap();
    assert!(
        saved.contains(&format!("host = \"wsl:{distro}\"")),
        "{saved}"
    );
    // F9: built and run in the distribution.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    wait(&mut app, ide, 900, "the program in WSL", |app, i| {
        output(app, i).iter().any(|l| l.contains("from linux"))
    });
    let out = output(&app, ide).join("\n");
    assert!(out.contains("from linux: linux 42"), "{out}");
    let warn = app[ide]
        .build_messages
        .iter()
        .flatten()
        .find(|m| m.text.contains("unused"))
        .unwrap_or_else(|| panic!("the warning: {:?}", messages(&app, ide)));
    assert_eq!(
        warn.file
            .as_deref()
            .map(|p| p.to_string_lossy().to_lowercase()),
        Some(main.to_string_lossy().to_lowercase())
    );
    assert_eq!(warn.line, 2);
    // Debug: GDB inside WSL, when it is there.
    assert!(
        wsl::tools_cached(&distro).iter().any(|t| t.name == "gdb"),
        "no gdb in WSL {distro}"
    );
    wait(&mut app, ide, 60, "the program to end", |app, i| {
        !app[i].building
    });
    features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 3)
    });
    features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.start(ide, app, None)
    });
    let t0 = Instant::now();
    loop {
        app.pump(2);
        features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |f, ide, app| {
            f.poll(ide, app)
        });
        let f = app[ide].feature::<DebugFeature>().unwrap();
        if f.phase == Phase::Paused && !f.frames.is_empty() {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(300),
            "no stop in WSL; phase {:?}; console {:?}; messages {:?}",
            f.phase,
            f.console_lines(&app),
            messages(&app, ide)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let f = app[ide].feature::<DebugFeature>().unwrap();
    let top = &f.frames[0];
    assert_eq!(top.line, 4, "{:?}", f.frames);
    assert_eq!(
        top.path
            .as_deref()
            .map(|p| p.to_string_lossy().to_lowercase()),
        Some(main.to_string_lossy().to_lowercase()),
        "{:?}",
        f.frames
    );
    features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |f, ide, app| f.stop(ide, app));
    let t0 = Instant::now();
    while app[ide].feature::<DebugFeature>().unwrap().phase != Phase::Idle
        && t0.elapsed() < Duration::from_secs(30)
    {
        app.pump(2);
        features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |f, ide, app| {
            f.poll(ide, app)
        });
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
