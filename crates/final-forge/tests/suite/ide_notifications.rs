//! The notification history, headless: a failing action lands in the list with its severity and
//! source, the bell counts the unread ones (and names the count for a screen reader), opening the
//! window marks them read, the history keeps 200, Clear All empties it, repeats coalesce, filters,
//! actions, dismiss, and a failure posted from a worker thread arrives.

use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::notifications::{self, NotificationsFeature};
use final_forge::designer::ide::features::{ExtCommand, with_feature};
use final_forge::designer::ide::notifications::{Action, Severity, post_from_worker};
use final_forge::designer::ide::{Ide, IdeCommand};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    // Whatever the start said is not under test.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.notifications.clear();
        i.sync_notification_bell(app);
    });
    (app, ide)
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(3);
}

/// Pumps frames until `done` holds, at most five seconds.
fn pump_until(app: &mut App, what: &str, mut done: impl FnMut(&App) -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !done(app) {
        assert!(
            std::time::Instant::now() < end,
            "timed out waiting for {what}"
        );
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn say(app: &mut App, ide: Handle<Ide>, text: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status(app, text));
}

fn rows(app: &mut App, ide: Handle<Ide>) -> Vec<(String, String, String, String)> {
    with_feature::<NotificationsFeature, _>(app, ide.id(), |f, _, _| f.rows()).unwrap()
}

/// The bell: `(text, accessible name)`.
fn bell(app: &App, ide: Handle<Ide>) -> (String, String) {
    let status = app[ide].status.unwrap();
    let i = app[ide].status_item_index("bell").expect("the bell panel");
    (
        app[status].panel_text(i).to_string(),
        app[status].panels().get(i).unwrap().tip.clone(),
    )
}

#[test]
fn a_failing_action_is_in_the_list_with_its_severity_and_counts_unread() {
    let (mut app, ide) = ide();
    // Opening a file that is not there fails with a status message.
    let missing = std::env::temp_dir().join(format!("ff_no_such_file_{}.rs", std::process::id()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &missing, None));
    app.pump(2);
    let n = app[ide]
        .notifications
        .iter()
        .next()
        .expect("an entry")
        .clone();
    assert!(n.text.starts_with("Could not open"), "{}", n.text);
    assert_eq!(n.severity, Severity::Error);
    assert_eq!(n.source, "IDE");
    assert!(!n.read);
    let unread = app[ide].notifications.unread();
    assert!(unread >= 1);
    assert_eq!(
        bell(&app, ide),
        (
            format!("\u{1F514} {unread}"),
            format!("Notifications, {unread} unread")
        )
    );
    run(&mut app, ide, notifications::SHOW);
    let list = rows(&mut app, ide);
    assert_eq!(list[0].0, "Error");
    assert!(list[0].2.starts_with("Could not open"));
}

#[test]
fn three_messages_list_newest_first_and_opening_marks_them_read() {
    let (mut app, ide) = ide();
    for t in ["First note.", "Second note.", "Third note."] {
        say(&mut app, ide, t);
    }
    assert_eq!(app[ide].notifications.unread(), 3);
    assert_eq!(bell(&app, ide).1, "Notifications, 3 unread");
    assert_eq!(bell(&app, ide).0, "\u{1F514} 3");
    run(&mut app, ide, notifications::SHOW);
    let texts: Vec<String> = rows(&mut app, ide).into_iter().map(|r| r.2).collect();
    assert_eq!(texts, ["Third note.", "Second note.", "First note."]);
    assert_eq!(app[ide].notifications.unread(), 0);
    assert_eq!(bell(&app, ide).0, "\u{1F514}");
    assert_eq!(bell(&app, ide).1, "Notifications, none unread");
    assert!(app[ide].page_visible(&app, notifications::PAGE));
    let summary =
        with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, _, app| f.summary(app))
            .unwrap();
    assert_eq!(summary, "3 notifications, 0 unread");
}

#[test]
fn the_history_keeps_200_and_clear_all_empties_it() {
    let (mut app, ide) = ide();
    for i in 0..250 {
        say(&mut app, ide, &format!("Message number {i}."));
        // Distinct texts: nothing coalesces.
    }
    assert_eq!(app[ide].notifications.len(), 200);
    run(&mut app, ide, notifications::SHOW);
    let list = rows(&mut app, ide);
    assert_eq!(list.len(), 200);
    assert_eq!(list[0].2, "Message number 249.");
    assert_eq!(list[199].2, "Message number 50.");
    run(&mut app, ide, notifications::CLEAR);
    assert!(app[ide].notifications.is_empty());
    assert!(rows(&mut app, ide).is_empty());
    assert_eq!(bell(&app, ide).0, "\u{1F514}");
}

#[test]
fn a_new_message_while_the_window_is_open_is_read_as_it_arrives() {
    let (mut app, ide) = ide();
    run(&mut app, ide, notifications::SHOW);
    say(&mut app, ide, "Arrives while open.");
    assert_eq!(app[ide].notifications.unread(), 1);
    pump_until(&mut app, "the open window to read it", |app| {
        app[ide].notifications.unread() == 0
    });
    assert_eq!(app[ide].notifications.unread(), 0);
    assert_eq!(rows(&mut app, ide)[0].2, "Arrives while open.");
}

#[test]
fn the_same_message_twice_in_a_moment_is_one_entry_with_a_count() {
    let (mut app, ide) = ide();
    say(&mut app, ide, "Saved twice.");
    say(&mut app, ide, "Saved twice.");
    assert_eq!(app[ide].notifications.len(), 1);
    run(&mut app, ide, notifications::SHOW);
    assert_eq!(rows(&mut app, ide)[0].2, "Saved twice. (x2)");
}

#[test]
fn filter_dismiss_and_actions() {
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_status_as(
            app,
            Severity::Error,
            "Build",
            Some(Action::open_pane("Open Output", "output")),
            "Build failed: 2 error(s).",
        );
        i.set_status_as(app, Severity::Warning, "Git", None, "Detached HEAD.");
        i.set_status_as(app, Severity::Info, "Git", None, "Fetched.");
    });
    run(&mut app, ide, notifications::SHOW);
    let list = rows(&mut app, ide);
    assert_eq!(list.len(), 3);
    assert_eq!(
        list[2],
        (
            "Error".into(),
            "Build".into(),
            "Build failed: 2 error(s).".into(),
            "Open Output".into()
        )
    );
    // Only the errors.
    with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.set_severity_filter(ide, app, 1)
    });
    let list = rows(&mut app, ide);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].1, "Build");
    // Its action shows the Output pane.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_page(app, "output"));
    with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, _, app| f.select_row(app, 0));
    run(&mut app, ide, notifications::RUN_ACTION);
    assert!(app[ide].page_visible(&app, "output"));
    // Dismiss it: the list is empty, the history keeps the other two.
    with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, _, app| f.select_row(app, 0));
    run(&mut app, ide, notifications::DISMISS);
    assert!(rows(&mut app, ide).is_empty());
    assert_eq!(app[ide].notifications.len(), 2);
    with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.set_severity_filter(ide, app, 0)
    });
    assert_eq!(rows(&mut app, ide).len(), 2);
}

#[test]
fn copy_puts_the_notification_text_on_the_clipboard() {
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_status_as(app, Severity::Error, "Build", None, "Build failed.")
    });
    run(&mut app, ide, notifications::SHOW);
    with_feature::<NotificationsFeature, _>(&mut app, ide.id(), |f, _, app| f.select_row(app, 0));
    run(&mut app, ide, notifications::COPY);
    let text = app.clipboard_text();
    assert!(text.contains("Error (Build): Build failed."), "{text}");
}

#[test]
fn a_worker_failure_arrives_and_errors_toast_without_a_storm() {
    let (mut app, ide) = ide();
    post_from_worker(
        Severity::Error,
        "Scratch cleanup",
        "Could not remove stale scratch build output x",
    );
    pump_until(&mut app, "the worker's failure", |app| {
        app[ide].notifications.iter().next().is_some()
    });
    let n = app[ide]
        .notifications
        .iter()
        .next()
        .expect("the worker's failure")
        .clone();
    assert_eq!(
        (n.severity, n.source.as_str()),
        (Severity::Error, "Scratch cleanup")
    );
    // A burst of failures: all are in the history, few toasts are on screen.
    for i in 0..12 {
        app.with_taken_as::<Ide, _>(ide, |app, x| {
            x.set_status_as(app, Severity::Error, "Build", None, format!("Failure {i}."))
        });
    }
    assert!(app[ide].notifications.len() >= 12);
    assert!(ccl::notifier::stacked_rects(&app).len() <= 3);
}

#[test]
fn the_command_is_in_the_view_menu_and_the_palette() {
    let (app, ide) = ide();
    let spec = app[ide]
        .feature_command_specs()
        .into_iter()
        .find(|c| c.id == notifications::SHOW)
        .expect("the command");
    assert_eq!(spec.caption.replace('&', ""), "Notifications: Show");
    assert_eq!(spec.menu, "&View/Tool &Windows");
}

#[test]
fn messages_stay_unread_while_the_bottom_pane_shows_another_tab() {
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.show_pane(app, "messages");
    });
    app.pump(3);
    for t in ["One.", "Two.", "Three."] {
        say(&mut app, ide, t);
    }
    std::thread::sleep(Duration::from_millis(250));
    app.pump(3);
    assert!(!app[ide].page_visible(&app, notifications::PAGE));
    assert_eq!(app[ide].notifications.unread(), 3);
    assert_eq!(bell(&app, ide).0, "\u{1F514} 3");
}
