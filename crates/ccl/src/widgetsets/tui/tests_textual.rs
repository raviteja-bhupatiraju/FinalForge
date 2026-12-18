//! The Textual theme (`theme.rs`, `skin_textual.rs`): its palette and forms, and that the controls behave as they do
//! under the classic one.

use std::cell::Cell as StdCell;
use std::rc::Rc;

use super::cell::*;
use super::theme::{Theme, Tx};
use super::*;
use crate::prelude::*;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    bounds: Rect,
) -> Handle<T> {
    let h = app.create::<T>(Some(parent));
    app.set_parent(h.id(), Some(parent));
    app.control_mut(h)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(bounds);
    h
}

struct Rig {
    app: App,
    h: HeadlessHandle,
    edit: Handle<Edit>,
    clicks: Rc<StdCell<u32>>,
    opened: Rc<StdCell<u32>>,
}

/// A dark form with an edit, a button and a list, and a menu whose item has a shortcut, in the Textual look.
fn rig(cols: usize, rows: usize) -> Rig {
    rig_in(Theme::Textual, cols, rows)
}

fn rig_in(theme: Theme, cols: usize, rows: usize) -> Rig {
    let (mut ws, h) = TuiWidgetset::headless(cols, rows);
    ws.set_theme(theme);
    let mut app = App::new(Box::new(ws));
    {
        use crate::styles::{StyleManager, builtin_dark};
        if !StyleManager::is_registered("System Dark") {
            StyleManager::register_style(builtin_dark());
        }
        StyleManager::set_style(&mut app, "System Dark");
    }
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Rig");
    let edit = add::<Edit>(&mut app, me, Rect::bounds(16, 24, 200, 24));
    let button = add::<Button>(&mut app, me, Rect::bounds(16, 72, 96, 24));
    app.get_mut::<Button>(button).unwrap().set_caption("Go");
    let list = add::<ListBox>(&mut app, me, Rect::bounds(16, 120, 240, 144));
    for i in 0..30 {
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
    let m = app.create::<MainMenu>(Some(me));
    let file = app.create_menu_item(Some(me), m.id(), "&File");
    let open = app.create_menu_item(Some(me), file.id(), "&Open...");
    app.get_mut::<MenuItem>(open)
        .unwrap()
        .set_shortcut(ShortCut::parse("Ctrl+O").unwrap());
    let opened = Rc::new(StdCell::new(0));
    let o2 = opened.clone();
    app.get_mut::<MenuItem>(open)
        .unwrap()
        .on_click
        .set(move |_, _, _| o2.set(o2.get() + 1));
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_menu(Some(m.id()));
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    let mut r = Rig {
        app,
        h,
        edit,
        clicks,
        opened,
    };
    r.settle();
    r
}

impl Rig {
    fn settle(&mut self) {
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
fn the_theme_is_parsed_from_its_name() {
    assert_eq!(Theme::parse("Textual"), Some(Theme::Textual));
    assert_eq!(Theme::parse(" classic "), Some(Theme::Classic));
    assert_eq!(Theme::parse("fancy"), None);
    assert_eq!(Theme::default(), Theme::Textual);
}

#[test]
fn the_screen_is_textual_dark() {
    let r = rig(80, 25);
    let t = Tx::new(true, 0);
    // The form is the background, the menu bar the panel with the caption centered in it, the footer the panel.
    let (c, row) = r.h.find("Item 0").unwrap();
    assert_eq!(r.h.cell(70, 10).unwrap().bg, t.bg, "the screen");
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        t.surface,
        "a list is the surface"
    );
    assert_eq!(r.h.cell(0, 0).unwrap().bg, t.panel, "the menu bar");
    assert!(
        r.h.row(0).contains("Rig"),
        "the caption is in the bar: {:?}",
        r.h.row(0)
    );
    let footer = r.h.row(24);
    assert!(
        footer.contains("^O Open") && footer.contains("F10 Menu") && footer.contains("^Q Quit"),
        "the footer's key hints: {footer:?}"
    );
    let (k, _) = r.h.find("^Q").unwrap();
    assert_eq!(r.h.cell(k, 24).unwrap().fg, t.accent, "a key in the accent");
    // The client area starts below the bar and ends above the footer.
    assert_eq!(
        r.app
            .control(r.app.main_form().unwrap())
            .unwrap()
            .ctl()
            .height(),
        23 * CELL.cy
    );
}

#[test]
fn a_button_is_a_solid_block_lifted_under_the_pointer() {
    let mut r = rig(80, 25);
    let t = Tx::new(true, 0);
    let (c, row) = r.h.find("Go").unwrap();
    let cell = r.h.cell(c, row).unwrap();
    assert_eq!(cell.bg, t.panel, "a default button is the panel color");
    assert!(cell.attrs & attr::BOLD != 0, "its caption is bold");
    // The whole button is its face (no brackets, no frame).
    assert_eq!(r.h.cell(2, row).unwrap().bg, t.panel);
    assert_eq!(r.h.cell(2, row).unwrap().ch, ' ');
    r.h.take_ansi();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    let lifted = r.h.cell(c, row).unwrap().bg;
    assert!(lifted.lum() > t.panel.lum(), "hover lightens: {lifted:?}");
    let sent = r.h.take_ansi();
    assert!(
        sent.len() < 600,
        "a hover writes the button's cells only: {} bytes",
        sent.len()
    );
    // And it is still a button: a click fires.
    r.h.click(c as i32, row as i32);
    r.settle();
    assert_eq!(r.clicks.get(), 1);
}

#[test]
fn a_field_has_thin_edges_that_take_the_primary_color_with_the_focus() {
    let mut r = rig(80, 25);
    let t = Tx::new(true, 0);
    // The focus goes to the list first.
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.click(c as i32, row as i32);
    r.settle();
    assert_ne!(r.app.focused(), Some(r.edit.id()));
    // The edit is cells 2..27 on row 2 (row 1 of the client, under the bar).
    let left = r.h.cell(2, 2).unwrap();
    assert_eq!(left.ch, '▊', "the left edge: {left:?}");
    assert_ne!(left.bg, t.primary, "quiet without the focus");
    r.h.click(10, 2);
    r.settle();
    assert_eq!(r.app.focused(), Some(r.edit.id()));
    assert_eq!(
        r.h.cell(2, 2).unwrap().bg,
        t.primary,
        "the primary color with the focus"
    );
    let right = r.h.cell(26, 2).unwrap();
    assert_eq!((right.ch, right.fg), ('▎', t.primary));
    r.h.type_text("abc");
    r.settle();
    assert_eq!(r.app.get::<Edit>(r.edit).unwrap().text(), "abc");
}

#[test]
fn a_scrolling_list_has_its_thumb_in_its_edge() {
    let r = rig(80, 25);
    let (c, row) = r.h.find("Item 0").unwrap();
    // The list's right edge: a thin line, and the thumb a half cell wide at its top.
    let edge_col = (2..80)
        .find(|x| {
            r.h.cell(*x, row)
                .is_some_and(|k| matches!(k.ch, '▌' | '▘' | '▖'))
        })
        .expect("a thumb");
    assert!(edge_col > c);
    assert!(
        (row + 1..row + 4).any(|y| r.h.cell(edge_col, y).is_some_and(|k| k.ch == '▎')),
        "the rest of the edge is the line"
    );
}

#[test]
fn the_footer_runs_its_hints() {
    let mut r = rig(80, 25);
    let (k, _) = r.h.find("^O").unwrap();
    r.h.click(k as i32, 24);
    r.settle();
    assert_eq!(r.opened.get(), 1, "a hint clicks its menu item");
}

#[test]
fn a_textual_frame_at_sixteen_colors_keeps_the_panels_apart() {
    let (mut ws, h) = TuiWidgetset::headless(60, 16);
    ws.set_theme(Theme::Textual);
    ws.set_color_depth(ColorDepth::Ansi16);
    let mut app = App::new(Box::new(ws));
    {
        use crate::styles::{StyleManager, builtin_dark};
        if !StyleManager::is_registered("System Dark") {
            StyleManager::register_style(builtin_dark());
        }
        StyleManager::set_style(&mut app, "System Dark");
    }
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().set_caption("Sixteen");
    let b = add::<Button>(&mut app, me, Rect::bounds(16, 24, 96, 24));
    app.get_mut::<Button>(b).unwrap().set_caption("Go");
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(6);
    let (_, row) = h.find("Go").unwrap();
    // (The button's first cell: its caption is reversed, it has the focus.)
    let face = h.cell(2, row).unwrap().bg;
    let screen = h.cell(50, 10).unwrap().bg;
    assert_ne!(face, screen, "a button stands out from the screen");
    assert_eq!(screen, Rgb(0, 0, 0));
    assert_eq!(
        h.cell(0, 0).unwrap().bg,
        face,
        "the header is the panel too:\n{}",
        h.color_map()
    );
}

/// The text of a label, an edit, a combo box or a toggle is on the middle row of its box at every height, in both skins.
#[test]
fn control_text_is_on_the_middle_row_at_every_height() {
    use crate::reflect::Value;
    let mut bad = vec![];
    for theme in [Theme::Textual, Theme::Classic] {
        for rows in 1..=5 {
            for (class, prop) in [
                ("Button", "Caption"),
                ("BitBtn", "Caption"),
                ("SpeedButton", "Caption"),
                ("Label", "Caption"),
                ("StaticText", "Caption"),
                ("CheckBox", "Caption"),
                ("RadioButton", "Caption"),
                ("ToggleBox", "Caption"),
                ("Edit", "Text"),
                ("ComboBox", "Text"),
            ] {
                let mut r = rig_in(theme, 80, 25);
                let form = r.app.main_form().unwrap();
                let comp = r.app.classes.construct(class).unwrap();
                let id = r.app.insert_boxed(comp, Some(form));
                r.app.set_parent(id, Some(form));
                let c = r.app.control_mut(id).unwrap().ctl_mut();
                c.set_align(Align::None);
                c.set_bounds_rect(Rect::bounds(320, 96, 112, rows * 24));
                let d = r.app.get_dyn_mut(id).unwrap();
                d.set_path(prop, Value::Str("Mid".into())).unwrap();
                let _ = d.set_path("AutoSize", Value::Bool(false));
                r.app.pump(3);
                let Some((_, row)) = r.h.find("Mid") else {
                    bad.push(format!("{theme:?} {class} {rows}: none"));
                    continue;
                };
                let at = row as i32 - 5;
                let buttons = ["Button", "BitBtn", "SpeedButton"].contains(&class);
                if (buttons && at != rows / 2) || (at != rows / 2 && at != (rows - 1) / 2) {
                    bad.push(format!("{theme:?} {class} {rows} rows: text on row {at}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// An auto-sized control (a label, a check box) designed 15 pixels high, in a panel not on the cell grid, stays on the row
/// its designed box snaps to, the row of the edit beside it (it grows about its middle).
#[test]
fn control_text_is_on_the_snapped_row_of_a_box_in_an_offset_panel() {
    use crate::reflect::Value;
    let mut bad = vec![];
    for (class, prop) in [
        ("Label", "Caption"),
        ("StaticText", "Caption"),
        ("CheckBox", "Caption"),
        ("Edit", "Text"),
        ("ComboBox", "Text"),
    ] {
        for h in [15, 23, 25] {
            for dy in 0..24 {
                let mut r = rig(80, 25);
                let form = r.app.main_form().unwrap();
                let panel = r.app.classes.construct("Panel").unwrap();
                let panel = r.app.insert_boxed(panel, Some(form));
                r.app.set_parent(panel, Some(form));
                let c = r.app.control_mut(panel).unwrap().ctl_mut();
                c.set_align(Align::None);
                c.set_bounds_rect(Rect::bounds(300, 96 + dy, 300, 100));
                r.app
                    .get_dyn_mut(panel)
                    .unwrap()
                    .set_path("BevelOuter", Value::Str("bvNone".into()))
                    .unwrap();
                let comp = r.app.classes.construct(class).unwrap();
                let id = r.app.insert_boxed(comp, Some(panel));
                r.app.set_parent(id, Some(panel));
                let c = r.app.control_mut(id).unwrap().ctl_mut();
                c.set_align(Align::None);
                c.set_bounds_rect(Rect::bounds(20, 5, 112, h));
                let d = r.app.get_dyn_mut(id).unwrap();
                d.set_path(prop, Value::Str("Mid".into())).unwrap();
                r.app.pump(3);
                let want = super::snap_cells(Rect::bounds(320, 101 + dy, 112, h)).1;
                match r.h.find("Mid") {
                    Some((_, row)) if row as i32 == want + 1 => {}
                    got => bad.push(format!(
                        "{class} h{h} dy{dy}: want row {want} (+1 frame) got {got:?}"
                    )),
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} bad: {:#?}",
        bad.len(),
        &bad[..bad.len().min(25)]
    );
}

/// A navigator shows its buttons as characters, not as a few stray strokes.
#[test]
fn a_navigator_shows_its_buttons_as_glyphs() {
    let mut r = rig(80, 25);
    let form = r.app.main_form().unwrap();
    let comp = r.app.classes.construct("DBNavigator").unwrap();
    let id = r.app.insert_boxed(comp, Some(form));
    r.app.set_parent(id, Some(form));
    let c = r.app.control_mut(id).unwrap().ctl_mut();
    c.set_align(Align::None);
    c.set_bounds_rect(Rect::bounds(80, 96, 400, 24));
    r.app.pump(3);
    let screen = r.h.screen();
    for g in ["|<", ">|", "+", "✓"] {
        assert!(screen.contains(g), "{g} missing:\n{screen}");
    }
}

/// A DBRadioGroup shows a character for each radio button and a DBLookupComboBox a character for its arrow.
#[test]
fn database_radio_groups_and_lookup_combos_draw_characters() {
    use crate::reflect::Value;
    let mut r = rig(80, 25);
    let form = r.app.main_form().unwrap();
    let mut at = |class: &str, y: i32, h: i32| {
        let comp = r.app.classes.construct(class).unwrap();
        let id = r.app.insert_boxed(comp, Some(form));
        r.app.set_parent(id, Some(form));
        let c = r.app.control_mut(id).unwrap().ctl_mut();
        c.set_align(Align::None);
        c.set_bounds_rect(Rect::bounds(80, y, 240, h));
        id
    };
    let group = at("DBRadioGroup", 96, 96);
    at("DBLookupComboBox", 216, 24);
    r.app
        .get_dyn_mut(group)
        .unwrap()
        .set_path("Items", Value::List(vec!["One".into(), "Two".into()]))
        .unwrap();
    r.app.pump(3);
    let screen = r.h.screen();
    assert_eq!(
        screen.matches('○').count() + screen.matches('◉').count(),
        2,
        "{screen}"
    );
    assert!(screen.contains('▾'), "{screen}");
}

/// A column of tabs designed 30 pixels high has no blank row between its tabs.
#[test]
fn a_column_of_tabs_has_no_gaps() {
    use crate::reflect::Value;
    let mut r = rig(80, 25);
    let form = r.app.main_form().unwrap();
    let comp = r.app.classes.construct("PageControl").unwrap();
    let pages = r.app.insert_boxed(comp, Some(form));
    r.app.set_parent(pages, Some(form));
    r.app
        .control_mut(pages)
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app
        .control_mut(pages)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(40, 48, 480, 240));
    let d = r.app.get_dyn_mut(pages).unwrap();
    d.set_path("TabPosition", Value::Ident("tpLeft".into()))
        .unwrap();
    d.set_path("TabHeight", Value::Int(30)).unwrap();
    for name in ["Alpha", "Beta", "Gamma", "Delta"] {
        let sheet = r.app.classes.construct("TabSheet").unwrap();
        let id = r.app.insert_boxed(sheet, Some(pages));
        r.app.set_parent(id, Some(pages));
        r.app
            .get_dyn_mut(id)
            .unwrap()
            .set_path("Caption", Value::Str(name.into()))
            .unwrap();
    }
    r.app.pump(4);
    let rows: Vec<usize> = ["Alpha", "Beta", "Gam", "Del"]
        .iter()
        .map(|n| {
            r.h.find(n)
                .unwrap_or_else(|| panic!("{n}:\n{}", r.h.screen()))
                .1
        })
        .collect();
    assert_eq!(
        rows.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>(),
        [1, 1, 1],
        "{}",
        r.h.screen()
    );
}
