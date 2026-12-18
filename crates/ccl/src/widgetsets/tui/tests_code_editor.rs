//! The code editor on cells: diagnostics, find matches, brackets, the ruler, and syntax colors on the palettes.

use super::cell::*;
use super::tests::*;
use super::*;

#[test]
fn code_editor_diagnostics_are_coloured_curly_underlines() {
    use crate::extra::codeedit::{CodeEdit, DiagnosticSeverity, EditorDiagnostic, TextRange};
    let mut r = rig(80, 25, false);
    let e = add::<CodeEdit>(&mut r.app, r.form, "Code", Rect::bounds(300, 112, 300, 144));
    r.app
        .get_mut::<CodeEdit>(e)
        .unwrap()
        .set_text("let value = 1;\nlet other = 2;\n");
    r.app.get_mut::<CodeEdit>(e).unwrap().set_diagnostics(vec![
        EditorDiagnostic {
            range: TextRange::on_line(0, 4, 9),
            severity: DiagnosticSeverity::Error,
            message: "boom".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
        EditorDiagnostic {
            range: TextRange::on_line(0, 9, 12),
            severity: DiagnosticSeverity::Warning,
            message: "next to it".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
        EditorDiagnostic {
            range: TextRange::on_line(1, 4, 9),
            severity: DiagnosticSeverity::Warning,
            message: "hmm".into(),
            source: None,
            code: None,
            related: Vec::new(),
        },
    ]);
    r.app.pump(3);
    let g = r.h.grid().unwrap();
    let curly: Vec<&Cell> = g
        .cells
        .iter()
        .filter(|c| c.attrs & attr::CURLY != 0)
        .collect();
    assert!(
        curly.len() >= 8,
        "squiggles under both ranges: {}",
        curly.len()
    );
    // On the row of the letters, not the one below (the editor's lines sit at any offset in a cell).
    for word in ["value", "other"] {
        let (c, row) = r.h.find(word).unwrap();
        assert_ne!(
            r.h.cell(c, row).unwrap().attrs & attr::CURLY,
            0,
            "{word} is underlined"
        );
    }
    let colors: std::collections::HashSet<_> = curly.iter().filter_map(|c| c.ul).collect();
    assert!(
        colors.len() >= 2,
        "an error and a warning have their own colors: {colors:?}"
    );
    // And the stream says so: 4:3 and 58 with the severity color.
    let ansi = String::from_utf8_lossy(&r.h.take_ansi()).to_string();
    assert!(
        ansi.contains("4:3") && ansi.matches("58:2::").count() >= 3,
        "{}",
        &ansi[..ansi.len().min(200)]
    );
}

#[test]
fn code_editor_marks_find_matches_brackets_the_ruler_and_the_error_lens_on_cells() {
    use crate::extra::codeedit::{
        CodeEdit, DiagnosticSeverity, EditorDiagnostic, SearchOptions, TextPos, TextRange,
    };
    let mut r = rig(80, 25, false);
    let e = add::<CodeEdit>(&mut r.app, r.form, "Code", Rect::bounds(300, 24, 300, 240));
    {
        let ed = r.app.get_mut::<CodeEdit>(e).unwrap();
        ed.set_text("fn a(b) {}\nlet value = 1;\nlet other = 2;\n");
        ed.set_error_lens(true);
        ed.set_diagnostics(vec![EditorDiagnostic {
            range: TextRange::on_line(1, 4, 9),
            severity: DiagnosticSeverity::Error,
            message: "boom".into(),
            source: None,
            code: None,
            related: Vec::new(),
        }]);
        ed.set_search("value", SearchOptions::default()).unwrap();
        ed.goto(TextPos::new(0, 5));
    }
    r.app.pump(3);
    let theme = r.app.get::<CodeEdit>(e).unwrap().paint_theme().clone();
    let g = r.h.grid().unwrap();
    let bg_at = |needle: &str, k: usize| {
        let (c, row) = r.h.find(needle).unwrap();
        r.h.cell(c + k, row).unwrap().bg
    };
    // A find match is under its letters, the line next to it is not.
    assert_ne!(bg_at("value", 0), bg_at("other", 0), "the match is marked");
    // The brackets around the caret: `(` and `)`, not the letter between.
    assert_ne!(bg_at("(b)", 0), bg_at("(b)", 1), "( is marked");
    assert_eq!(bg_at("(b)", 0), bg_at("(b)", 2), ") is marked like (");
    // The overview ruler: a cell in the error's color, in the editor's last column.
    let red = rgb_of(theme.error);
    let marks: Vec<usize> = (0..g.cells.len())
        .filter(|i| g.cells[*i].bg == red)
        .map(|i| i % g.cols)
        .collect();
    assert!(
        !marks.is_empty(),
        "the ruler shows the error {red:?}\n{}",
        r.h.screen()
    );
    // The error lens: the message after the line, not over the code.
    let (c, row) = r.h.find("boom").unwrap();
    let (code, code_row) = r.h.find("let value = 1;").unwrap();
    assert!(
        c > code + "let value = 1;".len() && row == code_row,
        "after the line"
    );
}

#[test]
fn syntax_colors_are_legible_on_true_color_and_the_256_palette() {
    use crate::extra::codeedit::{EditorTheme, TokenKind};
    for (name, theme) in [
        ("dark", EditorTheme::dark()),
        ("light", EditorTheme::light()),
    ] {
        // The page, and what the editor paints under text: the selection, a find match, the bracket highlight.
        for (under, bg) in [
            ("page", theme.background),
            ("selection", theme.selection),
            ("find match", theme.find_match),
            ("highlight", theme.word_highlight),
        ] {
            let bg = rgb_of(bg);
            for kind in TokenKind::ALL {
                let fg = rgb_of(theme.token_style(kind).color);
                for (palette, f, b) in [("true color", fg, bg), ("256", on_256(fg), on_256(bg))] {
                    let ratio = contrast(f, b);
                    // Comments are dim on purpose; under a highlight the 256-color cube leaves less (a floor, not a goal).
                    let least = match (under, kind) {
                        ("page", TokenKind::Comment) => 2.5,
                        ("page", _) => 3.5,
                        _ => 1.6,
                    };
                    assert!(
                        ratio >= least,
                        "{name} {kind:?} on the {under} in {palette}: {ratio:.2} ({f:?} on {b:?})"
                    );
                }
            }
        }
    }
}
