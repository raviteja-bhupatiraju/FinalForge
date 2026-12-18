//! SpinEdit and FloatSpinEdit: streaming, clamping and saturating steps.

use ccl::prelude::*;
use ccl::spin::{FloatSpinEdit, SpinEdit};

#[test]
fn spin_edit_value_survives_rfm_round_trip() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let s = app.create_control::<SpinEdit>(Some(f.id()), f.id());
    app.get_dyn_mut(s.id())
        .unwrap()
        .set_prop("Name", Value::Str("S".into()))
        .ok();
    app.get_mut::<SpinEdit>(s).unwrap().set_max_value(1000);
    app.get_mut::<SpinEdit>(s).unwrap().set_value(500);
    let text = ccl::rfm::write(&app, f);
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let f2 = r.root.unwrap();
    let s2 = app2.find::<SpinEdit>(f2, "S").unwrap();
    assert_eq!(app2.get::<SpinEdit>(s2).unwrap().value(), 500);
}

#[test]
fn spin_edit_still_clamps_after_load() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  object S: SpinEdit\n    Value = 500\n  end\n  object T: FloatSpinEdit\n    Value = 250.5\n    MaxValue = 1000\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let s = app.find::<SpinEdit>(f.id(), "S").unwrap();
    assert_eq!(app.get::<SpinEdit>(s).unwrap().value(), 100);
    let t = app.find::<FloatSpinEdit>(f.id(), "T").unwrap();
    assert_eq!(app.get::<FloatSpinEdit>(t).unwrap().value(), 250.5);
    app.get_mut::<SpinEdit>(s).unwrap().set_value(-5);
    assert_eq!(app.get::<SpinEdit>(s).unwrap().value(), 0);
}

#[test]
fn spin_edit_step_saturates() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let s = app.create_control::<SpinEdit>(Some(f.id()), f.id());
    {
        let sp = app.get_mut::<SpinEdit>(s).unwrap();
        sp.set_min_value(0);
        sp.set_max_value(0); // no limits
        sp.set_value(i64::MAX);
    }
    app.show_form(f);
    let edit = app.control(s.id()).unwrap().ctl().children()[0];
    app.set_focus(edit);
    app.key_down(VirtualKey::UP, ShiftState::empty());
    app.process_messages();
    assert_eq!(app.get::<SpinEdit>(s).unwrap().value(), i64::MAX);
}
