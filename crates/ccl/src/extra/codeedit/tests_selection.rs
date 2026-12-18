//! Selections and cursors of the code editor: column selection, extra cursors, tabs, find in selection and drag and drop of text.

use super::tests_support::*;
use super::*;

#[test]
fn column_selection_with_shift_alt_drag() {
    let (mut app, mut e) = editor(CodeLanguage::None, "abcdef\nab\nabcdef\nabcdef", 400, 200);
    let a = e.pos_to_point(p(0, 1)).unwrap();
    let b = e.pos_to_point(p(3, 4)).unwrap();
    let shift = ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]);
    e.on_mouse_down(
        &mut app,
        &MouseArgs {
            button: MouseButton::Left,
            shift,
            x: a.x + 1,
            y: a.y + 2,
        },
    );
    e.on_mouse_move(
        &mut app,
        &MouseMoveArgs {
            shift,
            x: b.x + 1,
            y: b.y + 2,
        },
    );
    let sels = e.selections();
    assert_eq!(
        sels,
        [
            TextRange::on_line(0, 1, 4),
            TextRange::on_line(1, 1, 2),
            TextRange::on_line(2, 1, 4),
            TextRange::on_line(3, 1, 4)
        ]
    );
    e.insert_text(&mut app, "X");
    assert_eq!(e.text(), "aXef\naX\naXef\naXef");
}

#[test]
fn cursors_at_line_ends() {
    let (mut app, mut e) = editor(CodeLanguage::None, "one\ntwo\nthree\nfour", 400, 200);
    e.select(p(0, 1), p(2, 2));
    e.add_cursors_to_line_ends();
    assert_eq!(e.carets(), [p(0, 3), p(1, 3), p(2, 5)]);
    e.insert_text(&mut app, ";");
    assert_eq!(e.text(), "one;\ntwo;\nthree;\nfour");
}

#[test]
fn cursors_undo_and_select_to_bracket() {
    let (mut app, mut e) = editor(
        CodeLanguage::Rust,
        "fn main() {\n    let x = (1 + 2);\n}\n",
        400,
        200,
    );
    e.set_caret(p(1, 4), false);
    e.set_caret(p(2, 0), false);
    e.set_caret(p(0, 3), false);
    run(&mut app, &mut e, EditorAction::CursorUndo);
    assert_eq!(e.caret(), p(2, 0));
    run(&mut app, &mut e, EditorAction::CursorUndo);
    assert_eq!(e.caret(), p(1, 4));
    run(&mut app, &mut e, EditorAction::CursorRedo);
    assert_eq!(e.caret(), p(2, 0));
    // The parentheses around the caret, with the brackets.
    e.set_caret(p(1, 15), false);
    run(&mut app, &mut e, EditorAction::SelectToBracket);
    assert_eq!(e.selected_text(), "(1 + 2)");
    // Typing is not a cursor move to undo to.
    e.set_caret(p(0, 0), false);
    e.type_char(&mut app, 'x');
    e.set_caret(p(1, 0), false);
    run(&mut app, &mut e, EditorAction::CursorUndo);
    assert_eq!(e.caret(), p(0, 1));
}

#[test]
fn the_last_selection_moves_to_the_next_match() {
    let (mut app, mut e) = editor(CodeLanguage::None, "foo bar foo baz foo", 400, 200);
    e.select(p(0, 0), p(0, 3));
    run(&mut app, &mut e, EditorAction::AddNextOccurrence);
    assert_eq!(e.cursor_count(), 2);
    run(&mut app, &mut e, EditorAction::MoveLastSelectionToNextMatch);
    let sel = e.selections();
    assert_eq!(sel.len(), 2);
    assert_eq!(sel[0], TextRange::new(p(0, 0), p(0, 3)));
    assert_eq!(sel[1], TextRange::new(p(0, 16), p(0, 19)));
}

#[test]
fn tabs_stay_in_the_text_and_take_their_width() {
    let (mut app, mut e) = editor(CodeLanguage::None, "", 600, 200);
    // Off: tabs become spaces, as before.
    e.set_text("\tx");
    assert_eq!(e.text(), "    x");
    e.set_keep_tabs(true);
    e.set_text("\tx\n\t\ty\nab\tc");
    assert_eq!(e.text(), "\tx\n\t\ty\nab\tc");
    let cw = e.char_wf.get();
    // After a tab: four cells; after `ab` and a tab: also to column 4.
    assert_eq!(e.x_of(p(0, 1)), 4.0 * cw);
    assert_eq!(e.x_of(p(1, 2)), 8.0 * cw);
    assert_eq!(e.x_of(p(2, 3)), 4.0 * cw);
    assert_eq!(e.x_of(p(2, 4)), 5.0 * cw);
    // The mouse finds the characters again.
    let at = |col: usize, line: usize| {
        let pt = e.pos_to_point(p(line, col)).unwrap();
        e.point_to_pos(Point::new(pt.x + 1, pt.y + 2))
    };
    assert_eq!(at(1, 0), p(0, 1));
    assert_eq!(at(2, 1), p(1, 2));
    assert_eq!(at(3, 2), p(2, 3));
    // The Tab key follows InsertSpaces.
    e.set_text("");
    e.handle_key(&mut app, VirtualKey::TAB, ShiftState::default());
    assert_eq!(e.text(), "    ");
    e.set_insert_spaces(false);
    e.handle_key(&mut app, VirtualKey::TAB, ShiftState::default());
    assert_eq!(e.text(), "    \t");
    // Enter keeps the line's tabs; indent and outdent move by one tab.
    e.set_text("\tfn f() {");
    e.set_caret(p(0, 9), false);
    e.new_line(&mut app);
    assert_eq!(e.text(), "\tfn f() {\n\t\t");
    e.set_text("a\n\tb");
    e.select(p(0, 0), p(1, 2));
    e.indent_lines(&mut app, false);
    assert_eq!(e.text(), "\ta\n\t\tb");
    e.indent_lines(&mut app, true);
    assert_eq!(e.text(), "a\n\tb");
    // Comments go after the tabs.
    e.set_language(CodeLanguage::Rust);
    e.set_text("\tfoo()");
    e.set_caret(p(0, 3), false);
    e.toggle_comment(&mut app);
    assert_eq!(e.text(), "\t// foo()");
    e.toggle_comment(&mut app);
    assert_eq!(e.text(), "\tfoo()");
    // A paste keeps its tabs.
    app.set_clipboard_text("\tq");
    e.set_text("");
    e.paste(&mut app);
    assert_eq!(e.text(), "\tq");
}

#[test]
fn up_and_down_keep_the_visual_column_over_tabs() {
    let (mut app, mut e) = editor(CodeLanguage::None, "", 600, 200);
    e.set_keep_tabs(true);
    e.set_text("\t\tabcd\n                efgh\n\tx");
    // Column 3 of line 0 (after `\t\ta`) is visual 9.
    e.set_caret(p(0, 3), false);
    e.handle_key(&mut app, VirtualKey::DOWN, ShiftState::default());
    assert_eq!(e.caret(), p(1, 9));
    e.handle_key(&mut app, VirtualKey::DOWN, ShiftState::default());
    assert_eq!(e.caret(), p(2, 2), "past the end of `\\tx`");
    e.handle_key(&mut app, VirtualKey::UP, ShiftState::default());
    assert_eq!(e.caret(), p(1, 9));
}

#[test]
fn find_in_selection_and_preserve_case_and_select_all_matches() {
    let (mut app, mut e) = editor(CodeLanguage::None, "foo Foo FOO\nfoo\nfoo", 400, 200);
    let opts = SearchOptions {
        preserve_case: true,
        ..Default::default()
    };
    assert_eq!(e.set_search("foo", opts), Ok(5));
    // Only the first line.
    e.set_search_scope(Some(TextRange::new(p(0, 0), p(0, 11))));
    assert_eq!(e.search_matches().len(), 3);
    // Replacements take the case they replace.
    assert_eq!(e.replace_all(&mut app, "bar"), 3);
    assert_eq!(e.text(), "bar Bar BAR\nfoo\nfoo");
    // The scope followed the edit; the other lines are still out of it.
    assert_eq!(e.set_search("bar", SearchOptions::default()), Ok(3));
    e.set_search_scope(None);
    assert!(e.select_all_matches());
    assert_eq!(e.cursor_count(), 3);
    let texts: Vec<String> = e.selections().iter().map(|r| e.text_in(*r)).collect();
    assert_eq!(texts, ["bar", "Bar", "BAR"]);
    e.clear_search();
    assert!(e.search_scope().is_none());
    assert!(!e.select_all_matches());
}

#[test]
fn dragging_selected_text_moves_or_copies_it() {
    let (mut app, mut e) = editor(CodeLanguage::None, "one two three\nfour", 600, 200);
    let at = |e: &CodeEdit, line: usize, col: usize| {
        let pt = e.pos_to_point(p(line, col)).unwrap();
        (pt.x + 1, pt.y + 2)
    };
    let press = |e: &mut CodeEdit, app: &mut App, x: i32, y: i32| {
        // Presses a second apart are not a double click.
        e.last_click = None;
        let a = MouseArgs {
            x,
            y,
            button: MouseButton::Left,
            shift: ShiftState::default(),
        };
        e.on_mouse_down(app, &a);
    };
    let drag = |e: &mut CodeEdit, app: &mut App, x: i32, y: i32| {
        let a = MouseMoveArgs {
            x,
            y,
            shift: ShiftState::default(),
        };
        e.on_mouse_move(app, &a);
    };
    // Select "two", drag it to the end of line 2.
    e.select(p(0, 4), p(0, 7));
    let (x0, y0) = at(&e, 0, 5);
    press(&mut e, &mut app, x0, y0);
    assert!(
        matches!(e.drag, Some(Drag::MoveText { moved: false, .. })),
        "inside the selection: a drag of its text"
    );
    let (x1, y1) = at(&e, 1, 4);
    drag(&mut e, &mut app, x1, y1);
    assert!(matches!(e.drag, Some(Drag::MoveText { moved: true, .. })));
    let mut up = MouseArgs {
        x: x1,
        y: y1,
        button: MouseButton::Left,
        shift: ShiftState::default(),
    };
    e.mouse_up(&mut app, &mut up);
    assert_eq!(e.text(), "one  three\nfourtwo");
    assert_eq!(e.selected_text(), "two");
    e.undo(&mut app);
    assert_eq!(e.text(), "one two three\nfour");
    // Ctrl: a copy; dropped on itself: nothing; a click inside: the caret.
    e.select(p(0, 4), p(0, 7));
    let (x0, y0) = at(&e, 0, 5);
    press(&mut e, &mut app, x0, y0);
    drag(&mut e, &mut app, x1, y1);
    let mut up = MouseArgs {
        x: x1,
        y: y1,
        button: MouseButton::Left,
        shift: ShiftState::of(&[ShiftKey::Ctrl]),
    };
    e.mouse_up(&mut app, &mut up);
    assert_eq!(e.text(), "one two three\nfourtwo");
    e.undo(&mut app);
    e.select(p(0, 4), p(0, 7));
    press(&mut e, &mut app, x0, y0);
    let mut up = MouseArgs {
        x: x0,
        y: y0,
        button: MouseButton::Left,
        shift: ShiftState::default(),
    };
    e.mouse_up(&mut app, &mut up);
    assert_eq!(e.text(), "one two three\nfour");
    assert_eq!(
        e.caret(),
        p(0, 5),
        "a click inside the selection puts the caret there"
    );
    assert!(!e.has_selection());
}
