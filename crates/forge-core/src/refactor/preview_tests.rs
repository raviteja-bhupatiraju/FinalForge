//! The preview tree of hunks (`preview`).

use super::plan::{Change, Plan};
use super::preview::{Preview, RowKind};
use super::test_support::te;
use super::textpos::EditError;
use super::txn::{self, MemBuffers};
use super::txn_tests::three_file_plan;
use crate::lsp::Encoding;
use std::path::{Path, PathBuf};
#[test]
fn hunks_toggle_and_the_accepted_plan_has_only_those() {
    let (plan, b) = three_file_plan();
    let mut pv = Preview::new(&plan, &b, Encoding::Utf16).unwrap();
    assert_eq!(pv.counts(), (3, 3));
    pv.toggle_file(1);
    assert_eq!(pv.counts(), (2, 3));
    let rows = pv.rows(Some(Path::new("/w")));
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0].text, "a.rs  (1)");
    assert_eq!(rows[2].checked, Some(false));
    let mut accepted = pv.accepted_plan();
    assert_eq!(accepted.edited_files().len(), 2);
    let mut m = b.clone();
    txn::apply(&accepted, &mut m, Encoding::Utf16).unwrap();
    assert_eq!(m.files[Path::new("/w/b.rs")], "b");
    assert_eq!(m.files[Path::new("/w/c.rs")], "C");
    accepted = pv.accepted_plan();
    assert_eq!(accepted.edit_count(), 2);
}

#[test]
fn a_file_with_some_hunks_is_partially_checked() {
    let mut plan = Plan::edit(
        "x",
        Path::new("/w/a.rs"),
        vec![te(0, 0, 0, 1, "x"), te(1, 0, 1, 1, "y")],
    );
    plan = plan.merged();
    let b = MemBuffers::with(&[("/w/a.rs", "a\nb\n")]);
    let mut pv = Preview::new(&plan, &b, Encoding::Utf16).unwrap();
    pv.toggle_hunk(0, 1);
    let rows = pv.rows(None);
    assert_eq!(rows[0].checked, None);
    assert_eq!(rows[0].kind, RowKind::File(0));
    assert_eq!(rows[1].kind, RowKind::Hunk(0, 0));
    assert!(pv.diff(0, 0).contains("- a") && pv.diff(0, 0).contains("+ x"));
    let a = pv.accepted_plan();
    assert_eq!(a.edit_count(), 1);
    pv.set_all(false);
    assert!(!pv.any_accepted());
    assert!(pv.accepted_plan().is_empty());
}

#[test]
fn rejecting_a_create_drops_the_edits_of_the_new_file() {
    let mut plan = Plan::new("x");
    plan.changes.push(Change::Create {
        path: PathBuf::from("/w/n.rs"),
        overwrite: false,
        ignore_if_exists: false,
    });
    plan.changes.push(Change::Edit(super::plan::FileEdit {
        path: PathBuf::from("/w/n.rs"),
        version: None,
        edits: vec![te(0, 0, 0, 0, "fn main() {}")],
    }));
    let b = MemBuffers::default();
    let mut pv = Preview::new(&plan, &b, Encoding::Utf16).unwrap();
    pv.set_op(0, false);
    let a = pv.accepted_plan();
    assert!(a.changes.is_empty());
    assert_eq!(pv.notes.len(), 1);
}

#[test]
fn a_preview_of_overlapping_edits_is_an_error() {
    let plan = Plan::edit(
        "x",
        Path::new("/w/a.rs"),
        vec![te(0, 0, 0, 2, "x"), te(0, 1, 0, 3, "y")],
    );
    let b = MemBuffers::with(&[("/w/a.rs", "abcd")]);
    assert!(matches!(
        Preview::new(&plan, &b, Encoding::Utf16),
        Err(EditError::Overlap { .. })
    ));
}
