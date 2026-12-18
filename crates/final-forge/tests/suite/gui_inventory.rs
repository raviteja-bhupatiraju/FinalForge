//! What the GUI IDE offers, as one sorted text: every command with its default key and menu path,
//! the menu items and submenus, the tool bar buttons with their hints, the panes and the code
//! editors' keys.  Recorded in `tests/fixtures/gui-inventory.txt`; a command, key, button or pane
//! that goes missing (or appears) changes the text and fails `gui_inventory_matches_recorded`.
//!
//! The `menu <path>` suffix of a command and the `menuitem`, `submenu` and `toolbar` lines derive from
//! the GUI's menu tree and tool bar (view code); command names, default keys, panes and editor keys
//! come from tables.  A later model/view split may legitimately move the former; the steps of that
//! split must keep the text equal, which is what this test checks.
//!
//! Regenerate the record after a deliberate change with `FORGE_WRITE_INVENTORY=1`.
//!
//! The fixture was generated on Linux and the test runs on every platform: key names or menu paths
//! may differ elsewhere.  If it fails on another platform with no GUI change, regenerate the record
//! there (`FORGE_WRITE_INVENTORY=1 cargo test -p final-forge --test suite gui_inventory`) and review the diff.
//!
//! Read: `Ide.commands` (the command table), the main menu's tree, `Ide.tool_buttons`,
//! `Ide.layout.panes` and the bound code editor keys, on the text widgetset right after
//! `open_ide`.  Not read: dialogs, context menus, option pages, the command bar's text commands,
//! the status bar, anything a project or a running tool adds later.

use std::collections::HashMap;
use std::path::PathBuf;

use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features;
use final_forge::designer::ide::keymap::command_key;

fn new_ide() -> (App, Handle<Ide>) {
    features::set_extra_features(None);
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    // A settings file in a fresh folder: the user's own key profile must not change the keys.
    let dir = std::env::temp_dir().join(format!("gui_inventory_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn key_text(sc: ShortCut) -> String {
    let s = sc.to_string();
    if s.is_empty() { "-".into() } else { s }
}

/// Every item of the main menu: its path (`File > New Form`), key and whether it opens a submenu.
fn menu_tree(app: &App, menu: ComponentId) -> Vec<(ComponentId, String, ShortCut, bool)> {
    fn walk(
        app: &App,
        container: ComponentId,
        prefix: &str,
        out: &mut Vec<(ComponentId, String, ShortCut, bool)>,
    ) {
        for id in app.menu_own_items(container) {
            let item = &app[Handle::<MenuItem>::from_id(id)];
            if item.is_separator() {
                continue;
            }
            // A caption may carry its key after a tab; the entries of Reopen are the user's history.
            let caption = item.plain_caption();
            let caption = caption.split('\t').next().unwrap_or_default();
            if prefix == "File > Reopen" {
                continue;
            }
            let path = if prefix.is_empty() {
                caption.to_string()
            } else {
                format!("{prefix} > {caption}")
            };
            let is_submenu = !item.items().is_empty();
            out.push((id, path.clone(), item.shortcut(), is_submenu));
            walk(app, id, &path, out);
        }
    }
    let mut out = Vec::new();
    walk(app, menu, "", &mut out);
    out
}

/// The IDE's offer as sorted lines (no paths, times or coordinates).
pub(crate) fn gui_inventory(app: &App, ide: Handle<Ide>) -> String {
    let i = &app[ide];
    let tree = menu_tree(app, i.form.menu().expect("the main menu"));
    let path_of: HashMap<ComponentId, &str> =
        tree.iter().map(|(id, p, _, _)| (*id, p.as_str())).collect();
    let mut lines: Vec<String> = Vec::new();
    for c in &i.commands {
        let menu = c
            .item
            .and_then(|it| path_of.get(&it).copied())
            .unwrap_or("-");
        lines.push(format!(
            "command {} | key {} | menu {menu}",
            c.name.replace('\t', " "),
            key_text(c.default)
        ));
    }
    let with_command: std::collections::HashSet<ComponentId> =
        i.commands.iter().filter_map(|c| c.item).collect();
    for (id, path, key, submenu) in &tree {
        if *submenu {
            lines.push(format!("submenu {path}"));
        } else if !with_command.contains(id) {
            lines.push(format!("menuitem {path} | key {}", key_text(*key)));
        }
    }
    for (cmd, _, hint) in &i.tool_buttons {
        lines.push(format!("toolbar {} | {hint}", command_key(*cmd)));
    }
    for p in &i.layout.panes {
        lines.push(format!(
            "pane {} | {} | {:?} | {:?}",
            p.id, p.caption, p.home, p.mode
        ));
    }
    for (key, action) in i.bound_keys(app).editor {
        lines.push(format!("editorkey {} | {action:?}", key_text(key)));
    }
    lines.sort();
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gui-inventory.txt")
}

#[test]
fn gui_inventory_matches_recorded() {
    let (app, ide) = new_ide();
    let now = gui_inventory(&app, ide);
    if std::env::var_os("FORGE_WRITE_INVENTORY").is_some() {
        std::fs::write(fixture(), &now).unwrap();
    }
    let recorded = std::fs::read_to_string(fixture())
        .expect("tests/fixtures/gui-inventory.txt (FORGE_WRITE_INVENTORY=1 records it)");
    if recorded != now {
        let (rec, cur): (Vec<&str>, Vec<&str>) =
            (recorded.lines().collect(), now.lines().collect());
        let lost: Vec<_> = rec.iter().filter(|l| !cur.contains(l)).collect();
        let added: Vec<_> = cur.iter().filter(|l| !rec.contains(l)).collect();
        panic!("the GUI offer changed.\nlost: {lost:#?}\nadded: {added:#?}");
    }
}

#[test]
fn gui_inventory_is_deterministic_and_notices_a_lost_command() {
    let (app, ide) = new_ide();
    let (app2, ide2) = new_ide();
    let full = gui_inventory(&app, ide);
    assert_eq!(full, gui_inventory(&app2, ide2), "two fresh IDEs differ");
    let (mut app3, ide3) = new_ide();
    let lost = app3[ide3].commands.pop().expect("commands").name;
    let less = gui_inventory(&app3, ide3);
    assert_ne!(full, less);
    assert!(
        full.contains(&format!("command {lost} |")) && !less.contains(&format!("command {lost} |"))
    );
}
