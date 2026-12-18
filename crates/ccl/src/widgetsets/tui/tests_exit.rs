//! Every program on the terminal can be closed: Ctrl+Q, Ctrl+C (where nothing else wants it) and the `[x]` of the
//! base form end the application like the X of a window, a modal dialog first, and `OnCloseQuery` can refuse.

use std::cell::Cell as StdCell;
use std::rc::Rc;

use super::*;
use crate::prelude::*;

/// A main form with a caption, a button and (optionally) an edit, on an 80 x 25 screen.
fn rig(theme: Theme, edit: bool) -> (App, HeadlessHandle, ComponentId) {
    let (mut ws, h) = TuiWidgetset::headless(80, 25);
    ws.set_theme(theme);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Plain");
    let button = app.create::<Button>(Some(me));
    app.set_parent(button.id(), Some(me));
    app.control_mut(button)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(16, 32, 96, 24));
    let mut focus = None;
    if edit {
        let e = app.create::<Edit>(Some(me));
        app.set_parent(e.id(), Some(me));
        app.control_mut(e)
            .unwrap()
            .ctl_mut()
            .set_bounds_rect(Rect::bounds(16, 80, 200, 24));
        focus = Some(e.id());
    }
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    if let Some(e) = focus {
        app.set_focus(e);
        app.pump(2);
    }
    (app, h, me)
}

fn settle(app: &mut App, h: &HeadlessHandle) {
    for _ in 0..400 {
        app.pump(1);
        if h.pending() == 0 {
            break;
        }
    }
    app.pump(3);
}

#[test]
fn ctrl_q_closes_a_plain_form() {
    let (mut app, h, _) = rig(Theme::Textual, false);
    h.focus(false);
    h.focus(true);
    settle(&mut app, &h);
    assert!(
        !app.terminated(),
        "losing and gaining the terminal's focus does not close"
    );
    h.ctrl('Q');
    settle(&mut app, &h);
    assert!(app.terminated());
}

#[test]
fn ctrl_c_closes_unless_it_copies_a_selection() {
    let (mut app, h, _) = rig(Theme::Textual, false);
    h.ctrl('C');
    settle(&mut app, &h);
    assert!(app.terminated(), "nothing wants Ctrl+C");
    let (mut app, h, _) = rig(Theme::Textual, true);
    h.type_char('a');
    h.ctrl('A');
    h.ctrl('C');
    settle(&mut app, &h);
    assert!(
        !app.terminated(),
        "an edit with a selection keeps Ctrl+C for copy"
    );
    h.key(VirtualKey::RIGHT, ShiftState::empty());
    h.ctrl('C');
    settle(&mut app, &h);
    assert!(app.terminated(), "nothing selected: nothing to copy");
}

#[test]
fn the_header_shows_the_exit_and_a_click_on_it_closes() {
    for theme in [Theme::Textual] {
        let (mut app, h, _) = rig(theme, false);
        settle(&mut app, &h);
        let top = h.screen().lines().next().unwrap_or_default().to_string();
        assert!(
            top.contains("[x]") && top.contains("^Q Quit"),
            "header: {top}"
        );
        let (c, r) = h.find("[x]").unwrap();
        h.click(c as i32 + 1, r as i32);
        settle(&mut app, &h);
        assert!(app.terminated());
    }
}

#[test]
fn a_click_on_the_x_of_a_menu_bar_closes_in_the_classic_look_too() {
    let (mut ws, h) = TuiWidgetset::headless(80, 25);
    ws.set_theme(Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Menu");
    let m = app.create::<MainMenu>(Some(me));
    app.create_menu_item(Some(me), m.id(), "&File");
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_menu(Some(m.id()));
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    settle(&mut app, &h);
    let (c, r) = h.find("[x]").expect("the bar has the exit");
    assert_eq!(r, 0);
    h.click(c as i32, 0);
    settle(&mut app, &h);
    assert!(app.terminated());
}

#[test]
fn on_close_query_can_veto_every_way_out() {
    let (mut app, h, me) = rig(Theme::Textual, false);
    let asked = Rc::new(StdCell::new(0));
    let a2 = asked.clone();
    app.form_mut(me)
        .unwrap()
        .form_mut()
        .on_close_query
        .set(move |_, _, args| {
            a2.set(a2.get() + 1);
            args.can_close = false;
        });
    settle(&mut app, &h);
    h.ctrl('Q');
    h.ctrl('C');
    let (c, r) = h.find("[x]").unwrap();
    h.click(c as i32 + 1, r as i32);
    settle(&mut app, &h);
    assert_eq!(asked.get(), 3, "each asked");
    assert!(!app.terminated(), "and refused");
}

#[test]
fn ctrl_q_closes_a_modal_dialog_before_the_program() {
    let (mut app, h, _) = rig(Theme::Textual, false);
    let dlg = app.create_form::<Form>();
    let did = dlg.id();
    app.form_mut(dlg).unwrap().set_caption("Question");
    app.form_mut(dlg).unwrap().ctl_mut().set_size(160, 64);
    let h2 = h.clone();
    app.form_mut(dlg)
        .unwrap()
        .form_mut()
        .on_show
        .set(move |_, _, _| h2.ctrl('Q'));
    let result = app.show_modal(did);
    assert_eq!(result, ModalResult::Cancel);
    settle(&mut app, &h);
    assert!(!app.terminated(), "the dialog took the key");
    h.ctrl('Q');
    settle(&mut app, &h);
    assert!(app.terminated(), "the next one ends the program");
}
