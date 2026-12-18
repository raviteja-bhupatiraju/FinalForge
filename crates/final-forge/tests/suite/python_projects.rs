//! Python projects managed by uv and Pixi, end to end: the template is
//! made and opened, its environment is made at once (`uv sync`, `pixi
//! install`), the language server from that environment analyses with it
//! (an installed package resolves, a missing one is reported; hover,
//! completion and go to definition answer, into the environment's
//! packages too), F9 runs the entry point through the manager, a
//! traceback lands in Messages, and the Test Explorer's runner reads
//! pytest.  They need uv (Pixi) and the network the first time, so they
//! are ignored by default:
//! `cargo test -p final-forge --test suite python_projects -- --ignored`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::wizards::Wizard;
use final_forge::lang::python_project::{self as project, Manager};

fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn rows(app: &App, lb: Handle<ListBox>) -> String {
    app[lb].items().as_slice().join("\n")
}

/// Makes template `key` in a new folder with the IDE and opens it; waits
/// for the environment the IDE makes when it opens.
fn open_template(key: &str, folder: &str) -> (App, Handle<Ide>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("{folder}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let t = final_forge::lang::by_id("python")
        .unwrap()
        .templates()
        .iter()
        .find(|t| t.key == key)
        .unwrap();
    let made = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.make_project(app, Wizard::Lang(t), &dir))
        .unwrap();
    assert!(made.is_ok(), "{made:?}");
    // The environment is made at once (its build runs in the Messages pane).
    pump_until(&mut app, 600, "the environment", |app| {
        !app[ide].building && project::env_python(&dir).is_some()
    });
    (app, ide, dir)
}

/// The language server of the project's environment: an installed
/// package (pytest, a development dependency) resolves and a missing one
/// is reported; hover, completion and go to definition answer.
fn check_language_server(app: &mut App, ide: Handle<Ide>, dir: &Path, file: &Path) {
    // The server came with the environment.
    let server = project::env_program(dir, "basedpyright-langserver");
    assert!(
        server.is_some(),
        "basedpyright is not in {}",
        project::env_root(dir).display()
    );
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == file)
        .map(|d| d.editor)
        .expect("the file is open");
    let text = "import pytest\nimport not_a_real_package\n\n\ndef greet(name: str) -> str:\n    return \"Hello, \" + name\n\n\ndef main() -> None:\n    print(greet(\"x\"))\n    pytest.raises\n    greet(1)\n";
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.select_all();
        e.insert_text(app, text);
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
    let status = app[ide].status.unwrap();
    let end = Instant::now() + Duration::from_secs(180);
    while !app[editor]
        .diagnostics()
        .iter()
        .any(|d| d.message.contains("not_a_real_package"))
    {
        let panels: Vec<String> = (0..app[status].panels().len())
            .map(|i| app[status].panel_text(i).to_string())
            .collect();
        assert!(
            Instant::now() < end,
            "timed out waiting for Python diagnostics: {panels:?} {:?}",
            app[editor].diagnostics()
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }
    let diags: Vec<String> = app[editor]
        .diagnostics()
        .iter()
        .map(|d| format!("{}: {}", d.range.start.line, d.message))
        .collect();
    // pytest resolves (it is in the environment), the type error is found.
    assert!(!diags.iter().any(|d| d.contains("\"pytest\"")), "{diags:?}");
    assert!(diags.iter().any(|d| d.starts_with("11:")), "{diags:?}");

    // Hover on `raises` (line 10) shows pytest's function.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        let mut pos = TextPos::new(10, 12);
        ccl::fire!(e.on_hover_request, app, e, &mut pos);
    });
    pump_until(app, 60, "hover", |app| app[editor].hover_visible());
    let hover = app[editor].hover_lines().join("\n");
    assert!(hover.contains("raises"), "{hover}");

    // Completion after `pytest.` offers pytest's names.
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(12, 0), false);
        e.insert_text(app, "    pytest.\n");
    });
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.set_caret(TextPos::new(12, 11), false);
        let mut args = ccl::extra::CompletionRequestArgs {
            pos: TextPos::new(12, 11),
            trigger: Some('.'),
            manual: false,
        };
        ccl::fire!(e.on_completion_request, app, e, &mut args);
    });
    pump_until(app, 60, "completions", |app| {
        app[editor].completion_visible()
    });
    let labels = app[editor].completion_labels();
    assert!(
        labels.iter().any(|l| l == "fixture") && labels.iter().any(|l| l == "raises"),
        "{labels:?}"
    );
    app[editor].hide_completions();

    // F12 on `greet` (line 9) goes to its definition on line 4.
    app[editor].set_caret(TextPos::new(9, 11), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    pump_until(app, 30, "go to definition", |app| {
        app[editor].caret().line == 4
    });
    // F12 on `raises` opens pytest's source in the environment.
    app[editor].set_caret(TextPos::new(10, 12), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::OpenCode));
    let env = project::env_root(dir);
    pump_until(app, 30, "go to a definition in the environment", |app| {
        app[ide].docs.iter().any(|d| d.path.starts_with(&env))
    });
}

/// F9: the build (sync and check), then the entry point through the
/// manager, its output in Output; a traceback lands in Messages at the
/// project's line.
fn check_run(app: &mut App, ide: Handle<Ide>, entry: &Path, expected: &str) {
    let output = app[ide].output.unwrap();
    let messages = app[ide].messages.unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, entry, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    let end = Instant::now() + Duration::from_secs(300);
    while !(rows(app, output).contains(expected)
        && rows(app, output).contains("exited with code 0"))
    {
        assert!(
            Instant::now() < end,
            "timed out waiting for the program's output.
Output:
{}
Messages:
{}",
            rows(app, output),
            rows(app, messages)
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(30));
    }

    // A program that raises (edited in the editor: F9 saves it): its
    // traceback becomes clickable messages.
    let text = std::fs::read_to_string(entry).unwrap();
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == entry)
        .map(|d| d.editor)
        .unwrap();
    let raising = text.replace(
        "def main() -> None:\n",
        "def main() -> None:\n    raise ValueError(\"bad value\")\n",
    );
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.select_all();
        e.insert_text(app, &raising);
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::RunApp));
    pump_until(app, 300, "the traceback in Messages", |app| {
        app[ide]
            .build_messages
            .iter()
            .flatten()
            .any(|m| m.is_error() && m.text.contains("bad value"))
    });
    let m = app[ide]
        .build_messages
        .iter()
        .flatten()
        .find(|m| m.is_error())
        .unwrap()
        .clone();
    let line = std::fs::read_to_string(entry)
        .unwrap()
        .lines()
        .position(|l| l.contains("raise ValueError"))
        .unwrap()
        + 1;
    assert!(
        m.file
            .as_deref()
            .is_some_and(|f| final_forge::lang::same_file(f, entry))
            && m.line == line,
        "{m:?}\n{}",
        rows(app, messages)
    );
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.select_all();
        e.insert_text(app, &text);
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save));
}

/// The Test Explorer's runner: pytest through the manager, read back.
fn check_pytest(dir: &Path) {
    use final_forge::testing::TestStatus;
    let support = final_forge::lang::by_id("python").unwrap().tests().unwrap();
    let items = support.scan(dir);
    assert_eq!(items.len(), 1, "{items:?}");
    let cmd = support.run_commands(dir, Path::new("uv"), None).remove(0);
    let out = std::process::Command::new(&cmd.program)
        .args(&cmd.args)
        .current_dir(&cmd.dir)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let mut parser = support.parser(dir, &items);
    let mut events: Vec<_> = text.lines().flat_map(|l| parser.line(l)).collect();
    events.extend(parser.finish(out.status.code()));
    assert!(events.iter().any(|e| matches!(e, final_forge::lang::testing::TestEvent::Finished(id, r) if *id == items[0].id && r.status == TestStatus::Passed)), "{text}\n{events:?}");
}

#[test]
#[ignore = "external"]
fn a_uv_project_is_synced_analysed_run_and_tested() {
    if Manager::Uv.locate().is_none() {
        eprintln!("uv is not installed; skipped");
        return;
    }
    let (mut app, ide, dir) = open_template("python_uv_app", "rs_py_uv");
    let name = final_forge::designer::codegen::package_name(&dir);
    let module = project::module_name(&name);
    let init = dir.join("src").join(&module).join("__init__.py");
    assert!(dir.join("uv.lock").is_file() && dir.join(".venv").is_dir());
    check_run(&mut app, ide, &init, &format!("Hello, {name}!"));
    check_pytest(&dir);
    let scratch = dir.join("src").join(&module).join("scratch.py");
    std::fs::write(&scratch, "").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &scratch, None));
    check_language_server(&mut app, ide, &dir, &scratch);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "external"]
fn a_pixi_project_is_installed_analysed_run_and_tested() {
    if Manager::Pixi.locate().is_none() {
        eprintln!("pixi is not installed; skipped");
        return;
    }
    let (mut app, ide, dir) = open_template("python_pixi_app", "rs_py_pixi");
    let name = final_forge::designer::codegen::package_name(&dir);
    assert!(dir.join("pixi.lock").is_file());
    check_run(
        &mut app,
        ide,
        &dir.join("main.py"),
        &format!("Hello, {name}!"),
    );
    check_pytest(&dir);
    let scratch = dir.join("scratch.py");
    std::fs::write(&scratch, "").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &scratch, None));
    check_language_server(&mut app, ide, &dir, &scratch);
    let _ = std::fs::remove_dir_all(&dir);
}
