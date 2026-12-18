//! `.rfm` streaming details: duplicate names, strings, binary data, surrogate pairs, floats and colors.

use super::core_support::with_timeout;
use ccl::prelude::*;

#[test]
fn rfm_duplicate_name_is_an_error_not_a_cycle() {
    let r = with_timeout(10, || {
        let mut app = App::headless();
        let src = "object F: Form\n  object A: Panel\n    object B: Panel\n      object A: Panel\n      end\n    end\n  end\nend\n";
        ccl::rfm::load(&mut app, src)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    let e = r.unwrap_err();
    assert!(e.contains("already exists"), "{e}");
}

#[test]
fn string_roundtrip() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let tricky = [
        "it's",
        "a\tb'c",
        "日本語 ü",
        "#13",
        "+x",
        "'",
        "''",
        "a\r\nb",
        "\u{1F600} emoji",
        "\u{85}nel",
        "end",
    ];
    for s in tricky {
        app.get_mut::<Form>(form).unwrap().form.set_caption(s);
        let text = ccl::rfm::write(&app, form);
        let mut app2 = App::headless();
        let r = ccl::rfm::load(&mut app2, &text).unwrap();
        let back = app2
            .control(r.root.unwrap())
            .unwrap()
            .ctl()
            .text()
            .to_string();
        assert_eq!(back, s, "text was:\n{text}");
    }
}

#[test]
fn binary_data_is_skipped() {
    let mut app = App::headless();
    let src = "object F: Form\n  Caption = 'x'\n  object I: Panel\n    Picture.Data = {\n      0EAB12FF\n      0102\n    }\n    Left = 5\n  end\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    let i = app.find_component(r.root.unwrap(), "I").unwrap();
    assert_eq!(app.control(i).unwrap().ctl().left(), 5);
    assert!(
        ccl::rfm::load(
            &mut App::headless(),
            "object F: Form\n  Picture.Data = {\n    0EAB1\n  }\nend\n"
        )
        .is_err()
    );
}

#[test]
fn list_items_on_one_line_stay_separate() {
    let mut app = App::headless();
    let src = "object F: Form\n  object L: ListBox\n    Items.Strings = ('a' 'b' 'c'#13'd' + 'e')\n  end\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    let l = app.find::<ListBox>(r.root.unwrap(), "L").unwrap();
    assert_eq!(
        app.get::<ListBox>(l).unwrap().items().to_vec(),
        vec!["a", "b", "c\rde"]
    );
}

#[test]
fn delphi_surrogate_pairs_decode() {
    let mut app = App::headless();
    let src = "object F: Form\n  Caption = #55357#56832'!'\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    let c = app
        .control(r.root.unwrap())
        .unwrap()
        .ctl()
        .text()
        .to_string();
    assert_eq!(c, "\u{1F600}!");
}

#[test]
fn float_roundtrip() {
    for v in [
        1e-7_f64,
        1e21,
        -0.5,
        123456.789,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e300,
        -1e-300,
        3.0,
    ] {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let s = app.create_control::<ccl::spin::FloatSpinEdit>(Some(f.id()), f.id());
        app.get_dyn_mut(s.id())
            .unwrap()
            .set_prop("MaxValue", ccl::Value::Float(v))
            .unwrap();
        let text = ccl::rfm::write(&app, f);
        let line = text
            .lines()
            .find(|l| l.contains("MaxValue"))
            .unwrap_or("")
            .to_string();
        assert!(line.len() < 60, "{line}");
        let mut app2 = App::headless();
        let r = ccl::rfm::load(&mut app2, &text).unwrap_or_else(|e| panic!("{v}: {e}\n{text}"));
        assert!(r.warnings.is_empty(), "{v}: {:?}", r.warnings);
        let sid = app2
            .registry
            .all_of::<ccl::spin::FloatSpinEdit>()
            .first()
            .map(ccl::Handle::id)
            .unwrap();
        match app2.get_dyn(sid).unwrap().get_prop("MaxValue") {
            Some(ccl::Value::Float(b)) => assert!(
                b == v || (b.is_nan() && v.is_nan()),
                "{v} -> {b} via `{line}`"
            ),
            other => panic!("{v}: {other:?}"),
        }
    }
}

#[test]
fn lcl_named_and_system_colours() {
    let mut app = App::headless();
    let src = "object F: Form\n  Color = clTeal\n  object P: Panel\n    Color = -2147483633\n  end\n  object Q: Panel\n    Color = clMoneyGreen\n  end\nend\n";
    let r = ccl::rfm::load(&mut app, src).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let root = r.root.unwrap();
    assert_eq!(app.control(root).unwrap().ctl().color(), Color::TEAL);
    let p = app.find_component(root, "P").unwrap();
    assert_eq!(app.control(p).unwrap().ctl().color(), Color::BTN_FACE);
    let text = ccl::rfm::write(&app, root);
    assert!(
        text.contains("Color = clTeal") && text.contains("Color = clMoneyGreen"),
        "{text}"
    );
}

const REJECTED: &str = "object F: Form\n  object B: Button\n    Width = 'wide'\n    Align = alNowhere\n    Font.Color = 'red'\n    PopupMenu = DataModule1.PopupMenu1\n  end\nend\n";

/// How many lines of `text` set `prop`, and the last of them.
fn set_lines<'a>(text: &'a str, prop: &str) -> Vec<&'a str> {
    let start = format!("{prop} = ");
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with(&start))
        .collect()
}

#[test]
fn a_value_that_could_not_be_applied_is_written_back() {
    let mut app = App::headless();
    let report = ccl::rfm::load(&mut app, REJECTED).unwrap();
    assert_eq!(report.warnings.len(), 4, "{:?}", report.warnings);
    let out = ccl::rfm::write(&app, report.root.unwrap());
    for line in REJECTED.lines().filter(|l| l.starts_with("    ")) {
        let prop = line.trim().split(" = ").next().unwrap();
        assert_eq!(set_lines(&out, prop), [line.trim()], "{out}");
    }
    let mut again = App::headless();
    let root = ccl::rfm::load(&mut again, &out).unwrap().root.unwrap();
    assert_eq!(ccl::rfm::write(&again, root), out);
}

#[test]
fn a_property_set_after_the_load_replaces_the_rejected_text() {
    let mut app = App::headless();
    let root = ccl::rfm::load(&mut app, REJECTED).unwrap().root.unwrap();
    let b = app.find::<Button>(root, "B").unwrap();
    let menu = app.create_named::<PopupMenu>(Some(root), "Menu1");
    app[b].ctl.set_width(90);
    app[b].ctl.set_popup_menu(Some(menu.id()));
    let out = ccl::rfm::write(&app, root);
    assert_eq!(set_lines(&out, "Width"), ["Width = 90"], "{out}");
    assert_eq!(set_lines(&out, "PopupMenu"), ["PopupMenu = Menu1"], "{out}");
    assert_eq!(set_lines(&out, "Align"), ["Align = alNowhere"], "{out}");
}

#[test]
fn a_handler_of_another_type_keeps_its_one_line() {
    let mut app = App::headless();
    app.methods.register::<KeyArgs>("Go", |_, _, _| {});
    let text = "object F: Form\n  object B: Button\n    OnClick = Go\n  end\nend\n";
    let report = ccl::rfm::load(&mut app, text).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    let out = ccl::rfm::write(&app, report.root.unwrap());
    assert_eq!(set_lines(&out, "OnClick"), ["OnClick = Go"], "{out}");
}
