//! Package C tests: `ListBox`, `ComboBox`, `CheckListBox`, `ColorBox` and
//! the `Objects` of `Strings`.

use std::cell::RefCell;
use std::rc::Rc;

use super::common::text_app;
use ccl::checklst::CheckListBox;
use ccl::colorbox::{ColorBox, ColorBoxStyle, ColorBoxStyles, GetColorsArgs};
use ccl::prelude::*;
use ccl::stdctrls::{CheckBoxState, ComboBoxStyle, ComboCharCase, ListBoxStyle, ListDataArgs};
use ccl::widgetsets::text::TextWidgetset;

fn key(k: VirtualKey, shift: ShiftState) -> KeyArgs {
    KeyArgs {
        key: Some(k),
        shift,
    }
}

const OWNER_DRAW: &str = "object F: Form\n  Width = 320\n  Height = 240\n  object ListBox1: ListBox\n    Left = 8\n    Top = 8\n    Width = 200\n    Height = 96\n    Style = lbOwnerDrawFixed\n    Items.Strings = (\n      'zero'\n      'one'\n      'two'\n      'three'\n      'four'\n      'five'\n      'six'\n      'seven'\n      'eight'\n      'nine'\n      'ten'\n      'eleven'\n    )\n    OnDrawItem = DrawIt\n  end\nend\n";

#[test]
fn owner_draw_fixed_calls_on_draw_item_per_visible_row() {
    let mut app = text_app();
    let seen = Rc::new(RefCell::new(Vec::<i32>::new()));
    let s = seen.clone();
    app.methods.register_paint_for(
        "DrawIt",
        move |_app: &App, sender: &ListBox, c: &mut dyn Canvas, a: &mut DrawItemArgs| {
            s.borrow_mut().push(a.index);
            c.text_out(
                Point::new(a.rect.left, a.rect.top),
                &format!(
                    "#{}:{}",
                    a.index,
                    sender.items().get(a.index as usize).unwrap_or("")
                ),
                &Font::default(),
                Color::BLACK,
            );
            a.handled = true;
        },
    );
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, OWNER_DRAW).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    let lb = app.find::<ListBox>(f.id(), "ListBox1").unwrap();
    assert_eq!(app[lb].native_kind(), ccl::controls::NativeKind::Custom);
    let drawn = seen.borrow().clone();
    assert!(!drawn.is_empty());
    // One call per visible row, in order from the top, not all items.
    let rows: Vec<i32> = drawn
        .iter()
        .copied()
        .scan(-1, |last, i| {
            if i > *last {
                *last = i;
                Some(i)
            } else {
                None
            }
        })
        .collect();
    assert!(rows.len() >= 2 && rows.len() < 12, "{rows:?} of {drawn:?}");
    assert_eq!(rows, (0..rows.len() as i32).collect::<Vec<_>>());
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("#1:one"), "{text}");
    // Handled rows skip the default text.
    assert_eq!(
        text.matches("one").count(),
        text.matches("#1:one").count(),
        "{text}"
    );
    let out = ccl::rfm::write(&app, f);
    assert!(out.contains("Style = lbOwnerDrawFixed"), "{out}");
    assert!(out.contains("OnDrawItem = DrawIt"), "{out}");
}

#[test]
fn virtual_list_asks_on_data_for_the_visible_rows_only() {
    let mut app = text_app();
    let asked = Rc::new(RefCell::new(0usize));
    let a2 = asked.clone();
    let f = app.create_form::<Form>();
    let lb = app.create::<ListBox>(Some(f.id()));
    app.set_parent(lb.id(), Some(f.id()));
    app[lb].ctl.set_bounds(0, 0, 160, 96);
    app[lb].set_style(ListBoxStyle::Virtual);
    app[lb].set_count(1_000_000);
    app[lb].set_top_index(500_000);
    app[lb].on_data.set(move |_, _, _, a: &mut ListDataArgs| {
        *a2.borrow_mut() += 1;
        a.text = format!("row {}", a.index);
    });
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("row 500000"), "{text}");
    assert!(*asked.borrow() < 50, "{}", asked.borrow());
    assert_eq!(app[lb].count(), 1_000_000);
}

#[test]
fn objects_survive_sort_and_insert() {
    let mut app = App::headless();
    let lb = app.create::<ListBox>(None);
    {
        let mut items = app[lb].items_mut();
        items.add_object("pear", 3);
        items.add_object("apple", 1);
        items.add_object("fig", 2);
    }
    app[lb].set_item_index(2);
    app[lb].set_sorted(true);
    let l = &app[lb];
    assert_eq!(l.items().to_vec(), vec!["apple", "fig", "pear"]);
    assert_eq!(
        (0..3).map(|i| l.items().object(i)).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(l.selected_text(), Some("fig"));
    // A sorted list inserts in order; the selection follows its item.
    let at = app[lb].items_mut().add_object("banana", 9);
    assert_eq!(at, 1);
    let l = &app[lb];
    assert_eq!(l.items().to_vec(), vec!["apple", "banana", "fig", "pear"]);
    assert_eq!(l.items().object(1), 9);
    assert_eq!(l.items().object(3), 3);
    assert_eq!(l.selected_text(), Some("fig"));
    // An insert out of order is sorted when the borrow ends.
    app[lb].items_mut().insert(0, "zucchini");
    assert_eq!(app[lb].items().get(4), Some("zucchini"));
    assert_eq!(app[lb].items().object(3), 3);
}

#[test]
fn extended_select_takes_shift_ranges_and_ctrl_toggles() {
    let mut app = App::headless();
    let lb = app.create::<ListBox>(None);
    app[lb].ctl.set_bounds(0, 0, 120, 200);
    app[lb]
        .items_mut()
        .set_from_vec((0..8).map(|i| format!("item {i}")).collect());
    app[lb].set_multi_select(true);
    app[lb].set_item_index(1);
    let shift = ShiftState::of(&[ShiftKey::Shift]);
    app.with_taken_as::<ListBox, _>(lb, |app, l| {
        l.key_down(app, &mut key(VirtualKey::DOWN, shift));
        l.key_down(app, &mut key(VirtualKey::DOWN, shift));
    });
    assert_eq!(app[lb].sel_count(), 3);
    assert!((1..=3).all(|i| app[lb].selected(i)));
    assert_eq!(app[lb].item_index(), 3);
    // Ctrl+A selects all, Ctrl+C copies the selected texts.
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    app.with_taken_as::<ListBox, _>(lb, |app, l| {
        l.key_down(app, &mut key(VirtualKey(0x41), ctrl))
    });
    assert_eq!(app[lb].sel_count(), 8);
    app[lb].set_selected(0, false);
    app.with_taken_as::<ListBox, _>(lb, |app, l| {
        l.key_down(app, &mut key(VirtualKey(0x43), ctrl))
    });
    assert!(
        app.clipboard_text().starts_with("item 1\nitem 2"),
        "{}",
        app.clipboard_text()
    );
    app[lb].delete_selected();
    assert_eq!(app[lb].items().to_vec(), vec!["item 0"]);
    app[lb].clear_selection();
    assert_eq!(app[lb].sel_count(), 0);
}

#[test]
fn item_at_pos_and_item_rect_agree() {
    let mut app = App::headless();
    let lb = app.create::<ListBox>(None);
    app[lb].ctl.set_bounds(0, 0, 120, 200);
    app[lb]
        .items_mut()
        .set_from_vec((0..20).map(|i| i.to_string()).collect());
    for i in [0, 3, 5] {
        let r = app[lb].item_rect(&app, i);
        assert!(!r.is_empty(), "{i}");
        assert_eq!(
            app[lb].item_at_pos(&app, Point::new(r.left + 1, r.top), true),
            i
        );
    }
    assert_eq!(app[lb].item_at_pos(&app, Point::new(5, 10_000), true), -1);
    assert_eq!(app[lb].item_at_pos(&app, Point::new(5, 10_000), false), 20);
    // Two columns: item 0 and the first of the second column share a row.
    app[lb].set_columns(2);
    let a = app[lb].item_rect(&app, 0);
    let rows = app[lb]
        .items()
        .iter()
        .enumerate()
        .find(|(i, _)| app[lb].item_rect(&app, *i as i32).left > a.left)
        .map(|(i, _)| i)
        .unwrap();
    assert_eq!(app[lb].item_rect(&app, rows as i32).top, a.top);
}

#[test]
fn combo_box_auto_complete_completes_typed_text() {
    let mut app = App::headless();
    let cb = app.create::<ComboBox>(None);
    app[cb]
        .items_mut()
        .set_from_vec(vec!["Apple".into(), "Banana".into(), "Apricot".into()]);
    let press = |app: &mut App, ch: char| {
        app.with_taken_as::<ComboBox, _>(cb, |app, c| {
            c.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
        })
    };
    press(&mut app, 'b');
    assert_eq!(app[cb].text(), "banana");
    assert_eq!((app[cb].sel_start(), app[cb].sel_length()), (1, 5));
    assert_eq!(app[cb].sel_text(), "anana");
    assert_eq!(app[cb].item_index(), 1);
    // Typing over the completion replaces it.
    press(&mut app, 'x');
    assert_eq!(app[cb].text(), "bx");
    assert_eq!(app[cb].item_index(), -1);
    // The native path: the widget reports the typed text.
    app[cb].set_text("");
    app.with_taken_as::<ComboBox, _>(cb, |app, c| c.native_text_changed(app, "Apr".into()));
    assert_eq!(app[cb].text(), "Apricot");
    assert_eq!(app[cb].sel_text(), "icot");
    // Deleting does not complete again.
    app.with_taken_as::<ComboBox, _>(cb, |app, c| c.native_text_changed(app, "Ap".into()));
    assert_eq!(app[cb].text(), "Ap");
    // Off: nothing completes; CharCase and MaxLength apply.
    app[cb].set_text("");
    app[cb].set_auto_complete(false);
    app[cb].set_char_case(ComboCharCase::UpperCase);
    app[cb].set_max_length(2);
    for ch in "apx".chars() {
        press(&mut app, ch);
    }
    assert_eq!(app[cb].text(), "AP");
}

#[test]
fn combo_box_on_get_items_fills_before_dropping() {
    let mut app = App::headless();
    let cb = app.create::<ComboBox>(None);
    app[cb].on_get_items.set(|_, s, _| {
        if let Some(c) = s.as_any_mut().downcast_mut::<ComboBox>() {
            c.items_mut().set_from_vec(vec!["late".into()]);
        }
    });
    app.with_taken_as::<ComboBox, _>(cb, |app, c| {
        c.key_down(
            app,
            &mut key(VirtualKey::DOWN, ShiftState::of(&[ShiftKey::Alt])),
        )
    });
    assert!(app[cb].dropped_down());
    assert_eq!(app[cb].items().to_vec(), vec!["late"]);
}

const COMBO: &str = "object F: Form\n  Width = 320\n  Height = 240\n  object ComboBox1: ComboBox\n    Left = 8\n    Top = 8\n    Width = 160\n    Style = csOwnerDrawFixed\n    Items.Strings = (\n      'red'\n      'green'\n      'blue'\n    )\n    OnDrawItem = DrawCombo\n  end\nend\n";

#[test]
fn owner_draw_combo_box_drops_its_own_list() {
    let mut app = text_app();
    let seen = Rc::new(RefCell::new(Vec::<(String, i32)>::new()));
    let s = seen.clone();
    app.methods.register_paint_for(
        "DrawCombo",
        move |_app: &App, sender: &ComboBox, _c: &mut dyn Canvas, a: &mut DrawItemArgs| {
            s.borrow_mut().push((sender.name().to_string(), a.index));
        },
    );
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, COMBO).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    let cb = app.find::<ComboBox>(f.id(), "ComboBox1").unwrap();
    assert_eq!(app[cb].native_kind(), ccl::controls::NativeKind::Custom);
    app.with_taken_as::<ComboBox, _>(cb, |app, c| {
        c.key_down(app, &mut key(VirtualKey(0x73), ShiftState::empty()))
    });
    let popup = app[cb].popup_list().expect("the list dropped");
    assert_eq!(
        app.get::<ListBox>(popup).unwrap().items().to_vec(),
        vec!["red", "green", "blue"]
    );
    app.process_messages();
    // The list's rows draw through the combo box's handler.
    assert!(
        seen.borrow()
            .iter()
            .any(|(n, i)| n == "ComboBox1" && *i == 2),
        "{:?}",
        seen.borrow()
    );
    app.with_taken_as::<ListBox, _>(popup, |app, l| {
        l.key_down(app, &mut key(VirtualKey::DOWN, ShiftState::empty()));
        l.key_down(app, &mut key(VirtualKey::RETURN, ShiftState::empty()));
    });
    assert!(!app.exists(popup));
    assert_eq!(app[cb].item_index(), 0);
    assert_eq!(app[cb].text(), "red");
    assert!(!app[cb].dropped_down());
}

const PROPS: &str = "object F: Form\n  object ListBox1: ListBox\n    Style = lbVirtual\n    Count = 40\n    MultiSelect = True\n    ExtendedSelect = False\n    Columns = 2\n    TopIndex = 3\n    ScrollWidth = 300\n    IntegralHeight = True\n    OnMeasureItem = Measure\n  end\n  object ComboBox1: ComboBox\n    Style = csOwnerDrawVariable\n    AutoComplete = False\n    AutoDropDown = True\n    AutoCloseUp = True\n    ReadOnly = True\n    MaxLength = 12\n    CharCase = ecUpperCase\n    TextHint = 'Pick one'\n    DropDownWidth = 240\n    ItemHeight = 30\n    OnGetItems = GetItems\n  end\n  object CheckListBox1: CheckListBox\n    MultiSelect = True\n    Sorted = True\n    Style = lbOwnerDrawFixed\n    HeaderColor = clRed\n    HeaderBackgroundColor = clYellow\n  end\n  object ColorBox1: ColorBox\n    NoneColorColor = clWhite\n    DefaultColorColor = clGray\n    OnGetColors = GetColors\n  end\nend\n";

#[test]
fn list_combo_check_list_and_color_box_properties_round_trip_through_rfm() {
    let mut app = App::headless();
    app.methods
        .register_paint::<MeasureItemArgs>("Measure", |_, _, _, _| {});
    app.methods.register::<()>("GetItems", |_, _, _| {});
    app.methods
        .register::<GetColorsArgs>("GetColors", |_, _, _| {});
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, PROPS).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let out = ccl::rfm::write(&app, f);
    for line in PROPS.lines().filter(|l| l.contains(" = ")) {
        assert!(
            out.contains(line.trim()),
            "{} missing in\n{out}",
            line.trim()
        );
    }
    let lb = app.find::<ListBox>(f.id(), "ListBox1").unwrap();
    assert_eq!(
        (app[lb].count(), app[lb].top_index(), app[lb].style()),
        (40, 3, ListBoxStyle::Virtual)
    );
    let cb = app.find::<ComboBox>(f.id(), "ComboBox1").unwrap();
    assert_eq!(app[cb].style, ComboBoxStyle::OwnerDrawVariable);
    // And reads back the same.
    let g = app.create_form::<Form>();
    ccl::rfm::load_into(&mut app, g, &out).unwrap();
    assert_eq!(ccl::rfm::write(&app, g), out);
}

#[test]
fn check_list_box_headers_check_all_and_sorting() {
    let mut app = App::headless();
    let c = app.create::<CheckListBox>(None);
    app[c].set_items(vec!["Fruit".into(), "pear".into(), "apple".into()]);
    app[c].set_header(0, true);
    app[c].set_item_enabled(1, false);
    app[c].check_all(CheckBoxState::Checked, false, false);
    assert_eq!(app[c].checked_indexes(), vec![2]);
    app[c].check_all(CheckBoxState::Checked, false, true);
    assert_eq!(app[c].checked_indexes(), vec![1, 2]);
    // A header cannot be toggled.
    app.with_taken_as::<CheckListBox, _>(c, |app, l| l.toggle(app, 0));
    assert!(!app[c].checked(0));
    app[c].set_state(2, CheckBoxState::Unchecked);
    app[c].set_sorted(true);
    assert_eq!(app[c].items().to_vec(), vec!["apple", "Fruit", "pear"]);
    assert!(app[c].header(1) && !app[c].header(0));
    assert!(app[c].checked(2) && !app[c].checked(0));
    assert_eq!(app[c].add("banana"), 1);
    app[c].set_multi_select(true);
    app[c].set_selected(0, true);
    app[c].set_selected(3, true);
    assert!(app[c].selected(0) && app[c].selected(3) && !app[c].selected(1));
}

#[test]
fn color_box_custom_colors_come_from_on_get_colors() {
    let mut app = App::headless();
    let cb = app.create::<ColorBox>(None);
    app[cb].set_style(ColorBoxStyles::of(&[
        ColorBoxStyle::StandardColors,
        ColorBoxStyle::CustomColors,
    ]));
    app[cb]
        .on_get_colors
        .set(|_, _, a: &mut GetColorsArgs| a.items.push(("Brand".into(), Color::Rgb(1, 2, 3))));
    app.with_taken_as::<ColorBox, _>(cb, |app, c| c.refresh_colors(app));
    let n = app[cb].count();
    assert_eq!(n, 17);
    assert_eq!(app[cb].colors(16), Some(Color::Rgb(1, 2, 3)));
    assert_eq!(app[cb].color_names(16).as_deref(), Some("Brand"));
    assert_eq!(app[cb].color_names(0).as_deref(), Some("clBlack"));
    app[cb].set_selected(Color::Rgb(1, 2, 3));
    assert_eq!(app[cb].selected_name(), "Brand");
}
