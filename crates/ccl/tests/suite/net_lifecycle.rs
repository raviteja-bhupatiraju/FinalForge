//! N12: `AppLifecycle` (panic report, restart registration, restart) and
//! `AppInstances.BringToFront`.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::extra::AppInstances;
use ccl::lifecycle::{
    AppLifecycle, PanicDialogOptions, RestartingArgs, crash_report_text, install_panic_dialog,
    last_crash_report, quote_args, remove_panic_dialog,
};
use ccl::prelude::*;

const RFM: &str = "object Form1: Form
  Caption = 'Lifecycle'
  object AppLifecycle1: AppLifecycle
    PanicDialog = False
    PanicAllThreads = True
    OfferRestart = False
    RestartArgs.Strings = (
      '--restored'
      'a b')
    CrashReportFolder = 'crashes'
    HandleTermSignal = False
    OnRestarting = AppLifecycle1Restarting
  end
  object AppInstances1: AppInstances
    Active = False
    BringToFront = True
  end
end
";

#[test]
fn lifecycle_streams_and_round_trips() {
    let mut app = App::headless();
    app.methods
        .register::<RestartingArgs>("AppLifecycle1Restarting", |_, _, _| {});
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, RFM).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let text = ccl::rfm::write(&app, f.id());
    for line in RFM
        .lines()
        .filter(|l| l.contains(" = ") && !l.contains("Strings"))
    {
        assert!(text.contains(&format!("{line}\n")), "{line} in:\n{text}");
    }
    let l = app.find::<AppLifecycle>(f.id(), "AppLifecycle1").unwrap();
    assert_eq!(app[l].restart_args(), ["--restored", "a b"]);
    assert!(!app[l].panic_dialog());
    let i = app.find::<AppInstances>(f.id(), "AppInstances1").unwrap();
    assert!(app[i].bring_to_front);
    let mut app2 = App::headless();
    app2.methods
        .register::<RestartingArgs>("AppLifecycle1Restarting", |_, _, _| {});
    let r2 = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(ccl::rfm::write(&app2, r2.root.unwrap()), text);
}

#[test]
fn restart_can_be_refused_by_on_restarting() {
    let mut app = App::headless();
    let seen: Rc<RefCell<Vec<Vec<String>>>> = Rc::default();
    let s = seen.clone();
    let l = app.create::<AppLifecycle>(None);
    app[l]
        .on_restarting
        .set(move |_, _, a: &mut RestartingArgs| {
            s.borrow_mut().push(a.args.clone());
            a.can_restart = false;
        });
    let r = app
        .with_taken_as::<AppLifecycle, _>(l, |app, c| c.restart(app, Some(vec!["--x".into()])))
        .unwrap();
    assert!(!r.unwrap());
    assert_eq!(*seen.borrow(), [vec!["--x".to_string()]]);
    assert!(!app.terminated());
}

#[test]
fn quoting_of_restart_command_lines() {
    assert_eq!(
        quote_args(&["a".into(), "b c".into(), "".into(), "say \"hi\"".into()]),
        "a \"b c\" \"\" \"say \\\"hi\\\"\""
    );
}

#[test]
fn panic_report_is_written_without_a_dialog() {
    let dir = std::env::temp_dir().join(format!("ccl-crash-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    install_panic_dialog(PanicDialogOptions {
        report_folder: dir.display().to_string(),
        show_dialog: false,
        offer_restart: false,
        ..Default::default()
    });
    let r = std::panic::catch_unwind(|| panic!("boom in a handler"));
    remove_panic_dialog();
    assert!(r.is_err());
    let report = last_crash_report().expect("a report");
    assert!(report.starts_with(&dir), "{report:?}");
    let text = std::fs::read_to_string(&report).unwrap();
    assert!(text.contains("Message: boom in a handler"), "{text}");
    assert!(text.contains("net_lifecycle.rs"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
    let t = crash_report_text("m", "f.rs:1:2", "main", "bt");
    assert!(t.contains("Location: f.rs:1:2") && t.contains("Thread: main"));
}
