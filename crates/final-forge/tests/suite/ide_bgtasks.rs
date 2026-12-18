//! Background Tasks (`features/bgtasks.rs`): the registry, the status chip, the list and Cancel.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::bgtasks::{self, BackgroundTasksFeature};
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

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(3);
}

/// Waits out the idle tick that refreshes the list and the chip.
fn settle(app: &mut App) {
    std::thread::sleep(std::time::Duration::from_millis(600));
    app.pump(4);
}

fn chip(app: &App, ide: Handle<Ide>) -> String {
    let status = app[ide].status.unwrap();
    let i = app[ide].status_item_index("bgtasks").expect("the chip");
    app[status].panel_text(i).to_string()
}

fn rows(app: &mut App, ide: Handle<Ide>) -> Vec<(String, String, String)> {
    with_feature::<BackgroundTasksFeature, _>(app, ide.id(), |f, _, _| f.rows()).unwrap()
}

#[test]
fn registry_lists_progress_and_removes_on_drop() {
    let a = bgtasks::register_uncancellable("reg-a");
    let b = bgtasks::register("reg-b", || {});
    let names: Vec<String> = bgtasks::snapshot().into_iter().map(|t| t.label).collect();
    assert!(names.contains(&"reg-a".to_string()) && names.contains(&"reg-b".to_string()));
    b.set_progress(Some(250));
    let t = bgtasks::snapshot()
        .into_iter()
        .find(|t| t.id == b.id())
        .unwrap();
    assert_eq!(t.progress, Some(100));
    assert!(t.cancellable);
    let ta = bgtasks::snapshot()
        .into_iter()
        .find(|t| t.id == a.id())
        .unwrap();
    assert!(!ta.cancellable);
    assert!(!bgtasks::cancel(a.id()), "no callback, no cancel");
    let id = b.id();
    drop(b);
    assert!(bgtasks::snapshot().iter().all(|t| t.id != id));
    drop(a);
    assert_eq!(
        bgtasks::format_elapsed(std::time::Duration::from_secs(65)),
        "1:05"
    );
    assert_eq!(
        bgtasks::format_elapsed(std::time::Duration::from_secs(3723)),
        "1:02:03"
    );
    assert_eq!(bgtasks::chip_text(0), "");
    assert_eq!(bgtasks::chip_text(2), "Tasks (2)");
}

// FEATB-16: a canceled row reads "Canceling..." until the job ends.
#[test]
fn the_status_chip_counts_tasks_and_cancel_selected_runs_the_job_callback() {
    let (mut app, ide) = ide();
    settle(&mut app);
    let base = bgtasks::count();
    assert_eq!(chip(&app, ide), bgtasks::chip_text(base));
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let one = bgtasks::register("job-one", move || {
        h.fetch_add(1, Ordering::SeqCst);
    });
    let two = bgtasks::register_uncancellable("job-two");
    one.set_progress(Some(40));
    settle(&mut app);
    assert_eq!(chip(&app, ide), format!("Tasks ({})", base + 2));
    run(&mut app, ide, bgtasks::SHOW);
    let list = rows(&mut app, ide);
    let at = list
        .iter()
        .position(|r| r.0 == "job-one")
        .expect("job-one listed");
    assert_eq!(list[at].1, "40%");
    assert!(list.iter().any(|r| r.0 == "job-two" && r.1 == "..."));
    // Cancel the selected row: the callback ran, the row says Canceling... until the job ends.
    with_feature::<BackgroundTasksFeature, _>(&mut app, ide.id(), |f, _, app| {
        f.select_row(app, at)
    });
    run(&mut app, ide, bgtasks::CANCEL_SELECTED);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let canceling = rows(&mut app, ide);
    assert!(
        canceling
            .iter()
            .any(|r| r.0 == "job-one" && r.2 == "Canceling..."),
        "{canceling:?}"
    );
    assert!(canceling.iter().any(|r| r.0 == "job-two"));
    // A job finishing on its own leaves the list; at zero the chip is empty.
    drop(one);
    drop(two);
    settle(&mut app);
    assert_eq!(chip(&app, ide), bgtasks::chip_text(base));
}

#[test]
fn cancel_all_and_command_cancels_run_on_the_ui_thread() {
    let (mut app, ide) = ide();
    let hits = Arc::new(AtomicUsize::new(0));
    let (h1, h2) = (hits.clone(), hits.clone());
    let a = bgtasks::register("all-a", move || {
        h1.fetch_add(1, Ordering::SeqCst);
    });
    let b = bgtasks::register("all-b", move || {
        h2.fetch_add(1, Ordering::SeqCst);
    });
    run(&mut app, ide, bgtasks::CANCEL_ALL);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert!(
        bgtasks::snapshot()
            .iter()
            .filter(|t| t.id == a.id() || t.id == b.id())
            .all(|t| t.cancelling.is_some())
    );
    let (ia, ib) = (a.id(), b.id());
    drop(a);
    drop(b);
    assert!(bgtasks::snapshot().iter().all(|t| t.id != ia && t.id != ib));
    // A job whose cancel is an IDE command: the command runs at the next idle tick.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status(app, "A note to read."));
    assert_eq!(app[ide].notifications.unread(), 1);
    let c = bgtasks::register_command("cmd-job", ide.id(), "Notifications.MarkAllRead");
    assert!(bgtasks::cancel(c.id()));
    settle(&mut app);
    assert_eq!(app[ide].notifications.unread(), 0, "the cancel command ran");
}

#[test]
fn the_no_tasks_note_goes_when_a_task_starts() {
    let (mut app, ide) = ide();
    // The registry is process-wide: this holds because nextest runs each test in its own process.
    settle(&mut app);
    assert_eq!(bgtasks::count(), 0, "no other task runs in this process");
    run(&mut app, ide, bgtasks::SHOW);
    settle(&mut app);
    let note = |app: &mut App| {
        with_feature::<BackgroundTasksFeature, _>(app, ide.id(), |f, _, app| f.summary(app))
            .unwrap()
    };
    assert_eq!(note(&mut app), "No background tasks.");
    let job = bgtasks::register("note-job", || {});
    settle(&mut app);
    assert_eq!(
        note(&mut app),
        "",
        "a running task contradicts 'No background tasks.'"
    );
    drop(job);
    settle(&mut app);
    assert_eq!(note(&mut app), "No background tasks.");
}
