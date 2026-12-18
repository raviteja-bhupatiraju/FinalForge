//! Created by Final Forge: the program and its forms (the project file,
//! Delphi's .dpr).  Final Forge keeps the lists between its
//! `rust-studio:` lines; the rest is yours.
//!
//! The polyglot showcase: a Rust program with a Zig library and a Nim
//! library linked in (see build.rs, src/native.rs and README.md).

#![windows_subsystem = "windows"]

mod native;

// rust-studio: modules
mod main_form;
// rust-studio: end of modules

use ccl::prelude::*;

fn main() {
    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
    // rust-studio: units
    main_form::register_classes(&mut app.classes);
    main_form::register(&mut app.methods);
    // rust-studio: forms (created at start-up; the first form is the main form)
    if main_form::MainForm::create(&mut app).is_none() {
        return;
    }
    // rust-studio: end
    app.run();
}
