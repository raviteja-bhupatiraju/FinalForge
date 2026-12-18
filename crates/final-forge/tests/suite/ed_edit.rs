//! Text-editing extras through the real key path (docs/src/guides/editor-features.markdown, "Text
//! editing"): the Eclipse and IntelliJ keys of the new commands, auto-indent, cycle-expand word,
//! overwrite mode, expand selection by syntax, postfix and snippet Tab expansion, smart paste,
//! CamelHump word stops and toggle case.  Headless, no language server (the syntax tree serves).

use std::path::PathBuf;

use ccl::extra::{CodeEdit, CompletionEntry, CompletionEntryKind, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, command_key};
use final_forge::keys::{self, Layer};

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_ed_edit_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An IDE with one file open (Delphi IDE keys, Eclipse editor keys) and its editor focused.
fn setup(name: &str, file: &str, text: &str) -> (App, Handle<Ide>, Handle<CodeEdit>) {
    final_forge::register_languages();
    features::set_extra_features(None);
    let p = folder(name).join(file);
    std::fs::write(&p, text).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &p, None));
    let e = app[ide].active_editor(&app).unwrap();
    app[e].set_tab_width(4);
    app.set_focus(e.id());
    (app, ide, e)
}

fn key(app: &mut App, k: VirtualKey, mods: &[ShiftKey]) -> bool {
    let r = app.key_down(k, ShiftState::of(mods));
    app.sync();
    r
}

fn ch(c: char) -> VirtualKey {
    VirtualKey::from_char(c)
}

fn exec(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
}

#[test]
fn editor_commands_are_listed_and_map_to_editor_actions() {
    let (app, ide, _) = setup("palette", "a.rs", "x\n");
    let commands: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| command_key(c.cmd))
        .collect();
    for (cmd, action) in [
        ("Editor.ToggleCase", "ToggleCase"),
        ("Editor.AutoIndent", "AutoIndentLines"),
        ("Editor.CycleExpandWord", "CycleExpandWord"),
        ("Editor.CycleExpandWordBack", "CycleExpandWordBack"),
        ("Editor.ToggleOverwrite", "ToggleOverwrite"),
    ] {
        assert!(commands.iter().any(|c| c == cmd), "{cmd} is not a command");
        assert_eq!(keys::editor_action(cmd), Some(action));
        assert_eq!(Layer::of(cmd), Layer::Editor);
    }
    for cmd in ["Editor.CamelHumps", "Editor.SmartPaste"] {
        assert!(commands.iter().any(|c| c == cmd), "{cmd} is not a command");
    }
}

#[test]
fn eclipse_join_lines_and_auto_indent_by_key() {
    let src = "fn main() {\nlet x = 1;\n        if x > 0 {\n  foo(\n1,\n    );\n    }\n}\n";
    let (mut app, _ide, e) = setup("indent", "a.rs", src);
    // Ctrl+Alt+J joins the caret's line and the next.
    app[e].set_caret(TextPos::new(1, 0), false);
    assert!(key(&mut app, ch('J'), &[ShiftKey::Ctrl, ShiftKey::Alt]));
    assert_eq!(app[e].line_text(1), "let x = 1; if x > 0 {");
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
    assert_eq!(app[e].line_text(1), "let x = 1;");
    // Ctrl+I re-indents the selected lines by their brackets.
    assert!(key(&mut app, ch('A'), &[ShiftKey::Ctrl]));
    assert!(key(&mut app, ch('I'), &[ShiftKey::Ctrl]));
    assert_eq!(
        app[e].text(),
        "fn main() {\n    let x = 1;\n    if x > 0 {\n        foo(\n            1,\n        );\n    }\n}\n"
    );
    // One undo step.
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
    assert_eq!(app[e].text(), src);
}

#[test]
fn auto_indent_leaves_indentation_sensitive_languages_and_broken_code_alone() {
    let py = "def f():\n  x = 1\n      y = 2\n";
    let (mut app, _ide, e) = setup("indent_py", "a.py", py);
    key(&mut app, ch('A'), &[ShiftKey::Ctrl]);
    key(&mut app, ch('I'), &[ShiftKey::Ctrl]);
    assert_eq!(app[e].text(), py);
    let broken = "fn main() {\n      let x = (1;\n}\n";
    let (mut app, _ide, e) = setup("indent_broken", "b.rs", broken);
    key(&mut app, ch('A'), &[ShiftKey::Ctrl]);
    key(&mut app, ch('I'), &[ShiftKey::Ctrl]);
    assert_eq!(app[e].text(), broken);
}

#[test]
fn alt_slash_cycles_through_the_words_that_start_the_same() {
    let (mut app, _ide, e) = setup("cycle", "a.txt", "foo_alpha foo_beta\nfoo");
    app[e].set_caret(TextPos::new(1, 3), false);
    assert!(key(&mut app, ch('/'), &[ShiftKey::Alt]));
    assert_eq!(app[e].line_text(1), "foo_beta");
    assert!(key(&mut app, ch('/'), &[ShiftKey::Alt]));
    assert_eq!(app[e].line_text(1), "foo_alpha");
    // After the last candidate the typed text is back, and the cycle starts again.
    assert!(key(&mut app, ch('/'), &[ShiftKey::Alt]));
    assert_eq!(app[e].line_text(1), "foo");
    assert!(key(&mut app, ch('/'), &[ShiftKey::Alt]));
    assert_eq!(app[e].line_text(1), "foo_beta");
    // Typing ends the session.
    app.type_text("!");
    assert_eq!(app[e].line_text(1), "foo_beta!");
}

#[test]
fn insert_switches_to_overwrite() {
    let (mut app, ide, e) = setup("overwrite", "a.txt", "abcdef\n");
    app[e].set_caret(TextPos::new(0, 0), false);
    assert!(key(&mut app, VirtualKey::INSERT, &[]));
    assert!(app[e].overwrite());
    app.type_text("XY");
    assert_eq!(app[e].line_text(0), "XYcdef");
    // At the end of the line it inserts.
    app[e].set_caret(TextPos::new(0, 6), false);
    app.type_text("Z");
    assert_eq!(app[e].line_text(0), "XYcdefZ");
    assert!(key(&mut app, VirtualKey::INSERT, &[]));
    assert!(!app[e].overwrite());
    exec(&mut app, ide, "Editor.ToggleOverwrite");
    assert!(app[e].overwrite());
}

#[test]
fn shift_alt_up_and_down_expand_and_shrink_by_syntax_nodes() {
    let (mut app, _ide, e) = setup("expand", "a.rs", "fn main() {\n    let x = foo(a, b);\n}\n");
    app[e].set_caret(TextPos::new(1, 16), false);
    let step = |app: &mut App, k| {
        assert!(key(app, k, &[ShiftKey::Shift, ShiftKey::Alt]));
        app[e].selected_text()
    };
    assert_eq!(step(&mut app, VirtualKey::UP), "a");
    assert_eq!(step(&mut app, VirtualKey::UP), "(a, b)");
    assert_eq!(step(&mut app, VirtualKey::UP), "foo(a, b)");
    assert_eq!(step(&mut app, VirtualKey::DOWN), "(a, b)");
    assert_eq!(step(&mut app, VirtualKey::DOWN), "a");
}

#[test]
fn tab_expands_postfix_templates_and_snippet_prefixes() {
    let (mut app, _ide, e) = setup("postfix", "a.rs", "fn f() {\n    items.for\n}\n");
    app[e].set_caret(TextPos::new(1, 13), false);
    assert!(key(&mut app, VirtualKey::TAB, &[]));
    assert_eq!(
        app[e].text(),
        "fn f() {\n    for item in items {\n        \n    }\n}\n"
    );
    assert_eq!(app[e].selected_text(), "item");
    // `.not` and a call chain as the operand.
    let (mut app, _ide, e) = setup("postfix_not", "b.rs", "let y = a.b(c).ready.not");
    app[e].set_caret(TextPos::new(0, 24), false);
    assert!(key(&mut app, VirtualKey::TAB, &[]));
    assert_eq!(app[e].text(), "let y = !a.b(c).ready");
    // A user snippet by its prefix.
    let (mut app, _ide, e) = setup("snippet", "c.rs", "sout");
    app[e].set_user_snippets(vec![CompletionEntry {
        insert_text: "println!(\"$1\");$0".into(),
        is_snippet: true,
        ..CompletionEntry::new("sout", CompletionEntryKind::Snippet)
    }]);
    app[e].set_caret(TextPos::new(0, 4), false);
    assert!(key(&mut app, VirtualKey::TAB, &[]));
    assert_eq!(app[e].text(), "println!(\"\");");
    // No template: Tab indents as before.
    let (mut app, _ide, e) = setup("postfix_none", "d.rs", "items.len");
    app[e].set_caret(TextPos::new(0, 9), false);
    assert!(key(&mut app, VirtualKey::TAB, &[]));
    assert_eq!(app[e].text(), "items.len   ");
}

#[test]
fn pasted_blocks_take_the_indentation_of_their_line() {
    let src = "fn main() {\n    a();\n    \n}\n";
    let (mut app, _ide, e) = setup("paste", "a.rs", src);
    app.set_clipboard_text("if x {\n    b();\n}");
    app[e].set_caret(TextPos::new(2, 4), false);
    assert!(key(&mut app, ch('V'), &[ShiftKey::Ctrl]));
    assert_eq!(
        app[e].text(),
        "fn main() {\n    a();\n    if x {\n        b();\n    }\n}\n"
    );
    // On an empty line the block gets the indentation the code around it has.
    let (mut app, _ide, e) = setup("paste_empty", "b.rs", "fn main() {\n    a();\n\n}\n");
    app.set_clipboard_text("        if x {\n            b();\n        }");
    app[e].set_caret(TextPos::new(2, 0), false);
    assert!(key(&mut app, ch('V'), &[ShiftKey::Ctrl]));
    assert_eq!(
        app[e].text(),
        "fn main() {\n    a();\n    if x {\n        b();\n    }\n}\n"
    );
    // After text on the line the paste is left as copied.
    let (mut app, _ide, e) = setup("paste_after", "c.rs", "x = \n");
    app.set_clipboard_text("a(\n        b)");
    app[e].set_caret(TextPos::new(0, 4), false);
    key(&mut app, ch('V'), &[ShiftKey::Ctrl]);
    assert_eq!(app[e].text(), "x = a(\n        b)\n");
    // The setting turns it off.
    let (mut app, ide, e) = setup("paste_off", "d.rs", "fn main() {\n    \n}\n");
    exec(&mut app, ide, "Editor.SmartPaste");
    assert!(!app[e].smart_paste());
    app.set_clipboard_text("if x {\n    b();\n}");
    app[e].set_caret(TextPos::new(1, 4), false);
    key(&mut app, ch('V'), &[ShiftKey::Ctrl]);
    assert_eq!(app[e].text(), "fn main() {\n    if x {\n    b();\n}\n}\n");
}

#[test]
fn camel_humps_are_a_setting_for_word_motion_and_deletion() {
    let (mut app, ide, e) = setup("humps", "a.rs", "fooBarBaz\n");
    app[e].set_caret(TextPos::new(0, 0), false);
    key(&mut app, VirtualKey::RIGHT, &[ShiftKey::Ctrl]);
    assert_eq!(
        app[e].caret(),
        TextPos::new(0, 9),
        "off by default: the whole word"
    );
    exec(&mut app, ide, "Editor.CamelHumps");
    assert!(app[e].camel_humps());
    app[e].set_caret(TextPos::new(0, 0), false);
    key(&mut app, VirtualKey::RIGHT, &[ShiftKey::Ctrl]);
    key(&mut app, VirtualKey::RIGHT, &[ShiftKey::Ctrl]);
    assert_eq!(app[e].caret(), TextPos::new(0, 6));
    app[e].set_caret(TextPos::new(0, 9), false);
    key(&mut app, VirtualKey::BACK, &[ShiftKey::Ctrl]);
    assert_eq!(app[e].line_text(0), "fooBar");
    exec(&mut app, ide, "Editor.CamelHumps");
    assert!(!app[e].camel_humps());
}

#[test]
fn intellij_keys_toggle_case_expand_and_join() {
    let (mut app, ide, e) = setup("intellij", "a.rs", "let fooBar = baz(1);\nx\n");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_key_profiles(app, "Delphi", "IntelliJ IDEA")
    });
    app.set_focus(e.id());
    app[e].select(TextPos::new(0, 4), TextPos::new(0, 10));
    assert!(key(&mut app, ch('U'), &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(app[e].line_text(0), "let FOOBAR = baz(1);");
    assert!(key(&mut app, ch('U'), &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(app[e].line_text(0), "let foobar = baz(1);");
    // Ctrl+W grows the selection, Ctrl+Shift+W shrinks it.
    app[e].set_caret(TextPos::new(0, 17), false);
    assert!(key(&mut app, ch('W'), &[ShiftKey::Ctrl]));
    assert_eq!(app[e].selected_text(), "1");
    assert!(key(&mut app, ch('W'), &[ShiftKey::Ctrl]));
    assert_eq!(app[e].selected_text(), "(1)");
    assert!(key(&mut app, ch('W'), &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(app[e].selected_text(), "1");
    // Ctrl+Shift+J joins lines; Ctrl+Alt+I is auto-indent here.
    app[e].set_caret(TextPos::new(0, 0), false);
    assert!(key(&mut app, ch('J'), &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(app[e].line_text(0), "let foobar = baz(1); x");
}
