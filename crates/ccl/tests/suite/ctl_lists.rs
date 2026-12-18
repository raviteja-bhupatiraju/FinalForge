//! List controls: selections and checks that follow inserted, deleted and cleared items, paging and native events.

use super::ctl_support::mouse;
use ccl::checklst::CheckListBox;
use ccl::comctrls::{ListItem, ListView};
use ccl::extctrls::{CheckGroup, RadioGroup};
use ccl::prelude::*;

#[test]
fn checklistbox_set_items_resets_checks_and_delete_shifts() {
    let mut c = CheckListBox::default();
    c.set_items(vec!["a".into(), "b".into()]);
    c.set_checked(0, true);
    c.set_items(vec!["x".into(), "y".into(), "z".into()]);
    assert!(!c.checked(0), "new item x must not inherit the old check");
    c.set_checked(2, true);
    c.set_item_index(2);
    c.delete(0);
    assert_eq!(c.items().count(), 2);
    assert!(c.checked(1), "z keeps its check");
    assert_eq!(c.item_index(), 1);
    c.delete(1);
    assert_eq!(c.item_index(), -1);
    c.clear();
    assert_eq!(c.items().count(), 0);
}

#[test]
fn listview_delete_keeps_selection_on_its_item() {
    let mut lv = ListView::default();
    for s in ["a", "b", "c", "d"] {
        lv.add_item(ListItem {
            caption: s.into(),
            ..Default::default()
        });
    }
    lv.set_selected(Some(2)); // "c"
    lv.delete_item(0);
    let sel = lv.selected().map(|i| lv.items()[i].caption.clone());
    assert_eq!(sel.as_deref(), Some("c"));
    lv.delete_item(1); // "c" itself
    assert_eq!(lv.selected(), None);
}

#[test]
fn treeview_clear_forgets_selection_and_top() {
    let mut tv = TreeView::default();
    let _a = tv.items_mut().add(None, "a");
    let b = tv.items_mut().add(None, "b");
    tv.set_selected(Some(b));
    tv.items_mut().clear();
    tv.items_mut().add(None, "new1");
    tv.items_mut().add(None, "new2");
    assert_eq!(tv.selected(), None);

    let mut tv = TreeView::default();
    for i in 0..100 {
        tv.items_mut().add(None, format!("n{i}"));
    }
    tv.set_top_index(80);
    tv.items_mut().clear();
    for i in 0..3 {
        tv.items_mut().add(None, format!("m{i}"));
    }
    assert_eq!(tv.top_index(), 0);
    let n = tv.items().roots()[1];
    tv.set_selected(Some(n));
    assert_eq!(tv.selected(), Some(n));
}

#[test]
fn treeview_collapse_moving_selection_fires_on_change() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let t = app.create_control::<TreeView>(Some(f.id()), f.id());
    let changes = std::rc::Rc::new(std::cell::Cell::new(0));
    let (root, child) = {
        let tv = app.get_mut::<TreeView>(t).unwrap();
        let root = tv.items_mut().add(None, "root");
        let child = tv.items_mut().add(Some(root), "child");
        tv.full_expand();
        tv.set_selected(Some(child));
        let c = changes.clone();
        tv.on_change.set(move |_, _, _| c.set(c.get() + 1));
        (root, child)
    };
    let _ = child;
    app.with_taken_as::<TreeView, _>(t.id(), |app, tv| tv.set_expanded(app, root, false));
    assert_eq!(app.get::<TreeView>(t).unwrap().selected(), Some(root));
    assert_eq!(changes.get(), 1);
}

#[test]
fn radio_and_check_group_set_items() {
    let mut g = RadioGroup::default();
    g.set_items(vec!["a".into(), "b".into(), "c".into()]);
    g.set_item_index(2);
    g.set_items(vec!["x".into()]);
    assert_eq!(g.item_index(), -1);
    let mut c = CheckGroup::default();
    c.set_items(vec!["a".into(), "b".into()]);
    c.set_checked(0, true);
    c.set_items(vec!["x".into(), "y".into()]);
    assert!(!c.checked(0));
}

#[test]
fn listbox_selection_follows_inserted_and_deleted_items() {
    let mut lb = ListBox::default();
    for s in ["a", "b", "c", "d"] {
        lb.items_mut().add(s);
    }
    lb.set_item_index(2); // "c"
    lb.items_mut().insert(0, "first");
    assert_eq!(
        (lb.item_index(), lb.selected_text()),
        (3, Some("c")),
        "insert before shifts down"
    );
    lb.items_mut().insert(4, "after");
    assert_eq!(lb.item_index(), 3, "insert after leaves it");
    lb.items_mut().delete(1);
    assert_eq!(
        (lb.item_index(), lb.selected_text()),
        (2, Some("c")),
        "delete before shifts up"
    );
    lb.items_mut().delete(2);
    assert_eq!(lb.item_index(), -1, "deleting the selected item clears it");
    assert_eq!(lb.selected_text(), None);
    assert_eq!(lb.sel_count(), 0);
    // A new item at the old index is not selected by accident.
    lb.items_mut().insert(2, "new");
    assert_eq!(lb.item_index(), -1);
    lb.set_item_index(1);
    lb.items_mut().clear();
    assert_eq!(lb.item_index(), -1);
    lb.items_mut().add("x");
    assert_eq!(lb.item_index(), -1);
}

#[test]
fn listbox_multi_selection_follows_items() {
    let mut lb = ListBox::default();
    lb.set_multi_select(true);
    for s in ["a", "b", "c", "d"] {
        lb.items_mut().add(s);
    }
    lb.set_selected(1, true);
    lb.set_selected(3, true);
    lb.items_mut().insert(0, "z");
    let sel: Vec<usize> = (0..lb.count()).filter(|i| lb.selected(*i)).collect();
    assert_eq!(sel, vec![2, 4], "b and d stay selected");
    lb.items_mut().delete(2);
    let sel: Vec<usize> = (0..lb.count()).filter(|i| lb.selected(*i)).collect();
    assert_eq!(sel, vec![3], "only d is left");
    assert_eq!(lb.items().get(3), Some("d"));
    // Other changes only re-clamp.
    lb.items_mut().set_from_vec(vec!["one".into()]);
    assert_eq!(lb.sel_count(), 0);
}

#[test]
fn combobox_item_index_follows_items() {
    let mut cb = ComboBox::default();
    for s in ["a", "b", "c"] {
        cb.items_mut().add(s);
    }
    cb.set_item_index(1);
    cb.items_mut().insert(0, "z");
    assert_eq!((cb.item_index(), cb.selected_text()), (2, Some("b")));
    cb.items_mut().delete(0);
    assert_eq!((cb.item_index(), cb.selected_text()), (1, Some("b")));
    cb.items_mut().delete(1);
    assert_eq!(cb.item_index(), -1);
}

#[test]
fn listbox_keyboard_paging_scrolls() {
    // Pixel rows: on a character grid the frame takes a cell row above and below.
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    let f = app.create_form::<Form>();
    let l = app.create_control::<ListBox>(Some(f.id()), f.id());
    {
        let lb = app.get_mut::<ListBox>(l).unwrap();
        lb.set_item_height(10);
        lb.set_bounds(0, 0, 100, 54); // five rows
        for i in 0..20 {
            lb.items_mut().add(format!("item {i}"));
        }
        lb.set_item_index(0);
    }
    app.show_form(f);
    app.set_focus(l.id());
    app.key_down(VirtualKey::NEXT, ShiftState::empty());
    assert_eq!(app.get::<ListBox>(l).unwrap().item_index(), 4);
    for _ in 0..3 {
        app.key_down(VirtualKey::DOWN, ShiftState::empty());
    }
    let lb = app.get::<ListBox>(l).unwrap();
    assert_eq!(lb.item_index(), 7);
    assert_eq!(lb.top_index(), 3, "the selection stays in view");
    app.key_down(VirtualKey::PRIOR, ShiftState::empty());
    let lb = app.get::<ListBox>(l).unwrap();
    assert_eq!(lb.item_index(), 3);
    assert_eq!(lb.top_index(), 3);
}

#[test]
fn listbox_multiselect_native_selection() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let l = app.create_control::<ListBox>(Some(f.id()), f.id());
    {
        let lb = app.get_mut::<ListBox>(l).unwrap();
        lb.set_multi_select(true);
        for s in ["a", "b", "c"] {
            lb.items_mut().add(s);
        }
    }
    app.show_form(f);
    // What the Win32 widgetset sends after LBN_SELCHANGE: the changed items,
    // then the caret.
    for i in [0, 2] {
        let args = UserArgs {
            id: ccl::stdctrls::LB_NATIVE_SET_SELECTED,
            wparam: i,
            lparam: 1,
            result: 0,
        };
        app.dispatch(l.id(), Message::User(args));
    }
    app.dispatch(l.id(), Message::NativeSelectionChanged(2));
    let lb = app.get::<ListBox>(l).unwrap();
    assert!(lb.selected(0) && !lb.selected(1) && lb.selected(2));
    assert_eq!(lb.item_index(), 2);
    assert_eq!(lb.sel_count(), 2);
}

#[test]
fn combobox_delete_key_and_native_drop_down() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let c = app.create_control::<ComboBox>(Some(f.id()), f.id());
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    {
        let cb = app.get_mut::<ComboBox>(c).unwrap();
        cb.set_text("abc");
        let d = drops.clone();
        cb.on_drop_down.set(move |_, _, _| d.set(d.get() + 1));
    }
    app.show_form(f);
    app.set_focus(c.id());
    app.key_down(VirtualKey::HOME, ShiftState::empty());
    app.key_down(VirtualKey::DELETE, ShiftState::empty());
    assert_eq!(app.get::<ComboBox>(c).unwrap().text(), "bc");
    let args = UserArgs {
        id: ccl::stdctrls::CB_NATIVE_DROPPED_DOWN,
        wparam: 1,
        lparam: 0,
        result: 0,
    };
    app.dispatch(c.id(), Message::User(args.clone()));
    app.dispatch(c.id(), Message::User(args));
    assert!(app.get::<ComboBox>(c).unwrap().dropped_down());
    assert_eq!(drops.get(), 1);
}

// CTRLS-07: horizontal scroll bars.
#[test]
fn listview_horizontal_thumb_scrolls_sideways() {
    use ccl::comctrls::ViewStyle;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let lv = app.create_control::<ListView>(Some(f.id()), f.id());
    {
        let l = app.get_mut::<ListView>(lv).unwrap();
        l.set_view_style(ViewStyle::Report);
        for i in 0..4 {
            l.add_column(format!("c{i}"), 300);
        }
        l.add_item(ListItem {
            caption: "a".into(),
            ..Default::default()
        });
    }
    app.show_form(f);
    assert_eq!(app.get::<ListView>(lv).unwrap().scroll_left(), 0);
    // A click on the bottom bar, right of the thumb, pages sideways: find the bar by its row.
    for y in (60..150).rev() {
        mouse(&mut app, lv.id(), Message::MouseDown, 200, y);
        mouse(&mut app, lv.id(), Message::MouseUp, 200, y);
        if app.get::<ListView>(lv).unwrap().scroll_left() > 0 {
            break;
        }
    }
    assert!(app.get::<ListView>(lv).unwrap().scroll_left() > 0);
}
