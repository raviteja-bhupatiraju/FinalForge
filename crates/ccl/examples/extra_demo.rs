//! Extra components: validators, app storage + form storage, a worker
//! thread reporting into a progress bar, and a timer.
//!
//!   cargo run --example extra_demo -- "click Validate" "type 42" "click Validate" "click Start" "wait 400" quit

use std::time::Duration;

use ccl::extra::*;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ws = if args.is_empty() {
        TextWidgetset::new()
    } else {
        TextWidgetset::scripted(args)
    };
    let mut app = App::new(Box::new(ws));

    let form = app.create_form::<Form>();
    {
        let f = app.form_mut(form).unwrap();
        f.form_mut().ctl.base.set_name("Demo");
        f.set_caption("Extra components");
        f.ctl_mut().set_size(56 * 8, 12 * 16);
    }
    let mk_label = |app: &mut App, name: &str, text: &str, x: i32, y: i32| {
        let l = app.create_named::<Label>(Some(form.id()), name);
        app.set_parent(l.id(), Some(form.id()));
        app.get_mut::<Label>(l).unwrap().set_caption(text);
        app.control_mut(l).unwrap().ctl_mut().set_position(x, y);
        l
    };
    mk_label(&mut app, "AgeLabel", "Age (18..120):", 8, 32);
    let age = app.create_named::<Edit>(Some(form.id()), "Age");
    app.set_parent(age.id(), Some(form.id()));
    app.control_mut(age)
        .unwrap()
        .ctl_mut()
        .set_bounds(128, 32, 80, 16);
    let validate = app.create_named::<Button>(Some(form.id()), "Validate");
    app.set_parent(validate.id(), Some(form.id()));
    app.get_mut::<Button>(validate)
        .unwrap()
        .set_caption("Validate");
    app.control_mut(validate)
        .unwrap()
        .ctl_mut()
        .set_bounds(224, 16, 96, 48);
    let status = mk_label(&mut app, "Status", "Enter an age and validate.", 8, 80);
    let bar = app.create_named::<ProgressBar>(Some(form.id()), "Bar");
    app.set_parent(bar.id(), Some(form.id()));
    app.control_mut(bar)
        .unwrap()
        .ctl_mut()
        .set_bounds(8, 112, 320, 16);
    let start = app.create_named::<Button>(Some(form.id()), "Start");
    app.set_parent(start.id(), Some(form.id()));
    app.get_mut::<Button>(start)
        .unwrap()
        .set_caption("Start work");
    app.control_mut(start)
        .unwrap()
        .ctl_mut()
        .set_bounds(336, 96, 96, 48);
    let clock = mk_label(&mut app, "Clock", "", 8, 160);

    // --- validators ---------------------------------------------------------
    let summary = app.create::<ValidationSummary>(Some(form.id()));
    let validators = app.create::<Validators>(Some(form.id()));
    app.get_mut::<Validators>(validators)
        .unwrap()
        .set_validation_summary(Some(summary.id()));
    let required = app.create::<RequiredFieldValidator>(Some(form.id()));
    {
        let v = app.get_mut::<RequiredFieldValidator>(required).unwrap();
        v.set_control_to_validate(Some(age.id()));
        v.set_error_message("age is required");
    }
    let range = app.create::<RangeValidator>(Some(form.id()));
    {
        let v = app.get_mut::<RangeValidator>(range).unwrap();
        v.set_control_to_validate(Some(age.id()));
        v.set_minimum_value(Value::Int(18));
        v.set_maximum_value(Value::Int(120));
        v.set_error_message("age must be between 18 and 120");
    }
    for v in [required.id(), range.id()] {
        app.with_taken_as::<Validators, _>(validators, |app, l| l.insert(app, v));
    }
    app.get_mut::<Button>(validate)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            let ok = app
                .with_taken_as::<Validators, _>(validators, |app, l| l.validate(app, None))
                .unwrap_or(false);
            let text = if ok {
                "Valid!".to_string()
            } else {
                app.get::<ValidationSummary>(summary)
                    .unwrap()
                    .summaries()
                    .to_vec()
                    .join("; ")
            };
            app.get_mut::<Label>(status).unwrap().set_caption(text);
        });

    // --- app storage + form storage ------------------------------------------
    let ini = std::env::temp_dir().join("ccl-extra-demo.ini");
    let storage = app.create::<AppStorage>(Some(form.id()));
    app.get_mut::<AppStorage>(storage)
        .unwrap()
        .set_backend(Box::new(IniStorage::open(&ini).expect("ini")));
    let fs = app.create::<FormStorage>(Some(form.id()));
    {
        let s = app.get_mut::<FormStorage>(fs).unwrap();
        s.set_app_storage(Some(storage.id()));
        s.stored_props_mut().add("Age.Text"); // remembered between runs, see the .ini
    }
    println!("settings file: {}", ini.display());

    // --- worker thread -------------------------------------------------------
    let worker = app.create::<ThreadComponent>(Some(form.id()));
    {
        let w = app.get_mut::<ThreadComponent>(worker).unwrap();
        w.set_exclusive(true);
        w.on_finish.set(move |app, _, _| {
            app.get_mut::<Label>(status)
                .unwrap()
                .set_caption("Work finished.")
        });
    }
    app.get_mut::<Button>(start)
        .unwrap()
        .on_click
        .set(move |app, _, _| {
            app.with_taken_as::<ThreadComponent, _>(worker, |app, w| {
                w.execute(app, move |ctx| {
                    for i in 1..=10 {
                        if ctx.is_terminated() {
                            return Err("canceled".into());
                        }
                        std::thread::sleep(Duration::from_millis(30));
                        ctx.queue(move |app| {
                            app.get_mut::<ProgressBar>(bar)
                                .unwrap()
                                .set_position(i * 10)
                        });
                    }
                    Ok(())
                })
            });
        });

    // --- timer -----------------------------------------------------------------
    let timer = app.create::<Timer>(Some(form.id()));
    {
        let t = app.get_mut::<Timer>(timer).unwrap();
        t.set_interval(500);
        let started = std::time::Instant::now();
        t.on_timer.set(move |app, _, _| {
            app.get_mut::<Label>(clock)
                .unwrap()
                .set_caption(format!("uptime: {:.1}s", started.elapsed().as_secs_f32()));
        });
    }

    app.run();
}
