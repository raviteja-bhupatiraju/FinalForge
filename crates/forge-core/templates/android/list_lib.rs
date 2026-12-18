//! $LABEL: a contacts list, a phone-style CCL app whose screen is a designed form.
//!
//! Open `forms/MainForm.rfm` in Final Forge's Form Designer: the app bar, the content and the navigation bar are
//! Material controls (the Material page of the Tool Palette) laid out with Align and Anchors, so the form fits every
//! screen size and both orientations.  Right-click the form > Preview as... shows it on a phone, a tablet or a
//! desktop window.  The code of its events is in `forms/MainForm.rs`; this file only creates the form.
use ccl::prelude::*;
use ccl::widgetsets::skia::SkiaWidgetset;

#[path = "../forms/MainForm.rs"]
mod main_form;

pub fn build(app: &mut App) -> ComponentId {
    ccl::material::install(app, app.dark_mode());
    main_form::register(&mut app.methods);
    let form = main_form::MainForm::create(app).expect("forms/MainForm.rfm");
    // The form is designed in Material Light; at run time it follows the style installed above (light or dark by the
    // device's setting, and the switch in the app bar).
    if let Some(c) = app.control_mut(form) {
        c.ctl_mut().set_style_name("");
    }
    form
}

/// The entry point the NativeActivity calls.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: ccl::widgetsets::skia::AndroidApp) {
    ccl::widgetsets::skia::android::redirect_stdio_to_logcat("$ID");
    let ws = SkiaWidgetset::new(android).expect("Skia widgetset");
    let mut app = App::new(Box::new(ws));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}

/// The same app in a window on the desktop (`cargo run`).
#[cfg(not(target_os = "android"))]
pub fn desktop_main() {
    let mut app = App::new(Box::new(SkiaWidgetset::new().expect("window")));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}
