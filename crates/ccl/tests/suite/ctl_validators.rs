//! Compare validators and file-mask matching.

use ccl::extra::*;
use ccl::prelude::*;

#[test]
fn compare_validator_is_numeric_on_edit_text() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = r"object F: Form
  object E: Edit
    Text = '9'
  end
  object V: Validators
    object C: CompareValidator
      ControlToValidate = E
      ValueToCompare = '10'
      Operator = vcoGreaterOrEqual
      ErrorMessage = 'must be >= 10'
    end
  end
end
";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let v = app.find::<Validators>(f.id(), "V").unwrap();
    let ok = app
        .with_taken_as::<Validators, _>(v, |app, l| l.validate(app, None))
        .unwrap();
    assert!(!ok, "9 >= 10 must fail");
    let e = app.find::<Edit>(f.id(), "E").unwrap();
    app.get_mut::<Edit>(e).unwrap().set_text("12");
    let ok = app
        .with_taken_as::<Validators, _>(v, |app, l| l.validate(app, None))
        .unwrap();
    assert!(ok, "12 >= 10 must pass");
}

#[test]
fn compare_operator_numeric_text() {
    assert!(CompareOperator::LessThan.test(&Value::Str("9".into()), &Value::Str("10".into())));
    assert!(CompareOperator::LessThan.test(&Value::Str("9".into()), &Value::Int(10)));
    // Not both numbers: text order.
    assert!(CompareOperator::LessThan.test(&Value::Str("10".into()), &Value::Str("9a".into())));
}

#[test]
fn mask_matching_handles_wildcards_sets_and_literals() {
    assert!(!matches_mask(&"a".repeat(40), "*a*a*a*a*a*a*b"));
    assert!(matches_mask("hello.txt", "*.txt"));
    assert!(matches_mask("hello.txt", "h?llo.*"));
    assert!(matches_mask("ab", "**a**b**"));
    assert!(matches_mask("x9", "[a-z][0-9]"));
    assert!(!matches_mask("x9", "[!a-z]*"));
    assert!(matches_mask("[x", "[x"));
    assert!(matches_mask("", "*"));
    assert!(!matches_mask("", "?"));
    assert!(matches_mask("abcabd", "*abd"));
}

/// Many stars on a string that cannot match must not backtrack for long.
#[test]
fn mask_matching_a_pathological_pattern_is_fast() {
    let text = "a".repeat(40);
    let best = (0..3)
        .map(|_| {
            let t = std::time::Instant::now();
            assert!(!matches_mask(&text, "*a*a*a*a*a*a*b"));
            t.elapsed()
        })
        .min()
        .unwrap();
    assert!(best.as_millis() < 200, "took {best:?}");
}
