//! Word wrap and folding of the code editor.

use super::tests_support::*;
use super::*;

#[test]
fn word_wrap_splits_long_lines_into_rows() {
    let long = (0..30)
        .map(|i| format!("word{i:02}"))
        .collect::<Vec<_>>()
        .join(" ");
    let text = format!("short\n{long}\nend");
    let (mut app, mut e) = editor(CodeLanguage::None, &text, 300, 400);
    assert_eq!(e.row_count(), 3);
    e.set_word_wrap(true);
    let segs = e.wrap_segments(1);
    assert!(segs.len() > 2, "{segs:?}");
    // Breaks come after spaces.
    for &s in &segs[1..] {
        assert_eq!(e.line_text(1).chars().nth(s - 1), Some(' '));
    }
    assert_eq!(e.row_count(), 2 + segs.len());
    assert_eq!(e.line_to_row(2), 1 + segs.len());
    // Positions and points agree on wrapped rows.
    let col = segs[1] + 2;
    let pt = e.pos_to_point(p(1, col)).unwrap();
    assert_eq!(pt.y, 2 * e.line_h.get(), "the second row of line 1");
    assert_eq!(e.point_to_pos(Point::new(pt.x + 1, pt.y + 1)), p(1, col));
    // Down moves by rows.
    e.set_caret(p(1, 2), false);
    e.handle_key(&mut app, VirtualKey::DOWN, ShiftState::default());
    assert_eq!(e.caret().line, 1);
    assert!(e.caret().col >= segs[1], "{:?}", e.caret());
    // Painting draws every row.
    let ops = paint(&e);
    assert!(
        ops.iter().any(|o| o.contains("word29")),
        "the last word is drawn"
    );
    e.set_word_wrap(false);
    assert_eq!(e.row_count(), 3);
}

#[test]
fn word_wrap_continuation_rows_hang_at_the_indentation() {
    let long = (0..30)
        .map(|i| format!("word{i:02}"))
        .collect::<Vec<_>>()
        .join(" ");
    let text = format!("fn f() {{\n        {long}\n}}");
    let (_, mut e) = editor(CodeLanguage::None, &text, 400, 400);
    e.set_word_wrap(true);
    let segs = e.wrap_segments(1);
    assert!(segs.len() > 2, "{segs:?}");
    // Column 8 (the first word) on the first row, and the start of each
    // continuation row, line up.
    let first = e.pos_to_point(p(1, 8)).unwrap();
    for &s in &segs[1..] {
        let pt = e.pos_to_point(p(1, s)).unwrap();
        assert_eq!(
            pt.x, first.x,
            "row starting at column {s} hangs at the indentation"
        );
        // A click there lands on that column, one left of it too.
        assert_eq!(e.point_to_pos(Point::new(pt.x + 1, pt.y + 1)), p(1, s));
        assert_eq!(e.point_to_pos(Point::new(pt.x - 20, pt.y + 1)), p(1, s));
    }
    // Painted there too: the continuation row's first word starts at the
    // indentation, not at column 0.
    // (Each row draws only its own columns, EDITOR-02.)
    let col = e.line_text(1).find("word29").unwrap();
    let at = e.pos_to_point(p(1, col)).unwrap();
    let ops = paint(&e);
    // A drawn piece may start before the word: x of the piece plus the word's offset in it.
    let hit = ops.iter().filter(|o| o.contains("word29")).any(|o| {
        let x: i32 = o
            .split("x: ")
            .nth(1)
            .and_then(|t| t.split(',').next())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(i32::MIN);
        let piece = o.rsplit('"').nth(1).unwrap_or("");
        piece
            .find("word29")
            .is_some_and(|k| x + k as i32 * 8 == at.x)
    });
    assert!(hit, "word29 is drawn at x {}", at.x);
}

#[test]
fn word_wrap_counts_folds() {
    let long = "x ".repeat(200);
    let text = format!("fn a() {{\n    {long}\n}}\nfn b() {{}}\n");
    let (_, mut e) = editor(CodeLanguage::Rust, &text, 300, 400);
    e.fold(0);
    let (plain_rows, plain_b) = (e.row_count(), e.line_to_row(3));
    e.unfold(0);
    e.set_word_wrap(true);
    let wrapped = e.row_count();
    assert!(wrapped > 6);
    // Folded, the long line takes no rows: as many rows as without wrap.
    e.fold(0);
    assert_eq!((e.row_count(), e.line_to_row(3)), (plain_rows, plain_b));
    e.unfold(0);
    assert_eq!(e.row_count(), wrapped);
}

#[test]
fn fold_levels_recursion_regions_and_comments() {
    let text = "// region A\nfn a() {\n    if x {\n        y();\n    }\n}\n// endregion\n/* c\n   c */\nfn b() {\n    z();\n}\n";
    let (_app, mut e) = editor(CodeLanguage::None, text, 400, 400);
    // (start, last hidden line)
    e.set_folding_ranges(vec![(0, 6), (1, 5), (2, 4), (7, 8), (9, 11)]);
    assert!(e.fold_level(2));
    assert!(e.is_folded(1) && !e.is_folded(0) && !e.is_folded(2));
    e.unfold_all();
    // Level 3 is the inner `if`; the caret in it keeps it open.
    e.set_caret(p(3, 9), false);
    assert!(!e.fold_level(3));
    e.set_caret(p(11, 0), false);
    assert!(e.fold_level(3));
    assert!(e.is_folded(2));
    e.unfold_all();
    assert!(e.fold_recursively(0));
    assert!(e.is_folded(0) && e.is_folded(1) && e.is_folded(2) && !e.is_folded(9));
    assert!(e.unfold_recursively(1));
    assert!(e.is_folded(0) && !e.is_folded(1) && !e.is_folded(2));
    e.unfold_all();
    assert!(e.fold_all_regions());
    assert!(e.is_folded(0) && !e.is_folded(1));
    e.unfold_all();
    assert!(e.fold_all_comments());
    assert!(e.is_folded(0) && e.is_folded(7) && !e.is_folded(9));
    e.unfold_all();
    e.set_caret(p(3, 0), false);
    assert!(e.fold_other());
    assert!(!e.is_folded(1) && !e.is_folded(2) && e.is_folded(7) && e.is_folded(9));
    assert!(e.toggle_fold_at(7));
    assert!(!e.is_folded(7));
}

#[test]
fn wrap_counts_tabs_and_wide_characters() {
    let (_, mut e) = editor(CodeLanguage::None, "", 400, 300);
    e.set_word_wrap(true);
    let cols = (e.wrap_width() / e.char_wf.get()) as usize;
    e.set_text(&"\u{6F22}".repeat(cols * 3 / 4));
    assert!(e.wrap_segments(0).len() >= 2, "{cols}");
    e.set_keep_tabs(true);
    e.set_tab_width(8);
    e.set_text(&format!("{}x", "\t".repeat(cols / 8 + 1)));
    assert!(e.wrap_segments(0).len() >= 2);
    e.set_word_wrap(false);
    e.set_text(&"\u{6F22}".repeat(30));
    assert_eq!(e.longest_line(), 60);
}

#[test]
fn add_cursor_after_a_wrapped_move_keeps_the_column() {
    let line = "abcdefghij".repeat(3);
    let (mut app, mut e) = editor(
        CodeLanguage::None,
        &format!("{line}\n{line}\n{line}"),
        400,
        300,
    );
    e.set_word_wrap(true);
    e.set_caret(p(0, 5), false);
    e.handle_key(&mut app, VirtualKey::DOWN, ShiftState::default());
    e.add_cursor_vertically(false);
    let last = e.doc.borrow().sels.last().unwrap().caret;
    assert_eq!(last.line, 2, "{last:?}");
    assert_eq!(last.col, 5, "{last:?}");
}
