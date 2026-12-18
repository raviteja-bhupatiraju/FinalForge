//! PageControl closing: close buttons, middle click and a vetoed close.

use ccl::prelude::*;

fn click_close(app: &mut App, pc: Handle<PageControl>, index: usize) {
    let (r, th) = {
        let p = app.get::<PageControl>(pc).unwrap();
        (p.tab_rects(app, app.metrics())[index].1, p.tab_height())
    };
    let x = r.right - 5 - 2;
    let y = r.top + r.height() / 2 - th - 2;
    app.dispatch(
        pc.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
}

#[test]
fn pagecontrol_close_active_tab_repairs_active() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    let p2 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_show_close_buttons(true);
    app.show_form(f);
    app.with_taken_as::<PageControl, _>(pc.id(), |app, p| {
        p.select_page(app, Some(p2.id()));
    });
    click_close(&mut app, pc, 1);
    assert!(!app.exists(p2.id()));
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page(),
        Some(p1.id())
    );
    assert!(app.control(p1.id()).unwrap().ctl().visible());
    click_close(&mut app, pc, 0);
    assert!(!app.exists(p1.id()));
    assert_eq!(app.get::<PageControl>(pc).unwrap().active_page(), None);
}

#[test]
fn pagecontrol_middle_click_closes_a_closable_tab() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    let p2 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.show_form(f);
    let middle = |app: &mut App, index: usize| {
        let (r, th) = {
            let p = app.get::<PageControl>(pc).unwrap();
            (p.tab_rects(app, app.metrics())[index].1, p.tab_height())
        };
        // The middle of the caption, away from the close button.
        let (x, y) = (r.left + 3 - 2, r.top + r.height() / 2 - th - 2);
        app.dispatch(
            pc.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Middle,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        );
    };
    middle(&mut app, 1);
    assert!(app.exists(p2.id()), "tabs without close buttons stay");
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_show_close_buttons(true);
    middle(&mut app, 1);
    assert!(!app.exists(p2.id()));
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page(),
        Some(p1.id()),
        "a middle click does not select"
    );
}

#[test]
fn pagecontrol_close_vetoed_by_on_changing_keeps_page() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    let p2 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_show_close_buttons(true);
    app.show_form(f);
    app.with_taken_as::<PageControl, _>(pc.id(), |app, p| {
        p.select_page(app, Some(p2.id()));
    });
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .on_changing
        .set(|_, _, a| a.allow = false);
    click_close(&mut app, pc, 1);
    assert!(app.exists(p2.id()) && app.exists(p1.id()));
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page(),
        Some(p2.id())
    );
}
