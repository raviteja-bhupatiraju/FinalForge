//! The IDE's overall layout on the terminal at realistic sizes.

use super::tui_audit::{Ctx, sample_project};
use super::tui_boot::boot_headless;

fn open(cols: usize, rows: usize) -> Ctx {
    let (app, ide, term) = boot_headless(cols, rows);
    let mut c = Ctx { app, ide, term };
    c.settle();
    let dir = sample_project(cols * 1000 + rows);
    c.on_ide(|app, i| {
        i.open_project_dir(app, &dir);
    });
    c.command("edit src/main.rs");
    c
}

#[test]
#[ignore = "tool: prints the IDE screens at several sizes"]
fn probe() {
    for (w, h) in [(160, 48), (120, 36), (100, 30), (80, 24)] {
        let c = open(w, h);
        println!("=== {w}x{h}\n{}", c.term.screen());
    }
}

#[test]
fn columns_follow_the_screen_width() {
    use final_forge::designer::ide::layout::terminal_columns as cols;
    assert_eq!(cols(200), (42, 33));
    assert_eq!(cols(120), (26, 20));
    assert_eq!(cols(100), (22, 17));
    assert_eq!(cols(80), (18, 0));
    assert_eq!(cols(50), (0, 0));
}

#[test]
fn the_editor_keeps_room_at_every_size() {
    for (w, h) in [(160, 48), (120, 36), (100, 30), (80, 24)] {
        let c = open(w, h);
        let screen = c.term.screen();
        assert!(
            screen
                .lines()
                .any(|l| l.contains("// rust-studio: end of modules")),
            "{w}x{h}:\n{screen}"
        );
    }
}

#[test]
fn a_dialog_larger_than_the_screen_keeps_its_buttons_on_it() {
    for (w, h) in [(100, 30), (80, 24)] {
        let mut c = open(w, h);
        let (_, screen) = c
            .modal_command("exec Tools: Options")
            .expect("Options opened");
        println!("{screen}");
        assert!(
            screen.contains("OK") && screen.contains("Cancel"),
            "{w}x{h}:\n{screen}"
        );
    }
}

#[test]
fn a_narrow_menu_bar_keeps_the_rest_under_an_overflow_menu() {
    let mut c = open(80, 24);
    let bar = c.term.row(0);
    assert!(bar.contains('»') && !bar.contains("Help"), "{bar}");
    c.term.record();
    c.term.click_text("»");
    c.settle();
    let frames = c.term.recorded();
    assert!(
        frames
            .iter()
            .any(|g| g.text().lines().skip(1).any(|l| l.contains("Help"))),
        "{}",
        c.term.screen()
    );
}

#[test]
fn the_menu_bar_is_on_the_first_row_at_every_size() {
    for (w, h) in [(160, 48), (120, 36), (100, 30)] {
        let c = open(w, h);
        let bar = c.term.row(0);
        for caption in ["File", "Edit", "View", "Run", "Tools"] {
            assert!(bar.contains(caption), "{w}x{h}: {bar}");
        }
        assert!(bar.contains("Help") != bar.contains('»'), "{w}x{h}: {bar}");
    }
}

#[test]
fn alt_letters_open_menus_under_the_overflow_too() {
    use ccl::prelude::*;
    let mut c = open(80, 24);
    assert!(!c.term.row(0).contains("Help"));
    c.term.record();
    c.term.push(ccl::widgetsets::tui::TermEvent::Key {
        key: VirtualKey::from_char('H'),
        shift: ShiftState::of(&[ShiftKey::Alt]),
        ch: Some('h'),
        release: false,
    });
    c.settle();
    let frames = c.term.recorded();
    assert!(
        frames
            .iter()
            .any(|g| g.text().lines().skip(1).any(|l| l.contains("Context Help"))),
        "{}",
        c.term.screen()
    );
}

#[test]
fn alt_k_p_opens_the_command_palette_and_the_menu_shows_it() {
    use ccl::types::{ShiftKey, ShiftState, VirtualKey};
    let mut c = open(160, 48);
    c.term
        .key(VirtualKey::from_char('K'), ShiftState::of(&[ShiftKey::Alt]));
    c.term.key(
        VirtualKey::from_char('P'),
        ShiftState::of(&[ShiftKey::Shift]),
    );
    c.settle();
    let screen = c.term.screen();
    assert!(
        screen.contains("Open Project"),
        "the palette lists commands:\n{screen}"
    );
}

#[test]
fn the_bottom_pane_takes_a_third_of_the_screen() {
    use final_forge::designer::ide::layout::terminal_bottom_rows as rows;
    assert_eq!((rows(24), rows(48), rows(100)), (8, 16, 24));
}
