//! `CellCanvas`: rectangles, frames, text, clips, strips, bars and underlines drawn on a grid of cells.

use super::canvas::{CellCanvas, box_glyph};
use super::cell::*;
use super::tests::*;
use super::*;
use crate::graphics::{Canvas, PenStyle};

#[test]
fn rectangles_are_cells_and_neighbors_share_edges() {
    let mut g = canvas_grid(20, 6);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.fill_rect(Rect::bounds(0, 0, 100, 48), Color::Rgb(10, 20, 30));
        c.fill_rect(Rect::bounds(100, 0, 40, 48), Color::Rgb(200, 0, 0));
    }
    assert_eq!(g.at(0, 0).bg, Rgb(10, 20, 30));
    assert_eq!(
        g.at(12, 1).bg,
        Rgb(10, 20, 30),
        "100 px is 12.5 cells: the rounded edge"
    );
    assert_eq!(g.at(13, 1).bg, Rgb(200, 0, 0));
    assert_eq!(g.at(17, 1).bg, Rgb(200, 0, 0));
    assert_eq!(g.at(18, 1).bg, Rgb(240, 240, 240));
    assert_eq!(g.at(0, 2).bg, Rgb(240, 240, 240), "two rows tall");
}

#[test]
fn frames_are_box_drawing_and_lines_join() {
    let mut g = canvas_grid(20, 8);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.frame_rect(Rect::bounds(0, 0, 160, 144), Color::BLACK);
        c.line(
            Point::new(0, 72),
            Point::new(160, 72),
            Color::BLACK,
            PenStyle::Solid,
        );
        c.line(
            Point::new(80, 0),
            Point::new(80, 144),
            Color::BLACK,
            PenStyle::Solid,
        );
    }
    assert_eq!(g.row_text(0), "┌─────────┬────────┐");
    assert_eq!(g.row_text(3), "├─────────┼────────┤");
    assert_eq!(g.row_text(5), "└─────────┴────────┘");
    let mut g = canvas_grid(10, 5);
    CellCanvas::new(&mut g, FrameStyle::Rounded)
        .frame_rect(Rect::bounds(0, 0, 80, 72), Color::BLACK);
    assert_eq!(
        (g.at(0, 0).ch, g.at(9, 0).ch, g.at(0, 2).ch, g.at(9, 2).ch),
        ('╭', '╮', '╰', '╯')
    );
    assert_eq!(box_glyph(1 | 2, FrameStyle::Double), '║');
    let mut g = canvas_grid(10, 5);
    CellCanvas::new(&mut g, FrameStyle::Ascii).frame_rect(Rect::bounds(0, 0, 80, 64), Color::BLACK);
    assert_eq!(g.row_text(0), "+--------+");
}

#[test]
fn small_frames_are_brackets_and_a_check_box_is_three_cells() {
    let mut g = canvas_grid(30, 3);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.fancy = false;
        c.frame_rect(Rect::bounds(0, 0, 160, 24), Color::BLACK);
        c.frame_rect(Rect::bounds(0, 32, 13, 13), Color::BLACK);
        c.text_out(Point::new(17, 32), "Label", &Font::default(), Color::BLACK);
    }
    assert_eq!(
        g.row_text(0),
        format!("[{}]", " ".repeat(18)),
        "no colors: brackets"
    );
    assert_eq!(g.row_text(1), "[ ] Label", "the caption starts after a gap");
}

#[test]
fn text_is_cells_with_colors_styles_and_wide_characters() {
    let mut g = canvas_grid(20, 3);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        let font = Font {
            style: EnumSet::empty()
                .with(FontStyle::Bold)
                .with(FontStyle::Underline),
            ..Font::default()
        };
        c.fill_rect(Rect::bounds(0, 0, 160, 16), Color::Rgb(0, 0, 80));
        c.text_out(
            Point::new(8, 0),
            "ab\u{4e2d}c",
            &font,
            Color::Rgb(255, 255, 0),
        );
        assert_eq!(
            c.text_extent("ab\u{4e2d}c", &font),
            Size::new(40, 24),
            "a wide character is two cells"
        );
    }
    assert_eq!(g.row_text(0), " ab\u{4e2d}c");
    assert_eq!(g.at(1, 0).fg, Rgb(255, 255, 0));
    assert_eq!(
        g.at(1, 0).bg,
        Rgb(0, 0, 80),
        "the text keeps the background"
    );
    assert_eq!(g.at(1, 0).attrs, attr::BOLD | attr::UNDERLINE);
    assert_eq!(g.at(3, 0).width, 2);
    assert_eq!(g.at(4, 0).width, 0, "the second half");
    // Overwriting half of a wide character mends it.
    g.put(4, 0, 'x', Rgb(0, 0, 0), 0);
    assert_eq!(g.at(3, 0).ch, ' ');
    assert_eq!(g.at(4, 0).ch, 'x');
}

#[test]
fn clips_cut_the_painting() {
    let mut g = canvas_grid(20, 3);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.set_clip(Some(Rect::new(16, 0, 64, 16)));
        c.fill_rect(Rect::bounds(0, 0, 160, 48), Color::BLACK);
        c.text_out(
            Point::new(0, 0),
            "abcdefghij",
            &Font::default(),
            Color::WHITE,
        );
    }
    assert_eq!(g.at(1, 0).bg, Rgb(240, 240, 240), "outside the clip");
    assert_eq!(g.at(2, 0).bg, Rgb(0, 0, 0));
    assert_eq!(g.at(7, 0).bg, Rgb(0, 0, 0));
    assert_eq!(g.at(8, 0).bg, Rgb(240, 240, 240));
    assert_eq!(g.row_text(0).trim(), "cdefgh");
    assert_eq!(g.at(2, 1).bg, Rgb(240, 240, 240), "and below it");
}

#[test]
fn strips_ellipses_and_images_use_half_blocks() {
    let mut g = canvas_grid(10, 4);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.fill_rect(Rect::bounds(0, 4, 40, 4), Color::Rgb(0, 100, 0));
        c.fill_ellipse(Rect::bounds(48, 0, 24, 32), Color::Rgb(100, 0, 0));
    }
    assert_eq!(g.at(2, 0).ch, '▀', "a thin strip in the upper half");
    assert_eq!(g.at(2, 0).fg, Rgb(0, 100, 0));
    assert_eq!(
        g.at(7, 0).bg,
        Rgb(100, 0, 0),
        "the middle of the ellipse is filled"
    );
    let mut img = crate::graphics::Image::filled(8, 24, 0xFF00FF00);
    for y in 12..24 {
        for x in 0..8 {
            img.pixels[(y * 8 + x) as usize] = 0xFF0000FF;
        }
    }
    let mut g = canvas_grid(4, 2);
    CellCanvas::new(&mut g, FrameStyle::Light).draw_image(Point::new(8, 0), &img);
    let c = g.at(1, 0);
    assert_eq!(
        (c.ch, c.fg, c.bg),
        ('▀', Rgb(0, 255, 0), Rgb(0, 0, 255)),
        "top pixels over bottom pixels"
    );
}

#[test]
fn a_caret_is_reported_not_drawn() {
    let mut g = canvas_grid(10, 2);
    let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
    c.line(
        Point::new(24, 0),
        Point::new(24, 23),
        Color::WINDOW_TEXT,
        PenStyle::Solid,
    );
    assert_eq!(c.caret, Some((3, 0)));
    assert_eq!(g.row_text(0), "");
}

#[test]
fn a_bar_ends_on_an_eighth_of_a_cell() {
    let mut g = canvas_grid(40, 2);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.frame_rect(
            Rect::bounds(0, 0, 288, 24),
            Color::System(SystemColor::BtnShadow),
        );
        c.fill_rect(Rect::bounds(1, 1, 100, 22), Color::HIGHLIGHT);
    }
    assert_eq!(
        g.at(0, 0).bg,
        rgb_of(Color::HIGHLIGHT),
        "the fill starts at the first cell, no bracket"
    );
    assert_eq!(g.at(11, 0).bg, rgb_of(Color::HIGHLIGHT));
    assert_eq!(
        (g.at(12, 0).ch, g.at(12, 0).fg),
        ('\u{258b}', rgb_of(Color::HIGHLIGHT)),
        "101 px is 12 cells and five eighths"
    );
    assert_ne!(g.at(13, 0).bg, rgb_of(Color::HIGHLIGHT));
}

#[test]
fn a_squiggle_is_on_the_row_of_its_letters_wherever_the_line_sits_in_the_cell() {
    let red = Color::Rgb(220, 40, 40);
    for top in [0, 5, 11, 12, 18, 24 + 7] {
        let mut g = canvas_grid(20, 4);
        {
            let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
            c.curly = true;
            c.text_out(Point::new(0, top), "word", &Font::default(), Color::BLACK);
            c.line(
                Point::new(0, top + 23),
                Point::new(2, top + 21),
                red,
                PenStyle::Solid,
            );
        }
        let row = (0..4).find(|&r| g.at(0, r).ch == 'w').unwrap();
        assert_ne!(g.at(0, row).attrs & attr::CURLY, 0, "top {top}");
    }
}

#[test]
fn squiggles_without_curly_underlines_are_plain_underlines_not_blocks() {
    let red = Color::Rgb(220, 40, 40);
    for curly in [false, true] {
        let mut g = canvas_grid(20, 2);
        {
            let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
            c.curly = curly;
            c.text_out(
                Point::new(0, 0),
                "let x = 1;",
                &Font::default(),
                Color::BLACK,
            );
            // The editor's zigzag under the first 5 cells, 2px steps at the bottom of the row.
            (0..20).for_each(|i| {
                let (a, b) = (i * 2, i * 2 + 2);
                let (ya, yb) = if i % 2 == 0 { (21, 19) } else { (19, 21) };
                c.line(Point::new(a, ya), Point::new(b, yb), red, PenStyle::Solid);
            });
        }
        assert!(
            g.cells.iter().all(|c| !"▀▄".contains(c.ch)),
            "no half blocks (curly {curly})"
        );
        let mark = if curly { attr::CURLY } else { attr::UNDERLINE };
        assert_eq!(g.at(0, 0).ch, 'l');
        assert_eq!(
            g.at(0, 0).attrs & mark,
            mark,
            "the letter is marked (curly {curly})"
        );
        assert_eq!(
            g.at(9, 0).attrs & mark,
            0,
            "only the cells under the zigzag"
        );
        assert_eq!(
            curly,
            g.at(0, 0).fg == Rgb(0, 0, 0),
            "plain underlines tint the letters"
        );
    }
}

#[test]
fn a_clip_owns_the_cells_its_fill_snaps_to() {
    // A control 17 px wide starting 5 px into a cell (the neighbor on the left owns that cell).
    let mut g = canvas_grid(8, 3);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.fill_rect(Rect::bounds(0, 0, 64, 72), Color::Rgb(1, 2, 3));
        let b = Rect::bounds(37, 24, 17, 24);
        c.set_clip_limit(Some(b));
        c.fill_rect(b, Color::Rgb(9, 9, 9));
        c.text_out(
            Point::new(37, 24),
            "WWWW",
            &Font::default(),
            Color::Rgb(250, 0, 0),
        );
        c.line(
            Point::new(36, 24),
            Point::new(36, 47),
            Color::Rgb(250, 0, 0),
            PenStyle::Solid,
        );
        c.line(
            Point::new(54, 24),
            Point::new(54, 47),
            Color::Rgb(250, 0, 0),
            PenStyle::Solid,
        );
    }
    for col in 0..8 {
        let owned = (5..7).contains(&col);
        let cell = g.at(col, 1);
        assert_eq!(cell.bg == Rgb(9, 9, 9), owned, "column {col} bg");
        assert!(
            owned || cell.ch == ' ',
            "no glyph outside the snapped cells, column {col}: {:?}",
            cell.ch
        );
    }
}
