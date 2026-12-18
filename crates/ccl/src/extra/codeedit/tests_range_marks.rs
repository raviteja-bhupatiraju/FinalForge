//! Range marks: colored underlines over text ranges, in decoration layers (Tasks 1-3 of the borrow visualization).

use super::tests::rust;
use super::*;

fn p(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

fn type_str(app: &mut App, e: &mut CodeEdit, s: &str) {
    for ch in s.chars() {
        if ch == '\n' {
            e.new_line(app);
        } else {
            e.type_char(app, ch);
        }
    }
}

fn marks(v: Vec<RangeMark>) -> Decorations {
    Decorations {
        marks: v,
        ..Default::default()
    }
}

fn mark(line: usize, a: usize, b: usize, role: MarkRole, prio: i32) -> RangeMark {
    RangeMark::new(TextRange::on_line(line, a, b), role, MarkStyle::Solid).with_priority(prio)
}

#[test]
fn range_marks_follow_edits_like_diagnostics() {
    let (mut app, mut e) = rust("let a = 1;\nlet b = a;");
    e.set_decorations(
        "own",
        marks(vec![
            RangeMark::new(
                TextRange::on_line(1, 8, 9),
                MarkRole::Moved,
                MarkStyle::Solid,
            )
            .with_hover("`a` moved here"),
        ]),
    );
    e.set_caret(p(1, 0), false);
    type_str(&mut app, &mut e, "  ");
    assert_eq!(
        e.decorations("own").unwrap().marks[0].range,
        TextRange::on_line(1, 10, 11)
    );
    e.set_caret(p(0, 0), false);
    e.new_line(&mut app);
    assert_eq!(
        e.decorations("own").unwrap().marks[0].range,
        TextRange::on_line(2, 10, 11)
    );
}

#[test]
fn a_mark_whose_text_is_deleted_is_dropped() {
    let (mut app, mut e) = rust("let a = 1;\nlet b = a;");
    e.set_decorations("own", marks(vec![mark(1, 8, 9, MarkRole::Moved, 0)]));
    e.set_caret(p(1, 8), false);
    e.set_caret(p(1, 9), true);
    e.delete_selection(&mut app);
    assert!(e.decorations("own").is_none_or(|d| d.marks.is_empty()));
}

#[test]
fn overlapping_marks_resolve_by_priority_then_layer_order() {
    let (_app, mut e) = rust("0123456789abcdef");
    e.set_decorations("a", marks(vec![mark(0, 0, 10, MarkRole::BorrowShared, 1)]));
    e.set_decorations("b", marks(vec![mark(0, 4, 6, MarkRole::Conflict, 5)]));
    e.set_decorations("c", marks(vec![mark(0, 8, 12, MarkRole::Live, 1)]));
    let segs: Vec<(usize, usize, MarkColor)> = e
        .mark_segments(0)
        .iter()
        .map(|s| (s.start, s.end, s.color))
        .collect();
    use MarkColor::Role;
    assert_eq!(
        segs,
        [
            (0, 4, Role(MarkRole::BorrowShared)),
            (4, 6, Role(MarkRole::Conflict)),
            (6, 8, Role(MarkRole::BorrowShared)),
            (8, 12, Role(MarkRole::Live)),
        ]
    );
}

#[test]
fn multi_line_and_empty_marks_cover_the_right_columns() {
    let (_app, mut e) = rust("abcdefgh\nxy\nlmnop");
    e.set_decorations(
        "m",
        marks(vec![RangeMark::new(
            TextRange::new(p(0, 4), p(2, 3)),
            MarkRole::Live,
            MarkStyle::Wavy,
        )]),
    );
    let cols = |e: &CodeEdit, l| -> Vec<(usize, usize)> {
        e.mark_segments(l)
            .iter()
            .map(|s| (s.start, s.end))
            .collect()
    };
    assert_eq!(cols(&e, 0), [(4, 8)]);
    assert_eq!(cols(&e, 1), [(0, 2)]);
    assert_eq!(cols(&e, 2), [(0, 3)]);
    assert_eq!(e.mark_segments(0)[0].style, MarkStyle::Wavy);
    e.set_decorations(
        "m",
        marks(vec![RangeMark::new(
            TextRange::new(p(1, 2), p(1, 2)),
            MarkRole::Related,
            MarkStyle::Dotted,
        )]),
    );
    assert_eq!(cols(&e, 1), [(2, 3)]);
}

#[test]
fn range_marks_at_lists_hover_texts_by_priority() {
    let (_app, mut e) = rust("let value = 1;");
    e.set_decorations(
        "m",
        marks(vec![
            mark(0, 4, 9, MarkRole::Live, 0).with_hover("low"),
            mark(0, 4, 9, MarkRole::BorrowMut, 3).with_hover("high"),
            mark(0, 4, 9, MarkRole::Moved, 9),
        ]),
    );
    let hovers: Vec<String> = e
        .range_marks_at(p(0, 5))
        .into_iter()
        .map(|(_, m)| m.hover)
        .collect();
    assert_eq!(hovers, ["high", "low"]);
    assert!(e.range_marks_at(p(0, 12)).is_empty());
}

#[test]
fn a_marks_only_layer_is_a_layer_and_no_marks_cost_nothing() {
    assert!(Decorations::default().is_empty());
    let (mut app, mut e) = rust("let a = 1;");
    e.set_decorations("m", marks(vec![mark(0, 4, 5, MarkRole::Live, 0)]));
    assert_eq!(e.decoration_layers(), ["m"]);
    e.clear_decorations("m");
    assert!(e.decoration_layers().is_empty());
    e.set_decorations(
        "g",
        Decorations {
            gutter: vec![GutterMark::new(0, GutterGlyph::Dot, Color::Rgb(1, 2, 3))],
            ..Default::default()
        },
    );
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "x\n");
    assert!(e.decorations("g").unwrap().marks.is_empty());
}

#[test]
fn every_theme_gives_marks_distinct_colors() {
    let roles = [
        MarkRole::Live,
        MarkRole::BorrowShared,
        MarkRole::BorrowMut,
        MarkRole::Moved,
        MarkRole::Conflict,
        MarkRole::Related,
    ];
    for t in [
        EditorTheme::light(),
        EditorTheme::dark(),
        EditorTheme::high_contrast(true),
        EditorTheme::high_contrast(false),
    ] {
        let mut cs: Vec<String> = roles
            .iter()
            .map(|r| format!("{:?}", t.mark_color(MarkColor::Role(*r))))
            .collect();
        cs.sort_unstable();
        cs.dedup();
        assert_eq!(cs.len(), 6);
        assert_ne!(t.mark_color(MarkColor::Role(MarkRole::Live)), t.background);
    }
    let light = EditorTheme::light();
    assert_eq!(
        light.mark_color(MarkColor::Role(MarkRole::Conflict)),
        light.error
    );
    assert_eq!(
        light.mark_color(MarkColor::Role(MarkRole::Related)),
        light.info
    );
    assert_eq!(
        light.mark_color(MarkColor::Rgb(Color::Rgb(1, 2, 3))),
        Color::Rgb(1, 2, 3)
    );
}

fn paint_ops(e: &mut CodeEdit) -> Vec<String> {
    let mut c = crate::graphics::RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 600, 300),
    };
    e.paint(&mut c, &info);
    c.ops
}

#[test]
fn range_marks_are_painted_under_the_text() {
    let (_app, mut e) = rust("let v = 1;\nlet w = v;\n");
    e.ctl.set_bounds(0, 0, 600, 300);
    e.ctl.focused = true;
    let want = e.effective_theme().mark_borrow.to_rfm();
    e.set_decorations("m", marks(vec![mark(0, 4, 5, MarkRole::BorrowShared, 0)]));
    let ops = paint_ops(&mut e);
    assert!(
        ops.iter()
            .any(|o| o.starts_with("line") && o.ends_with(&want)),
        "{ops:?}"
    );
    e.clear_decorations("m");
    let ops = paint_ops(&mut e);
    assert!(
        !ops.iter()
            .any(|o| o.starts_with("line") && o.ends_with(&want))
    );
}

#[test]
fn hovering_a_mark_shows_its_text() {
    let (_app, mut e) = rust("let v = 1;");
    let text = "`v` borrowed (shared) until line 3";
    e.set_decorations(
        "m",
        marks(vec![
            mark(0, 4, 5, MarkRole::BorrowShared, 0).with_hover(text),
        ]),
    );
    e.show_hover(p(0, 4), "");
    assert!(e.hover_visible());
    assert_eq!(e.hover_lines()[0], text);
    e.set_diagnostics(vec![EditorDiagnostic {
        range: TextRange::on_line(0, 4, 5),
        severity: DiagnosticSeverity::Error,
        message: "bad".into(),
        source: None,
        code: None,
        related: Vec::new(),
    }]);
    e.show_hover(p(0, 4), "**doc**");
    let lines = e.hover_lines();
    assert_eq!(lines[0], "bad");
    assert_eq!(lines[1], text);
    assert_eq!(lines[2], "---");
    assert_eq!(lines[3], "doc");
}

#[test]
fn same_file_related_ranges_follow_edits_and_others_stay() {
    let (mut app, mut e) = rust("let v = 1;\nf(v);");
    let other = std::path::PathBuf::from("C:\\other.rs");
    e.set_diagnostics(vec![EditorDiagnostic {
        range: TextRange::on_line(1, 0, 2),
        severity: DiagnosticSeverity::Error,
        message: "bad".into(),
        source: Some("rustc".into()),
        code: Some("E0502".into()),
        related: vec![
            RelatedInfo {
                file: None,
                range: TextRange::on_line(0, 4, 5),
                message: "immutable borrow occurs here".into(),
            },
            RelatedInfo {
                file: Some(other.clone()),
                range: TextRange::on_line(0, 4, 5),
                message: "defined here".into(),
            },
        ],
    }]);
    e.set_caret(p(0, 0), false);
    type_str(&mut app, &mut e, "xx");
    let d = &e.diagnostics()[0];
    assert_eq!(d.related[0].range, TextRange::on_line(0, 6, 7));
    assert_eq!(d.related[1].range, TextRange::on_line(0, 4, 5));
    assert_eq!(d.related[1].file.as_deref(), Some(other.as_path()));
}

#[test]
fn range_marks_keep_dotted_broken_on_a_character_canvas() {
    let (_app, mut e) = rust("let value = 1;\n");
    e.ctl.set_bounds(0, 0, 600, 300);
    let want = e.effective_theme().mark_borrow.to_rfm();
    let strokes = |e: &mut CodeEdit, style| {
        e.set_decorations(
            "m",
            marks(vec![RangeMark::new(
                TextRange::on_line(0, 4, 10),
                MarkRole::BorrowShared,
                style,
            )]),
        );
        let ops = paint_ops(e);
        assert!(e.coarse.get());
        ops.into_iter()
            .filter(|o| o.starts_with("line") && o.ends_with(&want))
            .count()
    };
    assert_eq!(strokes(&mut e, MarkStyle::Solid), 1);
    assert_eq!(strokes(&mut e, MarkStyle::Wavy), 1);
    assert_eq!(strokes(&mut e, MarkStyle::Dotted), 3);
}

#[test]
fn a_character_mark_in_the_error_color_replaces_the_error_dot() {
    use super::tests_support::{count_color, editor, paint};
    let (_app, mut e) = editor(CodeLanguage::Rust, "let a = 1;\nlet b = a;", 400, 200);
    e.set_diagnostics(vec![EditorDiagnostic {
        range: TextRange::on_line(1, 8, 9),
        severity: DiagnosticSeverity::Error,
        message: String::new(),
        source: None,
        code: None,
        related: Vec::new(),
    }]);
    let red = e.effective_theme().error;
    let dot = |e: &CodeEdit| count_color(&paint(e), "fill", red);
    let with_dot = dot(&e);
    let glyph = |color| Decorations {
        gutter: vec![GutterMark::new(1, GutterGlyph::Char('?'), color)],
        ..Default::default()
    };
    e.set_decorations("borrow", glyph(red));
    assert_eq!(
        dot(&e),
        with_dot - 2,
        "the dot (two rectangles) hid the mark"
    );
    e.set_decorations("borrow", glyph(Color::Rgb(1, 2, 3)));
    assert_eq!(dot(&e), with_dot, "a mark in another color leaves the dot");
}
