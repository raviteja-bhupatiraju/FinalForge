//! `lean` with every class registered (`App::new`): the size of a
//! program that links the whole library.  A class a package registers in
//! `register_standard_classes` shows here.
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
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    register(&mut app.methods);
    if let Some(form) = Form1::create(&mut app) {
        app.show_form(form);
        app.run();
    }
}
