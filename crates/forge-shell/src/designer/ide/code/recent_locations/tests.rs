use super::*;
use ccl::widgetsets::text::TextWidgetset;

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str, commands: &[&str]) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "forge_recent_locations_{}_{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.rs"),
            "fn first() {}\nfn second() {}\nfn third() {}\n",
        )
        .unwrap();
        std::fs::write(dir.join("other.rs"), "fn origin() {}\n").unwrap();
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(commands.iter().copied()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
        Self { app, ide, dir }
    }

    fn open(&mut self, name: &str, pos: TextPos) {
        let path = self.dir.join(name);
        assert!(
            self.app
                .with_taken_as::<Ide, _>(self.ide, |app, i| i.open_file(app, &path, Some(pos)))
                .unwrap()
        );
    }

    fn pick(&mut self) {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, i| i.show_recent_locations(app));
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
fn recent_locations_keep_distinct_positions_and_live_excerpts() {
    let mut f = Fixture::new("rows", &[]);
    f.open("main.rs", TextPos::new(0, 3));
    f.open("main.rs", TextPos::new(1, 3));
    f.open("main.rs", TextPos::new(0, 3));
    f.open("other.rs", TextPos::new(0, 4));
    let editor = f.app[f.ide].docs[0].editor;
    f.app[editor].goto(TextPos::new(1, 3));
    f.app
        .with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "live_"));
    let rows = f.app[f.ide].recent_location_entries(&f.app);
    assert_eq!(
        rows.iter()
            .map(|r| (r.path.clone(), r.pos))
            .collect::<Vec<_>>(),
        vec![
            (f.dir.join("main.rs"), TextPos::new(0, 3)),
            (f.dir.join("main.rs"), TextPos::new(1, 3)),
        ]
    );
    assert!(rows[0].label.contains("main.rs:1:4"), "{}", rows[0].label);
    assert!(
        rows[1].label.contains("fn live_second() {}"),
        "{}",
        rows[1].label
    );
}

#[test]
fn recent_locations_filter_confirm_and_back_returns_origin() {
    let mut f = Fixture::new("filter", &["type second", "key Enter"]);
    f.open("main.rs", TextPos::new(1, 3));
    f.open("main.rs", TextPos::new(2, 3));
    f.open("other.rs", TextPos::new(0, 4));
    f.pick();
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(1, 3)));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.navigate(app, true));
    assert_eq!(f.location(), (f.dir.join("other.rs"), TextPos::new(0, 4)));
}

#[test]
fn recent_locations_escape_restores_focus_without_navigation() {
    let mut f = Fixture::new("cancel", &["key Down", "key Esc"]);
    f.open("main.rs", TextPos::new(1, 3));
    f.open("other.rs", TextPos::new(0, 4));
    let focus = f.app.focused();
    let history = f.app[f.ide].nav_back.clone();
    f.pick();
    assert_eq!(f.location(), (f.dir.join("other.rs"), TextPos::new(0, 4)));
    assert_eq!(f.app.focused(), focus);
    assert_eq!(f.app[f.ide].nav_back, history);
    assert!(!f.app.terminated());
}

#[test]
fn recent_locations_reopen_closed_tab_at_saved_caret() {
    let mut f = Fixture::new("closed", &["key Enter"]);
    f.open("main.rs", TextPos::new(1, 3));
    f.open("other.rs", TextPos::new(0, 4));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
    f.pick();
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(1, 3)));
    assert_eq!(f.app[f.ide].docs.len(), 2);
}

#[test]
fn recent_locations_missing_file_allows_another_selection() {
    let mut f = Fixture::new("missing", &["key Enter", "key Enter"]);
    f.open("main.rs", TextPos::new(1, 3));
    f.open("other.rs", TextPos::new(0, 4));
    f.app[f.ide].push_location((f.dir.join("missing.rs"), TextPos::new(0, 0)));
    f.pick();
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(1, 3)));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.navigate(app, true));
    assert_eq!(f.location(), (f.dir.join("other.rs"), TextPos::new(0, 4)));
}

#[test]
fn recent_locations_project_switch_discards_previous_history() {
    let mut f = Fixture::new("scope", &[]);
    f.open("main.rs", TextPos::new(1, 3));
    f.open("other.rs", TextPos::new(0, 4));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.set_project_root(app, None));
    assert!(f.app[f.ide].recent_location_entries(&f.app).is_empty());
    assert!(f.app[f.ide].nav_back.is_empty());
}

#[test]
fn recent_locations_preserve_the_focused_split_position() {
    let mut f = Fixture::new("split", &["key Enter", "key Esc"]);
    f.open("main.rs", TextPos::new(0, 3));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.split_editor(app, 0, true));
    let split = f.app[f.ide].active_editor(&f.app).unwrap();
    f.app[split].goto(TextPos::new(2, 4));
    f.open("other.rs", TextPos::new(0, 4));
    f.pick();
    assert_eq!(f.app[f.ide].active_editor(&f.app), Some(split));
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(2, 4)));
    assert_eq!(
        f.app[f.app[f.ide].docs[0].editor].caret(),
        TextPos::new(0, 3)
    );
    f.pick();
    assert_eq!(f.app.focused(), Some(split.id()));
    assert_eq!(f.location(), (f.dir.join("main.rs"), TextPos::new(2, 4)));
}

#[test]
fn recent_locations_bounded_preview_preserves_utf8() {
    let prefix = "// caf\u{e9}\n";
    let text = format!("{prefix}{}\u{e9}", "x".repeat(16_383 - prefix.len()));
    let legacy = b"// caf\xe9";
    let mut exact = vec![b'x'; 16_384 - legacy.len() - 1];
    exact.push(b'\n');
    exact.extend_from_slice(legacy);
    for (name, bytes, line) in [
        ("utf8", text.into_bytes(), 0),
        ("legacy_exact", exact, 1),
        ("legacy_short", legacy.to_vec(), 0),
    ] {
        let mut f = Fixture::new(name, &[]);
        std::fs::write(f.dir.join("unicode.rs"), bytes).unwrap();
        f.open("unicode.rs", TextPos::new(line, 0));
        f.open("other.rs", TextPos::new(0, 4));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
        let rows = f.app[f.ide].recent_location_entries(&f.app);
        assert!(
            rows[0].label.contains("caf\u{e9}"),
            "{name}: {}",
            rows[0].label
        );
    }
}
