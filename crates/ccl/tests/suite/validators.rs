//! Validator components and the error indicator.

use ccl::extra::*;
use ccl::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn validators_read_properties_by_name() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let name = app.create_control::<Edit>(Some(f.id()), f.id());
    let age = app.create_control::<Edit>(Some(f.id()), f.id());
    let again = app.create_control::<Edit>(Some(f.id()), f.id());
    let agree = app.create_control::<CheckBox>(Some(f.id()), f.id());

    let summary = app.create::<ValidationSummary>(Some(f.id()));
    let list = app.create::<Validators>(Some(f.id()));
    app.get_mut::<Validators>(list)
        .unwrap()
        .set_validation_summary(Some(summary.id()));

    let req = app.create::<RequiredFieldValidator>(Some(f.id()));
    {
        let v = app.get_mut::<RequiredFieldValidator>(req).unwrap();
        v.set_control_to_validate(Some(name.id()));
        v.set_error_message("Name is required");
    }
    let range = app.create::<RangeValidator>(Some(f.id()));
    {
        let v = app.get_mut::<RangeValidator>(range).unwrap();
        v.set_control_to_validate(Some(age.id()));
        v.set_prop("MinimumValue", Value::Str("18".into())).unwrap();
        v.set_prop("MaximumValue", Value::Str("120".into()))
            .unwrap();
        v.set_error_message("Age must be 18..120");
    }
    let same = app.create::<ControlsCompareValidator>(Some(f.id()));
    {
        let v = app.get_mut::<ControlsCompareValidator>(same).unwrap();
        v.set_control_to_validate(Some(again.id()));
        v.set_compare_to_control(Some(name.id()));
        v.set_allow_null(false);
        v.set_error_message("Names differ");
    }
    let custom = app.create::<CustomValidator>(Some(f.id()));
    {
        let v = app.get_mut::<CustomValidator>(custom).unwrap();
        v.set_control_to_validate(Some(agree.id()));
        v.set_property_to_validate("Checked");
        v.set_error_message("You must agree");
        v.on_validate
            .set(|_, _, a| a.valid = a.value == Value::Bool(true));
    }
    for v in [req.id(), range.id(), same.id(), custom.id()] {
        app.with_taken_as::<Validators, _>(list, |app, l| l.insert(app, v));
    }

    let failed = Rc::new(RefCell::new(Vec::new()));
    let fl = failed.clone();
    app.get_mut::<Validators>(list)
        .unwrap()
        .on_validate_failed
        .set(move |app, _, a| {
            fl.borrow_mut().push(app.debug_name(a.validator));
        });

    let ok = app
        .with_taken_as::<Validators, _>(list, |app, l| l.validate(app, None))
        .unwrap();
    assert!(!ok);
    assert_eq!(failed.borrow().len(), 4);
    assert_eq!(
        app.get::<ValidationSummary>(summary)
            .unwrap()
            .summaries()
            .to_vec(),
        vec![
            "Name is required",
            "Age must be 18..120",
            "Names differ",
            "You must agree"
        ]
    );

    app.get_mut::<Edit>(name).unwrap().set_text("Ada");
    app.get_mut::<Edit>(again).unwrap().set_text("Ada");
    app.get_mut::<Edit>(age).unwrap().set_text("36");
    app.get_mut::<CheckBox>(agree).unwrap().set_checked(true);
    let ok = app
        .with_taken_as::<Validators, _>(list, |app, l| l.validate(app, None))
        .unwrap();
    assert!(ok);
    assert!(
        app.get::<ValidationSummary>(summary)
            .unwrap()
            .summaries()
            .is_empty()
    );
    assert!(app.get::<RangeValidator>(range).unwrap().valid());

    app.get_mut::<Edit>(age).unwrap().set_text("abc");
    assert!(
        !app.with_taken_as::<Validators, _>(list, |app, l| l.validate(app, None))
            .unwrap()
    );
    // Destroying a control clears references through notification.
    app.destroy(name);
    assert_eq!(
        app.get::<RequiredFieldValidator>(req)
            .unwrap()
            .control_to_validate(),
        None
    );
    assert_eq!(
        app.get::<ControlsCompareValidator>(same)
            .unwrap()
            .compare_to_control(),
        None
    );
}

#[test]
fn validators_from_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = r"object F: Form
  object E: Edit
  end
  object V: Validators
    object R: RequiredFieldValidator
      ControlToValidate = E
      ErrorMessage = 'required'
    end
    object C: CompareValidator
      ControlToValidate = E
      ValueToCompare = 'secret'
      Operator = vcoNotEqual
      ErrorMessage = 'not secret'
    end
  end
end
";
    let report = ccl::rfm::load_into(&mut app, f, src).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let v = app.find::<Validators>(f.id(), "V").unwrap();
    assert_eq!(app.get::<Validators>(v).unwrap().count(), 2);
    let e = app.find::<Edit>(f.id(), "E").unwrap();
    assert!(
        !app.with_taken_as::<Validators, _>(v, |app, l| l.validate(app, None))
            .unwrap()
    );
    app.get_mut::<Edit>(e).unwrap().set_text("secret");
    assert!(
        !app.with_taken_as::<Validators, _>(v, |app, l| l.validate(app, None))
            .unwrap()
    );
    app.get_mut::<Edit>(e).unwrap().set_text("other");
    assert!(
        app.with_taken_as::<Validators, _>(v, |app, l| l.validate(app, None))
            .unwrap()
    );
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("  object V: Validators\n    object R: RequiredFieldValidator\n      ControlToValidate = E\n"), "{text}");
}

#[test]
fn error_indicator_marks_failed_controls() {
    use ccl::extra::{
        ErrorIndicator, ErrorMark, RegularExpressionValidator, RequiredFieldValidator, Validators,
    };
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let name = app.create_control::<Edit>(Some(form.id()), form.id());
    let code = app.create_control::<Edit>(Some(form.id()), form.id());
    app.control_mut(name)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 20);
    let vals = app.create::<Validators>(Some(form.id()));
    let ind = app.create::<ErrorIndicator>(Some(form.id()));
    let req = app.create::<RequiredFieldValidator>(Some(form.id()));
    let rx = app.create::<RegularExpressionValidator>(Some(form.id()));
    {
        let r = app.get_mut::<RequiredFieldValidator>(req).unwrap();
        r.set_control_to_validate(Some(name.id()));
        r.set_property_to_validate("Text");
        r.set_error_message("Name is required");
        let x = app.get_mut::<RegularExpressionValidator>(rx).unwrap();
        x.set_control_to_validate(Some(code.id()));
        x.set_property_to_validate("Text");
        x.set_error_message("Code must look like A123");
        x.set_validation_expression("[a-z][0-9][0-9][0-9]");
    }
    app.with_taken_as::<Validators, _>(vals, |app, v| {
        v.insert(app, req.id());
        v.insert(app, rx.id());
        v.set_error_indicator(Some(ind.id()));
    });
    app.get_mut::<Edit>(code).unwrap().set_text("B777");
    let ok = app
        .with_taken_as::<Validators, _>(vals, |app, v| v.validate(app, None))
        .unwrap();
    assert!(!ok);
    let i = app.get::<ErrorIndicator>(ind).unwrap();
    assert_eq!(i.error(name.id()), "Name is required");
    assert_eq!(i.error(code.id()), "");
    // The icon sits right of the edit with the message as its hint.
    let mark = app.registry.all_of::<ErrorMark>()[0];
    let b = app.control(mark).unwrap().ctl().bounds();
    assert_eq!((b.left, b.top), (110, 12));
    assert_eq!(app.control(mark).unwrap().ctl().hint(), "Name is required");
    // Fixing the input clears the error.
    app.get_mut::<Edit>(name).unwrap().set_text("Ada");
    let ok = app
        .with_taken_as::<Validators, _>(vals, |app, v| v.validate(app, None))
        .unwrap();
    assert!(ok);
    assert_eq!(app.get::<ErrorIndicator>(ind).unwrap().error(name.id()), "");
    assert!(!app.control(mark).unwrap().ctl().visible());
}
