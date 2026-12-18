//! The Tasks view, headless: tasks with a context of open files, switching between them, a modified
//! file that stays open, files joining the context, the context and the active task after a restart,
//! done and reopen, time, the commands and the MCP tools.  No dialog opens: the operations behind
//! the dialogs are called directly.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::tasks::{self, TasksFeature};
use final_forge::designer::ide::features::{ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn fresh() -> (App, Handle<Ide>) {
    ide()
}

/// A project with three source files and a settings file beside (not in) it.
fn project(name: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("ccl_ide_tasks_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("proj");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    for f in ["a", "b", "c"] {
        std::fs::write(
            dir.join(format!("src/{f}.rs")),
            format!("fn {f}() {{}}\nfn {f}{f}() {{}}\n"),
        )
        .unwrap();
    }
    (dir, base.join("settings").join("settings.txt"))
}

fn start(app: &mut App, ide: Handle<Ide>, dir: &Path, settings: &Path) {
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, settings.to_path_buf())
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, dir));
    app.pump(3);
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) {
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None))
            .unwrap(),
        "{path:?}"
    );
    app.pump(2);
}

fn feature<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut TasksFeature, &mut Ide, &mut App) -> R,
) -> R {
    with_feature::<TasksFeature, _>(app, ide.id(), f).expect("the Tasks feature")
}

fn names(app: &App, ide: Handle<Ide>) -> Vec<String> {
    app[ide].docs.iter().map(|d| d.name()).collect()
}

fn new_task(app: &mut App, ide: Handle<Ide>, title: &str) -> u64 {
    feature(app, ide, |f, ide, app| f.new_task(ide, app, title)).expect("a task")
}

fn activate(app: &mut App, ide: Handle<Ide>, id: u64) {
    assert!(feature(app, ide, |f, ide, app| f.activate(ide, app, id)));
    app.pump(2);
}

fn status_item(app: &App, ide: Handle<Ide>, id: &str) -> String {
    let i = app[ide]
        .status_item_index(id)
        .unwrap_or_else(|| panic!("no status item {id}"));
    app[app[ide].status.unwrap()].panel_text(i).to_string()
}

#[test]
fn switching_tasks_swaps_the_open_files() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("switch");
    start(&mut app, ide, &dir, &settings);
    let (a, b, c) = (
        new_task(&mut app, ide, "Task A"),
        new_task(&mut app, ide, "Task B"),
        new_task(&mut app, ide, "Task C"),
    );
    assert_eq!(feature(&mut app, ide, |f, _, _| f.rows_text().len()), 3);
    // No task was active: the tabs stay, and (the context being empty) they are the context.
    open(&mut app, ide, &dir.join("src/a.rs"));
    activate(&mut app, ide, a);
    open(&mut app, ide, &dir.join("src/b.rs"));
    assert_eq!(names(&app, ide), ["a.rs", "b.rs"]);
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Task A");
    // B has no context: A's clean tabs close.
    activate(&mut app, ide, b);
    assert!(names(&app, ide).is_empty(), "{:?}", names(&app, ide));
    open(&mut app, ide, &dir.join("src/c.rs"));
    // Back to A: c.rs closes, a.rs and b.rs open, b.rs in front.
    activate(&mut app, ide, a);
    assert_eq!(names(&app, ide), ["a.rs", "b.rs"]);
    let front = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.active_doc(app))
        .unwrap()
        .unwrap();
    assert_eq!(app[ide].docs[front].name(), "b.rs");
    // The store file is outside the project.
    let (file, in_project) = feature(&mut app, ide, |f, _, _| {
        (
            f.store().unwrap().file().map(Path::to_path_buf),
            f.store().unwrap().get(c).is_some(),
        )
    });
    assert!(in_project);
    let file = file.expect("a file");
    assert!(
        file.is_file() && file.starts_with(settings.parent().unwrap()) && !file.starts_with(&dir)
    );
    // Deactivating leaves the tabs.
    feature(&mut app, ide, |f, ide, app| f.deactivate(ide, app));
    assert_eq!(names(&app, ide), ["a.rs", "b.rs"]);
    assert_eq!(status_item(&app, ide, "tasks"), "");
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn a_modified_file_is_never_closed() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("dirty");
    start(&mut app, ide, &dir, &settings);
    let (a, b) = (new_task(&mut app, ide, "A"), new_task(&mut app, ide, "B"));
    activate(&mut app, ide, a);
    open(&mut app, ide, &dir.join("src/a.rs"));
    open(&mut app, ide, &dir.join("src/b.rs"));
    let editor = app[ide].docs[0].editor;
    app[editor].set_modified(true);
    activate(&mut app, ide, b);
    assert_eq!(
        names(&app, ide),
        ["a.rs"],
        "the modified file stays, the clean one closes"
    );
    assert_eq!(feature(&mut app, ide, |f, _, _| f.last_unsaved), 1);
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn files_opened_while_a_task_is_active_join_its_context() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("join");
    start(&mut app, ide, &dir, &settings);
    let a = new_task(&mut app, ide, "A");
    activate(&mut app, ide, a);
    open(&mut app, ide, &dir.join("src/c.rs"));
    let ctx = feature(&mut app, ide, |f, _, _| {
        f.store()
            .unwrap()
            .get(a)
            .unwrap()
            .context
            .iter()
            .map(|e| e.path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(ctx, ["src/c.rs"]);
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn the_active_task_and_contexts_come_back_after_a_restart() {
    final_forge::register_languages();
    let (dir, settings) = project("restart");
    let (a, b);
    {
        let (mut app, ide) = ide();
        start(&mut app, ide, &dir, &settings);
        a = new_task(&mut app, ide, "Alpha");
        b = new_task(&mut app, ide, "Beta");
        activate(&mut app, ide, a);
        open(&mut app, ide, &dir.join("src/a.rs"));
        open(&mut app, ide, &dir.join("src/b.rs"));
        activate(&mut app, ide, b);
        open(&mut app, ide, &dir.join("src/c.rs"));
        feature(&mut app, ide, |f, ide, app| {
            f.add_active_time_secs(ide, app, 3900)
        });
        feature(&mut app, ide, |f, ide, app| f.deactivate(ide, app));
        activate(&mut app, ide, a);
        feature(&mut app, ide, |f, ide, app| f.mark_done(ide, app, b));
    }
    let (mut app, ide) = fresh();
    start(&mut app, ide, &dir, &settings);
    let (active, ctx_a, ctx_b, time_b, done_b) = feature(&mut app, ide, |f, _, _| {
        let s = f.store().unwrap();
        (
            s.active_id(),
            s.get(a).unwrap().context.len(),
            s.get(b).unwrap().context.len(),
            s.get(b).unwrap().time_spent_secs,
            s.get(b).unwrap().status == final_forge::tasks::Status::Done,
        )
    });
    assert_eq!(active, Some(a));
    assert_eq!((ctx_a, ctx_b, done_b), (2, 1, true));
    // The pumps while Beta was active are real activity too: a few seconds on a loaded machine.
    assert!((3900..3960).contains(&time_b), "{time_b}");
    // Alpha's few seconds of pumps are under a minute: no time shown.
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Alpha");
    // The other task's context is still there to activate (reopen first).
    feature(&mut app, ide, |f, ide, app| f.reopen(ide, app, b));
    activate(&mut app, ide, b);
    assert_eq!(names(&app, ide), ["c.rs"]);
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn under_a_minute_the_status_and_the_table_show_no_time() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("minute");
    start(&mut app, ide, &dir, &settings);
    let a = new_task(&mut app, ide, "Alpha");
    activate(&mut app, ide, a);
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Alpha");
    // Seconds of activity, then a refresh for another reason: still no "0m".
    feature(&mut app, ide, |f, ide, app| {
        f.add_active_time_secs(ide, app, 30)
    });
    feature(&mut app, ide, |f, ide, app| f.refresh(ide, app));
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Alpha");
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.rows_text()),
        ["Active|Alpha|||0"]
    );
    feature(&mut app, ide, |f, ide, app| {
        f.add_active_time_secs(ide, app, 30)
    });
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Alpha  1m");
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn done_reopen_time_and_the_tab_text() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("done");
    start(&mut app, ide, &dir, &settings);
    let (a, b) = (
        new_task(&mut app, ide, "Write docs"),
        new_task(&mut app, ide, "Fix bug"),
    );
    let caption =
        |app: &App, ide: Handle<Ide>| app[app[ide].page("tasks").unwrap()].caption().to_string();
    assert_eq!(caption(&app, ide), "Tasks (2 open)");
    activate(&mut app, ide, a);
    feature(&mut app, ide, |f, _, _| {
        f.add_active_time(Duration::from_secs(65))
    });
    feature(&mut app, ide, |f, ide, app| f.refresh(ide, app));
    assert_eq!(status_item(&app, ide, "tasks"), "Task: Write docs  1m");
    assert!(feature(&mut app, ide, |f, ide, app| f.set_due(
        ide,
        app,
        a,
        "2026-12-24"
    )));
    assert!(!feature(&mut app, ide, |f, ide, app| f.set_due(
        ide,
        app,
        a,
        "tomorrow-ish"
    )));
    // Done: the active task stops being active; the default view shows open tasks only.
    feature(&mut app, ide, |f, ide, app| f.mark_done(ide, app, a));
    assert_eq!(caption(&app, ide), "Tasks (1 open)");
    assert_eq!(status_item(&app, ide, "tasks"), "");
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.rows_text()),
        ["Open|Fix bug|||0"]
    );
    // A done task is not activated.
    assert!(!feature(&mut app, ide, |f, ide, app| f.activate(ide, app, a)));
    feature(&mut app, ide, |f, ide, app| f.reopen(ide, app, a));
    assert_eq!(caption(&app, ide), "Tasks (2 open)");
    feature(&mut app, ide, |f, ide, app| f.delete(ide, app, b));
    assert_eq!(
        feature(&mut app, ide, |f, _, _| f.rows_text()),
        ["Open|Write docs|2026-12-24|1m|0"]
    );
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn a_task_from_a_todo_starts_with_its_file() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("todo");
    start(&mut app, ide, &dir, &settings);
    let file = dir.join("src/a.rs");
    let id = feature(&mut app, ide, |f, ide, app| {
        f.create_from_todo(ide, app, "handle the empty case", &file, 4, 7)
    })
    .expect("a task");
    let (title, ctx) = feature(&mut app, ide, |f, _, _| {
        let t = f.store().unwrap().get(id).unwrap().clone();
        (t.title, t.context)
    });
    assert_eq!(title, "handle the empty case");
    assert_eq!(
        (ctx[0].path.as_str(), ctx[0].line, ctx[0].col),
        ("src/a.rs", 4, 7)
    );
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}

#[test]
fn the_commands_exist_and_their_keys_are_free() {
    let (app, ide) = ide();
    let ids = [
        tasks::SHOW,
        tasks::NEW,
        tasks::ACTIVATE,
        tasks::DEACTIVATE,
        tasks::DONE,
        tasks::FROM_TODO,
    ];
    for id in ids {
        assert!(
            app[ide]
                .command_list()
                .iter()
                .any(|c| c.cmd == IdeCommand::Ext(ExtCommand(id))),
            "{id}"
        );
    }
    assert!(app[ide].page("tasks").is_some());
    for id in [tasks::SHOW, tasks::ACTIVATE] {
        let key = app[ide].shortcut_of(IdeCommand::Ext(ExtCommand(id)));
        assert!(key.key.is_some(), "{id} has a key");
        let same = app[ide]
            .command_list()
            .iter()
            .filter(|c| app[ide].shortcut_of(c.cmd) == key)
            .count();
        assert_eq!(same, 1, "{id}: {key}");
    }
}

#[test]
fn the_mcp_tools_list_and_create_tasks() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let (dir, settings) = project("mcp");
    start(&mut app, ide, &dir, &settings);
    let call =
        |app: &mut App, name: &str, args: serde_json::Value| -> Result<serde_json::Value, String> {
            let out = std::rc::Rc::new(std::cell::RefCell::new(None));
            let o = out.clone();
            let name = name.to_string();
            app.with_taken_as::<Ide, _>(ide, |app, i| {
                i.call_tool(
                    app,
                    &name,
                    &args,
                    Box::new(move |_, r| *o.borrow_mut() = Some(r)),
                )
            });
            let r = out.borrow_mut().take().expect("an answer");
            r.map(|t| serde_json::from_str(&t).expect("json"))
        };
    let made = call(
        &mut app,
        "create_task",
        serde_json::json!({"title": "From an agent", "due": "2027-01-31"}),
    )
    .expect("ok");
    assert!(made["id"].is_u64());
    assert!(
        call(
            &mut app,
            "create_task",
            serde_json::json!({"title": "x", "due": "soon"})
        )
        .is_err()
    );
    let list = call(&mut app, "list_tasks", serde_json::json!({})).expect("ok");
    assert_eq!(list["count"], 1);
    assert_eq!(list["tasks"][0]["due"], "2027-01-31");
    let tools = final_forge::designer::ide::tools::mcp_tools();
    assert!(
        tools.iter().any(|t| t["name"] == "list_tasks")
            && tools.iter().any(|t| t["name"] == "create_task")
    );
    let _ = std::fs::remove_dir_all(settings.parent().unwrap().parent().unwrap());
}
