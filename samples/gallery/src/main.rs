//! Created by Final Forge: the program and its forms (the project file,
//! Delphi's .dpr).  Final Forge keeps the lists between its
//! `rust-studio:` lines; the rest is yours.

// A windowed program: no console window opens with it.  (Run from Final
// Forge, its printed output still shows in the Output pane.)
#![windows_subsystem = "windows"]

// rust-studio: modules
mod gallery_form;
// rust-studio: end of modules

use ccl::prelude::*;

fn main() {
    // Only the classes the forms use are registered, and so linked in.
    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
    // `--style NAME` or `CCL_STYLE=NAME`: a bundled style (`Windows11 Dark`,
    // `Adwaita Light`...), `System` (the desktop's light/dark) or `Native`.
    let style = std::env::args()
        .skip_while(|a| a != "--style")
        .nth(1)
        .or_else(|| std::env::var("CCL_STYLE").ok());
    if let Some(name) = style {
        ccl::styles::bundled::register_all();
        if !app.set_style(&name) {
            eprintln!(
                "unknown style {name}; the styles are {:?}",
                app.style_names()
            );
        }
    }
    // rust-studio: units
    ccl::icons::use_icons(&[
        &ccl::icons::lucide::ARROW_LEFT,
        &ccl::icons::lucide::ARROW_RIGHT,
        &ccl::icons::lucide::CHART_COLUMN,
        &ccl::icons::lucide::CIRCLE_DOLLAR_SIGN,
        &ccl::icons::lucide::CLIPBOARD_PASTE,
        &ccl::icons::lucide::COPY,
        &ccl::icons::lucide::ERASER,
        &ccl::icons::lucide::EYE,
        &ccl::icons::lucide::FILE_COG,
        &ccl::icons::lucide::FOLDER_OPEN,
        &ccl::icons::lucide::GLOBE,
        &ccl::icons::lucide::INFO,
        &ccl::icons::lucide::LIST_CHECKS,
        &ccl::icons::lucide::LOG_OUT,
        &ccl::icons::lucide::PALETTE,
        &ccl::icons::lucide::PLAY,
        &ccl::icons::lucide::PRINTER,
        &ccl::icons::lucide::REDO_2,
        &ccl::icons::lucide::REPLACE,
        &ccl::icons::lucide::SAVE,
        &ccl::icons::lucide::SCISSORS,
        &ccl::icons::lucide::SEARCH,
        &ccl::icons::lucide::SEARCH_CODE,
        &ccl::icons::lucide::STAR,
        &ccl::icons::lucide::TARGET,
        &ccl::icons::lucide::TIMER,
        &ccl::icons::lucide::TRASH,
        &ccl::icons::lucide::TYPE,
        &ccl::icons::lucide::UNDO_2,
        &ccl::icons::lucide::USERS,
    ]);
    ccl::i18n_setup!(app);
    ccl::commands::register_classes(&mut app.classes);
    ccl::binding::register_classes(&mut app.classes);
    ccl::stdactns::register_classes(&mut app.classes);
    gallery_form::register_classes(&mut app.classes);
    gallery_form::register(&mut app.methods);
    // rust-studio: forms (created at start-up; the first form is the main form)
    if gallery_form::GalleryForm::create(&mut app).is_none() {
        return;
    }
    // rust-studio: end
    app.run();
}
