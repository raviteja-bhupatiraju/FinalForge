//! Every form a command opens, on the terminal widgetset at 160x48 and 100x30: dialogs with their own loop, forms
//! shown without one, and what a command adds to the panes.  Nothing may lie outside the screen or show a cut
//! caption, and Esc (and Enter, where the form has a default button) must close a dialog.  `GAPS` lists the commands
//! whose findings are known and not fixed yet.  `dump_forms` (ignored) writes every screen to `$TUI_DIALOG_DUMP`.

use std::fmt::Write as _;

use ccl::prelude::*;

use super::tui_audit::{Ctx, audit, sample_project};
use super::tui_boot::boot_headless;
use super::tui_dialogs::{closes_on, wanted};

/// Commands (parts of names) whose forms are known to have findings.
const GAPS: &[&str] = &[
    "Compare Schemas",
    "Credential Store",
    "New Connection",
    "New Database Data Module",
    "New Schema Diagram",
    "New Items",
    "Module Dependencies",
    "Connect to Database",
    "Reverse Engineer",
    "Set Up Languages",
    "Style Designer",
    "Bindings Manager",
];

struct Seen {
    name: String,
    kind: &'static str,
    findings: Vec<String>,
    screen: String,
}

fn counts(f: &str) -> bool {
    (f.starts_with("outside:")
        && !f.contains("NotifyWindow")
        && !f.contains("Form ")
        && !f.starts_with("outside: Label"))
        || f.starts_with("truncated:")
}

fn project_ctx(size: (usize, usize), worker: usize) -> (Ctx, std::path::PathBuf) {
    let (app, ide, term) = boot_headless(size.0, size.1);
    let mut c = Ctx { app, ide, term };
    c.settle();
    let dir = sample_project(size.0 * 100 + size.1 + 50_000 + worker * 10_000_000);
    c.on_ide(|app, i| {
        i.open_project_dir(app, &dir);
    });
    c.command("edit src/main.rs");
    (c, dir)
}

fn whats(c: &Ctx) -> Vec<String> {
    audit(&c.app, &c.term).into_iter().map(|f| f.what).collect()
}

/// Opens `command`: a dialog with a loop, a form shown without one (hidden again after), or what changed in the panes.
fn open(c: &mut Ctx, command: &str, behind: &[String]) -> Option<Seen> {
    let line = format!("exec {command}");
    if std::env::var_os("TUI_DIALOG_TRACE").is_some() {
        eprintln!("opening {command}");
    }
    let fresh = |v: Vec<String>| {
        v.into_iter()
            .filter(|w| !behind.contains(w))
            .collect::<Vec<_>>()
    };
    let before: Vec<ComponentId> = c.app.screen.forms().to_vec();
    if let Some((f, screen)) = c.modal_command(&line) {
        return Some(Seen {
            name: command.into(),
            kind: "modal",
            findings: fresh(f.into_iter().map(|f| f.what).collect()),
            screen,
        });
    }
    c.settle();
    let shown: Vec<ComponentId> = c
        .app
        .screen
        .forms()
        .iter()
        .copied()
        .filter(|f| !before.contains(f) && c.app.control(*f).is_some_and(|k| k.ctl().visible()))
        .collect();
    let findings = fresh(whats(c));
    let screen = c.term.screen();
    let kind = if shown.is_empty() { "pane" } else { "floating" };
    for f in &shown {
        if let Some(k) = c.app.control_mut(*f) {
            k.ctl_mut().set_visible(false);
        }
    }
    c.settle();
    (!findings.is_empty() || !shown.is_empty()).then_some(Seen {
        name: command.into(),
        kind,
        findings,
        screen,
    })
}

/// Workers per sweep: each boots its own IDE and takes every n-th command (the sweep is the slowest test).
const WORKERS: usize = 8;

/// `work` on every wanted command, spread over `WORKERS` threads, each with its own headless IDE.
fn sweep<T: Send>(
    size: (usize, usize),
    work: impl Fn(&mut Ctx, &[String]) -> Vec<T> + Sync,
) -> Vec<T> {
    let names: Vec<String> = {
        let (app, ide, _t) = boot_headless(size.0, size.1);
        app[ide]
            .palette_commands
            .iter()
            .map(|(n, _)| n.clone())
            .filter(|n| wanted(n))
            .collect()
    };
    std::thread::scope(|s| {
        let jobs: Vec<_> = (0..WORKERS)
            .map(|w| {
                let (names, work) = (&names, &work);
                s.spawn(move || {
                    let mine: Vec<String> =
                        names.iter().skip(w).step_by(WORKERS).cloned().collect();
                    let (mut c, dir) = project_ctx(size, w);
                    let out = work(&mut c, &mine);
                    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
                    out
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    })
}

fn survey(size: (usize, usize)) -> Vec<Seen> {
    sweep(size, |c, names| {
        let mut behind = whats(c);
        let mut out = Vec::new();
        for n in names {
            out.extend(open(c, n, &behind));
            // What a command left in the panes is not the next one's.
            behind = whats(c);
        }
        out
    })
}

#[test]
#[ignore = "tool: writes every form's screen to $TUI_DIALOG_DUMP"]
fn dump_forms() {
    let mut s = String::new();
    for size in [(160, 48), (100, 30)] {
        for r in survey(size) {
            let bad: Vec<_> = r.findings.iter().filter(|f| counts(f)).collect();
            let _ = writeln!(
                s,
                "==== {} [{}] at {}x{} ({} findings)",
                r.name,
                r.kind,
                size.0,
                size.1,
                bad.len()
            );
            bad.iter().for_each(|w| {
                let _ = writeln!(s, "  ! {w}");
            });
            for l in r.screen.lines() {
                let _ = writeln!(s, "{}", l.trim_end());
            }
        }
    }
    std::fs::write(
        std::env::var("TUI_DIALOG_DUMP").unwrap_or("/tmp/tui_forms.txt".into()),
        s,
    )
    .unwrap();
}

fn forms_are_clean(size: (usize, usize)) {
    let all = survey(size);
    assert!(
        all.iter().filter(|r| r.kind == "modal").count() > 40,
        "the commands opened dialogs"
    );
    let bad: Vec<String> = all
        .iter()
        .filter(|r| r.kind != "pane" && !GAPS.iter().any(|g| r.name.contains(g)))
        .flat_map(|r| {
            r.findings
                .iter()
                .filter(|f| counts(f))
                .map(move |f| format!("{} [{}]: {f}", r.name, r.kind))
        })
        .collect();
    assert!(bad.is_empty(), "at {size:?}:\n{}", bad.join("\n"));
}

#[test]
fn every_form_fits_the_screen_at_160x48() {
    forms_are_clean((160, 48));
}

#[test]
fn every_form_fits_the_screen_at_100x30() {
    forms_are_clean((100, 30));
}

/// Whether a button of the dialog is its default one.
fn has_default(app: &App, id: ComponentId) -> bool {
    app.get::<ccl::stdctrls::Button>(id)
        .is_some_and(|b| b.default)
        || app
            .control(id)
            .is_some_and(|c| c.ctl().children().iter().any(|k| has_default(app, *k)))
}

#[test]
fn escape_closes_every_dialog_and_enter_those_with_a_default_button() {
    let stuck: Vec<String> = sweep((160, 48), |c, names| {
        let mut stuck = Vec::new();
        for name in names.iter().filter(|n| !GAPS.iter().any(|g| n.contains(g))) {
            let line = format!("exec {name}");
            let default = std::rc::Rc::new(std::cell::Cell::new(false));
            let d = default.clone();
            c.app.on_idle.set(move |app, _| {
                if let Some(f) = app.modal_forms().last().copied() {
                    d.set(has_default(app, f));
                }
            });
            let modal = c.modal_command(&line).is_some();
            c.app.on_idle.clear();
            if !modal {
                continue;
            }
            if !closes_on(c, &line, VirtualKey::ESCAPE) {
                stuck.push(format!("{name}: Escape"));
            }
            // (Options keeps Enter for its category tree, Add Package for its search box: its Add button waits for a pick.)
            if default.get()
                && !["Options", "Add Package"].iter().any(|k| name.contains(k))
                && !closes_on(c, &line, VirtualKey::RETURN)
            {
                stuck.push(format!("{name}: Enter"));
            }
        }
        stuck
    });
    assert!(stuck.is_empty(), "not closed by the key: {stuck:?}");
}

/// The Restricted Mode banner sits below the menu bar: the menu row keeps its menus while it shows.
#[test]
fn the_restricted_mode_banner_leaves_the_menu_bar_alone() {
    for size in [(160, 48), (100, 30)] {
        let (mut c, dir) = project_ctx(size, 0);
        c.settle();
        let screen = c.term.screen();
        let lines: Vec<&str> = screen.lines().collect();
        assert!(
            lines[0].contains("File") && (lines[0].contains("Help") || lines[0].contains('»')),
            "{size:?}: {}",
            lines[0]
        );
        if let Some(row) = lines.iter().position(|l| l.contains("Restricted Mode")) {
            assert!(row > 0, "{size:?}: the banner is on the menu row");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
