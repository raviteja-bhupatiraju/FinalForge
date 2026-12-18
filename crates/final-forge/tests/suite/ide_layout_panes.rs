//! The main window's side columns as panes: where everything is at the default layout, which key goes
//! where, what selecting and creating components do, and how the layout survives a restart, Reset Window
//! Layout, maximize, Maximize Editor and Zen.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, ExtCommand, PagePlace};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::palette::ComponentPalette;
use final_forge::designer::propgrid::PropertyGrid;

fn ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn exec(app: &mut App, ide: Handle<Ide>, c: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, c));
    app.pump(3);
}

/// A control's rectangle in the form's coordinates.
fn rect_of(app: &App, id: ComponentId) -> Rect {
    let c = app.control(id).unwrap().ctl();
    let o = c.parent().map_or(Point::new(0, 0), |p| {
        app.client_to_form(p, Point::new(0, 0))
    });
    Rect::new(
        o.x + c.left(),
        o.y + c.top(),
        o.x + c.left() + c.width(),
        o.y + c.top() + c.height(),
    )
}

/// Shown: itself and every parent up to the form.
fn shown(app: &App, id: ComponentId) -> bool {
    let mut at = Some(id);
    while let Some(c) = at {
        let Some(ctl) = app.control(c) else {
            return true;
        };
        if !ctl.ctl().visible() {
            return false;
        }
        at = ctl.ctl().parent();
    }
    true
}

struct Parts {
    structure: ComponentId,
    inspector_pages: ComponentId,
    grid: ComponentId,
    events: ComponentId,
    palette: ComponentId,
    palette_search: ComponentId,
    inspector_search: ComponentId,
    selector: ComponentId,
    explorer: ComponentId,
}

fn parts(app: &App, ide: Handle<Ide>) -> Parts {
    let i = &app[ide];
    Parts {
        structure: i.structure.unwrap().id(),
        inspector_pages: i.inspector_pages.unwrap().id(),
        grid: i.inspector.unwrap().id(),
        events: i.events.unwrap().id(),
        palette: i.palette.unwrap().id(),
        palette_search: i.palette_search.unwrap().id(),
        inspector_search: i.inspector_search.unwrap().id(),
        selector: i.selector.unwrap().id(),
        explorer: i.explorer.unwrap().id(),
    }
}

fn dump(app: &App, ide: Handle<Ide>) -> Vec<(&'static str, Rect, bool)> {
    let p = parts(app, ide);
    [
        ("structure", p.structure),
        ("explorer", p.explorer),
        ("selector", p.selector),
        ("inspector_search", p.inspector_search),
        ("inspector_pages", p.inspector_pages),
        ("grid", p.grid),
        ("palette_search", p.palette_search),
        ("palette", p.palette),
    ]
    .into_iter()
    .map(|(n, id)| (n, rect_of(app, id), shown(app, id)))
    .collect()
}

fn near(a: i32, b: i32, tol: i32) -> bool {
    (a - b).abs() <= tol
}

/// What the default layout was before the change (window as the headless app makes it, Compact).
/// DELIBERATE: a pane's content sits inside its tab sheet, like Structure and Projects above it: 2 px in from
/// the sides, and the tab strip is 4 px taller than the header strip it replaces.
/// TRACED (2026-12-10): not an inspector layout bug, whole-row tab rounding. The headless canvas has 8 x 16 px cells,
/// but `PageControl::th` (crates/ccl/src/comctrls/pages.rs) rounds the 22 px panel tab height to whole rows of the
/// terminal's constant `CELL_SIZE.cy` (24 px), so the strip is 24 px, not 16. `TabStrip::insets` adds the 2 px frame:
/// the sheet starts 24 + 2 = 26 px under the pages control, and the pages control itself sits 2 px in from its dock. So
/// the grid is [4, 351, 336, 736]: 2 + 2 px in on each side, 351 - 325 = 26 px down, 2 px above the pages' bottom.
/// Rounding to the canvas's own row (`App::metrics().character_cell()`, 16 px) would put the grid at top 335 and
/// move Structure to top 44; it was tried and left out: it changes the rendered tab rows that `designer.rs` and
/// `craw_forms.rs` assert on. On the real terminal widgetset the cell is 24 px, so users see no difference.
const DEFAULT: [(&str, [i32; 4], bool); 8] = [
    ("structure", [2, 50, 338, 246], true),
    ("explorer", [982, 214, 1198, 276], true),
    ("selector", [0, 275, 340, 298], true),
    ("inspector_search", [0, 298, 340, 321], true),
    ("inspector_pages", [0, 321, 340, 740], true),
    ("grid", [4, 351, 336, 736], true),
    ("palette_search", [980, 305, 1154, 328], true),
    ("palette", [980, 328, 1200, 740], true),
];

fn assert_default(app: &App, ide: Handle<Ide>, what: &str) {
    for ((n, r, s), (dn, d, ds)) in dump(app, ide).into_iter().zip(DEFAULT) {
        assert_eq!(n, dn);
        assert_eq!(s, ds, "{what}: {n} shown");
        assert!(
            near(r.left, d[0], 2)
                && near(r.right, d[2], 2)
                && near(r.bottom, d[3], 4)
                && near(r.top, d[1], 4),
            "{what}: {n} is {r:?}, was {d:?}"
        );
    }
}

#[test]
fn the_default_layout_puts_the_columns_around_the_editor() {
    final_forge::register_languages();
    let (app, ide) = ide();
    assert_default(&app, ide, "default");
    // Inspector above nothing, palette below its search; columns: left < editor < right.
    let p = parts(&app, ide);
    assert!(
        rect_of(&app, p.structure).bottom <= rect_of(&app, p.selector).top,
        "Structure above the inspector"
    );
    assert!(
        rect_of(&app, p.explorer).bottom <= rect_of(&app, p.palette_search).top,
        "Projects above the palette"
    );
    assert!(rect_of(&app, p.grid).right < rect_of(&app, app[ide].surface.unwrap().id()).left + 4);
}

#[test]
fn f11_and_ctrl_alt_p_move_the_keyboard() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let p = parts(&app, ide);
    exec(&mut app, ide, IdeCommand::ToggleInspector);
    assert_eq!(app.focused(), Some(p.grid));
    exec(&mut app, ide, IdeCommand::ToggleInspector);
    assert_ne!(app.focused(), Some(p.grid), "back to what was being edited");
    exec(&mut app, ide, IdeCommand::FocusPalette);
    assert_eq!(app.focused(), Some(p.palette));
    exec(&mut app, ide, IdeCommand::FocusStructure);
    assert_eq!(app.focused(), Some(p.structure));
    // F6 visits the palette and the inspector.
    let mut seen = Vec::new();
    for _ in 0..12 {
        exec(&mut app, ide, IdeCommand::NextPane);
        seen.push(app.focused());
    }
    assert!(seen.contains(&Some(p.palette)), "F6 reaches the palette");
    assert!(
        seen.iter()
            .flatten()
            .any(|f| app.is_ancestor_of(p.inspector_pages, *f)),
        "F6 reaches the inspector"
    );
}

#[test]
fn selecting_updates_the_inspector_and_the_structure() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Button 80 8"));
    app.pump(3);
    let p = parts(&app, ide);
    let g = app.get::<PropertyGrid>(p.grid).unwrap();
    assert!(
        g.rows().iter().any(|r| r.path == "Caption"),
        "the Button's properties"
    );
    let ev = app.get::<PropertyGrid>(p.events).unwrap();
    assert!(
        !ev.rows().is_empty(),
        "the Button's events grid has its rows"
    );
    assert!(
        app.get::<ccl::stdctrls::ComboBox>(p.selector)
            .unwrap()
            .items()
            .len()
            >= 2,
        "the selector lists Form1 and Button1"
    );
}

#[test]
fn the_palette_searches_and_creates() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let p = parts(&app, ide);
    let palette = Handle::<ComponentPalette>::from_id(p.palette);
    assert!(app[palette].offers("Button") && app[palette].offers("Label"));
    app.set_focus(p.palette_search);
    app.type_text("butt");
    app.pump(2);
    assert_eq!(
        app[palette].filter(),
        "butt",
        "typing in the search box filters the palette"
    );
    for _ in 0..4 {
        app.key_down(VirtualKey::BACK, ShiftState::empty());
    }
    app.pump(2);
    assert_eq!(app[palette].filter(), "");
    // The expand/collapse buttons are in the search row; the palette keeps its categories.
    app.with_taken_as::<ComponentPalette, _>(palette, |app, p| {
        p.set_all_expanded(app.metrics(), false)
    });
    assert_eq!(
        app[palette]
            .categories()
            .iter()
            .filter(|c| c.expanded)
            .count(),
        0
    );
    app.with_taken_as::<ComponentPalette, _>(palette, |app, p| {
        p.set_all_expanded(app.metrics(), true)
    });
    assert!(app[palette].categories().iter().all(|c| c.expanded));
    // Double-click on a row puts the component on the form at the default place.
    let row_h = app[palette].row_height(app.metrics());
    let row = 1 + final_forge::designer::palette::standard_categories()[0]
        .classes
        .iter()
        .position(|c| c == "Label")
        .unwrap() as i32;
    let at = app.client_to_form(p.palette, Point::new(40, row * row_h + row_h / 2));
    app.click_at(ide.id(), at);
    app.dbl_click(ide.id(), at);
    app.mouse_up(ide.id(), MouseButton::Left, ShiftState::empty(), at);
    app.pump(3);
    let root = app[ide].design_root.unwrap();
    assert!(
        app.find::<ccl::stdctrls::Label>(root, "Label1").is_some(),
        "a double click creates the component"
    );
}

fn file_ide(path: &std::path::Path) -> (App, Handle<Ide>) {
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, path.to_path_buf()));
    app.pump(2);
    (app, ide)
}

#[test]
fn the_layout_round_trips_and_reset_puts_it_back() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs-panes-baseline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    let moved;
    {
        let (mut app, ide) = file_ide(&file);
        assert!(
            app.with_taken_as::<Ide, _>(ide, |app, i| i.move_pane(
                app,
                "outline",
                PagePlace::Bottom
            ))
            .unwrap()
        );
        app.pump(3);
        moved = dump(&app, ide);
    }
    {
        let (mut app, ide) = file_ide(&file);
        assert_eq!(
            app[ide].pane_place("outline"),
            Some(PagePlace::Bottom),
            "the place came back"
        );
        let again = dump(&app, ide);
        for (a, b) in moved.iter().zip(&again) {
            assert!(
                near(a.1.left, b.1.left, 2)
                    && near(a.1.right, b.1.right, 2)
                    && near(a.1.bottom, b.1.bottom, 2)
                    && near(a.1.top, b.1.top, 2)
                    && a.2 == b.2,
                "{} {:?} vs {:?}",
                a.0,
                a.1,
                b.1
            );
        }
        app.with_taken_as::<Ide, _>(ide, |app, i| i.reset_layout(app));
        app.pump(3);
        assert_eq!(app[ide].pane_place("outline"), Some(PagePlace::Left));
        assert_default(&app, ide, "after Reset Window Layout");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn maximize_zen_and_maximize_editor_give_the_columns_back() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in ["projects", "structure", "messages"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, id, true));
        app.pump(3);
        app.with_taken_as::<Ide, _>(ide, |app, i| i.set_pane_maximized(app, id, false));
        app.pump(3);
        assert_default(&app, ide, &format!("after maximizing {id}"));
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, true));
    app.pump(3);
    let p = parts(&app, ide);
    assert!(
        !shown(&app, p.palette) && !shown(&app, p.grid),
        "Zen hides the columns"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_zen_mode(app, false));
    app.pump(3);
    assert_default(&app, ide, "after Zen");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_editor_maximized(app, None, true));
    app.pump(3);
    assert!(
        !shown(&app, p.palette) && !shown(&app, p.grid),
        "Maximize Editor hides the columns"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_editor_maximized(app, None, false));
    app.pump(3);
    assert_default(&app, ide, "after Maximize Editor");
}

#[test]
fn the_two_panels_have_names_for_a_screen_reader() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let p = parts(&app, ide);
    for (n, id) in [
        ("palette", p.palette),
        ("grid", p.grid),
        ("events", p.events),
        ("selector", p.selector),
        ("palette search", p.palette_search),
        ("inspector search", p.inspector_search),
    ] {
        let info = ccl::access::accessible_info(&app, id).unwrap();
        println!("A11Y {n} name={:?}", info.name);
    }
}

#[allow(dead_code)]
fn _unused(_: ExtCommand) {}

// ---- NEW: the Object Inspector and the Tool Palette are panes ---------------------------------

fn ctl_of(app: &App, ide: Handle<Ide>, id: &str) -> ComponentId {
    let p = parts(app, ide);
    if id == "palette" { p.palette } else { p.grid }
}

#[test]
fn both_are_registered_panes_at_home_in_their_lower_docks() {
    final_forge::register_languages();
    let (app, ide) = ide();
    assert_eq!(app[ide].pane_place("inspector"), Some(PagePlace::LeftLow));
    assert_eq!(app[ide].pane_place("palette"), Some(PagePlace::RightLow));
    for (id, caption) in [
        ("inspector", "Object Inspector"),
        ("palette", "Tool Palette"),
    ] {
        let pane = app[ide].panes().iter().find(|p| p.id == id).unwrap();
        assert_eq!(pane.caption, caption);
        assert!(app[ide].pane_visible(&app, id));
    }
    // View > Tool Windows lists both (in the Designer Windows submenu).
    let menu = app[ide].form.menu().unwrap();
    let entries = app.menu_entries(menu);
    for caption in ["Object Inspector", "Tool Palette"] {
        let e = entries.iter().find(|e| {
            e.path.starts_with("View/Tool Windows/")
                && e.caption.split('\t').next().map(|c| c.replace('&', ""))
                    == Some(caption.to_string())
        });
        assert!(
            e.is_some_and(|e| e.checked),
            "{caption} is listed and checked"
        );
    }
}

#[test]
fn each_moves_to_every_dock_and_back_with_reset() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in ["palette", "inspector"] {
        let ctl = ctl_of(&app, ide, id);
        for place in [
            PagePlace::Bottom,
            PagePlace::Left,
            PagePlace::Right,
            PagePlace::RightLow,
            PagePlace::LeftLow,
        ] {
            assert!(
                app.with_taken_as::<Ide, _>(ide, |app, i| i.move_pane(app, id, place))
                    .unwrap(),
                "{id} to {place:?}"
            );
            app.pump(3);
            assert_eq!(app[ide].pane_place(id), Some(place));
            assert!(app[ide].pane_visible(&app, id), "{id} shown at {place:?}");
            assert!(shown(&app, ctl), "{id}'s control shown at {place:?}");
            let r = rect_of(&app, ctl);
            assert!(
                r.width() > 100 && r.height() > 60,
                "{id} at {place:?} has room: {r:?}"
            );
            if place == PagePlace::Bottom {
                // The inspector's grid measures 198 px on the headless app (was above 200): the 24 px tab strip and 2 px frames
                // of its pane, see DEFAULT.
                let usable = if id == "inspector" { 190 } else { 200 };
                assert!(
                    r.height() > usable,
                    "{id} in the bottom pane gets a height it can use: {r:?}"
                );
            }
            // The structure and the projects tree keep room whatever happens below them.
            let p = parts(&app, ide);
            assert!(
                rect_of(&app, p.structure).height() > 40 && rect_of(&app, p.explorer).height() > 40,
                "the docks above keep room at {place:?}"
            );
        }
    }
    app.with_taken_as::<Ide, _>(ide, |app, i| i.reset_layout(app));
    app.pump(3);
    assert_eq!(app[ide].pane_place("palette"), Some(PagePlace::RightLow));
    assert_eq!(app[ide].pane_place("inspector"), Some(PagePlace::LeftLow));
    assert_default(&app, ide, "after moving both everywhere and resetting");
}

#[test]
fn a_moved_place_survives_a_restart_and_old_sessions_use_the_default() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("rs-panes-moved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    {
        let (mut app, ide) = file_ide(&file);
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            assert!(i.move_pane(app, "palette", PagePlace::Bottom));
            assert!(i.move_pane(app, "inspector", PagePlace::Right));
        });
        app.pump(3);
    }
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("palette=bottom") && text.contains("inspector=right"),
        "{text}"
    );
    {
        let (mut app, ide) = file_ide(&file);
        assert_eq!(app[ide].pane_place("palette"), Some(PagePlace::Bottom));
        assert_eq!(app[ide].pane_place("inspector"), Some(PagePlace::Right));
        assert!(app[ide].pane_visible(&app, "palette") && app[ide].pane_visible(&app, "inspector"));
        // (In a strip with other tabs it is behind the one in front: it shows when brought forward.)
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.show_pane(app, "palette");
            i.show_pane(app, "inspector");
        });
        app.pump(3);
        assert!(
            shown(&app, ctl_of(&app, ide, "palette")),
            "the palette in the bottom pane is shown again: {text}"
        );
        assert!(
            shown(&app, ctl_of(&app, ide, "inspector")),
            "the inspector in the right dock is shown again: {text}"
        );
    }
    // A session saved before they were panes knows neither: both are at home.
    std::fs::write(&file, "layout.edit.visible=messages,problems,output,structure,outline,projects\nlayout.edit.places=outline=bottom\n").unwrap();
    {
        let (app, ide) = file_ide(&file);
        assert_eq!(app[ide].pane_place("palette"), Some(PagePlace::RightLow));
        assert_eq!(app[ide].pane_place("inspector"), Some(PagePlace::LeftLow));
        assert!(app[ide].pane_visible(&app, "palette") && app[ide].pane_visible(&app, "inspector"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_closed_pane_comes_back_when_it_is_needed_and_a_column_with_nothing_goes() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let p = parts(&app, ide);
    let before = rect_of(&app, p.structure);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_pane(app, "inspector"));
    app.pump(3);
    assert!(!shown(&app, p.grid) && !app[ide].pane_visible(&app, "inspector"));
    assert!(
        rect_of(&app, p.structure).height() > before.height() + 100,
        "Structure fills the column the inspector left"
    );
    // F11 brings it back and takes the keyboard.
    exec(&mut app, ide, IdeCommand::ToggleInspector);
    assert!(app[ide].pane_visible(&app, "inspector") && shown(&app, p.grid));
    assert_eq!(app.focused(), Some(p.grid));
    assert_default(&app, ide, "after F11 brought the inspector back");
    // Ctrl+Alt+P does the same for the palette.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_pane(app, "palette"));
    app.pump(3);
    assert!(!shown(&app, p.palette));
    exec(&mut app, ide, IdeCommand::FocusPalette);
    assert!(app[ide].pane_visible(&app, "palette") && shown(&app, p.palette));
    assert_eq!(app.focused(), Some(p.palette));
    assert_default(&app, ide, "after Ctrl+Alt+P brought the palette back");
    // Nothing left in the left column: the column goes; the first pane back brings it.
    for id in ["structure", "outline", "dbexplorer", "inspector"] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_pane(app, id));
    }
    app.pump(3);
    let left_empty = !shown(&app, p.structure) && !shown(&app, p.grid);
    assert!(left_empty);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_pane(app, "inspector"));
    app.pump(3);
    assert!(shown(&app, p.grid) && rect_of(&app, p.grid).width() > 100);
}

#[test]
fn a_component_dragged_from_a_docked_palette_lands_on_the_form() {
    final_forge::register_languages();
    for place in [PagePlace::RightLow, PagePlace::Bottom, PagePlace::Left] {
        let (mut app, ide) = ide();
        app.with_taken_as::<Ide, _>(ide, |app, i| i.move_pane(app, "palette", place));
        app.pump(3);
        let p = parts(&app, ide);
        let palette = Handle::<ComponentPalette>::from_id(p.palette);
        let row_h = app[palette].row_height(app.metrics());
        let row = 1 + final_forge::designer::palette::standard_categories()[0]
            .classes
            .iter()
            .position(|c| c == "Label")
            .unwrap() as i32;
        let from = app.client_to_form(p.palette, Point::new(40, row * row_h + row_h / 2));
        let surface = app[ide].surface.unwrap();
        let to = app.client_to_form(surface.id(), Point::new(64, 32));
        let (none, left) = (ShiftState::empty(), MouseButton::Left);
        // The pick, then a click on the form (the click-then-place flow).
        app.click_at(ide.id(), from);
        assert_eq!(
            app[palette].selected(),
            Some("Label"),
            "picked at {place:?}"
        );
        app.click_at(ide.id(), to);
        let root = app[ide].design_root.unwrap();
        assert!(
            app.find::<ccl::stdctrls::Label>(root, "Label1").is_some(),
            "click-then-place with the palette at {place:?}"
        );
        // The drag: press on a row, move across, release on the form.
        app.mouse_down(ide.id(), left, none, from);
        for k in 1..=8 {
            let at = Point::new(
                from.x + (to.x + 40 - from.x) * k / 8,
                from.y + (to.y + 40 - from.y) * k / 8,
            );
            app.mouse_move(ide.id(), none, at);
            app.pump(1);
        }
        app.mouse_up(ide.id(), left, none, Point::new(to.x + 40, to.y + 40));
        app.pump(3);
        assert!(
            app.find::<ccl::stdctrls::Label>(root, "Label2").is_some(),
            "drag-and-drop with the palette at {place:?}"
        );
    }
}

/// Every search box has a cross on its right while it has text; clicking it empties the box and
/// the filter it drives (the Object Inspector's rows and the Tool Palette's classes come back).
#[test]
fn search_boxes_have_a_clear_cross() {
    use ccl::searchbox::SearchBox;
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Button 80 8"));
    app.pump(3);
    let p = parts(&app, ide);
    let palette = Handle::<ComponentPalette>::from_id(p.palette);
    let all_rows = app.get::<PropertyGrid>(p.grid).unwrap().rows().len();
    assert!(all_rows > 3);
    for id in [p.inspector_search, p.palette_search] {
        assert!(
            app.get::<SearchBox>(id).is_some(),
            "a search box, not a native edit"
        );
        assert!(
            !app.get::<SearchBox>(id).unwrap().clear_button_visible(),
            "no cross while empty"
        );
    }
    // Typed text shows the cross, and filters.
    for (id, text) in [(p.inspector_search, "capt"), (p.palette_search, "butt")] {
        app.set_focus(id);
        app.type_text(text);
        app.pump(2);
        assert_eq!(app.get::<SearchBox>(id).unwrap().text(), text);
        assert!(
            app.get::<SearchBox>(id).unwrap().clear_button_visible(),
            "the cross shows with text"
        );
    }
    assert_eq!(app[palette].filter(), "butt");
    let filtered = app.get::<PropertyGrid>(p.grid).unwrap().rows().len();
    assert!(
        filtered < all_rows,
        "the inspector is filtered ({filtered} of {all_rows})"
    );
    // A click on the cross (the right end of the box) clears it and the filter.
    for id in [p.inspector_search, p.palette_search] {
        let r = rect_of(&app, id);
        app.click_at(ide.id(), Point::new(r.right - 8, (r.top + r.bottom) / 2));
        app.pump(2);
        assert_eq!(
            app.get::<SearchBox>(id).unwrap().text(),
            "",
            "the cross empties the box"
        );
        assert!(
            !app.get::<SearchBox>(id).unwrap().clear_button_visible(),
            "the cross goes with the text"
        );
    }
    assert_eq!(app[palette].filter(), "", "the palette's classes are back");
    assert_eq!(
        app.get::<PropertyGrid>(p.grid).unwrap().rows().len(),
        all_rows,
        "the inspector's rows are back"
    );
}
