//! The GTK widgetset against a real display (skipped without one: GTK
//! cannot start).  GTK may only be used from one thread: the checks run in
//! one test (the test harness runs tests on parallel threads; two GTK
//! tests at once corrupted the heap).

use std::time::{Duration, Instant};

use super::*;
use crate::extctrls::Panel;
use crate::forms::Form;
use crate::forms::ScrollBox;
use crate::stdctrls::{Button, Label};

#[cfg(feature = "code-editor-core")]
#[path = "modal_focus_tests.rs"]
mod modal_focus;
#[path = "scroll_tests.rs"]
mod scroll;

/// Runs the app for `d`.
fn run_for(app: &mut App, d: Duration) {
    let t = Instant::now();
    while t.elapsed() < d {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether the external tool `name` can be started (the native input tests
/// skip, rather than fail, without it).
fn tool_present(name: &str, version_arg: &str) -> bool {
    std::process::Command::new(name)
        .arg(version_arg)
        .output()
        .is_ok()
}

#[test]
#[ignore = "needs a display"]
fn the_gtk_widgetset_on_a_real_display() {
    let ws = GtkWidgetset::new().expect("a display for GTK");
    #[cfg(feature = "code-editor-core")]
    if std::env::var_os("CCL_GTK_MODAL_INPUT_TESTS").is_some() {
        modal_focus::dead_key_then_letter_types_the_accented_letter();
        modal_focus::physical_typing_returns_to_editor_after_modal();
    }
    if std::env::var_os("CCL_GTK_NATIVE_INPUT_TESTS").is_some() {
        scroll::native_scroll_boxes_forward_wheels_once();
    }
    a_list_only_combo_box_has_no_entry();
    a_child_larger_than_its_bounds_does_not_grow_the_window(ws);
    a_scroll_box_with_wide_content_keeps_its_bounds();
    a_panel_with_a_child_past_its_edge_keeps_its_bounds();
    a_form_that_allows_file_drops_takes_a_uri_list();
}

/// A panel whose child reaches past its right edge (the Data Diagram's toolbar hint, wider than the
/// tab) stays as wide as CCL says and clips the child: it grew to the child's extent, and so did the
/// tab and the document area round it, over the dock beside them.
fn a_panel_with_a_child_past_its_edge_keeps_its_bounds() {
    let mut app = App::new(Box::new(GtkWidgetset::new().expect("display")));
    let f = app.create_form::<Form>();
    app[f].ctl.set_bounds(100, 100, 800, 400);
    let side = app.create_control::<Panel>(Some(f.id()), f.id());
    app[side].ctl.set_align(Align::Right);
    app[side].ctl.set_width(200);
    let doc = app.create_control::<Panel>(Some(f.id()), f.id());
    app[doc].ctl.set_align(Align::Client);
    let bar = app.create_control::<Panel>(Some(f.id()), doc.id());
    app[bar].ctl.set_align(Align::Top);
    app[bar].ctl.set_height(34);
    let hint = app.create_control::<Panel>(Some(f.id()), bar.id());
    app[hint].ctl.set_bounds(300, 8, 600, 20);
    app.show_form(f);
    run_for(&mut app, Duration::from_millis(1500));
    let allocated = |id: ComponentId| {
        let n = native(id).expect("a native panel");
        unsafe {
            (
                (api().gtk_widget_get_allocated_width)(n.outer),
                (api().gtk_widget_get_allocated_height)(n.outer),
            )
        }
    };
    for p in [doc.id(), bar.id()] {
        let b = app.control(p).expect("a panel").ctl().bounds();
        assert_eq!(
            allocated(p),
            (b.width(), b.height()),
            "the panel is {:?} on screen, CCL's bounds are {b:?}",
            allocated(p)
        );
    }
    app.destroy(f.id());
    run_for(&mut app, Duration::from_millis(200));
}

/// A child GTK will not make as small as CCL says (a button narrower than
/// its caption), anchored right: its parent's GtkFixed asked for more than
/// the window had, the window grew, the anchored child moved out with it,
/// and the window grew again, without end.  The form keeps its size.
fn a_child_larger_than_its_bounds_does_not_grow_the_window(ws: GtkWidgetset) {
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
    app.show_form(f);
    run_for(&mut app, Duration::from_millis(1500));
    let first = (app[f].ctl.width(), app[f].ctl.height());
    run_for(&mut app, Duration::from_millis(1500));
    let later = (app[f].ctl.width(), app[f].ctl.height());
    assert!(
        first.0 <= 620 && first.1 <= 420,
        "the window grew to {first:?}"
    );
    assert_eq!(first, later, "the window keeps growing");
    // Resized smaller by the program: it gets smaller.
    app[f].ctl.set_bounds(100, 100, 400, 300);
    run_for(&mut app, Duration::from_millis(1000));
    assert_eq!((app[f].ctl.width(), app[f].ctl.height()), (400, 300));
    // Its widgets go: the next app's controls take the same ids.
    app.destroy(f.id());
    run_for(&mut app, Duration::from_millis(200));
}

/// A list-only combo box has no entry: GTK's entry functions are not
/// called on its cell view (each was a GTK assertion failure).  GTK is
/// started already.
fn a_list_only_combo_box_has_no_entry() {
    let api = api();
    unsafe {
        let list = (api.gtk_combo_box_text_new)();
        let with_entry = (api.gtk_combo_box_text_new_with_entry)();
        assert!(combo_entry(list).is_null());
        assert!(!combo_entry(with_entry).is_null());
        (api.gtk_widget_destroy)(list);
        (api.gtk_widget_destroy)(with_entry);
    }
}

/// A scroll box whose content is wider and taller than it is (the Start page: 850 pixels of
/// text in a 700 pixel tab) stays as big as CCL says: it was laid out as big as its content,
/// over the docks and the status bar beside it.
fn a_scroll_box_with_wide_content_keeps_its_bounds() {
    let mut app = App::new(Box::new(GtkWidgetset::new().expect("display")));
    let f = app.create_form::<Form>();
    app[f].ctl.set_bounds(100, 100, 1200, 760);
    let side = app.create_control::<Panel>(Some(f.id()), f.id());
    app[side].ctl.set_align(Align::Right);
    app[side].ctl.set_width(220);
    let sb = app.create_control::<ScrollBox>(Some(f.id()), f.id());
    app[sb].ctl.set_align(Align::Client);
    let wide = app.create_control::<Label>(Some(f.id()), sb.id());
    app[wide].ctl.set_bounds(30, 10, 1500, 20);
    let tall = app.create_control::<Label>(Some(f.id()), sb.id());
    app[tall].ctl.set_bounds(30, 1500, 100, 20);
    app.show_form(f);
    run_for(&mut app, Duration::from_millis(1500));
    let b = app[sb].ctl.bounds();
    let n = native(sb.id()).expect("a native scroll box");
    let (w, h) = unsafe {
        (
            (api().gtk_widget_get_allocated_width)(n.outer),
            (api().gtk_widget_get_allocated_height)(n.outer),
        )
    };
    assert_eq!(
        (w, h),
        (b.width(), b.height()),
        "the scroll box is {w} x {h} on screen, CCL's bounds are {b:?}"
    );
    app.destroy(f.id());
    run_for(&mut app, Duration::from_millis(200));
}

/// A form with `AllowDropFiles` is a drag destination for `text/uri-list`; the signal's handler turns the
/// URIs (percent escapes and all) into `OnDropFiles`, with the position in client coordinates; a form
/// without it is no destination.
fn a_form_that_allows_file_drops_takes_a_uri_list() {
    use crate::forms::FormAccess;
    let mut app = App::new(Box::new(GtkWidgetset::new().expect("display")));
    let f = app.create_form::<Form>();
    app[f].form_mut().set_allow_drop_files(true);
    app[f].ctl.set_bounds(100, 100, 400, 300);
    let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let g = got.clone();
    app.events
        .on_drop_files
        .set(move |_, a| g.borrow_mut().extend(a.files.clone()));
    app.show_form(f);
    run_for(&mut app, Duration::from_millis(500));
    let n = native(f.id()).expect("a native window");
    let has_dest = |w: P| unsafe { !(api().gtk_drag_dest_get_target_list)(w).is_null() };
    assert!(has_dest(n.outer), "the window takes drops");
    deliver_drop(
        n.outer,
        10,
        10,
        "# comment\r\nfile:///tmp/a%20b.txt\r\nhttp://x/y\r\nfile:///tmp/c.rs\r\n",
    );
    run_for(&mut app, Duration::from_millis(300));
    assert_eq!(*got.borrow(), vec!["/tmp/a b.txt", "/tmp/c.rs"]);
    got.borrow_mut().clear();
    deliver_drop(n.outer, 5, 5, "http://nothing/to/open\r\n");
    run_for(&mut app, Duration::from_millis(200));
    assert!(got.borrow().is_empty(), "no files, no event");
    app[f].form_mut().set_allow_drop_files(false);
    run_for(&mut app, Duration::from_millis(300));
    assert!(!has_dest(n.outer), "no longer a destination");
    app.destroy(f.id());
    run_for(&mut app, Duration::from_millis(200));
}

#[test]
fn the_all_files_filter_means_everything_xplat_05() {
    assert_eq!(gtk_pattern("*.*"), "*");
    assert_eq!(gtk_pattern(" *.rs"), "*.rs");
    assert_eq!(gtk_pattern("LICENSE*"), "LICENSE*");
}

#[test]
fn the_menu_signature_follows_what_the_bar_shows_xplat_09() {
    use crate::menus::{MainMenu, MenuItem};
    let mut app = App::new(Box::new(
        crate::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let form = app.create_form::<Form>();
    let me = form.id();
    let menu = app.create::<MainMenu>(Some(me));
    let file = app.create_menu_item(Some(me), menu.id(), "&File");
    let open = app.create_menu_item(Some(me), file.id(), "&Open");
    let a = menu_signature(&app, menu.id(), me);
    assert_eq!(a, menu_signature(&app, menu.id(), me), "the same tree");
    app.get_mut::<MenuItem>(open).unwrap().set_enabled(false);
    let b = menu_signature(&app, menu.id(), me);
    assert_ne!(a, b, "an item was disabled");
    app.get_mut::<MenuItem>(open)
        .unwrap()
        .set_caption("&Open...");
    assert_ne!(b, menu_signature(&app, menu.id(), me), "a caption changed");
}

#[test]
#[ignore = "external: libpango"]
fn font_names_lists_at_least_one_family_xplat_07() {
    try_api().expect("libpango and libgtk");
    assert!(!installed_font_families().is_empty());
}
