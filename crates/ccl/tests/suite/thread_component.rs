//! The thread component synchronizes its results back to the UI thread.

use ccl::extra::*;
use ccl::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn thread_component_synchronizes_back_to_the_ui() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let label = app.create_control::<Label>(Some(f.id()), f.id());
    let worker = app.create::<ThreadComponent>(Some(f.id()));
    let events = Rc::new(RefCell::new(Vec::new()));
    {
        let w = app.get_mut::<ThreadComponent>(worker).unwrap();
        let e = events.clone();
        w.on_begin
            .set(move |_, _, a| e.borrow_mut().push(format!("begin {}", a.thread_id)));
        let e = events.clone();
        w.on_finish
            .set(move |_, _, a| e.borrow_mut().push(format!("finish {}", a.thread_id)));
        let e = events.clone();
        w.on_finish_all
            .set(move |_, _, _| e.borrow_mut().push("all".into()));
        let e = events.clone();
        w.on_exception
            .set(move |_, _, a| e.borrow_mut().push(format!("error {}", a.message)));
    }
    let id = app
        .with_taken_as::<ThreadComponent, _>(worker, |app, w| {
            w.execute(app, move |ctx| {
                for i in 0..3 {
                    if ctx.is_terminated() {
                        return Err("canceled".into());
                    }
                    ctx.queue(move |app| {
                        app.get_mut::<Label>(label)
                            .unwrap()
                            .set_caption(format!("step {i}"))
                    });
                }
                let n = ctx
                    .synchronize(move |app| app.get::<Label>(label).unwrap().caption().len())
                    .unwrap_or(0);
                if n == 6 {
                    Ok(())
                } else {
                    Err(format!("unexpected {n}"))
                }
            })
        })
        .unwrap();
    assert_eq!(id, Some(1));
    assert!(
        app.get::<ThreadComponent>(worker)
            .unwrap()
            .one_thread_is_running()
    );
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
    assert_eq!(app.get::<Label>(label).unwrap().caption(), "step 2");
    assert_eq!(*events.borrow(), vec!["begin 1", "finish 1", "all"]);
}
