//! `Badge` (feature `badge`): text, sizing, attaching to a control's
//! corner and following it, accessibility and streaming.

use ccl::access::AccessibleRole as R;
use ccl::access::tree::build_control_tree;
use ccl::badge::{BADGE_HEIGHT, Badge, BadgeCorner, DOT_SIZE};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    f
}

#[test]
fn badge_text_counts_caps_and_dots() {
    let mut b = Badge::default();
    assert_eq!(b.display_text(), None, "0 shows nothing");
    b.set_show_zero(true);
    assert_eq!(b.display_text().as_deref(), Some("0"));
    b.set_count(7);
    assert_eq!(b.display_text().as_deref(), Some("7"));
    b.set_count(150);
    assert_eq!(b.display_text().as_deref(), Some("99+"));
    b.set_max_count(999);
    assert_eq!(b.display_text().as_deref(), Some("150"));
    b.set_text("New");
    assert_eq!(b.display_text().as_deref(), Some("New"));
    b.set_dot(true);
    assert_eq!(b.display_text().as_deref(), Some(""));
    assert_eq!(ccl::badge::accessible_text(&b), "New");
}

#[test]
fn badge_sizes_to_its_text() {
    let app = pixel_app();
    let m = app.metrics();
    let mut b = Badge::default();
    let font = Font::default();
    assert_eq!(b.badge_size(m, &font), Size::new(0, 0));
    b.set_count(3);
    let one = b.badge_size(m, &font);
    assert_eq!(one.cx, one.cy, "one digit: a circle");
    assert!(one.cy >= BADGE_HEIGHT);
    b.set_count(88);
    b.set_max_count(9);
    let wide = b.badge_size(m, &font);
    assert!(
        wide.cx > one.cx && wide.cy == one.cy,
        "9+ is a pill: {wide:?}"
    );
    b.set_dot(true);
    assert_eq!(b.badge_size(m, &font), Size::new(DOT_SIZE, DOT_SIZE));
}

#[test]
fn badge_sits_on_the_attached_controls_corner_and_follows_it() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let panel = app.create_control::<Panel>(Some(f.id()), f.id());
    app[panel].ctl_mut().set_bounds(20, 20, 300, 200);
    let button = app.create_control::<Button>(Some(f.id()), panel.id());
    app[button].ctl_mut().set_bounds(40, 50, 100, 30);
    // Created on the form: attaching moves it next to the button.
    let b = app.create_control::<Badge>(Some(f.id()), f.id());
    app[b].set_count(5);
    app[b].set_attached(Some(button.id()));
    app.pump(2);
    assert_eq!(
        app[b].ctl().parent(),
        Some(panel.id()),
        "the button's sibling"
    );
    let kids = app[panel].ctl().children().to_vec();
    assert_eq!(kids.last(), Some(&b.id()), "in front of the button");
    let r = app[b].ctl().bounds();
    let centre = Point::new(r.left + r.width() / 2, r.top + r.height() / 2);
    assert!(
        (centre.x - 140).abs() <= r.height() / 2 && (centre.y - 50).abs() <= r.height() / 2,
        "on the top right corner: {r:?}"
    );
    // The button moves and grows: the badge follows.
    app[button].ctl_mut().set_bounds(60, 80, 140, 30);
    app.pump(1);
    let r2 = app[b].ctl().bounds();
    assert_eq!((r2.left - r.left, r2.top - r.top), (60, 30));
    // Other corners and offsets.
    app[b].set_corner(BadgeCorner::BottomLeft);
    app[b].set_offset_x(-2);
    let p = app[b].place_for(Rect::bounds(60, 80, 140, 30), Size::new(18, 18));
    assert_eq!((p.left + 9 + 2, p.top + 9), (60 + 4, 110 - 4));
    // Nothing to show: no size, so it covers nothing.
    app[b].set_count(0);
    app.pump(1);
    assert_eq!(app[b].ctl().bounds().size(), Size::new(0, 0));
    // The button goes: the badge lets go.
    app.destroy(button.id());
    app.pump(1);
    assert_eq!(app[b].attached(), None);
}

#[test]
fn badge_name_joins_count_and_caption_and_attachment_and_corner_round_trip_through_rfm() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let button = app.create_control::<Button>(Some(f.id()), f.id());
    app[button].ctl_mut().set_name("Inbox");
    app[button].ctl_mut().set_bounds(40, 50, 100, 30);
    let b = app.create_control::<Badge>(Some(f.id()), f.id());
    app[b].ctl_mut().set_name("Badge1");
    app[b].set_count(3);
    app[b].ctl_mut().set_caption("unread messages");
    app[b].set_attached(Some(button.id()));
    app[b].set_corner(BadgeCorner::TopLeft);
    app[b].set_badge_color(Color::Rgb(0, 120, 212));
    app.show_form(f.id());
    app.pump(1);
    let tree = build_control_tree(&app, b.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.name.as_str()),
        (R::StaticText, "3 unread messages")
    );
    assert!(!app.can_focus(b.id()));
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Attached = Inbox")
            && text.contains("Corner = bcTopLeft")
            && text.contains("Count = 3"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    let b2 = app.find::<Badge>(f2.id(), "Badge1").unwrap();
    let inbox2 = app.find::<Button>(f2.id(), "Inbox").unwrap();
    assert_eq!(app[b2].attached(), Some(inbox2.id()));
    assert_eq!(
        (app[b2].count(), app[b2].corner(), app[b2].badge_color()),
        (3, BadgeCorner::TopLeft, Color::Rgb(0, 120, 212))
    );
}
