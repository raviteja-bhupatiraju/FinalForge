//! The Icon Picker (search, keyboard, color, recent icons), the Object
//! Inspector's `IconName` editor, the ImageList editor keeping icons, and
//! the code Final Forge writes for icons (the `icons` feature and the
//! `main.rs` line that links only the icons a project's forms name).

use ccl::prelude::*;
use ccl::stdctrls::ComboBox;
use final_forge::designer::codegen;
use final_forge::designer::icon_picker::{self, IconGrid};

fn key(app: &mut App, id: ComponentId, k: VirtualKey) {
    app.with_taken_as::<IconGrid, _>(id, |app, c| {
        c.key_down(
            app,
            &mut KeyArgs {
                key: Some(k),
                shift: ShiftState::empty(),
            },
        )
    });
}

fn picker(app: &mut App, current: &str) -> icon_picker::Picker {
    let p = icon_picker::build(app, "Icon Picker", current);
    app.control_mut(p.form)
        .unwrap()
        .ctl_mut()
        .set_size(780, 560);
    app.sync();
    p
}

#[test]
fn search_filters_the_grid_by_name_and_keyword() {
    final_forge::register_languages();
    let mut app = App::headless();
    let p = picker(&mut app, "");
    let all = app.get::<IconGrid>(p.grid).unwrap().items().len();
    assert!(all > 1800, "{all}");
    p.filter(&mut app, "save");
    let g = app.get::<IconGrid>(p.grid).unwrap();
    assert_eq!(g.items()[0].name(), "save");
    // The first match is selected, so Enter takes it.
    assert_eq!(g.selected_icon().unwrap().name(), "save");
    assert_eq!(p.spec(&app), "save");
    // Keywords: `delete` finds the trash can.
    p.filter(&mut app, "delete");
    assert!(
        app.get::<IconGrid>(p.grid)
            .unwrap()
            .items()
            .iter()
            .any(|i| i.name() == "trash")
    );
    p.filter(&mut app, "qqqzzz");
    assert!(app.get::<IconGrid>(p.grid).unwrap().items().is_empty());
    assert_eq!(p.spec(&app), "");
    app.destroy(p.form);
}

#[test]
fn the_grid_is_keyboard_navigable() {
    final_forge::register_languages();
    let mut app = App::headless();
    let p = picker(&mut app, "");
    let cols = app.get::<IconGrid>(p.grid).unwrap().columns();
    assert!(cols > 4);
    key(&mut app, p.grid, VirtualKey::HOME);
    assert_eq!(app.get::<IconGrid>(p.grid).unwrap().selected(), Some(0));
    key(&mut app, p.grid, VirtualKey::RIGHT);
    key(&mut app, p.grid, VirtualKey::DOWN);
    assert_eq!(
        app.get::<IconGrid>(p.grid).unwrap().selected(),
        Some(1 + cols)
    );
    key(&mut app, p.grid, VirtualKey::LEFT);
    key(&mut app, p.grid, VirtualKey::UP);
    assert_eq!(app.get::<IconGrid>(p.grid).unwrap().selected(), Some(0));
    // Page Down scrolls the selection into view.
    key(&mut app, p.grid, VirtualKey::NEXT);
    key(&mut app, p.grid, VirtualKey::NEXT);
    let g = app.get::<IconGrid>(p.grid).unwrap();
    let row = g.selected().unwrap() / cols;
    assert!(
        row >= g.top_row() && row < g.top_row() + g.page_rows(),
        "row {row} top {}",
        g.top_row()
    );
    key(&mut app, p.grid, VirtualKey::END);
    let g = app.get::<IconGrid>(p.grid).unwrap();
    assert_eq!(g.selected(), Some(g.items().len() - 1));
    // Hit testing: the cell under a point.
    let g = app.get::<IconGrid>(p.grid).unwrap();
    let r = g.cell_rect(g.top_row() * cols).unwrap();
    assert_eq!(
        g.item_at(Point::new(r.left + 5, r.top + 5)),
        Some(g.top_row() * cols)
    );
    app.destroy(p.form);
}

#[test]
fn the_current_value_and_colour_are_shown_and_given_back() {
    final_forge::register_languages();
    let mut app = App::headless();
    let p = picker(&mut app, "heart|clRed");
    // `clRed` is not one of the offered colors: the default stays, the
    // icon is selected.
    assert_eq!(p.icon(&app).unwrap().name(), "heart");
    let p = picker(&mut app, "bell|clAccent");
    assert_eq!(p.icon(&app).unwrap().name(), "bell");
    assert_eq!(p.color(&app), Color::ACCENT);
    assert_eq!(p.spec(&app), "bell|clAccent");
    // Another color.
    let i = icon_picker::COLORS
        .iter()
        .position(|c| c.0 == "Green")
        .unwrap();
    app.get_mut::<ComboBox>(p.colors)
        .unwrap()
        .set_item_index(i as i32);
    p.show(&mut app);
    assert_eq!(p.spec(&app), "bell|#107C10");
    assert_eq!(
        app.get::<ccl::stdctrls::Edit>(p.value).unwrap().text(),
        "bell|#107C10"
    );
    // An old name finds the icon it became.
    let p2 = picker(&mut app, "alert-circle");
    assert_eq!(p2.icon(&app).unwrap().name(), "circle-alert");
    assert_eq!(icon_picker::describe("save"), "save");
    assert_eq!(icon_picker::describe(""), "(none)");
    assert!(icon_picker::describe("nope-nope").contains("unknown"));
}

#[test]
fn recent_icons_come_first() {
    final_forge::register_languages();
    icon_picker::set_recent(Vec::new());
    for n in ["save", "bell", "save", "house"] {
        icon_picker::note_used(n);
    }
    assert_eq!(icon_picker::recent(), ["house", "save", "bell"]);
    let mut app = App::headless();
    let p = picker(&mut app, "");
    let names: Vec<&str> = app
        .get::<IconGrid>(p.recent)
        .unwrap()
        .items()
        .iter()
        .map(|i| i.name())
        .collect();
    assert_eq!(names, ["house", "save", "bell"]);
    for i in 0..40 {
        icon_picker::note_used(&format!("x{i}"));
    }
    assert_eq!(icon_picker::recent().len(), icon_picker::MAX_RECENT);
    icon_picker::set_recent(Vec::new());
}

const FORM: &str = "object Form1: Form
  object SpeedButton1: SpeedButton
    IconName = 'save'
  end
  object MenuItem1: MenuItem
    IconName = 'scissors|clAccent'
  end
  object ImageList1: ImageList
    Icons.Strings = (
      'folder-open'
      ''
      'alert-circle'
      'not-an-icon'
    )
  end
end
";

#[test]
fn forms_with_icons_turn_on_the_feature_and_name_their_icons() {
    final_forge::register_languages();
    assert_eq!(
        codegen::icons_for_form(FORM),
        ["circle-alert", "folder-open", "save", "scissors"]
    );
    assert!(codegen::features_for_form(FORM).contains(&"icons"));
    assert!(!codegen::features_for_form("object Form1: Form\nend\n").contains(&"icons"));
    for c in [
        "Sparkline",
        "RadialGauge",
        "LinearGauge",
        "KpiCard",
        "HeatMap",
        "Gantt",
    ] {
        let f = codegen::features_for_form(&format!(
            "object Form1: Form\n  object X: {c}\n  end\nend\n"
        ));
        assert_eq!(f.len(), 1, "{c}: {f:?}");
    }
    assert_eq!(codegen::icon_static_name("folder-open"), "FOLDER_OPEN");
    assert_eq!(codegen::icon_static_name("3d"), "I_3D");
}

#[test]
fn main_rs_registers_exactly_the_icons_used() {
    final_forge::register_languages();
    let main = final_forge::lang::rust::project::main_rs(&[]);
    assert!(codegen::with_icon_registrations(&main, &[]).is_none());
    let with = codegen::with_icon_registrations(&main, &["folder-open", "save"]).unwrap();
    assert!(
        with.contains(
            "ccl::icons::use_icons(&[&ccl::icons::lucide::FOLDER_OPEN, &ccl::icons::lucide::SAVE]);"
        ),
        "{with}"
    );
    assert!(
        codegen::with_icon_registrations(&with, &["folder-open", "save"]).is_none(),
        "no change, no write"
    );
    let fewer = codegen::with_icon_registrations(&with, &["save"]).unwrap();
    assert!(
        fewer.contains("use_icons(&[&ccl::icons::lucide::SAVE]);")
            && !fewer.contains("FOLDER_OPEN")
    );
    let none = codegen::with_icon_registrations(&fewer, &[]).unwrap();
    assert!(!none.contains("use_icons"));
}

#[test]
fn the_image_list_editor_keeps_icons() {
    final_forge::register_languages();
    ccl::icons::register_all();
    let mut l = ImageList::default();
    l.add_icon_name("rocket|clAccent");
    let img = l.get(0).unwrap().clone();
    let icon = ccl::icons::image_icon(&img).unwrap();
    assert_eq!(icon.spec(), "rocket|clAccent");
    // What the editor's OK does with its entries: an icon entry becomes an
    // icon item again.
    let mut l2 = ImageList::default();
    let i = l2.add_icon_name(&icon.spec());
    assert_eq!((i, l2.icon(0)), (0, "rocket|clAccent"));
}

#[test]
fn saving_the_settings_keeps_the_icons_picked_in_this_window() {
    let dir = std::env::temp_dir().join(format!("rs_recent_icons_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    std::fs::write(&file, "icons.recent=save\n").unwrap();
    let mut app = App::headless();
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<final_forge::designer::ide::Ide, _>(ide, |app, i| {
        i.use_settings_file(app, file.clone());
        assert_eq!(icon_picker::recent(), ["save"]);
        icon_picker::note_used("bell");
        i.save_settings(app);
    });
    assert_eq!(icon_picker::recent(), ["bell", "save"]);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("icons.recent=bell,save\n"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
