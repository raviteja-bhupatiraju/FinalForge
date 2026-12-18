//! The look of the common controls on cells: buttons, check boxes, lists, bars, tabs, menus and combo boxes,
//! hover and pressed forms.

use super::canvas::CellCanvas;
use super::cell::*;
use super::tests::*;
use super::ui::{self, MenuOverlay, Overlay, parse_items};
use super::*;
use crate::graphics::Canvas;
use crate::prelude::*;

#[test]
fn a_button_is_a_filled_face_with_its_accelerator_underlined() {
    let mut r = rig(80, 25, false);
    r.app
        .get_mut::<Button>(r.button)
        .unwrap()
        .set_caption("&Save");
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains("Save") && !s.contains("&Save") && !s.contains('['),
        "no ampersand, no brackets:\n{s}"
    );
    let (c, row) = r.h.find("Save").unwrap();
    assert_eq!(
        r.h.cell(c, row).unwrap().attrs & attr::UNDERLINE,
        attr::UNDERLINE,
        "the S is underlined"
    );
    assert_eq!(
        r.h.cell(c + 1, row).unwrap().attrs & attr::UNDERLINE,
        0,
        "and only the S"
    );
    let face = r.h.cell(c, row).unwrap().bg;
    let page = r.h.cell(70, 2).unwrap().bg;
    assert!(
        face.lum() < page.lum(),
        "the face is shaded against the form: {face:?} on {page:?}"
    );
    // The whole one-row button has the face, not only its caption.
    assert_eq!(r.h.cell(c - 2, row).unwrap().bg, face);
}

#[test]
fn a_button_follows_the_pointer_and_the_mouse_button() {
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("OK").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    let hot = r.h.cell(c, row).unwrap();
    assert!(
        hot.bg.lum() > rest.bg.lum(),
        "hover lightens: {rest:?} -> {hot:?}"
    );
    r.h.mouse_down(c as i32, row as i32);
    r.settle();
    let down = r.h.cell(c, row).unwrap();
    assert!(
        down.bg == Rgb(0, 120, 215).mix(Rgb(0, 0, 0), 0.20)
            && down.bg.lum() < 120
            && down.fg.lum() > 200,
        "pressed is the accent, a little darker: {down:?}"
    );
    r.h.mouse_up(c as i32, row as i32);
    r.settle();
    assert_eq!(r.clicks.get(), 1);
    r.h.mouse_move(70, 2);
    r.settle();
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        rest.bg.mix(rgb_of(Color::HIGHLIGHT), 0.30),
        "and back to rest, now focused"
    );
}

#[test]
fn disabled_text_is_dim_and_the_focused_button_is_bold() {
    let mut r = rig(80, 25, false);
    r.app
        .control_mut(r.button)
        .unwrap()
        .ctl_mut()
        .set_enabled(false);
    r.app.pump(3);
    assert_eq!(
        cell_of(&r, "OK").attrs & attr::DIM,
        attr::DIM,
        "gray text is dim"
    );
    r.app
        .control_mut(r.button)
        .unwrap()
        .ctl_mut()
        .set_enabled(true);
    r.h.key(VirtualKey::TAB, ShiftState::empty());
    r.settle();
    assert_eq!(r.app.focused(), Some(r.button.id()));
    let c = cell_of(&r, "OK");
    assert_eq!(
        c.attrs & attr::BOLD,
        attr::BOLD,
        "the focused button's caption is bold: {c:?}"
    );
    assert_eq!(c.attrs & attr::DIM, 0);
}

#[test]
fn a_focus_rectangle_inside_a_frame_tints_the_field_and_bolds_its_text() {
    let mut g = canvas_grid(20, 2);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.frame_3d(Rect::bounds(0, 0, 160, 24), true, 1);
        c.text_out(Point::new(16, 0), "plain", &Font::default(), Color::BLACK);
    }
    let rest = g.at(10, 0).bg;
    let mut g2 = canvas_grid(20, 2);
    {
        let mut c = CellCanvas::new(&mut g2, FrameStyle::Light);
        c.frame_3d(Rect::bounds(0, 0, 160, 24), true, 1);
        c.frame_rect(Rect::bounds(1, 1, 158, 22), Color::BTN_TEXT);
        c.text_out(Point::new(16, 0), "plain", &Font::default(), Color::BLACK);
    }
    assert_ne!(g2.at(10, 0).bg, rest, "tinted with the accent");
    assert_eq!(g2.at(2, 0).attrs & attr::BOLD, attr::BOLD);
    assert_eq!(g.at(2, 0).attrs & attr::BOLD, 0);
}

#[test]
fn a_dark_style_gives_a_dark_form_and_dark_chrome() {
    use crate::styles::{StyleManager, builtin_dark};
    let mut r = rig(80, 25, false);
    let light = cell_of(&r, "Item 0").bg;
    StyleManager::register_style(builtin_dark());
    StyleManager::set_style(&mut r.app, "System Dark");
    r.app.pump(3);
    let dark = cell_of(&r, "Item 0");
    assert!(
        light.lum() > 200 && dark.bg.lum() < 60 && dark.fg.lum() > 180,
        "{light:?} -> {dark:?}"
    );
    // The window frames follow too.
    let dlg = r.app.create_form::<Form>();
    r.app.form_mut(dlg).unwrap().set_caption("Dark window");
    r.app.form_mut(dlg).unwrap().ctl_mut().set_size(160, 48);
    r.app.show_form(dlg.id());
    r.app.pump(3);
    assert!(cell_of(&r, "Dark window").bg.lum() < 80);
}

#[test]
fn the_color_depth_and_the_frame_style_can_change_while_running() {
    let mut r = rig(80, 25, false);
    r.h.take_ansi();
    r.app
        .widgetset_as::<TuiWidgetset>()
        .unwrap()
        .set_color_depth(ColorDepth::Mono);
    r.app
        .widgetset_as::<TuiWidgetset>()
        .unwrap()
        .set_border(FrameStyle::Double);
    r.app.pump(3);
    let s = String::from_utf8_lossy(&r.h.take_ansi()).to_string();
    assert!(
        !s.contains("38;2;") && !s.contains("48;2;"),
        "no colors any more"
    );
    assert!(
        r.h.screen().contains('\u{2554}'),
        "double frames:\n{}",
        r.h.screen()
    );
}

#[test]
fn the_pointer_shape_follows_the_control_under_it() {
    let mut r = rig(80, 25, false);
    r.app
        .control_mut(r.button)
        .unwrap()
        .ctl_mut()
        .set_cursor(Cursor::HandPoint);
    let (c, row) = r.h.find("OK").unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    assert_eq!(r.h.pointer(), "pointer");
    r.h.mouse_move(70, 2);
    r.settle();
    assert_eq!(r.h.pointer(), "default");
}

#[test]
fn a_hint_is_a_small_framed_box() {
    let mut g = canvas_grid(40, 10);
    ui::draw_hint_for(
        &mut g,
        "A tooltip\nin two lines",
        &crate::hintplace::HintAnchor::at(Point::new(5, 2)),
    );
    let t = g.text();
    assert!(
        t.contains("A tooltip") && t.contains("in two lines") && t.contains('\u{250c}'),
        "{t}"
    );
}

#[test]
fn a_list_row_follows_the_pointer_and_the_mouse_button() {
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("Item 2").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    let other = r.h.cell(c, row + 1).unwrap();
    r.h.mouse_move(c as i32 + 2, row as i32);
    r.settle();
    let hot = r.h.cell(c, row).unwrap();
    assert_ne!(
        hot.bg, rest.bg,
        "the row under the pointer changes: {rest:?} -> {hot:?}"
    );
    assert_eq!(
        r.h.cell(c + 15, row).unwrap().bg,
        hot.bg,
        "the whole row, not the text"
    );
    assert_eq!(
        r.h.cell(c, row + 1).unwrap().bg,
        other.bg,
        "and no other row"
    );
    r.h.mouse_down(c as i32 + 2, row as i32);
    r.settle();
    let down = r.h.cell(c, row).unwrap();
    assert!(
        down.fg == Rgb(0, 120, 215) && down.bg.lum() > 200,
        "pressed is reversed (the row is selected now, in the accent: reversed): {down:?}"
    );
    r.h.mouse_up(c as i32 + 2, row as i32);
    r.settle();
    r.h.mouse_move(70, 2);
    r.settle();
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        rest.bg,
        "selected rows keep their color"
    );
}

#[test]
fn an_unfocused_selection_is_quieter_than_a_focused_one() {
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("Item 1").unwrap();
    r.h.click(c as i32 + 2, row as i32);
    r.settle();
    r.h.mouse_move(70, 2);
    r.settle();
    assert_eq!(r.app.focused(), Some(r.list.id()));
    let focused = r.h.cell(c, row).unwrap();
    assert_eq!(
        focused.bg,
        Rgb(0, 120, 215),
        "the selection of the list that has the focus is the accent"
    );
    r.h.key(VirtualKey::TAB, ShiftState::empty());
    r.settle();
    assert_ne!(r.app.focused(), Some(r.list.id()));
    let quiet = r.h.cell(c, row).unwrap();
    assert!(
        quiet.bg != focused.bg && quiet.bg.lum() > focused.bg.lum(),
        "dimmer when the list is not focused: {focused:?} -> {quiet:?}"
    );
}

#[test]
fn a_scroll_bar_is_a_thin_track_with_a_thumb_and_end_arrows() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    let sb = make(
        &mut r,
        "ScrollBar",
        Rect::bounds(480, 24, 168, 17),
        &[
            ("Kind", Value::Ident("sbVertical".into())),
            ("PageSize", Value::Int(30)),
        ],
    );
    r.app
        .control_mut(sb)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(480, 24, 17, 168));
    r.app.pump(3);
    let (col, _) = (0..25)
        .find_map(|row| glyph_at(&r, '▲', row))
        .expect("an up arrow");
    let s: String = (0..25)
        .filter_map(|row| r.h.cell(col, row))
        .map(|c| c.ch)
        .collect();
    assert!(
        s.contains('▲') && s.contains('▼') && s.contains('┃') && s.contains('│'),
        "arrows, thumb and track in one column: {s:?}"
    );
    let thumb_row = (0..25)
        .find(|row| r.h.cell(col, *row).is_some_and(|c| c.ch == '┃'))
        .unwrap();
    let rest = r.h.cell(col, thumb_row).unwrap();
    r.h.mouse_move(col as i32, thumb_row as i32);
    r.settle();
    let hot = r.h.cell(col, thumb_row).unwrap();
    assert_ne!(
        hot.fg, rest.fg,
        "the thumb is highlighted under the pointer: {rest:?} -> {hot:?}"
    );
    r.h.mouse_down(col as i32, thumb_row as i32);
    r.settle();
    assert_eq!(
        r.h.cell(col, thumb_row).unwrap().fg,
        Rgb(0, 120, 215),
        "and the accent while it is held"
    );
    r.h.mouse_up(col as i32, thumb_row as i32);
}

#[test]
fn a_track_bar_is_a_rule_with_a_knob_and_the_filled_part_in_the_accent() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "TrackBar",
        Rect::bounds(320, 24, 240, 24),
        &[("Max", Value::Int(100)), ("Position", Value::Int(50))],
    );
    r.app.pump(3);
    let row = (0..25)
        .find(|row| glyph_at(&r, '●', *row).is_some())
        .expect("a knob");
    let (knob, _) = glyph_at(&r, '●', row).unwrap();
    let left = r.h.cell(knob - 3, row).unwrap();
    let right = r.h.cell(knob + 3, row).unwrap();
    assert_eq!((left.ch, right.ch), ('━', '━'));
    assert_eq!(left.fg, Rgb(0, 120, 215), "filled up to the knob");
    assert_ne!(right.fg, left.fg, "the rest is quiet");
    assert!(
        (52..=58).contains(&knob),
        "halfway along 30 cells from column 40: {knob}"
    );
}

#[test]
fn a_progress_bar_is_a_thin_pill_in_the_accent_and_a_marquee_moves() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    let pb = make(
        &mut r,
        "ProgressBar",
        Rect::bounds(320, 24, 240, 24),
        &[("Position", Value::Int(33))],
    );
    r.app.pump(3);
    let accent = Rgb(0, 120, 215);
    let row = (0..25)
        .find(|row| {
            r.h.cell(45, *row)
                .is_some_and(|c| c.fg == accent && c.ch == '▄')
        })
        .unwrap_or_else(|| panic!("no bar:\n{}", r.h.screen()));
    let filled: Vec<usize> = (40..80)
        .filter(|c| {
            r.h.cell(*c, row)
                .is_some_and(|x| x.fg == accent && x.ch == '▄')
        })
        .collect();
    assert!(filled.len() >= 8, "a filled part: {filled:?}");
    let track = r.h.cell(*filled.last().unwrap() + 3, row).unwrap();
    assert!(
        track.ch == '▄' && track.fg != accent,
        "the rest is the track: {track:?}"
    );
    assert_eq!(
        r.h.cell(40, row).unwrap().ch,
        '▗',
        "a rounded end: the bar starts with a quarter block"
    );
    let around = r.h.cell(45, row).unwrap().bg;
    assert!(
        r.h.cell(45, row + 1)
            .is_none_or(|c| c.bg == around || c.ch == ' '),
        "the track sits on the form's color, not on a block of its own"
    );
    r.app
        .get_dyn_mut(pb)
        .unwrap()
        .set_path("Style", Value::Ident("pbstMarquee".into()))
        .unwrap();
    r.app.pump(3);
    let after: Vec<usize> = (40..80)
        .filter(|c| {
            r.h.cell(*c, row)
                .is_some_and(|x| x.fg == accent && x.ch == '▄')
        })
        .collect();
    assert!(
        after.len() < filled.len() + 1 && !after.is_empty(),
        "a marquee is a short moving segment: {after:?}"
    );
}

#[test]
fn a_spinner_is_a_braille_glyph() {
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "ActivityIndicator",
        Rect::bounds(320, 24, 48, 24),
        &[],
    );
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        super::skin::SPINNER.iter().any(|g| s.contains(*g)),
        "a braille spinner:\n{s}"
    );
}

#[test]
fn tabs_have_an_accent_active_tab_dim_others_and_a_lift_under_the_pointer() {
    let mut r = rig(80, 25, false);
    let pc = add::<PageControl>(&mut r.app, r.form, "Pages", Rect::bounds(320, 24, 300, 144));
    for s in ["First", "Second", "Third"] {
        let sheet = r.app.create_control::<TabSheet>(Some(r.form), pc.id());
        r.app.get_mut::<TabSheet>(sheet).unwrap().set_caption(s);
    }
    r.app.pump(3);
    let accent = Rgb(0, 120, 215);
    let first = cell_of(&r, "First");
    let second = cell_of(&r, "Second");
    assert_eq!(
        first.fg, accent,
        "the active tab's text is the accent: {first:?}"
    );
    assert_eq!(
        first.attrs & (attr::BOLD | attr::UNDERLINE),
        attr::BOLD | attr::UNDERLINE,
        "bold and underlined"
    );
    assert_ne!(
        first.bg, second.bg,
        "on the page's surface, the others on the band"
    );
    assert_eq!(
        second.attrs & attr::DIM,
        attr::DIM,
        "the others are dim: {second:?}"
    );
    let (c, row) = r.h.find("Second").unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    let hot = cell_of(&r, "Second");
    assert!(
        hot.bg != second.bg && hot.attrs & attr::DIM == 0,
        "lifted under the pointer: {second:?} -> {hot:?}"
    );
}

#[test]
fn the_menu_bar_lifts_the_item_under_the_pointer() {
    let mut r = rig(80, 25, true);
    let (c, row) = r.h.find("File").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    let hot = r.h.cell(c, row).unwrap();
    assert!(hot.bg != rest.bg, "{rest:?} -> {hot:?}");
    r.h.mouse_move(70, 12);
    r.settle();
    assert_eq!(r.h.cell(c, row).unwrap().bg, rest.bg);
}

#[test]
fn switches_chips_and_badges_are_pills() {
    use crate::reflect::Value;
    let mut r = rig(80, 25, false);
    make(
        &mut r,
        "ToggleSwitch",
        Rect::bounds(320, 24, 160, 24),
        &[("State", Value::Ident("tssOn".into()))],
    );
    make(
        &mut r,
        "Chip",
        Rect::bounds(320, 72, 128, 24),
        &[
            ("Caption", Value::Str("Rust".into())),
            ("Checked", Value::Bool(true)),
        ],
    );
    make(
        &mut r,
        "Badge",
        Rect::bounds(480, 72, 48, 24),
        &[("Count", Value::Int(7))],
    );
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains('▐') && s.contains('▌') && s.contains('●'),
        "a switch pill with its knob:\n{s}"
    );
    assert!(s.contains("▐Rust▌"), "a chip is a pill:\n{s}");
    assert!(s.contains("▐7▌"), "a badge:\n{s}");
    let (c, row) = r.h.find("Rust").unwrap();
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        Rgb(0, 120, 215),
        "a checked chip is the accent"
    );
}

#[test]
fn a_splitter_shows_a_grip_when_the_pointer_is_on_it() {
    let mut r = rig(80, 25, false);
    make(&mut r, "Splitter", Rect::bounds(480, 24, 8, 96), &[]);
    r.app.pump(3);
    let (col, _) = (0..25)
        .find_map(|row| glyph_at(&r, '│', row).filter(|(c, _)| *c >= 55))
        .expect("a thin rule");
    r.h.mouse_move(col as i32, 3);
    r.settle();
    let s = r.h.screen();
    assert!(
        s.contains('┃') && s.contains('┇'),
        "a heavy rule and a grip:\n{s}"
    );
}

#[test]
fn hover_repaints_only_the_cells_that_changed() {
    let mut r = rig(80, 25, false);
    let (c, row) = r.h.find("Item 2").unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    r.h.take_ansi();
    r.h.mouse_move(c as i32 + 1, row as i32 + 1);
    r.settle();
    let bytes = r.h.take_ansi().len();
    println!("hover to the next row: {bytes} bytes");
    assert!(
        bytes > 0 && bytes < 900,
        "moving to the next row writes two rows of the list, not the screen: {bytes} bytes"
    );
    // The same row again: nothing changes.
    r.h.take_ansi();
    r.h.mouse_move(c as i32 + 2, row as i32 + 1);
    r.settle();
    let again = r.h.take_ansi().len();
    assert!(
        again < 100,
        "a move inside the row writes no cells: {again} bytes"
    );
}

#[cfg(feature = "material")]
#[test]
fn the_material_look_has_rounded_frames_pill_buttons_and_outlined_fields() {
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    crate::material::install(&mut r.app, false);
    r.app.pump(3);
    let accent = rgb_of(Color::HIGHLIGHT);
    make(
        &mut r,
        "MdButton",
        Rect::bounds(320, 24, 160, 24),
        &[("Caption", Value::Str("Filled".into()))],
    );
    make(
        &mut r,
        "MdSwitch",
        Rect::bounds(320, 72, 200, 24),
        &[
            ("Caption", Value::Str("Wifi".into())),
            ("On", Value::Bool(true)),
        ],
    );
    make(
        &mut r,
        "MdTextField",
        Rect::bounds(320, 120, 288, 72),
        &[("Label", Value::Str("Name".into()))],
    );
    make(&mut r, "MdCard", Rect::bounds(320, 216, 200, 72), &[]);
    make(
        &mut r,
        "MdCheck",
        Rect::bounds(320, 312, 200, 24),
        &[
            ("Caption", Value::Str("Agree".into())),
            ("Checked", Value::Bool(true)),
        ],
    );
    make(
        &mut r,
        "MdSlider",
        Rect::bounds(320, 360, 240, 24),
        &[("Value", Value::Float(0.5))],
    );
    r.app.pump(3);
    let s = r.h.screen();
    let (c, row) = r.h.find("Filled").unwrap();
    assert_eq!(
        r.h.cell(c, row).unwrap().bg,
        accent,
        "a filled button is the primary color:\n{s}"
    );
    assert_eq!(r.h.cell(c - 4, row).unwrap().bg, accent);
    let edges: Vec<char> = (40..100)
        .filter_map(|x| r.h.cell(x, row))
        .map(|x| x.ch)
        .filter(|ch| *ch == '▐' || *ch == '▌')
        .collect();
    assert_eq!(
        edges,
        vec!['▐', '▌'],
        "half-block edges in the fill color:\n{s}"
    );
    assert!(
        s.contains("╭─ Name") && s.contains('╮') && s.contains('╰'),
        "an outlined field with its label in the top edge:\n{s}"
    );
    assert!(
        s.contains("●▌") && s.contains("Wifi"),
        "a switch pill (half-block caps, the knob at the on end):\n{s}"
    );
    assert!(s.contains("☑ Agree"), "a check:\n{s}");
    assert!(
        s.contains('╭') && !s.contains('┌'),
        "frames are rounded:\n{s}"
    );
    let knob = (0..30)
        .find_map(|row| glyph_at(&r, '●', row).map(|g| (row, g)))
        .expect("a slider knob");
    assert!(knob.1.0 >= 40, "{knob:?}");
}

#[test]
fn tree_rows_with_an_image_show_its_symbol_before_the_label() {
    use crate::imglist::ImageList;
    let mut r = rig(100, 30, false);
    let il = r.app.create::<ImageList>(None);
    let (folder, file) = {
        let l = r.app.get_mut::<ImageList>(il.id()).unwrap();
        (
            l.add_command_glyph("folder"),
            l.add_command_glyph("file_rust"),
        )
    };
    let tv = make(&mut r, "TreeView", Rect::bounds(320, 24, 240, 120), &[]);
    {
        let t = r.app.get_mut::<TreeView>(tv).unwrap();
        t.images = Some(il.id());
        let root = t.items_mut().add(None, "Src");
        t.items_mut().get_mut(root).unwrap().image_index = folder;
        t.items_mut().get_mut(root).unwrap().expanded = true;
        let leaf = t.items_mut().add(Some(root), "lib.rs");
        t.items_mut().get_mut(leaf).unwrap().image_index = file;
    }
    r.app.pump(3);
    for (label, sym) in [("Src", '▬'), ("lib.rs", '®')] {
        let (c, row) = r.h.find(label).unwrap();
        assert_eq!(r.h.cell(c - 2, row).map(|x| x.ch), Some(sym), "{label}");
        assert_eq!(r.h.cell(c - 1, row).map(|x| x.ch), Some(' '), "{label}");
    }
}

#[test]
fn tree_and_list_view_rows_and_grid_cells_follow_the_pointer() {
    use crate::comctrls::{ListItem, ListView};
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    let tv = make(&mut r, "TreeView", Rect::bounds(320, 24, 240, 120), &[]);
    {
        let t = r.app.get_mut::<TreeView>(tv).unwrap();
        let root = t.items_mut().add(None, "Controls");
        for n in ["Button", "Edit"] {
            t.items_mut().add(Some(root), n);
        }
    }
    r.app.pump(3);
    let (c, row) = r.h.find("Controls").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    let other = r.h.cell(c, row + 1).map(|x| x.bg);
    r.h.mouse_move(c as i32 + 1, row as i32);
    r.settle();
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        rest.bg,
        "a tree row is lifted"
    );
    assert_eq!(r.h.cell(c, row + 1).map(|x| x.bg), other);

    let lv = make(
        &mut r,
        "ListView",
        Rect::bounds(320, 168, 288, 144),
        &[("ViewStyle", Value::Ident("vsReport".into()))],
    );
    {
        let v = r.app.get_mut::<ListView>(lv).unwrap();
        v.add_column("Name", 120);
        v.add_column("Kind", 96);
        v.add_item(ListItem::new("Ada", &["Person"]));
        v.add_item(ListItem::new("Rust", &["Language"]));
    }
    r.app.pump(3);
    let (c, row) = r.h.find("Rust").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        rest.bg,
        "a list view row is lifted"
    );
    let (hc, hrow) = r.h.find("Kind").unwrap();
    let head = r.h.cell(hc, hrow).unwrap();
    let name_head =
        r.h.find("Name")
            .map(|(c, row)| r.h.cell(c, row).unwrap().bg)
            .unwrap();
    r.h.mouse_move(hc as i32, hrow as i32);
    r.settle();
    assert_ne!(
        r.h.cell(hc, hrow).unwrap().bg,
        head.bg,
        "a header is lifted"
    );
    let (nc, nrow) = r.h.find("Name").unwrap();
    assert_eq!(
        r.h.cell(nc, nrow).unwrap().bg,
        name_head,
        "only the header under the pointer"
    );

    let sg = make(
        &mut r,
        "StringGrid",
        Rect::bounds(320, 336, 288, 96),
        &[
            ("DefaultRowHeight", Value::Int(24)),
            // Three columns that fit inside the borders: no scroll bar takes room (CTRLS-07).
            ("DefaultColWidth", Value::Int(88)),
        ],
    );
    {
        let g = r.app.get_mut::<StringGrid>(sg).unwrap();
        g.set_col_count(3);
        g.set_row_count(3);
        for rr in 0..3 {
            for cc in 0..3 {
                g.set_cell(cc, rr, format!("c{cc}r{rr}"));
            }
        }
    }
    r.app.pump(3);
    let (c, row) = r.h.find("c2r2").unwrap();
    let rest = r.h.cell(c, row).unwrap();
    let left =
        r.h.find("c1r2")
            .map(|(c, row)| r.h.cell(c, row).unwrap().bg)
            .unwrap();
    r.h.mouse_move(c as i32, row as i32);
    r.settle();
    assert_ne!(
        r.h.cell(c, row).unwrap().bg,
        rest.bg,
        "a grid cell is lifted"
    );
    let (lc, lrow) = r.h.find("c1r2").unwrap();
    assert_eq!(
        r.h.cell(lc, lrow).unwrap().bg,
        left,
        "the cell, not the row"
    );
}

#[test]
fn headers_status_bars_and_combo_boxes_have_cell_forms() {
    use crate::headerctrl::{HeaderControl, HeaderSection};
    let mut r = rig(100, 30, false);
    let h = make(&mut r, "HeaderControl", Rect::bounds(320, 24, 360, 24), &[]);
    for (t, w) in [("Name", 120), ("Size", 96)] {
        r.app
            .get_mut::<HeaderControl>(h)
            .unwrap()
            .sections_mut()
            .push(HeaderSection {
                text: t.into(),
                width: w,
                ..Default::default()
            });
    }
    let sb = make(&mut r, "StatusBar", Rect::bounds(320, 72, 360, 24), &[]);
    for _ in 0..2 {
        r.app.get_mut::<StatusBar>(sb).unwrap().add_panel(128);
    }
    for (i, p) in r
        .app
        .get_mut::<StatusBar>(sb)
        .unwrap()
        .panels_mut()
        .iter_mut()
        .enumerate()
    {
        p.text = ["Ready", "UTF-8"][i].into();
    }
    let cb = make(&mut r, "ComboBox", Rect::bounds(320, 120, 152, 24), &[]);
    r.app
        .get_mut::<ComboBox>(cb)
        .unwrap()
        .items_mut()
        .add("Alpha");
    r.app.pump(3);
    let s = r.h.screen();
    assert!(
        s.contains("Name") && s.contains('│') && !s.contains("Name|"),
        "a header and a status bar have rules, not bars:\n{s}"
    );
    assert!(s.contains('▾'), "a combo box has its arrow:\n{s}");
}

#[test]
fn a_combo_box_drops_down_by_click_on_the_arrow() {
    let (mut r, cb) = combo_rig();
    let (c, row) = r.h.find("▾").unwrap();
    r.h.click(c as i32, row as i32);
    r.settle();
    assert!(
        r.app.get::<ComboBox>(cb).unwrap().dropped_down(),
        "{}",
        r.h.screen()
    );
    let s = r.h.screen();
    assert!(s.contains("Gamma"), "the list shows its items:\n{s}");
    let (gc, grow) = r.h.find("Gamma").unwrap();
    r.h.click(gc as i32 + 1, grow as i32);
    r.settle();
    let b = r.app.get::<ComboBox>(cb).unwrap();
    assert!(!b.dropped_down(), "picking closes the list");
    assert_eq!(b.item_index(), 2, "the clicked item is selected");
    assert_eq!(b.text(), "Gamma");
    assert!(
        !r.h.screen().contains("Delta"),
        "the list is gone:\n{}",
        r.h.screen()
    );
}

#[test]
fn a_combo_box_drops_down_by_keyboard() {
    for (key, shift) in [
        (VirtualKey::DOWN, {
            let mut a = ShiftState::empty();
            a.include(ShiftKey::Alt);
            a
        }),
        (VirtualKey(0x73), ShiftState::empty()),
    ] {
        let (mut r, cb) = combo_rig();
        r.app.set_focus(cb);
        r.settle();
        r.h.key(key, shift);
        r.settle();
        assert!(
            r.app.get::<ComboBox>(cb).unwrap().dropped_down(),
            "{key:?} opens the list"
        );
        assert!(r.h.screen().contains("Delta"), "{}", r.h.screen());
        r.h.key(VirtualKey::DOWN, ShiftState::empty());
        r.settle();
        r.h.key(VirtualKey::RETURN, ShiftState::empty());
        r.settle();
        let b = r.app.get::<ComboBox>(cb).unwrap();
        assert!(!b.dropped_down());
        assert!(b.item_index() >= 0, "Enter picks the highlighted item");
    }
}

#[test]
fn a_hovered_menu_item_is_lighter_than_the_selected_one() {
    let r = rig(80, 25, true);
    let m = r.app.form(r.form).unwrap().form().menu().unwrap();
    let items = parse_items(&r.app, &r.app.menu_entries(m), &mut 0, 0);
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
    let selected = g.get(5, 2).unwrap().bg; // "Open", selected by the keyboard
    let plain = g.get(5, 3).unwrap().bg;
    ov.mouse(MouseKind::Move, 5, 3);
    ov.mouse(MouseKind::Move, 6, 3);
    let mut g = canvas_grid(80, 25);
    ov.paint(&mut g);
    let hover = g.get(5, 3).unwrap().bg;
    assert_ne!(hover, plain, "hover shows");
    assert_ne!(hover, selected, "hover is not the selection color");
    assert_eq!(
        g.get(5, 2).unwrap().bg,
        plain,
        "the pointer took the highlight from the keyboard's item"
    );
    ov.key(VirtualKey::DOWN, ShiftState::empty(), None); // from Save: wraps to Open
    let mut g = canvas_grid(80, 25);
    ov.paint(&mut g);
    assert_eq!(
        g.get(5, 2).unwrap().bg,
        selected,
        "keys select, continuing from the hovered item"
    );
    assert_eq!(g.get(5, 3).unwrap().bg, plain);
}

#[test]
fn moving_controls_to_odd_pixel_offsets_leaves_the_replayed_terminal_equal_to_the_screen() {
    use crate::reflect::Value;
    // Sizes and offsets that are not whole cells: every cell the control owns is wiped, and what the terminal
    // shows after the control moved is what a fresh screen shows.
    let mut r = rig(100, 30, false);
    let mut term = Grid::new(100, 30, Cell::blank(Rgb(0, 0, 0), Rgb(0, 0, 0)));
    let mut st = (0, 0, Rgb(0, 0, 0), Rgb(0, 0, 0), 0);
    replay(&r.h.take_ansi(), &mut term, &mut st);
    let sb = make(
        &mut r,
        "ScrollBar",
        Rect::bounds(320, 24, 17, 168),
        &[
            ("Kind", Value::Ident("sbVertical".into())),
            ("Max", Value::Int(100)),
            ("PageSize", Value::Int(30)),
            ("Position", Value::Int(20)),
        ],
    );
    r.app
        .control_mut(sb)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(320, 24, 17, 168));
    let hs = make(
        &mut r,
        "ScrollBar",
        Rect::bounds(360, 30, 150, 17),
        &[
            ("Max", Value::Int(100)),
            ("PageSize", Value::Int(20)),
            ("Position", Value::Int(40)),
        ],
    );
    let tb = make(
        &mut r,
        "TrackBar",
        Rect::bounds(360, 70, 150, 21),
        &[("Max", Value::Int(100)), ("Position", Value::Int(60))],
    );
    let mut seed = 7u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) % n
    };
    for _ in 0..40 {
        for (id, w, h) in [(sb, 17, 168), (hs, 150, 17), (tb, 150, 21)] {
            let (x, y) = (300 + next(300) as i32, next(180) as i32);
            r.app
                .control_mut(id)
                .unwrap()
                .ctl_mut()
                .set_bounds_rect(Rect::bounds(x, y, w, h));
        }
        r.settle();
        replay(&r.h.take_ansi(), &mut term, &mut st);
        assert_eq!(term.text(), r.h.screen(), "the terminal shows the screen");
        // Fresh: a glyph in the footprint of a control is its own (the check box and the button are outside).
    }
}

#[test]
fn list_views_and_tree_views_are_framed_like_list_boxes() {
    use crate::comctrls::{ListItem, ListView};
    use crate::reflect::Value;
    let mut r = rig(100, 30, false);
    let tv = make(&mut r, "TreeView", Rect::bounds(320, 24, 240, 120), &[]);
    {
        let t = r.app.get_mut::<TreeView>(tv).unwrap();
        let root = t.items_mut().add(None, "Controls");
        t.items_mut().add(Some(root), "Button");
        t.full_expand();
    }
    let lv = make(
        &mut r,
        "ListView",
        Rect::bounds(320, 168, 288, 144),
        &[("ViewStyle", Value::Ident("vsReport".into()))],
    );
    {
        let v = r.app.get_mut::<ListView>(lv).unwrap();
        v.add_column("Name", 120);
        v.add_item(ListItem::new("Ada", &[]));
    }
    r.app.pump(3);
    r.settle();
    let s = r.h.screen();
    let (c, row) = r.h.find("Controls").unwrap();
    assert_eq!(
        r.h.cell(c - 4, row - 1).unwrap().ch,
        '┌',
        "the tree has a corner above its first row:\n{s}"
    );
    assert_eq!(
        r.h.cell(c - 4, row).unwrap().ch,
        '│',
        "and a left edge:\n{s}"
    );
    let (c, row) = r.h.find("Name").unwrap();
    assert_eq!(
        r.h.cell(c - 2, row - 1).unwrap().ch,
        '┌',
        "the list view has a corner above its header:\n{s}"
    );
    assert!(
        s.contains('└') && s.contains('┘'),
        "and bottom corners:\n{s}"
    );
    // A click on a row still lands on it.
    let (c, row) = r.h.find("Button").unwrap();
    r.h.click(c as i32, row as i32);
    r.settle();
    let t = r.app.get::<TreeView>(tv).unwrap();
    assert_eq!(t.selected(), t.items().find("Button"), "{s}");
}

#[test]
fn a_month_calendar_has_a_title_a_weekday_row_and_six_weeks_on_rows_of_their_own() {
    let (mut ws, h) = TuiWidgetset::headless(40, 12);
    // (These tests pin the classic look; the Textual one has tests of its own.)
    ws.set_theme(super::Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(320, 288);
    // Nine rows: the title, the weekday names, six weeks and the "Today" line.
    let cal =
        add::<crate::calendar::MonthCalendar>(&mut app, me, "Cal", Rect::bounds(0, 0, 224, 216));
    app.get_mut::<crate::calendar::MonthCalendar>(cal)
        .unwrap()
        .set_date(crate::datetime::Date {
            year: 2026,
            month: 10,
            day: 31,
        });
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(4);
    let screen = h.screen();
    let rows: Vec<&str> = screen.lines().collect();
    let at = |what: &str| {
        rows.iter()
            .position(|l| l.contains(what))
            .unwrap_or_else(|| {
                panic!(
                    "{what:?} is on the screen:
{screen}"
                )
            })
    };
    let title = at("October 2026");
    assert!(
        !rows[title].contains("27"),
        "the first week is not drawn over the title:
{screen}"
    );
    let first = at("27");
    assert_eq!(
        first,
        title + 2,
        "the weekday row is between the title and the first week:
{screen}"
    );
    assert!(
        rows[first + 2].contains("11")
            && rows[first + 4].contains("25")
            && rows[first + 5].contains('7'),
        "six weeks, one row each:
{screen}"
    );
    assert_eq!(at("Today"), first + 6, "{screen}");
}

#[test]
fn a_list_scrolled_to_its_end_shows_the_last_item_at_the_bottom() {
    let mut r = rig(80, 25, false);
    let list = r.list;
    r.app
        .with_taken_as::<ListBox, _>(list, |app, l| l.scroll_to_end(app));
    r.settle();
    let top = r.app.get::<ListBox>(list).unwrap().top_index();
    let s = r.h.screen();
    assert!(s.contains("Item 59"), "the last item is shown:\n{s}");
    assert!(
        top > 40 && top < 59,
        "the list is full, the last item is not its top row: top = {top}\n{s}"
    );
}
