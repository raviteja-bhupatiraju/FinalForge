//! Paint-time events (`ccl::ownerdraw`): `PaintBox.OnPaint` bound from an
//! `.rfm` to a form's `&self` method, typed and untyped registration, and
//! what the IDE asks of them.

use std::cell::RefCell;

use ccl::extctrls::PaintBox;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

ccl::form! {
    pub PaintForm {
        Label1: Label,
        PaintBox1: PaintBox,
    }
}

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[ccl::handlers]
impl PaintForm {
    fn paint_box1_paint(&self, sender: &PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {
        // Another component of the form, read while painting.
        let label = self
            .get::<Label>(self.controls().Label1)
            .map(|l| l.caption().to_string())
            .unwrap_or_default();
        canvas.text_out(
            Point::new(0, 0),
            &format!("Hi {label}"),
            &args.font,
            Color::BLACK,
        );
        LOG.with(|l| {
            l.borrow_mut().push(format!(
                "{} {}x{}",
                sender.name(),
                args.rect.width(),
                args.rect.height()
            ))
        });
    }
    /// Without the sender.
    #[handler("OtherPaint")]
    fn other(&self, canvas: &mut dyn Canvas, args: &mut PaintArgs) {
        canvas.fill_rect(args.rect, Color::WHITE);
    }
    fn label1_click(&mut self, sender: &mut Label) {
        sender.set_caption("Clicked");
    }
}

const RFM: &str = "object PaintForm: Form\n  Width = 320\n  Height = 160\n  object Label1: Label\n    Left = 160\n    Caption = 'Ada'\n    OnClick = Label1Click\n  end\n  object PaintBox1: PaintBox\n    Left = 8\n    Top = 16\n    Width = 120\n    Height = 64\n    OnPaint = PaintBox1Paint\n  end\nend\n";

#[test]
fn on_paint_bound_from_an_rfm_draws_with_the_form_view() {
    LOG.with(|l| l.borrow_mut().clear());
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    register(&mut app.methods);
    for name in ["PaintBox1Paint", "OtherPaint", "Label1Click"] {
        assert!(app.methods.contains(name), "{name} registered");
    }
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, RFM).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("Hi Ada"), "{text}");
    assert!(
        LOG.with(|l| l.borrow().iter().any(|e| e == "PaintBox1 120x64")),
        "{:?}",
        LOG.with(|l| l.borrow().clone())
    );
    // It streams back as it was read.
    let out = ccl::rfm::write(&app, f);
    assert!(out.contains("OnPaint = PaintBox1Paint"), "{out}");
    let pb = app.find::<PaintBox>(f.id(), "PaintBox1").unwrap();
    assert_eq!(
        app[pb].get_prop("OnPaint"),
        Some(Value::Method(Some("PaintBox1Paint".into())))
    );
}

#[test]
fn an_ordinary_handler_does_not_bind_to_a_paint_event() {
    let mut app = App::headless();
    app.methods.register::<()>("Plain", |_, _, _| {});
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(
        &mut app,
        f,
        "object F: Form\n  object PaintBox1: PaintBox\n    OnPaint = Plain\n  end\nend\n",
    )
    .unwrap();
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
    assert!(r.warnings[0].contains("OnPaint"), "{:?}", r.warnings);
}

#[test]
fn closures_typed_handlers_and_the_old_on_paint_all_run() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let seen = std::rc::Rc::new(RefCell::new(Vec::<String>::new()));
    let s = seen.clone();
    app.methods.register_paint_for(
        "Typed",
        move |_app: &App, sender: &PaintBox, _c: &mut dyn Canvas, args: &mut PaintArgs| {
            s.borrow_mut()
                .push(format!("typed {} {}", sender.name(), args.rect.width()));
        },
    );
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(
        &mut app,
        f,
        "object F: Form\n  object PB: PaintBox\n    Width = 40\n    OnPaint = Typed\n  end\nend\n",
    )
    .unwrap();
    let pb = app.find::<PaintBox>(f.id(), "PB").unwrap();
    let s = seen.clone();
    app[pb].on_paint = Some(std::rc::Rc::new(
        move |_c: &mut dyn Canvas, _info: &ccl::controls::PaintInfo| {
            s.borrow_mut().push("closure".into())
        },
    ));
    let s = seen.clone();
    app[pb].on_paint_event.add(move |_app, sender, _c, _args| {
        s.borrow_mut()
            .push(format!("added {}", sender.class_name()))
    });
    app.show_form(f);
    let v = seen.borrow().clone();
    let at = |e: &str| v.iter().position(|x| x == e);
    assert!(
        at("closure").is_some() && at("typed PB 40").is_some() && at("added PaintBox").is_some(),
        "{v:?}"
    );
    assert!(
        at("closure") < at("typed PB 40") && at("typed PB 40") < at("added PaintBox"),
        "{v:?}"
    );
}

#[test]
fn the_ide_sees_paint_events_by_their_argument_types() {
    let mut pb = PaintBox::default();
    assert_eq!(
        ccl::event::args_type_of(&mut pb, "OnPaint"),
        Some("PaintArgs")
    );
    assert_eq!(ccl::event::args_type_of(&mut pb, "OnClick"), Some("()"));
    for t in [
        "PaintArgs",
        "ccl::ownerdraw::DrawItemArgs",
        "DrawCellArgs",
        "MeasureItemArgs",
    ] {
        assert!(ccl::event::is_paint_args(t), "{t}");
    }
    assert!(!ccl::event::is_paint_args("()") && !ccl::event::is_paint_args("MouseArgs"));
    let props = pb.prop_list();
    assert!(
        props
            .iter()
            .any(|p| p.name == "OnPaint" && p.kind == ccl::reflect::PropKind::Event)
    );
}
