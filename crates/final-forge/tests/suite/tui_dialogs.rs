//! Every menu command that opens a dialog, on the terminal widgetset: the dialog is audited (no control outside
//! the screen) and its screen kept.  `dump_dialogs` (ignored) writes all screens to `$TUI_DIALOG_DUMP`.

use std::fmt::Write as _;

use ccl::prelude::*;

use super::tui_audit::{Ctx, sample_project};
use super::tui_boot::boot_headless;

/// Commands that end the session, start processes or change the machine; they are not opened here.
const SKIP: &[&str] = &[
    "exit",
    "quit",
    "restart",
    "close",
    "run",
    "compile",
    "build",
    "install",
    "update",
    "deploy",
    "debug",
    "step",
    "culture",
    "localize",
    "pseudo",
    "locale",
    "language:",
    "publish",
    "format",
    "reload",
    "clean",
    "fetch",
    "pull",
    "push",
    "kill",
    "stop",
    "terminal",
    "new project",
    "open project",
    "undo",
    "redo",
    "paste",
    "cut",
    "delete",
    "reset",
];

/// Whether the dump opens the command: those of `$TUI_DIALOG_ONLY` (comma separated parts of names) if set, else
/// all but the skipped ones.
pub(crate) fn wanted(name: &str) -> bool {
    let n = name.to_lowercase();
    match std::env::var("TUI_DIALOG_ONLY") {
        Ok(only) => only.split(',').any(|p| n.contains(&p.to_lowercase())),
        Err(_) => !SKIP.iter().any(|s| n.contains(s)),
    }
}

/// Opens every command that shows a dialog: `(command name, findings, screen)`.
fn open_all(size: (usize, usize)) -> Vec<(String, Vec<String>, String)> {
    let (app, ide, term) = boot_headless(size.0, size.1);
    let mut c = Ctx { app, ide, term };
    c.settle();
    let dir = sample_project(size.0 + 1000);
    c.on_ide(|app, i| {
        i.open_project_dir(app, &dir);
    });
    c.command("edit src/main.rs");
    let names: Vec<String> = c.app[c.ide]
        .palette_commands
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    let mut out = Vec::new();
    for name in names.into_iter().filter(|n| wanted(n)) {
        if let Some((findings, screen)) = c.modal_command(&format!("exec {name}")) {
            let f = findings
                .iter()
                .map(|f| f.what.clone())
                .filter(|w| !w.starts_with("empty-center"))
                .collect();
            out.push((name, f, screen));
        }
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    out
}

#[test]
#[ignore = "tool: writes every dialog screen to $TUI_DIALOG_DUMP"]
fn dump_dialogs() {
    let mut s = String::new();
    for size in [(160, 48), (120, 30), (100, 30)] {
        for (name, f, screen) in open_all(size) {
            let _ = writeln!(
                s,
                "==== {name} at {}x{} ({} findings)",
                size.0,
                size.1,
                f.len()
            );
            f.iter().for_each(|w| {
                let _ = writeln!(s, "  ! {w}");
            });
            for l in screen.lines() {
                let _ = writeln!(s, "{}", l.trim_end());
            }
        }
    }
    std::fs::write(
        std::env::var("TUI_DIALOG_DUMP").unwrap_or("/tmp/tui_dialogs.txt".into()),
        s,
    )
    .unwrap();
}

/// A dialog opened by `command`, with `key` pressed `n` times: the screen (and findings) before each press and
/// after the last one.
type Seen = std::sync::Arc<std::sync::Mutex<Vec<(Vec<String>, String)>>>;

#[allow(clippy::let_and_return)]
fn walk(c: &mut Ctx, command: &str, key: VirtualKey, n: usize) -> Vec<(Vec<String>, String)> {
    let seen: Seen = Default::default();
    fn step(
        app: &mut App,
        term: ccl::widgetsets::tui::HeadlessHandle,
        seen: Seen,
        key: VirtualKey,
        left: usize,
    ) {
        if app.modal_forms().is_empty() {
            return;
        }
        let f = super::tui_audit::audit(app, &term)
            .into_iter()
            .map(|f| f.what)
            .collect();
        seen.lock().unwrap().push((f, term.screen()));
        if left == 0 {
            term.key(VirtualKey::ESCAPE, ShiftState::empty());
            return;
        }
        term.key(key, ShiftState::empty());
        (0..3).for_each(|_| term.mouse_move(0, 0));
        let t = term.clone();
        app.sender()
            .queue(move |app| step(app, t, seen, key, left - 1));
    }
    let (t, s) = (c.term.clone(), seen.clone());
    c.app.sender().queue(move |app| step(app, t, s, key, n));
    (0..3).for_each(|_| c.term.mouse_move(0, 0));
    c.command(command);
    c.settle();
    let found = std::mem::take(&mut *seen.lock().unwrap());
    found
}

#[test]
#[ignore = "tool: writes every Options page to $TUI_DIALOG_DUMP"]
fn dump_options_pages() {
    let mut s = String::new();
    for size in [(160, 48), (100, 30)] {
        let (app, ide, term) = boot_headless(size.0, size.1);
        let mut c = Ctx { app, ide, term };
        c.settle();
        for (i, (f, screen)) in walk(&mut c, "exec Tools: Options", VirtualKey::DOWN, 40)
            .into_iter()
            .enumerate()
        {
            let _ = writeln!(
                s,
                "==== page {i} at {}x{} ({} findings)",
                size.0,
                size.1,
                f.len()
            );
            f.iter().for_each(|w| {
                let _ = writeln!(s, "  ! {w}");
            });
            for l in screen.lines() {
                let _ = writeln!(s, "{}", l.trim_end());
            }
        }
    }
    std::fs::write(
        std::env::var("TUI_DIALOG_DUMP").unwrap_or("/tmp/tui_options.txt".into()),
        s,
    )
    .unwrap();
}

#[test]
#[ignore = "tool: lists the menu command names to $TUI_DIALOG_DUMP"]
fn list_commands() {
    let (app, ide, _term) = boot_headless(160, 48);
    let names: Vec<String> = app[ide]
        .palette_commands
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    std::fs::write(
        std::env::var("TUI_DIALOG_DUMP").unwrap_or("/tmp/tui_cmds.txt".into()),
        names.join("\n"),
    )
    .unwrap();
}

/// What a dialog may not show on the terminal: a control outside the screen, a button whose caption is cut.  (The
/// notification toast of a failed language server is the status line's business.)
fn problems(findings: &[String]) -> Vec<&String> {
    findings
        .iter()
        .filter(|w| {
            (w.starts_with("outside:") && !w.contains("NotifyWindow") && !w.contains("Form "))
                || w.starts_with("truncated: Button")
        })
        .collect()
}

fn dialogs_are_clean(size: (usize, usize), names: &[&str]) {
    let (app, ide, term) = boot_headless(size.0, size.1);
    let mut c = Ctx { app, ide, term };
    c.settle();
    let dir = sample_project(size.0 * 100 + size.1);
    c.on_ide(|app, i| {
        i.open_project_dir(app, &dir);
    });
    c.command("edit src/main.rs");
    // What the IDE behind the dialogs has outside a small screen is not theirs.
    let behind: Vec<String> = super::tui_audit::audit(&c.app, &c.term)
        .into_iter()
        .map(|f| f.what)
        .collect();
    for name in names {
        let (findings, screen) = c
            .modal_command(&format!("exec {name}"))
            .unwrap_or_else(|| panic!("{name} did not open a dialog"));
        let found: Vec<String> = findings
            .into_iter()
            .map(|f| f.what)
            .filter(|w| !behind.contains(w))
            .collect();
        assert!(
            problems(&found).is_empty(),
            "{name} at {size:?}: {:?}\n{screen}",
            problems(&found)
        );
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_dialogs_fit_the_screen_at_160x48() {
    dialogs_are_clean(
        (160, 48),
        &[
            "File: New Items",
            "File: Reopen",
            "File: Workspace Trust",
            "View: Show View",
            "Project: Add Package",
            "Project: Application Style",
            "Git: Remote: Clone Repository",
            "AI: AI Assistant Settings",
            "Tools: Options",
            "Help: Check Environment",
            "Help: Key Assist",
            "Help: About Final Forge",
            "Run: Build Configurations",
            "Run: Edit Configurations",
            "Debug: Attach to Process",
            "Debug: Breakpoints: New Function Breakpoint",
            "Debug: Add Watch",
        ],
    );
}

#[test]
fn the_dialogs_fit_the_screen_at_100x30() {
    dialogs_are_clean(
        (100, 30),
        &[
            "Tools: Options",
            "File: Reopen",
            "Project: Add Package",
            "Help: About Final Forge",
            "Help: Check Environment",
            "Debug: Add Watch",
        ],
    );
}

/// Opens the dialog of `command`, presses `key` once it is up: whether the dialog was gone a few idle rounds later
/// (Esc closes whatever is left, so that the test never hangs).
pub(crate) fn closes_on(c: &mut Ctx, command: &str, key: VirtualKey) -> bool {
    let (state, term) = (
        std::rc::Rc::new(std::cell::Cell::new((0u32, None::<bool>))),
        c.term.clone(),
    );
    let seen = state.clone();
    c.app.on_idle.set(move |app, _| {
        let (n, answer) = seen.get();
        if answer.is_some() || app.modal_forms().is_empty() {
            return;
        }
        match n {
            0 => term.key(key, ShiftState::empty()),
            6.. => {
                seen.set((n, Some(false)));
                term.key(VirtualKey::ESCAPE, ShiftState::empty());
                return;
            }
            _ => {}
        }
        seen.set((n + 1, None));
    });
    c.command(command);
    c.settle();
    c.app.on_idle.clear();
    // The dialog closed by itself when the idle handler never reached its last round.
    let (n, answer) = state.get();
    n > 0 && answer.is_none()
}

#[test]
fn enter_accepts_and_escape_cancels_the_dialogs_on_the_terminal() {
    let (app, ide, term) = boot_headless(160, 48);
    let mut c = Ctx { app, ide, term };
    c.settle();
    let dir = sample_project(7);
    c.on_ide(|app, i| {
        i.open_project_dir(app, &dir);
    });
    for name in [
        "Tools: Options",
        "Run: Build Configurations",
        "Run: Edit Configurations",
        "Hotkey Macros: Replay Macro Multiple Times",
        "File: Reopen",
    ] {
        let cmd = format!("exec {name}");
        assert!(
            closes_on(&mut c, &cmd, VirtualKey::ESCAPE),
            "{name}: Escape does not close the dialog"
        );
        // (Options keeps Enter for its category tree.)
        if name != "Tools: Options" {
            assert!(
                closes_on(&mut c, &cmd, VirtualKey::RETURN),
                "{name}: Enter does not close the dialog"
            );
        }
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_dialogs_fit_the_default_windows_terminal_120x30() {
    dialogs_are_clean(
        (120, 30),
        &[
            "Tools: Options",
            "File: New Items",
            "File: Reopen",
            "Project: Add Package",
            "Help: About Final Forge",
            "Run: Build Configurations",
            "Run: Edit Configurations",
            "Debug: Add Watch",
            "Debug: Attach to Process",
            "Git: Remote: Clone Repository",
            // (Last: its workers answer after it closed, into whatever form took its place.)
            "Help: Check Environment",
        ],
    );
}

/// The Options pages are laid out in whole cells: no text lands on the bottom border of a group box.
#[test]
fn options_notes_stay_off_the_group_borders() {
    for size in [(160, 48), (100, 30)] {
        let (app, ide, term) = boot_headless(size.0, size.1);
        let mut c = Ctx { app, ide, term };
        c.settle();
        let pages = walk(&mut c, "exec Tools: Options", VirtualKey::DOWN, 12);
        assert!(pages.len() > 8, "the pages were walked: {}", pages.len());
        for (i, (_, screen)) in pages.iter().enumerate() {
            for line in screen.lines() {
                let chars: Vec<char> = line.chars().collect();
                for (at, _) in chars.iter().enumerate().filter(|(_, ch)| **ch == '╰') {
                    let end = chars[at..]
                        .iter()
                        .position(|ch| *ch == '╯')
                        .map_or(chars.len(), |n| at + n);
                    assert!(
                        chars[at + 1..end].iter().all(|ch| *ch == '─'),
                        "page {i} at {size:?}: {line}"
                    );
                }
            }
        }
    }
}
