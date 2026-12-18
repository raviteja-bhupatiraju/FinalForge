//! `CodeDoc`, the code editor's text, cursors and undo history without a
//! control: no `App`, no widgetset.
#![cfg(feature = "code-editor-core")]

use std::time::{Duration, Instant};

use ccl::extra::{CodeDoc, CursorMove, TextPos};

fn carets(d: &CodeDoc) -> Vec<TextPos> {
    d.selections().iter().map(|s| s.caret).collect()
}

fn at(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

const ALL_MOVES: [CursorMove; 8] = [
    CursorMove::Left,
    CursorMove::Right,
    CursorMove::WordLeft,
    CursorMove::WordRight,
    CursorMove::LineStart,
    CursorMove::LineEnd,
    CursorMove::DocStart,
    CursorMove::DocEnd,
];

#[test]
fn insert_then_undo_restores_text() {
    let mut d = CodeDoc::new("fn main() {}\n");
    d.move_cursor(CursorMove::LineEnd, false);
    let v0 = d.version();
    d.insert(" // x");
    assert_eq!(d.text(), "fn main() {} // x\n");
    assert_eq!(carets(&d), [at(0, 17)]);
    assert!(d.version() > v0);
    assert!(d.undo());
    assert_eq!(d.text(), "fn main() {}\n");
    assert_eq!(carets(&d), [at(0, 12)]);
    assert!(!d.undo(), "nothing left to undo");
    assert!(d.redo());
    assert_eq!(d.text(), "fn main() {} // x\n");
    assert_eq!(carets(&d), [at(0, 17)]);
    assert!(!d.redo());
}

#[test]
fn multi_cursor_insert_edits_each_cursor() {
    let mut d = CodeDoc::new("a\nb\nc");
    d.add_cursor(at(1, 0));
    d.add_cursor(at(2, 0));
    d.add_cursor(at(1, 0));
    assert_eq!(d.selections().len(), 3, "a cursor on a cursor merges");
    d.insert("> ");
    assert_eq!(d.text(), "> a\n> b\n> c");
    assert_eq!(carets(&d), [at(0, 2), at(1, 2), at(2, 2)]);
    d.delete_backward();
    assert_eq!(d.text(), ">a\n>b\n>c");
    assert!(d.undo());
    assert_eq!(d.text(), "> a\n> b\n> c");
    assert!(d.undo());
    assert_eq!(d.text(), "a\nb\nc");
    assert_eq!(carets(&d), [at(0, 0), at(1, 0), at(2, 0)]);
    assert!(!d.undo(), "one step per command");
    // A selection at every cursor is replaced.
    d.move_cursor(CursorMove::LineEnd, true);
    d.insert("x");
    assert_eq!(d.text(), "x\nx\nx");
}

#[test]
fn undo_groups_typing_like_codeedit() {
    let mut d = CodeDoc::new("");
    for ch in ["a", "b", "c"] {
        d.insert(ch);
    }
    d.insert("\n");
    d.insert("d");
    d.insert("e");
    d.delete_backward();
    d.delete_backward();
    assert_eq!(d.text(), "abc\n");
    // Deleting is one step, typing another, Enter its own, typing again.
    assert!(d.undo());
    assert_eq!(d.text(), "abc\nde");
    assert!(d.undo());
    assert_eq!(d.text(), "abc\n");
    assert!(d.undo());
    assert_eq!(d.text(), "abc");
    assert!(d.undo());
    assert_eq!(d.text(), "");
    assert!(!d.undo());
    // A cursor move ends the typing step.
    d.insert("x");
    d.move_cursor(CursorMove::Left, false);
    d.insert("y");
    assert_eq!(d.text(), "yx");
    assert!(d.undo());
    assert_eq!(d.text(), "x");
    assert!(d.undo());
    assert_eq!(d.text(), "");
    // Typing over a selection starts a step of its own.
    d.insert("ab");
    d.move_cursor(CursorMove::Left, true);
    d.insert("c");
    assert_eq!(d.text(), "ac");
    assert!(d.undo());
    assert_eq!(d.text(), "ab");
}

#[test]
fn empty_doc_edits_do_not_panic() {
    let mut d = CodeDoc::new("");
    assert_eq!(d.text(), "");
    d.delete_backward();
    assert_eq!(d.text(), "");
    assert!(!d.undo() && !d.redo(), "a no-op is no step");
    for m in ALL_MOVES {
        d.move_cursor(m, false);
        d.move_cursor(m, true);
    }
    assert_eq!(carets(&d), [at(0, 0)]);
    d.add_cursor(at(5, 5));
    assert_eq!(d.selections().len(), 1, "clamped onto the only position");
    d.insert("");
    assert!(!d.undo());
    // A lone line break.
    let mut d = CodeDoc::new("\r\n");
    assert_eq!(d.text(), "\n");
    d.move_cursor(CursorMove::DocEnd, false);
    assert_eq!(carets(&d), [at(1, 0)]);
    d.delete_backward();
    assert_eq!(d.text(), "");
    assert!(d.undo());
    assert_eq!(d.text(), "\n");
    for m in ALL_MOVES {
        d.move_cursor(m, true);
    }
}

#[test]
fn crlf_and_tabs_roundtrip() {
    let mut d = CodeDoc::new("a\r\n\tb  \t c\r\nlast\rend");
    assert_eq!(
        d.text(),
        "a\n\tb  \t c\nlast\nend",
        "line breaks become \\n, tabs stay"
    );
    d.move_cursor(CursorMove::DocEnd, false);
    d.insert("\r\n\t");
    assert_eq!(d.text(), "a\n\tb  \t c\nlast\nend\n\t");
    assert_eq!(carets(&d), [at(4, 1)]);
    // Word moves skip mixed tabs and spaces like spaces.
    d.move_cursor(CursorMove::DocStart, false);
    d.move_cursor(CursorMove::Right, false);
    d.move_cursor(CursorMove::Right, false);
    assert_eq!(carets(&d), [at(1, 0)], "Right crosses the line break");
    d.move_cursor(CursorMove::WordRight, false);
    assert_eq!(carets(&d), [at(1, 2)]);
    d.move_cursor(CursorMove::WordRight, false);
    assert_eq!(carets(&d), [at(1, 7)]);
    d.move_cursor(CursorMove::LineStart, false);
    assert_eq!(carets(&d), [at(1, 1)], "smart Home: the first non-blank");
    d.move_cursor(CursorMove::LineStart, false);
    assert_eq!(carets(&d), [at(1, 0)]);
    assert!(d.undo());
    assert_eq!(d.text(), "a\n\tb  \t c\nlast\nend");
}

#[test]
fn five_megabyte_single_line_edits_finish() {
    let line = "x".repeat(5 * 1024 * 1024);
    let started = Instant::now();
    let mut d = CodeDoc::new(&line);
    d.move_cursor(CursorMove::LineEnd, false);
    d.insert("y");
    d.move_cursor(CursorMove::WordLeft, false);
    d.move_cursor(CursorMove::Left, false);
    d.insert("z");
    d.move_cursor(CursorMove::DocStart, false);
    d.insert("a");
    d.delete_backward();
    let text = d.text();
    assert_eq!(text.len(), line.len() + 2);
    assert!(text.starts_with("zx") && text.ends_with("xy"));
    while d.undo() {}
    assert_eq!(d.text(), line);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "took {:?}",
        started.elapsed()
    );
}

#[cfg(feature = "code-editor-rust")]
#[test]
fn doc_highlights_rust_without_a_control() {
    use ccl::extra::{CodeLanguage, TokenKind};
    let line = "fn main() { let x = 1; }";
    let mut d = CodeDoc::new(&format!("{line}\n"));
    d.set_language(CodeLanguage::Rust);
    let kinds = d.token_kinds(0);
    assert_eq!(kinds.len(), line.chars().count(), "a kind per character");
    assert_eq!(kinds[0], TokenKind::Keyword, "`fn`: {kinds:?}");
    assert!(kinds.contains(&TokenKind::Number), "{kinds:?}");
    // Edits keep the tree in step.
    d.move_cursor(CursorMove::DocStart, false);
    d.insert("pub ");
    assert_eq!(d.token_kinds(0)[4], TokenKind::Keyword, "`fn` moved right");
    assert!(d.token_kinds(5).is_empty(), "past the end: no kinds");
}

#[test]
fn fold_ranges_follow_edits() {
    let ranges = |d: &CodeDoc| -> Vec<(usize, usize)> {
        d.folds().iter().map(|f| (f.start, f.end)).collect()
    };
    // Plain text folds by indentation.
    let mut d = CodeDoc::new("top\na {\n  b\n  c\n}\nd {\n  e\n}\n");
    assert_eq!(ranges(&d), [(1, 3), (5, 6)]);
    // Lines inserted above move the ranges down.
    d.move_cursor(CursorMove::LineEnd, false);
    d.insert("\nx\ny");
    assert_eq!(ranges(&d), [(3, 5), (7, 8)]);
    // A line added inside a range makes it longer.
    d.move_cursor(CursorMove::Right, false);
    d.move_cursor(CursorMove::LineEnd, false);
    d.move_cursor(CursorMove::Right, false);
    d.move_cursor(CursorMove::LineEnd, false);
    assert_eq!(carets(&d), [at(4, 3)]);
    d.insert("\n  b2");
    assert_eq!(d.text(), "top\nx\ny\na {\n  b\n  b2\n  c\n}\nd {\n  e\n}\n");
    assert_eq!(ranges(&d), [(3, 6), (8, 9)]);
    // Undo brings them back.
    assert!(d.undo() && d.undo());
    assert_eq!(ranges(&d), [(1, 3), (5, 6)]);
    assert!(d.folds().iter().all(|f| !f.folded));
}

#[test]
fn find_all_counts_matches() {
    use ccl::extra::{SearchOptions, SearchQuery, TextRange};
    let d = CodeDoc::new("foo bar Foo\nfoofoo\n");
    let q = SearchQuery::new("foo", SearchOptions::default()).expect("a plain query");
    let m = d.find_all(&q);
    assert_eq!(m.len(), 4, "{m:?}");
    assert_eq!(m[0], TextRange::on_line(0, 0, 3));
    assert_eq!(
        m[1],
        TextRange::on_line(0, 8, 11),
        "case-insensitive by default"
    );
    assert_eq!(m[3], TextRange::on_line(1, 3, 6));
    let exact = SearchOptions {
        match_case: true,
        whole_word: true,
        ..SearchOptions::default()
    };
    let q = SearchQuery::new("foo", exact).expect("whole word");
    assert_eq!(d.find_all(&q), [TextRange::on_line(0, 0, 3)]);
    let regex = SearchOptions {
        regex: true,
        ..SearchOptions::default()
    };
    assert!(SearchQuery::new("(", regex).is_err(), "a bad expression");
    let q = SearchQuery::new("o+$", regex).expect("a regex");
    assert_eq!(
        d.find_all(&q),
        [TextRange::on_line(0, 9, 11), TextRange::on_line(1, 4, 6)]
    );
    assert!(CodeDoc::new("").find_all(&q).is_empty());
}

#[test]
fn wide_chars_count_graphemes() {
    let mut d = CodeDoc::new("a世b🙂c\nx👍🏽y");
    // One step per grapheme: each of these is one character.
    for col in 1..=5 {
        d.move_cursor(CursorMove::Right, false);
        assert_eq!(carets(&d), [at(0, col)]);
    }
    // A selection covers whole graphemes.
    d.move_cursor(CursorMove::LineStart, false);
    d.move_cursor(CursorMove::Right, false);
    d.move_cursor(CursorMove::Right, true);
    d.move_cursor(CursorMove::Right, true);
    let r = d.selections()[0].range();
    assert_eq!(d.text_in(r), "世b");
    // Backspace takes the emoji whole.
    d.move_cursor(CursorMove::Right, false);
    d.move_cursor(CursorMove::Right, false);
    assert_eq!(carets(&d), [at(0, 4)]);
    d.delete_backward();
    assert_eq!(d.text(), "a世bc\nx👍🏽y");
    // A thumb with a skin tone is two characters and one grapheme.
    d.move_cursor(CursorMove::DocEnd, false);
    d.move_cursor(CursorMove::Left, false);
    assert_eq!(carets(&d), [at(1, 3)]);
    d.move_cursor(CursorMove::Left, false);
    assert_eq!(carets(&d), [at(1, 1)], "over both characters");
    d.move_cursor(CursorMove::Right, true);
    assert_eq!(d.text_in(d.selections()[0].range()), "👍🏽");
    d.move_cursor(CursorMove::Right, false);
    d.delete_backward();
    assert_eq!(d.text(), "a世bc\nxy");
    assert!(d.undo());
    assert_eq!(d.text(), "a世bc\nx👍🏽y");
}
