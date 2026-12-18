//! `ListBinding`: list controls filled from a `BindingSource`, a list or a
//! dataset, their selection in step with the current item.

use std::rc::Rc;

use ccl::binding::{BindingSource, ListBinding, ObservableList, shared};
use ccl::checklst::CheckListBox;
use ccl::comctrls::{ListView, TreeView};
use ccl::db::{self, DataOp};
use ccl::extctrls::RadioGroup;
use ccl::grids::StringGrid;
use ccl::prelude::*;

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Customer {
        id, set_id: i64 => Id: Int;
        name, set_name: String => Name: Str;
        city, set_city: String => City: Str;
        boss, set_boss: i64 => Boss: Int;
    }
}

fn customer(id: i64, name: &str, city: &str) -> Customer {
    let mut c = Customer::default();
    c.set_id(id);
    c.set_name(name.into());
    c.set_city(city.into());
    c
}

fn customers() -> ObservableList<Customer> {
    ObservableList::from_vec(vec![
        customer(1, "Grace", "Arlington"),
        customer(2, "Ada", "London"),
        customer(3, "Linus", "Helsinki"),
    ])
}

/// A form with `controls` (name, class) and a `BindingSource` named `Src`.
fn form_with(app: &mut App, controls: &[(&str, &str)]) -> ComponentId {
    let f = app.create_form::<Form>();
    let mut rfm = String::from("object Form1: Form\n  object Src: BindingSource\n  end\n");
    for (name, class) in controls {
        rfm.push_str(&format!("  object {name}: {class}\n  end\n"));
    }
    rfm.push_str("end\n");
    let r = ccl::rfm::load_into(app, f, &rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    f.id()
}

fn texts(app: &App, lb: Handle<ListBox>) -> Vec<String> {
    app[lb].items().to_vec()
}

#[test]
fn a_list_box_follows_a_binding_source() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("Box", "ListBox")]);
    let lb = app.find::<ListBox>(f, "Box").unwrap();
    let bs = app.find::<BindingSource>(f, "Src").unwrap();
    let list = customers();
    app[bs].set_list(&list);
    let link = app.bind_list(lb, bs, "Name");
    app[link].set_value_path("Id");
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Grace", "Ada", "Linus"]);
    // The current item is selected.
    assert_eq!(app[lb].item_index(), 0);
    assert_eq!(app[link].selected_value(), "1");

    // Selecting a row moves the current item; moving it selects the row.
    app[lb].set_item_index(2);
    app.pump(1);
    assert_eq!(app[bs].position(), 2);
    assert_eq!(app[link].selected_value(), "3");
    app[bs].set_position(1);
    app.pump(1);
    assert_eq!(app[lb].item_index(), 1);
    assert_eq!(app[link].selected_value(), "2");

    // Live updates: add, edit, remove, sort, filter.
    list.push(customer(4, "Alan", "Wilmslow"));
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Grace", "Ada", "Linus", "Alan"]);
    assert_eq!(app[lb].item_index(), 1, "Ada stays selected");
    list.update(0, |c| c.set_name("Grace Hopper".into()));
    app.pump(1);
    assert_eq!(texts(&app, lb)[0], "Grace Hopper");
    list.remove(2);
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Grace Hopper", "Ada", "Alan"]);
    app[bs].set_sort("Name");
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Ada", "Alan", "Grace Hopper"]);
    assert_eq!(app[lb].item_index(), 0, "still on Ada");
    assert_eq!(app[link].selected_value(), "2");
    app[bs].set_filter_fn(Some(Rc::new(|l, i| {
        l.get(i, "Name")
            .is_some_and(|v| v.to_text().starts_with('A'))
    })));
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Ada", "Alan"]);
    app[lb].set_item_index(1);
    app.pump(1);
    assert_eq!(
        app[bs].current_value("Name"),
        Some(Value::Str("Alan".into()))
    );
}

#[test]
fn sync_current_off_keeps_the_source_still() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("Box", "ComboBox")]);
    let cb = app.find::<ComboBox>(f, "Box").unwrap();
    let bs = app.find::<BindingSource>(f, "Src").unwrap();
    let list = customers();
    app[bs].set_list(&list);
    let link = app.bind_list(cb, bs, "{Name} ({City})");
    app[link].sync_current = false;
    app[link].set_value_path("Id");
    app.pump(1);
    assert_eq!(
        app[cb].items().to_vec(),
        ["Grace (Arlington)", "Ada (London)", "Linus (Helsinki)"]
    );
    assert_eq!(
        app[cb].item_index(),
        -1,
        "nothing selected without SyncCurrent"
    );
    app[cb].set_item_index(1);
    app.pump(1);
    assert_eq!(app[bs].position(), 0, "the source does not move");
    assert_eq!(app[link].selected_value(), "2");
    assert_eq!(app[cb].text(), "Ada (London)");
    // `SelectedValue` selects.
    app[link].set_selected_value("3");
    app.pump(1);
    assert_eq!(app[cb].item_index(), 2);
    // A refill keeps the selection on the same value.
    list.insert(0, customer(9, "Barbara", "Boston"));
    app.pump(1);
    assert_eq!(app[cb].item_index(), 3);
    assert_eq!(app[cb].text(), "Linus (Helsinki)");
    // The selected row goes: nothing is selected.
    list.remove(3);
    app.pump(1);
    assert_eq!(app[cb].item_index(), -1);
    assert_eq!(app[link].selected_value(), "");
}

#[test]
fn a_list_view_shows_columns() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("View", "ListView")]);
    let lv = app.find::<ListView>(f, "View").unwrap();
    let bs = app.find::<BindingSource>(f, "Src").unwrap();
    let list = customers();
    app[bs].set_list(&list);
    let link = app.bind_list(lv, bs, "");
    app[link].set_columns(vec![
        "Name".into(),
        "Town=City".into(),
        "Label={Id}: {Name}".into(),
    ]);
    app.pump(1);
    let caps: Vec<String> = app[lv]
        .columns()
        .iter()
        .map(|c| c.caption.clone())
        .collect();
    assert_eq!(caps, ["Name", "Town", "Label"]);
    assert_eq!(app[lv].item_count(), 3);
    assert_eq!(app[lv].items()[1].caption, "Ada");
    assert_eq!(app[lv].items()[1].sub_items, ["London", "2: Ada"]);
    assert_eq!(app[lv].item_index(), 0);
    app[lv].set_item_index(2);
    app.pump(1);
    assert_eq!(app[bs].position(), 2);
    list.update(2, |c| c.set_city("Portland".into()));
    app.pump(1);
    assert_eq!(app[lv].items()[2].sub_items[0], "Portland");
    assert_eq!(app[lv].item_index(), 2);
    app[bs].set_sort("City DESC");
    app.pump(1);
    let names: Vec<String> = app[lv].items().iter().map(|i| i.caption.clone()).collect();
    assert_eq!(names, ["Linus", "Ada", "Grace"]);
    assert_eq!(app[lv].item_index(), 0, "Linus is still current");
    // A column sort in the control itself: rows map back by `Data`.
    app[lv].sort(0, ccl::comctrls::SortDirection::Ascending);
    app[lv].set_item_index(0);
    app.pump(1);
    assert_eq!(
        app[bs].current_value("Name"),
        Some(Value::Str("Ada".into()))
    );
}

#[test]
fn a_string_grid_shows_rows_and_captions() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("Grid", "StringGrid")]);
    let g = app.find::<StringGrid>(f, "Grid").unwrap();
    let bs = app.find::<BindingSource>(f, "Src").unwrap();
    let list = customers();
    app[bs].set_list(&list);
    let link = app.bind_list(g, bs, "");
    app[link].set_columns(vec!["Id".into(), "Name".into(), "City".into()]);
    app.pump(1);
    // A fixed column and a fixed row by default: captions in row 0.
    let fc = app[g].fixed_cols();
    assert_eq!(app[g].fixed_rows(), 1);
    assert_eq!(app[g].row_count(), 4);
    assert_eq!(app[g].col_count(), fc + 3);
    assert_eq!((app[g].cell(fc, 0), app[g].cell(fc + 1, 0)), ("Id", "Name"));
    assert_eq!(
        (
            app[g].cell(fc, 2),
            app[g].cell(fc + 1, 2),
            app[g].cell(fc + 2, 2)
        ),
        ("2", "Ada", "London")
    );
    assert_eq!(app[g].row(), 1);
    app[g].set_selection(ccl::grids::GridRect {
        left: fc,
        top: 3,
        right: fc,
        bottom: 3,
    });
    app.pump(1);
    assert_eq!(app[bs].position(), 2);
    list.remove(0);
    app.pump(1);
    assert_eq!(app[g].row_count(), 3);
    assert_eq!(app[g].cell(fc + 1, 1), "Ada");
    assert_eq!(app[g].row(), 2, "Linus is still current");
    list.clear();
    app.pump(1);
    assert_eq!(app[g].row_count(), 2);
    assert_eq!(app[g].cell(fc + 1, 1), "");
}

const PEOPLE: &str = "object Form1: Form
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'id'
        DataType = ftInteger
      end
      item
        Name = 'name'
      end
      item
        Name = 'age'
        DataType = ftInteger
      end>
    Fields = <
      item
        FieldName = 'age'
        DisplayFormat = '0 yrs'
      end>
    Active = True
  end
  object S: DataSource
    DataSet = People
  end
  object Box: ListBox
  end
  object Grid: StringGrid
  end
  object BoxLink: ListBinding
    Source = S
    Target = Box
    DisplayPath = '{name} ({age})'
    ValuePath = 'id'
  end
  object GridLink: ListBinding
    Source = People
    Target = Grid
    Columns.Strings = (
      'name'
      'Age=age')
  end
end
";

fn add_person(app: &mut App, ds: ComponentId, id: i64, name: &str, age: i64) {
    db::apply(app, ds, DataOp::Append).unwrap();
    db::set_text(app, ds, "id", &id.to_string()).unwrap();
    db::set_text(app, ds, "name", name).unwrap();
    db::set_text(app, ds, "age", &age.to_string()).unwrap();
    db::apply(app, ds, DataOp::Post).unwrap();
}

#[test]
fn a_dataset_fills_lists_and_follows_the_cursor() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, PEOPLE).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    app.pump(2);
    let f = f.id();
    let ds = app.find_component(f, "People").unwrap();
    assert!(db::data_set(&app, ds).unwrap().active());
    for (id, name, age) in [(1, "Ada", 36), (2, "Grace", 85), (3, "Linus", 55)] {
        add_person(&mut app, ds, id, name, age);
    }
    app.pump(1);
    let lb = app.find::<ListBox>(f, "Box").unwrap();
    let g = app.find::<StringGrid>(f, "Grid").unwrap();
    let link = app.find::<ListBinding>(f, "BoxLink").unwrap();
    assert_eq!(texts(&app, lb), ["Ada (36)", "Grace (85)", "Linus (55)"]);
    let fc = app[g].fixed_cols();
    assert_eq!(
        (app[g].cell(fc, 0), app[g].cell(fc + 1, 0)),
        ("name", "Age")
    );
    assert_eq!(
        app[g].cell(fc + 1, 2),
        "85 yrs",
        "the field's DisplayFormat"
    );
    // Appending left the cursor on the last record.
    assert_eq!(app[lb].item_index(), 2);
    assert_eq!(app[g].row(), 3);

    // The user picks a row: the dataset moves, the grid follows.
    app[lb].set_item_index(0);
    app.pump(1);
    assert_eq!(db::data_set(&app, ds).unwrap().rec_no(), 0);
    assert_eq!(app[g].row(), 1);
    assert_eq!(app[link].selected_value(), "1");
    db::apply(&mut app, ds, DataOp::Next).unwrap();
    app.pump(1);
    assert_eq!((app[lb].item_index(), app[g].row()), (1, 2));

    // Edit, insert, delete, filter.
    db::apply(&mut app, ds, DataOp::Edit).unwrap();
    db::set_text(&mut app, ds, "age", "86").unwrap();
    db::apply(&mut app, ds, DataOp::Post).unwrap();
    app.pump(1);
    assert_eq!(texts(&app, lb)[1], "Grace (86)");
    add_person(&mut app, ds, 4, "Alan", 41);
    app.pump(1);
    assert_eq!(texts(&app, lb).len(), 4);
    assert_eq!(app[g].row_count(), 5);
    assert_eq!(app[lb].item_index(), 3);
    db::apply(&mut app, ds, DataOp::First).unwrap();
    db::apply(&mut app, ds, DataOp::Delete).unwrap();
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Grace (86)", "Linus (55)", "Alan (41)"]);
    let set =
        |app: &mut App, p: &str, v: Value| app.get_dyn_mut(ds).unwrap().set_prop(p, v).unwrap();
    set(&mut app, "Filter", Value::Str("age < 60".into()));
    set(&mut app, "Filtered", Value::Bool(true));
    app.pump(1);
    assert_eq!(texts(&app, lb), ["Linus (55)", "Alan (41)"]);
    assert_eq!(app[g].row_count(), 3);
    app[lb].set_item_index(1);
    app.pump(1);
    assert_eq!(
        db::data_set(&app, ds).unwrap().get("name").display(),
        "Alan"
    );
    assert_eq!(app[g].row(), 2);
}

#[test]
fn check_list_radio_group_and_tree_fill() {
    let mut app = App::headless();
    let f = form_with(
        &mut app,
        &[
            ("Checks", "CheckListBox"),
            ("Radios", "RadioGroup"),
            ("Tree", "TreeView"),
        ],
    );
    let cl = app.find::<CheckListBox>(f, "Checks").unwrap();
    let rg = app.find::<RadioGroup>(f, "Radios").unwrap();
    let tv = app.find::<TreeView>(f, "Tree").unwrap();
    let bs = app.find::<BindingSource>(f, "Src").unwrap();
    let mut staff = vec![
        customer(1, "Boss", ""),
        customer(2, "Ann", ""),
        customer(3, "Bob", ""),
        customer(4, "Cy", ""),
    ];
    staff[1].set_boss(1);
    staff[2].set_boss(1);
    staff[3].set_boss(3);
    let list = ObservableList::from_vec(staff);
    app[bs].set_list(&list);
    app.bind_list(cl, bs, "Name");
    app.bind_list(rg, bs, "Name");
    let tl = app.bind_list(tv, bs, "Name");
    app[tl].set_value_path("Id");
    app[tl].set_parent_path("Boss");
    app.pump(2);
    assert_eq!(app[cl].items().to_vec(), ["Boss", "Ann", "Bob", "Cy"]);
    assert_eq!(app[rg].items().to_vec(), ["Boss", "Ann", "Bob", "Cy"]);
    assert_eq!(app[rg].buttons().len(), 4);
    assert_eq!(app[cl].item_index(), 0);
    assert_eq!(app[rg].item_index(), 0);
    let lines = |app: &App| -> Vec<String> {
        app[tv]
            .items()
            .to_lines()
            .into_iter()
            .map(|l| l.replace("\u{1}Expanded", ""))
            .collect()
    };
    assert_eq!(lines(&app), ["Boss", "\tAnn", "\tBob", "\t\tCy"]);
    assert!(
        app[tv].items().to_lines()[0].ends_with("Expanded"),
        "the first fill expands"
    );
    // Picking a radio button moves every list.
    app[rg].set_item_index(3);
    app.pump(2);
    assert_eq!(app[bs].position(), 3);
    assert_eq!(app[cl].item_index(), 3);
    let sel = app[tv].selected().unwrap();
    assert_eq!(app[tv].items().get(sel).unwrap().text, "Cy");
    // Selecting a tree node moves them back.
    let ann = app[tv].items().find("Ann");
    app[tv].set_selected(ann);
    app.pump(2);
    assert_eq!(app[bs].position(), 1);
    assert_eq!(app[rg].item_index(), 1);
    // Reparenting is a refill.
    list.update(3, |c| c.set_boss(2));
    app.pump(1);
    assert_eq!(lines(&app), ["Boss", "\tAnn", "\t\tCy", "\tBob"]);
}

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Order {
        number, set_number: i64 => Number: Int;
        customer_id, set_customer_id: i64 => CustomerId: Int;
    }
}

#[test]
fn selected_value_binds_two_way() {
    let mut app = App::headless();
    let f = form_with(&mut app, &[("Pick", "ComboBox")]);
    let cb = app.find::<ComboBox>(f, "Pick").unwrap();
    let list = customers();
    // A lookup list: no BindingSource, the list itself.
    let link = app.create::<ListBinding>(Some(f));
    app[link].set_source_list(Some(list.as_object_list()));
    app[link].set_target(Some(cb.id()));
    app[link].set_display_path("Name");
    app[link].set_value_path("Id");
    let mut o = Order::default();
    o.set_customer_id(2);
    let order = shared(o);
    app.bind_object(link, "SelectedValue", order.clone(), "CustomerId");
    app.pump(2);
    assert_eq!(app[cb].items().to_vec(), ["Grace", "Ada", "Linus"]);
    assert_eq!(app[cb].text(), "Ada", "the order's customer is selected");
    // The user picks another customer: the order changes.
    app[cb].set_item_index(2);
    app.pump(2);
    assert_eq!(order.borrow().customer_id(), 3);
    // The order changes in code: the combo follows.
    order.borrow_mut().set_customer_id(1);
    app.pump(2);
    assert_eq!(app[cb].text(), "Grace");
    assert_eq!(
        app[link].get_prop("SelectedValue"),
        Some(Value::Str("1".into()))
    );
    // Through reflection too.
    app.get_dyn_mut(link.id())
        .unwrap()
        .set_prop("SelectedValue", Value::Str("2".into()))
        .unwrap();
    app.pump(2);
    assert_eq!(app[cb].item_index(), 1);
    assert_eq!(order.borrow().customer_id(), 2);
}

#[test]
fn list_bindings_stream_in_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form
  object Src: BindingSource
  end
  object View: ListView
  end
  object ViewLink: ListBinding
    Source = Src
    Target = View
    DisplayPath = '{Name} ({City})'
    ValuePath = 'Id'
    Columns.Strings = (
      'Name'
      'Town=City'
    )
    ParentPath = 'Boss'
    SyncCurrent = False
  end
end
";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let text = ccl::rfm::write(&app, f.id());
    for line in rfm.lines().filter(|l| {
        l.contains(" = ") || l.contains("'Name'") || l.contains("'Town=City'") || l.trim() == ")"
    }) {
        assert!(text.contains(&format!("{line}\n")), "{line} in:\n{text}");
    }
    assert!(!text.contains("SelectedValue"), "{text}");
    let mut app2 = App::headless();
    let r2 = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(ccl::rfm::write(&app2, r2.root.unwrap()), text);
    let link = app.find::<ListBinding>(f.id(), "ViewLink").unwrap();
    assert!(!app[link].sync_current);
    assert_eq!(app[link].columns(), ["Name", "Town=City"]);
    // It works once loaded.
    let bs = app.find::<BindingSource>(f.id(), "Src").unwrap();
    let list = customers();
    app[bs].set_list(&list);
    app.show_form(f);
    app.pump(1);
    let lv = app.find::<ListView>(f.id(), "View").unwrap();
    assert_eq!(app[lv].item_count(), 3);
    assert_eq!(app[lv].items()[0].sub_items, ["Arlington"]);
}
