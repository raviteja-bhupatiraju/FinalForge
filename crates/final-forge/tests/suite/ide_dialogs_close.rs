//! Every dialog a command of the IDE opens can be closed: Escape (the dialogs that only ask Yes or No
//! excepted) and the close request (Alt+F4, the window's close button) end its modal loop, and no command
//! panics on the way.  The commands run one by one on the text widgetset in a fresh settings folder;
//! those that start work outside the IDE (builds, installs, git, terminals, debuggers) are left out.
//!
//! It sets `HOME` and friends for the whole process: run it with nextest (a process per test).

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features;
use final_forge::designer::ide::keymap::command_key;
use final_forge::designer::ide::{Ide, IdeCommand};

/// Command ids that leave the IDE or run something long: not driven here.
const SKIP: &[&str] = &[
    "Exit",
    "Quit",
    "Run",
    "Build",
    "Compile",
    "Debug",
    "Deploy",
    "Install",
    "Update",
    "Download",
    "Restart",
    "Terminal",
    "Reset",
    "Clean",
    "Publish",
    "Push",
    "Pull",
    "Fetch",
    "Clone",
    "Sync",
    "Login",
    "Coverage",
    "Fuzz",
    "Bench",
    "Browser",
    "Kill",
    "Wsl",
    "Ssh",
    "Android",
    "Rebuild",
    "Assistant",
    "Mcp",
    "Stop",
];

#[derive(Default)]
struct Watch {
    /// Idle turns the innermost modal form has been open, and which one.
    open: Option<(ComponentId, u32, bool)>,
    /// What did not close, as `how`.
    stuck: Vec<String>,
    current: String,
    /// How many dialogs were seen (a test that never meets one proves nothing).
    seen: u32,
}

fn fresh() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    let dir = std::env::temp_dir().join(format!("ide_dialogs_close_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// An idle handler that presses Escape in a modal form, then closes it as a window would, then forces it.
fn install(app: &mut App, watch: &Rc<RefCell<Watch>>, escape: bool) {
    let w = watch.clone();
    app.on_idle.set(move |app, _| {
        let mut w = w.borrow_mut();
        let Some(&top) = app.modal_forms().last() else {
            w.open = None;
            return;
        };
        let turns = match w.open {
            Some((f, n, _)) if f == top => n + 1,
            _ => {
                w.seen += 1;
                0
            }
        };
        w.open = Some((top, turns, false));
        let name = w.current.clone();
        match turns {
            1 if escape => {
                app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
            }
            1 => {
                app.close_form(top);
            }
            3 => {
                w.stuck.push(format!(
                    "{name}: {} did not close",
                    if escape {
                        "Escape"
                    } else {
                        "the close request"
                    }
                ));
                if let Some(f) = app.form_mut(top) {
                    f.form_mut().set_modal_result(ModalResult::Cancel);
                }
            }
            _ => {}
        }
    });
}

fn drive(escape: bool) -> (Vec<String>, u32) {
    // Nothing of the user's: settings, profiles and caches go to a scratch home; no browser opens.
    let home = std::env::temp_dir().join(format!("ide_dialogs_home_{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: set before any other thread of this test reads the environment.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
        std::env::set_var("FINAL_FORGE_NO_BROWSER", "1");
    }
    let watch = Rc::new(RefCell::new(Watch::default()));
    let (mut app, mut ide) = fresh();
    install(&mut app, &watch, escape);
    let mut failures = Vec::new();
    let count = app[ide].commands.len();
    for i in 0..count {
        let (cmd, key): (IdeCommand, String) = {
            let c = &app[ide].commands[i];
            (c.cmd, command_key(c.cmd))
        };
        if SKIP.iter().any(|s| key.contains(s)) {
            continue;
        }
        watch.borrow_mut().current = key.clone();
        let ran = catch_unwind(AssertUnwindSafe(|| {
            app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
            app.pump(2);
        }));
        if ran.is_err() {
            failures.push(format!("{key}: panicked"));
            (app, ide) = fresh();
            install(&mut app, &watch, escape);
        }
    }
    failures.extend(watch.borrow().stuck.clone());
    let seen = watch.borrow().seen;
    (failures, seen)
}

#[test]
fn every_dialog_of_a_command_closes_with_escape() {
    let (failures, seen) = drive(true);
    assert!(seen >= 20, "only {seen} dialogs met");
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_dialog_of_a_command_closes_with_its_close_request() {
    let (failures, seen) = drive(false);
    assert!(seen >= 20, "only {seen} dialogs met");
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
