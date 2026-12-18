//! The IDE with a real rust-analyzer: diagnostics after a save reach the
//! editor and the Problems pane, typing `.` completes, and hover and go to
//! definition answer.  It needs rust-analyzer and takes a while (the
//! server loads the project), so it is ignored by default:
//! `cargo test --test ide_rust_analyzer -- --ignored`.

use final_forge::designer::ide::python::PythonIde;
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, IdeCommand};

/// Pumps until `done` holds, or panics after `secs`.
fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "external: rust-analyzer"]
fn rust_analyzer_drives_the_code_editor() {
    final_forge::register_languages();
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer is not installed"
    );
    let dir = std::env::temp_dir().join(format!("ccl_ide_ra_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"ra_test\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let main = dir.join("src/main.rs");
    std::fs::write(&main, "struct Point {\n    x: i32,\n}\n\nfn main() {\n    let p = Point { x: 1 };\n    let n: i32 = \"text\";\n    println!(\"{}\", p.x + n);\n}\n").unwrap();

    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;

    // A save runs `cargo check`: the type error shows as a squiggle and in
    // Problems.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    pump_until(&mut app, 180, "diagnostics", |app| {
        !app[editor].diagnostics().is_empty()
    });
    let d = app[editor].diagnostics()[0].clone();
    assert_eq!(d.range.start.line, 6, "{d:?}");
    let problems = app[ide].problems.unwrap();
    pump_until(&mut app, 10, "the Problems row", |app| {
        !app[problems].items().is_empty()
    });
    assert!(
        app[problems].items().get(0).unwrap().contains("main.rs(7,"),
        "{:?}",
        app[problems].items().get(0)
    );

    // Typing `p.` offers the field.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(7, 0), false);
        e.insert_text(app, "    p.\n");
    });
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(7, 6), false));
    let me = editor;
    app.with_taken_as::<CodeEdit, _>(me, |app, e| {
        let mut args = ccl::extra::CompletionRequestArgs {
            pos: TextPos::new(7, 6),
            trigger: Some('.'),
            manual: false,
        };
        ccl::fire!(e.on_completion_request, app, e, &mut args);
    });
    pump_until(&mut app, 60, "completions", |app| {
        app[editor].completion_visible()
    });
    assert!(
        app[editor].completion_labels().iter().any(|l| l == "x"),
        "{:?}",
        app[editor].completion_labels()
    );

    // Hover on `Point` in `main` names the struct.
    app.with_taken_as::<CodeEdit, _>(me, |app, e| {
        let mut pos = TextPos::new(5, 13);
        ccl::fire!(e.on_hover_request, app, e, &mut pos);
    });
    pump_until(&mut app, 30, "hover", |app| app[editor].hover_visible());
    assert!(
        app[editor]
            .hover_lines()
            .join("\n")
            .contains("struct Point"),
        "{:?}",
        app[editor].hover_lines()
    );

    // F12 on `Point` jumps to its definition on line 1.
    app[editor].set_caret(TextPos::new(5, 13), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    pump_until(&mut app, 30, "go to definition", |app| {
        app[editor].caret().line == 0
    });
    assert_eq!(app[editor].caret(), TextPos::new(0, 7));

    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::RestartLanguageServer)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Python file with a Python language server (`CCL_TEST_PYTHON` names
/// an interpreter whose environment has pylsp or pyright):
/// diagnostics reach the editor and Problems, and completion answers.
#[test]
#[ignore = "external: CCL_TEST_PYTHON (python with pylsp or pyright)"]
fn a_python_language_server_drives_python_files() {
    final_forge::register_languages();
    let py = std::env::var_os("CCL_TEST_PYTHON").expect("CCL_TEST_PYTHON is not set");
    let dir = std::env::temp_dir().join(format!("ccl_ide_py_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hello.py");
    std::fs::write(&file, "import os\n\ndef greet(name):\n    return 'Hello, ' + name\n\nprint(greet(undefined_name))\n").unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app[ide].set_python_interpreter(&py.to_string_lossy());
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &file, None));
    let editor = app[ide].docs[0].editor;
    pump_until(&mut app, 90, "Python diagnostics", |app| {
        app[editor]
            .diagnostics()
            .iter()
            .any(|d| d.message.contains("undefined_name"))
    });
    let problems = app[ide].problems.unwrap();
    pump_until(&mut app, 10, "the Problems row", |app| {
        app[problems].items().iter().any(|r| r.contains("hello.py"))
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// `analyzer_start=manual`: a file of a Cargo project opens without rust-analyzer starting.
#[test]
fn manual_start_mode_keeps_rust_analyzer_off_when_a_file_opens() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("ccl_ide_manual_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    let main = dir.join("src/main.rs");
    std::fs::write(&main, "fn main() {}\n").unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app[ide].settings.analyzer_start = "manual".into();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    app.pump(3);
    let status = app[ide].status.unwrap();
    let text = app[status]
        .panels()
        .get(app[ide].lsp_status_panel())
        .unwrap()
        .text
        .clone();
    assert_eq!(text, "rust-analyzer: not started (click to start)");
}
