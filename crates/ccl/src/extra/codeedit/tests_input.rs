//! Input of the code editor: wheel zoom, gutter marks, pastes and the user's snippets.

use std::cell::Cell as StdCell;
use std::rc::Rc;

use super::tests_support::*;
use super::*;

#[test]
fn ctrl_wheel_zooms() {
    let (mut app, mut e) = editor(CodeLanguage::None, "text", 400, 200);
    let seen = Rc::new(StdCell::new(0));
    let s = seen.clone();
    e.on_zoom.set(move |_, _, z: &mut i32| s.set(*z));
    let mut args = MouseWheelArgs {
        shift: ShiftState::of(&[ShiftKey::Ctrl]),
        delta: 120,
        pos: Point::new(10, 10),
        handled: false,
    };
    e.on_wheel(&mut app, &mut args);
    assert!(args.handled);
    assert_eq!((e.zoom(), seen.get()), (1, 1));
    let f = Font {
        size: 10,
        ..Font::default()
    };
    assert_eq!(e.zoomed_font(&f).size, 11);
    e.set_zoom(100);
    assert_eq!(e.zoom(), 32);
}

#[test]
fn user_snippets_complete() {
    let (mut app, mut e) = editor(CodeLanguage::Rust, "\n", 400, 200);
    let mut s = CompletionEntry::new("tfn", CompletionEntryKind::Snippet);
    s.insert_text = "#[test]\nfn ${1:name}() {\n    $0\n}".into();
    s.is_snippet = true;
    s.tag = usize::MAX;
    e.set_user_snippets(vec![s]);
    e.set_caret(p(0, 0), false);
    e.type_char(&mut app, 't');
    assert!(e.show_user_snippets());
    assert_eq!(e.completion_labels(), ["tfn"]);
    e.accept_completion(&mut app);
    assert_eq!(e.line_text(1), "fn name() {");
    assert!(e.in_snippet());
    // They also join a language server's list for a word being typed.
    e.set_text("t");
    e.set_caret(p(0, 1), false);
    e.show_completions(
        p(0, 0),
        vec![CompletionEntry::new("type", CompletionEntryKind::Keyword)],
    );
    assert_eq!(e.completion_labels().len(), 2);
}

#[test]
fn a_draggable_gutter_mark_is_dragged_and_a_press_on_it_is_still_a_click() {
    use std::cell::RefCell;
    let (mut app, mut e) = editor(CodeLanguage::None, "a\nb\nc\nd\ne", 400, 200);
    e.set_decorations(
        "debug",
        Decorations {
            gutter: vec![
                GutterMark::new(1, GutterGlyph::Arrow, Color::Rgb(240, 192, 0))
                    .with_tag(3)
                    .draggable(),
                GutterMark::new(4, GutterGlyph::Dot, Color::Rgb(200, 0, 0)).with_tag(9),
            ],
            ..Default::default()
        },
    );
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let drags = Rc::new(RefCell::new(Vec::new()));
    let c2 = clicks.clone();
    e.on_gutter_click
        .set(move |_, _, a: &mut GutterClickArgs| c2.borrow_mut().push(a.line));
    let d2 = drags.clone();
    e.on_gutter_drag.set(move |_, _, a: &mut GutterDragArgs| {
        d2.borrow_mut().push((a.layer.clone(), a.tag, a.from, a.to))
    });
    let (lh, x) = (e.line_h.get(), e.geom().glyph.left + 2);
    assert!(e.geom().glyph.width() > 0);
    let down = |e: &mut CodeEdit, app: &mut App, line: i32| {
        e.on_mouse_down(
            app,
            &MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y: line * lh + 1,
            },
        )
    };
    let to = |e: &mut CodeEdit, app: &mut App, line: i32| {
        e.on_mouse_move(
            app,
            &MouseMoveArgs {
                shift: ShiftState::empty(),
                x,
                y: line * lh + 1,
            },
        )
    };
    // The arrow dragged from line 1 to line 3: painted there meanwhile.
    down(&mut e, &mut app, 1);
    to(&mut e, &mut app, 2);
    to(&mut e, &mut app, 3);
    assert_eq!(e.dragged_mark().map(|(l, m)| (l, m.tag)), Some((3, 3)));
    let gold = Color::Rgb(240, 192, 0).to_rfm();
    let arrow_ops = |e: &CodeEdit| paint(e).iter().filter(|op| op.ends_with(&gold)).count();
    let dragging = arrow_ops(&e);
    e.end_gutter_drag(&mut app);
    assert!(e.dragged_mark().is_none());
    assert!(
        dragging > arrow_ops(&e) && arrow_ops(&e) > 0,
        "while dragging, the arrow is painted where it would go too"
    );
    // Pressed and released on its line: a click.
    down(&mut e, &mut app, 1);
    e.end_gutter_drag(&mut app);
    // A mark that is not draggable is clicked at once.
    down(&mut e, &mut app, 4);
    to(&mut e, &mut app, 2);
    e.end_gutter_drag(&mut app);
    assert_eq!(*drags.borrow(), vec![("debug".to_string(), 3, 1, 3)]);
    assert_eq!(*clicks.borrow(), vec![1, 4]);
}

#[test]
fn a_paste_reports_the_range_it_filled() {
    let (mut app, mut e) = editor(CodeLanguage::None, "", 600, 200);
    let got = Rc::new(StdCell::new(None));
    let g = got.clone();
    e.on_paste
        .set(move |_, _, r: &mut TextRange| g.set(Some(*r)));
    e.set_text("ab\ncd");
    e.set_caret(p(0, 1), false);
    app.set_clipboard_text("XY\nZ");
    e.paste(&mut app);
    assert_eq!(e.text(), "aXY\nZb\ncd");
    assert_eq!(
        got.get(),
        Some(TextRange::new(p(0, 1), p(1, 1))),
        "from where it went in to where the caret is"
    );
    // Nothing on the clipboard, nothing pasted, nothing reported.
    got.set(None);
    app.set_clipboard_text("");
    e.paste(&mut app);
    assert_eq!(got.get(), None);
}
