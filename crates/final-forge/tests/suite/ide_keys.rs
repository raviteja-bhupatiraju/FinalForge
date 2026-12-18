//! Key profiles, headless: the built-in profiles name real commands in
//! their layer and have no conflicting keys there; Delphi and Eclipse are
//! the defaults; the code editors take the editor profile's keys (chords
//! too); old key settings become the profile "Custom"; edits make a user
//! profile.

use std::collections::HashSet;
use std::path::PathBuf;

use ccl::actnlist::Action;
use ccl::extra::{CodeEdit, EditorAction, TextPos};
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand, command_key};
use final_forge::keys::{self, KeyProfile, Layer};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn sc(s: &str) -> ShortCut {
    ShortCut::parse(s).unwrap()
}

fn ext(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_ide_keys_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    dir
}

fn use_profiles(app: &mut App, ide: Handle<Ide>, i: &str, e: &str) {
    app.with_taken_as::<Ide, _>(ide, |app, x| x.use_key_profiles(app, i, e));
}

/// Every command once: `(settings key, name, key)` of one layer.
fn layer_keys(app: &App, ide: Handle<Ide>, layer: Layer) -> Vec<(String, ShortCut)> {
    let mut seen = HashSet::new();
    app[ide]
        .command_list()
        .iter()
        .filter(|c| seen.insert(command_key(c.cmd)) && Layer::of(&command_key(c.cmd)) == layer)
        .map(|c| (command_key(c.cmd), app[ide].shortcut_of(c.cmd)))
        .collect()
}

#[test]
fn every_builtin_profile_names_existing_commands_in_their_layer() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let commands: HashSet<String> = app[ide]
        .command_list()
        .iter()
        .map(|c| command_key(c.cmd))
        .collect();
    for c in keys::EDITOR_LAYER {
        assert!(
            commands.contains(*c),
            "the editor layer's {c} is not a command"
        );
    }
    for text in keys::BUILTIN_FILES {
        let p = KeyProfile::parse(text);
        assert!(p.errors.is_empty(), "{}: {:?}", p.name, p.errors);
        let mut section = None;
        for line in text.lines().map(str::trim) {
            match line {
                "[ide]" => section = Some(Layer::Ide),
                "[editor]" => section = Some(Layer::Editor),
                l if l.is_empty() || l.starts_with('#') || l.starts_with('@') => {}
                l => {
                    let cmd = l.split('=').next().unwrap().trim();
                    assert!(commands.contains(cmd), "{}: {cmd} is not a command", p.name);
                    assert_eq!(
                        section,
                        Some(Layer::of(cmd)),
                        "{}: {cmd} is listed under the other layer",
                        p.name
                    );
                }
            }
        }
    }
}

#[test]
fn no_profile_has_conflicting_keys_within_a_layer() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let names: Vec<String> = keys::builtin_profiles()
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let mut combos: Vec<(String, String)> = names.iter().map(|n| (n.clone(), n.clone())).collect();
    combos.push((keys::DEFAULT_IDE.into(), keys::DEFAULT_EDITOR.into()));
    let mut found = Vec::new();
    for (i, e) in combos {
        use_profiles(&mut app, ide, &i, &e);
        assert_eq!(app[ide].active_key_profiles(), (i.clone(), e.clone()));
        for layer in [Layer::Ide, Layer::Editor] {
            for (k, names) in keys::conflicts(&layer_keys(&app, ide, layer)) {
                found.push(format!(
                    "IDE {i}, editor {e}, {} layer: {k}: {}",
                    layer.name(),
                    names.join(", ")
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{}",
        found.join(
            "
"
        )
    );
}

#[test]
fn delphi_is_the_ide_default_and_eclipse_the_editor_default() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let i = &app[ide];
    assert_eq!(
        i.active_key_profiles(),
        ("Delphi".to_string(), "Eclipse".to_string())
    );
    for (cmd, key) in [
        (IdeCommand::RunApp, "F9"),
        (IdeCommand::Compile, "Ctrl+F9"),
        (IdeCommand::ToggleInspector, "F11"),
        (IdeCommand::OpenCode, "F12"),
        (IdeCommand::ViewForms, "Shift+F12"),
        (ext("Debug.StepOver"), "F8"),
        (ext("Debug.StepInto"), "F7"),
        (ext("Debug.ToggleBreakpoint"), "F5"),
        (ext("Editor.DeleteLine"), "Ctrl+D"),
        (ext("Editor.DuplicateLineDown"), "Ctrl+Alt+Down"),
        (IdeCommand::QuickFix, "Ctrl+1"),
        (IdeCommand::FormatDocument, "Shift+Ctrl+F"),
        (ext("Nav.GotoDefinition"), "F3"),
        (IdeCommand::QuickOpen, "Shift+Ctrl+R"),
        (IdeCommand::GotoLine, "Ctrl+L"),
        (IdeCommand::FindNext, "Ctrl+K"),
        (ext("Help.KeyAssist"), "Shift+Ctrl+L"),
    ] {
        assert_eq!(i.shortcut_of(cmd), sc(key), "{cmd:?}");
    }
    // Ctrl+1: Quick Fix in the editor, View > Focus > Editor elsewhere.
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert_eq!(
        i.editor_key_map().find(VirtualKey::from_char('1'), ctrl),
        Some(&EditorAction::Command("QuickFix".into()))
    );
    assert_eq!(i.global_shortcut_of(IdeCommand::FocusEditor), sc("Ctrl+1"));
    assert_eq!(i.global_shortcut_of(IdeCommand::QuickFix), ShortCut::none());
    // Editing actions edit only in the editor; a free navigation key works anywhere.
    assert_eq!(
        i.global_shortcut_of(ext("Editor.DeleteLine")),
        ShortCut::none()
    );
    assert_eq!(
        i.global_shortcut_of(IdeCommand::QuickOpen),
        sc("Shift+Ctrl+R")
    );
    assert_eq!(
        i.editor_key_map().find(VirtualKey::from_char('D'), ctrl),
        Some(&EditorAction::DeleteLines)
    );
    // The IDE layer's clipboard keys reach the editor too.
    assert_eq!(
        i.editor_key_map().find(VirtualKey::from_char('C'), ctrl),
        Some(&EditorAction::Copy)
    );
}

#[test]
fn the_code_editor_takes_the_editor_profiles_keys_and_chords() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp_dir("editor");
    let main = dir.join("src/main.rs");
    std::fs::write(
        &main,
        "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n",
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(1, 10))
        ))
        .unwrap()
    );
    let e = app[ide].docs[0].editor;
    assert!(app.set_focus(e.id()));
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    // Eclipse: Ctrl+D deletes the line.
    assert!(app.key_down(VirtualKey::from_char('D'), ctrl));
    assert_eq!(app[e].line_text(1), "    println!(\"{answer}\");");
    app.with_taken_as::<CodeEdit, _>(e, |app, ed| ed.undo(app));
    assert_eq!(app[e].line_text(1), "    let answer = 42;");

    // VS Code: Ctrl+D selects the word (the next occurrence).
    use_profiles(&mut app, ide, "Delphi", "VS Code");
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(1, 10), false));
    assert!(app.key_down(VirtualKey::from_char('D'), ctrl));
    assert_eq!(app[e].text_in(app[e].selection()), "answer");

    // Delphi: Ctrl+K N upper-cases the word; the N is not typed.
    use_profiles(&mut app, ide, "Delphi", "Delphi");
    app.with_taken_as::<CodeEdit, _>(e, |_, ed| ed.set_caret(TextPos::new(1, 10), false));
    assert!(app.key_down(VirtualKey::from_char('K'), ctrl));
    assert_eq!(app.key_chord_pending(), Some(sc("Ctrl+K")));
    assert!(app.key_down(VirtualKey::from_char('N'), ShiftState::empty()));
    assert!(app.key_press('n'));
    assert_eq!(app[e].line_text(1), "    let ANSWER = 42;");
    assert_eq!(app.key_chord_pending(), None);
    // A chord the editor does not have goes nowhere, and types nothing.
    assert!(app.key_down(VirtualKey::from_char('K'), ctrl));
    assert!(app.key_down(VirtualKey::from_char('Q'), ShiftState::empty()));
    assert!(app.key_press('q'));
    assert_eq!(app[e].line_text(1), "    let ANSWER = 42;");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn menu_items_show_editor_keys_without_binding_them() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let item = app[ide]
        .command_list()
        .iter()
        .find(|c| c.cmd == IdeCommand::QuickFix)
        .and_then(|c| c.item)
        .unwrap();
    let mi = app.get::<MenuItem>(item).unwrap();
    // Ctrl+1 is Focus Editor's outside the editor: Quick Fix shows it.
    assert_eq!(mi.shortcut(), ShortCut::none());
    assert!(mi.caption().ends_with("\tCtrl+1"), "{}", mi.caption());
    let item = app[ide]
        .command_list()
        .iter()
        .find(|c| c.cmd == IdeCommand::FocusEditor)
        .and_then(|c| c.item)
        .unwrap();
    assert_eq!(app.get::<MenuItem>(item).unwrap().shortcut(), sc("Ctrl+1"));
    // The palette and the keyboard reference show the profile's keys.
    let row = app[ide]
        .key_rows()
        .into_iter()
        .find(|r| r.command == "Quick Fix")
        .unwrap();
    assert_eq!(row.key, "Ctrl+1");
}

#[test]
fn editing_a_key_makes_a_custom_profile_and_old_keys_migrate() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_shortcuts(app, &[(IdeCommand::Save, sc("F2"))])
    });
    assert_eq!(
        app[ide].active_key_profiles(),
        ("Custom".to_string(), "Custom".to_string())
    );
    assert_eq!(app[ide].shortcut_of(IdeCommand::Save), sc("F2"));
    assert_eq!(
        app[ide].shortcut_of(ext("Editor.DeleteLine")),
        sc("Ctrl+D"),
        "the rest as before"
    );
    let custom = app[ide].key_profiles().get("Custom").unwrap().clone();
    assert_eq!(custom.keys, vec![("Save".to_string(), "F2".to_string())]);

    // Keys set in an older version (`key.X=...`) become "Custom".
    let (mut app, ide) = self::ide();
    let dir = temp_dir("migrate");
    let file = dir.join("settings.txt");
    std::fs::write(&file, "key.Save=F2\nkey.Editor.NextOccurrence=Alt+J\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.use_settings_file(app, file.clone()));
    assert_eq!(
        app[ide].active_key_profiles(),
        ("Custom".to_string(), "Custom".to_string())
    );
    assert_eq!(app[ide].shortcut_of(IdeCommand::Save), sc("F2"));
    assert_eq!(
        app[ide].shortcut_of(ext("Editor.NextOccurrence")),
        sc("Alt+J")
    );
    assert_eq!(
        app[ide].shortcut_of(IdeCommand::RunApp),
        sc("F9"),
        "Delphi underneath"
    );
    let saved = std::fs::read_to_string(dir.join("keymaps").join("Custom.keys")).unwrap();
    assert!(
        saved.contains("Save = F2")
            && saved.contains("@ide-base = Delphi")
            && saved.contains("@editor-base = Eclipse"),
        "{saved}"
    );
    let settings = std::fs::read_to_string(&file).unwrap();
    assert!(
        settings.contains("feature.keys.ide=Custom") && !settings.contains("key.Save"),
        "{settings}"
    );
    // The next start reads the profile back.
    let (mut app2, ide2) = self::ide();
    app2.with_taken_as::<Ide, _>(ide2, |app, i| i.use_settings_file(app, file.clone()));
    assert_eq!(app2[ide2].shortcut_of(IdeCommand::Save), sc("F2"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a control that carries a key is (for the messages).
fn describe(app: &App, id: ComponentId) -> String {
    if let Some(m) = app.get::<MenuItem>(id) {
        return format!(
            "menu item \"{}\"",
            m.caption().replace('\t', " ").replace('&', "")
        );
    }
    app.get_dyn(id)
        .map(|c| format!("{} {}", c.class_name(), c.name()))
        .unwrap_or_else(|| format!("{id:?}"))
}

/// Every profile pair the IDE can be in (each built-in one for both layers, and the defaults).
fn profile_pairs() -> Vec<(String, String)> {
    let mut combos: Vec<(String, String)> = keys::builtin_profiles()
        .iter()
        .map(|p| (p.name.clone(), p.name.clone()))
        .collect();
    combos.push((keys::DEFAULT_IDE.into(), keys::DEFAULT_EDITOR.into()));
    combos
}

/// Outside the code editors no stroke runs two commands, no single key hides a chord that starts
/// with it, and every key carried by a menu item or action is the one its command has now.
#[test]
fn no_key_runs_two_commands_outside_the_editors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let mut found = Vec::new();
    for (i, e) in profile_pairs() {
        use_profiles(&mut app, ide, &i, &e);
        let b = app[ide].bound_keys(&app);
        let mut named: Vec<(String, ShortCut)> = Vec::new();
        // Only what can run now: Step Over and Continue share keys with commands that are off until a
        // program runs, and that is how they take turns.
        let live = |id: ComponentId| {
            app.get::<MenuItem>(id)
                .map(|m| m.enabled() && m.visible())
                .or_else(|| app.get::<Action>(id).map(|a| a.enabled()))
                .unwrap_or(true)
        };
        for (k, cmd, id) in b.global.iter().filter(|(_, _, id)| live(*id)) {
            let _ = id;
            let n = command_key(*cmd);
            if !named.iter().any(|(m, l)| *m == n && l == k) {
                named.push((n, *k));
            }
        }
        for (k, names) in keys::conflicts(&named) {
            found.push(format!(
                "IDE {i}, editor {e}: {k} runs {}",
                names.join(" and ")
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The key of every IDE-layer command is on its menu item or action (none lost to a clash with an
/// extra key), the editor layer's keys are in the editors' map with their action, and a key pressed
/// reaches exactly the control that carries it.
#[test]
fn every_registered_key_is_dispatched_to_its_command() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let mut found = Vec::new();
    for (i, e) in profile_pairs() {
        use_profiles(&mut app, ide, &i, &e);
        let b = app[ide].bound_keys(&app);
        let all: Vec<(IdeCommand, String, ShortCut)> = app[ide]
            .command_list()
            .iter()
            .map(|c| (c.cmd, command_key(c.cmd), app[ide].shortcut_of(c.cmd)))
            .collect();
        let mut seen = HashSet::new();
        for (cmd, key, sc) in all
            .iter()
            .filter(|(_, k, s)| s.key.is_some() && seen.insert(k.clone()))
        {
            match Layer::of(key) {
                Layer::Ide => {
                    if !b.global.iter().any(|(k, c, _)| k == sc && c == cmd) {
                        found.push(format!(
                            "IDE {i}, editor {e}: {key} ({sc}) is on no menu item or action"
                        ));
                    }
                }
                Layer::Editor => {
                    let want = keys::editor_action(key)
                        .map(EditorAction::from_name)
                        .unwrap_or_else(|| EditorAction::Command(key.clone()));
                    // A stroke an earlier binding has already is that one's (the layer's conflicts are tested above).
                    if !b.editor.iter().any(|(k, a)| k == sc && *a == want)
                        && !b.editor.iter().any(|(k, _)| k == sc)
                    {
                        found.push(format!(
                            "IDE {i}, editor {e}: {key} ({sc}) is not in the editors' key map"
                        ));
                    }
                }
            }
        }
        for (k, cmd, id) in &b.global {
            let Some(vk) = k.key.filter(|_| !k.is_chord()) else {
                continue;
            };
            // A command that is off now (Step Over with no program running) is not reached, and says so.
            let off = app
                .get::<MenuItem>(*id)
                .map(|m| !m.enabled() || !m.visible())
                .or_else(|| app.get::<Action>(*id).map(|a| !a.enabled()))
                .unwrap_or(false);
            // (A command in two menus has two items with its key: either one runs it.)
            let same_command =
                |o: ComponentId| b.global.iter().any(|(_, c, i)| *i == o && c == cmd);
            match app.shortcut_owner(vk, k.shift) {
                Some(o) if o == *id || same_command(o) => {}
                None if off => {}
                other => found.push(format!(
                    "IDE {i}, editor {e}: {k} ({}) reaches {}, not {}",
                    command_key(*cmd),
                    other.map_or("nothing".into(), |o| describe(&app, o)),
                    describe(&app, *id)
                )),
            }
            if ShortCut::parse(&k.to_string()) != Some(*k) {
                found.push(format!("{k} does not read back from its text"));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// A key of a feature added lately must not be taken from it in the code editors by an editor-layer
/// command (Shift+Ctrl+R used to open Go to File instead of Rename with Preview).
#[test]
fn refactor_sql_remote_dock_and_other_feature_commands_keep_their_keys_in_the_code_editors() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let mut found = Vec::new();
    // In the profiles whose editor keys give Ctrl+Enter to Insert Line (VS Code's, Visual Studio's, Delphi's)
    // the SQL editor's Run keeps its own key, Ctrl+Alt+Enter: Ctrl+Enter is the editor's there.
    for (i, e) in profile_pairs() {
        use_profiles(&mut app, ide, &i, &e);
        let b = app[ide].bound_keys(&app);
        for (k, cmd, _) in &b.global {
            let key = command_key(*cmd);
            if key == "SqlEditor.Run"
                && *k == sc("Ctrl+Enter")
                && !e.eq_ignore_ascii_case("Eclipse")
                && !e.eq_ignore_ascii_case("IntelliJ IDEA")
            {
                continue;
            }
            let new = [
                "Refactor.",
                "SqlEditor.",
                "Remote.",
                "Dock.",
                "Onboarding.",
                "DbPlan.",
                "Craw.",
                "A11y.",
                "Access.",
            ]
            .iter()
            .any(|p| key.starts_with(p))
                || matches!(cmd, IdeCommand::ProgramReset);
            if !new {
                continue;
            }
            if let Some((_, a)) = b.editor.iter().find(|(x, _)| x == k)
                && *a != EditorAction::Command(key.clone())
            {
                found.push(format!(
                    "IDE {i}, editor {e}: {k} is {key} outside the editors but {a:?} in them"
                ));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The pressed key really runs the command: Ctrl+Enter is the SQL editor's Run (it says there is no
/// script when a Rust file is open).
#[test]
fn ctrl_enter_in_a_rust_file_runs_the_sql_run_command() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let dir = temp_dir("pressed");
    let main = dir.join("src/main.rs");
    std::fs::write(&main, "fn main() {}\n").unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &main,
            Some(TextPos::new(0, 0))
        ))
        .unwrap()
    );
    let e = app[ide].docs[0].editor;
    assert!(app.set_focus(e.id()));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status(app, "nothing yet"));
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    assert!(app.key_down(VirtualKey::RETURN, ctrl));
    assert!(
        app[ide].last_message.contains("SQL script"),
        "Ctrl+Enter ran no SQL command: {}",
        app[ide].last_message
    );
    let _ = std::fs::remove_dir_all(&dir);
}
