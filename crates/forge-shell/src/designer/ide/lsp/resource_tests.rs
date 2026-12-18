use super::*;
use crate::refactor::plan::{Change, FileEdit, Plan};
use ccl::widgetsets::text::TextWidgetset;

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let root =
            std::env::temp_dir().join(format!("forge-resource-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self { app, ide, root }
    }

    fn open(&mut self, path: &Path, text: &str) -> Handle<CodeEdit> {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| {
                let i = ide.new_doc(
                    app,
                    path,
                    crate::designer::textfile::decode(text.as_bytes()),
                );
                ide.docs[i].editor
            })
            .unwrap()
    }

    fn apply(
        &mut self,
        plan: &Plan,
    ) -> Result<crate::refactor::txn::Applied, crate::refactor::txn::TxnError> {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| {
                crate::refactor::txn::apply(
                    plan,
                    &mut IdeBuffers { ide, app },
                    crate::lsp::Encoding::Utf16,
                )
            })
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn folder_rename_retargets_unsaved_descendants() {
    let mut f = Fixture::new("folder-rename");
    let from = f.root.join("old");
    let to = f.root.join("new");
    std::fs::create_dir_all(from.join("nested")).unwrap();
    let old_file = from.join("nested/a.txt");
    let new_file = to.join("nested/a.txt");
    std::fs::write(&old_file, "disk text").unwrap();
    let editor = f.open(&old_file, "unsaved work");
    f.app[editor].set_modified(true);
    let plan = Plan {
        label: "rename folder".into(),
        changes: vec![Change::Rename {
            from: from.clone(),
            to: to.clone(),
            overwrite: false,
            ignore_if_exists: false,
        }],
    };
    f.apply(&plan).unwrap();
    let i = f.app[f.ide]
        .doc_index(&new_file)
        .expect("tab follows folder");
    assert!(f.app[f.ide].doc_index(&old_file).is_none());
    assert_eq!(f.app[editor].text(), "unsaved work");
    assert!(f.app[editor].modified());
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, ide| {
            assert!(ide.save_doc(app, i));
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(new_file).unwrap(), "unsaved work");
    assert!(!from.exists());
}

#[cfg(unix)]
#[test]
fn plain_edits_use_the_open_buffer_when_disk_is_unreadable() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new("unreadable-open-file");
    let path = f.root.join("open.txt");
    std::fs::write(&path, "disk text").unwrap();
    let editor = f.open(&path, "buffer text");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        return;
    }
    let plan = Plan::edit(
        "buffer edit",
        &path,
        vec![lt::TextEdit {
            range: lt::Range::default(),
            new_text: "new ".into(),
        }],
    );
    f.apply(&plan).unwrap();
    assert_eq!(f.app[editor].text(), "new buffer text");
}

#[test]
fn resource_rollback_restores_original_bytes_and_permissions() {
    for (label, bytes) in [
        ("utf16", vec![0xff, 0xfe, b'A', 0, 13, 0, 10, 0]),
        ("utf8-bom", b"\xef\xbb\xbfA\r\n".to_vec()),
        ("legacy", b"caf\xe9\r\n".to_vec()),
    ] {
        for operation in ["create", "rename", "delete"] {
            for open in [false, true] {
                let mut f = Fixture::new(&format!("rollback-{label}-{operation}-{open}"));
                let original = f.root.join("original.txt");
                let source = f.root.join("source.txt");
                let blocked = f.root.join("blocked.txt");
                std::fs::write(&original, &bytes).unwrap();
                std::fs::write(&source, "source").unwrap();
                std::fs::write(&blocked, "blocked").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&original, std::fs::Permissions::from_mode(0o751))
                        .unwrap();
                }
                let permissions = std::fs::metadata(&original).unwrap().permissions();
                if open {
                    std::fs::write(
                        f.root.join(".editorconfig"),
                        "root=true\n[*]\nend_of_line=lf\ncharset=utf-8\n",
                    )
                    .unwrap();
                    let text = crate::designer::textfile::decode(&bytes).text;
                    let original_editor = f.open(&original, &text);
                    f.app[original_editor].set_modified(false);
                    let i = f.app[f.ide].doc_index(&original).unwrap();
                    assert_eq!(
                        f.app[f.ide].docs[i].format.eol,
                        crate::designer::textfile::Eol::Lf
                    );
                    assert_eq!(f.app[f.ide].docs[i].format.encoding, encoding_rs::UTF_8);
                }
                let editor = f.open(&blocked, "blocked");
                f.app[editor].set_read_only(true);
                let first = match operation {
                    "create" => Change::Create {
                        path: original.clone(),
                        overwrite: true,
                        ignore_if_exists: false,
                    },
                    "rename" => Change::Rename {
                        from: source.clone(),
                        to: original.clone(),
                        overwrite: true,
                        ignore_if_exists: false,
                    },
                    "delete" => Change::Delete {
                        path: original.clone(),
                        ignore_if_not_exists: false,
                    },
                    _ => unreachable!(),
                };
                let plan = Plan {
                    label: "failing resource edit".into(),
                    changes: vec![
                        first,
                        Change::Edit(FileEdit {
                            path: blocked,
                            version: None,
                            edits: vec![lt::TextEdit {
                                range: lt::Range::default(),
                                new_text: "change".into(),
                            }],
                        }),
                    ],
                };
                let error = f.apply(&plan).unwrap_err();
                assert!(
                    matches!(error, crate::refactor::txn::TxnError::Failed { ref rollback, .. } if rollback.is_empty()),
                    "{error}"
                );
                assert_eq!(
                    std::fs::read(&original).unwrap(),
                    bytes,
                    "{label}/{operation}"
                );
                assert_eq!(
                    std::fs::metadata(&original).unwrap().permissions(),
                    permissions
                );
            }
        }
    }
}

#[test]
fn failed_delete_keeps_unsaved_editor_open() {
    let mut f = Fixture::new("failed-delete");
    let path = f.root.join("missing.txt");
    let editor = f.open(&path, "unsaved work");
    f.app[editor].set_modified(true);
    let plan = Plan {
        label: "delete".into(),
        changes: vec![Change::Delete {
            path: path.clone(),
            ignore_if_not_exists: false,
        }],
    };
    assert!(f.apply(&plan).is_err());
    assert!(f.app[f.ide].doc_index(&path).is_some());
    assert_eq!(f.app[editor].text(), "unsaved work");
    assert!(f.app[editor].modified());
}

#[test]
fn create_overwrite_clears_disk_and_open_buffer_before_edits() {
    let mut f = Fixture::new("create-overwrite");
    let path = f.root.join("old.txt");
    std::fs::write(&path, "old disk text").unwrap();
    let editor = f.open(&path, "unsaved old text");
    let plan = Plan {
        label: "create".into(),
        changes: vec![
            Change::Create {
                path: path.clone(),
                overwrite: true,
                ignore_if_exists: false,
            },
            Change::Edit(FileEdit {
                path: path.clone(),
                version: None,
                edits: vec![lt::TextEdit {
                    range: lt::Range::new(lt::Position::new(0, 0), lt::Position::new(0, 0)),
                    new_text: "new text".into(),
                }],
            }),
        ],
    };
    f.apply(&plan).unwrap();
    assert_eq!(f.app[editor].text(), "new text");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "");
}

#[test]
fn rename_overwrite_updates_destination_buffer_and_undo_restores_both() {
    let mut f = Fixture::new("rename-overwrite");
    let from = f.root.join("from.txt");
    let to = f.root.join("to.txt");
    std::fs::write(&from, "source").unwrap();
    std::fs::write(&to, "destination").unwrap();
    let editor = f.open(&to, "unsaved destination");
    let plan = Plan {
        label: "rename".into(),
        changes: vec![
            Change::Rename {
                from: from.clone(),
                to: to.clone(),
                overwrite: true,
                ignore_if_exists: false,
            },
            Change::Edit(FileEdit {
                path: to.clone(),
                version: None,
                edits: vec![lt::TextEdit {
                    range: lt::Range::new(lt::Position::new(0, 0), lt::Position::new(0, 0)),
                    new_text: "edited ".into(),
                }],
            }),
        ],
    };
    let applied = f.apply(&plan).unwrap();
    assert!(!from.exists());
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "source");
    assert_eq!(f.app[editor].text(), "edited source");
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, ide| {
            crate::refactor::txn::undo(&applied, &mut IdeBuffers { ide, app }).unwrap();
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(from).unwrap(), "source");
    assert_eq!(std::fs::read_to_string(to).unwrap(), "unsaved destination");
}

#[test]
fn creating_a_missing_file_clears_an_existing_unsaved_buffer() {
    let mut f = Fixture::new("create-missing");
    let path = f.root.join("new.txt");
    let editor = f.open(&path, "unsaved text");
    let plan = Plan {
        label: "create".into(),
        changes: vec![Change::Create {
            path: path.clone(),
            overwrite: true,
            ignore_if_exists: false,
        }],
    };
    f.apply(&plan).unwrap();
    assert_eq!(f.app[editor].text(), "");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "");
}

#[test]
fn successful_delete_closes_editor_and_can_be_undone() {
    let mut f = Fixture::new("delete-success");
    let path = f.root.join("old.txt");
    std::fs::write(&path, "old disk text").unwrap();
    f.open(&path, "unsaved work");
    let plan = Plan {
        label: "delete".into(),
        changes: vec![Change::Delete {
            path: path.clone(),
            ignore_if_not_exists: false,
        }],
    };
    let applied = f.apply(&plan).unwrap();
    assert!(!path.exists());
    assert!(f.app[f.ide].doc_index(&path).is_none());
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, ide| {
            crate::refactor::txn::undo(&applied, &mut IdeBuffers { ide, app }).unwrap();
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "unsaved work");
}
