//! The procedural macros: form handlers as methods, components derived
//! from one struct.

use std::cell::RefCell;

use ccl::controls::{Dirty, PaintInfo};
use ccl::graphics::Canvas;
use ccl::prelude::*;

ccl::form! {
    pub Form1 {
        Edit1: Edit,
        Button1: Button,
        Gauge1: Gauge,
    }
}

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[ccl::handlers]
impl Form1 {
    fn button1_click(&mut self, sender: &mut Button) {
        sender.set_caption("Clicked");
        self.Edit1().set_text("Hello");
        self.Gauge1().set_max(10);
        LOG.with(|l| l.borrow_mut().push("click".into()));
    }
    fn edit1_key_press(&mut self, _sender: &mut Edit, args: &mut KeyPressArgs) {
        if args.ch == Some('x') {
            args.ch = None;
        }
    }
    fn form_create(&mut self) {
        let form = self.caption();
        LOG.with(|l| l.borrow_mut().push(format!("create {form}")));
    }
    #[handler("Gauge1_Full")]
    fn gauge_full(&mut self) {
        LOG.with(|l| l.borrow_mut().push("full".into()));
    }
    /// A helper, not a handler (`&self`).
    fn caption(&self) -> String {
        self.controls().form.index().to_string()
    }
}

/// `Gauge`, derived.
#[derive(Debug, ccl::Component)]
#[ccl(class = "Gauge", size = (160, 22), own_component)]
pub struct Gauge {
    #[ccl(control)]
    ctl: ControlBase,
    #[ccl(property, default = 100, dirty = Dirty::PAINT)]
    max: i32,
    #[ccl(property, set = set_value, default = 40)]
    value: i32,
    #[ccl(property, default = "%")]
    suffix: String,
    #[ccl(property, kind = Ident, default = Align::None)]
    align_to: Align,
    #[ccl(event, name = "OnFull")]
    on_full: Event<()>,
    /// Not published.
    clicks: u32,
}

impl Gauge {
    pub fn value(&self) -> i32 {
        self.value
    }
    pub fn set_value(&mut self, v: i32) {
        self.value = v.clamp(0, self.max);
        self.ctl.mark_dirty(Dirty::PAINT);
    }
}

impl Component for Gauge {}
impl Control for Gauge {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.text_out(
            Point::new(0, 0),
            &format!("{}{}", self.value, self.suffix),
            &info.font,
            Color::WINDOW_TEXT,
        );
    }
}

#[test]
fn form_methods_become_handlers_and_derived_components_stream_their_properties() {
    let mut app = App::headless();
    register(&mut app.methods);
    app.classes.register::<Gauge>();
    for name in ["Button1Click", "Edit1KeyPress", "FormCreate", "Gauge1_Full"] {
        assert!(app.methods.contains(name), "{name} registered");
    }
    assert!(
        !app.methods.contains("Caption"),
        "a &self method is not a handler"
    );
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form\n  OnCreate = FormCreate\n  object Edit1: Edit\n    OnKeyPress = Edit1KeyPress\n  end\n  object Button1: Button\n    OnClick = Button1Click\n  end\n  object Gauge1: Gauge\n    Value = 70\n    Suffix = ' pc'\n    AlignTo = alTop\n    OnFull = Gauge1_Full\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let button = app.find::<Button>(f.id(), "Button1").unwrap();
    let edit = app.find::<Edit>(f.id(), "Edit1").unwrap();
    let gauge = app.find::<Gauge>(f.id(), "Gauge1").unwrap();
    app.click(button);
    assert_eq!(app[button].caption(), "Clicked");
    assert_eq!(app[edit].text(), "Hello");
    assert_eq!(app[gauge].max(), 10);
    // Derived properties: names, defaults, accessors, streaming.
    let g = &app[gauge];
    assert_eq!(
        (g.value(), g.suffix(), g.align_to(), g.ctl.width()),
        (70, " pc", Align::Top, 160)
    );
    let text = ccl::rfm::write(&app, f);
    for line in [
        "Value = 70",
        "Suffix = ' pc'",
        "AlignTo = alTop",
        "OnFull = Gauge1_Full",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    assert!(
        !text.contains("Max = ") || text.contains("Max = 10"),
        "{text}"
    );
    let fresh = Gauge::default();
    assert_eq!((fresh.max(), fresh.value(), fresh.clicks), (100, 40, 0));
    assert_eq!(fresh.class_name(), "Gauge");
}
