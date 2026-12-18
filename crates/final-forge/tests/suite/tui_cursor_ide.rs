//! Reproduction (debugging, not a fix): the code editor's caret, the terminal cursor and clicks inside the IDE on
//! the terminal widgetset.  `report_ide_editor_geometry` prints where the IDE puts the editor (in pixels and cells)
//! and a caret/click table; run with `--nocapture`.  See `ccl/tests/suite/tui_cursor_repro.rs` for the control
//! level.

use ccl::extra::*;
use ccl::prelude::*;
use ccl::widgetsets::tui::HeadlessHandle;
use final_forge::designer::ide::Ide;

use super::tui_boot::boot_headless;

fn settle(app: &mut App, term: &HeadlessHandle) {
    for _ in 0..40 {
        app.process_messages();
        app.sync();
        if term.pending() == 0 {
            break;
        }
    }
    for _ in 0..3 {
        app.process_messages();
        app.sync();
    }
}

/// The caret positions that are off and the clicks that are off at each size.
fn ide_mismatches(
    sizes: &[(usize, usize)],
    tag: &str,
) -> Vec<((usize, usize), Vec<(usize, usize)>, Vec<String>)> {
    let dir = std::env::temp_dir().join(format!("tui_cursor_ide_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sample.rs");
    let mut text = String::from(
        "fn main() {\n    let s = \"\u{4e16}\u{754c}\"; // wide\n    let answer = 42; // plain\n",
    );
    for i in 3..80 {
        text.push_str(&format!("    let v{i} = {i}; // line {i}\n"));
    }
    text.push_str("}\n");
    std::fs::write(&file, &text).unwrap();
    let mut out = Vec::new();
    for &(cols, rows) in sizes {
        let (mut app, ide, term) = boot_headless(cols, rows);
        settle(&mut app, &term);
        let line = format!("edit {}", file.display());
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.command(app, &line);
        });
        settle(&mut app, &term);
        let Some(fid) = app.focused() else {
            println!("{cols}x{rows}: nothing focused");
            out.push(((cols, rows), Vec::new(), vec!["nothing focused".into()]));
            continue;
        };
        let is_editor = app.get::<CodeEdit>(fid).is_some();
        let p = app.client_to_form(fid, Point::new(0, 0));
        let (w, h) = app
            .control(fid)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or_default();
        println!(
            "\n### IDE {cols}x{rows}: focused editor={is_editor} at form px ({},{}) size {w}x{h}; x mod 8 = {}, y mod 24 = {}, w mod 8 = {}, h mod 24 = {}",
            p.x,
            p.y,
            p.x.rem_euclid(8),
            p.y.rem_euclid(24),
            w.rem_euclid(8),
            h.rem_euclid(24)
        );
        // The parent chain: where the half cell comes from.
        let mut at = Some(fid);
        while let Some(id) = at {
            let Some(c) = app.control(id) else { break };
            let b = c.ctl().bounds();
            let fp = app.client_to_form(id, Point::new(0, 0));
            println!(
                "    {:<22} bounds ({},{}) {}x{} align {:?}  form x {} (mod 8 = {})",
                app.get_dyn(id).map_or("?", |d| d.class_name()),
                b.left,
                b.top,
                b.width(),
                b.height(),
                c.ctl().align(),
                fp.x,
                fp.x.rem_euclid(8)
            );
            at = c.ctl().parent().filter(|p| *p != id);
        }
        if !is_editor {
            println!("{}", term.screen());
            out.push((
                (cols, rows),
                Vec::new(),
                vec!["the editor is not focused".into()],
            ));
            continue;
        }
        let mut bad = Vec::new();
        let mut total = 0;
        for (l, c) in [
            (0usize, 0usize),
            (0, 3),
            (0, 11),
            (2, 4),
            (2, 10),
            (2, 20),
            (1, 13),
            (1, 14),
            (1, 15),
            (1, 16),
            (1, 20),
            (40, 8),
        ] {
            app.get_mut::<CodeEdit>(fid)
                .unwrap()
                .set_caret(TextPos::new(l, c), false);
            settle(&mut app, &term);
            let src = app.get::<CodeEdit>(fid).unwrap().line_text(l);
            let want = src
                .chars()
                .nth(c)
                .map_or("(eol)".to_string(), |ch| ch.to_string());
            let cur = term.cursor().map(|k| (k.col, k.row));
            let under = cur
                .and_then(|(cc, cr)| term.cell(cc, cr))
                .map_or("-".to_string(), |k| {
                    if k.width == 0 {
                        "<cont>".into()
                    } else {
                        k.ch.to_string()
                    }
                });
            let ok = under == want || (want == "(eol)" && under == " ");
            total += 1;
            if !ok {
                bad.push((l, c));
            }
            println!(
                "  caret {l}:{c:<3} cursor {cur:?} under {under:?} want {want:?} {}",
                if ok { "" } else { "<-- MISMATCH" }
            );
        }
        // Clicks along line 2 ("    let answer = 42; // plain"): each cell of the text.
        let mut off = Vec::new();
        // Back to the top, so that line 2 is in view.
        app.get_mut::<CodeEdit>(fid)
            .unwrap()
            .set_caret(TextPos::new(0, 0), false);
        settle(&mut app, &term);
        if let Some((oc, row)) = term.find("let answer") {
            for dc in 0..20i32 {
                let col = oc as i32 + dc;
                term.click(col, row as i32);
                settle(&mut app, &term);
                term.mouse_move(0, 0);
                settle(&mut app, &term);
                let got = app.get::<CodeEdit>(fid).unwrap().caret();
                let want = 4 + dc as usize;
                if got != TextPos::new(2, want) {
                    off.push(format!(
                        "cell {col}: want 2:{want} got {}:{}",
                        got.line, got.col
                    ));
                }
            }
            println!("  clicks on line 2: {} of 20 off {off:?}", off.len());
        } else {
            off.push("line 2 is not on screen".into());
        }
        println!("  caret: {} of {total} off", bad.len());
        for r in 0..rows.min(12) {
            println!("  {r:>2}|{}|", term.row(r));
        }
        out.push(((cols, rows), bad, off));
    }
    let _ = std::fs::remove_dir_all(&dir);
    out
}

#[test]
#[ignore = "tool: prints the editor geometry mismatches at three sizes"]
fn report_ide_editor_geometry() {
    ide_mismatches(&[(80, 24), (120, 36), (160, 48)], "report");
}

/// The IDE puts the editor off the cell grid (a 5 px splitter, a 2 px page inset): the caret and clicks still land
/// on the drawn text.  At 80x24 the editor is too narrow to sample (an IDE layout matter).
#[test]
fn caret_and_clicks_on_the_drawn_text_in_the_ide() {
    for ((cols, rows), bad, off) in ide_mismatches(&[(120, 36), (160, 48)], "assert") {
        let bad: Vec<_> = bad.into_iter().filter(|(l, _)| *l != 1).collect();
        assert!(bad.is_empty(), "{cols}x{rows}: caret positions off {bad:?}");
        assert!(off.is_empty(), "{cols}x{rows}: clicks off {off:?}");
    }
}

/// Line 1 has CJK characters (two cells each in the terminal).
#[test]
fn caret_after_wide_characters_in_the_ide() {
    for ((cols, rows), bad, _) in ide_mismatches(&[(120, 36), (160, 48)], "wide") {
        assert!(bad.is_empty(), "{cols}x{rows}: caret positions off {bad:?}");
    }
}
