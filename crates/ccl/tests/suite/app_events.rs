//! Application events: minimize and restore, and the events component relays.

use super::framework::log;
#[cfg(feature = "app-events")]
use ccl::appevents::ApplicationEvents;
use ccl::prelude::*;
use ccl::widgetset::InputEvent;

#[test]
fn minimize_and_restore_fire_application_events() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f);
    let events = log();
    let e = events.clone();
    app.events
        .on_minimize
        .add(move |_, _| e.borrow_mut().push("min".into()));
    let e = events.clone();
    app.events
        .on_restore
        .add(move |_, _| e.borrow_mut().push("restore".into()));
    let e = events.clone();
    app[f]
        .form
        .on_window_state_change
        .set(move |_, _, _| e.borrow_mut().push("state".into()));
    app.minimize();
    app.restore();
    // From the widgetset.
    app.handle_input(InputEvent::WindowStateChanged {
        form: f.id(),
        state: WindowState::Minimized,
        restored: Rect::bounds(0, 0, 10, 10),
    });
    assert_eq!(
        *events.borrow(),
        vec!["state", "min", "state", "restore", "state", "min"]
    );
}

#[cfg(feature = "app-events")]
#[test]
fn application_events_component_relays() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let ae = app.create::<ApplicationEvents>(Some(f.id()));
    let events = log();
    let e = events.clone();
    app[ae]
        .events
        .on_activate
        .set(move |_, _, _| e.borrow_mut().push("activate".into()));
    let e = events.clone();
    app[ae]
        .events
        .on_deactivate
        .set(move |_, _, _| e.borrow_mut().push("deactivate".into()));
    let e = events.clone();
    app[ae]
        .events
        .on_modal_begin
        .set(move |_, _, _| e.borrow_mut().push("modal".into()));
    let e = events.clone();
    app.events
        .on_deactivate
        .add(move |_, _| e.borrow_mut().push("app deactivate".into()));
    app.handle_input(InputEvent::AppActivate(false));
    app.handle_input(InputEvent::AppActivate(false));
    assert!(!app.active());
    app.handle_input(InputEvent::AppActivate(true));
    assert_eq!(
        *events.borrow(),
        vec![
            "app deactivate".to_string(),
            "deactivate".to_string(),
            "activate".to_string()
        ]
    );
    // Freed: no more relays.
    app.destroy(ae);
    app.handle_input(InputEvent::AppActivate(false));
    assert_eq!(events.borrow().len(), 4);
}
