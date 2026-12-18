//! Hiding the main menu bar keeps the menu alive: shortcuts and access keys still reach it.

use std::cell::Cell;
use std::rc::Rc;

use ccl::prelude::*;

const BAR: i32 = 32;

/// A shown form with a File menu whose "Save" item has Ctrl+S and counts its clicks.
fn form_with_menu() -> (App, ComponentId, ComponentId, Rc<Cell<u32>>) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create::<MainMenu>(Some(f.id()));
    let top = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let item = app.create_menu_item(Some(f.id()), top.id(), "&Save");
    app[item].set_shortcut(ShortCut::parse("Ctrl+S").unwrap());
    let hits = Rc::new(Cell::new(0));
    let h = hits.clone();
    app[item].on_click.set(move |_, _, _| h.set(h.get() + 1));
    app[f].set_menu(Some(menu.id()));
    app.show_form(f);
    (app, f.id(), top.id(), hits)
}

fn ctrl_s(app: &mut App) -> bool {
    app.key_down(
        VirtualKey::from_char('S'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    )
}

#[test]
fn menu_bar_is_visible_by_default_and_has_height() {
    let (app, f, _, _) = form_with_menu();
    let form = app.form(f).unwrap().form();
    assert!(form.menu_bar_visible());
    assert_eq!(form.menu_bar_height(BAR), BAR);
}

#[test]
fn hidden_menu_bar_has_no_height_and_no_shown_menu() {
    let (mut app, f, _, _) = form_with_menu();
    let menu = app.form(f).unwrap().form().menu();
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu_bar_visible(false);
    let form = app.form(f).unwrap().form();
    assert_eq!((form.menu_bar_height(BAR), form.shown_menu()), (0, None));
    assert_eq!(form.menu(), menu, "the form keeps its menu object");
}

#[test]
fn toggling_the_menu_bar_twice_restores_the_layout() {
    let (mut app, f, _, _) = form_with_menu();
    let before = (
        app.form(f).unwrap().form().menu_bar_height(BAR),
        app.form(f).unwrap().form().shown_menu(),
    );
    for v in [false, true] {
        app.form_mut(f).unwrap().form_mut().set_menu_bar_visible(v);
    }
    let form = app.form(f).unwrap().form();
    assert_eq!((form.menu_bar_height(BAR), form.shown_menu()), before);
}

#[test]
fn menu_shortcut_runs_with_the_menu_bar_hidden() {
    let (mut app, f, _, hits) = form_with_menu();
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu_bar_visible(false);
    assert!(ctrl_s(&mut app));
    assert_eq!(hits.get(), 1);
}

#[test]
fn menu_access_key_belongs_to_the_menu_only_while_the_bar_is_shown() {
    let (mut app, f, _, _) = form_with_menu();
    let b = app.create_control::<Button>(Some(f), f);
    app.get_mut::<Button>(b)
        .unwrap()
        .ctl_mut()
        .set_caption("&File");
    assert!(!app.has_accelerator('f'), "the visible menu claims Alt+F");
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu_bar_visible(false);
    assert!(
        app.has_accelerator('f'),
        "no bar: Alt+F reaches the control"
    );
    app.form_mut(f)
        .unwrap()
        .form_mut()
        .set_menu_bar_visible(true);
    assert!(!app.has_accelerator('f'));
}
