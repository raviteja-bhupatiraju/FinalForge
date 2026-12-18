use super::super::{App, CodeEdit, CodeLanguage, ShiftState, TextPos, VirtualKey};

fn editor(text: &str) -> (App, CodeEdit) {
    let mut editor = CodeEdit::default();
    editor.set_tab_width(2);
    editor.set_language(CodeLanguage::Haskell);
    editor.set_keep_tabs(true);
    editor.set_text(text);
    let line = editor.line_count() - 1;
    editor.set_caret(TextPos::new(line, editor.line_len(line)), false);
    (App::headless(), editor)
}

#[test]
fn enter_recognizes_layout_tokens_and_ignores_comment_and_literal_contents() {
    for (source, expected) in [
        ("f=", "  "),
        ("f = \\x->", "  "),
        ("main = mdo", "  "),
        ("main = do\n  rec", "    "),
        ("f = \\case", "  "),
        ("f = \\cases", "  "),
        ("main = do-- body", "  "),
        ("main = do\t-- body", "  "),
        ("main = do {- body -}", "  "),
        ("main = do {- outer {- nested -} body -}", "  "),
        ("main = do {- body\nends here -}", ""),
        ("-- do", ""),
        ("{- do", ""),
        ("{- comment\n  do", "  "),
        ("f = 1 -- do", ""),
        ("f = 1 {- do -}", ""),
        ("f = 1 -- (", ""),
        ("-- | prose (", ""),
        ("-- | prose [", ""),
        ("-- | prose {", ""),
        ("f = \"do\"", ""),
        ("f = \" -- \" ++ pure 1", ""),
        ("f = '='", ""),
        ("f = a==", ""),
        ("f = undo", ""),
        ("f = do'", ""),
        ("main = do\n  pure 1", "  "),
    ] {
        let (mut app, mut editor) = editor(source);
        assert_eq!(editor.text(), source, "the fixture preserves its source");
        let line = editor.caret().line + 1;
        assert!(editor.handle_key(&mut app, VirtualKey::RETURN, ShiftState::default()));
        assert_eq!(editor.text(), format!("{source}\n{expected}"), "{source:?}");
        assert_eq!(
            editor.caret(),
            TextPos::new(line, expected.chars().count()),
            "{source:?}"
        );
    }
}

#[test]
fn enter_aligns_inline_layout_and_closes_it_at_in_or_brackets() {
    for (source, columns) in [
        ("f = let x = 1", 8),
        ("f = x where x = 1", 12),
        ("main = do print 1", 10),
        ("main = do\tprint 1", 10),
        ("main = M.do print 1", 12),
        ("f x = case x of Just y -> y", 16),
        ("main = do let x = 1", 14),
        ("main = do let x =", 16),
        ("main = do print (f 1)", 10),
        ("main = do let x = 1 in print x", 10),
        ("f = let x = 1 in x", 0),
        ("f = (let x = 1 in x)", 0),
        ("main = (do print 1)", 0),
        ("main = do { print 1 }", 0),
        ("f = \"let x = 1\"", 0),
        ("f = \"λ\" `seq` let x = 1", 18),
    ] {
        let (mut app, mut editor) = editor(source);
        assert!(editor.handle_key(&mut app, VirtualKey::RETURN, ShiftState::default()));
        assert_eq!(
            editor.text(),
            format!("{source}\n{}", " ".repeat(columns)),
            "{source:?}"
        );
        assert_eq!(editor.caret(), TextPos::new(1, columns), "{source:?}");
    }
}

#[test]
fn enter_preserves_tabs_and_records_one_undoable_edit() {
    let (mut app, mut editor) = editor("");
    editor.set_keep_tabs(true);
    editor.set_insert_spaces(false);
    editor.set_text("\tlet value = 1");
    editor.set_caret(TextPos::new(0, 14), false);
    assert!(editor.handle_key(&mut app, VirtualKey::RETURN, ShiftState::default()));
    assert_eq!(editor.text(), "\tlet value = 1\n\t    ");
    assert_eq!(editor.caret(), TextPos::new(1, 5));
    editor.undo(&mut app);
    assert_eq!(editor.text(), "\tlet value = 1");
    editor.redo(&mut app);
    assert_eq!(editor.text(), "\tlet value = 1\n\t    ");
}

#[test]
fn enter_in_the_middle_of_a_line_only_uses_the_prefix_and_removes_tail_blanks() {
    let (mut app, mut editor) = editor("main = do   print 1");
    editor.set_caret(TextPos::new(0, 9), false);
    assert!(editor.handle_key(&mut app, VirtualKey::RETURN, ShiftState::default()));
    assert_eq!(editor.text(), "main = do\n  print 1");
    assert_eq!(editor.caret(), TextPos::new(1, 2));
}

#[test]
fn enter_inside_a_pragma_does_not_open_a_bracket_block() {
    let (mut app, mut editor) = editor("{-# ANN f (id 1) #-}");
    editor.set_caret(TextPos::new(0, 11), false);
    assert!(editor.handle_key(&mut app, VirtualKey::RETURN, ShiftState::default()));
    assert_eq!(editor.text(), "{-# ANN f (\nid 1) #-}");
    assert_eq!(editor.caret(), TextPos::new(1, 0));
}
