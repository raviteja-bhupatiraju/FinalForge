//! Faults the program survives (`ccl::fault`): a panicking event handler,
//! a panic inside a window procedure, a message recursion; and the
//! application state after them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ccl::prelude::*;

fn quiet<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
}

#[test]
fn with_taken_puts_the_component_back_after_a_panic() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    assert!(quiet(|| app.with_taken(b.id(), |_, _| panic!("boom in a hook"))).is_err());
    assert!(
        app.get::<Button>(b).is_some(),
        "the button is back in the registry"
    );
    assert!(!app.registry.is_taken(b.id()));
    // Nested: the outer component comes back too.
    assert!(
        quiet(|| app.with_taken(f.id(), |app, _| app
            .with_taken(b.id(), |_, _| panic!("inner"))))
        .is_err()
    );
    assert!(app.get::<Form>(f).is_some() && app.get::<Button>(b).is_some());
    // And the application still works with them.
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_, _, _| c.set(c.get() + 1));
    app.click(b);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_panicking_handler_keeps_its_event() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(move |_, _, _| {
            c.set(c.get() + 1);
            if c.get() == 1 {
                panic!("first click fails");
            }
        });
    assert!(quiet(|| app.click(b)).is_err());
    assert!(
        app.get::<Button>(b).unwrap().on_click.is_assigned(),
        "OnClick survived the panic"
    );
    app.click(b);
    assert_eq!(calls.get(), 2);
    // Application events too.
    let idles = Rc::new(Cell::new(0));
    let i = idles.clone();
    app.on_idle.add(move |_, _| {
        i.set(i.get() + 1);
        if i.get() == 1 {
            panic!("idle fails once");
        }
    });
    assert!(quiet(|| app.idle()).is_err());
    assert!(app.on_idle.is_assigned());
    app.idle();
    assert_eq!(idles.get(), 2);
}

#[test]
fn run_reports_a_panicking_handler_and_goes_on() {
    let mut app = App::headless();
    let _f = app.create_form::<Form>();
    let rounds = Rc::new(Cell::new(0));
    let r = rounds.clone();
    app.on_idle.add(move |app, _| {
        r.set(r.get() + 1);
        match r.get() {
            1 => panic!("boom in OnIdle"),
            3 => app.terminate(),
            _ => {}
        }
    });
    let reported: Rc<RefCell<Vec<String>>> = Rc::default();
    let rep = reported.clone();
    app.on_exception
        .add(move |_, e| rep.borrow_mut().push(e.message.clone()));
    app.run_loop();
    assert_eq!(rounds.get(), 3, "the loop went on after the panic");
    let reported = reported.borrow();
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0].contains("boom in OnIdle"), "{reported:?}");
    // The panic left nothing half done: syncing and painting still run.
    let b = app.create_control::<Button>(Some(_f.id()), _f.id());
    app.process_messages();
    assert!(app.control(b).unwrap().ctl().handle().is_some());
}

#[test]
fn a_panic_in_a_sync_handler_does_not_stop_later_syncs() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let fails = Rc::new(Cell::new(true));
    let x = fails.clone();
    app.get_mut::<Form>(f)
        .unwrap()
        .ctl_mut()
        .on_resize
        .set(move |_, _, _| {
            if x.replace(false) {
                panic!("resize fails once");
            }
        });
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 300, 200);
    assert!(quiet(|| app.sync()).is_err());
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.sync();
    assert!(
        app.control(b).unwrap().ctl().handle().is_some(),
        "the next sync ran"
    );
}

#[test]
fn the_callback_guard_catches_a_panic_and_answers_with_the_fallback() {
    let before = ccl::fault::callback_depth();
    let r = ccl::fault::callback(|| 7, || -> i32 { panic!("in a callback") });
    assert_eq!(r, 7);
    assert_eq!(ccl::fault::callback_depth(), before);
    let caught = ccl::fault::take_recovered();
    assert!(
        caught.iter().any(|m| m.contains("in a callback")),
        "{caught:?}"
    );
    assert_eq!(ccl::fault::callback(|| 0, || 5), 5);
}

#[test]
fn the_callback_guard_cuts_off_deep_nesting() {
    fn nest(n: &Cell<u32>) -> u32 {
        ccl::fault::callback(
            || 0,
            || {
                n.set(n.get() + 1);
                nest(n) + 1
            },
        )
    }
    let n = Cell::new(0);
    let cut = ccl::fault::cut_offs();
    nest(&n);
    assert!(n.get() <= ccl::fault::MAX_CALLBACK_DEPTH, "{}", n.get());
    assert!(n.get() >= 50, "plenty of nesting is allowed: {}", n.get());
    assert_eq!(ccl::fault::cut_offs(), cut + 1);
    assert!(
        ccl::fault::take_recovered()
            .iter()
            .any(|m| m.contains("recursion"))
    );
}

#[cfg(windows)]
mod win32 {
    use super::*;
    use ccl::controls::NativeKind;
    use ccl::widgetsets::win32::ffi::*;

    thread_local! {
        static ARMED: Cell<bool> = const { Cell::new(false) };
    }

    /// A control whose `native_kind` panics when armed: the window
    /// procedure asks for it on `WM_COMMAND`.
    #[derive(Debug, ccl::Component)]
    #[ccl(class = "Faulty", size = (80, 20), own_component)]
    pub struct Faulty {
        #[ccl(control)]
        ctl: ControlBase,
    }
    impl Component for Faulty {}
    impl Control for Faulty {
        fn native_kind(&self) -> NativeKind {
            if ARMED.replace(false) {
                panic!("native_kind fails inside the window procedure");
            }
            NativeKind::Custom
        }
    }

    const BN_CLICKED_: usize = 0;

    /// Windows stay hidden: the form is never shown.
    fn hidden_app() -> (App, Handle<Form>) {
        let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
        let f = app.create_form::<Form>();
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(-30000, -30000, 300, 200);
        (app, f)
    }

    #[test]
    fn a_panic_inside_the_window_procedure_is_caught_and_reported() {
        let (mut app, f) = hidden_app();
        let faulty = app.create_control::<Faulty>(Some(f.id()), f.id());
        let b = app.create_control::<Button>(Some(f.id()), f.id());
        app.process_messages();
        let form = app.native_window(f.id()).unwrap() as HWND;
        let fh = app.native_window(faulty.id()).unwrap() as HWND;
        let bh = app.native_window(b.id()).unwrap() as HWND;
        let reported: Rc<RefCell<Vec<String>>> = Rc::default();
        let rep = reported.clone();
        app.on_exception
            .add(move |_, e| rep.borrow_mut().push(e.message.clone()));
        let clicks = Rc::new(Cell::new(0));
        let c = clicks.clone();
        app.get_mut::<Button>(b)
            .unwrap()
            .on_click
            .set(move |_, _, _| c.set(c.get() + 1));

        ARMED.set(true);
        unsafe { PostMessageW(form, WM_COMMAND, BN_CLICKED_ << 16, fh as LPARAM) };
        app.process_messages();
        ARMED.set(false);
        assert!(
            reported
                .borrow()
                .iter()
                .any(|m| m.contains("native_kind fails")),
            "{:?}",
            reported.borrow()
        );
        // The window procedure goes on working: a button click arrives.
        unsafe { PostMessageW(form, WM_COMMAND, BN_CLICKED_ << 16, bh as LPARAM) };
        app.process_messages();
        app.process_messages();
        assert_eq!(clicks.get(), 1);
        assert_eq!(ccl::fault::callback_depth(), 0);
    }

    const MSG: u32 = 0x8000 + 0x66;

    thread_local! {
        static LEVELS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    }

    /// Sends itself the message again from inside it: a recursion between
    /// windows that only the guard ends.
    unsafe extern "system" fn recursive_proc(
        hwnd: HWND,
        msg: UINT,
        w: WPARAM,
        l: LPARAM,
    ) -> LRESULT {
        ccl::fault::callback(
            || unsafe { DefWindowProcW(hwnd, msg, w, l) },
            || unsafe {
                if msg != MSG {
                    return DefWindowProcW(hwnd, msg, w, l);
                }
                let probe = 0u8;
                LEVELS.with(|v| {
                    v.borrow_mut()
                        .push(std::hint::black_box(&probe) as *const u8 as usize)
                });
                SendMessageW(hwnd, MSG, w, l) + 1
            },
        )
    }

    #[test]
    fn a_message_recursion_is_cut_off_instead_of_overflowing_the_stack() {
        let class = wide("CCLFaultTest");
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(recursive_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            // Hidden, and message-only (HWND_MESSAGE): never on screen.
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                -3isize as HWND,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let cut = ccl::fault::cut_offs();
            let depth = SendMessageW(hwnd, MSG, 0, 0);
            DestroyWindow(hwnd);
            let levels = LEVELS.with(|v| std::mem::take(&mut *v.borrow_mut()));
            assert_eq!(ccl::fault::cut_offs(), cut + 1, "cut off once");
            assert!(levels.len() as u32 <= ccl::fault::MAX_CALLBACK_DEPTH);
            assert!(depth >= 50, "depth {depth}");
            let per_level = (levels[0] - levels[levels.len() - 1]) / (levels.len() - 1);
            println!(
                "message recursion: cut off after {} levels, {per_level} bytes of stack per level",
                levels.len()
            );
        }
    }
}

// Ticket CCLCORE-10.
#[test]
fn an_unhandled_exception_shows_one_error_box_and_repeats_within_two_seconds_are_suppressed() {
    // An interactive widgetset (someone at the screen) and no `OnException` handler: the default
    // report is an error message box, and the same text within two seconds is not shown twice.
    let mut ws = ccl::widgetsets::text::TextWidgetset::new().silent();
    ws.prompt_answer = Some(ModalResult::Ok);
    let mut app = App::new(Box::new(ws));
    app.title = "Demo".into();
    app.handle_exception("the first failure");
    app.handle_exception("the first failure");
    app.handle_exception("another failure");
    let prompts = app
        .widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
        .unwrap()
        .prompts
        .clone();
    assert_eq!(
        prompts,
        vec!["Demo: the first failure", "Demo: another failure"]
    );
}

// Ticket CCLCORE-10.
#[test]
fn an_on_exception_handler_replaces_the_default_box_and_headless_stays_silent() {
    let mut ws = ccl::widgetsets::text::TextWidgetset::new().silent();
    ws.prompt_answer = Some(ModalResult::Ok);
    let mut app = App::new(Box::new(ws));
    let seen: Rc<RefCell<Vec<String>>> = Rc::default();
    let s = seen.clone();
    app.on_exception
        .add(move |_, e| s.borrow_mut().push(e.message.clone()));
    app.handle_exception("handled");
    assert_eq!(*seen.borrow(), vec!["handled".to_string()]);
    assert!(
        app.widgetset_as::<ccl::widgetsets::text::TextWidgetset>()
            .unwrap()
            .prompts
            .is_empty()
    );
    // Scripted (nobody at the screen): no box either.
    let mut app = App::headless();
    app.handle_exception("nobody sees this");
}

#[test]
fn a_panic_while_a_modal_form_opens_ends_its_modal_state() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    app.show_form(main);
    let dlg = app.create_form::<Form>();
    let shows = Rc::new(Cell::new(0));
    let s = shows.clone();
    app[dlg].on_show.set(move |_, form, _| {
        s.set(s.get() + 1);
        if s.get() == 1 {
            panic!("OnShow fails once");
        }
        form.as_form_mut()
            .unwrap()
            .form_mut()
            .set_modal_result(ModalResult::Ok);
    });
    assert!(quiet(|| app.show_modal(dlg)).is_err());
    assert!(app.modal_forms().is_empty());
    assert!(!app[dlg].form.is_modal());
    assert!(!app.control(dlg).unwrap().ctl().visible());
    assert_eq!(app.show_modal(dlg), ModalResult::Ok);
    assert_eq!(shows.get(), 2);
}

#[test]
fn a_panicking_deferred_job_keeps_the_others_and_the_destroy() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let ran = Rc::new(Cell::new(0));
    let (first, last) = (ran.clone(), ran.clone());
    let r = quiet(|| {
        app.with_taken(b.id(), |app, _| {
            app.defer_until_back(b.id(), move |_| first.set(first.get() + 1));
            app.defer_until_back(b.id(), |_| panic!("the second job"));
            app.defer_until_back(b.id(), move |_| last.set(last.get() + 10));
            app.destroy(b.id());
        })
    });
    let message = ccl::fault::panic_message(&*r.unwrap_err());
    assert!(message.contains("the second job"), "{message}");
    assert_eq!(ran.get(), 11);
    assert!(
        app.get::<Button>(b).is_none(),
        "its destroy was carried out"
    );
}
