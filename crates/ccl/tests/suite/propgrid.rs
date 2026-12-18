//! N5 `PropertyGrid`: rows and categories, sorting, editors writing
//! through `set_prop`, metadata (browsable, descriptions), nested objects,
//! collections, read-only, several objects, view models and `.rfm`.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::binding::shared;
use ccl::prelude::*;
use ccl::propgrid::{GridObject, PropertyGrid, PropertySort, PropertyValueChangedArgs};
use ccl::reflect::{PropKind, Reflect};
use ccl::stdctrls::Edit;

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Person {
        name, set_name: String => Name: Str;
        age, set_age: i64 => Age: Int;
        member, set_member: bool => Member: Bool;
    }
}

/// A plain settings object with metadata.
#[derive(Debug, Default)]
struct Settings {
    title: String,
    retries: i64,
    secret: String,
    font: ccl::types::Font,
}

ccl::published! {
    impl Settings {
        #[meta(category = "General", description = "The window title")]
        Title: Str (title);
        #[meta(category = "Network", description = "How often to try again", default = "3")]
        Retries: Int (retries);
        #[meta(browsable = false)]
        Secret: Str (secret);
        Font: Object (font);
    }
}

fn form(app: &mut App, body: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    let rfm = format!("object Form1: Form\n{body}end\n");
    ccl::rfm::load_into(app, f, &rfm).unwrap();
    app.show_form(f);
    f.id()
}

fn grid_on(app: &mut App, f: ComponentId) -> ComponentId {
    app.create_control::<PropertyGrid>(Some(f), f).id()
}

fn with_grid<R>(
    app: &mut App,
    g: ComponentId,
    f: impl FnOnce(&mut App, &mut PropertyGrid) -> R,
) -> R {
    app.with_taken_as::<PropertyGrid, _>(g, f).unwrap()
}

fn keys(app: &App, g: ComponentId) -> Vec<String> {
    app.get::<PropertyGrid>(g)
        .unwrap()
        .rows()
        .iter()
        .map(|r| r.key())
        .collect()
}

#[test]
fn a_component_is_shown_by_category_or_alphabetically() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object Button1: Button\n    Caption = 'OK'\n  end\n",
    );
    let b = app.find::<Button>(f, "Button1").unwrap();
    let g = grid_on(&mut app, f);
    with_grid(&mut app, g, |app, g| g.select_object(app, Some(b.id())));
    let k = keys(&app, g);
    // Categories in alphabetical order, properties under them.
    let cats: Vec<&String> = k.iter().filter(|k| k.starts_with('[')).collect();
    assert!(cats.len() >= 3, "{k:?}");
    let mut sorted = cats.clone();
    sorted.sort_by_key(|c| c.to_lowercase());
    assert_eq!(cats, sorted);
    let appearance = k.iter().position(|x| x == "[Appearance]").unwrap();
    let caption = k.iter().position(|x| x == "Caption").unwrap();
    let layout = k.iter().position(|x| x == "[Layout]").unwrap();
    let width = k.iter().position(|x| x == "Width").unwrap();
    assert!(appearance < caption && layout < width, "{k:?}");
    // No events.
    assert!(!k.iter().any(|x| x.starts_with("On")), "{k:?}");
    let grid = app.get::<PropertyGrid>(g).unwrap();
    assert_eq!(grid.value_text(&app, "Caption"), "OK");
    assert_eq!(grid.row("Caption").unwrap().kind, Some(PropKind::Str));

    // A category closes and opens.
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "[Layout]", false));
    assert!(!keys(&app, g).contains(&"Width".to_string()));
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "[Layout]", true));
    assert!(keys(&app, g).contains(&"Width".to_string()));

    // Alphabetical: no headings, sorted names.
    with_grid(&mut app, g, |app, g| {
        g.set_sort(app, PropertySort::Alphabetical)
    });
    let k = keys(&app, g);
    assert!(!k.iter().any(|x| x.starts_with('[')));
    let top: Vec<String> = app
        .get::<PropertyGrid>(g)
        .unwrap()
        .rows()
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| r.name.to_lowercase())
        .collect();
    let mut s = top.clone();
    s.sort();
    assert_eq!(top, s);
}

#[test]
fn edits_write_through_set_prop_and_fire_the_event() {
    let mut app = App::headless();
    let f = form(&mut app, "  object Button1: Button\n  end\n");
    let b = app.find::<Button>(f, "Button1").unwrap();
    let g = grid_on(&mut app, f);
    let log: Rc<RefCell<Vec<PropertyValueChangedArgs>>> = Rc::default();
    let l = log.clone();
    app.get_mut::<PropertyGrid>(g)
        .unwrap()
        .on_property_value_changed
        .set(move |_, _, a| l.borrow_mut().push(a.clone()));
    with_grid(&mut app, g, |app, g| g.select_object(app, Some(b.id())));

    // Bool: the check box toggles.
    with_grid(&mut app, g, |app, g| g.toggle(app, "Enabled")).unwrap();
    assert!(!app.control(b).unwrap().ctl().enabled());
    assert_eq!(
        log.borrow().last().unwrap(),
        &PropertyValueChangedArgs {
            property: "Enabled".into(),
            old_value: Value::Bool(true),
            new_value: Value::Bool(false)
        }
    );

    // Int and enum.
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Width", "123")).unwrap();
    assert_eq!(app.control(b).unwrap().ctl().width(), 123);
    with_grid(&mut app, g, |app, g| {
        g.edit_value(app, "Cursor", "crHandPoint")
    })
    .unwrap();
    assert_eq!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .value_text(&app, "Cursor"),
        "crHandPoint"
    );
    assert_eq!(log.borrow().len(), 3);

    // Text that does not convert is refused and reported.
    let r = with_grid(&mut app, g, |app, g| g.edit_value(app, "Width", "wide"));
    assert!(r.is_err());
    assert!(!app.get::<PropertyGrid>(g).unwrap().last_error().is_empty());
    assert_eq!(app.control(b).unwrap().ctl().width(), 123);
    assert_eq!(log.borrow().len(), 3);

    // The in-place editor: Int opens an Edit; committing applies it.
    with_grid(&mut app, g, |app, g| {
        let i = g.rows().iter().position(|r| r.key() == "Height").unwrap();
        g.begin_edit(app, i);
    });
    app.pump(1);
    let ed = app
        .get::<PropertyGrid>(g)
        .unwrap()
        .editor()
        .expect("an editor");
    assert!(app.get::<Edit>(ed).is_some());
    with_grid(&mut app, g, |app, g| g.commit(app, "44".into()));
    assert_eq!(app.control(b).unwrap().ctl().height(), 44);
    assert!(!app.get::<PropertyGrid>(g).unwrap().is_editing());

    // ReadOnly refuses everything.
    app.get_mut::<PropertyGrid>(g).unwrap().set_read_only(true);
    assert!(with_grid(&mut app, g, |app, g| g.edit_value(app, "Width", "50")).is_err());
    assert_eq!(app.control(b).unwrap().ctl().width(), 123);
}

#[test]
fn nested_objects_sets_and_collections_expand() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object StatusBar1: StatusBar\n    Panels = <\n      item\n        Text = 'One'\n      end\n      item\n        Text = 'Two'\n      end>\n  end\n",
    );
    let sb = app.find_component(f, "StatusBar1").unwrap();
    let g = grid_on(&mut app, f);
    with_grid(&mut app, g, |app, g| {
        g.set_sort(app, PropertySort::Alphabetical);
        g.select_object(app, Some(sb));
    });
    // Font: closed, then its members.
    assert!(!keys(&app, g).contains(&"Font.Size".to_string()));
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "Font", true));
    assert!(keys(&app, g).contains(&"Font.Size".to_string()));
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Font.Size", "14")).unwrap();
    assert_eq!(
        app.get_dyn(sb)
            .unwrap()
            .as_component()
            .get_path("Font.Size"),
        Some(Value::Int(14))
    );
    assert!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .value_text(&app, "Font")
            .contains("14pt")
    );

    // A set's members are check boxes.
    with_grid(&mut app, g, |app, g| {
        g.set_expanded(app, "Font.Style", true)
    });
    assert!(keys(&app, g).contains(&"Font.Style#fsBold".to_string()));
    with_grid(&mut app, g, |app, g| g.toggle(app, "Font.Style#fsBold")).unwrap();
    assert_eq!(
        app.get_dyn(sb)
            .unwrap()
            .as_component()
            .get_path("Font.Style"),
        Some(Value::Set(vec!["fsBold".into()]))
    );

    // A collection: its items, then an item's properties.
    let panels = app
        .get::<PropertyGrid>(g)
        .unwrap()
        .value_text(&app, "Panels");
    assert_eq!(panels, "(2 items)");
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "Panels", true));
    let k = keys(&app, g);
    assert!(
        k.contains(&"Panels[0]".to_string()) && k.contains(&"Panels[1]".to_string()),
        "{k:?}"
    );
    assert_eq!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .value_text(&app, "Panels[1]"),
        "Two"
    );
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "Panels[1]", true));
    with_grid(&mut app, g, |app, g| {
        g.edit_value(app, "Panels[1].Text", "Deux")
    })
    .unwrap();
    assert_eq!(
        app.get_dyn(sb)
            .unwrap()
            .as_component()
            .get_path("Panels[1].Text"),
        Some(Value::Str("Deux".into()))
    );
}

#[test]
fn plain_objects_honour_metadata() {
    let mut app = App::headless();
    let f = form(&mut app, "");
    let g = grid_on(&mut app, f);
    let s = Rc::new(RefCell::new(Settings {
        title: "Main".into(),
        retries: 5,
        ..Default::default()
    }));
    with_grid(&mut app, g, |app, g| g.set_shared(app, s.clone()));
    let k = keys(&app, g);
    assert!(
        !k.contains(&"Secret".to_string()),
        "browsable = false: {k:?}"
    );
    assert!(
        k.contains(&"[General]".to_string()) && k.contains(&"[Network]".to_string()),
        "{k:?}"
    );
    let grid = app.get::<PropertyGrid>(g).unwrap();
    assert_eq!(grid.row("Title").unwrap().description, "The window title");
    assert_eq!(grid.row("Title").unwrap().category, "General");
    assert_eq!(grid.value_text(&app, "Retries"), "5");
    assert!(grid.is_modified(&app, "Retries"));
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Title", "Other")).unwrap();
    assert_eq!(s.borrow().title, "Other");
    // Reset to the default of `#[meta(default = ..)]`.
    with_grid(&mut app, g, |app, g| g.reset_property(app, "Retries")).unwrap();
    assert_eq!(s.borrow().retries, 3);
    assert!(
        !app.get::<PropertyGrid>(g)
            .unwrap()
            .is_modified(&app, "Retries")
    );
    // Nested object of a plain object.
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "Font", true));
    with_grid(&mut app, g, |app, g| {
        g.edit_value(app, "Font.Name", "Courier")
    })
    .unwrap();
    assert_eq!(s.borrow().font.name, "Courier");
}

#[test]
fn a_view_model_is_edited_and_watched() {
    let mut app = App::headless();
    let f = form(&mut app, "");
    let g = grid_on(&mut app, f);
    let vm = shared(Person::default());
    vm.borrow_mut().set_name("Ada".into());
    let changes: Rc<RefCell<Vec<String>>> = Rc::default();
    let c = changes.clone();
    vm.borrow()
        .notifier()
        .subscribe(move |n| c.borrow_mut().push(n.to_string()));
    with_grid(&mut app, g, |app, g| g.set_observable(app, vm.clone()));
    assert_eq!(
        app.get::<PropertyGrid>(g).unwrap().value_text(&app, "Name"),
        "Ada"
    );
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Age", "36")).unwrap();
    with_grid(&mut app, g, |app, g| g.toggle(app, "Member")).unwrap();
    assert_eq!((vm.borrow().age(), vm.borrow().member()), (36, true));
    assert_eq!(*changes.borrow(), ["Age", "Member"]);
    // A change in code asks the grid to repaint.
    vm.borrow_mut().set_name("Grace".into());
    assert!(app.get::<PropertyGrid>(g).unwrap().wants_idle());
    app.pump(1);
    assert!(!app.get::<PropertyGrid>(g).unwrap().wants_idle());
    assert_eq!(
        app.get::<PropertyGrid>(g).unwrap().value_text(&app, "Name"),
        "Grace"
    );
    // Any `Rc<RefCell<dyn Reflect>>` works too.
    let any: Rc<RefCell<dyn Reflect>> = vm.clone();
    with_grid(&mut app, g, |app, g| g.set_object(app, any));
    assert!(matches!(
        app.get::<PropertyGrid>(g).unwrap().objects(),
        [GridObject::Object(_)]
    ));
}

#[test]
fn several_components_share_rows_and_take_one_value() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object Button1: Button\n    Caption = 'A'\n  end\n  object Button2: Button\n    Caption = 'B'\n  end\n  object Edit1: Edit\n  end\n",
    );
    let b1 = app.find_component(f, "Button1").unwrap();
    let b2 = app.find_component(f, "Button2").unwrap();
    let e1 = app.find_component(f, "Edit1").unwrap();
    let g = grid_on(&mut app, f);
    with_grid(&mut app, g, |app, g| g.select_objects(app, &[b1, b2]));
    assert_eq!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .value_text(&app, "Caption"),
        "",
        "values differ"
    );
    assert!(!keys(&app, g).contains(&"Name".to_string()));
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Caption", "Same")).unwrap();
    for b in [b1, b2] {
        assert_eq!(
            app.get_dyn(b).unwrap().as_component().get_prop("Caption"),
            Some(Value::Str("Same".into()))
        );
    }
    // A button and an edit: only what both have.
    with_grid(&mut app, g, |app, g| g.select_objects(app, &[b1, e1]));
    let k = keys(&app, g);
    assert!(
        k.contains(&"Width".to_string())
            && !k.contains(&"Caption".to_string())
            && !k.contains(&"Text".to_string()),
        "{k:?}"
    );
    // A reference picks a component of the form by name.
    with_grid(&mut app, g, |app, g| g.select_object(app, Some(b1)));
    assert!(keys(&app, g).contains(&"PopupMenu".to_string()));
    assert!(with_grid(&mut app, g, |app, g| g.edit_value(app, "PopupMenu", "Nope")).is_err());
}

#[test]
fn the_grid_streams_and_follows_its_selected_object() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object Button1: Button\n  end\n  object PropertyGrid1: PropertyGrid\n    SelectedObject = Button1\n    PropertySort = psAlphabetical\n    HelpVisible = False\n  end\n",
    );
    app.pump(1);
    let g = app.find_component(f, "PropertyGrid1").unwrap();
    let b = app.find_component(f, "Button1").unwrap();
    let grid = app.get::<PropertyGrid>(g).unwrap();
    assert_eq!(grid.selected_object(), Some(b));
    assert_eq!(grid.property_sort(), PropertySort::Alphabetical);
    assert!(!grid.help_visible());
    assert!(keys(&app, g).contains(&"Caption".to_string()));
    // The selected component goes away: the grid empties.
    app.destroy(b);
    app.pump(1);
    assert!(app.get::<PropertyGrid>(g).unwrap().rows().is_empty());
    // Keyboard: down moves the selection.
    with_grid(&mut app, g, |app, g| g.select_object(app, Some(f)));
    let first = app
        .get::<PropertyGrid>(g)
        .unwrap()
        .selected_row()
        .unwrap()
        .key();
    app.set_focus(g);
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    let second = app
        .get::<PropertyGrid>(g)
        .unwrap()
        .selected_row()
        .unwrap()
        .key();
    assert_ne!(first, second);
}

#[test]
fn events_can_be_listed_and_an_owner_can_apply_edits_itself() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object Button1: Button\n    Caption = 'A'\n    OnClick = Go\n  end\n",
    );
    let b = app.find::<Button>(f, "Button1").unwrap();
    let g = grid_on(&mut app, f);
    // Events instead of properties, with the handler as the value.
    app.get_mut::<PropertyGrid>(g).unwrap().set_events(true);
    with_grid(&mut app, g, |app, g| g.select_object(app, Some(b.id())));
    {
        let grid = app.get::<PropertyGrid>(g).unwrap();
        let events: Vec<&ccl::propgrid::GridRow> =
            grid.rows().iter().filter(|r| !r.is_category()).collect();
        assert!(!events.is_empty() && events.iter().all(|r| r.kind == Some(PropKind::Event)));
        assert_eq!(grid.row("OnClick").unwrap().value, "Go");
        assert!(
            !grid.row("OnClick").unwrap().is_default
                && grid.row("OnClick").unwrap().has_drop_down()
        );
    }
    // The owner answers OnEdit and the grid writes nothing (an undo stack applies it).
    app.get_mut::<PropertyGrid>(g).unwrap().set_events(false);
    let log: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let l = log.clone();
    app.get_mut::<PropertyGrid>(g)
        .unwrap()
        .on_edit
        .set(move |_, _, a| {
            a.handled = true;
            l.borrow_mut().push((a.path.clone(), a.text.clone()));
        });
    with_grid(&mut app, g, |app, g| g.refresh(app));
    with_grid(&mut app, g, |app, g| g.edit_value(app, "Caption", "B")).unwrap();
    with_grid(&mut app, g, |app, g| g.toggle(app, "Enabled")).unwrap();
    assert_eq!(
        *log.borrow(),
        [
            ("Caption".to_string(), "B".to_string()),
            ("Enabled".to_string(), "False".to_string())
        ]
    );
    assert_eq!(app.get::<Button>(b).unwrap().caption(), "A");
    assert!(app.control(b).unwrap().ctl().enabled());
}

#[test]
fn the_grouped_view_pins_favorites_and_a_decorator_adjusts_rows() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "  object Button1: Button\n    Caption = 'A'\n  end\n",
    );
    let b = app.find::<Button>(f, "Button1").unwrap();
    let g = grid_on(&mut app, f);
    app.get_mut::<PropertyGrid>(g)
        .unwrap()
        .set_group_source(|_, _| ccl::propgrid::GroupPlan {
            essentials: vec!["Caption".into()],
            common: vec!["Width".into()],
            ..Default::default()
        });
    app.get_mut::<PropertyGrid>(g)
        .unwrap()
        .set_row_decorator(|_, _, _, _, rows| {
            for r in rows.iter_mut().filter(|r| r.path == "Caption") {
                r.bound = Some("Source.Field".into());
                r.value = "decorated".into();
            }
        });
    with_grid(&mut app, g, |app, g| {
        g.select_object(app, Some(b.id()));
        g.set_grouped(app, true);
    });
    let k = keys(&app, g);
    assert_eq!(
        &k[..4],
        ["[Essentials]", "Caption", "[Common]", "Width"],
        "{k:?}"
    );
    assert_eq!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .value_text(&app, "Caption"),
        "decorated"
    );
    assert!(
        app.get::<PropertyGrid>(g)
            .unwrap()
            .row("Caption")
            .unwrap()
            .bound
            .is_some()
    );
    // A pinned property leads under Favorites; the other categories are closed.
    with_grid(&mut app, g, |app, g| g.toggle_pin(app, "Hint"));
    let k = keys(&app, g);
    assert_eq!(&k[..3], ["[Favorites]", "Hint", "[Essentials]"], "{k:?}");
    assert!(app.get::<PropertyGrid>(g).unwrap().is_pinned("Hint"));
    assert!(
        !k.contains(&"Left".to_string()),
        "closed until toggled: {k:?}"
    );
    with_grid(&mut app, g, |app, g| g.set_expanded(app, "[Layout]", true));
    assert!(keys(&app, g).contains(&"Left".to_string()));
    assert_eq!(
        app.get::<PropertyGrid>(g).unwrap().toggled_categories(),
        ["Layout"]
    );
    // Only what differs from the default.
    with_grid(&mut app, g, |app, g| g.set_modified_only(app, true));
    assert!(keys(&app, g).iter().all(|k| {
        k.starts_with('[')
            || k == "Caption"
            || k == "Hint"
            || app
                .get::<PropertyGrid>(g)
                .unwrap()
                .row(k)
                .is_some_and(|r| !r.is_default)
    }));
}
