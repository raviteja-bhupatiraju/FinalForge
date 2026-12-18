//! The look of the standard controls (stdskin.rs, ui.rs): groups, grids, windows, message boxes, ellipses.

use super::cell::*;
use super::tests::*;
use super::ui::{self, MessageBox, Overlay, parse_items};
use super::*;
use crate::menus::MenuEntry;
use crate::prelude::*;

#[test]
fn a_spin_edit_in_one_row_has_its_arrows_side_by_side() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "SpinEdit",
        Rect::bounds(320, 24, 96, 24),
        &[("Value", Value::Int(42))],
    );
    r.app.pump(3);
    assert!(
        r.h.row(1).contains("42") && r.h.row(1).contains("▴▾"),
        "both arrows are on the row:\n{}",
        r.h.screen()
    );
}

#[test]
fn the_items_of_a_group_keep_a_row_each_inside_the_frame() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    // 120 pixels: five rows, a caption row and four more; the three items must not share the height unevenly.
    make(
        &mut r,
        "RadioGroup",
        Rect::bounds(320, 96, 200, 120),
        &[
            ("Caption", Value::Str("Pick".into())),
            ("Items", strings(&["One", "Two", "Three"])),
        ],
    );
    make(
        &mut r,
        "CheckGroup",
        Rect::bounds(540, 96, 100, 120),
        &[
            ("Caption", Value::Str("Tick".into())),
            ("Items", strings(&["Aa", "Bb", "Cc"])),
        ],
    );
    r.app.pump(3);
    let rows: Vec<usize> = ["One", "Two", "Three"]
        .iter()
        .map(|t| {
            r.h.find(t)
                .unwrap_or_else(|| panic!("{t}:\n{}", r.h.screen()))
                .1
        })
        .collect();
    assert_eq!(rows[1], rows[0] + 1, "{rows:?}\n{}", r.h.screen());
    assert_eq!(rows[2], rows[1] + 1, "{rows:?}");
    let below: String = r.h.row(rows[2] + 1);
    assert!(
        below.contains('└') || below.contains('╰'),
        "the frame closes under the last item:\n{}",
        r.h.screen()
    );
    let boxes: Vec<usize> = ["Aa", "Bb", "Cc"]
        .iter()
        .map(|t| r.h.find(t).unwrap().1)
        .collect();
    assert_eq!(
        (boxes[1], boxes[2]),
        (boxes[0] + 1, boxes[0] + 2),
        "{boxes:?}"
    );
}

#[test]
fn check_marks_and_tree_expanders_are_glyphs() {
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "CheckListBox",
        Rect::bounds(320, 24, 200, 96),
        &[("Items", strings(&["Alpha", "Beta"]))],
    );
    let tree = make(&mut r, "TreeView", Rect::bounds(320, 160, 200, 120), &[]);
    {
        let t = r.app.get_mut::<TreeView>(tree).unwrap();
        let root = t.items_mut().add(None, "Root");
        t.items_mut().add(Some(root), "Child");
        t.full_expand();
    }
    let shut = make(&mut r, "TreeView", Rect::bounds(560, 160, 200, 120), &[]);
    {
        let t = r.app.get_mut::<TreeView>(shut).unwrap();
        let root = t.items_mut().add(None, "Closed");
        t.items_mut().add(Some(root), "Inner");
    }
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains('☐') && !s.contains("[ ]"),
        "a check mark is a glyph:\n{s}"
    );
    assert!(
        s.contains('▾') && s.contains('▸'),
        "an open and a closed node:\n{s}"
    );
    assert!(!s.contains('#'), "no `#` for a scroll thumb:\n{s}");
    let (c, row) = r.h.find("Alpha").unwrap();
    assert_eq!(
        r.h.cell(c - 3, row).unwrap().ch,
        '☐',
        "the mark is one cell, with the label after it"
    );
}

#[test]
fn the_focused_list_has_an_accent_frame_and_the_others_a_quiet_one() {
    let mut r = rig(80, 25, false);
    let corner = |r: &Rig| {
        (0..25)
            .find_map(|row| glyph_at(r, '┌', row).filter(|(c, _)| *c < 10 && row > 3))
            .expect("the list's frame")
            .1
    };
    r.h.click_text("Item 3");
    r.settle();
    assert_eq!(r.app.focused(), Some(r.list.id()));
    let focused = corner(&r);
    assert_eq!(
        focused.fg,
        accent(),
        "the frame of the list that has the focus"
    );
    r.h.click(6, 1);
    r.settle();
    assert_eq!(r.app.focused(), Some(r.edit.id()));
    let quiet = corner(&r);
    assert_ne!(quiet.fg, accent(), "quiet without it");
    assert!(
        quiet.fg.lum() < 250 && quiet.fg != Rgb(0, 0, 0),
        "but there: {quiet:?}"
    );
}

#[test]
fn a_field_with_the_focus_has_an_accent_bar() {
    let mut r = rig(80, 25, false);
    r.h.click_text("Item 3");
    r.settle();
    let (ec, er) = (2, 1);
    assert_ne!(
        r.h.cell(ec, er).unwrap().ch,
        '▎',
        "no bar without the focus"
    );
    r.h.click(6, 1);
    r.settle();
    let bar = r.h.cell(ec, er).unwrap();
    assert_eq!(
        (bar.ch, bar.fg),
        ('▎', accent()),
        "the bar on the first cell of the field"
    );
}

#[test]
fn a_list_that_scrolls_has_a_thumb_on_its_frame() {
    let mut r = rig(80, 25, false);
    let thumb_rows = |r: &Rig| -> Vec<usize> {
        (0..25)
            .filter(|row| r.h.cell(34, *row).is_some_and(|c| c.ch == '┃'))
            .collect()
    };
    let first = thumb_rows(&r);
    assert!(
        !first.is_empty() && first.len() < 8,
        "a thumb shorter than the list: {first:?}\n{}",
        r.h.screen()
    );
    assert!(first[0] <= 6, "at the top: {first:?}");
    r.h.wheel(10, 8, -20);
    r.settle();
    let moved = thumb_rows(&r);
    assert!(
        moved[0] > first[0],
        "the thumb follows the list: {first:?} -> {moved:?}"
    );
}

#[test]
fn a_button_taller_than_a_row_is_a_face_not_a_frame() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "Button",
        Rect::bounds(320, 24, 112, 72),
        &[("Caption", Value::Str("Tall".into()))],
    );
    r.app.pump(3);
    let (c, row) = r.h.find("Tall").unwrap();
    let face = r.h.cell(c, row).unwrap().bg;
    for rr in 1..4 {
        for cc in 40..54 {
            let x = r.h.cell(cc, rr).unwrap();
            assert!(
                box_mask_of(x.ch) == 0,
                "no frame glyph at {cc},{rr}: {x:?}\n{}",
                r.h.screen()
            );
            assert_eq!(x.bg, face, "one face at {cc},{rr}");
        }
    }
}

#[test]
fn a_grid_has_a_band_for_its_fixed_cells_and_rules_between_columns() {
    let mut r = rig(80, 25, false);
    let g = make(
        &mut r,
        "StringGrid",
        Rect::bounds(320, 24, 384, 168),
        &[
            ("DefaultRowHeight", crate::reflect::Value::Int(24)),
            ("DefaultColWidth", crate::reflect::Value::Int(96)),
        ],
    );
    {
        let sg = r.app.get_mut::<StringGrid>(g).unwrap();
        sg.set_col_count(3);
        sg.set_row_count(4);
        for row in 0..4 {
            for col in 0..3 {
                sg.set_cell(
                    col,
                    row,
                    if row == 0 {
                        format!("H{col}")
                    } else {
                        format!("v{row}{col}")
                    },
                );
            }
        }
    }
    r.app.pump(3);
    let head = cell_of(&r, "H1");
    let body = cell_of(&r, "v21");
    assert!(
        head.attrs & cell::attr::BOLD != 0,
        "the header is bold: {head:?}"
    );
    assert_ne!(head.bg, body.bg, "on a band of its own");
    let rules = (0..25)
        .filter(|row| {
            (40..82).any(|c| {
                r.h.cell(c, *row)
                    .is_some_and(|x| x.ch == '│' && x.fg != Rgb(0, 0, 0))
            })
        })
        .count();
    assert!(
        rules >= 3,
        "rules between the columns on the rows of the grid: {rules}\n{}",
        r.h.screen()
    );
}

#[test]
fn a_page_of_a_page_control_is_framed_under_its_tabs() {
    let mut r = rig(80, 25, false);
    let pc = make(&mut r, "PageControl", Rect::bounds(320, 192, 240, 120), &[]);
    for s in ["First", "Second"] {
        let sheet = r.app.create_control::<TabSheet>(Some(r.form), pc);
        r.app.get_mut::<TabSheet>(sheet).unwrap().set_caption(s);
    }
    r.app.pump(3);
    let (_, tab_row) = r.h.find("First").unwrap();
    let below = r.h.row(tab_row + 1);
    assert!(
        below.contains('┌') && below.contains('┐'),
        "the page has a frame under the tabs:\n{}",
        r.h.screen()
    );
}

#[test]
fn a_tool_button_is_lifted_under_the_pointer() {
    let mut r = rig(80, 25, false);
    let tb = make(&mut r, "ToolBar", Rect::bounds(320, 24, 300, 24), &[]);
    r.app
        .get_mut::<crate::comctrls::ToolBar>(tb)
        .unwrap()
        .button_width = 64;
    for cap in ["New", "Open"] {
        let b = r
            .app
            .create_control::<crate::comctrls::ToolButton>(Some(r.form), tb);
        r.app
            .get_mut::<crate::comctrls::ToolButton>(b)
            .unwrap()
            .ctl_mut()
            .set_caption(cap);
    }
    r.app.pump(3);
    let (c, row) = r.h.find("Open").unwrap();
    let rest = r.h.cell(c, row).unwrap().bg;
    let (nc, _) = r.h.find("New").unwrap();
    assert_ne!(
        rest,
        rgb_of(Color::BTN_FACE),
        "the bar is a band of its own"
    );
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        rest,
        "the button under the pointer"
    );
    assert_eq!(r.h.cell(nc, row).unwrap().bg, rest, "and not the other one");
}

#[test]
fn tool_buttons_with_an_icon_name_show_a_one_cell_symbol() {
    let mut r = rig(80, 25, false);
    let tb = make(&mut r, "ToolBar", Rect::bounds(320, 24, 300, 24), &[]);
    for (cap, icon) in [
        ("Run", "play"),
        ("Unknown", "no-such-icon"),
        ("Del", "trash"),
    ] {
        let b = r
            .app
            .create_control::<crate::comctrls::ToolButton>(Some(r.form), tb);
        let b = r.app.get_mut::<crate::comctrls::ToolButton>(b).unwrap();
        b.ctl_mut().set_caption(cap);
        b.set_icon_name(icon);
    }
    r.app.pump(3);
    let screen = r.h.screen();
    assert!(screen.contains('►') && screen.contains('▒'), "{screen}");
    assert!(screen.contains("Unknown"), "no symbol: the caption stays");
    assert!(
        !screen.contains("Run") && !screen.contains("Del"),
        "{screen}"
    );
}

#[test]
fn windows_and_message_boxes_have_a_titled_frame_and_button_faces() {
    let mut mb = MessageBox::new(
        "Question",
        "Really?",
        MsgDlgType::Confirmation,
        vec![MsgDlgBtn::Yes, MsgDlgBtn::No],
        Some(MsgDlgBtn::Yes),
        (60, 20),
        FrameStyle::Rounded,
    );
    let mut g = Grid::new(60, 20, Cell::blank(Rgb(230, 230, 230), Rgb(32, 32, 32)));
    mb.paint(&mut g);
    let text = g.text();
    let title_row = text.lines().position(|l| l.contains("Question")).unwrap();
    let line = g.row_text(title_row);
    assert!(
        line.contains('╭') && line.contains('─') && line.contains('╮'),
        "the title is on the top edge of the frame: {line:?}"
    );
    let (c, _) = (0..60)
        .map(|c| (c, g.at(c, title_row)))
        .find(|(_, x)| x.ch == '╭')
        .unwrap();
    assert_eq!(g.at(c, title_row).fg, accent(), "in the accent");
    let btn_row = text.lines().position(|l| l.contains("Yes")).unwrap();
    let yes = (0..60).find(|c| g.at(*c, btn_row).ch == 'Y').unwrap();
    assert_eq!(
        g.at(yes, btn_row).bg,
        accent(),
        "the chosen button is the accent"
    );
    let bracket = g.at(yes - 2, btn_row);
    assert_eq!(
        (bracket.ch, bracket.fg),
        ('[', bracket.bg),
        "the brackets are in the face's color: they show on a terminal without colors only"
    );
    let no = (0..60).find(|c| g.at(*c, btn_row).ch == 'N').unwrap();
    assert_ne!(g.at(no, btn_row).bg, accent(), "the other is a quiet face");
}

#[test]
fn a_shadow_is_lighter_on_a_light_surface() {
    let mut dark = Grid::new(20, 10, Cell::blank(Rgb(230, 230, 230), Rgb(32, 32, 32)));
    let mut light = Grid::new(20, 10, Cell::blank(Rgb(20, 20, 20), Rgb(240, 240, 240)));
    ui::shadow(&mut dark, 2, 2, 8, 4);
    ui::shadow(&mut light, 2, 2, 8, 4);
    let (d, l) = (dark.at(10, 3).bg, light.at(10, 3).bg);
    assert_eq!(d, Rgb(32, 32, 32).dim(0.45));
    assert!(
        l.lum() > 150,
        "a light surface stays light under a shadow: {l:?}"
    );
}

#[test]
fn a_group_box_is_a_complete_frame_at_any_size() {
    use crate::reflect::Value;
    for (w, h) in [
        (200, 100),
        (203, 97),
        (240, 72),
        (161, 96),
        (320, 144),
        (96, 72),
    ] {
        let mut r = rig(100, 30, false);
        make(
            &mut r,
            "GroupBox",
            Rect::bounds(320, 24, w, h),
            &[("Caption", Value::Str("Group".into()))],
        );
        r.app.pump(3);
        let (c0, r0, c1, r1) = super::canvas::snap_cells(Rect::bounds(320, 24, w, h));
        let s = r.h.screen();
        let ch = |c: i32, row: i32| r.h.cell(c as usize, row as usize).map_or(' ', |x| x.ch);
        let top = r0;
        let lines = "─│┌┐└┘╭╮╰╯├┤┬┴┼";
        for c in c0 + 1..c1 - 1 {
            if c > c0 + 9 || r0 != top {
                continue;
            }
        }
        let bottom = r1 - 1;
        for c in c0..c1 {
            assert!(
                lines.contains(ch(c, bottom)),
                "{w}x{h}: bottom edge missing at col {c}:\n{s}"
            );
        }
        for row in r0 + 1..r1 - 1 {
            assert!(
                lines.contains(ch(c0, row)) && lines.contains(ch(c1 - 1, row)),
                "{w}x{h}: side missing at row {row}:\n{s}"
            );
        }
        for c in (c0..c1).filter(|c| *c < c0 + 1 || *c > c0 + 9) {
            assert!(
                lines.contains(ch(c, top)),
                "{w}x{h}: top edge missing at col {c}:\n{s}"
            );
        }
        assert!(s.contains(" Group "), "caption in the top edge:\n{s}");
    }
}

#[test]
fn button_and_list_text_that_does_not_fit_ends_in_an_ellipsis() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "Button",
        Rect::bounds(320, 24, 96, 24),
        &[("Caption", Value::Str("A very long caption here".into()))],
    );
    let narrow = make(
        &mut r,
        "ListBox",
        Rect::bounds(440, 24, 160, 96),
        &[(
            "Items",
            strings(&["Short", "An item that is far too long for the box"]),
        )],
    );
    make(&mut r, "ListBox", Rect::bounds(440, 144, 160, 96), &[]);
    r.app.pump(3);
    let _ = narrow;
    assert!(
        r.h.row(1).contains("A very lo…"),
        "a button's caption:\n{}",
        r.h.screen()
    );
    let (c, row) = r.h.find("An item").unwrap();
    assert!(r.h.row(row).contains('…'), "a list row:\n{}", r.h.screen());
    let edge = (c..80)
        .find(|x| r.h.cell(*x, row).is_some_and(|k| k.ch == '…'))
        .unwrap();
    assert!(
        r.h.cell(edge + 1, row).unwrap().ch == '│' || r.h.cell(edge + 1, row).unwrap().ch == ' ',
        "the frame is back after the ellipsis"
    );
    assert!(
        r.h.screen().contains("No items"),
        "an empty list:\n{}",
        r.h.screen()
    );
}

#[test]
fn an_empty_draw_grid_has_column_rules_and_a_plain_body() {
    let mut r = rig(80, 25, false);
    let g = make(
        &mut r,
        "DrawGrid",
        Rect::bounds(320, 24, 320, 144),
        &[
            ("DefaultRowHeight", crate::reflect::Value::Int(24)),
            ("DefaultColWidth", crate::reflect::Value::Int(64)),
            ("ColCount", crate::reflect::Value::Int(4)),
            ("RowCount", crate::reflect::Value::Int(5)),
        ],
    );
    let _ = g;
    r.app.pump(3);
    let body = r.h.cell(60, 4).unwrap().bg;
    assert_eq!(body, rgb_of(Color::WINDOW), "the body is the window color");
    let rules = (0..25)
        .filter(|row| {
            (40..70).any(|c| {
                r.h.cell(c, *row)
                    .is_some_and(|x| x.ch == '│' && x.fg != Rgb(0, 0, 0))
            })
        })
        .count();
    assert!(
        rules >= 3,
        "rules between the columns: {rules}\n{}",
        r.h.screen()
    );
    let inner: Vec<Rgb> = (3..7)
        .flat_map(|row| (50..78).map(move |c| (c, row)))
        .filter_map(|(c, row)| r.h.cell(c, row).map(|x| x.bg))
        .collect();
    assert!(
        inner.iter().all(|b| *b == body),
        "no stray fills in the body of the grid"
    );
}

#[test]
fn cell_rect_is_exact_on_terminal() {
    let (mut ws, h) = TuiWidgetset::headless(100, 30);
    ws.set_theme(super::Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 800, 720);
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_border_style(FormBorderStyle::None);
    let panel = app.create_named::<Panel>(Some(me), "Cells");
    app.set_parent(panel.id(), Some(me));
    {
        let p = app.get_mut::<Panel>(panel).unwrap();
        p.set_bevel_outer(BevelKind::None);
        p.set_caption("");
        p.ctl.set_color(Color::Rgb(200, 0, 0));
    }
    crate::controls::set_cell_bounds(&mut app, panel.id(), 2, 3, 10, 4);
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    for row in 0..30 {
        for col in 0..100 {
            let inside = (2..12).contains(&col) && (3..7).contains(&row);
            let red = h.cell(col, row).unwrap().bg == Rgb(200, 0, 0);
            assert_eq!(red, inside, "cell ({col}, {row})");
        }
    }
}

#[test]
fn a_popup_items_tabbed_shortcut_goes_to_the_shortcut_column() {
    let mut app = App::new(Box::new(TuiWidgetset::headless(40, 10).0));
    let id = app.create_form::<Form>().id();
    let entries = [MenuEntry {
        id,
        caption: "Cut\tCtrl+X".into(),
        shortcut: String::new(),
        enabled: true,
        checked: false,
        separator: false,
        depth: 0,
        has_children: false,
        path: String::new(),
    }];
    let items = parse_items(&app, &entries, &mut 0, 0);
    assert_eq!(
        (items[0].label.as_str(), items[0].shortcut.as_str()),
        ("Cut", "Ctrl+X")
    );
}

#[test]
fn a_form_fit_to_the_grid_widens_captions_and_moves_what_follows() {
    let (ws, _h) = TuiWidgetset::headless(160, 48);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(480, 200);
    let label = add::<Label>(&mut app, me, "L", Rect::bounds(8, 8, 40, 24));
    app.get_mut::<Label>(label)
        .unwrap()
        .set_caption("Direction:");
    let edit = add::<Edit>(&mut app, me, "E", Rect::bounds(52, 8, 120, 24));
    let button = add::<Button>(&mut app, me, "B", Rect::bounds(8, 64, 40, 28));
    app.get_mut::<Button>(button)
        .unwrap()
        .set_caption("Restore Selected");
    let below = add::<Edit>(&mut app, me, "F", Rect::bounds(8, 120, 120, 24));
    crate::cellfit::fit_form(&mut app, me, super::CELL);
    let (l, e) = (
        app.control(label).unwrap().ctl().bounds(),
        app.control(edit).unwrap().ctl().bounds(),
    );
    assert!(
        l.width() >= 10 * 8,
        "the label shows its whole caption: {l:?}"
    );
    assert!(
        e.left >= l.right,
        "the text box moved clear of it: {l:?} {e:?}"
    );
    assert!(
        app.control(button).unwrap().ctl().width() >= 16 * 8 + 16,
        "the button shows its caption"
    );
    assert_eq!(
        app.control(below).unwrap().ctl().bounds(),
        Rect::bounds(8, 120, 120, 24),
        "nothing else moved"
    );
}
