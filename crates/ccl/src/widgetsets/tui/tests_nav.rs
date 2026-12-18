//! Tests of the container and navigation skins (`skin_nav.rs`).

use super::*;
use crate::prelude::*;
use crate::reflect::Value;

fn scene(cols: usize, rows: usize) -> (App, HeadlessHandle, ComponentId) {
    let (mut ws, h) = TuiWidgetset::headless(cols, rows);
    // (These tests pin the classic look; the Textual one has tests of its own.)
    ws.set_theme(super::Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    app.form_mut(form)
        .unwrap()
        .ctl_mut()
        .set_size(cols as i32 * 8, rows as i32 * 24);
    app.set_main_form(Some(form.id()));
    app.show_form(form.id());
    (app, h, form.id())
}

fn make(
    app: &mut App,
    form: ComponentId,
    class: &str,
    b: Rect,
    props: &[(&str, Value)],
) -> ComponentId {
    let comp = app.classes.construct(class).unwrap();
    let id = app.insert_boxed(comp, Some(form));
    app.set_parent(id, Some(form));
    app.control_mut(id)
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    app.control_mut(id).unwrap().ctl_mut().set_bounds_rect(b);
    for (k, v) in props {
        app.get_dyn_mut(id).unwrap().set_path(k, v.clone()).unwrap();
    }
    id
}

#[test]
fn a_one_row_group_box_is_a_caption_on_a_rule() {
    for h in [24, 36, 48] {
        let (mut app, scr, form) = scene(60, 12);
        make(
            &mut app,
            form,
            "GroupBox",
            Rect::bounds(16, 24, 320, h),
            &[("Caption", Value::Str("Options".into()))],
        );
        app.pump(3);
        let (c, row) = scr
            .find("Options")
            .unwrap_or_else(|| panic!("the caption at height {h}:\n{}", scr.screen()));
        assert_eq!(
            scr.cell(c - 1, row).unwrap().ch,
            ' ',
            "a gap before the caption"
        );
        assert_eq!(
            scr.cell(c - 2, row).unwrap().ch,
            '─',
            "a rule before the caption:\n{}",
            scr.screen()
        );
        assert_eq!(
            scr.cell(c + 12, row).unwrap().ch,
            '─',
            "a rule after it:\n{}",
            scr.screen()
        );
    }
}

#[cfg(feature = "captionpanel")]
#[test]
fn a_caption_panel_has_a_title_bar_with_its_text() {
    let (mut app, scr, form) = scene(60, 14);
    make(
        &mut app,
        form,
        "CaptionPanel",
        Rect::bounds(16, 24, 320, 144),
        &[("Caption", Value::Str("Details".into()))],
    );
    app.pump(3);
    let (c, row) = scr.find("Details").expect("the title");
    let cell = scr.cell(c, row).unwrap();
    assert!(
        cell.fg.0 > 200 && cell.fg.1 > 200,
        "readable on the bar: {:?} on {:?}",
        cell.fg,
        cell.bg
    );
    assert!(cell.attrs & super::cell::attr::BOLD != 0);
}

#[cfg(feature = "categorypanel")]
#[test]
fn a_category_panel_header_has_a_triangle_chevron() {
    let (mut app, scr, form) = scene(60, 14);
    make(
        &mut app,
        form,
        "CategoryPanel",
        Rect::bounds(16, 24, 320, 120),
        &[("Caption", Value::Str("General".into()))],
    );
    app.pump(3);
    let s = scr.screen();
    assert!(
        s.contains("General") && (s.contains('▾') || s.contains('▴') || s.contains('▸')),
        "a triangle, not a letter:\n{s}"
    );
}

fn tool_bar(
    app: &mut App,
    form: ComponentId,
    width: i32,
    captions: &[&str],
) -> (ComponentId, Vec<ComponentId>) {
    let tb = make(app, form, "ToolBar", Rect::bounds(16, 24, width, 30), &[]);
    let mut buttons = Vec::new();
    for cap in captions {
        let b = app.create_control::<crate::comctrls::ToolButton>(Some(form), tb);
        app.get_mut::<crate::comctrls::ToolButton>(b)
            .unwrap()
            .ctl_mut()
            .set_caption(*cap);
        buttons.push(b.id());
    }
    app.pump(4);
    (tb, buttons)
}

#[test]
fn tool_buttons_are_as_wide_as_their_captions_in_whole_cells() {
    let (mut app, scr, form) = scene(100, 8);
    let caps = ["Cu&t", "&Copy", "Paste", "Select &All", "&Undo"];
    let (_, buttons) = tool_bar(&mut app, form, 640, &caps);
    let s = scr.screen();
    assert!(
        !s.contains('&'),
        "no accelerator marks on the buttons:\n{s}"
    );
    let mut end = i32::MIN;
    for (b, cap) in buttons.iter().zip(caps) {
        let r = app.control(*b).unwrap().ctl().bounds();
        assert_eq!(r.width() % 8, 0, "{cap}: whole cells wide");
        let shown = cap.replace('&', "");
        assert!(
            r.width() >= (shown.chars().count() as i32 + 2) * 8,
            "{cap}: room for the caption and a cell each side: {}",
            r.width()
        );
        assert!(r.left >= end, "{cap}: does not overlap the button before");
        end = r.right;
        assert!(
            scr.find(&shown).is_some(),
            "{shown} whole on the screen:\n{s}"
        );
    }
}

#[test]
fn a_tool_bar_too_narrow_for_its_captions_shows_none_of_them_cut_into_each_other() {
    let (mut app, scr, form) = scene(100, 8);
    let caps = [
        "Cut",
        "Copy",
        "Paste",
        "Select All",
        "Undo",
        "Redo",
        "Delete",
    ];
    let (tb, buttons) = tool_bar(&mut app, form, 288, &caps);
    app.get_mut::<crate::comctrls::ToolBar>(tb)
        .unwrap()
        .set_wrapable(false);
    app.pump(4);
    let s = scr.screen();
    let row = s
        .lines()
        .find(|l| l.contains("Cut"))
        .unwrap_or_else(|| panic!("the first caption:\n{s}"))
        .to_string();
    // Every caption on the row is a whole word of the list (a button past the end is not painted at all).
    for word in row.split_whitespace() {
        assert!(
            matches!(word, "Cut" | "Copy" | "Paste" | "Select" | "All" | ">")
                || word.chars().all(|c| !c.is_alphanumeric()),
            "garbled caption {word:?} in {row:?}"
        );
    }
    let shown: Vec<Rect> = buttons
        .iter()
        .map(|b| app.control(*b).unwrap().ctl().bounds())
        .filter(|r| r.right <= 288)
        .collect();
    assert!(
        shown.len() < caps.len() && shown.len() >= 2,
        "some buttons reach the chevron: {}",
        shown.len()
    );
    assert!(row.contains('>'), "the chevron for the rest: {row:?}");
}

#[test]
fn a_tool_bar_in_every_color_depth_keeps_its_captions_apart() {
    for depth in [ColorDepth::Ansi16, ColorDepth::Ansi256, ColorDepth::True] {
        let (mut ws, scr) = TuiWidgetset::headless(80, 8);
        // (These tests pin the classic look; the Textual one has tests of its own.)
        ws.set_theme(super::Theme::Classic);
        ws.set_color_depth(depth);
        let mut app = App::new(Box::new(ws));
        let form = app.create_form::<Form>();
        app.form_mut(form).unwrap().ctl_mut().set_size(640, 192);
        app.set_main_form(Some(form.id()));
        app.show_form(form.id());
        tool_bar(
            &mut app,
            form.id(),
            600,
            &["&Open...", "Save &As...", "&Find..."],
        );
        let s = scr.screen();
        assert!(
            s.contains("Open...") && s.contains("Save As...") && s.contains("Find..."),
            "{depth:?}:\n{s}"
        );
        assert!(
            !s.contains("Open...Save"),
            "{depth:?}: a cell between buttons:\n{s}"
        );
    }
}

#[test]
fn a_multi_line_tab_strip_stays_one_row_and_keeps_the_active_tab_in_view() {
    let (mut app, scr, form) = scene(60, 12);
    let pc = make(
        &mut app,
        form,
        "PageControl",
        Rect::bounds(0, 0, 400, 240),
        &[("MultiLine", Value::Bool(true))],
    );
    let mut last = None;
    for s in [
        "Basics",
        "Inputs",
        "Lists and Grids",
        "Layout",
        "Rich Text and Code",
        "Data",
        "Charts",
        "Services",
        "Media and Web",
        "Themes",
    ] {
        let sheet = app.create_control::<TabSheet>(Some(form), pc);
        app.get_mut::<TabSheet>(sheet).unwrap().set_caption(s);
        last = Some(sheet.id());
    }
    app.with_taken_as::<crate::comctrls::PageControl, _>(pc, |app, p| {
        p.select_page(app, last);
    });
    app.pump(4);
    let s = scr.screen();
    let rows = s
        .lines()
        .filter(|l| {
            [
                "Basics", "Inputs", "Layout", "Data", "Charts", "Services", "Themes",
            ]
            .iter()
            .any(|w| l.contains(w))
        })
        .count();
    assert_eq!(rows, 1, "the tabs are on one row:\n{s}");
    assert!(s.contains("Themes"), "the active tab is shown whole:\n{s}");
    let (_, tab_row) = scr.find("Themes").unwrap();
    assert!(
        scr.row(tab_row + 1).contains('┌'),
        "the page frame follows the one row:\n{s}"
    );
}

#[cfg(feature = "pairsplitter")]
#[test]
fn a_pair_splitter_bar_is_a_dotted_rule_to_take_hold_of() {
    let (mut app, scr, form) = scene(60, 10);
    make(
        &mut app,
        form,
        "PairSplitter",
        Rect::bounds(16, 24, 320, 120),
        &[("Position", Value::Int(160))],
    );
    app.pump(3);
    let rule = (0..10)
        .filter(|r| (0..60).any(|c| scr.cell(c, *r).is_some_and(|x| x.ch == '┆')))
        .count();
    assert!(
        rule >= 4,
        "a dotted rule down the bar ({rule} rows):\n{}",
        scr.screen()
    );
}

#[cfg(feature = "cardpanel")]
#[test]
fn a_card_has_a_quiet_frame_on_its_edge() {
    let (mut app, scr, form) = scene(60, 10);
    let panel = make(
        &mut app,
        form,
        "CardPanel",
        Rect::bounds(16, 24, 320, 144),
        &[],
    );
    let card = app.classes.construct("Card").unwrap();
    let card = app.insert_boxed(card, Some(panel));
    app.set_parent(card, Some(panel));
    app.pump(4);
    let s = scr.screen();
    assert!(
        s.contains('┌') && s.contains('┘'),
        "the card has a frame:\n{s}"
    );
}

#[cfg(feature = "wizard")]
#[test]
fn a_wizard_has_a_readable_title_and_a_footer_band() {
    let (mut app, scr, form) = scene(80, 16);
    let w = make(
        &mut app,
        form,
        "Wizard",
        Rect::bounds(16, 24, 560, 312),
        &[],
    );
    let page = app.classes.construct("WizardPage").unwrap();
    let page = app.insert_boxed(page, Some(w));
    app.set_parent(page, Some(w));
    app.get_dyn_mut(page)
        .unwrap()
        .set_path("Caption", Value::Str("Welcome".into()))
        .unwrap();
    app.pump(4);
    let (c, row) = scr
        .find("Welcome")
        .unwrap_or_else(|| panic!("the title:\n{}", scr.screen()));
    let t = scr.cell(c, row).unwrap();
    assert!(
        super::term_compat::contrast(t.fg, t.bg) >= 4.5,
        "the title reads: {t:?}"
    );
    let (bc, br) = scr.find("Cancel").unwrap();
    let foot = scr.cell(bc, br).unwrap().bg;
    let body = scr.cell(bc, br - 3).unwrap().bg;
    assert_ne!(
        foot,
        body,
        "the button row is a footer band:\n{}",
        scr.screen()
    );
}

/// A group box bottom-aligned with a tool bar over a panel (designed for a one-row bar): the pixel widgetsets
/// keep the designed height; a character canvas grows the group by what the wrapped bar gained, so the panel's
/// controls are whole and in the group.
fn bar_group(width_cols: usize) -> (App, ComponentId, ComponentId, ComponentId) {
    let (mut app, _scr, form) = scene(width_cols, 30);
    let g = make(
        &mut app,
        form,
        "GroupBox",
        Rect::bounds(0, 0, width_cols as i32 * 8, 90),
        &[("Caption", Value::Str("Actions".into()))],
    );
    app.control_mut(g)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    let bar = app
        .create_control::<crate::comctrls::ToolBar>(Some(form), g)
        .id();
    {
        let c = app.control_mut(bar).unwrap().ctl_mut();
        c.set_align(Align::Top);
        c.set_height(28);
    }
    for cap in [
        "Open",
        "Save as",
        "Find",
        "Find next",
        "Replace",
        "Color",
        "Web",
        "Exit",
    ] {
        let b = app.create_control::<crate::comctrls::ToolButton>(Some(form), bar);
        app.get_mut::<crate::comctrls::ToolButton>(b)
            .unwrap()
            .ctl_mut()
            .set_caption(cap);
    }
    let panel = app
        .create_control::<crate::extctrls::Panel>(Some(form), g)
        .id();
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let btn = app
        .create_control::<crate::stdctrls::Button>(Some(form), panel)
        .id();
    app.control_mut(btn)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 6, 140, 24);
    app.pump(6);
    (app, g, panel, btn)
}

#[test]
fn a_group_grows_for_a_tool_bar_that_wraps_so_the_row_under_it_is_whole() {
    let (app, g, panel, btn) = bar_group(40);
    let bar_h = app
        .control(app.control(g).unwrap().ctl().children()[0])
        .unwrap()
        .ctl()
        .height();
    assert!(
        bar_h >= 40,
        "the narrow bar wraps to more than one row: {bar_h}"
    );
    let (gh, ph) = (
        app.control(g).unwrap().ctl().height(),
        app.control(panel).unwrap().ctl().height(),
    );
    let b = app.control(btn).unwrap().ctl().bounds();
    assert!(
        b.bottom <= ph,
        "the button ({b:?}) is inside the panel ({ph} high) of a group {gh} high"
    );
    assert!(gh > 90, "the group grew: {gh}");
}

#[test]
fn a_group_keeps_its_designed_height_when_the_tool_bar_fits_one_row() {
    let (app, g, panel, btn) = bar_group(200);
    assert_eq!(
        app.control(g).unwrap().ctl().height(),
        90,
        "no blank space added"
    );
    let (ph, b) = (
        app.control(panel).unwrap().ctl().height(),
        app.control(btn).unwrap().ctl().bounds(),
    );
    assert!(b.bottom <= ph, "the button {b:?} fits the {ph} high panel");
}
