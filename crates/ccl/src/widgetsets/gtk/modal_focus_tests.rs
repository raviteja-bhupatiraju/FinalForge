use super::super::*;
use super::run_for;
use crate::controls::ControlAccess;
use crate::extra::{CodeEdit, CodeLanguage};
use crate::forms::Form;
use crate::stdctrls::{Button, Edit};
use std::process::Command;

fn xdo(args: &[&str]) -> String {
    let output = Command::new("xdotool").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "xdotool {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn visible_window(title: &str) -> Option<String> {
    let output = Command::new("xdotool")
        .args([
            "search",
            "--all",
            "--onlyvisible",
            "--pid",
            &std::process::id().to_string(),
            "--name",
            title,
        ])
        .output()
        .unwrap();
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).unwrap().trim().to_string())
}

/// Whether the window `id` is the X11 active window.
fn is_active(id: &str) -> bool {
    Command::new("xdotool")
        .arg("getactivewindow")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == id)
}

pub(super) fn physical_typing_returns_to_editor_after_modal() {
    if !super::tool_present("xdotool", "version") {
        eprintln!("xdotool missing: physical modal focus test skipped");
        return;
    }
    let mut app = App::new(Box::new(GtkWidgetset::new().unwrap()));
    let main = app.create_form::<Form>();
    app[main].ctl.set_caption("CCL physical focus main");
    app[main].ctl.set_bounds(40, 40, 600, 300);
    let editor = app.create_control::<CodeEdit>(Some(main.id()), main.id());
    app[editor].ctl_mut().set_align(Align::Client);
    app[editor].set_language(CodeLanguage::Rust);
    app[editor].set_text("");
    app.show_form(main);
    let start = std::time::Instant::now();
    let window = loop {
        run_for(&mut app, Duration::from_millis(100));
        if let Some(window) = visible_window("^CCL physical focus main$") {
            break window;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
    };
    xdo(&["mousemove", "--window", &window, "90", "50", "click", "1"]);
    xdo(&["type", "--clearmodifiers", "z"]);
    run_for(&mut app, Duration::from_millis(250));
    assert_eq!(
        app[editor].text(),
        "z",
        "physical baseline must be established before a modal"
    );

    let dialog = app.create_form::<Form>();
    app[dialog].ctl.set_caption("CCL physical focus modal");
    app[dialog].ctl.set_bounds(180, 120, 320, 140);
    let input = app.create_control::<Edit>(Some(dialog.id()), dialog.id());
    app[input].ctl.set_bounds(10, 10, 280, 28);
    let ok = app.create_control::<Button>(Some(dialog.id()), dialog.id());
    app[ok].ctl.set_bounds(10, 60, 100, 28);
    app[ok].set_caption("OK");
    app[ok].default = true;
    app[ok].modal_result = ModalResult::Ok;
    let cancel = app.create_control::<Button>(Some(dialog.id()), dialog.id());
    app[cancel].ctl.set_bounds(130, 60, 100, 28);
    app[cancel].set_caption("Cancel");
    app[cancel].cancel = true;
    app[cancel].modal_result = ModalResult::Cancel;
    for (key, expected, text) in [
        ("Escape", ModalResult::Cancel, "zz"),
        ("Return", ModalResult::Ok, "zzz"),
    ] {
        app[input].set_text("");
        app.sync();
        app.set_focus(input.id());
        let sender = app.sender();
        let closer = std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                let start = std::time::Instant::now();
                // Type only once the modal window is visible and the active window.
                loop {
                    let window =
                        visible_window("^CCL physical focus modal$").filter(|w| !w.is_empty());
                    if let Some(window) = window {
                        // `search` may list several ids; any of them being active will do.
                        if window.split_whitespace().any(is_active) {
                            break;
                        }
                    }
                    assert!(
                        start.elapsed() < Duration::from_secs(5),
                        "modal window never became active"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
                std::thread::sleep(Duration::from_millis(100));
                xdo(&["type", "--clearmodifiers", "m"]);
                xdo(&["key", "--clearmodifiers", key]);
            });
            std::thread::sleep(Duration::from_millis(400));
            assert!(sender.queue(move |app| {
                if let Some(form) = app.get_mut::<Form>(dialog)
                    && form.modal_result() == ModalResult::None
                {
                    form.set_modal_result(ModalResult::Abort);
                }
            }));
            result.unwrap();
        });
        assert_eq!(app.show_modal(dialog), expected);
        closer.join().unwrap();
        run_for(&mut app, Duration::from_millis(400));
        assert_eq!(
            app[input].text(),
            "m",
            "the modal must receive physical typing"
        );
        assert_eq!(app.focused(), Some(editor.id()));
        xdo(&["type", "--clearmodifiers", "z"]);
        run_for(&mut app, Duration::from_millis(300));
        assert_eq!(
            app[editor].text(),
            text,
            "physical typing after {key} must reach the restored CodeEdit without refocusing"
        );
    }
    app.destroy(dialog.id());
    app.destroy(main.id());
    run_for(&mut app, Duration::from_millis(100));
}

/// XPLAT-01: a dead key then a letter, typed into a painted control (the code editor), is the accented letter.
pub(super) fn dead_key_then_letter_types_the_accented_letter() {
    if !super::tool_present("xdotool", "version") {
        eprintln!("xdotool missing: dead key test skipped");
        return;
    }
    let mut app = App::new(Box::new(GtkWidgetset::new().unwrap()));
    let main = app.create_form::<Form>();
    app[main].ctl.set_caption("CCL dead key main");
    app[main].ctl.set_bounds(40, 40, 600, 300);
    let editor = app.create_control::<CodeEdit>(Some(main.id()), main.id());
    app[editor].ctl_mut().set_align(Align::Client);
    app[editor].set_language(CodeLanguage::Rust);
    app[editor].set_text("");
    app.show_form(main);
    let start = std::time::Instant::now();
    let window = loop {
        run_for(&mut app, Duration::from_millis(100));
        if let Some(window) = visible_window("^CCL dead key main$") {
            break window;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
    };
    xdo(&["mousemove", "--window", &window, "90", "50", "click", "1"]);
    // US international: the apostrophe is a dead key.
    let layout = Command::new("setxkbmap")
        .args(["us", "-variant", "intl"])
        .status();
    if !layout.is_ok_and(|s| s.success()) {
        eprintln!("setxkbmap missing: dead key test skipped");
        return;
    }
    run_for(&mut app, Duration::from_millis(300));
    xdo(&["key", "--clearmodifiers", "dead_acute"]);
    xdo(&["key", "--clearmodifiers", "e"]);
    run_for(&mut app, Duration::from_millis(300));
    let _ = Command::new("setxkbmap").arg("us").status();
    assert_eq!(
        app[editor].text(),
        "\u{e9}",
        "apostrophe (dead_acute) then e"
    );
    app.destroy(main.id());
    run_for(&mut app, Duration::from_millis(100));
}
