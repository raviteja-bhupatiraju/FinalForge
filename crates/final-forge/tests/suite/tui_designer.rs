//! The Form Designer on the terminal widgetset: the designed form shows its controls in cells and is edited
//! with the mouse (select, move, resize, drop from the Tool Palette).

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::tui::{HeadlessHandle, MouseKind, TermEvent};
use final_forge::designer::DesignSurface;
use final_forge::designer::ide::Ide;

use super::tui_boot::boot_headless;

fn settle(app: &mut App, term: &HeadlessHandle) {
    for _ in 0..40 {
        app.process_messages();
        app.sync();
        if term.pending() == 0 {
            break;
        }
    }
    for _ in 0..3 {
        app.process_messages();
        app.sync();
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

/// The IDE at 160 x 48 with samples/todo open: its form is in the designer.  Also the screen cell of the
/// "Add" button's left edge (the form's cells are 8 x 24 px, the form's left at 16, its top at 72).
fn todo_designer() -> (App, HeadlessHandle, (i32, i32)) {
    let (mut app, ide, term) = boot_headless(160, 48);
    settle(&mut app, &term);
    // (A copy: the designer rewrites the form files it opens.)
    let dir = std::env::temp_dir().join(format!("tui_designer_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/todo"),
        &dir,
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_project_dir(app, &dir);
    });
    settle(&mut app, &term);
    let (c, r) = term.find("What needs").expect("the Edit shows its hint");
    (app, term, (c as i32 + 40, r as i32))
}

fn bounds_of(app: &App, name: &str) -> Rect {
    let id = app
        .registry
        .ids()
        .into_iter()
        .find(|i| app.debug_name(*i).starts_with(name))
        .unwrap_or_else(|| panic!("no {name}"));
    app.control(id).unwrap().ctl().bounds()
}

fn selection(app: &App) -> Vec<String> {
    let h = app.registry.all_of::<DesignSurface>()[0];
    let s = app.get::<DesignSurface>(h).unwrap();
    s.designer
        .selection
        .iter()
        .map(|i| app.debug_name(*i))
        .collect()
}

/// The text of the designer's pane: the rows of the form's frame and what is in it.
fn form_rows(term: &HeadlessHandle) -> String {
    let screen = term.screen();
    let left = screen
        .lines()
        .filter_map(|l| l.chars().position(|c| c == '╭'))
        .min()
        .unwrap_or(0);
    screen
        .lines()
        .skip(3)
        .take(26)
        .map(|l| l.chars().skip(left).take(66).collect::<String>() + "\n")
        .collect()
}

#[test]
fn the_form_shows_its_controls_in_a_frame() {
    let (_app, term, _) = todo_designer();
    let rows = form_rows(&term);
    for text in [
        "╭─",
        "To Do",
        "Tasks",
        "What needs doing?",
        "Add",
        "No items",
        "Delete",
        "Clear Compl",
        "╰",
    ] {
        assert!(rows.contains(text), "{text}:\n{rows}");
    }
}

#[test]
fn a_click_selects_a_control_and_marks_its_corners() {
    let (mut app, term, (c, r)) = todo_designer();
    term.click(c + 5, r);
    settle(&mut app, &term);
    assert_eq!(selection(&app), ["AddButton:Button"]);
    assert_eq!(
        term.row(r as usize).matches('▪').count(),
        2,
        "{}",
        term.row(r as usize)
    );
}

#[test]
fn a_control_is_dragged_by_whole_cells() {
    let (mut app, term, (c, r)) = todo_designer();
    let before = bounds_of(&app, "AddButton");
    term.click(c + 5, r);
    settle(&mut app, &term);
    term.mouse_down(c + 5, r);
    for k in 1..=3 {
        term.mouse_drag(c + 5 - k, r);
        settle(&mut app, &term);
    }
    term.mouse_up(c + 2, r);
    settle(&mut app, &term);
    let after = bounds_of(&app, "AddButton");
    assert_eq!(
        (after.left, after.width()),
        (before.left - 24, before.width())
    );
}

#[test]
fn a_corner_mark_resizes_a_control() {
    let (mut app, term, (c, r)) = todo_designer();
    let before = bounds_of(&app, "AddButton");
    term.click(c + 5, r);
    settle(&mut app, &term);
    term.mouse_down(c, r);
    term.mouse_drag(c - 2, r);
    settle(&mut app, &term);
    term.mouse_up(c - 2, r);
    settle(&mut app, &term);
    let after = bounds_of(&app, "AddButton");
    assert_eq!((after.left, after.right), (before.left - 16, before.right));
}

#[test]
fn a_palette_class_is_dropped_by_dragging_it_out() {
    let (mut app, term, (c, r)) = todo_designer();
    let (pc, pr) = term.find(" Label").expect("the Tool Palette lists Label");
    term.click(pc as i32 + 3, pr as i32);
    settle(&mut app, &term);
    // The empty part of the bottom panel, right of its buttons.
    let (x, y) = (c + 5, r + 18);
    term.mouse_move(x, y);
    term.mouse_down(x, y);
    term.mouse_drag(x + 3, y);
    settle(&mut app, &term);
    term.mouse_up(x + 6, y);
    settle(&mut app, &term);
    assert!(
        selection(&app)[0].contains("Label"),
        "{:?}\n{}",
        selection(&app),
        form_rows(&term)
    );
    // The new control sits on cells.
    let b = bounds_of(&app, "label1");
    assert_eq!((b.left % 8, b.width() % 8), (0, 0), "{b:?}");
}

#[test]
fn the_form_is_resized_from_the_frame_corner() {
    let (mut app, term, (c, r)) = todo_designer();
    let before = bounds_of(&app, "MainForm");
    term.click(c + 8, r - 2);
    settle(&mut app, &term);
    assert_eq!(selection(&app), ["MainForm:Form"]);
    let (x, y) = (c + 13, r + 20);
    term.mouse_move(x, y);
    term.mouse_down(x, y);
    for k in 1..=3 {
        term.mouse_drag(x + k, y + k.min(2));
        settle(&mut app, &term);
    }
    term.mouse_up(x + 3, y + 2);
    settle(&mut app, &term);
    let after = bounds_of(&app, "MainForm");
    assert_eq!(
        (after.width(), after.height()),
        (before.width() + 24, before.height() + 48)
    );
}

#[test]
fn the_object_inspector_edits_the_selected_control() {
    let (mut app, term, (c, r)) = todo_designer();
    term.click(c + 5, r);
    settle(&mut app, &term);
    let (cc, cr) = term.find("Caption").expect("the Inspector lists Caption");
    term.click(cc as i32 + 18, cr as i32);
    settle(&mut app, &term);
    term.ctrl('a');
    term.type_text("Go");
    term.key(VirtualKey::RETURN, ShiftState::empty());
    settle(&mut app, &term);
    assert!(form_rows(&term).contains("Go"), "{}", form_rows(&term));
}

/// The Object Inspector's selector names the opened form, not the blank Form1 shown before it: the
/// items were replaced, the index stayed 0, and the combo kept the old item's text.
#[test]
fn the_inspector_selector_names_the_opened_form() {
    let (app, term, _) = todo_designer();
    let ide = app.registry.all_of::<Ide>()[0];
    let selector = app[ide].selector.expect("the selector");
    assert_eq!(
        app[selector].text(),
        "MainForm: Form",
        "items {:?}, index {}",
        app[selector].items(),
        app[selector].item_index()
    );
    assert!(
        term.screen().contains("MainForm: Form") && !term.screen().contains("Form1: Form"),
        "{}",
        term.screen()
    );
}

/// The screen's text at the Inspector: the row that starts with `name` (its value follows).
fn inspector_row(term: &HeadlessHandle, name: &str) -> String {
    term.screen()
        .lines()
        .map(|l| l.chars().take(36).collect::<String>())
        .find(|l| l.trim_start().starts_with(name))
        .unwrap_or_default()
}

#[test]
fn the_inspector_follows_a_palette_drop() {
    let (mut app, term, (c, r)) = todo_designer();
    let (pc, pr) = term.find(" Label").expect("the Tool Palette lists Label");
    term.click(pc as i32 + 3, pr as i32);
    settle(&mut app, &term);
    let (x, y) = (c + 5, r + 18);
    term.mouse_move(x, y);
    term.mouse_down(x, y);
    term.mouse_drag(x + 3, y);
    settle(&mut app, &term);
    term.mouse_up(x + 6, y);
    settle(&mut app, &term);
    assert!(
        inspector_row(&term, "Name").contains("label1"),
        "{}",
        term.screen()
    );
}

#[test]
fn an_enum_property_is_picked_from_its_list() {
    let (mut app, term, _) = todo_designer();
    let (fc, fr) = term.find("╭─ To Do").expect("the frame");
    term.click(fc as i32 + 4, fr as i32);
    settle(&mut app, &term);
    let (_, row) = term
        .find("BorderStyle")
        .expect("the Inspector lists BorderStyle");
    term.click(20, row as i32);
    settle(&mut app, &term);
    let (ic, ir) = term
        .find("bsDialog")
        .unwrap_or_else(|| panic!("the list shows bsDialog\n{}", term.screen()));
    term.click(ic as i32 + 2, ir as i32);
    settle(&mut app, &term);
    eprintln!("AFTER {}", inspector_row(&term, "BorderStyle"));
    assert!(
        inspector_row(&term, "BorderStyle").contains("bsDialog"),
        "{}",
        term.screen()
    );
}

#[test]
fn non_visual_components_sit_below_the_frame() {
    let (mut app, term, (c, r)) = todo_designer();
    let (tc, tr) = term
        .find("TrayIcon1")
        .expect("the strip names the tray icon");
    let (_, frame_bottom) = term.find("╰─").expect("the frame's bottom edge");
    assert!(tr > frame_bottom, "the box is under the frame");
    // A click on it selects it; a click on the form's own cell at the same column still reaches the control.
    term.click(tc as i32 + 2, tr as i32);
    settle(&mut app, &term);
    assert_eq!(selection(&app), ["TrayIcon1:TrayIcon"]);
    term.click(c + 5, r);
    settle(&mut app, &term);
    assert_eq!(selection(&app), ["AddButton:Button"]);
}

fn with_ctrl() -> ShiftState {
    let mut s = ShiftState::empty();
    s.include(ShiftKey::Ctrl);
    s
}

#[test]
fn arrow_keys_move_and_resize_by_whole_cells() {
    let (mut app, term, (c, r)) = todo_designer();
    let before = bounds_of(&app, "AddButton");
    term.click(c + 5, r);
    settle(&mut app, &term);
    term.key(VirtualKey::RIGHT, with_ctrl());
    settle(&mut app, &term);
    let moved = bounds_of(&app, "AddButton");
    assert_eq!(moved.left, before.left + 8);
    assert!((moved.top - before.top).abs() <= 1, "{moved:?}");
    let mut shift = ShiftState::empty();
    shift.include(ShiftKey::Shift);
    term.key(VirtualKey::DOWN, shift);
    settle(&mut app, &term);
    let grown = bounds_of(&app, "AddButton");
    assert_eq!(
        (grown.width(), grown.height()),
        (before.width(), before.height() + 24)
    );
    term.key(VirtualKey(0x5A), with_ctrl());
    settle(&mut app, &term);
    assert_eq!(bounds_of(&app, "AddButton").height(), before.height());
}

#[test]
fn a_rubber_band_along_one_row_selects_what_it_crosses() {
    let (mut app, term, (c, r)) = todo_designer();
    // Ctrl+drag in the bottom panel, along the row of its two buttons.
    let (y, from, to) = (r + 18, c + 5, c - 38);
    let ev = |kind, col| {
        term.push(TermEvent::Mouse {
            kind,
            col,
            row: y,
            shift: with_ctrl(),
        })
    };
    ev(MouseKind::Down(MouseButton::Left), from);
    ev(MouseKind::Drag(MouseButton::Left), (from + to) / 2);
    ev(MouseKind::Drag(MouseButton::Left), to);
    settle(&mut app, &term);
    ev(MouseKind::Up(MouseButton::Left), to);
    settle(&mut app, &term);
    let mut names = selection(&app);
    names.sort();
    assert_eq!(
        names,
        ["ClearDoneButton:Button", "DeleteButton:Button"],
        "{names:?}"
    );
}

#[test]
fn a_plain_click_does_not_modify_the_form() {
    let (mut app, term, (c, r)) = todo_designer();
    let modified = |t: &HeadlessHandle| {
        t.screen()
            .lines()
            .filter(|l| l.contains("Modified"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(modified(&term), "");
    term.click(c + 5, r);
    settle(&mut app, &term);
    assert_eq!(modified(&term), "");
}

/// A button of the form is one bar with its caption in it, not a block with the caption on its upper row and an edge
/// row under it.
#[test]
fn a_two_row_button_is_one_bar_with_its_caption() {
    let (_app, term, (c, r)) = todo_designer();
    let (c, r) = (c as usize + 5, r as usize);
    assert!(term.row(r).contains("Add"), "{}", form_rows(&term));
    let face = term.cell(c, r).unwrap().bg;
    for row in [r - 1, r + 1] {
        assert!(
            term.cell(c, row)
                .is_none_or(|x| x.bg != face && x.ch != '▁'),
            "row {row}: {:?} vs face {face:?}",
            term.cell(c, row)
        );
    }
}

/// The buttons of the bottom panel are bars a step off the panel, one row high with the caption in it.
#[test]
fn the_panel_buttons_are_one_row_bars() {
    let (_app, term, _) = todo_designer();
    let (c, r) = term
        .find("Delete    Clear")
        .expect("the bottom panel's buttons");
    let face = term.cell(c, r).unwrap().bg;
    for row in [r - 1, r + 1] {
        assert_ne!(
            term.cell(c, row).unwrap().bg,
            face,
            "row {row}:\n{}",
            form_rows(&term)
        );
    }
    assert!(term.row(r).contains("Clear Compl"));
}
