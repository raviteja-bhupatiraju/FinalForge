//! Search Everywhere and the command palette: one box over every command
//! (built-in and the features'), the project's files, the active file's
//! symbols, the workspace's symbols, settings and help topics.
//!
//! Rows show the command's category, its current key and whether it can
//! run now; recently used commands come first.  A prefix narrows the box
//! (`crate::discover::search`): `>` commands (View > Command Palette,
//! Shift+Ctrl+P, opens the box with it), `/` files, `@` symbols of the
//! file, `#` symbols of the workspace, `:` a line, `%` settings, `?` help
//! topics; `?` alone lists the prefixes.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::discover::help::Topic;
use crate::discover::search::{self, Item, Kind, Scope};
use ccl::extra::TextPos;

pub const EVERYWHERE: &str = "Palette.SearchEverywhere";
pub const COMMANDS_ONLY: &str = "Palette.Commands";
/// Eclipse's Key Assist: the commands that have a key, to read or run.
pub const KEY_ASSIST: &str = "Help.KeyAssist";
/// Eclipse's Window > Show View: every view in a list, to open and focus.
pub const SHOW_VIEW: &str = "Palette.ShowView";
/// The command bar's own keys: Ctrl+P files, Shift+Ctrl+P commands (a profile that keeps them for
/// something else leaves these unset and binds the Go to File and Command Palette commands).
pub const BAR_FILES: &str = "Bar.Files";
pub const BAR_COMMANDS: &str = "Bar.Commands";

/// Recently used commands, most recent first (`|`-separated keys).
pub(super) const RECENT_SETTING: &str = "palette.recent";
pub(super) const MAX_RECENT: usize = 12;

/// Settings the box finds: `(name, Options page, where on it)`.
pub(super) const SETTINGS: &[(&str, &str, &str)] = &[
    ("Editor: Font", "Editor", "Font"),
    ("Editor: Font Size", "Editor", "Size"),
    ("Editor: Tab Width", "Editor", "Tab width"),
    ("Editor: Hover Delay", "Editor", "Hover delay"),
    ("Editor: Line Numbers", "Editor", "Line numbers"),
    (
        "Editor: Highlight the Current Line",
        "Editor",
        "Highlight the current line",
    ),
    ("Editor: Indent Guides", "Editor", "Indent guides"),
    ("Editor: Code Folding", "Editor", "Code folding"),
    ("Editor: Minimap", "Editor", "Minimap"),
    ("Editor: Inlay Type Hints", "Editor", "Inlay type hints"),
    ("Editor: Dark Colors (Theme)", "Editor", "Dark colors"),
    (
        "Environment: External Editor",
        "Environment",
        "External editor",
    ),
    (
        "Environment: Toolchain (cargo, rust-analyzer)",
        "Environment",
        "cargo and rust-analyzer",
    ),
    ("Form Designer: Grid Size", "Form Designer", "Grid size"),
    (
        "Form Designer: Show the Grid",
        "Form Designer",
        "Show the grid",
    ),
    (
        "Form Designer: Snap to the Grid",
        "Form Designer",
        "Snap to the grid",
    ),
    (
        "Form Designer: Alignment Guides",
        "Form Designer",
        "Alignment guides",
    ),
    (
        "Form Designer: Show Anchors",
        "Form Designer",
        "Show anchors",
    ),
    (
        "Form Designer: Snap to Text Baselines",
        "Form Designer",
        "Snap to text baselines",
    ),
    (
        "Form Designer: Control Spacing and Padding",
        "Form Designer",
        "Control spacing",
    ),
    (
        "Form Designer: Guide Colors",
        "Form Designer",
        "Guide colors",
    ),
    ("Python: Interpreter", "Python", "Interpreter"),
    ("Python: Language Server", "Python", "Language server"),
    (
        "Languages: Build Tools and Language Servers (Rust, Nim, Zig)",
        "Languages",
        "each language's row",
    ),
    (
        "AI Assistant: Provider, Model and Key",
        "AI Assistant",
        "Provider",
    ),
    ("AI Assistant: MCP Port", "AI Assistant", "MCP port"),
    (
        "Key Mappings: Keyboard Shortcuts",
        "Key Mappings",
        "the command list",
    ),
];

/// What the box can open, by row data.
#[derive(Clone, Debug)]
pub enum Target {
    Command(IdeCommand, String),
    File(PathBuf),
    Symbol(PathBuf, TextPos),
    Setting(usize),
    Help(Topic),
    Line,
    WorkspaceSymbols,
    HelpSearch,
    Prefix,
}

#[derive(Default)]
pub struct PaletteFeature {
    /// The command bar (Ctrl+P, Shift+Ctrl+P).
    pub(super) bar: super::cmdbar::CmdBar,
}

impl IdeFeature for PaletteFeature {
    fn id(&self) -> &'static str {
        "palette"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(EVERYWHERE, "Search &Everywhere...")
                .menu("&Search")
                .group(1)
                .key("Ctrl+Q")
                .extra_keys(&["Shift+Ctrl+A"]),
            CommandSpec::new(COMMANDS_ONLY, "Search: Commands Only"),
            CommandSpec::new(BAR_FILES, "Command Bar: Go to File").key("Ctrl+P"),
            CommandSpec::new(BAR_COMMANDS, "Command Bar: Commands"),
            CommandSpec::new(KEY_ASSIST, "&Key Assist...")
                .menu("&Help")
                .group(20),
            CommandSpec::new(SHOW_VIEW, "Show &View...")
                .menu("&View")
                .group(1),
        ]
    }

    /// The commands that start a search open the command bar: View > Command Palette (commands),
    /// Go to File, Go to Line (`:`), Go to Symbol (`@`) and in the Workspace (`#`).
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        use crate::discover::quickbar::Mode;
        let mode = match cmd {
            IdeCommand::CommandPalette => Mode::Commands,
            IdeCommand::QuickOpen => Mode::Files,
            IdeCommand::GotoLine if ide.active_editor(app).is_some() => Mode::Line,
            IdeCommand::GotoSymbol if ide.active_editor(app).is_some() => Mode::FileSymbols,
            IdeCommand::WorkspaceSymbol => Mode::WorkspaceSymbols,
            _ => return false,
        };
        self.open_bar(ide, app, mode);
        true
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        self.bar_idle(ide, app);
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(super::cmdbar::BarOptions::default())]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == SHOW_VIEW {
            ide.show_view_pick(app);
            return;
        }
        if cmd == KEY_ASSIST {
            self.key_assist(ide, app);
            return;
        }
        let mode = match cmd {
            COMMANDS_ONLY | BAR_COMMANDS => crate::discover::quickbar::Mode::Commands,
            _ => crate::discover::quickbar::Mode::Files,
        };
        self.open_bar(ide, app, mode);
    }
}

impl PaletteFeature {
    /// Key Assist: the box with only the commands that have a key (type a
    /// command or a key to filter; Enter runs it).
    fn key_assist(&mut self, ide: &mut Ide, app: &mut App) {
        let (items, targets) = gather_commands(ide, app);
        let keyed: Vec<Item> = items
            .into_iter()
            .filter(|i| i.kind == Kind::Command && !i.key.is_empty())
            .collect();
        let Some((item, query)) =
            search_dialog(app, ">", keyed, ide.active_path(app).is_some(), true)
        else {
            return;
        };
        if let Some(t) = targets.get(item.data).cloned() {
            ide.palette_open(app, t, &query);
        }
    }
}

/// Only the commands (with their keys): what Key Assist needs (FEATB-14).
pub fn gather_commands(ide: &mut Ide, app: &mut App) -> (Vec<Item>, Vec<Target>) {
    let mut items: Vec<Item> = Vec::new();
    let mut targets: Vec<Target> = Vec::new();
    let mut push = |items: &mut Vec<Item>, it: Item, t: Target| {
        let mut it = it;
        it.data = targets.len();
        targets.push(t);
        items.push(it);
    };
    // Commands: every menu and palette-only command, with its key.
    let recent: Vec<String> = ide
        .feature_setting(RECENT_SETTING)
        .unwrap_or_default()
        .split('|')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let mut seen = std::collections::HashSet::new();
    for c in ide.commands.clone() {
        let key = keymap::command_key(c.cmd);
        // The palette itself and Reopen (a submenu) are not commands to run here.
        if !seen.insert(key.clone())
            || matches!(c.cmd, IdeCommand::Reopen | IdeCommand::CommandPalette)
        {
            continue;
        }
        let sc = ide.shortcut_of(c.cmd);
        let enabled = c
            .item
            .and_then(|i| app.get::<MenuItem>(i))
            .is_none_or(|m| m.enabled());
        let mut it = Item::new(Kind::Command, c.name.clone(), 0).key(if sc.key.is_none() {
            String::new()
        } else {
            sc.to_string()
        });
        it.enabled = enabled;
        it.recent = recent.iter().position(|r| *r == key);
        push(&mut items, it, Target::Command(c.cmd, key));
    }
    (items, targets)
}

/// The rows to show for `query`.
pub fn rows_for(query: &str, items: &[Item], has_file: bool) -> Vec<Item> {
    let (scope, q) = search::parse(query);
    // `main.rs:42` finds the file; opening it goes to the line.
    let q = if matches!(scope, Scope::All | Scope::Files) {
        search::split_position(q).0
    } else {
        q
    };
    let shown: Vec<Item> = items
        .iter()
        .filter(|i| search::shows(scope, i.kind) && i.kind != Kind::Action)
        .cloned()
        .collect();
    let mut out: Vec<Item> = search::rank(q, &shown, 300)
        .into_iter()
        .map(|i| shown[i].clone())
        .collect();
    let action = |label: &str, set: &str| -> Option<Item> {
        items
            .iter()
            .find(|i| i.kind == Kind::Action && i.label == label)
            .map(|i| Item {
                label: set.to_string(),
                ..i.clone()
            })
    };
    match scope {
        Scope::Line => {
            out.clear();
            match (search::parse_line(q), has_file) {
                (Some((l, c)), true) => {
                    out.extend(action("Go to line", &format!("Go to line {l}, column {c}")))
                }
                (_, true) => out.extend(
                    action("Go to line", "Type a line number (:42 or :42:7)").map(|i| Item {
                        enabled: false,
                        ..i
                    }),
                ),
                (_, false) => out.extend(
                    action("Go to line", "Go to line works in a code tab").map(|i| Item {
                        enabled: false,
                        ..i
                    }),
                ),
            }
        }
        Scope::WorkspaceSymbols if !q.is_empty() => {
            if let Some(item) = action(
                "Search the workspace's symbols",
                &format!("Search the workspace's symbols for \u{201C}{q}\u{201D}"),
            ) {
                out.insert(0, item);
            }
        }
        Scope::WorkspaceSymbols => {
            if let Some(item) =
                action("Search the workspace's symbols", "Type a symbol name").map(|i| Item {
                    enabled: false,
                    ..i
                })
            {
                out.insert(0, item);
            }
        }
        Scope::FileSymbols if out.is_empty() && !has_file => out.extend(
            action(
                "Go to line",
                "Symbols need a code tab with a language server",
            )
            .map(|i| Item {
                enabled: false,
                ..i
            }),
        ),
        Scope::All | Scope::Help if !q.is_empty() => {
            out.extend(action(
                "Search the help",
                &format!("Search the help for \u{201C}{q}\u{201D}"),
            ));
            if scope == Scope::All {
                out.extend(action(
                    "Search the workspace's symbols",
                    &format!("Search the workspace's symbols for \u{201C}{q}\u{201D}"),
                ));
            }
        }
        _ => {}
    }
    out
}

/// Key Assist stays in command scope whatever prefix the user types.
fn commands_query(query: &str) -> String {
    format!(">{}", query.trim_start_matches('>'))
}

/// The box: a filter and the matching rows.  Returns the picked row and
/// the query.
pub fn search_dialog(
    app: &mut App,
    initial: &str,
    items: Vec<Item>,
    has_file: bool,
    commands_only: bool,
) -> Option<(Item, String)> {
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption(if commands_only {
            "Key Assist"
        } else {
            "Search Everywhere"
        });
        form.set_size(700, 460);
        form.set_position(Position::MainFormCenter);
        form.set_key_preview(true);
    }
    let filter = app.create_control::<Edit>(Some(f.id()), f.id());
    {
        let e = &mut app[filter];
        e.set_align(Align::Top);
        e.set_text_hint("Commands, files, symbols, settings, help (type ? for the prefixes)");
        e.set_text(initial);
    }
    let hint = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
    {
        let l = &mut app[hint];
        l.set_align(Align::Bottom);
        l.set_caption(if commands_only {
            "  Type a command name or a key. Enter runs it, Esc closes."
        } else {
            "  > commands   / files   @ symbols   # workspace symbols   : line   % settings   ? help      Enter opens, Esc closes"
        });
    }
    let list = app.create_control::<ListBox>(Some(f.id()), f.id());
    app[list].set_align(Align::Client);
    app[list].set_style(ccl::stdctrls::ListBoxStyle::OwnerDrawFixed);
    let items = Rc::new(items);
    let shown: Rc<RefCell<Vec<Item>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let shown = shown.clone();
        app[list].on_draw_item.set(move |_app, _sender, c, a| {
            let rows = shown.borrow();
            let Some(row) = rows.get(a.index as usize) else {
                return;
            };
            let r = a.rect;
            let font = Font::default();
            let (fg, dim) = if a.state.selected {
                (Color::HIGHLIGHT_TEXT, Color::HIGHLIGHT_TEXT)
            } else if row.enabled {
                (Color::WINDOW_TEXT, Color::GRAY_TEXT)
            } else {
                (Color::GRAY_TEXT, Color::GRAY_TEXT)
            };
            let label_font = if row.recent.is_some() && row.kind == Kind::Command {
                font.clone().with_style(FontStyle::Bold)
            } else {
                font.clone()
            };
            // Right: the key and the kind.
            let kind = row.kind.label();
            let kind_w = if kind.is_empty() {
                0
            } else {
                c.text_width("command", &font) + 12
            };
            let key_w = if row.key.is_empty() {
                0
            } else {
                c.text_width(&row.key, &font) + 16
            };
            let right = r.right - 6;
            if !kind.is_empty() {
                c.text_rect(
                    Rect::new(right - kind_w, r.top, right, r.bottom),
                    kind,
                    &font,
                    dim,
                    Alignment::RightJustify,
                    TextLayout::Center,
                );
            }
            if key_w > 0 {
                c.text_rect(
                    Rect::new(right - kind_w - key_w, r.top, right - kind_w, r.bottom),
                    &row.key,
                    &font,
                    fg,
                    Alignment::RightJustify,
                    TextLayout::Center,
                );
            }
            let text_right = right - kind_w - key_w - 8;
            let x = r.left + 6;
            let lw = c.text_width(&row.label, &label_font).min(text_right - x);
            c.text_rect(
                Rect::new(x, r.top, x + lw, r.bottom),
                &row.label,
                &label_font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            let mut detail = row.detail.clone();
            if !row.enabled && row.kind == Kind::Command {
                detail = format!("{detail} (not available now)");
            }
            if !detail.is_empty() && x + lw + 12 < text_right {
                c.text_rect(
                    Rect::new(x + lw + 12, r.top, text_right, r.bottom),
                    detail.trim_start(),
                    &font,
                    dim,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
            a.handled = true;
        });
    }
    let fill = {
        let (items, shown) = (items.clone(), shown.clone());
        move |app: &mut App, query: &str| {
            let rows = if commands_only {
                rows_for(&commands_query(query), &items, has_file)
            } else {
                rows_for(query, &items, has_file)
            };
            let n = rows.len();
            *shown.borrow_mut() = rows;
            let lb = &mut app[list];
            lb.items_mut().set_from_vec(vec![String::new(); n]);
            // The first row that can run.
            let first = shown
                .borrow()
                .iter()
                .position(|i| i.enabled)
                .map_or(-1, |i| i as i32);
            lb.set_item_index(first);
            lb.set_top_index(0);
        }
    };
    fill(app, initial);
    {
        let fill = Rc::new(fill);
        app[filter].on_change.set(move |app, sender, _| {
            let text = sender
                .downcast_ref::<Edit>()
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            let fill = fill.clone();
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| fill(app, &text));
        });
    }
    let close = |sender: &mut dyn Component, r: ModalResult| {
        if let Some(form) = sender.downcast_mut::<Form>() {
            form.set_modal_result(r);
        }
    };
    app[f].on_key_down.set(move |app, sender, a| {
        let Some(key) = a.key else { return };
        let delta = match key {
            VirtualKey::UP => -1,
            VirtualKey::DOWN => 1,
            VirtualKey::PRIOR => -10,
            VirtualKey::NEXT => 10,
            VirtualKey::RETURN => {
                a.key = None;
                close(sender, ModalResult::Ok);
                return;
            }
            VirtualKey::ESCAPE => {
                a.key = None;
                close(sender, ModalResult::Cancel);
                return;
            }
            _ => return,
        };
        a.key = None;
        let lb = &mut app[list];
        let n = lb.count() as i32;
        if n > 0 {
            let i = (lb.item_index() + delta).clamp(0, n - 1);
            lb.set_item_index(i);
            if i < lb.top_index() || i >= lb.top_index() + 15 {
                lb.set_top_index((i - 7).max(0));
            }
        }
    });
    app[list]
        .on_dbl_click
        .set(move |app, _, _| app[f].set_modal_result(ModalResult::Ok));
    app.sync();
    app.set_focus(filter.id());
    // The caret after the prefix.
    let len = initial.chars().count();
    app[filter].set_sel_start(len);
    let r = app.show_modal(f.id());
    let index = app[list].item_index();
    let query = app[filter].text().to_string();
    let out = (r == ModalResult::Ok && index >= 0)
        .then(|| shown.borrow().get(index as usize).cloned())
        .flatten()
        .filter(|i| i.enabled);
    app.destroy(f);
    out.map(|i| (i, query))
}

impl Ide {
    /// Runs what a Search Everywhere row stands for.
    pub fn palette_open(&mut self, app: &mut App, target: Target, query: &str) {
        let (_, q) = search::parse(query);
        let q = q.to_string();
        match target {
            Target::Command(cmd, key) => {
                let mut recent: Vec<String> = self
                    .feature_setting(RECENT_SETTING)
                    .unwrap_or_default()
                    .split('|')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                search::note_recent(&mut recent, &key, MAX_RECENT);
                self.settings.features.set(RECENT_SETTING, recent.join("|"));
                if self.settings_file.is_some() {
                    self.save_settings(app);
                }
                self.execute(app, cmd);
            }
            Target::File(p) => {
                // `main.rs:42:7`: at the line and column.
                let at = search::split_position(&q)
                    .1
                    .map(|(l, c)| TextPos::new(l - 1, c - 1));
                self.open_file(app, &p, at);
            }
            Target::Symbol(p, pos) => {
                let from = self.current_location(app);
                self.open_file(app, &p, Some(pos));
                if let Some(f) = from {
                    self.push_location(f);
                }
            }
            Target::Setting(i) => {
                let (name, page, place) = SETTINGS[i];
                self.set_status(
                    app,
                    format!("{name}: Tools > Options, the {page} page ({place})."),
                );
                self.show_options(app, page);
            }
            Target::Help(t) => self.open_help_topic(app, t),
            Target::HelpSearch => self.open_help_topic(app, Topic::Search(q)),
            Target::Line => {
                let (Some((line, col)), Some(e)) =
                    (search::parse_line(&q), self.active_editor(app))
                else {
                    return;
                };
                let from = self.current_location(app);
                let count = app[e].line_count().max(1);
                app[e].goto(TextPos::new(line.clamp(1, count) - 1, col - 1));
                if let Some(f) = from {
                    self.push_location(f);
                }
            }
            Target::WorkspaceSymbols => self.palette_workspace_symbols(app, q),
            Target::Prefix => {}
        }
    }

    /// `#query`: the workspace's symbols from the language server, then a
    /// pick among them.
    pub fn palette_workspace_symbols(&mut self, app: &mut App, query: String) {
        use lsp_types as lt;
        let reply: lsp::LspReply = Box::new(move |ide: &mut Ide, app: &mut App, r| {
            let Ok(v) = r else { return };
            let Ok(Some(resp)) =
                crate::lsp::LspClient::parse::<lsp_types::request::WorkspaceSymbolRequest>(v)
            else {
                ide.set_status(app, "No symbols found.");
                return;
            };
            let mut rows: Vec<(String, lt::Location)> = Vec::new();
            match resp {
                lt::WorkspaceSymbolResponse::Flat(f) => {
                    for s in f {
                        rows.push((
                            format!(
                                "{} {}  {}",
                                lsp::symbol_kind_name(s.kind),
                                s.name,
                                s.container_name.unwrap_or_default()
                            ),
                            s.location,
                        ));
                    }
                }
                lt::WorkspaceSymbolResponse::Nested(n) => {
                    for s in n {
                        if let lt::OneOf::Left(loc) = s.location {
                            rows.push((
                                format!(
                                    "{} {}  {}",
                                    lsp::symbol_kind_name(s.kind),
                                    s.name,
                                    s.container_name.unwrap_or_default()
                                ),
                                loc,
                            ));
                        }
                    }
                }
            }
            if rows.is_empty() {
                ide.set_status(app, "No symbols found.");
                return;
            }
            let names: Vec<String> = rows.iter().map(|(n, _)| n.clone()).collect();
            if let Some(k) = quick_pick_dialog(
                app,
                "Symbols in the Workspace",
                "Narrow the list",
                names,
                false,
            ) && let Some((path, pos)) = ide.locations(vec![rows[k].1.clone()]).first().cloned()
            {
                let from = ide.current_location(app);
                ide.open_file(app, &path, Some(pos));
                if let Some(f) = from {
                    ide.push_location(f);
                }
            }
        });
        let q = query.clone();
        if !self.lsp_request_project(move |c| c.workspace_symbols(&q), reply) {
            self.set_status(app, "Workspace symbols need the project's language server (open a Rust, Nim or Zig project).");
        } else {
            self.set_status(app, format!("Searching the workspace for {query}..."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(label: &str) -> Item {
        Item::new(Kind::Command, label, 0)
    }

    fn action(label: &str) -> Item {
        Item::new(Kind::Action, label, 0)
    }

    fn assist_items() -> Vec<Item> {
        vec![
            command("Save"),
            command("Open"),
            action("Go to line"),
            action("Search the help"),
            action("Search the workspace's symbols"),
            Item::new(Kind::Prefix, "#", 0),
        ]
    }

    fn labels(rows: &[Item]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn key_assist_rows_never_panic() {
        // Each prefix produces its own kind of rows (and never panics on a bare prefix).
        let items = assist_items();
        let rows = |q: &str| rows_for(q, &items, true);
        let line = rows(":");
        assert_eq!(labels(&line), ["Type a line number (:42 or :42:7)"]);
        assert!(!line[0].enabled);
        assert_eq!(labels(&rows(":12")), ["Go to line 12, column 1"]);
        let symbols = rows("#");
        assert_eq!(labels(&symbols), ["Type a symbol name"]);
        assert!(!symbols[0].enabled);
        let found = rows("#x");
        assert_eq!(
            labels(&found),
            ["Search the workspace's symbols for \u{201C}x\u{201D}"]
        );
        assert!(found[0].enabled);
        assert!(rows("@").is_empty() && rows("%").is_empty());
        assert_eq!(
            rows("?").iter().map(|r| r.kind).collect::<Vec<_>>(),
            [Kind::Prefix]
        );
        assert_eq!(
            labels(&rows("?x")),
            ["Search the help for \u{201C}x\u{201D}"]
        );
        assert_eq!(labels(&rows("")), ["Save", "Open"]);
    }

    #[test]
    fn key_assist_stays_in_command_scope_whatever_prefix_is_typed() {
        let items = assist_items();
        for q in ["#", "#x", ":", ":12", "@", "?", "?x", "%", "", "Sa"] {
            let rows = rows_for(&commands_query(q), &items, true);
            assert!(
                rows.iter().all(|r| r.kind == Kind::Command),
                "{q:?}: {:?}",
                labels(&rows)
            );
        }
    }
}
