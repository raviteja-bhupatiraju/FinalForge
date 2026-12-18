//! The IDE starts on the terminal widgetset (headless: no terminal needed).

use ccl::prelude::*;
use ccl::widgetsets::tui::{HeadlessHandle, TuiWidgetset};
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features;

/// The IDE on a headless terminal of `cols` x `rows`.
pub(crate) fn boot_headless(cols: usize, rows: usize) -> (App, Handle<Ide>, HeadlessHandle) {
    features::set_extra_features(None);
    let (widgetset, term) = TuiWidgetset::headless(cols, rows);
    let mut app = App::new(Box::new(widgetset));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide, term)
}

#[test]
fn ide_boots_on_the_terminal_widgetset() {
    for (cols, rows) in [(160, 48), (80, 24)] {
        let (mut app, _ide, term) = boot_headless(cols, rows);
        app.process_messages();
        assert!(
            term.screen().contains("File"),
            "{cols}x{rows}:\n{}",
            term.screen()
        );
    }
}

#[test]
fn ide_survives_resize_to_tiny() {
    let (mut app, _ide, term) = boot_headless(160, 48);
    app.process_messages();
    term.resize(20, 5);
    app.process_messages();
    assert_eq!(term.screen().lines().count(), 5);
    term.resize(80, 24);
    app.process_messages();
    assert!(term.screen().contains("File"), "{}", term.screen());
}

/// Runs in a child process only (see `ide_notty_falls_back`, which passes `--include-ignored`): asks for the
/// terminal widgetset with no terminal.
#[test]
#[ignore = "child of ide_notty_falls_back"]
fn ide_notty_child() {
    let ws = ccl::widgetsets::default_widgetset(vec![]);
    println!("WIDGETSET={}", ws.name());
}

/// `--widgetset=tui` with no terminal falls back to the text widgetset and says so on standard error.  A child
/// process (piped stdio, its own environment) keeps the request out of this process and independent of any tty.
#[test]
fn ide_notty_falls_back() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tui_boot::ide_notty_child",
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("CCL_WIDGETSET", "tui")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("WIDGETSET=text"), "{stdout}\n{stderr}");
    assert!(stderr.contains("using the text widgetset"), "{stderr}");
}
