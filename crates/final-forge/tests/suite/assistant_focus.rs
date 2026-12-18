//! While the AI assistant works (a turn streams or runs tools), what it
//! sets off does not take the user's place: panes are not brought to the
//! front and keyboard focus stays where the user left it (the question
//! box).  What the user does still works, and so does everything once the
//! turn is over.

use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features;

fn new_ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_focus_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The bottom pane's page in front.
fn front(app: &App, ide: Handle<Ide>) -> Option<ComponentId> {
    app[ide].bottom_pages.and_then(|pc| app[pc].active_page())
}

/// Runs `f` on the IDE the way the IDE's own background work does (a
/// build or a test run ending, the assistant's tool calls): queued, not
/// from the user's input.
fn later(app: &mut App, ide: Handle<Ide>, f: impl FnOnce(&mut Ide, &mut App) + Send + 'static) {
    app.sender().queue(move |app| {
        app.with_taken_as::<Ide, _>(ide, |app, i| f(i, app));
    });
    app.pump(3);
}

#[test]
fn a_busy_assistant_keeps_the_panes_and_the_focus_where_the_user_left_them() {
    final_forge::register_languages();
    let (mut app, ide) = new_ide();
    let dir = folder("busy");
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let d = dir.clone();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(d)));
    // The user types a question: the assistant's box has the focus.
    let input = app[ide]
        .assistant_input()
        .expect("the assistant's question box");
    app.as_user_input(|app| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "assistant"))
    });
    app.set_focus(input.id());
    app.pump(2);
    let before = front(&app, ide);
    let tests = app[ide].page("tests").expect("the Test Explorer page").id();
    assert_ne!(before, Some(tests));
    app[ide].assistant.busy = true;

    // What the assistant sets off: the Test Explorer to the front, a file
    // opened, focus moved to another control.
    let file = dir.join("a.txt");
    later(&mut app, ide, move |i, app| {
        i.show_page(app, "tests");
        let _ = i.open_file(app, &file, None);
    });
    assert_eq!(
        front(&app, ide),
        before,
        "no pane comes to the front while the assistant works"
    );
    assert!(
        app[ide].editor_of(&dir.join("a.txt")).is_some(),
        "the file did open (in the background)"
    );
    assert_eq!(
        app.focused(),
        Some(input.id()),
        "the focus stays in the question box"
    );
    let editor = app[ide].editor_of(&dir.join("a.txt")).unwrap();
    later(&mut app, ide, move |_, app| {
        app.set_focus(editor.id());
    });
    assert_eq!(
        app.focused(),
        Some(input.id()),
        "a focus change the user did not make is undone"
    );

    // What the user does still happens: a page shown, a click elsewhere.
    app.as_user_input(|app| app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "tests")));
    assert_eq!(
        front(&app, ide),
        Some(tests),
        "the user's own command shows the page"
    );
    app.as_user_input(|app| app.set_focus(editor.id()));
    app.pump(3);
    assert_eq!(
        app.focused(),
        Some(editor.id()),
        "the user's own focus change stays"
    );

    // The turn is over: nothing jumps, and the IDE shows pages again.
    app.as_user_input(|app| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "assistant"))
    });
    let shown = front(&app, ide);
    app[ide].assistant.busy = false;
    app.pump(3);
    assert_eq!(front(&app, ide), shown, "the end of the turn moves nothing");
    later(&mut app, ide, |i, app| i.show_page(app, "tests"));
    assert_eq!(
        front(&app, ide),
        Some(tests),
        "not busy: pages come to the front as before"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
