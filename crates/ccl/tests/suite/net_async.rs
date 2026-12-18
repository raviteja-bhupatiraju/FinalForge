//! N6: `Progress<T>` for `ProgressDialog` and `ThreadComponent`, awaiting a
//! `ThreadComponent` job, task bar progress mirroring and the Linux
//! launcher's desktop id.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::extra::ThreadComponent;
use ccl::extra::progressdlg::{ProgressDialog, ProgressReport};
use ccl::prelude::*;

fn pump_until(app: &mut App, mut done: impl FnMut(&mut App) -> bool) {
    let t0 = Instant::now();
    while !done(app) && t0.elapsed() < Duration::from_secs(10) {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(done(app), "timed out");
}

#[test]
fn progress_dialog_takes_typed_reports_from_worker_threads() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let dlg = app.create::<ProgressDialog>(Some(form.id()));
    app.with_taken_as::<ProgressDialog, _>(dlg.id(), |app, d| d.show(app));
    assert!(app[dlg].visible());

    // Positions with texts.
    let p = app[dlg].progress::<(i32, String)>(&app);
    let worker = std::thread::spawn(move || {
        for i in 0..=40 {
            p.report((i, format!("item {i}")));
        }
    });
    worker.join().unwrap();
    pump_until(&mut app, |app| app[dlg].position == 40);
    assert_eq!(app[dlg].text, "item 40", "the latest report wins");

    // Fractions of Min..Max, and a new Max.
    let f = app[dlg].progress::<f64>(&app);
    f.report(0.5);
    app.pump(1);
    assert_eq!(app[dlg].position, 50);
    let r = app[dlg].progress::<ProgressReport>(&app);
    r.report(ProgressReport {
        max: Some(200),
        fraction: Some(0.25),
        ..Default::default()
    });
    app.pump(1);
    assert_eq!((app[dlg].max, app[dlg].position), (200, 50));
    app.with_taken_as::<ProgressDialog, _>(dlg.id(), |app, d| d.hide(app));
    assert!(!app[dlg].visible());
}

#[test]
fn progress_dialog_taskbar_property_streams() {
    let mut app = App::headless();
    let text = "object Form1: Form\n  object ProgressDialog1: ProgressDialog\n    TaskbarProgress = True\n  end\nend\n";
    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let out = ccl::rfm::write(&app, form.id());
    assert!(out.contains("TaskbarProgress = True"), "{out}");
    let d = app
        .find::<ProgressDialog>(form.id(), "ProgressDialog1")
        .unwrap();
    assert!(app[d].taskbar_progress);
    // Shown and moved with the mirror on: the headless widgetset has no
    // task bar, so this only must not fail.
    app.with_taken_as::<ProgressDialog, _>(d.id(), |app, dlg| {
        dlg.show(app);
        dlg.set_position(app, 30);
        dlg.hide(app);
    });
}

#[test]
fn thread_component_reports_through_a_progress() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let t = app.create::<ThreadComponent>(Some(form.id()));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    let progress = ccl::asyncui::Progress::new(&app, move |_, v: u32| s.borrow_mut().push(v));
    let finished = Rc::new(RefCell::new(false));
    let f = finished.clone();
    app[t]
        .on_finish_all
        .set(move |_, _, _| *f.borrow_mut() = true);
    let id = app.with_taken_as::<ThreadComponent, _>(t.id(), |app, th| {
        th.execute_with_progress(app, progress, |_ctx, p| {
            for i in 1..=500u32 {
                p.report(i);
            }
            Ok(())
        })
    });
    assert!(id.flatten().is_some());
    pump_until(&mut app, |_| *finished.borrow());
    app.pump(1);
    assert_eq!(seen.borrow().last(), Some(&500));
    assert!(
        seen.borrow().len() < 500,
        "coalesced: {}",
        seen.borrow().len()
    );
}

#[test]
fn thread_component_job_is_awaited_on_the_ui_thread() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let t = app.create::<ThreadComponent>(Some(form.id()));
    app[t].set_exclusive(true);
    let out = Rc::new(RefCell::new(Vec::<String>::new()));
    let o = out.clone();
    let task = app.spawn_local(async move {
        let job = ccl::asyncui::with_app(|app| {
            app.with_taken_as::<ThreadComponent, _>(t.id(), |app, th| {
                th.execute_async(app, |_| {
                    std::thread::sleep(Duration::from_millis(20));
                    Ok(())
                })
            })
        })
        .flatten()
        .expect("started");
        // Exclusive: a second one is refused while the first runs.
        let refused = ccl::asyncui::with_app(|app| {
            app.with_taken_as::<ThreadComponent, _>(t.id(), |app, th| {
                th.execute_async(app, |_| Ok(())).is_none()
            })
        });
        o.borrow_mut()
            .push(format!("refused={}", refused == Some(true)));
        let r = job.await;
        o.borrow_mut().push(format!("first={r:?}"));
        type Job = std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>>>>;
        let start = move || -> Option<Job> {
            ccl::asyncui::with_app(|app| {
                app.with_taken_as::<ThreadComponent, _>(t.id(), |app, th| {
                    th.execute_async(app, |_| Err("disk full".into()))
                        .map(|f| Box::pin(f) as _)
                })
            })
            .flatten()
        };
        // The first job's OnFinish may still be queued: then Exclusive
        // refuses, and a retry after a short delay starts it.
        let failing = match start() {
            Some(f) => f,
            None => {
                ccl::asyncui::delay(Duration::from_millis(5)).await;
                start().expect("started after the first finished")
            }
        };
        let r = failing.await;
        o.borrow_mut().push(format!("second={r:?}"));
    });
    pump_until(&mut app, |_| !ccl::asyncui::is_running(task));
    assert_eq!(
        *out.borrow(),
        ["refused=true", "first=Ok(())", "second=Err(\"disk full\")"]
    );
}

#[test]
fn launcher_desktop_id_appends_desktop_suffix_unless_present() {
    if std::env::var_os("CCL_DESKTOP_ID").is_some() {
        return;
    }
    ccl::taskbar::set_desktop_id("org.example.MyApp");
    assert_eq!(ccl::taskbar::desktop_id(), "org.example.MyApp.desktop");
    ccl::taskbar::set_desktop_id("other.desktop");
    assert_eq!(ccl::taskbar::desktop_id(), "other.desktop");
}

#[test]
fn a_wake_during_the_tasks_own_poll_is_not_lost() {
    // The future wakes itself, then pumps messages inside its poll (as a
    // modal dialog does): the nested poll finds it busy, and it is polled
    // again once this poll returns.
    struct WakeThenPump(u8);
    impl std::future::Future for WakeThenPump {
        type Output = ();
        fn poll(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<()> {
            self.0 += 1;
            if self.0 > 1 {
                return std::task::Poll::Ready(());
            }
            cx.waker().wake_by_ref();
            ccl::asyncui::with_app(|app| app.process_messages());
            std::task::Poll::Pending
        }
    }
    let mut app = App::headless();
    let task = app.spawn_local(WakeThenPump(0));
    pump_until(&mut app, |_| !ccl::asyncui::is_running(task));
}

#[test]
fn cancelling_drops_the_future_outside_the_task_table() {
    struct Probe(
        Rc<RefCell<Option<bool>>>,
        Rc<RefCell<Option<ccl::asyncui::TaskId>>>,
    );
    impl Drop for Probe {
        fn drop(&mut self) {
            if let Some(id) = *self.1.borrow() {
                *self.0.borrow_mut() = Some(ccl::asyncui::is_running(id));
            }
        }
    }
    let mut app = App::headless();
    let seen = Rc::new(RefCell::new(None));
    let id = Rc::new(RefCell::new(None));
    let probe = Probe(seen.clone(), id.clone());
    let task = app.spawn_local(async move {
        let _probe = probe;
        std::future::pending::<()>().await;
    });
    *id.borrow_mut() = Some(task);
    assert!(ccl::asyncui::cancel(task));
    assert_eq!(*seen.borrow(), Some(false));
}

#[test]
fn a_progress_made_inside_a_handler_keeps_its_own_slot() {
    let mut app = App::headless();
    let log = Rc::new(RefCell::new(Vec::new()));
    let inner: Rc<RefCell<Option<ccl::asyncui::Progress<i32>>>> = Rc::new(RefCell::new(None));
    let (l, i) = (log.clone(), inner.clone());
    let outer = ccl::asyncui::Progress::new(&app, move |app: &mut App, v: i32| {
        l.borrow_mut().push(format!("outer {v}"));
        if i.borrow().is_none() {
            let l2 = l.clone();
            *i.borrow_mut() = Some(ccl::asyncui::Progress::new(app, move |_, v: i32| {
                l2.borrow_mut().push(format!("inner {v}"))
            }));
        }
    });
    outer.report(1);
    pump_until(&mut app, |_| !log.borrow().is_empty());
    let p = inner.borrow().clone().unwrap();
    p.report(2);
    outer.report(3);
    pump_until(&mut app, |_| log.borrow().len() == 3);
    let mut got = log.borrow().clone();
    got.sort();
    assert_eq!(got, ["inner 2", "outer 1", "outer 3"]);
}
