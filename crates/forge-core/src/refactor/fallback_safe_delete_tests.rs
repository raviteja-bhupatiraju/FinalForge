//! Safe delete and converting results back to the LSP encodings (`fallback`).

use super::fallback::{self, SafeDelete};
use super::test_support::{pos, uri};
use super::textpos;
use crate::lsp::Encoding;
use lsp_types as lt;
fn range(l1: u32, c1: u32, l2: u32, c2: u32) -> lt::Range {
    lt::Range {
        start: pos(l1, c1),
        end: pos(l2, c2),
    }
}
fn loc(f: &str, r: lt::Range) -> lt::Location {
    lt::Location {
        uri: uri(f),
        range: r,
    }
}

#[test]
fn safe_delete_removes_an_unused_declaration_with_its_lines() {
    let src = "fn keep() {}\n\nfn unused() {\n    keep();\n}\n\nfn other() {}\n";
    let decl = range(2, 0, 4, 1);
    let refs = [loc("/w/a.rs", range(2, 3, 2, 9))];
    let r = fallback::safe_delete(src, &uri("/w/a.rs"), decl, &refs, Encoding::Utf16).unwrap();
    let SafeDelete::Delete(e) = r else {
        panic!("{r:?}")
    };
    let out = textpos::apply_edits(src, &[e], Encoding::Utf16).unwrap();
    assert_eq!(out, "fn keep() {}\n\n\nfn other() {}\n");
}

#[test]
fn safe_delete_is_blocked_by_a_use_elsewhere() {
    let src = "fn unused() {}\n";
    let refs = [
        loc("/w/a.rs", range(0, 3, 0, 9)),
        loc("/w/b.rs", range(4, 4, 4, 10)),
        loc("/w/a.rs", range(0, 3, 0, 9)),
    ];
    let r = fallback::safe_delete(
        src,
        &uri("/w/a.rs"),
        range(0, 0, 0, 14),
        &refs,
        Encoding::Utf16,
    )
    .unwrap();
    assert!(matches!(r, SafeDelete::Blocked(v) if v.len() == 1));
}

#[test]
fn safe_delete_distrusts_references_that_miss_the_declaration() {
    assert!(
        fallback::safe_delete(
            "fn a() {}\n",
            &uri("/w/a.rs"),
            range(0, 0, 0, 9),
            &[],
            Encoding::Utf16
        )
        .is_err()
    );
    // A use in another file only: the server did not find the declaration.
    assert!(
        fallback::safe_delete(
            "fn a() {}\n",
            &uri("/w/a.rs"),
            range(0, 0, 0, 9),
            &[loc("/w/b.rs", range(0, 0, 0, 1))],
            Encoding::Utf16
        )
        .is_err()
    );
}

#[test]
fn to_lsp_round_trips_through_the_encodings() {
    let src = "é😀 a(1+2);\n";
    let at = src.find("1+2").unwrap();
    let e = fallback::to_lsp(
        src,
        &[textpos::ByteEdit {
            start: at,
            end: at + 3,
            text: "n".into(),
            index: 0,
        }],
        Encoding::Utf16,
    );
    assert_eq!(e[0].range.start, pos(0, 6));
    assert_eq!(
        textpos::apply_edits(src, &e, Encoding::Utf16).unwrap(),
        "é😀 a(n);\n"
    );
}
