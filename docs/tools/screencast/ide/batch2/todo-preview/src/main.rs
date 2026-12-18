//! Created by Final Forge: the program and its forms (the project file,
//! Delphi's .dpr).  Final Forge keeps the lists between its
//! `rust-studio:` lines; the rest is yours.

// A windowed program: no console window opens with it.  (Run from Final
// Forge, its printed output still shows in the Output pane.)
#![windows_subsystem = "windows"]

// rust-studio: modules
mod main_form;
// rust-studio: end of modules

use ccl::prelude::*;

fn main() {
    // Only the classes the forms use are registered, and so linked in.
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
