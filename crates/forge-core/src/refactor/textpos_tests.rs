//! Positions, line breaks and applying text edits (`textpos`).

use super::test_support::{pos, te};
use super::textpos::{self, EditError};
use crate::lsp::Encoding;
#[test]
fn utf16_and_utf8_columns_count_differently() {
    // The emoji is 2 UTF-16 units, 4 UTF-8 bytes, 1 char.
    let text = "a😀b\n";
    let idx = textpos::LineIndex::new(text);
    assert_eq!(idx.offset(text, pos(0, 3), Encoding::Utf16).unwrap(), 5);
    assert_eq!(idx.offset(text, pos(0, 5), Encoding::Utf8).unwrap(), 5);
    assert_eq!(idx.offset(text, pos(0, 2), Encoding::Utf32).unwrap(), 5);
    assert_eq!(idx.position(text, 5, Encoding::Utf16), pos(0, 3));
    assert_eq!(idx.char_pos(text, 5), (0, 2));
}

#[test]
fn a_column_inside_a_character_is_an_error() {
    let text = "a😀b";
    let idx = textpos::LineIndex::new(text);
    assert_eq!(
        idx.offset(text, pos(0, 2), Encoding::Utf16),
        Err(EditError::SplitChar {
            line: 0,
            character: 2
        })
    );
    assert_eq!(
        idx.offset(text, pos(0, 3), Encoding::Utf8),
        Err(EditError::SplitChar {
            line: 0,
            character: 3
        })
    );
}

#[test]
fn past_the_end_clamps_like_the_protocol_says() {
    let text = "ab\ncd";
    let idx = textpos::LineIndex::new(text);
    assert_eq!(idx.offset(text, pos(0, 99), Encoding::Utf16).unwrap(), 2);
    assert_eq!(idx.offset(text, pos(9, 0), Encoding::Utf16).unwrap(), 5);
}

#[test]
fn crlf_and_lone_cr_lines() {
    let text = "ab\r\ncd\ref\n";
    let idx = textpos::LineIndex::new(text);
    assert_eq!(idx.line_count(), 4);
    assert_eq!(idx.offset(text, pos(1, 1), Encoding::Utf16).unwrap(), 5);
    assert_eq!(idx.offset(text, pos(2, 0), Encoding::Utf16).unwrap(), 7);
    // A column never counts the \r.
    assert_eq!(idx.offset(text, pos(0, 5), Encoding::Utf16).unwrap(), 2);
    assert_eq!(textpos::detect_eol(text), "\r\n");
}

#[test]
fn edits_keep_the_documents_line_breaks() {
    let text = "one\r\ntwo\r\n";
    let out = textpos::apply_edits(text, &[te(1, 0, 1, 3, "x\ny\nz")], Encoding::Utf16).unwrap();
    assert_eq!(out, "one\r\nx\r\ny\r\nz\r\n");
    assert_eq!(textpos::normalize_eol("a\r\nb\rc\nd", "\n"), "a\nb\nc\nd");
}

#[test]
fn edits_apply_in_any_order_against_the_original_text() {
    let text = "let a = 1;\nlet b = 2;\n";
    let out = textpos::apply_edits(
        text,
        &[te(1, 4, 1, 5, "bb"), te(0, 4, 0, 5, "aa")],
        Encoding::Utf16,
    )
    .unwrap();
    assert_eq!(out, "let aa = 1;\nlet bb = 2;\n");
}

#[test]
fn inserts_at_one_place_keep_their_order() {
    let out = textpos::apply_edits(
        "x",
        &[te(0, 0, 0, 0, "1"), te(0, 0, 0, 0, "2")],
        Encoding::Utf16,
    )
    .unwrap();
    assert_eq!(out, "12x");
}

#[test]
fn overlapping_edits_are_refused() {
    let r = textpos::apply_edits(
        "abcdef",
        &[te(0, 1, 0, 4, "X"), te(0, 3, 0, 5, "Y")],
        Encoding::Utf16,
    );
    assert_eq!(r, Err(EditError::Overlap { a: 0, b: 1 }));
    // An insert inside a replaced range overlaps too; touching ranges do not.
    assert!(
        textpos::apply_edits(
            "abcdef",
            &[te(0, 1, 0, 4, "X"), te(0, 2, 0, 2, "Y")],
            Encoding::Utf16
        )
        .is_err()
    );
    assert_eq!(
        textpos::apply_edits(
            "abcdef",
            &[te(0, 1, 0, 3, "X"), te(0, 3, 0, 5, "Y")],
            Encoding::Utf16
        )
        .unwrap(),
        "aXYf"
    );
}

#[test]
fn a_backwards_range_is_refused() {
    assert_eq!(
        textpos::apply_edits("abc", &[te(0, 2, 0, 1, "")], Encoding::Utf16),
        Err(EditError::BadRange { edit: 0 })
    );
}

#[test]
fn unicode_edit_in_utf16() {
    let text = "let s = \"😀\"; x\n";
    // x is at UTF-16 column 14 (the emoji is two units).
    let out = textpos::apply_edits(text, &[te(0, 14, 0, 15, "y")], Encoding::Utf16).unwrap();
    assert_eq!(out, "let s = \"😀\"; y\n");
}

#[test]
fn char_edits_are_in_chars() {
    let text = "😀 ab\ncd";
    let edits = textpos::resolve_edits(text, &[te(0, 3, 0, 4, "Z")], Encoding::Utf16).unwrap();
    let ce = textpos::char_edits(text, &edits);
    assert_eq!((ce[0].start, ce[0].end), ((0, 2), (0, 3)));
}
