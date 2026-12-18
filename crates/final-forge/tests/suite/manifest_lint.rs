//! Inline linting of `Cargo.toml` and `craw.toml`, through the headless IDE: squiggles, Problems
//! (through the status bar's counter), the 300 ms debounce, the "did you mean" quick fix, and the
//! language server's manifest errors on their line instead of in a dialog.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, DiagnosticSeverity, TextPos, TextRange};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::manifest_lint;
use final_forge::lsp::LspEvent;
use lsp_types as lt;

fn new_ide() -> (App, Handle<Ide>) {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs-manifest-lint-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pump_until(app: &mut App, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open(app: &mut App, ide: Handle<Ide>, file: &Path) -> Handle<CodeEdit> {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            file,
            Some(TextPos::new(0, 0))
        ))
        .unwrap()
    );
    app[ide].editor_of(file).unwrap()
}

/// (line, col, end col, source, code) of each squiggle.
fn squiggles(app: &App, e: Handle<CodeEdit>) -> Vec<(usize, usize, usize, String, String)> {
    app[e]
        .diagnostics()
        .iter()
        .map(|d| {
            (
                d.range.start.line,
                d.range.start.col,
                d.range.end.col,
                d.source.clone().unwrap_or_default(),
                d.code.clone().unwrap_or_default(),
            )
        })
        .collect()
}

fn counter(app: &App, ide: Handle<Ide>) -> (usize, usize) {
    app[app[ide].status.unwrap()].problems().unwrap_or((0, 0))
}

const BAD: &str =
    "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2022\"\nedtion = \"2021\"\n";

#[test]
fn a_bad_cargo_toml_gets_squiggles_and_problems_rows() {
    let dir = scratch("open");
    let file = dir.join("Cargo.toml");
    std::fs::write(&file, BAD).unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    assert_eq!(
        squiggles(&app, editor),
        vec![
            (
                3,
                10,
                16,
                "Cargo.toml".to_string(),
                "manifest-edition".to_string()
            ),
            (
                4,
                0,
                6,
                "Cargo.toml".to_string(),
                "manifest-unknown-key".to_string()
            ),
        ]
    );
    assert_eq!(
        app[editor].diagnostics()[0].severity,
        DiagnosticSeverity::Error
    );
    assert_eq!(
        app[editor].diagnostics()[1].severity,
        DiagnosticSeverity::Warning
    );
    let rows = manifest_lint::problems(&app[ide]);
    assert_eq!(
        rows.iter()
            .map(|p| (p.pos.line, p.rank))
            .collect::<Vec<_>>(),
        vec![(3, 0), (4, 1)]
    );
    pump_until(&mut app, "the Problems counter", |app| {
        counter(app, ide) == (1, 1)
    });
    // Closing the document clears them.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        let doc = i.doc_index(&file).unwrap();
        i.close_doc(app, doc, false)
    });
    assert!(manifest_lint::problems(&app[ide]).is_empty());
    pump_until(&mut app, "the counter to clear", |app| {
        counter(app, ide) == (0, 0)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lint_follows_edits_after_a_pause_and_clears_when_the_manifest_is_valid() {
    let dir = scratch("edit");
    let file = dir.join("Cargo.toml");
    std::fs::write(&file, BAD).unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    assert_eq!(squiggles(&app, editor).len(), 2);
    let fix = [
        (
            TextRange::new(TextPos::new(3, 10), TextPos::new(3, 16)),
            "\"2021\"".to_string(),
        ),
        (
            TextRange::new(TextPos::new(4, 0), TextPos::new(4, 14)),
            "# fine".to_string(),
        ),
    ];
    app.with_taken_as::<CodeEdit, _>(editor.id(), |app, e| e.apply_edits(app, &fix));
    // Not at once: the lint waits for a pause in typing.
    assert_eq!(squiggles(&app, editor).len(), 2);
    pump_until(&mut app, "the squiggles to clear", |app| {
        squiggles(app, editor).is_empty()
    });
    pump_until(&mut app, "the counter to clear", |app| {
        counter(app, ide) == (0, 0)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_did_you_mean_quick_fix_replaces_the_key() {
    let dir = scratch("fix");
    let file = dir.join("Cargo.toml");
    std::fs::write(
        &file,
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedtion = \"2021\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    app[editor].set_caret(TextPos::new(3, 2), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.quick_fix(app));
    assert_eq!(app[editor].line_text(3), "edition = \"2021\"");
    pump_until(&mut app, "the squiggle to clear", |app| {
        squiggles(app, editor).is_empty()
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn craw_toml_is_linted_with_its_own_source() {
    let dir = scratch("craw");
    let file = dir.join("craw.toml");
    std::fs::write(
        &file,
        "[project]\nname = \"p\"\nentry = \"gone.craw\"\nauthor = \"me\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    assert_eq!(
        squiggles(&app, editor),
        vec![
            (2, 8, 19, "craw.toml".to_string(), "craw-entry".to_string()),
            (
                3,
                0,
                6,
                "craw.toml".to_string(),
                "manifest-unknown-key".to_string()
            ),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn server_says(app: &mut App, ide: Handle<Ide>, text: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.lsp_event(
            app,
            LspEvent::Message {
                typ: lt::MessageType::ERROR,
                text: text.to_string(),
            },
        )
    });
}

#[test]
fn a_server_message_with_a_position_goes_on_its_line_without_a_dialog() {
    let dir = scratch("server");
    let file = dir.join("Cargo.toml");
    // Valid for the lint (it does not know the dependency is wrong at the registry).
    std::fs::write(
        &file,
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    let before = app[ide].notifications.len();
    let text = format!(
        "rust-analyzer failed to load workspace: Failed to read Cargo metadata: error: could not resolve the thing\n --> {}:6:9\n  |\n6 | serde = \"1\"\n",
        file.display()
    );
    server_says(&mut app, ide, &text);
    assert_eq!(
        app[ide].notifications.len(),
        before,
        "no toast, no notification"
    );
    let found = squiggles(&app, editor);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].0, found[0].1, found[0].4.as_str()),
        (5, 8, "manifest-load")
    );
    assert!(
        app[editor].diagnostics()[0]
            .message
            .contains("could not resolve the thing")
    );
    pump_until(&mut app, "the Problems counter", |app| {
        counter(app, ide) == (1, 0)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_lint_already_says_is_shown_once_and_other_errors_still_notify() {
    let dir = scratch("once");
    let file = dir.join("Cargo.toml");
    std::fs::write(
        &file,
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2022\"\n",
    )
    .unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    let before = app[ide].notifications.len();
    let text = format!(
        "error: failed to parse manifest at `{}`\n\nCaused by:\n  TOML parse error at line 4, column 11\n    |\n  4 | edition = \"2022\"\n    |           ^\n  unsupported\n",
        file.display()
    );
    server_says(&mut app, ide, &text);
    assert_eq!(app[ide].notifications.len(), before);
    assert_eq!(
        squiggles(&app, editor).len(),
        1,
        "{:?}",
        squiggles(&app, editor)
    );
    assert_eq!(manifest_lint::problems(&app[ide]).len(), 1);
    // An error without a manifest position keeps its notification.
    server_says(
        &mut app,
        ide,
        "proc macro server failed to start (manifest-lint test)",
    );
    assert!(app[ide].notifications.len() > before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn language_server_diagnostics_keep_the_manifest_squiggles() {
    let dir = scratch("merge");
    let file = dir.join("Cargo.toml");
    std::fs::write(&file, BAD).unwrap();
    let (mut app, ide) = new_ide();
    let editor = open(&mut app, ide, &file);
    let diagnostics = vec![lt::Diagnostic {
        range: lt::Range::new(lt::Position::new(1, 0), lt::Position::new(1, 4)),
        severity: Some(lt::DiagnosticSeverity::WARNING),
        source: Some("other".into()),
        message: "from a server".into(),
        ..Default::default()
    }];
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.lsp_event(
            app,
            LspEvent::Diagnostics {
                path: file.clone(),
                version: None,
                diagnostics,
            },
        )
    });
    let found = squiggles(&app, editor);
    assert!(
        found.iter().filter(|d| d.3 == "Cargo.toml").count() == 2,
        "{found:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
