//! The borrow explainer and the ownership view with a real rust-analyzer: the errors of `cargo check` keep their `?`
//! markers while the server answers the editor's other requests, and the variable under the caret is marked.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, DiagnosticSeverity, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{Ide, IdeCommand};

const MAIN: &str = "fn moved_while_borrowed() {
    let text = String::from(\"hello\");
    let view = &text;
    let moved = text;
    println!(\"{view} {moved}\");
}

fn tour() {
    let mut log = String::from(\"start\");
    let peek = &log;
    println!(\"{peek}\");
    let edit = &mut log;
    edit.push_str(\" more\");
    let owned = log;
    println!(\"{owned}\");
}

fn main() {
    moved_while_borrowed();
    tour();
}
";

struct Fx {
    app: App,
    ide: Handle<Ide>,
    editor: Handle<CodeEdit>,
    main: PathBuf,
}

impl Fx {
    fn open(name: &str) -> Fx {
        final_forge::register_languages();
        assert!(
            final_forge::lsp::rust_analyzer_path().is_some(),
            "rust-analyzer is not installed"
        );
        let dir =
            std::env::temp_dir().join(format!("ff_borrowviz_real_{}_{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"borrow_real\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
        )
        .unwrap();
        let main = dir.join("src").join("main.rs");
        std::fs::write(&main, MAIN).unwrap();
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = final_forge::open_ide(&mut app, None);
        app.show_form(ide);
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_project_root(app, Some(dir.clone()));
            i.open_file(app, &main, None);
        });
        let editor = app[ide].docs[0].editor;
        Fx {
            app,
            ide,
            editor,
            main,
        }
    }

    fn run(&mut self, cmd: IdeCommand) {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, i| i.execute(app, cmd));
    }

    fn pump_for(&mut self, secs: u64) {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            self.app.pump(1);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn pump_until(&mut self, secs: u64, what: &str, done: impl Fn(&Fx) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while !done(self) {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            self.app.pump(1);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The codes of the errors (rust-analyzer adds hints with the same code at the related places).
    fn codes(&self) -> Vec<String> {
        let mut codes: Vec<String> = self.app[self.editor]
            .diagnostics()
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .filter_map(|d| d.code.clone())
            .collect();
        codes.dedup();
        codes
    }

    fn marker_lines(&self) -> Vec<usize> {
        self.app[self.ide]
            .decorations_of(&self.app, &self.main, "borrow.markers")
            .map_or_else(Vec::new, |d| d.gutter.iter().map(|g| g.line).collect())
    }

    fn ownership_marks(&self) -> usize {
        self.app[self.ide]
            .decorations_of(&self.app, &self.main, "borrow.ownership")
            .map_or(0, |d| d.marks.len())
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = self
            .main
            .parent()
            .and_then(Path::parent)
            .map(std::fs::remove_dir_all);
    }
}

/// rust-analyzer offers pulled diagnostics without being asked to, and what it answers leaves out `cargo check`'s:
/// the answers must not erase the errors it published.
#[test]
#[ignore = "external: rust-analyzer"]
fn borrow_errors_keep_their_markers_while_the_server_works() {
    let mut fx = Fx::open("explainer");
    fx.run(IdeCommand::Save);
    fx.pump_until(180, "the borrow error", |fx| {
        fx.codes().iter().any(|c| c == "E0505")
    });
    assert_eq!(fx.marker_lines(), [3]);
    // The decoration requests that follow a load, a save or a scroll.
    let main = fx.main.clone();
    for _ in 0..3 {
        fx.app
            .with_taken_as::<Ide, _>(fx.ide, |app, i| i.request_decorations(app, &main));
        fx.pump_for(2);
        assert_eq!(fx.codes(), ["E0505"], "the checker's error was dropped");
        assert_eq!(fx.marker_lines(), [3]);
    }
    fx.app
        .with_taken_as::<Ide, _>(fx.ide, |app, i| i.toggle_borrow_story(app, &main, 3));
    let story = fx.app[fx.ide]
        .decorations_of(&fx.app, &main, "borrow.story")
        .expect("the story is drawn");
    assert!(
        !story.marks.is_empty() && story.virtual_lines.len() == 1,
        "{story:?}"
    );
}

#[test]
#[ignore = "external: rust-analyzer"]
fn the_ownership_view_marks_the_variable_under_the_caret() {
    let mut fx = Fx::open("ownership");
    if !fx.app[fx.ide].ownership_view_on() {
        fx.run(IdeCommand::ToggleOwnershipView);
    }
    fx.pump_until(180, "the server's type hints", |fx| {
        !fx.app[fx.ide].borrow.facts.is_empty()
    });
    fx.app[fx.editor].set_caret(TextPos::new(8, 14), false);
    fx.pump_until(10, "the ownership marks", |fx| fx.ownership_marks() > 0);
    fx.pump_for(3);
    assert!(
        fx.ownership_marks() > 0,
        "the marks went away while the caret rested"
    );
}
