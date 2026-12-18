use super::*;
use ccl::widgetsets::text::TextWidgetset;

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    dir: PathBuf,
}
impl Fixture {
    fn new(name: &str, keys: &[&str]) -> Self {
        let dir =
            std::env::temp_dir().join(format!("forge_bookmarks_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.rs"), "alpha\nbeta\ngamma\ndelta\n").unwrap();
        std::fs::write(dir.join("other.rs"), "other\n").unwrap();
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(keys.iter().copied()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
        Self { app, ide, dir }
    }
    fn open(&mut self, name: &str, line: usize) -> Handle<CodeEdit> {
        let path = self.dir.join(name);
        self.app.with_taken_as::<Ide, _>(self.ide, |app, i| {
            assert!(i.open_file(app, &path, Some(TextPos::new(line, 0))))
        });
        self.app[self.ide].active_editor(&self.app).unwrap()
    }
    fn command(&mut self, cmd: &'static str) {
        self.app.with_taken_as::<Ide, _>(self.ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
        });
    }
    fn lines(&self, file: &str) -> Vec<usize> {
        self.app[self.ide]
            .decorations_of(&self.app, &self.dir.join(file), LAYER)
            .unwrap_or_default()
            .gutter
            .iter()
            .map(|m| m.line)
            .collect()
    }
    fn location(&self) -> (PathBuf, TextPos) {
        self.app[self.ide].current_location(&self.app).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn bookmarks_registered_keyboard_commands_work_in_editor_profiles() {
    for profile in ["Delphi", "VS Code", "IntelliJ IDEA"] {
        let mut f = Fixture::new(&format!("keys_{profile}"), &[]);
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, i| i.use_key_profiles(app, profile, profile));
        f.open("main.rs", 1);
        let toggle = f.app[f.ide].shortcut_of(IdeCommand::Ext(ExtCommand(TOGGLE)));
        assert!(f.app.key_down(toggle.key.unwrap(), toggle.shift));
        assert_eq!(f.lines("main.rs"), vec![1], "{profile}");
        f.open("main.rs", 3);
        assert!(f.app.key_down(toggle.key.unwrap(), toggle.shift));
        let next = f.app[f.ide].shortcut_of(IdeCommand::Ext(ExtCommand(NEXT)));
        assert!(f.app.key_down(next.key.unwrap(), next.shift));
        assert_eq!(f.location().1.line, 1, "{profile}");
        assert_ne!(toggle, f.app[f.ide].shortcut_of(IdeCommand::ProgramReset));
        assert_ne!(next, f.app[f.ide].shortcut_of(IdeCommand::RenameSymbol));
    }
}

#[test]
fn bookmarks_toggle_wrap_readonly_and_clear() {
    let mut f = Fixture::new("wrap", &[]);
    let e = f.open("main.rs", 1);
    f.app[e].set_read_only(true);
    f.command(TOGGLE);
    f.open("main.rs", 3);
    f.command(TOGGLE);
    f.command(NEXT);
    assert_eq!(f.location().1.line, 1);
    f.command(PREVIOUS);
    assert_eq!(f.location().1.line, 3);
    f.command(TOGGLE);
    assert_eq!(f.lines("main.rs"), vec![1]);
    f.command(CLEAR);
    assert!(f.lines("main.rs").is_empty());
    assert_eq!(f.app[e].text(), "alpha\nbeta\ngamma\ndelta\n");
    assert!(!f.app[e].modified());
}

#[test]
fn bookmarks_filter_source_reopens_closed_file_and_restores_navigation() {
    let mut f = Fixture::new("picker", &["type gamma", "key Enter"]);
    f.open("main.rs", 1);
    f.command(TOGGLE);
    f.open("main.rs", 2);
    f.command(TOGGLE);
    f.open("other.rs", 0);
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
    f.open("other.rs", 0);
    f.command(LIST);
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(2, 0)));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.navigate(app, true));
    assert_eq!(f.location().0, f.dir.join("other.rs"));
}

#[test]
fn bookmarks_cancel_and_remove_preserve_editor() {
    let mut f = Fixture::new("cancel", &["key Esc", "type beta", "key Enter"]);
    let e = f.open("main.rs", 1);
    f.command(TOGGLE);
    f.open("main.rs", 2);
    f.command(TOGGLE);
    let focus = f.app.focused();
    f.command(LIST);
    assert_eq!(f.app.focused(), focus);
    assert_eq!(f.location().1.line, 2);
    f.command(REMOVE);
    assert_eq!(f.lines("main.rs"), vec![2]);
    assert!(!f.app[e].modified());
}

#[test]
fn bookmarks_delete_undo_redo_and_explicit_clear() {
    let mut f = Fixture::new("undo", &[]);
    let e = f.open("main.rs", 1);
    f.command(TOGGLE);
    f.open("main.rs", 2);
    f.command(TOGGLE);
    f.app[e].select(TextPos::new(0, 0), TextPos::new(3, 0));
    f.app
        .with_taken_as::<CodeEdit, _>(e, |app, e| e.insert_text(app, ""));
    assert_eq!(f.lines("main.rs"), vec![0, 0]);
    f.app.with_taken_as::<CodeEdit, _>(e, |app, e| e.undo(app));
    assert_eq!(f.lines("main.rs"), vec![1, 2]);
    f.app.with_taken_as::<CodeEdit, _>(e, |app, e| e.redo(app));
    assert_eq!(f.lines("main.rs"), vec![0, 0]);
    f.command(CLEAR);
    f.app.with_taken_as::<CodeEdit, _>(e, |app, e| e.undo(app));
    assert!(f.lines("main.rs").is_empty());
}

#[test]
fn bookmarks_split_edits_undo_and_persistence_are_project_scoped() {
    let mut f = Fixture::new("split", &[]);
    f.open("main.rs", 1);
    f.command(TOGGLE);
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.split_editor(app, 0, true));
    let e = f.app[f.ide].active_editor(&f.app).unwrap();
    assert_eq!(f.app[e].decorations(LAYER).unwrap().gutter[0].line, 1);
    f.app[e].select(TextPos::new(0, 0), TextPos::new(3, 0));
    f.app
        .with_taken_as::<CodeEdit, _>(e, |app, e| e.insert_text(app, ""));
    f.app.with_taken_as::<CodeEdit, _>(e, |app, e| e.undo(app));
    assert_eq!(f.lines("main.rs"), vec![1]);
    let original = f.dir.clone();
    let other = f.dir.join("project_two");
    std::fs::create_dir_all(&other).unwrap();
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.set_project_root(app, Some(other)));
    assert!(f.lines("main.rs").is_empty());
    let stored: Vec<Bookmark> =
        serde_json::from_slice(&std::fs::read(original.join(".forge/bookmarks.json")).unwrap())
            .unwrap();
    assert_eq!(
        stored,
        vec![Bookmark {
            path: PathBuf::from("main.rs"),
            line: 1
        }]
    );
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.set_project_root(app, Some(original)));
    assert_eq!(f.lines("main.rs"), vec![1]);
}

#[test]
fn bookmarks_removed_after_closing_split_do_not_return_on_reopen() {
    let mut f = Fixture::new("closed_split", &[]);
    f.open("main.rs", 1);
    f.command(TOGGLE);
    assert_eq!(f.lines("main.rs"), vec![1]);
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.split_editor(app, 0, true));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 1, false));
    f.open("main.rs", 1);
    f.command(TOGGLE);
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
    f.open("main.rs", 1);
    assert!(f.lines("main.rs").is_empty());
}

#[test]
fn bookmarks_wrap_skips_deleted_files() {
    let mut f = Fixture::new("missing", &[]);
    std::fs::write(f.dir.join("a.rs"), "missing\n").unwrap();
    f.open("a.rs", 0);
    f.command(TOGGLE);
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
    std::fs::remove_file(f.dir.join("a.rs")).unwrap();
    f.open("main.rs", 1);
    f.command(TOGGLE);
    f.open("main.rs", 3);
    f.command(NEXT);
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(1, 0)));
    // The bookmark of the deleted file was pruned.
    assert!(f.lines("a.rs").is_empty());
}

#[test]
fn bookmarks_storage_paths_are_portable_and_unsafe_ones_rejected() {
    assert_eq!(
        storage::safe_relative(std::path::Path::new("sub\\dir/file.rs")),
        Some(PathBuf::from("sub").join("dir").join("file.rs"))
    );
    for bad in ["/abs/x.rs", "..\\x.rs", "a/../b", "C:\\x.rs", "", "a//b"] {
        assert_eq!(
            storage::safe_relative(std::path::Path::new(bad)),
            None,
            "{bad}"
        );
    }
    assert_eq!(
        storage::portable(&PathBuf::from("sub").join("file.rs")),
        Some(PathBuf::from("sub/file.rs"))
    );
}

#[test]
fn bookmarks_load_accepts_backslash_separators() {
    let mut f = Fixture::new("backslash", &[]);
    std::fs::create_dir_all(f.dir.join("sub")).unwrap();
    std::fs::write(f.dir.join("sub/inner.rs"), "x\ny\n").unwrap();
    std::fs::create_dir_all(f.dir.join(".forge")).unwrap();
    std::fs::write(
        f.dir.join(".forge/bookmarks.json"),
        r#"[{"path":"sub\\inner.rs","line":1},{"path":"..\\evil.rs","line":0}]"#,
    )
    .unwrap();
    let original = f.dir.clone();
    let other = f.dir.join("project_two");
    std::fs::create_dir_all(&other).unwrap();
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.set_project_root(app, Some(other)));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.set_project_root(app, Some(original)));
    assert_eq!(f.lines("sub/inner.rs"), vec![1]);
    assert!(f.lines("../evil.rs").is_empty());
}
