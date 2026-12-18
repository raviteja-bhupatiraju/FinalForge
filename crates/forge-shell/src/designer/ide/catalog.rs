//! The command catalog: everything the IDE can run by name, in one list.
//!
//! It is the registry the menus are made from (`Ide::commands`: every menu
//! item, every feature's palette-only command), with what a user or an agent
//! needs to choose among them: the stable id (the key-mapping settings key),
//! the name (`Project: Add Package`), the menu path (`Project > Add
//! Package...`), the current key, whether the command can run now (the menu
//! item's enabled state: the one rule the menus use) and whether it is
//! checked.  The command bar's command mode lists it, with the entries that
//! depend on the IDE's state ([`Ide::dynamic_catalog`]: recent projects, open
//! tabs, color themes, project templates).  MCP's `list_commands` reads the
//! same registry and the same ids ([`Ide::command_catalog`] is the one place
//! that turns it into rows; `resolve_command` finds an entry by id or name).

use std::path::PathBuf;

use super::*;
use crate::discover::quickbar::Mode;
use ccl::actnlist::Action;

/// What a catalog entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum CatalogAction {
    /// A command of the registry.
    Command(IdeCommand),
    /// File > Reopen: a recent project.
    OpenRecent(PathBuf),
    /// An open editor tab.
    SwitchTo(PathBuf),
    /// A VS Code color theme (its catalog id).
    Theme(String),
    /// New Project from a template (its key).
    NewProject(&'static str),
    /// The command bar changes mode (`Go to Line...` puts `:` in the box).
    BarMode(Mode),
}

/// One row of the catalog.
#[derive(Clone, Debug)]
pub struct CatalogEntry {
    /// Stable: a command's settings key (`SaveAll`, `Debug.StepOver`), else
    /// `recent:<path>`, `tab:<path>`, `theme:<id>`, `template:<key>`.
    pub id: String,
    /// `File: Save All`.
    pub name: String,
    /// The command's caption with its access key (`Sa&ve All`; the leaf of the menu path).
    pub caption: String,
    /// `File > Save All`; empty for a palette-only command.
    pub menu_path: String,
    /// The key it has now (none: `ShortCut::none()`).
    pub shortcut: ShortCut,
    pub enabled: bool,
    /// Why it is disabled (shown dimmed beside it).
    pub reason: &'static str,
    /// `Some` for a command with a check mark (a toggle).
    pub checked: Option<bool>,
    pub in_menu: bool,
    pub action: CatalogAction,
}

/// Said beside a command that cannot run now.
pub const NOT_NOW: &str = "not available now (it needs a project, a file or a selection)";

impl Ide {
    /// Every command of the registry once, in menu order: the list MCP's
    /// `list_commands` and the command bar share.
    pub fn command_catalog(&self, app: &App) -> Vec<CatalogEntry> {
        let actions = self.feature_key_actions();
        let mut seen = std::collections::HashSet::with_capacity(self.commands.len());
        let mut out = Vec::with_capacity(self.commands.len());
        for c in &self.commands {
            let id = command_key(c.cmd);
            if !seen.insert(id.clone()) {
                continue;
            }
            let (enabled, checked) = self.command_state(app, c, &actions);
            let shortcut = self.shortcut_of(c.cmd);
            let menu_path = if c.item.is_some() {
                menu_path_of(&c.name, &c.caption)
            } else {
                String::new()
            };
            out.push(CatalogEntry {
                id,
                name: c.name.clone(),
                caption: c.caption.split('\t').next().unwrap_or_default().to_string(),
                menu_path,
                shortcut,
                enabled,
                reason: if enabled { "" } else { NOT_NOW },
                checked,
                in_menu: c.item.is_some(),
                action: CatalogAction::Command(c.cmd),
            });
        }
        out
    }

    /// Whether `c` can run now (its menu item's enabled state, else its action's) and its check
    /// mark (`Some` for a toggle): the one rule the menus, the catalog and the ribbon share.
    pub fn command_state(
        &self,
        app: &App,
        c: &keymap::CommandInfo,
        actions: &[(IdeCommand, ComponentId)],
    ) -> (bool, Option<bool>) {
        let item = c.item.and_then(|i| app.get::<MenuItem>(i));
        let action_enabled = actions
            .iter()
            .find(|(cmd, _)| *cmd == c.cmd)
            .and_then(|(_, a)| app.get::<Action>(*a))
            .map(|a| a.enabled());
        let enabled = item.map(|m| m.enabled()).or(action_enabled).unwrap_or(true);
        let toggle = self.menu_toggles.iter().any(|(cmd, _)| *cmd == c.cmd);
        (enabled, toggle.then(|| item.is_some_and(|m| m.checked())))
    }

    /// The entries that depend on the IDE's state: `Open Recent: x`, `Switch
    /// to y.rs`, `Color Theme: Monokai`, `New Project: Console`, and the
    /// bar's own `Go to ...` modes.
    pub fn dynamic_catalog(&self, themes: &[crate::vsctheme::Entry]) -> Vec<CatalogEntry> {
        let mut out = Vec::new();
        let mut push = |id: String, name: String, action: CatalogAction| {
            out.push(CatalogEntry {
                id,
                caption: name.clone(),
                name,
                menu_path: String::new(),
                shortcut: ShortCut::none(),
                enabled: true,
                reason: "",
                checked: None,
                in_menu: false,
                action,
            });
        };
        push(
            "bar:line".into(),
            "Go to Line...".into(),
            CatalogAction::BarMode(Mode::Line),
        );
        push(
            "bar:symbol".into(),
            "Go to Symbol in File...".into(),
            CatalogAction::BarMode(Mode::FileSymbols),
        );
        push(
            "bar:workspace".into(),
            "Go to Symbol in Project...".into(),
            CatalogAction::BarMode(Mode::WorkspaceSymbols),
        );
        push(
            "bar:text".into(),
            "Search Text in Files...".into(),
            CatalogAction::BarMode(Mode::Text),
        );
        push(
            "bar:settings".into(),
            "Open Settings...".into(),
            CatalogAction::BarMode(Mode::Settings),
        );
        push(
            "bar:recent".into(),
            "Open Recent Project...".into(),
            CatalogAction::BarMode(Mode::Recent),
        );
        for p in &self.settings.recent_projects {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string());
            push(
                format!("recent:{}", p.display()),
                format!("Open Recent: {name}"),
                CatalogAction::OpenRecent(p.clone()),
            );
        }
        for d in &self.docs {
            let name = d
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            push(
                format!("tab:{}", d.path.display()),
                format!("Switch to {name}"),
                CatalogAction::SwitchTo(d.path.clone()),
            );
        }
        for t in themes {
            push(
                format!("theme:{}", t.id),
                format!("Color Theme: {}", t.label),
                CatalogAction::Theme(t.id.clone()),
            );
        }
        for w in crate::designer::wizards::Wizard::all() {
            if let (Some(key), true) = (w.key(), w.makes_project()) {
                push(
                    format!("template:{key}"),
                    format!("New Project: {}", w.title()),
                    CatalogAction::NewProject(key),
                );
            }
        }
        out
    }
}

/// `Project > Add Package...` from the registry's name (`Project: Add
/// Package`) and the item's caption (`&Add Package...`).
pub fn menu_path_of(name: &str, caption: &str) -> String {
    let mut parts: Vec<&str> = name.split(": ").collect();
    parts.pop();
    let cap = caption
        .split('\t')
        .next()
        .unwrap_or_default()
        .replace('&', "");
    parts.push(&cap);
    parts.join(" > ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_path_has_the_menus_and_the_caption() {
        assert_eq!(
            menu_path_of("Project: Add Package", "&Add Package..."),
            "Project > Add Package..."
        );
        assert_eq!(
            menu_path_of("View: Theme: Dark", "&Dark"),
            "View > Theme > Dark"
        );
    }
}
