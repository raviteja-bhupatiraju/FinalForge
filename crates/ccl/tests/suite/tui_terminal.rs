//! The embedded terminal control (`extra::Terminal`) on the terminal widgetset: a program's output reaches the cell grid
//! with its colors, bold and cursor, and keys, paste, the mouse and resizes reach the control and the program.

use std::time::{Duration, Instant};

use ccl::extra::{PtyCommand, Terminal};
use ccl::prelude::*;
use ccl::widgetsets::tui::{HeadlessHandle, TuiWidgetset};

struct Scene {
    app: App,
    h: HeadlessHandle,
    term: ComponentId,
}

/// A 100x30 terminal with a `Terminal` control filling the form, running `cmd`.
fn scene(cmd: PtyCommand) -> Scene {
    let (ws, h) = TuiWidgetset::headless(100, 30);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let cell = app.cell_size();
    app.form_mut(form)
        .unwrap()
        .ctl_mut()
        .set_size(100 * cell.cx, 30 * cell.cy);
    app.set_main_form(Some(form.id()));
    app.show_form(form.id());
    let term = app.create_control::<Terminal>(Some(form.id()), form.id());
    app.control_mut(term)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.set_focus(term.id());
    app.pump(2);
    app.with_taken_as::<Terminal, _>(term, |app, t| t.start(app, &cmd))
        .unwrap()
        .expect("the program starts");
    Scene {
        app,
        h,
        term: term.id(),
    }
}

#[cfg(unix)]
fn shell(script: &str) -> PtyCommand {
    PtyCommand::new("sh").args(["-c", script])
}

#[cfg(windows)]
fn shell(script: &str) -> PtyCommand {
    PtyCommand::new("cmd").args(["/c", script])
}

impl Scene {
    /// Pumps messages until `done` holds (at most 20 s: it only bounds a failure).
    fn wait(&mut self, what: &str, done: impl Fn(&Scene) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(
                Instant::now() < end,
                "timed out waiting for {what}:\n{}",
                self.h.screen()
            );
            self.app.pump(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn wait_for_text(&mut self, text: &str) {
        self.wait(text, |s| s.h.screen().contains(text));
    }
    fn term<R>(&mut self, f: impl FnOnce(&mut Terminal) -> R) -> R {
        let id = self.term;
        self.app.get_mut::<Terminal>(id).map(f).unwrap()
    }
}

#[cfg(unix)]
#[test]
fn terminal_control_shows_program_output_on_tui() {
    let mut s = scene(shell("printf hello"));
    s.wait_for_text("hello");
}

#[cfg(windows)]
#[test]
fn terminal_control_shows_program_output_on_tui() {
    let mut s = scene(shell("echo hello"));
    s.wait_for_text("hello");
}

#[cfg(unix)]
#[test]
fn terminal_control_gets_keys_on_tui() {
    let mut s = scene(shell("cat"));
    s.h.type_text("echo me");
    s.wait_for_text("echo me");
    // Enter reaches the program: cat prints the line a second time.
    s.h.key(VirtualKey::RETURN, ShiftState::empty());
    s.wait("the line echoed back", |s| {
        s.h.screen().matches("echo me").count() >= 2
    });
}

#[cfg(unix)]
#[test]
fn terminal_control_gets_paste_on_tui() {
    let mut s = scene(shell("cat"));
    s.h.paste("pasted text");
    s.wait_for_text("pasted text");
}

#[cfg(unix)]
#[test]
fn terminal_control_paints_colors_and_cursor_on_tui() {
    let mut s = scene(shell(
        r"printf '\033[1;31mred\033[0m plain\033[5;10Hx'; cat",
    ));
    s.wait("the last character", |s| s.h.find("x").is_some());
    let (c, r) = s.h.find("red").expect("red is on screen");
    let red = s.h.cell(c, r).unwrap();
    let plain = s.h.cell(c + 4, r).unwrap();
    assert_eq!(red.attrs & 1, 1, "bold");
    assert_eq!(plain.attrs & 1, 0);
    assert_ne!(red.fg, plain.fg, "red differs from the default foreground");
    assert!(
        red.fg.0 > red.fg.1 && red.fg.0 > red.fg.2,
        "red is red: {:?}",
        red.fg
    );
    assert_eq!(red.bg, plain.bg);
    // `x` sits at screen row 5, column 10 (1-based); the cursor follows it.
    let (xc, xr) = s.h.find("x").unwrap();
    assert_eq!((xc - c, xr - r), (9, 4));
    // The cursor is painted as a block of the cursor color on the cell after it (the widgetset has no hardware
    // cursor for this control).
    s.wait("the cursor block", |s| {
        s.h.cell(xc + 1, xr).is_some_and(|k| k.bg != plain.bg)
    });
}

#[cfg(unix)]
#[test]
fn terminal_control_paints_text_styles_on_tui() {
    let mut s = scene(shell(
        r"printf '\033[3mit\033[0m \033[4mul\033[0m \033[9mst\033[0m'; cat",
    ));
    s.wait_for_text("st");
    let attrs = |text: &str| {
        let (c, r) = s.h.find(text).unwrap();
        s.h.cell(c, r).unwrap().attrs
    };
    assert_eq!(attrs("it") & 4, 4, "italic");
    assert_eq!(attrs("ul") & 8, 8, "underline");
    assert_eq!(attrs("st") & 32, 32, "strike");
}

#[cfg(unix)]
#[test]
fn terminal_control_paints_wide_characters_on_tui() {
    let mut s = scene(shell("printf '\\344\\270\\255x'; cat"));
    s.wait("the last character", |s| s.h.find("x").is_some());
    let (c, r) = s.h.find("\u{4e2d}").unwrap();
    assert_eq!(s.h.cell(c, r).unwrap().width, 2);
    assert_eq!(s.h.cell(c + 1, r).unwrap().width, 0);
    assert_eq!(s.h.cell(c + 2, r).unwrap().ch, 'x');
}

#[cfg(unix)]
#[test]
fn terminal_control_forwards_mouse_on_tui() {
    // The program asks for SGR mouse reports; the tty echoes what it gets as ^[[<...
    let mut s = scene(shell(r"printf '\033[?1000h\033[?1006hREADY'; cat"));
    s.wait_for_text("READY");
    s.h.click(10, 5);
    s.wait_for_text("^[[<0;11;6M");
    s.wait_for_text("^[[<0;11;6m");
}

#[cfg(unix)]
#[test]
fn terminal_control_resizes_with_the_terminal_on_tui() {
    let mut s = scene(shell("cat"));
    assert_eq!(s.term(|t| t.screen().cols()), 100);
    s.h.resize(60, 20);
    s.wait("the grid to follow", |s| s.h.size() == (60, 20));
    s.wait("the control's grid", |s| {
        s.app
            .get::<Terminal>(s.term)
            .is_some_and(|t| (t.screen().cols(), t.screen().rows()) == (60, 20))
    });
}
