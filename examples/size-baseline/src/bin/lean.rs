//! The size baseline: the smallest real program, as Final Forge writes
//! one.  A form from an `.rfm` (a label, an edit, a button and a click
//! handler) on the platform's widgetset, with only the classes the form
//! uses linked in (`App::lean`).  A package measures what it costs every
//! program by this one's release size before and after (`full`
//! registers every class, as `App::new` does):
//!
//!   cargo build --release   (in examples/size-baseline)

#![windows_subsystem = "windows"]

use ccl::prelude::*;

ccl::form! {
    pub Form1 in "../size.rfm" {
        Label1: Label,
        Edit1: Edit,
        Button1: Button,
    }
}

#[ccl::handlers]
impl Form1 {
    fn button1_click(&mut self, _sender: &mut Button) {
        let name = self.Edit1().text().to_string();
        self.Label1().set_caption(format!("Hello, {name}!"));
    }
}

fn main() {
    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
    register_classes(&mut app.classes);
    register(&mut app.methods);
    if let Some(form) = Form1::create(&mut app) {
        app.show_form(form);
        app.run();
    }
}
