//! The typed property API: getters and setters, `app[handle]`, base-class
//! members on the control itself, and setters reaching the native control.

use ccl::controls::Dirty;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn app() -> App {
    App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ))
}

#[test]
fn properties_read_and_write_through_typed_accessors() {
    let mut app = app();
    let form = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(form.id()), form.id());
    let button = &mut app[b];
    button.set_caption("OK");
    button.set_default(true);
    button.set_modal_result(ModalResult::Ok);
    // `TControl`'s members are reached on the button itself.
    button.set_bounds(10, 20, 90, 30);
    button.on_click.set(|_, _, _| {});
    assert_eq!(
        (button.caption(), button.default(), button.modal_result()),
        ("OK", true, ModalResult::Ok)
    );
    assert_eq!(
        (button.left(), button.top(), button.width(), button.height()),
        (10, 20, 90, 30)
    );
    assert!(button.on_click.is_assigned());
    assert_eq!(button.id(), b.id(), "and `TComponent`'s");
}

#[test]
fn a_setter_after_the_control_exists_reaches_the_widgetset() {
    let mut app = app();
    let form = app.create_form::<Form>();
    let l = app.create_control::<Label>(Some(form.id()), form.id());
    app.sync();
    assert!(app[l].dirty().is_empty());
    app[l].set_word_wrap(true);
    assert!(
        app[l].dirty().contains(Dirty::PAINT),
        "a plain field write never did this"
    );
    app[l].set_word_wrap(true);
    app.sync();
    app[l].set_word_wrap(true);
    assert!(
        app[l].dirty().is_empty(),
        "setting the same value changes nothing"
    );
}

#[test]
fn designer_edits_go_through_the_setters() {
    let mut app = app();
    let form = app.create_form::<Form>();
    let e = app.create_control::<Edit>(Some(form.id()), form.id());
    app.sync();
    app.get_dyn_mut(e.id())
        .unwrap()
        .set_prop("TextHint", ccl::reflect::Value::Str("Name".into()))
        .unwrap();
    assert_eq!(app[e].text_hint(), "Name");
    assert!(app[e].dirty().contains(Dirty::PAINT));
}

#[test]
fn a_style_a_live_window_cannot_take_makes_a_new_one() {
    let mut app = app();
    let form = app.create_form::<Form>();
    let lb = app.create_control::<ListBox>(Some(form.id()), form.id());
    app[lb]
        .items_mut()
        .set_from_vec(vec!["a".into(), "b".into()]);
    app.sync();
    let before = app[lb].handle().expect("has a window");
    app[lb].set_multi_select(true);
    app.sync();
    let after = app[lb].handle().expect("still has a window");
    assert_ne!(before, after, "MultiSelect recreates the list box");
    assert!(app[lb].dirty().is_empty());
    assert_eq!(app[lb].items().len(), 2, "with its items");
    // A plain repaint keeps the window.
    app[lb].set_item_height(20);
    app.sync();
    assert_eq!(app[lb].handle(), Some(after));
}

#[test]
#[should_panic(expected = "no such")]
fn indexing_a_destroyed_component_panics_with_a_clear_message() {
    let mut app = app();
    let form = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(form.id()), form.id());
    app.destroy(b);
    assert!(!app.has(b));
    let _ = app[b].caption();
}
