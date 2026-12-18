//! The borrow visualization in the IDE: toggles (Task 6), the explainer (Task 7), the ownership view (Task 10).

use super::*;
use ccl::widgetsets::text::TextWidgetset;

fn open() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(std::iter::empty::<&str>()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// What a server sends for one mutable variable at column 8 of `line`.
fn mutable_token(line: u32) -> crate::lsp::DecodedTokens {
    crate::lsp::DecodedTokens {
        tokens: vec![crate::lsp::DecodedToken {
            line,
            start_col: 8,
            len: 1,
            token_type: 0,
            modifiers: 1,
        }],
        legend: std::sync::Arc::new(lsp_types::SemanticTokensLegend {
            token_types: vec!["variable".into()],
            token_modifiers: vec!["mutable".into()],
        }),
    }
}

/// (menu item checked, tool button down) of a toggle command.
fn toggle_state(app: &App, ide: Handle<Ide>, cmd: IdeCommand) -> (bool, bool) {
    let i = &app[ide];
    let menu = i
        .menu_toggles
        .iter()
        .find(|(c, _)| *c == cmd)
        .and_then(|(_, id)| app.get::<MenuItem>(*id))
        .map(|m| m.checked())
        .expect("a menu item");
    let button = i
        .toggles
        .iter()
        .find(|(c, _)| *c == cmd)
        .and_then(|(_, id)| app.get::<ToolButton>(*id))
        .map(|b| b.down())
        .expect("a tool button");
    (menu, button)
}

fn run(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
}

#[test]
fn borrow_toggles_agree_with_menu_and_tool_bar() {
    let (mut app, ide) = open();
    // Saved settings of an earlier run must not decide this test: start from the defaults.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.settings.no_borrow_explainer = false;
        i.settings.ownership_view = false;
        i.show_borrow_toggles(app);
    });
    assert_eq!(
        toggle_state(&app, ide, IdeCommand::ToggleBorrowExplainer),
        (true, true)
    );
    assert_eq!(
        toggle_state(&app, ide, IdeCommand::ToggleOwnershipView),
        (false, false)
    );
    run(&mut app, ide, IdeCommand::ToggleOwnershipView);
    assert!(app[ide].settings.ownership_view);
    assert_eq!(
        toggle_state(&app, ide, IdeCommand::ToggleOwnershipView),
        (true, true)
    );
    run(&mut app, ide, IdeCommand::ToggleOwnershipView);
    assert!(!app[ide].settings.ownership_view);
    assert_eq!(
        toggle_state(&app, ide, IdeCommand::ToggleOwnershipView),
        (false, false)
    );
    run(&mut app, ide, IdeCommand::ToggleBorrowExplainer);
    assert!(app[ide].settings.no_borrow_explainer);
    assert_eq!(
        toggle_state(&app, ide, IdeCommand::ToggleBorrowExplainer),
        (false, false)
    );
    run(&mut app, ide, IdeCommand::ToggleBorrowExplainer);
    assert!(!app[ide].settings.no_borrow_explainer);
}

// ---- Task 7: the borrow-error explainer -------------------------------------------------------------------------

use std::path::{Path, PathBuf};

use crate::borrowviz::story::{DiagInput, RelatedInput, build_story};
use crate::lsp::{CharPos, CharRange};
use ccl::extra::CodeEdit;
use ccl::extra::codeedit::{Decorations, MarkColor, MarkRole};
use ccl::extra::{DiagnosticSeverity, EditorDiagnostic, RelatedInfo, TextPos, TextRange};

const MAIN: &str = "fn main() {\n    let mut v = vec![1];\n    let first = &v[0];\n    v.push(2);\n    println!(\"{first}\");\n}\n";

struct Fx {
    app: App,
    ide: Handle<Ide>,
    path: PathBuf,
    editor: Handle<CodeEdit>,
}

impl Fx {
    fn new(name: &str) -> Fx {
        Fx::with(name, MAIN)
    }

    fn with(name: &str, text: &str) -> Fx {
        Fx::in_app(name, text, open())
    }

    /// The IDE measured as a pixel widgetset measures, its editor `width` pixels wide.
    fn wide(name: &str, width: i32) -> Fx {
        let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        let mut fx = Fx::in_app(name, MAIN, (app, ide));
        fx.app[fx.editor].ctl.set_width(width);
        fx.app.sync();
        fx
    }

    fn in_app(name: &str, text: &str, (mut app, ide): (App, Handle<Ide>)) -> Fx {
        let dir =
            std::env::temp_dir().join(format!("forge_borrowviz_{}_{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let path = dir.join("src").join("main.rs");
        std::fs::write(&path, text).unwrap();
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.settings.no_borrow_explainer = false;
            i.settings.ownership_view = false;
            i.show_borrow_toggles(app);
            assert!(i.open_file(app, &path, None));
        });
        let editor = app[ide].active_editor(&app).unwrap();
        Fx {
            app,
            ide,
            path,
            editor,
        }
    }

    fn doc(&self) -> usize {
        self.app[self.ide]
            .docs
            .iter()
            .position(|d| d.path == self.path)
            .unwrap()
    }

    fn apply(&mut self, diags: Vec<EditorDiagnostic>) {
        self.app[self.editor].set_diagnostics(diags);
        let i = self.doc();
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| ide.borrow_diagnostics_applied(app, i));
    }

    fn layer(&self, name: &str) -> Option<Decorations> {
        self.app[self.ide].decorations_of(&self.app, &self.path, name)
    }

    fn with_ide(&mut self, f: impl FnOnce(&mut App, &mut Ide, &Path)) {
        let path = self.path.clone();
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| f(app, ide, &path));
    }
}

fn related(l: usize, a: usize, b: usize, message: &str) -> RelatedInfo {
    RelatedInfo {
        file: None,
        range: TextRange::on_line(l, a, b),
        message: message.into(),
    }
}

fn diagnostic(
    range: TextRange,
    severity: DiagnosticSeverity,
    code: &str,
    message: &str,
    rel: Vec<RelatedInfo>,
) -> EditorDiagnostic {
    EditorDiagnostic {
        range,
        severity,
        message: message.into(),
        source: Some("rustc".into()),
        code: Some(code.into()),
        related: rel,
    }
}

fn e0502() -> EditorDiagnostic {
    diagnostic(
        TextRange::on_line(3, 4, 13),
        DiagnosticSeverity::Error,
        "E0502",
        "cannot borrow `v` as mutable because it is also borrowed as immutable",
        vec![
            related(2, 16, 18, "immutable borrow occurs here"),
            related(4, 15, 22, "immutable borrow later used here"),
        ],
    )
}

fn roles(d: &Decorations) -> Vec<MarkColor> {
    let mut m = d.marks.clone();
    m.sort_by_key(|m| m.priority);
    m.iter().map(|m| m.color).collect()
}

#[test]
fn story_decorations_mark_region_points_and_conflict() {
    let r = |l1, c1, l2, c2| CharRange::new(CharPos::new(l1, c1), CharPos::new(l2, c2));
    let rel = |range, m: &str| RelatedInput {
        file: None,
        range,
        message: m.into(),
    };
    let story = build_story(&DiagInput {
        code: Some("E0502".into()),
        is_error: true,
        message: "cannot borrow `v` as mutable because it is also borrowed as immutable".into(),
        range: r(2, 4, 2, 10),
        related: vec![
            rel(r(1, 12, 1, 14), "immutable borrow occurs here"),
            rel(r(3, 20, 3, 21), "immutable borrow later used here"),
        ],
    })
    .unwrap();
    let (d, targets) = super::borrowviz::story_decorations(
        &story,
        2,
        Path::new("C:\\p\\main.rs"),
        5,
        &|_| 40,
        400,
    );
    use MarkColor::Role;
    assert_eq!(
        roles(&d),
        [
            Role(MarkRole::BorrowShared),
            Role(MarkRole::Related),
            Role(MarkRole::Related),
            Role(MarkRole::Conflict)
        ]
    );
    assert_eq!(d.virtual_lines.len(), 1);
    assert_eq!(d.virtual_lines[0].line, 2);
    assert!(
        d.virtual_lines[0]
            .text
            .starts_with("E0502: `v` is borrowed mutably and shared at the same time. Tip: "),
        "{}",
        d.virtual_lines[0].text
    );
    assert_eq!(d.virtual_lines[0].parts.len(), 3);
    assert_eq!(targets.len(), 2);
}

#[test]
fn story_rows_keep_every_word_and_tag_within_the_room() {
    let parts: Vec<(String, u64)> = [
        "E0502: `v` is borrowed mutably and shared at the same time. Tip: Finish using the first borrow before the conflicting one starts.",
        "-> line 3: immutable borrow occurs here",
        "-> line 5: immutable borrow later used here",
    ]
    .iter()
    .enumerate()
    .map(|(i, t)| (t.to_string(), i as u64))
    .collect();
    for room in [40, 60, 100, 400] {
        let rows = super::borrowviz::story_rows(&parts, room);
        for r in &rows {
            let width: usize =
                r.iter().map(|(t, _)| t.chars().count()).sum::<usize>() + 3 * (r.len() - 1);
            assert!(width <= room, "{r:?} is wider than {room}");
        }
        for (text, tag) in &parts {
            let words: Vec<&str> = rows
                .iter()
                .flatten()
                .filter(|(_, t)| t == tag)
                .flat_map(|(t, _)| t.split_whitespace())
                .collect();
            assert_eq!(
                words,
                text.split_whitespace().collect::<Vec<_>>(),
                "room {room}"
            );
        }
    }
    assert_eq!(
        super::borrowviz::story_rows(&parts, 400).len(),
        1,
        "one row when it fits"
    );
}

#[test]
fn the_story_fits_the_editor_of_a_1600_pixel_wide_window() {
    // The editor of the default layout in a 1600 x 900 window (the tutorial videos' size).
    let mut fx = Fx::wide("fit", 1030);
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 3));
    let story = fx
        .layer(super::borrowviz::BORROW_STORY_LAYER)
        .expect("a story");
    let e = &fx.app[fx.editor];
    for v in &story.virtual_lines {
        let room = e.virtual_line_room(v.line);
        assert!(
            v.text.chars().count() <= room,
            "cut after {room} characters: {:?}",
            v.text
        );
    }
    let all: Vec<&str> = story
        .virtual_lines
        .iter()
        .map(|v| v.text.as_str())
        .collect();
    assert!(
        all.join(" ")
            .contains("Tip: Finish using the first borrow before the conflicting one starts."),
        "{all:?}"
    );
}

#[test]
fn cargo_check_findings_reach_the_editor_and_the_explainer() {
    let mut fx = Fx::new("checker");
    fx.with_ide(|app, ide, path| {
        ide.set_checker_findings(app, vec![(path.to_path_buf(), e0502())])
    });
    assert_eq!(fx.app[fx.editor].diagnostics().len(), 1);
    let markers = fx
        .layer(super::borrowviz::BORROW_MARKERS_LAYER)
        .expect("a marker layer");
    assert_eq!(markers.gutter.len(), 1);
    // An edit makes them stale.
    fx.with_ide(|app, ide, path| ide.drop_checker_findings(app, path));
    assert!(fx.app[fx.editor].diagnostics().is_empty());
}

#[test]
fn explainable_errors_get_one_marker_and_others_none() {
    let mut fx = Fx::new("markers");
    fx.apply(vec![
        e0502(),
        diagnostic(
            TextRange::on_line(2, 16, 18),
            DiagnosticSeverity::Hint,
            "E0502",
            "immutable borrow occurs here",
            vec![],
        ),
        diagnostic(
            TextRange::on_line(4, 15, 22),
            DiagnosticSeverity::Hint,
            "E0502",
            "immutable borrow later used here",
            vec![],
        ),
        diagnostic(
            TextRange::on_line(1, 4, 9),
            DiagnosticSeverity::Error,
            "E0308",
            "mismatched types",
            vec![],
        ),
    ]);
    let markers = fx
        .layer(super::borrowviz::BORROW_MARKERS_LAYER)
        .expect("a marker layer");
    assert_eq!(markers.gutter.len(), 1);
    assert_eq!(markers.gutter[0].line, 3);
}

#[test]
fn clicking_the_marker_toggles_the_story() {
    let mut fx = Fx::new("toggle");
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 3));
    let story = fx
        .layer(super::borrowviz::BORROW_STORY_LAYER)
        .expect("a story");
    assert!(!story.marks.is_empty());
    assert!(!story.virtual_lines.is_empty());
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 3));
    assert!(
        fx.layer(super::borrowviz::BORROW_STORY_LAYER)
            .is_none_or(|d| d.is_empty())
    );
}

#[test]
fn editing_clears_the_story_and_the_next_diagnostics_rebuild_it() {
    let mut fx = Fx::new("edit");
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 3));
    let editor = fx.editor;
    fx.app
        .with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    fx.app
        .with_taken_as::<Ide, _>(fx.ide, |app, ide| ide.doc_changed(app, editor.id()));
    assert!(
        fx.layer(super::borrowviz::BORROW_STORY_LAYER)
            .is_none_or(|d| d.is_empty())
    );
    fx.app[editor].set_modified(false);
    fx.apply(vec![e0502()]);
    assert!(
        fx.layer(super::borrowviz::BORROW_STORY_LAYER)
            .is_some_and(|d| !d.marks.is_empty())
    );
}

#[test]
fn unsaved_changes_keep_the_story_from_stale_diagnostics() {
    let mut fx = Fx::new("unsaved");
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 3));
    let editor = fx.editor;
    fx.app
        .with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    fx.app
        .with_taken_as::<Ide, _>(fx.ide, |app, ide| ide.doc_changed(app, editor.id()));
    assert!(fx.app[editor].modified());
    // rust-analyzer republishes the last check's errors: the story stays hidden, the markers follow.
    fx.apply(vec![e0502()]);
    assert!(
        fx.layer(super::borrowviz::BORROW_STORY_LAYER)
            .is_none_or(|d| d.is_empty())
    );
    assert_eq!(
        fx.layer(super::borrowviz::BORROW_MARKERS_LAYER)
            .map(|d| d.gutter.len()),
        Some(1)
    );
    assert!(fx.app[fx.ide].borrow.story.is_some());
    // Nor does a click open one.
    fx.with_ide(|app, ide, path| {
        ide.borrow.story = None;
        ide.toggle_borrow_story(app, path, 3);
    });
    assert!(
        fx.layer(super::borrowviz::BORROW_STORY_LAYER)
            .is_none_or(|d| d.is_empty())
    );
    assert!(fx.app[fx.ide].borrow.story.is_none());
}

#[test]
fn a_jump_part_moves_the_caret_to_the_related_location() {
    let mut fx = Fx::new("jump");
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| {
        ide.toggle_borrow_story(app, path, 3);
        ide.borrow_story_clicked(app, path, 1);
    });
    let editor = fx.app[fx.ide].active_editor(&fx.app).unwrap();
    assert_eq!(fx.app[editor].caret(), TextPos::new(2, 16));
}

#[test]
fn explainer_off_leaves_no_layers_and_does_nothing() {
    let mut fx = Fx::new("off");
    fx.apply(vec![e0502()]);
    fx.with_ide(|app, ide, path| {
        ide.toggle_borrow_story(app, path, 3);
        ide.execute(app, IdeCommand::ToggleBorrowExplainer);
    });
    assert!(fx.layer(super::borrowviz::BORROW_MARKERS_LAYER).is_none());
    assert!(fx.layer(super::borrowviz::BORROW_STORY_LAYER).is_none());
    assert!(fx.app[fx.ide].borrow.story.is_none());
    fx.apply(vec![e0502()]);
    assert!(fx.layer(super::borrowviz::BORROW_MARKERS_LAYER).is_none());
    fx.with_ide(|app, ide, _| ide.execute(app, IdeCommand::ToggleBorrowExplainer));
}

#[test]
fn explain_at_caret_without_an_error_says_so() {
    let mut fx = Fx::new("caret");
    fx.apply(vec![e0502()]);
    fx.app[fx.editor].set_caret(TextPos::new(0, 0), false);
    fx.with_ide(|app, ide, _| ide.explain_borrow_error_at_caret(app));
    assert_eq!(
        fx.app[fx.ide].last_message,
        "No borrow-checker error on this line."
    );
}

#[test]
fn out_of_range_diagnostic_draws_nothing_past_the_text() {
    let mut fx = Fx::new("range");
    fx.apply(vec![diagnostic(
        TextRange::on_line(99, 4, 13),
        DiagnosticSeverity::Error,
        "E0502",
        "cannot borrow `v` as mutable because it is also borrowed as immutable",
        vec![
            related(99, 1, 3, "immutable borrow occurs here"),
            related(2, 16, 99, "later used here"),
        ],
    )]);
    fx.with_ide(|app, ide, path| ide.toggle_borrow_story(app, path, 99));
    let lines: Vec<String> = MAIN.lines().map(str::to_string).collect();
    if let Some(d) = fx.layer(super::borrowviz::BORROW_STORY_LAYER) {
        for m in &d.marks {
            assert!(m.range.end.line < lines.len() + 1, "{m:?}");
            let len = lines.get(m.range.end.line).map_or(0, |l| l.chars().count());
            assert!(m.range.end.col <= len, "{m:?}");
        }
    }
}

// ---- Task 10: the ownership view --------------------------------------------------------------------------------

use super::borrowviz::{APPROX_FOOTER, OWNERSHIP_LAYER, ownership_decorations};
use crate::borrowviz::ownership::{BindingView, Copyness, OwnKind, OwnMark};
use ccl::extra::codeedit::MarkStyle;

const OWN: &str = "fn main() {\n    let s = String::new();\n    let t = s;\n    drop(t);\n}\n";

impl Fx {
    /// The ownership view on, without a delay, and the caret at `caret`.
    fn ownership_on(&mut self, caret: TextPos) {
        self.with_ide(|app, ide, _| {
            ide.settings.features.set("borrow.ownership.delay_ms", "0");
            if !ide.ownership_view_on() {
                ide.execute(app, IdeCommand::ToggleOwnershipView);
            }
        });
        self.app[self.editor].set_caret(caret, false);
    }

    fn idle(&mut self) {
        self.with_ide(|app, ide, _| ide.ownership_idle(app));
    }

    /// Runs the queued background results until `done` or 10 s.
    fn pump_until(&mut self, done: impl Fn(&Fx) -> bool) -> bool {
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(10) {
            self.app.process_messages();
            if done(self) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    fn view_off(&mut self) {
        self.with_ide(|app, ide, _| {
            if ide.ownership_view_on() {
                ide.execute(app, IdeCommand::ToggleOwnershipView);
            }
        });
    }
}

#[test]
fn ownership_decorations_say_possible_unless_the_compiler_confirms() {
    let r = |l1, c1, l2, c2| CharRange::new(CharPos::new(l1, c1), CharPos::new(l2, c2));
    let view = BindingView {
        name: "s".into(),
        decl: r(1, 8, 1, 9),
        uses: vec![r(3, 9, 3, 10)],
        copy: Copyness::NotCopy,
        marks: vec![OwnMark {
            range: r(3, 9, 3, 10),
            kind: OwnKind::PossibleConflict,
            note: "possible use after move: `s` was moved at line 3".into(),
        }],
    };
    let d = ownership_decorations(&view, &|_| None);
    assert_eq!(d.marks[0].style, MarkStyle::Dotted);
    assert!(d.marks[0].hover.starts_with("possible"));
    assert!(d.marks[0].hover.ends_with(APPROX_FOOTER));
    let d = ownership_decorations(&view, &|_| Some("E0382".into()));
    assert_eq!(d.marks[0].style, MarkStyle::Wavy);
    assert!(
        d.marks[0]
            .hover
            .contains("(the compiler reports E0382 here)")
    );
    assert!(!d.marks[0].hover.contains("possible"));
}

#[test]
fn ownership_view_off_does_no_work() {
    let mut fx = Fx::with("own_off", OWN);
    fx.view_off();
    fx.app[fx.editor].set_caret(TextPos::new(1, 8), false);
    for _ in 0..3 {
        fx.idle();
    }
    assert!(fx.layer(OWNERSHIP_LAYER).is_none());
    assert!(fx.app[fx.ide].borrow.facts.is_empty());
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 0);
    fx.with_ide(|_, ide, path| ide.borrow_capture_tokens(path, &mutable_token(1)));
    assert!(fx.app[fx.ide].borrow.facts.is_empty());
}

#[test]
fn ownership_view_marks_the_variable_under_the_caret() {
    let mut fx = Fx::with("own_marks", OWN);
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert!(fx.pump_until(|fx| fx.layer(OWNERSHIP_LAYER).is_some()));
    let d = fx.layer(OWNERSHIP_LAYER).unwrap();
    assert!(
        d.marks
            .iter()
            .any(|m| m.color == MarkColor::Role(MarkRole::Moved) && m.range.start.line == 2)
    );
    assert!(d.marks.iter().all(|m| m.hover.ends_with(APPROX_FOOTER)));
    assert_eq!(
        fx.app[fx.ide].last_message,
        "Ownership of `s` (approximate)"
    );
    fx.view_off();
}

#[test]
fn ownership_result_after_toggle_off_is_dropped() {
    let mut fx = Fx::with("own_drop", OWN);
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 1);
    fx.view_off();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_millis(300) {
        fx.app.process_messages();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(fx.layer(OWNERSHIP_LAYER).is_none());
    assert!(fx.app[fx.ide].borrow.ownership.cache.is_none());
}

#[test]
fn too_large_function_is_skipped_with_a_status() {
    let mut fx = Fx::with("own_large", OWN);
    fx.with_ide(|_, ide, _| {
        ide.settings
            .features
            .set("borrow.ownership.max_fn_lines", "2")
    });
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert!(fx.pump_until(|fx| {
        fx.app[fx.ide]
            .last_message
            .starts_with("Ownership view skipped: the function has")
    }));
    assert!(fx.layer(OWNERSHIP_LAYER).is_none());
    fx.with_ide(|_, ide, _| {
        ide.settings
            .features
            .set("borrow.ownership.max_fn_lines", "")
    });
    fx.view_off();
}

#[test]
fn typing_clears_the_ownership_marks() {
    let mut fx = Fx::with("own_typing", OWN);
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert!(fx.pump_until(|fx| fx.layer(OWNERSHIP_LAYER).is_some()));
    let editor = fx.editor;
    fx.app
        .with_taken_as::<CodeEdit, _>(editor, |app, e| e.insert_text(app, "x"));
    fx.app
        .with_taken_as::<Ide, _>(fx.ide, |app, ide| ide.doc_changed(app, editor.id()));
    assert!(fx.layer(OWNERSHIP_LAYER).is_none_or(|d| d.is_empty()));
    fx.view_off();
}

#[test]
fn caret_moves_inside_the_same_function_reuse_the_analysis() {
    let mut fx = Fx::with("own_cache", OWN);
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert!(fx.pump_until(|fx| fx.layer(OWNERSHIP_LAYER).is_some()));
    fx.app[fx.editor].set_caret(TextPos::new(2, 8), false);
    fx.idle();
    fx.idle();
    assert_eq!(
        fx.app[fx.ide].last_message,
        "Ownership of `t` (approximate)"
    );
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 1);
    fx.view_off();
}

#[test]
fn new_facts_refresh_the_cached_analysis() {
    let mut fx = Fx::with("own_facts", OWN);
    fx.ownership_on(TextPos::new(1, 8));
    fx.idle();
    fx.idle();
    assert!(fx.pump_until(|fx| fx.layer(OWNERSHIP_LAYER).is_some()));
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 1);
    let hint = vec![(TextPos::new(1, 9), ": String".to_string())];
    fx.with_ide(|_, ide, path| ide.borrow_capture_type_hints(path, hint.clone()));
    fx.idle();
    fx.idle();
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 2);
    // The same facts again change nothing.
    assert!(fx.pump_until(|fx| fx.app[fx.ide].borrow.ownership.cache.is_some()));
    fx.with_ide(|_, ide, path| ide.borrow_capture_type_hints(path, hint));
    fx.idle();
    fx.idle();
    assert_eq!(fx.app[fx.ide].borrow.ownership.jobs_started, 2);
    fx.view_off();
}

fn facts_of(fx: &Fx, path: &Path) -> Option<crate::borrowviz::facts::TypeFacts> {
    fx.app[fx.ide]
        .borrow
        .facts
        .iter()
        .find(|(p, _)| p.as_path() == path)
        .map(|(_, f)| f.clone())
}

#[test]
fn facts_are_kept_per_open_file() {
    let mut fx = Fx::with("own_two", OWN);
    let other = fx.path.with_file_name("lib.rs");
    std::fs::write(&other, OWN).unwrap();
    fx.with_ide(|app, ide, _| assert!(ide.open_file(app, &other, None)));
    fx.ownership_on(TextPos::new(1, 8));
    let hint = vec![(TextPos::new(1, 9), ": String".to_string())];
    let o = other.clone();
    fx.with_ide(|_, ide, path| {
        ide.borrow_capture_tokens(path, &mutable_token(1));
        ide.borrow_capture_type_hints(path, hint);
        ide.borrow_capture_tokens(&o, &mutable_token(2));
        ide.borrow_capture_tokens(Path::new("C:\\not\\open.rs"), &mutable_token(3));
    });
    let mine = facts_of(&fx, &fx.path).expect("the first file's facts");
    assert_eq!(mine.tokens.len(), 1);
    assert_eq!(mine.type_hints.len(), 1);
    assert_eq!(
        facts_of(&fx, &other)
            .expect("the second file's facts")
            .tokens[0]
            .pos
            .line,
        2
    );
    assert_eq!(fx.app[fx.ide].borrow.facts.len(), 2);
    // An empty answer replaces the last one.
    fx.with_ide(|_, ide, path| ide.borrow_capture_type_hints(path, Vec::new()));
    assert!(facts_of(&fx, &fx.path).unwrap().type_hints.is_empty());
    fx.view_off();
    assert!(fx.app[fx.ide].borrow.facts.is_empty());
}

#[test]
fn switching_the_view_on_asks_for_the_open_rust_files_facts() {
    let mut fx = Fx::with("own_ask", OWN);
    fx.view_off();
    assert_eq!(fx.app[fx.ide].borrow.ownership.facts_asked, 0);
    fx.ownership_on(TextPos::new(1, 8));
    assert_eq!(fx.app[fx.ide].borrow.ownership.facts_asked, 1);
    fx.view_off();
}
