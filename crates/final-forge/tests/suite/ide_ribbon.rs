//! The IDE's ribbon: opt-in (the classic menu bar is the default) on the graphical front ends, with the
//! menu bar hidden while it shows; the `ribbon` setting and View > Appearance > Ribbon switch it live, every menu command is reachable from some
//! tab, buttons run the registry's commands and show its state, and the menu shortcuts, the Alt
//! key tips and the terminal IDE behave as before.

use std::path::PathBuf;

use ccl::extra::CodeEdit;
use ccl::prelude::*;
use ccl::ribbon::Ribbon;
use ccl::widgetset::NoGui;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::catalog::CatalogEntry;
use final_forge::designer::ide::ribbon_ui::{ALL_COMMANDS, ribbon_tabs};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::l10n;

fn settings_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ide_ribbon_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A graphical-front-end IDE with the ribbon switched on: `ribbon=on` is seeded into a fresh settings
/// directory (an existing settings file is left as it is, so restarts keep the saved choice).
fn open(dir: &std::path::Path) -> (App, Handle<Ide>) {
    let file = dir.join("settings.txt");
    if !file.exists() {
        std::fs::write(&file, "ribbon=on\n").unwrap();
    }
    open_classic(dir)
}

/// A graphical-front-end IDE reading the settings in `dir`, exactly as they are (the default: menu bar).
fn open_classic(dir: &std::path::Path) -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    final_forge::register_languages();
    let mut app = App::new(Box::new(NoGui::pixel()));
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    app.show_form(ide);
    app.sync();
    (app, ide)
}

/// Runs `cmd` and lets the application settle (an idle pass, as the message loop does).
fn run(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    execute(app, ide, cmd);
    app.idle();
    app.sync();
}

/// Runs `cmd` with no idle pass after it (idle work such as the welcome hint posts its own status).
fn execute(app: &mut App, ide: Handle<Ide>, cmd: IdeCommand) {
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, cmd));
    app.sync();
}

fn ribbon(app: &App, ide: Handle<Ide>) -> Handle<Ribbon> {
    app[ide].ribbon.expect("a graphical front end has a ribbon")
}

fn catalog(app: &App, ide: Handle<Ide>) -> Vec<CatalogEntry> {
    app[ide].command_catalog(app)
}

fn item_ids(app: &App, r: Handle<Ribbon>) -> Vec<String> {
    app[r]
        .tabs()
        .iter()
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.items)
        .map(|i| i.id.clone())
        .collect()
}

fn item_state(app: &App, r: Handle<Ribbon>, id: &str) -> Option<(bool, bool)> {
    app[r]
        .tabs()
        .iter()
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.items)
        .find(|i| i.id == id)
        .map(|i| (i.enabled, i.checked))
}

fn entry(id: &str, menu_path: &str) -> CatalogEntry {
    let caption = menu_path
        .rsplit(" > ")
        .next()
        .unwrap_or_default()
        .to_string();
    CatalogEntry {
        id: id.into(),
        name: format!("X: {caption}"),
        caption,
        menu_path: menu_path.into(),
        shortcut: ShortCut::none(),
        enabled: true,
        reason: "",
        checked: None,
        in_menu: !menu_path.is_empty(),
        action: final_forge::designer::ide::catalog::CatalogAction::Command(IdeCommand::New),
    }
}

#[test]
fn the_default_start_shows_the_menu_bar_and_no_ribbon() {
    let (app, ide) = open_classic(&settings_dir("default"));
    assert!(!app[ide].ribbon_on());
    assert!(!app[ide].settings.ribbon);
    assert!(!app[ribbon(&app, ide)].ctl.visible());
    assert!(app[ide].form.menu_bar_visible());
}

#[test]
fn ribbon_on_in_the_settings_file_starts_with_the_ribbon() {
    let dir = settings_dir("on");
    std::fs::write(dir.join("settings.txt"), "ribbon=on\n").unwrap();
    let (app, ide) = open_classic(&dir);
    assert!(app[ide].ribbon_on());
    assert!(app[ribbon(&app, ide)].ctl.visible());
    assert!(!app[ide].form.menu_bar_visible());
    assert!(
        app[ide].form.menu().is_some(),
        "the menu stays, so its shortcuts keep working"
    );
}

#[test]
fn an_old_ribbon_off_line_still_loads_as_the_menu_bar() {
    let dir = settings_dir("old_off");
    std::fs::write(dir.join("settings.txt"), "ribbon=off\n").unwrap();
    let (app, ide) = open_classic(&dir);
    assert!(!app[ide].ribbon_on());
    assert!(app[ide].form.menu_bar_visible());
}

#[test]
fn toggle_ribbon_switches_live_saves_and_comes_back_after_a_restart() {
    let dir = settings_dir("toggle");
    let file = dir.join("settings.txt");
    let (mut app, ide) = open_classic(&dir);
    execute(&mut app, ide, IdeCommand::ToggleRibbon);
    assert!(app[ide].ribbon_on());
    assert!(!app[ide].form.menu_bar_visible());
    assert!(app[ribbon(&app, ide)].ctl.visible());
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("ribbon=on\n")
    );
    assert!(
        app[ide].last_message.contains("Ribbon on"),
        "{}",
        app[ide].last_message
    );

    let (restarted, ide2) = open_classic(&dir);
    assert!(restarted[ide2].ribbon_on(), "the choice survives a restart");

    run(&mut app, ide, IdeCommand::ToggleRibbon);
    assert!(!app[ide].ribbon_on());
    assert!(app[ide].form.menu_bar_visible());
    assert!(
        !std::fs::read_to_string(&file).unwrap().contains("ribbon"),
        "only on is written"
    );
}

#[test]
fn view_ribbon_is_in_the_registry_checked_when_the_ribbon_is_on() {
    let (mut app, ide) = open(&settings_dir("registry"));
    let find = |app: &App| {
        catalog(app, ide)
            .into_iter()
            .find(|e| e.id == "ToggleRibbon")
            .unwrap()
    };
    let e = find(&app);
    assert_eq!(e.menu_path, "View > Appearance > Ribbon");
    assert_eq!(e.checked, Some(true));
    run(&mut app, ide, IdeCommand::ToggleRibbon);
    assert_eq!(find(&app).checked, Some(false));
}

#[test]
fn every_menu_command_of_the_registry_is_on_some_ribbon_tab() {
    let (app, ide) = open(&settings_dir("coverage"));
    let ids = item_ids(&app, ribbon(&app, ide));
    let missing: Vec<String> = catalog(&app, ide)
        .into_iter()
        .filter(|e| e.in_menu && !ids.contains(&e.id))
        .map(|e| e.menu_path)
        .collect();
    assert!(
        missing.is_empty(),
        "menu commands with no place on the ribbon: {missing:?}"
    );
}

#[test]
fn a_command_goes_to_its_curated_place_else_to_the_all_commands_group_of_its_menus_tab() {
    let tabs = ribbon_tabs(&[
        entry("Save", "File > Save"),
        entry("Ext.Odd", "File > Odd Thing"),
        entry("Ext.Hmm", "Tools > Hmm"),
        entry("Ext.Test", "Test > Run Something"),
        entry("Ext.Window", "Window > Arrange Something"),
        entry("Ext.Db", "File > Database > Something"),
        entry("Palette.Only", ""),
        CatalogEntry {
            name: "SQL: Do Something".into(),
            ..entry("Palette.Sql", "")
        },
    ]);
    let place = |id: &str| {
        tabs.iter().find_map(|t| {
            t.groups
                .iter()
                .find(|g| g.items.iter().any(|i| i.id == id))
                .map(|g| (t.id.clone(), g.caption.clone()))
        })
    };
    assert_eq!(place("Save"), Some(("file".into(), "Save".into())));
    assert_eq!(place("Ext.Odd"), Some(("file".into(), ALL_COMMANDS.into())));
    assert_eq!(
        place("Ext.Hmm"),
        Some(("tools".into(), ALL_COMMANDS.into()))
    );
    assert_eq!(
        place("Ext.Test"),
        Some(("debug".into(), ALL_COMMANDS.into())),
        "the Test menu goes with debugging"
    );
    assert_eq!(
        place("Ext.Window"),
        Some(("view".into(), ALL_COMMANDS.into())),
        "the Window menu goes with the other window commands"
    );
    assert_eq!(
        place("Ext.Db"),
        Some(("data".into(), ALL_COMMANDS.into())),
        "a Database submenu goes to the Data tab"
    );
    assert_eq!(
        place("Palette.Only"),
        None,
        "a palette-only command has no menu path to place"
    );
    assert_eq!(
        place("Palette.Sql"),
        Some(("data".into(), ALL_COMMANDS.into())),
        "a palette-only command of a tab's prefix joins its All commands"
    );
}

#[test]
fn a_ribbon_button_runs_the_command_its_menu_item_runs() {
    let (mut app, ide) = open(&settings_dir("button"));
    let r = ribbon(&app, ide);
    let before = app[ide].command_checked(&app, IdeCommand::ToggleMessages);
    app[r].select_tab("view");
    app.sync();
    let at = app[r]
        .item_rect(&app, "ToggleMessages")
        .expect("Bottom Pane is on the View tab");
    let origin = app[r].ctl.bounds();
    let form = ide.id();
    app.click_at(
        form,
        Point::new(
            origin.left + at.left + at.width() / 2,
            origin.top + at.top + at.height() / 2,
        ),
    );
    app.idle();
    app.sync();
    assert_ne!(
        app[ide].command_checked(&app, IdeCommand::ToggleMessages),
        before,
        "the click ran the command"
    );
    assert_eq!(
        item_state(&app, r, "ToggleMessages").map(|s| s.1),
        Some(!before),
        "and the button shows the new state"
    );
}

/// Every ribbon button shows what the registry says now.
fn assert_ribbon_follows_registry(app: &App, ide: Handle<Ide>) {
    let r = ribbon(app, ide);
    let wrong: Vec<String> = catalog(app, ide)
        .into_iter()
        .filter_map(|e| {
            let shown = item_state(app, r, &e.id)?;
            (shown != (e.enabled, e.checked == Some(true))).then(|| {
                format!(
                    "{}: ribbon {shown:?}, registry {:?}",
                    e.id,
                    (e.enabled, e.checked)
                )
            })
        })
        .collect();
    assert!(wrong.is_empty(), "stale ribbon state: {wrong:?}");
}

#[test]
fn enabled_and_checked_state_and_context_tabs_follow_the_registry_after_a_document_switch() {
    let dir = settings_dir("state");
    let (mut app, ide) = open(&dir);
    let r = ribbon(&app, ide);
    // A hidden tab cannot be selected.
    let visible = |app: &mut App, tab: &str| {
        app[r].select_tab(tab);
        app[r].selected_tab() == Some(tab)
    };
    app.idle();
    assert!(
        !visible(&mut app, "design") && !visible(&mut app, "code"),
        "an empty IDE has neither a form nor source"
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    app.idle();
    assert_ribbon_follows_registry(&app, ide);
    assert!(visible(&mut app, "design"), "Design shows with a form");
    assert!(!visible(&mut app, "code"), "Code needs source text");

    let src = dir.join("main.rs");
    std::fs::write(&src, "fn main() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_now(app, &src, None));
    run(&mut app, ide, IdeCommand::ToggleSnap);
    assert!(visible(&mut app, "code"), "Code shows with source open");
    assert!(
        !visible(&mut app, "design"),
        "Design hides while source is in front"
    );
    assert_ribbon_follows_registry(&app, ide);

    run(&mut app, ide, IdeCommand::New);
    assert!(visible(&mut app, "design"), "a new form brings Design back");
    assert_ribbon_follows_registry(&app, ide);
}

#[test]
fn the_ribbons_own_view_ribbon_button_switches_to_the_menu_bar() {
    let (mut app, ide) = open(&settings_dir("self"));
    let r = ribbon(&app, ide);
    app[r].select_tab("view");
    app.sync();
    let at = app[r]
        .item_rect(&app, "ToggleRibbon")
        .expect("Ribbon is on the View tab");
    let origin = app[r].ctl.bounds();
    app.click_at(
        ide.id(),
        Point::new(
            origin.left + at.left + at.width() / 2,
            origin.top + at.top + at.height() / 2,
        ),
    );
    app.idle();
    app.sync();
    assert!(!app[ide].ribbon_on());
    assert!(app[ide].form.menu_bar_visible());
    assert!(!app[r].ctl.visible());
}

#[test]
fn menu_shortcuts_work_while_the_menu_bar_is_hidden() {
    let (mut app, ide) = open(&settings_dir("shortcut"));
    assert!(!app[ide].form.menu_bar_visible());
    let before = app[ide].settings.no_inlay_hints;
    let ctrl_alt = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]);
    app.key_down(VirtualKey::from_char('I'), ctrl_alt);
    app.key_up(VirtualKey::from_char('I'), ctrl_alt);
    app.sync();
    assert_ne!(
        app[ide].settings.no_inlay_hints, before,
        "Ctrl+Alt+I toggles the inlay hints"
    );
}

const ALT: VirtualKey = VirtualKey(0x12);
const CTRL: VirtualKey = VirtualKey(0x11);
const SHIFT: VirtualKey = VirtualKey(0x10);

fn kd(app: &mut App, key: VirtualKey, mods: &[ShiftKey]) -> bool {
    let handled = app.key_down(key, ShiftState::of(mods));
    app.sync();
    handled
}

fn ku(app: &mut App, key: VirtualKey, mods: &[ShiftKey]) {
    app.key_up(key, ShiftState::of(mods));
    app.sync();
}

/// A tap of the Alt key as a keyboard sends it: down, then up with nothing between.
fn alt_tap(app: &mut App) {
    kd(app, ALT, &[ShiftKey::Alt]);
    ku(app, ALT, &[]);
}

fn letter(c: char) -> VirtualKey {
    VirtualKey::from_char(c)
}

/// An IDE with two source files open (the second in front) and its editor focused.
fn with_editor(tag: &str) -> (App, Handle<Ide>, Handle<CodeEdit>, PathBuf) {
    let dir = settings_dir(tag);
    let (mut app, ide) = open(&dir);
    let (a, b) = (dir.join("a.rs"), dir.join("b.rs"));
    std::fs::write(&a, "fn a() {}\n").unwrap();
    std::fs::write(&b, "fn b() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &a, None);
        i.open_file(app, &b, None);
    });
    app.idle();
    app.sync();
    let e = app[ide].active_editor(&app).expect("an editor");
    assert!(app.set_focus(e.id()), "the editor can take the focus");
    (app, ide, e, dir)
}

fn active_file(app: &App, ide: Handle<Ide>) -> String {
    app[ide]
        .active_path(app)
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[test]
fn pressing_alt_moves_neither_focus_nor_keys_until_it_is_released_alone() {
    let (mut app, ide, e, _) = with_editor("alt_down");
    let r = ribbon(&app, ide);
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "Alt down leaves the focus where it is"
    );
    assert!(!app[r].key_tips_visible(), "and shows no tips yet");
    ku(&mut app, ALT, &[]);
    assert!(
        app[r].key_tips_visible(),
        "Alt released with nothing between shows the tips"
    );
    assert_eq!(app.screen.focused, Some(e.id()), "still no focus change");
}

#[test]
fn altgr_and_a_letter_reach_the_editor_untouched() {
    let (mut app, ide, e, _) = with_editor("altgr");
    let r = ribbon(&app, ide);
    let before = app[e].text();
    // AltGr as Windows sends it: Ctrl down, Alt down (both held), the letter, then the character.
    kd(&mut app, CTRL, &[ShiftKey::Ctrl]);
    kd(&mut app, ALT, &[ShiftKey::Ctrl, ShiftKey::Alt]);
    kd(&mut app, letter('Q'), &[ShiftKey::Ctrl, ShiftKey::Alt]);
    app.key_press('@');
    ku(&mut app, letter('Q'), &[ShiftKey::Ctrl, ShiftKey::Alt]);
    ku(&mut app, ALT, &[ShiftKey::Ctrl]);
    ku(&mut app, CTRL, &[]);
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "the editor kept the focus"
    );
    assert!(!app[r].key_tips_visible(), "AltGr is not the Alt key");
    assert_ne!(app[e].text(), before);
    assert!(
        app[e].text().contains('@'),
        "the character was typed: {:?}",
        app[e].text()
    );
}

#[test]
fn shift_alt_f_reaches_its_shortcut_and_does_not_open_the_file_tab() {
    let (mut app, ide, e, _) = with_editor("shift_alt_f");
    let r = ribbon(&app, ide);
    // Whatever the key scheme binds to Shift+Alt+F, a binding of the user's own runs like it.
    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let h = hits.clone();
    let action = app.create::<ccl::actnlist::Action>(Some(ide.id()));
    app[action].set_shortcut(ShortCut::parse("Shift+Alt+F").unwrap());
    app[action]
        .on_execute
        .set(move |_, _, _| h.set(h.get() + 1));
    app[r].select_tab("home");
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    kd(&mut app, SHIFT, &[ShiftKey::Alt, ShiftKey::Shift]);
    kd(&mut app, letter('F'), &[ShiftKey::Alt, ShiftKey::Shift]);
    ku(&mut app, letter('F'), &[ShiftKey::Alt, ShiftKey::Shift]);
    ku(&mut app, SHIFT, &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(hits.get(), 1, "the shortcut ran");
    assert_eq!(
        app[r].selected_tab(),
        Some("home"),
        "the File tab did not open"
    );
    assert_eq!(app.screen.focused, Some(e.id()));
    assert!(
        !app[r].key_tips_visible(),
        "Alt used as a modifier shows no tips"
    );
}

#[test]
fn alt_left_goes_back_and_alt_enter_is_not_taken_by_the_ribbon() {
    let (mut app, ide, e, dir) = with_editor("alt_left");
    let r = ribbon(&app, ide);
    app[r].select_tab("home");
    let first = dir.join("a.rs");
    app.with_taken_as::<Ide, _>(ide, |_, i| {
        i.push_location((first, ccl::extra::TextPos::new(0, 0)))
    });
    assert_eq!(active_file(&app, ide), "b.rs");
    assert_eq!(
        app[ide].shortcut_of(IdeCommand::NavigateBack).to_string(),
        "Alt+Left"
    );
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    kd(&mut app, VirtualKey::LEFT, &[ShiftKey::Alt]);
    ku(&mut app, VirtualKey::LEFT, &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(
        active_file(&app, ide),
        "a.rs",
        "Back went to the first file"
    );
    let e = app[ide].active_editor(&app).unwrap_or(e);
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "the focus stayed in the editor"
    );

    kd(&mut app, ALT, &[ShiftKey::Alt]);
    kd(&mut app, VirtualKey::RETURN, &[ShiftKey::Alt]);
    ku(&mut app, VirtualKey::RETURN, &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(
        app[r].selected_tab(),
        Some("home"),
        "Alt+Enter (Quick Fix) did not activate a tab"
    );
    assert!(!app[r].key_tips_visible());
}

#[test]
fn an_alt_tap_shows_the_tips_and_escape_gives_the_focus_back() {
    let (mut app, ide, e, _) = with_editor("alt_esc");
    let r = ribbon(&app, ide);
    alt_tap(&mut app);
    assert!(app[r].key_tips_visible());
    assert!(kd(&mut app, VirtualKey::ESCAPE, &[]), "Esc closes the tips");
    assert!(!app[r].key_tips_visible());
    assert_eq!(app.screen.focused, Some(e.id()));

    // Down into a tab's buttons, then out again with Esc, Esc.
    alt_tap(&mut app);
    assert!(kd(&mut app, letter('V'), &[]));
    assert_eq!(app[r].selected_tab(), Some("view"));
    assert!(app[r].key_tips_visible(), "the buttons' tips show");
    assert!(kd(&mut app, VirtualKey::ESCAPE, &[]));
    assert!(kd(&mut app, VirtualKey::ESCAPE, &[]));
    assert!(!app[r].key_tips_visible());
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "the focus is where it was before the tips"
    );
}

#[test]
fn an_alt_tap_then_the_tab_and_button_letters_run_the_command_and_return_the_focus() {
    let (mut app, ide, e, _) = with_editor("alt_tips");
    let r = ribbon(&app, ide);
    let before = app[ide].command_checked(&app, IdeCommand::ToggleMessages);
    alt_tap(&mut app);
    assert!(kd(&mut app, letter('V'), &[]));
    let tip = app[r]
        .key_tips(&app)
        .into_iter()
        .find(|t| t.id == "ToggleMessages")
        .expect("Bottom Pane has a tip on the View tab");
    assert!(kd(&mut app, letter(tip.key.to_ascii_uppercase()), &[]));
    app.idle();
    app.sync();
    assert_ne!(
        app[ide].command_checked(&app, IdeCommand::ToggleMessages),
        before,
        "the command ran"
    );
    assert!(!app[r].key_tips_visible());
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "the focus went back to the editor"
    );
}

#[test]
fn alt_held_with_a_tab_letter_opens_that_tab() {
    let (mut app, ide, e, _) = with_editor("alt_chord");
    let r = ribbon(&app, ide);
    app[r].select_tab("home");
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    assert!(
        kd(&mut app, letter('V'), &[ShiftKey::Alt]),
        "Alt+V opens the View tab"
    );
    ku(&mut app, letter('V'), &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(app[r].selected_tab(), Some("view"));
    kd(&mut app, VirtualKey::ESCAPE, &[]);
    kd(&mut app, VirtualKey::ESCAPE, &[]);
    assert!(!app[r].key_tips_visible());
    assert_eq!(app.screen.focused, Some(e.id()));
}

/// One key as a keyboard sends it: down, the character it types, up (GTK, win32 and the test
/// widgetset all deliver the three, the character after the key-down has been handled).
fn stroke(app: &mut App, c: char) -> bool {
    let k = letter(c);
    let used = kd(app, k, &[]);
    app.key_press(c);
    app.sync();
    ku(app, k, &[]);
    used
}

fn tip_of(app: &App, r: Handle<Ribbon>, id: &str) -> char {
    app[r]
        .key_tips(app)
        .into_iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| panic!("{id} has a tip"))
        .key
}

#[test]
fn a_key_tip_is_not_typed_into_the_box_its_command_opens_nor_into_the_editor() {
    let (mut app, ide, e, _) = with_editor("tip_typed");
    let r = ribbon(&app, ide);
    let before = app[e].text();
    alt_tap(&mut app);
    let home = tip_of(&app, r, "home");
    assert!(stroke(&mut app, home), "the Home tab");
    let palette = tip_of(&app, r, "CommandPalette");
    assert!(stroke(&mut app, palette), "Command Palette");
    app.idle();
    app.sync();
    let bar = app
        .focused()
        .and_then(|f| app.get::<Edit>(f))
        .expect("the command bar's box has the keyboard");
    assert_eq!(
        bar.text(),
        ">",
        "the tip's letter is not typed after the prefix"
    );
    assert_eq!(app[e].text(), before, "nor into the editor");
}

#[test]
fn ctrl_f1_collapses_and_expands_the_ribbon() {
    let (mut app, ide) = open(&settings_dir("collapse"));
    let r = ribbon(&app, ide);
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    app.key_down(VirtualKey::F1, ctrl);
    app.sync();
    assert!(app[r].collapsed());
    app.key_down(VirtualKey::F1, ctrl);
    app.sync();
    assert!(!app[r].collapsed());
}

#[test]
fn german_captions_follow_the_language_live() {
    let (mut app, ide) = open(&settings_dir("german"));
    let r = ribbon(&app, ide);
    let caption = |app: &App, id: &str| {
        app[r]
            .tabs()
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.caption.clone())
            .unwrap()
    };
    assert_eq!(caption(&app, "file"), "&File");
    l10n::set_language(&mut app, "de");
    app.idle();
    assert_eq!(caption(&app, "file"), "&Datei");
    let groups = app[r]
        .tabs()
        .iter()
        .flat_map(|t| t.groups.iter().map(|g| g.caption.clone()))
        .collect::<Vec<_>>();
    assert!(groups.iter().any(|g| g == "Zwischenablage"), "{groups:?}");
    l10n::set_language(&mut app, "en");
    app.idle();
    assert_eq!(caption(&app, "file"), "&File");
}

#[test]
fn the_terminal_ide_has_no_ribbon_and_keeps_its_menu_bar() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(app[ide].ribbon.is_none());
    assert!(!app[ide].ribbon_on());
    assert!(app[ide].form.menu_bar_visible());
    execute(&mut app, ide, IdeCommand::ToggleRibbon);
    assert!(
        app[ide].form.menu_bar_visible(),
        "the setting is ignored there"
    );
    assert!(!app[ide].settings.ribbon);
}

fn center_of(app: &App, r: Handle<Ribbon>, id: &str) -> Point {
    let at = app[r]
        .item_rect(app, id)
        .unwrap_or_else(|| panic!("{id} is not shown on the selected tab"));
    let o = app[r].ctl.bounds();
    Point::new(
        o.left + at.left + at.width() / 2,
        o.top + at.top + at.height() / 2,
    )
}

#[test]
fn clicking_a_ribbon_button_leaves_the_keyboard_focus_in_the_editor() {
    let (mut app, ide, e, _) = with_editor("click_focus");
    let r = ribbon(&app, ide);
    app[r].select_tab("view");
    app.sync();
    let before = app[ide].command_checked(&app, IdeCommand::ToggleMessages);
    let p = center_of(&app, r, "ToggleMessages");
    app.click_at(ide.id(), p);
    app.idle();
    app.sync();
    let after = app[ide].command_checked(&app, IdeCommand::ToggleMessages);
    assert_ne!(after, before, "the click ran the command");
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "the click did not take the keyboard focus"
    );
    let text = app[e].text();
    kd(&mut app, VirtualKey::RETURN, &[]);
    assert_ne!(app[e].text(), text, "Enter went to the editor");
    assert_eq!(
        app[ide].command_checked(&app, IdeCommand::ToggleMessages),
        after,
        "and ran no ribbon button"
    );
}

/// The ids of the buttons on the tabs that show now.
fn visible_ids(app: &App, r: Handle<Ribbon>) -> Vec<String> {
    let shown = app[r].visible_tab_ids();
    app[r]
        .tabs()
        .iter()
        .filter(|t| shown.contains(&t.id.as_str()))
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.items)
        .map(|i| i.id.clone())
        .collect()
}

/// The commands that mean something only with a form in front (the Design tab), and only with
/// source text in front (the Code tab): the registry enables them everywhere, the ribbon shows them
/// where they work.  Every other menu command must be on a tab that shows in every context.
const FORM_ONLY: &[&str] = &[
    "AlignLefts",
    "AlignTops",
    "AlignRights",
    "AlignBottoms",
    "AlignHCenters",
    "AlignVCenters",
    "CenterHorizontally",
    "CenterVertically",
    "SpaceEquallyHorizontally",
    "SpaceEquallyVertically",
    "SameWidth",
    "SameHeight",
    "ShrinkWidth",
    "GrowWidth",
    "ShrinkHeight",
    "GrowHeight",
    "Size",
    "Scale",
    "BringToFront",
    "SendToBack",
    "TabOrder",
    "LockControls",
    "ToggleGrid",
    "ToggleSnap",
    "ToggleGuides",
    "ToggleAnchors",
    "ViewBindings",
    "ViewBindingsDesigner",
    "ViewDataDiagram",
];
const SOURCE_ONLY: &[&str] = &[
    "Nav.GotoDefinition",
    "Nav.PeekDefinition",
    "FindReferences",
    "GotoImplementation",
    "RenameSymbol",
    "QuickFix",
    "FormatDocument",
    "Source.FixAll",
    "ExplainBorrowError",
    "Docs.Symbol",
    "Nav.GotoDeclaration",
    "Nav.GotoTypeDefinition",
    "Nav.QuickDocumentation",
    "Refactor.Menu",
    "Refactor.Rename",
    "Refactor.UndoLast",
    "Refactor.ExtractFunction",
    "Refactor.ExtractVariable",
    "Refactor.ExtractConstant",
    "Refactor.InlineFunction",
    "Refactor.InlineVariable",
    "Refactor.IntroduceParameter",
    "Refactor.ChangeSignature",
    "Refactor.Move",
    "Refactor.OrganizeImports",
];

/// Menu commands that are enabled now and sit on no visible tab, except those that belong to the
/// context that is not in front.
fn unreachable_now(app: &App, ide: Handle<Ide>, form: bool, source: bool) -> Vec<String> {
    let ids = visible_ids(app, ribbon(app, ide));
    let elsewhere =
        |id: &str| (!form && FORM_ONLY.contains(&id)) || (!source && SOURCE_ONLY.contains(&id));
    catalog(app, ide)
        .into_iter()
        .filter(|e| e.in_menu && e.enabled && !ids.contains(&e.id) && !elsewhere(&e.id))
        .map(|e| format!("{} ({})", e.id, e.menu_path))
        .collect()
}

#[test]
fn every_enabled_menu_command_is_on_a_visible_tab_in_each_context() {
    let dir = settings_dir("contexts");
    let (mut app, ide) = open(&dir);
    app.idle();
    let nothing = unreachable_now(&app, ide, false, false);
    assert!(nothing.is_empty(), "nothing open: {nothing:?}");

    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    app.idle();
    let form = unreachable_now(&app, ide, true, false);
    assert!(form.is_empty(), "form in front: {form:?}");

    let src = dir.join("main.rs");
    std::fs::write(&src, "fn main() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_now(app, &src, None));
    run(&mut app, ide, IdeCommand::ToggleSnap);
    let source = unreachable_now(&app, ide, false, true);
    assert!(source.is_empty(), "source in front: {source:?}");
}

#[test]
fn the_contextual_tabs_hold_only_commands_of_their_own_context() {
    let (app, ide) = open(&settings_dir("contextual_holds"));
    let r = ribbon(&app, ide);
    let on = |tab: &str| -> Vec<String> {
        app[r]
            .tabs()
            .iter()
            .filter(|t| t.id == tab)
            .flat_map(|t| &t.groups)
            .flat_map(|g| &g.items)
            .map(|i| i.id.clone())
            .collect()
    };
    let strangers = |tab: &str, own: &[&str]| {
        on(tab)
            .into_iter()
            .filter(|id| !own.contains(&id.as_str()))
            .collect::<Vec<_>>()
    };
    assert!(
        strangers("design", FORM_ONLY).is_empty(),
        "{:?}",
        strangers("design", FORM_ONLY)
    );
    assert!(
        strangers("code", SOURCE_ONLY).is_empty(),
        "{:?}",
        strangers("code", SOURCE_ONLY)
    );
}

/// Visits the three contexts (nothing open, form in front, source in front) and runs `check` in each.
fn in_each_context(tag: &str, mut check: impl FnMut(&mut App, Handle<Ide>, &str)) {
    let dir = settings_dir(tag);
    let (mut app, ide) = open(&dir);
    app.idle();
    check(&mut app, ide, "nothing open");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    app.idle();
    check(&mut app, ide, "form in front");
    let src = dir.join("main.rs");
    std::fs::write(&src, "fn main() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_now(app, &src, None));
    run(&mut app, ide, IdeCommand::ToggleSnap);
    check(&mut app, ide, "source in front");
}

#[test]
fn each_tab_tip_is_the_letter_of_its_caption_and_opens_that_tab() {
    in_each_context("tab_tips", |app, ide, ctx| {
        let r = ribbon(app, ide);
        let shown = app[r]
            .visible_tab_ids()
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();
        alt_tap(app);
        let tips = app[r].key_tips(app);
        assert_eq!(tips.len(), shown.len(), "{ctx}: one tip per visible tab");
        for tip in &tips {
            let caption = app[r]
                .tabs()
                .iter()
                .find(|t| t.id == tip.id)
                .unwrap()
                .caption
                .clone();
            let own = ccl::menus::accel_char(&caption);
            assert_eq!(
                own,
                Some(tip.key),
                "{ctx}: the tip of {} is not the letter its caption shows",
                tip.id
            );
        }
        kd(app, VirtualKey::ESCAPE, &[]);
        for tip in tips {
            alt_tap(app);
            assert!(kd(app, letter(tip.key), &[]), "{ctx}: {} tip", tip.id);
            assert_eq!(app[r].selected_tab(), Some(tip.id.as_str()), "{ctx}");
            kd(app, VirtualKey::ESCAPE, &[]);
            kd(app, VirtualKey::ESCAPE, &[]);
        }
    });
}

#[test]
fn a_tab_letter_of_a_hidden_tab_does_nothing_and_never_opens_another_tab() {
    let (mut app, ide, _, _) = with_editor("hidden_letter");
    let r = ribbon(&app, ide);
    assert!(
        !app[r].visible_tab_ids().contains(&"design"),
        "source in front hides Design"
    );
    app[r].select_tab("home");
    // Alt+E is Design's letter; with Design hidden it must not land on Help (or any other tab).
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    kd(&mut app, letter('E'), &[ShiftKey::Alt]);
    ku(&mut app, letter('E'), &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(app[r].selected_tab(), Some("home"));
    // Help has a letter of its own, whatever else shows.
    kd(&mut app, ALT, &[ShiftKey::Alt]);
    kd(&mut app, letter('L'), &[ShiftKey::Alt]);
    ku(&mut app, letter('L'), &[ShiftKey::Alt]);
    ku(&mut app, ALT, &[]);
    assert_eq!(
        app[r].selected_tab(),
        Some("help"),
        "Alt+L opens Help (its caption shows the L)"
    );
}

#[test]
fn every_button_tip_of_every_visible_tab_reports_its_command() {
    in_each_context("button_tips", |app, ide, ctx| {
        let r = ribbon(app, ide);
        app.control_mut(ide).unwrap().ctl_mut().set_size(4000, 900);
        app.sync();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let sink = seen.clone();
        app[r]
            .on_command
            .set(move |_, _, a: &mut ccl::ribbon::RibbonCommandArgs| {
                sink.borrow_mut().push(a.id.clone())
            });
        for tab in app[r]
            .visible_tab_ids()
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
        {
            alt_tap(app);
            let tab_key = app[r]
                .key_tips(app)
                .into_iter()
                .find(|t| t.id == tab)
                .unwrap()
                .key;
            kd(app, letter(tab_key), &[]);
            let items: Vec<(String, char)> = app[r]
                .key_tips(app)
                .into_iter()
                .map(|t| (t.id, t.key))
                .collect();
            kd(app, VirtualKey::ESCAPE, &[]);
            kd(app, VirtualKey::ESCAPE, &[]);
            assert!(!items.is_empty(), "{ctx}: {tab} has tips");
            for (id, key) in items {
                let enabled = app[r]
                    .tabs()
                    .iter()
                    .flat_map(|t| &t.groups)
                    .flat_map(|g| &g.items)
                    .find(|i| i.id == id)
                    .map(|i| i.enabled);
                if enabled != Some(true) {
                    continue;
                }
                seen.borrow_mut().clear();
                alt_tap(app);
                kd(app, letter(tab_key), &[]);
                kd(app, letter(key), &[]);
                assert_eq!(
                    *seen.borrow(),
                    std::slice::from_ref(&id),
                    "{ctx}: tip {key} of {tab} did not run {id}"
                );
                assert!(!app[r].key_tips_visible(), "{ctx}: tips end after {id}");
            }
        }
    });
}

/// The widths the screencasts and the usual laptop and desktop screens give the IDE window.
const WIDTHS: [i32; 3] = [1366, 1600, 1920];

/// Sizes the IDE window, so the ribbon is `width` wide.
fn set_width(app: &mut App, ide: Handle<Ide>, width: i32) -> i32 {
    app.control_mut(ide).unwrap().ctl_mut().set_size(width, 900);
    app.sync();
    app[ribbon(app, ide)].ctl.width()
}

fn shown_tabs(app: &App, r: Handle<Ribbon>) -> Vec<String> {
    app[r]
        .visible_tab_ids()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// A tab level has 36 keys (letters and digits).  The curated buttons and the drop-down of the
/// All commands group come first; the buttons that group shows beyond the 36th stop have none (the
/// arrow keys reach them, and the drop-down lists the rest).
#[test]
fn every_curated_button_shown_at_the_usual_widths_has_a_key_tip_of_its_own() {
    in_each_context("tips_widths", |app, ide, ctx| {
        let r = ribbon(app, ide);
        for width in WIDTHS {
            let w = set_width(app, ide, width);
            for tab in shown_tabs(app, r) {
                alt_tap(app);
                let tab_key = app[r]
                    .key_tips(app)
                    .into_iter()
                    .find(|t| t.id == tab)
                    .unwrap()
                    .key;
                kd(app, letter(tab_key), &[]);
                let tips = app[r].key_tips(app);
                kd(app, VirtualKey::ESCAPE, &[]);
                kd(app, VirtualKey::ESCAPE, &[]);
                let keys: std::collections::HashSet<char> = tips.iter().map(|t| t.key).collect();
                assert_eq!(
                    keys.len(),
                    tips.len(),
                    "{ctx}, {tab} at {width}: two buttons share a tip: {tips:?}"
                );
                let tipped: std::collections::HashSet<&str> =
                    tips.iter().map(|t| t.id.as_str()).collect();
                let groups = &app[r].tabs().iter().find(|t| t.id == tab).unwrap().groups;
                let l = app[r].layout(w, 1.0, app.metrics());
                let bare: Vec<String> = l
                    .groups
                    .iter()
                    .filter(|g| !groups[g.group].overflow)
                    .flat_map(|g| &g.items)
                    .map(|i| i.id.clone())
                    .chain(
                        l.groups
                            .iter()
                            .filter(|g| g.button.is_some())
                            .map(|g| groups[g.group].caption.clone()),
                    )
                    .filter(|id| !tipped.contains(id.as_str()))
                    .collect();
                assert!(
                    bare.is_empty(),
                    "{ctx}, {tab} at {width}: shown without a tip: {bare:?}"
                );
            }
        }
    });
}

#[test]
fn at_the_usual_widths_no_tab_leaves_much_of_its_row_empty() {
    in_each_context("fill", |app, ide, ctx| {
        let r = ribbon(app, ide);
        for width in WIDTHS {
            let w = set_width(app, ide, width);
            for tab in shown_tabs(app, r) {
                app[r].select_tab(&tab);
                let l = app[r].layout(w, 1.0, app.metrics());
                let right = l.groups.iter().map(|g| g.rect.right).max().unwrap_or(0);
                assert!(
                    right * 100 >= w * 60,
                    "{ctx}, {tab} at {width}: the groups end at {right}"
                );
            }
        }
    });
}

#[test]
fn every_tab_but_the_contextual_ones_ends_with_all_commands() {
    let (app, ide) = open(&settings_dir("all_commands"));
    let r = ribbon(&app, ide);
    let missing: Vec<String> = app[r]
        .tabs()
        .iter()
        .filter(|t| !t.contextual)
        .filter(|t| t.groups.last().is_none_or(|g| g.caption != ALL_COMMANDS))
        .map(|t| t.id.clone())
        .collect();
    assert!(missing.is_empty(), "tabs without All commands: {missing:?}");
}

/// The palette-only commands the Data and Help tabs show, and their new groups, have German and
/// Spanish captions.  `KNOWN` are menu captions no catalog translates yet (in the menus too).
#[test]
fn the_data_and_help_tabs_are_translated() {
    let (mut app, ide) = open(&settings_dir("translated"));
    let r = ribbon(&app, ide);
    let captions = |app: &App| -> Vec<(String, String)> {
        app[r]
            .tabs()
            .iter()
            .filter(|t| t.id == "data" || t.id == "help")
            .flat_map(|t| {
                t.groups.iter().flat_map(|g| {
                    std::iter::once((format!("group {}", t.id), g.caption.clone()))
                        .chain(g.items.iter().map(|i| (i.id.clone(), i.caption.clone())))
                })
            })
            .collect()
    };
    const KNOWN: &[&str] = &[
        "SQL",
        "S&QL",
        "Use &Demo Database (Harbor Foods)",
        "&Query Editor...",
        "Open in Query &Editor",
        "Build &Manuals (PDF, EPUB)...",
        "Check &System...",
        // Spanish only.
        "&New Connection...",
    ];
    let english = captions(&app);
    for language in ["de", "es"] {
        l10n::set_language(&mut app, language);
        app.idle();
        let same: Vec<&str> = captions(&app)
            .iter()
            .zip(&english)
            .filter(|(t, e)| t.1 == e.1 && !KNOWN.contains(&e.1.as_str()))
            .map(|(_, e)| e.1.as_str())
            .collect();
        assert!(same.is_empty(), "{language}: not translated: {same:?}");
    }
    l10n::set_language(&mut app, "en");
}

#[test]
fn a_tip_runs_the_ide_command_although_the_keys_came_from_the_ide_itself() {
    // The key hook must not hold the IDE while the ribbon reports the command (it would be dropped).
    let (mut app, ide, _, _) = with_editor("tip_runs");
    let before = app[ide].command_checked(&app, IdeCommand::ToggleMessages);
    alt_tap(&mut app);
    kd(&mut app, letter('V'), &[]);
    let r = ribbon(&app, ide);
    let key = app[r]
        .key_tips(&app)
        .into_iter()
        .find(|t| t.id == "ToggleMessages")
        .unwrap()
        .key;
    kd(&mut app, letter(key), &[]);
    assert_ne!(
        app[ide].command_checked(&app, IdeCommand::ToggleMessages),
        before,
        "no idle pass was needed"
    );
}

#[test]
fn ctrl_f1_is_saved_and_fires_the_collapsed_event_and_a_users_own_binding_wins() {
    let dir = settings_dir("collapse_saved");
    let (mut app, ide) = open(&dir);
    let r = ribbon(&app, ide);
    kd(&mut app, VirtualKey::F1, &[ShiftKey::Ctrl]);
    assert!(app[r].collapsed());
    let saved = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
    assert!(saved.contains("ribbon_collapsed=on\n"), "{saved}");
    let (restarted, ide2) = open(&dir);
    assert!(
        restarted[ribbon(&restarted, ide2)].collapsed(),
        "collapsed survives a restart"
    );
    kd(&mut app, VirtualKey::F1, &[ShiftKey::Ctrl]);
    assert!(
        !std::fs::read_to_string(dir.join("settings.txt"))
            .unwrap()
            .contains("ribbon_collapsed"),
        "only collapsed is written"
    );

    let hits = std::rc::Rc::new(std::cell::Cell::new(0));
    let h = hits.clone();
    let action = app.create::<ccl::actnlist::Action>(Some(ide.id()));
    app[action].set_shortcut(ShortCut::parse("Ctrl+F1").unwrap());
    app[action]
        .on_execute
        .set(move |_, _, _| h.set(h.get() + 1));
    assert_eq!(
        app.shortcut_owner(VirtualKey::F1, ShiftState::of(&[ShiftKey::Ctrl])),
        Some(action.id())
    );
    let handled = kd(&mut app, VirtualKey::F1, &[ShiftKey::Ctrl]);
    assert_eq!(hits.get(), 1, "the user's binding ran (handled: {handled})");
    assert!(!app[r].collapsed(), "and the ribbon was left alone");
}

#[test]
fn no_two_buttons_of_a_group_share_a_caption() {
    let (app, ide) = open(&settings_dir("captions"));
    let r = ribbon(&app, ide);
    let mut clashes = Vec::new();
    for t in app[r].tabs() {
        for g in &t.groups {
            let mut seen = std::collections::HashSet::new();
            for i in &g.items {
                let c = ccl::menus::strip_accel(&i.caption).to_lowercase();
                if !seen.insert(c.clone()) {
                    clashes.push(format!("{} / {}: {c}", t.id, g.caption));
                }
            }
        }
    }
    assert!(clashes.is_empty(), "{clashes:?}");
}

#[test]
fn the_ui_size_setting_resizes_the_ribbon_with_the_fonts_and_back() {
    let (mut app, ide) = open(&settings_dir("ui_size"));
    let r = ribbon(&app, ide);
    app.idle();
    let base = app[r].ctl.height();
    let larger = |app: &mut App| {
        execute(app, ide, IdeCommand::Ext(ExtCommand("A11y.UiLarger")));
        app.idle();
        app.sync();
    };
    larger(&mut app);
    let at125 = app[r].ctl.height();
    assert!(at125 > base, "125 percent: {at125} over {base}");
    for _ in 0..3 {
        larger(&mut app);
    }
    let big = app[r].ctl.height();
    assert!(
        big * 100 >= base * 180,
        "about 200 percent: {big} over {base}"
    );
    assert_eq!(
        big,
        app[r].preferred_height(),
        "the control is as tall as the ribbon needs"
    );
    execute(&mut app, ide, IdeCommand::Ext(ExtCommand("A11y.UiReset")));
    app.idle();
    app.sync();
    assert_eq!(app[r].ctl.height(), base, "100 percent again");
}

fn click_tab(app: &mut App, r: Handle<Ribbon>, ide: Handle<Ide>, id: &str) {
    let l = app[r].layout(app[r].ctl.width(), 1.0, app.metrics());
    let c = l.tabs.iter().find(|t| t.id == id).unwrap().rect;
    let o = app[r].ctl.bounds();
    app.click_at(
        ide.id(),
        Point::new(
            o.left + (c.left + c.right) / 2,
            o.top + (c.top + c.bottom) / 2,
        ),
    );
    app.sync();
}

#[test]
fn a_collapsed_ribbons_groups_close_on_a_click_anywhere_outside_and_on_escape() {
    let (mut app, ide, e, _) = with_editor("overlay");
    let r = ribbon(&app, ide);
    kd(&mut app, VirtualKey::F1, &[ShiftKey::Ctrl]);
    assert!(app[r].collapsed());
    click_tab(&mut app, r, ide, "view");
    assert!(app[r].overlay_open(), "a tab click shows its groups");
    assert_eq!(
        app.screen.focused,
        Some(e.id()),
        "without taking the keyboard"
    );

    // The tool bar takes no focus: only the click itself says the user went elsewhere.
    let bar = app
        .registry
        .iter()
        .find_map(|(id, c)| c.downcast_ref::<ccl::comctrls::ToolBar>().map(|_| id))
        .unwrap();
    let b = app.control(bar).unwrap().ctl().bounds();
    app.click_at(ide.id(), Point::new(b.right - 3, (b.top + b.bottom) / 2));
    app.sync();
    assert!(!app[r].overlay_open(), "a click outside closes the groups");

    click_tab(&mut app, r, ide, "view");
    assert!(app[r].overlay_open());
    assert!(
        kd(&mut app, VirtualKey::ESCAPE, &[]),
        "Esc is taken while the groups show"
    );
    assert!(!app[r].overlay_open());
}

// ---------------------------------------------------------------------------
// Right click: switching between the ribbon and the menu bar from where the user is
// ---------------------------------------------------------------------------

use ccl::widgetset::InputEvent;

fn gui(app: &mut App) -> &mut NoGui {
    app.widgetset_as::<NoGui>().expect("the pixel widgetset")
}

/// Right-clicks `at` (a point inside the ribbon, in its own coordinates); the popup picks item `pick`.
fn right_click_ribbon(app: &mut App, ide: Handle<Ide>, at: Point, pick: Option<usize>) {
    let r = ribbon(app, ide);
    gui(app).popup_pick = pick;
    let p = app.client_to_form(r.id(), at);
    app.mouse_down(
        ide.id(),
        MouseButton::Right,
        ShiftState::of(&[ShiftKey::Right]),
        p,
    );
    app.mouse_up(ide.id(), MouseButton::Right, ShiftState::empty(), p);
    settle(app);
}

/// Idle passes until the chained deferred work (menu click, command, saved setting) has run.
fn settle(app: &mut App) {
    for _ in 0..3 {
        app.idle();
        app.sync();
    }
}

fn last_popup(app: &mut App) -> Vec<String> {
    gui(app).popups.last().cloned().unwrap_or_default()
}

#[test]
fn a_right_click_anywhere_on_the_ribbon_offers_the_menu_bar_and_collapse() {
    let (mut app, ide) = open(&settings_dir("ctx_items"));
    let r = ribbon(&app, ide);
    let width = app[r].ctl.width();
    let button = app[r]
        .tabs()
        .iter()
        .flat_map(|t| &t.groups)
        .flat_map(|g| &g.items)
        .find_map(|i| app[r].item_rect(&app, &i.id))
        .map(|b| Point::new((b.left + b.right) / 2, (b.top + b.bottom) / 2))
        .expect("a button on the selected tab");
    for at in [Point::new(5, 5), Point::new(width - 5, 5), button] {
        gui(&mut app).popups.clear();
        right_click_ribbon(&mut app, ide, at, None);
        assert_eq!(
            last_popup(&mut app),
            ["Use Classic &Menu Bar", "&Collapse the Ribbon"],
            "at {at:?}"
        );
    }
    assert!(app[ide].ribbon_on(), "no choice: nothing changed");
}

#[test]
fn the_ribbon_menu_switches_to_the_menu_bar_and_the_bar_menu_switches_back() {
    let dir = settings_dir("ctx_switch");
    let (mut app, ide) = open(&dir);
    right_click_ribbon(&mut app, ide, Point::new(5, 5), Some(0));
    assert!(!app[ide].ribbon_on());
    assert!(app[ide].form.menu_bar_visible());
    assert!(!app[ribbon(&app, ide)].ctl.visible());
    assert!(
        !std::fs::read_to_string(dir.join("settings.txt"))
            .unwrap()
            .contains("ribbon"),
        "off is the default: nothing written"
    );

    gui(&mut app).popup_pick = Some(0);
    app.handle_input(InputEvent::MenuBarContext {
        form: ide.id(),
        pos: Point::new(400, -10),
    });
    settle(&mut app);
    assert_eq!(last_popup(&mut app), ["&Use the Ribbon"]);
    assert!(app[ide].ribbon_on());
    assert!(!app[ide].form.menu_bar_visible());
    assert!(
        std::fs::read_to_string(dir.join("settings.txt"))
            .unwrap()
            .contains("ribbon=on\n"),
        "saved"
    );
}

#[test]
fn the_ribbon_menu_collapses_and_expands_the_ribbon_and_says_which() {
    let dir = settings_dir("ctx_collapse");
    let (mut app, ide) = open(&dir);
    let r = ribbon(&app, ide);
    right_click_ribbon(&mut app, ide, Point::new(5, 5), Some(1));
    assert!(app[r].collapsed());
    assert!(
        std::fs::read_to_string(dir.join("settings.txt"))
            .unwrap()
            .contains("ribbon_collapsed=on\n"),
        "saved"
    );
    right_click_ribbon(&mut app, ide, Point::new(5, 5), Some(1));
    assert_eq!(
        last_popup(&mut app),
        ["Use Classic &Menu Bar", "&Expand the Ribbon"]
    );
    assert!(!app[r].collapsed());
}

#[test]
fn the_ribbon_and_menu_bar_context_menus_are_translated() {
    let (mut app, ide) = open(&settings_dir("ctx_german"));
    l10n::set_language(&mut app, "de");
    right_click_ribbon(&mut app, ide, Point::new(5, 5), None);
    assert_eq!(
        last_popup(&mut app),
        ["&Klassische Menüleiste verwenden", "Menüband &minimieren"]
    );
    l10n::set_language(&mut app, "es");
    right_click_ribbon(&mut app, ide, Point::new(5, 5), Some(0));
    gui(&mut app).popup_pick = None;
    app.handle_input(InputEvent::MenuBarContext {
        form: ide.id(),
        pos: Point::new(400, -10),
    });
    assert_eq!(last_popup(&mut app), ["&Usar la cinta de opciones"]);
    l10n::set_language(&mut app, "en");
}
