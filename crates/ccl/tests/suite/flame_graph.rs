//! `FlameGraph`: layout, hit testing, click and zoom events, keyboard,
//! search and clearing the data.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::dashboard::flamegraph::{FlameFrame, FlameFrameArgs, FlameGraph};
use ccl::prelude::*;

fn left(x: i32, y: i32) -> MouseArgs {
    MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y,
    }
}

fn key(app: &mut App, id: ComponentId, k: VirtualKey) {
    app.dispatch(
        id,
        Message::KeyDown(KeyArgs {
            key: Some(k),
            shift: ShiftState::empty(),
        }),
    );
}

fn graph(app: &mut App) -> (Handle<Form>, Handle<FlameGraph>) {
    let f = app.create_form::<Form>();
    app.control_mut(f.id())
        .unwrap()
        .ctl_mut()
        .set_size(600, 400);
    let g = app.create_control::<FlameGraph>(Some(f.id()), f.id());
    app.control_mut(g.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 90);
    app[g].set_root(Some(
        FlameFrame::new("main", 10.0)
            .child(
                FlameFrame::new("alpha", 20.0)
                    .child(FlameFrame::new("alpha1", 10.0))
                    .tag(7),
            )
            .child(FlameFrame::with_total(
                "beta",
                70.0,
                vec![FlameFrame::new("beta1", 30.0)],
            )),
    ));
    app.show_form(f);
    app.pump(1);
    (f, g)
}

#[test]
fn click_selects_and_fires_with_the_frame() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let got = Rc::new(RefCell::new(Vec::<FlameFrameArgs>::new()));
    let sink = got.clone();
    app[g]
        .on_frame_click
        .set(move |_, _, a| sink.borrow_mut().push(a.clone()));
    // The second row from the bottom, left part: "alpha".
    app.dispatch(g.id(), Message::MouseDown(left(20, 67)));
    assert_eq!(app[g].selected(), Some(1));
    let got = got.borrow();
    assert_eq!(
        (got[0].name.as_str(), got[0].tag, got[0].id),
        ("alpha", 7, 1)
    );
    assert!((got[0].percent - 30.0 / 110.0 * 100.0).abs() < 1e-9);
}

#[test]
fn zoom_in_and_out() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    let zooms = Rc::new(RefCell::new(Vec::<i32>::new()));
    let sink = zooms.clone();
    app[g]
        .on_zoom_change
        .set(move |_, _, a| sink.borrow_mut().push(a.id));
    let mut ctrl = ShiftState::empty();
    ctrl.include(ShiftKey::Ctrl);
    app.dispatch(
        g.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ctrl,
            x: 300,
            y: 67,
        }),
    );
    assert_eq!(app[g].zoomed(), Some(3));
    // Zoomed frame fills the width.
    let r = app[g].frame_rect(3).unwrap();
    assert_eq!((r.left, r.right), (0, 399));
    assert_eq!(app[g].selected(), Some(3));
    assert_eq!(
        app[g].frame_rect(1),
        None,
        "siblings of the zoomed frame leave"
    );
    key(&mut app, g.id(), VirtualKey::ESCAPE);
    assert_eq!(app[g].zoomed(), None);
    assert_eq!(*zooms.borrow(), vec![3, -1]);
}

#[test]
fn keyboard_walks_the_tree() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    key(&mut app, g.id(), VirtualKey::UP);
    assert_eq!(app[g].selected(), Some(0), "the first key selects the root");
    key(&mut app, g.id(), VirtualKey::UP);
    assert_eq!(app[g].selected(), Some(3), "the widest callee");
    key(&mut app, g.id(), VirtualKey::LEFT);
    assert_eq!(app[g].selected(), Some(1));
    key(&mut app, g.id(), VirtualKey::DOWN);
    assert_eq!(app[g].selected(), Some(0));
}

#[test]
fn search_and_clearing_the_data() {
    let mut app = App::headless();
    let (_f, g) = graph(&mut app);
    app[g].set_search_text("ALPHA");
    assert_eq!(app[g].match_count(), 2);
    app[g].set_root(None);
    assert_eq!(app[g].frame_count(), 0);
    assert_eq!(app[g].frame_at(10, 80), None);
}
