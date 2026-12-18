use super::*;
use ccl::widgetsets::text::TextWidgetset;

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    path: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        crate::register();
        let dir = std::env::temp_dir().join(format!("forge-checked-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.txt");
        std::fs::write(&path, "disk content").unwrap();
        let mut app = App::new(Box::new(TextWidgetset::scripted([] as [&str; 0]).silent()));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.with_taken_as::<Ide, _>(ide, |app, ide| assert!(ide.open_file(app, &path, None)));
        let editor = app[ide].active_editor(&app).unwrap();
        app[editor].set_text("old(1);\nold(2);\n");
        Self {
            app,
            ide,
            editor,
            path,
        }
    }

    fn request(&self) -> CheckedPlan {
        CheckedPlan {
            plan: Plan::edit(
                "Structural Replace",
                &self.path,
                (0..2)
                    .map(|line| lt::TextEdit {
                        range: lt::Range::new(
                            lt::Position::new(line, 0),
                            lt::Position::new(line, 3),
                        ),
                        new_text: "new".into(),
                    })
                    .collect(),
            ),
            editor: self.editor,
            version: self.app[self.editor].version(),
            source: self.app[self.editor].text(),
        }
    }

    fn preview(&mut self, request: CheckedPlan) -> bool {
        with_feature::<RefactorFeature, _>(&mut self.app, self.ide.id(), |f, ide, app| {
            f.preview_checked_plan(ide, app, request)
        })
        .unwrap()
    }

    fn command(&mut self, cmd: &'static str) {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| ide.run_feature_command(app, cmd));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}

#[test]
fn checked_structural_preview_partial_apply_and_aggregate_undo_use_unsaved_source() {
    let mut f = Fixture::new("partial");
    assert!(f.preview(f.request()));
    with_feature::<RefactorFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| {
        feature
            .session
            .as_mut()
            .unwrap()
            .preview
            .as_mut()
            .unwrap()
            .set_hunk(0, 1, false);
    });
    f.command(APPLY);
    assert_eq!(f.app[f.editor].text(), "new(1);\nold(2);\n");
    assert_eq!(std::fs::read_to_string(&f.path).unwrap(), "disk content");
    f.command(UNDO_LAST);
    assert_eq!(f.app[f.editor].text(), "old(1);\nold(2);\n");
    assert!(f.preview(f.request()));
    f.command(APPLY);
    assert_eq!(f.app[f.editor].text(), "new(1);\nnew(2);\n");
    f.command(UNDO_LAST);
    assert_eq!(f.app[f.editor].text(), "old(1);\nold(2);\n");
}

#[test]
fn checked_structural_preview_rejects_stale_before_preview_and_before_apply() {
    let mut f = Fixture::new("stale");
    let stale = f.request();
    f.app[f.editor].set_text("newer source");
    assert!(!f.preview(stale));
    assert_eq!(f.app[f.editor].text(), "newer source");
    f.app[f.editor].set_text("old(1);\nold(2);\n");
    assert!(f.preview(f.request()));
    f.app[f.editor].set_text("newer unsaved source");
    f.command(APPLY);
    assert_eq!(f.app[f.editor].text(), "newer unsaved source");
    assert!(f.app[f.ide].last_message.contains("changed"));
}

#[test]
fn checked_structural_preview_keeps_pending_work_and_refuses_read_only() {
    let mut f = Fixture::new("pending");
    f.app[f.editor].set_read_only(true);
    assert!(!f.preview(f.request()));
    f.app[f.editor].set_read_only(false);
    assert!(f.preview(f.request()));
    assert!(!f.preview(f.request()));
    assert!(f.app[f.ide].last_message.contains("already pending"));
    f.app[f.editor].set_read_only(true);
    f.command(APPLY);
    assert_eq!(f.app[f.editor].text(), "old(1);\nold(2);\n");
    f.app[f.editor].set_read_only(false);
    f.command(APPLY);
    assert_eq!(f.app[f.editor].text(), "new(1);\nnew(2);\n");
}
