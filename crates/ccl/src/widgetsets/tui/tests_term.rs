//! Tests of what a terminal that is not truecolor or not UTF-8 gets (`term_compat.rs`), and of the scroll thumbs
//! drawn on frames as something to press (`thumb.rs`), through the headless host.

use super::cell::*;
use super::term_compat::*;
use super::*;
use crate::prelude::*;
use crate::reflect::Value;

struct Scene {
    app: App,
    h: HeadlessHandle,
    form: ComponentId,
}

fn scene(cols: usize, rows: usize) -> Scene {
    let (mut ws, h) = TuiWidgetset::headless(cols, rows);
    // (These tests pin the classic look; the Textual one has tests of its own.)
    ws.set_theme(super::Theme::Classic);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    app.form_mut(form)
        .unwrap()
        .ctl_mut()
        .set_size(cols as i32 * CELL.cx, rows as i32 * CELL.cy);
    app.set_main_form(Some(form.id()));
    app.show_form(form.id());
    Scene {
        app,
        h,
        form: form.id(),
    }
}

impl Scene {
    fn make(&mut self, class: &str, b: Rect, props: &[(&str, Value)]) -> ComponentId {
        let comp = self.app.classes.construct(class).unwrap();
        let id = self.app.insert_boxed(comp, Some(self.form));
        self.app.set_parent(id, Some(self.form));
        self.app
            .control_mut(id)
            .unwrap()
            .ctl_mut()
            .set_align(Align::None);
        self.app
            .control_mut(id)
            .unwrap()
            .ctl_mut()
            .set_bounds_rect(b);
        for (k, v) in props {
            self.app
                .get_dyn_mut(id)
                .unwrap()
                .set_path(k, v.clone())
                .unwrap();
        }
        id
    }
    fn settle(&mut self) {
        for _ in 0..400 {
            self.app.pump(1);
            if self.h.pending() == 0 {
                break;
            }
        }
        self.app.pump(3);
    }
    fn ws(&mut self) -> &mut TuiWidgetset {
        self.app.widgetset_as::<TuiWidgetset>().unwrap()
    }
}

// ----- the frame as the terminal gets it -----

/// A small page of controls on a dark theme, shown on a terminal of `depth`.
fn page(depth: ColorDepth, glyphs: Glyphs) -> Scene {
    themed(depth, glyphs, true)
}

fn themed(depth: ColorDepth, glyphs: Glyphs, dark: bool) -> Scene {
    let mut s = scene(80, 24);
    if dark {
        use crate::styles::{StyleManager, builtin_dark};
        if !StyleManager::is_registered("System Dark") {
            StyleManager::register_style(builtin_dark());
        }
        StyleManager::set_style(&mut s.app, "System Dark");
    }
    let b = s.make(
        "Button",
        Rect::bounds(16, 24, 112, 24),
        &[("Caption", Value::Str("OK".into()))],
    );
    let _ = b;
    s.make(
        "Edit",
        Rect::bounds(160, 24, 200, 24),
        &[("Text", Value::Str("Edit me".into()))],
    );
    s.make(
        "CheckBox",
        Rect::bounds(16, 72, 160, 24),
        &[
            ("Caption", Value::Str("Check me".into())),
            ("Checked", Value::Bool(true)),
        ],
    );
    s.make(
        "RadioButton",
        Rect::bounds(200, 72, 160, 24),
        &[("Caption", Value::Str("Radio".into()))],
    );
    s.make(
        "ListBox",
        Rect::bounds(16, 120, 240, 168),
        &[(
            "Items",
            Value::List((0..30).map(|i| format!("Item {i}")).collect()),
        )],
    );
    s.make(
        "ProgressBar",
        Rect::bounds(280, 120, 200, 24),
        &[("Position", Value::Int(40))],
    );
    s.app.pump(4);
    s.ws().set_color_depth(depth);
    s.h.set_glyphs(glyphs);
    s.h.take_ansi();
    s.app.pump(4);
    s
}

/// The numbers of every SGR sequence in `ansi`.
fn sgr_params(ansi: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let b = ansi.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == 0x1b && b[i + 1] == b'[' {
            let mut j = i + 2;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b';' || b[j] == b':') {
                j += 1;
            }
            if j < b.len() && b[j] == b'm' {
                out.extend(
                    ansi[i + 2..j]
                        .split(';')
                        .map(|p| p.parse::<u32>().unwrap_or(0)),
                );
            }
            i = j;
        }
        i += 1;
    }
    out
}

fn in_palette(c: Rgb, colors: usize) -> bool {
    [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ]
    .iter()
    .take(colors)
    .any(|p| (c.0, c.1, c.2) == *p)
}

#[test]
fn sixteen_colors_get_the_same_skins_not_the_bracket_forms() {
    let s = page(ColorDepth::Ansi16, Glyphs::Full);
    let text = s.h.screen();
    assert!(
        !text.contains("[ ]")
            && !text.contains("[x]")
            && !text.contains("[ Edit")
            && !text.contains("[  "),
        "no bracket forms:\n{text}"
    );
    assert!(
        text.contains('┌') && text.contains('┘'),
        "box drawing is kept:\n{text}"
    );
    assert!(
        text.contains('☑') || text.contains('▣'),
        "the check box has its glyph:\n{text}"
    );
    let g = s.h.grid().unwrap();
    assert!(
        g.cells
            .iter()
            .all(|c| in_palette(c.fg, 16) && in_palette(c.bg, 16)),
        "every color is one of the sixteen"
    );
}

#[test]
fn sixteen_colors_keep_text_readable_and_the_surfaces_apart() {
    let s = page(ColorDepth::Ansi16, Glyphs::Full);
    let g = s.h.grid().unwrap();
    for cell in g.cells.iter().filter(|c| c.ch.is_alphanumeric()) {
        assert!(
            (cell.fg.lum() as i32 - cell.bg.lum() as i32).abs() >= 90,
            "text reads: {cell:?}"
        );
    }
    // The button is a face of its own, the list item row is not the accent.
    let (c, r) = s.h.find("OK").unwrap();
    let face = s.h.cell(c, r).unwrap().bg;
    let (pc, pr) = s.h.find("Check me").unwrap();
    let page_bg = s.h.cell(pc + 4, pr).unwrap().bg;
    assert_ne!(face, page_bg, "a button is told from the page");
}

#[test]
fn the_accent_is_a_color_and_the_selection_is_readable() {
    let mut s = page(ColorDepth::Ansi16, Glyphs::Full);
    s.h.click_text("Item 2");
    s.settle();
    let (c, r) = s.h.find("Item 2").unwrap();
    let sel = s.h.cell(c, r).unwrap();
    let (c0, r0) = s.h.find("Item 4").unwrap();
    let plain = s.h.cell(c0, r0).unwrap();
    assert_ne!(
        sel.bg, plain.bg,
        "the selected row stands out: {sel:?} / {plain:?}"
    );
    assert!(
        (sel.fg.lum() as i32 - sel.bg.lum() as i32).abs() >= 90,
        "and reads: {sel:?}"
    );
    assert_eq!(sel.bg, Rgb(0, 0, 238), "on the blue of the accent");
}

#[test]
fn eight_colors_use_no_bright_ones() {
    let s = page(ColorDepth::Ansi8, Glyphs::Full);
    let g = s.h.grid().unwrap();
    assert!(
        g.cells
            .iter()
            .all(|c| in_palette(c.fg, 8) && in_palette(c.bg, 8)),
        "only the first eight colors"
    );
    let ansi = String::from_utf8_lossy(&s.h.take_ansi()).to_string();
    let p = sgr_params(&ansi);
    assert!(
        p.iter().any(|n| (30..=37).contains(n)) && p.iter().any(|n| (40..=47).contains(n)),
        "colors are written"
    );
    assert!(
        !p.iter()
            .any(|n| (90..=107).contains(n) || *n == 38 || *n == 48),
        "no bright or extended color codes in the stream: {p:?}"
    );
    assert!(!s.h.screen().contains("[ ]"), "no bracket forms");
}

#[test]
fn without_colors_what_stands_out_is_reversed() {
    let mut s = page(ColorDepth::Mono, Glyphs::Full);
    s.h.click_text("Item 2");
    s.settle();
    let ansi = String::from_utf8_lossy(&s.h.take_ansi()).to_string();
    let p = sgr_params(&ansi);
    assert!(p.contains(&7), "reverse video is used: {p:?}");
    assert!(
        !p.iter()
            .any(|n| (30..=49).contains(n) && *n != 39 || (90..=107).contains(n)),
        "no color codes at all: {p:?}"
    );
    assert!(ansi.contains('\x1b'), "something was written");
    let g = s.h.grid().unwrap();
    // The page is the terminal's own colors (not reversed), the selected row and the button face are.
    let (pc, pr) = s.h.find("Check me").unwrap();
    assert!(
        s.h.cell(pc + 4, pr).unwrap().bg.lum() > 200,
        "the page is the normal video"
    );
    let (c, r) = s.h.find("Item 2").unwrap();
    assert!(
        s.h.cell(c, r).unwrap().bg.lum() < 50,
        "the selected row is reversed"
    );
    assert!(g.cells.iter().any(|c| c.bg.lum() < 50) && g.cells.iter().any(|c| c.bg.lum() > 200));
    assert!(
        g.cells
            .iter()
            .all(|c| c.bg == Rgb(0, 0, 0) || c.bg == Rgb(255, 255, 255)),
        "two tones only"
    );
}

#[test]
fn a_one_row_field_is_underlined_when_sixteen_colors_cannot_shade_it() {
    let s = page(ColorDepth::Ansi16, Glyphs::Full);
    let (c, r) = s.h.find("Edit me").unwrap();
    let cell = s.h.cell(c + 12, r).unwrap();
    assert!(
        cell.attrs & attr::UNDERLINE != 0,
        "the field's blank cells carry the line: {cell:?}"
    );
}

#[test]
fn a_light_page_keeps_its_surfaces_apart_too() {
    let s = themed(ColorDepth::Ansi16, Glyphs::Full, false);
    let (c, r) = s.h.find("OK").unwrap();
    let face = s.h.cell(c, r).unwrap();
    let (pc, pr) = s.h.find("Check me").unwrap();
    let page_bg = s.h.cell(pc + 4, pr).unwrap().bg;
    assert_ne!(face.bg, page_bg, "a button is told from the page");
    assert_eq!(face.fg, Rgb(0, 0, 0), "black on it");
    let (c, r) = s.h.find("Edit me").unwrap();
    assert!(
        s.h.cell(c + 12, r).unwrap().attrs & attr::UNDERLINE != 0,
        "the field is marked"
    );
}

#[test]
fn true_and_256_colors_are_not_changed() {
    for depth in [ColorDepth::True, ColorDepth::Ansi256] {
        let s = page(depth, Glyphs::Full);
        let g = s.h.grid().unwrap();
        assert!(
            g.cells.iter().any(|c| !in_palette(c.bg, 16)),
            "{depth:?}: the design's own colors"
        );
        let mut again = g.clone();
        adapt(&mut again, depth, Glyphs::Full);
        assert_eq!(again, g, "{depth:?}: the adapt pass leaves the frame alone");
    }
}

// ----- the glyphs -----

#[test]
fn ascii_terminals_get_no_character_outside_ascii() {
    for depth in [ColorDepth::True, ColorDepth::Ansi16, ColorDepth::Mono] {
        let s = page(depth, Glyphs::Ascii);
        let text = s.h.screen();
        assert!(
            text.chars().all(|c| c.is_ascii() || c == '\n'),
            "{depth:?}: only ASCII:\n{text}"
        );
        assert!(
            text.contains('+') && text.contains('-') && text.contains('|'),
            "the frame is drawn in +-|:\n{text}"
        );
    }
}

#[test]
fn the_linux_console_keeps_its_box_drawing_and_loses_the_rest() {
    assert_eq!(fold('┌', Glyphs::Console), '┌');
    assert_eq!(fold('═', Glyphs::Console), '═');
    assert_eq!(fold('█', Glyphs::Console), '█');
    assert_eq!(fold('╭', Glyphs::Console), '┌', "no rounded corners");
    assert_eq!(fold('━', Glyphs::Console), '─', "no heavy lines");
    assert_eq!(fold('▇', Glyphs::Console), '█');
    assert_eq!(fold('⣿', Glyphs::Console), '*', "braille becomes dots");
    assert_eq!(fold('é', Glyphs::Ascii), 'e');
    assert_eq!(fold('日', Glyphs::Ascii), '?');
    assert_eq!(fold('▲', Glyphs::Ascii), '^');
    let s = page(ColorDepth::Ansi16, Glyphs::Console);
    assert!(!s.h.screen().contains('╭'));
}

#[test]
fn a_wide_character_on_an_ascii_terminal_is_one_blank_cell_each() {
    let mut g = Grid::new(4, 1, Cell::blank(Rgb(255, 255, 255), Rgb(0, 0, 0)));
    g.put(0, 0, '日', Rgb(255, 255, 255), 0);
    g.put(2, 0, 'x', Rgb(255, 255, 255), 0);
    adapt(&mut g, ColorDepth::True, Glyphs::Ascii);
    assert_eq!(g.row_text(0), "? x");
    assert_eq!(g.at(1, 0).ch, ' ');
    assert!(g.cells.iter().all(|c| c.width == 1));
}

#[test]
fn the_environment_says_what_the_terminal_shows() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    };
    let caps = |pairs| Caps::from_env(env(pairs), false);
    assert!(caps(&[("TERM", "xterm-256color"), ("LANG", "en_US.UTF-8")]).unicode);
    assert!(
        !caps(&[("TERM", "xterm-256color"), ("LANG", "C")]).unicode,
        "the C locale is ASCII"
    );
    assert!(
        !caps(&[
            ("TERM", "xterm-256color"),
            ("LC_ALL", "en_US.ISO-8859-1"),
            ("LANG", "en_US.UTF-8")
        ])
        .unicode,
        "LC_ALL wins"
    );
    assert!(
        caps(&[
            ("TERM", "xterm-256color"),
            ("LC_ALL", "C"),
            ("CCL_TUI_UNICODE", "1")
        ])
        .unicode,
        "forced"
    );
    assert!(
        caps(&[("TERM", "xterm-256color")]).unicode,
        "no locale at all: a modern terminal"
    );
    assert_eq!(
        caps(&[("TERM", "vt100")]).depth,
        ColorDepth::Mono,
        "a VT100 has no colors"
    );
    assert_eq!(caps(&[("TERM", "ansi")]).depth, ColorDepth::Ansi8);
    assert_eq!(caps(&[("TERM", "linux")]).depth, ColorDepth::Ansi16);
    assert_eq!(
        caps(&[("TERM", "xterm-16color")]).depth,
        ColorDepth::Ansi16,
        "the terminfo name says 16"
    );
    assert_eq!(
        caps(&[("TERM", "xterm-256color")]).depth,
        ColorDepth::Ansi256
    );
    assert_eq!(
        caps(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]).depth,
        ColorDepth::True
    );
    assert_eq!(
        caps(&[("TERM", "xterm-256color"), ("NO_COLOR", "1")]).depth,
        ColorDepth::Mono
    );
    assert_eq!(
        caps(&[("TERM", "xterm"), ("CCL_TUI_COLORS", "8")]).depth,
        ColorDepth::Ansi8
    );
    assert_eq!(
        Glyphs::from_env(true, env(&[("TERM", "linux")])),
        Glyphs::Console
    );
    assert_eq!(
        Glyphs::from_env(true, env(&[("TERM", "vt100")])),
        Glyphs::Ascii
    );
    assert_eq!(
        Glyphs::from_env(false, env(&[("TERM", "xterm")])),
        Glyphs::Ascii
    );
    assert_eq!(
        Glyphs::from_env(true, env(&[("TERM", "xterm-256color")])),
        Glyphs::Full
    );
}

// ----- scroll thumbs -----

/// What a control that scrolls shows: how to make it, and where its first shown row is.
struct Kind {
    class: &'static str,
    top: fn(&Scene, ComponentId) -> i64,
    index: fn(&Scene, ComponentId) -> i64,
}

fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            class: "ListBox",
            top: |s, id| {
                s.app
                    .get::<crate::stdctrls::ListBox>(id)
                    .unwrap()
                    .top_index() as i64
            },
            index: |s, id| {
                s.app
                    .get::<crate::stdctrls::ListBox>(id)
                    .unwrap()
                    .item_index() as i64
            },
        },
        Kind {
            class: "CheckListBox",
            top: |s, id| {
                s.app
                    .get::<crate::checklst::CheckListBox>(id)
                    .unwrap()
                    .top_index() as i64
            },
            index: |s, id| {
                s.app
                    .get::<crate::checklst::CheckListBox>(id)
                    .unwrap()
                    .item_index() as i64
            },
        },
        Kind {
            class: "ListView",
            top: |s, id| {
                s.app
                    .get::<crate::comctrls::ListView>(id)
                    .unwrap()
                    .top_index() as i64
            },
            index: |s, id| {
                s.app
                    .get::<crate::comctrls::ListView>(id)
                    .unwrap()
                    .item_index() as i64
            },
        },
        Kind {
            class: "TreeView",
            top: |s, id| {
                s.app
                    .get::<crate::comctrls::TreeView>(id)
                    .unwrap()
                    .top_index() as i64
            },
            index: |_, _| 0,
        },
        Kind {
            class: "Memo",
            top: |s, id| {
                s.app
                    .get::<crate::stdctrls::Memo>(id)
                    .unwrap()
                    .scroll_state()
                    .0 as i64
            },
            index: |_, _| 0,
        },
    ]
}

/// A control of `class` with 100 rows in a box of 6 rows.
fn scrolling(class: &str) -> (Scene, ComponentId) {
    let mut s = scene(60, 14);
    let rows: Vec<String> = (0..100).map(|i| format!("Row {i}")).collect();
    let b = Rect::bounds(16, 24, 320, 168);
    let id = match class {
        "ListBox" => s.make(class, b, &[("Items", Value::List(rows))]),
        "CheckListBox" => s.make(class, b, &[("Items", Value::List(rows))]),
        "ListView" => {
            let id = s.make(class, b, &[("ViewStyle", Value::Ident("vsReport".into()))]);
            let v = s.app.get_mut::<crate::comctrls::ListView>(id).unwrap();
            v.add_column("Name", 200);
            for r in &rows {
                v.add_item(crate::comctrls::ListItem::new(r, &[]));
            }
            id
        }
        "TreeView" => {
            let id = s.make(class, b, &[]);
            let t = s.app.get_mut::<crate::comctrls::TreeView>(id).unwrap();
            for r in &rows {
                t.items_mut().add(None, r.clone());
            }
            id
        }
        _ => {
            let id = s.make(class, b, &[]);
            s.app
                .get_mut::<crate::stdctrls::Memo>(id)
                .unwrap()
                .set_text(&rows.join("\n"));
            id
        }
    };
    s.settle();
    (s, id)
}

/// The rows of the thumb on the frame of the control (its right edge), and the column.
fn thumb(s: &Scene) -> (usize, Vec<usize>) {
    let col = (16 + 320) / CELL.cx as usize - 1;
    let rows: Vec<usize> = (0..14)
        .filter(|r| s.h.cell(col, *r).is_some_and(|c| c.ch == '┃'))
        .collect();
    (col, rows)
}

#[test]
fn a_click_on_the_track_below_the_thumb_pages_down_and_above_it_pages_up() {
    for k in kinds() {
        let (mut s, id) = scrolling(k.class);
        let (col, rows) = thumb(&s);
        assert!(!rows.is_empty(), "{}: a thumb:\n{}", k.class, s.h.screen());
        assert_eq!((k.top)(&s, id), 0, "{}", k.class);
        let below = rows.last().unwrap() + 2;
        s.h.click(col as i32, below as i32);
        s.settle();
        let t1 = (k.top)(&s, id);
        assert!(
            (3..=7).contains(&t1),
            "{}: one page down is the rows shown less one: {t1}",
            k.class
        );
        assert!(
            (k.index)(&s, id) <= 0,
            "{}: the click did not select a row",
            k.class
        );
        for _ in 0..5 {
            let (_, rows) = thumb(&s);
            s.h.click(col as i32, *rows.last().unwrap() as i32 + 2);
            s.settle();
        }
        let (_, rows) = thumb(&s);
        assert!(rows[0] > 2, "{}: the thumb followed: {rows:?}", k.class);
        let deep = (k.top)(&s, id);
        s.h.click(col as i32, rows[0] as i32 - 1);
        s.settle();
        let up = (k.top)(&s, id);
        assert!(
            up < deep && deep - up >= 3,
            "{}: a click above the thumb pages up: {deep} -> {up}",
            k.class
        );
    }
}

#[test]
fn a_drag_on_the_thumb_scrolls_in_proportion() {
    for k in kinds() {
        let (mut s, id) = scrolling(k.class);
        let (col, rows) = thumb(&s);
        let grab = rows[0];
        s.h.mouse_move(col as i32, grab as i32);
        s.h.mouse_down(col as i32, grab as i32);
        s.settle();
        // Two rows down the track: the thumb is on the way, the list followed.
        s.h.mouse_drag(col as i32, grab as i32 + 2);
        s.settle();
        let (_, now) = thumb(&s);
        assert_eq!(
            now[0],
            rows[0] + 2,
            "{}: the thumb is under the pointer: {now:?}\n{}",
            k.class,
            s.h.screen()
        );
        let mid = (k.top)(&s, id);
        assert!(mid > 10, "{}: the rows moved a good way: {mid}", k.class);
        // Past the end of the track: the last row.
        s.h.mouse_drag(col as i32, 13);
        s.h.mouse_up(col as i32, 13);
        s.settle();
        let (_, end) = thumb(&s);
        assert!(
            *end.last().unwrap() >= rows.last().unwrap() + 3,
            "{}: the thumb is at the bottom of the track: {rows:?} -> {end:?}",
            k.class
        );
        assert!(
            (k.top)(&s, id) >= 90,
            "{}: the list is at its end: {}",
            k.class,
            (k.top)(&s, id)
        );
        assert!((k.index)(&s, id) <= 0, "{}: nothing was selected", k.class);
        // A new press elsewhere does not move it: the drag is over.
        let before = (k.top)(&s, id);
        s.h.mouse_drag(col as i32, 1);
        s.settle();
        assert_eq!(
            (k.top)(&s, id),
            before,
            "{}: the drag ended with the button",
            k.class
        );
    }
}

#[test]
fn the_wheel_and_the_keys_still_scroll_and_select() {
    for k in kinds().into_iter().filter(|k| k.class != "Memo") {
        let (mut s, id) = scrolling(k.class);
        s.h.wheel(8, 3, -2);
        s.settle();
        assert!((k.top)(&s, id) >= 3, "{}: the wheel scrolls", k.class);
        s.h.click(8, 2);
        s.settle();
        let i = (k.index)(&s, id);
        s.h.key(VirtualKey::DOWN, ShiftState::empty());
        s.settle();
        assert!(
            (k.index)(&s, id) != i || k.class == "TreeView",
            "{}: the arrow key moves the selection",
            k.class
        );
    }
    // A click on the frame beside the thumb's column still selects (the column is only the track).
    let (mut s, id) = scrolling("ListBox");
    s.h.click(10, 3);
    s.settle();
    assert!((kinds()[0].index)(&s, id) >= 0);
}

#[test]
fn a_scroll_box_thumb_pages_and_drags_like_the_list_thumbs() {
    let mut s = scene(60, 14);
    let sb = s.make("ScrollBox", Rect::bounds(16, 24, 320, 168), &[]);
    let inner = {
        let comp = s.app.classes.construct("Button").unwrap();
        let id = s.app.insert_boxed(comp, Some(sb));
        s.app.set_parent(id, Some(sb));
        s.app
            .control_mut(id)
            .unwrap()
            .ctl_mut()
            .set_bounds_rect(Rect::bounds(8, 1000, 80, 24));
        id
    };
    let _ = inner;
    s.settle();
    let pos = |s: &Scene| {
        s.app
            .get::<crate::forms::ScrollBox>(sb)
            .unwrap()
            .position()
            .y
    };
    let col = (16 + 320) / CELL.cx as usize - 2;
    let find = |s: &Scene| -> Vec<usize> {
        (0..14)
            .filter(|r| (col - 1..=col + 1).any(|c| s.h.cell(c, *r).is_some_and(|x| x.ch == '┃')))
            .collect()
    };
    let rows = find(&s);
    assert!(!rows.is_empty(), "a thumb:\n{}", s.h.screen());
    let tcol = (col - 1..=col + 1)
        .find(|c| s.h.cell(*c, rows[0]).is_some_and(|x| x.ch == '┃'))
        .unwrap();
    s.h.click(tcol as i32, *rows.last().unwrap() as i32 + 2);
    s.settle();
    assert!(
        pos(&s) > 0,
        "a press on the track below pages down: {}\n{}",
        pos(&s),
        s.h.screen()
    );
    let rows = find(&s);
    s.h.mouse_move(tcol as i32, rows[0] as i32);
    s.h.mouse_down(tcol as i32, rows[0] as i32);
    s.h.mouse_drag(tcol as i32, 12);
    s.h.mouse_up(tcol as i32, 12);
    s.settle();
    assert!(
        pos(&s) > 600,
        "a drag to the end of the track scrolls to the end: {}",
        pos(&s)
    );
}

// ----- a label's accelerator is an underline, not a line that replaces the letter -----

#[test]
fn a_label_with_an_accelerator_keeps_its_first_letter_beside_framed_controls() {
    for dx in [0, 3, 5, 8, 11, 13] {
        for dy in [0, 4, 9, 12, 20] {
            let mut s = scene(70, 14);
            s.make(
                "GroupBox",
                Rect::bounds(8 + dx, 24 + dy, 280, 120),
                &[("Caption", Value::Str("Group".into()))],
            );
            s.make(
                "Label",
                Rect::bounds(24 + dx, 48 + dy, 70, 15),
                &[
                    ("AutoSize", Value::Bool(false)),
                    ("Caption", Value::Str("&Name:".into())),
                ],
            );
            s.make("Edit", Rect::bounds(110 + dx, 44 + dy, 120, 24), &[]);
            s.make(
                "Label",
                Rect::bounds(330 + dx, 24 + dy, 96, 15),
                &[
                    ("AutoSize", Value::Bool(false)),
                    ("Caption", Value::Str("List &box:".into())),
                ],
            );
            s.make(
                "ListBox",
                Rect::bounds(330 + dx, 48 + dy, 120, 72),
                &[("Items", Value::List(vec!["a".into(), "b".into()]))],
            );
            s.settle();
            let text = s.h.screen();
            assert!(
                text.contains("Name:"),
                "offset {dx},{dy}: the label is whole:\n{text}"
            );
            assert!(
                text.contains("List box:"),
                "offset {dx},{dy}: the second label is whole:\n{text}"
            );
            let (c, r) = s.h.find("Name:").unwrap();
            assert!(
                s.h.cell(c, r).unwrap().attrs & cell::attr::UNDERLINE != 0,
                "offset {dx},{dy}: the accelerator is underlined"
            );
        }
    }
}

#[test]
fn a_long_underline_along_a_text_row_marks_the_letters_and_survives_every_depth() {
    use crate::graphics::{Canvas, PenStyle};
    for (y, x1) in [(19, 160), (20, 120), (21, 200), (18, 96)] {
        let mut g = Grid::new(30, 3, Cell::blank(Rgb(240, 240, 240), Rgb(20, 20, 20)));
        {
            let mut cv = CellCanvas::new(&mut g, FrameStyle::Light);
            cv.text_out(
                Point::new(8, 0),
                "A link that is long",
                &Font::default(),
                Color::WINDOW_TEXT,
            );
            cv.line(
                Point::new(8, y),
                Point::new(x1, y),
                Color::WINDOW_TEXT,
                PenStyle::Solid,
            );
        }
        let text = g.row_text(0);
        assert!(
            text.contains("A link that is long"),
            "y={y}: the letters are kept: {text:?}"
        );
        let (c, _) = (text.find('l').unwrap() + 1, 0);
        assert!(
            g.at(c, 0).attrs & attr::UNDERLINE != 0,
            "y={y}: and underlined"
        );
        for depth in [
            ColorDepth::Ansi256,
            ColorDepth::Ansi16,
            ColorDepth::Ansi8,
            ColorDepth::Mono,
        ] {
            let mut a = g.clone();
            adapt(&mut a, depth, Glyphs::Full);
            assert!(a.row_text(0).contains("A link that is long"), "{depth:?}");
            assert!(
                a.at(c, 0).attrs & attr::UNDERLINE != 0,
                "y={y} {depth:?}: the underline survives the depth"
            );
        }
    }
}

#[test]
fn a_recovered_or_worker_panic_keeps_the_terminal_xplat_13() {
    assert!(super::term::hook_should_restore(true, false));
    assert!(
        !super::term::hook_should_restore(true, true),
        "caught on the UI thread"
    );
    assert!(
        !super::term::hook_should_restore(false, false),
        "a worker thread"
    );
}

#[test]
fn a_hyperlink_target_cannot_end_its_own_sequence_xplat_18() {
    let b = super::features::osc8(Some("https://x/\x1b\\\x1b]52;c;AAAA\x07"));
    let s = String::from_utf8(b).unwrap();
    assert_eq!(s.matches("\x1b\\").count(), 1, "only the terminator: {s:?}");
    assert!(!s.contains('\x07'));
    let long = "a".repeat(5000);
    assert!(super::features::clean_url(&long).len() <= 2083);
    assert_eq!(super::features::osc_pointer("text"), b"\x1b]22;text\x1b\\");
    assert!(super::features::osc_pointer("x\x1b]52;c;AA").is_empty());
}

#[test]
fn the_probe_wait_grows_over_ssh_xplat_15() {
    use super::probe::timeout_for;
    use std::time::Duration;
    assert_eq!(timeout_for(None, false), Duration::from_millis(150));
    assert_eq!(timeout_for(None, true), Duration::from_millis(1000));
    assert_eq!(timeout_for(Some("40"), true), Duration::from_millis(40));
}

#[test]
fn a_late_probe_answer_is_not_typed_xplat_15() {
    use crossterm::event::{KeyCode, KeyModifiers};
    use std::time::Instant;
    let now = Instant::now();
    let mut late = super::probe::LateReplies::default();
    late.arm(now);
    let none = KeyModifiers::NONE;
    let mut delivered = String::new();
    // ESC ] 11;rgb:1e1e/1e1e/1e1e ESC \ , then a real `a`.
    let mut keys = vec![(KeyCode::Char(']'), KeyModifiers::ALT)];
    keys.extend(
        "11;rgb:1e1e/1e1e/1e1e"
            .chars()
            .map(|c| (KeyCode::Char(c), none)),
    );
    keys.push((KeyCode::Char('\\'), KeyModifiers::ALT));
    // ESC [ ? 62 ; 4 c (the DA1 answer)
    keys.push((KeyCode::Char('['), KeyModifiers::ALT));
    keys.extend("?62;4c".chars().map(|c| (KeyCode::Char(c), none)));
    keys.push((KeyCode::Char('a'), none));
    for (code, mods) in keys {
        if !late.takes(now, code, mods) {
            if let KeyCode::Char(c) = code {
                delivered.push(c);
            }
        }
    }
    assert_eq!(delivered, "a");
    // After the window nothing is swallowed.
    let mut late = super::probe::LateReplies::default();
    late.arm(now);
    let later = now + std::time::Duration::from_secs(10);
    assert!(!late.takes(later, KeyCode::Esc, none));
}

// ----- the Windows console: a paste is a burst of key events -----

mod paste_bursts {
    use super::super::term::paste_runs;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    fn press(code: KeyCode, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind))
    }
    fn typed(text: &str) -> Vec<Event> {
        text.chars()
            .flat_map(|c| {
                let code = if c == '\n' {
                    KeyCode::Enter
                } else {
                    KeyCode::Char(c)
                };
                [
                    press(code, KeyEventKind::Press),
                    press(code, KeyEventKind::Release),
                ]
            })
            .collect()
    }

    #[test]
    fn a_burst_with_line_breaks_is_one_paste() {
        let out = paste_runs(typed("let a = 1;\nlet b = 2;\n"));
        assert_eq!(out, vec![Event::Paste("let a = 1;\nlet b = 2;\n".into())]);
    }

    #[test]
    fn short_typing_stays_keys() {
        let ev = typed("ab\ncd");
        assert_eq!(paste_runs(ev.clone()), ev);
    }

    #[test]
    fn commands_split_a_run() {
        let mut ev = typed("hello world, this is a paste\n");
        ev.push(press(KeyCode::Left, KeyEventKind::Press));
        ev.extend(typed("x"));
        let out = paste_runs(ev);
        assert!(matches!(&out[0], Event::Paste(t) if t.starts_with("hello")));
        assert_eq!(out.len(), 4);
    }
}
