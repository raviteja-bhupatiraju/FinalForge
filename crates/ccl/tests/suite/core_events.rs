//! Events: set or cleared inside their own handler, method name case and modal close.

use std::cell::Cell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::stdctrls::Button;

#[test]
fn event_set_or_clear_inside_its_own_handler_sticks() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let count = Rc::new(Cell::new(0));
    let c2 = count.clone();
    // A one-shot handler that unassigns itself (`OnClick := nil`).
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_app, s, _| {
            c2.set(c2.get() + 1);
            s.as_control_mut().unwrap().ctl_mut().on_click.clear();
        });
    app.click(b.id());
    app.click(b.id());
    assert_eq!(count.get(), 1);
    assert_eq!(app.get::<Button>(b).unwrap().on_click.len(), 0);
    // A handler that replaces itself.
    let c3 = count.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_app, s, _| {
            c3.set(c3.get() + 100);
            let c4 = c3.clone();
            s.as_control_mut()
                .unwrap()
                .ctl_mut()
                .on_click
                .set(move |_, _, _| c4.set(c4.get() + 1000));
        });
    app.click(b.id());
    assert_eq!(app.get::<Button>(b).unwrap().on_click.len(), 1);
    app.click(b.id());
    assert_eq!(count.get(), 1101);
    // Adding inside a handler still multicasts.
    let c5 = count.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_app, s, _| {
            let c6 = c5.clone();
            s.as_control_mut()
                .unwrap()
                .ctl_mut()
                .on_click
                .add(move |_, _, _| c6.set(c6.get() + 1));
        });
    app.click(b.id());
    assert_eq!(app.get::<Button>(b).unwrap().on_click.len(), 2);
}

#[test]
fn app_event_cleared_inside_handler_sticks() {
    let mut app = App::headless();
    let n = Rc::new(Cell::new(0));
    let n2 = n.clone();
    app.on_command.set(move |app, _| {
        n2.set(n2.get() + 1);
        app.on_command.clear();
    });
    app.run_command("a".into());
    app.run_command("b".into());
    assert_eq!(n.get(), 1);
    assert!(!app.on_command.is_assigned());
}

#[test]
fn method_names_are_case_insensitive() {
    let mut app = App::headless();
    let hit = Rc::new(Cell::new(false));
    let h = hit.clone();
    app.methods
        .register::<()>("Button1Click", move |_, _, _| h.set(true));
    let src = "object F: Form\n  object B: Button\n    OnClick = button1click\n  end\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let b = app.find_component(r.root.unwrap(), "B").unwrap();
    app.click(b);
    assert!(hit.get());
    assert_eq!(app.methods.names(), vec!["Button1Click"]);
}

#[test]
fn closing_a_modal_form_fires_on_close() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    app.show_form(main);
    let dlg = app.create::<Form>(Some(main.id()));
    let closed = Rc::new(Cell::new(0));
    let c = closed.clone();
    app.get_mut::<Form>(dlg)
        .unwrap()
        .form
        .on_close
        .set(move |_, _, args| {
            c.set(c.get() + 1);
            if c.get() == 1 {
                args.action = CloseAction::None;
            }
        });
    let d = dlg.id();
    app.sender().queue(move |app| {
        assert!(!app.close_form(d));
        assert!(app.close_form(d));
    });
    assert_eq!(app.show_modal(dlg), ModalResult::Cancel);
    assert_eq!(closed.get(), 2);
}
