//! Editor navigation tools, driven through the real key path on the headless widgetset:
//! Recent Files, Last Edit Location, Next Member, Select in Projects and Link with Editor, plus the
//! keys of the Eclipse and IntelliJ profiles.  The language-server parts run against a real
//! rust-analyzer and are ignored by default (`-- --ignored`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::support_ide::pump_until;
use ccl::comctrls::StatusBar;
use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn ext(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    dir: PathBuf,
}

impl Fixture {
    fn new(name: &str, script: &[&str]) -> Self {
        Self::with_files(name, script, &[])
    }

    /// `extra`: more files (or replacements), written before the project is opened.
    fn with_files(name: &str, script: &[&str], extra: &[(&str, &str)]) -> Self {
        final_forge::register_languages();
        let dir = std::env::temp_dir().join(format!("ff_ed_nav_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/inner")).unwrap();
        for (f, text) in [
            ("src/a.rs", "fn a() {}\nfn a2() {}\n"),
            ("src/b.rs", "fn b() {}\n"),
            ("src/c.rs", "fn c() {}\n"),
            ("src/inner/deep.rs", "fn deep() {}\n"),
        ]
        .iter()
        .chain(extra)
        {
            std::fs::write(dir.join(f), text).unwrap();
        }
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(script.iter().copied()).silent(),
        ));
        let ide = final_forge::open_ide(&mut app, None);
        app.show_form(ide);
        app.sync();
        let root = dir.clone();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(root)));
        Fixture { app, ide, dir }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn open(&mut self, rel: &str, at: TextPos) {
        let p = self.path(rel);
        assert!(
            self.app
                .with_taken_as::<Ide, _>(self.ide, |app, i| i.open_file(app, &p, Some(at)))
                .unwrap()
        );
        self.app.sync();
    }

    fn editor(&self) -> Handle<CodeEdit> {
        self.app[self.ide].active_editor(&self.app).unwrap()
    }

    fn focus_editor(&mut self) {
        let e = self.editor();
        assert!(self.app.set_focus(e.id()));
    }

    fn active(&self) -> PathBuf {
        self.app[self.ide].active_path(&self.app).unwrap()
    }

    fn key(&mut self, key: VirtualKey, shift: &[ShiftKey]) -> bool {
        self.app.key_down(key, ShiftState::of(shift))
    }

    fn status(&self) -> String {
        let s: Handle<StatusBar> = self.app[self.ide].status.unwrap();
        self.app[s]
            .panels()
            .iter()
            .map(|p| p.text.clone())
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn ctrl_e_lists_recent_files_and_enter_opens_the_previous_one() {
    let mut f = Fixture::new("recent", &["key Enter"]);
    for name in ["src/a.rs", "src/b.rs", "src/c.rs"] {
        f.open(name, TextPos::new(0, 0));
    }
    f.focus_editor();
    assert!(f.key(VirtualKey::from_char('E'), &[ShiftKey::Ctrl]));
    assert_eq!(f.active(), f.path("src/b.rs"));
}

#[test]
fn recent_files_include_a_closed_tab_and_skip_the_active_file() {
    let mut f = Fixture::new("closed", &["type a.rs", "key Enter"]);
    f.open("src/a.rs", TextPos::new(0, 0));
    f.open("src/b.rs", TextPos::new(0, 0));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.close_doc(app, 0, false));
    assert!(f.key(VirtualKey::from_char('E'), &[ShiftKey::Ctrl]));
    assert_eq!(f.active(), f.path("src/a.rs"));
    assert_eq!(f.app[f.ide].docs.len(), 2);
}

#[test]
fn ctrl_shift_backspace_returns_to_the_last_edit() {
    let mut f = Fixture::new("edit", &[]);
    f.open("src/a.rs", TextPos::new(1, 0));
    f.focus_editor();
    f.app.type_text("// note ");
    let at = f.editor();
    let after = f.app[at].caret();
    f.open("src/b.rs", TextPos::new(0, 0));
    f.focus_editor();
    assert_eq!(f.active(), f.path("src/b.rs"));
    assert!(f.key(VirtualKey::BACK, &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(f.active(), f.path("src/a.rs"));
    assert_eq!(f.app[f.editor()].caret(), after);
    // The key did not delete anything in the editor.
    assert!(f.app[f.editor()].line_text(1).starts_with("// note "));
}

#[test]
fn last_edit_without_an_edit_says_so() {
    let mut f = Fixture::new("noedit", &[]);
    f.open("src/a.rs", TextPos::new(0, 0));
    f.focus_editor();
    assert!(f.key(VirtualKey::BACK, &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert!(f.status().contains("Nothing was edited"), "{}", f.status());
}

#[test]
fn next_member_without_symbols_says_what_it_needs() {
    let mut f = Fixture::new("nomembers", &[]);
    f.open("src/a.rs", TextPos::new(0, 0));
    f.focus_editor();
    assert!(f.key(VirtualKey::DOWN, &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert!(f.status().contains("language server"), "{}", f.status());
    assert_eq!(f.app[f.editor()].caret(), TextPos::new(0, 0));
}

#[test]
fn select_in_projects_opens_the_folders_and_selects_the_file() {
    let mut f = Fixture::new("tree", &[]);
    f.open("src/inner/deep.rs", TextPos::new(0, 0));
    f.focus_editor();
    // Eclipse: Alt+Shift+W (Show In).
    assert!(f.key(
        VirtualKey::from_char('W'),
        &[ShiftKey::Alt, ShiftKey::Shift]
    ));
    assert_eq!(
        f.app[f.ide].explorer_selected_file(&f.app),
        Some(f.path("src/inner/deep.rs"))
    );
}

#[test]
fn link_with_editor_follows_the_active_file() {
    let mut f = Fixture::new("link", &[]);
    f.open("src/a.rs", TextPos::new(0, 0));
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.execute(app, ext("Nav.LinkWithEditor")));
    f.open("src/inner/deep.rs", TextPos::new(0, 0));
    assert_eq!(
        f.app[f.ide].explorer_selected_file(&f.app),
        Some(f.path("src/inner/deep.rs"))
    );
    f.open("src/b.rs", TextPos::new(0, 0));
    assert_eq!(
        f.app[f.ide].explorer_selected_file(&f.app),
        Some(f.path("src/b.rs"))
    );
}

#[test]
fn quick_open_matches_camel_case_initials() {
    let labels: Vec<String> = [
        "src/FileBrowser.rs",
        "src/FooBar.rs",
        "src/foo_bar_baz.rs",
        "src/forbid.rs",
    ]
    .map(String::from)
    .to_vec();
    let hits = final_forge::discover::quickbar::rank_labels("FB", &labels, &|_| None, 10);
    let names: Vec<&str> = hits.iter().map(|h| labels[h.index].as_str()).collect();
    assert!(names.contains(&"src/FooBar.rs"), "{names:?}");
    assert!(names.contains(&"src/FileBrowser.rs"), "{names:?}");
    assert!(!names.contains(&"src/forbid.rs"), "{names:?}");
}

#[test]
fn eclipse_and_intellij_profiles_bind_the_navigation_commands() {
    use final_forge::keys::{BUILTIN_FILES, KeyProfile};
    let want = |profile: &str, cmd: &str, key: &str| {
        let text = BUILTIN_FILES
            .iter()
            .find(|t| KeyProfile::parse(t).name == profile)
            .unwrap();
        let p = KeyProfile::parse(text);
        let got = p
            .keys
            .iter()
            .find(|(c, _)| c == cmd)
            .map(|(_, k)| k.as_str());
        assert_eq!(
            got.and_then(ShortCut::parse),
            ShortCut::parse(key),
            "{profile} {cmd}"
        );
    };
    want("Eclipse", "Nav.RecentFiles", "Ctrl+E");
    want("Eclipse", "Nav.NextMember", "Shift+Ctrl+Down");
    want("Eclipse", "Nav.QuickDocumentation", "F2");
    want("Eclipse", "Nav.TypeHierarchy", "Ctrl+T");
    want("IntelliJ IDEA", "Nav.NextMember", "Alt+Down");
    want("IntelliJ IDEA", "Nav.SelectInProjects", "Alt+F1");
    want("IntelliJ IDEA", "Nav.TypeHierarchy", "Ctrl+H");
}

#[test]
#[ignore = "external: rust-analyzer"]
fn rust_analyzer_members_and_usages_step_with_the_keys() {
    let mut f = Fixture::with_files(
        "ra",
        &[],
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"ed_nav\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
            ),
            (
                "src/main.rs",
                "struct Point {\n    x: i32,\n}\n\nfn first() -> i32 {\n    let p = Point { x: 1 };\n    p.x + p.x\n}\n\nfn second() {}\n\nfn main() {\n    first();\n    second();\n}\n",
            ),
        ],
    );
    assert!(
        final_forge::lsp::rust_analyzer_path().is_some(),
        "rust-analyzer not installed"
    );
    f.open("src/main.rs", TextPos::new(0, 0));
    f.focus_editor();
    // The Outline's symbols arrive with the server.
    let (ide, main) = (f.ide, f.path("src/main.rs"));
    pump_until(&mut f.app, 180, "the file's symbols", |app| {
        !app[ide].outline_symbols(&main).is_empty()
    });
    let mut lines = Vec::new();
    for _ in 0..4 {
        assert!(f.key(VirtualKey::DOWN, &[ShiftKey::Ctrl, ShiftKey::Shift]));
        lines.push(f.app[f.editor()].caret().line);
    }
    assert_eq!(lines, vec![0, 1, 4, 9], "Point, x, first, second");
    // Back up one.
    assert!(f.key(VirtualKey::UP, &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert_eq!(f.app[f.editor()].caret().line, 4);

    // Usages of `p`: the caret on `p`, then the highlights arrive, then step.
    let editor = f.editor();
    f.app
        .with_taken_as::<CodeEdit, _>(editor, |_, e| e.set_caret(TextPos::new(5, 8), false));
    // rust-analyzer may still be indexing: ask again every couple of seconds.
    let mut asked = Instant::now() - Duration::from_secs(5);
    pump_until(&mut f.app, 120, "the highlights", |app| {
        if asked.elapsed() > Duration::from_secs(2) {
            asked = Instant::now();
            app.with_taken_as::<Ide, _>(ide, |app, i| i.request_highlights(app, &main));
        }
        app[editor].highlights().len() >= 3
    });
    let ctl = ext("Nav.NextUsage");
    f.app
        .with_taken_as::<Ide, _>(f.ide, |app, i| i.execute(app, ctl));
    assert_eq!(f.app[f.editor()].caret().line, 6);
}
