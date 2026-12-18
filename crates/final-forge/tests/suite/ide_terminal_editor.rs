//! The integrated terminal (`features/terminal.rs`) and the editor polish
//! feature (`features/editor.rs`), headless: a real shell on a pseudo
//! terminal (cmd.exe on ConPTY on Windows, sh on Unix) echoing what is
//! typed, splitting and killing terminals, the View toggles reaching the
//! editors, zoom, folding and multi-cursor commands, and the project's
//! snippets in completion.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ccl::extra::terminal::Terminal;
use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::terminal::TerminalFeature;
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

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

fn run(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
    app.sync();
}

fn terminals(app: &App, ide: Handle<Ide>) -> Vec<Handle<Terminal>> {
    app[ide]
        .feature::<TerminalFeature>()
        .expect("the terminal feature")
        .terminals()
}

/// Pumps the terminal until its text satisfies `pred`.
fn wait_text(app: &mut App, t: Handle<Terminal>, secs: u64, pred: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        app.with_taken_as::<Terminal, _>(t, |app, t| t.pump(app));
        let text = app[t].text();
        if pred(&text) {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "timed out; the terminal shows:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_term_ed_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"rs_term_sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
    )
    .unwrap();
    dir
}

#[test]
fn terminal_runs_a_shell_in_the_project_with_the_ide_environment() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("shell");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_project_dir(app, &dir);
        // A quick shell for the test.
        i.set_feature_setting(
            app,
            "terminal.shell",
            if cfg!(windows) { "cmd" } else { "/bin/sh" },
        );
    });
    assert!(terminals(&app, ide).is_empty());
    run(&mut app, ide, "Terminal.New");
    let ts = terminals(&app, ide);
    assert_eq!(ts.len(), 1);
    let t = ts[0];
    assert!(app[t].is_running(), "the shell started");
    // Typed text reaches the shell and its output comes back, in the
    // project folder, with the IDE's variables.
    let probe = if cfg!(windows) {
        "echo rs%TERM_PROGRAM%rs & cd\n"
    } else {
        "echo rs${TERM_PROGRAM}rs; pwd\n"
    };
    app[t].send_text(probe);
    let text = wait_text(&mut app, t, 30, |s| s.contains("rsFinalForgers"));
    let name = dir.file_name().unwrap().to_string_lossy().to_string();
    wait_text(&mut app, t, 10, |s| {
        s.lines().any(|l| l.trim_end().ends_with(&name))
    });
    assert!(text.contains("rsFinalForgers"));
    // Split: a second shell in the same tab; Kill closes the focused pane,
    // then the tab.
    run(&mut app, ide, "Terminal.Split");
    assert_eq!(terminals(&app, ide).len(), 2);
    run(&mut app, ide, "Terminal.Kill");
    assert_eq!(terminals(&app, ide).len(), 1);
    run(&mut app, ide, "Terminal.Kill");
    assert!(terminals(&app, ide).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn terminal_menu_and_toggle_are_discoverable() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for (cmd, name) in [
        ("Terminal.New", "Terminal: New Terminal"),
        ("Terminal.Toggle", "View: Tool Windows: Terminal"),
        ("Terminal.RunProject", "Run: Run in Terminal"),
        ("Editor.WordWrap", "View: Word Wrap"),
    ] {
        let item = app[ide].command_menu_item(IdeCommand::Ext(ExtCommand(cmd)));
        assert!(item.is_some(), "{cmd} has a menu item ({name})");
    }
    // Toggle opens a terminal when there is none.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(
            app,
            "terminal.shell",
            if cfg!(windows) { "cmd" } else { "/bin/sh" },
        )
    });
    run(&mut app, ide, "Terminal.Toggle");
    assert_eq!(terminals(&app, ide).len(), 1);
    run(&mut app, ide, "Terminal.Kill");
}

fn open(app: &mut App, ide: Handle<Ide>, path: &std::path::Path) -> Handle<CodeEdit> {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None));
    app.sync();
    app[ide].editor_of(path).expect("the file is open")
}

#[test]
fn view_toggles_and_zoom_reach_the_editors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("toggles");
    let main = dir.join("src/main.rs");
    let e = open(&mut app, ide, &main);
    // Sticky scroll is on by default; bracket colors are off until switched on.
    assert!(app[e].sticky_scroll() && !app[e].bracket_pair_colors());
    assert!(!app[e].word_wrap());
    run(&mut app, ide, "Editor.WordWrap");
    assert!(app[e].word_wrap());
    assert!(app[ide].command_checked(&app, IdeCommand::Ext(ExtCommand("Editor.WordWrap"))));
    run(&mut app, ide, "Editor.Whitespace");
    assert!(app[e].show_whitespace());
    run(&mut app, ide, "Editor.ZoomIn");
    run(&mut app, ide, "Editor.ZoomIn");
    assert_eq!(app[e].zoom(), 2);
    run(&mut app, ide, "Editor.ZoomReset");
    assert_eq!(app[e].zoom(), 0);
    // A file opened later gets them too.
    std::fs::write(dir.join("src/lib.rs"), "pub fn f() {}\n").unwrap();
    let e2 = open(&mut app, ide, &dir.join("src/lib.rs"));
    assert!(app[e2].word_wrap() && app[e2].show_whitespace());
    run(&mut app, ide, "Editor.WordWrap");
    run(&mut app, ide, "Editor.Whitespace");
    assert!(!app[e].word_wrap() && !app[e2].show_whitespace());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn edit_commands_fold_and_add_cursors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("edit");
    let main = dir.join("src/main.rs");
    let e = open(&mut app, ide, &main);
    app[e].set_caret(TextPos::new(1, 8), false);
    run(&mut app, ide, "Editor.NextOccurrence");
    assert_eq!(app[e].selected_text(), "x");
    run(&mut app, ide, "Editor.AllOccurrences");
    assert_eq!(
        app[e].cursor_count(),
        2,
        "x in `let x` and in the format string"
    );
    app[e].set_caret(TextPos::new(1, 0), false);
    run(&mut app, ide, "Editor.CursorBelow");
    assert_eq!(app[e].cursor_count(), 2);
    app[e].set_caret(TextPos::new(1, 0), false);
    run(&mut app, ide, "Editor.FoldAll");
    assert!(app[e].is_folded(0));
    run(&mut app, ide, "Editor.UnfoldAll");
    assert!(!app[e].is_folded(0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn project_snippets_join_completion() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("snippets");
    std::fs::create_dir_all(dir.join(".forge/snippets")).unwrap();
    std::fs::write(dir.join(".forge/snippets/rust.json"), r#"{ "Hello": { "prefix": "hello", "body": "println!(\"hello ${1:world}\");$0", "description": "Say hello" } }"#).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    let e = open(&mut app, ide, &dir.join("src/main.rs"));
    assert!(app[e].user_snippets().iter().any(|s| s.label == "hello"));
    app[e].set_caret(TextPos::new(1, 0), false);
    run(&mut app, ide, "Editor.InsertSnippet");
    assert!(app[e].completion_labels().contains(&"hello".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_without_a_formatter_still_saves() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("fmt");
    let main = dir.join("src/main.rs");
    let e = open(&mut app, ide, &main);
    // Format on save for Rust, with no rust-analyzer running: saved as is.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "editor.format_on_save.rust", "true")
    });
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.insert_text(app, "// x\n"));
    let i = app[ide].doc_index(&main).unwrap();
    let saved = app
        .with_taken_as::<Ide, _>(ide, |app, ide| ide.save_doc(app, i))
        .unwrap();
    assert!(saved);
    assert!(
        std::fs::read_to_string(&main)
            .unwrap()
            .starts_with("// x\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pumps until `done` holds, or panics after `secs`.
fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// With a real rust-analyzer (slow, so ignored by default): code lens
/// above items, and format on save.
#[test]
#[ignore = "external: rust-analyzer"]
fn rust_analyzer_code_lens_and_format_on_save() {
    final_forge::register_languages();
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer is not installed"
    );
    let (mut app, ide) = ide();
    let dir = project("ra");
    let main = dir.join("src/main.rs");
    std::fs::write(&main, "struct Point {\n    x: i32,\n}\n\nfn main() {\n    let p = Point { x: 1 };\n    println!(\"{}\", p.x);\n}\nfn   helper( x:i32 )->i32{ x+1 }\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let e = open(&mut app, ide, &main);
    // Run on main, references on the struct.
    pump_until(&mut app, 240, "code lens", |app| {
        app[e]
            .decorations("lens")
            .is_some_and(|d| d.virtual_lines.iter().any(|v| v.text.contains("Run")))
    });
    let d = app[e].decorations("lens").unwrap().clone();
    let run = d
        .virtual_lines
        .iter()
        .find(|v| v.text.contains("Run"))
        .unwrap();
    assert_eq!(run.line, 4, "{d:?}");
    // Format on save: rustfmt through rust-analyzer before the file is written.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "editor.format_on_save.rust", "true")
    });
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
        ed.set_caret(TextPos::new(8, 0), false);
        ed.insert_text(app, "\n");
    });
    let i = app[ide].doc_index(&main).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.save_doc(app, i));
    let text = std::fs::read_to_string(&main).unwrap();
    assert!(
        text.contains("fn helper(x: i32) -> i32 {"),
        "formatted on save:\n{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the shell ends -------------------------------------------------------------------

fn shell_setup(app: &mut App, ide: Handle<Ide>, on_exit: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(
            app,
            "terminal.shell",
            if cfg!(windows) { "cmd" } else { "/bin/sh" },
        );
        i.set_feature_setting(app, "terminal.on_exit", on_exit);
    });
}

/// Pumps every terminal and the deferred work until `pred` holds.
fn settle(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    pred: impl Fn(&App, Handle<Ide>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        for t in terminals(app, ide) {
            app.with_taken_as::<Terminal, _>(t, |app, t| t.pump(app));
        }
        app.sync();
        if pred(app, ide) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn page_shown(app: &App, ide: Handle<Ide>) -> bool {
    app[ide].page_visible(app, "terminal")
}

#[test]
fn a_shell_that_exits_cleanly_closes_its_tab_and_the_group() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    shell_setup(&mut app, ide, "");
    run(&mut app, ide, "Terminal.New");
    let t = terminals(&app, ide)[0];
    assert!(page_shown(&app, ide), "the Terminal page shows");
    app[t].send_text("exit\n");
    settle(&mut app, ide, 30, "the tab closes", |a, i| {
        terminals(a, i).is_empty()
    });
    assert!(
        !page_shown(&app, ide),
        "the page (and the pane with it) collapsed"
    );
    // And a new terminal brings it back.
    run(&mut app, ide, "Terminal.New");
    assert_eq!(terminals(&app, ide).len(), 1);
    assert!(page_shown(&app, ide));
    run(&mut app, ide, "Terminal.Kill");
}

#[test]
fn a_shell_that_fails_stays_with_the_exit_code_and_restarts() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    shell_setup(&mut app, ide, "");
    run(&mut app, ide, "Terminal.New");
    let t = terminals(&app, ide)[0];
    app[t].send_text("exit 3\n");
    let text = wait_text(&mut app, t, 30, |s| {
        s.contains("The terminal process exited with code 3.")
    });
    assert!(text.contains("Press Enter to restart"), "{text}");
    app.sync();
    assert_eq!(terminals(&app, ide).len(), 1, "the tab stays");
    assert!(page_shown(&app, ide));
    assert!(!app[t].is_running());
    // Restart brings a shell back in the same pane.
    run(&mut app, ide, "Terminal.Restart");
    assert!(app[t].is_running(), "restarted");
    app[t].send_text("echo back${TERM_PROGRAM}\n");
    if !cfg!(windows) {
        wait_text(&mut app, t, 30, |s| s.contains("backFinalForge"));
    }
    // Killing it closes the tab and the page.
    run(&mut app, ide, "Terminal.Kill");
    assert!(terminals(&app, ide).is_empty());
    assert!(!page_shown(&app, ide));
}

#[test]
fn the_close_on_exit_setting_closes_failed_shells_always_keeps_clean_ones_and_applies_live() {
    final_forge::register_languages();
    // Close always: a failing shell closes too.
    let (mut app, ide) = ide();
    shell_setup(&mut app, ide, "always");
    run(&mut app, ide, "Terminal.New");
    let t = terminals(&app, ide)[0];
    app[t].send_text("exit 3\n");
    settle(&mut app, ide, 30, "close always", |a, i| {
        terminals(a, i).is_empty()
    });

    // Keep open: a clean exit stays.
    shell_setup(&mut app, ide, "keep");
    run(&mut app, ide, "Terminal.New");
    let t = terminals(&app, ide)[0];
    app[t].send_text("exit\n");
    wait_text(&mut app, t, 30, |s| {
        s.contains("The terminal process exited with code 0.")
    });
    app.sync();
    assert_eq!(terminals(&app, ide).len(), 1, "kept open");
    // The setting applies live: switching to close-always closes the ended shell.
    shell_setup(&mut app, ide, "always");
    // Tools > Options announces a saved change to every feature.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.feature_event(app, &features::IdeEvent::SettingsChanged)
    });
    settle(&mut app, ide, 10, "the live setting closes it", |a, i| {
        terminals(a, i).is_empty()
    });
    assert!(!page_shown(&app, ide));
}

#[test]
fn a_task_terminal_stays_after_its_process_ends() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    shell_setup(&mut app, ide, "always");
    let (prog, args): (&str, Vec<String>) = if cfg!(windows) {
        ("cmd", vec!["/c".into(), "exit 0".into()])
    } else {
        (
            "/bin/sh",
            vec!["-c".into(), "echo task-output; exit 0".into()],
        )
    };
    let cwd = final_forge::tempdirs::system_temp_dir();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<TerminalFeature, _>(app, |t, ide, app| {
            t.run_program(
                ide,
                app,
                "task",
                std::path::Path::new(prog),
                args,
                (&cwd, &[]),
            )
        });
    });
    app.sync();
    let t = terminals(&app, ide)[0];
    let text = wait_text(&mut app, t, 30, |s| {
        s.contains("Process finished with exit code 0")
    });
    app.sync();
    if !cfg!(windows) {
        assert!(text.contains("task-output"), "{text}");
    }
    assert_eq!(
        terminals(&app, ide).len(),
        1,
        "a task's tab is not closed on its own"
    );
    assert!(page_shown(&app, ide));
    run(&mut app, ide, "Terminal.Kill");
    assert!(terminals(&app, ide).is_empty());
}

#[test]
fn closing_one_pane_of_a_split_keeps_the_other() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    shell_setup(&mut app, ide, "");
    run(&mut app, ide, "Terminal.New");
    run(&mut app, ide, "Terminal.Split");
    let ts = terminals(&app, ide);
    assert_eq!(ts.len(), 2);
    app[ts[1]].send_text("exit\n");
    settle(&mut app, ide, 30, "the pane closes", |a, i| {
        terminals(a, i).len() == 1
    });
    assert!(page_shown(&app, ide), "the other pane keeps the page");
    run(&mut app, ide, "Terminal.Kill");
    assert!(!page_shown(&app, ide));
}
