use super::*;
use ccl::extra::CodeLanguage;
use ccl::widgetsets::text::TextWidgetset;
use std::time::{Duration, Instant};

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    path: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        crate::register();
        let dir =
            std::env::temp_dir().join(format!("forge-structural-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("disk.txt");
        std::fs::write(&path, "disk text").unwrap();
        let mut app = App::new(Box::new(TextWidgetset::scripted([] as [&str; 0]).silent()));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.with_taken_as::<Ide, _>(ide, |app, ide| assert!(ide.open_file(app, &path, None)));
        let editor = app[ide].active_editor(&app).unwrap();
        app[editor].set_language(CodeLanguage::Rust);
        app[editor].set_text("fn main() { old(1); old(2); }");
        app.sync();
        Self {
            app,
            ide,
            editor,
            path,
        }
    }

    fn command(&mut self, cmd: &'static str) {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| ide.run_feature_command(app, cmd));
    }

    fn finish(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.app.pump(1);
            let done =
                with_feature::<StructuralFeature, _>(&mut self.app, self.ide.id(), |f, _, _| {
                    f.running.is_none()
                })
                .unwrap();
            if done {
                break;
            }
            assert!(Instant::now() < deadline, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn query(&mut self, query: &str) {
        with_feature::<StructuralFeature, _>(&mut self.app, self.ide.id(), |f, _, app| {
            app[f.query.unwrap()].set_text(query)
        });
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}

#[test]
fn structural_worker_search_select_preview_apply_and_undo_real_editor() {
    let mut f = Fixture::new("flow");
    f.command(SEARCH);
    f.finish();
    with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, ide, app| {
        assert_eq!(feature.result.as_ref().unwrap().1.hits.len(), 2);
        let list = feature.list.unwrap();
        assert_eq!(app[list].items().len(), 2);
        app[list].set_item_index(1);
        feature.select_result(ide, app);
    });
    assert_eq!(f.app[f.editor].selected_text(), "old(2)");
    f.command(PREVIEW);
    f.finish();
    assert_eq!(f.app[f.editor].text(), "fn main() { old(1); old(2); }");
    f.command(super::refactor_ui::APPLY);
    assert_eq!(f.app[f.editor].text(), "fn main() { new(1); new(2); }");
    assert_eq!(std::fs::read_to_string(&f.path).unwrap(), "disk text");
    f.command(super::refactor_ui::UNDO_LAST);
    assert_eq!(f.app[f.editor].text(), "fn main() { old(1); old(2); }");
}

#[test]
fn structural_worker_rejects_changed_source_query_and_cancellation() {
    let mut f = Fixture::new("stale");
    f.command(PREVIEW);
    f.app[f.editor].set_text("fn newer() {}");
    f.finish();
    assert_eq!(f.app[f.editor].text(), "fn newer() {}");
    assert!(
        !with_feature::<super::refactor_ui::RefactorFeature, _>(
            &mut f.app,
            f.ide.id(),
            |feature, _, _| feature.has_preview()
        )
        .unwrap()
    );
    f.command(SEARCH);
    f.query("(identifier) @match");
    f.finish();
    assert!(
        with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| feature
            .result
            .is_none())
        .unwrap()
    );
    f.command(PREVIEW);
    f.command(CANCEL);
    // Canceling invalidates the generation: the worker's late result must be dropped.
    let generation =
        with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| {
            assert!(feature.running.is_none());
            feature.generation
        })
        .unwrap();
    f.finish();
    assert!(f.app[f.ide].last_message.contains("canceled"));
    assert_eq!(
        with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| feature
            .generation)
        .unwrap(),
        generation
    );
    assert_eq!(f.app[f.editor].text(), "fn newer() {}");
    assert!(
        with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| feature
            .result
            .is_none())
        .unwrap()
    );
}

#[test]
fn structural_worker_errors_and_read_only_never_edit_source() {
    let mut f = Fixture::new("errors");
    let original = f.app[f.editor].text();
    f.query("(");
    f.command(PREVIEW);
    f.finish();
    assert!(
        f.app[f.ide].last_message.contains("Query"),
        "{:?}",
        f.app[f.ide].last_message
    );
    f.query(RUST_QUERY);
    f.app[f.editor].set_read_only(true);
    f.command(PREVIEW);
    f.finish();
    assert!(f.app[f.ide].last_message.contains("read-only"));
    f.command(SEARCH);
    f.finish();
    assert_eq!(
        with_feature::<StructuralFeature, _>(&mut f.app, f.ide.id(), |feature, _, _| feature
            .result
            .as_ref()
            .unwrap()
            .1
            .hits
            .len())
        .unwrap(),
        2
    );
    assert_eq!(f.app[f.editor].text(), original);
}
