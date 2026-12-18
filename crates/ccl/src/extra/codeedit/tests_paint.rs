//! What the code editor paints: sticky scroll, bracket levels, whitespace, guides, rulers, error lens, caret band and the highlight cache.

use super::tests_support::*;
use super::*;

#[test]
fn sticky_scroll_pins_the_enclosing_scopes() {
    let mut src = String::from("// comment\nimpl Thing {\n    fn method(&self) {\n");
    for i in 0..60 {
        src.push_str(&format!("        let x{i} = {i};\n"));
    }
    src.push_str("    }\n}\n");
    let (_, mut e) = editor(CodeLanguage::Rust, &src, 600, 200);
    e.set_sticky_scroll(true);
    assert!(e.sticky_lines().is_empty(), "nothing above the first line");
    e.scroll_to_line(30);
    assert_eq!(e.sticky_lines(), [1, 2]);
    let ops = paint(&e);
    assert!(
        ops.iter()
            .any(|o| o.starts_with("text") && o.contains("\"method\"")),
        "the header is drawn"
    );
    e.set_sticky_scroll(false);
    assert!(e.sticky_lines().is_empty());
}

#[test]
fn bracket_pairs_get_levels() {
    let (_, mut e) = editor(CodeLanguage::Rust, "fn f() { g(a[1]); }", 600, 100);
    let levels: Vec<(usize, usize)> = e
        .bracket_levels(0, 0)
        .iter()
        .map(|(_, c, l)| (*c, *l))
        .collect();
    // ( ) of f, { }, ( ) of g, [ ].
    assert_eq!(
        levels,
        [
            (4, 0),
            (5, 0),
            (7, 0),
            (10, 1),
            (12, 2),
            (14, 2),
            (15, 1),
            (18, 0)
        ]
    );
    e.set_bracket_pair_colors(true);
    let ops = paint(&e);
    let lvl2 = e.theme().bracket_pairs[2].to_rfm();
    assert!(
        ops.iter()
            .any(|o| o.starts_with("text") && o.contains("\"[\"") && o.contains(&lvl2)),
        "{ops:?}"
    );
}

#[test]
fn whitespace_is_drawn_as_dots() {
    let (_, mut e) = editor(CodeLanguage::None, "a b  c", 400, 100);
    let dots = |e: &CodeEdit| {
        paint(e)
            .iter()
            .filter(|o| o.starts_with("fill") && o.contains(&e.theme().whitespace.to_rfm()))
            .count()
    };
    assert_eq!(dots(&e), 0);
    e.set_show_whitespace(true);
    assert_eq!(dots(&e), 3);
}

#[test]
fn tabs_are_drawn_as_gaps_and_whitespace_shows_them() {
    let (_app, mut e) = editor(CodeLanguage::None, "", 600, 200);
    e.set_keep_tabs(true);
    e.set_text("\tab");
    e.set_show_whitespace(true);
    let ops = paint(&e);
    // No glyph for the tab itself, `ab` where the tab ends.
    assert!(ops.iter().any(|o| o.contains("ab")), "{ops:?}");
    assert!(!ops.iter().any(|o| o.contains("\\t")), "{ops:?}");
}

#[test]
fn rulers_are_drawn_at_their_columns() {
    let (_app, mut e) = editor(CodeLanguage::None, "a short line\nanother", 600, 100);
    let before = paint(&e).iter().filter(|o| o.contains("line")).count();
    e.set_rulers(vec![40, 20, 20, 0]);
    assert_eq!(e.rulers(), &[20, 40]);
    let after = paint(&e).iter().filter(|o| o.contains("line")).count();
    // Two rulers on each of the (two) lines and the empty rows below them.
    assert!(after >= before + 4, "{before} {after}");
}

#[test]
fn the_active_indent_guide_and_the_current_line_number_are_emphasised() {
    let text = "fn a() {\n    if x {\n        y;\n        z;\n    }\n}\n";
    let (_app, mut e) = editor(CodeLanguage::None, text, 600, 300);
    e.set_show_indent_guides(true);
    e.set_caret(p(2, 9), false);
    let t = e.theme().clone();
    let ops = paint(&e);
    // The caret's block (lines 2 and 3 at 8 columns) has its own guide: the second level.
    let active = count_color(&ops, "line", t.indent_guide_active);
    let plain = count_color(&ops, "line", t.indent_guide);
    assert_eq!(active, 2, "{ops:?}");
    assert!(plain >= 2, "the other guides stay plain: {plain}");
    // The current line's number has the stronger color; the others the weak one.
    assert_eq!(count_color(&ops, "text", t.line_number_active), 1);
    assert!(count_color(&ops, "text", t.line_number) >= 5);
    // Moving the caret out of every block leaves no active guide.
    e.set_caret(p(0, 0), false);
    assert_eq!(count_color(&paint(&e), "line", t.indent_guide_active), 0);
}

#[test]
fn the_error_lens_shows_the_worst_message_after_the_line_only_when_on() {
    let (_app, mut e) = editor(CodeLanguage::None, "let a = 1;\nlet b = 2;\n", 600, 100);
    e.set_diagnostics(vec![
        EditorDiagnostic {
            range: TextRange::on_line(0, 4, 5),
            severity: DiagnosticSeverity::Warning,
            message: "unused variable".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
        EditorDiagnostic {
            range: TextRange::on_line(0, 8, 9),
            severity: DiagnosticSeverity::Error,
            message: "mismatched types".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
    ]);
    assert!(!paint(&e).iter().any(|o| o.contains("mismatched types")));
    e.set_error_lens(true);
    let ops = paint(&e);
    assert!(
        ops.iter().any(|o| o.contains("mismatched types")),
        "{ops:?}"
    );
    assert!(
        !ops.iter().any(|o| o.contains("unused variable")),
        "only the worst"
    );
}

#[test]
fn boundary_whitespace_marks_only_the_edges_of_a_line() {
    let (_app, mut e) = editor(CodeLanguage::None, "  a b  \n", 600, 100);
    e.set_show_whitespace(true);
    let t = e.theme().clone();
    let all = count_color(&paint(&e), "fill", t.whitespace);
    e.set_whitespace_boundary(true);
    let edge = count_color(&paint(&e), "fill", t.whitespace);
    assert_eq!(
        all - edge,
        1,
        "the blank between a and b is skipped: {all} {edge}"
    );
    assert!(edge >= 4);
}

#[test]
fn the_high_contrast_themes_have_strong_guides_and_line_numbers() {
    let lum = |c: Color| {
        let (r, g, b) = c.to_rgb_default();
        0.2126 * (f64::from(r) / 255.0).powf(2.2)
            + 0.7152 * (f64::from(g) / 255.0).powf(2.2)
            + 0.0722 * (f64::from(b) / 255.0).powf(2.2)
    };
    let ratio = |a: Color, b: Color| {
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    };
    for dark in [true, false] {
        let t = EditorTheme::high_contrast(dark);
        for (name, c, want) in [
            ("line number", t.line_number, 7.0),
            ("active line number", t.line_number_active, 7.0),
            ("guide", t.indent_guide, 4.5),
            ("active guide", t.indent_guide_active, 7.0),
            ("whitespace", t.whitespace, 4.5),
            ("current line frame", t.current_line, 7.0),
            ("bracket border", t.bracket_match_border, 7.0),
        ] {
            assert!(
                ratio(c, t.background) >= want,
                "{name} (dark {dark}): {}",
                ratio(c, t.background)
            );
        }
    }
}

#[test]
fn a_repaint_of_the_same_text_runs_the_highlight_queries_once() {
    let (_, e) = editor(
        CodeLanguage::Rust,
        "fn main() {\n    let x = 1;\n}\n",
        400,
        200,
    );
    let calls = || super::highlight::LINE_KINDS_CALLS.with(|c| c.get());
    let _ = paint(&e);
    let after_first = calls();
    let _ = paint(&e);
    let _ = paint(&e);
    assert_eq!(calls(), after_first, "the kinds come from the cache");
}

#[test]
fn the_caret_line_band_on_a_character_grid_keeps_text_readable() {
    use crate::styles::design::contrast_ratio;
    for dark in [true, false] {
        let t = EditorTheme::high_contrast(dark);
        let band = t.current_line_band();
        assert!(
            contrast_ratio(band, t.foreground) >= 4.5,
            "dark={dark}: text on the band reads at {:.2}:1",
            contrast_ratio(band, t.foreground)
        );
        assert_ne!(band, t.background, "dark={dark}: the band must still show");
    }
    // A band that already reads well is drawn as the theme says.
    let t = EditorTheme::dark();
    assert_eq!(t.current_line_band(), t.current_line);
}
