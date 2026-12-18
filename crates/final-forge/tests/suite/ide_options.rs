//! Tools > Options in the IDE, headless: it opens without waiting for
//! the programs it looks for; and setting up the languages: the install
//! recipes, the confirmation, and installations run by a stand-in runner
//! (nothing is installed by these tests).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ccl::comctrls::StatusBar;
use ccl::prelude::*;
use ccl::stdctrls::Label;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::setup::{self, set_install_runner};
use final_forge::designer::ide::features::{OptionsPageBuilder, Status};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::lang::install::{
    self, Cmd, Part, Platform, Runner, Step, confirmation, plan, recipe, recipe_for,
};
use final_forge::lang::{self, ToolPaths};

fn status(app: &App, ide: Handle<Ide>) -> String {
    let s: Handle<StatusBar> = app[ide].status.unwrap();
    app[s]
        .panels()
        .iter()
        .map(|p| p.text.clone())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn output(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let lb = app[ide].output.unwrap();
    app[lb].items().as_slice().to_vec()
}

fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Opens Tools > Options and closes it (Esc) once it shows; the time it
/// took to appear.
fn open_options(app: &mut App, ide: Handle<Ide>) -> Duration {
    let shown: Arc<Mutex<Option<Instant>>> = Default::default();
    let s = shown.clone();
    app.sender().queue(move |app| {
        *s.lock().unwrap() = Some(Instant::now());
        app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    });
    let t = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Options));
    shown.lock().unwrap().expect("the dialog showed") - t
}

#[test]
fn options_open_without_waiting_for_the_programs_they_look_for() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    // Opening again (WSL, the language servers, rustup still being asked
    // from the first time) does not wait either.
    for _ in 0..3 {
        let d = open_options(&mut app, ide);
        assert!(
            d < Duration::from_millis(1500),
            "Tools > Options took {d:?} to open"
        );
    }
}

#[test]
fn a_path_status_is_checked_on_a_worker_and_remembered() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = app.create_form::<Form>();
    let sb = app.create_control::<ScrollBox>(Some(f.id()), f.id());
    app[sb].ctl.set_align(Align::Client);
    app.show_form(f);
    let slow = |text: &str| {
        std::thread::sleep(Duration::from_millis(600));
        Status::found(format!("answered for {text}"))
    };
    let line_text = |app: &App, sb: ComponentId| {
        app.descendants(sb)
            .into_iter()
            .filter_map(|id| app.get::<Label>(id))
            .map(|l| l.caption().to_string())
            .find(|c| c.starts_with("Checking") || c.starts_with("answered"))
            .unwrap_or_default()
    };
    let t = Instant::now();
    let mut p = OptionsPageBuilder::new(f.id(), sb.id());
    p.path(&mut app, "Slow tool:", "x", "Automatic", slow);
    p.finish(&mut app);
    assert!(
        t.elapsed() < Duration::from_millis(400),
        "the page waited for the check"
    );
    assert_eq!(line_text(&app, sb.id()), "Checking...");
    pump_until(&mut app, 10, "the answer", |app| {
        line_text(app, sb.id()) == "answered for x"
    });
    // The same path and text on a page made again: the answer at once.
    app.destroy(sb);
    let sb = app.create_control::<ScrollBox>(Some(f.id()), f.id());
    let mut p = OptionsPageBuilder::new(f.id(), sb.id());
    p.path(&mut app, "Slow tool:", "x", "Automatic", slow);
    p.finish(&mut app);
    assert_eq!(line_text(&app, sb.id()), "answered for x");
}

// ---- the recipes ---------------------------------------------------------------------

fn none(_: &str) -> bool {
    false
}

fn all(_: &str) -> bool {
    true
}

fn commands_of(p: &install::Plan) -> Vec<String> {
    p.steps().iter().map(Step::display).collect()
}

#[test]
fn every_language_has_install_recipes() {
    final_forge::register_languages();
    for l in lang::all() {
        if l.toolchain().is_some() {
            assert!(
                recipe_for(l.id(), Part::Toolchain).is_some(),
                "{}'s toolchain",
                l.id()
            );
        }
        if l.server().is_some() {
            assert!(
                recipe_for(l.id(), Part::Server).is_some(),
                "{}'s server",
                l.id()
            );
        }
    }
    // Every recipe needs only recipes, and has a page to fall back on.
    for r in install::RECIPES {
        assert!(r.needs.iter().all(|n| recipe(n).is_some()), "{}", r.key);
        assert!(r.page.starts_with("https://"), "{}", r.key);
        // (Qt for the optional Qt backend is Linux and macOS only.)
        assert!(
            !r.windows.is_empty() || r.key == "qt",
            "{} installs on Windows",
            r.key
        );
    }
    // The web servers are the packages the web languages look for.
    assert_eq!(recipe("web-servers").unwrap().windows, [Cmd::WebServers]);
    assert_eq!(
        Step {
            recipe: "web-servers",
            cmd: Cmd::WebServers
        }
        .display(),
        lang::web::install_command()
    );
    assert_eq!(
        install::languages_of("web-servers"),
        ["html", "css", "javascript", "json"]
    );
    // Emmet is optional: no language needs it, and it is not among the
    // web servers a missing one of which is offered.
    let emmet = recipe("emmet").unwrap();
    assert!(install::OPTIONAL.contains(&"emmet") && install::languages_of("emmet").is_empty());
    assert_eq!(
        Step {
            recipe: "emmet",
            cmd: emmet.windows[0]
        }
        .display(),
        format!("npm install --global {}", lang::web::EMMET_PACKAGE)
    );
    let p = plan(&[emmet], &none, Platform::Windows, &all);
    assert_eq!(
        p.recipes.iter().map(|r| r.key).collect::<Vec<_>>(),
        ["node", "emmet"]
    );
}

#[test]
fn windows_installs_with_winget_packages() {
    final_forge::register_languages();
    let winget = |key: &str| {
        let p = plan(&[recipe(key).unwrap()], &all, Platform::Windows, &all);
        commands_of(&p).join("\n")
    };
    let id = |id: &str| {
        format!(
            "winget install --id {id} --exact --source winget --accept-package-agreements --accept-source-agreements --disable-interactivity"
        )
    };
    assert_eq!(winget("zig"), id("zig.zig"));
    assert_eq!(winget("zls"), id("zigtools.zls"));
    assert_eq!(winget("nim"), id("nim.nim"));
    assert_eq!(winget("uv"), id("astral-sh.uv"));
    assert_eq!(winget("node"), id("OpenJS.NodeJS.LTS"));
    assert_eq!(
        winget("rust-analyzer"),
        "rustup component add rust-analyzer"
    );
    assert_eq!(winget("nimlangserver"), "nimble install -y nimlangserver");
    assert_eq!(
        winget("python-server"),
        "uv tool install basedpyright\nuv tool update-shell"
    );
    assert!(
        winget("web-servers")
            .starts_with("npm install --global vscode-langservers-extracted typescript")
    );
    // Rust: rustup, as Compile always installed it.
    assert!(winget("rust").contains("rustup"), "{}", winget("rust"));
}

#[test]
fn a_plan_installs_what_is_missing_first_and_never_twice() {
    final_forge::register_languages();
    let keys = |p: &install::Plan| p.recipes.iter().map(|r| r.key).collect::<Vec<_>>();
    let manual = |p: &install::Plan| p.manual.iter().map(|r| r.key).collect::<Vec<_>>();
    // zls needs zig.
    let p = plan(&[recipe("zls").unwrap()], &none, Platform::Windows, &all);
    assert_eq!(keys(&p), ["zig", "zls"]);
    let p = plan(
        &[recipe("zls").unwrap()],
        &|k| k == "zig",
        Platform::Windows,
        &all,
    );
    assert_eq!(keys(&p), ["zls"]);
    // Asked for twice, and as a prerequisite: once.
    let p = plan(
        &[
            recipe("node").unwrap(),
            recipe("web-servers").unwrap(),
            recipe("node").unwrap(),
        ],
        &none,
        Platform::Windows,
        &all,
    );
    assert_eq!(keys(&p), ["node", "web-servers"]);
    assert_eq!(p.names(), "Node.js and the HTML");
    assert_eq!(p.languages(), ["javascript", "html", "css", "json"]);
    // Linux: Node.js unpacks the release archive into the home folder (a user-local installer),
    // so the web servers follow it; Inno Setup has none there; uv's own installer is one.
    let p = plan(
        &[recipe("web-servers").unwrap()],
        &none,
        Platform::Linux,
        &all,
    );
    assert_eq!(
        (keys(&p), manual(&p)),
        (vec!["node", "web-servers"], vec![])
    );
    let p = plan(
        &[recipe("innosetup").unwrap()],
        &none,
        Platform::Linux,
        &all,
    );
    assert_eq!((keys(&p), manual(&p)), (vec![], vec!["innosetup"]));
    let p = plan(
        &[recipe("python-server").unwrap()],
        &none,
        Platform::Linux,
        &all,
    );
    assert_eq!(keys(&p), ["uv", "python-server"]);
    assert_eq!(
        commands_of(&p)[0],
        "sh -c \"set -e; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl --proto '=https' --tlsv1.2 -fsSL -o \"$f\" https://astral.sh/uv/install.sh; sh \"$f\"\""
    );
    // Without winget: the download page.
    let p = plan(
        &[recipe("zig").unwrap()],
        &none,
        Platform::Windows,
        &|prog| prog != "winget",
    );
    assert_eq!((keys(&p), manual(&p)), (vec![], vec!["zig"]));
}

#[test]
fn the_confirmation_shows_every_command_and_where_it_installs() {
    final_forge::register_languages();
    let p = plan(&[recipe("zls").unwrap()], &none, Platform::Windows, &all);
    let text = confirmation(&p);
    assert!(text.contains("winget install --id zig.zig"), "{text}");
    assert!(text.contains("winget install --id zigtools.zls"), "{text}");
    assert!(text.contains("zls, the Zig language server"), "{text}");
    assert!(text.contains("WinGet"), "{text}");
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        assert!(text.contains(&local), "the folder spelled out: {text}");
    }
    // What has no installer on the platform is a download page.
    let p = plan(
        &[recipe("innosetup").unwrap()],
        &none,
        Platform::Linux,
        &all,
    );
    let text = confirmation(&p);
    assert!(
        text.contains("cannot install") && text.contains(recipe("innosetup").unwrap().page),
        "{text}"
    );
    // Node.js on Linux: the archive, with its URL and the folder spelled out.
    let p = plan(&[recipe("node").unwrap()], &none, Platform::Linux, &all);
    let text = confirmation(&p);
    assert!(
        text.contains("nodejs.org/dist") && text.contains("tools/node-"),
        "{text}"
    );
}

// ---- installing in the IDE ------------------------------------------------------------

/// Records the steps; "installs" by creating the files given.
struct FakeRunner {
    ran: Mutex<Vec<String>>,
    creates: Vec<(&'static str, PathBuf)>,
}

impl Runner for FakeRunner {
    fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String> {
        self.ran.lock().unwrap().push(step.display());
        report(format!("fake: installing {}", step.recipe));
        for (key, file) in &self.creates {
            if *key == step.recipe {
                std::fs::write(file, "").map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs-setup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn exe(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn an_install_runs_the_recipe_shows_its_output_and_looks_again() {
    final_forge::register_languages();
    if Platform::current() == Platform::Linux {
        return; // zls has no installer on Linux (the page opens).
    }
    let dir = temp_dir("zls");
    let (zig, zls) = (exe(&dir, "zig"), exe(&dir, "zls"));
    std::fs::write(&zig, "").unwrap();
    let runner = Arc::new(FakeRunner {
        ran: Mutex::default(),
        creates: vec![("zls", zls.clone())],
    });
    set_install_runner(Some(runner.clone()));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let paths = ToolPaths {
        toolchain: zig.to_string_lossy().into(),
        server: zls.to_string_lossy().into(),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_language_paths(app, "zig", paths));
    // The confirmation is answered Yes (the scripted widgetset's first button).
    let started = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.install_language_part(app, "zig", Part::Server, "", None, None)
        })
        .unwrap();
    assert!(started);
    pump_until(&mut app, 20, "the installation", |app| {
        status(app, ide).contains("Installed zls")
    });
    // Only zls (zig is there), with winget's or Homebrew's command.
    let ran = runner.ran.lock().unwrap().clone();
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert!(ran[0].contains("zls"), "{ran:?}");
    let out = output(&app, ide);
    assert!(out.iter().any(|l| l == "fake: installing zls"), "{out:?}");
    assert!(
        out.iter().any(|l| l.starts_with("> ") && l.contains("zls")),
        "the command line first: {out:?}"
    );
    assert!(out.iter().any(|l| l == "Installed zls."), "{out:?}");
    assert!(zls.is_file());
    set_install_runner(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_is_installed_without_a_runner_outside_a_real_session() {
    final_forge::register_languages();
    set_install_runner(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let started = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.install_language_part(app, "zig", Part::Server, "", None, None)
        })
        .unwrap();
    assert!(!started);
    assert!(
        status(&app, ide).contains("https://"),
        "{}",
        status(&app, ide)
    );
}

#[test]
fn compile_offers_the_missing_build_tool() {
    final_forge::register_languages();
    let dir = temp_dir("nim");
    let nimble = exe(&dir, "nimble");
    std::fs::write(
        dir.join("hello.nimble"),
        "version = \"0.1.0\"\nbin = @[\"hello\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src").join("hello.nim"), "echo 1\n").unwrap();
    // The runner installs nothing: the build tool is still missing after,
    // so no build starts.
    let runner = Arc::new(FakeRunner {
        ran: Mutex::default(),
        creates: Vec::new(),
    });
    set_install_runner(Some(runner.clone()));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_language_paths(
            app,
            "nim",
            ToolPaths {
                toolchain: nimble.to_string_lossy().into(),
                server: String::new(),
            },
        );
        assert!(i.open_project_dir(app, &dir));
        i.execute(app, IdeCommand::Compile);
    });
    pump_until(&mut app, 20, "the installation", |app| {
        status(app, ide).contains("still cannot be found")
    });
    let ran = runner.ran.lock().unwrap().clone();
    let want = commands_of(&plan(
        &[recipe("nim").unwrap()],
        &none,
        Platform::current(),
        &all,
    ));
    // Nim is installed first.  On a computer with no C compiler the IDE then offers one too (the
    // stand-in answers yes), which is the only other command that may follow.
    let others: Vec<&String> = ran.iter().filter(|c| !want.contains(c)).collect();
    assert!(
        others
            .iter()
            .all(|c| c.contains("WinLibs") || c.contains("xcode-select")),
        "{ran:?}"
    );
    assert_eq!(
        ran.iter()
            .filter(|c| want.contains(c))
            .cloned()
            .collect::<Vec<_>>(),
        want,
        "{ran:?}"
    );
    assert!(
        status(&app, ide).contains("Nim still cannot be found"),
        "{}",
        status(&app, ide)
    );
    set_install_runner(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_a_file_without_its_server_offers_it_in_a_bar() {
    final_forge::register_languages();
    let dir = temp_dir("bar");
    let runner = Arc::new(FakeRunner {
        ran: Mutex::default(),
        creates: Vec::new(),
    });
    set_install_runner(Some(runner.clone()));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let file = dir.join("main.zig");
    std::fs::write(&file, "pub fn main() void {}\n").unwrap();
    let missing = ToolPaths {
        toolchain: exe(&dir, "zig").to_string_lossy().into(),
        server: exe(&dir, "zls").to_string_lossy().into(),
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_language_paths(app, "zig", missing);
        i.open_file(app, &file, None);
    });
    let button = |app: &App, caption: &str| {
        app.descendants(ide.id()).into_iter().find(|id| {
            app.get::<Button>(*id)
                .is_some_and(|b| b.ctl.caption() == caption)
        })
    };
    pump_until(&mut app, 20, "the bar", |app| {
        button(app, "Install zls...").is_some()
    });
    // Don't Ask Again: the bar goes, and the language is not offered again.
    let never = button(&app, "Don't Ask Again").unwrap();
    app.click(never);
    pump_until(&mut app, 5, "the bar to go", |app| {
        button(app, "Install zls...").is_none()
    });
    assert!(
        status(&app, ide).contains("not offer zls again"),
        "{}",
        status(&app, ide)
    );
    assert!(
        runner.ran.lock().unwrap().is_empty(),
        "nothing installed without asking"
    );
    let second = dir.join("other.zig");
    std::fs::write(&second, "const x = 1;\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &second, None));
    for _ in 0..30 {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(button(&app, "Install zls...").is_none());
    // Tools > Set Up Languages lists every program once.
    let rows = setup::setup_rows();
    assert_eq!(
        rows.iter().map(|r| r.key).collect::<Vec<_>>(),
        [
            "craw",
            "rust",
            "rust-analyzer",
            "nim",
            "nimlangserver",
            "zig",
            "zls",
            "uv",
            "python-server",
            "web-servers",
            "node",
            "go",
            "gopls",
            "cpp-compiler",
            "clangd",
            "haskell",
            "hls",
            "ocaml",
            "ocaml-lsp",
            "nim-cc",
            "emmet",
            "ocaml-tools",
            "hlint",
            "ormolu",
            "hoogle",
            "haskell-debug-adapter"
        ]
    );
    assert!(
        setup::row_caption(rows[6], "missing")
            .starts_with("zls, the Zig language server  (Zig):  missing")
    );
    set_install_runner(None);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- a failed installation: Messages entry, state reset, retry ---------------------------------

/// Fails the first `fail` runs with an opam-like message (and exit code 2), then succeeds; `panic`: panics instead of failing.
struct FlakyRunner {
    ran: Mutex<Vec<String>>,
    fail: Mutex<usize>,
    panic: bool,
}

impl Runner for FlakyRunner {
    fn run(&self, step: &Step, report: &dyn Fn(String)) -> Result<(), String> {
        self.ran.lock().unwrap().push(step.display());
        report(format!("fake: installing {}", step.recipe));
        let mut fail = self.fail.lock().unwrap();
        if *fail > 0 {
            *fail -= 1;
            if self.panic {
                drop(fail);
                panic!("the fake installer blew up");
            }
            report("[ERROR] There already is an installed switch named default".to_string());
            return Err("opam switch create default failed (exit code: 2); it printed: [ERROR] There already is an installed switch named default".to_string());
        }
        Ok(())
    }
}

fn messages(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let lb = app[ide].messages.unwrap();
    app[lb].items().as_slice().to_vec()
}

fn start_uv(app: &mut App, ide: Handle<Ide>) -> bool {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.install_recipe(app, "uv", "", None))
        .unwrap()
}

#[test]
fn a_failed_install_lands_in_messages_resets_its_state_and_can_be_retried() {
    final_forge::register_languages();
    let runner = Arc::new(FlakyRunner {
        ran: Mutex::default(),
        fail: Mutex::new(1),
        panic: false,
    });
    set_install_runner(Some(runner.clone()));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    if !start_uv(&mut app, ide) {
        set_install_runner(None);
        return; // no installer program for uv here
    }
    pump_until(&mut app, 20, "the failure", |app| {
        status(app, ide).contains("Could not install")
    });
    // Nothing stays "being installed".
    assert!(!setup::installing("uv"));
    assert_eq!(setup::retry_keys(), ["uv"]);
    // The Messages pane: an error row, the command, the exit code, the end of the output, a hint, the actions.
    let rows = messages(&app, ide);
    assert!(
        rows[0].starts_with("Could not install") && rows[0].contains("exit code 2"),
        "{rows:?}"
    );
    let level = |i: usize| app[ide].build_messages[i].as_ref().map(|m| m.level.clone());
    assert_eq!(
        level(0).as_deref(),
        Some("error"),
        "{:?}",
        app[ide].build_messages
    );
    assert_eq!(
        rows.len(),
        app[ide].build_messages.len(),
        "levels stay in step with the rows"
    );
    for want in [
        "Hint: An opam switch",
        "Retry:",
        "Open a terminal here",
        "Copy command",
        "Show full output",
        "Command: ",
        "Exit code: 2",
        "    [ERROR] There already is",
    ] {
        assert!(rows.iter().any(|r| r.contains(want)), "{want} in {rows:?}");
    }
    assert!(
        app[ide].build_messages[0]
            .as_ref()
            .unwrap()
            .detail
            .contains("fake: installing uv"),
        "the whole output is kept"
    );
    // Retry (double-click on its row) runs the same plan again, and now it works.
    let retry = rows.iter().position(|r| r.starts_with("Retry:")).unwrap() as i32;
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_message(app, retry));
    pump_until(&mut app, 20, "the retry", |app| {
        status(app, ide).contains("Installed uv")
    });
    assert_eq!(runner.ran.lock().unwrap().len(), 2);
    assert!(setup::retry_keys().is_empty());
    assert!(!setup::installing("uv"));
    // Clearing the pane keeps rows and levels in step.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.clear_messages(app));
    assert!(messages(&app, ide).is_empty() && app[ide].build_messages.is_empty());
    set_install_runner(None);
}

#[test]
fn a_panicking_installer_still_ends_the_job_so_it_can_be_tried_again() {
    final_forge::register_languages();
    let runner = Arc::new(FlakyRunner {
        ran: Mutex::default(),
        fail: Mutex::new(1),
        panic: true,
    });
    set_install_runner(Some(runner.clone()));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    if !start_uv(&mut app, ide) {
        set_install_runner(None);
        return;
    }
    pump_until(&mut app, 20, "the failure", |app| {
        status(app, ide).contains("Could not install")
    });
    assert!(
        !setup::installing("uv"),
        "a dead worker must not leave the recipe busy"
    );
    assert!(
        messages(&app, ide)[0].contains("stopped unexpectedly"),
        "{:?}",
        messages(&app, ide)
    );
    // Installing again starts (the first attempt is over), and works.
    assert!(start_uv(&mut app, ide));
    pump_until(&mut app, 20, "the second run", |app| {
        status(app, ide).contains("Installed uv")
    });
    set_install_runner(None);
}
