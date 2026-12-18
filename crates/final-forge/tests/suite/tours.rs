//! The language tours (`lang::tours`, `features/tour.rs`): each tour is
//! written whole with every lesson listed, the IDE opens one, steps
//! through its lessons and continues where the learner stopped, New
//! Items lists them; and (ignored: they need the compilers and take
//! minutes) the Rust tour builds and passes `cargo test`, every Nim
//! lesson passes `nim c -r`, the Zig tour passes `zig build test`, every
//! Craw lesson runs in `craw repl`, and F9 runs the active lesson.
//!
//! The external tests build in `FINAL_FORGE_TOUR_TARGET` when it is set
//! (one folder for every tour's build output), else in the temp folder.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features;
use final_forge::designer::ide::features::runcfg::RunConfigFeature;
use final_forge::designer::ide::features::tour::{self, TourFeature};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::{self, tours};

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs_tour_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Where the external tests put build output.
fn target_root() -> PathBuf {
    std::env::var_os("FINAL_FORGE_TOUR_TARGET")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("rs_tour_target"))
}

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

fn run(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
}

fn active(app: &App, ide: Handle<Ide>) -> Option<PathBuf> {
    app[ide].active_path(app)
}

/// The lesson files of the folder `dir` (`lesson*.<ext>`), sorted.
fn lesson_files(dir: &Path, ext: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("lesson") && n.ends_with(&format!(".{ext}")))
        .collect();
    v.sort();
    v
}

#[test]
fn every_tour_is_made_with_all_its_lessons() {
    final_forge::register_languages();
    for def in tours::TOURS {
        let dir = scratch(def.lang);
        let first = tours::create(def.lang, &dir).unwrap();
        let tour = tours::load(&dir).expect("tour.toml");
        assert_eq!(tour.language, def.lang);
        assert_eq!(first, dir.join(&tour.lessons[0].file));
        assert_eq!(
            lang::of_project(&dir).map(|l| l.id()),
            Some(def.lang),
            "the IDE sees a {} project",
            def.lang
        );
        assert!(dir.join("README.md").is_file(), "{} README", def.lang);
        if def.lang == "go" {
            // A Go lesson is a package in a folder of its own (lessons/lessonNN_topic/).
            go_tour_is_complete(&dir, &tour);
            assert!(tours::create(def.lang, &dir).is_err());
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        let (lesson_dir, ext) = match def.lang {
            "rust" => (dir.join("lessons"), "rs"),
            "nim" => (dir.join("lessons"), "nim"),
            "craw" => (dir.join("lessons"), "craw"),
            _ => (dir.join("lessons"), "zig"),
        };
        // Every lesson file is listed, in order, and every listed one is there.
        let listed: Vec<String> = tour
            .lessons
            .iter()
            .map(|l| {
                Path::new(&l.file)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        // (Craw's lessons share a helper module, which is no lesson.)
        let on_disk: Vec<String> = lesson_files(&lesson_dir, ext)
            .into_iter()
            .filter(|n| !(def.lang == "craw" && n.contains("textutil")))
            .collect();
        assert_eq!(
            on_disk, listed,
            "{}: the lessons on disk are the ones tour.toml lists",
            def.lang
        );
        let (test_mark, exercise_mark) = match def.lang {
            "rust" => ("#[test]", "#[ignore"),
            "nim" => ("test \"", "tryExercises"),
            "craw" => ("[OK]", "[SKIPPED]"),
            _ => ("test \"", "error.SkipZigTest"),
        };
        for (i, l) in tour.lessons.iter().enumerate() {
            assert_eq!(l.number(), Some(i as u32 + 1));
            let text = std::fs::read_to_string(dir.join(&l.file)).unwrap();
            assert!(
                text.contains(&format!("Lesson {}", i + 1))
                    || text.contains(&format!("Lesson {:02}", i + 1)),
                "{} names its lesson number",
                l.file
            );
            assert!(text.contains(test_mark), "{} has tests", l.file);
            assert!(
                text.contains("TODO") && text.contains(exercise_mark),
                "{} has exercises with tests that are off until checked",
                l.file
            );
            assert!(!l.title.is_empty());
        }
        // No build output was compiled in.
        for (path, _) in tours::files(def.lang) {
            assert!(
                !["target/", "zig-out/", ".zig-cache/", "bin/", "nimcache/"]
                    .iter()
                    .any(|d| path.starts_with(d))
                    && !path.ends_with("Cargo.lock"),
                "{path} is build output"
            );
        }
        // A folder holding a project is not overwritten.
        assert!(tours::create(def.lang, &dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn new_items_and_the_assistant_offer_the_tours() {
    final_forge::register_languages();
    let all = Wizard::all();
    for key in ["rust_tour", "nim_tour", "zig_tour", "craw_tour", "go_tour"] {
        let w = all
            .iter()
            .copied()
            .find(|w| w.key() == Some(key))
            .unwrap_or_else(|| panic!("{key} in New Items"));
        assert!(
            w.makes_project() && w.page() == 2,
            "{key} is a sample that makes a project"
        );
        assert!(w.description().contains("lessons"));
    }
    // The assistant's new_project makes one in the folder it names.
    let (mut app, ide) = ide();
    let dir = scratch("wizard");
    let w = all
        .iter()
        .copied()
        .find(|w| w.key() == Some("nim_tour"))
        .unwrap();
    let msg = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, w, &dir))
        .unwrap()
        .unwrap();
    assert!(msg.contains("Learn Nim"), "{msg}");
    assert_eq!(
        active(&app, ide),
        Some(dir.join("lessons").join("lesson01_hello.nim"))
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::CloseProject));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ide_opens_a_tour_steps_through_it_and_continues_it() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = scratch("open");
    let msg = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.open_tour(app, "zig", &dir))
        .unwrap()
        .unwrap();
    assert!(msg.starts_with("Made the Zig Tour"), "{msg}");
    assert_eq!(app[ide].project_root.as_deref(), Some(dir.as_path()));
    let lesson = |n: &str| dir.join("lessons").join(n);
    assert_eq!(active(&app, ide), Some(lesson("lesson01_hello.zig")));
    let next = IdeCommand::Ext(ExtCommand(tour::NEXT));
    let previous = IdeCommand::Ext(ExtCommand(tour::PREVIOUS));
    run(&mut app, ide, next);
    assert_eq!(active(&app, ide), Some(lesson("lesson02_values.zig")));
    assert!(
        app[ide].last_message.contains("lesson 2 of"),
        "{}",
        app[ide].last_message
    );
    run(&mut app, ide, next);
    run(&mut app, ide, previous);
    run(&mut app, ide, previous);
    assert_eq!(active(&app, ide), Some(lesson("lesson01_hello.zig")));
    run(&mut app, ide, previous);
    assert_eq!(
        active(&app, ide),
        Some(lesson("lesson01_hello.zig")),
        "nothing before the first lesson"
    );
    // Lessons done: the tour continues at the first one not done.
    tours::mark_done(&dir, "lesson01_hello").unwrap();
    tours::mark_done(&dir, "lesson01_hello").unwrap();
    assert_eq!(tours::done(&dir), ["lesson01_hello"]);
    run(&mut app, ide, IdeCommand::CloseProject);
    std::fs::write(lesson("lesson02_values.zig"), "// my own work\n").unwrap();
    let msg = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.open_tour(app, "zig", &dir))
        .unwrap()
        .unwrap();
    assert!(
        msg.starts_with("Continuing the Zig Tour") && msg.contains("lesson 2 (1 done)"),
        "{msg}"
    );
    assert_eq!(active(&app, ide), Some(lesson("lesson02_values.zig")));
    assert_eq!(
        std::fs::read_to_string(lesson("lesson02_values.zig")).unwrap(),
        "// my own work\n",
        "the learner's work is kept"
    );
    // A folder picked for a tour: an empty one is used, another gets a tour folder.
    assert_eq!(
        tours::folder_for("rust", &dir.join("missing")),
        dir.join("missing")
    );
    assert_eq!(tours::folder_for("rust", &dir), dir.join("rust-tour"));
    assert_eq!(tours::folder_for("zig", &dir), dir);
    run(&mut app, ide, IdeCommand::CloseProject);
    let _ = std::fs::remove_dir_all(&dir);
}

fn output(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide]
        .output
        .map(|o| app[o].items().iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// Pumps until `done` holds (or panics after `secs`).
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
            "timed out waiting for {what}; status: {:?}; output: {:?}",
            app[ide].last_message,
            output(app, ide)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// F9 with lesson `file` active builds and runs that lesson, and Check
/// Lesson reports it not done (its exercises are not solved).
fn f9_runs_the_lesson(lang: &str, file: &str, stem: &str) {
    let (mut app, ide) = ide();
    let dir = scratch(&format!("f9_{lang}"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_tour(app, lang, &dir))
        .unwrap()
        .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &dir.join(file), None))
            .unwrap()
    );
    run(&mut app, ide, IdeCommand::RunApp);
    assert_eq!(
        app[ide].feature::<TourFeature>().unwrap().runs.last(),
        Some(&(lang.to_string(), stem.to_string()))
    );
    wait(&mut app, ide, 600, "the lesson's run", |app, ide| {
        app[ide]
            .feature::<RunConfigFeature>()
            .unwrap()
            .launches
            .iter()
            .any(|(_, exe, _, _)| exe.file_stem().is_some_and(|s| s == stem))
    });
    wait(&mut app, ide, 60, "its end", |app, ide| {
        output(app, ide)
            .iter()
            .any(|l| l.starts_with("Process exited"))
    });
    let out = output(&app, ide);
    assert!(
        out.iter().any(|l| l == "Process exited with code 0.") && out.len() > 4,
        "the lesson ran: {out:?}"
    );
    run(&mut app, ide, IdeCommand::Ext(ExtCommand(tour::CHECK)));
    wait(&mut app, ide, 600, "Check Lesson", |app, ide| {
        app[ide].feature::<TourFeature>().unwrap().checked.is_some()
    });
    assert_eq!(
        app[ide].feature::<TourFeature>().unwrap().checked,
        Some((stem.to_string(), false)),
        "unsolved exercises: {}",
        app[ide].last_message
    );
    assert!(tours::done(&dir).is_empty());
    run(&mut app, ide, IdeCommand::CloseProject);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: builds a Zig lesson (needs zig on the PATH)"]
fn f9_runs_the_active_zig_lesson() {
    final_forge::register_languages();
    if lang::find_on_path("zig").is_none() {
        eprintln!("zig is not installed: skipped");
        return;
    }
    f9_runs_the_lesson(
        "zig",
        "lessons/lesson05_functions.zig",
        "lesson05_functions",
    );
}

#[test]
#[ignore = "external: builds a Nim lesson (needs nim on the PATH)"]
fn f9_runs_the_active_nim_lesson() {
    final_forge::register_languages();
    if nim().is_none() {
        eprintln!("nim is not installed: skipped");
        return;
    }
    f9_runs_the_lesson("nim", "lessons/lesson05_procs.nim", "lesson05_procs");
}

#[test]
#[ignore = "external: builds a Rust lesson with cargo"]
fn f9_runs_the_active_rust_lesson() {
    final_forge::register_languages();
    // SAFETY: the test's own variable, set before the IDE starts cargo.
    unsafe { std::env::set_var("CARGO_TARGET_DIR", target_root().join("rust-f9")) };
    f9_runs_the_lesson(
        "rust",
        "lessons/lesson04_functions.rs",
        "lesson04_functions",
    );
}

/// Runs `cmd`, returning (success, stdout + stderr).
fn output_of(cmd: &mut Command) -> (bool, String) {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
#[ignore = "external: cargo test on the whole Rust tour (a few minutes)"]
fn the_rust_tour_builds_and_its_tests_pass() {
    final_forge::register_languages();
    let dir = scratch("cargo");
    tours::create("rust", &dir).unwrap();
    let target = target_root().join("rust");
    let (ok, log) = output_of(
        Command::new("cargo")
            .args(["test", "--quiet"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target),
    );
    assert!(ok, "cargo test failed:\n{log}");
    let passed: usize = log
        .lines()
        .filter_map(|l| l.split("test result: ok. ").nth(1))
        .filter_map(|r| r.split(' ').next()?.parse::<usize>().ok())
        .sum();
    let ignored: usize = log
        .lines()
        .filter_map(|l| l.split(" passed; 0 failed; ").nth(1))
        .filter_map(|r| r.split(' ').next()?.parse::<usize>().ok())
        .sum();
    eprintln!("Rust tour: {passed} tests passed, {ignored} exercise tests ignored");
    assert!(
        passed > 30 && ignored > 30,
        "examples and exercises are tested: {passed} passed, {ignored} ignored"
    );
    // Every lesson runs.
    let (ok, log) = output_of(
        Command::new("cargo")
            .args(["build", "--bins", "--quiet"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", &target),
    );
    assert!(ok, "{log}");
    for l in tours::load(&dir).unwrap().lessons {
        let exe =
            target
                .join("debug")
                .join(format!("{}{}", l.stem(), std::env::consts::EXE_SUFFIX));
        let (ok, log) = output_of(Command::new(&exe).current_dir(&dir));
        assert!(ok && !log.trim().is_empty(), "{} runs:\n{log}", l.stem());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nim's compiler: beside nimble where the IDE finds it, else on the PATH.
fn nim() -> Option<PathBuf> {
    let nimble = lang::by_id("nim")?.toolchain()?.locate("");
    nimble
        .map(|n| n.with_file_name(format!("nim{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .or_else(|| lang::find_on_path("nim"))
}

#[test]
#[ignore = "external: compiles and runs every Nim lesson (needs nim)"]
fn every_nim_lesson_compiles_and_passes() {
    final_forge::register_languages();
    let Some(nim) = nim() else {
        eprintln!("nim is not installed: skipped");
        return;
    };
    let dir = scratch("nim");
    tours::create("nim", &dir).unwrap();
    let out = target_root().join("nim");
    // The MinGW gcc of a Nim installed from its archive, as the IDE adds it.
    let mut dirs: Vec<PathBuf> = nim
        .parent()
        .and_then(Path::parent)
        .map(|d| d.join("dist").join("mingw64").join("bin"))
        .into_iter()
        .collect();
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(dirs).unwrap();
    let (mut ok_total, mut skipped_total) = (0, 0);
    for l in tours::load(&dir).unwrap().lessons {
        let (ok, log) = output_of(
            Command::new(&nim)
                .args(["c", "-r", "--hints:off"])
                .arg(format!(
                    "--nimcache:{}",
                    out.join("nimcache").join(l.stem()).display()
                ))
                .arg(format!("--outdir:{}", out.join("bin").display()))
                .arg(&l.file)
                .env("PATH", &path)
                .current_dir(&dir),
        );
        assert!(ok && !log.contains("[FAILED]"), "{} fails:\n{log}", l.file);
        ok_total += log.matches("[OK]").count();
        skipped_total += log.matches("[SKIPPED]").count();
    }
    eprintln!("Nim tour: {ok_total} checks passed, {skipped_total} exercise tests skipped");
    assert!(ok_total > 25 && skipped_total > 25);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: zig build and zig build test on the Zig tour (needs zig)"]
fn the_zig_tour_builds_and_its_tests_pass() {
    final_forge::register_languages();
    let Some(zig) = lang::find_on_path("zig") else {
        eprintln!("zig is not installed: skipped");
        return;
    };
    let dir = scratch("zig");
    tours::create("zig", &dir).unwrap();
    let out = target_root().join("zig");
    // A fresh local cache: cached test runs do not report their skips.
    let _ = std::fs::remove_dir_all(out.join("cache"));
    let cache = |cmd: &mut Command| {
        // zig build takes its global cache from the environment.
        cmd.arg("--cache-dir")
            .arg(out.join("cache"))
            .arg("-p")
            .arg(out.join("out"))
            .env("ZIG_GLOBAL_CACHE_DIR", out.join("global"))
            .current_dir(&dir);
    };
    let mut c = Command::new(&zig);
    c.args(["build", "test", "--summary", "all"]);
    cache(&mut c);
    let (ok, log) = output_of(&mut c);
    assert!(ok, "zig build test failed:\n{log}");
    let summary = log
        .lines()
        .filter(|l| l.contains("tests passed") || l.contains("Build Summary"))
        .collect::<Vec<_>>()
        .join(" | ");
    eprintln!("Zig tour: {summary}");
    assert!(
        tours::skipped(&log) > 25,
        "the unsolved exercises skip themselves:\n{log}"
    );
    let mut c = Command::new(&zig);
    c.arg("build");
    cache(&mut c);
    let (ok, log) = output_of(&mut c);
    assert!(ok, "zig build failed:\n{log}");
    for l in tours::load(&dir).unwrap().lessons {
        let exe = out.join("out").join("bin").join(format!(
            "{}{}",
            l.stem(),
            std::env::consts::EXE_SUFFIX
        ));
        let (ok, log) = output_of(Command::new(&exe).current_dir(&dir));
        assert!(ok && !log.trim().is_empty(), "{} runs:\n{log}", l.stem());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Craw tour against the Craw tools it ships with (its `scripts/verify.sh`, in the
/// interpreter): every solution runs clean and prints exactly its `expected/` output, and every
/// lesson runs with its exercises `[SKIPPED]` and none `[FAILED]`.  The lesson that asks for the
/// compiler (`run = "craw"`) is left to the Rust interop tests.
#[test]
#[ignore = "external: runs every Craw lesson and solution with craw repl (needs craw)"]
fn every_craw_lesson_runs_and_its_solution_prints_the_expected_output() {
    use final_forge::designer::ide::features::craw::lesson_runs_compiled;
    final_forge::register_languages();
    let craw = final_forge::lang::craw::find_tool("craw", "")
        .expect("craw (the Craw tools) is not installed");
    let dir = scratch("craw");
    tours::create("craw", &dir).unwrap();
    let env = final_forge::lang::craw::run_env("");
    let repl = |folder: &str, file: &str| {
        let out = Command::new(&craw)
            .args(["repl", file])
            .current_dir(dir.join(folder))
            .envs(env.iter().cloned())
            .env("CRAW_UI_WIDGETSET", "nogui")
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.success(), text(&out.stdout), text(&out.stderr))
    };
    let mut bad = Vec::new();
    for l in tours::load(&dir).unwrap().lessons {
        if lesson_runs_compiled(&dir, &l.file) {
            continue;
        }
        let name = Path::new(&l.file)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let want = std::fs::read_to_string(dir.join("expected").join(format!("{}.out", l.stem())))
            .unwrap();
        let (ok, out, err) = repl("solutions", &name);
        if !ok || out.trim_end() != want.trim_end() {
            bad.push(format!("solutions/{name}: exit ok {ok}\n{err}"));
        }
        let (ok, out, err) = repl("lessons", &name);
        if !ok || out.contains("[FAILED]") || !out.contains("[SKIPPED]") {
            bad.push(format!("lessons/{name}: exit ok {ok}\n{err}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Go tour on disk: a module, a package per lesson with its tests, the
/// solutions and the expected output of each lesson.
fn go_tour_is_complete(dir: &Path, tour: &tours::Tour) {
    assert!(
        dir.join("go.mod").is_file() && dir.join("internal").join("tour").join("tour.go").is_file()
    );
    let lessons = dir.join("lessons");
    let mut on_disk: Vec<String> = std::fs::read_dir(&lessons)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let listed: Vec<String> = tour.lessons.iter().map(|l| l.stem()).collect();
    assert_eq!(
        on_disk, listed,
        "the lesson folders are the lessons tour.toml lists"
    );
    for (i, l) in tour.lessons.iter().enumerate() {
        let stem = l.stem();
        assert_eq!(l.number(), Some(i as u32 + 1));
        assert_eq!(
            l.file,
            format!("lessons/{stem}/{stem}.go"),
            "a lesson is lessons/<stem>/<stem>.go"
        );
        let text = std::fs::read_to_string(dir.join(&l.file)).unwrap();
        let tests =
            std::fs::read_to_string(lessons.join(&stem).join(format!("{stem}_test.go"))).unwrap();
        assert!(
            text.contains(&format!("Lesson {:02}", i + 1)),
            "{} names its lesson number",
            l.file
        );
        assert!(
            text.contains("TODO") && text.contains("package main") && text.contains("func main()"),
            "{} has exercises and runs",
            l.file
        );
        assert!(
            tests.contains("func Test") && tests.contains("tour.Exercise(t)"),
            "{stem} has tests, and its exercises' are off until checked"
        );
        assert!(
            dir.join("_solutions")
                .join(&stem)
                .join(format!("{stem}.go"))
                .is_file(),
            "{stem} has a solution"
        );
        assert!(
            dir.join("expected").join(format!("{stem}.out")).is_file(),
            "{stem} has its expected output"
        );
        assert!(!l.title.is_empty());
    }
}

/// The `go` of the test machine: on the PATH, else Go's usual folders.
fn go() -> Option<PathBuf> {
    lang::go::find_go("")
}

/// Runs `go` in `dir` with the environment the IDE gives it.
fn go_in(go: &Path, dir: &Path, args: &[&str]) -> (bool, String) {
    output_of(
        Command::new(go)
            .args(args)
            .current_dir(dir)
            .envs(lang::go::go_env(go)),
    )
}

#[test]
#[ignore = "external: go run / go test on every Go lesson, starter and solution (needs go)"]
fn every_go_lesson_fails_its_check_unsolved_and_passes_solved() {
    final_forge::register_languages();
    let Some(go) = go() else {
        eprintln!("go is not installed: skipped");
        return;
    };
    let dir = scratch("go_lessons");
    tours::create("go", &dir).unwrap();
    let tour = tours::load(&dir).unwrap();
    // A fresh tour is green: the exercises' tests are off.
    let (ok, log) = go_in(&go, &dir, &["test", "-count=1", "./..."]);
    assert!(ok, "go test ./... on the fresh tour:\n{log}");
    let (mut solved, mut unsolved) = (0, 0);
    for l in &tour.lessons {
        let stem = l.stem();
        // Unsolved: the lesson runs, but Check Lesson fails.
        let (ok, log) = go_in(
            &go,
            &dir,
            &["run", &tours::run_build("go", l).unwrap().0[3]],
        );
        assert!(ok, "{stem} runs unsolved:\n{log}");
        let check: Vec<String> = tours::check_args("go", l);
        let args: Vec<&str> = check.iter().map(String::as_str).collect();
        let (ok, log) = go_in(&go, &dir, &args);
        assert!(
            !ok && !log.contains("[build failed]"),
            "{stem}: Check Lesson fails while the TODOs are open:\n{log}"
        );
        unsolved += 1;
        // Solved: the solution replaces the lesson file; the checks pass, the output is the expected one.
        let solved_dir = scratch(&format!("go_{stem}"));
        tours::create("go", &solved_dir).unwrap();
        std::fs::copy(
            dir.join("_solutions")
                .join(&stem)
                .join(format!("{stem}.go")),
            solved_dir.join(&l.file),
        )
        .unwrap();
        let (ok, log) = go_in(&go, &solved_dir, &args);
        assert!(
            ok && tours::check_passed(ok, &log),
            "{stem}: the solution passes Check Lesson:\n{log}"
        );
        let out = Command::new(&go)
            .args(["run", &format!("./lessons/{stem}")])
            .current_dir(&solved_dir)
            .envs(lang::go::go_env(&go))
            .output()
            .unwrap();
        assert!(out.status.success(), "{stem} solution runs");
        let expected =
            std::fs::read_to_string(dir.join("expected").join(format!("{stem}.out"))).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            expected.replace("\r\n", "\n"),
            "{stem}: output"
        );
        solved += 1;
        let _ = std::fs::remove_dir_all(&solved_dir);
    }
    eprintln!("Go tour: {unsolved} lessons fail their check unsolved, {solved} pass solved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external: builds a Go lesson (needs go)"]
fn f9_runs_the_active_go_lesson() {
    final_forge::register_languages();
    if go().is_none() {
        eprintln!("go is not installed: skipped");
        return;
    }
    f9_runs_the_lesson(
        "go",
        "lessons/lesson05_collections/lesson05_collections.go",
        "lesson05_collections",
    );
}
