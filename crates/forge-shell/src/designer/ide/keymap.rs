//! Key mappings: every command's key comes from the key profiles
//! (`crate::keys`), the IDE layer's (Delphi unless chosen otherwise) for
//! the menus' commands and the editor layer's (Eclipse) for editing and
//! code navigation; a command a profile does not name keeps its default.
//! Tools > Options > Keyboard picks the profiles and edits keys (an edit
//! makes a user profile, `%APPDATA%\Final Forge\keymaps\*.keys`; keys set
//! in older versions, `key.<Command>=<key>` in the settings, became the
//! profile "Custom").  The menus, the command palette, the tool bar's
//! hints, the code editors' key maps and Help > Keyboard Shortcuts all
//! show the current keys.
//!
//! In a code editor the editor layer's keys win (Ctrl+1 is Eclipse's Quick
//! Fix there and View > Focus > Editor elsewhere).  Outside it an editor
//! command's key works when no IDE command has it, except the editing
//! actions' (Delete Line, Move Line...), which only edit with the editor
//! focused.

use super::*;
use crate::keys::{self, KeyProfile, KeyProfiles, Layer};
use ccl::actnlist::Action;
use ccl::extra::{EditorAction, EditorKeyMap};

/// A command of the menus.
#[derive(Clone, Debug)]
pub struct CommandInfo {
    pub cmd: IdeCommand,
    /// `File: Save`.
    pub name: String,
    /// Its menu item (`None`: a feature's palette-only command).
    pub item: Option<ComponentId>,
    pub default: ShortCut,
    /// The menu item's caption (without a key).
    pub caption: String,
}

/// The keys in force (see [`Ide::bound_keys`]).
#[derive(Clone, Debug, Default)]
pub struct BoundKeys {
    /// Outside the code editors: the stroke, the command it runs and the menu item or action that
    /// carries it.
    pub global: Vec<(ShortCut, IdeCommand, ComponentId)>,
    /// In the code editors.
    pub editor: Vec<(ShortCut, EditorAction)>,
}

/// The settings: the profile of each layer.
const SET_IDE: &str = "keys.ide";
const SET_EDITOR: &str = "keys.editor";

/// The key profiles in use, and what the editors' key maps are made of.
#[derive(Default)]
pub struct KeyState {
    pub(super) profiles: KeyProfiles,
    /// The code editors' key map (from the profiles).
    editor_map: EditorKeyMap,
    /// A chord's first stroke shown in the status bar.
    chord_shown: Option<ShortCut>,
}

/// The settings' key for `cmd` (`ToggleInlayHints`; a feature's command:
/// its id).
pub fn command_key(cmd: IdeCommand) -> String {
    match cmd {
        IdeCommand::Ext(super::ExtCommand(id)) => id.to_string(),
        cmd => format!("{cmd:?}"),
    }
}

/// A readable name for `cmd` where no caption is known (`ToggleInlayHints`
/// -> "Toggle Inlay Hints").  `command_key` stays the stored id: changing it
/// would lose saved key bindings.
#[allow(dead_code)]
pub fn command_display_name(cmd: IdeCommand) -> String {
    let key = command_key(cmd);
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in key.chars() {
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    out
}

/// Whether two keys cannot both work: the same, or one the first stroke of
/// the other's chord.
pub fn clash(a: ShortCut, b: ShortCut) -> bool {
    a.key.is_some()
        && b.key.is_some()
        && (a == b
            || (a.is_chord() && !b.is_chord() && a.first() == b)
            || (b.is_chord() && !a.is_chord() && b.first() == a))
}

impl Ide {
    /// The key of `cmd` now (`None`: it has none).
    pub fn shortcut_of(&self, cmd: IdeCommand) -> ShortCut {
        let default = self
            .commands
            .iter()
            .find(|c| c.cmd == cmd)
            .map(|c| c.default)
            .unwrap_or_default();
        self.keys.profiles.key(&command_key(cmd), default)
    }

    /// Every command once with its settings key and current key.
    pub fn effective_keys(&self) -> Vec<(IdeCommand, String, ShortCut)> {
        let mut out: Vec<(IdeCommand, String, ShortCut)> = Vec::new();
        let mut seen: std::collections::HashSet<String> =
            std::collections::HashSet::with_capacity(self.commands.len());
        for c in &self.commands {
            let key = command_key(c.cmd);
            if !seen.contains(&key) {
                let sc = self.keys.profiles.key(&key, c.default);
                seen.insert(key.clone());
                out.push((c.cmd, key, sc));
            }
        }
        out
    }

    /// The key `cmd` has outside the code editors: none for an editing
    /// action, nor for an editor command whose key an IDE command has.
    pub fn global_shortcut_of(&self, cmd: IdeCommand) -> ShortCut {
        let all = self.effective_keys();
        let ide_keys = ide_layer_keys(&all);
        let key = command_key(cmd);
        let sc = self.shortcut_of(cmd);
        global_key(&key, sc, &ide_keys)
    }

    /// [`Self::global_shortcut_of`] with the keys computed once by the caller
    /// (`effective_keys`, `ide_layer_keys`): a loop over every command must
    /// not recompute them for each.
    pub fn global_shortcut_in(&self, cmd: IdeCommand, ide_keys: &[ShortCut]) -> ShortCut {
        global_key(&command_key(cmd), self.shortcut_of(cmd), ide_keys)
    }

    /// The menu commands (for the key mappings page).
    pub fn command_list(&self) -> &[CommandInfo] {
        &self.commands
    }

    /// The key profiles (Tools > Options > Keyboard works on a copy).
    pub fn key_profiles(&self) -> &KeyProfiles {
        &self.keys.profiles
    }

    /// The profile of each layer now: `(IDE, editor)`.
    pub fn active_key_profiles(&self) -> (String, String) {
        (
            self.keys.profiles.active(Layer::Ide),
            self.keys.profiles.active(Layer::Editor),
        )
    }

    /// Takes the profiles as Tools > Options > Keyboard left them: the
    /// layers' choice goes into the settings, the user's profiles into
    /// their folder, the keys everywhere.
    pub fn set_key_profiles(&mut self, app: &mut App, profiles: KeyProfiles) {
        if profiles == self.keys.profiles {
            return;
        }
        self.keys.profiles = profiles;
        self.store_key_profiles(app);
        self.apply_shortcuts(app);
    }

    /// Chooses the profile of each layer by name.
    pub fn use_key_profiles(&mut self, app: &mut App, ide: &str, editor: &str) {
        let mut p = self.keys.profiles.clone();
        p.ide = ide.to_string();
        p.editor = editor.to_string();
        self.set_key_profiles(app, p);
    }

    /// Where the user's profiles are: `keymaps` beside the settings file
    /// (none without one: tests keep theirs in memory).
    pub fn keymaps_dir(&self) -> Option<std::path::PathBuf> {
        self.settings_file
            .as_ref()
            .and_then(|f| f.parent())
            .map(|d| d.join("keymaps"))
    }

    /// Writes the layers' choice and the user's profiles.
    pub fn store_key_profiles(&mut self, app: &mut App) {
        let (ide, editor) = (
            self.keys.profiles.ide.clone(),
            self.keys.profiles.editor.clone(),
        );
        self.settings.features.set(SET_IDE, ide);
        self.settings.features.set(SET_EDITOR, editor);
        if let Some(dir) = self.keymaps_dir()
            && let Err(e) = self.keys.profiles.save_dir(&dir)
        {
            self.set_status(
                app,
                format!("Could not save the key profiles in {}: {e}", dir.display()),
            );
        }
        self.save_settings(app);
    }

    /// Reads the user's profiles and the layers' choice (when the settings
    /// are read).  Keys set before there were profiles become the profile
    /// "Custom", used by both layers.
    pub fn load_key_profiles(&mut self, app: &mut App) {
        let mut p = KeyProfiles {
            custom: self
                .keymaps_dir()
                .map(|d| KeyProfiles::load_dir(&d))
                .unwrap_or_default(),
            ..Default::default()
        };
        p.ide = self
            .settings
            .features
            .get(SET_IDE)
            .unwrap_or_default()
            .to_string();
        p.editor = self
            .settings
            .features
            .get(SET_EDITOR)
            .unwrap_or_default()
            .to_string();
        let old = std::mem::take(&mut self.settings.shortcuts);
        let migrate = !old.is_empty() && p.ide.is_empty() && p.editor.is_empty();
        self.keys.profiles = p;
        if migrate {
            let mut c = KeyProfile {
                name: "Custom".into(),
                ide_base: keys::DEFAULT_IDE.into(),
                editor_base: keys::DEFAULT_EDITOR.into(),
                ..Default::default()
            };
            for (k, v) in &old {
                c.set(k, v);
            }
            self.keys.profiles.add_and_use(c);
            self.store_key_profiles(app);
        } else if !old.is_empty() {
            self.save_settings(app);
        }
    }

    /// Puts the current keys on the menu items, in the command palette's
    /// names, in the tool bar's hints and in the code editors.
    pub fn apply_shortcuts(&mut self, app: &mut App) {
        self.palette_commands.clear();
        let all = self.effective_keys();
        let ide_keys = ide_layer_keys(&all);
        let mut by_cmd: std::collections::HashMap<IdeCommand, ShortCut> =
            std::collections::HashMap::with_capacity(all.len());
        for (c, _, s) in &all {
            by_cmd.entry(*c).or_insert(*s);
        }
        let key_of = |cmd: IdeCommand| by_cmd.get(&cmd).copied().unwrap_or_default();
        for c in self.commands.clone() {
            let sc = key_of(c.cmd);
            if let Some(mi) = c.item.and_then(|i| app.get_mut::<MenuItem>(i)) {
                // A key only the editor takes is shown, not bound.
                let global = global_key(&command_key(c.cmd), sc, &ide_keys);
                let caption = if global == sc || sc.key.is_none() {
                    c.caption.clone()
                } else {
                    format!("{}\t{sc}", c.caption)
                };
                if mi.shortcut() != global {
                    mi.set_shortcut(global);
                }
                if mi.caption() != caption && c.cmd != IdeCommand::Reopen {
                    mi.set_caption(caption);
                }
            }
            let name = if sc.key.is_none() {
                c.name.clone()
            } else {
                format!("{}  ({sc})", c.name)
            };
            self.palette_commands.push((name, c.cmd));
        }
        let key = |ide: &Ide, cmd: IdeCommand| {
            let sc = ide.shortcut_of(cmd);
            // Del is the designer's own key for Delete.
            if sc.key.is_none() && cmd == IdeCommand::Delete {
                "Del".to_string()
            } else {
                sc.to_string()
            }
        };
        for (cmd, id, base) in self.tool_buttons.clone() {
            let k = key(self, cmd);
            let mut hint = if k.is_empty() {
                base
            } else {
                format!("{base} ({k})")
            };
            if cmd == IdeCommand::RunApp {
                let (compile, reset) = (
                    key(self, IdeCommand::Compile),
                    key(self, IdeCommand::ProgramReset),
                );
                if !compile.is_empty() {
                    hint.push_str(&format!("; {compile} compiles it"));
                }
                if !reset.is_empty() {
                    hint.push_str(&format!(", {reset} stops it"));
                }
            }
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_hint(hint);
            }
        }
        self.apply_feature_keys(app);
        self.apply_editor_keys(app, &all);
        self.refresh_code_popup_keys(app);
    }

    /// The code editors' key map: the editor layer's keys (its commands the
    /// editor does not run itself go back to the IDE), then the IDE
    /// layer's clipboard and undo keys, then the classic extra keys.
    pub fn apply_editor_keys(&mut self, app: &mut App, all: &[(IdeCommand, String, ShortCut)]) {
        let mut b: Vec<(ShortCut, EditorAction)> = Vec::new();
        for (_, key, sc) in all
            .iter()
            .filter(|(_, k, s)| s.key.is_some() && Layer::of(k) == Layer::Editor)
        {
            let action = keys::editor_action(key)
                .map(EditorAction::from_name)
                .unwrap_or_else(|| EditorAction::Command(key.clone()));
            b.push((*sc, action));
        }
        for (_, key, sc) in all
            .iter()
            .filter(|(_, k, s)| s.key.is_some() && Layer::of(k) == Layer::Ide)
        {
            if let Some(a) = keys::editor_action(key) {
                // An editor chord's first stroke is the editor's.
                if !b.iter().any(|(k, _)| clash(*k, *sc)) {
                    b.push((*sc, EditorAction::from_name(a)));
                }
            }
        }
        for (k, a) in keys::EDITOR_EXTRA_KEYS {
            let sc = ShortCut::parse(k).unwrap_or_default();
            if !b.iter().any(|(x, _)| clash(*x, sc)) && !all.iter().any(|(_, _, s)| clash(*s, sc)) {
                b.push((sc, EditorAction::from_name(a)));
            }
        }
        self.keys.editor_map = EditorKeyMap::new(b);
        let mut editors: Vec<Handle<ccl::extra::CodeEdit>> =
            self.docs.iter().map(|d| d.editor).collect();
        editors.extend(self.rfm_memo);
        for e in editors {
            if app.exists(e.id()) {
                app[e].set_key_map(self.keys.editor_map.clone());
            }
        }
    }

    /// A new code editor: the key map, and its keys for IDE commands.
    pub fn wire_editor_keys(&mut self, app: &mut App, editor: Handle<ccl::extra::CodeEdit>) {
        let me = self.me();
        app[editor].set_key_map(self.keys.editor_map.clone());
        app[editor]
            .on_key_command
            .set(move |app, sender, a: &mut ccl::extra::KeyCommandArgs| {
                a.handled = true;
                let (sid, command) = (sender.base().id(), a.command.clone());
                // The command runs once the editor is back (it may act on it).
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute_command_key(app, &command)
                    });
                });
            });
    }

    /// Runs the command with settings key `key` (`FormatDocument`,
    /// `Nav.GotoDefinition`).
    pub fn execute_command_key(&mut self, app: &mut App, key: &str) {
        if let Some(cmd) = self
            .commands
            .iter()
            .map(|c| c.cmd)
            .find(|c| command_key(*c) == key)
        {
            self.execute(app, cmd);
        }
    }

    /// What the keys really run, read back from the controls that carry them (the audit of the
    /// keyboard): every stroke outside the code editors with the command it runs (a menu item's key,
    /// an action's key or extra key), and the code editors' own map.
    pub fn bound_keys(&self, app: &App) -> BoundKeys {
        let mut global: Vec<(ShortCut, IdeCommand, ComponentId)> = Vec::new();
        for c in &self.commands {
            if let Some(mi) = c.item.and_then(|i| app.get::<MenuItem>(i)) {
                let k = mi.shortcut();
                if k.key.is_some() {
                    global.push((k, c.cmd, c.item.unwrap()));
                }
            }
        }
        for (cmd, id) in &self.feature_key_actions() {
            if let Some(a) = app.get::<Action>(*id) {
                let k = a.shortcut();
                if k.key.is_some() {
                    global.push((k, *cmd, *id));
                }
                global.extend(
                    a.secondary_shortcuts()
                        .iter()
                        .filter(|k| k.key.is_some())
                        .map(|k| (*k, *cmd, *id)),
                );
            }
        }
        BoundKeys {
            global,
            editor: self
                .keys
                .editor_map
                .bindings()
                .iter()
                .map(|(k, a)| (*k, a.clone()))
                .collect(),
        }
    }

    /// The code editors' key map now.
    pub fn editor_key_map(&self) -> &EditorKeyMap {
        &self.keys.editor_map
    }

    /// The keys set in Key Mappings: `(command, key)`.  A key that differs
    /// from what the profiles give goes into the user profile of its layer
    /// (the first edit of a built-in profile makes one, "Custom").
    pub fn set_shortcuts(&mut self, app: &mut App, keys: &[(IdeCommand, ShortCut)]) {
        let mut p = self.keys.profiles.clone();
        for (cmd, sc) in keys {
            if self.shortcut_of(*cmd) != *sc {
                let default = self
                    .commands
                    .iter()
                    .find(|c| c.cmd == *cmd)
                    .map(|c| c.default)
                    .unwrap_or_default();
                p.set_key(&command_key(*cmd), *sc, default);
            }
        }
        self.set_key_profiles(app, p);
        self.apply_shortcuts(app);
    }

    /// Shows a chord's first stroke in the status bar while the second is
    /// awaited (from the idle loop).
    pub fn keys_idle(&mut self, app: &mut App) {
        let pending = app.key_chord_pending();
        if pending == self.keys.chord_shown {
            return;
        }
        self.keys.chord_shown = pending;
        if let Some(k) = pending {
            self.set_status(
                app,
                format!(
                    "({k}) was pressed: waiting for the second key of the chord (Esc cancels)..."
                ),
            );
        }
    }
}

/// The key `sc` of command `key` outside the editors (`all`: every
/// command's key).
/// The keys the IDE-layer commands have (the ones an editor-layer key must not clash with).
pub fn ide_layer_keys(all: &[(IdeCommand, String, ShortCut)]) -> Vec<ShortCut> {
    all.iter()
        .filter(|(_, k, s)| s.key.is_some() && Layer::of(k) == Layer::Ide)
        .map(|(_, _, s)| *s)
        .collect()
}

pub fn global_key(key: &str, sc: ShortCut, ide_keys: &[ShortCut]) -> ShortCut {
    if Layer::of(key) == Layer::Ide || sc.key.is_none() {
        return sc;
    }
    if keys::focus_only(key) || ide_keys.iter().any(|s| clash(*s, sc)) {
        return ShortCut::none();
    }
    sc
}
