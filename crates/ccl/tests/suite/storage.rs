//! Form and application storage, and window placement on the work areas.

use ccl::extra::*;
use ccl::prelude::*;

#[test]
fn form_storage_saves_and_restores_placement_and_props() {
    let dir = std::env::temp_dir().join(format!("ccl-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ini = dir.join("settings.ini");

    // Session one: show, change things, close.
    {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        app.get_dyn_mut(f.id()).unwrap().base_mut().set_name("Main");
        let edit = app.create_named::<Edit>(Some(f.id()), "NameEdit");
        app.set_parent(edit.id(), Some(f.id()));
        let check = app.create_named::<CheckBox>(Some(f.id()), "Remember");
        app.set_parent(check.id(), Some(f.id()));
        let storage = app.create::<AppStorage>(Some(f.id()));
        app.get_mut::<AppStorage>(storage)
            .unwrap()
            .set_backend(Box::new(IniStorage::open(&ini).unwrap()));
        let fs = app.create::<FormStorage>(Some(f.id()));
        {
            let s = app.get_mut::<FormStorage>(fs).unwrap();
            s.set_app_storage(Some(storage.id()));
            s.stored_props_mut().add("NameEdit.Text");
            s.stored_props_mut().add("Remember.Checked");
            s.stored_props_mut().add("Main.Font.Size");
        }
        app.show_form(f);
        app.control_mut(f)
            .unwrap()
            .ctl_mut()
            .set_bounds(100, 120, 640, 480);
        app.control_mut(f).unwrap().ctl_mut().font_mut().size = 13;
        app.get_mut::<Edit>(edit).unwrap().set_text("Grace");
        app.get_mut::<CheckBox>(check).unwrap().set_checked(true);
        app.sync();
        assert!(app.close_form(f));
        app.process_messages(); // frees the main form; the owned AppStorage flushes on destruction
        assert!(!app.exists(storage.id()));
    }
    let text = std::fs::read_to_string(&ini).unwrap();
    assert!(text.contains("[Main]\n"), "{text}");
    assert!(text.contains("NameEdit.Text=Grace"), "{text}");
    assert!(text.contains("Remember.Checked=TRUE"), "{text}");
    assert!(text.contains("Width=640"), "{text}");

    // Session two: everything comes back on show.
    {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        app.get_dyn_mut(f.id()).unwrap().base_mut().set_name("Main");
        let edit = app.create_named::<Edit>(Some(f.id()), "NameEdit");
        app.set_parent(edit.id(), Some(f.id()));
        let check = app.create_named::<CheckBox>(Some(f.id()), "Remember");
        app.set_parent(check.id(), Some(f.id()));
        let storage = app.create::<AppStorage>(Some(f.id()));
        app.get_mut::<AppStorage>(storage)
            .unwrap()
            .set_backend(Box::new(IniStorage::open(&ini).unwrap()));
        let fs = app.create::<FormStorage>(Some(f.id()));
        {
            let s = app.get_mut::<FormStorage>(fs).unwrap();
            s.set_app_storage(Some(storage.id()));
            s.stored_props_mut().add("NameEdit.Text");
            s.stored_props_mut().add("Remember.Checked");
            s.stored_props_mut().add("Main.Font.Size");
        }
        app.show_form(f);
        assert_eq!(
            app.control(f).unwrap().ctl().bounds(),
            Rect::bounds(100, 120, 640, 480)
        );
        assert_eq!(app.control(f).unwrap().ctl().font().size, 13);
        assert_eq!(app.get::<Edit>(edit).unwrap().text(), "Grace");
        assert!(app.get::<CheckBox>(check).unwrap().checked());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_storage_persists_reflected_objects() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.get_mut::<Button>(b).unwrap().set_caption("Persist me");
    app.get_mut::<Button>(b).unwrap().set_bounds(3, 4, 50, 60);
    let st = app.create::<AppStorage>(None);
    let snapshot: Vec<(String, Value)> = {
        let btn = app.get::<Button>(b).unwrap();
        btn.prop_list()
            .into_iter()
            .filter(|p| p.stored)
            .filter_map(|p| btn.get_prop(p.name).map(|v| (p.name.to_string(), v)))
            .collect()
    };
    {
        let btn = app.get::<Button>(b).unwrap();
        let mut tmp = AppStorage::default();
        tmp.write_persistent("Buttons/Ok", btn, true);
        let s = app.get_mut::<AppStorage>(st).unwrap();
        for (k, v) in tmp
            .backend()
            .values("Buttons/Ok")
            .iter()
            .map(|k| (k.clone(), tmp.read_string(&format!("Buttons/Ok/{k}"), "")))
        {
            s.write_string(&format!("Buttons/Ok/{k}"), &v);
        }
        s.write_string("Buttons/Ok/Font/Name", "Mono");
    }
    let s = app.get::<AppStorage>(st).unwrap();
    assert_eq!(s.read_string("Buttons/Ok/Caption", ""), "Persist me");
    assert_eq!(s.read_integer("Buttons/Ok/Width", 0), 50);
    let mut fresh = <Button as Default>::default();
    s.read_persistent("Buttons/Ok", &mut fresh, true);
    assert_eq!(fresh.caption(), "Persist me");
    assert_eq!(fresh.bounds(), Rect::bounds(3, 4, 50, 60));
    assert_eq!(fresh.font().name, "Mono");
    assert!(snapshot.iter().any(|(k, _)| k == "Caption"));
}

#[test]
fn fit_to_work_areas_keeps_reachable_windows_and_moves_lost_ones() {
    let primary = Rect::bounds(0, 0, 1920, 1040);
    let right = Rect::bounds(1920, 0, 1280, 984);
    let areas = [primary, right];
    // On a monitor, or straddling two: unchanged.
    let r = Rect::bounds(100, 100, 800, 600);
    assert_eq!(fit_to_work_areas(r, &areas), r);
    let r = Rect::bounds(1500, 50, 800, 600);
    assert_eq!(fit_to_work_areas(r, &areas), r);
    // Partly off the bottom, but the caption is grabbable: unchanged.
    let r = Rect::bounds(100, 900, 800, 600);
    assert_eq!(fit_to_work_areas(r, &areas), r);
    // Saved on a third monitor that is gone (to the right): the nearest
    // area takes it, shrunk to fit.
    assert_eq!(
        fit_to_work_areas(Rect::bounds(3500, 200, 1600, 1200), &areas),
        Rect::bounds(1920 + 1280 - 1280, 0, 1280, 984)
    );
    // Caption above the top of the screen: pulled down.
    assert_eq!(
        fit_to_work_areas(Rect::bounds(200, -300, 400, 300), &areas),
        Rect::bounds(200, 0, 400, 300)
    );
    // Only a sliver of the caption on screen: moved fully in.
    assert_eq!(
        fit_to_work_areas(Rect::bounds(-780, 10, 800, 600), &areas),
        Rect::bounds(0, 10, 800, 600)
    );
    // Far below the only area: pulled up onto it.
    assert_eq!(
        fit_to_work_areas(Rect::bounds(100, 5000, 300, 200), &[primary]),
        Rect::bounds(100, 840, 300, 200)
    );
}

#[test]
fn form_storage_clamps_to_work_areas_and_keeps_normal_bounds_when_maximized() {
    use ccl::widgetset::{InputEvent, NoGui};
    let mut app = App::headless();
    assert_eq!(
        app.work_areas(),
        vec![Rect::bounds(0, 0, 1024, 768)],
        "NoGui defaults to the screen"
    );
    let f = app.create_form::<Form>();
    app.get_dyn_mut(f.id()).unwrap().base_mut().set_name("Main");
    let storage = app.create::<AppStorage>(None);
    let fs = app.create::<FormStorage>(Some(f.id()));
    app.get_mut::<FormStorage>(fs)
        .unwrap()
        .set_app_storage(Some(storage.id()));
    app.show_form(f);

    // Two monitors; the form sits on the second one, then is maximized
    // there (the widgetset reports the normal bounds with the new state).
    app.widgetset_as::<NoGui>().unwrap().work_areas = vec![
        Rect::bounds(0, 0, 1024, 728),
        Rect::bounds(1024, 0, 1280, 984),
    ];
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(1200, 100, 640, 480);
    app.handle_input(InputEvent::WindowStateChanged {
        form: f.id(),
        state: WindowState::Maximized,
        restored: Rect::bounds(1200, 100, 640, 480),
    });
    app.handle_input(InputEvent::WindowMoved {
        form: f.id(),
        bounds: Rect::bounds(1024, 0, 1280, 984),
    });
    assert_eq!(
        app.form(f).unwrap().form().window_state(),
        WindowState::Maximized
    );
    assert_eq!(
        app.form(f).unwrap().form().restored_bounds(),
        Rect::bounds(1200, 100, 640, 480)
    );
    app.with_taken_as::<FormStorage, _>(fs, |app, s| s.save(app));
    {
        let st = app.get::<AppStorage>(storage).unwrap();
        assert_eq!(st.read_integer("Main/Left", 0), 1200);
        assert_eq!(
            st.read_integer("Main/Width", 0),
            640,
            "the normal size, not the maximized one"
        );
        assert_eq!(st.read_string("Main/WindowState", ""), "wsMaximized");
    }

    // Restore with the same monitors: normal bounds back, then maximized.
    app.handle_input(InputEvent::WindowStateChanged {
        form: f.id(),
        state: WindowState::Normal,
        restored: Rect::default(),
    });
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 100, 100);
    app.with_taken_as::<FormStorage, _>(fs, |app, s| s.restore(app));
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(1200, 100, 640, 480)
    );
    assert_eq!(
        app.form(f).unwrap().form().window_state(),
        WindowState::Maximized
    );
    assert_eq!(
        app.form(f).unwrap().form().restored_bounds(),
        Rect::bounds(1200, 100, 640, 480)
    );

    // The second monitor is gone: the form comes back on the first one.
    app.widgetset_as::<NoGui>().unwrap().work_areas = vec![Rect::bounds(0, 0, 1024, 728)];
    app.with_taken_as::<FormStorage, _>(fs, |app, s| s.restore(app));
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(1024 - 640, 100, 640, 480)
    );
}
