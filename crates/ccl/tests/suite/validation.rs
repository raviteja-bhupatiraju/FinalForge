//! N3 validation completed: `#[validate(..)]` model rules, the rule
//! dialect, `ErrorIndicator` following validation, `ValidationSummaryList`,
//! the class validators of the masked and number edits, `ValidationRules` on
//! a `Binding`, and a refused focus change swallowing the button press.

use std::cell::Cell;
use std::rc::Rc;

use ccl::binding::{Binding, Observable, shared};
use ccl::extra::ErrorIndicator;
use ccl::maskedit::MaskEdit;
use ccl::numberbox::{NumberBox, ValidateEdit};
use ccl::prelude::*;
use ccl::types::{MouseButton, Point, ShiftState};
use ccl::validation::{self, Rule, ValidationSummaryList, parse_rules, regex_match};

ccl::observable! {
    #[derive(Debug, Default)]
    pub struct Signup {
        /// The user's name.
        #[validate(required, length(2, 20))]
        name, set_name: String => Name: Str;
        #[validate(range(18, 120))]
        age, set_age: i64 => Age: Int;
        #[validate(required, email)]
        email, set_email: String => Email: Str;
        #[validate(regex("[A-Z]{2}\\d{3}"))]
        code, set_code: String => Code: Str;
        password, set_password: String => Password: Str;
        #[validate(compare(Password))]
        confirm, set_confirm: String => Confirm: Str;
        plain, set_plain: String => Plain: Str;
    }
}

fn load(app: &mut App, rfm: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(app, f, rfm).unwrap();
    app.show_form(f);
    f.id()
}

#[test]
fn rules_parse_and_check() {
    let r = parse_rules("required; range(0, 120), length(1, 3); regex('a+b'); email; url; compare(Other); min(5); max_length(4)").unwrap();
    assert_eq!(r.len(), 9);
    assert_eq!(r[1], Rule::Range(0.0, 120.0));
    assert!(parse_rules("frobnicate").is_err());
    assert!(parse_rules("regex('(')").is_err());

    assert!(regex_match("[A-Z]{2}\\d{3}", "AB123").unwrap());
    assert!(!regex_match("[A-Z]{2}\\d{3}", "AB12").unwrap());
    assert!(regex_match("^(cat|dog)s?$", "dogs").unwrap());
    assert!(regex_match("a.*z", "abcz").unwrap());
    assert!(!regex_match("a.*z", "abc").unwrap());
    assert!(regex_match("[^0-9]+", "abc").unwrap());
    assert!(regex_match("x{2,}", "xxxx").unwrap());
    assert!(!regex_match("x{2,3}", "xxxx").unwrap());
    assert!(regex_match("(a|ab)(c|bcd)d?", "abcd").unwrap());
    assert!(regex_match("(a*)*b", "aaab").unwrap());
    assert!(regex_match("a|", "").unwrap());
    // A long text (no stack overflow) and nested quantifiers (no
    // exponential backtracking).
    let long = "w".repeat(200_000);
    assert!(regex_match("\\w+", &long).unwrap());
    assert!(!regex_match("(\\w+\\s?)+!", &"word ".repeat(2_000)).unwrap());
    assert!(
        regex_match("a{1,20000}", "a").is_err(),
        "a pattern too large is refused"
    );
    assert!(
        regex_match("a(){999999999999}", "a").is_err(),
        "an empty group repeated is refused, not compiled for ever"
    );

    let v = |s: &str| Value::Str(s.into());
    let email = Rule::Email;
    assert!(email.check("Email", None, &v("ada@example.org")).is_ok());
    assert!(email.check("Email", None, &v("ada@example")).is_err());
    assert!(
        email.check("Email", None, &v("")).is_ok(),
        "only Required rejects empty values"
    );
    assert!(
        Rule::Url
            .check("Site", None, &v("https://example.org/a?b"))
            .is_ok()
    );
    assert!(Rule::Url.check("Site", None, &v("example.org")).is_err());
    assert_eq!(
        Rule::Required.check("Name", None, &v("  ")).unwrap_err(),
        "Name is required."
    );
    assert_eq!(
        Rule::Range(0.0, 10.0)
            .check("N", None, &Value::Int(11))
            .unwrap_err(),
        "N must be between 0 and 10."
    );
    assert!(Rule::Range(0.0, 10.0).check("N", None, &v("x")).is_err());
}

#[test]
fn observable_rows_carry_rules() {
    let mut s = Signup::default();
    s.set_password("secret".into());
    let check = |s: &Signup, p: &str, val: Value| s.validate_property(p, &val);
    assert_eq!(
        check(&s, "Name", Value::Str("".into())).unwrap_err(),
        "Name is required."
    );
    assert!(check(&s, "Name", Value::Str("A".into())).is_err());
    assert!(check(&s, "Name", Value::Str("Ada".into())).is_ok());
    assert!(check(&s, "Age", Value::Int(17)).is_err());
    assert!(check(&s, "Age", Value::Int(30)).is_ok());
    assert!(check(&s, "Email", Value::Str("nope".into())).is_err());
    assert!(check(&s, "Code", Value::Str("AB123".into())).is_ok());
    assert!(check(&s, "Code", Value::Str("ab123".into())).is_err());
    assert!(check(&s, "Confirm", Value::Str("secret".into())).is_ok());
    assert_eq!(
        check(&s, "Confirm", Value::Str("other".into())).unwrap_err(),
        "Confirm must match Password."
    );
    assert!(check(&s, "Plain", Value::Str("".into())).is_ok());
    // The doc comment stayed on the getter; the row is still published.
    s.set_name("Bob".into());
    assert_eq!(s.get_prop("Name"), Some(Value::Str("Bob".into())));
    // Every property at once (`TryValidateObject`).
    let errs = validation::rules::validate_object(&s);
    assert!(errs.iter().any(|(p, _)| p == "Email"), "{errs:?}");
    assert!(!errs.iter().any(|(p, _)| p == "Name"), "{errs:?}");
}

const FORM: &str = "object Form1: Form\n  Width = 400\n  Height = 300\n  object AgeEdit: Edit\n    Left = 8\n    Top = 8\n    Width = 100\n    Height = 23\n  end\n  object OkButton: Button\n    Left = 8\n    Top = 40\n    Width = 75\n    Height = 25\n  end\n  object Errors: ErrorIndicator\n  end\n  object Summary: ValidationSummaryList\n    Left = 8\n    Top = 80\n    Width = 300\n    Height = 100\n    HeaderText = 'Please correct:'\n  end\nend\n";

#[test]
fn indicator_and_summary_follow_validation() {
    let mut app = App::headless();
    let f = load(&mut app, FORM);
    let age = app.find::<Edit>(f, "AgeEdit").unwrap();
    let ok = app.find::<Button>(f, "OkButton").unwrap();
    let ind = app.find::<ErrorIndicator>(f, "Errors").unwrap();
    let sum = app.find::<ValidationSummaryList>(f, "Summary").unwrap();
    assert!(
        app.get_dyn(ind.id())
            .unwrap()
            .get_prop("ShowValidationErrors")
            == Some(Value::Bool(true))
    );

    let vm = shared(Signup::default());
    vm.borrow_mut().set_age(30);
    app.bind_object(age, "Text", vm.clone(), "Age");
    app.pump(1);

    app.set_focus(age.id());
    app[age].set_text("12");
    assert!(!app.set_focus(ok.id()), "the model rule keeps focus");
    assert_eq!(vm.borrow().age(), 30);
    let msg = app[ind].error(age.id()).to_string();
    assert_eq!(msg, "Age must be between 18 and 120.");
    assert_eq!(app[sum].errors(), &[(age.id(), msg.clone())]);
    assert_eq!(
        validation::errors(&app, Some(f)),
        vec![(age.id(), msg.clone())]
    );
    assert_eq!(validation::error_of(age.id()), Some(msg));

    // A click on the summary row focuses the control (and fires OnErrorClick).
    let clicked = Rc::new(Cell::new(false));
    let c = clicked.clone();
    app[sum]
        .on_error_click
        .add(move |_, _, a: &mut validation::ErrorClickArgs| c.set(a.control.is_some()));
    app.with_taken_as::<ValidationSummaryList, _>(sum, |app, s| s.click_row(app, 0));
    assert!(clicked.get());
    assert_eq!(app.focused(), Some(age.id()));

    // Fixed: the error goes everywhere.
    app[age].set_text("44");
    assert!(app.set_focus(ok.id()));
    assert_eq!(vm.borrow().age(), 44);
    assert_eq!(app[ind].error(age.id()), "");
    assert!(app[sum].errors().is_empty());
    assert!(
        validation::errors(&app, None)
            .iter()
            .all(|(c, _)| *c != age.id())
    );

    // OnValidating's own message, through ValidateChildren.
    app[age]
        .ctl
        .on_validating()
        .add(|_, _, a: &mut ccl::ctlext::ValidatingArgs| {
            a.cancel = true;
            a.message = "Never good enough".into();
        });
    assert!(!app.validate_children(f));
    assert_eq!(app[ind].error(age.id()), "Never good enough");
    validation::clear_errors(&mut app, Some(f));
    assert_eq!(app[ind].error(age.id()), "");
    assert_eq!(app[sum].count(), 0);
}

#[test]
fn a_refused_focus_change_swallows_the_press() {
    let mut app = App::headless();
    let f = load(&mut app, FORM);
    let age = app.find::<Edit>(f, "AgeEdit").unwrap();
    let ok = app.find::<Button>(f, "OkButton").unwrap();
    let clicks = Rc::new(Cell::new(0));
    let c = clicks.clone();
    app[ok]
        .ctl
        .on_click
        .add(move |_, _, _: &mut ()| c.set(c.get() + 1));
    let bad = Rc::new(Cell::new(true));
    let b = bad.clone();
    app[age]
        .ctl
        .on_validating()
        .add(move |_, _, a: &mut ccl::ctlext::ValidatingArgs| a.cancel = b.get());
    app.set_focus(age.id());
    let at = Point::new(20, 50);
    app.mouse_down(f, MouseButton::Left, ShiftState::default(), at);
    app.mouse_up(f, MouseButton::Left, ShiftState::default(), at);
    assert_eq!(
        clicks.get(),
        0,
        "no click while the edit refuses to let focus go"
    );
    assert_eq!(app.focused(), Some(age.id()));
    bad.set(false);
    app.mouse_down(f, MouseButton::Left, ShiftState::default(), at);
    app.mouse_up(f, MouseButton::Left, ShiftState::default(), at);
    assert_eq!(clicks.get(), 1);
    assert_eq!(app.focused(), Some(ok.id()));
}

#[test]
fn masked_and_number_edits_validate_themselves() {
    let mut app = App::headless();
    let f = load(
        &mut app,
        "object Form1: Form\n  object Phone: MaskEdit\n    EditMask = '000-0000;1;_'\n  end\n  object Qty: NumberBox\n    MinValue = 1\n    MaxValue = 10\n  end\n  object Pct: ValidateEdit\n    DisplayFormat = dfInteger\n    MaxValue = 100\n    HasMaxValue = True\n  end\n  object Other: Edit\n  end\nend\n",
    );
    let phone = app.find::<MaskEdit>(f, "Phone").unwrap();
    let qty = app.find::<NumberBox>(f, "Qty").unwrap();
    let pct = app.find::<ValidateEdit>(f, "Pct").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();

    // An untouched mask passes; a started one must be complete.
    app.set_focus(phone.id());
    assert!(app.set_focus(other.id()));
    app.set_focus(phone.id());
    app[phone].set_text("55");
    assert!(!app.set_focus(other.id()));
    assert_eq!(
        validation::error_of(phone.id()).as_deref(),
        Some("The value is incomplete.")
    );
    app[phone].set_text("5551234");
    assert!(app.set_focus(other.id()));

    app.set_focus(qty.id());
    app.type_text("50");
    let (ok, msg) = ccl::ctlext::validate_control(&mut app, qty.id());
    assert!(!ok);
    assert_eq!(msg, "The value must be between 1 and 10.");
    app[qty].set_value(5.0);
    assert!(app[qty].text() == "5");
    assert!(ccl::ctlext::validate_control(&mut app, qty.id()).0);

    app[pct].set_text("150");
    let (ok, msg) = ccl::ctlext::validate_control(&mut app, pct.id());
    assert!(!ok);
    assert_eq!(msg, "The value must be at most 100.");
    app[pct].set_text("50");
    assert!(ccl::ctlext::validate_control(&mut app, pct.id()).0);
}

#[test]
fn binding_validation_rules_keep_the_model_unchanged_until_valid() {
    let mut app = App::headless();
    let f = load(
        &mut app,
        "object Form1: Form\n  object NameEdit: Edit\n  end\n  object Other: Edit\n  end\nend\n",
    );
    let name = app.find::<Edit>(f, "NameEdit").unwrap();
    let other = app.find::<Edit>(f, "Other").unwrap();
    let vm = shared(Signup::default());
    vm.borrow_mut().set_plain("x".into());
    let b = app.bind_object(name, "Text", vm.clone(), "Plain");
    app.get_mut::<Binding>(b)
        .unwrap()
        .set_prop(
            "ValidationRules",
            Value::Str("required; length(3, 5)".into()),
        )
        .unwrap();
    app.pump(1);
    app.set_focus(name.id());
    app[name].set_text("ab");
    assert!(!app.set_focus(other.id()));
    assert_eq!(
        app.get::<Binding>(b).unwrap().error(),
        Some("Plain must have 3 to 5 characters.")
    );
    assert_eq!(vm.borrow().plain(), "x");
    app[name].set_text("abcd");
    assert!(app.set_focus(other.id()));
    assert_eq!(vm.borrow().plain(), "abcd");
}

const DATE_FORM: &str = "object Form1: Form\n  Width = 400\n  Height = 300\n  object D: DateEdit\n    Left = 8\n    Top = 8\n    Width = 120\n    Height = 23\n  end\n  object OkButton: Button\n    Left = 8\n    Top = 40\n    Width = 75\n    Height = 25\n  end\nend\n";

// Ticket CTRLS-09.
#[test]
fn unparsable_date_text_keeps_focus_and_reports_the_error() {
    use ccl::dateedit::DateEdit;
    let mut app = App::headless();
    let f = load(&mut app, DATE_FORM);
    let d = app.find::<DateEdit>(f, "D").unwrap();
    let ok = app.find::<Button>(f, "OkButton").unwrap();
    app.set_focus(d.id());
    app.type_text("xyz");
    assert!(!app.set_focus(ok.id()), "the bad date keeps focus");
    assert_eq!(
        validation::error_of_in(&app, d.id()).as_deref(),
        Some("'xyz' is not a valid date.")
    );
}

// Ticket CCLCORE-12.
#[test]
fn validation_errors_are_kept_per_app() {
    let mut a = App::headless();
    let mut b = App::headless();
    let fa = load(&mut a, FORM);
    let fb = load(&mut b, FORM);
    let age_a = a.find::<Edit>(fa, "AgeEdit").unwrap();
    let age_b = b.find::<Edit>(fb, "AgeEdit").unwrap();
    // Same ids in both apps.
    assert_eq!(age_a.id(), age_b.id());
    validation::clear_errors(&mut a, None);
    validation::clear_errors(&mut b, None);
    let ok_a = a.find::<Button>(fa, "OkButton").unwrap();
    a.set_focus(age_a.id());
    a.bind_object(age_a, "Text", shared(Signup::default()), "Age");
    a.pump(1);
    a[age_a].set_text("12");
    a.set_focus(ok_a.id());
    assert!(
        validation::error_of_in(&a, age_a.id()).is_some(),
        "app a has the error"
    );
    assert!(validation::error_of_in(&b, age_b.id()).is_none());
    assert!(validation::errors(&b, None).is_empty());
}
