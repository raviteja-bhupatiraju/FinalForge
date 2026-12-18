use std::collections::HashSet;

use super::facts::*;
use super::ownership::*;
use crate::lsp::{CharPos, DecodedToken, DecodedTokens};

/// The position (line, char column) of the `nth` occurrence of `needle`.
fn at(text: &str, needle: &str, nth: usize) -> CharPos {
    let byte = text.match_indices(needle).nth(nth).expect("the needle").0;
    let before = &text[..byte];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() as u32;
    CharPos::new(line, col)
}

fn analyzed(text: &str, caret: CharPos, facts: &TypeFacts) -> FnOwnership {
    match analyze_function(text, caret, facts, Limits::default()) {
        Outcome::Analyzed(f) => f,
        other => panic!("{other:?}"),
    }
}

fn named<'a>(f: &'a FnOwnership, name: &str) -> &'a BindingView {
    f.bindings
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no binding {name}"))
}

#[test]
fn let_and_parameters_are_bindings_with_their_uses() {
    let text = "fn f(a: i32) { let b = a + 1; let (c, mut d) = (b, 2); d += c; }";
    let f = analyzed(text, at(text, "let b", 0), &TypeFacts::default());
    let names: Vec<&str> = f.bindings.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    assert_eq!(named(&f, "b").uses.len(), 1);
    assert_eq!(named(&f, "a").uses.len(), 1);
    assert_eq!(named(&f, "d").uses.len(), 1);
}

#[test]
fn shadowed_binding_is_a_separate_variable() {
    let text =
        "fn f() { let x = 1; let y = x; let x = String::new(); drop(x); let z = |x: i32| x; }";
    let caret = at(text, "x", 2);
    let f = analyzed(text, caret, &TypeFacts::default());
    let b = binding_at(&f, caret).expect("the second x");
    assert_eq!(b.uses.len(), 1);
    assert_eq!(b.uses[0].start, at(text, "x); let z", 0));
    let first = binding_at(&f, at(text, "x", 0)).unwrap();
    assert_eq!(first.uses.len(), 1);
    assert_eq!(first.uses[0].start, at(text, "x; let x", 0));
}

#[test]
fn fields_paths_and_method_names_are_not_uses() {
    let text = "fn f(s: S) { let x = 1; s.x; x::y(); s.x(); }";
    let f = analyzed(text, at(text, "let x", 0), &TypeFacts::default());
    assert!(named(&f, "x").uses.is_empty());
    assert_eq!(named(&f, "s").uses.len(), 2);
}

#[test]
fn copyness_follows_the_rules() {
    let none = HashSet::new();
    for t in [
        "i32",
        "&str",
        "(u8, bool)",
        "[char; 3]",
        "&T",
        "()",
        "*const u8",
        "f64",
    ] {
        assert_eq!(copyness(t, &none), Copyness::Copy, "{t}");
    }
    for t in ["&mut T", "String", "Vec<u8>", "(u8, String)"] {
        assert_eq!(copyness(t, &none), Copyness::NotCopy, "{t}");
    }
    assert_eq!(copyness("", &none), Copyness::Unknown);
    let local: HashSet<String> = ["Point".to_string()].into();
    assert_eq!(copyness("Point", &local), Copyness::Copy);
    let text = "#[derive(Clone, Copy)]\nstruct Point { x: i32 }\nfn f(p: Point) { let q = p; }";
    let f = analyzed(text, at(text, "let q", 0), &TypeFacts::default());
    assert_eq!(named(&f, "p").copy, Copyness::Copy);
}

#[test]
fn type_hints_and_literals_decide_copy() {
    let text = "fn f() { let a = 1; let s = make(); let u = make(); }";
    let s_end = {
        let p = at(text, "s =", 0);
        CharPos::new(p.line, p.col + 1)
    };
    let facts = TypeFacts {
        tokens: Vec::new(),
        type_hints: vec![(s_end, ": String".into())],
    };
    let f = analyzed(text, at(text, "let a", 0), &facts);
    assert_eq!(named(&f, "a").copy, Copyness::Copy);
    assert_eq!(named(&f, "s").copy, Copyness::NotCopy);
    assert_eq!(named(&f, "u").copy, Copyness::Unknown);
}

#[test]
fn live_range_runs_to_the_last_use_and_over_loops() {
    let text = "fn f() { let v = vec![1]; loop { if v.is_empty() { break; } } let w = 2; }";
    let f = analyzed(text, at(text, "let v", 0), &TypeFacts::default());
    let v = named(&f, "v");
    let live: Vec<&OwnMark> = v.marks.iter().filter(|m| m.kind == OwnKind::Live).collect();
    assert_eq!(live.len(), 1);
    let loop_end = {
        let p = at(text, "} let w", 0);
        CharPos::new(p.line, p.col + 1)
    };
    assert_eq!(live[0].range.end, loop_end);
    assert!(live[0].note.contains("`v` is live here"));
}

#[test]
fn too_large_files_and_functions_are_skipped() {
    let text = "struct S;\nfn f() {\n    let a = 1;\n    let b = a;\n}\n";
    let small = Limits {
        max_fn_lines: 3,
        max_file_bytes: 512 * 1024,
    };
    assert_eq!(
        analyze_function(text, at(text, "let a", 0), &TypeFacts::default(), small),
        Outcome::TooLarge {
            what: "function",
            size: 4,
            limit: 3
        }
    );
    let tiny = Limits {
        max_fn_lines: 300,
        max_file_bytes: 10,
    };
    assert!(matches!(
        analyze_function(text, at(text, "let a", 0), &TypeFacts::default(), tiny),
        Outcome::TooLarge {
            what: "file",
            limit: 10,
            ..
        }
    ));
    assert_eq!(
        analyze_function(
            text,
            at(text, "struct", 0),
            &TypeFacts::default(),
            Limits::default()
        ),
        Outcome::NotInFunction
    );
}

#[test]
fn marks_use_char_columns_after_non_ascii_and_tabs() {
    let text = "fn f() {\n\tlet s = \"héllo\"; let x = 1;\n\tlet y = x;\n}";
    let f = analyzed(text, at(text, "let x", 0), &TypeFacts::default());
    let x = named(&f, "x");
    let want = at(text, "x = 1", 0);
    assert_eq!(x.decl.start, want);
    assert_eq!(x.uses[0].start, at(text, "x;\n}", 0));
}

#[test]
fn type_facts_keep_only_modified_tokens() {
    let legend = lsp_types::SemanticTokensLegend {
        token_types: vec!["variable".into()],
        token_modifiers: ["static", "reference", "mutable", "consuming"]
            .map(Into::into)
            .to_vec(),
    };
    let tok = |line, start_col, len, modifiers| DecodedToken {
        line,
        start_col,
        len,
        token_type: 0,
        modifiers,
    };
    let facts = TypeFacts::from_tokens(&DecodedTokens {
        tokens: vec![
            tok(0, 0, 3, 0b0001),
            tok(0, 4, 3, 0b0100),
            tok(1, 0, 4, 0b1000),
            tok(2, 2, 1, 0b0010),
        ],
        legend: std::sync::Arc::new(legend),
    });
    assert_eq!(facts.tokens.len(), 3);
    assert_eq!(facts.flags_at(CharPos::new(0, 5)), FACT_MUTABLE);
    assert_eq!(facts.flags_at(CharPos::new(1, 3)), FACT_CONSUMING);
    assert_eq!(facts.flags_at(CharPos::new(2, 2)), FACT_REFERENCE);
    assert_eq!(facts.flags_at(CharPos::new(0, 1)), 0);
}

// ---- Task 9: moves, borrows, possible conflicts ----------------------------------------------------------------

fn kinds_at(b: &BindingView, kind: OwnKind) -> Vec<&OwnMark> {
    b.marks.iter().filter(|m| m.kind == kind).collect()
}

fn hint_after(text: &str, needle: &str, ty: &str) -> (CharPos, String) {
    let p = at(text, needle, 0);
    (CharPos::new(p.line, p.col + 1), format!(": {ty}"))
}

fn token(text: &str, needle: &str, flags: u8) -> TokenFact {
    TokenFact {
        pos: at(text, needle, 0),
        len: needle.chars().count() as u32,
        flags,
    }
}

#[test]
fn use_after_move_is_a_possible_conflict() {
    let text = "fn f() { let s = String::new(); let t = s; println!(\"{}\", s); }";
    let facts = TypeFacts {
        tokens: Vec::new(),
        type_hints: vec![hint_after(text, "s =", "String")],
    };
    let f = analyzed(text, at(text, "let s", 0), &facts);
    let s = named(&f, "s");
    let moved = kinds_at(s, OwnKind::Moved);
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].range.start, at(text, "s; println", 0));
    assert_eq!(moved[0].note, "`s` moved here");
    let conflict = kinds_at(s, OwnKind::PossibleConflict);
    assert_eq!(conflict.len(), 1);
    assert_eq!(conflict[0].range.start, at(text, "s); }", 0));
    assert!(
        conflict[0].note.starts_with("possible use after move"),
        "{}",
        conflict[0].note
    );
}

#[test]
fn copy_values_are_not_moved() {
    let text = "fn f() { let a = 1; let b = a; let c = a; }";
    let f = analyzed(text, at(text, "let a", 0), &TypeFacts::default());
    let a = named(&f, "a");
    assert!(kinds_at(a, OwnKind::Moved).is_empty());
    assert!(kinds_at(a, OwnKind::PossibleConflict).is_empty());
}

#[test]
fn reassignment_ends_the_moved_state() {
    let text = "fn f() { let mut s = String::new(); drop(s); s = String::new(); s.len(); }";
    let f = analyzed(text, at(text, "let mut s", 0), &TypeFacts::default());
    let s = named(&f, "s");
    assert_eq!(kinds_at(s, OwnKind::Moved).len(), 1);
    assert!(
        kinds_at(s, OwnKind::Moved)[0]
            .note
            .ends_with("(its type is not known to be Copy)")
    );
    assert!(kinds_at(s, OwnKind::PossibleConflict).is_empty());
}

#[test]
fn move_in_a_loop_is_flagged() {
    let text = "fn f() { let s = String::new(); for _ in 0..2 { drop(s); } }";
    let f = analyzed(text, at(text, "let s", 0), &TypeFacts::default());
    let s = named(&f, "s");
    let c = kinds_at(s, OwnKind::PossibleConflict);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].range.start, at(text, "s); }", 0));
    assert_eq!(
        c[0].note,
        "possible move in an earlier iteration of the loop"
    );
}

#[test]
fn a_bound_borrow_lasts_to_the_references_last_use() {
    let text = "fn f() { let mut v = vec![1]; let r = &v; v.push(2); println!(\"{r:?}\"); }";
    let facts = TypeFacts {
        tokens: vec![token(text, "push", FACT_MUTABLE)],
        type_hints: Vec::new(),
    };
    let f = analyzed(text, at(text, "let mut v", 0), &facts);
    let v = named(&f, "v");
    let shared = kinds_at(v, OwnKind::BorrowShared);
    assert_eq!(shared.len(), 1);
    let r_in_string = at(text, "r:?", 0);
    assert_eq!(
        shared[0].range.end,
        CharPos::new(r_in_string.line, r_in_string.col + 1)
    );
    let c = kinds_at(v, OwnKind::PossibleConflict);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].range.start, at(text, "v.push", 0));
    assert!(
        c[0].note
            .contains("is changed or moved while it is borrowed")
    );
}

#[test]
fn mutable_borrow_conflicts_with_any_other_use() {
    let text = "fn f() { let mut x = 1; let m = &mut x; let y = x; *m = 2; }";
    let f = analyzed(text, at(text, "let mut x", 0), &TypeFacts::default());
    let x = named(&f, "x");
    assert_eq!(kinds_at(x, OwnKind::BorrowMut).len(), 1);
    let c = kinds_at(x, OwnKind::PossibleConflict);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].range.start, at(text, "x; *m", 0));
    assert!(c[0].note.contains("is used while it is borrowed mutably"));
}

#[test]
fn temporary_borrows_end_with_their_statement() {
    let text = "fn f() { let mut v = vec![1]; g(&v); v.push(1); }";
    let facts = TypeFacts {
        tokens: vec![token(text, "push", FACT_MUTABLE)],
        type_hints: Vec::new(),
    };
    let f = analyzed(text, at(text, "let mut v", 0), &facts);
    let v = named(&f, "v");
    assert_eq!(kinds_at(v, OwnKind::BorrowShared).len(), 1);
    assert!(kinds_at(v, OwnKind::PossibleConflict).is_empty());
}

#[test]
fn consuming_method_is_a_move() {
    let text = "fn f() { let v = vec![1]; for x in v.into_iter() {} }";
    let facts = TypeFacts {
        tokens: vec![token(text, "into_iter", FACT_CONSUMING)],
        type_hints: Vec::new(),
    };
    let f = analyzed(text, at(text, "let v", 0), &facts);
    let moved = kinds_at(named(&f, "v"), OwnKind::Moved);
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].range.start, at(text, "v.into_iter", 0));
}

#[test]
fn uses_inside_macros_and_format_strings_count() {
    let text = "fn f() { let x = 1; println!(\"{x}\"); let v = vec![x]; }";
    let f = analyzed(text, at(text, "let x", 0), &TypeFacts::default());
    let x = named(&f, "x");
    assert_eq!(x.uses.len(), 2);
    assert!(x.uses.iter().any(|u| u.start == at(text, "x}", 0)));
    assert!(x.uses.iter().any(|u| u.start == at(text, "x]", 0)));
}

// ---- Final review fixes -------------------------------------------------------------------------------------------

fn conflicts(text: &str, name: &str, facts: &TypeFacts) -> Vec<OwnMark> {
    let f = analyzed(text, at(text, name, 0), facts);
    kinds_at(named(&f, name), OwnKind::PossibleConflict)
        .into_iter()
        .cloned()
        .collect()
}

#[test]
fn a_borrow_in_a_loop_or_if_head_ends_with_the_head() {
    let text = "fn f() { let mut stack = vec![1]; while let Some(n) = stack.pop() { stack.push(n - 1); } let z = 1; }";
    let facts = TypeFacts {
        tokens: vec![
            token(text, "pop", FACT_MUTABLE),
            token(text, "push", FACT_MUTABLE),
        ],
        type_hints: Vec::new(),
    };
    assert_eq!(conflicts(text, "stack", &facts), []);
    let text = "fn f() { let mut x = vec![1]; if g(&mut x) { x.len(); } let z = 1; }";
    assert_eq!(conflicts(text, "x", &TypeFacts::default()), []);
    let text = "fn f() { let mut x = vec![1]; match g(&mut x) { _ => x.len() }; }";
    assert_eq!(conflicts(text, "x", &TypeFacts::default()), []);
}

#[test]
fn two_phase_borrows_allow_reads_in_the_arguments() {
    let text = "fn f() { let mut v = vec![1]; v.push(v.len()); let mut buf = String::new(); buf.truncate(buf.len() - 1); }";
    let facts = TypeFacts {
        tokens: vec![
            token(text, "push", FACT_MUTABLE),
            token(text, "truncate", FACT_MUTABLE),
        ],
        type_hints: Vec::new(),
    };
    assert_eq!(conflicts(text, "v", &facts), []);
    assert_eq!(conflicts(text, "buf", &facts), []);
    let text = "fn f() { let mut v = vec![1]; v.push(1); v.len(); }";
    let facts = TypeFacts {
        tokens: vec![token(text, "push", FACT_MUTABLE)],
        type_hints: Vec::new(),
    };
    assert_eq!(conflicts(text, "v", &facts), []);
}

#[test]
fn mut_reference_arguments_are_reborrowed_not_moved() {
    let text = "fn f(buf: &mut String) { fill(buf); fill(buf); }";
    let f = analyzed(text, at(text, "buf", 0), &TypeFacts::default());
    let buf = named(&f, "buf");
    assert!(kinds_at(buf, OwnKind::Moved).is_empty(), "{:?}", buf.marks);
    assert!(
        kinds_at(buf, OwnKind::PossibleConflict).is_empty(),
        "{:?}",
        buf.marks
    );
    let text = "fn g(m: &mut Vec<u8>) { let n = m; m.len(); }";
    let f = analyzed(text, at(text, "m:", 0), &TypeFacts::default());
    assert_eq!(kinds_at(named(&f, "m"), OwnKind::Moved).len(), 1);
}

#[test]
fn only_known_owning_types_are_not_copy() {
    let none = HashSet::new();
    for t in [
        "Duration",
        "Instant",
        "Ordering",
        "Point",
        "T",
        "std::time::Duration",
    ] {
        assert_eq!(copyness(t, &none), Copyness::Unknown, "{t}");
    }
    for t in ["Option<usize>", "Option<(u8, char)>"] {
        assert_eq!(copyness(t, &none), Copyness::Copy, "{t}");
    }
    for t in [
        "std::string::String",
        "HashMap<u8, u8>",
        "Box<u8>",
        "Rc<u8>",
        "PathBuf",
        "Option<String>",
    ] {
        assert_eq!(copyness(t, &none), Copyness::NotCopy, "{t}");
    }
    let text = "fn f(p: Point) { let q = p; }";
    let f = analyzed(text, at(text, "p:", 0), &TypeFacts::default());
    let moved = kinds_at(named(&f, "p"), OwnKind::Moved);
    assert!(
        moved[0]
            .note
            .ends_with("(its type is not known to be Copy)"),
        "{}",
        moved[0].note
    );
}

#[test]
fn exclusive_branches_and_early_returns_are_not_use_after_move() {
    let hinted = |text: &str| TypeFacts {
        tokens: Vec::new(),
        type_hints: vec![hint_after(text, "s =", "String")],
    };
    for text in [
        "fn f(c: bool) { let s = String::new(); if c { return s; } s.len(); }",
        "fn f(k: K) { let s = String::new(); match k { K::A => eat(s), K::B => eat(s) } }",
        "fn f(c: bool) { let s = String::new(); if c { eat(s) } else if c { eat(s) } else { eat(s) } }",
        "fn f() { let s = String::new(); for x in 0..3 { if x == 1 { return s; } } }",
        "fn f() { let s = String::new(); loop { if g() { eat(s); break; } } }",
    ] {
        assert_eq!(conflicts(text, "s", &hinted(text)), [], "{text}");
    }
    for text in [
        "fn f(c: bool) { let s = String::new(); if c { eat(s); } s.len(); }",
        "fn f() { let s = String::new(); loop { eat(s); break; } s.len(); }",
    ] {
        assert_eq!(conflicts(text, "s", &hinted(text)).len(), 1, "{text}");
    }
}
