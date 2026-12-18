use std::path::PathBuf;

use super::codes::code_info;
use super::story::*;
use crate::lsp::{CharPos, CharRange};

fn r(l1: u32, c1: u32, l2: u32, c2: u32) -> CharRange {
    CharRange::new(CharPos::new(l1, c1), CharPos::new(l2, c2))
}

fn rel(range: CharRange, message: &str) -> RelatedInput {
    RelatedInput {
        file: None,
        range,
        message: message.into(),
    }
}

fn diag(code: &str, message: &str, range: CharRange, related: Vec<RelatedInput>) -> DiagInput {
    DiagInput {
        code: Some(code.into()),
        is_error: true,
        message: message.into(),
        range,
        related,
    }
}

fn e0502(message: &str) -> DiagInput {
    diag(
        "E0502",
        message,
        r(2, 4, 2, 10),
        vec![
            rel(r(1, 12, 1, 14), "immutable borrow occurs here"),
            rel(r(3, 20, 3, 21), "immutable borrow later used here"),
        ],
    )
}

#[test]
fn table_covers_the_required_codes() {
    for c in [
        "E0373", "E0382", "E0499", "E0502", "E0503", "E0505", "E0506", "E0507", "E0596", "E0597",
    ] {
        assert!(code_info(c).is_some(), "{c}");
    }
    assert!(code_info("E0308").is_none());
}

#[test]
fn e0502_story_spans_the_first_borrow_to_its_last_use() {
    let s = build_story(&e0502(
        "cannot borrow `v` as mutable because it is also borrowed as immutable",
    ))
    .unwrap();
    assert_eq!(s.var.as_deref(), Some("v"));
    assert_eq!(s.region, Some(r(1, 12, 3, 21)));
    assert_eq!(s.conflict, r(2, 4, 2, 10));
    assert_eq!(s.points.len(), 2);
    assert!(!s.degraded);
    assert_eq!(
        s.explanation,
        "E0502: `v` is borrowed mutably and shared at the same time"
    );
    assert_eq!(
        s.tip,
        "Finish using the first borrow before the conflicting one starts."
    );
    assert_eq!(s.points[0].label, "immutable borrow occurs here");
}

#[test]
fn e0382_story_marks_the_move_without_a_region() {
    let d = diag(
        "E0382",
        "borrow of moved value: `s`",
        r(4, 8, 4, 9),
        vec![rel(r(3, 6, 3, 7), "value moved here")],
    );
    let s = build_story(&d).unwrap();
    assert_eq!(s.var.as_deref(), Some("s"));
    assert_eq!(s.region, None);
    assert_eq!(s.points.len(), 1);
    assert_eq!(s.points[0].range, r(3, 6, 3, 7));
    assert_eq!(
        s.explanation,
        "E0382: `s` was moved earlier and is used again here"
    );
}

#[test]
fn unreadable_message_degrades_to_related_highlights() {
    let s = build_story(&e0502("cannot borrow as mutable")).unwrap();
    assert!(s.degraded);
    assert_eq!(s.region, None);
    assert_eq!(s.points.len(), 2);
    assert_eq!(s.explanation, "E0502: cannot borrow as mutable");
}

#[test]
fn hint_companions_and_unknown_codes_are_not_explained() {
    let mut d = e0502("cannot borrow `v` as mutable");
    d.is_error = false;
    assert!(!explainable(&d));
    assert!(build_story(&d).is_none());
    let unknown = diag("E0308", "mismatched types `x`", r(0, 0, 0, 1), vec![]);
    assert!(build_story(&unknown).is_none());
    let mut none = e0502("cannot borrow `v` as mutable");
    none.code = None;
    assert!(build_story(&none).is_none());
}

#[test]
fn related_in_other_files_are_points_only() {
    let d = diag(
        "E0502",
        "cannot borrow `v` as mutable",
        r(2, 4, 2, 10),
        vec![RelatedInput {
            file: Some(PathBuf::from("C:\\p\\src\\lib.rs")),
            range: r(1, 0, 1, 3),
            message: "borrowed here".into(),
        }],
    );
    let s = build_story(&d).unwrap();
    assert_eq!(s.region, None);
    assert_eq!(s.points.len(), 1);
    assert!(!s.degraded);
}

#[test]
fn variable_name_reads_place_expressions_only() {
    assert_eq!(
        variable_name("cannot move `self.items`").as_deref(),
        Some("self.items")
    );
    assert_eq!(
        variable_name("cannot assign to `*x`").as_deref(),
        Some("*x")
    );
    assert_eq!(
        variable_name("cannot borrow `v[..]` as mutable").as_deref(),
        Some("v[..]")
    );
    assert_eq!(variable_name("expected `Vec<i32>`"), None);
    assert_eq!(variable_name("found `std::string::String`"), None);
    assert_eq!(
        variable_name("move occurs because `s` has type `String`").as_deref(),
        Some("s")
    );
}

#[test]
fn duplicate_related_locations_appear_once() {
    let d = diag(
        "E0499",
        "cannot borrow `v` as mutable more than once at a time",
        r(3, 0, 3, 6),
        vec![
            rel(r(1, 8, 1, 14), "first mutable borrow occurs here"),
            rel(r(1, 8, 1, 14), "first mutable borrow occurs here"),
        ],
    );
    assert_eq!(build_story(&d).unwrap().points.len(), 1);
}

#[test]
fn a_far_away_earlier_note_does_not_stretch_the_region() {
    let d = diag(
        "E0502",
        "cannot borrow `v` as mutable because it is also borrowed as immutable",
        r(82, 4, 82, 10),
        vec![
            rel(
                r(1, 10, 1, 20),
                "consider changing this parameter type in function `eat`",
            ),
            rel(r(81, 12, 81, 14), "immutable borrow occurs here"),
            rel(r(83, 20, 83, 21), "immutable borrow later used here"),
        ],
    );
    let s = build_story(&d).unwrap();
    assert_eq!(s.region, Some(r(81, 12, 83, 21)));
    assert_eq!(s.points.len(), 3);
}
