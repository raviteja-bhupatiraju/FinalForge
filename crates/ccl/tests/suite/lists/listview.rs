//! Package C tests: `ListView` (owner data, multi-select, sorting, label
//! editing, streaming) and `HeaderControl` (drag reorder, sort symbols,
//! owner-drawn sections).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::common::{render, text_app};
use ccl::comctrls::{
    ListItem, ListView, ListViewChangingArgs, ListViewCompareArgs, ListViewDataArgs,
    ListViewDataFindArgs, ListViewEditedArgs, ListViewEditingArgs, ListViewSortType,
};
use ccl::prelude::*;

fn click(app: &mut App, lv: Handle<ListView>, i: usize, shift: &[ShiftKey]) {
    let r = app[lv].item_rect(app, i).expect("row shown");
    let mut a = MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::of(shift),
        x: r.left + 40,
        y: r.top,
    };
    app.with_taken_as::<ListView, _>(lv, |app, l| {
        l.mouse_down(app, &mut a);
        l.mouse_up(app, &mut a);
    });
}

fn key(app: &mut App, lv: Handle<ListView>, k: VirtualKey) {
    app.with_taken_as::<ListView, _>(lv, |app, l| {
        l.key_down(
            app,
            &mut KeyArgs {
                key: Some(k),
                shift: ShiftState::empty(),
            },
        )
    });
}

fn with_items(app: &mut App, names: &[&str]) -> Handle<ListView> {
    let lv = app.create::<ListView>(None);
    app[lv].ctl_mut().set_size(300, 400);
    app[lv].add_column("Name", 120);
    for (i, n) in names.iter().enumerate() {
        app[lv].add_item(ListItem {
            caption: n.to_string(),
            data: i as u64,
            ..Default::default()
        });
    }
    lv
}

#[test]
fn owner_data_asks_only_for_the_rows_shown() {
    let mut app = text_app();
    let f = app.create_form::<Form>();
    let lv = app.create_control::<ListView>(Some(f.id()), f.id());
    app[lv].ctl_mut().set_bounds(0, 0, 300, 200);
    app[lv].add_column("Name", 200);
    app[lv].set_owner_data(true);
    app[lv].set_items_count(1_000_000);
    let asked = Rc::new(RefCell::new(Vec::<usize>::new()));
    let a2 = asked.clone();
    app[lv]
        .on_data
        .set(move |_app, _sender, _canvas, a: &mut ListViewDataArgs| {
            a2.borrow_mut().push(a.index);
            a.item.caption = format!("Row {}", a.index);
        });
    let hint = Rc::new(Cell::new((0, 0)));
    let h2 = hint.clone();
    app[lv]
        .on_data_hint
        .set(move |_, _, _, a: &mut ccl::comctrls::ListViewDataHintArgs| h2.set((a.start, a.end)));
    app.show_form(f);
    let text = render(&mut app, f.id());
    assert!(text.contains("Row 0"), "{text}");
    let n = asked.borrow().len();
    assert!(n > 0 && n < 100, "{n} rows requested");
    assert_eq!(hint.get().0, 0);
    // To the end: still only the rows shown.
    asked.borrow_mut().clear();
    key(&mut app, lv, VirtualKey::END);
    assert_eq!(app[lv].selected(), Some(999_999));
    let text = render(&mut app, f.id());
    assert!(text.contains("Row 999999"), "{text}");
    assert!(
        asked.borrow().iter().all(|i| *i > 999_000),
        "{:?}",
        asked.borrow()
    );
    assert!(asked.borrow().len() < 100);
    assert_eq!(
        app[lv].item(&app, 7).map(|i| i.caption),
        Some("Row 7".into())
    );
    // Finding goes through OnDataFind.
    app[lv]
        .on_data_find
        .set(|_, _, a: &mut ListViewDataFindArgs| {
            a.index = a.find.strip_prefix("Row ").and_then(|n| n.parse().ok())
        });
    let found = app
        .with_taken_as::<ListView, _>(lv, |app, l| {
            l.find_caption(app, 0, "Row 4242", false, true, false)
        })
        .flatten();
    assert_eq!(found, Some(4242));
}

#[test]
fn list_view_multi_select_by_mouse_then_delete_select_all_copy_and_veto() {
    let mut app = App::headless();
    let lv = with_items(&mut app, &["a", "b", "c", "d", "e", "f", "g", "h"]);
    app[lv].set_multi_select(true);
    let changes = Rc::new(Cell::new(0));
    let c2 = changes.clone();
    app[lv].on_change.set(move |_, _, _| c2.set(c2.get() + 1));
    click(&mut app, lv, 2, &[]);
    click(&mut app, lv, 5, &[ShiftKey::Ctrl]);
    assert_eq!(app[lv].selected_indexes(), [2, 5]);
    click(&mut app, lv, 7, &[ShiftKey::Shift]);
    assert_eq!(app[lv].selected_indexes(), [5, 6, 7]);
    assert_eq!(app[lv].sel_count(), 3);
    assert_eq!(app[lv].item_focused(), Some(7));
    click(&mut app, lv, 6, &[ShiftKey::Ctrl]);
    assert_eq!(app[lv].selected_indexes(), [5, 7]);
    assert_eq!(changes.get(), 4);
    // Deleting moves the selection with its items.
    app[lv].delete_item(0);
    assert_eq!(app[lv].selected_indexes(), [4, 6]);
    app[lv].select_all();
    assert_eq!(app[lv].sel_count(), 7);
    // Copy puts the selected captions on the clipboard.
    app[lv].clear_selection();
    app[lv].set_item_selected(1, true);
    app[lv].set_item_selected(2, true);
    assert!(app.edit_command(lv.id(), ccl::controls::EditCommand::Copy));
    assert_eq!(app.clipboard_text(), "c\nd");
    // OnChanging can keep the selection.
    app[lv].set_multi_select(false);
    app[lv].set_selected(Some(0));
    app[lv]
        .on_changing
        .set(|_, _, a: &mut ListViewChangingArgs| a.allow = a.index != Some(3));
    click(&mut app, lv, 3, &[]);
    assert_eq!(app[lv].selected(), Some(0));
    click(&mut app, lv, 4, &[]);
    assert_eq!(app[lv].selected(), Some(4));
}

#[test]
fn list_view_sorts_by_custom_compare_event_and_sort_type() {
    let mut app = App::headless();
    let lv = with_items(&mut app, &["pear", "Apple", "fig", "banana"]);
    app[lv].set_selected(Some(2)); // fig
    app[lv].custom_sort(|a, b| {
        a.caption
            .len()
            .cmp(&b.caption.len())
            .then(a.caption.cmp(&b.caption))
    });
    let caps = |app: &App| {
        app[lv]
            .items()
            .iter()
            .map(|i| i.caption.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(caps(&app), ["fig", "pear", "Apple", "banana"]);
    assert_eq!(
        app[lv].selected(),
        Some(0),
        "the selection follows its item"
    );
    // OnCompare decides AlphaSort: by data, descending.
    app[lv].on_compare.set(|_, _, a: &mut ListViewCompareArgs| {
        a.compare = (a.item2.data as i32) - (a.item1.data as i32)
    });
    app.with_taken_as::<ListView, _>(lv, |app, l| l.alpha_sort(app));
    assert_eq!(caps(&app), ["banana", "fig", "Apple", "pear"]);
    app[lv].on_compare.clear();
    app.with_taken_as::<ListView, _>(lv, |app, l| l.alpha_sort(app));
    assert_eq!(caps(&app), ["Apple", "banana", "fig", "pear"]);
    app[lv].set_sort_type(ListViewSortType::Data);
    assert_eq!(caps(&app), ["pear", "Apple", "fig", "banana"]);
    // A comparison that is no order does not panic.
    let mut n = 0;
    app[lv].custom_sort(move |_, _| {
        n += 1;
        if n % 2 == 0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    assert_eq!(app[lv].items().len(), 4);
}

#[test]
fn label_editing_can_be_refused_and_changed() {
    let mut app = App::headless();
    let lv = with_items(&mut app, &["one", "two", "three"]);
    app[lv]
        .on_editing
        .set(|_, _, a: &mut ListViewEditingArgs| a.allow = a.index != 0);
    let edited = Rc::new(RefCell::new(Vec::<String>::new()));
    let e2 = edited.clone();
    app[lv]
        .on_edited
        .set(move |_, _, a: &mut ListViewEditedArgs| {
            e2.borrow_mut().push(a.text.clone());
            a.text = a.text.to_uppercase();
        });
    click(&mut app, lv, 0, &[]);
    click(&mut app, lv, 0, &[]);
    assert_eq!(app[lv].editing(), None, "OnEditing refused item 0");
    click(&mut app, lv, 1, &[]);
    key(&mut app, lv, VirtualKey(0x71)); // F2
    assert_eq!(app[lv].editing(), Some(1));
    for ch in "zwei".chars() {
        app.with_taken_as::<ListView, _>(lv, |app, l| {
            l.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
        });
    }
    assert_eq!(app[lv].editor_text().as_deref(), Some("zwei"));
    key(&mut app, lv, VirtualKey::RETURN);
    assert_eq!(app[lv].items()[1].caption, "ZWEI");
    assert_eq!(*edited.borrow(), ["zwei"]);
    // Escape drops the change; ReadOnly allows none.
    key(&mut app, lv, VirtualKey(0x71));
    app.with_taken_as::<ListView, _>(lv, |app, l| {
        l.key_press(app, &mut KeyPressArgs { ch: Some('x') })
    });
    key(&mut app, lv, VirtualKey::ESCAPE);
    assert_eq!(app[lv].items()[1].caption, "ZWEI");
    app[lv].set_read_only(true);
    key(&mut app, lv, VirtualKey(0x71));
    assert_eq!(app[lv].editing(), None);
}

#[test]
fn find_caption_and_data() {
    let mut app = App::headless();
    let lv = with_items(&mut app, &["Alpha", "beta", "Alpine", "gamma"]);
    let find = |app: &mut App, start, v: &str, partial, inclusive, wrap| {
        app.with_taken_as::<ListView, _>(lv, |app, l| {
            l.find_caption(app, start, v, partial, inclusive, wrap)
        })
        .flatten()
    };
    assert_eq!(find(&mut app, 0, "alp", true, true, false), Some(0));
    assert_eq!(find(&mut app, 0, "alp", true, false, false), Some(2));
    assert_eq!(find(&mut app, 3, "alpha", false, true, true), Some(0));
    assert_eq!(find(&mut app, 3, "alpha", false, true, false), None);
    assert_eq!(app[lv].find_data(0, 3, true, false), Some(3));
    assert_eq!(app[lv].find_data(3, 1, false, true), Some(1));
}

const LV_RFM: &str = "object F: Form\n  object ListView1: ListView\n    Width = 300\n    Height = 200\n    Columns = <\n      item\n        Caption = 'Name'\n        Width = 100\n        AutoSize = True\n        MinWidth = 40\n        MaxWidth = 0\n        ImageIndex = 2\n      end>\n    Items.Strings = (\n      'b'#9'2'#1'StateIndex=1'\n      'a'#9'1')\n    MultiSelect = True\n    ReadOnly = True\n    SortType = stText\n    HotTrack = True\n  end\nend\n";

#[test]
fn list_view_properties_and_columns_round_trip_through_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, LV_RFM).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let lv = app.find::<ListView>(f.id(), "ListView1").unwrap();
    {
        let l = &app[lv];
        assert!(l.multi_select() && l.read_only() && l.hot_track());
        assert_eq!(l.sort_type(), ListViewSortType::Text);
        assert_eq!(
            l.items()
                .iter()
                .map(|i| i.caption.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"],
            "SortType sorts the items"
        );
        assert_eq!(l.items()[1].state_index, 1);
        let c = l.columns().get(0).unwrap();
        assert!(c.auto_size);
        assert_eq!((c.min_width, c.image_index), (40, 2));
        assert_eq!(l.column_widths(), [l.client_width()]);
    }
    let out = ccl::rfm::write(&app, f);
    for s in [
        "MultiSelect = True",
        "ReadOnly = True",
        "SortType = stText",
        "HotTrack = True",
        "AutoSize = True",
        "StateIndex=1",
    ] {
        assert!(out.contains(s), "{s}: {out}");
    }
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    assert_eq!(ccl::rfm::write(&app2, f2), out);
}

#[test]
fn custom_draw_items_on_the_text_widgetset() {
    let mut app = text_app();
    let f = app.create_form::<Form>();
    let lv = app.create_control::<ListView>(Some(f.id()), f.id());
    app[lv].ctl_mut().set_bounds(0, 0, 300, 200);
    app[lv].add_column("Name", 100);
    app[lv].add_column("Size", 100);
    app[lv].add_item(ListItem::new("plain", &["1"]));
    app[lv].add_item(ListItem::new("custom", &["2"]));
    app[lv]
        .on_custom_draw_item
        .set(|_, _, c, a: &mut DrawItemArgs| {
            if a.index == 1 {
                c.text_out(
                    Point::new(a.rect.left, a.rect.top),
                    "DRAWN",
                    &Font::default(),
                    Color::BLACK,
                );
                a.handled = true;
            }
        });
    app[lv]
        .on_custom_draw_sub_item
        .set(|_, _, c, a: &mut DrawCellArgs| {
            if a.row == 0 && a.col == 1 {
                c.text_out(
                    Point::new(a.rect.left, a.rect.top),
                    "SUB",
                    &Font::default(),
                    Color::BLACK,
                );
                a.handled = true;
            }
        });
    app.show_form(f);
    let text = render(&mut app, f.id());
    assert!(
        text.contains("plain") && text.contains("DRAWN") && text.contains("SUB"),
        "{text}"
    );
    assert!(!text.contains("custom"), "{text}");
}
