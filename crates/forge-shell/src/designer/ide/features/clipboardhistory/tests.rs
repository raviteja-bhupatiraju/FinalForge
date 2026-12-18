use super::*;

fn selection(text: String) -> ClipboardPayload {
    ClipboardPayload {
        text,
        kind: ClipboardKind::Selection,
    }
}

#[test]
fn count_limit_evicts_oldest_and_duplicate_moves_to_front() {
    let mut history = History::default();
    for index in 0..22 {
        history.record(&selection(index.to_string()));
    }
    history.record(&selection("5".into()));
    let expected: Vec<String> = [
        5, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 4, 3, 2,
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(
        history
            .entries
            .iter()
            .map(|entry| entry.text.clone())
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn byte_limit_evicts_oldest_and_rejects_oversized_without_losing_history() {
    let mut history = History::default();
    history.record(&selection("a".repeat(600_000)));
    history.record(&selection("β".repeat(300_000)));
    history.record(&selection("oversized".repeat(200_000)));
    history.record(&selection(String::new()));
    assert_eq!(
        history
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        vec!["β".repeat(300_000)]
    );
    assert_eq!(history.bytes, 600_000);
}

mod in_the_ide {
    use crate::designer::ide::features::*;
    use ccl::extra::TextPos;
    use ccl::widgetsets::text::TextWidgetset;

    struct Fixture {
        app: App,
        ide: Handle<Ide>,
        dir: PathBuf,
    }

    impl Fixture {
        fn new(name: &str, commands: &[&str]) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "forge_clipboard_history_{}_{name}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("source.txt"), "alpha\nbeta").unwrap();
            std::fs::write(dir.join("target.txt"), "target").unwrap();
            let mut app = App::new(Box::new(
                TextWidgetset::scripted(commands.iter().copied()).silent(),
            ));
            let ide = Ide::open(&mut app, None);
            app.show_form(ide);
            app.sync();
            Self { app, ide, dir }
        }

        fn open(&mut self, name: &str, pos: TextPos) -> Handle<CodeEdit> {
            let path = self.dir.join(name);
            self.app.with_taken_as::<Ide, _>(self.ide, |app, ide| {
                assert!(ide.open_file(app, &path, Some(pos)));
            });
            self.app[self.ide].active_editor(&self.app).unwrap()
        }

        fn command(&mut self, command: &'static str) {
            self.app.with_taken_as::<Ide, _>(self.ide, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(command)));
            });
        }

        fn key(&mut self, key: char) {
            assert!(self.app.key_down(
                VirtualKey::from_char(key),
                ShiftState::of(&[ShiftKey::Ctrl]),
            ));
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn keyboard_copy_pastes_whole_line_across_tabs_and_undoes() {
        let mut f = Fixture::new("whole_line", &["type alpha", "key Enter"]);
        f.open("source.txt", TextPos::new(0, 2));
        f.key('c');
        let target = f.open("target.txt", TextPos::new(0, 3));
        f.app.set_clipboard_text("external");
        assert!(f.app.key_down(
            VirtualKey::from_char('y'),
            ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift, ShiftKey::Alt]),
        ));
        assert_eq!(f.app[target].text(), "alpha\ntarget");
        assert_eq!(f.app.clipboard_text(), "external");
        assert_eq!(f.app.focused(), Some(target.id()));
        f.key('z');
        assert_eq!(f.app[target].text(), "target");
        assert_eq!(f.app[target].caret(), TextPos::new(0, 3));
        assert!(!f.app[target].can_undo());
    }

    #[test]
    fn escape_preserves_focus_clipboard_selection_and_undo() {
        let mut f = Fixture::new("cancel", &["key Down", "key Esc"]);
        let source = f.open("source.txt", TextPos::new(0, 1));
        f.key('c');
        let target = f.open("target.txt", TextPos::new(0, 2));
        f.app[target].select(TextPos::new(0, 1), TextPos::new(0, 4));
        let selections = f.app[target].selections();
        f.app.set_clipboard_text("untouched");
        let focus = f.app.focused();
        f.command("Clipboard.Show");
        assert_eq!(f.app[target].text(), "target");
        assert_eq!(f.app[target].selections(), selections);
        assert_eq!(f.app.focused(), focus);
        assert_eq!(f.app.clipboard_text(), "untouched");
        assert!(!f.app[target].can_undo());
        assert!(!f.app[source].can_undo());
    }

    #[test]
    fn menu_cut_from_split_editor_is_available_in_another_tab() {
        let mut f = Fixture::new("split", &["type alpha", "key Enter"]);
        f.open("source.txt", TextPos::new(0, 0));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.split_editor(app, 0, true));
        let split = f.app[f.ide].active_editor(&f.app).unwrap();
        assert!(f.app[f.ide].docs.last().unwrap().view);
        f.app[split].select(TextPos::new(0, 0), TextPos::new(0, 5));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.execute(app, IdeCommand::Cut));
        assert_eq!(f.app[split].text(), "\nbeta");
        let target = f.open("target.txt", TextPos::new(0, 3));
        f.command("Clipboard.Show");
        assert_eq!(f.app[target].text(), "taralphaget");
    }

    #[test]
    fn pastes_into_the_active_split_view_and_shares_text_with_its_sibling() {
        let mut f = Fixture::new("split_paste", &["type beta", "key Enter"]);
        let original = f.open("source.txt", TextPos::new(0, 0));
        f.app[original].select(TextPos::new(1, 0), TextPos::new(1, 4));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.execute(app, IdeCommand::Copy));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.split_editor(app, 0, true));
        let split = f.app[f.ide].active_editor(&f.app).unwrap();
        assert_ne!(split, original);
        assert!(f.app[f.ide].docs.last().unwrap().view);
        f.app[split].set_caret(TextPos::new(0, 5), false);
        f.command("Clipboard.Show");
        // The paste lands in the focused split view (the active editor), and the shared text
        // reaches the sibling tab of the same file.
        assert_eq!(f.app[split].text(), "alphabeta\nbeta");
        assert_eq!(f.app[original].text(), "alphabeta\nbeta");
        assert_eq!(f.app.focused(), Some(split.id()));
    }

    #[test]
    fn equal_text_kinds_and_dedup_recency_are_distinct() {
        let mut f = Fixture::new("dedup", &["key Down", "key Enter"]);
        let source = f.open("source.txt", TextPos::new(0, 0));
        f.key('c');
        f.app[source].select(TextPos::new(0, 0), TextPos::new(1, 0));
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.execute(app, IdeCommand::Copy));
        f.app[source].set_caret(TextPos::new(0, 1), false);
        f.key('c');
        let target = f.open("target.txt", TextPos::new(0, 3));
        f.command("Clipboard.Show");
        assert_eq!(f.app[target].text(), "taralpha\nget");
    }

    #[test]
    fn clear_and_empty_feedback_do_not_paste_external_clipboard() {
        let mut f = Fixture::new("clear", &[]);
        let target = f.open("target.txt", TextPos::new(0, 3));
        f.key('c');
        f.command("Clipboard.Clear");
        f.app.set_clipboard_text("external");
        f.command("Clipboard.Show");
        assert_eq!(f.app[target].text(), "target");
        assert!(f.app[f.ide].last_message.contains("empty"));
        assert!(!f.app[target].can_undo());
    }

    #[test]
    fn read_only_destination_refuses_paste() {
        let mut f = Fixture::new("readonly", &["key Enter"]);
        f.open("source.txt", TextPos::new(0, 0));
        f.key('c');
        let target = f.open("target.txt", TextPos::new(0, 3));
        f.app[target].set_read_only(true);
        f.command("Clipboard.Show");
        assert_eq!(f.app[target].text(), "target");
        assert_eq!(f.app[target].caret(), TextPos::new(0, 3));
        assert!(!f.app[target].can_undo());
        assert!(f.app[f.ide].last_message.contains("read-only"));
    }

    #[test]
    fn closed_destination_never_pastes_into_another_editor() {
        let mut f = Fixture::new("closed", &[]);
        let source = f.open("source.txt", TextPos::new(0, 0));
        f.key('c');
        let target = f.open("target.txt", TextPos::new(0, 3));
        let main = f.ide.id();
        let mut closed = false;
        f.app.on_idle.set(move |app, _| {
            if !closed && app.screen.active_form().is_some_and(|form| form != main) {
                closed = true;
                app.destroy(target);
                app.key_down(VirtualKey::RETURN, ShiftState::empty());
            }
        });
        f.command("Clipboard.Show");
        assert!(!f.app.exists(target.id()));
        assert_eq!(f.app[source].text(), "alpha\nbeta");
        assert!(!f.app[source].can_undo());
        assert!(f.app[f.ide].last_message.contains("closed"));
    }

    #[test]
    fn menu_cancel_restores_terminal_focus_and_terminal_keeps_its_paste_key() {
        use ccl::extra::Terminal;
        let mut f = Fixture::new("terminal", &["key Esc"]);
        let source = f.open("source.txt", TextPos::new(0, 0));
        f.key('c');
        let terminal = f
            .app
            .create_control::<Terminal>(Some(f.ide.id()), f.ide.id());
        f.app[terminal].feed("line\r\n".repeat(100).as_bytes());
        f.app[terminal].scroll_by(10);
        f.app.sync();
        assert!(f.app.set_focus(terminal.id()));
        f.command("Clipboard.Show");
        assert_eq!(f.app.focused(), Some(terminal.id()));
        assert_eq!(f.app[terminal].view_back(), 10);
        f.app.set_clipboard_text("terminal paste");
        assert!(f.app.key_down(
            VirtualKey::from_char('v'),
            ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
        ));
        assert_eq!(f.app[terminal].view_back(), 0);
        assert_eq!(f.app[source].text(), "alpha\nbeta");
        assert!(!f.app[source].can_undo());
        assert_eq!(f.app.focused(), Some(terminal.id()));
    }
}
