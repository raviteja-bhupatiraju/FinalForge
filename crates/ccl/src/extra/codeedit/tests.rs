//! Unit tests of the editor control (headless: no widgetset involved).

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::graphics::RecordingCanvas;

pub(super) fn editor(lang: CodeLanguage, text: &str) -> (App, CodeEdit) {
    let app = App::headless();
    let mut e = CodeEdit::default();
    e.set_tab_width(4);
    e.set_language(lang);
    e.set_text(text);
    (app, e)
}

pub(super) fn rust(text: &str) -> (App, CodeEdit) {
    editor(CodeLanguage::Rust, text)
}

pub(super) fn p(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

/// The kind of the first occurrence of `needle` on `line`.
pub(super) fn kind_of(e: &CodeEdit, line: usize, needle: &str) -> TokenKind {
    let text = e.line_text(line);
    let b = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not on line {line}: {text:?}"));
    let col = text[..b].chars().count();
    let toks = e.line_tokens(line);
    toks.iter()
        .find(|t| t.start <= col && col < t.end)
        .map_or(TokenKind::Text, |t| t.kind)
}

pub(super) fn ctrl() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl])
}

pub(super) fn key(app: &mut App, e: &mut CodeEdit, k: VirtualKey, s: ShiftState) -> bool {
    e.handle_key(app, k, s)
}

pub(super) fn type_str(app: &mut App, e: &mut CodeEdit, s: &str) {
    for ch in s.chars() {
        if ch == '\n' {
            e.new_line(app);
        } else {
            e.type_char(app, ch);
        }
    }
}

// ---- highlighting ---------------------------------------------------------

#[test]
fn rust_highlighting_covers_the_tricky_tokens() {
    let src = r##"//! Crate docs
/// Item docs
#[derive(Debug, Clone)]
pub struct Foo<'a, T> { name: &'a str, c: char }
fn main() {
    let s = r#"raw "string" here"#;
    let c = 'x';
    /* outer /* nested */ still comment */
    if s.len() > 0 { println!("{}", c); }
    const MAX_LEN: usize = 10;
    let v = Vec::<u8>::new();
    'outer: loop { break 'outer; }
    let e = "a\nb";
    std::mem::drop(self_test(true));
}
"##;
    let (_, e) = rust(src);
    assert_eq!(kind_of(&e, 0, "Crate"), TokenKind::DocComment);
    assert_eq!(kind_of(&e, 1, "Item"), TokenKind::DocComment);
    assert_eq!(kind_of(&e, 2, "derive"), TokenKind::Attribute);
    assert_eq!(kind_of(&e, 3, "pub"), TokenKind::Keyword);
    assert_eq!(kind_of(&e, 3, "Foo"), TokenKind::Type);
    assert_eq!(
        kind_of(&e, 3, "'a,"),
        TokenKind::Lifetime,
        "a lifetime is not a char literal"
    );
    assert_eq!(kind_of(&e, 3, "name"), TokenKind::Field);
    assert_eq!(kind_of(&e, 3, "char"), TokenKind::BuiltinType);
    assert_eq!(kind_of(&e, 4, "main"), TokenKind::Function);
    assert_eq!(kind_of(&e, 5, "r#\""), TokenKind::String);
    assert_eq!(
        kind_of(&e, 5, "here"),
        TokenKind::String,
        "quotes inside a raw string"
    );
    assert_eq!(kind_of(&e, 6, "'x'"), TokenKind::String, "a char literal");
    assert_eq!(
        kind_of(&e, 7, "still"),
        TokenKind::Comment,
        "nested block comments"
    );
    assert_eq!(kind_of(&e, 8, "if"), TokenKind::ControlKeyword);
    assert_eq!(kind_of(&e, 8, "len"), TokenKind::Method);
    assert_eq!(kind_of(&e, 8, "0"), TokenKind::Number);
    assert_eq!(kind_of(&e, 8, "println"), TokenKind::Macro);
    assert_eq!(kind_of(&e, 9, "MAX_LEN"), TokenKind::Constant);
    assert_eq!(kind_of(&e, 10, "Vec"), TokenKind::Type);
    assert_eq!(kind_of(&e, 10, "u8"), TokenKind::BuiltinType);
    assert_eq!(kind_of(&e, 11, "outer"), TokenKind::Label);
    assert_eq!(kind_of(&e, 11, "loop"), TokenKind::ControlKeyword);
    assert_eq!(kind_of(&e, 12, "\\n"), TokenKind::Escape);
    assert_eq!(kind_of(&e, 13, "std"), TokenKind::Namespace);
    assert_eq!(kind_of(&e, 13, "true"), TokenKind::Keyword);
    assert_eq!(kind_of(&e, 13, "self_test"), TokenKind::Function);
}

#[test]
fn highlighting_follows_edits_incrementally() {
    let (mut app, mut e) = rust("fn a() {}\nlet x = 1;\n");
    assert_eq!(kind_of(&e, 1, "x"), TokenKind::Variable);
    // Opening a block comment on line 0 turns line 1 into comment.
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "/*");
    assert_eq!(kind_of(&e, 1, "x"), TokenKind::Comment);
    e.undo(&mut app);
    assert_eq!(e.line_text(0), "fn a() {}");
    assert_eq!(kind_of(&e, 1, "x"), TokenKind::Variable);
    // A string opened mid-line.
    e.set_caret(p(1, 8), false);
    e.type_char(&mut app, 'z');
    assert_eq!(e.line_text(1), "let x = z1;");
    assert_eq!(kind_of(&e, 1, "z1"), TokenKind::Variable);
}

#[test]
fn rfm_source_gets_property_and_string_highlighting() {
    let (_, e) = editor(
        CodeLanguage::Rfm,
        "object Ok: Button\n  Caption = 'It''s'\nend",
    );
    assert_eq!(kind_of(&e, 0, "object"), TokenKind::Keyword);
    assert_eq!(kind_of(&e, 0, "Button"), TokenKind::Type);
    assert_eq!(kind_of(&e, 1, "Caption"), TokenKind::Property);
    assert_eq!(kind_of(&e, 1, "'It"), TokenKind::String);
    let k = |line: &str| {
        let chars: Vec<char> = line.chars().collect();
        RfmHighlighter
            .highlight_line(line, 0)
            .0
            .into_iter()
            .map(|t| (chars[t.start..t.end].iter().collect::<String>(), t.kind))
            .collect::<Vec<_>>()
    };
    assert!(k("  Font.Style = [fsBold]").contains(&("fsBold".into(), TokenKind::Value)));
    let (t, s) = RfmHighlighter.highlight_line("  Data = {", 0);
    assert_eq!((t.last().unwrap().kind, s), (TokenKind::Data, 1));
}

#[test]
fn replace_all_moves_semantic_tokens_in_one_pass() {
    let (mut app, mut e) = rust("ab x ab y\nab z\n");
    let span = |line, start, len| SemanticSpan {
        line,
        start,
        len,
        kind: TokenKind::Constant,
        underline: false,
    };
    let v = e.version();
    assert!(e.set_semantic_tokens(
        v,
        vec![span(0, 0, 2), span(0, 3, 1), span(0, 8, 1), span(1, 3, 1)]
    ));
    assert_eq!(e.set_search("ab", SearchOptions::default()), Ok(3));
    assert_eq!(e.replace_all(&mut app, "1\n2"), 3);
    assert_eq!(e.text(), "1\n2 x 1\n2 y\n1\n2 z\n");
    // The replaced `ab` is gone; `x`, `y`, `z` follow their lines.
    let at: Vec<(usize, usize)> = e
        .semantic_tokens()
        .iter()
        .map(|t| (t.line, t.start))
        .collect();
    assert_eq!(at, [(1, 2), (2, 2), (4, 2)]);
}

#[test]
fn semantic_tokens_override_and_move_with_edits() {
    let (mut app, mut e) = rust("let a = b;\nlet c = d;\n");
    let v = e.version();
    assert!(e.set_semantic_tokens(
        v,
        vec![
            SemanticSpan {
                line: 0,
                start: 4,
                len: 1,
                kind: TokenKind::Parameter,
                underline: true
            },
            SemanticSpan {
                line: 1,
                start: 4,
                len: 1,
                kind: TokenKind::Constant,
                underline: false
            },
        ]
    ));
    assert_eq!(kind_of(&e, 0, "a"), TokenKind::Parameter);
    assert!(
        !e.set_semantic_tokens(v + 7, vec![]),
        "a stale set is ignored"
    );
    // A new line above shifts the spans down.
    e.set_caret(p(0, 0), false);
    e.new_line(&mut app);
    assert_eq!(
        e.semantic_tokens()[0].line,
        1,
        "spans below a line edit move"
    );
    assert_eq!(e.semantic_tokens().len(), 2);
    // Typing before a span on the same line shifts it.
    e.set_caret(p(2, 0), false);
    e.type_char(&mut app, 'x');
    let t = *e.semantic_tokens().iter().find(|t| t.line == 2).unwrap();
    assert_eq!(t.start, 5);
    assert_eq!(kind_of(&e, 2, "c"), TokenKind::Constant);
    assert_eq!(
        token_kind_for_semantic("keyword", &["controlFlow".into()]),
        Some(TokenKind::ControlKeyword)
    );
    assert_eq!(
        token_kind_for_semantic("interface", &[]),
        Some(TokenKind::Interface)
    );
    assert_eq!(token_kind_for_semantic("unresolvedReference", &[]), None);
    assert!(semantic_is_mutable(&["mutable".into()]));
}

// ---- editing and undo ---------------------------------------------------------

#[test]
fn edits_undo_redo_and_the_modified_flag() {
    let (mut app, mut e) = editor(CodeLanguage::None, "hello\nworld");
    assert!(!e.modified());
    let v0 = e.version();
    e.set_caret(p(0, 5), false);
    type_str(&mut app, &mut e, " there");
    assert_eq!(e.line_text(0), "hello there");
    assert!(e.modified());
    assert!(e.version() > v0);
    // Typing is one undo step.
    e.undo(&mut app);
    assert_eq!(e.text(), "hello\nworld");
    assert!(!e.modified(), "undoing to the save point clears the flag");
    e.redo(&mut app);
    assert_eq!(e.line_text(0), "hello there");
    e.set_modified(false);
    assert!(!e.modified());
    e.delete_back(&mut app, false);
    assert!(e.modified());
    e.undo(&mut app);
    assert!(!e.modified(), "back at the saved text");
    e.undo(&mut app);
    assert!(e.modified(), "before the save point");
    // A caret move breaks the typing step.
    let (mut app, mut e) = editor(CodeLanguage::None, "");
    type_str(&mut app, &mut e, "ab");
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "x");
    assert_eq!(e.text(), "xab");
    e.undo(&mut app);
    assert_eq!(e.text(), "ab");
    assert_eq!(
        e.caret(),
        p(0, 0),
        "the selection before the step comes back"
    );
}

#[test]
fn set_text_expands_tabs_and_normalizes_newlines() {
    let (_, e) = editor(CodeLanguage::None, "a\tb\r\n\tc");
    assert_eq!(e.text(), "a   b\n    c");
    assert_eq!(e.line_count(), 2);
    assert_eq!(e.text_in(TextRange::new(p(0, 2), p(1, 5))), "  b\n    c");
    assert_eq!(e.word_range_at(p(1, 5)), Some(TextRange::on_line(1, 4, 5)));
    assert_eq!(e.word_range_at(p(0, 2)), None);
}

#[test]
fn apply_edits_is_one_step_in_any_order() {
    let (mut app, mut e) = editor(CodeLanguage::None, "one two three\nfour");
    e.set_caret(p(1, 2), false);
    let ok = e.apply_edits(
        &mut app,
        &[
            (TextRange::on_line(0, 8, 13), "3".into()),
            (TextRange::on_line(0, 0, 3), "1".into()),
            (TextRange::empty(p(1, 0)), "x\n".into()),
        ],
    );
    assert!(ok);
    assert_eq!(e.text(), "1 two 3\nx\nfour");
    assert_eq!(e.caret(), p(2, 2), "the caret moves with the text");
    e.undo(&mut app);
    assert_eq!(e.text(), "one two three\nfour");
    assert!(
        !e.apply_edits(
            &mut app,
            &[
                (TextRange::on_line(0, 0, 5), "a".into()),
                (TextRange::on_line(0, 3, 6), "b".into())
            ]
        ),
        "overlapping edits are refused"
    );
}

// ---- multiple cursors --------------------------------------------------------------

#[test]
fn multi_cursor_typing_and_deleting() {
    let (mut app, mut e) = editor(CodeLanguage::None, "foo\nfoo\nfoo");
    e.set_selections(&[(p(0, 3), p(0, 3)), (p(1, 3), p(1, 3)), (p(2, 3), p(2, 3))]);
    type_str(&mut app, &mut e, "ba");
    assert_eq!(e.text(), "fooba\nfooba\nfooba");
    e.delete_back(&mut app, false);
    assert_eq!(e.text(), "foob\nfoob\nfoob");
    assert_eq!(e.cursor_count(), 3);
    e.undo(&mut app);
    e.undo(&mut app);
    assert_eq!(e.text(), "foo\nfoo\nfoo");
    // Esc collapses.
    e.set_selections(&[(p(0, 0), p(0, 0)), (p(2, 0), p(2, 0))]);
    assert!(e.escape());
    assert_eq!(e.cursor_count(), 1);
    // Ctrl+Alt+Down adds a cursor below.
    e.set_caret(p(0, 1), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]),
    );
    assert_eq!(e.carets(), vec![p(0, 1), p(1, 1)]);
}

#[test]
fn ctrl_d_and_ctrl_shift_l_select_occurrences() {
    let (mut app, mut e) = editor(CodeLanguage::None, "let ab = ab + abc;\nab");
    e.set_caret(p(0, 5), false);
    key(&mut app, &mut e, VirtualKey::from_char('d'), ctrl());
    assert_eq!(e.selected_text(), "ab");
    key(&mut app, &mut e, VirtualKey::from_char('d'), ctrl());
    key(&mut app, &mut e, VirtualKey::from_char('d'), ctrl());
    // Whole words only: `abc` is skipped.
    assert_eq!(
        e.selections(),
        vec![
            TextRange::on_line(0, 4, 6),
            TextRange::on_line(0, 9, 11),
            TextRange::on_line(1, 0, 2)
        ]
    );
    type_str(&mut app, &mut e, "q");
    assert_eq!(e.text(), "let q = q + abc;\nq");
    e.undo(&mut app);
    e.set_caret(p(1, 1), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::from_char('l'),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(e.cursor_count(), 3);
}

#[test]
fn multi_cursor_paste_distributes_lines() {
    let (mut app, mut e) = editor(CodeLanguage::None, "a\nb");
    e.set_selections(&[(p(0, 1), p(0, 1)), (p(1, 1), p(1, 1))]);
    app.set_clipboard_text("1\n2");
    e.paste(&mut app);
    assert_eq!(e.text(), "a1\nb2");
    // Copy without a selection copies the line; paste puts it above.
    let (mut app, mut e) = editor(CodeLanguage::None, "x\ny");
    e.set_caret(p(1, 0), false);
    e.copy(&mut app);
    assert_eq!(app.clipboard_text(), "y\n");
    e.set_caret(p(0, 1), false);
    e.paste(&mut app);
    assert_eq!(e.text(), "y\nx\ny");
    e.set_caret(p(0, 0), false);
    e.cut(&mut app);
    assert_eq!(e.text(), "x\ny");
}

// ---- VS Code behaviors ---------------------------------------------------------------

#[test]
fn auto_pairs_type_over_and_backspace() {
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "f(");
    assert_eq!(e.text(), "f()");
    type_str(&mut app, &mut e, "a)");
    assert_eq!(e.text(), "f(a)", "typing the closer moves over it");
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "[");
    e.delete_back(&mut app, false);
    assert_eq!(e.text(), "", "Backspace deletes an empty pair");
    // EDITOR-15: no quote pair in Rust at all.
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "fn f<T: '");
    assert_eq!(e.text(), "fn f<T: '");
    // Quotes: not after a word character (lifetimes, chars).
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "x: &'");
    assert_eq!(e.text(), "x: &'");
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "let s = \"");
    assert_eq!(e.text(), "let s = \"\"");
    type_str(&mut app, &mut e, "hi\"");
    assert_eq!(e.text(), "let s = \"hi\"");
    // String prefixes still open a string; other words do not.
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "let s = r\"");
    assert_eq!(e.text(), "let s = r\"\"");
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "let s = b\"");
    assert_eq!(e.text(), "let s = b\"\"");
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "abc\"");
    assert_eq!(e.text(), "abc\"");
    let (mut app, mut e) = rust(
        "fn main() {
    let a = 1;
}
",
    );
    e.set_caret(p(1, 14), false);
    e.new_line(&mut app);
    assert_eq!(
        e.line_text(2),
        "    ",
        "Enter after a statement keeps its indent"
    );
    // No pair before a word.
    let (mut app, mut e) = rust("abc");
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "(");
    assert_eq!(e.text(), "(abc");
    // Wrapping a selection.
    let (mut app, mut e) = rust("abc");
    e.select(p(0, 0), p(0, 3));
    type_str(&mut app, &mut e, "(");
    assert_eq!(e.text(), "(abc)");
    assert_eq!(e.selected_text(), "abc");
}

#[test]
fn enter_indents_and_opens_blocks() {
    let (mut app, mut e) = rust("");
    type_str(&mut app, &mut e, "fn f() {");
    assert_eq!(e.text(), "fn f() {}");
    e.new_line(&mut app);
    assert_eq!(e.text(), "fn f() {\n    \n}");
    assert_eq!(e.caret(), p(1, 4));
    type_str(&mut app, &mut e, "if x {\nfoo();");
    assert_eq!(e.text(), "fn f() {\n    if x {\n        foo();\n    }\n}");
    // `}` typed on a blank line dedents to its `{`.
    let (mut app, mut e) = rust("fn f() {\n    if x {\n        foo();\n        \n}");
    e.set_caret(p(3, 8), false);
    e.type_char(&mut app, '}');
    assert_eq!(e.line_text(3), "    }");
    // Enter keeps the indent.
    let (mut app, mut e) = rust("    let a = 1;");
    e.set_caret(p(0, 14), false);
    e.new_line(&mut app);
    assert_eq!(e.text(), "    let a = 1;\n    ");
    // Doc comments continue.
    let (mut app, mut e) = rust("/// docs");
    e.set_caret(p(0, 8), false);
    e.new_line(&mut app);
    assert_eq!(e.text(), "/// docs\n/// ");
}

#[test]
fn comment_toggle_and_line_commands() {
    let (mut app, mut e) = rust("fn a() {\n    x();\n}");
    e.select(p(0, 0), p(1, 3));
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "// fn a() {\n//     x();\n}");
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "fn a() {\n    x();\n}");
    // Indented lines comment at their indent.
    e.set_caret(p(1, 5), false);
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.line_text(1), "    // x();");
    assert_eq!(e.caret(), p(1, 8));
    e.undo(&mut app);

    // Alt+Up/Down move lines.
    let (mut app, mut e) = editor(CodeLanguage::None, "1\n2\n3");
    e.set_caret(p(1, 0), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::UP,
        ShiftState::of(&[ShiftKey::Alt]),
    );
    assert_eq!(e.text(), "2\n1\n3");
    assert_eq!(e.caret(), p(0, 0));
    key(
        &mut app,
        &mut e,
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Alt]),
    );
    key(
        &mut app,
        &mut e,
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Alt]),
    );
    assert_eq!(e.text(), "1\n3\n2");
    // Shift+Alt+Down copies.
    key(
        &mut app,
        &mut e,
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Alt, ShiftKey::Shift]),
    );
    assert_eq!(e.text(), "1\n3\n2\n2");
    assert_eq!(e.caret().line, 3);
    // Ctrl+Shift+K deletes.
    key(
        &mut app,
        &mut e,
        VirtualKey::from_char('k'),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(e.text(), "1\n3\n2");
    // Ctrl+Enter / Ctrl+Shift+Enter.
    let (mut app, mut e) = editor(CodeLanguage::None, "  a\nb");
    e.set_caret(p(0, 1), false);
    key(&mut app, &mut e, VirtualKey::RETURN, ctrl());
    assert_eq!(e.text(), "  a\n  \nb");
    assert_eq!(e.caret(), p(1, 2));
    key(
        &mut app,
        &mut e,
        VirtualKey::RETURN,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(e.text(), "  a\n  \n  \nb");
    // Ctrl+L selects lines; Ctrl+] indents.
    let (mut app, mut e) = editor(CodeLanguage::None, "a\nb\nc");
    key(&mut app, &mut e, VirtualKey::from_char('l'), ctrl());
    assert_eq!(e.selected_text(), "a\n");
    key(&mut app, &mut e, VirtualKey::from_char('l'), ctrl());
    assert_eq!(e.selected_text(), "a\nb\n");
    key(&mut app, &mut e, VirtualKey::OEM_6, ctrl());
    assert_eq!(e.text(), "    a\n    b\nc");
    key(&mut app, &mut e, VirtualKey::OEM_4, ctrl());
    assert_eq!(e.text(), "a\nb\nc");
}

#[test]
fn matching_bracket_and_unhandled_keys() {
    let (mut app, mut e) = rust("fn f() { let a = (1, [2]); }");
    e.set_caret(p(0, 7), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::OEM_5,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(e.caret(), p(0, 27));
    // Keys the IDE owns are not consumed.
    for (k, s) in [
        (VirtualKey(0x7B), ShiftState::empty()),              // F12
        (VirtualKey::from_char('s'), ctrl()),                 // Ctrl+S
        (VirtualKey::from_char('p'), ctrl()),                 // Ctrl+P
        (VirtualKey::from_char('f'), ctrl()),                 // Ctrl+F
        (VirtualKey::TAB, ctrl()),                            // Ctrl+Tab
        (VirtualKey::LEFT, ShiftState::of(&[ShiftKey::Alt])), // Alt+Left
        (
            VirtualKey::from_char('f'),
            ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
        ), // Shift+Alt+F
        (VirtualKey::OEM_PERIOD, ctrl()),                     // Ctrl+.
        (
            VirtualKey::from_char('a'),
            ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]),
        ), // AltGr
    ] {
        assert!(
            !key(&mut app, &mut e, k, s),
            "{k:?} {s:?} must reach the shortcuts"
        );
    }
    assert!(
        !e.wants_key(VirtualKey::ESCAPE, ShiftState::empty()),
        "Esc with nothing to close goes to the form"
    );
}

// ---- folding ---------------------------------------------------------------------

#[test]
fn folding_hides_lines_and_keeps_carets_out() {
    let src = "fn a() {\n    one();\n    two();\n}\nfn b() {\n    three();\n}\n";
    let (mut app, mut e) = rust(src);
    let ranges = e.folding_ranges();
    assert!(ranges.contains(&(0, 2)), "{ranges:?}");
    assert!(ranges.contains(&(4, 5)), "{ranges:?}");
    e.set_caret(p(1, 3), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::OEM_4,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert!(e.is_folded(0));
    assert!(e.is_line_hidden(1) && e.is_line_hidden(2) && !e.is_line_hidden(3));
    assert_eq!(e.caret().line, 0, "the caret left the hidden lines");
    // Down skips the hidden lines.
    key(&mut app, &mut e, VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(e.caret().line, 3);
    assert_eq!(e.line_to_row(3), 1);
    assert_eq!(e.row_to_line(1), 3);
    // Edits below move the fold; going into it unfolds.
    e.goto(p(2, 0));
    assert!(!e.is_folded(0));
    e.fold(0);
    e.set_caret(p(4, 0), false);
    e.new_line(&mut app);
    assert!(e.is_folded(0));
    assert!(
        e.folding_ranges().contains(&(5, 6)),
        "{:?}",
        e.folding_ranges()
    );
    // Language-server ranges replace the built-in ones.
    e.set_folding_ranges(vec![(0, 3)]);
    assert_eq!(e.folding_ranges(), vec![(0, 3)]);
    e.unfold_all();
    e.fold_all();
    assert!(e.is_line_hidden(3));
    // Indentation folding for other languages.
    let (_, e) = editor(
        CodeLanguage::Rfm,
        "object A: Form\n  object B: Button\n    Left = 1\n  end\nend",
    );
    assert!(
        e.folding_ranges().contains(&(0, 3)),
        "{:?}",
        e.folding_ranges()
    );
    assert!(e.folding_ranges().contains(&(1, 2)));
}

// ---- search ------------------------------------------------------------------------

#[test]
fn search_regex_replace_and_undo() {
    let (mut app, mut e) = editor(CodeLanguage::None, "foo1 bar foo22\nFoo3");
    assert_eq!(e.set_search("foo", SearchOptions::default()), Ok(3));
    assert_eq!(
        e.set_search(
            "foo",
            SearchOptions {
                match_case: true,
                ..Default::default()
            }
        ),
        Ok(2)
    );
    assert!(
        e.set_search(
            "(",
            SearchOptions {
                regex: true,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert_eq!(
        e.set_search(
            r"foo(\d+)",
            SearchOptions {
                regex: true,
                ..Default::default()
            }
        ),
        Ok(3)
    );
    assert_eq!(e.search_matches()[2], TextRange::on_line(1, 0, 4));
    e.set_caret(p(0, 0), false);
    assert!(e.find_next(true));
    assert_eq!(e.selected_text(), "foo1");
    assert!(e.find_next(true));
    assert_eq!(e.selected_text(), "foo22");
    assert_eq!(e.current_match_index(), Some(1));
    assert!(e.find_next(true));
    assert!(e.find_next(true), "wraps around");
    assert_eq!(e.selected_text(), "foo1");
    assert!(e.find_next(false));
    assert_eq!(e.selected_text(), "Foo3");
    assert!(e.replace_current(&mut app, "n$1"));
    assert_eq!(e.text(), "foo1 bar foo22\nn3");
    assert_eq!(e.search_matches().len(), 2, "matches follow the text");
    let n = e.replace_all(&mut app, "<$1>");
    assert_eq!(n, 2);
    assert_eq!(e.text(), "<1> bar <22>\nn3");
    e.undo(&mut app);
    assert_eq!(e.text(), "foo1 bar foo22\nn3", "replace all is one step");
    assert_eq!(
        e.set_search(
            "bar",
            SearchOptions {
                whole_word: true,
                ..Default::default()
            }
        ),
        Ok(1)
    );
    e.clear_search();
    assert!(e.search_matches().is_empty());
}

// ---- completion --------------------------------------------------------------------

fn entry(label: &str, tag: usize) -> CompletionEntry {
    CompletionEntry {
        tag,
        ..CompletionEntry::new(label, CompletionEntryKind::Function)
    }
}

#[test]
fn completion_filters_ranks_and_accepts() {
    let (mut app, mut e) = rust("fn f() {\n    x.\n}");
    e.set_caret(p(1, 6), false);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let r2 = requests.clone();
    e.on_completion_request
        .set(move |_, _, a: &mut CompletionRequestArgs| r2.borrow_mut().push(*a));
    let accepted = Rc::new(RefCell::new(Vec::new()));
    let a2 = accepted.clone();
    e.on_completion_accepted
        .set(move |_, _, t: &mut usize| a2.borrow_mut().push(*t));
    e.show_completions(
        p(1, 6),
        vec![
            entry("len", 1),
            entry("is_empty", 2),
            entry("iter", 3),
            CompletionEntry {
                sort_text: Some("0".into()),
                ..entry("into_iter", 4)
            },
        ],
    );
    assert!(e.completion_visible());
    assert_eq!(
        e.completion_labels()[0],
        "into_iter",
        "sort text orders an unfiltered list"
    );
    type_str(&mut app, &mut e, "it");
    assert_eq!(e.completion_labels()[..2], ["iter", "into_iter"]);
    assert!(!e.completion_labels().contains(&"len".to_string()));
    assert!(
        requests.borrow().is_empty(),
        "no new request while the list is shown"
    );
    type_str(&mut app, &mut e, "q");
    assert!(!e.completion_visible(), "nothing matches: hidden");
    assert_eq!(
        requests.borrow().len(),
        1,
        "with the list gone, typing asks again"
    );
    e.delete_back(&mut app, false);
    // Typing an identifier character asks for completions.
    e.type_char(&mut app, 'e');
    assert_eq!(
        requests.borrow().last().map(|a| (a.trigger, a.manual)),
        Some((Some('e'), false))
    );
    e.show_completions(p(1, 6), vec![entry("iter", 3), entry("item", 5)]);
    assert_eq!(
        e.completion_labels(),
        vec!["item", "iter"],
        "ties: by label"
    );
    key(&mut app, &mut e, VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(e.selected_completion(), Some(3));
    key(&mut app, &mut e, VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(e.line_text(1), "    x.iter");
    assert_eq!(*accepted.borrow(), vec![3]);
    assert!(!e.completion_visible());
    // `.` triggers; not inside comments.
    e.type_char(&mut app, '.');
    assert_eq!(requests.borrow().last().unwrap().trigger, Some('.'));
    let n = requests.borrow().len();
    e.set_caret(p(2, 1), false);
    type_str(&mut app, &mut e, " // a.b");
    assert_eq!(requests.borrow().len(), n, "no requests in comments");
    // Ctrl+Space is manual.
    key(&mut app, &mut e, VirtualKey::SPACE, ctrl());
    assert!(requests.borrow().last().unwrap().manual);
}

#[test]
fn completion_snippets_and_additional_edits() {
    let (mut app, mut e) = rust("fn f() {\n    pri\n}");
    e.set_caret(p(1, 7), false);
    let mut item = entry("println!", 1);
    item.insert_text = "println!(\"${1:fmt}\", ${2:args})$0".into();
    item.is_snippet = true;
    item.additional_edits = vec![(TextRange::empty(p(0, 0)), "use std::io;\n".into())];
    e.show_completions(p(1, 4), vec![item]);
    key(&mut app, &mut e, VirtualKey::TAB, ShiftState::empty());
    assert_eq!(
        e.text(),
        "use std::io;\nfn f() {\n    println!(\"fmt\", args)\n}"
    );
    assert_eq!(
        e.selected_text(),
        "fmt",
        "the first placeholder is selected"
    );
    assert!(e.in_snippet());
    type_str(&mut app, &mut e, "{}");
    assert_eq!(e.line_text(2), "    println!(\"{}\", args)");
    key(&mut app, &mut e, VirtualKey::TAB, ShiftState::empty());
    assert_eq!(e.selected_text(), "args");
    key(
        &mut app,
        &mut e,
        VirtualKey::TAB,
        ShiftState::of(&[ShiftKey::Shift]),
    );
    assert_eq!(e.selected_text(), "{}", "Shift+Tab goes back");
    key(&mut app, &mut e, VirtualKey::TAB, ShiftState::empty());
    key(&mut app, &mut e, VirtualKey::TAB, ShiftState::empty());
    assert_eq!(e.caret(), p(2, 24), "$0 ends the snippet");
    assert!(!e.in_snippet());
    // The whole acceptance is one undo step (typing afterwards is another).
    e.undo(&mut app);
    e.undo(&mut app);
    assert_eq!(e.text(), "fn f() {\n    pri\n}");
    // replace_range covers what was typed; resolve fills in details.
    let (mut app, mut e) = rust("ab");
    e.set_caret(p(0, 2), false);
    let mut it = entry("abc", 9);
    it.replace_range = Some(TextRange::on_line(0, 0, 1));
    e.show_completions(p(0, 0), vec![it]);
    e.update_completion_entry(9, Some("fn abc()".into()), Some("Docs".into()), vec![]);
    let sel = Rc::new(RefCell::new(None));
    let s2 = sel.clone();
    e.on_completion_selected
        .set(move |_, _, t: &mut usize| *s2.borrow_mut() = Some(*t));
    key(&mut app, &mut e, VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(*sel.borrow(), Some(9));
    e.accept_completion(&mut app);
    assert_eq!(e.text(), "abc");
}

// ---- inlay hints, diagnostics, geometry -----------------------------------------------

#[test]
fn inlay_hints_shift_columns_both_ways() {
    let (_, mut e) = editor(CodeLanguage::None, "let x = 1;\nlet y = 2;");
    e.measure(&RecordingCanvas::new(), &Font::default());
    e.ctl.set_bounds(0, 0, 400, 200);
    let p0 = e.pos_to_point(p(0, 5)).unwrap();
    let v = e.version();
    assert!(e.set_inlay_hints(
        v,
        vec![InlayHint {
            pos: p(0, 5),
            label: ": i32".into(),
            padding_left: false,
            padding_right: false
        }]
    ));
    // The caret at the hint's column stays before it; after it, columns move.
    assert_eq!(e.pos_to_point(p(0, 5)).unwrap(), p0);
    let p6 = e.pos_to_point(p(0, 6)).unwrap();
    assert_eq!(p6.x - p0.x, 8 * 6, "one char plus the five-cell hint");
    assert_eq!(e.point_to_pos(Point::new(p6.x + 1, 1)), p(0, 6));
    assert_eq!(e.point_to_pos(Point::new(p0.x + 1, 1)), p(0, 5));
    // Other lines are unaffected.
    let q = e.pos_to_point(p(1, 6)).unwrap();
    assert_eq!(q.x - p0.x, 8);
    e.set_show_inlay_hints(false);
    assert_eq!(e.pos_to_point(p(0, 6)).unwrap().x - p0.x, 8);
}

#[test]
fn inline_ghost_text_moves_the_rest_of_the_line() {
    let (_, mut e) = editor(CodeLanguage::None, "f(x);\ng(y);");
    e.measure(&RecordingCanvas::new(), &Font::default());
    e.ctl.set_bounds(0, 0, 400, 200);
    let p2 = e.pos_to_point(p(0, 2)).unwrap();
    // An inline completion before `x);`: the caret stays before it, the
    // rest of the line moves right by its width.
    let mut g = GhostText::at(0, 2, "a, ");
    g.color = Some(Color::GRAY);
    e.set_decorations(
        "ai",
        Decorations {
            ghost: vec![g],
            ..Default::default()
        },
    );
    assert_eq!(e.pos_to_point(p(0, 2)).unwrap(), p2);
    assert_eq!(
        e.pos_to_point(p(0, 3)).unwrap().x - p2.x,
        8 * 4,
        "three ghost cells and the x"
    );
    assert_eq!(e.point_to_pos(Point::new(p2.x + 1, 1)), p(0, 2));
    assert_eq!(
        e.pos_to_point(p(1, 3)).unwrap().x - p2.x,
        8,
        "other lines keep their columns"
    );
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 400, 200),
    };
    e.paint(&mut c, &info);
    assert!(
        c.ops
            .iter()
            .any(|o| o.starts_with("text") && o.contains("a, ")),
        "{:?}",
        c.ops
    );
    // Gone, the columns are back.
    e.clear_decorations("ai");
    assert_eq!(e.pos_to_point(p(0, 3)).unwrap().x - p2.x, 8);
}

#[test]
fn diagnostics_move_with_edits() {
    let (mut app, mut e) = editor(CodeLanguage::None, "aa bb\ncc dd");
    e.set_diagnostics(vec![
        EditorDiagnostic {
            range: TextRange::on_line(0, 3, 5),
            severity: DiagnosticSeverity::Error,
            message: "bad".into(),
            source: Some("rustc".into()),
            code: Some("E0001".into()),
            related: Vec::new(),
        },
        EditorDiagnostic {
            range: TextRange::on_line(1, 0, 2),
            severity: DiagnosticSeverity::Warning,
            message: "meh".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
    ]);
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "xx");
    assert_eq!(e.diagnostics()[0].range, TextRange::on_line(0, 5, 7));
    e.new_line(&mut app);
    assert_eq!(e.diagnostics()[0].range, TextRange::on_line(1, 3, 5));
    assert_eq!(e.diagnostics()[1].range, TextRange::on_line(2, 0, 2));
    assert_eq!(e.diagnostics_at(p(1, 4)).len(), 1);
    // Hover shows diagnostics on top of the markdown.
    e.show_hover(p(1, 4), "**fn** `x`");
    let lines = e.hover_lines();
    assert_eq!(lines[0], "bad (rustc E0001)");
    assert_eq!(lines[1], "---");
    assert_eq!(lines[2], "fn x");
    e.show_hover(p(0, 0), "");
    assert!(!e.hover_visible(), "nothing to show");
}

#[test]
fn hover_markdown_layout() {
    let (_, mut e) = rust("x");
    let md = "```rust\npub fn len(&self) -> usize\n```\n\n---\nReturns the number of elements in the vector, also referred to as its 'length'.";
    e.show_hover(p(0, 0), md);
    let l = e.hover_lines();
    assert_eq!(l[0], "pub fn len(&self) -> usize");
    assert!(l.iter().any(|x| x == "---"));
    assert!(l.iter().all(|x| x.chars().count() <= 72));
    assert!(l.last().unwrap().ends_with("'length'."));
    let h = e.hover.as_ref().unwrap();
    assert!(h.lines[0].code_block);
    assert_eq!(
        h.lines[0]
            .runs
            .iter()
            .find(|r| r.text == "fn")
            .unwrap()
            .style
            .kind,
        Some(TokenKind::Keyword)
    );
    // Signature help.
    e.show_signature("fn f(a: i32, b: u8)", Some("Docs"), Some((13, 18)), (0, 2));
    assert!(e.signature_visible());
    e.hide_signature();
    assert!(!e.signature_visible());
}

#[test]
fn painting_works_on_a_recording_canvas() {
    let src = "fn main() {\n    let v = vec![1, 2];\n}\n";
    let (mut app, mut e) = rust(src);
    e.ctl.set_bounds(0, 0, 600, 300);
    e.ctl.focused = true;
    e.set_show_minimap(true);
    let v = e.version();
    e.set_inlay_hints(
        v,
        vec![InlayHint {
            pos: p(1, 9),
            label: ": Vec<i32>".into(),
            padding_left: false,
            padding_right: false,
        }],
    );
    e.set_diagnostics(vec![EditorDiagnostic {
        range: TextRange::on_line(1, 8, 9),
        severity: DiagnosticSeverity::Warning,
        message: "unused".into(),
        source: None,
        code: None,
        related: Vec::new(),
    }]);
    e.show_completions(p(1, 4), vec![entry("let", 1)]);
    e.show_hover(p(1, 8), "hover");
    e.show_signature("fn vec()", None, None, (0, 1));
    e.set_search("v", SearchOptions::default()).unwrap();
    e.fold(0);
    e.unfold(0);
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 600, 300),
    };
    e.paint(&mut c, &info);
    let text: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
    assert!(text.iter().any(|o| o.contains("\"main\"")), "{text:?}");
    assert!(
        text.iter().any(|o| o.contains(": Vec<i32>")),
        "the hint is drawn"
    );
    assert!(
        text.iter().any(|o| o.contains("\"hover\"")),
        "the hover is drawn"
    );
    // Dark theme paints too.
    e.set_theme(EditorTheme::dark());
    let mut c = RecordingCanvas::new();
    e.paint(&mut c, &info);
    assert!(!c.ops.is_empty());
    let _ = &mut app;
}

// ---- decorations ----------------------------------------------------------------------

#[test]
fn decoration_layers_are_independent_and_follow_edits() {
    let (mut app, mut e) = editor(CodeLanguage::None, "a\nb\nc\nd");
    let red = Color::Rgb(200, 0, 0);
    e.set_decorations(
        "debug",
        Decorations {
            gutter: vec![GutterMark::new(2, GutterGlyph::Dot, red).with_tag(7)],
            backgrounds: vec![LineBackground {
                line: 1,
                color: red,
            }],
            ..Default::default()
        },
    );
    e.set_decorations(
        "git",
        Decorations {
            gutter: vec![GutterMark::new(2, GutterGlyph::Bar, Color::Rgb(0, 160, 0))],
            ghost: vec![GhostText::new(3, "you, now")],
            ..Default::default()
        },
    );
    assert_eq!(
        e.decoration_layers(),
        vec!["debug".to_string(), "git".to_string()]
    );
    assert_eq!(e.gutter_marks_at(2).len(), 2);
    assert_eq!(e.line_background(1), Some(red));
    assert_eq!(e.ghost_texts_at(3)[0].text, "you, now");
    // A new line above moves every mark down; text inserted at the start
    // of a marked line pushes its mark too.
    e.set_caret(p(0, 0), false);
    e.new_line(&mut app);
    assert_eq!(
        e.gutter_marks_at(3).len(),
        2,
        "{:?}",
        e.decorations("debug")
    );
    assert_eq!(e.line_background(2), Some(red));
    // Deleting the marked line's text keeps the mark on the line left.
    e.select(p(2, 1), p(3, 1));
    e.delete_selection(&mut app);
    assert_eq!(e.gutter_marks_at(2).len(), 2);
    // Clearing one layer leaves the other.
    e.clear_decorations("debug");
    assert!(e.decorations("debug").is_none());
    assert_eq!(e.gutter_marks_at(2).len(), 1);
    // set_text keeps decorations.
    e.set_text("x\ny\nz\nw");
    assert_eq!(e.gutter_marks_at(2).len(), 1);
}

#[test]
fn virtual_lines_take_rows_above_their_line() {
    let (_, mut e) = editor(CodeLanguage::None, "fn a() {}\nfn b() {}\nfn c() {}");
    e.measure(&RecordingCanvas::new(), &Font::default());
    e.ctl.set_bounds(0, 0, 400, 200);
    let before = e.row_count();
    e.set_decorations(
        "lens",
        Decorations {
            virtual_lines: vec![
                VirtualLine::new(1, "Run | Debug").with_tag(4),
                VirtualLine::new(1, "2 references"),
            ],
            ..Default::default()
        },
    );
    assert_eq!(e.row_count(), before + 2);
    assert_eq!(e.line_to_row(0), 0);
    assert_eq!(e.line_to_row(1), 3);
    assert_eq!(e.first_row_of(1), 1);
    assert_eq!(e.row_kind(1), RowKind::Virtual { line: 1, index: 0 });
    assert_eq!(e.row_kind(2), RowKind::Virtual { line: 1, index: 1 });
    assert_eq!(e.row_kind(3), RowKind::Line(1));
    assert_eq!(e.row_kind(4), RowKind::Line(2));
    assert_eq!(e.row_to_line(4), 2);
    // Positions and points agree with the extra rows.
    let lh = e.line_h.get();
    assert_eq!(e.pos_to_point(p(2, 0)).unwrap().y, 4 * lh);
    assert_eq!(
        e.point_to_pos(Point::new(e.geom().text.left + 1, 4 * lh + 1))
            .line,
        2
    );
    // Painted: the lens text, the ghost text.
    e.set_decorations(
        "blame",
        Decorations {
            ghost: vec![GhostText::new(0, "ghost!")],
            ..Default::default()
        },
    );
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 400, 200),
    };
    e.paint(&mut c, &info);
    let text: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
    assert!(text.iter().any(|o| o.contains("Run | Debug")), "{text:?}");
    assert!(text.iter().any(|o| o.contains("ghost!")), "{text:?}");
    // Folding the line away hides its virtual lines.
    e.set_folding_ranges(vec![(0, 1)]);
    e.fold(0);
    assert_eq!(e.row_count(), 2);
    e.unfold(0);
    e.clear_decorations("lens");
    assert_eq!(e.row_count(), before);
}

#[test]
fn gutter_and_virtual_line_clicks_reach_the_owner() {
    let mut app = App::headless();
    let f = app.create_form::<crate::forms::Form>();
    let id = app.create_control::<CodeEdit>(Some(f.id()), f.id()).id();
    let got = Rc::new(RefCell::new(Vec::new()));
    let lens = Rc::new(RefCell::new(None));
    {
        let e = app.get_mut::<CodeEdit>(id).unwrap();
        e.set_text(
            "a
b
c",
        );
        e.ctl.set_bounds(0, 0, 400, 200);
        e.set_decorations(
            "debug",
            Decorations {
                gutter: vec![
                    GutterMark::new(1, GutterGlyph::Dot, Color::Rgb(200, 0, 0)).with_tag(9),
                ],
                ..Default::default()
            },
        );
        e.set_decorations(
            "lens",
            Decorations {
                virtual_lines: vec![VirtualLine::new(2, "Run test").with_tag(5)],
                ..Default::default()
            },
        );
        let g2 = got.clone();
        e.on_gutter_click.set(move |_, _, a: &mut GutterClickArgs| {
            g2.borrow_mut().push((a.line, a.marks.clone()));
            a.handled = true;
        });
        let l2 = lens.clone();
        e.on_virtual_line_click
            .set(move |_, _, a: &mut VirtualLineClickArgs| {
                *l2.borrow_mut() = Some((a.line, a.layer.clone(), a.tag))
            });
    }
    app.with_taken_as::<CodeEdit, _>(id, |app, e| {
        e.measure_app(app);
        let lh = e.line_h.get();
        e.set_caret(p(0, 0), false);
        e.on_mouse_down(
            app,
            &MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x: 1,
                y: lh + 1,
            },
        );
        assert!(!e.has_selection(), "handled: the line is not selected");
        // Row 2 is the virtual line above line 2.
        let x = e.geom().text.left + 2;
        e.on_mouse_down(
            app,
            &MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y: 2 * lh + 1,
            },
        );
    });
    assert_eq!(*got.borrow(), vec![(1, vec![("debug".to_string(), 9)])]);
    assert_eq!(*lens.borrow(), Some((2, "lens".to_string(), 5)));
}

// ---- review fixes (EDITOR-01, EDITOR-03) ----------------------------------

// Ticket EDITOR-01.
#[test]
fn set_text_keeps_form_feed_and_unicode_separators() {
    let (mut app, mut e) = rust("");
    e.set_text("a\u{0C}b\u{2028}c\r\nd");
    assert_eq!(e.text(), "a\u{0C}b\u{2028}c\nd");
    assert_eq!(e.line_count(), 2);
    assert_eq!(e.line_len(0), 5);
    e.set_caret(p(0, 5), false);
    type_str(&mut app, &mut e, "x");
    assert_eq!(e.line_len(0), 6);
    let _ = e.line_tokens(1);
    let _ = e.line_tokens(0);
}

fn snippet_entry() -> CompletionEntry {
    let mut item = entry("if", 1);
    item.insert_text = "if ${1:c} {\r\n\t${2:body}\r\n}".into();
    item.is_snippet = true;
    item
}

// Ticket EDITOR-03.
#[test]
fn snippet_stops_follow_tab_replacement() {
    for keep_tabs in [true, false] {
        let (mut app, mut e) = rust("");
        e.set_keep_tabs(keep_tabs);
        e.set_insert_spaces(true);
        e.set_tab_width(4);
        e.show_completions(p(0, 0), vec![snippet_entry()]);
        e.set_caret(p(0, 0), false);
        key(&mut app, &mut e, VirtualKey::TAB, ShiftState::empty());
        assert_eq!(e.selected_text(), "c", "keep_tabs={keep_tabs}");
        assert!(e.snippet_move(true));
        assert_eq!(e.selected_text(), "body", "keep_tabs={keep_tabs}");
        assert_eq!(e.line_text(1), "    body");
    }
}

// Ticket EDITOR-03.
#[test]
fn insert_snippet_expands_tabs_without_keep_tabs() {
    let (mut app, mut e) = rust("");
    e.set_keep_tabs(false);
    e.set_tab_width(4);
    assert!(e.insert_snippet(&mut app, "{\n\t${1:x}\n}"));
    assert_eq!(e.text(), "{\n    x\n}");
    assert_eq!(e.selected_text(), "x");
}

// Ticket EDITOR-02.
#[test]
fn hit_testing_a_plain_line_needs_no_geometry() {
    let (_, mut e) = editor(CodeLanguage::None, "abcdefghij");
    e.measure(&RecordingCanvas::new(), &Font::default());
    e.ctl.set_bounds(0, 0, 400, 100);
    let at = e.pos_to_point(p(0, 3)).unwrap();
    assert_eq!(e.point_to_pos(at), p(0, 3));
    assert_eq!(e.col_at_x_pub(0, 1e6), 10);
    assert_eq!(e.col_at_x_pub(0, -50.0), 0);
}

// Ticket EDITOR-06.
#[test]
fn replace_all_replaces_past_the_match_cap() {
    let (mut app, mut e) = editor(CodeLanguage::None, &"a ".repeat(1_500));
    e.set_search("a", SearchOptions::default()).unwrap();
    assert!(e.search_truncated());
    assert_eq!(e.replace_all(&mut app, "b"), 1_500);
    assert!(!e.text().contains('a'));
    e.undo(&mut app);
    assert_eq!(e.text(), "a ".repeat(1_500));
}

// Ticket EDITOR-12.
#[test]
fn code_edit_steps_and_deletes_whole_grapheme_clusters() {
    let (mut app, mut e) = rust("e\u{301}x");
    e.set_caret(p(0, 0), false);
    assert_eq!(e.step_right(p(0, 0)), p(0, 2));
    assert_eq!(e.step_left(p(0, 2)), p(0, 0));
    e.delete_forward(&mut app, false);
    assert_eq!(e.text(), "x");
    let (_, e) = rust("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} a");
    assert_eq!(e.step_right(p(0, 0)), p(0, 5));
    let (mut app, mut e) = rust("\u{1F1E9}\u{1F1EA}");
    e.set_caret(p(0, 2), false);
    e.delete_back(&mut app, false);
    assert_eq!(e.text(), "");
    let (_, e) = rust("abc");
    assert_eq!(e.step_right(p(0, 1)), p(0, 2));
}

// Ticket EDITOR-13.
#[test]
fn the_caret_rectangle_is_inside_the_text_area() {
    let (_, mut e) = rust("let x = 1;\nlet y = 2;");
    e.measure(&RecordingCanvas::new(), &Font::default());
    e.ctl.set_bounds(0, 0, 400, 200);
    e.set_caret(p(1, 4), false);
    let r = e.text_input_rect().expect("the caret is visible");
    let g = e.geom();
    assert!(r.left >= g.text.left && r.right <= g.text.right + 1 && r.bottom <= g.text.bottom);
    assert!(r.height() > 0);
}

// Ticket EDITOR-14.
#[test]
fn a_timed_out_parse_is_retried_when_idle() {
    let (mut app, mut e) = rust("fn main() {}\n");
    assert!(!e.highlighting_suspended());
    let colored = |e: &CodeEdit| {
        e.line_tokens(0)
            .iter()
            .any(|t| t.kind == TokenKind::Keyword)
    };
    assert!(colored(&e));
    // One slow parse: plain for now, no retry before its time, one when due and idle.
    e.doc
        .borrow()
        .syntax
        .as_ref()
        .unwrap()
        .fail_next_parse
        .set(true);
    e.set_caret(p(0, 12), false);
    e.type_char(&mut app, ' ');
    assert!(e.highlighting_suspended());
    assert!(!colored(&e));
    e.doc.borrow_mut().last_change = Instant::now() - std::time::Duration::from_secs(1);
    e.on_idle(&mut app);
    assert!(!colored(&e), "not before retry_after");
    e.doc.borrow_mut().syntax.as_mut().unwrap().make_retry_due();
    e.on_idle(&mut app);
    assert!(colored(&e));
    assert!(!e.highlighting_suspended());
    // Three in a row: plain for good.
    e.doc
        .borrow()
        .syntax
        .as_ref()
        .unwrap()
        .fail_next_parse
        .set(true);
    e.type_char(&mut app, ' ');
    for _ in 0..2 {
        e.doc.borrow_mut().last_change = Instant::now() - std::time::Duration::from_secs(1);
        e.doc.borrow_mut().syntax.as_mut().unwrap().make_retry_due();
        e.doc
            .borrow()
            .syntax
            .as_ref()
            .unwrap()
            .fail_next_parse
            .set(true);
        e.on_idle(&mut app);
    }
    e.doc.borrow_mut().syntax.as_mut().unwrap().make_retry_due();
    e.on_idle(&mut app);
    assert!(e.highlighting_suspended());
    assert!(!colored(&e));
}

#[test]
fn a_long_replay_is_one_undo_step() {
    // FEATA-29: a replay with more steps than the undo limit keeps (2000) still undoes as one step,
    // and the edit before it stays undoable.
    use super::macros::MacroEvent;
    let (mut app, mut e) = rust("");
    e.type_char(&mut app, 'a');
    e.doc.borrow_mut().history.open = false;
    // A paste is a step of its own: 3,000 replays make 3,000 steps.
    let events = vec![MacroEvent::Paste(ClipboardPayload {
        text: "x".into(),
        kind: ClipboardKind::Selection,
    })];
    e.play_macro(&mut app, &events, 3000).unwrap();
    let n = e.text().len();
    assert!(n > 3000, "the replay pasted text: {n}");
    e.undo(&mut app);
    assert_eq!(
        e.text(),
        "a",
        "one Undo returns to the text before the replay"
    );
    e.undo(&mut app);
    assert_eq!(e.text(), "", "the earlier edit is still undoable");
}

#[test]
fn select_all_occurrences_stops_at_the_cursor_limit() {
    // EDITOR-24: 20,000 occurrences give 10,000 cursors; typing and one undo still work.
    let (mut app, mut e) = rust(&"x\n".repeat(20_000));
    e.set_caret(p(0, 0), false);
    e.set_caret(p(0, 1), true);
    e.select_all_occurrences();
    assert_eq!(e.cursor_count(), 10_000);
    assert!(e.cursor_limit_reached());
    let before = e.text();
    e.type_char(&mut app, 'y');
    assert_ne!(e.text(), before);
    e.undo(&mut app);
    assert_eq!(e.text(), before);
}

// Ticket EDITOR-18.
#[test]
fn set_text_clears_linked_ranges_and_search_scope() {
    let (_app, mut e) = rust("abc abc");
    let v = e.version();
    e.set_linked_ranges(
        v,
        vec![TextRange::on_line(0, 0, 3), TextRange::on_line(0, 4, 7)],
    );
    e.set_search_scope(Some(TextRange::on_line(0, 0, 3)));
    e.set_text("x");
    assert!(e.linked_ranges().is_empty());
    assert!(e.search_scope().is_none());
}

// Ticket EDITOR-19: apply_edits still works in a read-only editor.
#[test]
fn a_read_only_editor_refuses_undo() {
    let (mut app, mut e) = rust("abc abc");
    e.type_char(&mut app, 'q');
    e.set_read_only(true);
    let t = e.text();
    assert!(!e.can_undo());
    e.undo(&mut app);
    assert_eq!(e.text(), t);
}

// Ticket EDITOR-27: absurd nesting does not overflow the stack.
#[test]
fn deeply_nested_snippets_do_not_overflow() {
    let s = completion::parse_snippet(&"${1:".repeat(100_000));
    assert!(!s.text.is_empty());
    assert_eq!(completion::parse_snippet("${1:a${2:b}}").text, "ab");
}

// Ticket EDITOR-17.
#[test]
fn toggle_comment_ignores_non_ascii_indent() {
    let (mut app, mut e) = rust("\u{3000}// x");
    e.toggle_comment(&mut app);
    assert_eq!(e.text(), "// \u{3000}// x");
}

#[test]
fn cursor_moves_do_not_repaint_other_views() {
    let (mut app, mut a) = rust("fn a() {}\nfn b() {}\n");
    let b = CodeEdit::with_doc(a.doc());
    let stale = |b: &CodeEdit| b.d().revision() != b.seen_rev;
    assert!(!stale(&b));
    // Cursor-only commands in A: nothing B paints changed.
    a.handle_key(&mut app, VirtualKey::RIGHT, ShiftState::default());
    a.handle_key(&mut app, VirtualKey::DOWN, ShiftState::default());
    a.handle_key(&mut app, VirtualKey::END, ShiftState::default());
    a.select_all();
    a.set_caret(p(1, 2), false);
    assert!(!stale(&b), "a cursor move in another view asks no repaint");
    // A has seen its own moves.
    assert_eq!(a.seen_rev, a.d().revision());
    // A text edit does.
    a.type_char(&mut app, 'x');
    assert!(stale(&b), "an edit in another view asks a repaint");
    assert_eq!(
        a.seen_rev,
        a.d().revision(),
        "but not of the view that made it"
    );
}

#[test]
fn tab_width_reaches_a_document_another_view_changed() {
    let (_app, mut a) = rust("fn a() {}\n");
    let mut b = CodeEdit::with_doc(a.doc());
    a.set_tab_width(4);
    assert_eq!(b.d().tab_width, 4);
    // B still holds its own initial value, which differs from the document's.
    b.set_tab_width(2);
    assert_eq!(b.d().tab_width, 2);
    assert_eq!(a.d().tab_width, 2);
}

#[test]
fn html_and_css_use_javascripts_colors() {
    let (_app, e) = editor(
        CodeLanguage::Html,
        "<a href=\"x\">go</a>\n<style>\n.box a { color: #fff; width: 10px; }\n</style>\n",
    );
    assert_eq!(kind_of(&e, 0, "a href"), TokenKind::Keyword, "tag name");
    assert_eq!(
        kind_of(&e, 0, "href"),
        TokenKind::Property,
        "attribute name"
    );
    assert_eq!(kind_of(&e, 0, "x\">"), TokenKind::String, "attribute value");
    let (_app, e) = editor(
        CodeLanguage::Css,
        ".box a { color: #fff; width: 10px; }\n@media (min-width: 5em) {}\n",
    );
    assert_eq!(kind_of(&e, 0, "box"), TokenKind::Type, "class name");
    assert_eq!(kind_of(&e, 0, "a {"), TokenKind::Keyword, "selector tag");
    assert_eq!(
        kind_of(&e, 0, "color"),
        TokenKind::Property,
        "property name"
    );
    assert_eq!(kind_of(&e, 0, "#fff"), TokenKind::Number, "color value");
    assert_eq!(kind_of(&e, 0, "10"), TokenKind::Number);
    assert_eq!(kind_of(&e, 0, "px"), TokenKind::Number, "unit");
    assert_eq!(kind_of(&e, 1, "@media"), TokenKind::Keyword, "at-rule");
}
