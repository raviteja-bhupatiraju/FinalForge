//! Line and case commands of the code editor.

use super::tests_support::*;
use super::*;

#[test]
fn sort_dedupe_join_and_trim_lines() {
    let (mut app, mut e) = editor(CodeLanguage::None, "pear\napple\nfig\napple\n", 400, 200);
    // One caret: the whole text.
    run(&mut app, &mut e, EditorAction::SortLinesAscending);
    assert_eq!(e.text(), "apple\napple\nfig\npear\n");
    run(&mut app, &mut e, EditorAction::DeleteDuplicateLines);
    assert_eq!(e.text(), "apple\nfig\npear\n");
    run(&mut app, &mut e, EditorAction::SortLinesDescending);
    assert_eq!(e.text(), "pear\nfig\napple\n");
    // Only the selected lines.
    e.set_text("c\nb\na\nz\ny");
    e.select(p(0, 0), p(2, 1));
    run(&mut app, &mut e, EditorAction::SortLinesAscending);
    assert_eq!(e.text(), "a\nb\nc\nz\ny");
    // Join: the caret's line and the next, the indent goes.
    e.set_text("let a =\n    5;\nnext");
    e.set_caret(p(0, 2), false);
    run(&mut app, &mut e, EditorAction::JoinLines);
    assert_eq!(e.text(), "let a = 5;\nnext");
    assert_eq!(e.caret(), p(0, 7));
    e.undo(&mut app);
    assert_eq!(e.text(), "let a =\n    5;\nnext");
    // Trailing blanks.
    e.set_text("a  \nb\t\nc");
    run(&mut app, &mut e, EditorAction::TrimTrailingWhitespace);
    assert_eq!(e.text(), "a\nb\nc");
    // A final line break, exactly one.
    assert!(e.ensure_final_newline(&mut app));
    assert_eq!(e.text(), "a\nb\nc\n");
    assert!(!e.ensure_final_newline(&mut app));
    e.set_text("x\n\n\n");
    assert!(e.ensure_final_newline(&mut app));
    assert_eq!(e.text(), "x\n");
}

#[test]
fn transpose_and_delete_to_the_line_edge() {
    let (mut app, mut e) = editor(CodeLanguage::None, "abcd", 400, 200);
    e.set_caret(p(0, 2), false);
    run(&mut app, &mut e, EditorAction::TransposeCharacters);
    assert_eq!(e.text(), "acbd");
    assert_eq!(e.caret(), p(0, 3));
    e.set_caret(p(0, 4), false);
    run(&mut app, &mut e, EditorAction::TransposeCharacters);
    assert_eq!(e.text(), "acdb");
    e.set_caret(p(0, 2), false);
    run(&mut app, &mut e, EditorAction::DeleteAllRight);
    assert_eq!(e.text(), "ac");
    run(&mut app, &mut e, EditorAction::DeleteAllLeft);
    assert_eq!(e.text(), "");
}

#[test]
fn case_commands_work_on_selections_and_words() {
    let (mut app, mut e) = editor(CodeLanguage::None, "fooBarBaz and some_name", 400, 200);
    e.set_caret(p(0, 3), false);
    run(&mut app, &mut e, EditorAction::SnakeCase);
    assert_eq!(e.text(), "foo_bar_baz and some_name");
    run(&mut app, &mut e, EditorAction::PascalCase);
    assert_eq!(e.text(), "FooBarBaz and some_name");
    e.set_caret(p(0, 18), false);
    run(&mut app, &mut e, EditorAction::CamelCase);
    assert_eq!(e.text(), "FooBarBaz and someName");
    e.select(p(0, 0), p(0, 13));
    run(&mut app, &mut e, EditorAction::TitleCase);
    assert_eq!(e.text(), "Foobarbaz And someName");
    e.select(p(0, 0), p(0, 22));
    run(&mut app, &mut e, EditorAction::KebabCase);
    assert_eq!(e.text(), "foobarbaz and some-name");
}
