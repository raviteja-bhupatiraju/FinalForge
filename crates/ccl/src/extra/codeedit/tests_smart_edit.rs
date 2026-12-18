use super::*;

fn editor(text: &str) -> (App, CodeEdit) {
    let mut e = CodeEdit::default();
    e.set_language(CodeLanguage::Rust);
    e.set_text(text);
    (App::headless(), e)
}

#[test]
fn brackets_in_comments_and_strings_are_literal() {
    for (text, col) in [
        ("// explanation ", 15),
        ("/* explanation  */", 15),
        ("let s = \"text \";", 14),
    ] {
        for ch in ['(', '[', '{'] {
            let (mut app, mut e) = editor(text);
            e.set_caret(TextPos::new(0, col), false);
            e.type_char(&mut app, ch);
            let mut expected = text.to_string();
            expected.insert(col, ch);
            assert_eq!(e.text(), expected, "{text:?}, {ch}");
        }
    }
}

#[test]
fn escaped_quote_is_inserted_before_a_string_closer() {
    let (mut app, mut e) = editor("let s = \"\\\";");
    e.set_caret(TextPos::new(0, 10), false);
    e.type_char(&mut app, '"');
    assert_eq!(e.text(), "let s = \"\\\"\";");
    assert_eq!(e.caret(), TextPos::new(0, 11));
}

#[test]
fn quote_type_over_counts_consecutive_backslashes() {
    for escapes in 0..5 {
        let prefix = format!("let s = \"{}", "\\".repeat(escapes));
        let original = format!("{prefix}\";");
        let (mut app, mut e) = editor(&original);
        e.set_caret(TextPos::new(0, prefix.chars().count()), false);
        e.type_char(&mut app, '"');
        let expected = if escapes % 2 == 0 {
            original
        } else {
            format!("{prefix}\"\";")
        };
        assert_eq!(e.text(), expected, "{escapes} backslashes");
    }
}

#[test]
fn backslashes_do_not_escape_rust_raw_string_closers() {
    for text in ["let s = r\"\\\";", "let s = r#\"\\\"#;"] {
        let (mut app, mut e) = editor(text);
        let col = text.rfind('"').unwrap();
        e.set_caret(TextPos::new(0, col), false);
        e.type_char(&mut app, '"');
        assert_eq!(e.text(), text);
        assert_eq!(e.caret(), TextPos::new(0, col + 1));
    }
}

#[test]
fn literal_brackets_are_neither_skipped_nor_deleted_as_pairs() {
    for text in ["// ()", "let s = \"()\";"] {
        let col = text.find(')').unwrap();
        let (mut app, mut e) = editor(text);
        e.set_caret(TextPos::new(0, col), false);
        e.type_char(&mut app, ')');
        let mut expected = text.to_string();
        expected.insert(col, ')');
        assert_eq!(e.text(), expected);
        let (mut app, mut e) = editor(text);
        e.set_caret(TextPos::new(0, col), false);
        e.delete_back(&mut app, false);
        assert_eq!(e.text(), text.replacen('(', "", 1));
    }
}

#[test]
fn pair_typing_after_closed_tokens_still_works() {
    for text in ["/* done */ ", "let s = \"done\"; ", ""] {
        let (mut app, mut e) = editor(text);
        e.set_caret(TextPos::new(0, text.chars().count()), false);
        e.type_char(&mut app, '(');
        assert_eq!(e.text(), format!("{text}()"));
    }
}

#[test]
fn duplicate_selection_preserves_unicode_and_undo() {
    let (mut app, mut e) = editor("aé🙂z");
    e.select(TextPos::new(0, 3), TextPos::new(0, 1));
    let action = EditorAction::from_name("DuplicateSelection");
    assert!(e.run_action(&mut app, &action));
    assert_eq!(e.text(), "aé🙂é🙂z");
    assert_eq!(e.selected_text(), "é🙂");
    assert_eq!(e.caret(), TextPos::new(0, 3));
    e.undo(&mut app);
    assert_eq!(e.text(), "aé🙂z");
    assert_eq!(e.selected_text(), "é🙂");
    e.redo(&mut app);
    assert_eq!(e.text(), "aé🙂é🙂z");
}

#[test]
fn duplicate_without_selection_copies_the_current_line() {
    let (mut app, mut e) = editor("first\nlast");
    e.set_caret(TextPos::new(1, 2), false);
    e.run_action(&mut app, &EditorAction::from_name("DuplicateSelection"));
    assert_eq!(e.text(), "first\nlast\nlast");
    assert_eq!(e.caret(), TextPos::new(2, 2));
    e.undo(&mut app);
    assert_eq!(e.text(), "first\nlast");
}

#[test]
fn duplicate_multiple_selections_is_one_edit() {
    let (mut app, mut e) = editor("ab cd");
    e.set_selections(&[
        (TextPos::new(0, 0), TextPos::new(0, 2)),
        (TextPos::new(0, 3), TextPos::new(0, 5)),
    ]);
    e.run_action(&mut app, &EditorAction::from_name("DuplicateSelection"));
    assert_eq!(e.text(), "abab cdcd");
    assert_eq!(e.selections().len(), 2);
    e.undo(&mut app);
    assert_eq!(e.text(), "ab cd");
}

#[test]
fn duplicate_selection_keeps_unselected_cursors() {
    let (mut app, mut e) = editor("ab cd");
    e.set_selections(&[
        (TextPos::new(0, 0), TextPos::new(0, 2)),
        (TextPos::new(0, 4), TextPos::new(0, 4)),
    ]);
    e.run_action(&mut app, &EditorAction::from_name("DuplicateSelection"));
    assert_eq!(e.text(), "abab cd");
    assert_eq!(e.carets(), [TextPos::new(0, 4), TextPos::new(0, 6)]);
}

#[test]
fn duplicate_multiline_selection_keeps_the_new_copy_selected() {
    let (mut app, mut e) = editor("ab\ncd\nef");
    e.select(TextPos::new(0, 1), TextPos::new(1, 1));
    e.run_action(&mut app, &EditorAction::from_name("DuplicateSelection"));
    assert_eq!(e.text(), "ab\ncb\ncd\nef");
    assert_eq!(e.selected_text(), "b\nc");
}

#[test]
fn duplicate_rejects_read_only_documents() {
    let (mut app, mut e) = editor("text");
    e.select_all();
    e.set_read_only(true);
    assert!(!e.run_action(&mut app, &EditorAction::from_name("DuplicateSelection")));
    assert_eq!(e.text(), "text");
}
