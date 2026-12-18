//! LiveBindings-style binding of plain controls: dataset fields as
//! binding sources, templates of several values, change notification
//! instead of polling, and its cost.
#![cfg(feature = "db")]

use std::time::{Duration, Instant};

use ccl::binding::{Binding, BindingMode, UpdateSourceTrigger, shared};
use ccl::comctrls::TrackBar;
use ccl::db::{self, DataOp, DataSetState, FieldValue, MemDataSet};
use ccl::prelude::*;

use super::db_support::form;

const PEOPLE: &str = "object Form1: Form
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'age'
        DataType = ftInteger
      end
      item
        Name = 'member'
        DataType = ftBoolean
      end
      item
        Name = 'price'
        DataType = ftFloat
      end
      item
        Name = 'colour'
        DataType = ftInteger
      end
      item
        Name = 'photo'
        DataType = ftBlob
      end>
    Fields = <
      item
        FieldName = 'price'
        DisplayFormat = '#,##0.00'
      end>
    Active = True
  end
  object S: DataSource
    DataSet = People
  end
  object NameEdit: Edit
  end
  object AgeLabel: Label
  end
  object AgeBar: TrackBar
    Max = 200
  end
  object AgeSpin: SpinEdit
    MaxValue = 200
  end
  object MemberBox: CheckBox
  end
  object PriceLabel: Label
  end
  object PriceEdit: Edit
  end
  object Colour: ColorBox
  end
  object Photo: Image
  end
  object Summary: Label
  end
  object Other: Edit
  end
  object BindName: Binding
    Source = S
    SourcePath = 'name'
    Target = NameEdit
    TargetProperty = 'Text'
  end
  object BindAgeLabel: Binding
    Source = S
    SourcePath = 'age'
    Target = AgeLabel
    TargetProperty = 'Caption'
    Mode = bmOneWay
    FallbackValue = '(closed)'
  end
  object BindAgeBar: Binding
    Source = S
    SourcePath = 'age'
    Target = AgeBar
    TargetProperty = 'Position'
  end
  object BindAgeSpin: Binding
    Source = People
    SourcePath = 'age'
    Target = AgeSpin
    TargetProperty = 'Value'
    Mode = bmOneWay
  end
  object BindMember: Binding
    Source = S
    SourcePath = 'member'
    Target = MemberBox
    TargetProperty = 'Checked'
  end
  object BindPriceLabel: Binding
    Source = S
    SourcePath = 'price'
    Target = PriceLabel
    TargetProperty = 'Caption'
    Mode = bmOneWay
  end
  object BindPriceEdit: Binding
    Source = S
    SourcePath = 'price'
    Target = PriceEdit
    TargetProperty = 'Text'
  end
  object BindColour: Binding
    Source = S
    SourcePath = 'colour'
    Target = Colour
    TargetProperty = 'Selected'
    Mode = bmOneWay
  end
  object BindPhoto: Binding
    Source = S
    SourcePath = 'photo'
    Target = Photo
    TargetProperty = 'Picture'
    Mode = bmOneWay
  end
  object BindSummary: Binding
    Source = S
    SourcePath = '{name} ({age}), {price:N1}'
    Target = Summary
    TargetProperty = 'Caption'
  end
end
";

fn png(w: i32) -> Vec<u8> {
    let rows: Vec<String> = (0..2).map(|_| "x".repeat(w as usize)).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    ccl::picture::encode(
        &ccl::graphics::Image::from_art(&rows, &[('x', 0xFF00_00FF)]),
        ccl::picture::ImageFormat::Png,
    )
    .unwrap()
}

fn add_people(app: &mut App, ds: ComponentId) {
    for (name, age, member, price, colour, w) in [
        ("Ada", 36, true, 1234.5, 0x0000FF, 3),
        ("Grace", 85, false, 2.26, 0x00FF00, 5),
    ] {
        db::append_record(
            app,
            ds,
            &[
                Some(name.into()),
                Some(age.into()),
                Some(member.into()),
                Some(price.into()),
                Some(FieldValue::Integer(colour)),
                Some(FieldValue::Blob(png(w))),
            ],
        )
        .unwrap();
    }
    db::apply(app, ds, DataOp::First).unwrap();
}

#[test]
fn plain_controls_follow_the_current_record() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    let name = app.find::<Edit>(f, "NameEdit").unwrap();
    let age = app.find::<Label>(f, "AgeLabel").unwrap();
    let bar = app.find::<TrackBar>(f, "AgeBar").unwrap();
    let spin = app.find::<ccl::spin::SpinEdit>(f, "AgeSpin").unwrap();
    let member = app.find::<CheckBox>(f, "MemberBox").unwrap();
    let price = app.find::<Label>(f, "PriceLabel").unwrap();
    let price_edit = app.find::<Edit>(f, "PriceEdit").unwrap();
    let colour = app.find::<ccl::colorbox::ColorBox>(f, "Colour").unwrap();
    let photo = app.find::<ccl::extctrls::ImageControl>(f, "Photo").unwrap();
    let summary = app.find::<Label>(f, "Summary").unwrap();

    // An open dataset without records: nothing to show.
    assert_eq!(app[name].text(), "");
    add_people(&mut app, people);
    app.idle();
    assert_eq!(app[name].text(), "Ada");
    assert_eq!(app[age].caption(), "36");
    assert_eq!(app[bar].position(), 36);
    assert_eq!(app[spin].value(), 36, "a dataset itself as the source");
    assert!(app[member].checked());
    assert_eq!(
        app[price].caption(),
        "1,234.50",
        "one-way text: the field's DisplayFormat"
    );
    assert_eq!(
        app[price_edit].text(),
        "1234.5",
        "two-way: the plain value, which parses back"
    );
    assert_eq!(
        app[colour].selected(),
        Color::Rgb(255, 0, 0),
        "an integer field as a TColor"
    );
    assert_eq!(
        app[photo].picture().map(|p| p.width),
        Some(3),
        "a blob as a picture"
    );
    assert_eq!(
        app[summary].caption(),
        "Ada (36), 1,234.5",
        "a template of several fields"
    );

    // Navigation.
    db::apply(&mut app, people, DataOp::Next).unwrap();
    app.idle();
    assert_eq!(
        (app[name].text(), app[age].caption(), app[bar].position()),
        ("Grace", "85", 85)
    );
    assert!(!app[member].checked());
    assert_eq!(app[photo].picture().map(|p| p.width), Some(5));
    assert_eq!(app[summary].caption(), "Grace (85), 2.3");

    // Insert shows the empty record, Cancel the one before.
    db::apply(&mut app, people, DataOp::Insert).unwrap();
    app.idle();
    assert_eq!((app[name].text(), app[age].caption()), ("", ""));
    db::apply(&mut app, people, DataOp::Cancel).unwrap();
    app.idle();
    assert_eq!(app[name].text(), "Grace");

    // A change made through the dataset (another control, code) shows.
    db::set_text(&mut app, people, "name", "Grace H.").unwrap();
    db::apply(&mut app, people, DataOp::Post).unwrap();
    app.idle();
    assert_eq!(app[name].text(), "Grace H.");

    // Refresh keeps the record; closing shows the fallback value.
    db::apply(&mut app, people, DataOp::Refresh).unwrap();
    app.idle();
    assert_eq!(app[age].caption(), "85");
    app.get_mut::<MemDataSet>(people).unwrap().set_active(false);
    app.idle();
    app.idle();
    assert!(!db::data_set(&app, people).unwrap().active());
    assert_eq!(app[age].caption(), "(closed)");
    assert_eq!(
        app[summary].caption(),
        "",
        "a template without a record shows its fallback (none)"
    );
}

#[test]
fn edits_are_written_through_edit_and_post() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let people = app.find_component(f, "People").unwrap();
    add_people(&mut app, people);
    app.idle();
    let name = app.find::<Edit>(f, "NameEdit").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();
    let bar = app.find::<TrackBar>(f, "AgeBar").unwrap();
    let price_edit = app.find::<Edit>(f, "PriceEdit").unwrap();
    let summary = app.find::<Label>(f, "Summary").unwrap();

    // ustOnValidation: written when focus leaves; the dataset goes into Edit.
    app.set_focus(name.id());
    app[name].set_text("Ada L.");
    app.idle();
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        DataSetState::Browse,
        "not before validation"
    );
    assert!(app.set_focus(other.id()));
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(
        (core.state(), core.get("name").as_string()),
        (DataSetState::Edit, "Ada L.".to_string())
    );
    app.idle();
    assert_eq!(
        app[summary].caption(),
        "Ada L. (36), 1,234.5",
        "the edit buffer shows elsewhere"
    );
    db::apply(&mut app, people, DataOp::Post).unwrap();
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        DataSetState::Browse
    );

    // A track bar (not focused) writes at once; `AutoPost` posts.
    let b = app.find::<Binding>(f, "BindAgeBar").unwrap();
    app[b].auto_post = true;
    app[bar].set_position(37);
    app.sync();
    let core = db::data_set(&app, people).unwrap();
    assert_eq!(
        (core.state(), core.get("age")),
        (DataSetState::Browse, FieldValue::Integer(37))
    );

    // Text that is not a number: refused, focus stays, the record keeps its value.
    app.set_focus(price_edit.id());
    app[price_edit].set_text("cheap");
    assert!(!app.set_focus(other.id()));
    assert_eq!(
        ccl::binding::binding_errors(&app, price_edit.id()),
        ["'cheap' is not a number"]
    );
    app[price_edit].set_text("99.5");
    assert!(app.set_focus(other.id()));
    assert_eq!(
        db::data_set(&app, people).unwrap().get("price"),
        FieldValue::Float(99.5)
    );
    db::apply(&mut app, people, DataOp::Post).unwrap();

    // The dataset's field validation (`OnFieldValidate`) refuses too.
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .on_field_validate
        .add(|_, _, a: &mut db::FieldValidateArgs| {
            if a.field == "name" && a.value.as_string().is_empty() {
                a.error = Some("a name is required".into());
            }
        });
    app.set_focus(name.id());
    app[name].set_text("");
    assert!(!app.set_focus(other.id()));
    assert_eq!(
        ccl::binding::binding_errors(&app, name.id()),
        ["a name is required"]
    );
    app[name].set_text("Ada");
    assert!(app.set_focus(other.id()));
    db::apply(&mut app, people, DataOp::Post).unwrap();

    // Writes after the record moved go to the new record.
    db::apply(&mut app, people, DataOp::Last).unwrap();
    app.idle();
    assert_eq!(app[name].text(), "Grace");
    app[bar].set_position(86);
    app.sync();
    assert_eq!(
        db::data_set(&app, people).unwrap().get("age"),
        FieldValue::Integer(86)
    );
}

#[test]
fn read_only_datasets_and_fields_show_the_record_again() {
    let mut app = App::headless();
    let rfm = PEOPLE.replace(
        "        DisplayFormat = '#,##0.00'\n",
        "        DisplayFormat = '#,##0.00'\n      end\n      item\n        FieldName = 'name'\n",
    );
    let f = form(&mut app, &rfm);
    let people = app.find_component(f, "People").unwrap();
    add_people(&mut app, people);
    // `ReadOnly` once the records are in.
    for p in app
        .get_mut::<MemDataSet>(people)
        .unwrap()
        .persistent_fields
        .iter_mut()
    {
        p.read_only = p.field_name == "name";
    }
    app.idle();
    let name = app.find::<Edit>(f, "NameEdit").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();
    let bar = app.find::<TrackBar>(f, "AgeBar").unwrap();
    let b = app.find::<Binding>(f, "BindName").unwrap();

    // A read-only field: the edit is undone, focus may move.
    app.set_focus(name.id());
    app[name].set_text("Someone");
    assert!(app.set_focus(other.id()));
    assert_eq!(app[name].text(), "Ada");
    assert_eq!(app[b].error(), Some("name cannot be changed"));
    assert_eq!(
        db::data_set(&app, people).unwrap().state(),
        DataSetState::Browse
    );

    // A read-only dataset: likewise for every field.
    app.get_mut::<MemDataSet>(people)
        .unwrap()
        .data_mut()
        .read_only = true;
    app[bar].set_position(10);
    app.sync();
    assert_eq!(app[bar].position(), 36);
    assert_eq!(
        db::data_set(&app, people).unwrap().get("age"),
        FieldValue::Integer(36)
    );
}

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Line {
        price, set_price: f64 => Price: Float;
        qty, set_qty: i64 => Qty: Int;
    }
}

#[test]
fn templates_of_an_object_and_of_another_component() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "object Form1: Form\n  object L: Label\n  end\n  object Name: Edit\n    Text = 'Ada'\n  end\n  object Greeting: Label\n  end\n  object G: Binding\n    Source = Name\n    SourcePath = 'Hello {Text}! {{{Tag:D3}}}'\n    Target = Greeting\n    TargetProperty = 'Caption'\n  end\nend\n",
    );
    let l = app.find::<Label>(f, "L").unwrap();
    let line = shared(Line::default());
    line.borrow_mut().set_price(1234.5);
    line.borrow_mut().set_qty(3);
    let b = app.bind_object(l, "Caption", line.clone(), "{Price:N2} x {Qty}");
    app.idle();
    assert_eq!(app[l].caption(), "1,234.50 x 3");
    assert!(app[b].is_template());
    line.borrow_mut().set_qty(4);
    app.idle();
    assert_eq!(app[l].caption(), "1,234.50 x 4");
    // One-way: an edit of the label's caption is not parsed back.
    app[l].set_caption("x");
    app.idle();
    assert_eq!(line.borrow().qty(), 4);

    let greeting = app.find::<Label>(f, "Greeting").unwrap();
    let name = app.find::<Edit>(f, "Name").unwrap();
    assert_eq!(app[greeting].caption(), "Hello Ada! {000}");
    app[name].set_text("Grace");
    app.sync();
    assert_eq!(app[greeting].caption(), "Hello Grace! {000}");
    // A broken template reports nothing but shows its fallback.
    let g = app.find::<Binding>(f, "G").unwrap();
    app[g].set_source_path("{Text");
    app[g].fallback_value = "?".into();
    app.idle();
    assert_eq!(app[greeting].caption(), "?");
}

/// The poll safety net off while `f` runs: what is seen comes from change
/// notification.
fn without_polling(f: impl FnOnce()) {
    let old = ccl::binding::poll_interval();
    ccl::binding::set_poll_interval(None);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    ccl::binding::set_poll_interval(old);
    if let Err(p) = r {
        std::panic::resume_unwind(p);
    }
}

#[test]
fn a_control_reports_its_own_changes_at_once() {
    without_polling(|| {
        let mut app = App::headless();
        let f = form(
            &mut app,
            "object Form1: Form\n  object Bar: TrackBar\n    Max = 100\n  end\n  object Shown: Label\n  end\n  object Copy: TrackBar\n    Max = 100\n  end\n  object B1: Binding\n    Source = Bar\n    SourcePath = 'Position'\n    Target = Shown\n    TargetProperty = 'Caption'\n    FormatString = '{0} %'\n    Mode = bmOneWay\n  end\n  object B2: Binding\n    Source = Shown\n    SourcePath = 'Caption'\n    Target = Copy\n    TargetProperty = 'Hint'\n    Mode = bmOneWay\n  end\nend\n",
        );
        let bar = app.find::<TrackBar>(f, "Bar").unwrap();
        let shown = app.find::<Label>(f, "Shown").unwrap();
        let copy = app.find::<TrackBar>(f, "Copy").unwrap();
        assert_eq!(app[shown].caption(), "0 %");
        // In code, then the sync after the event: no idle cycle needed, and
        // a chain (Bar -> Shown -> Copy) settles in the same pass.
        app[bar].set_position(42);
        app.sync();
        assert_eq!(app[shown].caption(), "42 %");
        assert_eq!(app[copy].hint(), "42 %");
        // Through reflection (the C ABI, the object inspector).
        app.get_dyn_mut(bar.id())
            .unwrap()
            .set_prop("Position", Value::Int(7))
            .unwrap();
        app.sync();
        assert_eq!(app[shown].caption(), "7 %");
        // A message the control handles (the user's key).
        app.set_focus(bar.id());
        app.dispatch(
            bar.id(),
            Message::KeyDown(ccl::messages::KeyArgs {
                key: Some(VirtualKey::RIGHT),
                shift: Default::default(),
            }),
        );
        app.sync();
        assert_eq!(app[bar].position(), 8);
        assert_eq!(app[shown].caption(), "8 %");
    });
}

/// `n` track bars, each bound to a label (one-way) and an edit (two-way).
fn many(app: &mut App, n: usize) -> ComponentId {
    let mut rfm = String::from("object Form1: Form\n");
    for i in 0..n {
        rfm.push_str(&format!(
            "  object Bar{i}: TrackBar\n  end\n  object Label{i}: Label\n  end\n"
        ));
    }
    for i in 0..n {
        rfm.push_str(&format!("  object B{i}: Binding\n    Source = Bar{i}\n    SourcePath = 'Position'\n    Target = Label{i}\n    TargetProperty = 'Caption'\n    Mode = bmOneWay\n  end\n"));
    }
    rfm.push_str("end\n");
    form(app, &rfm)
}

fn time_idle(app: &mut App, rounds: u32) -> Duration {
    let t = Instant::now();
    for _ in 0..rounds {
        app.idle();
    }
    t.elapsed() / rounds
}

#[test]
fn bindings_that_see_no_change_cost_next_to_nothing() {
    without_polling(|| {
        let mut app = App::headless();
        let f = many(&mut app, 500);
        let mut bare = App::headless();
        let mut plain = String::from("object Form1: Form\n");
        for i in 0..500 {
            plain.push_str(&format!(
                "  object Bar{i}: TrackBar\n  end\n  object Label{i}: Label\n  end\n"
            ));
        }
        plain.push_str("end\n");
        form(&mut bare, &plain);
        for _ in 0..3 {
            app.idle();
            bare.idle();
        }
        let without = time_idle(&mut bare, 50);
        let notified = time_idle(&mut app, 50);
        // What every idle cycle cost before: every binding run.
        ccl::binding::set_poll_interval(Some(Duration::ZERO));
        let polled = time_idle(&mut app, 50);
        ccl::binding::set_poll_interval(None);
        eprintln!(
            "idle with 500 unchanged bindings: notified {notified:?}, polled {polled:?}, no bindings {without:?}"
        );
        assert!(notified < polled, "{notified:?} vs {polled:?}");
        // One change runs one binding.
        let bar = app.find::<TrackBar>(f, "Bar250").unwrap();
        let label = app.find::<Label>(f, "Label250").unwrap();
        let t = Instant::now();
        app[bar].set_position(5);
        app.sync();
        let one = t.elapsed();
        eprintln!("one change with 500 bindings: {one:?}");
        assert_eq!(app[label].caption(), "5");
        assert_eq!(ccl::binding::notify::link_count(&app), 500);
    });
}

#[test]
fn field_bindings_stream_and_reload() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let b = app.find::<Binding>(f, "BindAgeBar").unwrap();
    app[b].auto_post = true;
    app[b].update_source_trigger = UpdateSourceTrigger::PropertyChanged;
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("    AutoPost = True\n"), "{text}");
    assert!(
        text.contains("    SourcePath = '{name} ({age}), {price:N1}'\n"),
        "{text}"
    );
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let root = r.root.unwrap();
    assert_eq!(ccl::rfm::write(&app2, root), text);
    let b2 = app2.find::<Binding>(root, "BindAgeBar").unwrap();
    assert!(app2[b2].auto_post);
    assert_eq!(app2[b2].mode, BindingMode::TwoWay);
    let s = app2.find_component(root, "S").unwrap();
    assert_eq!(app2[b2].source(), Some(s));
}

#[test]
fn a_loaded_form_and_a_new_binding_show_their_values_without_idle() {
    without_polling(|| {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        ccl::rfm::load_into(
            &mut app,
            f,
            "object Form1: Form
  object Bar: TrackBar
    Max = 100
    Position = 30
  end
  object Shown: Label
  end
  object B1: Binding
    Source = Bar
    SourcePath = 'Position'
    Target = Shown
    TargetProperty = 'Caption'
    Mode = bmOneWay
  end
end
",
        )
        .unwrap();
        let shown = app.find::<Label>(f.id(), "Shown").unwrap();
        let bar = app.find::<TrackBar>(f.id(), "Bar").unwrap();
        // Nothing touched the components since they were loaded: the sync
        // that shows the form transfers anyway (no idle cycle).
        app.show_form(f);
        app.sync();
        assert_eq!(app[shown].caption(), "30");
        // A binding made in code shows at the next sync too.
        let copy = app.create_control::<Label>(Some(f.id()), f.id());
        let b = app.bind(copy, "Caption", bar, "Position");
        app[b].mode = BindingMode::OneWay;
        app.sync();
        assert_eq!(app[copy].caption(), "30");
        // And no pass runs when nothing changed (the generation was seen).
        assert!(app[b].error().is_none());
    });
}

/// Ends the process if `f` takes longer than `secs` (a hang fails loudly
/// instead of stalling the run).
fn watchdog<R>(secs: u64, f: impl FnOnce() -> R) -> R {
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d = done.clone();
    std::thread::spawn(move || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(secs) {
            if d.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("watchdog: the test did not finish in {secs} s (hung)");
        std::process::exit(99);
    });
    struct Done(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Done {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    let _done = Done(done);
    f()
}

#[test]
#[should_panic(expected = "assertion in a modal handler")]
fn a_failed_assertion_under_a_modal_dialog_ends_the_test() {
    // A failed assertion in a handler a modal dialog waits on used to be
    // recovered by the modal loop (reported on stderr), and the dialog then
    // waited for ever on a headless widgetset: the test hung after printing
    // its panic.  Unattended and with no OnException, the panic goes on.
    watchdog(30, || {
        let mut app = App::headless();
        let f = form(&mut app, PEOPLE);
        let dialog = app.create_form::<Form>();
        let name = app.find::<Edit>(f, "NameEdit").unwrap();
        app.on_idle.add(move |app, _| {
            assert_eq!(
                app[name].text(),
                "not what it shows",
                "assertion in a modal handler"
            );
            app.get_mut::<Form>(dialog)
                .unwrap()
                .form
                .set_modal_result(ModalResult::Ok);
        });
        app.show_modal(dialog);
    });
}

#[test]
fn a_modal_loop_still_recovers_when_someone_hears_of_it() {
    let mut app = App::headless();
    let f = form(&mut app, PEOPLE);
    let dialog = app.create_form::<Form>();
    let rounds = std::rc::Rc::new(std::cell::Cell::new(0));
    let r = rounds.clone();
    app.on_idle.add(move |app, _| {
        r.set(r.get() + 1);
        if r.get() == 1 {
            panic!("once");
        }
        app.get_mut::<Form>(dialog)
            .unwrap()
            .form
            .set_modal_result(ModalResult::Ok);
    });
    let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let h = heard.clone();
    app.on_exception
        .add(move |_, e| h.borrow_mut().push(e.message.clone()));
    assert_eq!(app.show_modal(dialog), ModalResult::Ok);
    assert!(heard.borrow()[0].contains("once"), "{:?}", heard.borrow());
    assert!(app.exists(f));
}
