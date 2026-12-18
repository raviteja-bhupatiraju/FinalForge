//! Focus: moved from a click handler, and moved away from a hidden control or container.

use std::cell::Cell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::stdctrls::{Button, Edit};

#[test]
fn focus_moved_from_a_click_handler_kills_the_old_focus() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    app.get_mut::<Button>(b).unwrap().set_bounds(10, 10, 75, 25);
    app.get_mut::<Edit>(e).unwrap().set_bounds(10, 50, 100, 23);
    let exits = Rc::new(Cell::new(0));
    let x = exits.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_exit
        .set(move |_, _, _| x.set(x.get() + 1));
    let eid = e.id();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |app, _s, _| {
            app.set_focus(eid);
        });
    app.show_form(f);
    app.click_at(f.id(), Point::new(20, 20));
    assert_eq!(app.focused(), Some(eid));
    assert!(!app.get::<Button>(b).unwrap().focused());
    assert!(app.get::<Edit>(e).unwrap().focused());
    assert_eq!(exits.get(), 1);
}

/// Hiding the focused control, or the panel that holds it, moves focus to the next one.
#[test]
fn hiding_the_focused_control_moves_focus() {
    for via_container in [false, true] {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let panel = via_container.then(|| app.create_control::<Panel>(Some(f.id()), f.id()));
        let holder = panel.map_or(f.id(), |p| p.id());
        let e = app.create_control::<Edit>(Some(f.id()), holder);
        let e2 = app.create_control::<Edit>(Some(f.id()), f.id());
        app.show_form(f);
        app.set_focus(e.id());
        match panel {
            Some(p) => app.get_mut::<Panel>(p).unwrap().set_visible(false),
            None => app.get_mut::<Edit>(e).unwrap().set_visible(false),
        }
        app.sync();
        assert_eq!(
            app.focused(),
            Some(e2.id()),
            "via container: {via_container}"
        );
        assert!(!app.get::<Edit>(e).unwrap().focused());
        app.type_text("xyz");
        assert_eq!(app.get::<Edit>(e).unwrap().text(), "");
        assert_eq!(app.get::<Edit>(e2).unwrap().text(), "xyz");
    }
}
