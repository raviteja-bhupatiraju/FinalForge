//! Designer undo: the saved state is not modified.

use crate::support_designer::{add, setup, temp_dir};
use final_forge::designer::DesignSurface;

#[test]
fn undo_back_to_the_saved_state_is_not_modified() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface) = setup();
    let dir = temp_dir("saved");
    let path = dir.join("f.rfm").to_string_lossy().to_string();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.save_to_file(app, &path))
        .unwrap()
        .unwrap();
    add(&mut app, surface, "Button", 16, 16);
    assert!(app.get::<DesignSurface>(surface).unwrap().designer.modified);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(!app.get::<DesignSurface>(surface).unwrap().designer.modified);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.redo(app));
    assert!(app.get::<DesignSurface>(surface).unwrap().designer.modified);
    let _ = std::fs::remove_dir_all(dir);
}
