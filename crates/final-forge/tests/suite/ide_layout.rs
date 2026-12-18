//! The IDE's window layout (`designer/ide/layout.rs`): tool windows shown
//! and hidden, View > Tool Windows, the edit and debug layouts and their
//! memory, the tab strips' overflow, and the features' hooks for built-in
//! commands, document pages and the Projects tree.

use ccl::comctrls::{PageControl, TabSheet, TreeView};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::{self, IdeFeature, TreeDecoration};
use final_forge::designer::ide::layout::LayoutMode;
use final_forge::designer::ide::{Ide, IdeCommand};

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

fn visible(app: &App, ide: Handle<Ide>, id: &str) -> bool {
    app[ide].pane_visible(app, id)
}

#[test]
fn opening_a_view_from_the_menu_shows_it_and_moves_the_keyboard_into_it() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in ["todo", "tasks", "problems"] {
        assert!(
            app[ide].panes().iter().any(|p| p.id == id),
            "{id} is a view"
        );
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_tool_window(app, id));
        app.sync();
        assert!(visible(&app, ide, id), "{id} shown");
        let sheet = app[ide].panes().iter().find(|p| p.id == id).unwrap().sheet;
        let focused = app
            .focused()
            .unwrap_or_else(|| panic!("{id}: nothing has the keyboard"));
        assert!(
            app.is_ancestor_of(sheet, focused),
            "{id}: the keyboard is inside the view"
        );
    }
    // Show View... is a command of the View menu.
    let shows: Vec<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| c.name.clone())
        .filter(|n| n.contains("Show"))
        .collect();
    assert!(shows.iter().any(|n| n == "View: Show View"), "{shows:?}");
}

#[test]
fn tool_windows_show_on_use_and_close_to_view_tool_windows() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let ids: Vec<String> = app[ide].panes().iter().map(|p| p.id.clone()).collect();
    for want in [
        "messages",
        "output",
        "search",
        "problems",
        "debug.console",
        "debug.locals",
        "debug.stack",
        "references",
        "tests",
        "terminal",
        "structure",
        "outline",
        "projects",
        "scm",
    ] {
        assert!(ids.iter().any(|i| i == want), "{want} in {ids:?}");
    }
    // Editing: the build's panes; the debugger's and the on-demand ones hidden.
    assert!(
        visible(&app, ide, "messages")
            && visible(&app, ide, "problems")
            && visible(&app, ide, "output")
    );
    assert!(
        !visible(&app, ide, "debug.locals")
            && !visible(&app, ide, "search")
            && !visible(&app, ide, "tests")
    );
    assert!(
        visible(&app, ide, "structure")
            && visible(&app, ide, "outline")
            && visible(&app, ide, "projects")
    );
    // First use shows a pane; its tab's close box hides it again.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "references"));
    assert!(visible(&app, ide, "references"));
    let bottom = app[ide].bottom_pages.unwrap();
    let sheet = app[ide]
        .panes()
        .iter()
        .find(|p| p.id == "references")
        .unwrap()
        .sheet;
    assert_eq!(app[bottom].active_page(), Some(sheet));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_page(app, "references"));
    assert!(!visible(&app, ide, "references"));
    assert_ne!(
        app[bottom].active_page(),
        Some(sheet),
        "another page came forward"
    );
    assert!(!app.get::<TabSheet>(sheet).unwrap().tab_visible());
    // View > Tool Windows lists every pane, checked while shown.
    let menu = app[ide].form.menu().unwrap();
    let entries = app.menu_entries(menu);
    let tool: Vec<_> = entries
        .iter()
        .filter(|e| e.path.starts_with("View/Tool Windows/") && !e.separator)
        .collect();
    for caption in [
        "Messages",
        "Output",
        "Search Results",
        "Problems",
        "Locals",
        "Call Stack",
        "Breakpoints",
        "Debug Console",
        "Terminal",
        "Test Explorer",
        "Structure",
        "Outline",
        "Projects",
        "Source Control",
    ] {
        assert!(
            tool.iter()
                .any(|e| e.caption.split('\t').next() == Some(caption)),
            "{caption} in {:?}",
            tool.iter().map(|e| &e.caption).collect::<Vec<_>>()
        );
    }
    let item = |app: &App, c: &str| {
        app.menu_entries(menu)
            .into_iter()
            .find(|e| {
                e.path.starts_with("View/Tool Windows/") && e.caption.split('\t').next() == Some(c)
            })
            .unwrap()
    };
    assert!(item(&app, "Messages").checked && !item(&app, "Locals").checked);
    assert!(
        item(&app, "Problems").shortcut.contains("M")
            || item(&app, "Problems").caption.contains("Ctrl+M"),
        "{:?}",
        item(&app, "Problems")
    );
    // Its item shows a hidden pane.
    let locals = item(&app, "Locals").id;
    app.menu_click(locals);
    assert!(
        visible(&app, ide, "debug.locals"),
        "pinned to the edit layout"
    );
    assert!(item(&app, "Locals").checked);
}

#[test]
fn a_debug_session_brings_its_layout_and_each_layout_is_remembered() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert_eq!(app[ide].layout_mode(), LayoutMode::Edit);
    let pane_h = |app: &App| {
        app.control(app[ide].messages_pane.unwrap().id())
            .unwrap()
            .ctl()
            .height()
    };
    let edit_h = pane_h(&app);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Debug));
    for id in [
        "debug.console",
        "debug.locals",
        "debug.watches",
        "debug.stack",
        "debug.breakpoints",
        "output",
    ] {
        assert!(visible(&app, ide, id), "{id} while debugging");
    }
    assert!(
        !visible(&app, ide, "problems"),
        "the debug layout leaves out the editing panes"
    );
    assert!(
        app.control(app[ide].messages_pane.unwrap().id())
            .unwrap()
            .ctl()
            .visible(),
        "the bottom pane opens"
    );
    assert!(
        pane_h(&app) > edit_h,
        "taller for the variables and the stack: {} vs {edit_h}",
        pane_h(&app)
    );
    // Changes in the debug layout stay in it.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.hide_page(app, "debug.watches"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Edit));
    assert!(!visible(&app, ide, "debug.locals") && !visible(&app, ide, "debug.console"));
    assert!(visible(&app, ide, "problems") && visible(&app, ide, "messages"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Debug));
    assert!(
        visible(&app, ide, "debug.locals") && !visible(&app, ide, "debug.watches"),
        "the debug layout as it was left"
    );
    let saved = app[ide].mode_layout(LayoutMode::Edit);
    assert!(
        saved.visible.contains(&"problems".to_string())
            && saved.hidden.contains(&"debug.locals".to_string())
    );
    // Reset Window Layout: the defaults again.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ResetLayout));
    assert!(visible(&app, ide, "debug.watches"));
}

#[test]
fn the_bottom_strip_scrolls_and_lists_its_tabs_in_a_narrow_window() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    for id in [
        "search",
        "references",
        "tests",
        "terminal",
        "git",
        "assistant",
        "debug.console",
        "debug.locals",
        "debug.watches",
        "debug.stack",
        "debug.breakpoints",
    ] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
    }
    app.control_mut(ide.id())
        .unwrap()
        .ctl_mut()
        .set_size(1024, 700);
    app.sync();
    let bottom = app[ide].bottom_pages.unwrap();
    let pc = &app[bottom];
    let b = pc.strip_buttons(&app);
    assert!(b.list.is_some(), "the tab list button");
    assert!(
        b.scroll.is_some(),
        "too many tabs for {} pixels: scroll buttons",
        pc.ctl.width()
    );
    // The active tab (the last shown) is scrolled into view.
    let active = pc.active_page().unwrap();
    let rects = pc.tab_rects(&app, app.metrics());
    let r = rects.iter().find(|(p, _)| *p == active).unwrap().1;
    assert!(
        r.width() > 0 && r.right <= b.scroll.unwrap().0.left,
        "{r:?}"
    );
    assert!(pc.first_visible_tab(&app) > 0);
    let list = pc.tab_list(&app);
    assert_eq!(list.len(), rects.len());
    assert!(list.iter().any(|t| t.1 == "Messages") && list.iter().filter(|t| t.2).count() == 1);
    app.with_taken_as::<PageControl, _>(bottom, |app, pc| pc.scroll_tabs(app, -100));
    assert_eq!(app[bottom].first_visible_tab(&app), 0);
}

#[test]
fn tool_windows_dock_left_right_or_bottom_and_stay_there() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::PagePlace;
    let dir = std::env::temp_dir().join(format!("ccl-ide-layout-dock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    let _ = std::fs::remove_file(&file);
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    let sheet = |app: &App, id: &str| app[ide].panes().iter().find(|p| p.id == id).unwrap().sheet;
    let parent = |app: &App, id: &str| app.control(sheet(app, id)).unwrap().ctl().parent();
    let bottom = app[ide].bottom_pages.unwrap();
    let (left, right) = (
        parent(&app, "outline").unwrap(),
        parent(&app, "projects").unwrap(),
    );
    let pages = |app: &App, pc: ComponentId| app[Handle::<PageControl>::from_id(pc)].pages(app);
    assert_eq!(app[ide].pane_place("outline"), Some(PagePlace::Left));
    // Outline to the bottom: a tab there, shown and forward.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.move_pane(app, "outline", PagePlace::Bottom))
            .unwrap()
    );
    app.sync();
    assert_eq!(parent(&app, "outline"), Some(bottom.id()));
    assert_eq!(app[ide].pane_place("outline"), Some(PagePlace::Bottom));
    assert!(visible(&app, ide, "outline"));
    assert_eq!(app[bottom].active_page(), Some(sheet(&app, "outline")));
    assert!(!pages(&app, left).contains(&sheet(&app, "outline")));
    // Messages to the right dock; showing it (as a build does) shows it there.
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.move_pane(app, "messages", PagePlace::Right))
            .unwrap()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "messages"));
    app.sync();
    assert_eq!(parent(&app, "messages"), Some(right));
    assert_eq!(
        app[Handle::<PageControl>::from_id(right)].active_page(),
        Some(sheet(&app, "messages"))
    );
    // A new window with the same settings docks them where they were left.
    let (mut app2, ide2) = self::ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, file.clone()));
    app2.sync();
    assert_eq!(app2[ide2].pane_place("outline"), Some(PagePlace::Bottom));
    assert_eq!(app2[ide2].pane_place("messages"), Some(PagePlace::Right));
    let outline2 = app2[ide2]
        .panes()
        .iter()
        .find(|p| p.id == "outline")
        .unwrap()
        .sheet;
    assert!(
        app2[app2[ide2].bottom_pages.unwrap()]
            .pages(&app2)
            .contains(&outline2)
    );
    // Reset Layout puts them back home.
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.reset_layout(app));
    app2.sync();
    assert_eq!(app2[ide2].pane_place("outline"), Some(PagePlace::Left));
    assert_eq!(app2[ide2].pane_place("messages"), Some(PagePlace::Bottom));
    let left2 = app2[ide2]
        .panes()
        .iter()
        .find(|p| p.id == "structure")
        .map(|p| app2.control(p.sheet).unwrap().ctl().parent().unwrap())
        .unwrap();
    assert!(pages(&app2, left2).contains(&outline2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Default)]
struct Hooks {
    resets: usize,
}

impl IdeFeature for Hooks {
    fn id(&self) -> &'static str {
        "layout-hooks"
    }
    fn claim_command(&mut self, _ide: &mut Ide, _app: &mut App, cmd: IdeCommand) -> bool {
        if cmd == IdeCommand::ProgramReset {
            self.resets += 1;
            return true;
        }
        false
    }
    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        assert!(
            ide.editor_pages.is_some(),
            "every control exists when features set up"
        );
    }
}

#[test]
fn features_claim_built_in_commands_and_decorate_the_projects_tree() {
    final_forge::register_languages();
    features::set_extra_features(Some(|| vec![Box::new(Hooks::default())]));
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    features::set_extra_features(None);
    app.show_form(ide);
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ProgramReset));
    assert_eq!(app[ide].feature::<Hooks>().unwrap().resets, 1);
    // The Projects tree: a folder with a file, decorated.
    let dir = std::env::temp_dir().join(format!("rs_layout_tree_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"rs_layout_tree\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src").join("main.rs"), "fn main() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_project_root(app, Some(dir.clone())));
    let red = Color::Rgb(200, 0, 0);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_tree_decorations(
            app,
            "test",
            vec![(
                dir.join("src").join("main.rs"),
                TreeDecoration {
                    color: Some(red),
                    bold: true,
                },
            )],
        )
    });
    let tv = app[ide].explorer.unwrap();
    let t = app.get::<TreeView>(tv).unwrap();
    let node = t
        .items()
        .iter_depth_first()
        .map(|(n, _)| t.items().get(n).unwrap())
        .find(|n| n.text == "main.rs")
        .expect("main.rs in the tree");
    assert_eq!((node.font_color, node.bold), (Some(red), true));
    assert_eq!(
        app[ide]
            .tree_decoration(&dir.join("src").join("main.rs"))
            .and_then(|d| d.color),
        Some(red)
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_tree_decorations(app, "test", Vec::new())
    });
    let t = app.get::<TreeView>(tv).unwrap();
    let node = t
        .items()
        .iter_depth_first()
        .map(|(n, _)| t.items().get(n).unwrap())
        .find(|n| n.text == "main.rs")
        .unwrap();
    assert_eq!(node.font_color, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Eclipse-style docking: a pane's tab dragged to another place docks it
/// there (the strip under the mouse shows where while dragging); a click
/// only selects; a drop elsewhere leaves it; inside its strip the tab moves
/// among the others.  Each layout mode keeps its own places and order.
/// A right-click on a pane's tab shows its menu (Dock To, Close).  The menu
/// was made but never shown: the IDE looked for its form with `parent_form`
/// while the IDE itself was taken out of the app, and found none.
#[test]
fn right_clicking_a_tab_shows_its_menu_and_the_tab_list_button_its_list() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.sync();
    let form = ide.id();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, "debug.console"));
    app.sync();
    let pane = app[ide]
        .panes()
        .iter()
        .find(|p| p.id == "debug.console")
        .cloned()
        .unwrap();
    let pc = app.control(pane.sheet).unwrap().ctl().parent().unwrap();
    let tab = app[Handle::<PageControl>::from_id(pc)]
        .tab_rects(&app, app.metrics())
        .into_iter()
        .find(|t| t.0 == pane.sheet)
        .unwrap()
        .1;
    let o = app[Handle::<PageControl>::from_id(pc)].client_origin();
    let at = app.client_to_form(
        pc,
        Point::new(
            (tab.left + tab.right) / 2 - o.x,
            (tab.top + tab.bottom) / 2 - o.y,
        ),
    );
    assert_eq!(app[ide].tab_menu_popups(), 0);
    app.mouse_down(form, MouseButton::Right, ShiftState::empty(), at);
    app.mouse_up(form, MouseButton::Right, ShiftState::empty(), at);
    app.pump(3);
    assert_eq!(app[ide].tab_menu_popups(), 1, "the tab's menu is shown");
    let captions = app[ide].tab_menu_captions(&app);
    assert!(
        captions.iter().any(|c| c == "Dock To") && captions.iter().any(|c| c.starts_with("Close ")),
        "{captions:?}"
    );
}

#[test]
fn dragging_a_tab_docks_its_pane_where_it_is_dropped() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::PagePlace;
    let dir = std::env::temp_dir().join(format!("ccl-ide-layout-drag-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.txt");
    let _ = std::fs::remove_file(&file);
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Debug));
    app.sync();
    let form = ide.id();
    let sheet = |app: &App, id: &str| app[ide].panes().iter().find(|p| p.id == id).unwrap().sheet;
    let strip = |app: &App, place| app[ide].pane_strip(place).unwrap();
    let (bottom, right) = (
        strip(&app, PagePlace::Bottom),
        strip(&app, PagePlace::Right),
    );
    // The middle of a pane's tab, in the form's coordinates.
    let tab_at = |app: &mut App, id: &str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
        app.sync();
        let s = sheet(app, id);
        let pc = app[ide]
            .panes()
            .iter()
            .find(|p| p.id == id)
            .map(|p| app.control(p.sheet).unwrap().ctl().parent().unwrap())
            .unwrap();
        let p = app[Handle::<PageControl>::from_id(pc)]
            .tab_rects(app, app.metrics())
            .into_iter()
            .find(|t| t.0 == s)
            .unwrap()
            .1;
        let o = app[Handle::<PageControl>::from_id(pc)].client_origin();
        app.client_to_form(
            pc,
            Point::new((p.left + p.right) / 2 - o.x, (p.top + p.bottom) / 2 - o.y),
        )
    };
    let centre_of = |app: &App, id: ComponentId| {
        let c = app.control(id).unwrap().ctl();
        let b = c.bounds();
        app.client_to_form(
            c.parent().unwrap(),
            Point::new(b.left + b.width() / 2, b.top + b.height() / 2),
        )
    };
    let (none, left) = (ShiftState::empty(), MouseButton::Left);

    // A click on Locals' tab only selects it.
    let at = tab_at(&mut app, "debug.console");
    let locals = tab_at(&mut app, "debug.locals");
    app.mouse_down(form, left, none, at);
    app.mouse_up(form, left, none, at);
    app.pump(2);
    assert_eq!(
        app[ide].pane_place("debug.console"),
        Some(PagePlace::Bottom)
    );
    assert_eq!(
        app[bottom].active_page(),
        Some(sheet(&app, "debug.console"))
    );

    // Dragged over the right column: the right strip shows where; dropped:
    // Locals is a tab there.
    let target = centre_of(&app, right.id());
    app.mouse_down(form, left, none, locals);
    app.mouse_move(form, none, Point::new(locals.x + 3, locals.y));
    app.mouse_move(form, none, target);
    app.pump(2);
    assert!(
        app[right].drop_hint().is_some(),
        "the right strip shows the drop"
    );
    assert!(app[bottom].drop_hint().is_none());
    app.mouse_up(form, left, none, target);
    app.pump(2);
    assert_eq!(app[ide].pane_place("debug.locals"), Some(PagePlace::Right));
    assert!(
        app[right]
            .pages(&app)
            .contains(&sheet(&app, "debug.locals"))
    );
    assert_eq!(app[right].active_page(), Some(sheet(&app, "debug.locals")));
    assert!(
        app[right].drop_hint().is_none(),
        "the hint goes with the drag"
    );
    // The status names the real menu item.
    assert!(
        app[ide].last_message.contains("View > Reset Window Layout")
            && !app[ide].last_message.contains("Window > Reset Layout"),
        "{}",
        app[ide].last_message
    );
    assert!(
        app[ide]
            .feature_setting("layout.debug.places")
            .unwrap_or_default()
            .contains("debug.locals=right")
    );
    assert!(
        !app[ide]
            .feature_setting("layout.edit.places")
            .unwrap_or_default()
            .contains("debug.locals"),
        "the edit layout is its own"
    );

    // Dropped over the editors: nothing moves.
    let editors = app[ide].editor_pages.unwrap().id();
    let watches = tab_at(&mut app, "debug.watches");
    app.mouse_down(form, left, none, watches);
    app.mouse_move(form, none, Point::new(watches.x + 3, watches.y));
    let middle = centre_of(&app, editors);
    app.mouse_move(form, none, middle);
    app.mouse_up(form, left, none, middle);
    app.pump(2);
    assert_eq!(
        app[ide].pane_place("debug.watches"),
        Some(PagePlace::Bottom)
    );
    assert!(
        app[ide].last_message.contains("not moved"),
        "{}",
        app[ide].last_message
    );

    // Inside its strip: Watches before the Debug Console.
    let console = tab_at(&mut app, "debug.console");
    let watches = tab_at(&mut app, "debug.watches");
    app.mouse_down(form, left, none, watches);
    app.mouse_move(form, none, Point::new(watches.x + 3, watches.y + 1));
    let before_console = Point::new(console.x - 1, console.y);
    app.mouse_move(form, none, before_console);
    app.mouse_up(form, left, none, before_console);
    app.pump(2);
    let order = app[bottom].pages(&app);
    let (w, c) = (
        order
            .iter()
            .position(|p| *p == sheet(&app, "debug.watches"))
            .unwrap(),
        order
            .iter()
            .position(|p| *p == sheet(&app, "debug.console"))
            .unwrap(),
    );
    assert!(w < c, "Watches went before the Debug Console");
    assert!(
        app[ide]
            .feature_setting("layout.debug.order")
            .unwrap_or_default()
            .starts_with("bottom=")
    );

    // The edit layout has Locals at home; the debug layout brings it back right.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Edit));
    app.sync();
    assert_eq!(app[ide].pane_place("debug.locals"), Some(PagePlace::Bottom));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_layout_mode(app, LayoutMode::Debug));
    app.sync();
    assert_eq!(app[ide].pane_place("debug.locals"), Some(PagePlace::Right));
    // A new window with the same settings, in a debug session: the same.
    let (mut app2, ide2) = self::ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, file.clone()));
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.set_layout_mode(app, LayoutMode::Debug));
    app2.sync();
    assert_eq!(
        app2[ide2].pane_place("debug.locals"),
        Some(PagePlace::Right)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
