//! The splash screen: a small window that is on the screen before the IDE has built anything, and
//! says what the start is doing while the real window is made.
//!
//! The window is CCL's [`ccl::splash::SplashScreen`] (it cannot be a form: those need the
//! application, which is what the start is making), opened by the first lines of `main`.  This
//! module gives it the IDE's look and its words: [`step`] from `main`, and the marks of
//! [`crate::startup::phase`], which [`phase`] turns into a place on the bar and a sentence.
//!
//! No splash for the text modes (`--script`, `--stdin-commands`, `--mcp-stdio`, ...), with
//! `FINAL_FORGE_NO_SPLASH=1`, or off Windows; every function here is then a no-op.

use std::sync::OnceLock;

use ccl::splash::{SplashOptions, SplashScreen};

/// The splash on the screen, once [`show`] has opened it.
static SPLASH: OnceLock<SplashScreen> = OnceLock::new();

/// The splash, while a window of it is on the screen.
fn active() -> Option<&'static SplashScreen> {
    SPLASH.get().filter(|s| s.is_active())
}

/// Where the start is: the bar's goal and the words under it.  Only ever moves forward.
pub fn step(fraction: f32, text: &str) {
    if let Some(s) = active() {
        s.step(fraction, text);
    }
}

/// The marks of [`crate::startup::phase`] the splash knows (`name` as the phase is called).
pub fn phase(name: &str) {
    let Some(s) = active() else { return };
    if let Some((f, text)) = milestone(name.trim()) {
        s.step(f, text);
    } else if let Some(feature) = name.trim().strip_prefix("setup feature ") {
        // One mark per feature between 0.68 and 0.74: the words change, the bar creeps.
        s.step(
            (s.fraction() + 0.002).clamp(0.68, 0.74),
            &format!("Starting {feature}"),
        );
    }
}

/// The start is over; the splash ends when the window is there.
pub fn finish() {
    if let Some(s) = active() {
        s.step(1.0, "Opening the window");
        s.finish();
    }
}

/// Takes the splash away now.
pub fn close() {
    if let Some(s) = SPLASH.get() {
        s.close();
    }
}

/// The place on the bar and the words for a startup mark.
fn milestone(name: &str) -> Option<(f32, &'static str)> {
    Some(match name {
        "App::new (widgetset)" => (0.12, "Starting the window system"),
        "app + theme" => (0.20, "Applying your theme"),
        "install_features" => (0.24, "Loading features"),
        "after_construction: menu" => (0.30, "Building the menus"),
        "after_construction: tool bar" => (0.36, "Building the tool bar"),
        "after_construction: status bar" => (0.40, "Building the status bar"),
        "after_construction: left panes" => (0.46, "Building the tool windows"),
        "after_construction: splitters" => (0.50, "Laying out the window"),
        "after_construction: right palette" => (0.56, "Filling the component palette"),
        "after_construction: center controls" => (0.62, "Building the editor area"),
        "setup_features" => (0.68, "Starting features"),
        "register_panes" => (0.76, "Arranging the tool windows"),
        "apply_shortcuts" => (0.78, "Loading keyboard shortcuts"),
        "after_construction: center pages" => (0.80, "Preparing the editor pages"),
        "new_form" => (0.82, "Creating the first form"),
        "Ide::open (controls, menus, features)" => (0.84, "The window is built"),
        "load_packages" => (0.86, "Loading component packages"),
        "use_settings_file" => (0.88, "Loading your settings"),
        "use_assistant_file" => (0.90, "Connecting the assistant"),
        "open project / restore session" => (0.97, "Restoring your last session"),
        _ => return None,
    })
}

/// Whether the command line asks for the window (no text mode, no `--sysdeps`).
fn wanted(args: &[String]) -> bool {
    if std::env::var_os("FINAL_FORGE_NO_SPLASH").is_some_and(|v| !v.is_empty() && v != "0") {
        return false;
    }
    let text_widgetset = args.iter().enumerate().any(|(i, a)| {
        a == "--widgetset=text"
            || (a == "--widgetset" && args.get(i + 1).is_some_and(|w| w == "text"))
    });
    !text_widgetset
        && !args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--script"
                    | "--stdin-commands"
                    | "--mcp-stdio"
                    | "--sync-ccl"
                    | "--l10n"
                    | "--sysdeps"
                    | "--version"
                    | "-V"
                    | "--help"
                    | "-h"
                    | "/?"
            )
        })
}

/// Opens the splash (when it is wanted) and returns at once; call it first in `main`.
pub fn show() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !wanted(&args) || SPLASH.get().is_some() {
        return;
    }
    let options = SplashOptions {
        title: crate::brand::NAME.into(),
        subtitle: crate::brand::TAGLINE.into(),
        window_title: crate::brand::title_line(),
        footer_left: format!("Version {}", env!("CARGO_PKG_VERSION")),
        footer_right: format!("by {}", crate::brand::AUTHOR),
        // The program's icon (resource 1, see assets/final-forge.rc).
        icon_resource: Some(1),
        ..SplashOptions::default()
    };
    let splash = SplashScreen::show(options);
    if SPLASH.set(splash).is_ok() {
        step(0.02, "Starting Final Forge");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_marks_have_places_in_order() {
        let order = [
            "App::new (widgetset)",
            "app + theme",
            "install_features",
            "after_construction: menu",
            "after_construction: tool bar",
            "after_construction: status bar",
            "after_construction: left panes",
            "after_construction: splitters",
            "after_construction: right palette",
            "after_construction: center controls",
            "setup_features",
            "register_panes",
            "apply_shortcuts",
            "after_construction: center pages",
            "new_form",
            "Ide::open (controls, menus, features)",
            "load_packages",
            "use_settings_file",
            "use_assistant_file",
            "open project / restore session",
        ];
        let mut last = 0.0;
        for name in order {
            let (f, words) = milestone(name).unwrap_or_else(|| panic!("{name} has no place"));
            assert!(
                f > last && f < 1.0 && !words.is_empty(),
                "{name}: {f} after {last}"
            );
            last = f;
        }
        assert!(milestone("something else").is_none());
    }

    #[test]
    fn text_modes_get_no_splash() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wanted(&args(&[])));
        assert!(wanted(&args(&["C:\\code\\app"])));
        assert!(wanted(&args(&["--widgetset=qt"])));
        for text in [
            &["--script", "quit"][..],
            &["--stdin-commands"],
            &["--mcp-stdio"],
            &["--sysdeps"],
            &["--l10n", "stats"],
            &["--widgetset=text"],
            &["--widgetset", "text"],
        ] {
            assert!(!wanted(&args(text)), "{text:?}");
        }
    }
}
