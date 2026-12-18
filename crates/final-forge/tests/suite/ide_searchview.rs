//! Find in Files as a view, headless: the search runs on a worker and streams its results into a
//! tree of files and matches; the toggles, the replacement shown on the matches, replacing one
//! match / a file / everything (open files in their editors with one undo step, others on disk),
//! the diff preview, dismissing, stepping through the results, the history and the search editor.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::IdeFeature;
use final_forge::designer::ide::features::scm::ScmFeature;
use final_forge::designer::ide::features::searchview::SearchViewFeature;
use final_forge::designer::ide::features::{self, ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::workspace::{FindOptions, SearchHit};

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// A project: `src/main.rs`, `src/unit1.rs` (three `run`s), `notes.md` (one), a binary file.
fn project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_searchview_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {\n    run();\n}\n").unwrap();
    std::fs::write(
        dir.join("src/unit1.rs"),
        "pub fn run() {\n    let Run = 1;\n    run(); run();\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.md"), "run it\r\nsecond line\r\n").unwrap();
    std::fs::write(dir.join("blob.bin"), b"run\0\0\0").unwrap();
    dir
}

fn open_project(app: &mut App, ide: Handle<Ide>, dir: &Path) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    app.pump(2);
}

fn search(app: &mut App, ide: Handle<Ide>, query: &str, opts: FindOptions) {
    search_with(app, ide, query, opts, "", "", "");
}

fn search_with(
    app: &mut App,
    ide: Handle<Ide>,
    query: &str,
    opts: FindOptions,
    replace: &str,
    include: &str,
    exclude: &str,
) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.search_view_search(app, query, opts, replace, include, exclude)
    });
    pump_until(app, "the search to finish", |app| {
        app[ide].search_view_done()
    });
    // One more turn for the last queued batch.
    app.pump(2);
}

/// Pumps until `done` holds, within 30 s: the search worker may get little CPU on a loaded
/// machine, so this waits for the condition, not for a number of turns.
fn pump_until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        app.pump(1);
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

fn rows(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide].search_view_rows(app)
}

fn act(app: &mut App, ide: Handle<Ide>, row: usize, what: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.search_view_act(app, row, what));
    app.pump(2);
}

#[test]
fn results_stream_into_a_tree_of_files_and_matches() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("tree");
    open_project(&mut app, ide, &dir);
    search(&mut app, ide, "run", FindOptions::default());
    let r = rows(&app, ide);
    assert!(
        r[0].starts_with("Found")
            || r[0].contains("results in 3 files")
            || r[0].contains("in 3 files"),
        "{r:?}"
    );
    assert!(r[0].contains("6 results in 3 files"), "{r:?}");
    // Files in path order with their counts; matches indented under them, one per match.
    let files: Vec<&String> = r
        .iter()
        .filter(|l| l.starts_with(char::is_alphabetic) && l.contains("   ("))
        .collect();
    assert_eq!(files.len(), 3, "{r:?}");
    assert!(files[0].starts_with("notes.md   (1)"), "{r:?}");
    assert!(
        r.iter()
            .any(|l| l.contains("src") && l.contains("unit1.rs") && l.ends_with("(4)")),
        "{r:?}"
    );
    assert!(r.iter().any(|l| l == "  1: run it"), "{r:?}");
    assert!(
        r.iter()
            .any(|l| l.starts_with("  3: ") || l.starts_with("  4: ")),
        "{r:?}"
    );
    // The binary file is not searched.
    assert!(!r.iter().any(|l| l.contains("blob.bin")), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_finished_search_does_not_start_again_by_itself() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("again");
    open_project(&mut app, ide, &dir);
    search_with(&mut app, ide, "run", FindOptions::default(), "", "*.md", "");
    let first = rows(&app, ide);
    assert!(first[0].contains("1 result in 1 file"), "{first:?}");
    // The boxes' change events arrive after the search started; they must not start the
    // search-as-you-type one (350 ms after a change) for the same text.  A timed window on purpose:
    // it has to outlast that delay.
    let end = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < end {
        app.pump(1);
        assert!(
            app[ide].search_view_done() && rows(&app, ide) == first,
            "the search started again: {:?}",
            rows(&app, ide)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_toggles_change_what_matches_and_a_bad_regex_says_so() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("toggles");
    open_project(&mut app, ide, &dir);
    search(
        &mut app,
        ide,
        "Run",
        FindOptions {
            match_case: true,
            ..Default::default()
        },
    );
    assert!(
        rows(&app, ide)[0].contains("1 result in 1 file"),
        "{:?}",
        rows(&app, ide)
    );
    search(
        &mut app,
        ide,
        "run",
        FindOptions {
            whole_word: true,
            match_case: true,
            ..Default::default()
        },
    );
    assert!(
        rows(&app, ide)[0].contains("5 results in 3 files"),
        "{:?}",
        rows(&app, ide)
    );
    search(
        &mut app,
        ide,
        r"r.n\(\)",
        FindOptions {
            regex: true,
            ..Default::default()
        },
    );
    assert!(
        rows(&app, ide)[0].contains("results in"),
        "{:?}",
        rows(&app, ide)
    );
    search(
        &mut app,
        ide,
        "run(",
        FindOptions {
            regex: true,
            ..Default::default()
        },
    );
    let r = rows(&app, ide);
    assert!(
        r[0].to_lowercase().contains("bad regular expression"),
        "{r:?}"
    );
    assert_eq!(r.len(), 1, "no results under an error: {r:?}");
    // Include / exclude.
    search_with(&mut app, ide, "run", FindOptions::default(), "", "*.md", "");
    assert!(
        rows(&app, ide)[0].contains("1 result in 1 file"),
        "{:?}",
        rows(&app, ide)
    );
    search_with(
        &mut app,
        ide,
        "run",
        FindOptions::default(),
        "",
        "",
        "*.md, src/main.rs",
    );
    assert!(
        rows(&app, ide)[0].contains("4 results in 1 file"),
        "{:?}",
        rows(&app, ide)
    );
    // Nothing found.
    search(&mut app, ide, "zzzz", FindOptions::default());
    assert!(
        rows(&app, ide)[0].to_lowercase().contains("no results"),
        "{:?}",
        rows(&app, ide)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_files_are_searched_as_they_are_in_the_editor() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("open");
    open_project(&mut app, ide, &dir);
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;
    app[editor].set_text("fn main() {\n    unsaved_marker();\n}\n");
    search(&mut app, ide, "unsaved_marker", FindOptions::default());
    let r = rows(&app, ide);
    assert!(r[0].contains("1 result in 1 file"), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_typed_replacement_shows_on_every_match() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("shown");
    open_project(&mut app, ide, &dir);
    search_with(
        &mut app,
        ide,
        "run",
        FindOptions::default(),
        "go",
        "*.md",
        "",
    );
    // The node text holds the old and the new text for the draw handler; the plain row reads as the line.
    let r = rows(&app, ide);
    assert!(r.iter().any(|l| l == "  1: run it"), "{r:?}");
    assert_eq!(
        app[ide].search_view_replacements(&app),
        vec![Some("go".to_string())]
    );
    // Without a replacement typed none is shown.
    search(&mut app, ide, "run", FindOptions::default());
    assert!(
        app[ide]
            .search_view_replacements(&app)
            .iter()
            .all(Option::is_none)
    );
    // A regex replacement is expanded per match.
    search_with(
        &mut app,
        ide,
        r"(\w+) it",
        FindOptions {
            regex: true,
            ..Default::default()
        },
        "it $1",
        "*.md",
        "",
    );
    assert_eq!(
        app[ide].search_view_replacements(&app),
        vec![Some("it run".to_string())]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn replace_one_match_a_file_or_everything_on_disk_and_in_editors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("replace");
    open_project(&mut app, ide, &dir);
    search_with(&mut app, ide, "run", FindOptions::default(), "go", "", "");
    let r = rows(&app, ide);
    // Replace the first match of unit1.rs: its row index in the tree order (files then matches).
    let unit1_file = r.iter().position(|l| l.contains("unit1.rs")).unwrap() - 1; // minus the header
    act(&mut app, ide, unit1_file + 1, "replace");
    let text = std::fs::read_to_string(dir.join("src/unit1.rs")).unwrap();
    assert_eq!(
        text, "pub fn go() {\n    let Run = 1;\n    run(); run();\n}\n",
        "only the first match"
    );
    let r = rows(&app, ide);
    assert!(r[0].contains("5 results in 3 files"), "{r:?}");
    // A match later on the same line is still found where it is now (columns follow the change).
    act(&mut app, ide, unit1_file + 1, "replace");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/unit1.rs")).unwrap(),
        "pub fn go() {\n    let go = 1;\n    run(); run();\n}\n"
    );
    // The whole file.
    act(&mut app, ide, unit1_file, "replace");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/unit1.rs")).unwrap(),
        "pub fn go() {\n    let go = 1;\n    go(); go();\n}\n"
    );
    let r = rows(&app, ide);
    assert!(
        !r.iter().any(|l| l.contains("unit1.rs")),
        "a replaced file leaves the results: {r:?}"
    );
    // Everything left: main.rs is open in an editor (one undo step), notes.md keeps its CRLF.
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let (total, files) = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.search_view_replace_all_unasked(app))
        .unwrap();
    assert_eq!((total, files), (2, 2));
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path.ends_with("main.rs"))
        .unwrap()
        .editor;
    assert_eq!(app[editor].text(), "fn main() {\n    go();\n}\n");
    assert_eq!(
        std::fs::read(dir.join("src/main.rs")).unwrap(),
        b"fn main() {\n    run();\n}\n",
        "the editor's change is not saved"
    );
    assert_eq!(
        std::fs::read(dir.join("notes.md")).unwrap(),
        b"go it\r\nsecond line\r\n"
    );
    app.with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.undo(app));
    assert_eq!(
        app[editor].text(),
        "fn main() {\n    run();\n}\n",
        "one undo step"
    );
    assert!(
        rows(&app, ide)[0].to_lowercase().contains("no results"),
        "{:?}",
        rows(&app, ide)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dismissed_matches_are_not_replaced_and_empty_files_leave_the_tree() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("dismiss");
    open_project(&mut app, ide, &dir);
    search_with(&mut app, ide, "run", FindOptions::default(), "go", "", "");
    let r = rows(&app, ide);
    let notes = r.iter().position(|l| l.starts_with("notes.md")).unwrap() - 1;
    act(&mut app, ide, notes, "dismiss");
    let r = rows(&app, ide);
    assert!(!r.iter().any(|l| l.starts_with("notes.md")), "{r:?}");
    assert!(r[0].contains("5 results in 2 files"), "{r:?}");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.search_view_replace_all_unasked(app));
    assert_eq!(
        std::fs::read(dir.join("notes.md")).unwrap(),
        b"run it\r\nsecond line\r\n",
        "a dismissed match is left alone"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_preview_is_a_diff_of_the_file_with_the_replacement_and_changes_nothing() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("preview");
    open_project(&mut app, ide, &dir);
    search_with(
        &mut app,
        ide,
        "run",
        FindOptions::default(),
        "go",
        "*.md",
        "",
    );
    act(&mut app, ide, 0, "preview");
    let titles =
        with_feature::<ScmFeature, _>(&mut app, ide.id(), |f, _, _| f.diff_titles()).unwrap();
    assert!(
        titles
            .iter()
            .any(|t| t.contains("notes.md") && t.contains("replace preview")),
        "{titles:?}"
    );
    assert_eq!(
        std::fs::read(dir.join("notes.md")).unwrap(),
        b"run it\r\nsecond line\r\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_next_and_previous_result_commands_open_the_matches_in_order() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("step");
    open_project(&mut app, ide, &dir);
    search(&mut app, ide, "run", FindOptions::default());
    let go = |app: &mut App, id: &'static str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(id)))
        });
        app.pump(2);
    };
    go(&mut app, "Search.NextResult");
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_path(app))
        .flatten()
        .unwrap();
    assert!(active.ends_with("notes.md"), "{active:?}");
    go(&mut app, "Search.NextResult");
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_path(app))
        .flatten()
        .unwrap();
    assert!(active.ends_with("main.rs"), "{active:?}");
    go(&mut app, "Search.PreviousResult");
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_path(app))
        .flatten()
        .unwrap();
    assert!(active.ends_with("notes.md"), "{active:?}");
    // Past the first goes round to the last.
    go(&mut app, "Search.PreviousResult");
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_path(app))
        .flatten()
        .unwrap();
    assert!(active.ends_with("unit1.rs"), "{active:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_list_from_the_language_server_shows_in_the_same_tree() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("list");
    open_project(&mut app, ide, &dir);
    let hits = vec![
        SearchHit {
            path: dir.join("src/main.rs"),
            line: 2,
            column: 5,
            len: 3,
            line_text: "    run();".into(),
        },
        SearchHit {
            path: dir.join("src/unit1.rs"),
            line: 1,
            column: 8,
            len: 3,
            line_text: "pub fn run() {".into(),
        },
    ];
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.show_search_results(app, "References to run", &dir, hits)
    });
    let r = rows(&app, ide);
    assert!(
        r[0].starts_with("References to run: 2 results in 2 files"),
        "{r:?}"
    );
    act(&mut app, ide, 4, "replace");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/unit1.rs")).unwrap(),
        "pub fn run() {\n    let Run = 1;\n    run(); run();\n}\n",
        "a list is never replaced"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_results_open_as_a_text_document_that_leads_back_to_the_code() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("editor");
    let settings = dir.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    open_project(&mut app, ide, &dir);
    search(&mut app, ide, "run", FindOptions::default());
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Search.OpenInEditor")))
    });
    app.pump(3);
    let editor = app[ide]
        .active_editor(&app)
        .expect("the search editor is in front");
    let text = app[editor].text();
    assert!(text.starts_with("# Query: run\n"), "{text}");
    assert!(text.contains("notes.md:\n  1: run it\n"), "{text}");
    // The caret on a result line opens its file at that line.
    let line = text
        .lines()
        .position(|l| l.contains("let Run = 1;"))
        .unwrap();
    app[editor].set_caret(TextPos::new(line, 4), false);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Search.OpenResultAtCaret")))
    });
    app.pump(3);
    let active = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_path(app))
        .flatten()
        .unwrap();
    assert!(active.ends_with("unit1.rs"), "{active:?}");
    let e = app[ide].active_editor(&app).unwrap();
    assert_eq!(app[e].caret().line, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn searches_are_remembered_and_the_boxes_come_back_as_they_were() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("history");
    let settings = dir.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings.clone()));
    open_project(&mut app, ide, &dir);
    search(&mut app, ide, "run", FindOptions::default());
    search(&mut app, ide, "second", FindOptions::default());
    let saved = app[ide]
        .feature_setting("find.history")
        .unwrap_or_default()
        .to_string();
    assert_eq!(saved, "second\trun");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn find_in_files_goes_to_the_view_and_the_commands_are_registered() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("claim");
    open_project(&mut app, ide, &dir);
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    let editor = app[ide].docs[0].editor;
    // "run" on line 2 selected.
    app[editor].set_caret(TextPos::new(1, 4), false);
    app[editor].set_caret(TextPos::new(1, 7), true);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::FindInFiles));
    pump_until(&mut app, "the results", |app| {
        app[ide].search_view_done() && rows(app, ide)[0].contains("results")
    });
    assert!(
        rows(&app, ide)[0].contains("results in"),
        "{:?}",
        rows(&app, ide)
    );
    let specs = SearchViewFeature::default().commands();
    for id in [
        "Search.NextResult",
        "Search.PreviousResult",
        "Search.OpenInEditor",
        "Search.OpenResultAtCaret",
        "Search.CollapseAll",
        "Search.ExpandAll",
        "Search.Clear",
    ] {
        assert!(specs.iter().any(|c| c.id == id), "{id}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Enter in the query box searches at once and, when the results are in, moves the focus to the results with the
/// first match selected.
#[test]
fn enter_in_the_query_box_searches_and_focuses_the_results() {
    use ccl::searchbox::SearchBox;
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("enter");
    open_project(&mut app, ide, &dir);
    let (query, tree) =
        with_feature::<SearchViewFeature, _>(&mut app, ide.id(), |f, _, _| f.boxes())
            .expect("the search view");
    let (query, tree) = (
        query.expect("the query box"),
        tree.expect("the results tree"),
    );
    // Find in Files shows the Search Results pane and puts the cursor in its query box.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::FindInFiles));
    app.pump(3);
    app.set_focus(query.id());
    app[query].set_text("run");
    assert_eq!(app.focused(), Some(query.id()));
    app.with_taken(query.id(), |app, c| {
        let mut a = KeyArgs {
            key: Some(VirtualKey::RETURN),
            shift: ShiftState::empty(),
        };
        c.as_control_mut().unwrap().key_down(app, &mut a);
    });
    pump_until(&mut app, "the search to finish", |app| {
        app[ide].search_view_done()
    });
    app.pump(3);
    assert!(
        rows(&app, ide).len() >= 3,
        "the search found the files: {:?}",
        rows(&app, ide)
    );
    assert_eq!(app.focused(), Some(tree.id()), "the results have the focus");
    assert!(
        app[tree].selected().is_some(),
        "with the first match selected"
    );
    let _ = (
        std::fs::remove_dir_all(&dir),
        std::any::type_name::<SearchBox>(),
    );
}

#[test]
fn replace_all_recomputes_the_result_rows_once_not_per_file() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("refreshonce");
    std::fs::create_dir_all(dir.join("many")).unwrap();
    for i in 0..50 {
        std::fs::write(dir.join(format!("many/f{i}.txt")), "needle here\n").unwrap();
    }
    open_project(&mut app, ide, &dir);
    search_with(
        &mut app,
        ide,
        "needle",
        FindOptions::default(),
        "pin",
        "many",
        "",
    );
    let before =
        with_feature::<SearchViewFeature, _>(&mut app, ide.id(), |f, _, _| f.refresh_count)
            .unwrap();
    let (total, files) = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.search_view_replace_all_unasked(app))
        .unwrap();
    assert_eq!((total, files), (50, 50));
    let after = with_feature::<SearchViewFeature, _>(&mut app, ide.id(), |f, _, _| f.refresh_count)
        .unwrap();
    assert_eq!(
        after - before,
        1,
        "the rows are recomputed once, not once per file"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every file Replace All changed goes back, but for one changed since; the old text of the files
/// that were not open is in the local history.
#[test]
fn the_last_replace_all_can_be_undone_where_nothing_changed_since() {
    use final_forge::designer::ide::features::history::{history_dir, versions_in};
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("undo_all");
    std::fs::write(dir.join("src/latin.txt"), b"caf\xE9 run\r\nrun\n").unwrap();
    // A name the history does not keep.
    std::fs::write(dir.join("src/server.key"), "run=1\n").unwrap();
    open_project(&mut app, ide, &dir);
    let settings = dir.join("cfg/settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, settings));
    let files = [
        "notes.md",
        "src/latin.txt",
        "src/main.rs",
        "src/unit1.rs",
        "src/server.key",
    ]
    .map(|f| dir.join(f));
    let old = files.clone().map(|f| std::fs::read(f).unwrap());
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &main, None));
    search_with(&mut app, ide, "run", FindOptions::default(), "go", "", "");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.search_view_replace_all_unasked(app));
    let editor = app[app[ide].active_editor(&app).unwrap()].text();
    assert!(editor.contains("go();"), "{editor}");
    assert_ne!(std::fs::read(&files[1]).unwrap(), old[1]);
    assert_ne!(std::fs::read(&files[4]).unwrap(), old[4]);
    assert!(versions_in(&history_dir(&app[ide], &files[4]).unwrap()).is_empty());
    let kept = versions_in(&history_dir(&app[ide], &files[0]).unwrap());
    assert_eq!(
        std::fs::read_to_string(&kept[0].1).unwrap(),
        "run it\nsecond line\n"
    );
    // Changed since: left as it is.
    std::fs::write(&files[3], "mine now\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Search.UndoReplaceAll")))
    });
    for k in [0, 1, 2, 4] {
        assert_eq!(
            std::fs::read(&files[k]).unwrap(),
            old[k],
            "{}",
            files[k].display()
        );
    }
    assert_eq!(std::fs::read_to_string(&files[3]).unwrap(), "mine now\n");
    let editor = app[app[ide].active_editor(&app).unwrap()].text();
    assert!(editor.contains("run();"), "{editor}");
    let msg = app[ide].last_message.clone();
    assert!(msg.contains("unit1.rs"), "{msg}");
    // Once.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand("Search.UndoReplaceAll")))
    });
    assert!(
        app[ide].last_message.contains("no Replace All"),
        "{}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}
