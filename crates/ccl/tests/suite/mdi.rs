//! MDI forms: children in frames inside the MDI form, activation,
//! Cascade / Tile, the Window menu, closing.

use ccl::mdi::{MdiClient, MdiFrame, TileMode};
use ccl::menus::{MainMenu, MenuItem};
use ccl::prelude::*;

fn mdi_app() -> (App, ComponentId) {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    app.get_mut::<Form>(main)
        .unwrap()
        .form
        .set_form_style(FormStyle::MDIForm);
    app.get_mut::<Form>(main)
        .unwrap()
        .form
        .ctl
        .set_bounds(0, 0, 800, 600);
    app.set_main_form(Some(main.id()));
    app.show_form(main);
    (app, main.id())
}

fn child(app: &mut App, caption: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    app[f].form.set_form_style(FormStyle::MDIChild);
    app[f].form.set_caption(caption);
    app[f].form.ctl.set_size(300, 200);
    app.show_form(f);
    f.id()
}

#[test]
fn children_show_in_frames_inside_the_mdi_form() {
    let (mut app, main) = mdi_app();
    let client = app
        .control(main)
        .unwrap()
        .ctl()
        .children()
        .iter()
        .copied()
        .find(|c| app.get::<MdiClient>(*c).is_some())
        .expect("the client area");
    assert_eq!(
        app.control(client).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 800, 600),
        "it fills the form"
    );
    let a = child(&mut app, "Doc A");
    let b = child(&mut app, "Doc B");
    let frame_a = app.mdi_frame_of(a).expect("in a frame");
    let frame_b = app.mdi_frame_of(b).unwrap();
    assert_eq!(app.control(frame_a).unwrap().ctl().parent(), Some(client));
    assert_eq!(app.mdi_children(main), vec![b, a], "the active one first");
    assert_eq!(app.active_mdi_child(main), Some(b));
    assert_eq!(
        app.screen.active_form(),
        Some(main),
        "the MDI form stays the active form"
    );
    // Cascaded, and the frame wraps the form's size.
    let (ra, rb) = (
        app.control(frame_a).unwrap().ctl().bounds(),
        app.control(frame_b).unwrap().ctl().bounds(),
    );
    assert!(rb.left > ra.left && rb.top > ra.top, "{ra:?} {rb:?}");
    assert_eq!(app.control(a).unwrap().ctl().width(), 300);
    // A click in A's frame activates it and brings it on top.
    let at = Point::new(ra.left + 40, ra.top + 10);
    app.click_at(main, at);
    assert_eq!(app.active_mdi_child(main), Some(a));
    assert_eq!(
        app.control(client).unwrap().ctl().children().last(),
        Some(&frame_a)
    );
    // Ctrl+Tab goes to the next one.
    app.key_down(VirtualKey::TAB, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app.active_mdi_child(main), Some(b));
}

#[test]
fn dragging_the_caption_moves_the_frame_and_the_border_resizes_it() {
    let (mut app, main) = mdi_app();
    let a = child(&mut app, "A");
    let frame = app.mdi_frame_of(a).unwrap();
    let r = app.control(frame).unwrap().ctl().bounds();
    let grab = Point::new(r.left + 50, r.top + 12);
    app.mouse_down(
        main,
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left]),
        grab,
    );
    app.mouse_move(
        main,
        ShiftState::empty(),
        Point::new(grab.x + 30, grab.y + 20),
    );
    app.mouse_up(
        main,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(grab.x + 30, grab.y + 20),
    );
    assert_eq!(app.control(frame).unwrap().ctl().bounds(), r.offset(30, 20));
    // The bottom-right corner.
    let r = app.control(frame).unwrap().ctl().bounds();
    let corner = Point::new(r.right - 2, r.bottom - 2);
    app.mouse_down(
        main,
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left]),
        corner,
    );
    app.mouse_move(
        main,
        ShiftState::empty(),
        Point::new(corner.x + 40, corner.y + 10),
    );
    app.mouse_up(
        main,
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(corner.x + 40, corner.y + 10),
    );
    let n = app.control(frame).unwrap().ctl().bounds();
    assert_eq!((n.width(), n.height()), (r.width() + 40, r.height() + 10));
    assert_eq!(
        app.control(a).unwrap().ctl().width(),
        r.width() + 40 - 8,
        "the form follows its frame"
    );
}

#[test]
fn maximize_cascade_tile_and_minimize() {
    let (mut app, main) = mdi_app();
    let kids: Vec<ComponentId> = (0..4)
        .map(|i| child(&mut app, &format!("Doc {i}")))
        .collect();
    app.set_mdi_child_state(kids[0], WindowState::Maximized);
    assert_eq!(
        app.control(app.mdi_frame_of(kids[0]).unwrap())
            .unwrap()
            .ctl()
            .bounds(),
        Rect::bounds(0, 0, 800, 600)
    );
    assert_eq!(
        app.form(kids[0]).unwrap().form().window_state(),
        WindowState::Maximized
    );
    app.tile(main, TileMode::Horizontal);
    let tiles: Vec<Rect> = kids
        .iter()
        .map(|k| {
            app.control(app.mdi_frame_of(*k).unwrap())
                .unwrap()
                .ctl()
                .bounds()
        })
        .collect();
    assert!(
        tiles.iter().all(|r| r.width() == 400 && r.height() == 300),
        "{tiles:?}"
    );
    app.cascade(main);
    let lefts: Vec<i32> = kids
        .iter()
        .map(|k| {
            app.control(app.mdi_frame_of(*k).unwrap())
                .unwrap()
                .ctl()
                .left()
        })
        .collect();
    let mut sorted = lefts.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "each one further right: {lefts:?}");
    app.set_mdi_child_state(kids[1], WindowState::Minimized);
    let r = app
        .control(app.mdi_frame_of(kids[1]).unwrap())
        .unwrap()
        .ctl()
        .bounds();
    assert!(
        r.bottom == 600 && r.height() < 40,
        "a caption along the bottom: {r:?}"
    );
    assert!(!app.control(kids[1]).unwrap().ctl().visible());
    app.set_mdi_child_state(kids[1], WindowState::Normal);
    assert!(app.control(kids[1]).unwrap().ctl().visible());
}

#[test]
fn the_window_menu_lists_the_children_and_closing_frees_them() {
    let (mut app, main) = mdi_app();
    let menu = app.create::<MainMenu>(Some(main));
    let window = app.create_menu_item(Some(main), menu.id(), "&Window");
    app.create_menu_item(Some(main), window.id(), "&Cascade");
    app.get_mut::<Form>(main)
        .unwrap()
        .form
        .set_menu(Some(menu.id()));
    app.get_mut::<Form>(main)
        .unwrap()
        .form
        .set_window_menu(Some(window.id()));
    let a = child(&mut app, "Alpha");
    let b = child(&mut app, "Beta");
    let captions = |app: &App| {
        app.menu_items(window.id())
            .iter()
            .map(|i| app.get::<MenuItem>(*i).unwrap().caption().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(captions(&app), ["&Cascade", "-", "&1 Alpha", "&2 Beta"]);
    let items = app.menu_items(window.id());
    assert!(
        app.get::<MenuItem>(items[3]).unwrap().checked(),
        "the active one is checked"
    );
    // Choosing an item activates its child.
    app.menu_click(items[2]);
    assert_eq!(app.active_mdi_child(main), Some(a));
    // Closing frees the child and its frame; the other one is active.
    let frame = app.mdi_frame_of(a).unwrap();
    assert!(app.close_form(a));
    app.process_messages();
    assert!(!app.exists(a) && !app.exists(frame));
    assert_eq!(app.active_mdi_child(main), Some(b));
    assert_eq!(captions(&app), ["&Cascade", "-", "&1 Beta"]);
    // Ctrl+F4 closes the active one.
    app.key_down(
        VirtualKey(VirtualKey::F1.0 + 3),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    app.process_messages();
    assert!(!app.exists(b));
    assert_eq!(app.mdi_children(main), Vec::<ComponentId>::new());
    assert_eq!(captions(&app), ["&Cascade"]);
    // The client area and frames are not part of the form's stream.
    let text = ccl::rfm::write(&app, main);
    assert!(
        !text.contains("MDIClient") && !text.contains("MDIChildFrame"),
        "{text}"
    );
    assert!(app.get::<MdiFrame>(frame).is_none());
}
