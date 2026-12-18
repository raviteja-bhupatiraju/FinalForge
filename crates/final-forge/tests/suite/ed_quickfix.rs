//! Quick fix, source actions and statements through the real key path:
//! Ctrl+1 (Eclipse) and Alt+Enter (IntelliJ) apply a lone suggestion of a
//! local provider without a language server, Complete Current Statement
//! (Ctrl+Shift+Enter, IntelliJ) finishes the caret's line, and the
//! Organize Imports and Extract keys follow the profile.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::quickfix::{ActionContext, ActionProvider, LocalAction};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn ext(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

fn sc(s: &str) -> ShortCut {
    ShortCut::parse(s).unwrap()
}

fn open(name: &str, text: &str) -> (App, Handle<Ide>, Handle<CodeEdit>, PathBuf) {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let dir = std::env::temp_dir().join(format!("ed_quickfix_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.rs");
    std::fs::write(&file, text).unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &file,
            Some(TextPos::new(0, 0))
        ))
        .unwrap()
    );
    let e = app[ide].docs[0].editor;
    assert!(app.set_focus(e.id()));
    (app, ide, e, dir)
}

fn use_profiles(app: &mut App, ide: Handle<Ide>, i: &str, e: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, x| x.use_key_profiles(app, i, e));
}

/// A provider with one action on lines that contain `STALE`; it counts the runs.
struct Stale(Rc<Cell<usize>>);

impl ActionProvider for Stale {
    fn actions(&self, ide: &Ide, app: &App, ctx: &ActionContext) -> Vec<LocalAction> {
        let Some(e) = ide.active_editor(app) else {
            return Vec::new();
        };
        if !app[e].line_text(ctx.caret.line).contains("STALE") {
            return Vec::new();
        }
        let (runs, line) = (self.0.clone(), ctx.caret.line);
        vec![
            LocalAction::new("Update STALE to FRESH", move |ide, app| {
                runs.set(runs.get() + 1);
                let e = ide.active_editor(app).unwrap();
                let text = app[e].line_text(line).replace("STALE", "FRESH");
                app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
                    ed.apply_edits(
                        app,
                        &[(
                            ccl::extra::TextRange::new(
                                TextPos::new(line, 0),
                                TextPos::new(line, app_line_len(ed, line)),
                            ),
                            text,
                        )],
                    );
                });
            })
            .preferred(),
        ]
    }
}

fn app_line_len(ed: &CodeEdit, line: usize) -> usize {
    ed.line_text(line).chars().count()
}

fn register(app: &mut App, ide: Handle<Ide>) -> Rc<Cell<usize>> {
    let runs = Rc::new(Cell::new(0));
    let ok = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.register_action_provider(app, Box::new(Stale(runs.clone())))
        })
        .unwrap();
    assert!(ok, "the quick fix feature is installed");
    runs
}

#[test]
fn ctrl_1_applies_the_one_local_suggestion() {
    let (mut app, ide, e, _dir) = open("eclipse", "dep = \"STALE\"\nother\n");
    let runs = register(&mut app, ide);
    // Off a line the provider knows, nothing runs.
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(1, 0), false));
    app.key_down(
        VirtualKey::from_char('1'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    assert_eq!(runs.get(), 0);
    assert_eq!(app[e].line_text(0), "dep = \"STALE\"");
    // On it: one suggestion, applied at once, without a list.
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(0, 3), false));
    assert!(app.key_down(
        VirtualKey::from_char('1'),
        ShiftState::of(&[ShiftKey::Ctrl])
    ));
    assert_eq!(runs.get(), 1);
    assert_eq!(app[e].line_text(0), "dep = \"FRESH\"");
}

#[test]
fn alt_enter_is_quick_fix_in_the_intellij_profile() {
    let (mut app, ide, e, _dir) = open("intellij", "x = STALE\n");
    let runs = register(&mut app, ide);
    use_profiles(&mut app, ide, "Delphi", "IntelliJ IDEA");
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(0, 2), false));
    assert!(app.key_down(VirtualKey::RETURN, ShiftState::of(&[ShiftKey::Alt])));
    assert_eq!(runs.get(), 1);
    assert_eq!(app[e].line_text(0), "x = FRESH");
}

#[test]
fn complete_current_statement_by_key() {
    let (mut app, ide, e, _dir) = open("complete", "fn main() {\n    let x = foo(1, 2\n}\n");
    use_profiles(&mut app, ide, "Delphi", "IntelliJ IDEA");
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(1, 20), false));
    assert!(app.key_down(
        VirtualKey::RETURN,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
    ));
    assert_eq!(app[e].line_text(1), "    let x = foo(1, 2);");
    assert_eq!(app[e].caret(), TextPos::new(2, 4));
    assert_eq!(app[e].line_text(2), "    ");
    // A header opens its block and leaves the caret inside it.
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.insert_text(app, "if x > 1"));
    assert!(app.key_down(
        VirtualKey::RETURN,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
    ));
    assert_eq!(app[e].line_text(2), "    if x > 1 {");
    assert_eq!(app[e].line_text(3), "        ");
    assert_eq!(app[e].line_text(4), "    }");
    assert_eq!(app[e].caret(), TextPos::new(3, 8));
}

#[test]
fn organize_imports_and_extract_keys_follow_the_profile() {
    let (mut app, ide, _e, _dir) = open("keys", "fn main() {}\n");
    // Eclipse: its own keys; Surround and Inline have none (their Eclipse keys are taken).
    for (cmd, key) in [
        ("Refactor.OrganizeImports", "Shift+Ctrl+O"),
        ("Refactor.ExtractVariable", "Shift+Alt+L"),
        ("Refactor.ExtractFunction", "Shift+Alt+M"),
    ] {
        assert_eq!(app[ide].shortcut_of(ext(cmd)), sc(key), "{cmd}");
    }
    assert_eq!(
        app[ide].shortcut_of(ext("Editor.SurroundStatement")),
        ShortCut::none()
    );
    assert_eq!(app[ide].shortcut_of(IdeCommand::GotoSymbol), sc("Ctrl+O"));
    use_profiles(&mut app, ide, "Delphi", "IntelliJ IDEA");
    for (cmd, key) in [
        ("Refactor.OrganizeImports", "Ctrl+Alt+O"),
        ("Refactor.ExtractVariable", "Ctrl+Alt+V"),
        ("Refactor.ExtractFunction", "Ctrl+Alt+M"),
        ("Refactor.ExtractConstant", "Ctrl+Alt+C"),
        ("Refactor.InlineVariable", "Ctrl+Alt+N"),
        ("Editor.SurroundStatement", "Ctrl+Alt+T"),
        ("Editor.CompleteStatement", "Shift+Ctrl+Enter"),
    ] {
        assert_eq!(app[ide].shortcut_of(ext(cmd)), sc(key), "{cmd}");
    }
    assert_eq!(app[ide].shortcut_of(IdeCommand::QuickFix), sc("Alt+Enter"));
}
