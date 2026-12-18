//! View > Theme (Light, Dark, Follow System): the style is applied, the
//! choice persists in the settings, the chrome (header strips, editors,
//! terminal) follows; Project > Application Style writes the style block
//! of `main.rs` and the designer shows the project's style, not the IDE's.

use std::path::PathBuf;

use ccl::extra::EditorTheme;
use ccl::prelude::*;
use ccl::styles::StyleManager;
use ccl::types::SystemColor;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::theme::{self, ThemeMode};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn exec(app: &mut App, ide: Handle<Ide>, what: &str) {
    let cmd = format!("exec {what}");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, &cmd));
    app.sync();
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_theme_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn theme_commands_switch_persist_and_restyle_the_chrome() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp_dir("settings");
    let file = dir.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    // The pane headers are tabs of the docked groups now (their color is "inherit"), so what restyles is the chrome palette
    // they inherit: `Color::WINDOW` resolves against the active style, light here and dark below.
    assert!(ccl::styles::luminance(Color::WINDOW) > 200);
    assert!(!StyleManager::is_dark());

    exec(&mut app, ide, "Theme: Dark");
    assert_eq!(app.active_style_name(), theme::dark_style());
    assert!(StyleManager::is_dark());
    assert!(app[ide].dark_editors());
    assert_eq!(app[ide].feature_setting(theme::SETTING), Some("dark"));
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("feature.theme.mode=dark")
    );
    // The form's text editor is in Dark+.
    let rfm = app[ide].rfm_memo.unwrap();
    assert_eq!(app[rfm].theme().background, EditorTheme::dark().background);
    // The chrome resolves against the dark palette.
    assert!(ccl::styles::luminance(Color::WINDOW) < 64);
    assert!(ccl::styles::is_dark());

    exec(&mut app, ide, "Theme: Light");
    assert_eq!(app.active_style_name(), ccl::styles::NATIVE);
    assert!(!app[ide].dark_editors());
    assert!(ccl::styles::luminance(Color::WINDOW) > 200);
    assert_eq!(app[rfm].theme().background, EditorTheme::light().background);
    assert_eq!(app[ide].feature_setting(theme::SETTING), Some("light"));

    // The next start reads it back.
    exec(&mut app, ide, "Theme: Dark");
    assert_eq!(theme::startup_mode(Some(&file)), ThemeMode::Dark);
    assert_eq!(
        theme::startup_mode(Some(&dir.join("missing.txt"))),
        ThemeMode::Light
    );
    exec(&mut app, ide, "Theme: Light");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn follow_system_tracks_the_desktop() {
    final_forge::register_languages();
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.system.dark_mode = Some(false);
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    exec(&mut app, ide, "Theme: Follow System");
    assert_eq!(app.active_style_name(), ccl::styles::SYSTEM);
    assert!(!StyleManager::is_dark());
    // The desktop turns dark: the IDE follows without a command.
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .dark_mode = Some(true);
    app.handle_input(ccl::widgetset::InputEvent::SettingChange("Theme".into()));
    app.sync();
    assert!(StyleManager::is_dark());
    assert_eq!(app.active_style().unwrap().name, theme::dark_style());
    let rfm = app[ide].rfm_memo.unwrap();
    assert_eq!(app[rfm].theme().background, EditorTheme::dark().background);
    assert!(ccl::styles::luminance(Color::WINDOW) < 64);
    // High contrast wins while it is on.
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(true);
    app.handle_input(ccl::widgetset::InputEvent::SettingChange(
        "HighContrast".into(),
    ));
    assert_eq!(app.active_style().unwrap().name, ccl::styles::HIGH_CONTRAST);
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .system
        .high_contrast = Some(false);
    app.handle_input(ccl::widgetset::InputEvent::SettingChange(
        "HighContrast".into(),
    ));
    assert_eq!(app.active_style().unwrap().name, theme::dark_style());
    exec(&mut app, ide, "Theme: Light");
}

#[test]
fn the_designer_shows_the_project_style_and_main_rs_keeps_it() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp_dir("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nccl = { path = \"../ccl\", default-features = false }\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        final_forge::lang::rust::project::main_rs(&[]),
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir))
            .unwrap()
    );
    app.sync();
    let host = app[ide].host.unwrap();
    assert_eq!(app[host].ctl.style_name(), ccl::styles::NATIVE);

    // A dark IDE: the designed form keeps the platform's colors.
    exec(&mut app, ide, "Theme: Dark");
    let root = app[ide].design_root.unwrap();
    let p = StyleManager::palette_for(&app, root);
    assert!(
        p.is_none_or(|p| p.get(SystemColor::Window).is_none()),
        "{p:?}"
    );
    let chrome = StyleManager::palette_for(&app, app[ide].rfm_memo.unwrap().id()).unwrap();
    assert!(ccl::styles::luminance(chrome.get(SystemColor::Window).unwrap()) < 64);

    // Project > Application Style.
    let r = app
        .with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_project_style(app, Some("Windows11 Dark"))
        })
        .unwrap();
    assert_eq!(r, Ok(()));
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(
        main.contains("ccl::styles::bundled::register_all();"),
        "{main}"
    );
    assert!(
        main.contains("app.set_style(\"Windows11 Dark\");"),
        "{main}"
    );
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("styles-bundled"), "{manifest}");
    assert_eq!(theme::project_style_of(&app[ide]), "Windows11 Dark");
    assert_eq!(app[host].ctl.style_name(), "Windows11 Dark");
    let p = StyleManager::palette_for(&app, root).unwrap();
    assert_eq!(
        p.get(SystemColor::Window),
        Some(Color::Rgb(0x19, 0x19, 0x19))
    );

    // A light IDE keeps showing the dark project.
    exec(&mut app, ide, "Theme: Light");
    let p = StyleManager::palette_for(&app, root).unwrap();
    assert_eq!(
        p.get(SystemColor::Window),
        Some(Color::Rgb(0x19, 0x19, 0x19))
    );

    // None again: the block and the feature go.
    let r = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.set_project_style(app, None))
        .unwrap();
    assert_eq!(r, Ok(()));
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(!main.contains("rust-studio: style"), "{main}");
    assert!(
        !std::fs::read_to_string(dir.join("Cargo.toml"))
            .unwrap()
            .contains("styles-bundled")
    );
    assert_eq!(app[host].ctl.style_name(), ccl::styles::NATIVE);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dark_start_has_dark_chrome_from_the_first_paint() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    assert!(theme::apply_mode(&mut app, ThemeMode::Dark));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    assert!(ccl::styles::luminance(Color::WINDOW) < 64);
    let rfm = app[ide].rfm_memo.unwrap();
    assert_eq!(app[rfm].theme().background, EditorTheme::dark().background);
    assert!(theme::apply_mode(&mut app, ThemeMode::Light));
}

// ---- the assistant pane follows the theme ------------------------------------------------------

fn theme_cmd(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(
            app,
            final_forge::designer::ide::IdeCommand::Ext(final_forge::designer::ide::ExtCommand(id)),
        )
    });
    app.sync();
}

fn a_conversation() -> Vec<final_forge::ai::transcript::Entry> {
    use final_forge::ai::transcript::{Entry, ToolStatus};
    vec![
        Entry::User { text: "How do I parse args?".into() },
        Entry::Assistant { text: "Options:\n\n- `std::env::args`\n- clap\n\n```rust\nfn main() {}\n```\n\nSee [docs](https://docs.rs/clap). averyveryveryverylonglinewithoutanyspacesaverylongwordaverylongword".into() },
        Entry::Tool { name: "read_file".into(), args: serde_json::json!({"path": "src/main.rs"}), status: ToolStatus::Ok, result: "1\tfn main() {}".into(), ms: 5 },
        Entry::Tool { name: "edit_file".into(), args: serde_json::json!({"path": "src/main.rs"}), status: ToolStatus::Failed, result: "no match".into(), ms: 5 },
        Entry::Error { text: "The model returned an error.".into(), hint: "Try again.".into(), detail: "quota".into() },
    ]
}

/// The background of every tinted block of the transcript and the editor's own.
fn pane_colors(app: &App, ide: Handle<Ide>) -> (Color, Vec<Color>) {
    let t = app[ide]
        .assistant_view()
        .expect("the assistant's transcript");
    let tints = app[t].row_backgrounds();
    (app[t].theme().background, tints)
}

#[test]
fn the_assistant_pane_is_light_in_the_light_theme_and_dark_in_the_dark_one() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.assistant_show_entries(app, a_conversation())
    });
    app.sync();

    // Light (the default): a light pane that matches the panels around it, light tints.
    assert!(!StyleManager::is_dark());
    let (bg, tints) = pane_colors(&app, ide);
    assert_eq!(bg, EditorTheme::light().background);
    assert!(ccl::styles::luminance(bg) > 200);
    assert!(
        (i32::from(ccl::styles::luminance(bg)) - i32::from(ccl::styles::luminance(Color::WINDOW)))
            .abs()
            < 40,
        "pane {bg:?} vs panel {:?}",
        Color::WINDOW
    );
    assert!(!tints.is_empty());
    assert!(
        tints.iter().all(|c| ccl::styles::luminance(*c) > 200),
        "{tints:?}"
    );

    // Dark: a dark pane, dark tints.
    theme_cmd(&mut app, ide, "View.Theme.Dark");
    let (bg, tints) = pane_colors(&app, ide);
    assert_eq!(bg, EditorTheme::dark().background);
    assert!(
        (i32::from(ccl::styles::luminance(bg)) - i32::from(ccl::styles::luminance(Color::WINDOW)))
            .abs()
            < 40
    );
    assert!(
        !tints.is_empty() && tints.iter().all(|c| ccl::styles::luminance(*c) < 100),
        "{tints:?}"
    );

    // Back to light: nothing of the dark look stays behind (it used to).
    theme_cmd(&mut app, ide, "View.Theme.Light");
    let (bg, tints) = pane_colors(&app, ide);
    assert_eq!(bg, EditorTheme::light().background);
    assert!(
        tints.iter().all(|c| ccl::styles::luminance(*c) > 200),
        "{tints:?}"
    );

    // High contrast: black on white and white on black.
    theme_cmd(&mut app, ide, "View.Theme.HighContrastDark");
    let (bg, tints) = pane_colors(&app, ide);
    assert_eq!(bg, Color::Rgb(0, 0, 0));
    assert!(
        tints.iter().all(|c| ccl::styles::luminance(*c) < 60),
        "{tints:?}"
    );
    theme_cmd(&mut app, ide, "View.Theme.HighContrastLight");
    let (bg, tints) = pane_colors(&app, ide);
    assert_eq!(bg, Color::Rgb(255, 255, 255));
    assert!(
        tints.iter().all(|c| ccl::styles::luminance(*c) > 200),
        "{tints:?}"
    );
    theme_cmd(&mut app, ide, "View.Theme.Light");
}

// ---- VS Code themes -----------------------------------------------------------------------------

fn pick(app: &mut App, ide: Handle<Ide>, choice: theme::ThemeChoice) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<theme::ThemeFeature, _>(app, |f, i, app| f.select(i, app, choice));
    });
    app.sync();
}

/// The tool bar's theme list (the palette button's popup): its rows and the shown row's text.
fn theme_box(app: &mut App, ide: Handle<Ide>) -> (Vec<String>, Option<String>) {
    let mut out = (Vec::new(), None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.with_feature::<theme::ThemeFeature, _>(app, |f, _, _| {
            let (rows, shown) = f.theme_rows();
            out = (rows.to_vec(), shown.map(str::to_string));
        });
    });
    assert!(
        !out.0.is_empty(),
        "no theme list behind the tool bar's palette button"
    );
    out
}

#[test]
fn vs_code_themes_switch_live_persist_and_show_in_the_tool_bar_box() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp_dir("vsc");
    let file = dir.join("settings.txt");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    // A theme the user dropped into the themes folder.
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    std::fs::write(
        dir.join("themes/mine.json"),
        "// my theme\n{ \"name\": \"Mine\", \"type\": \"light\", \"colors\": { \"editor.background\": \"#F0FFF0\", }, \"tokenColors\": [ { \"scope\": \"keyword\", \"settings\": { \"foreground\": \"#123456\" } }, ] }",
    )
    .unwrap();
    exec(&mut app, ide, "Theme: Reload Themes");
    let (rows, shown) = theme_box(&mut app, ide);
    for want in [
        "Light",
        "Dark",
        "Follow System",
        "Dark+",
        "Light+",
        "Monokai",
        "Solarized Dark",
        "Solarized Light",
        "One Dark",
        "Mine",
    ] {
        assert!(rows.iter().any(|r| r == want), "{want} in {rows:?}");
    }
    assert_eq!(shown.as_deref(), Some("Light"));
    let rfm = app[ide].rfm_memo.unwrap();

    pick(
        &mut app,
        ide,
        theme::ThemeChoice::Custom("bundled:Monokai".into()),
    );
    assert_eq!(app.active_style_name(), "VS Code: Monokai");
    assert!(StyleManager::is_dark() && app[ide].dark_editors());
    assert_eq!(app[rfm].theme().background, Color::Rgb(0x27, 0x28, 0x22));
    assert_eq!(
        app[ide].feature_setting(theme::SETTING),
        Some("vsc:bundled:Monokai")
    );
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("feature.theme.mode=vsc:bundled:Monokai")
    );
    assert_eq!(theme_box(&mut app, ide).1.as_deref(), Some("Monokai"));
    // The chrome resolves against the theme's palette.
    assert_eq!(
        StyleManager::active_style()
            .unwrap()
            .color(SystemColor::Window),
        Some(Color::Rgb(0x27, 0x28, 0x22))
    );
    // The next start reads it back.
    assert_eq!(
        theme::startup_choice(Some(&file)),
        theme::ThemeChoice::Custom("bundled:Monokai".into())
    );

    // A light VS Code theme from the themes folder; View > Theme's checks are all off.
    pick(
        &mut app,
        ide,
        theme::ThemeChoice::Custom("user:mine.json".into()),
    );
    assert!(!StyleManager::is_dark());
    assert_eq!(app[rfm].theme().background, Color::Rgb(0xF0, 0xFF, 0xF0));
    assert_eq!(theme_box(&mut app, ide).1.as_deref(), Some("Mine"));

    // The View > Theme commands still work, and leave the VS Code look.
    exec(&mut app, ide, "Theme: Dark");
    assert_eq!(app.active_style_name(), theme::dark_style());
    assert!(theme::custom().is_none());
    assert_eq!(app[rfm].theme(), &EditorTheme::dark());
    assert_eq!(theme_box(&mut app, ide).1.as_deref(), Some("Dark"));
    exec(&mut app, ide, "Theme: Light");
    assert_eq!(app[rfm].theme(), &EditorTheme::light());

    // A theme that is gone changes nothing.
    pick(
        &mut app,
        ide,
        theme::ThemeChoice::Custom("user:missing.json".into()),
    );
    assert_eq!(app[ide].feature_setting(theme::SETTING), Some("light"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The View > Theme check mark moves with the pick (it stayed where it was, or vanished).
#[test]
fn the_theme_menu_check_mark_follows_the_pick() {
    final_forge::register_languages();
    use final_forge::designer::ide::{ExtCommand, IdeCommand};
    let (mut app, ide) = ide();
    let checked = |app: &App, id: &'static str| {
        app[ide].command_checked(app, IdeCommand::Ext(ExtCommand(id)))
    };
    assert!(
        checked(&app, theme::LIGHT) && !checked(&app, theme::DARK),
        "starts on Light"
    );
    // A click on the menu item itself (not the command by name).
    let click = |app: &mut App, id: &'static str| {
        let item = app[ide]
            .command_menu_item(IdeCommand::Ext(ExtCommand(id)))
            .expect("the menu item");
        app.with_taken_as::<ccl::menus::MenuItem, _>(item, |app, m| m.click(app));
        app.sync();
    };
    click(&mut app, theme::DARK);
    assert!(
        checked(&app, theme::DARK),
        "Dark is checked after clicking Dark"
    );
    assert!(!checked(&app, theme::LIGHT), "Light is no longer checked");
    click(&mut app, theme::LIGHT);
    assert!(
        checked(&app, theme::LIGHT) && !checked(&app, theme::DARK),
        "clicking Light again"
    );
    exec(&mut app, ide, "Theme: Dark");
    assert!(
        checked(&app, theme::DARK),
        "Dark is checked after picking Dark"
    );
    assert!(!checked(&app, theme::LIGHT), "Light is no longer checked");
    exec(&mut app, ide, "Theme: Light");
    assert!(
        checked(&app, theme::LIGHT) && !checked(&app, theme::DARK),
        "and back"
    );
    exec(&mut app, ide, "Theme: High Contrast Dark");
    assert!(checked(&app, theme::HC_DARK) && !checked(&app, theme::LIGHT));
}

/// The tool bar's theme drop-down: the list of themes, the current one shown, and a pick applies it.
#[test]
fn the_tool_bar_has_a_theme_drop_down_that_shows_and_applies_the_theme() {
    use ccl::stdctrls::ComboBox;
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.sync();
    let toolbar = app[ide].toolbar.expect("a tool bar");
    let combo = app
        .control(toolbar.id())
        .unwrap()
        .ctl()
        .children()
        .iter()
        // (The tool bar has more drop-downs: the configuration, the run target.)
        .find_map(|c| {
            app.get::<ComboBox>(*c)
                .filter(|b| b.items().as_slice().iter().any(|i| i == "Dark"))
                .map(|_| Handle::<ComboBox>::from_id(*c))
        })
        .expect("a theme combo box on the tool bar");
    let items: Vec<String> = app[combo].items().as_slice().to_vec();
    for want in ["Light", "Dark", "Follow System"] {
        assert!(items.iter().any(|i| i == want), "{want} in {items:?}");
    }
    assert_eq!(
        app[combo].selected_text(),
        Some("Light"),
        "the current theme is shown"
    );
    assert!(app.control(combo.id()).unwrap().ctl().visible());
    // Picking Dark in the list applies it (as the keyboard does on a closed drop-down).
    let dark = items.iter().position(|i| i == "Dark").unwrap() as i32;
    app.set_focus(combo.id());
    app.with_taken(combo.id(), |app, c| {
        let mut a = KeyArgs {
            key: Some(VirtualKey::DOWN),
            shift: ShiftState::empty(),
        };
        c.as_control_mut().unwrap().key_down(app, &mut a);
    });
    app.pump(4);
    assert_eq!(app[combo].item_index(), dark, "the next row after Light");
    assert!(StyleManager::is_dark(), "Dark is applied");
    assert_eq!(app[combo].selected_text(), Some("Dark"), "and shown");
    theme_cmd(&mut app, ide, "View.Theme.Light");
    assert_eq!(
        app[combo].selected_text(),
        Some("Light"),
        "the box follows the menu"
    );
}

/// View > Appearance > Density's check mark follows the density however it is changed: the menu
/// item, the command palette's "Appearance: ... density" commands.
#[test]
fn the_density_menu_check_mark_follows_every_way_of_changing_it() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::appearance;
    use final_forge::designer::ide::{ExtCommand, IdeCommand};
    let (mut app, ide) = ide();
    let marks = |app: &App| {
        let on = |id: &'static str| app[ide].command_checked(app, IdeCommand::Ext(ExtCommand(id)));
        (on(appearance::COMPACT), on(appearance::COMFORTABLE))
    };
    assert_eq!(marks(&app), (true, false), "starts on Compact");
    exec(&mut app, ide, "Appearance: Comfortable density");
    assert_eq!(marks(&app), (false, true), "palette: Comfortable");
    exec(&mut app, ide, "Appearance: Compact density");
    assert_eq!(marks(&app), (true, false), "palette: Compact");
    let click = |app: &mut App, id: &'static str| {
        let item = app[ide]
            .command_menu_item(IdeCommand::Ext(ExtCommand(id)))
            .expect("the menu item");
        app.with_taken_as::<ccl::menus::MenuItem, _>(item, |app, m| m.click(app));
        app.sync();
    };
    click(&mut app, appearance::COMFORTABLE);
    assert_eq!(marks(&app), (false, true), "menu: Comfortable");
    exec(&mut app, ide, "Appearance: Compact density");
    assert_eq!(
        marks(&app),
        (true, false),
        "palette after the menu: Compact"
    );
    click(&mut app, appearance::COMFORTABLE);
    assert_eq!(marks(&app), (false, true), "menu again: Comfortable");
}
