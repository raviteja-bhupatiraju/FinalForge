use super::*;
use std::rc::Rc;

fn p(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

#[test]
fn clipboard_payload_keyboard_copy_cut_and_read_only_cut_emit_only_completed_copies() {
    let mut app = App::headless();
    let mut editor = CodeEdit::default();
    editor.set_text("alpha\nbeta");
    let copies = Rc::new(RefCell::new(Vec::new()));
    let observed = copies.clone();
    editor.on_copy.set(move |app, _, payload| {
        assert_eq!(app.clipboard_text(), payload.text);
        observed.borrow_mut().push(payload.clone());
    });
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert!(editor.handle_key(&mut app, VirtualKey::from_char('c'), ctrl));
    editor.select(p(0, 0), p(1, 0));
    assert!(editor.handle_key(&mut app, VirtualKey::from_char('x'), ctrl));
    assert_eq!(editor.text(), "beta");
    editor.set_read_only(true);
    editor.handle_key(&mut app, VirtualKey::from_char('x'), ctrl);
    assert_eq!(editor.text(), "beta");
    assert_eq!(
        copies.borrow().as_slice(),
        &[
            ClipboardPayload {
                text: "alpha\n".into(),
                kind: ClipboardKind::WholeLines
            },
            ClipboardPayload {
                text: "alpha\n".into(),
                kind: ClipboardKind::Selection
            },
        ]
    );
    assert_eq!(app.clipboard_text(), "alpha\n");
}

#[test]
fn clipboard_payload_whole_line_preparation_reports_exact_range_and_undo_restores_caret() {
    let mut app = App::headless();
    let mut source = CodeEdit::default();
    source.set_keep_tabs(true);
    source.set_text("\talpha");
    let copied = Rc::new(RefCell::new(None));
    let observed = copied.clone();
    source
        .on_copy
        .set(move |_, _, payload| *observed.borrow_mut() = Some(payload.clone()));
    source.copy(&mut app);
    let payload = copied.borrow().clone().unwrap();
    let mut target = CodeEdit::default();
    target.set_tab_width(4);
    target.set_text("xyz");
    target.set_caret(p(0, 2), false);
    let ranges = Rc::new(RefCell::new(Vec::new()));
    let observed = ranges.clone();
    target
        .on_paste
        .set(move |_, _, range| observed.borrow_mut().push(*range));
    app.set_clipboard_text("external");
    target.paste_payload(&mut app, &payload);
    assert_eq!(target.text(), "    alpha\nxyz");
    assert_eq!(target.caret(), p(1, 2));
    assert_eq!(
        ranges.borrow().as_slice(),
        &[TextRange::new(p(0, 0), p(1, 0))]
    );
    assert_eq!(app.clipboard_text(), "external");
    target.undo(&mut app);
    assert_eq!(target.text(), "xyz");
    assert_eq!(target.caret(), p(0, 2));
    assert!(!target.can_undo());
}

#[test]
fn clipboard_payload_selection_distributes_at_multiple_carets_with_one_undo() {
    let mut app = App::headless();
    let mut target = CodeEdit::default();
    target.set_text("a\nb");
    target.set_selections(&[(p(0, 1), p(0, 1)), (p(1, 1), p(1, 1))]);
    let before = target.selections();
    target.paste_payload(
        &mut app,
        &ClipboardPayload {
            text: "left\r\nright".into(),
            kind: ClipboardKind::Selection,
        },
    );
    assert_eq!(target.text(), "aleft\nbright");
    target.undo(&mut app);
    assert_eq!(target.text(), "a\nb");
    assert_eq!(target.selections(), before);
    assert!(!target.can_undo());
}

#[test]
fn clipboard_payload_equal_text_preserves_copy_kind_and_refuses_read_only_or_empty() {
    let mut app = App::headless();
    for (kind, expected) in [
        (ClipboardKind::Selection, "taralpha\nget"),
        (ClipboardKind::WholeLines, "alpha\ntarget"),
    ] {
        let mut target = CodeEdit::default();
        target.set_text("target");
        target.set_caret(p(0, 3), false);
        target.paste_payload(
            &mut app,
            &ClipboardPayload {
                text: "alpha\n".into(),
                kind,
            },
        );
        assert_eq!(target.text(), expected);
    }
    let mut target = CodeEdit::default();
    target.set_text("readonly");
    target.select(p(0, 1), p(0, 4));
    let before = target.selections();
    target.set_read_only(true);
    target.paste_payload(
        &mut app,
        &ClipboardPayload {
            text: "replacement".into(),
            kind: ClipboardKind::Selection,
        },
    );
    target.set_read_only(false);
    target.paste_payload(
        &mut app,
        &ClipboardPayload {
            text: String::new(),
            kind: ClipboardKind::Selection,
        },
    );
    assert_eq!(target.text(), "readonly");
    assert_eq!(target.selections(), before);
    assert!(!target.can_undo());
}
