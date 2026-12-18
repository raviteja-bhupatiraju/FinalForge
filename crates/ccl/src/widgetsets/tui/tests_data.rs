//! Tests of the text, input and data skins (`skin_data.rs`) and of the cell forms those controls draw.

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

/// A control of a registered class (`None` when the build has not that class).
fn make(
    app: &mut App,
    form: ComponentId,
    class: &str,
    b: Rect,
    props: &[(&str, Value)],
) -> Option<ComponentId> {
    let comp = app.classes.construct(class)?;
    let id = app.insert_boxed(comp, Some(form));
    app.set_parent(id, Some(form));
    app.control_mut(id)?.ctl_mut().set_align(Align::None);
    app.control_mut(id)?.ctl_mut().set_bounds_rect(b);
    for (k, v) in props {
        let _ = app.get_dyn_mut(id)?.set_path(k, v.clone());
    }
    Some(id)
}

fn strings(items: &[&str]) -> Value {
    Value::List(items.iter().map(|s| s.to_string()).collect())
}

fn accent() -> Rgb {
    rgb_of(Color::System(SystemColor::Highlight))
}

#[test]
fn cut_text_on_a_grid_of_cells_ends_in_an_ellipsis() {
    use crate::graphics::fit_text;
    let m = CellMetrics;
    let font = Font::default();
    assert_eq!(
        fit_text(&m, "abcdefghij", 40, &font),
        "abcd…",
        "five cells: four letters and the ellipsis"
    );
    assert_eq!(fit_text(&m, "abc", 40, &font), "abc", "what fits is whole");
    assert_eq!(fit_text(&m, "abcdefghij", 8, &font), "…");
    assert_eq!(fit_text(&m, "abcdefghij", 0, &font), "");
}

#[test]
fn a_tree_and_a_list_view_cut_their_labels_with_an_ellipsis() {
    let (mut app, h, form) = scene(80, 24);
    let tree = make(
        &mut app,
        form,
        "TreeView",
        Rect::bounds(16, 24, 160, 96),
        &[],
    )
    .unwrap();
    {
        let t = app.get_mut::<TreeView>(tree).unwrap();
        let root = t.items_mut().add(None, "A root node with a very long name");
        t.items_mut().add(Some(root), "Child");
        t.full_expand();
    }
    app.pump(3);
    assert!(h.screen().contains('…'), "a tree label:\n{}", h.screen());
}

#[test]
fn the_buttons_of_an_edit_box_are_glyphs_on_key_caps() {
    let (mut app, h, form) = scene(100, 24);
    for (i, (class, glyph)) in [
        ("SearchBox", '⌕'),
        ("DateEdit", '▦'),
        ("CalcEdit", '≡'),
        ("TimeEdit", '↕'),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 24 + i as i32 * 48;
        let _ = make(&mut app, form, class, Rect::bounds(16, y, 240, 24), &[])
            .expect("the class is registered in the test build");
        app.pump(3);
        let row = (y / 24) as usize;
        let Some((col, cell)) =
            (0..100).find_map(|c| h.cell(c, row).filter(|x| x.ch == glyph).map(|x| (c, x)))
        else {
            panic!("{class}: no {glyph} on row {row}:\n{}", h.screen())
        };
        let field = h.cell(3, row).unwrap();
        assert_ne!(
            cell.bg, field.bg,
            "{class}: the button is a key cap above the field (col {col})"
        );
    }
    let s = h.screen();
    assert!(
        !s.contains('?') && !s.contains('#') && !s.contains('@'),
        "no ASCII stand-ins:\n{s}"
    );
}

#[test]
fn a_field_with_a_button_lifts_its_button_under_the_pointer() {
    let (mut app, h, form) = scene(100, 12);
    let _ = make(
        &mut app,
        form,
        "SearchBox",
        Rect::bounds(16, 24, 240, 24),
        &[],
    )
    .expect("the class is registered in the test build");
    app.pump(3);
    let (col, _) = (0..100)
        .map(|c| (c, h.cell(c, 1).unwrap()))
        .find(|(_, x)| x.ch == '⌕')
        .unwrap();
    let rest = h.cell(col, 1).unwrap();
    h.mouse_move(col as i32, 1);
    app.pump(4);
    let hot = h.cell(col, 1).unwrap();
    assert!(
        hot.fg == accent() && hot.bg != rest.bg,
        "the accent glyph on a lifted cap: {rest:?} -> {hot:?}"
    );
}

#[test]
fn the_swatch_of_a_color_box_is_two_cells_of_the_color() {
    let (mut app, h, form) = scene(80, 12);
    let _ = make(
        &mut app,
        form,
        "ColorBox",
        Rect::bounds(16, 24, 240, 24),
        &[],
    )
    .expect("the class is registered in the test build");
    app.pump(3);
    let a = h.cell(2, 1).unwrap();
    let b = h.cell(3, 1).unwrap();
    assert_eq!(a.bg, b.bg, "two cells wide");
    assert!(
        a.bg.lum() < 40,
        "black, the default color, not the field's: {a:?}"
    );
}

#[test]
fn the_calendar_of_a_date_edit_has_a_row_for_today_of_its_own() {
    let (mut app, h, form) = scene(100, 24);
    let _ = make(
        &mut app,
        form,
        "DateEdit",
        Rect::bounds(16, 24, 240, 24),
        &[("Date", Value::Str("2026-11-03".into()))],
    )
    .expect("the class is registered in the test build");
    app.pump(3);
    // The button is at the right end of the field.
    let (col, _) = (0..100)
        .map(|c| (c, h.cell(c, 1).unwrap()))
        .find(|(_, x)| x.ch == '▦')
        .unwrap();
    h.click(col as i32, 1);
    app.pump(4);
    let s = h.screen();
    let rows: Vec<String> = s.lines().map(str::to_string).collect();
    let weeks = rows
        .iter()
        .position(|l| l.contains("29") && l.contains("30"))
        .unwrap_or_else(|| panic!("the last week:\n{s}"));
    let today = rows
        .iter()
        .position(|l| l.contains("Today"))
        .unwrap_or_else(|| panic!("Today:\n{s}"));
    assert_eq!(
        today,
        weeks + 2,
        "today under the six weeks, not over them:\n{s}"
    );
}

#[cfg(feature = "property-grid")]
#[test]
fn a_property_grid_has_chevrons_pills_and_a_thumb() {
    let (mut app, h, form) = scene(100, 24);
    let target = make(&mut app, form, "Button", Rect::bounds(16, 24, 160, 24), &[]).unwrap();
    let pg = make(
        &mut app,
        form,
        "PropertyGrid",
        Rect::bounds(240, 24, 480, 144),
        &[],
    )
    .expect("the class is registered in the test build");
    app.with_taken_as::<crate::propgrid::PropertyGrid, _>(pg, |_, g| {
        g.set_selected_object(Some(target))
    });
    app.pump(4);
    let s = h.screen();
    assert!(
        s.contains('▾') && !s.contains("v Appearance") && !s.contains("[Cat]"),
        "chevrons, no letters or brackets:\n{s}"
    );
    let right = 240 / 8 + 480 / 8 - 1;
    let thumb = (0..24)
        .filter(|r| h.cell(right, *r).is_some_and(|x| x.ch == '┃'))
        .count();
    assert!(thumb > 0, "a thumb on the right edge:\n{s}");
    assert!(!s.contains('#'), "and no `#`:\n{s}");
}

#[cfg(feature = "code-editor-rust")]
#[test]
fn a_code_editor_has_fold_chevrons_and_a_band_on_the_caret_line() {
    let (mut app, h, form) = scene(100, 24);
    let id = make(
        &mut app,
        form,
        "CodeEdit",
        Rect::bounds(16, 24, 480, 192),
        &[("Lines", strings(&["fn main() {", "    let x = 1;", "}"]))],
    )
    .expect("the class is registered in the test build");
    if let Some(e) = app.get_mut::<crate::extra::codeedit::CodeEdit>(id) {
        e.set_language(crate::extra::codeedit::CodeLanguage::Rust);
    }
    app.set_focus(id);
    app.pump(4);
    let s = h.screen();
    assert!(
        s.contains('▾') || s.contains('▸'),
        "a fold chevron, not a letter:\n{s}"
    );
    let line0 = h.cell(20, 1).unwrap().bg;
    let line1 = h.cell(20, 2).unwrap().bg;
    assert_ne!(line0, line1, "the caret's line is a band");
}

#[cfg(feature = "grid-extras")]
#[test]
fn a_progress_column_of_a_grid_is_a_bar() {
    let (mut app, h, form) = scene(100, 16);
    let g = make(
        &mut app,
        form,
        "StringGrid",
        Rect::bounds(16, 24, 400, 96),
        &[
            ("DefaultRowHeight", Value::Int(24)),
            ("DefaultColWidth", Value::Int(96)),
        ],
    )
    .expect("the class is registered in the test build");
    {
        let Some(sg) = app.get_mut::<StringGrid>(g) else {
            return;
        };
        sg.set_col_count(2);
        sg.set_row_count(3);
        for r in 0..3 {
            sg.set_cell(0, r, format!("row {r}"));
            sg.set_cell(
                1,
                r,
                if r == 1 {
                    "100".to_string()
                } else {
                    "30".to_string()
                },
            );
        }
        for i in 0..2 {
            let c = sg.columns_mut().add();
            c.width = 96;
            if i == 0 {
                c.style = crate::grids::ColumnStyle::Progress;
            }
        }
    }
    app.pump(4);
    let s = h.screen();
    assert!(!s.contains('#'), "no `#####`:\n{s}");
    let full = (0..100)
        .filter(|c| {
            h.cell(*c, 2)
                .is_some_and(|x| x.bg.2 > x.bg.0.saturating_add(80))
        })
        .count();
    assert!(
        full >= 6,
        "a full bar in the accent on the 100% row: {full}\n{s}"
    );
}

// ----- round 3: color lists, narrow calculators, edit buttons, markdown, code editor -----

#[test]
fn a_color_list_has_a_row_for_each_color() {
    let (mut app, h, form) = scene(80, 14);
    let _ = make(
        &mut app,
        form,
        "ColorListBox",
        Rect::bounds(16, 24, 224, 192),
        &[],
    )
    .expect("the class is registered in the test build");
    app.pump(3);
    let s = h.screen();
    let rows: Vec<usize> = ["clBlack", "clMaroon", "clGreen", "clOlive"]
        .iter()
        .map(|n| {
            s.lines()
                .position(|l| l.contains(n))
                .unwrap_or_else(|| panic!("{n}:\n{s}"))
        })
        .collect();
    assert_eq!(
        (rows[1], rows[2], rows[3]),
        (rows[0] + 1, rows[0] + 2, rows[0] + 3),
        "one row each:\n{s}"
    );
    let (c, row) = h.find("clMaroon").unwrap();
    assert_eq!(
        h.cell(c - 3, row).unwrap().bg,
        Rgb(128, 0, 0),
        "a two-cell swatch of the color before the name"
    );
}

#[test]
fn a_narrow_calculator_edit_shows_all_the_digits() {
    let (mut app, h, form) = scene(60, 8);
    let _ = make(
        &mut app,
        form,
        "CalcEdit",
        Rect::bounds(16, 24, 96, 24),
        &[("Value", Value::Float(42.5))],
    )
    .expect("the class is registered in the test build");
    make(
        &mut app,
        form,
        "CalcEdit",
        Rect::bounds(16, 72, 96, 24),
        &[("Value", Value::Float(123456.789))],
    );
    app.pump(3);
    let s = h.screen();
    assert!(
        s.contains("42.50") && s.contains("123456.79") && !s.contains('…'),
        "no digit lost:\n{s}"
    );
}

#[test]
fn file_name_edit_button_is_an_ellipsis_glyph_on_a_key_cap() {
    let (mut app, h, form) = scene(100, 10);
    let _ = make(
        &mut app,
        form,
        "FileNameEdit",
        Rect::bounds(16, 24, 320, 24),
        &[("Text", Value::Str("a.rs".into()))],
    )
    .expect("the class is registered in the test build");
    app.pump(3);
    let s = h.screen();
    assert!(
        s.contains('⋯') && !s.contains("..."),
        "an ellipsis glyph, not three dots:\n{s}"
    );
    let (c, row) = h.find("⋯").unwrap();
    let field = h.cell(5, row).unwrap();
    assert_ne!(
        h.cell(c, row).unwrap().bg,
        field.bg,
        "on a key cap above the field"
    );
}

#[test]
fn a_thin_strip_over_text_is_its_underline_not_a_rule() {
    let mut g = Grid::new(20, 3, Cell::blank(Rgb(0, 0, 0), Rgb(255, 255, 255)));
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.text_out(Point::new(8, 24), "link", &Font::default(), Color::BLACK);
        // 24 pixels a row: the strip at the bottom of the row, and one through its middle.
        c.fill_rect(Rect::bounds(8, 24 + 22, 32, 1), Color::BLACK);
    }
    let l = g.at(1, 1);
    assert_eq!(l.ch, 'l', "the letter stays");
    assert!(
        l.attrs & cell::attr::UNDERLINE != 0 && l.attrs & cell::attr::STRIKE == 0,
        "underlined: {l:?}"
    );
    let mut g = Grid::new(20, 3, Cell::blank(Rgb(0, 0, 0), Rgb(255, 255, 255)));
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.text_out(Point::new(8, 24), "gone", &Font::default(), Color::BLACK);
        c.fill_rect(Rect::bounds(8, 24 + 12, 32, 1), Color::BLACK);
    }
    assert!(
        g.at(1, 1).attrs & cell::attr::STRIKE != 0,
        "struck: {:?}",
        g.at(1, 1)
    );
}

#[cfg(feature = "code-editor-core")]
#[test]
fn a_markdown_view_has_accent_headings_underlined_links_and_rows_a_line_high() {
    let (mut app, h, form) = scene(80, 14);
    let lines = [
        "# Title",
        "",
        "A [link](https://x.org) and `code`.",
        "",
        "- one",
        "- two",
    ];
    let _ = make(
        &mut app,
        form,
        "MarkdownView",
        Rect::bounds(16, 24, 480, 240),
        &[("Lines", strings(&lines))],
    )
    .expect("the class is registered in the test build");
    app.pump(4);
    let s = h.screen();
    let (c, row) = h.find("Title").unwrap_or_else(|| panic!("Title:\n{s}"));
    let heading = h.cell(c, row).unwrap();
    assert!(
        super::term_compat::contrast(heading.fg, heading.bg) >= 4.5,
        "a heading reads on the page: {heading:?}"
    );
    assert_ne!(
        heading.fg,
        rgb_of(Color::WINDOW_TEXT),
        "and is not the text color"
    );
    let (lc, lr) = h.find("link").unwrap();
    let l = h.cell(lc, lr).unwrap();
    assert_eq!(l.ch, 'l', "the link text is there: {s}");
    assert!(
        l.attrs & cell::attr::UNDERLINE != 0 && l.attrs & cell::attr::STRIKE == 0,
        "underlined, not struck: {l:?}"
    );
    let (_, r1) = h.find("one").unwrap();
    let (_, r2) = h.find("two").unwrap();
    assert_eq!(r2, r1 + 1, "list items on consecutive rows:\n{s}");
}

#[cfg(feature = "code-editor-rust")]
#[test]
fn a_code_editor_marks_diagnostics_in_the_gutter_and_keeps_the_first_letter_under_the_caret() {
    use crate::extra::codeedit::{
        CodeEdit, CodeLanguage, DiagnosticSeverity, EditorDiagnostic, TextRange,
    };
    let (mut app, h, form) = scene(100, 12);
    let id = make(
        &mut app,
        form,
        "CodeEdit",
        Rect::bounds(16, 24, 480, 192),
        &[("Lines", strings(&["// top", "let a = 1;", "bad();"]))],
    )
    .expect("the class is registered in the test build");
    if let Some(e) = app.get_mut::<CodeEdit>(id) {
        e.set_language(CodeLanguage::Rust);
        e.set_diagnostics(vec![EditorDiagnostic {
            range: TextRange::on_line(2, 0, 3),
            severity: DiagnosticSeverity::Error,
            message: "no".into(),
            source: None,
            code: None,
            related: Vec::new(),
        }]);
    }
    app.set_focus(id);
    app.pump(4);
    let s = h.screen();
    assert!(
        s.contains("// top"),
        "the caret does not replace the first letter:\n{s}"
    );
    let dots: Vec<(usize, usize)> = (0..12)
        .flat_map(|r| (0..12).map(move |c| (c, r)))
        .filter(|(c, r)| h.cell(*c, *r).is_some_and(|x| x.ch == '●'))
        .collect();
    assert_eq!(dots.len(), 1, "a dot for the error line:\n{s}");
    let line3 = h.find("bad").unwrap().1;
    assert_eq!(dots[0].1, line3, "on the line of the diagnostic");
}

/// The first row of a thumb in column `col` (the `┃` of the thumb on a frame), if it shows.
fn thumb_top(h: &HeadlessHandle, col: usize, rows: usize) -> Option<usize> {
    (0..rows).find(|r| h.cell(col, *r).is_some_and(|x| x.ch == '┃'))
}

#[cfg(feature = "code-editor-core")]
#[test]
fn a_code_editor_has_a_frame_and_a_thumb_on_it_that_pages_and_drags() {
    use crate::extra::codeedit::CodeEdit;
    let (mut app, h, form) = scene(80, 14);
    let lines: Vec<String> = (0..60).map(|i| format!("let line_{i} = {i};")).collect();
    let id = make(
        &mut app,
        form,
        "CodeEdit",
        Rect::bounds(16, 24, 480, 288),
        &[("Lines", Value::List(lines))],
    )
    .expect("the class is registered in the test build");
    app.pump(4);
    let s = h.screen();
    assert_eq!(h.cell(2, 1).unwrap().ch, '┌', "a frame on the editor:\n{s}");
    assert_eq!(h.cell(61, 12).unwrap().ch, '┘', "all around it:\n{s}");
    assert!(s.contains("line_0"), "the text is inside the frame:\n{s}");
    let rows = |a: &App| a.get::<CodeEdit>(id).unwrap().scroll_extent();
    assert_eq!(rows(&app).1, 10, "two rows of the editor are the frame");
    let top = thumb_top(&h, 61, 14)
        .unwrap_or_else(|| panic!("a thumb on the right edge of the frame:\n{s}"));
    // A press below the thumb pages down.
    h.click(61, 11);
    app.pump(4);
    let after = rows(&app).0;
    assert!(after >= 8, "a page down: {after}");
    // The thumb follows, and a drag moves it.
    let moved = thumb_top(&h, 61, 14).unwrap();
    assert!(moved > top, "the thumb moved: {top} -> {moved}");
    h.mouse_down(61, moved as i32);
    app.pump(2);
    h.mouse_drag(61, 11);
    app.pump(3);
    h.mouse_up(61, 11);
    app.pump(3);
    assert!(
        rows(&app).0 > after,
        "a drag scrolls: {} -> {}",
        after,
        rows(&app).0
    );
    // A click on the text is the editor's own: the frame inset is not a shift (the caret lands on the line pressed).
    h.click(12, 3);
    app.pump(3);
    let caret = app.get::<CodeEdit>(id).unwrap().caret();
    assert_eq!(
        caret.line,
        rows(&app).0 + 1,
        "the third row inside the frame is the second line shown: {caret:?}"
    );
}

#[cfg(feature = "code-editor-core")]
#[test]
fn a_markdown_view_has_a_frame_a_margin_and_a_thumb_that_drags() {
    use crate::extra::markdownview::MarkdownView;
    let (mut app, h, form) = scene(80, 14);
    let lines: Vec<String> = (0..40)
        .map(|i| format!("Paragraph number {i}.\n"))
        .collect();
    let id = make(
        &mut app,
        form,
        "MarkdownView",
        Rect::bounds(16, 24, 480, 288),
        &[("Lines", Value::List(lines))],
    )
    .expect("the class is registered in the test build");
    app.pump(4);
    let s = h.screen();
    assert_eq!(h.cell(2, 1).unwrap().ch, '┌', "a frame:\n{s}");
    let (c, _) = h
        .find("Paragraph number 0")
        .unwrap_or_else(|| panic!("text inside the frame:\n{s}"));
    assert!(
        c >= 4,
        "a margin between the frame and the text: column {c}\n{s}"
    );
    let ext = |a: &App| a.get::<MarkdownView>(id).unwrap().scroll_extent();
    assert_eq!(ext(&app).1, 10 * 24, "the rows inside the frame");
    let top = thumb_top(&h, 61, 14).unwrap_or_else(|| panic!("a thumb:\n{s}"));
    h.mouse_down(61, top as i32);
    app.pump(2);
    h.mouse_drag(61, top as i32 + 3);
    app.pump(3);
    h.mouse_up(61, top as i32 + 3);
    app.pump(3);
    let (off, ..) = ext(&app);
    assert!(off > 0 && off % 24 == 0, "dragged, by whole rows: {off}");
    assert!(thumb_top(&h, 61, 14).unwrap() > top, "the thumb follows");
    h.wheel(20, 5, -1);
    app.pump(3);
    assert_eq!(ext(&app).0 - off, 3 * 24, "a wheel notch is three rows");
}

#[cfg(feature = "richtext")]
#[test]
fn a_rich_view_has_a_frame_a_margin_and_a_thumb_that_pages_and_drags() {
    use crate::extra::richtext::RichView;
    let (mut app, h, form) = scene(80, 14);
    let id = make(
        &mut app,
        form,
        "RichView",
        Rect::bounds(16, 24, 480, 288),
        &[],
    )
    .expect("the class is registered in the test build");
    let rtf = format!(
        "{{\\rtf1\\ansi {}}}",
        (0..40)
            .map(|i| format!("Line {i}\\par "))
            .collect::<String>()
    );
    app.get_mut::<RichView>(id).unwrap().load_rtf(&rtf);
    app.pump(4);
    let s = h.screen();
    assert_eq!(h.cell(2, 1).unwrap().ch, '┌', "a frame:\n{s}");
    let (c, _) = h
        .find("Line 0")
        .unwrap_or_else(|| panic!("text inside the frame:\n{s}"));
    assert!(
        c >= 4,
        "a margin between the frame and the text: column {c}\n{s}"
    );
    let top = thumb_top(&h, 61, 14).unwrap_or_else(|| panic!("a thumb:\n{s}"));
    h.click(61, 11);
    app.pump(4);
    let page = app.get::<RichView>(id).unwrap().scroll_pos();
    assert!(page >= 8 * 24, "a page down: {page}");
    let moved = thumb_top(&h, 61, 14).unwrap();
    assert!(moved > top, "the thumb follows: {top} -> {moved}");
    h.mouse_down(61, moved as i32);
    app.pump(2);
    h.mouse_drag(61, 11);
    app.pump(3);
    h.mouse_up(61, 11);
    app.pump(3);
    assert!(
        app.get::<RichView>(id).unwrap().scroll_pos() > page,
        "a drag scrolls"
    );
    let (pos, view, total) = app.get::<RichView>(id).unwrap().scroll_extent();
    assert!(
        pos % 24 == 0 || pos == total - view,
        "by whole rows, or at the end: {pos} of {total} - {view}"
    );
}

#[cfg(feature = "code-editor-core")]
#[test]
fn a_markdown_heading_reads_on_every_color_depth() {
    for depth in [ColorDepth::True, ColorDepth::Ansi256, ColorDepth::Ansi16] {
        for dark in [true, false] {
            let (mut ws, h) = TuiWidgetset::headless(60, 8);
            // (These tests pin the classic look; the Textual one has tests of its own.)
            ws.set_theme(super::Theme::Classic);
            let mut ws = ws;
            ws.set_color_depth(depth);
            let mut app = App::new(Box::new(ws));
            if dark {
                use crate::styles::{StyleManager, builtin_dark};
                if !StyleManager::is_registered("System Dark") {
                    StyleManager::register_style(builtin_dark());
                }
                StyleManager::set_style(&mut app, "System Dark");
            }
            let form = app.create_form::<Form>();
            app.form_mut(form)
                .unwrap()
                .ctl_mut()
                .set_size(60 * 8, 8 * 24);
            app.set_main_form(Some(form.id()));
            app.show_form(form.id());
            let _ = make(
                &mut app,
                form.id(),
                "MarkdownView",
                Rect::bounds(16, 24, 400, 144),
                &[("Lines", strings(&["# Heading", "", "text"]))],
            )
            .expect("the class is registered in the test build");
            app.pump(4);
            let (c, r) = h.find("Heading").unwrap();
            let x = h.cell(c, r).unwrap();
            let ratio = super::term_compat::contrast(x.fg, x.bg);
            assert!(
                ratio >= 4.5,
                "{depth:?} dark={dark}: the heading is {:?} on {:?}, {ratio:.2}:1",
                x.fg,
                x.bg
            );
        }
    }
}

#[cfg(feature = "code-editor-rust")]
#[test]
fn a_code_lens_row_does_not_shift_the_lines_below_it() {
    use crate::extra::codeedit::{CodeEdit, CodeLanguage, Decorations, VirtualLine};
    let (mut app, h, form) = scene(100, 30);
    let lines: Vec<String> = (1..=40).map(|i| format!("// line {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let id = make(
        &mut app,
        form,
        "CodeEdit",
        Rect::bounds(16, 24, 720, 400),
        &[("Lines", strings(&refs))],
    )
    .expect("the class is registered in the test build");
    if let Some(e) = app.get_mut::<CodeEdit>(id) {
        e.set_language(CodeLanguage::Rust);
        e.set_decorations(
            "lens",
            Decorations {
                virtual_lines: vec![VirtualLine::new(5, "Run")],
                ..Default::default()
            },
        );
    }
    app.set_focus(id);
    app.pump(4);
    let s = h.screen();
    // A row of the editor that does not fit whole is cut, not drawn over the row above it.
    let nums: Vec<usize> = s
        .lines()
        .filter_map(|l| l.split("// line ").nth(1))
        .filter_map(|t| t.split_whitespace().next()?.parse().ok())
        .collect();
    assert!(
        nums.windows(2).all(|w| w[1] == w[0] + 1),
        "the lines follow each other {nums:?}:\n{s}"
    );
}
