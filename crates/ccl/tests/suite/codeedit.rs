//! The code editor driven through `App` on the text widgetset: keys,
//! typing, clicks, shortcuts falling through, events, painting, and
//! timing checks on 5000-line Rust, JavaScript and Python files.
#![cfg(feature = "code-editor")]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use ccl::controls::PaintInfo;
use ccl::extra::*;
use ccl::graphics::{Canvas, PenStyle, TextMetrics};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn app() -> App {
    App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ))
}

/// A form with a focused 60x20-cell Rust editor at its origin.
fn setup(text: &str) -> (App, Handle<Form>, Handle<CodeEdit>) {
    let mut app = app();
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(64 * 8, 22 * 16);
    let e = app.create_control::<CodeEdit>(Some(f.id()), f.id());
    {
        let ed = &mut app[e];
        ed.set_tab_width(4);
        ed.set_language(CodeLanguage::Rust);
        ed.set_text(text);
        ed.set_bounds(0, 0, 60 * 8, 20 * 16);
    }
    app.show_form(f);
    app.set_focus(e.id());
    (app, f, e)
}

fn none() -> ShiftState {
    ShiftState::empty()
}

fn ctrl() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl])
}

#[test]
fn typing_keys_and_undo_through_the_application() {
    let (mut app, _, e) = setup("fn main() {\n}\n");
    let changes = Rc::new(RefCell::new(0));
    let c2 = changes.clone();
    app[e].on_change.set(move |_, _, _| *c2.borrow_mut() += 1);
    app[e].set_caret(TextPos::new(0, 11), false);
    assert!(app.key_down(VirtualKey::RETURN, none()));
    app.type_text("let v = vec![1");
    assert_eq!(app[e].text(), "fn main() {\n    let v = vec![1]\n}\n");
    app.key_down(VirtualKey::END, none());
    app.type_text(";");
    assert_eq!(app[e].line_text(1), "    let v = vec![1];");
    assert!(*changes.borrow() > 0);
    assert!(app[e].modified());
    app.key_down(VirtualKey::from_char('z'), ctrl());
    app.key_down(VirtualKey::from_char('z'), ctrl());
    app.key_down(VirtualKey::from_char('z'), ctrl());
    assert_eq!(app[e].text(), "fn main() {\n}\n");
    assert!(!app[e].modified());
    app.key_down(VirtualKey::from_char('y'), ctrl());
    assert_eq!(app[e].line_text(1), "    ");
}

#[test]
fn unhandled_shortcuts_reach_the_menu() {
    let (mut app, f, e) = setup("x");
    let hits = Rc::new(RefCell::new(Vec::new()));
    for (name, key, shift) in [
        ("save", VirtualKey::from_char('s'), ctrl()),
        ("goto def", VirtualKey(0x7B), none()),
        ("back", VirtualKey::LEFT, ShiftState::of(&[ShiftKey::Alt])),
        (
            "format",
            VirtualKey::from_char('f'),
            ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
        ),
    ] {
        let a = app.create::<Action>(Some(f.id()));
        let h = hits.clone();
        let act = app.get_mut::<Action>(a).unwrap();
        act.set_shortcut(ShortCut::new(key, shift));
        act.on_execute.set(move |_, _, _| h.borrow_mut().push(name));
    }
    app.key_down(VirtualKey::from_char('s'), ctrl());
    app.key_down(VirtualKey(0x7B), none());
    app.key_down(VirtualKey::LEFT, ShiftState::of(&[ShiftKey::Alt]));
    app.key_down(
        VirtualKey::from_char('f'),
        ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
    );
    assert_eq!(*hits.borrow(), vec!["save", "goto def", "back", "format"]);
    assert_eq!(app[e].text(), "x");
}

#[test]
fn clicks_place_the_caret_and_alt_click_adds_cursors() {
    let (mut app, f, e) = setup("abc\ndefgh\nijk\n");
    // The gutter is 5 cells wide on a character widgetset (a column for marks, 2 digits, a
    // blank, the fold column).
    let at = |col: i32, row: i32| Point::new((5 + col) * 8 + 2, row * 16 + 4);
    app.click_at(f.id(), at(3, 1));
    assert_eq!(app[e].caret(), TextPos::new(1, 3));
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left, ShiftKey::Alt]),
        at(1, 2),
    );
    app.mouse_up(f.id(), MouseButton::Left, none(), at(1, 2));
    assert_eq!(app[e].cursor_count(), 2);
    app.type_text("X");
    assert_eq!(app[e].text(), "abc\ndefXgh\niXjk\n");
    // Esc collapses to one cursor.
    assert!(app.key_down(VirtualKey::ESCAPE, none()));
    assert_eq!(app[e].cursor_count(), 1);
    // Drag selects.
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left]),
        at(0, 0),
    );
    app.mouse_move(f.id(), ShiftState::of(&[ShiftKey::Left]), at(2, 1));
    app.mouse_up(f.id(), MouseButton::Left, none(), at(2, 1));
    assert_eq!(app[e].selected_text(), "abc\nde");
    // Ctrl+Click asks for the definition.
    let def = Rc::new(RefCell::new(None));
    let d2 = def.clone();
    app[e]
        .on_definition_request
        .set(move |_, _, p: &mut TextPos| *d2.borrow_mut() = Some(*p));
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Left, ShiftKey::Ctrl]),
        at(1, 2),
    );
    app.mouse_up(f.id(), MouseButton::Left, none(), at(1, 2));
    assert_eq!(*def.borrow(), Some(TextPos::new(2, 1)));
}

#[test]
fn request_events_fire_from_input() {
    let (mut app, f, e) = setup("\n\n\n\nfn f() {\n    \n}\n");
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    {
        let ed = &mut app[e];
        let l = log.clone();
        ed.on_completion_request
            .set(move |_, _, a: &mut CompletionRequestArgs| {
                l.borrow_mut()
                    .push(format!("complete {:?} {}", a.trigger, a.manual))
            });
        let l = log.clone();
        ed.on_signature_request
            .set(move |_, _, a: &mut SignatureRequestArgs| {
                l.borrow_mut()
                    .push(format!("signature {:?} {}", a.trigger, a.retrigger))
            });
        let l = log.clone();
        ed.on_caret_moved
            .set(move |_, _, _| l.borrow_mut().push("caret".into()));
        ed.set_caret(TextPos::new(5, 4), false);
    }
    app.type_text("x.");
    app.key_down(VirtualKey::SPACE, ctrl());
    // Win32 types a space after Ctrl+Space: it is swallowed.
    app.key_press(' ');
    app.type_text("(");
    let l = log.borrow().clone();
    assert!(l.contains(&"complete Some('x') false".to_string()), "{l:?}");
    assert!(l.contains(&"complete Some('.') false".to_string()), "{l:?}");
    assert!(l.contains(&"complete None true".to_string()), "{l:?}");
    assert!(
        l.contains(&"signature Some('(') false".to_string()),
        "{l:?}"
    );
    assert!(l.iter().any(|x| x == "caret"));
    assert_eq!(app[e].line_text(5), "    x.()");
    // The IDE answers; the list filters and Enter accepts.
    app[e].show_completions(
        TextPos::new(5, 7),
        vec![
            CompletionEntry::new("len", CompletionEntryKind::Method),
            CompletionEntry::new("iter", CompletionEntryKind::Method),
        ],
    );
    app[e].show_signature("fn f(a: i32)", None, Some((5, 11)), (0, 1));
    assert!(app[e].completion_visible() && app[e].signature_visible());
    app.sync();
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(
        text.contains("len") && text.contains("iter"),
        "the list is drawn:\n{text}"
    );
    assert!(
        text.contains("fn f(a: i32)"),
        "the signature is drawn:\n{text}"
    );
    assert!(app.key_down(VirtualKey::ESCAPE, none()));
    assert!(!app[e].completion_visible());
    assert!(app.key_down(VirtualKey::ESCAPE, none()));
    assert!(!app[e].signature_visible());
}

#[test]
fn hover_request_after_the_mouse_rests() {
    let (mut app, f, e) = setup("let value = 1;\n");
    let asked = Rc::new(RefCell::new(None));
    let a2 = asked.clone();
    app[e].set_hover_delay(0);
    app[e]
        .on_hover_request
        .set(move |_, _, p: &mut TextPos| *a2.borrow_mut() = Some(*p));
    app.mouse_move(f.id(), none(), Point::new((4 + 6) * 8 + 2, 4));
    app.idle();
    assert_eq!(
        *asked.borrow(),
        Some(TextPos::new(0, 4)),
        "the word's start"
    );
    app[e].show_hover(TextPos::new(0, 4), "```rust\nlet value: i32\n```");
    assert!(app[e].hover_visible());
    // A key press hides it.
    app.key_down(VirtualKey::RIGHT, none());
    assert!(!app[e].hover_visible());
}

#[test]
fn renders_on_the_text_widgetset() {
    let (mut app, f, e) = setup("fn main() {\n    println!(\"hi\");\n}\n");
    app[e].set_diagnostics(vec![EditorDiagnostic {
        range: TextRange::on_line(1, 4, 12),
        severity: DiagnosticSeverity::Error,
        message: "boom".into(),
        source: None,
        code: None,
        related: Vec::new(),
    }]);
    let v = app[e].version();
    app[e].set_inlay_hints(
        v,
        vec![InlayHint {
            pos: TextPos::new(0, 9),
            label: "-> ()".into(),
            padding_left: true,
            padding_right: false,
        }],
    );
    app.sync();
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[1].contains(" 1") && lines[1].contains("main() -> () {"),
        "{}",
        lines[1]
    );
    assert!(lines[2].contains("println!(\"hi\");"), "{}", lines[2]);
    // Folding shows a marker.
    app[e].fold(0);
    app.sync();
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.lines().nth(1).unwrap().contains("..."), "{text}");
    assert!(text.lines().nth(2).unwrap().contains('}'), "{text}");
}

#[test]
fn rfm_tab_still_round_trips() {
    let (mut app, _, e) = setup("");
    let src = "object Form1: Form\n  Caption = 'Hi'\nend\n";
    app[e].set_language(CodeLanguage::Rfm);
    app[e].set_text(src);
    assert_eq!(app[e].text(), src);
    assert_eq!(app[e].lines().len(), 4);
}

// ---- timing ------------------------------------------------------------------

/// A pixel canvas that draws nothing (7x15 glyphs).
struct NullCanvas {
    clip: Option<Rect>,
    origin: Point,
    ops: usize,
}

impl TextMetrics for NullCanvas {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 15)
    }
}

impl Canvas for NullCanvas {
    fn fill_rect(&mut self, _r: Rect, _color: Color) {
        self.ops += 1;
    }
    fn frame_rect(&mut self, _r: Rect, _color: Color) {
        self.ops += 1;
    }
    fn line(&mut self, _from: Point, _to: Point, _color: Color, _style: PenStyle) {
        self.ops += 1;
    }
    fn text_out(&mut self, _pos: Point, _text: &str, _font: &Font, _color: Color) {
        self.ops += 1;
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        std::mem::replace(&mut self.clip, r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

fn big_rust_file(lines: usize) -> String {
    let mut s = String::from("//! A generated file.\nuse std::collections::HashMap;\n\n");
    let mut i = 0;
    while s.lines().count() < lines {
        s.push_str(&format!(
            "/// Function number {i}.\n#[inline]\npub fn function_{i}(map: &mut HashMap<String, u32>, x: u32) -> Option<u32> {{\n    let key = format!(\"k{{}}\", x + {i});\n    if let Some(v) = map.get(&key) {{\n        return Some(*v * 2); // double it\n    }}\n    map.insert(key, x);\n    None\n}}\n\n"
        ));
        i += 1;
    }
    s
}

fn big_js_file(lines: usize) -> String {
    let mut s = String::from("// A generated file.\nimport { readFile } from 'fs';\n\n");
    let mut i = 0;
    while s.lines().count() < lines {
        s.push_str(&format!(
            "/** Function number {i}. */\nexport function function{i}(map, x) {{\n  const key = `k${{x + {i}}}`;\n  if (map.has(key)) {{\n    return map.get(key) * 2; // double it\n  }}\n  map.set(key, {{ value: x, name: \"n{i}\" }});\n  return null;\n}}\n\n"
        ));
        i += 1;
    }
    s
}

fn big_python_file(lines: usize) -> String {
    let mut s = String::from("# A generated file.\nimport os\n\n");
    let mut i = 0;
    while s.lines().count() < lines {
        s.push_str(&format!(
            "def function_{i}(table, x):\n    \"\"\"Function number {i}.\"\"\"\n    key = f\"k{{x + {i}}}\"\n    if key in table:\n        return table[key] * 2  # double it\n    table[key] = {{\"value\": x, \"name\": 'n{i}'}}\n    return None\n\n\n"
        ));
        i += 1;
    }
    s
}

/// Loads `src` as `lang`, types 100 keys in the middle repainting after
/// each, then repaints alone: (load + parse, per key, per repaint).
fn time_editing(
    lang: CodeLanguage,
    src: &str,
) -> (
    std::time::Duration,
    std::time::Duration,
    std::time::Duration,
) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e = app.create_control::<CodeEdit>(Some(f.id()), f.id());
    let t0 = Instant::now();
    {
        let ed = &mut app[e];
        ed.set_bounds(0, 0, 1200, 900);
        ed.set_tab_width(4);
        ed.set_language(lang);
        ed.set_show_minimap(true);
        ed.set_text(src);
    }
    let load = t0.elapsed();
    let lines = app[e].line_count();
    assert!(lines >= 5000);
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font {
            name: "Consolas".into(),
            size: 10,
            ..Font::default()
        },
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 1200, 900),
    };
    let mut c = NullCanvas {
        clip: None,
        origin: Point::default(),
        ops: 0,
    };
    app[e].paint(&mut c, &info);
    // Type in the middle of the file, repainting after every key.
    app[e].goto(TextPos::new(2500, 4));
    let n = 100;
    let t1 = Instant::now();
    for i in 0..n {
        let ch = if i % 10 == 9 { '\n' } else { 'a' };
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
            if ch == '\n' {
                ed.key_down(
                    app,
                    &mut KeyArgs {
                        key: Some(VirtualKey::RETURN),
                        shift: ShiftState::empty(),
                    },
                );
            } else {
                ed.key_press(app, &mut KeyPressArgs { ch: Some(ch) });
            }
        });
        app[e].paint(&mut c, &info);
    }
    let per_key = t1.elapsed() / n;
    // Paint alone.
    let t2 = Instant::now();
    for _ in 0..20 {
        app[e].paint(&mut c, &info);
    }
    let per_paint = t2.elapsed() / 20;
    println!(
        "5000-line {} file: load+parse {load:?}, type+repaint {per_key:?} per key, repaint {per_paint:?}, {} canvas ops",
        lang.name(),
        c.ops
    );
    assert!(app[e].line_text(2500).contains("aaaaaaaaa"));
    (load, per_key, per_paint)
}

#[test]
fn typing_and_repainting_a_5000_line_file_stays_fast() {
    for (lang, src) in [
        (CodeLanguage::Rust, big_rust_file(5000)),
        (CodeLanguage::JavaScript, big_js_file(5000)),
        (CodeLanguage::Python, big_python_file(5000)),
    ] {
        let (_, per_key, _) = time_editing(lang, &src);
        // Generous bounds (debug builds compile tree-sitter without optimization).
        assert!(
            per_key.as_millis() < 150,
            "{lang:?}: typing is too slow: {per_key:?}"
        );
    }
}

#[test]
fn edits_made_by_the_ide_keep_the_view_on_the_same_text() {
    let text: String = (0..200).map(|i| format!("// line {i}\n")).collect();
    let (mut app, _f, e) = setup(&text);
    app[e].scroll_to_line(100);
    app[e].goto(TextPos::new(105, 0));
    let top = app[e].top_line();
    // Three lines inserted above the view (a handler stub near the top).
    let edit = (
        TextRange {
            start: TextPos::new(5, 0),
            end: TextPos::new(5, 0),
        },
        "a\nb\nc\n".to_string(),
    );
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.apply_edits_keeping_view(app, &[edit]));
    assert_eq!(app[e].top_line(), top + 3, "the same text stays at the top");
    assert_eq!(
        app[e].line_text(app[e].top_line()),
        format!("// line {top}")
    );
    // Below the view, nothing moves.
    let edit = (
        TextRange {
            start: TextPos::new(190, 0),
            end: TextPos::new(190, 0),
        },
        "z\n".to_string(),
    );
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.apply_edits_keeping_view(app, &[edit]));
    assert_eq!(app[e].top_line(), top + 3);
}

/// The glyph margin (breakpoints) is one generous click target: its full
/// width and every pixel row of a line report that line, the line under
/// a sticky header is the header's, a wrapped line's rows are the line's,
/// nothing below the last line, and the hover hint follows the mouse.
#[test]
fn glyph_margin_clicks_hit_the_line_shown() {
    use ccl::extra::codeedit::{Decorations, GutterArea, GutterClickArgs, GutterGlyph, GutterMark};
    // Pixel metrics: a character widgetset has no glyph margin.
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(700, 400);
    let e = app.create_control::<CodeEdit>(Some(f.id()), f.id());
    let src: String = (0..60)
        .map(|i| match i % 10 {
            0 => format!("fn f{i}() {{\n"),
            9 => "}\n".to_string(),
            _ => format!("    let v{i} = {i};\n"),
        })
        .collect();
    {
        let ed = &mut app[e];
        ed.set_bounds(0, 0, 600, 300);
        ed.set_language(CodeLanguage::Rust);
        ed.set_text(&src);
        ed.set_sticky_scroll(true);
    }
    app.show_form(f);
    let got = Rc::new(RefCell::new(Vec::new()));
    let g2 = got.clone();
    app[e]
        .on_gutter_click
        .set(move |_, _, a: &mut GutterClickArgs| {
            g2.borrow_mut().push((a.line, a.area));
            a.handled = a.area == GutterArea::Glyph;
        });
    let click = |app: &mut App, x: i32, y: i32| -> Option<(usize, GutterArea)> {
        got.borrow_mut().clear();
        app.mouse_down(
            f.id(),
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Left]),
            Point::new(x, y),
        );
        app.mouse_up(f.id(), MouseButton::Left, none(), Point::new(x, y));
        got.borrow().last().copied()
    };
    assert_eq!(click(&mut app, 1, 1), Some((0, GutterArea::Glyph)));
    let top = app[e].pos_to_point(TextPos::new(0, 0)).unwrap();
    let lh = app[e].pos_to_point(TextPos::new(1, 0)).unwrap().y - top.y;
    assert!(lh > 4, "line height {lh}");
    // The margin is at least a line high wide (a square glyph, an easy
    // target), and all of it is the glyph margin.
    let mut w = 0;
    while w < 100 && click(&mut app, w, 2 * lh + lh / 2) == Some((2, GutterArea::Glyph)) {
        w += 1;
    }
    assert!(w >= lh, "glyph margin {w} px wide, line height {lh}");
    assert!(w < top.x, "the line numbers follow it");
    assert_eq!(
        click(&mut app, w, 2 * lh + lh / 2).map(|c| c.1),
        Some(GutterArea::Numbers)
    );
    // Every pixel row of a line is that line.
    for y in [3 * lh, 3 * lh + lh / 2, 4 * lh - 1] {
        assert_eq!(
            click(&mut app, w / 2, y),
            Some((3, GutterArea::Glyph)),
            "y = {y}"
        );
    }
    // A handled click selects nothing and leaves the caret.
    app[e].set_caret(TextPos::new(5, 2), false);
    click(&mut app, w / 2, 7 * lh + 2);
    assert_eq!(
        (app[e].caret(), app[e].has_selection()),
        (TextPos::new(5, 2), false)
    );
    // Scrolled into f20's body: the sticky header (row 0) is line 20 and
    // the rows below it are the lines shown there.
    app[e].scroll_to_line(23);
    let top_line = app[e].top_line();
    assert_eq!(app[e].sticky_lines(), vec![20]);
    assert_eq!(
        click(&mut app, w / 2, lh / 2),
        Some((20, GutterArea::Glyph))
    );
    assert_eq!(
        click(&mut app, w / 2, 2 * lh + lh / 2),
        Some((top_line + 2, GutterArea::Glyph))
    );
    // The line numbers over the header still scroll to it (no event).
    assert_eq!(click(&mut app, w + 2, lh / 2), None);
    // Below the last line: nothing.
    app[e].set_text("fn main() {\n}\n");
    app[e].scroll_to_line(0);
    assert_eq!(click(&mut app, w / 2, 10 * lh), None);
    // A wrapped line's rows all belong to it.
    app[e].set_word_wrap(true);
    app[e].set_text(&format!("let s = \"{}\";\nlet t = 1;\n", "x".repeat(300)));
    let second = app[e].pos_to_point(TextPos::new(1, 0)).unwrap().y;
    assert!(second >= 2 * lh, "line 0 wraps");
    assert_eq!(
        click(&mut app, w / 2, lh + lh / 2),
        Some((0, GutterArea::Glyph))
    );
    assert_eq!(
        click(&mut app, w / 2, second + 1),
        Some((1, GutterArea::Glyph))
    );
    // The hover hint: on the line under the mouse in the margin, not on
    // a line with a glyph, not in the line numbers.
    app[e].set_word_wrap(false);
    app[e].set_text("a\nb\nc\nd\n");
    app[e].set_gutter_hint(Some(GutterMark::new(
        0,
        GutterGlyph::Dot,
        Color::Rgb(240, 176, 176),
    )));
    app.mouse_move(f.id(), none(), Point::new(w / 2, 2 * lh + 1));
    assert_eq!(app[e].gutter_hint_line(), Some(2));
    app[e].set_decorations(
        "debug",
        Decorations {
            gutter: vec![GutterMark::new(2, GutterGlyph::Dot, Color::Rgb(200, 0, 0))],
            ..Default::default()
        },
    );
    assert_eq!(app[e].gutter_hint_line(), None, "a breakpoint is there");
    app.mouse_move(f.id(), none(), Point::new(w / 2, lh + 1));
    assert_eq!(app[e].gutter_hint_line(), Some(1));
    app.mouse_move(f.id(), none(), Point::new(w + 2, lh + 1));
    assert_eq!(app[e].gutter_hint_line(), None);
}

/// Input is measured with the editor's own font, as painted: while it
/// handles a click the editor is out of the registry, and the font looked
/// up there was the default one (clicks landed lines below the line
/// clicked with a larger editor font).
#[test]
fn clicks_are_measured_in_the_editor_font() {
    use ccl::extra::codeedit::{GutterArea, GutterClickArgs};
    let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(700, 600);
    let e = app.create_control::<CodeEdit>(Some(f.id()), f.id());
    {
        let ed = &mut app[e];
        ed.set_bounds(0, 0, 600, 500);
        ed.set_text(
            "a
b
c
d
e
f
g
",
        );
        ed.set_font(Font {
            size: 16,
            ..Default::default()
        });
    }
    app.show_form(f);
    let got = Rc::new(RefCell::new(None));
    let g2 = got.clone();
    app[e]
        .on_gutter_click
        .set(move |_, _, a: &mut GutterClickArgs| {
            *g2.borrow_mut() = Some(a.line);
            a.handled = a.area == GutterArea::Glyph;
        });
    // 16 x 32 pixel glyphs: rows 35 pixels high.
    let lh = 35;
    for line in [1, 3, 5] {
        let y = line as i32 * lh + lh / 2;
        app.mouse_down(
            f.id(),
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Left]),
            Point::new(2, y),
        );
        app.mouse_up(f.id(), MouseButton::Left, none(), Point::new(2, y));
        assert_eq!(*got.borrow(), Some(line), "y = {y}");
    }
    // And the text: a click on line 4, column 0 puts the caret there.
    let x = app[e].pos_to_point(TextPos::new(4, 0)).unwrap().x + 2;
    app.click_at(f.id(), Point::new(x, 4 * lh + lh / 2));
    assert_eq!(app[e].caret(), TextPos::new(4, 0));
}

/// A focused HTML editor (tab width 2, as the IDE's web files).
fn setup_html(text: &str) -> (App, Handle<Form>, Handle<CodeEdit>) {
    let (app, f, e) = setup("");
    let mut app = app;
    {
        let ed = &mut app[e];
        ed.set_tab_width(2);
        ed.set_language(CodeLanguage::Html);
        ed.set_text(text);
    }
    (app, f, e)
}

#[test]
fn enter_between_html_tags_opens_an_indented_line() {
    let (mut app, _, e) = setup_html("<div></div>\n<br>\n<p class=\"a\">\n");
    app[e].set_caret(TextPos::new(0, 5), false);
    app.key_down(VirtualKey::RETURN, none());
    assert_eq!(app[e].text(), "<div>\n  \n</div>\n<br>\n<p class=\"a\">\n");
    assert_eq!(app[e].caret(), TextPos::new(1, 2));
    // A void element does not indent; an open start tag does.
    app[e].set_caret(TextPos::new(3, 4), false);
    app.key_down(VirtualKey::RETURN, none());
    assert_eq!(app[e].line_text(4), "");
    app[e].set_caret(TextPos::new(5, 13), false);
    app.key_down(VirtualKey::RETURN, none());
    assert_eq!(app[e].line_text(6), "  ");
}

#[test]
fn comment_toggle_follows_the_embedded_language_of_a_page() {
    let (mut app, _, e) = setup_html(
        "<p>x</p>\n<script>\n  let a = 1;\n</script>\n<style>\n  p { color: red; }\n</style>\n",
    );
    let toggle = |app: &mut App, line: usize| {
        app[e].set_caret(TextPos::new(line, 3), false);
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
            ed.run_action(app, &EditorAction::ToggleComment)
        });
    };
    toggle(&mut app, 0);
    assert_eq!(app[e].line_text(0), "<!-- <p>x</p> -->");
    toggle(&mut app, 2);
    assert_eq!(app[e].line_text(2), "  // let a = 1;");
    toggle(&mut app, 5);
    assert_eq!(app[e].line_text(5), "  /* p { color: red; } */");
    // And back.
    toggle(&mut app, 0);
    toggle(&mut app, 2);
    toggle(&mut app, 5);
    assert_eq!(
        app[e].text(),
        "<p>x</p>\n<script>\n  let a = 1;\n</script>\n<style>\n  p { color: red; }\n</style>\n"
    );
}

#[test]
fn linked_ranges_are_edited_together() {
    let (mut app, _, e) = setup_html("<div class=\"a\"></div>\n");
    let v = app[e].version();
    app[e].set_linked_ranges(
        v,
        vec![TextRange::on_line(0, 1, 4), TextRange::on_line(0, 17, 20)],
    );
    app[e].set_caret(TextPos::new(0, 4), false);
    app.type_text("x");
    assert_eq!(app[e].line_text(0), "<divx class=\"a\"></divx>");
    assert_eq!(
        (app[e].cursor_count(), app[e].caret()),
        (1, TextPos::new(0, 5))
    );
    // At the start of the name too, and Backspace and Delete.
    app[e].set_caret(TextPos::new(0, 1), false);
    app.type_text("s");
    assert_eq!(app[e].line_text(0), "<sdivx class=\"a\"></sdivx>");
    app[e].set_caret(TextPos::new(0, 6), false);
    app.key_down(VirtualKey::BACK, none());
    app[e].set_caret(TextPos::new(0, 4), false);
    app.key_down(VirtualKey::DELETE, none());
    assert_eq!(app[e].line_text(0), "<sdi class=\"a\"></sdi>");
    assert_eq!(
        app[e].linked_ranges(),
        &[TextRange::on_line(0, 1, 4), TextRange::on_line(0, 17, 20)]
    );
    // A blank ends the name: no longer linked.
    app[e].set_caret(TextPos::new(0, 4), false);
    app.type_text(" ");
    assert_eq!(app[e].line_text(0), "<sdi  class=\"a\"></sdi>");
    // Undo takes back one edit at a time, with one caret.
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.run_action(app, &EditorAction::Undo));
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.run_action(app, &EditorAction::Undo));
    assert_eq!(app[e].cursor_count(), 1);
    // Another version's ranges are ignored.
    app[e].set_linked_ranges(
        v,
        vec![TextRange::on_line(0, 1, 2), TextRange::on_line(0, 5, 6)],
    );
    assert_ne!(
        app[e].linked_ranges(),
        &[TextRange::on_line(0, 1, 2), TextRange::on_line(0, 5, 6)]
    );
}

#[test]
fn snippets_are_inserted_at_the_caret() {
    let (mut app, _, e) = setup_html("<div>\n<a href=\n");
    app[e].set_caret(TextPos::new(0, 5), false);
    assert!(
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.insert_snippet(app, "$0</div>"))
            .unwrap()
    );
    assert_eq!(
        (app[e].line_text(0), app[e].caret()),
        ("<div></div>".to_string(), TextPos::new(0, 5))
    );
    app[e].set_caret(TextPos::new(1, 8), false);
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.insert_snippet(app, "\"$1\""));
    assert_eq!(
        (app[e].line_text(1), app[e].caret()),
        ("<a href=\"\"".to_string(), TextPos::new(1, 9))
    );
    // Tab leaves the quotes.
    app.key_down(VirtualKey::TAB, none());
    assert_eq!(app[e].caret(), TextPos::new(1, 10));
    // One undo step each.
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.run_action(app, &EditorAction::Undo));
    assert_eq!(app[e].line_text(1), "<a href=");
}

#[test]
fn trigger_characters_ask_for_completions_and_typing_is_reported() {
    let (mut app, _, e) = setup_html("<p class=></p>\n");
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    {
        let ed = &mut app[e];
        let l = log.clone();
        ed.on_completion_request
            .set(move |_, _, a: &mut CompletionRequestArgs| {
                l.borrow_mut().push(format!("complete {:?}", a.trigger))
            });
        let l = log.clone();
        ed.on_char_typed.set(move |_, _, a: &mut CharTypedArgs| {
            l.borrow_mut().push(format!("typed {} {}", a.ch, a.pos.col))
        });
        ed.set_completion_triggers(vec!['<', '"', '=']);
        ed.set_caret(TextPos::new(0, 9), false);
    }
    // `"` in an attribute value asks; `.` is no trigger of this editor.
    app.type_text("\"");
    app.type_text(".");
    let l = log.borrow().clone();
    assert!(l.contains(&"complete Some('\"')".to_string()), "{l:?}");
    assert!(!l.contains(&"complete Some('.')".to_string()), "{l:?}");
    assert!(
        l.contains(&"typed \" 10".to_string()) && l.contains(&"typed . 11".to_string()),
        "{l:?}"
    );
    // An incomplete list asks again as letters are typed.
    app[e].show_completions(
        TextPos::new(0, 11),
        vec![CompletionEntry::new("abc", CompletionEntryKind::Value)],
    );
    app[e].set_completion_incomplete(true);
    log.borrow_mut().clear();
    app.type_text("a");
    assert!(
        log.borrow().contains(&"complete Some('a')".to_string()),
        "{:?}",
        log.borrow()
    );
}

/// An editor on `doc` in form `f`, `row` rows down.
fn view_on(app: &mut App, f: Handle<Form>, doc: SharedDoc, row: i32) -> Handle<CodeEdit> {
    let id = app.insert_boxed(Box::new(CodeEdit::with_doc(doc)), Some(f.id()));
    app.set_parent(id, Some(f.id()));
    let e: Handle<CodeEdit> = id.typed();
    app[e].set_bounds(0, row * 16, 60 * 8, 10 * 16);
    e
}

fn undo_in(app: &mut App, e: Handle<CodeEdit>) {
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
}

fn redo_in(app: &mut App, e: Handle<CodeEdit>) {
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.redo(app));
}

#[test]
fn two_views_share_one_doc() {
    let mut app = app();
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(64 * 8, 22 * 16);
    let doc: SharedDoc = Rc::new(RefCell::new(CodeDoc::new("fn a() {}\nfn b() {}\n")));
    let a = view_on(&mut app, f, doc.clone(), 0);
    let b = view_on(&mut app, f, doc.clone(), 11);
    assert!(Rc::ptr_eq(&app[a].doc(), &app[b].doc()));
    let changes = Rc::new(RefCell::new(0));
    let n = changes.clone();
    app[b]
        .on_change
        .set(move |_, _, _: &mut ()| *n.borrow_mut() += 1);
    app.show_form(f);
    app[b].set_caret(TextPos::new(1, 9), false);
    app[a].set_caret(TextPos::new(0, 0), false);
    app.set_focus(a.id());
    // Typing in one view: the other shows it, and its caret follows the edit before it.
    app.type_text("// x");
    app.key_down(VirtualKey::RETURN, none());
    app.pump(1);
    assert_eq!(app[b].text(), "// x\nfn a() {}\nfn b() {}\n");
    assert_eq!(app[a].text(), app[b].text());
    assert_eq!(app[a].caret(), TextPos::new(1, 0));
    assert_eq!(
        app[b].caret(),
        TextPos::new(2, 9),
        "moved down by the line break"
    );
    assert!(*changes.borrow() > 0, "the other view reports the change");
    // Each view types at its own caret, as its own undo steps.
    app.set_focus(b.id());
    app.type_text("!");
    app.set_focus(a.id());
    app.type_text("z");
    assert_eq!(app[a].text(), "// x\nzfn a() {}\nfn b() {}!\n");
    assert_eq!(app[a].caret(), TextPos::new(1, 1));
    assert_eq!(app[b].caret(), TextPos::new(2, 10));
    // Undo from either view: the last step, with the cursors of the view that undoes.
    undo_in(&mut app, a);
    assert_eq!(app[a].text(), "// x\nfn a() {}\nfn b() {}!\n", "only `z`");
    assert_eq!(app[a].caret(), TextPos::new(1, 0));
    assert_eq!(app[b].caret(), TextPos::new(2, 10));
    undo_in(&mut app, b);
    assert_eq!(app[b].text(), "// x\nfn a() {}\nfn b() {}\n");
    assert_eq!(app[b].caret(), TextPos::new(2, 9));
    undo_in(&mut app, a);
    assert_eq!(app[a].text(), "// xfn a() {}\nfn b() {}\n");
    assert_eq!(app[a].caret(), TextPos::new(0, 4));
    assert_eq!(app[b].caret(), TextPos::new(1, 9));
    redo_in(&mut app, b);
    assert_eq!(app[a].text(), "// x\nfn a() {}\nfn b() {}\n");
    // Deleting everything in one view leaves the other's caret inside the text.
    app.with_taken_as::<CodeEdit, _>(a, |app, ed| {
        ed.select_all();
        ed.delete_selection(app);
    });
    assert_eq!(app[b].text(), "");
    assert_eq!(app[b].caret(), TextPos::new(0, 0));
    assert_eq!(app[b].line_count(), 1);
    app.pump(1);
    app.set_focus(b.id());
    app.type_text("y");
    assert_eq!(app[a].text(), "y");
    undo_in(&mut app, a);
    undo_in(&mut app, a);
    assert_eq!(app[b].text(), "// x\nfn a() {}\nfn b() {}\n");
    for e in [a, b] {
        let c = app[e].caret();
        assert!(c.line < app[e].line_count() && c.col <= app[e].line_len(c.line));
    }
}

/// The lines of the marks of decoration layer `layer`.
fn mark_lines(app: &App, e: Handle<CodeEdit>, layer: &str) -> Vec<usize> {
    app[e]
        .decorations(layer)
        .map(|d| d.gutter.iter().map(|m| m.line).collect())
        .unwrap_or_default()
}

fn breakpoints(lines: &[usize]) -> ccl::extra::codeedit::Decorations {
    use ccl::extra::codeedit::{Decorations, GutterGlyph, GutterMark};
    Decorations {
        gutter: lines
            .iter()
            .map(|&l| GutterMark::new(l, GutterGlyph::Dot, Color::Rgb(200, 0, 0)))
            .collect(),
        ..Decorations::default()
    }
}

#[test]
fn undo_restores_decorations_in_one_view() {
    let (mut app, _, e) = setup("a\nb\nc\nd\ne\n");
    app[e].track_decoration_history("bp");
    app[e].set_decorations("bp", breakpoints(&[1, 3]));
    // Deleting line 1: its mark stays on line 1, the one below moves up.
    let del = (
        TextRange::new(TextPos::new(1, 0), TextPos::new(2, 0)),
        String::new(),
    );
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.apply_edits(app, &[del]));
    assert_eq!(app[e].text(), "a\nc\nd\ne\n");
    assert_eq!(mark_lines(&app, e, "bp"), [1, 2]);
    undo_in(&mut app, e);
    assert_eq!(app[e].text(), "a\nb\nc\nd\ne\n");
    assert_eq!(mark_lines(&app, e, "bp"), [1, 3], "restored exactly");
    redo_in(&mut app, e);
    assert_eq!(mark_lines(&app, e, "bp"), [1, 2]);
    // Lines inserted above move the marks; undo puts them back.
    app[e].set_caret(TextPos::new(0, 0), false);
    app.key_down(VirtualKey::RETURN, none());
    assert_eq!(mark_lines(&app, e, "bp"), [2, 3]);
    undo_in(&mut app, e);
    assert_eq!(mark_lines(&app, e, "bp"), [1, 2]);
    // An untracked layer only follows the edits.
    app[e].set_decorations("git", breakpoints(&[2]));
    app[e].set_caret(TextPos::new(0, 0), false);
    app.key_down(VirtualKey::RETURN, none());
    assert_eq!(mark_lines(&app, e, "git"), [3]);
    undo_in(&mut app, e);
    assert_eq!(mark_lines(&app, e, "git"), [2]);
    assert_eq!(mark_lines(&app, e, "bp"), [1, 2]);
}

#[test]
fn undo_restores_document_decorations_on_shared_doc() {
    let mut app = app();
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(64 * 8, 22 * 16);
    let doc: SharedDoc = Rc::new(RefCell::new(CodeDoc::new("a\nb\nc\nd\ne\n")));
    let a = view_on(&mut app, f, doc.clone(), 0);
    let b = view_on(&mut app, f, doc.clone(), 11);
    app.show_form(f);
    app[a].track_decoration_history("bp");
    app[a].set_decorations("bp", breakpoints(&[1, 3]));
    assert_eq!(
        mark_lines(&app, b, "bp"),
        [1, 3],
        "the marks are the document's"
    );
    let del = (
        TextRange::new(TextPos::new(1, 0), TextPos::new(2, 0)),
        String::new(),
    );
    app.with_taken_as::<CodeEdit, _>(a, |app, ed| ed.apply_edits(app, &[del]));
    assert_eq!(mark_lines(&app, b, "bp"), [1, 2]);
    // Undone from the other view: restored exactly, in both.
    undo_in(&mut app, b);
    assert_eq!(app[a].text(), "a\nb\nc\nd\ne\n");
    assert_eq!(mark_lines(&app, a, "bp"), [1, 3]);
    assert_eq!(mark_lines(&app, b, "bp"), [1, 3]);
    // Redone and undone on the document itself, without a view.
    assert!(doc.borrow_mut().redo());
    assert_eq!(mark_lines(&app, a, "bp"), [1, 2]);
    assert!(doc.borrow_mut().undo());
    assert_eq!(mark_lines(&app, b, "bp"), [1, 3]);
    assert_eq!(
        doc.borrow().decorations("bp").map(|d| d.gutter.len()),
        Some(2)
    );
    app.pump(1);
}

/// Two views on `text`; B's cursors set to `b_sels` (`(anchor, caret)`).
fn two_views(
    text: &str,
    b_sels: &[(TextPos, TextPos)],
) -> (App, Handle<CodeEdit>, Handle<CodeEdit>) {
    let mut app = app();
    let f = app.create_form::<Form>();
    app.form_mut(f).unwrap().ctl_mut().set_size(64 * 8, 22 * 16);
    let doc: SharedDoc = Rc::new(RefCell::new(CodeDoc::new(text)));
    let a = view_on(&mut app, f, doc.clone(), 0);
    let b = view_on(&mut app, f, doc, 11);
    app.show_form(f);
    app[b].set_selections(b_sels);
    (app, a, b)
}

/// B's cursors as `(anchor, caret)` (all are made forward here, so the
/// range start is the anchor).
fn b_cursors(app: &App, b: Handle<CodeEdit>) -> Vec<(TextPos, TextPos)> {
    let ed = &app[b];
    ed.selections()
        .iter()
        .zip(ed.carets())
        .map(|(r, c)| (if r.start == c { r.end } else { r.start }, c))
        .collect()
}

#[test]
fn second_view_selections_map_through_foreign_edits() {
    let at = TextPos::new;
    let text = "hello world\nsecond line\n";
    // (case, B's cursors before, A's edit (range, text), B's cursors after), all by hand.
    // Deliberate choices: text inserted exactly at a caret goes before it (the
    // caret moves right); a selection whose start is the insertion point
    // moves right with it (the new text is not selected); one whose end is
    // the insertion point grows over the new text; a position inside a
    // removed range goes to the start of the removal.
    type Case = (
        &'static str,
        Vec<(TextPos, TextPos)>,
        (TextRange, &'static str),
        Vec<(TextPos, TextPos)>,
    );
    let ins = |p: TextPos, t: &'static str| (TextRange::empty(p), t);
    let del = |a: TextPos, b: TextPos| (TextRange::new(a, b), "");
    let cases: Vec<Case> = vec![
        (
            "a: insert before the caret, same line",
            vec![(at(0, 5), at(0, 5))],
            ins(at(0, 2), "XX"),
            vec![(at(0, 7), at(0, 7))],
        ),
        (
            "b: insert at the caret pushes it right",
            vec![(at(0, 5), at(0, 5))],
            ins(at(0, 5), "XX"),
            vec![(at(0, 7), at(0, 7))],
        ),
        (
            "c1: insert at the selection start: not selected",
            vec![(at(0, 2), at(0, 5))],
            ins(at(0, 2), "XX"),
            vec![(at(0, 4), at(0, 7))],
        ),
        (
            "c2: insert at the selection end: selected",
            vec![(at(0, 2), at(0, 5))],
            ins(at(0, 5), "XX"),
            vec![(at(0, 2), at(0, 7))],
        ),
        (
            "d: a deletion ending at the caret",
            vec![(at(0, 5), at(0, 5))],
            del(at(0, 2), at(0, 5)),
            vec![(at(0, 2), at(0, 2))],
        ),
        (
            "d2: a line join ending before the caret",
            vec![(at(1, 6), at(1, 6))],
            del(at(0, 8), at(1, 3)),
            vec![(at(0, 11), at(0, 11))],
        ),
        (
            "e: the caret inside the removed range",
            vec![(at(0, 5), at(0, 5))],
            del(at(0, 2), at(0, 8)),
            vec![(at(0, 2), at(0, 2))],
        ),
        (
            "f1: a selection straddling the edit start",
            vec![(at(0, 1), at(0, 4))],
            del(at(0, 2), at(0, 8)),
            vec![(at(0, 1), at(0, 2))],
        ),
        (
            "f2: a selection straddling the edit end",
            vec![(at(0, 4), at(0, 9))],
            del(at(0, 2), at(0, 6)),
            vec![(at(0, 2), at(0, 5))],
        ),
        (
            "h1: insert at the end of the text",
            vec![(at(1, 4), at(1, 4)), (at(2, 0), at(2, 0))],
            ins(at(2, 0), "!"),
            vec![(at(1, 4), at(1, 4)), (at(2, 1), at(2, 1))],
        ),
        (
            "h2: delete at the very start",
            vec![(at(0, 8), at(0, 8)), (at(1, 3), at(1, 3))],
            del(at(0, 0), at(0, 6)),
            vec![(at(0, 2), at(0, 2)), (at(1, 3), at(1, 3))],
        ),
    ];
    for (name, before, (range, t), after) in cases {
        let (mut app, a, b) = two_views(text, &before);
        assert_eq!(b_cursors(&app, b), before, "{name}: set up");
        let edit = (range, t.to_string());
        app.with_taken_as::<CodeEdit, _>(a, |app, ed| assert!(ed.apply_edits(app, &[edit])));
        assert_eq!(b_cursors(&app, b), after, "{name}");
    }
    // g: two B cursors that the deletion puts on one spot merge on B's next command.
    let (mut app, a, b) = two_views(text, &[(at(0, 3), at(0, 3)), (at(0, 6), at(0, 6))]);
    let edit = del(at(0, 2), at(0, 8));
    app.with_taken_as::<CodeEdit, _>(a, |app, ed| ed.apply_edits(app, &[(edit.0, String::new())]));
    assert_eq!(
        app[b].carets(),
        [at(0, 2), at(0, 2)],
        "g: mapped, not merged yet"
    );
    app.set_focus(b.id());
    app.type_text("z");
    assert_eq!(
        app[b].text(),
        "hezrld\nsecond line\n",
        "g: one cursor typed"
    );
    assert_eq!(app[b].carets(), [at(0, 3)]);
}

#[test]
fn second_view_forgets_its_wanted_column_when_moved() {
    let at = TextPos::new;
    let (mut app, a, b) = two_views("abcdefgh\nabcdefgh\nabcdefgh\n", &[(at(0, 6), at(0, 6))]);
    app.set_focus(b.id());
    app.key_down(VirtualKey::DOWN, none());
    assert_eq!(app[b].caret(), at(1, 6), "B wants column 6");
    let edit = (TextRange::empty(at(1, 0)), "XYZ".to_string());
    app.with_taken_as::<CodeEdit, _>(a, |app, ed| ed.apply_edits(app, &[edit]));
    assert_eq!(app[b].caret(), at(1, 9));
    // The next Down starts from where B's caret is now (column 9, clamped to the line), not column 6.
    app.key_down(VirtualKey::DOWN, none());
    assert_eq!(app[b].caret(), at(2, 8));
}

#[cfg(feature = "code-editor")]
#[test]
fn codeedit_altgr_types_instead_of_select_all() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e = app.create_control::<CodeEdit>(Some(f.id()), f.id());
    app.get_mut::<CodeEdit>(e)
        .unwrap()
        .set_text("line one\nline two");
    app.show_form(f);
    app.set_focus(e.id());
    // Polish layout: AltGr+A = 'ą'.  Windows reports AltGr as Ctrl+Alt.
    app.key_down(
        VirtualKey::from_char('a'),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]),
    );
    app.key_press('ą');
    let t = app.get::<CodeEdit>(e).unwrap().text();
    assert!(
        t.contains("line one") && t.contains('ą'),
        "document after AltGr+A: {t:?}"
    );
}
