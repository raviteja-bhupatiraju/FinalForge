//! CCLCORE-01, 03, 04, 05, 06, 07, 08, 09, 10, 12 and 14: faults and edge
//! cases of the application framework.

use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::time::Duration;

use ccl::prelude::*;
use ccl::widgetset::NoGui;

// Ticket CCLCORE-01.
#[test]
fn a_panicking_task_is_retired_and_clears_the_current_app() {
    let mut app = App::headless();
    let id = app.spawn_local(async {
        ccl::asyncui::yield_now().await;
        panic!("x");
    });
    assert!(ccl::asyncui::is_running(id));
    let r = std::panic::catch_unwind(AssertUnwindSafe(|| app.pump(2)));
    assert!(r.is_err(), "the panic still reaches the message loop");
    assert!(!ccl::asyncui::is_running(id), "the dead task is retired");
    let r = std::panic::catch_unwind(|| ccl::asyncui::with_app(|_| ()));
    assert!(r.is_err(), "with_app outside a task still panics");
}

// Ticket CCLCORE-03.
#[test]
fn a_form_can_close_itself_from_its_own_handler() {
    let mut app = App::headless();
    let _main = app.create_form::<Form>();
    let f = app.create_form::<Form>().id();
    app.get_mut::<Form>(f)
        .unwrap()
        .on_click
        .set(move |app, _s, _| {
            app.close_form(f);
        });
    app.show_form(f);
    assert!(app.is_showing(f));
    app.dispatch(f, Message::Click);
    app.pump(1);
    assert!(!app.is_showing(f));
}

// Ticket CCLCORE-03.
#[test]
fn hiding_a_form_from_its_own_handler_keeps_active_form_consistent() {
    let mut app = App::headless();
    let _main = app.create_form::<Form>();
    let f = app.create_form::<Form>().id();
    app.get_mut::<Form>(f)
        .unwrap()
        .on_click
        .set(move |app, _s, _| {
            app.hide_form(f);
        });
    app.show_form(f);
    app.dispatch(f, Message::Click);
    app.pump(1);
    assert!(!app.is_showing(f));
    assert_ne!(app.screen.active_form(), Some(f));
}

// Ticket CCLCORE-04.
#[test]
fn terminate_runs_on_destroy_of_every_form() {
    let mut app = App::headless();
    let main = app.create_form::<Form>().id();
    let other = app.create_form::<Form>().id();
    let (a, b) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let (a2, b2) = (a.clone(), b.clone());
    app.get_mut::<Form>(main)
        .unwrap()
        .on_destroy
        .set(move |_, _, _| a2.set(true));
    app.get_mut::<Form>(other)
        .unwrap()
        .on_destroy
        .set(move |_, _, _| b2.set(true));
    app.sender().queue(|app| app.terminate());
    app.run();
    assert!(a.get() && b.get(), "OnDestroy of both forms ran");
    assert!(!app.exists(main) && !app.exists(other));
    app.shutdown(); // idempotent
}

// Ticket CCLCORE-05.
#[test]
fn yield_now_gives_queued_work_a_turn() {
    let mut app = App::headless();
    let count = Rc::new(Cell::new(0u32));
    let c = count.clone();
    app.spawn_local(async move {
        for _ in 0..1000 {
            c.set(c.get() + 1);
            ccl::asyncui::yield_now().await;
        }
    });
    app.process_messages();
    assert!(
        count.get() <= 2,
        "one round runs the queued jobs only: {}",
        count.get()
    );
    for _ in 0..3000 {
        if count.get() == 1000 {
            break;
        }
        app.process_messages();
    }
    assert_eq!(count.get(), 1000);
}

fn modal_calls(app: &mut App) -> Vec<String> {
    app.widgetset_as::<NoGui>().unwrap().modal_calls.clone()
}

// Ticket CCLCORE-06.
#[test]
fn a_modal_form_released_inside_its_loop_ends_the_modal() {
    let mut app = App::headless();
    let _main = app.create_form::<Form>();
    let dlg = app.create_form::<Form>().id();
    app.sender().queue(move |app| app.release(dlg));
    let r = app.show_modal(dlg);
    assert_eq!(r, ModalResult::Cancel);
    let calls = modal_calls(&mut app);
    assert!(calls.iter().any(|c| c.starts_with("end ")), "{calls:?}");
}

// Ticket CCLCORE-07.
#[test]
fn a_modal_form_has_a_window_when_begin_modal_runs() {
    let mut app = App::headless();
    let _main = app.create_form::<Form>();
    let dlg = app.create_form::<Form>().id();
    app.sender().queue(move |app| {
        app.close_form(dlg);
    });
    app.show_modal(dlg);
    let calls = modal_calls(&mut app);
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("begin ") && c.ends_with("window=true")),
        "{calls:?}"
    );
}

// Ticket CCLCORE-08.
#[test]
fn a_failed_rfm_load_leaves_no_forms_behind() {
    let mut app = App::headless();
    let before = app.top_level_forms().len();
    let r = ccl::rfm::load(
        &mut app,
        "object F: Form\n  object B: Button\n  end\n  object X: NoSuchClass\n  end\nend\n",
    );
    assert!(r.is_err());
    assert_eq!(app.top_level_forms().len(), before);
    assert!(app.main_form().is_none());
    assert!(!app.terminated());
}

// Ticket CCLCORE-09.
#[test]
fn a_panic_in_on_destroy_still_frees_the_form() {
    let mut app = App::headless();
    let _main = app.create_form::<Form>();
    let f = app.create_form::<Form>().id();
    app.get_mut::<Form>(f)
        .unwrap()
        .on_destroy
        .set(|_, _, _| panic!("boom in OnDestroy"));
    let r = std::panic::catch_unwind(AssertUnwindSafe(|| app.destroy(f)));
    assert!(r.is_err());
    assert!(!app.exists(f));
}

// Ticket CCLCORE-10.
#[test]
fn a_recovered_panic_shows_one_error_box_and_repeats_are_suppressed() {
    let mut ws = NoGui::default();
    ws.attended = true;
    let mut app = App::new(Box::new(ws));
    app.sender().queue(|_| panic!("boom in a job"));
    app.sender().queue(|app| app.terminate());
    app.run_loop();
    let prompts = app.widgetset_as::<NoGui>().unwrap().prompts.clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(prompts[0].contains("boom in a job"), "{prompts:?}");
    // The same message again within the limit is not shown again.
    app.handle_exception("Internal error (recovered): boom in a job");
    app.handle_exception("another one");
    let prompts = app.widgetset_as::<NoGui>().unwrap().prompts.clone();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
}

// Ticket CCLCORE-10.
#[test]
fn unattended_exceptions_show_no_error_box() {
    let mut app = App::headless();
    app.handle_exception("quiet");
    assert!(app.widgetset_as::<NoGui>().unwrap().prompts.is_empty());
}

// Ticket CCLCORE-12.
#[test]
fn dpi_change_handlers_belong_to_their_own_app() {
    let mut a = App::headless();
    let mut b = App::headless();
    let fa = a.create_form::<Form>().id();
    let fb = b.create_form::<Form>().id();
    assert_eq!(fa, fb, "the same id in two apps");
    let n = Rc::new(Cell::new(0));
    let n2 = n.clone();
    a.on_after_monitor_dpi_changed(fa, move |_, _, _| n2.set(n2.get() + 1));
    b.monitor_dpi_changed(fb, 144);
    assert_eq!(n.get(), 0, "app B's change does not run app A's handler");
    a.monitor_dpi_changed(fa, 144);
    assert_eq!(n.get(), 1);
    a.monitor_dpi_changed(fa, 120);
    assert_eq!(n.get(), 2, "the handler survived B's call");
}

#[cfg(target_os = "linux")]
fn thread_count() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Threads:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap()
}

#[cfg(target_os = "linux")]
// Ticket CCLCORE-14.
#[test]
fn many_pending_delays_share_one_timer_thread() {
    let mut app = App::headless();
    let done = Rc::new(Cell::new(0u32));
    let before = thread_count();
    for _ in 0..500 {
        let d = done.clone();
        app.spawn_local(async move {
            ccl::asyncui::delay(Duration::from_millis(20)).await;
            d.set(d.get() + 1);
        });
    }
    let peak = thread_count();
    let start = std::time::Instant::now();
    while done.get() < 500 && start.elapsed() < Duration::from_secs(5) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(done.get(), 500);
    assert!(peak < before + 5, "{before} -> {peak} threads");
}
