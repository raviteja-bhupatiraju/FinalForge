//! Tests of the terminal widgetset over the headless host: what a form shows on the screen (read back as text),
//! how clicks, keys, drags and the wheel reach it, how it follows the terminal's size, and what is written to the
//! terminal. Also the shared rig and helpers of the sibling `tests_*` files.

use std::cell::{Cell as StdCell, RefCell};
use std::rc::Rc;

use super::canvas::CellCanvas;
use super::cell::*;
use super::ui::{MenuOverlay, MessageBox, Overlay, parse_items};
use super::*;
use crate::graphics::Canvas;
use crate::prelude::*;

pub(super) fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
    bounds: Rect,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    app.control_mut(h)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(bounds);
    h
}

pub(super) struct Rig {
    pub(super) app: App,
    pub(super) h: HeadlessHandle,
    pub(super) form: ComponentId,
    pub(super) button: Handle<Button>,
    pub(super) edit: Handle<Edit>,
    pub(super) check: Handle<CheckBox>,
    pub(super) list: Handle<ListBox>,
    pub(super) clicks: Rc<StdCell<u32>>,
}

/// A form with an edit, a button, a check box and a list of 60 items on a screen of `cols` x `rows` cells.
pub(super) fn rig(cols: usize, rows: usize, menu: bool) -> Rig {
    let (mut ws, h) = TuiWidgetset::headless(cols, rows);
    // (These tests pin the classic look; the Textual one has tests of its own.)
    ws.set_theme(super::Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Rig");
    app.form_mut(form).unwrap().ctl_mut().set_size(640, 400);
    let edit = add::<Edit>(&mut app, me, "Name", Rect::bounds(16, 16, 200, 24));
    let button = add::<Button>(&mut app, me, "Go", Rect::bounds(16, 64, 80, 32));
    app.get_mut::<Button>(button).unwrap().set_caption("OK");
    let check = add::<CheckBox>(&mut app, me, "Remember", Rect::bounds(120, 64, 160, 24));
    app.get_mut::<CheckBox>(check)
        .unwrap()
        .set_caption("Remember");
    let list = add::<ListBox>(&mut app, me, "List", Rect::bounds(16, 112, 260, 240));
    for i in 0..60 {
        app.get_mut::<ListBox>(list)
            .unwrap()
            .items_mut()
            .add(format!("Item {i}"));
    }
    let clicks = Rc::new(StdCell::new(0));
    let c2 = clicks.clone();
    app.get_mut::<Button>(button)
        .unwrap()
        .on_click
        .set(move |_, _, _| c2.set(c2.get() + 1));
    if menu {
        let m = app.create::<MainMenu>(Some(me));
        let file = app.create_menu_item(Some(me), m.id(), "&File");
        let open = app.create_menu_item(Some(me), file.id(), "&Open");
        app.create_menu_item(Some(me), file.id(), "&Save");
        let c3 = clicks.clone();
        app.get_mut::<MenuItem>(open)
            .unwrap()
            .on_click
            .set(move |_, _, _| c3.set(c3.get() + 100));
        app.form_mut(form)
            .unwrap()
            .form_mut()
            .set_menu(Some(m.id()));
    }
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    Rig {
        app,
        h,
        form: me,
        button,
        edit,
        check,
        list,
        clicks,
    }
}

impl Rig {
    /// Runs the application until the host has handed over every queued event.
    pub(super) fn settle(&mut self) {
        for _ in 0..400 {
            self.app.pump(1);
            if self.h.pending() == 0 {
                break;
            }
        }
        self.app.pump(3);
    }
}

#[test]
fn a_form_is_painted_with_its_controls() {
    let r = rig(80, 25, false);
    let s = r.h.screen();
    for want in ["OK", "Remember", "Item 0", "Item 1", "Item 7"] {
        assert!(s.contains(want), "{want:?} is on the screen:\n{s}");
    }
    assert!(
        s.contains('┌') && s.contains('┘'),
        "the list has a frame:\n{s}"
    );
    assert_eq!(
        r.h.title(),
        "Rig",
        "the form's caption is the terminal's title"
    );
    // The list's frame is a box, the items are in the list's text color on its white.
    let (c, row) = r.h.find("Item 0").unwrap();
    let cell = r.h.cell(c, row).unwrap();
    assert_eq!(cell.bg, Rgb(255, 255, 255), "the list is white");
    assert!(cell.fg.lum() < 80, "its text is dark: {cell:?}");
    // The main form is the whole screen.
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 640, 600)
    );
}

#[test]
fn a_click_on_a_button_fires_on_click() {
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("OK").expect("a button");
    r.h.click(c as i32, row as i32);
    r.settle();
    assert_eq!(r.clicks.get(), 1);
    // A click beside it does nothing.
    r.h.click(60, 3);
    r.settle();
    assert_eq!(r.clicks.get(), 1);
}

#[test]
fn typing_goes_into_the_focused_edit_and_the_cursor_follows() {
    let mut r = rig(80, 25, false);
    r.h.click(6, 1);
    r.settle();
    assert_eq!(r.app.focused(), Some(r.edit.id()));
    r.h.type_text("hello");
    r.settle();
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "hello");
    let (c, row) = r.h.find("hello").expect("the text is shown");
    let cur = r.h.cursor().expect("the terminal's cursor is in the field");
    assert_eq!((cur.col, cur.row), (c + 5, row), "right after the text");
    assert_eq!(cur.shape, CursorShape::Bar);
    r.h.key(VirtualKey::BACK, ShiftState::empty());
    r.settle();
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "hell");
    // Leaving the field hides the cursor.
    r.h.click_text("Item 2");
    r.settle();
    assert!(r.h.cursor().is_none(), "no text field, no cursor");
}

#[test]
fn dragging_across_text_selects_it() {
    let mut r = rig(80, 25, false);
    r.app
        .get_mut::<Edit>(r.edit)
        .unwrap()
        .set_text("hello world");
    r.app.pump(2);
    let (c, row) = r.h.find("hello world").unwrap();
    let (c, row) = (c as i32, row as i32);
    r.h.mouse_move(c + 2, row);
    r.h.mouse_down(c + 2, row);
    r.h.mouse_drag(c + 5, row);
    r.h.mouse_drag(c + 7, row);
    r.h.mouse_up(c + 7, row);
    r.settle();
    let e = r.app.get::<Edit>(r.edit).unwrap();
    assert_eq!(
        (e.sel_start(), e.sel_length()),
        (2, 5),
        "from the third character, five of them"
    );
    // The selection is painted in the highlight color.
    let sel = r.h.cell((c + 3) as usize, row as usize).unwrap();
    assert_eq!(sel.bg, rgb_of(Color::HIGHLIGHT), "{sel:?}");
}

#[test]
fn a_double_click_selects_a_word() {
    let mut r = rig(80, 25, false);
    r.app
        .get_mut::<Edit>(r.edit)
        .unwrap()
        .set_text("hello world");
    r.app.pump(2);
    let (c, row) = r.h.find("hello world").unwrap();
    let (c, row) = (c as i32, row as i32);
    r.h.mouse_move(c + 8, row);
    r.h.mouse_down(c + 8, row);
    r.h.mouse_up(c + 8, row);
    r.h.mouse_down(c + 8, row);
    r.h.mouse_up(c + 8, row);
    r.settle();
    let e = r.app.get::<Edit>(r.edit).unwrap();
    assert_eq!((e.sel_start(), e.sel_length()), (6, 5), "world");
}

#[test]
fn the_wheel_scrolls_a_list() {
    let mut r = rig(80, 25, false);
    assert_eq!(r.app.get::<ListBox>(r.list).unwrap().top_index(), 0);
    let (c, row) = r.h.find("Item 3").unwrap();
    for _ in 0..4 {
        r.h.wheel(c as i32, row as i32, -1);
    }
    r.settle();
    let top = r.app.get::<ListBox>(r.list).unwrap().top_index();
    assert!(top >= 4, "the list scrolled down: {top}");
    assert!(!r.h.screen().contains("Item 0"), "{}", r.h.screen());
    assert!(r.h.screen().contains(&format!("Item {top}")));
    // And back up.
    for _ in 0..10 {
        r.h.wheel(c as i32, row as i32, 1);
    }
    r.settle();
    assert_eq!(r.app.get::<ListBox>(r.list).unwrap().top_index(), 0);
}

#[test]
fn a_click_selects_a_list_item_and_a_check_box_toggles() {
    let mut r = rig(80, 25, false);
    r.h.click_text("Item 4");
    r.settle();
    assert_eq!(r.app.get::<ListBox>(r.list).unwrap().item_index(), 4);
    assert!(
        r.h.screen().contains("\u{2610} Remember"),
        "{}",
        r.h.screen()
    );
    let (c, row) = r.h.find("Remember").unwrap();
    let mark = r.h.cell(c - 2, row).unwrap();
    assert_eq!(
        mark.ch, '\u{2610}',
        "the mark, two cells before the caption"
    );
    assert_eq!(
        mark.bg,
        r.h.cell(c + 3, row).unwrap().bg,
        "not a tile of its own"
    );
    r.h.click(c as i32, row as i32);
    r.settle();
    assert!(r.app.get::<CheckBox>(r.check).unwrap().checked());
    assert!(r.h.screen().contains("\u{2611}"), "{}", r.h.screen());
    let (mc, mrow) = r.h.find("\u{2611}").unwrap();
    assert_eq!(
        r.h.cell(mc, mrow).unwrap().fg,
        rgb_of(Color::HIGHLIGHT),
        "the mark is in the accent color"
    );
    r.h.click(c as i32, row as i32);
    r.settle();
    assert!(!r.app.get::<CheckBox>(r.check).unwrap().checked());
    assert!(r.h.screen().contains("\u{2610}"));
}

#[test]
#[cfg(feature = "layout-core")]
fn terminal_resize_reports_one_configuration_for_the_final_client_size() {
    use crate::layout::services::{ConfigFlags, SizeClass};
    let mut rig = rig(80, 25, false);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let changes = observed.clone();
    rig.app
        .control_mut(rig.form)
        .unwrap()
        .ctl_mut()
        .ext_props_mut()
        .on_configuration_changed
        .add(move |_, _, args| {
            changes.borrow_mut().push((args.config, args.changed));
        });
    rig.h.resize(60, 20);
    rig.settle();
    rig.h.resize(60, 20);
    rig.settle();
    let changes = observed.borrow();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].0, rig.app.configuration(rig.form).unwrap());
    assert_eq!(changes[0].0.size_class_w, SizeClass::Compact);
    assert!(changes[0].1.contains(ConfigFlags::SIZE_CLASS));
}

#[test]
fn the_form_follows_the_size_of_the_terminal() {
    let mut r = rig(80, 25, false);
    assert_eq!(r.h.grid().unwrap().cols, 80);
    r.h.resize(100, 30);
    r.settle();
    let g = r.h.grid().unwrap();
    assert_eq!((g.cols, g.rows), (100, 30), "the frame has the new size");
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 800, 720),
        "the form fills it"
    );
    r.h.resize(60, 20);
    r.settle();
    assert_eq!(
        r.app.control(r.form).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 480, 480)
    );
    assert!(
        r.h.screen().contains("OK"),
        "still painted:\n{}",
        r.h.screen()
    );
    assert_eq!(r.h.grid().unwrap().cols, 60);
}

#[test]
fn tab_moves_the_focus_and_shift_tab_back() {
    let mut r = rig(80, 25, false);
    assert_eq!(r.app.focused(), Some(r.edit.id()));
    r.h.key(VirtualKey::TAB, ShiftState::empty());
    r.settle();
    assert_eq!(r.app.focused(), Some(r.button.id()));
    r.h.key(VirtualKey::TAB, ShiftState::empty());
    r.settle();
    assert_eq!(r.app.focused(), Some(r.check.id()));
    let mut shift = ShiftState::empty();
    shift.include(ShiftKey::Shift);
    r.h.key(VirtualKey::TAB, shift);
    r.settle();
    assert_eq!(r.app.focused(), Some(r.button.id()));
    // Space presses the focused button.
    r.h.key(VirtualKey::SPACE, ShiftState::empty());
    r.settle();
    assert!(r.clicks.get() >= 1);
}

#[test]
fn a_second_form_is_a_window_over_the_first() {
    let mut r = rig(80, 25, false);
    let dlg = r.app.create_form::<Form>();
    let did = dlg.id();
    r.app.form_mut(dlg).unwrap().set_caption("Details");
    r.app.form_mut(dlg).unwrap().ctl_mut().set_size(240, 96);
    let ok = add::<Button>(&mut r.app, did, "DlgOk", Rect::bounds(80, 40, 80, 32));
    r.app.get_mut::<Button>(ok).unwrap().set_caption("Close");
    let closes = Rc::new(StdCell::new(0));
    let c2 = closes.clone();
    r.app
        .get_mut::<Button>(ok)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            c2.set(c2.get() + 1);
            app.hide_form(did);
        });
    r.app.show_form(did);
    r.app.pump(3);
    let s = r.h.screen();
    assert!(s.contains("Details"), "{s}");
    assert!(s.contains("Close"));
    // The window is centered and framed, its title on the top edge, in the accent while it is the active one, and it
    // throws a shadow.
    let (tc, tr) = r.h.find("Details").unwrap();
    let corner = r.h.cell(tc - 3, tr).unwrap();
    assert_eq!(
        corner.fg,
        rgb_of(Color::System(SystemColor::Highlight)),
        "the active window's frame is the accent"
    );
    assert!(
        "┌╭".contains(corner.ch),
        "the title is on the frame's top edge: {corner:?}"
    );
    assert!(
        r.h.cell(tc, tr).unwrap().attrs & cell::attr::BOLD != 0,
        "the title is bold"
    );
    let (bc, brow) = r.h.find("Close").unwrap();
    assert!(
        bc > 20 && bc < 60 && brow > 5 && brow < 20,
        "centered: {bc},{brow}"
    );
    // The shadow lies beside the window's right edge, darker than the form further out.
    let beyond = r.h.cell(79, brow).unwrap().bg;
    let frame = (bc..79)
        .rev()
        .find(|&c| r.h.cell(c, brow).unwrap().ch != ' ')
        .expect("the window's right edge");
    let darker = |r: &Rig| {
        (frame + 1..79)
            .filter(|&c| r.h.cell(c, brow).unwrap().bg.lum() < beyond.lum())
            .count()
    };
    assert_eq!(
        darker(&r),
        2,
        "a two-cell shadow beside the frame:\n{}",
        r.h.color_map()
    );
    // Clicking its button reaches the dialog, not the form behind.
    r.h.click(bc as i32, brow as i32);
    r.settle();
    assert_eq!(closes.get(), 1);
    assert!(!r.h.screen().contains("Details"), "the window is gone");
    assert_eq!(darker(&r), 0, "without the window the shadow is gone");
    assert_eq!(r.clicks.get(), 0);
}

#[test]
fn a_window_can_be_dragged_by_its_title() {
    let mut r = rig(80, 25, false);
    let dlg = r.app.create_form::<Form>();
    let did = dlg.id();
    r.app.form_mut(dlg).unwrap().set_caption("Mover");
    r.app.form_mut(dlg).unwrap().ctl_mut().set_size(160, 64);
    r.app.show_form(did);
    r.app.pump(3);
    let (tc, tr) = r.h.find("Mover").unwrap();
    // Drag the title 10 columns right and 3 rows down.
    let (x, y) = (tc as i32, tr as i32);
    r.h.mouse_move(x, y);
    r.h.mouse_down(x, y);
    r.h.mouse_drag(x + 10, y + 3);
    r.h.mouse_up(x + 10, y + 3);
    r.settle();
    let (nc, nr) = r.h.find("Mover").unwrap();
    assert_eq!(
        (nc as i32 - x, nr as i32 - y),
        (10, 3),
        "the window moved with the pointer"
    );
}

#[test]
fn a_modal_dialog_dims_what_is_behind_and_answers() {
    let mut r = rig(80, 25, false);
    let dlg = r.app.create_form::<Form>();
    let did = dlg.id();
    r.app.form_mut(dlg).unwrap().set_caption("Question");
    r.app.form_mut(dlg).unwrap().ctl_mut().set_size(240, 96);
    let ok = add::<Button>(&mut r.app, did, "AskOk", Rect::bounds(80, 40, 80, 32));
    r.app.get_mut::<Button>(ok).unwrap().set_caption("Yes");
    r.app
        .get_mut::<Button>(ok)
        .unwrap()
        .set_modal_result(ModalResult::Yes);
    // What the screen shows while the dialog is up, taken when its button is pressed.
    let seen = Rc::new(RefCell::new(String::new()));
    let behind = Rc::new(StdCell::new(Rgb(0, 0, 0)));
    let (h, s2, b2) = (r.h.clone(), seen.clone(), behind.clone());
    r.app
        .get_mut::<Button>(ok)
        .unwrap()
        .on_click
        .set(move |_, _, _| {
            *s2.borrow_mut() = h.screen();
            if let Some((c, row)) = h.find("Item 0") {
                b2.set(h.cell(c, row).unwrap().bg);
            }
        });
    // Space on the focused button.
    r.h.key(VirtualKey::SPACE, ShiftState::empty());
    let result = r.app.show_modal(did);
    assert_eq!(result, ModalResult::Yes);
    let s = seen.borrow().clone();
    assert!(
        s.contains("Question") && s.contains("Yes"),
        "the dialog was on the screen:\n{s}"
    );
    assert!(s.contains("Item 0"), "and the form behind it");
    assert!(
        behind.get().lum() < 200,
        "the form behind is dimmed: {:?}",
        behind.get()
    );
    r.app.pump(3);
    assert!(!r.h.screen().contains("Question"), "gone after the answer");
    let (c, row) = r.h.find("Item 0").unwrap();
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        Rgb(255, 255, 255),
        "and the form is bright again"
    );
}

#[test]
fn clicks_behind_a_modal_dialog_are_refused() {
    let mut r = rig(80, 25, false);
    let dlg = r.app.create_form::<Form>();
    let did = dlg.id();
    r.app.form_mut(dlg).unwrap().ctl_mut().set_size(160, 64);
    let (h, rr) = (r.h.clone(), r.clicks.clone());
    let (bc, brow) = r.h.find("OK").unwrap();
    let seen = Rc::new(StdCell::new(0));
    let s2 = seen.clone();
    let ok = add::<Button>(&mut r.app, did, "DOk", Rect::bounds(8, 8, 60, 32));
    r.app
        .get_mut::<Button>(ok)
        .unwrap()
        .set_modal_result(ModalResult::Ok);
    r.app
        .get_mut::<Button>(ok)
        .unwrap()
        .on_click
        .set(move |_, _, _| s2.set(rr.get()));
    // A click on the form's button (hidden behind or beside the window), then Space on the dialog's.
    h.click(bc as i32, brow as i32);
    h.key(VirtualKey::SPACE, ShiftState::empty());
    let _ = r.app.show_modal(did);
    assert_eq!(
        r.clicks.get(),
        0,
        "the button behind a modal window was not clicked"
    );
    assert_eq!(seen.get(), 0);
}

#[test]
fn the_menu_bar_opens_a_menu_and_runs_the_item() {
    let mut r = rig(80, 25, true);
    assert!(r.h.row(0).contains("File"), "{}", r.h.row(0));
    let (fc, fr) = r.h.find("File").unwrap();
    // Press on File opens its menu, then Down + Down + Enter chooses Save? (first Down selects Open, Enter runs it).
    r.h.mouse_move(fc as i32, fr as i32);
    r.h.mouse_down(fc as i32, fr as i32);
    r.h.mouse_up(fc as i32, fr as i32);
    r.h.key(VirtualKey::DOWN, ShiftState::empty());
    r.h.key(VirtualKey::RETURN, ShiftState::empty());
    r.settle();
    assert_eq!(r.clicks.get(), 100, "Open ran");
    assert!(!r.h.screen().contains("Save"), "the menu is closed");
}

#[test]
fn f10_and_alt_letters_open_the_menu_and_escape_closes_it() {
    let mut r = rig(80, 25, true);
    r.h.key(VirtualKey(0x79), ShiftState::empty());
    r.h.key(VirtualKey::ESCAPE, ShiftState::empty());
    r.settle();
    assert_eq!(r.clicks.get(), 0);
    // Alt+F then the accelerator O.
    let mut alt = ShiftState::empty();
    alt.include(ShiftKey::Alt);
    r.h.push(TermEvent::Key {
        key: VirtualKey::from_char('F'),
        shift: alt,
        ch: Some('f'),
        release: false,
    });
    r.h.type_char('o');
    r.settle();
    assert_eq!(r.clicks.get(), 100);
}

#[test]
fn a_popup_menu_is_chosen_with_the_keys() {
    let mut r = rig(80, 25, false);
    let me = r.form;
    let pm = r.app.create::<PopupMenu>(Some(me));
    let a = r.app.create_menu_item(Some(me), pm.id(), "&Cut");
    let b = r.app.create_menu_item(Some(me), pm.id(), "&Copy");
    let seen = Rc::new(StdCell::new(0));
    let s2 = seen.clone();
    r.app
        .get_mut::<MenuItem>(b)
        .unwrap()
        .on_click
        .set(move |_, _, _| s2.set(1));
    let _ = a;
    r.app
        .control_mut(r.list)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(pm.id()));
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.right_click(c as i32, row as i32);
    r.h.key(VirtualKey::DOWN, ShiftState::empty());
    r.h.key(VirtualKey::DOWN, ShiftState::empty());
    r.h.key(VirtualKey::RETURN, ShiftState::empty());
    r.settle();
    assert_eq!(seen.get(), 1, "the second item ran");
}

#[test]
fn shift_f10_opens_the_popup_menu_where_the_pointer_is() {
    let mut r = rig(80, 25, false);
    let me = r.form;
    let pm = r.app.create::<PopupMenu>(Some(me));
    r.app.create_menu_item(Some(me), pm.id(), "&Cut");
    let b = r.app.create_menu_item(Some(me), pm.id(), "&Copy");
    let seen = Rc::new(StdCell::new(0));
    let s2 = seen.clone();
    r.app
        .get_mut::<MenuItem>(b)
        .unwrap()
        .on_click
        .set(move |_, _, _| s2.set(1));
    r.app
        .control_mut(r.list)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(pm.id()));
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.h.key(VirtualKey(0x79), ShiftState::of(&[ShiftKey::Shift]));
    r.h.key(VirtualKey::DOWN, ShiftState::empty());
    r.h.key(VirtualKey::DOWN, ShiftState::empty());
    r.h.key(VirtualKey::RETURN, ShiftState::empty());
    r.settle();
    assert_eq!(seen.get(), 1, "the menu opened and the second item ran");
}

#[test]
fn alt_k_then_a_key_is_ctrl_shift_that_key() {
    let mut r = rig(80, 25, false);
    let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
    let s2 = seen.clone();
    r.app
        .control_mut(r.list)
        .unwrap()
        .ctl_mut()
        .on_key_down
        .set(move |_, _, a| s2.borrow_mut().push((a.key, a.shift)));
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.click(c as i32, row as i32);
    r.settle();
    seen.borrow_mut().clear();
    r.h.key(VirtualKey::from_char('K'), ShiftState::of(&[ShiftKey::Alt]));
    r.h.key(
        VirtualKey::from_char('P'),
        ShiftState::of(&[ShiftKey::Shift]),
    );
    r.h.key(VirtualKey::from_char('P'), ShiftState::empty());
    r.settle();
    let ctrl_shift = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]);
    assert_eq!(
        *seen.borrow(),
        vec![
            (Some(VirtualKey::from_char('P')), ctrl_shift),
            (Some(VirtualKey::from_char('P')), ShiftState::empty())
        ],
        "the leader is swallowed, the key after it stands for Ctrl+Shift+P, the next is plain"
    );
}

#[test]
fn a_message_box_answers_with_the_keys_and_the_mouse() {
    let mut mb = MessageBox::new(
        "Delete",
        "Really delete all of it?",
        MsgDlgType::Confirmation,
        vec![MsgDlgBtn::Yes, MsgDlgBtn::No],
        Some(MsgDlgBtn::No),
        (60, 20),
        FrameStyle::Light,
    );
    let mut g = Grid::new(60, 20, Cell::blank(Rgb(0, 0, 0), Rgb(200, 200, 200)));
    mb.paint(&mut g);
    let text = g.text();
    for want in ["Delete", "Really delete all of it?", "[ Yes ]", "[ No ]"] {
        assert!(text.contains(want), "{want}:\n{text}");
    }
    mb.key(VirtualKey::LEFT, ShiftState::empty(), None);
    mb.key(VirtualKey::RETURN, ShiftState::empty(), None);
    assert_eq!(mb.result(), Some(MsgDlgBtn::Yes));
    let mut mb = MessageBox::new(
        "T",
        "m",
        MsgDlgType::Information,
        vec![MsgDlgBtn::Ok, MsgDlgBtn::Cancel],
        None,
        (60, 20),
        FrameStyle::Light,
    );
    mb.paint(&mut g);
    mb.key(VirtualKey::ESCAPE, ShiftState::empty(), None);
    assert_eq!(mb.result(), Some(MsgDlgBtn::Cancel), "Escape is Cancel");
    let mut mb = MessageBox::new(
        "T",
        "m",
        MsgDlgType::Information,
        vec![MsgDlgBtn::Yes, MsgDlgBtn::No],
        None,
        (60, 20),
        FrameStyle::Light,
    );
    mb.paint(&mut g);
    let (c, row) = {
        let t: Vec<String> = (0..g.rows).map(|r| g.row_text(r)).collect();
        let row = t.iter().position(|l| l.contains("[ No ]")).unwrap();
        let at = t[row].find("[ No ]").unwrap();
        (t[row][..at].chars().count() as i32 + 2, row as i32)
    };
    mb.mouse(MouseKind::Up(MouseButton::Left), c, row);
    assert_eq!(mb.result(), Some(MsgDlgBtn::No));
}

#[test]
fn a_message_box_from_the_application_gets_the_default_without_a_user() {
    let mut r = rig(80, 25, false);
    // Unattended, nobody answers: the default button.
    let answer = r.app.message_dlg(
        "Q",
        "Sure?",
        MsgDlgType::Confirmation,
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No),
    );
    assert_eq!(answer, ModalResult::Yes, "the first button is the default");
    // With a key queued, that key answers.
    r.h.key(VirtualKey::ESCAPE, ShiftState::empty());
    let answer = r.app.message_dlg(
        "Q",
        "Sure?",
        MsgDlgType::Confirmation,
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No),
    );
    assert_eq!(answer, ModalResult::No);
}

#[test]
fn pasted_text_goes_into_the_focused_field_as_its_own_paste() {
    let mut r = rig(80, 25, false);
    r.h.click(6, 1);
    r.settle();
    r.h.paste("pasted text");
    r.settle();
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "pasted text");
    assert_eq!(r.h.clipboard(), "", "a paste is not a copy");
}

#[test]
fn the_clipboard_is_kept_and_sent_to_the_terminal() {
    let mut r = rig(80, 25, false);
    r.app.get_mut::<Edit>(r.edit).unwrap().set_text("copy me");
    r.app.pump(2);
    r.h.click(6, 1);
    r.settle();
    r.h.ctrl('A');
    r.h.ctrl('C');
    r.settle();
    assert_eq!(r.h.clipboard(), "copy me", "OSC 52 asked");
    // Cut and paste come back through the program's own copy.
    r.h.key(VirtualKey::END, ShiftState::empty());
    r.h.ctrl('V');
    r.settle();
    assert_eq!(
        r.app.get::<Edit>(r.edit).unwrap().text(),
        "copy mecopy me",
        "pasted at the end"
    );
}

pub(super) fn canvas_grid(cols: usize, rows: usize) -> Grid {
    Grid::new(cols, rows, Cell::blank(Rgb(0, 0, 0), Rgb(240, 240, 240)))
}

/// A small VT interpreter: what a terminal would show after `bytes`.
pub(super) fn replay(bytes: &[u8], grid: &mut Grid, state: &mut (usize, usize, Rgb, Rgb, u8)) {
    let s = String::from_utf8_lossy(bytes).to_string();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\x1b' {
            match chars.get(i + 1) {
                Some('[') => {
                    let mut j = i + 2;
                    let mut params = String::new();
                    while j < chars.len() && !chars[j].is_ascii_alphabetic() {
                        params.push(chars[j]);
                        j += 1;
                    }
                    let fin = chars[j];
                    let private = params.starts_with('?');
                    let nums: Vec<u32> = params
                        .trim_start_matches('?')
                        .split(';')
                        .map(|p| p.trim_end_matches(' ').parse().unwrap_or(0))
                        .collect();
                    match fin {
                        'H' if !private => {
                            state.1 = (nums.first().copied().unwrap_or(1).max(1) - 1) as usize;
                            state.0 = (nums.get(1).copied().unwrap_or(1).max(1) - 1) as usize;
                        }
                        'J' => grid.fill(Cell::blank(Rgb(0, 0, 0), Rgb(0, 0, 0))),
                        'm' => {
                            let mut k = 0;
                            while k < nums.len() {
                                match nums[k] {
                                    0 => {
                                        state.2 = Rgb(0, 0, 0);
                                        state.3 = Rgb(0, 0, 0);
                                        state.4 = 0;
                                    }
                                    1 => state.4 |= attr::BOLD,
                                    2 => state.4 |= attr::DIM,
                                    3 => state.4 |= attr::ITALIC,
                                    4 => state.4 |= attr::UNDERLINE,
                                    7 => state.4 |= attr::REVERSE,
                                    9 => state.4 |= attr::STRIKE,
                                    38 if nums.get(k + 1) == Some(&2) => {
                                        state.2 = Rgb(
                                            nums[k + 2] as u8,
                                            nums[k + 3] as u8,
                                            nums[k + 4] as u8,
                                        );
                                        k += 4;
                                    }
                                    48 if nums.get(k + 1) == Some(&2) => {
                                        state.3 = Rgb(
                                            nums[k + 2] as u8,
                                            nums[k + 3] as u8,
                                            nums[k + 4] as u8,
                                        );
                                        k += 4;
                                    }
                                    _ => {}
                                }
                                k += 1;
                            }
                        }
                        _ => {}
                    }
                    i = j + 1;
                }
                _ => i += 2,
            }
            continue;
        }
        let w = char_width(ch);
        if w > 0 && state.0 < grid.cols && state.1 < grid.rows {
            let (c, r) = (state.0, state.1);
            *grid.get_mut(c as i32, r as i32).unwrap() = Cell {
                ch,
                fg: state.2,
                bg: state.3,
                attrs: state.4,
                width: w as u8,
                link: 0,
                ul: None,
            };
            if w == 2 {
                *grid.get_mut(c as i32 + 1, r as i32).unwrap() = Cell {
                    ch: ' ',
                    fg: state.2,
                    bg: state.3,
                    attrs: state.4,
                    width: 0,
                    link: 0,
                    ul: None,
                };
            }
            state.0 += w;
        }
        i += 1;
    }
}

pub(super) fn scrambled(cols: usize, rows: usize, seed: u32) -> Grid {
    let mut g = Grid::new(cols, rows, Cell::blank(Rgb(10, 10, 10), Rgb(240, 240, 240)));
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(12345);
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    for r in 0..rows {
        let mut c = 0;
        while c < cols {
            let v = next();
            let bg = Rgb(
                (v >> 8) as u8 & 0xC0,
                (v >> 12) as u8 & 0xC0,
                (v >> 16) as u8 & 0x40,
            );
            let fg = Rgb((v >> 3) as u8, (v >> 5) as u8, (v >> 7) as u8);
            let (ch, w) = match v % 7 {
                0 => ('\u{4e2d}', 2),
                1 => ('─', 1),
                2 => ('▀', 1),
                _ => ((b'a' + (v >> 20) as u8 % 26) as char, 1),
            };
            if w == 2 && c + 1 >= cols {
                g.cells[r * cols + c] = Cell {
                    ch: ' ',
                    fg,
                    bg,
                    attrs: 0,
                    width: 1,
                    link: 0,
                    ul: None,
                };
                c += 1;
                continue;
            }
            g.cells[r * cols + c] = Cell {
                ch,
                fg,
                bg,
                attrs: (v >> 24) as u8 & 3,
                width: w,
                link: 0,
                ul: None,
            };
            if w == 2 {
                g.cells[r * cols + c + 1] = Cell {
                    ch: ' ',
                    fg,
                    bg,
                    attrs: (v >> 24) as u8 & 3,
                    width: 0,
                    link: 0,
                    ul: None,
                };
            }
            c += w as usize;
        }
    }
    g
}

#[test]
fn menus_parse_into_a_tree() {
    let r = rig(80, 25, true);
    let m = r.app.form(r.form).unwrap().form().menu().unwrap();
    let entries = r.app.menu_entries(m);
    let items = parse_items(&r.app, &entries, &mut 0, 0);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "File");
    assert_eq!(items[0].accel, Some('f'));
    assert_eq!(items[0].children.len(), 2);
    let mut ov = MenuOverlay::new(
        items[0].children.clone(),
        2,
        1,
        (80, 25),
        true,
        true,
        FrameStyle::Light,
    );
    let mut g = canvas_grid(80, 25);
    ov.paint(&mut g);
    assert!(g.text().contains("Open") && g.text().contains("Save"));
    ov.key(VirtualKey::RIGHT, ShiftState::empty(), None);
    assert_eq!(
        ov.switch,
        Some(1),
        "Right moves on to the next menu of the bar"
    );
}

#[test]
fn without_a_terminal_the_widgetset_asks_for_the_text_one() {
    // The test process is not on a terminal: `new` says so.
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        assert!(TuiWidgetset::new().is_err());
    }
}

/// The cell of `text` on the screen.
pub(super) fn cell_of(r: &Rig, text: &str) -> Cell {
    let (c, row) =
        r.h.find(text)
            .unwrap_or_else(|| panic!("{text:?} on the screen:\n{}", r.h.screen()));
    r.h.cell(c, row).unwrap()
}

pub(super) fn env_of(
    pairs: &'static [(&'static str, &'static str)],
) -> impl Fn(&str) -> Option<String> {
    move |k: &str| {
        pairs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    }
}

/// The OSC 8 targets in a stream, in order.
pub(super) fn links_in(bytes: &[u8]) -> Vec<String> {
    let s = String::from_utf8_lossy(bytes).to_string();
    s.split("\x1b]8;;")
        .skip(1)
        .map(|r| r.split("\x1b\\").next().unwrap_or("").to_string())
        .collect()
}

#[test]
fn radio_buttons_have_their_own_glyphs() {
    let mut r = rig(80, 25, false);
    let a = add::<RadioButton>(&mut r.app, r.form, "RA", Rect::bounds(300, 112, 160, 24));
    r.app
        .get_mut::<RadioButton>(a)
        .unwrap()
        .set_caption("Radio A");
    let b = add::<RadioButton>(&mut r.app, r.form, "RB", Rect::bounds(300, 136, 160, 24));
    r.app
        .get_mut::<RadioButton>(b)
        .unwrap()
        .set_caption("Radio B");
    r.app.get_mut::<RadioButton>(b).unwrap().set_checked(true);
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains("\u{25cb} Radio A") && s.contains("\u{25c9} Radio B"),
        "{s}"
    );
    assert!(s.contains("\u{2610} Remember"), "a check box keeps its own");
}

#[test]
fn pasted_paths_are_files_dropped_on_the_form() {
    let dir = std::env::temp_dir().join(format!("ccl-tui-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a one.txt"), dir.join("b.txt"));
    std::fs::write(&a, "x").unwrap();
    std::fs::write(&b, "y").unwrap();
    let (sa, sb) = (
        a.to_string_lossy().to_string(),
        b.to_string_lossy().to_string(),
    );
    assert_eq!(dropped_paths(&sa), vec![sa.clone()]);
    assert_eq!(
        dropped_paths(&format!("\"{sa}\" '{sb}'")),
        vec![sa.clone(), sb.clone()],
        "quoted, with a space in one name"
    );
    assert_eq!(
        dropped_paths(&format!("{sa}\n{sb}\n")),
        vec![sa.clone(), sb.clone()]
    );
    // `file:///C:/x` on Windows; `file:///tmp/x` (the path already starts with a slash) elsewhere.
    let slashed = sb.replace('\\', "/").replace(' ', "%20");
    let url = if slashed.starts_with('/') {
        format!("file://{slashed}")
    } else {
        format!("file:///{slashed}")
    };
    assert_eq!(dropped_paths(&url), vec![sb.clone()]);
    assert!(dropped_paths("just some text").is_empty());
    assert!(
        dropped_paths(&format!("{sa}\nno such file")).is_empty(),
        "every name must be a file"
    );
    // Through the widgetset: OnDropFiles.
    let mut r = rig(80, 25, false);
    let got = Rc::new(RefCell::new(Vec::<String>::new()));
    let g2 = got.clone();
    r.app
        .events
        .on_drop_files
        .set(move |_, args| g2.borrow_mut().extend(args.files.clone()));
    r.h.click(6, 1);
    r.settle();
    r.h.paste(&sa);
    r.settle();
    assert_eq!(*got.borrow(), vec![sa.clone()]);
    assert_eq!(
        r.app.get::<Edit>(r.edit).unwrap().text(),
        "",
        "and not typed"
    );
    r.h.paste("plain");
    r.settle();
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "plain");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_field_shows_no_cursor() {
    let mut r = rig(80, 25, false);
    r.h.click(6, 1);
    r.settle();
    assert_eq!(r.h.cursor().map(|c| c.shape), Some(CursorShape::Bar));
    r.app
        .get_dyn_mut(r.edit.id())
        .unwrap()
        .set_path("ReadOnly", crate::reflect::Value::Bool(true))
        .unwrap();
    r.app.pump(3);
    assert_eq!(
        r.h.cursor(),
        None,
        "the edit draws no caret when it cannot be typed into"
    );
}

#[test]
fn bars_are_gradients_in_true_color_and_more_controls_have_hover() {
    let mut g = canvas_grid(40, 2);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.truecolor = true;
        c.frame_rect(
            Rect::bounds(0, 0, 288, 24),
            Color::System(SystemColor::BtnShadow),
        );
        c.fill_rect(Rect::bounds(1, 1, 200, 22), Color::HIGHLIGHT);
    }
    assert!(
        g.at(20, 0).bg.lum() > g.at(0, 0).bg.lum(),
        "lighter toward the end"
    );
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("Remember").unwrap();
    let rest = r.h.cell(c + 2, row).unwrap().bg;
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    assert!(
        r.h.cell(c + 2, row).unwrap().bg.lum() > rest.lum(),
        "a check box lightens under the pointer"
    );
}

#[test]
fn the_horizontal_wheel_reaches_the_control() {
    let mut r = rig(80, 25, false);
    let got = Rc::new(StdCell::new(0));
    let g2 = got.clone();
    r.app
        .control_mut(r.list)
        .unwrap()
        .ctl_mut()
        .on_mouse_wheel_horz
        .set(move |_, _, a| g2.set(a.delta));
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.h.push(TermEvent::Mouse {
        kind: MouseKind::Wheel { dx: 1, dy: 0 },
        col: c as i32,
        row: row as i32,
        shift: ShiftState::empty(),
    });
    r.settle();
    assert_eq!(got.get(), 120);
}

/// The cell at the first occurrence of `glyph` in `row`.
pub(super) fn glyph_at(r: &Rig, glyph: char, row: usize) -> Option<(usize, Cell)> {
    (0..r.h.size().0).find_map(|c| r.h.cell(c, row).filter(|x| x.ch == glyph).map(|x| (c, x)))
}

/// A control of a registered class on the rig's form.
pub(super) fn make(
    r: &mut Rig,
    class: &str,
    b: Rect,
    props: &[(&str, crate::reflect::Value)],
) -> ComponentId {
    let comp = r.app.classes.construct(class).unwrap();
    let id = r.app.insert_boxed(comp, Some(r.form));
    r.app.set_parent(id, Some(r.form));
    r.app
        .control_mut(id)
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app.control_mut(id).unwrap().ctl_mut().set_bounds_rect(b);
    for (k, v) in props {
        r.app
            .get_dyn_mut(id)
            .unwrap()
            .set_path(k, v.clone())
            .unwrap();
    }
    id
}

/// A combo box with four items at (320, 120) on the rig's form.
pub(super) fn combo_rig() -> (Rig, ComponentId) {
    let mut r = rig(100, 30, false);
    let cb = make(&mut r, "ComboBox", Rect::bounds(320, 120, 152, 24), &[]);
    for s in ["Alpha", "Beta", "Gamma", "Delta"] {
        r.app.get_mut::<ComboBox>(cb).unwrap().items_mut().add(s);
    }
    r.app.pump(3);
    (r, cb)
}

pub(super) fn accent() -> Rgb {
    rgb_of(Color::System(SystemColor::Highlight))
}

pub(super) fn strings(items: &[&str]) -> crate::reflect::Value {
    crate::reflect::Value::List(items.iter().map(|s| s.to_string()).collect())
}

pub(super) fn box_mask_of(ch: char) -> u8 {
    super::canvas::box_mask(ch)
}

/// The background colors in the cells of `r` (columns `c0..c1`, rows `r0..r1`).
#[cfg(feature = "heatmap")]
pub(super) fn backgrounds(r: &Rig, (c0, r0, c1, r1): (usize, usize, usize, usize)) -> Vec<Rgb> {
    let mut out: Vec<Rgb> = Vec::new();
    for row in r0..r1 {
        for col in c0..c1 {
            if let Some(cell) = r.h.cell(col, row)
                && !out.contains(&cell.bg)
            {
                out.push(cell.bg);
            }
        }
    }
    out
}

#[test]
fn a_resize_while_a_message_box_is_open_keeps_it_open_xplat_02() {
    let mut r = rig(80, 25, false);
    r.h.resize(70, 22);
    r.h.key(VirtualKey::ESCAPE, ShiftState::empty());
    let answer = r.app.message_dlg(
        "Q",
        "Delete?",
        MsgDlgType::Confirmation,
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No),
    );
    assert_eq!(
        answer,
        ModalResult::No,
        "XPLAT-02: the resize did not answer Yes"
    );
}

#[test]
fn end_of_input_answers_cancel_not_yes_xplat_02() {
    let mut r = rig(80, 25, false);
    r.h.push(TermEvent::Quit);
    let answer = r.app.message_dlg(
        "Q",
        "Delete?",
        MsgDlgType::Confirmation,
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No),
    );
    assert_ne!(answer, ModalResult::Yes);
    assert_eq!(answer, ModalResult::No);
}

#[test]
fn a_relative_name_is_pasted_as_text_xplat_16() {
    assert!(dropped_paths("Cargo.toml").is_empty());
    assert!(dropped_paths("src").is_empty());
}

#[test]
fn a_percent_before_a_multibyte_character_does_not_panic_xplat_16() {
    assert!(dropped_paths("file:///tmp/50%a\u{e9}").is_empty());
}

/// WCAG contrast ratio of two colors.
pub(super) fn contrast(a: Rgb, b: Rgb) -> f64 {
    let l = |c: Rgb| {
        let f = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
    };
    let (x, y) = (l(a), l(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// What the 256-color palette shows for `c`.
pub(super) fn on_256(c: Rgb) -> Rgb {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match nearest256(c) as usize {
        n @ 16..=231 => Rgb(
            LEVELS[(n - 16) / 36],
            LEVELS[(n - 16) / 6 % 6],
            LEVELS[(n - 16) % 6],
        ),
        n => Rgb(
            8 + 10 * (n - 232) as u8,
            8 + 10 * (n - 232) as u8,
            8 + 10 * (n - 232) as u8,
        ),
    }
}
