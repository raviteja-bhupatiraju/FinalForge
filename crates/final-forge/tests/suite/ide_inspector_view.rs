//! The Object Inspector: its view state survives a restart (pins per class, opened categories, the
//! A-Z and Modified-only modes), its rows are readable by a screen reader, and 500 components / 300 rows
//! paint within the baseline.

use ccl::bitmap::BitmapCanvas;
use ccl::controls::{Control, ControlAccess, PaintInfo};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::propgrid::PropertyGrid;

fn ide_with_settings(path: &std::path::Path) -> (App, ComponentId) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, path.to_path_buf()));
    (app, ide.id())
}

#[test]
fn pins_categories_and_modes_come_back_after_a_restart() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs-inspector-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    {
        let (mut app, ide) = ide_with_settings(&file);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Button 80 8"));
        let g = app.get::<Ide>(ide).unwrap().inspector.unwrap();
        app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
            pg.toggle_pin(app, "Hint");
            pg.set_expanded(app, "[Appearance]", true);
            pg.set_view(app, false, true);
        });
        app.with_taken_as::<Ide, _>(ide, |app, i| i.save_inspector_view(app, false));
    }
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("inspector.pins=button=Hint"), "{text}");
    assert!(text.contains("inspector.categories=Appearance"), "{text}");
    assert!(
        text.contains("inspector.all=true") && text.contains("inspector.modified=true"),
        "{text}"
    );
    {
        let (mut app, ide) = ide_with_settings(&file);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Button 80 8"));
        let g = app.get::<Ide>(ide).unwrap().inspector.unwrap();
        let pg = app.get::<PropertyGrid>(g).unwrap();
        assert!(pg.is_pinned("Hint"), "the pin of the Button class is back");
        assert!(!pg.is_grouped() && pg.is_modified_only());
        assert_eq!(pg.toggled_categories(), ["Appearance"]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_grid_exposes_rows_with_state_to_a_screen_reader() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let b = app.create::<Button>(Some(form.id()));
    app.set_parent(b.id(), Some(form.id()));
    let g = final_forge::designer::propgrid::create(&mut app, form.id(), form.id());
    app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
        pg.set_view(app, true, false);
        pg.set_target(app, Some(form.id()), Some(b.id()));
    });
    let tree = ccl::access::tree::build_control_tree(&app, g.id()).unwrap();
    let root = tree.of_control(g.id()).unwrap();
    assert_eq!(root.info.name, "Properties");
    let named = |n: &str| {
        tree.nodes
            .iter()
            .find(|x| x.item.is_some() && x.info.name == n)
    };
    assert!(
        named("Common").is_some_and(|c| c.info.states.expanded == Some(true)),
        "category headers expose their state\n{}",
        tree.dump()
    );
    assert!(
        named("Enabled").is_some_and(|c| c.info.states.checked == Some(true)),
        "booleans expose checked"
    );
}

#[test]
fn five_hundred_components_and_three_hundred_rows_paint_within_budget() {
    final_forge::register_languages();
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let mut last = None;
    for _ in 0..500 {
        let b = app.create::<Button>(Some(form.id()));
        app.set_parent(b.id(), Some(form.id()));
        last = Some(b.id());
    }
    let mut g = PropertyGrid::default();
    g.ctl_mut().set_size(260, 700);
    g.set_target(&app, Some(form.id()), last);
    // Open every sub-object so the list is as long as it gets.
    let objects: Vec<String> = g
        .rows()
        .iter()
        .filter(|r| r.expandable)
        .map(|r| r.path.clone())
        .collect();
    for p in objects {
        g.set_expanded(&app, &p, true);
    }
    let rows = g.rows().len();
    let t = std::time::Instant::now();
    for _ in 0..20 {
        g.refresh(&app);
    }
    let refresh = t.elapsed() / 20;
    let mut img = Image::new(260, 700);
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 260, 700),
    };
    let t = std::time::Instant::now();
    for _ in 0..20 {
        let mut c = BitmapCanvas::new(&mut img);
        g.paint_with_app(&app, &mut c, &info);
    }
    let paint = t.elapsed() / 20;
    eprintln!("inspector: {rows} rows, refresh {refresh:?}, paint {paint:?} (debug build)");
    assert!(
        paint < std::time::Duration::from_millis(400),
        "paint {paint:?}"
    );
    assert!(
        refresh < std::time::Duration::from_millis(400),
        "refresh {refresh:?}"
    );
}
