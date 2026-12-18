//! The code editor on big documents: incremental line geometry, caching and bounded work.

use super::tests::*;
use super::*;

#[test]
fn the_longest_line_follows_edits_without_measuring_the_text_again() {
    let (mut app, mut e) = editor(
        CodeLanguage::None,
        "short\nthis one is the longest line\nmid line\n",
    );
    let brute = |e: &CodeEdit| {
        (0..e.line_count())
            .map(|i| e.line_len(i))
            .max()
            .unwrap_or(0)
    };
    assert_eq!(e.longest_line(), 28);
    // Typing on a short line, on the longest, a new line break, deleting the longest line, undo.
    let steps: Vec<(TextPos, &str)> = vec![
        (p(0, 5), " grows past it, a good deal"),
        (p(1, 3), "X"),
        (p(2, 0), "a\nb\n"),
        (p(0, 0), ""),
        (p(1, 0), ""),
    ];
    for (at, text) in steps {
        e.goto(at);
        if !text.is_empty() {
            e.insert_text(&mut app, text);
        }
        assert_eq!(
            e.longest_line(),
            brute(&e),
            "after typing {text:?} at {at:?}"
        );
    }
    // Cut the longest line away: the maximum must shrink to the next one.
    e.select_all();
    e.insert_text(&mut app, "ab\ncde\n");
    assert_eq!(e.longest_line(), 3);
    e.goto(p(1, 0));
    e.insert_text(&mut app, "wide wide wide\n");
    assert_eq!(e.longest_line(), 14);
    for _ in 0..3 {
        e.undo(&mut app);
        assert_eq!(e.longest_line(), brute(&e));
    }
    e.redo(&mut app);
    assert_eq!(e.longest_line(), brute(&e));
}

#[test]
fn a_minified_one_line_document_is_plain_text() {
    let code = "fn a(){let x=1;}".repeat(20_000);
    assert!(code.len() > 256 * 1024 && !code.contains('\n'));
    let (_, e) = editor(CodeLanguage::Rust, &code);
    assert!(
        e.doc.borrow().syntax.as_ref().is_some_and(|s| s.is_plain()),
        "too long a line to color"
    );
    assert!(e.doc.borrow().syntax.as_ref().unwrap().tree().is_none());
    // The same code in lines of normal length is colored.  (A smaller document: the full one takes most of the
    // one-second parse budget in a debug build, so under load it would fall back to plain text on time.)
    let (_, e) = editor(CodeLanguage::Rust, &"fn a(){let x=1;}\n".repeat(2_000));
    assert!(
        e.doc
            .borrow()
            .syntax
            .as_ref()
            .is_some_and(|s| !s.is_plain() && s.tree().is_some())
    );
}

#[test]
fn enter_indents_after_ocaml_block_openers() {
    for (text, why) in [
        ("let f x =\n", "a binding's `=`"),
        ("type t =\n", "a type's `=`"),
        ("  | A -> \n", "a match arm's `->`"),
        ("let g () = (* note *)\n", "a trailing comment is not code"),
        ("module M = struct\n", "`struct`"),
        ("  if c then\n", "`then`"),
        ("let h = begin\n", "`begin`"),
    ] {
        let (mut app, mut e) = editor(CodeLanguage::OCaml, text);
        let end = text.trim_end_matches('\n').chars().count();
        e.set_caret(p(0, end), false);
        e.new_line(&mut app);
        let base: usize = text.chars().take_while(|c| *c == ' ').count();
        assert_eq!(e.line_text(1), " ".repeat(base + 4), "after {why}");
    }
    // A plain expression keeps the indent; `match ... with` does not indent (its arms line up with `match`).
    for text in ["let x = 1 in\n", "  match v with\n", "let y = f a b\n"] {
        let (mut app, mut e) = editor(CodeLanguage::OCaml, text);
        e.set_caret(p(0, text.trim_end_matches('\n').chars().count()), false);
        e.new_line(&mut app);
        let base = text.chars().take_while(|c| *c == ' ').count();
        assert_eq!(e.line_text(1), " ".repeat(base), "after `{}`", text.trim());
    }
}

#[test]
fn enter_indents_after_nim_block_openers() {
    // The first line after a block opener indents, nested ones grow from the line's own indent.
    for (text, why) in [
        ("proc f() =\n", "a procedure's `=`"),
        (
            "proc f(x: int): int = # note\n",
            "a trailing comment is not code",
        ),
        ("  proc g() =\n", "a nested procedure"),
        ("if x:\n", "`if`'s colon"),
        ("  else:\n", "`else`"),
        ("type Point = object\n", "`object`"),
        ("type Node = ref object\n", "`ref object`"),
        ("  Color = enum\n", "`enum`"),
        ("type\n", "a bare `type`"),
        ("var\n", "a bare `var`"),
    ] {
        let (mut app, mut e) = editor(CodeLanguage::Nim, text);
        e.set_caret(p(0, text.trim_end_matches('\n').chars().count()), false);
        e.new_line(&mut app);
        let base = text.chars().take_while(|c| *c == ' ').count();
        assert_eq!(e.line_text(1), " ".repeat(base + 4), "after {why}");
    }
    // Operators that end in `=`, a plain statement and a colon inside a string keep the indent.
    for text in [
        "x = 1\n",
        "  if a ==\n",
        "  n +=\n",
        "  y <=\n",
        "echo \"a:\"\n",
        "  let s = f(x)\n",
    ] {
        let (mut app, mut e) = editor(CodeLanguage::Nim, text);
        e.set_caret(p(0, text.trim_end_matches('\n').chars().count()), false);
        e.new_line(&mut app);
        let base = text.chars().take_while(|c| *c == ' ').count();
        assert_eq!(e.line_text(1), " ".repeat(base), "after `{}`", text.trim());
    }
}

#[test]
fn enter_indents_after_a_colon_and_steps_out_after_return() {
    // A colon opens a block (a trailing comment does not hide it; a colon in a string is no colon).
    let (mut app, mut e) = editor(CodeLanguage::Python, "def f(x):  # go\n");
    e.set_caret(p(0, 15), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(1), "    ", "after `def f(x):  # go`");
    let (mut app, mut e) = editor(CodeLanguage::Python, "x = \"a:\"\n");
    e.set_caret(p(0, 8), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(1), "", "a colon inside a string opens no block");
    // Nested: the indent grows from the line's own.
    let (mut app, mut e) = editor(CodeLanguage::Python, "def f():\n    if x:\n");
    e.set_caret(p(1, 9), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(2), "        ");
    // `return` steps out one level; a plain statement keeps the indent.
    let (mut app, mut e) = editor(CodeLanguage::Python, "def f():\n    return 1\n");
    e.set_caret(p(1, 12), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(2), "");
    let (mut app, mut e) = editor(CodeLanguage::Python, "def f():\n    y = 2\n");
    e.set_caret(p(1, 9), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(2), "    ");
    // A Craw form's object line opens a block.
    let (mut app, mut e) = editor(CodeLanguage::Python, "object MainForm: Form\n");
    e.set_caret(p(0, 21), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(1), "    ");
    // Other languages are unchanged.
    let (mut app, mut e) = editor(CodeLanguage::Rust, "x:\n");
    e.set_caret(p(0, 2), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(1), "");
}

#[test]
fn enter_indents_haskell_blocks_and_keeps_the_layout() {
    for (src, col) in [
        ("main = do\n", 9),
        ("f x = case x of\n", 15),
        ("class A a where\n", 15),
        ("g = let\n", 7),
        ("h x =\n", 5),
        ("k = \\y -> -- go\n", 15),
    ] {
        let (mut app, mut e) = editor(CodeLanguage::Haskell, src);
        e.set_caret(p(0, col), false);
        e.new_line(&mut app);
        assert_eq!(e.line_text(1), "    ", "after `{}`", src.trim());
    }
    // A statement keeps the indentation of the line above (the layout rule); an operator does not open a block.
    let (mut app, mut e) = editor(CodeLanguage::Haskell, "main = do\n  print 1\n");
    e.set_caret(p(1, 9), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(2), "  ");
    let (mut app, mut e) = editor(CodeLanguage::Haskell, "x = a ==\n");
    e.set_caret(p(0, 8), false);
    e.new_line(&mut app);
    assert_eq!(e.line_text(1), "");
}
