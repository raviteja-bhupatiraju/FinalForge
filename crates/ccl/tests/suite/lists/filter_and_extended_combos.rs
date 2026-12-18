//! Package C tests: masks, filter edits, `ComboBoxEx` and `CheckComboBox`.

#[cfg(feature = "comboex")]
use ccl::comboex::{CheckComboBox, ComboBoxEx, ImageListBox};
use ccl::comctrls::{ListItem, ListView};
#[cfg(feature = "filteredit")]
use ccl::filteredit::{ListFilterEdit, ListViewFilterEdit, TreeFilterEdit};
use ccl::masks::{matches_mask, matches_mask_list};
use ccl::prelude::*;
use ccl::stdctrls::CheckBoxState;

fn key(app: &mut App, id: ComponentId, k: VirtualKey) {
    app.with_taken(id, |app, c| {
        c.as_control_mut().unwrap().key_down(
            app,
            &mut KeyArgs {
                key: Some(k),
                shift: ShiftState::empty(),
            },
        )
    });
}

fn type_text(app: &mut App, id: ComponentId, s: &str) {
    for ch in s.chars() {
        app.with_taken(id, |app, c| {
            c.as_control_mut()
                .unwrap()
                .key_press(app, &mut KeyPressArgs { ch: Some(ch) })
        });
    }
}

#[test]
fn masks_match_lists() {
    assert!(matches_mask_list("main.rs", "*.rs;*.toml"));
    assert!(matches_mask_list("Cargo.TOML", "*.rs;*.toml"));
    assert!(!matches_mask_list("README.md", "*.rs;*.toml"));
    assert!(matches_mask("photo_01.jpg", "photo_[0-9][0-9].jp?"));
}

#[cfg(feature = "filteredit")]
#[test]
fn list_filter_edit_filters_a_list_box() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let lb = app.create::<ListBox>(Some(f.id()));
    app.set_parent(lb.id(), Some(f.id()));
    app[lb].items_mut().set_from_vec(
        ["apple", "banana", "cherry", "grape"]
            .map(String::from)
            .to_vec(),
    );
    app[lb].set_item_index(1);
    let fe = app.create::<ListFilterEdit>(Some(f.id()));
    app.set_parent(fe.id(), Some(f.id()));
    app[fe].set_filtered_list_box(Some(lb.id()));
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let s2 = seen.clone();
    app[fe]
        .on_after_filter
        .set(move |_, _, _| s2.set(s2.get() + 1));
    type_text(&mut app, fe.id(), "an");
    assert_eq!(app[lb].items().to_vec(), vec!["banana"]);
    assert_eq!(app[lb].item_index(), 0, "the selected item stays selected");
    assert_eq!(seen.get(), 2);
    key(&mut app, fe.id(), VirtualKey::BACK);
    key(&mut app, fe.id(), VirtualKey::BACK);
    assert_eq!(app[lb].count(), 4);
    assert_eq!(app[lb].item_index(), 1);
    // Up/Down go to the list while typing.
    key(&mut app, fe.id(), VirtualKey::DOWN);
    assert_eq!(app[lb].item_index(), 2);
    assert_eq!(app[fe].filter(), "");
}

#[cfg(feature = "filteredit")]
#[test]
fn clearing_the_filter_restores_every_item() {
    let mut app = App::headless();
    let lb = app.create::<ListBox>(None);
    app[lb]
        .items_mut()
        .set_from_vec(["one", "two", "three"].map(String::from).to_vec());
    let fe = app.create::<ListFilterEdit>(None);
    app[fe].set_filtered_list_box(Some(lb.id()));
    app.with_taken_as::<ListFilterEdit, _>(fe, |app, e| e.set_filter(app, "t*"));
    assert_eq!(app[lb].items().to_vec(), vec!["two", "three"]);
    app.with_taken_as::<ListFilterEdit, _>(fe, |app, e| e.set_filter(app, "T"));
    assert_eq!(
        app[lb].items().to_vec(),
        vec!["two", "three"],
        "case is ignored"
    );
    key(&mut app, fe.id(), VirtualKey::BACK);
    app.with_taken_as::<ListFilterEdit, _>(fe, |app, e| e.reset_filter(app));
    assert_eq!(app[lb].items().to_vec(), vec!["one", "two", "three"]);
    // OnFilterItem overrules the match.
    app[fe]
        .on_filter_item
        .set(|_, _, a| a.accept = a.text.len() == 3);
    app.with_taken_as::<ListFilterEdit, _>(fe, |app, e| e.set_filter(app, "o"));
    assert_eq!(app[lb].items().to_vec(), vec!["one", "two"]);
}

#[cfg(feature = "filteredit")]
#[test]
fn list_view_and_tree_filter_edits() {
    let mut app = App::headless();
    let lv = app.create::<ListView>(None);
    app[lv].add_item(ListItem::new("Ada", &["1815"]));
    app[lv].add_item(ListItem::new("Grace", &["1906"]));
    let fe = app.create::<ListViewFilterEdit>(None);
    app[fe].set_filtered_list_view(Some(lv.id()));
    app.with_taken_as::<ListViewFilterEdit, _>(fe, |app, e| e.set_filter(app, "19"));
    assert_eq!(app[lv].items().len(), 0, "the caption only");
    app[fe].set_by_all_fields(true);
    app.with_taken_as::<ListViewFilterEdit, _>(fe, |app, e| e.apply_filter(app));
    assert_eq!(
        app[lv]
            .items()
            .iter()
            .map(|i| i.caption.as_str())
            .collect::<Vec<_>>(),
        vec!["Grace"]
    );

    let tv = app.create::<TreeView>(None);
    let fruit = app[tv].items_mut().add(None, "Fruit");
    let apple = app[tv].items_mut().add(Some(fruit), "Apple");
    app[tv].items_mut().add(Some(fruit), "Pear");
    let veg = app[tv].items_mut().add(None, "Vegetables");
    app[tv].items_mut().add(Some(veg), "Leek");
    app[tv].items_mut().get_mut(apple).unwrap().data = 42;
    let te = app.create::<TreeFilterEdit>(None);
    app[te].set_filtered_tree_view(Some(tv.id()));
    app.with_taken_as::<TreeFilterEdit, _>(te, |app, e| e.set_filter(app, "app"));
    let shown: Vec<String> = app[tv]
        .items()
        .visible_rows()
        .iter()
        .map(|(n, _)| app[tv].items().get(*n).unwrap().text.clone())
        .collect();
    assert_eq!(shown, vec!["Fruit", "Apple"]);
    assert_eq!(
        app[tv].items().get(apple).unwrap().data,
        42,
        "node ids and data survive"
    );
    app.with_taken_as::<TreeFilterEdit, _>(te, |app, e| e.reset_filter(app));
    assert_eq!(app[tv].items().count(), 5);
}

#[cfg(feature = "comboex")]
#[test]
fn check_combo_box_text_shows_the_checked_items() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cb = app.create::<CheckComboBox>(Some(f.id()));
    app.set_parent(cb.id(), Some(f.id()));
    app[cb].set_items(vec!["Mon".into(), "Tue".into(), "Wed".into()]);
    app[cb].set_checked(1, true);
    assert_eq!(app[cb].text(), "Tue");
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let c2 = changes.clone();
    app[cb]
        .on_item_change
        .set(move |_, _, a| c2.borrow_mut().push(a.index));
    // Space toggles the current item.
    key(&mut app, cb.id(), VirtualKey::DOWN);
    key(&mut app, cb.id(), VirtualKey::SPACE);
    assert_eq!(app[cb].text(), "Mon, Tue");
    // The dropped list toggles a row when it is clicked.
    app.with_taken_as::<CheckComboBox, _>(cb, |app, c| c.drop_down(app));
    let list = *app
        .control(f.id())
        .unwrap()
        .ctl()
        .children()
        .last()
        .unwrap();
    app.with_taken(list, |app, c| {
        c.as_control_mut().unwrap().mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x: 60,
                y: 2 * 17 + 3,
            },
        )
    });
    assert_eq!(app[cb].text(), "Mon, Tue, Wed");
    assert_eq!(*changes.borrow(), vec![0, 2]);
    key(&mut app, list, VirtualKey::ESCAPE);
    assert!(!app.exists(list));
    app[cb].set_state(0, CheckBoxState::Grayed);
    // Items stream with their states.
    let out = ccl::rfm::write(&app, f.id());
    assert!(out.contains("Checked"), "{out}");
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    let cb2 = app2.find::<CheckComboBox>(f2.id(), app[cb].name()).unwrap();
    assert_eq!(app2[cb2].state(0), CheckBoxState::Grayed);
    assert!(app2[cb2].checked(2));
}

#[cfg(feature = "comboex")]
#[test]
fn combo_box_ex_streams_and_picks_from_its_list() {
    let rfm = "object F: Form\n  object Combo1: ComboBoxEx\n    ItemsEx = <\n      item\n        Caption = 'Home'\n        ImageIndex = 0\n      end\n      item\n        Caption = 'Docs'\n        ImageIndex = 1\n        Indent = 1\n      end>\n    Style = csExDropDownList\n  end\nend\n";
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let cb = app.find::<ComboBoxEx>(f.id(), "Combo1").unwrap();
    assert_eq!(app[cb].items_ex().len(), 2);
    assert_eq!(app[cb].items_ex().get(1).unwrap().indent, 1);
    let out = ccl::rfm::write(&app, f.id());
    assert!(
        out.contains("Indent = 1") && out.contains("csExDropDownList"),
        "{out}"
    );
    let picked = std::rc::Rc::new(std::cell::Cell::new(-1));
    let p2 = picked.clone();
    app[cb].on_select.set(move |_, s, _| {
        p2.set(
            s.as_any()
                .downcast_ref::<ComboBoxEx>()
                .unwrap()
                .item_index(),
        )
    });
    app[cb].set_item_index(0);
    app.with_taken_as::<ComboBoxEx, _>(cb, |app, c| c.drop_down(app));
    assert!(app[cb].dropped_down());
    let list = *app
        .control(f.id())
        .unwrap()
        .ctl()
        .children()
        .last()
        .unwrap();
    key(&mut app, list, VirtualKey::DOWN);
    key(&mut app, list, VirtualKey::RETURN);
    assert!(!app.exists(list));
    assert_eq!(picked.get(), 1);
    assert_eq!(app[cb].text(), "Docs");
    assert!(!app[cb].dropped_down());
}

#[cfg(feature = "comboex")]
#[test]
fn image_list_box_streams_its_items() {
    let rfm = "object F: Form
  object List1: ImageListBox
    Items = <
      item
        Caption = 'Inbox'
        ImageIndex = 2
      end
      item
        Caption = 'Sent'
        Indent = 2
      end>
    ItemIndex = 1
  end
end
";
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let l = app.find::<ImageListBox>(f.id(), "List1").unwrap();
    assert_eq!(app[l].item_index(), 1);
    key(&mut app, l.id(), VirtualKey::UP);
    assert_eq!(app[l].item_index(), 0);
    let out = ccl::rfm::write(&app, f.id());
    assert!(
        out.contains("Caption = 'Sent'")
            && out.contains("Indent = 2")
            && out.contains("ImageIndex = 2"),
        "{out}"
    );
}
