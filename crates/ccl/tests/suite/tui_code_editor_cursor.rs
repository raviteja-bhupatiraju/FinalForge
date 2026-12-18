//! Where the terminal's cursor goes for the code editor's caret on the terminal widgetset, against where the text
//! is drawn and where clicks land.  The ignored `report_*` tools print tables (run with `--ignored --nocapture`); the
//! other tests assert the terminal truth.
//!
//! Truth model ("the terminal"): a character takes `cell::char_width` cells (2 for CJK and emoji, 0 for a
//! combining mark), a tab runs to the next stop of `tab_width` cells counted from the line start.
#![cfg(all(feature = "tui", feature = "code-editor"))]

use ccl::extra::*;
use ccl::prelude::*;
use ccl::widgetsets::tui::cell::char_width;
use ccl::widgetsets::tui::{HeadlessHandle, TuiWidgetset};

const CW: i32 = 8;
const CH: i32 = 24;
const TAB: usize = 4;

/// The sample text: every line starts with a unique tag (`L000|`), so its row and first cell can be found.
fn sample() -> String {
    let mut lines: Vec<String> = vec![
        "L000|fn main() {".into(),
        "L001|\tlet x = 1;\t// tab".into(),
        "L002|let s = \"\u{4e16}\u{754c}\"; // wide".into(),
        "L003|emoji \u{1f600} ok".into(),
        "L004|e\u{301}cole combining".into(),
        format!(
            "L005|{}",
            (0..40).map(|i| format!("<{i:02}>")).collect::<String>()
        ),
        "L006|short".into(),
        "L007|0123456789012345678901234567890123456789".into(),
    ];
    for i in 8..100 {
        lines.push(format!("L{i:03}|line {i}"));
    }
    lines.join("\n")
}

struct Scene {
    app: App,
    h: HeadlessHandle,
    e: Handle<CodeEdit>,
}

/// `cols` x `rows` cells, a borderless full-screen form, the focused editor at `bounds` (pixels; `None`: client
/// aligned).
fn scene(cols: usize, rows: usize, bounds: Option<Rect>, text: &str) -> Scene {
    scene_cfg(cols, rows, bounds, text, &|_| {})
}

/// [`scene`] with the editor configured by `cfg` before its text is set.
fn scene_cfg(
    cols: usize,
    rows: usize,
    bounds: Option<Rect>,
    text: &str,
    cfg: &dyn Fn(&mut CodeEdit),
) -> Scene {
    let (ws, h) = TuiWidgetset::headless(cols, rows);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, cols as i32 * CW, rows as i32 * CH);
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_border_style(FormBorderStyle::None);
    let e = app.create_named::<CodeEdit>(Some(me), "Code");
    app.set_parent(e.id(), Some(me));
    match bounds {
        Some(b) => app.control_mut(e).unwrap().ctl_mut().set_bounds_rect(b),
        None => app
            .control_mut(e)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Client),
    }
    app[e].set_tab_width(TAB);
    cfg(&mut app[e]);
    app[e].set_text(text);
    app.set_main_form(Some(me));
    app.show_form(me);
    app.set_focus(e.id());
    let mut s = Scene { app, h, e };
    s.settle();
    s
}

fn shift(keys: &[ShiftKey]) -> ShiftState {
    let mut s = ShiftState::empty();
    for k in keys {
        s.include(*k);
    }
    s
}

impl Scene {
    fn settle(&mut self) {
        for _ in 0..400 {
            self.app.pump(1);
            if self.h.pending() == 0 {
                break;
            }
        }
        self.app.pump(3);
    }
    fn ed(&mut self) -> &mut CodeEdit {
        &mut self.app[self.e]
    }
    fn caret(&self) -> TextPos {
        self.app[self.e].caret()
    }
    fn line(&self, l: usize) -> String {
        self.app[self.e]
            .text()
            .split('\n')
            .nth(l)
            .unwrap_or("")
            .to_string()
    }
    fn set_caret(&mut self, l: usize, c: usize) {
        self.ed().set_caret(TextPos::new(l, c), false);
        self.settle();
    }
    fn key(&mut self, k: VirtualKey, s: ShiftState) {
        self.h.key(k, s);
        self.settle();
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        self.h.cursor().map(|c| (c.col as i32, c.row as i32))
    }
    /// Where the tag of line `l` is drawn: the cell of the line's column 0.
    fn line_origin(&self, l: usize) -> Option<(i32, i32)> {
        self.h
            .find(&format!("L{l:03}|"))
            .map(|(c, r)| (c as i32, r as i32))
    }
    /// The line whose tag is on screen row `row`, and the tag's column.
    fn line_on_row(&self, row: i32) -> Option<(usize, i32)> {
        let text = self.h.row(row as usize);
        let i = text.find('L')?;
        let tag = text.get(i..i + 5)?;
        if !tag.ends_with('|') {
            return None;
        }
        let l: usize = tag[1..4].parse().ok()?;
        let col = text[..i].chars().count() as i32;
        Some((l, col))
    }
}

/// The cells chars `..col` of `line` take in the terminal.
fn vis(line: &str, col: usize) -> i32 {
    let mut v = 0usize;
    for c in line.chars().take(col) {
        v += if c == '\t' {
            TAB - v % TAB
        } else {
            char_width(c)
        };
    }
    v as i32
}

/// The caret column in `line` a click on cell `dc` (relative to the line start) means: the character whose cells
/// contain it (the caret before it), or the end.  `alt`: the caret after it is also fine (a tab, the second half
/// of a wide character).
fn click_truth(line: &str, dc: i32) -> (usize, Option<usize>) {
    let mut v = 0i32;
    for (i, c) in line.chars().enumerate() {
        let w = if c == '\t' {
            (TAB as i32) - v % TAB as i32
        } else {
            char_width(c) as i32
        };
        if w > 0 && dc >= v && dc < v + w {
            let alt = (dc > v).then_some(i + 1);
            return (i, alt);
        }
        v += w;
    }
    (line.chars().count(), None)
}

/// What the cell at (col, row) shows.
fn glyph(h: &HeadlessHandle, col: i32, row: i32) -> String {
    match h.cell(col as usize, row as usize) {
        Some(c) if c.width == 0 => "<cont>".into(),
        Some(c) => c.ch.to_string(),
        None => "-".into(),
    }
}

/// The caret positions sampled on the first lines.
fn samples(s: &Scene) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    for l in 0..8 {
        let n = s.line(l).chars().count();
        let cols: Vec<usize> = if l == 5 {
            vec![0, 5, 20, 40, 60, 80, 100, 120, 140, n]
        } else if l == 7 {
            (0..=n).step_by(5).chain([n]).collect()
        } else {
            (0..=n).collect()
        };
        for c in cols {
            v.push((l, c));
        }
    }
    v
}

/// An editor's bounds in pixels (x, y, width, height); `None`: client aligned.
type Layout = Option<(i32, i32, i32, i32)>;

const LAYOUTS: &[(&str, Layout)] = &[
    ("client-aligned", None),
    ("cell-aligned 0,0 600x480", Some((0, 0, 600, 480))),
    ("left+4 (half cell)", Some((4, 0, 600, 480))),
    ("left+12 top+10", Some((12, 10, 600, 480))),
    ("top+14", Some((0, 14, 600, 480))),
    ("width 597 (odd)", Some((0, 0, 597, 480))),
];

fn layout_rect(l: Layout) -> Option<Rect> {
    l.map(|(x, y, w, h)| Rect::bounds(x, y, w, h))
}

/// One keyboard/API caret position: (line, col, expected cell, cursor, glyph under the cursor, expected glyph).
struct CaretRow {
    line: usize,
    col: usize,
    expected: Option<(i32, i32)>,
    cursor: Option<(i32, i32)>,
    under: String,
    want: String,
}

fn caret_rows(s: &mut Scene) -> Vec<CaretRow> {
    let mut out = Vec::new();
    for (l, c) in samples(s) {
        s.set_caret(l, c);
        let text = s.line(l);
        let expected = s.line_origin(l).map(|(oc, r)| (oc + vis(&text, c), r));
        let cursor = s.cursor();
        let under = cursor.map_or("-".into(), |(cc, cr)| glyph(&s.h, cc, cr));
        let want = text
            .chars()
            .nth(c)
            .map_or("(eol)".into(), |ch| ch.to_string());
        out.push(CaretRow {
            line: l,
            col: c,
            expected,
            cursor,
            under,
            want,
        });
    }
    out
}

fn classify(line: usize, col: usize, text: &str) -> &'static str {
    let before: String = text.chars().take(col).collect();
    if line == 5 && col > 60 {
        "h-scroll"
    } else if before.contains('\t') {
        "after tab"
    } else if before.chars().any(|c| char_width(c) == 2) {
        "after wide"
    } else if before.chars().any(|c| char_width(c) == 0) {
        "after combining"
    } else {
        "plain"
    }
}

fn print_caret_table(name: &str, s: &mut Scene) -> usize {
    let rows = caret_rows(s);
    let mut bad = 0;
    println!("\n### caret -> cursor: {name}");
    println!("line col  class            expected   cursor     delta     under/want");
    for r in &rows {
        let text = s.line(r.line);
        let delta = match (r.expected, r.cursor) {
            (Some(e), Some(c)) => Some((c.0 - e.0, c.1 - e.1)),
            _ => None,
        };
        // Past the start of the text, without the line's tag in view (scrolled), the glyph under the cursor decides.
        let ok = match delta {
            Some(d) => d == (0, 0),
            None => r.cursor.is_some() && (r.want == r.under || r.want == "(eol)"),
        };
        if !ok {
            bad += 1;
        }
        if !ok || r.col % 7 == 0 {
            println!(
                "{:>4} {:>3}  {:<15}  {:<9}  {:<9}  {:<8}  {:?}/{:?}{}",
                r.line,
                r.col,
                classify(r.line, r.col, &text),
                format!("{:?}", r.expected),
                format!("{:?}", r.cursor),
                delta.map_or("?".into(), |d| format!("{d:?}")),
                r.under,
                r.want,
                if ok { "" } else { "  <-- MISMATCH" }
            );
        }
    }
    println!("{name}: {bad} of {} caret positions off", rows.len());
    bad
}

fn print_screen(s: &Scene, rows: std::ops::Range<usize>) {
    for r in rows {
        println!("  {r:>2}|{}|", s.h.row(r));
    }
}

#[test]
#[ignore = "tool: prints the caret to cursor tables (run with --nocapture)"]
fn report_caret_cells() {
    for (cols, rows) in [(80, 24), (120, 36), (160, 48)] {
        for (name, l) in LAYOUTS {
            let mut s = scene(cols, rows, layout_rect(*l), &sample());
            let name = format!("{cols}x{rows} {name}");
            if l.is_none() && cols == 80 {
                print_screen(&s, 0..10);
            }
            print_caret_table(&name, &mut s);
        }
    }
    for (name, cfg) in VARIANTS {
        let mut s = scene_cfg(80, 24, None, &sample(), cfg);
        print_screen(&s, 0..9);
        print_caret_table(&format!("80x24 client-aligned {name}"), &mut s);
    }
}

/// Editor settings the IDE uses: tabs kept (Makefiles, Go, user setting) and syntax highlighting (the text is
/// drawn in one piece per token, each piece at the editor's x).
type Config = &'static dyn Fn(&mut CodeEdit);

const VARIANTS: &[(&str, Config)] = &[
    ("keep tabs", &|e: &mut CodeEdit| e.set_keep_tabs(true)),
    ("rust highlighting", &|e: &mut CodeEdit| {
        e.set_language(CodeLanguage::Rust)
    }),
    ("keep tabs + rust", &|e: &mut CodeEdit| {
        e.set_keep_tabs(true);
        e.set_language(CodeLanguage::Rust)
    }),
];

/// Clicks every cell of the first 8 text rows and compares the caret with the character drawn there.
fn click_table(name: &str, s: &mut Scene, max_dc: i32) -> Vec<(String, usize)> {
    s.set_caret(0, 0);
    let Some((oc, r0)) = s.line_origin(0) else {
        println!("{name}: line 0 not found");
        return Vec::new();
    };
    let mut by_cause: std::collections::BTreeMap<String, usize> = Default::default();
    let mut shown = 0;
    println!("\n### click -> caret: {name} (text origin cell {oc},{r0})");
    for row in r0..r0 + 8 {
        let Some((l, tag_col)) = s.line_on_row(row) else {
            continue;
        };
        let text = s.line(l);
        for dc in -2..max_dc {
            let col = tag_col + dc;
            // Alternate cells so consecutive clicks are never on the same cell (a double click).
            s.click(col, row);
            let got = s.caret();
            let (want, alt) = if dc < 0 {
                (0, None)
            } else {
                click_truth(&text, dc)
            };
            let ok = got.line == l && (got.col == want || Some(got.col) == alt);
            if !ok {
                let cause = if dc < 0 {
                    // The line numbers select the whole line: the caret goes to the next line's start (by design).
                    format!(
                        "gutter: line select ({}:{})",
                        got.line as i64 - l as i64,
                        got.col
                    )
                } else if got.line != l {
                    format!("row offset {}", got.line as i64 - l as i64)
                } else if want == text.chars().count() {
                    format!("past end ({:+})", got.col as i64 - want as i64)
                } else {
                    format!(
                        "{} ({:+})",
                        classify(l, want, &text),
                        got.col as i64 - want as i64
                    )
                };
                if shown < 25 {
                    println!(
                        "  cell ({col},{row}) shows {:?}: want {l}:{want}{} got {}:{}  [{cause}]",
                        glyph(&s.h, col, row),
                        alt.map_or(String::new(), |a| format!("|{a}")),
                        got.line,
                        got.col
                    );
                    shown += 1;
                }
                *by_cause.entry(cause).or_default() += 1;
            }
        }
    }
    println!("{name}: mismatches by cause {by_cause:?}");
    by_cause.into_iter().collect()
}

impl Scene {
    fn click(&mut self, col: i32, row: i32) {
        // Move away first: two presses on one cell within 450 ms are a double click.
        self.h.click(col, row);
        self.settle();
        self.h.mouse_move(0, 0);
        self.app.pump(1);
    }
}

#[test]
#[ignore = "tool: prints the click to caret tables (run with --nocapture)"]
fn report_clicks() {
    for (cols, rows) in [(80, 24), (120, 36), (160, 48)] {
        for (name, l) in LAYOUTS {
            let mut s = scene(cols, rows, layout_rect(*l), &sample());
            // Clicking the same cell twice in 450 ms is a double click: every cell here is clicked once.
            click_table(&format!("{cols}x{rows} {name}"), &mut s, 30);
        }
    }
    for (name, cfg) in VARIANTS {
        let mut s = scene_cfg(80, 24, None, &sample(), cfg);
        click_table(&format!("80x24 client-aligned {name}"), &mut s, 30);
    }
}

/// Typing, Enter, Home/End, Up/Down (the wanted column), Page Down, Ctrl+Home/End: the caret and the cursor
/// after each.
#[test]
fn keyboard_moves_keep_the_cursor_on_the_caret_cell() {
    let text = "0123456789012345\nabc\n\u{4e16}\u{754c}\u{4e16}\u{754c}\u{4e16}\u{754c}\u{4e16}\u{754c}\n\
                \tx\ty\n0123456789012345";
    let mut body = format!("{text}\n");
    for i in 5..100 {
        body.push_str(&format!("line {i}\n"));
    }
    for (name, l, keep) in [
        (LAYOUTS[0].0, LAYOUTS[0].1, false),
        (LAYOUTS[0].0, LAYOUTS[0].1, true),
        (LAYOUTS[2].0, LAYOUTS[2].1, false),
    ] {
        let mut s = scene_cfg(80, 24, layout_rect(l), &body, &|e: &mut CodeEdit| {
            e.set_keep_tabs(keep)
        });
        let name = format!("{name}{}", if keep { " keep tabs" } else { "" });
        let origin = |s: &Scene, line: usize| -> Option<(i32, i32)> {
            // Line 0 is on the editor's first text row; rows go down one per line (no wrap, no folds).
            let (oc, r0) =
                s.h.find("0123456789012345")
                    .map(|(c, r)| (c as i32, r as i32))?;
            Some((oc, r0 + line as i32))
        };
        let o0 = origin(&s, 0);
        let step = |s: &mut Scene, what: &str| {
            let p = s.caret();
            let t = s.line(p.line);
            let exp = o0.map(|(oc, r0)| (oc + vis(&t, p.col), r0 + p.line as i32));
            let row_text = s
                .cursor()
                .map_or(String::new(), |(_, r)| s.h.row(r as usize));
            // Where the editor scrolled (Page Down, Ctrl+End) the unscrolled cell is off: the cursor must still exist.
            if origin(s, 0) == o0 {
                assert_eq!(
                    s.cursor(),
                    exp,
                    "{name}: {what}: caret {}:{} (cursor row {:?})",
                    p.line,
                    p.col,
                    row_text.trim_end()
                );
            } else {
                assert!(s.cursor().is_some(), "{name}: {what}: scrolled, no cursor");
            }
        };
        s.set_caret(0, 10);
        step(&mut s, "caret 0:10");
        for _ in 0..4 {
            s.key(VirtualKey::DOWN, ShiftState::empty());
            step(&mut s, "Down");
        }
        for _ in 0..4 {
            s.key(VirtualKey::UP, ShiftState::empty());
            step(&mut s, "Up");
        }
        s.set_caret(2, 3);
        step(&mut s, "caret 2:3 (wide)");
        s.key(VirtualKey::DOWN, ShiftState::empty());
        step(&mut s, "Down (to tab line)");
        s.key(VirtualKey::DOWN, ShiftState::empty());
        step(&mut s, "Down");
        s.key(VirtualKey::UP, ShiftState::empty());
        s.key(VirtualKey::UP, ShiftState::empty());
        step(&mut s, "Up Up (back)");
        s.key(VirtualKey::END, ShiftState::empty());
        step(&mut s, "End");
        s.key(VirtualKey::HOME, ShiftState::empty());
        step(&mut s, "Home");
        s.key(VirtualKey::NEXT, ShiftState::empty());
        step(&mut s, "PageDown");
        s.key(VirtualKey::NEXT, ShiftState::empty());
        step(&mut s, "PageDown");
        s.key(VirtualKey::END, shift(&[ShiftKey::Ctrl]));
        step(&mut s, "Ctrl+End");
        s.key(VirtualKey::HOME, shift(&[ShiftKey::Ctrl]));
        step(&mut s, "Ctrl+Home");
        // Typing at the start: the cursor follows the text.
        s.key(VirtualKey::END, ShiftState::empty());
        s.h.type_text(" typed");
        s.settle();
        step(&mut s, "End, type ' typed'");
        s.key(VirtualKey::RETURN, ShiftState::empty());
        step(&mut s, "Enter");
        s.h.type_text("new line");
        s.settle();
        step(&mut s, "type 'new line'");
        // Selection: Shift+Right x3 from 0:2, highlighted cells vs the expected ones.
        s.key(VirtualKey::HOME, shift(&[ShiftKey::Ctrl]));
        for (line, from) in [(0usize, 2usize), (2, 1), (3, 0)] {
            s.set_caret(line, from);
            for _ in 0..3 {
                s.key(VirtualKey::RIGHT, shift(&[ShiftKey::Shift]));
            }
            let sel = s.app[s.e].selection();
            let t = s.line(line);
            if let Some((oc, r0)) = o0 {
                let row = r0 + line as i32;
                let plain = s.h.cell((oc + 30) as usize, row as usize).map(|c| c.bg);
                let hl: Vec<i32> = (oc..oc + 30)
                    .filter(|c| s.h.cell(*c as usize, row as usize).map(|x| x.bg) != plain)
                    .map(|c| c - oc)
                    .collect();
                let want: Vec<i32> = (vis(&t, from)..vis(&t, from + 3)).collect();
                assert!(
                    want.iter().all(|c| hl.contains(c)),
                    "select {line}:{from} +3: {sel:?}: highlighted {hl:?}, want {want:?}"
                );
            }
        }
        // Double click on a word ("line" of line 6 after Ctrl+Home).
        if let Some((c, r)) = s.h.find("line 6") {
            s.h.click(c as i32 + 1, r as i32);
            s.h.click(c as i32 + 1, r as i32);
            s.settle();
            assert_eq!(
                s.app[s.e].selected_text(),
                "line",
                "double click on 'line 6'"
            );
        }
    }
}

/// Long line: the caret at its end (horizontal scroll), then back; in layouts whose width is not a whole number of
/// cells.
#[test]
#[ignore = "tool: prints the horizontal scroll tables (run with --nocapture)"]
fn report_horizontal_scroll() {
    for (name, l) in LAYOUTS {
        let mut s = scene(80, 24, layout_rect(*l), &sample());
        println!("\n### h-scroll: {name}");
        for c in [60usize, 100, 140, 165, 120, 30, 0] {
            s.set_caret(5, c);
            let t = s.line(5);
            let cur = s.cursor();
            let under = cur.map_or("-".into(), |(cc, cr)| glyph(&s.h, cc, cr));
            let want = t.chars().nth(c).map_or("(eol)".into(), |ch| ch.to_string());
            // The character right of the cursor's cell and left of it, to see an off by one.
            let near = cur.map_or(String::new(), |(cc, cr)| {
                format!(
                    "{}{}[{}]{}",
                    glyph(&s.h, cc - 2, cr),
                    glyph(&s.h, cc - 1, cr),
                    under,
                    glyph(&s.h, cc + 1, cr)
                )
            });
            println!(
                "  caret 5:{c:<3} cursor {cur:?} cells around {near:<14} want {want:?} {}",
                if under == want || want == "(eol)" {
                    ""
                } else {
                    "<-- MISMATCH"
                }
            );
        }
    }
}

/// The mouse over the fold column (a short vertical guide line there) and over the text: the cursor stays at the
/// caret.
#[test]
fn mouse_over_the_gutter_does_not_move_the_cursor() {
    let text = "fn a() {\n    x;\n}\nfn b() {\n    let y = 2;\n    y\n}\n";
    let mut s = scene(80, 24, None, text);
    s.ed().set_language(CodeLanguage::Rust);
    s.settle();
    s.set_caret(4, 8);
    let before = s.cursor();
    let (oc, _) = s.h.find("fn a").map(|(c, r)| (c as i32, r as i32)).unwrap();
    for dc in 1..=4 {
        for row in 1..8 {
            s.h.mouse_move(oc - dc, row);
            s.settle();
            assert_eq!(s.cursor(), before, "mouse at ({},{row})", oc - dc);
        }
    }
    assert!(before.is_some(), "the caret at 4:8 has a cursor cell");
}

/// The terminal path's cost: frames and typing in a 5 MB one-line ASCII file, the caret at the start and at the
/// end (scrolled right).  Prints medians; run on the `fastrel` profile with `--ignored --nocapture`.
#[test]
#[ignore = "timing: run on the fastrel profile with --ignored --nocapture"]
fn timing_terminal_paint_and_typing() {
    use std::time::Instant;
    let text = "let x = 1; ".repeat(5 * 1024 * 1024 / 11);
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    for (name, at_end) in [("caret at start", false), ("caret at end", true)] {
        let mut s = scene(160, 48, None, &text);
        if at_end {
            s.ed().set_caret(TextPos::new(0, text.len()), false);
        }
        s.settle();
        let frame = |s: &mut Scene| {
            let n = s.h.frames();
            let t = Instant::now();
            s.app.invalidate(s.e.id());
            s.pump_to_frame(n);
            t.elapsed().as_secs_f64() * 1e3
        };
        let frames: Vec<f64> = (0..100).map(|_| frame(&mut s)).collect();
        let typing: Vec<f64> = (0..100)
            .map(|_| {
                let n = s.h.frames();
                let t = Instant::now();
                s.h.type_char('x');
                s.pump_to_frame(n);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        println!(
            "terminal 5MB one-line ASCII, {name}: frame {:.3} ms, type a char + frame {:.3} ms (medians of 100)",
            median(frames),
            median(typing)
        );
    }
}

impl Scene {
    /// Pumps until the events are handled and a frame after frame `n` is presented.
    fn pump_to_frame(&mut self, n: u64) {
        for _ in 0..10_000 {
            if self.h.frames() > n && self.h.pending() == 0 {
                return;
            }
            self.app.pump(1);
        }
        panic!("no frame");
    }
}

// ----- the assertions -----

fn caret_mismatches(cols: usize, rows: usize, l: Layout, class: &str) -> Vec<String> {
    caret_mismatches_cfg(cols, rows, l, class, &|_| {})
}

fn caret_mismatches_cfg(
    cols: usize,
    rows: usize,
    l: Layout,
    class: &str,
    cfg: &dyn Fn(&mut CodeEdit),
) -> Vec<String> {
    let mut s = scene_cfg(cols, rows, layout_rect(l), &sample(), cfg);
    caret_rows(&mut s)
        .into_iter()
        .filter(|r| classify(r.line, r.col, &s.line(r.line)) == class)
        .filter(|r| match (r.expected, r.cursor) {
            (Some(e), Some(c)) => e != c,
            _ => !(r.cursor.is_some() && (r.want == r.under || r.want == "(eol)")),
        })
        .map(|r| {
            format!(
                "{}:{} expected {:?} cursor {:?}",
                r.line, r.col, r.expected, r.cursor
            )
        })
        .collect()
}

/// Clicks on the cells of line `line`'s text (`n` cells from its start): the (cell, wanted col, got col) that differ.
fn click_mismatches(s: &mut Scene, line: usize, n: i32) -> Vec<(i32, usize, usize)> {
    let (oc, row) = s.line_origin(line).expect("line on screen");
    let text = s.line(line);
    let mut bad = Vec::new();
    for dc in 0..n {
        s.click(oc + dc, row);
        let got = s.caret();
        let (want, alt) = click_truth(&text, dc);
        if got.line != line || (got.col != want && Some(got.col) != alt) {
            bad.push((oc + dc, want, got.col));
        }
    }
    bad
}

#[test]
fn caret_on_plain_text_in_a_cell_aligned_editor() {
    for (cols, rows) in [(80, 24), (120, 36), (160, 48)] {
        let bad = caret_mismatches(cols, rows, None, "plain");
        assert!(bad.is_empty(), "{cols}x{rows}: {bad:#?}");
    }
}

#[test]
fn caret_after_tabs() {
    let bad = caret_mismatches_cfg(80, 24, None, "after tab", &|e: &mut CodeEdit| {
        e.set_keep_tabs(true)
    });
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn clicks_on_plain_text_in_a_cell_aligned_editor() {
    let mut s = scene(80, 24, None, &sample());
    let bad = click_mismatches(&mut s, 0, 20);
    assert!(bad.is_empty(), "(cell, want, got): {bad:?}");
}

#[test]
fn caret_after_wide_characters() {
    let bad = caret_mismatches(80, 24, None, "after wide");
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn clicks_after_wide_characters() {
    let mut s = scene(80, 24, None, &sample());
    let bad = click_mismatches(&mut s, 2, 26);
    assert!(bad.is_empty(), "(cell, want, got): {bad:?}");
}

#[test]
fn wide_characters_drawn_whole_with_highlighting() {
    let s = scene_cfg(80, 24, None, &sample(), &|e: &mut CodeEdit| {
        e.set_language(CodeLanguage::Rust)
    });
    let (_, row) = s.line_origin(2).unwrap();
    let shown = s.h.row(row as usize);
    assert!(
        shown.contains("let s = \"\u{4e16}\u{754c}\"; // wide"),
        "{shown:?}"
    );
    let (_, row) = s.line_origin(3).unwrap();
    let shown = s.h.row(row as usize);
    assert!(shown.contains("emoji \u{1f600} ok"), "{shown:?}");
}

#[test]
fn caret_after_combining_marks() {
    let bad = caret_mismatches(80, 24, None, "after combining");
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn caret_in_an_editor_off_the_cell_grid() {
    let bad = caret_mismatches(80, 24, Some((4, 0, 600, 480)), "plain");
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn clicks_in_an_editor_off_the_cell_grid() {
    let mut s = scene(80, 24, Some(Rect::bounds(4, 0, 600, 480)), &sample());
    let bad = click_mismatches(&mut s, 0, 20);
    assert!(bad.is_empty(), "(cell, want, got): {bad:?}");
}

/// Every sub-cell offset of the editor (1 to 7 pixels past a cell edge, and down): the caret and clicks on line 0.
#[test]
fn caret_and_clicks_at_every_sub_cell_offset() {
    for dx in 1..8 {
        let l = Some((8 + dx, 10, 600, 480));
        let bad = caret_mismatches(120, 36, l, "plain");
        assert!(bad.is_empty(), "offset {dx}: {bad:#?}");
        let mut s = scene(120, 36, layout_rect(l), &sample());
        let bad = click_mismatches(&mut s, 0, 16);
        assert!(bad.is_empty(), "offset {dx}: (cell, want, got): {bad:?}");
    }
}

/// An editor off the grid: a selection highlights the cells of the selected characters.
#[test]
fn selection_cells_in_an_editor_off_the_cell_grid() {
    let mut s = scene(80, 24, Some(Rect::bounds(4, 0, 600, 480)), "abcdefgh\nxyz");
    let (oc, row) =
        s.h.find("abcdefgh")
            .map(|(c, r)| (c as i32, r as i32))
            .unwrap();
    s.set_caret(0, 2);
    for _ in 0..3 {
        s.key(VirtualKey::RIGHT, shift(&[ShiftKey::Shift]));
    }
    let plain = s.h.cell((oc + 7) as usize, row as usize).map(|c| c.bg);
    let lit: Vec<i32> = (oc..oc + 8)
        .filter(|c| s.h.cell(*c as usize, row as usize).map(|x| x.bg) != plain)
        .map(|c| c - oc)
        .collect();
    assert_eq!(lit, vec![2, 3, 4], "selected \"cde\"");
    assert_eq!(s.cursor(), Some((oc + 5, row)), "the cursor after \"e\"");
}

#[test]
fn caret_after_horizontal_scroll_in_an_odd_width_editor() {
    let mut s = scene(80, 24, Some(Rect::bounds(0, 0, 597, 480)), &sample());
    let mut bad = Vec::new();
    for c in [100usize, 120, 140] {
        s.set_caret(5, c);
        let want = s.line(5).chars().nth(c).unwrap().to_string();
        let (cc, cr) = s.cursor().unwrap();
        let under = glyph(&s.h, cc, cr);
        if under != want {
            bad.push(format!(
                "5:{c} cursor ({cc},{cr}) shows {under:?}, the caret is before {want:?}"
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Scrolled right in an editor whose width is not a whole number of cells, also off the grid: a click on a cell
/// puts the caret before the character drawn there.  Line 5 is `L005|` and then `<NN>` for NN = 00..39, so `<25>`
/// starts at column 5 + 4 * 25 = 105.
#[test]
fn clicks_after_horizontal_scroll_in_an_odd_width_editor() {
    for l in [(0, 0, 597, 480), (4, 0, 597, 480)] {
        let mut s = scene(80, 24, layout_rect(Some(l)), &sample());
        s.set_caret(5, 140);
        let (oc, row) =
            s.h.find("<25>")
                .map(|(c, r)| (c as i32, r as i32))
                .expect("<25> in view");
        let mut bad = Vec::new();
        for (dc, want) in [(0, 105), (1, 106), (2, 107), (3, 108), (4, 109)] {
            s.click(oc + dc, row);
            let got = s.caret();
            if got != TextPos::new(5, want) {
                bad.push((oc + dc, want, got));
            }
        }
        assert!(bad.is_empty(), "{l:?}: (cell, want, got) {bad:?}");
        s.set_caret(5, 107);
        assert_eq!(
            s.cursor(),
            Some((oc + 2, row)),
            "{l:?}: the cursor on the 5 of <25>"
        );
    }
}

/// Wide characters by hand: `ab世界cd` takes cells a 0, b 1, 世 2-3, 界 4-5, c 6, d 7 (relative to the line start).
#[test]
fn wide_characters_by_hand() {
    let text = "0123456789\nab\u{4e16}\u{754c}cd\n\u{4e16}\u{754c}\u{4e16}\u{754c}\u{4e16}\u{754c}\nx\u{1f600}y\ne\u{301}x";
    let mut s = scene(80, 24, Some(Rect::bounds(4, 0, 600, 480)), text);
    let (oc, r0) =
        s.h.find("0123456789")
            .map(|(c, r)| (c as i32, r as i32))
            .unwrap();
    // The caret before each character of line 1, and at its end.
    for (col, cell) in [(0, 0), (1, 1), (2, 2), (3, 4), (4, 6), (5, 7), (6, 8)] {
        s.set_caret(1, col);
        assert_eq!(s.cursor(), Some((oc + cell, r0 + 1)), "caret 1:{col}");
    }
    // After an emoji (two cells) and after a combining accent (no cell of its own).
    for (line, col, cell) in [(3, 1, 1), (3, 2, 3), (3, 3, 4), (4, 2, 1), (4, 3, 2)] {
        s.set_caret(line, col);
        assert_eq!(
            s.cursor(),
            Some((oc + cell, r0 + line as i32)),
            "caret {line}:{col}"
        );
    }
    // Clicks: a cell in a character's second half puts the caret after it (the nearer edge).
    for (cell, col) in [(1, 1), (2, 2), (3, 3), (4, 3), (5, 4), (6, 4), (7, 5)] {
        s.click(oc + cell, r0 + 1);
        assert_eq!(s.caret(), TextPos::new(1, col), "click on cell {cell}");
    }
    // A selection of "b世界" lights cells 1 to 5.
    s.set_caret(1, 1);
    for _ in 0..3 {
        s.key(VirtualKey::RIGHT, shift(&[ShiftKey::Shift]));
    }
    assert_eq!(s.app[s.e].selected_text(), "b\u{4e16}\u{754c}");
    let plain = s.h.cell((oc + 7) as usize, (r0 + 1) as usize).map(|c| c.bg);
    let lit: Vec<i32> = (0..10)
        .filter(|c| s.h.cell((oc + c) as usize, (r0 + 1) as usize).map(|x| x.bg) != plain)
        .collect();
    assert_eq!(lit, vec![1, 2, 3, 4, 5], "the selected cells");
    // Up/Down keep the visual column in cells: 0:6 (cell 6) is 2:3 (cells 6-7), 0:5 (in the third CJK
    // character) is 2:2, and back up the wanted column is kept.
    for (from, to) in [(6, 3), (5, 2)] {
        s.set_caret(0, from);
        s.key(VirtualKey::DOWN, ShiftState::empty());
        s.key(VirtualKey::DOWN, ShiftState::empty());
        assert_eq!(s.caret(), TextPos::new(2, to), "Down Down from 0:{from}");
        s.key(VirtualKey::UP, ShiftState::empty());
        s.key(VirtualKey::UP, ShiftState::empty());
        assert_eq!(s.caret(), TextPos::new(0, from), "Up Up back to 0:{from}");
    }
}

/// Word wrap in an editor off the cell grid.  The editor is at x 3 (its frame a cell, the gutter 5 cells), so the
/// text area starts at x 51 and the text on the next cell edge, x 56 (cell 7).  The text area is 402 px wide and
/// ends at x 453, inside cell 56: 49 whole cells, so a row holds 49 characters, cells 7 to 55.  The line is 156
/// letters without a space: rows of columns 0..49, 49..98, 98..147, 147..156, on screen rows 1 to 4.
#[test]
fn word_wrap_in_an_editor_off_the_cell_grid() {
    let line: String = "abcdefghijklmnopqrstuvwxyz".repeat(6);
    let text = format!("{line}\nend");
    let mut s = scene_cfg(
        80,
        24,
        Some(Rect::bounds(3, 0, 458, 480)),
        &text,
        &|e: &mut CodeEdit| e.set_word_wrap(true),
    );
    let chars: Vec<char> = line.chars().collect();
    let rows = [(0usize, 49usize), (49, 98), (98, 147), (147, 156)];
    // (a) Every row drawn whole, its last character included.
    for (r, &(from, to)) in rows.iter().enumerate() {
        let want: String = chars[from..to].iter().collect();
        let shown: String = s.h.row(r + 1).chars().skip(7).take(to - from).collect();
        assert_eq!(shown, want, "row {r}: {:?}", s.h.row(r + 1));
    }
    // (b) The caret on the last character of each full row, and at the line's end, is on a drawn cell.
    for (r, &(from, to)) in rows.iter().enumerate() {
        s.set_caret(0, to - 1);
        assert_eq!(
            s.cursor(),
            Some((7 + (to - 1 - from) as i32, r as i32 + 1)),
            "caret 0:{}",
            to - 1
        );
    }
    s.set_caret(0, 156);
    assert_eq!(s.cursor(), Some((7 + 9, 4)), "caret at the end of the line");
    // (c) A click on every cell of a full row puts the caret before the character drawn there.
    for (r, &(from, to)) in rows.iter().take(3).enumerate() {
        for k in 0..(to - from) {
            s.click(7 + k as i32, r as i32 + 1);
            assert_eq!(
                s.caret(),
                TextPos::new(0, from + k),
                "click on cell ({}, {})",
                7 + k,
                r + 1
            );
        }
    }
}
