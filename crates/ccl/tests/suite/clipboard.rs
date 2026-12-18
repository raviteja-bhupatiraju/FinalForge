//! Clipboard formats, change notification and the clipboard monitor component.

use ccl::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn clipboard_formats_and_change_notification() {
    let mut app = App::headless();
    let changes = Rc::new(RefCell::new(0));
    let c = changes.clone();
    app.events
        .on_clipboard_change
        .add(move |_, _| *c.borrow_mut() += 1);
    app.idle();
    app.set_clipboard_html("<b>hi</b>", "hi");
    assert!(app.clipboard_has_format(ccl::clipboard::HTML));
    assert_eq!(app.clipboard_html().as_deref(), Some("<b>hi</b>"));
    assert_eq!(app.clipboard_text(), "hi");
    app.idle();
    assert_eq!(*changes.borrow(), 1);
    app.set_clipboard_files(&["C:/a.txt".to_string(), "C:/b.txt".to_string()]);
    assert_eq!(
        app.clipboard_files(),
        vec!["C:/a.txt".to_string(), "C:/b.txt".to_string()]
    );
    assert!(!app.clipboard_has_format(ccl::clipboard::HTML));
    app.set_clipboard_data(&[("application/x-mine", &[1, 2, 3])]);
    assert_eq!(
        app.clipboard_data("application/x-mine"),
        Some(vec![1, 2, 3])
    );
    app.idle();
    assert_eq!(*changes.borrow(), 2, "one change seen per idle");
}

#[cfg(feature = "app-events")]
#[test]
fn clipboard_monitor_component() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let mon = app.create::<ccl::clipboard::ClipboardMonitor>(Some(f.id()));
    let changes = Rc::new(RefCell::new(0));
    let c = changes.clone();
    app[mon].on_change.set(move |_, _, _| *c.borrow_mut() += 1);
    app.idle();
    app.set_clipboard_text("x");
    app.idle();
    assert_eq!(*changes.borrow(), 1);
    app[mon].set_enabled(false);
    app.set_clipboard_text("y");
    app.idle();
    assert_eq!(*changes.borrow(), 1);
}
