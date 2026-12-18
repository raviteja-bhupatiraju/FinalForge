//! `Rating` (feature `rating`): values, half steps, hit testing, hover
//! preview, keyboard, read-only, accessibility and streaming.

use std::cell::Cell;
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::prelude::*;
use ccl::rating::Rating;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn rating(app: &mut App) -> (Handle<Form>, Handle<Rating>) {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let r = app.create_control::<Rating>(Some(f.id()), f.id());
    app[r].ctl_mut().set_name("Stars");
    app[r].ctl_mut().set_auto_size(false);
    app[r].ctl_mut().set_bounds(10, 10, 140, 28);
    (f, r)
}

#[test]
fn rating_values_snap_and_clamp() {
    let mut r = Rating::default();
    r.set_value(3.4);
    assert_eq!(r.value(), 3.0);
    r.set_allow_half(true);
    r.set_value(3.4);
    assert_eq!(r.value(), 3.5);
    r.set_value(9.0);
    assert_eq!(r.value(), 5.0);
    r.set_value(-1.0);
    assert_eq!(r.value(), 0.0);
    r.set_value(f64::NAN);
    assert_eq!(r.value(), 0.0);
    r.set_value(2.5);
    assert_eq!(r.value_text(), "2.5 of 5 stars");
    r.set_value(4.0);
    assert_eq!(r.value_text(), "4 of 5 stars");
}

#[test]
fn rating_hit_testing_with_halves() {
    let mut r = Rating::default();
    r.ctl.set_bounds(0, 0, 140, 28);
    let s0 = r.star_rect(0);
    let s2 = r.star_rect(2);
    assert_eq!(s2.left - s0.left, 2 * (r.star_size() + r.spacing()));
    assert_eq!(r.value_at(s2.left + 3), Some(3.0));
    r.set_allow_half(true);
    assert_eq!(r.value_at(s2.left + 3), Some(2.5));
    assert_eq!(r.value_at(s2.right - 2), Some(3.0));
    assert_eq!(r.value_at(r.star_rect(4).right + 30), None);
    // Auto-size fits the stars.
    let m = ccl::graphics::MonospaceMetrics {
        cell: Size::new(8, 16),
    };
    let p = r.preferred_size(&m).unwrap();
    assert_eq!(p.cx, r.star_rect(4).right + 5);
}

#[test]
fn rating_mouse_preview_click_and_clear() {
    let mut app = pixel_app();
    let (f, r) = rating(&mut app);
    let changes = Rc::new(Cell::new(0));
    let c = changes.clone();
    app[r].on_change.set(move |_, _, _| c.set(c.get() + 1));
    let x = 10 + app[r].star_rect(3).left + 10;
    app.dispatch(r.id(), Message::MouseEnter);
    app.dispatch(
        r.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: x - 10,
            y: 14,
        }),
    );
    assert_eq!(app[r].hover_value(), Some(4.0), "the preview");
    assert_eq!(app[r].value(), 0.0);
    app.click_at(f.id(), Point::new(x, 24));
    assert_eq!(app[r].value(), 4.0);
    app.click_at(f.id(), Point::new(x, 24));
    assert_eq!(
        app[r].value(),
        0.0,
        "AllowClear: the same value again clears"
    );
    app[r].set_allow_clear(false);
    app.click_at(f.id(), Point::new(x, 24));
    app.click_at(f.id(), Point::new(x, 24));
    assert_eq!(app[r].value(), 4.0);
    assert_eq!(changes.get(), 3);
    app[r].set_read_only(true);
    app.click_at(f.id(), Point::new(10 + app[r].star_rect(0).left + 5, 24));
    assert_eq!(app[r].value(), 4.0, "read-only");
    app.dispatch(r.id(), Message::MouseLeave);
    assert_eq!(app[r].hover_value(), None);
}

#[test]
fn rating_keyboard() {
    let mut app = pixel_app();
    let (f, r) = rating(&mut app);
    app.show_form(f.id());
    app.set_focus(r.id());
    let key = |app: &mut App, k: VirtualKey| app.key_down(k, ShiftState::empty());
    key(&mut app, VirtualKey::RIGHT);
    key(&mut app, VirtualKey::UP);
    assert_eq!(app[r].value(), 2.0);
    app[r].set_allow_half(true);
    key(&mut app, VirtualKey::LEFT);
    assert_eq!(app[r].value(), 1.5);
    key(&mut app, VirtualKey::END);
    assert_eq!(app[r].value(), 5.0);
    key(&mut app, VirtualKey::RIGHT);
    assert_eq!(app[r].value(), 5.0);
    key(&mut app, VirtualKey::HOME);
    assert_eq!(app[r].value(), 0.0);
    key(&mut app, VirtualKey(0x33));
    assert_eq!(app[r].value(), 3.0, "the digit 3");
    key(&mut app, VirtualKey(0x68));
    assert_eq!(app[r].value(), 5.0, "numpad 8, clamped");
    app[r].set_read_only(true);
    key(&mut app, VirtualKey::HOME);
    assert_eq!(app[r].value(), 5.0);
}

#[test]
fn rating_accessibility() {
    let mut app = pixel_app();
    let (f, r) = rating(&mut app);
    app[r].set_allow_half(true);
    app[r].set_value(3.5);
    app.show_form(f.id());
    let tree = build_control_tree(&app, r.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.value.as_deref()),
        (R::Slider, Some("3.5 of 5 stars"))
    );
    let num = n.numeric.unwrap();
    assert_eq!((num.value, num.max), (3.5, 5.0));
    assert!(perform_action(
        &mut app,
        r.id(),
        None,
        &AccessAction::Increment
    ));
    assert_eq!(app[r].value(), 4.0);
    assert!(perform_action(
        &mut app,
        r.id(),
        None,
        &AccessAction::Decrement
    ));
    assert!(perform_action(
        &mut app,
        r.id(),
        None,
        &AccessAction::Decrement
    ));
    assert_eq!(app[r].value(), 3.0);
    assert!(perform_action(
        &mut app,
        r.id(),
        None,
        &AccessAction::SetNumericValue(1.5)
    ));
    assert_eq!(app[r].value(), 1.5);
}

#[test]
fn rating_streams() {
    let mut app = pixel_app();
    let (f, r) = rating(&mut app);
    app[r].set_max_value(10);
    app[r].set_allow_half(true);
    app[r].set_value(7.5);
    app[r].set_read_only(true);
    app[r].set_star_color(Color::Rgb(200, 0, 0));
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Value = 7.5") && text.contains("MaxValue = 10"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    let r2 = app.find::<Rating>(f2.id(), "Stars").unwrap();
    assert_eq!(
        (
            app[r2].value(),
            app[r2].max_value(),
            app[r2].read_only(),
            app[r2].star_color()
        ),
        (7.5, 10, true, Color::Rgb(200, 0, 0))
    );
}
