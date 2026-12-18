//! The N0 hook pass of the .NET gap packages: extension properties
//! (validation, accessibility), property metadata, the UI-thread executor,
//! `Progress<T>` and task bar progress.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::access::{AccessibleRole, accessible_info};
use ccl::ctlext::{AutoValidate, ValidatingArgs};
use ccl::extra::ThreadComponent;
use ccl::prelude::*;

const FORM: &str = "object Form1: Form
  Caption = 'Validation'
  AutoValidate = avEnablePreventFocusChange
  object Label1: Label
    Caption = '&First name'
    FocusControl = Edit1
  end
  object Edit1: Edit
    TabOrder = 0
    OnValidating = Edit1Validating
    OnValidated = Edit1Validated
  end
  object Edit2: Edit
    TabOrder = 1
    AccessibleName = 'Second'
    AccessibleDescription = 'The other one'
    AccessibleRole = arComboBox
  end
  object CancelButton: Button
    Caption = '&Cancel'
    CausesValidation = False
    TabOrder = 2
  end
end
";

fn load(log: Rc<RefCell<Vec<String>>>) -> (App, ComponentId) {
    let mut app = App::headless();
    let l = log.clone();
    app.methods
        .register::<ValidatingArgs>("Edit1Validating", move |_, sender, a| {
            let text = sender.downcast_ref::<Edit>().unwrap().text().to_string();
            l.borrow_mut().push(format!("validating '{text}'"));
            if text.is_empty() {
                a.cancel = true;
                a.message = "First name is required".into();
            }
        });
    let l = log;
    app.methods
        .register::<()>("Edit1Validated", move |_, _, _| {
            l.borrow_mut().push("validated".into())
        });
    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, FORM).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    app.show_form(form);
    (app, form.id())
}

#[test]
fn extension_properties_load_stream_and_round_trip() {
    let (app, form) = load(Rc::default());
    assert!(ccl::ctlext::installed());
    let edit2 = app.find::<Edit>(form, "Edit2").unwrap();
    let cancel = app.find::<Button>(form, "CancelButton").unwrap();
    assert_eq!(app[edit2].accessible_name(), "Second");
    assert_eq!(app[edit2].accessible_role(), AccessibleRole::ComboBox);
    assert!(!app[cancel].causes_validation());
    assert!(app.causes_validation(edit2));
    assert_eq!(
        app.control(form).unwrap().ctl().auto_validate(),
        AutoValidate::EnablePreventFocusChange
    );
    // Listed with the control's own properties (the inspector's view).
    let names: Vec<&str> = app
        .control(edit2)
        .unwrap()
        .prop_list()
        .iter()
        .map(|p| p.name)
        .collect();
    assert!(
        names.contains(&"CausesValidation")
            && names.contains(&"OnValidating")
            && names.contains(&"AccessibleRole")
    );
    assert_eq!(
        app.control(edit2)
            .unwrap()
            .enum_values("AccessibleRole")
            .unwrap()[0],
        "arDefault"
    );

    let text = ccl::rfm::write(&app, form);
    assert!(text.contains("    CausesValidation = False\n"), "{text}");
    assert!(
        text.contains("    OnValidating = Edit1Validating\n"),
        "{text}"
    );
    assert!(text.contains("    AccessibleRole = arComboBox\n"), "{text}");
    assert!(
        text.contains("  AutoValidate = avEnablePreventFocusChange\n"),
        "{text}"
    );
    // Defaults are not written.
    assert!(!text.contains("AccessibleName = ''"), "{text}");
    assert_eq!(text.matches("CausesValidation").count(), 1, "{text}");

    let mut app2 = App::headless();
    app2.methods
        .register::<ValidatingArgs>("Edit1Validating", |_, _, _| {});
    app2.methods.register::<()>("Edit1Validated", |_, _, _| {});
    let report = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(ccl::rfm::write(&app2, report.root.unwrap()), text);
}

#[test]
fn validating_keeps_focus_and_causes_validation_false_lets_it_go() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (mut app, form) = load(log.clone());
    let edit1 = app.find::<Edit>(form, "Edit1").unwrap();
    let edit2 = app.find::<Edit>(form, "Edit2").unwrap();
    let cancel = app.find::<Button>(form, "CancelButton").unwrap();
    assert!(app.set_focus(edit1.id()));
    // Empty: Validating cancels, focus stays.
    assert!(!app.set_focus(edit2.id()));
    assert_eq!(app.focused(), Some(edit1.id()));
    assert_eq!(*log.borrow(), ["validating ''"]);
    // Tab does the same.
    app.select_next(form, true);
    assert_eq!(app.focused(), Some(edit1.id()));
    // A control with CausesValidation = False takes focus without it.
    assert!(app.set_focus(cancel.id()));
    assert_eq!(log.borrow().len(), 2);
    // Valid text passes, then OnValidated.
    app.set_focus(edit1.id());
    app.type_text("Ada");
    assert!(app.set_focus(edit2.id()));
    assert_eq!(log.borrow()[2..], ["validating 'Ada'", "validated"]);
    // The native focus moving on its own is put back too.
    app.set_focus(edit1.id());
    app[edit1].set_text("");
    app.native_focus_changed(Some(edit2.id()));
    assert_eq!(app.focused(), Some(edit1.id()));
}

#[test]
fn auto_validate_and_validate_children() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (mut app, form) = load(log.clone());
    let edit1 = app.find::<Edit>(form, "Edit1").unwrap();
    let edit2 = app.find::<Edit>(form, "Edit2").unwrap();
    app.control_mut(form)
        .unwrap()
        .ctl_mut()
        .set_auto_validate(AutoValidate::EnableAllowFocusChange);
    app.set_focus(edit1.id());
    assert!(app.set_focus(edit2.id()), "validation runs but focus moves");
    assert_eq!(*log.borrow(), ["validating ''"]);
    app.control_mut(form)
        .unwrap()
        .ctl_mut()
        .set_auto_validate(AutoValidate::Disable);
    app.set_focus(edit1.id());
    app.set_focus(edit2.id());
    assert_eq!(log.borrow().len(), 1, "no validation");

    // ValidateChildren / Validate on demand, with the class's own check.
    ccl::ctlext::set_class_validator::<Edit>(|e, _app, a| {
        if e.text().len() > 10 {
            a.cancel = true;
            a.message = "too long".into();
        }
    });
    assert!(!app.validate_children(form));
    app[edit1].set_text("Ada");
    assert!(app.validate_children(form));
    app[edit2].set_text("a very long text");
    assert!(!app.validate_children(form));
    let (ok, why) = ccl::ctlext::validate_control(&mut app, edit2.id());
    assert!(!ok);
    assert_eq!(why, "too long");
    app.set_focus(edit1.id());
    assert!(app.validate(form));
}

#[test]
fn accessible_info_defaults_and_overrides() {
    let (app, form) = load(Rc::default());
    let edit1 = app.find::<Edit>(form, "Edit1").unwrap();
    let edit2 = app.find::<Edit>(form, "Edit2").unwrap();
    let cancel = app.find::<Button>(form, "CancelButton").unwrap();
    let i = accessible_info(&app, cancel.id()).unwrap();
    assert_eq!(
        (
            i.role,
            i.name.as_str(),
            i.keyboard_shortcut.as_str(),
            i.default_action.as_str()
        ),
        (AccessibleRole::PushButton, "Cancel", "Alt+C", "Press")
    );
    let i = accessible_info(&app, edit1.id()).unwrap();
    assert_eq!(
        (i.role, i.name.as_str()),
        (AccessibleRole::Text, "First name"),
        "named by its label"
    );
    assert_eq!(i.value.as_deref(), Some(""));
    assert!(i.states.focusable);
    let i = accessible_info(&app, edit2.id()).unwrap();
    assert_eq!(
        (i.role, i.name.as_str(), i.description.as_str()),
        (AccessibleRole::ComboBox, "Second", "The other one")
    );
    ccl::access::set_class_accessible_info::<Button>(|b, _, info| {
        info.description = format!("button {}", b.name())
    });
    assert_eq!(
        accessible_info(&app, cancel.id()).unwrap().description,
        "button CancelButton"
    );
}

#[test]
fn property_metadata() {
    use ccl::reflect::{PropMeta, prop_meta_of};
    let app = App::headless();
    let _ = app;
    let mut e = Edit::default();
    e.ctl_mut().set_causes_validation(true);
    let m = prop_meta_of(&e, "CausesValidation");
    assert_eq!(m.category, "Behavior");
    assert!(m.description.contains("focus"));
    assert_eq!(prop_meta_of(&e, "Left").category, "Layout");
    assert_eq!(prop_meta_of(&e, "OnChange").category, "Events");
    assert_eq!(
        PropMeta::EMPTY.category("X").browsable(false).default("0"),
        PropMeta {
            category: "X",
            description: "",
            browsable: false,
            default_value: Some("0"),
            key: false,
            editor: "",
            filter: ""
        }
    );

    #[derive(Debug, ccl::Component)]
    #[ccl(class = "Gauge", size = (80, 20))]
    pub struct Gauge {
        #[ccl(control)]
        ctl: ControlBase,
        #[ccl(
            property,
            category = "Value",
            description = "The top of the scale",
            default = 100
        )]
        max: i32,
        #[ccl(property, browsable = false)]
        secret: i32,
        #[ccl(property, editor = "file", filter = "Scales (*.scale)|*.scale")]
        scale_file: String,
        #[ccl(property, editor = "folder")]
        scale_dir: String,
        #[ccl(property, editor = "none")]
        scale_path: String,
    }
    impl Control for Gauge {}
    let g = Gauge::default();
    assert_eq!(
        g.prop_meta("Max").unwrap().description,
        "The top of the scale"
    );
    assert!(!g.prop_meta("Secret").unwrap().browsable);
    assert_eq!(g.prop_meta("Left"), None, "the base has none");
    let file = g.prop_meta("ScaleFile").unwrap();
    assert_eq!(
        (file.editor, file.filter, file.path_editor()),
        (
            "file",
            "Scales (*.scale)|*.scale",
            Some(ccl::reflect::PathEditor::File)
        )
    );
    assert_eq!(
        g.prop_meta("ScaleDir").unwrap().path_editor(),
        Some(ccl::reflect::PathEditor::Folder)
    );
    assert_eq!(g.prop_meta("ScalePath").unwrap().path_editor(), None);
    assert_eq!(
        prop_meta_of(&g, "ScaleFile").category,
        "Misc",
        "the category is guessed when only the editor is given"
    );
    assert_eq!(g.prop_meta("Max").unwrap().editor, "");
}

#[test]
fn async_tasks_resume_on_the_ui_thread() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let edit = app.create_control::<Edit>(Some(form.id()), form.id());
    let steps = Rc::new(RefCell::new(Vec::new()));
    let s = steps.clone();
    let ui = std::thread::current().id();
    let task = app.spawn_local(async move {
        s.borrow_mut().push("start");
        let v = ccl::asyncui::run_blocking(|| (1..=100u64).sum::<u64>()).await;
        assert_eq!(std::thread::current().id(), ui);
        ccl::asyncui::with_app(|app| app[edit].set_text(v.to_string()));
        ccl::asyncui::yield_now().await;
        ccl::asyncui::delay(Duration::from_millis(5)).await;
        s.borrow_mut().push("done");
    });
    assert_eq!(
        *steps.borrow(),
        ["start"],
        "runs up to its first await at once"
    );
    assert!(ccl::asyncui::is_running(task));
    let t0 = Instant::now();
    while ccl::asyncui::is_running(task) && t0.elapsed() < Duration::from_secs(5) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(*steps.borrow(), ["start", "done"]);
    assert_eq!(app[edit].text(), "5050");

    // Cancel drops a waiting task.
    let s = steps.clone();
    let t = app.spawn_local(async move {
        ccl::asyncui::delay(Duration::from_secs(60)).await;
        s.borrow_mut().push("never");
    });
    assert!(ccl::asyncui::cancel(t));
    app.pump(2);
    assert!(!ccl::asyncui::is_running(t));
    assert_eq!(steps.borrow().len(), 2);
}

#[test]
fn progress_reports_are_coalesced_on_the_ui_thread() {
    let mut app = App::headless();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    let progress = ccl::asyncui::Progress::new(&app, move |_app, v: u32| s.borrow_mut().push(v));
    let p = progress.clone();
    std::thread::spawn(move || {
        for i in 1..=1000 {
            p.report(i);
        }
    })
    .join()
    .unwrap();
    app.pump(1);
    assert_eq!(*seen.borrow(), [1000], "one delivery, the latest value");
    progress.report(7);
    progress.report(8);
    app.pump(1);
    assert_eq!(*seen.borrow(), [1000, 8]);

    // Task bar progress: a no-op on widgetsets without a task bar.
    let form = app.create_form::<Form>();
    let tb = ccl::asyncui::Progress::taskbar(&app, form.id());
    tb.report(ccl::taskbar::TaskbarProgress::fraction(0.5));
    app.pump(1);
    assert_eq!(ccl::taskbar::TaskbarProgress::fraction(0.25).completed, 250);
}

// CCLCORE-02
#[test]
fn spawn_ui_reports_a_panicking_job() {
    let mut app = App::headless();
    let heard = Rc::new(RefCell::new(Vec::<String>::new()));
    let h = heard.clone();
    app.on_exception
        .add(move |_, e| h.borrow_mut().push(e.message.clone()));
    ccl::par::spawn_ui(
        &app,
        "t",
        || -> u32 { panic!("boom") },
        |_, _| unreachable!("apply must not run after a panic"),
    );
    let t0 = Instant::now();
    while heard.borrow().is_empty() && t0.elapsed() < Duration::from_secs(5) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    let heard = heard.borrow();
    assert!(
        heard
            .iter()
            .any(|m| m.contains("boom") && m.contains("'t'")),
        "{heard:?}"
    );
}

// CCLCORE-02
#[test]
fn run_blocking_panic_ends_the_task() {
    let mut app = App::headless();
    let heard = Rc::new(RefCell::new(Vec::<String>::new()));
    let h = heard.clone();
    app.on_exception
        .add(move |_, e| h.borrow_mut().push(e.message.clone()));
    // The job waits until the task is there: done before that, it would panic out of `spawn_local`.
    let (go, started) = std::sync::mpsc::channel();
    let task = app.spawn_local(async move {
        let _ = ccl::asyncui::run_blocking(move || -> u32 {
            let _ = started.recv();
            panic!("x")
        })
        .await;
    });
    go.send(()).unwrap();
    // The awaiting task panics on the UI thread ("background job panicked: x") instead of staying
    // pending for ever; whoever pumps the loop sees that panic (the message loop reports it, CCLCORE-01).
    let t0 = Instant::now();
    let mut seen = String::new();
    while seen.is_empty() && ccl::asyncui::is_running(task) && t0.elapsed() < Duration::from_secs(5)
    {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.pump(1)));
        if let Err(p) = r {
            seen = ccl::fault::panic_message(&*p);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        seen.contains("background job panicked: x") || !ccl::asyncui::is_running(task),
        "the awaiting task must end, not stay pending: {seen:?}"
    );
}

#[test]
fn thread_panic_becomes_exception() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let worker = app.create::<ThreadComponent>(Some(f.id()));
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    {
        let w = app.get_mut::<ThreadComponent>(worker).unwrap();
        let e = events.clone();
        w.on_exception
            .set(move |_, _, a| e.borrow_mut().push(format!("error {}", a.message)));
        let e = events.clone();
        w.on_finish
            .set(move |_, _, _| e.borrow_mut().push("finish".into()));
    }
    app.with_taken_as::<ThreadComponent, _>(worker, |app, w| w.execute(app, |_| panic!("boom")))
        .unwrap();
    let start = std::time::Instant::now();
    while app
        .get::<ThreadComponent>(worker)
        .unwrap()
        .one_thread_is_running()
        && start.elapsed().as_secs() < 5
    {
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        !app.get::<ThreadComponent>(worker)
            .unwrap()
            .one_thread_is_running()
    );
    assert_eq!(
        *events.borrow(),
        vec!["error boom".to_string(), "finish".to_string()]
    );
}
