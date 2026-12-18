//! Nim without a C compiler, headless: the IDE says in plain words what
//! happened and what to do, with the menu item and the command to run by
//! hand, once; the installers' commands are the right ones; and a failed
//! `nimble install nimlangserver` (the real output of a Windows computer
//! with Nim from winget and no gcc) ends in the explanation.  (winget is
//! never run here.)

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::IdeFeature;
use final_forge::designer::ide::features::nimcc::{self, After, NimCompilerFeature};
use final_forge::designer::ide::features::setup::set_install_runner;
use final_forge::lang::install::{self, Platform, Runner, Step, confirmation, plan, recipe};
use final_forge::lang::nim_cc;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn lines(app: &App, list: Option<Handle<ListBox>>) -> String {
    list.map(|l| {
        app[l]
            .items()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
    .unwrap_or_default()
}

fn panels(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let status = app[ide].status.unwrap();
    (0..app[status].panels().len())
        .map(|k| app[status].panel_text(k).to_string())
        .collect()
}

fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_tools_menu_has_the_compiler_fix() {
    final_forge::register_languages();
    let specs = NimCompilerFeature::default().commands();
    let c = specs
        .iter()
        .find(|c| c.id == nimcc::INSTALL)
        .expect("a command");
    assert_eq!(
        (c.caption.replace('&', ""), c.menu),
        ("Install C Compiler for Nim...".to_string(), "&Tools")
    );
}

#[test]
fn windows_installs_winlibs_before_nimlangserver_and_nothing_extra_with_a_compiler() {
    final_forge::register_languages();
    let has = |_: &str| true;
    let found = |k: &str| k == "nim";
    let p = plan(
        &[recipe("nimlangserver").unwrap()],
        &found,
        Platform::Windows,
        &has,
    );
    let steps: Vec<String> = p.steps().iter().map(|s| s.display()).collect();
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert!(
        steps[0].starts_with("winget install --id BrechtSanders.WinLibs.POSIX.UCRT --exact"),
        "{}",
        steps[0]
    );
    assert_eq!(steps[1], "nimble install -y nimlangserver");
    let text = confirmation(&p);
    assert!(
        text.contains("A C compiler for Nim") && text.contains("WinGet"),
        "{text}"
    );
    // With a compiler there, only nimlangserver.
    let with_cc = |k: &str| k == "nim" || k == "nim-cc";
    let p = plan(
        &[recipe("nimlangserver").unwrap()],
        &with_cc,
        Platform::Windows,
        &has,
    );
    assert_eq!(
        p.steps().iter().map(|s| s.display()).collect::<Vec<_>>(),
        ["nimble install -y nimlangserver"]
    );
    // macOS: Apple's installer.
    let p = plan(&[recipe("nim-cc").unwrap()], &found, Platform::MacOs, &has);
    assert_eq!(
        p.steps().iter().map(|s| s.display()).collect::<Vec<_>>(),
        ["xcode-select --install"]
    );
    // Linux: the package needs sudo, so it is a manual step (and so is what needs it).
    let p = plan(
        &[recipe("nimlangserver").unwrap()],
        &found,
        Platform::Linux,
        &has,
    );
    assert!(
        p.recipes.is_empty() && p.manual.iter().any(|r| r.key == "nim-cc"),
        "{:?}",
        p.manual.iter().map(|r| r.key).collect::<Vec<_>>()
    );
}

#[test]
fn a_build_without_gcc_says_what_to_do_once_in_messages_and_output() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.nim_cc_note_line(app, "        ... Error: invocation of external compiler program failed. The system cannot find the file specified.");
        i.nim_cc_build_failed(app, false);
    });
    app.pump(3);
    let messages = lines(&app, app[ide].messages);
    assert!(
        messages.contains("Nim cannot find a C compiler (gcc)")
            && messages.contains("Install C Compiler for Nim"),
        "{messages}"
    );
    let out = lines(&app, app[ide].output);
    assert!(out.contains("Nim cannot find a C compiler (gcc)"), "{out}");
    // The command to run by hand, for this system.
    // (On Linux: the first command of this system's package manager, whichever distribution that is.)
    let hand = if cfg!(windows) {
        nim_cc::WINGET_COMMAND.to_string()
    } else if cfg!(target_os = "macos") {
        "xcode-select --install".to_string()
    } else {
        nim_cc::manual_commands(Platform::Linux).remove(0)
    };
    assert!(out.contains(&hand), "{out}");
    // The status bar's panel says it too (a click installs).
    assert!(
        panels(&app, ide).iter().any(|p| p == nim_cc::MISSING_PANEL),
        "{:?}",
        panels(&app, ide)
    );
    assert!(app[ide].feature::<NimCompilerFeature>().unwrap().missing);
    // An ordinary failure adds nothing; the explanation in Output is not repeated.
    let before = lines(&app, app[ide].output);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.nim_cc_note_line(app, "unit1.nim(3, 5) Error: undeclared identifier: 'x'");
        i.nim_cc_build_failed(app, false);
    });
    assert_eq!(lines(&app, app[ide].output), before);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.nim_cc_note_line(
            app,
            "Error: invocation of external compiler program failed.",
        );
        i.nim_cc_build_failed(app, true);
    });
    app.pump(3);
    assert_eq!(lines(&app, app[ide].output), before, "said once in Output");
}

#[test]
fn the_fix_is_one_click_and_shows_the_command_where_it_cannot_run() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    fake_machine_with_compiler();
    let runner = Arc::new(FakeRunner {
        ran: Mutex::default(),
        fail: None,
    });
    set_install_runner(Some(runner.clone()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.nim_cc_problem(app, After::Server));
    app.pump(5);
    if cfg!(windows) {
        // Asked once (the script answers Yes), winget's command runs.
        pump_until(&mut app, 20, "the installation", |app| {
            lines(app, app[ide].output).contains("fake: installing nim-cc")
        });
        let ran = runner.ran.lock().unwrap().clone();
        assert!(
            ran.iter()
                .any(|c| c.contains("BrechtSanders.WinLibs.POSIX.UCRT")),
            "{ran:?}"
        );
    } else {
        // Elsewhere the compiler comes from the package manager, never from the recipe runner: with a
        // compiler there (the fake machine) nothing is installed or run again.
        assert!(runner.ran.lock().unwrap().is_empty());
    }
    set_install_runner(None);
    ccl_sysdeps_reset();
}

/// A machine that has gcc, g++ and make whatever this one has: no package dialog opens in the tests.
fn fake_machine_with_compiler() {
    struct Machine;
    impl final_forge::sysdeps::detect::Probe for Machine {
        fn program(&self, n: &str) -> bool {
            matches!(n, "gcc" | "g++" | "make")
        }
        fn library(&self, _: &str) -> bool {
            false
        }
        fn file(&self, _: &str) -> bool {
            false
        }
        fn runs(&self, _: &[&str]) -> bool {
            false
        }
    }
    final_forge::sysdeps::detect::set_override(Some(std::rc::Rc::new(Machine)));
}

fn ccl_sysdeps_reset() {
    final_forge::sysdeps::detect::set_override(None);
}

/// Records the steps; fails the one named `fail` after printing `output`.
struct FakeRunner {
    ran: Mutex<Vec<String>>,
    fail: Option<(&'static str, &'static str)>,
}

impl Runner for FakeRunner {
    fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String> {
        self.ran.lock().unwrap().push(step.display());
        report(format!("fake: installing {}", step.recipe));
        if let Some((key, output)) = self.fail
            && key == step.recipe
        {
            for l in output.lines() {
                report(l.to_string());
            }
            return Err("nimble failed (exit code: 1)".to_string());
        }
        Ok(())
    }
}

/// What nimble printed on the computer with Nim from winget and no gcc.
const NIMBLE_OUTPUT: &str = r#"Installing nimlangserver...
> nimble install -y nimlangserver
   Building testutils/ntu.exe using c backend
        ... Error: invocation of external compiler program failed. The system cannot find the file specified.
        ... Additional info: Requested command not found: 'gcc.exe -c  -w -fmax-errors=3 -O3 -o C:\Users\Lenovo\nimcache\ntu_r\@psystem@sexceptions.nim.c.o'. OS error: 2
    Error:  Build failed for the package: testutils"#;

#[test]
#[ignore = "external: nim and a C compiler"]
fn a_failed_nimlangserver_installation_ends_in_the_explanation() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    fake_machine_with_compiler();
    // With a compiler here the plan is nimlangserver alone; without, the compiler's step or a manual page first.
    assert!(
        install::found("nim-cc", &|_| Default::default()) || cfg!(windows),
        "no C compiler for Nim"
    );
    // The plan runs nimlangserver's own step only where nimble is: with no Nim here it is a manual page.
    assert!(
        install::found("nim", &|_| Default::default()),
        "Nim is not installed"
    );
    let runner = Arc::new(FakeRunner {
        ran: Mutex::default(),
        fail: Some(("nimlangserver", NIMBLE_OUTPUT)),
    });
    set_install_runner(Some(runner.clone()));
    let started = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.install_recipe(app, "nimlangserver", "", None)
        })
        .unwrap();
    assert!(started);
    pump_until(&mut app, 20, "the failure", |app| {
        lines(app, app[ide].output).contains("Could not install")
    });
    app.pump(6);
    let out = lines(&app, app[ide].output);
    assert!(
        out.contains("Could not install nimlangserver: nimble failed (exit code: 1)"),
        "{out}"
    );
    assert!(out.contains("Nim cannot find a C compiler (gcc)"), "{out}");
    assert!(
        panels(&app, ide).iter().any(|p| p == nim_cc::MISSING_PANEL),
        "{:?}",
        panels(&app, ide)
    );
    set_install_runner(None);
    ccl_sysdeps_reset();
}
