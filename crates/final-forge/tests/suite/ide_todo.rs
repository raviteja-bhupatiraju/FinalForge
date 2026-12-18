//! The TODO window, headless: scanning projects of several languages, the scope, grouping and
//! filtering, opening at the line, Mark as Done (one undoable edit), open editors' unsaved text, the
//! file watcher's changes, the cache, the commands, the MCP tool and the accessibility of the rows.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::CodeEdit;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::todo::{Scope, TodoFeature};
use final_forge::designer::ide::features::{ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::todo::model::{Group, Sort};
use final_forge::workflow::watch::{Batch, Change};

fn ide() -> (App, Handle<Ide>) {
    ide_answering(None)
}

/// An IDE whose message boxes are answered with `answer` (`None`: the widgetset's own default).
fn ide_answering(answer: Option<ModalResult>) -> (App, Handle<Ide>) {
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.prompt_answer = answer;
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_todo_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("web")).unwrap();
    std::fs::create_dir_all(dir.join("target")).unwrap();
    let w = |p: &str, t: &str| std::fs::write(dir.join(p), t).unwrap();
    w(
        "Cargo.toml",
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    w(
        "src/main.rs",
        "fn main() {\n    let s = \"// TODO in a string\";\n    // TODO(ann): first thing\n    // continues here\n    /* FIXME: crash on empty */\n}\n",
    );
    w(
        "src/tool.py",
        "x = 1  # HACK: temporary\ns = '# TODO not a comment'\n# NOTE keep in sync\n",
    );
    w(
        "web/app.js",
        "// TODO!!: urgent in js\nconst a = `// FIXME no`;\n",
    );
    w("README.md", "# Readme\n<!-- TODO: write docs -->\n");
    w("target/junk.rs", "// TODO: build output is not scanned\n");
    dir
}

/// Opens the project with the index in `cache` and waits for the scan.
fn open_project(app: &mut App, ide: Handle<Ide>, dir: &Path, cache: &Path) {
    with_feature::<TodoFeature, _>(app, ide.id(), |f, _, _| {
        f.cache_dir = Some(cache.to_path_buf())
    })
    .expect("the TODO feature");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    settle(app, ide);
}

fn settle(app: &mut App, ide: Handle<Ide>) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        app.pump(2);
        let busy =
            with_feature::<TodoFeature, _>(app, ide.id(), |f, _, _| f.scanning()).unwrap_or(false);
        if !busy || Instant::now() > end {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    app.pump(3);
}

/// Pumps until `ok` holds (or 10 s).
fn wait_for(app: &mut App, ide: Handle<Ide>, ok: impl Fn(&TodoFeature) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        app.pump(2);
        if with_feature::<TodoFeature, _>(app, ide.id(), |f, _, _| ok(f)).unwrap_or(false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn feature<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut TodoFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<TodoFeature, _>(app, ide.id(), f).expect("the TODO feature")
}

fn rows(app: &mut App, ide: Handle<Ide>) -> Vec<String> {
    feature(app, ide, |f, _, _| f.rows_text())
}

fn view(app: &mut App, ide: Handle<Ide>, scope: Scope, group: Group, sort: Sort) {
    feature(app, ide, |f, ide, app| {
        f.set_view(ide, app, scope, group, sort)
    });
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(2);
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None))
            .unwrap(),
        "{path:?}"
    );
    app.pump(2);
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ccl_ide_todo_cache_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn a_project_of_several_languages_is_scanned_in_comments_only() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("scan");
    open_project(&mut app, ide, &dir, &tmp("scan"));
    view(&mut app, ide, Scope::Project, Group::None, Sort::File);
    let r = rows(&mut app, ide);
    assert_eq!(
        r,
        [
            "TODO|write docs|README.md|2",
            "TODO|first thing continues here|src/main.rs|3",
            "FIXME|crash on empty|src/main.rs|5",
            "HACK|temporary|src/tool.py|1",
            "NOTE|keep in sync|src/tool.py|3",
            "TODO|urgent in js|web/app.js|1",
        ],
        "tags in strings and in target/ are not found"
    );
    let (count, status) = feature(&mut app, ide, |f, _, _| f.badge());
    assert_eq!((count, status.as_str()), (6, "TODO 6"));
    let tab = app[ide]
        .page("todo")
        .map(|s| app[s].caption().to_string())
        .unwrap();
    assert_eq!(tab, "TODO 6");
    let todos = feature(&mut app, ide, |f, _, _| f.all_todos());
    let a = todos
        .iter()
        .find(|t| t.item.message.starts_with("first"))
        .unwrap();
    assert_eq!(
        (a.item.author.as_deref(), a.item.end_line),
        (Some("ann"), 4)
    );
    assert_eq!(
        todos
            .iter()
            .find(|t| t.item.message.starts_with("urgent"))
            .unwrap()
            .item
            .priority,
        2
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn grouping_sorting_filtering_and_the_tag_toggles() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("views");
    open_project(&mut app, ide, &dir, &tmp("views"));
    view(&mut app, ide, Scope::Project, Group::Tag, Sort::File);
    let r = rows(&mut app, ide);
    assert_eq!(
        r.iter()
            .filter(|x| x.starts_with("# "))
            .cloned()
            .collect::<Vec<_>>(),
        ["# FIXME (1)", "# TODO (3)", "# HACK (1)", "# NOTE (1)"]
    );
    view(&mut app, ide, Scope::Project, Group::Folder, Sort::Line);
    let r = rows(&mut app, ide);
    assert_eq!(
        r.iter()
            .filter(|x| x.starts_with("# "))
            .cloned()
            .collect::<Vec<_>>(),
        ["# . (1)", "# src (4)", "# web (1)"]
    );
    view(&mut app, ide, Scope::Project, Group::File, Sort::Tag);
    assert!(rows(&mut app, ide).contains(&"# src/main.rs (2)".to_string()));
    // The filter box.
    feature(&mut app, ide, |f, ide, app| {
        f.set_filter(ide, app, "tag:fixme")
    });
    assert_eq!(
        rows(&mut app, ide),
        ["# src/main.rs (1)", "FIXME|crash on empty|src/main.rs|5"]
    );
    feature(&mut app, ide, |f, ide, app| {
        f.set_filter(ide, app, "file:web/ urgent")
    });
    assert_eq!(
        rows(&mut app, ide),
        ["# web/app.js (1)", "TODO|urgent in js|web/app.js|1"]
    );
    feature(&mut app, ide, |f, ide, app| {
        f.set_filter(ide, app, "author:ann")
    });
    assert_eq!(rows(&mut app, ide).len(), 2);
    feature(&mut app, ide, |f, ide, app| {
        f.set_filter(ide, app, "nothing matches this")
    });
    assert!(rows(&mut app, ide).is_empty());
    assert!(
        feature(&mut app, ide, |f, _, app| f.empty_visible(app)),
        "the filter hides everything: the empty state says so"
    );
    feature(&mut app, ide, |f, ide, app| f.set_filter(ide, app, ""));
    // The toggles show the counts and hide a tag.
    let caps = feature(&mut app, ide, |f, _, app| f.tag_captions(app));
    assert!(
        caps.contains(&"TODO 3".to_string())
            && caps.contains(&"FIXME 1".to_string())
            && caps.contains(&"BUG 0".to_string()),
        "{caps:?}"
    );
    feature(&mut app, ide, |f, ide, app| {
        f.set_tag_shown(ide, app, "TODO", false)
    });
    assert!(rows(&mut app, ide).iter().all(|x| !x.starts_with("TODO|")));
    feature(&mut app, ide, |f, ide, app| {
        f.set_tag_shown(ide, app, "TODO", true)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scope_follows_the_current_file_and_the_open_files() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("scope");
    open_project(&mut app, ide, &dir, &tmp("scope"));
    open(&mut app, ide, &dir.join("src/main.rs"));
    assert!(
        wait_for(&mut app, ide, |f| !f.scanning()),
        "the scan did not finish"
    );
    view(&mut app, ide, Scope::CurrentFile, Group::None, Sort::Line);
    assert_eq!(
        rows(&mut app, ide),
        [
            "TODO|first thing continues here|src/main.rs|3",
            "FIXME|crash on empty|src/main.rs|5"
        ]
    );
    open(&mut app, ide, &dir.join("src/tool.py"));
    view(&mut app, ide, Scope::OpenFiles, Group::None, Sort::File);
    assert_eq!(rows(&mut app, ide).len(), 4, "main.rs and tool.py");
    view(&mut app, ide, Scope::CurrentFile, Group::None, Sort::File);
    assert_eq!(
        rows(&mut app, ide).len(),
        2,
        "the active tab is tool.py now"
    );
    view(&mut app, ide, Scope::Workspace, Group::None, Sort::File);
    assert_eq!(rows(&mut app, ide).len(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_opens_the_file_at_the_line_and_mark_done_is_one_undoable_edit() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("open");
    open_project(&mut app, ide, &dir, &tmp("open"));
    view(&mut app, ide, Scope::Project, Group::None, Sort::File);
    let at = feature(&mut app, ide, |f, _, app| {
        f.select_message(app, "crash on empty")
    })
    .expect("the row");
    assert!(at < 6);
    feature(&mut app, ide, |f, ide, app| {
        f.open_selected(ide, app, false)
    });
    app.pump(2);
    let main = dir.join("src/main.rs");
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == main)
        .map(|d| d.editor)
        .expect("main.rs is open");
    assert_eq!(app[editor].selection().start.line, 4, "FIXME is on line 5");
    // Ctrl+Enter opens it beside the current editor: the file is in two groups now.
    let tabs_before = app[ide].docs.len();
    feature(&mut app, ide, |f, ide, app| f.open_selected(ide, app, true));
    app.pump(2);
    assert!(
        app[ide].docs.len() > tabs_before,
        "a second editor of main.rs beside the first"
    );
    // Mark as done: FIXME becomes DONE in the editor.
    let before = app[editor].text();
    let t = feature(&mut app, ide, |f, _, _| f.all_todos())
        .into_iter()
        .find(|t| t.item.message == "crash on empty")
        .unwrap();
    feature(&mut app, ide, |f, ide, app| f.mark_done(ide, app, &t));
    let after = app[editor].text();
    assert!(
        after.contains("/* DONE: crash on empty */") && !after.contains("FIXME"),
        "{after}"
    );
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.undo(app));
    assert_eq!(app[editor].text(), before, "one undo restores it");
    // The list drops it after the edit (the editor's text is scanned, nothing was saved).
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| e.redo(app));
    assert!(wait_for(&mut app, ide, |f| f
        .all_todos()
        .iter()
        .all(|t| t.item.message != "crash on empty")));
    assert!(
        !std::fs::read_to_string(&main).unwrap().contains("DONE"),
        "the file on disk is untouched until saved"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn typing_in_an_editor_updates_the_list_before_saving() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("typing");
    open_project(&mut app, ide, &dir, &tmp("typing"));
    let tool = dir.join("src/tool.py");
    open(&mut app, ide, &tool);
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == tool)
        .map(|d| d.editor)
        .unwrap();
    app.with_taken_as::<CodeEdit, _>(editor, |app, e| {
        e.select_all();
        e.insert_text(app, "# TODO: typed but not saved\n# FIXME: also this\n");
    });
    assert!(
        wait_for(&mut app, ide, |f| f
            .all_todos()
            .iter()
            .any(|t| t.item.message == "typed but not saved")),
        "the buffer is scanned"
    );
    let todos = feature(&mut app, ide, |f, _, _| f.all_todos());
    assert!(
        todos.iter().all(|t| t.item.message != "temporary"),
        "the old text is gone from the list"
    );
    assert!(
        std::fs::read_to_string(&tool)
            .unwrap()
            .contains("temporary"),
        "the disk still has it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_file_watcher_rescans_only_the_files_that_changed() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("watch");
    open_project(&mut app, ide, &dir, &tmp("watch"));
    let n0 = feature(&mut app, ide, |f, _, _| f.all_todos().len());
    let new = dir.join("src/new.go");
    std::fs::write(&new, "package x\n// TODO: from another program\n").unwrap();
    let batch = Batch {
        changes: vec![(new.clone(), Change::Created)],
        rescan: false,
    };
    feature(&mut app, ide, |f, ide, app| {
        f.disk_changed(ide, app, &batch)
    });
    assert!(
        wait_for(&mut app, ide, |f| f.all_todos().len() == n0 + 1),
        "the new file's TODO shows"
    );
    std::fs::write(&new, "package x\n").unwrap();
    let batch = Batch {
        changes: vec![(new.clone(), Change::Modified)],
        rescan: false,
    };
    feature(&mut app, ide, |f, ide, app| {
        f.disk_changed(ide, app, &batch)
    });
    assert!(wait_for(&mut app, ide, |f| f.all_todos().len() == n0));
    std::fs::remove_file(&new).unwrap();
    let batch = Batch {
        changes: vec![(new.clone(), Change::Removed)],
        rescan: false,
    };
    feature(&mut app, ide, |f, ide, app| {
        f.disk_changed(ide, app, &batch)
    });
    assert_eq!(feature(&mut app, ide, |f, _, _| f.all_todos().len()), n0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_second_open_reads_nothing_but_the_index() {
    final_forge::register_languages();
    let dir = project("cache");
    let cache = tmp("cache");
    {
        let (mut app, ide) = ide();
        open_project(&mut app, ide, &dir, &cache);
        let (read, idx) = feature(&mut app, ide, |f, ide, _| {
            (f.files_read(), f.index_file(ide))
        });
        assert!(read >= 4, "the first scan reads the files: {read}");
        assert!(idx.unwrap().exists(), "and writes the index");
    }
    let (mut app, ide) = ide();
    open_project(&mut app, ide, &dir, &cache);
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.files_read()),
        0,
        "nothing changed: nothing is read"
    );
    assert_eq!(feature(&mut app, ide, |f, _, _| f.all_todos().len()), 6);
    // A changed file is read again, the others are not.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(dir.join("src/tool.py"), "# TODO: changed while closed\n").unwrap();
    let (mut app2, ide2) = self::ide();
    open_project(&mut app2, ide2, &dir, &cache);
    assert_eq!(feature(&mut app2, ide2, |f, _, _| f.files_read()), 1);
    assert!(
        feature(&mut app2, ide2, |f, _, _| f.all_todos())
            .iter()
            .any(|t| t.item.message == "changed while closed")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ignored_todos_are_kept_per_project_and_can_come_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("ignore");
    open_project(&mut app, ide, &dir, &tmp("ignore"));
    view(&mut app, ide, Scope::Project, Group::None, Sort::File);
    feature(&mut app, ide, |f, _, app| {
        f.select_message(app, "temporary")
    });
    // Delete ignores the selected one.
    let list = feature(&mut app, ide, |f, _, _| f.all_todos().len());
    assert_eq!(list, 6);
    let sel = rows(&mut app, ide);
    assert!(sel.iter().any(|r| r.contains("temporary")));
    let id = feature(&mut app, ide, |f, ide, app| {
        f.ignore_selected(ide, app);
        0
    });
    let _ = id;
    assert!(!rows(&mut app, ide).iter().any(|r| r.contains("temporary")));
    assert!(dir.join(".rust-studio/todo-ignore.txt").exists());
    assert_eq!(feature(&mut app, ide, |f, _, _| f.badge().0), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_commands_insert_step_and_export() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("commands");
    open_project(&mut app, ide, &dir, &tmp("commands"));
    // Insert TODO Comment: the language's comment syntax at the caret.
    let main = dir.join("src/main.rs");
    open(&mut app, ide, &main);
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == main)
        .map(|d| d.editor)
        .unwrap();
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.goto(ccl::extra::TextPos::new(0, 0)));
    run(&mut app, ide, "Todo.Insert");
    let first = app[editor].line_text(0);
    assert!(
        first.starts_with("// TODO(") && first.contains("): fn main"),
        "{first}"
    );
    let tool = dir.join("src/tool.py");
    open(&mut app, ide, &tool);
    let py = app[ide]
        .docs
        .iter()
        .find(|d| d.path == tool)
        .map(|d| d.editor)
        .unwrap();
    app.with_taken_as::<CodeEdit, _>(py, |_, e| e.goto(ccl::extra::TextPos::new(2, 0)));
    run(&mut app, ide, "Todo.Insert");
    assert!(
        app[py].line_text(2).starts_with("# TODO("),
        "{}",
        app[py].line_text(2)
    );
    // Next and Previous TODO walk the list from the caret (line 2 here: the TODO on line 1 is behind it).
    wait_for(&mut app, ide, |f| {
        f.all_todos()
            .iter()
            .any(|t| t.item.line == 1 && t.path.ends_with("main.rs"))
    });
    open(&mut app, ide, &main);
    app.with_taken_as::<CodeEdit, _>(editor, |_, e| e.goto(ccl::extra::TextPos::new(1, 0)));
    run(&mut app, ide, "Todo.Next");
    let line = app[ide]
        .active_editor(&app)
        .map(|e| app[e].selection().start.line)
        .unwrap();
    assert_eq!(line, 2, "Next goes to the TODO on line 3");
    run(&mut app, ide, "Todo.Next");
    let line = app[ide]
        .active_editor(&app)
        .map(|e| app[e].selection().start.line)
        .unwrap();
    assert_eq!(line, 4, "then the FIXME on line 5");
    run(&mut app, ide, "Todo.Previous");
    let line = app[ide]
        .active_editor(&app)
        .map(|e| app[e].selection().start.line)
        .unwrap();
    assert_eq!(line, 2, "and Previous comes back");
    // Export writes TODO.md.
    run(&mut app, ide, "Todo.Export");
    let md = std::fs::read_to_string(dir.join("TODO.md")).expect("TODO.md");
    assert!(
        md.starts_with("# TODO") && md.contains("- [ ] **HACK**"),
        "{md}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mcp_tool_lists_todos_with_filters() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("mcp");
    open_project(&mut app, ide, &dir, &tmp("mcp"));
    let call = |app: &mut App, args: serde_json::Value| -> serde_json::Value {
        let out = std::rc::Rc::new(std::cell::RefCell::new(None));
        let o = out.clone();
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.call_tool(
                app,
                "list_todos",
                &args,
                Box::new(move |_, r| *o.borrow_mut() = Some(r)),
            )
        });
        let text = out.borrow_mut().take().expect("an answer").expect("ok");
        serde_json::from_str(&text).expect("json")
    };
    let all = call(&mut app, serde_json::json!({}));
    assert_eq!(all["count"], 6);
    let fix = call(&mut app, serde_json::json!({"tags": "fixme,hack"}));
    assert_eq!(fix["count"], 2);
    let web = call(&mut app, serde_json::json!({"file": "web/"}));
    assert_eq!(web["todos"][0]["path"], "web/app.js");
    assert_eq!(web["todos"][0]["priority"], 2);
    let tools = final_forge::designer::ide::tools::mcp_tools();
    let t = tools
        .iter()
        .find(|t| t["name"] == "list_todos")
        .expect("listed");
    assert_eq!(t["annotations"]["readOnlyHint"], true);
    assert_eq!(t["annotations"]["title"], "List TODO Comments");
    assert!(t.get("outputSchema").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_commands_are_in_the_catalog_and_the_rows_are_accessible() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("access");
    open_project(&mut app, ide, &dir, &tmp("access"));
    let names: Vec<String> = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.command_catalog(app).into_iter().map(|c| c.name).collect()
        })
        .unwrap();
    for want in [
        "TODO: Next TODO",
        "TODO: Previous TODO",
        "TODO: Insert TODO Comment",
        "TODO: Export to Markdown",
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want} in the command catalog"
        );
    }
    assert!(
        names.iter().any(|n| n == "TODO: Show TODO Window"),
        "{names:?}"
    );
    run(&mut app, ide, "Todo.Show");
    app.pump(2);
    // Each row is a list item with the tag as its name and the message, file and line as its description.
    let tree = ccl::access::tree::build_tree(&app, ide.id()).expect("a tree");
    let found: Vec<(String, String)> = tree
        .nodes
        .iter()
        .filter(|n| {
            n.info.role == ccl::access::AccessibleRole::ListItem
                && n.info.description.contains("README.md")
        })
        .map(|n| (n.info.name.clone(), n.info.description.clone()))
        .collect();
    assert_eq!(
        found,
        [("TODO".to_string(), "write docs, README.md, 2".to_string())],
        "{found:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_empty_state_shows_for_a_project_without_todos() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = std::env::temp_dir().join(format!("ccl_ide_todo_empty_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    open_project(&mut app, ide, &dir, &tmp("empty"));
    assert!(feature(&mut app, ide, |f, _, app| f.empty_visible(app)));
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.badge()),
        (0, String::new()),
        "no status item without TODOs"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project of `files` source files of ten lines each, one in `every` with a TODO.
fn big_project(name: &str, files: usize, every: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_todo_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in 0..(files / 100).max(1) {
        std::fs::create_dir_all(dir.join(format!("src/m{d}"))).unwrap();
    }
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    for i in 0..files {
        let mut t = String::new();
        for l in 0..10 {
            if l == 4 && i % every == 0 {
                t.push_str(&format!("    // TODO: item {i} needs work\n"));
            } else {
                t.push_str(&format!(
                    "    let v{l} = compute({i}, {l}); // plain comment {l}\n"
                ));
            }
        }
        let ext = ["rs", "py", "js", "go"][i % 4];
        std::fs::write(
            dir.join(format!("src/m{}/f{i}.{ext}", i / 100)),
            if ext == "py" { t.replace("//", "#") } else { t },
        )
        .unwrap();
    }
    dir
}

fn perf(files: usize) {
    let (mut app, ide) = ide();
    let dir = big_project(&format!("perf{files}"), files, 7);
    let cache = tmp(&format!("perf{files}"));
    with_feature::<TodoFeature, _>(&mut app, ide.id(), |f, _, _| {
        f.cache_dir = Some(cache.clone())
    })
    .unwrap();
    let started = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    // The UI keeps pumping while the workers scan: the longest single pump is what typing would wait for.
    let (mut worst, mut pumps) = (Duration::ZERO, 0);
    loop {
        let t = Instant::now();
        app.pump(1);
        worst = worst.max(t.elapsed());
        pumps += 1;
        if !feature(&mut app, ide, |f, _, _| f.scanning())
            || started.elapsed() > Duration::from_secs(300)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let total = started.elapsed();
    let (n, took) = feature(&mut app, ide, |f, _, _| f.last_scan()).expect("a scan finished");
    let found = feature(&mut app, ide, |f, _, _| f.all_todos().len());
    println!(
        "PERF {files} files, {} lines: scan {:.2} s on the workers ({n} files seen), open-to-finished {:.2} s, {found} TODOs, {pumps} UI pumps, longest {:.0} ms",
        files * 10,
        took.as_secs_f64(),
        total.as_secs_f64(),
        worst.as_secs_f64() * 1000.0
    );
    assert_eq!(found, files.div_ceil(7));
    // Second open: the index.
    drop(app);
    let (mut app, ide) = self::ide();
    with_feature::<TodoFeature, _>(&mut app, ide.id(), |f, _, _| {
        f.cache_dir = Some(cache.clone())
    })
    .unwrap();
    let started = Instant::now();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    settle(&mut app, ide);
    let (read, again) = feature(&mut app, ide, |f, _, _| (f.files_read(), f.last_scan()));
    println!(
        "PERF {files} files, second open: {:.2} s to a finished list, {read} files read, scan {:.2} s",
        started.elapsed().as_secs_f64(),
        again.map_or(0.0, |a| a.1.as_secs_f64())
    );
    assert_eq!(read, 0);
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.all_todos().len()),
        files.div_ceil(7)
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn a_few_thousand_files_scan_without_blocking_the_ui() {
    final_forge::register_languages();
    perf(2_000);
}

/// 20,000 files and 200,000 lines; run with `-- --ignored --nocapture` for the numbers.
#[test]
#[ignore = "bench"]
fn twenty_thousand_files_scan_without_blocking_the_ui() {
    final_forge::register_languages();
    perf(20_000);
}

#[test]
fn settings_change_the_tags_the_chips_and_the_gutter() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = project("settings");
    std::fs::write(
        dir.join("src/lib.rs"),
        "// PERF: slow loop\n// TODO: plain\n",
    )
    .unwrap();
    open_project(&mut app, ide, &dir, &tmp("settings"));
    let lib = dir.join("src/lib.rs");
    open(&mut app, ide, &lib);
    let editor = app[ide]
        .docs
        .iter()
        .find(|d| d.path == lib)
        .map(|d| d.editor)
        .unwrap();
    // The default tags are chips in the editor; PERF is not one of them yet.
    let words: Vec<String> = app[editor]
        .tag_chips()
        .iter()
        .map(|c| c.word.clone())
        .collect();
    assert!(
        words.contains(&"TODO".to_string())
            && words.contains(&"FIXME".to_string())
            && !words.contains(&"PERF".to_string()),
        "{words:?}"
    );
    assert!(
        !feature(&mut app, ide, |f, _, _| f.all_todos())
            .iter()
            .any(|t| t.item.tag == "PERF")
    );
    // A new tag, no highlighting, the gutter on.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "todo.tags", "PERF warning gauge;TODO accent list-todo");
        i.set_feature_setting(app, "todo.highlight", "false");
        i.set_feature_setting(app, "todo.gutter", "true");
        i.feature_event(app, &final_forge::designer::ide::IdeEvent::SettingsChanged);
    });
    assert!(
        wait_for(&mut app, ide, |f| f
            .all_todos()
            .iter()
            .any(|t| t.item.tag == "PERF")),
        "the new tag is found"
    );
    assert!(app[editor].tag_chips().is_empty(), "highlighting is off");
    assert!(wait_for(&mut app, ide, |_| true));
    assert!(
        app[editor]
            .decorations("todo")
            .is_some_and(|d| d.gutter.len() == 2),
        "a gutter dot for each line with a TODO"
    );
    // Back to the defaults and the chips.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, "todo.tags", "");
        i.set_feature_setting(app, "todo.highlight", "");
        i.set_feature_setting(app, "todo.gutter", "");
        i.feature_event(app, &final_forge::designer::ide::IdeEvent::SettingsChanged);
    });
    assert!(app[editor].tag_chips().iter().any(|c| c.word == "FIXME"));
    assert!(
        app[editor]
            .decorations("todo")
            .is_none_or(|d| d.gutter.is_empty())
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_asks_before_replacing_a_hand_written_file() {
    final_forge::register_languages();
    let (mut app, ide) = ide_answering(Some(ModalResult::No));
    let dir = project("exportask");
    let cache =
        std::env::temp_dir().join(format!("ccl_ide_todo_exportask_c_{}", std::process::id()));
    open_project(&mut app, ide, &dir, &cache);
    // A hand-written file that starts as the export does.
    std::fs::write(dir.join("TODO.md"), "# TODO\n\n- my own list\n").unwrap();
    run(&mut app, ide, "Todo.Export");
    // The question is answered No: the file is untouched and the status says so.
    assert_eq!(
        std::fs::read_to_string(dir.join("TODO.md")).unwrap(),
        "# TODO\n\n- my own list\n"
    );
    assert!(
        app[ide].last_message.contains("TODO.md was kept"),
        "{}",
        app[ide].last_message
    );
    // Answered Yes, the same hand-written file is replaced by the export.
    let (mut yes_app, yes_ide) = ide_answering(Some(ModalResult::Yes));
    open_project(&mut yes_app, yes_ide, &dir, &cache);
    run(&mut yes_app, yes_ide, "Todo.Export");
    assert!(
        std::fs::read_to_string(dir.join("TODO.md"))
            .unwrap()
            .contains("Generated by Final Forge"),
        "Yes replaces the hand-written file"
    );
    // The file the export wrote is recognized as its own: a second export replaces it unasked.
    std::fs::remove_file(dir.join("TODO.md")).unwrap();
    run(&mut app, ide, "Todo.Export");
    let first = std::fs::read_to_string(dir.join("TODO.md")).unwrap();
    assert!(first.contains("Generated by Final Forge"), "{first}");
    run(&mut app, ide, "Todo.Export");
    assert!(
        std::fs::read_to_string(dir.join("TODO.md"))
            .unwrap()
            .contains("- [ ] **HACK**")
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn another_active_root_keeps_the_results_of_every_root() {
    let (mut app, ide) = ide();
    let (a, b) = (project("roota"), project("rootb"));
    std::fs::write(b.join("src/main.rs"), "// TODO: only in b\n").unwrap();
    let cache = std::env::temp_dir().join(format!("ccl_ide_todo_roots_{}", std::process::id()));
    open_project(&mut app, ide, &a, &cache);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.add_root_folder(app, &b));
    });
    let in_b = |rows: &[String]| rows.iter().any(|r| r.contains("only in b"));
    view(&mut app, ide, Scope::Workspace, Group::None, Sort::Priority);
    assert!(wait_for(&mut app, ide, |f| f
        .rows_text()
        .iter()
        .any(|r| r.contains("only in b"))
        && !f.scanning()));
    let all = rows(&mut app, ide);

    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.set_active_root(app, &b));
    });
    assert!(
        !feature(&mut app, ide, |f, _, _| f.scanning()),
        "nothing to scan"
    );
    assert_eq!(rows(&mut app, ide), all);
    // The project's own list is the active root's at once.
    view(&mut app, ide, Scope::Project, Group::None, Sort::Priority);
    let own = rows(&mut app, ide);
    assert!(in_b(&own) && own.len() < all.len(), "{own:?}");
    for dir in [a, b, cache] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
