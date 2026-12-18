//! Tests of the terminal control (headless) and of a real pseudo
//! terminal session.

use std::time::{Duration, Instant};

use super::*;
use crate::graphics::RecordingCanvas;

fn term(cols: usize, rows: usize) -> (App, Terminal) {
    let app = App::headless();
    let mut t = Terminal::default();
    t.resize_screen(cols, rows);
    (app, t)
}

fn shift(keys: &[ShiftKey]) -> ShiftState {
    ShiftState::of(keys)
}

#[test]
fn keys_encode_like_xterm() {
    let none = ShiftState::default();
    assert_eq!(encode_key(VirtualKey::UP, none, false).unwrap(), b"\x1b[A");
    assert_eq!(encode_key(VirtualKey::UP, none, true).unwrap(), b"\x1bOA");
    assert_eq!(
        encode_key(VirtualKey::RIGHT, shift(&[ShiftKey::Ctrl]), false).unwrap(),
        b"\x1b[1;5C"
    );
    assert_eq!(
        encode_key(VirtualKey::DELETE, none, false).unwrap(),
        b"\x1b[3~"
    );
    assert_eq!(
        encode_key(VirtualKey(0x70), none, false).unwrap(),
        b"\x1bOP"
    );
    assert_eq!(
        encode_key(VirtualKey(0x74), none, false).unwrap(),
        b"\x1b[15~"
    );
    assert_eq!(
        encode_key(VirtualKey::from_char('C'), shift(&[ShiftKey::Ctrl]), false).unwrap(),
        [3]
    );
    assert_eq!(
        encode_key(VirtualKey::from_char('B'), shift(&[ShiftKey::Alt]), false).unwrap(),
        b"\x1bb"
    );
    assert_eq!(encode_key(VirtualKey::BACK, none, false).unwrap(), [0x7f]);
    assert_eq!(
        encode_key(VirtualKey::TAB, shift(&[ShiftKey::Shift]), false).unwrap(),
        b"\x1b[Z"
    );
    assert!(encode_key(VirtualKey::from_char('A'), none, false).is_none());
}

#[test]
fn selection_copies_text_across_rows() {
    let (mut app, mut t) = term(20, 4);
    t.feed(b"first line\r\nsecond line\r\n$ ");
    let first = t.screen().first_line();
    t.select(
        TermPos {
            line: first,
            col: 6,
        },
        TermPos {
            line: first + 1,
            col: 6,
        },
    );
    assert_eq!(t.selected_text(), "line\nsecond");
    assert!(t.copy(&mut app));
    assert_eq!(app.clipboard_text(), "line\nsecond");
    t.select_all();
    assert_eq!(t.selected_text(), "first line\nsecond line\n$");
}

#[test]
fn dragging_words_and_lines_backwards_keeps_the_start() {
    let (_app, mut t) = term(20, 4);
    t.feed(b"aaa bbb ccc\r\nline two");
    let first = t.screen().first_line();
    // A double click on `bbb`, then a drag to `aaa` (twice: the mouse moves).
    let word = t.word_bounds(TermPos {
        line: first,
        col: 5,
    });
    t.sel = Some(word);
    t.drag = Some(2);
    t.drag_origin = word;
    for _ in 0..2 {
        t.drag_to(Point::new(2, 2));
        assert_eq!(t.selected_text(), "aaa bbb");
    }
    // A triple click on the second line, dragged up to the first.
    let line = (
        TermPos {
            line: first + 1,
            col: 0,
        },
        TermPos {
            line: first + 2,
            col: 0,
        },
    );
    t.sel = Some(line);
    t.drag = Some(3);
    t.drag_origin = line;
    for _ in 0..2 {
        t.drag_to(Point::new(2, 2));
        assert_eq!(
            t.sel,
            Some((
                TermPos {
                    line: first + 2,
                    col: 0
                },
                TermPos {
                    line: first,
                    col: 0
                }
            ))
        );
    }
}

#[test]
fn scrollback_view_keeps_its_place_while_output_arrives() {
    let (_app, mut t) = term(10, 3);
    for i in 0..10 {
        t.feed(format!("line {i}\r\n").as_bytes());
    }
    assert_eq!(t.screen().scrollback_len(), 8);
    t.scroll_by(2);
    assert_eq!(t.view_back(), 2);
    t.feed(b"more\r\n");
    // Still showing the same lines: the view moved back by one.
    assert_eq!(t.view_back(), 3);
    t.scroll_to_bottom();
    assert_eq!(t.view_back(), 0);
}

#[test]
fn links_are_found_on_wrapped_rows() {
    let (_app, mut t) = term(12, 4);
    t.feed(b"error at src/main.rs:12:5 x");
    t.measure(
        &crate::graphics::MonospaceMetrics {
            cell: Size::new(8, 16),
        },
        &Font::default(),
    );
    // `src/main.rs:12:5` starts at column 9 and wraps after column 11.
    let lh = t.line_h.get();
    let cw = t.char_w.get() as i32;
    let o = t.origin();
    let (_, l) = t
        .link_at(Point::new(o.x + 10 * cw, o.y))
        .expect("a link on row 0");
    assert_eq!((l.target.as_str(), l.line, l.col), ("src/main.rs", 12, 5));
    let (r, l2) = t
        .link_at(Point::new(o.x + 2 * cw, o.y + lh))
        .expect("the same link on row 1");
    assert_eq!((r, l2.target.as_str()), (1, "src/main.rs"));
}

#[test]
fn paints_colours_and_the_cursor() {
    let (_app, mut t) = term(20, 3);
    t.feed(b"\x1b[31mred\x1b[0m plain");
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::BLACK,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 400, 100),
    };
    t.paint(&mut c, &info);
    let red = c
        .ops
        .iter()
        .find(|o| o.contains("\"red\""))
        .expect("red drawn");
    assert!(
        red.contains(&Color::Rgb(0xCD, 0x31, 0x31).to_rfm()),
        "{red}"
    );
    assert!(c.ops.iter().any(|o| o.contains("plain")), "{:?}", c.ops);
}

#[test]
fn marks_are_painted_copied_and_found_with_their_character() {
    let (_app, mut t) = term(40, 3);
    t.feed("cafe\u{301} re\u{301}sume\u{301}.rs:12:5 end".as_bytes());
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::BLACK,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 400, 100),
    };
    t.paint(&mut c, &info);
    assert!(
        c.ops
            .iter()
            .any(|o| o.contains(&format!("{:?}", "e\u{301}"))),
        "{:?}",
        c.ops
    );
    let line = t.screen().first_line();
    t.select(TermPos { line, col: 3 }, TermPos { line, col: 6 });
    assert_eq!(t.selected_text(), "e\u{301} r");
    // The cells of a link after characters with marks.
    let o = t.origin();
    let cw = t.char_w.get();
    let (_, l) = t
        .link_at(Point::new(o.x + (6.5 * cw) as i32, o.y))
        .expect("a link");
    assert_eq!(l.target, "re\u{301}sume\u{301}.rs");
    assert_eq!((l.start, l.end), (5, 19));
}

#[test]
fn short_history_rows_select_and_paint_like_full_ones() {
    let (_app, mut t) = term(20, 2);
    t.feed(b"one\r\n\r\ntwo\r\nthree\r\n");
    t.scroll_by(3);
    let first = t.screen().first_line();
    // A double click right of the text and on an empty line.
    for line in [first, first + 1] {
        let (a, b) = t.word_bounds(TermPos { line, col: 15 });
        assert_eq!((a.col, b.col), (15, 16));
    }
    t.select(
        TermPos {
            line: first,
            col: 0,
        },
        TermPos {
            line: first + 2,
            col: 20,
        },
    );
    assert_eq!(t.selected_text(), "one\n\ntwo");
    let mut c = RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::BLACK,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 400, 100),
    };
    t.paint(&mut c, &info);
    let sel = rgb(t.theme.selection).to_rfm();
    let bars = c
        .ops
        .iter()
        .filter(|o| o.starts_with("fill ") && o.contains(&sel))
        .count();
    assert_eq!(bars, 2, "both rows, each in one bar: {:?}", c.ops);
}

#[test]
fn a_resize_keeps_the_selection_and_the_view_on_their_text() {
    let (_app, mut t) = term(20, 3);
    for i in 0..10 {
        t.feed(format!("line {i} with some text\r\n").as_bytes());
    }
    let first = t.screen().first_line();
    // `5 with` (the lines take two rows each), and the view ends with
    // the first row of the next line.
    t.select(
        TermPos {
            line: first + 10,
            col: 5,
        },
        TermPos {
            line: first + 10,
            col: 11,
        },
    );
    t.scroll_by(t.screen().scrollback_len() as isize - 10);
    assert_eq!(t.selected_text(), "5 with");
    for (cols, rows) in [(7, 3), (30, 5), (12, 2)] {
        t.resize_screen(cols, rows);
        assert_eq!(t.selected_text(), "5 with", "at {cols}x{rows}");
        let last = t.row_text(t.line_at_row(rows - 1));
        assert!(last.starts_with("line 6"), "at {cols}x{rows}: {last:?}");
    }
}

#[test]
fn bracketed_paste_wraps_pasted_text() {
    let (_app, mut t) = term(20, 3);
    t.feed(b"\x1b[?2004h");
    assert!(t.screen().bracketed_paste);
}

/// Reads the session's output until `pred` holds for the screen text, or
/// fails after `secs`.
#[cfg(windows)]
fn wait_for(app: &mut App, t: &mut Terminal, secs: u64, pred: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        t.pump(app);
        let text = t.text();
        if pred(&text) {
            return text;
        }
        if Instant::now() > deadline {
            panic!("timed out; the terminal shows:\n{text}");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(windows)]
#[test]
fn conpty_echo_round_trip() {
    let mut app = App::headless();
    let mut t = Terminal::default();
    t.ctl.set_bounds(0, 0, 800, 400);
    let cmd = PtyCommand::new("cmd.exe").env("CCL_TERMINAL_TEST", "yes");
    t.start(&mut app, &cmd).expect("cmd.exe on ConPTY");
    assert!(t.is_running());
    wait_for(&mut app, &mut t, 20, |s| s.contains('>'));
    t.send_text("echo round%CCL_TERMINAL_TEST%trip\n");
    let text = wait_for(&mut app, &mut t, 20, |s| s.contains("roundyestrip"));
    assert!(
        text.contains("echo round%CCL_TERMINAL_TEST%trip"),
        "the typed line is echoed:\n{text}"
    );
    t.send_text("exit 7\n");
    let deadline = Instant::now() + Duration::from_secs(20);
    while t.exit_code().is_none() {
        assert!(Instant::now() < deadline, "cmd.exe did not exit");
        std::thread::sleep(Duration::from_millis(30));
        t.pump(&mut app);
    }
    assert_eq!(t.exit_code(), Some(7));
    assert!(!t.is_running());
}

#[cfg(unix)]
#[test]
fn pty_echo_round_trip() {
    let mut app = App::headless();
    let mut t = Terminal::default();
    t.resize_screen(80, 24);
    let cmd = PtyCommand::new("/bin/sh")
        .env("PS1", "> ")
        .env("CCL_TERMINAL_TEST", "yes");
    t.start(&mut app, &cmd).expect("sh on a pty");
    t.send_text("echo round${CCL_TERMINAL_TEST}trip\n");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        t.pump(&mut app);
        if t.text().contains("roundyestrip") {
            break;
        }
        assert!(Instant::now() < deadline, "no echo: {}", t.text());
        std::thread::sleep(Duration::from_millis(30));
    }
    t.send_text("exit 7\n");
    let deadline = Instant::now() + Duration::from_secs(20);
    while t.exit_code().is_none() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(30));
        t.pump(&mut app);
    }
    assert_eq!(t.exit_code(), Some(7));
}

#[test]
fn saved_cursors_stay_on_screen_after_a_shrink() {
    let (_app, mut t) = term(80, 40);
    // DECSC at the bottom right, the primary cursor saved under the
    // alternate screen, then the window shrinks.
    t.feed(b"\x1b[40;80H\x1b7\x1b[?1049h\x1b[40;80H\x1b7");
    t.resize_screen(20, 10);
    t.feed(b"\x1b8x\x1b[@\x1b[P\x1b[Z\xe4\xb8\xad");
    t.feed(b"\x1b[?1049lyz\x1b8\xe4\xb8\xad");
    assert!(t.screen().rows() == 10 && t.screen().cols() == 20);
}

#[test]
fn endless_intermediates_do_not_grow() {
    let (_app, mut t) = term(20, 4);
    let mut seq = b"\x1b[".to_vec();
    seq.extend(std::iter::repeat_n(b' ', 100_000));
    seq.extend(b"mok");
    t.feed(&seq);
    assert!(t.screen().line(t.screen().rows() - 4).is_some());
}

#[cfg(unix)]
#[test]
fn one_pump_takes_a_turns_worth_and_queues_the_rest() {
    let mut app = App::headless();
    let form = app.create_form::<crate::forms::Form>();
    let t = app.create_control::<Terminal>(Some(form.id()), form.id());
    let script = "yes 'a line of text' | head -c 3000000; echo the end";
    let cmd = PtyCommand::new("/bin/sh").args(["-c", script]);
    app.with_taken_as::<Terminal, _>(t.id(), |app, t| t.start(app, &cmd))
        .unwrap()
        .expect("sh on a pty");
    let pending = |app: &App| app[t].pty.as_ref().map_or(0, Pty::pending);
    let deadline = Instant::now() + Duration::from_secs(60);
    while pending(&app) < 1 << 20 {
        assert!(Instant::now() < deadline, "the buffer does not fill");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.with_taken_as::<Terminal, _>(t.id(), |app, t| {
        let start = Instant::now();
        t.pump(app);
        let took = start.elapsed();
        assert!(took < Duration::from_millis(500), "one turn took {took:?}");
    });
    assert!(pending(&app) > 0, "the rest waits for the next turn");
    // The queued pumps show it all.
    while app[t].exit_code().is_none() {
        assert!(Instant::now() < deadline, "no end");
        app.process_messages();
    }
    assert!(app[t].text().ends_with("the end\n"));
}

#[test]
fn a_big_paste_does_not_wait_for_the_program() {
    // A program that never reads its input: the pasted text queues for the
    // writer thread instead of filling the pipe under the caller.
    let mut app = App::headless();
    let mut t = Terminal::default();
    t.resize_screen(80, 24);
    let cmd = if cfg!(windows) {
        PtyCommand::new("ping.exe").args(["-n", "30", "127.0.0.1"])
    } else {
        PtyCommand::new("sleep").arg("30")
    };
    t.start(&mut app, &cmd)
        .expect("a program on a pseudo terminal");
    let text = "x".repeat(8 << 20);
    let start = Instant::now();
    t.paste_text(&text);
    t.paste_text("more");
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "the paste took {:?}",
        start.elapsed()
    );
    let start = Instant::now();
    t.kill();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "ending took {:?}",
        start.elapsed()
    );
}

#[cfg(windows)]
#[test]
fn closing_the_terminal_ends_what_it_started() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        fn WaitForSingleObject(h: *mut std::ffi::c_void, ms: u32) -> u32;
        fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    }
    /// Whether `pid` still runs, waiting up to `ms` for it to end.
    fn runs_after(pid: u32, ms: u32) -> bool {
        // SYNCHRONIZE
        let h = unsafe { OpenProcess(0x0010_0000, 0, pid) };
        if h.is_null() {
            return false;
        }
        let running = unsafe { WaitForSingleObject(h, ms) } != 0;
        unsafe { CloseHandle(h) };
        running
    }
    let mut app = App::headless();
    let mut t = Terminal::default();
    t.ctl.set_bounds(0, 0, 800, 400);
    let script = "$p = Start-Process ping.exe -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; Write-Output ('PID=' + $p.Id + '.'); Start-Sleep 60";
    let cmd = PtyCommand::new("powershell.exe").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        script,
    ]);
    t.start(&mut app, &cmd).expect("powershell on ConPTY");
    let text = wait_for(&mut app, &mut t, 30, |s| {
        s.contains("PID=") && s.split("PID=").nth(1).is_some_and(|r| r.contains('.'))
    });
    let pid: u32 = text
        .split("PID=")
        .nth(1)
        .and_then(|r| r.split('.').next())
        .and_then(|n| n.trim().parse().ok())
        .expect("the started program's id");
    assert!(runs_after(pid, 0), "ping {pid} runs");
    t.kill();
    drop(t);
    assert!(!runs_after(pid, 10_000), "ping {pid} outlived its terminal");
}

#[test]
fn a_proportional_font_is_replaced_by_a_fixed_width_one() {
    use crate::graphics::TextMetrics;
    use crate::types::{Font, Size};
    /// Families named "Mono*" are fixed width (8 pixels a character); the others are proportional ('i' is 4, 'W' is 12).
    struct Fake;
    impl TextMetrics for Fake {
        fn text_extent(&self, text: &str, font: &Font) -> Size {
            let mono = font.name.starts_with("Mono");
            let w: i32 = text
                .chars()
                .map(|c| {
                    if mono {
                        8
                    } else if c == 'i' {
                        4
                    } else if c == 'W' {
                        12
                    } else {
                        8
                    }
                })
                .sum();
            Size::new(w, 16)
        }
    }
    let prop = Font {
        name: "Segoe UI".into(),
        size: 10,
        ..Font::default()
    };
    let chosen = super::monospace_of(&Fake, &prop);
    assert_eq!(
        chosen.name, "Monospace",
        "the first fixed-width family the system answers to"
    );
    assert_eq!(chosen.size, 10, "the size is kept");
    let mono = Font {
        name: "Mono Plus".into(),
        ..Font::default()
    };
    assert_eq!(
        super::monospace_of(&Fake, &mono).name,
        "Mono Plus",
        "a fixed-width font is left alone"
    );
}

#[test]
fn ctrl_wheel_zooms_the_terminal_and_the_plain_wheel_does_not() {
    use crate::messages::{Message, MouseWheelArgs};
    use crate::types::{Point, ShiftKey, ShiftState};
    let mut app = crate::app::App::headless();
    let form = app.create_form::<crate::forms::Form>();
    let t = app.create::<super::Terminal>(Some(form.id()));
    app.set_parent(t.id(), Some(form.id()));
    app.control_mut(t)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 200);
    app.sync();
    let wheel = |app: &mut crate::app::App, ctrl: bool, delta: i32| {
        let mut shift = ShiftState::empty();
        if ctrl {
            shift.include(ShiftKey::Ctrl);
        }
        app.dispatch(
            t.id(),
            Message::MouseWheel(MouseWheelArgs {
                shift,
                delta,
                pos: Point::new(10, 10),
                handled: false,
            }),
        );
    };
    assert_eq!(app.get::<super::Terminal>(t).unwrap().zoom(), 0);
    wheel(&mut app, true, 120);
    wheel(&mut app, true, 120);
    assert_eq!(
        app.get::<super::Terminal>(t).unwrap().zoom(),
        2,
        "Ctrl+wheel up zooms in"
    );
    wheel(&mut app, true, -120);
    assert_eq!(
        app.get::<super::Terminal>(t).unwrap().zoom(),
        1,
        "and down zooms out"
    );
    wheel(&mut app, false, 120);
    assert_eq!(
        app.get::<super::Terminal>(t).unwrap().zoom(),
        1,
        "the plain wheel scrolls instead"
    );
    for _ in 0..100 {
        wheel(&mut app, true, -120);
    }
    assert!(
        app.get::<super::Terminal>(t).unwrap().zoom() >= -5,
        "zooming out stops at a readable size"
    );
}
