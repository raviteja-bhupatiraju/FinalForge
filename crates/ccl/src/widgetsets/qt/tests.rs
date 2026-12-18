//! The Qt widgetset's tests: the ones that need no Qt (the shim contract, the
//! filter conversion) always run; the checks against a real display run
//! when the shim and Qt 6 are there and skip otherwise.  Qt may only be used
//! from one thread: the real-display checks are one test.

use std::time::{Duration, Instant};

use super::*;
use crate::extctrls::Panel;
use crate::forms::Form;
use crate::stdctrls::{Button, CheckBox, Edit, Label};

/// The functions the header declares.
fn header_functions() -> Vec<String> {
    let h = include_str!("shim/ccl_qt.h");
    h.lines()
        .filter_map(|l| l.trim().strip_prefix("CCL_API "))
        .filter_map(|l| {
            let open = l.find('(')?;
            let name: String = l[..open]
                .trim_end()
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()?
                .to_string();
            Some(name)
        })
        .collect()
}

#[test]
fn the_rust_declarations_match_the_shim_header() {
    let mut header = header_functions();
    let mut rust: Vec<String> = ffi::FUNCTION_NAMES.iter().map(|s| s.to_string()).collect();
    header.sort();
    rust.sort();
    assert_eq!(
        header, rust,
        "src/widgetsets/qt/ffi.rs and shim/ccl_qt.h declare different functions"
    );
}

#[test]
fn the_abi_number_matches_the_header() {
    let h = include_str!("shim/ccl_qt.h");
    let line = h
        .lines()
        .find(|l| l.starts_with("#define CCL_QT_ABI"))
        .unwrap();
    assert_eq!(
        line.split_whitespace()
            .last()
            .unwrap()
            .parse::<i32>()
            .unwrap(),
        ffi::ABI
    );
}

#[test]
fn the_event_kinds_match_the_header() {
    let h = include_str!("shim/ccl_qt.h");
    for (name, value) in [
        ("MOUSE_DOWN", ev::MOUSE_DOWN),
        ("KEY_DOWN", ev::KEY_DOWN),
        ("CLOSE", ev::CLOSE),
        ("MENU", ev::MENU),
        ("DESTROYED", ev::DESTROYED),
        ("QUERY_DESIGN", ev::QUERY_DESIGN),
        ("END_SESSION", ev::END_SESSION),
    ] {
        let want = format!("CCL_EV_{name} = {value}");
        assert!(h.contains(&want), "{want} is not in the header");
    }
}

#[test]
fn ccl_file_filters_become_qt_filters() {
    assert_eq!(
        qt_filter("Text files (*.txt)|*.txt|All files (*.*)|*.*"),
        "Text files (*.txt);;All files (*)"
    );
    assert_eq!(qt_filter("Rust|*.rs;*.toml"), "Rust (*.rs *.toml)");
    assert_eq!(qt_filter(""), "");
    assert_eq!(qt_filter("dangling"), "");
}

#[test]
fn the_shim_is_looked_for_beside_the_program_and_in_the_build_folder() {
    let c = runtime::candidates();
    let name = runtime::library_name();
    assert!(c.iter().any(|p| p.ends_with(name)));
    assert!(c.iter().any(|p| p.to_string_lossy().contains("shim")));
}

fn run_for(app: &mut App, d: Duration) {
    let t = Instant::now();
    while t.elapsed() < d {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the Qt 6 shim and a display"]
fn the_qt_widgetset_on_a_real_display() {
    let ws = QtWidgetset::new().expect("the Qt 6 shim and a display");
    eprintln!("Qt {}", ws.version());
    let mut app = App::new(Box::new(ws));
    let f = app.create_form::<Form>();
    app[f].ctl.set_bounds(100, 100, 600, 400);
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app[b]
        .ctl
        .set_caption("A caption far wider than the button");
    app[b].ctl.set_bounds(560, 360, 20, 10);
    app[b]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    app[e].ctl.set_bounds(10, 10, 200, 24);
    let c = app.create_control::<CheckBox>(Some(f.id()), f.id());
    app[c].ctl.set_bounds(10, 50, 200, 24);
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    app[p].ctl.set_bounds(10, 90, 200, 100);
    let l = app.create_control::<Label>(Some(f.id()), p.id());
    app[l].ctl.set_caption("Hello");
    app[l].ctl.set_bounds(4, 4, 100, 20);
    app.show_form(f);
    run_for(&mut app, Duration::from_millis(1200));
    let first = (app[f].ctl.width(), app[f].ctl.height());
    run_for(&mut app, Duration::from_millis(800));
    assert_eq!(
        first,
        (app[f].ctl.width(), app[f].ctl.height()),
        "the window keeps growing"
    );
    assert!(
        first.0 <= 620 && first.1 <= 420,
        "the window grew to {first:?}"
    );
    app[f].ctl.set_bounds(100, 100, 400, 300);
    run_for(&mut app, Duration::from_millis(800));
    assert_eq!((app[f].ctl.width(), app[f].ctl.height()), (400, 300));
    // The clipboard round trip.
    {
        let ws = app.widgetset_mut();
        assert!(ws.set_clipboard_text("qt clipboard"));
        assert_eq!(ws.clipboard_text().as_deref(), Some("qt clipboard"));
    }
    app.destroy(f.id());
    run_for(&mut app, Duration::from_millis(200));
}
