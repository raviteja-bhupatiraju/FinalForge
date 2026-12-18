//! Dragging a class from the palette onto the design surface.

use crate::support_designer::setup;
use ccl::prelude::*;
use final_forge::designer::DesignSurface;

#[test]
fn dragging_with_a_palette_class_draws_the_new_controls_bounds() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let host = app.control(root).unwrap().ctl().parent().unwrap();
    let origin = final_forge::designer::bounds_in_root(&app, host, surface.id());
    let at = |x: i32, y: i32| Point::new(origin.left + x, origin.top + y);
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = Some("Memo".into());
    app.mouse_down(
        host,
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left]),
        at(17, 15),
    );
    app.mouse_move(host, ShiftState::of(&[ShiftKey::Left]), at(150, 90));
    app.mouse_up(host, MouseButton::Left, ShiftState::empty(), at(161, 97));
    let memo = app.find_component(root, "Memo1").expect("placed");
    assert_eq!(
        app.control(memo).unwrap().ctl().bounds(),
        Rect::bounds(16, 16, 144, 80),
        "snapped to the grid"
    );
    // One undo step removes it again.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(app.find_component(root, "Memo1").is_none());
}

#[test]
fn a_class_dragged_from_the_palette_lands_where_it_is_dropped() {
    final_forge::register_languages();
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;
    use final_forge::designer::palette::ComponentPalette;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let (palette, surface, root) = {
        let i = app.get::<Ide>(ide).unwrap();
        (
            i.palette.unwrap(),
            i.surface.unwrap(),
            i.design_root.unwrap(),
        )
    };
    let row_h = app
        .get::<ComponentPalette>(palette)
        .unwrap()
        .row_height(app.metrics());
    let row = 1 + final_forge::designer::palette::standard_categories()[0]
        .classes
        .iter()
        .position(|c| c == "Button")
        .unwrap() as i32;
    let from = app.client_to_form(palette.id(), Point::new(40, row * row_h + row_h / 2));
    let to = app.client_to_form(surface.id(), Point::new(100, 60));
    let left = ShiftState::of(&[ShiftKey::Left]);
    app.mouse_down(ide.id(), MouseButton::Left, left, from);
    app.mouse_move(ide.id(), left, Point::new(from.x - 20, from.y));
    app.mouse_move(ide.id(), left, Point::new(to.x - 30, to.y));
    app.mouse_move(ide.id(), left, to);
    // The icon follows the pointer; the form outlines the button's size
    // where it will land.
    assert_eq!(
        app.drag_image(),
        Some(&final_forge::designer::palette::drag_image("Button"))
    );
    let size = {
        let b = <ccl::stdctrls::Button as Default>::default();
        (b.width(), b.height())
    };
    let (outline, ok) = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .drop_preview()
        .expect("outline");
    assert!(ok);
    assert_eq!(
        (outline.left, outline.top, outline.width(), outline.height()),
        (104, 64, size.0, size.1)
    );
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), to);
    assert_eq!(app.drag_image(), None, "gone after the drop");
    assert_eq!(
        app.get::<DesignSurface>(surface).unwrap().drop_preview(),
        None
    );
    let b = app.find_component(root, "Button1").expect("dropped");
    let r = final_forge::designer::bounds_in_root(&app, root, b);
    assert_eq!(
        (r.left, r.top),
        (104, 64),
        "at the drop point, snapped to the grid"
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .pending_class,
        None
    );
}

#[test]
fn escape_cancels_a_palette_drag() {
    final_forge::register_languages();
    use ccl::widgetsets::text::TextWidgetset;
    use final_forge::designer::ide::Ide;
    use final_forge::designer::palette::ComponentPalette;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let (palette, surface, root) = {
        let i = app.get::<Ide>(ide).unwrap();
        (
            i.palette.unwrap(),
            i.surface.unwrap(),
            i.design_root.unwrap(),
        )
    };
    let row_h = app
        .get::<ComponentPalette>(palette)
        .unwrap()
        .row_height(app.metrics());
    let from = app.client_to_form(palette.id(), Point::new(40, 3 * row_h + row_h / 2));
    let to = app.client_to_form(surface.id(), Point::new(100, 60));
    let left = ShiftState::of(&[ShiftKey::Left]);
    app.mouse_down(ide.id(), MouseButton::Left, left, from);
    app.mouse_move(ide.id(), left, Point::new(from.x - 20, from.y));
    app.mouse_move(ide.id(), left, to);
    assert!(app.drag_image().is_some());
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .drop_preview()
            .is_some()
    );
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert_eq!(app.drag_image(), None);
    assert_eq!(
        app.get::<DesignSurface>(surface).unwrap().drop_preview(),
        None
    );
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), to);
    assert!(
        app.find_component(root, "Button1").is_none()
            && app.find_component(root, "Label1").is_none(),
        "nothing dropped"
    );
}
