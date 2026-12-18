//! Shared test helpers for the IDE-driving tests: a headless IDE, a pump with a deadline and
//! scratch folders.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;

/// A headless IDE with the languages registered.
pub fn new_ide() -> (App, Handle<Ide>) {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// Pumps the app until `done`, or panics after `secs`.
pub fn pump_until(app: &mut App, secs: u64, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done(app) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        app.pump(1);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A fresh empty folder `<temp>/<prefix>-<name>-<pid>/<leaf>`; the parent is cleared first.
pub fn scratch_in(prefix: &str, name: &str, leaf: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("{prefix}-{name}-{}", std::process::id()))
        .join(leaf);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
    std::fs::create_dir_all(&d).unwrap();
    d
}
