//! Package C tests: grids (`DrawGrid`, `StringGrid` columns, CSV, sorting,
//! moving) and the `ValueListEditor`'s item props.

use std::cell::RefCell;
use std::rc::Rc;

use super::common::key;
use ccl::grids::{
    ColumnButtonStyle, DrawGrid, GridColumn, GridOption, GridOptions, GridRect, HeaderClickArgs,
};
use ccl::prelude::*;
use ccl::valedit::{EditStyle, ValueListEditor};
use ccl::widgetsets::text::TextWidgetset;

#[test]
fn draw_grid_on_draw_cell_overrides_a_cell() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  Width = 480\n  Height = 200\n  object G: DrawGrid\n    Width = 400\n    Height = 120\n    DefaultColWidth = 96\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, src).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let g = app.find::<DrawGrid>(f.id(), "G").expect("a DrawGrid");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    app[g]
        .on_draw_cell
        .set(move |_app, sender, c, a: &mut DrawCellArgs| {
            assert_eq!(sender.class_name(), "DrawGrid");
            s.borrow_mut().push((a.col, a.row));
            if (a.col, a.row) == (2, 1) {
                c.text_out(
                    Point::new(a.rect.left, a.rect.top),
                    "Owner",
                    &Font::default(),
                    Color::BLACK,
                );
                a.handled = true;
            }
        });
    app[g].set_cell(3, 1, "Default");
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("Owner"), "{text}");
    assert!(text.contains("Default"), "{text}");
    assert!(seen.borrow().contains(&(0, 0)) && seen.borrow().contains(&(2, 1)));
    // It streams as a DrawGrid, the handler unnamed.
    let out = ccl::rfm::write(&app, f);
    assert!(out.contains("object G: DrawGrid"), "{out}");
    assert_eq!(
        app.classes.type_path("DrawGrid"),
        Some("ccl::grids::DrawGrid")
    );
    assert_eq!(
        app.classes.type_path("StringGrid"),
        Some("ccl::grids::StringGrid")
    );
}

#[test]
fn draw_grid_stores_nothing_until_written() {
    let mut g = DrawGrid::default();
    g.set_row_count(1_000_000);
    assert_eq!(g.cell(3, 999_999), "");
    assert_eq!(g.object(3, 999_999), 0);
    g.set_cell(1, 1, "");
    assert_eq!(g.cell(1, 1), "");
}

fn add_columns(g: &mut StringGrid) {
    g.add_column("Name", 80);
    let kind = g.add_column("Kind", 60);
    let c = g.columns_mut().get_mut(kind).unwrap();
    c.button_style = ColumnButtonStyle::PickList;
    c.pick_list = vec!["Cat".into(), "Dog".into()];
    g.columns_mut().push(GridColumn {
        title: "Done".into(),
        button_style: ColumnButtonStyle::CheckboxColumn,
        ..Default::default()
    });
    g.update_columns();
}

#[test]
fn columns_stream_and_set_the_column_count() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(
        &mut app,
        f,
        "object F: Form\n  object G: StringGrid\n  end\nend\n",
    )
    .unwrap();
    let g = app.find::<StringGrid>(f.id(), "G").unwrap();
    add_columns(&mut app[g]);
    let out = ccl::rfm::write(&app, f);
    assert!(
        out.contains("cbsPickList") && out.contains("'Dog'") && out.contains("cbsCheckboxColumn"),
        "{out}"
    );
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let g2 = app2.find::<StringGrid>(f2.id(), "G").unwrap();
    let g2 = &app2[g2];
    assert_eq!(g2.columns().len(), 3);
    assert_eq!(g2.col_count(), 4, "the fixed column and three columns");
    assert_eq!(g2.column(2).unwrap().pick_list, vec!["Cat", "Dog"]);
    assert_eq!(g2.col_width(1), 80);
    assert_eq!(ccl::rfm::write(&app2, f2), out);
}

#[test]
fn pick_list_and_check_box_columns_edit_cells() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        add_columns(&mut app[g]);
        let gr = app.get_mut::<StringGrid>(g).unwrap();
        gr.set_bounds(0, 0, 300, 120);
        gr.set_options(gr.options().with(GridOption::Editing));
    }
    app.show_form(f);
    app.set_focus(g.id());
    app.with_taken_as::<StringGrid, _>(g, |app, gr| assert!(gr.select(app, 2, 1)));
    // Alt+Down opens the pick list; Down and Enter pick "Cat".
    key(
        &mut app,
        g.id(),
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Alt]),
    );
    let list = app.focused().expect("the pick list has the focus");
    assert_ne!(list, g.id());
    key(&mut app, list, VirtualKey::DOWN, ShiftState::empty());
    key(&mut app, list, VirtualKey::RETURN, ShiftState::empty());
    assert!(!app.exists(list), "the list closed");
    assert_eq!(app[g].cell(2, 1), "Cat");
    // Space toggles a check box cell between its values.
    let toggled = Rc::new(RefCell::new(Vec::new()));
    let t = toggled.clone();
    app[g]
        .on_checkbox_toggled
        .set(move |_, _, a| t.borrow_mut().push((a.col, a.row, a.checked)));
    app.with_taken_as::<StringGrid, _>(g, |app, gr| assert!(gr.select(app, 3, 1)));
    key(&mut app, g.id(), VirtualKey::SPACE, ShiftState::empty());
    assert_eq!(app[g].cell(3, 1), "1");
    assert!(app[g].cell_checked(3, 1));
    assert_eq!(*toggled.borrow(), vec![(3, 1, true)]);
}

#[test]
fn csv_round_trip_with_quotes_and_line_breaks() {
    let mut g = StringGrid::default();
    g.set_col_count(3);
    g.set_row_count(3);
    g.set_cell(0, 0, "Name");
    g.set_cell(1, 0, "Note");
    g.set_cell(0, 1, "Ada");
    g.set_cell(1, 1, "said \"hi\", then left");
    g.set_cell(0, 2, "Bob");
    g.set_cell(1, 2, "two\nlines");
    let csv = g.to_csv(',', true);
    assert!(csv.contains("\"said \"\"hi\"\", then left\""), "{csv}");
    let mut h = StringGrid::default();
    h.load_csv(&csv, ',', true);
    assert_eq!((h.col_count(), h.row_count()), (3, 3));
    for r in 0..3 {
        for c in 0..3 {
            assert_eq!(h.cell(c, r), g.cell(c, r), "({c}, {r})");
        }
    }
    let dir = std::env::temp_dir().join(format!("ccl-grid-csv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("grid.csv");
    g.save_to_csv_file(&path, ';', true).unwrap();
    let mut k = StringGrid::default();
    k.load_from_csv_file(&path, ';', true).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(k.cell(1, 2), "two\nlines");
}

#[test]
fn sort_col_row_orders_numbers_before_texts() {
    let mut app = App::headless();
    let h = app.create::<StringGrid>(None);
    let g = &mut app[h];
    g.set_row_count(6);
    for (r, v) in ["10", "9", "apple", "Banana", "100"].iter().enumerate() {
        g.set_cell(1, r + 1, *v);
        g.set_object(2, r + 1, r as u64 + 1);
    }
    g.sort_col_row(true, 1, 1, 5, false);
    let col: Vec<&str> = (1..6).map(|r| g.cell(1, r)).collect();
    assert_eq!(col, vec!["9", "10", "100", "apple", "Banana"]);
    // The other cells of a row go with it.
    assert_eq!(
        (1..6).map(|r| g.object(2, r)).collect::<Vec<_>>(),
        vec![2, 1, 5, 3, 4]
    );
    g.sort_col_row(true, 1, 1, 5, true);
    assert_eq!(g.cell(1, 1), "Banana");
    // OnCompareCells decides when assigned: by length here.
    app[h].on_compare_cells.set(|app, sender, a| {
        let _ = app;
        let g = sender.as_any().downcast_ref::<StringGrid>().unwrap();
        a.result = g.cell(a.a_col, a.a_row).len() as i32 - g.cell(a.b_col, a.b_row).len() as i32;
    });
    app.with_taken_as::<StringGrid, _>(h, |app, g| g.sort_col_row_with(app, true, 1, 1, 5, false));
    assert_eq!(
        (1..6).map(|r| app[h].cell(1, r).len()).collect::<Vec<_>>(),
        vec![1, 2, 3, 5, 6]
    );
}

#[test]
fn move_exchange_insert_and_delete_keep_objects() {
    let mut g = StringGrid::default();
    for r in 0..5 {
        g.set_cell(0, r, format!("r{r}"));
        g.set_object(0, r, 100 + r as u64);
    }
    g.set_cell(3, 2, "x");
    g.set_object(3, 2, 7);
    g.move_col_row(false, 1, 3);
    assert_eq!(
        (1..5).map(|r| g.cell(0, r).to_string()).collect::<Vec<_>>(),
        vec!["r2", "r3", "r1", "r4"]
    );
    assert_eq!(g.object(0, 3), 101);
    g.move_col_row(true, 3, 1);
    assert_eq!((g.cell(1, 1), g.object(1, 1)), ("x", 7));
    g.exchange_col_row(false, 1, 4);
    assert_eq!(
        (g.cell(0, 1), g.object(0, 1), g.cell(0, 4)),
        ("r4", 104, "r2")
    );
    g.insert_col_row(true, 0);
    assert_eq!((g.col_count(), g.object(1, 1)), (6, 104));
    g.delete_col_row(false, 1);
    assert_eq!((g.row_count(), g.cell(1, 1)), (4, "r3"));
}

#[test]
fn shift_arrows_select_a_cell_range_copy_it_as_tsv_and_header_clicks_sort_and_move_columns() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        let gr = app.get_mut::<StringGrid>(g).unwrap();
        gr.set_bounds(0, 0, 340, 120);
        for r in 1..5 {
            for c in 1..5 {
                gr.set_cell(c, r, format!("{c}{r}"));
            }
        }
        gr.set_cell(2, 0, "B");
        gr.set_options(gr.options().with(GridOption::ColMoving));
        gr.set_column_click_sorts(true);
    }
    app.show_form(f);
    app.set_focus(g.id());
    key(
        &mut app,
        g.id(),
        VirtualKey::RIGHT,
        ShiftState::of(&[ShiftKey::Shift]),
    );
    key(
        &mut app,
        g.id(),
        VirtualKey::DOWN,
        ShiftState::of(&[ShiftKey::Shift]),
    );
    assert_eq!(
        app[g].selection(),
        GridRect {
            left: 1,
            top: 1,
            right: 2,
            bottom: 2
        }
    );
    assert!(app.edit_command(g.id(), ccl::controls::EditCommand::Copy));
    assert_eq!(app.clipboard_text(), "11\t21\r\n12\t22");
    // A click on a title: OnHeaderClick, then a sort (descending the
    // second time).
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let c2 = clicks.clone();
    app[g]
        .on_header_click
        .set(move |_, _, a: &mut HeaderClickArgs| c2.borrow_mut().push((a.is_column, a.index)));
    let mouse = |x, y| MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y,
    };
    for _ in 0..2 {
        app.with_taken_as::<StringGrid, _>(g, |app, gr| {
            gr.mouse_down(app, &mut mouse(140, 5));
            gr.mouse_up(app, &mut mouse(140, 5));
        });
    }
    assert_eq!(*clicks.borrow(), vec![(true, 2), (true, 2)]);
    assert_eq!(app[g].cell(2, 1), "24");
    // Dragging a title onto another column moves it.
    app.with_taken_as::<StringGrid, _>(g, |app, gr| {
        gr.mouse_down(app, &mut mouse(140, 5));
        gr.mouse_up(app, &mut mouse(270, 5));
    });
    assert_eq!(app[g].cell(4, 0), "B");
}

fn editing_grid() -> (App, ccl::component::Handle<StringGrid>, ComponentId) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let grid = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        let g = app.get_mut::<StringGrid>(grid).unwrap();
        g.set_bounds(0, 0, 300, 120);
        g.set_col_count(3);
        g.set_row_count(5);
        for (r, v) in [(1, "b"), (2, "a"), (3, "c")] {
            g.set_cell(0, r, format!("r{r}"));
            g.set_cell(1, r, v);
        }
        g.set_column_click_sorts(true);
        g.set_options(GridOptions::of(&[GridOption::Editing, GridOption::Tabs]));
    }
    app.show_form(f);
    app.set_focus(grid.id());
    (app, grid, f.id())
}

// Ticket CTRLS05.
#[test]
fn sorting_a_string_grid_by_header_commits_the_open_editor_first() {
    let (mut app, grid, form) = editing_grid();
    app.type_text("zz");
    // The header of column 1 (x 64..128, y 0..20).
    app.click_at(form, Point::new(70, 10));
    let g = app.get::<StringGrid>(grid).unwrap();
    assert!(!g.is_editing());
    let r1 = (1..5).find(|r| g.cell(0, *r) == "r1").unwrap();
    assert_eq!(
        g.cell(1, r1),
        "zz",
        "the text went to the record it was typed in"
    );
}

// Ticket CTRLS05.
#[test]
fn deleting_a_string_grid_row_cancels_the_open_editor() {
    let (mut app, grid, _) = editing_grid();
    app.type_text("zz");
    let g = app.get_mut::<StringGrid>(grid).unwrap();
    g.delete_row(3);
    assert!(!g.is_editing());
    assert_eq!(g.cell(1, 1), "b");
}

// Ticket CTRLS06.
#[test]
fn pasting_into_a_string_grid_runs_entry_validation() {
    let (mut app, grid, _) = editing_grid();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    app.get_mut::<StringGrid>(grid)
        .unwrap()
        .on_validate_entry
        .set(move |_, _, a| {
            s.borrow_mut().push(a.new_value.clone());
            a.valid = a.new_value != "bad";
        });
    app.set_clipboard_text("ok\tbad");
    assert!(app.edit_command(grid, ccl::controls::EditCommand::Paste));
    let g = app.get::<StringGrid>(grid).unwrap();
    assert_eq!(g.cell(1, 1), "ok");
    assert_eq!(g.cell(2, 1), "", "the refused cell is left alone");
    assert_eq!(*seen.borrow(), vec!["ok".to_string(), "bad".to_string()]);
}

// Ticket CTRLS06.
#[test]
fn pasting_while_a_grid_cell_is_edited_goes_to_the_editor() {
    let (mut app, grid, _) = editing_grid();
    app.type_text("x");
    app.set_clipboard_text("yz\tq");
    assert!(app.edit_command(grid, ccl::controls::EditCommand::Paste));
    let g = app.get::<StringGrid>(grid).unwrap();
    assert_eq!(g.editor_text(), Some("xyz"));
    assert_eq!(g.cell(1, 1), "b");
}

// Ticket CTRLS06.
#[test]
fn a_quoted_multiline_clipboard_cell_pastes_as_one_grid_cell() {
    let (mut app, grid, _) = editing_grid();
    app.set_clipboard_text("\"a\nb\"\tc\nd\te");
    assert!(app.edit_command(grid, ccl::controls::EditCommand::Paste));
    let g = app.get::<StringGrid>(grid).unwrap();
    assert_eq!(g.cell(1, 1), "a\nb");
    assert_eq!(g.cell(2, 1), "c");
    assert_eq!(g.cell(1, 2), "d");
}

// Ticket CTRLS06.
#[test]
fn a_refused_grid_entry_keeps_the_editor_open() {
    let (mut app, grid, _) = editing_grid();
    app.get_mut::<StringGrid>(grid)
        .unwrap()
        .on_validate_entry
        .set(|_, _, a| a.valid = false);
    app.type_text("nope");
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    let g = app.get::<StringGrid>(grid).unwrap();
    assert_eq!(g.editor_text(), Some("nope"));
    assert_eq!(g.cell(1, 1), "b");
}

#[test]
fn string_grid_cells_navigation_and_editing() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let grid = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        let g = app.get_mut::<StringGrid>(grid).unwrap();
        g.set_bounds(0, 0, 300, 120);
        g.set_col_count(4);
        g.set_row_count(6);
        for c in 1..4 {
            g.set_cell(c, 0, format!("Col{c}"));
        }
        for r in 1..6 {
            g.set_cell(0, r, r.to_string());
            g.set_cell(1, r, format!("v{r}"));
        }
        g.set_options(GridOptions::of(&[
            GridOption::Editing,
            GridOption::Tabs,
            GridOption::VertLine,
            GridOption::HorzLine,
        ]));
    }
    let edits = Rc::new(RefCell::new(Vec::new()));
    let e = edits.clone();
    app.get_mut::<StringGrid>(grid)
        .unwrap()
        .on_set_edit_text
        .set(move |_, _, a| e.borrow_mut().push((a.col, a.row, a.value.clone())));
    let vetoes = Rc::new(RefCell::new(0));
    let v = vetoes.clone();
    app.get_mut::<StringGrid>(grid)
        .unwrap()
        .on_select_cell
        .set(move |_, _, a| {
            if a.row == 5 {
                a.can_select = false;
                *v.borrow_mut() += 1;
            }
        });
    app.show_form(f);
    app.set_focus(grid.id());
    let g = app.get::<StringGrid>(grid).unwrap();
    assert_eq!((g.col(), g.row()), (1, 1));
    assert_eq!(g.cell(1, 3), "v3");
    assert_eq!(g.cell_rect(1, 1), Rect::bounds(64, 20, 64, 20));
    assert_eq!(g.mouse_to_cell(Point::new(70, 45)), Some((1, 2)));
    assert_eq!(g.row_strings(2).to_vec(), vec!["2", "v2", "", ""]);

    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::RIGHT, ShiftState::empty());
    assert_eq!(
        (
            app.get::<StringGrid>(grid).unwrap().col(),
            app.get::<StringGrid>(grid).unwrap().row()
        ),
        (2, 2)
    );
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    app.key_down(VirtualKey::TAB, ShiftState::empty());
    assert_eq!(
        (
            app.get::<StringGrid>(grid).unwrap().col(),
            app.get::<StringGrid>(grid).unwrap().row()
        ),
        (1, 3),
        "Tab wraps to the next row"
    );
    app.key_down(VirtualKey::END, ShiftState::empty());
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(
        app.get::<StringGrid>(grid).unwrap().row(),
        4,
        "row 5 is vetoed by OnSelectCell"
    );
    assert_eq!(*vetoes.borrow(), 1);

    // Typing starts the editor; Enter commits through OnSetEditText.
    app.type_text("hi");
    assert_eq!(
        app.get::<StringGrid>(grid).unwrap().editor_text(),
        Some("hi")
    );
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(app.get::<StringGrid>(grid).unwrap().cell(3, 4), "hi");
    assert_eq!(*edits.borrow(), vec![(3, 4, "hi".to_string())]);
    app.type_text("x");
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert_eq!(
        app.get::<StringGrid>(grid).unwrap().cell(3, 4),
        "hi",
        "Escape cancels"
    );

    // Mouse selection and double click editing.
    app.click_at(f.id(), Point::new(70, 45));
    assert_eq!(
        (
            app.get::<StringGrid>(grid).unwrap().col(),
            app.get::<StringGrid>(grid).unwrap().row()
        ),
        (1, 2)
    );
    app.dispatch(grid.id(), Message::DblClick);
    assert_eq!(
        app.get::<StringGrid>(grid).unwrap().editor_text(),
        Some("v2")
    );
    // Leaving the grid commits.
    app.dispatch(grid.id(), Message::KillFocus);
    assert!(!app.get::<StringGrid>(grid).unwrap().is_editing());

    // Row operations and reflection.
    let g = app.get_mut::<StringGrid>(grid).unwrap();
    g.delete_row(2);
    assert_eq!(g.row_count(), 5);
    assert_eq!(g.cell(1, 2), "v3");
    g.insert_row(1);
    assert_eq!(g.cell(1, 1), "");
    assert_eq!(g.cell(1, 2), "v1");
    g.set_prop("ColCount", Value::Int(2)).unwrap();
    assert_eq!(g.col_count(), 2);
    assert_eq!(g.cell(1, 2), "v1", "contents survive a column count change");
    assert!(
        g.get_prop("Options")
            .unwrap()
            .as_set::<GridOption>()
            .unwrap()
            .contains(GridOption::Editing)
    );
}

#[test]
fn value_list_editor_pick_list_from_item_props() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let v = app.create_control::<ValueListEditor>(Some(f.id()), f.id());
    app[v].set_strings(&["Colour=Red".to_string(), "Size=M".to_string()]);
    {
        let p = app[v].item_prop_mut("Colour");
        p.edit_style = EditStyle::PickList;
        p.pick_list = vec!["Red".into(), "Green".into()];
    }
    app[v]
        .on_get_pick_list
        .set(|_, _, a| a.values.push("Blue".into()));
    app.show_form(f);
    app.set_focus(v.id());
    key(&mut app, v.id(), VirtualKey(0x73), ShiftState::empty()); // F4
    let list = app.focused().expect("the pick list");
    assert_ne!(list, v.id());
    assert_eq!(
        app.get::<ListBox>(list).unwrap().items().to_vec(),
        vec!["Red", "Green", "Blue"]
    );
    key(&mut app, list, VirtualKey::END, ShiftState::empty());
    key(&mut app, list, VirtualKey::RETURN, ShiftState::empty());
    assert_eq!(app[v].value("Colour"), Some("Blue"));
    // ItemProps stream as a collection.
    app[v].set_name("V");
    let out = ccl::rfm::write(&app, f);
    assert!(
        out.contains("esPickList") && out.contains("KeyName = 'Colour'"),
        "{out}"
    );
    let mut app2 = App::headless();
    let f2 = app2.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let v2 = app2.find::<ValueListEditor>(f2.id(), "V").unwrap();
    assert_eq!(
        app2[v2].item_prop("colour").unwrap().pick_list,
        vec!["Red", "Green"]
    );
}
