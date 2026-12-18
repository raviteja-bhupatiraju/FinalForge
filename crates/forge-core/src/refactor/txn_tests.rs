//! Plans from workspace edits and applying them as one undoable step (`plan`, `txn`).

use super::plan::{Change, Plan, Source, Step};
use super::test_support::{p, te, uri};
use super::textpos::EditError;
use super::txn::*;
use super::txn::{self, Applied, MemBuffers, TxnError};
use crate::lsp::Encoding;
use lsp_types as lt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
// `Uri` has a lazily filled cache inside, not a key that changes.
#[allow(clippy::mutable_key_type)]
fn ws_edit(files: &[(&str, Vec<lt::TextEdit>)]) -> lt::WorkspaceEdit {
    let mut changes = HashMap::new();
    for (f, e) in files {
        changes.insert(uri(f), e.clone());
    }
    lt::WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    }
}

#[test]
fn plan_from_changes_lists_files_in_path_order() {
    let plan = Plan::from_workspace_edit(
        "t",
        &ws_edit(&[
            ("/w/b.rs", vec![te(0, 0, 0, 1, "B")]),
            ("/w/a.rs", vec![te(0, 0, 0, 1, "A")]),
        ]),
    );
    let names: Vec<_> = plan
        .edited_files()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, ["a.rs", "b.rs"]);
    assert_eq!(plan.edit_count(), 2);
}

#[test]
fn document_changes_win_and_carry_versions_and_operations() {
    let doc = |f: &str, v: Option<i32>, e: Vec<lt::TextEdit>| {
        lt::DocumentChangeOperation::Edit(lt::TextDocumentEdit {
            text_document: lt::OptionalVersionedTextDocumentIdentifier {
                uri: uri(f),
                version: v,
            },
            edits: e.into_iter().map(lt::OneOf::Left).collect(),
        })
    };
    let edit = lt::WorkspaceEdit {
        changes: Some(HashMap::from([(
            uri("/w/ignored.rs"),
            vec![te(0, 0, 0, 0, "no")],
        )])),
        document_changes: Some(lt::DocumentChanges::Operations(vec![
            doc("/w/a.rs", Some(3), vec![te(0, 0, 0, 1, "A")]),
            lt::DocumentChangeOperation::Op(lt::ResourceOp::Rename(lt::RenameFile {
                old_uri: uri("/w/a.rs"),
                new_uri: uri("/w/c.rs"),
                options: None,
                annotation_id: None,
            })),
            doc("/w/c.rs", None, vec![te(0, 1, 0, 2, "C")]),
        ])),
        change_annotations: None,
    };
    let plan = Plan::from_workspace_edit("t", &edit);
    assert_eq!(
        plan.changes.len(),
        3,
        "an edit after a rename of the file is not merged into the first"
    );
    assert!(plan.has_file_ops());
    assert!(
        !plan
            .edited_files()
            .iter()
            .any(|f| f.ends_with("ignored.rs"))
    );
    // Paths in MemBuffers are as uri_to_path makes them.
    let mut b = MemBuffers {
        files: HashMap::from([(p("/w/a.rs"), "ab".to_string())]),
        ..Default::default()
    };
    let done = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap();
    assert_eq!(done.steps.len(), 3);
    assert_eq!(b.files.get(&p("/w/c.rs")).map(String::as_str), Some("AC"));
    assert!(!b.files.contains_key(&p("/w/a.rs")));
}

#[test]
fn edits_of_one_file_in_two_entries_merge() {
    let mut plan = Plan::edit("t", Path::new("/w/a.rs"), vec![te(0, 0, 0, 1, "A")]);
    plan.changes.push(Change::Edit(super::plan::FileEdit {
        path: PathBuf::from("/w/a.rs"),
        version: Some(2),
        edits: vec![te(0, 2, 0, 3, "C")],
    }));
    let m = plan.merged();
    assert_eq!(m.changes.len(), 1);
    assert_eq!(m.edit_count(), 2);
}

#[test]
fn a_stale_version_stops_before_anything_changes() {
    let path = p("/w/a.rs");
    let mut b = MemBuffers::default();
    b.files.insert(path.clone(), "abc".into());
    b.versions.insert(path.clone(), 5);
    let mut plan = Plan::edit("t", &path, vec![te(0, 0, 0, 1, "X")]);
    if let Change::Edit(f) = &mut plan.changes[0] {
        f.version = Some(4);
    }
    let err = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap_err();
    assert!(matches!(
        err,
        TxnError::Invalid(EditError::Version {
            expected: 4,
            actual: 5,
            ..
        })
    ));
    assert_eq!(b.files[&path], "abc");
    // The same version applies.
    if let Change::Edit(f) = &mut plan.changes[0] {
        f.version = Some(5);
    }
    txn::apply(&plan, &mut b, Encoding::Utf16).unwrap();
    assert_eq!(b.files[&path], "Xbc");
}

#[test]
fn unknown_files_and_existing_targets_are_refused() {
    let mut b = MemBuffers::with(&[]);
    let plan = Plan::edit("t", Path::new("/w/none.rs"), vec![te(0, 0, 0, 0, "x")]);
    assert!(matches!(
        txn::apply(&plan, &mut b, Encoding::Utf16),
        Err(TxnError::Invalid(EditError::Missing(_)))
    ));
    let mut plan = Plan::new("t");
    plan.changes.push(Change::Create {
        path: PathBuf::from("/w/a.rs"),
        overwrite: false,
        ignore_if_exists: false,
    });
    let mut b = MemBuffers::with(&[("/w/a.rs", "x")]);
    assert!(matches!(
        txn::apply(&plan, &mut b, Encoding::Utf16),
        Err(TxnError::Invalid(EditError::Exists(_)))
    ));
    // ignoreIfExists skips it.
    if let Change::Create {
        ignore_if_exists, ..
    } = &mut plan.changes[0]
    {
        *ignore_if_exists = true;
    }
    assert_eq!(
        txn::apply(&plan, &mut b, Encoding::Utf16)
            .unwrap()
            .steps
            .len(),
        0
    );
}

pub(super) fn three_file_plan() -> (Plan, MemBuffers) {
    let mut plan = Plan::new("rename");
    for (f, c) in [("/w/a.rs", "A"), ("/w/b.rs", "B"), ("/w/c.rs", "C")] {
        plan.changes.push(Change::Edit(super::plan::FileEdit {
            path: PathBuf::from(f),
            version: None,
            edits: vec![te(0, 0, 0, 1, c)],
        }));
    }
    let b = MemBuffers::with(&[("/w/a.rs", "a"), ("/w/b.rs", "b"), ("/w/c.rs", "c")]);
    (plan, b)
}

#[test]
fn a_failing_step_rolls_every_earlier_step_back() {
    let (plan, mut b) = three_file_plan();
    b.fail_at = Some(2);
    let err = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap_err();
    match err {
        TxnError::Failed { step, rollback, .. } => {
            assert_eq!(step, 2);
            assert!(rollback.is_empty());
        }
        e => panic!("{e:?}"),
    }
    assert_eq!(b.files[Path::new("/w/a.rs")], "a");
    assert_eq!(b.files[Path::new("/w/b.rs")], "b");
    assert_eq!(b.files[Path::new("/w/c.rs")], "c");
}

#[test]
fn a_read_only_file_rolls_back_with_a_file_operation() {
    let mut plan = Plan::new("x");
    plan.changes.push(Change::Rename {
        from: PathBuf::from("/w/a.rs"),
        to: PathBuf::from("/w/z.rs"),
        overwrite: false,
        ignore_if_exists: false,
    });
    plan.changes.push(Change::Edit(super::plan::FileEdit {
        path: PathBuf::from("/w/z.rs"),
        version: None,
        edits: vec![te(0, 0, 0, 1, "Z")],
    }));
    let mut b = MemBuffers::with(&[("/w/a.rs", "a")]);
    b.read_only.push(PathBuf::from("/w/z.rs"));
    assert!(matches!(
        txn::apply(&plan, &mut b, Encoding::Utf16),
        Err(TxnError::Failed { step: 1, .. })
    ));
    assert_eq!(
        b.files.get(Path::new("/w/a.rs")).map(String::as_str),
        Some("a")
    );
    assert!(!b.files.contains_key(Path::new("/w/z.rs")));
}

#[test]
fn the_whole_refactoring_undoes_as_one_step() {
    let (plan, mut b) = three_file_plan();
    let done: Applied = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap();
    assert_eq!(b.files[Path::new("/w/b.rs")], "B");
    txn::undo(&done, &mut b).unwrap();
    assert_eq!(b.files[Path::new("/w/a.rs")], "a");
    assert_eq!(b.files[Path::new("/w/c.rs")], "c");
}

#[test]
fn undo_refuses_when_a_file_was_edited_since() {
    let (plan, mut b) = three_file_plan();
    let done = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap();
    b.files.insert(PathBuf::from("/w/b.rs"), "B edited".into());
    assert!(matches!(
        txn::undo(&done, &mut b),
        Err(TxnError::ChangedSince(_))
    ));
    // Nothing was undone.
    assert_eq!(b.files[Path::new("/w/a.rs")], "A");
}

#[test]
fn delete_and_create_undo() {
    let mut plan = Plan::new("x");
    plan.changes.push(Change::Delete {
        path: PathBuf::from("/w/old.rs"),
        ignore_if_not_exists: false,
    });
    plan.changes.push(Change::Create {
        path: PathBuf::from("/w/new.rs"),
        overwrite: false,
        ignore_if_exists: false,
    });
    let mut b = MemBuffers::with(&[("/w/old.rs", "keep me")]);
    let done = txn::apply(&plan, &mut b, Encoding::Utf16).unwrap();
    assert!(
        !b.files.contains_key(Path::new("/w/old.rs"))
            && b.files.contains_key(Path::new("/w/new.rs"))
    );
    txn::undo(&done, &mut b).unwrap();
    assert_eq!(b.files[Path::new("/w/old.rs")], "keep me");
    assert!(!b.files.contains_key(Path::new("/w/new.rs")));
}

#[test]
fn undo_preserves_files_recreated_after_delete_or_rename() {
    for change in [
        Change::Delete {
            path: "/a".into(),
            ignore_if_not_exists: false,
        },
        Change::Rename {
            from: "/a".into(),
            to: "/b".into(),
            overwrite: false,
            ignore_if_exists: false,
        },
    ] {
        let mut b = MemBuffers::with(&[("/a", "original")]);
        let plan = Plan {
            label: "resource".into(),
            changes: vec![change],
        };
        let applied = apply(&plan, &mut b, Encoding::Utf16).unwrap();
        b.files.insert("/a".into(), "recreated work".into());
        let before = b.files.clone();
        assert_eq!(
            undo(&applied, &mut b),
            Err(TxnError::ChangedSince("/a".into()))
        );
        assert_eq!(b.files, before);
    }
}

#[test]
fn undo_rename_checks_the_original_destination_baseline() {
    let mut b = MemBuffers::with(&[("/a", "original")]);
    let plan = Plan {
        label: "rename".into(),
        changes: vec![Change::Rename {
            from: "/a".into(),
            to: "/b".into(),
            overwrite: false,
            ignore_if_exists: false,
        }],
    };
    let applied = apply(&plan, &mut b, Encoding::Utf16).unwrap();
    b.files.insert("/b".into(), "later work".into());
    let before = b.files.clone();
    assert_eq!(
        undo(&applied, &mut b),
        Err(TxnError::ChangedSince("/b".into()))
    );
    assert_eq!(b.files, before);
}

#[test]
fn overwrite_takes_precedence_over_ignore_if_exists() {
    for change in [
        Change::Create {
            path: "/b".into(),
            overwrite: true,
            ignore_if_exists: true,
        },
        Change::Rename {
            from: "/a".into(),
            to: "/b".into(),
            overwrite: true,
            ignore_if_exists: true,
        },
    ] {
        let rename = matches!(change, Change::Rename { .. });
        let mut b = MemBuffers::with(&[("/a", "source"), ("/b", "destination")]);
        let before = b.files.clone();
        let plan = Plan {
            label: "overwrite".into(),
            changes: vec![change],
        };
        let applied = apply(&plan, &mut b, Encoding::Utf16).unwrap();
        assert_eq!(b.files[Path::new("/b")], if rename { "source" } else { "" });
        undo(&applied, &mut b).unwrap();
        assert_eq!(b.files, before);
    }
}

#[test]
fn chained_resource_operations_undo_to_original_files() {
    let mut b = MemBuffers::with(&[("/a", "source"), ("/b", "destination")]);
    let before = b.files.clone();
    let plan = Plan {
        label: "chain".into(),
        changes: vec![
            Change::Rename {
                from: "/a".into(),
                to: "/b".into(),
                overwrite: true,
                ignore_if_exists: false,
            },
            Change::Create {
                path: "/a".into(),
                overwrite: false,
                ignore_if_exists: false,
            },
            Change::Delete {
                path: "/b".into(),
                ignore_if_not_exists: false,
            },
        ],
    };
    let applied = apply(&plan, &mut b, Encoding::Utf16).unwrap();
    assert_eq!(b.files, [(PathBuf::from("/a"), String::new())].into());
    undo(&applied, &mut b).unwrap();
    assert_eq!(b.files, before);
}

#[test]
fn overwrite_refuses_a_destination_that_cannot_be_restored_as_text() {
    struct FolderSource;
    impl Source for FolderSource {
        fn text(&self, path: &Path) -> Option<String> {
            (path == Path::new("/a")).then(|| "source".into())
        }
        fn exists(&self, _path: &Path) -> bool {
            true
        }
    }
    for change in [
        Change::Create {
            path: "/folder".into(),
            overwrite: true,
            ignore_if_exists: false,
        },
        Change::Rename {
            from: "/a".into(),
            to: "/folder".into(),
            overwrite: true,
            ignore_if_exists: false,
        },
    ] {
        let plan = Plan {
            label: "overwrite".into(),
            changes: vec![change],
        };
        assert!(matches!(
            plan.resolve(&FolderSource, Encoding::Utf16),
            Err(EditError::Unsupported(_))
        ));
    }
}

#[test]
fn renaming_an_alias_does_not_require_overwrite_or_restore_a_second_file() {
    struct AliasSource;
    impl Source for AliasSource {
        fn text(&self, path: &Path) -> Option<String> {
            crate::lsp::same_path(path, Path::new("/w/a")).then(|| "source".into())
        }
    }
    let plan = Plan {
        label: "alias".into(),
        changes: vec![Change::Rename {
            from: "/w/a".into(),
            to: "/w/./a".into(),
            overwrite: false,
            ignore_if_exists: false,
        }],
    };
    let resolved = plan.resolve(&AliasSource, Encoding::Utf16).unwrap();
    assert!(matches!(
        &resolved.steps[..],
        [Step::Rename { prior: None, .. }]
    ));
}
