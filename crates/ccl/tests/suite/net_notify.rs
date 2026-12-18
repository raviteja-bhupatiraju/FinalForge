//! N8: `Toast`, native OS notifications. The headless widgetset records the
//! toasts instead of calling the OS; the events are simulated.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::prelude::*;
use ccl::toast::{
    ShownToast, Toast, ToastActivatedArgs, ToastBackend, ToastDismissReason, ToastDismissedArgs,
    ToastDuration, clear_recorded, recorded, toast_xml,
};

const RFM: &str = "object Form1: Form
  Caption = 'Toasts'
  object Toast1: Toast
    Title = 'Build finished'
    Text = '3 warnings & no errors'
    Image = 'logo.png'
    Buttons.Strings = (
      'Open'
      'Dismiss')
    AppID = 'Example.App'
    RegisterAppID = False
    Silent = True
    Duration = tdLong
    OnActivated = Toast1Activated
    OnDismissed = Toast1Dismissed
  end
end
";

fn load(log: Rc<RefCell<Vec<String>>>) -> (App, ComponentId) {
    let mut app = App::headless();
    let l = log.clone();
    app.methods
        .register::<ToastActivatedArgs>("Toast1Activated", move |_, _, a| {
            l.borrow_mut()
                .push(format!("activated {} '{}'", a.button, a.caption))
        });
    let l = log;
    app.methods
        .register::<ToastDismissedArgs>("Toast1Dismissed", move |_, _, a| {
            l.borrow_mut().push(format!("dismissed {:?}", a.reason))
        });
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, RFM).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    (app, f.id())
}

#[test]
fn toast_streams_and_round_trips() {
    let (app, f) = load(Rc::default());
    let text = ccl::rfm::write(&app, f);
    for line in RFM
        .lines()
        .filter(|l| l.contains(" = ") && !l.contains("Strings"))
    {
        assert!(text.contains(&format!("{line}\n")), "{line} in:\n{text}");
    }
    assert!(text.contains("'Dismiss'"), "{text}");
    let t = app.find::<Toast>(f, "Toast1").unwrap();
    assert_eq!(app[t].buttons(), ["Open", "Dismiss"]);
    assert_eq!(app[t].duration(), ToastDuration::Long);
    let mut app2 = App::headless();
    app2.methods
        .register::<ToastActivatedArgs>("Toast1Activated", |_, _, _| {});
    app2.methods
        .register::<ToastDismissedArgs>("Toast1Dismissed", |_, _, _| {});
    let r2 = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(ccl::rfm::write(&app2, r2.root.unwrap()), text);
}

#[test]
fn toast_show_records_and_events_fire() {
    clear_recorded();
    let log: Rc<RefCell<Vec<String>>> = Rc::default();
    let (mut app, f) = load(log.clone());
    let t = app.find::<Toast>(f, "Toast1").unwrap();
    assert!(
        app.with_taken_as::<Toast, _>(t, |app, t| t.show(app))
            .unwrap()
    );
    assert_eq!(app[t].delivered_by(), ToastBackend::Recorded);
    assert!(app[t].is_shown());
    let shown = recorded();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, "Build finished");
    assert_eq!(shown[0].app_id, "Example.App");
    assert_eq!(shown[0].buttons, ["Open", "Dismiss"]);
    assert!(shown[0].silent);
    // A button click: its index and caption; the toast is gone.
    app.with_taken_as::<Toast, _>(t, |app, t| t.simulate_activation(app, 0));
    assert!(!app[t].is_shown());
    // A click on the body.
    app.with_taken_as::<Toast, _>(t, |app, t| {
        t.show(app);
        t.simulate_activation(app, -1);
    });
    // Timed out, then hidden by the program.
    app.with_taken_as::<Toast, _>(t, |app, t| {
        t.show(app);
        t.simulate_dismissal(app, ToastDismissReason::TimedOut);
        t.show(app);
        t.hide(app);
        // Hiding twice fires nothing.
        t.hide(app);
    });
    assert_eq!(
        *log.borrow(),
        [
            "activated 0 'Open'",
            "activated -1 ''",
            "dismissed TimedOut",
            "dismissed ApplicationHidden"
        ]
    );
    assert_eq!(recorded().len(), 4);
}

#[test]
fn toast_xml_has_buttons_and_escapes() {
    let t = ShownToast {
        title: "A <b> & \"c\"".into(),
        text: "body".into(),
        buttons: vec!["Yes".into(), "No".into()],
        silent: true,
        duration: ToastDuration::Long,
        ..Default::default()
    };
    let x = toast_xml(&t);
    assert!(
        x.starts_with("<toast launch=\"ccl:-1\" duration=\"long\">"),
        "{x}"
    );
    assert!(
        x.contains("<text>A &lt;b&gt; &amp; &quot;c&quot;</text><text>body</text>"),
        "{x}"
    );
    assert!(
        x.contains("<action content=\"No\" arguments=\"ccl:1\" activationType=\"foreground\"/>"),
        "{x}"
    );
    assert!(x.contains("<audio silent=\"true\"/>"), "{x}");
    assert!(x.ends_with("</toast>"));
}
