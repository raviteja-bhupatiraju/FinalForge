//! The component tree: parent cycles, the main form, tab order on reparenting and stale ids.

use super::core_support::with_timeout;
use ccl::prelude::*;
use ccl::stdctrls::{Button, Edit};

#[test]
fn set_parent_refuses_a_descendant() {
    with_timeout(10, || {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let a = app.create_control::<Panel>(Some(f.id()), f.id());
        let b = app.create_control::<Panel>(Some(f.id()), a.id());
        app.set_parent(a.id(), Some(b.id()));
        assert_eq!(app.control(a.id()).unwrap().ctl().parent(), Some(f.id()));
        assert_eq!(app.control(b.id()).unwrap().ctl().parent(), Some(a.id()));
        app.show_form(f);
        assert!(app.is_showing(b.id()));
    });
}

#[test]
fn menu_item_cannot_nest_under_itself() {
    with_timeout(10, || {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let menu = app.create::<MainMenu>(Some(f.id()));
        let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
        let open = app.create_menu_item(Some(f.id()), file.id(), "&Open");
        app.with_taken(file.id(), |app, c| {
            c.set_parent_component(app, Some(file.id()))
        });
        app.with_taken(file.id(), |app, c| {
            c.set_parent_component(app, Some(open.id()))
        });
        app.sync();
        assert_eq!(app.get::<MenuItem>(file).unwrap().parent(), Some(menu.id()));
        assert_eq!(app.menu_entries(menu.id()).len(), 2);
    });
}

#[test]
fn a_transient_form_is_not_the_main_form() {
    let mut app = App::headless();
    let tmp = app.create::<Form>(None);
    assert_eq!(app.main_form(), None);
    app.destroy(tmp);
    assert!(!app.terminated());
    let main = app.create_form::<Form>();
    assert_eq!(app.main_form(), Some(main.id()));
    assert!(!app.terminated());
}

#[test]
fn a_loaded_root_form_becomes_the_main_form() {
    let mut app = App::headless();
    let r = ccl::rfm::load(&mut app, "object F: Form\nend\n").unwrap();
    assert_eq!(app.main_form(), r.root);
}

#[test]
fn reparenting_puts_the_control_last_in_tab_order() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    let e1 = app.create_control::<Edit>(Some(f.id()), f.id());
    let e2 = app.create_control::<Edit>(Some(f.id()), p.id());
    let e3 = app.create_control::<Edit>(Some(f.id()), p.id());
    app.set_parent(e1.id(), Some(p.id()));
    let orders: Vec<i32> = [e2.id(), e3.id(), e1.id()]
        .iter()
        .map(|i| app.control(*i).unwrap().ctl().tab_order())
        .collect();
    assert_eq!(orders, vec![0, 1, 2]);
}

/// CCLCORE-17: a child removed while its owner is taken out leaves no stale id.
#[test]
fn child_removed_while_owner_is_taken_leaves_no_stale_id() {
    let mut app = App::headless();
    let owner = app.create::<Form>(None);
    let child = app.create::<Button>(Some(owner.id()));
    assert_eq!(app.get_dyn(owner.id()).unwrap().base().owned().len(), 1);
    let o = app.registry.take(owner.id()).unwrap();
    app.registry.remove(child.id());
    app.registry.put_back(owner.id(), o);
    assert!(app.get_dyn(owner.id()).unwrap().base().owned().is_empty());
}
