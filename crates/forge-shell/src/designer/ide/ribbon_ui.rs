//! The IDE's ribbon: tabs and groups from a curated table that names commands by their stable
//! ids, plus an "All commands" group per tab for every menu command the table does not place.
//! Captions, keys, enabled and checked state come from the command registry
//! ([`Ide::command_catalog`]); a button runs [`Ide::execute`], so the ribbon owns no logic.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use ccl::ribbon::{Ribbon, RibbonGroup, RibbonItem, RibbonItemSize, RibbonTab};

use super::catalog::CatalogEntry;
use super::keymap::command_key;
use super::*;

use RibbonItemSize::{Large as L, Small as S};

/// When a tab shows: always, with a form open in the designer, or with source text in the editor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Always,
    Form,
    Source,
}

/// A command id, its size and icon (a toolbar glyph name or a Lucide icon name; empty: none).
struct Item(&'static str, RibbonItemSize, &'static str);

struct Group(&'static str, &'static [Item]);

struct Tab {
    id: &'static str,
    caption: &'static str,
    context: Context,
    groups: &'static [Group],
    /// The command palette's prefixes (`SQL: `) whose palette-only commands join this tab's All
    /// commands: the tabs whose menus hold few commands of their own.
    palette: &'static [&'static str],
}

/// The caption of the group that holds a tab's menu commands the table does not place.
pub const ALL_COMMANDS: &str = "All commands";

/// A right-click menu entry: its caption and what it does to the IDE.
type SwitchEntry<'a> = (&'a str, fn(&mut Ide, &mut App));

const TABS: &[Tab] = &[
    Tab {
        id: "file",
        caption: "&File",
        context: Context::Always,
        groups: &[
            Group(
                "New",
                &[
                    Item("New", L, "new"),
                    Item("NewItems", S, "plus"),
                    Item("NewProjectItems", S, "folder-plus"),
                    Item("NewDataModule", S, "database"),
                    Item("NewFrame", S, "layout-template"),
                ],
            ),
            Group(
                "Open",
                &[
                    Item("Open", L, "open"),
                    Item("OpenProject", S, "folder-open"),
                    Item("OpenFolder", S, "folder"),
                    Item("Reopen", S, "history"),
                    Item("Files.ReopenClosed", S, "rotate-ccw"),
                ],
            ),
            Group(
                "Save",
                &[
                    Item("Save", L, "save"),
                    Item("SaveAs", S, "file-down"),
                    Item("SaveAll", S, "save_all"),
                    Item("Revert", S, "undo-2"),
                ],
            ),
            Group(
                "Close",
                &[
                    Item("CloseTab", S, "x"),
                    Item("CloseAll", S, "circle-x"),
                    Item("CloseProject", S, "folder-x"),
                    Item("Exit", S, "log-out"),
                ],
            ),
            Group(
                "Workspace",
                &[
                    Item("Workspace.Open", S, "folder-open"),
                    Item("Workspace.AddFolder", S, "folder-plus"),
                    Item("Workspace.SaveAs", S, "save"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "home",
        caption: "&Home",
        context: Context::Always,
        groups: &[
            Group(
                "Clipboard",
                &[
                    Item("Paste", L, "paste"),
                    Item("Cut", S, "cut"),
                    Item("Copy", S, "copy"),
                    Item("Delete", S, "delete"),
                ],
            ),
            Group(
                "Edit",
                &[
                    Item("Undo", S, "undo"),
                    Item("Redo", S, "redo"),
                    Item("SelectAll", S, "square-dashed"),
                ],
            ),
            Group(
                "Find",
                &[
                    Item("Find", L, "search"),
                    Item("Replace", S, "replace"),
                    Item("FindNext", S, "arrow-down"),
                    Item("FindPrevious", S, "arrow-up"),
                    Item("FindInFiles", S, "files"),
                ],
            ),
            Group(
                "Go to",
                &[
                    Item("QuickOpen", S, "file-search"),
                    Item("GotoLine", S, "corner-down-right"),
                    Item("GotoSymbol", S, "hash"),
                    Item("WorkspaceSymbol", S, "text-search"),
                    Item("NavigateBack", S, "arrow-left"),
                    Item("NavigateForward", S, "arrow-right"),
                ],
            ),
            Group(
                "Commands",
                &[
                    Item("CommandPalette", L, "terminal"),
                    Item("Palette.SearchEverywhere", S, "search"),
                    Item("Palette.ShowView", S, "panels-top-left"),
                    Item("Nav.RecentFiles", S, "history"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "project",
        caption: "&Project",
        context: Context::Always,
        groups: &[
            Group(
                "Build and run",
                &[
                    Item("RunApp", L, "run"),
                    Item("Compile", L, "hammer"),
                    Item("ProgramReset", S, "stop"),
                    Item("Run", S, "form_preview"),
                    Item("RunParameters", S, "sliders-horizontal"),
                    Item("BuildConfigurations", S, "settings-2"),
                ],
            ),
            Group(
                "Packages",
                &[
                    Item("Pkg.Add", L, "package-plus"),
                    Item("InstallPackage", S, "package"),
                    Item("UninstallPackage", S, "package-minus"),
                    Item("RebuildPackages", S, "refresh-cw"),
                    Item("ResetPackages", S, "rotate-ccw"),
                ],
            ),
            Group(
                "Project",
                &[
                    Item("ViewForms", S, "layout-template"),
                    Item("RemoveFromProject", S, "trash"),
                    Item("BuildInstaller", S, "package-check"),
                    Item("UseGtk", S, "monitor"),
                    Item("FetchGtkRuntime", S, "download"),
                    Item("Deps.Manage", S, "package-search"),
                ],
            ),
            Group(
                "Quality",
                &[
                    Item("Lint.RunClippy", L, "check"),
                    Item("Run.Profile", S, "gauge"),
                    Item("Docs.Project", S, "book-open"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "design",
        caption: "D&esign",
        context: Context::Form,
        groups: &[
            Group(
                "Align",
                &[
                    Item("AlignLefts", S, "align_left"),
                    Item("AlignTops", S, "align_top"),
                    Item("AlignRights", S, "align-end-vertical"),
                    Item("AlignBottoms", S, "align-end-horizontal"),
                    Item("AlignHCenters", S, "align-center-vertical"),
                    Item("AlignVCenters", S, "align-center-horizontal"),
                    Item("CenterHorizontally", S, "move-horizontal"),
                    Item("CenterVertically", S, "move-vertical"),
                    Item(
                        "SpaceEquallyHorizontally",
                        S,
                        "align-horizontal-space-around",
                    ),
                    Item("SpaceEquallyVertically", S, "align-vertical-space-around"),
                ],
            ),
            Group(
                "Size",
                &[
                    Item("SameWidth", S, "same_width"),
                    Item("SameHeight", S, "same_height"),
                    Item("ShrinkWidth", S, "chevrons-right-left"),
                    Item("GrowWidth", S, "chevrons-left-right"),
                    Item("ShrinkHeight", S, "chevrons-down-up"),
                    Item("GrowHeight", S, "chevrons-up-down"),
                    Item("Size", S, "ruler"),
                    Item("Scale", S, "scaling"),
                ],
            ),
            Group(
                "Order",
                &[
                    Item("BringToFront", S, "bring_front"),
                    Item("SendToBack", S, "send_back"),
                    Item("TabOrder", S, "list-ordered"),
                    Item("LockControls", S, "lock"),
                ],
            ),
            Group(
                "Grid",
                &[
                    Item("ToggleGrid", S, "grid"),
                    Item("ToggleSnap", S, "snap"),
                    Item("ToggleGuides", S, "ruler"),
                    Item("ToggleAnchors", S, "anchor"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "code",
        caption: "&Code",
        context: Context::Source,
        groups: &[
            Group(
                "Navigate",
                &[
                    Item("Nav.GotoDefinition", L, "arrow-right-to-line"),
                    Item("Nav.PeekDefinition", S, "eye"),
                    Item("FindReferences", S, "search"),
                    Item("GotoImplementation", S, "corner-down-right"),
                    Item("Nav.GotoDeclaration", S, "locate"),
                    Item("Nav.GotoTypeDefinition", S, "type"),
                ],
            ),
            Group(
                "Refactor",
                &[
                    Item("RenameSymbol", L, "pencil"),
                    Item("Refactor.Menu", S, "wand-sparkles"),
                    Item("Refactor.Rename", S, "text-cursor-input"),
                    Item("Refactor.UndoLast", S, "undo-2"),
                    Item("QuickFix", S, "lightbulb"),
                    Item("Source.FixAll", S, "wrench"),
                    Item("FormatDocument", S, "align-left"),
                ],
            ),
            Group(
                "Explain",
                &[
                    Item("ExplainBorrowError", S, "message-circle-question"),
                    Item("Docs.Symbol", S, "book-open"),
                    Item("Nav.QuickDocumentation", S, "info"),
                ],
            ),
            Group(
                "Extract",
                &[
                    Item("Refactor.ExtractFunction", S, "square-function"),
                    Item("Refactor.ExtractVariable", S, "variable"),
                    Item("Refactor.ExtractConstant", S, "baseline"),
                    Item("Refactor.InlineFunction", S, "brackets"),
                    Item("Refactor.InlineVariable", S, "braces"),
                    Item("Refactor.IntroduceParameter", S, "file-input"),
                ],
            ),
            Group(
                "Restructure",
                &[
                    Item("Refactor.ChangeSignature", S, "route"),
                    Item("Refactor.Move", S, "move"),
                    Item("Refactor.OrganizeImports", S, "list-tree"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "debug",
        caption: "&Debug",
        context: Context::Always,
        groups: &[
            Group(
                "Run",
                &[
                    Item("Debug.Start", L, "debug"),
                    Item("Debug.Continue", S, "play"),
                    Item("Debug.Pause", S, "pause"),
                    Item("Debug.Stop", S, "stop"),
                    Item("Debug.Restart", S, "restart"),
                    Item("Debug.RunWithoutDebugging", S, "play"),
                    Item("Debug.Attach", S, "plug"),
                ],
            ),
            Group(
                "Step",
                &[
                    Item("Debug.StepOver", S, "step_over"),
                    Item("Debug.StepInto", S, "step_into"),
                    Item("Debug.StepOut", S, "step_out"),
                    Item("Debug.RunToCursor", S, "crosshair"),
                ],
            ),
            Group(
                "Breakpoints",
                &[
                    Item("Debug.ToggleBreakpoint", L, "breakpoint"),
                    Item("Debug.EnableBreakpoint", S, "circle-dot"),
                    Item("Debug.DeleteAllBreakpoints", S, "trash"),
                    Item("Debug.AddWatch", S, "eye"),
                ],
            ),
            Group(
                "Windows",
                &[
                    Item("Debug.ShowConsole", S, "terminal"),
                    Item("Debug.ShowCallStack", S, "layers"),
                    Item("Debug.ShowLocals", S, "variable"),
                    Item("Debug.ShowWatches", S, "eye"),
                    Item("Debug.ShowBreakpoints", S, "circle-dot"),
                    Item("Debug.ShowThreads", S, "list-tree"),
                ],
            ),
            Group(
                "Setup",
                &[
                    Item("Debug.Setup", S, "settings-2"),
                    Item("Debug.ExceptionSettings", S, "shield"),
                    Item("Debug.InlineValues", S, "text-cursor-input"),
                ],
            ),
            Group(
                "Test",
                &[
                    Item("Test.RunAll", S, "flask-conical"),
                    Item("Test.RunFailed", S, "list-x"),
                    Item("Test.ShowExplorer", S, "list-checks"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "data",
        caption: "Dat&a",
        context: Context::Always,
        groups: &[
            Group(
                "Database",
                &[
                    Item("DbExplorer.Show", L, "database"),
                    Item("DbExplorer.NewConnection", S, "plug-zap"),
                    Item("DemoDb.AddHarborFoods", S, "database-zap"),
                    Item("Onboarding.SampleDatabaseTour", S, "map"),
                ],
            ),
            Group(
                "SQL",
                &[
                    Item("SqlEditor.New", L, "file-code"),
                    Item("SqlEditor.Run", S, "play"),
                    Item("SqlEditor.RunScript", S, "circle-play"),
                    Item("SqlEditor.Show", S, "panel-bottom"),
                    Item("Qbe.New", S, "table"),
                    Item("SqlEditor.OpenInVisualQuery", S, "table-2"),
                ],
            ),
            Group(
                "Form data",
                &[
                    Item("ConnectToDatabase", L, "database"),
                    Item("RefreshFromDatabase", S, "refresh-cw"),
                    Item("ToggleLiveData", S, "live_data"),
                    Item("NewDatabaseDataModule", S, "database-zap"),
                    Item("UseDataModule", S, "plug"),
                ],
            ),
            Group(
                "Bindings",
                &[
                    Item("ViewBindings", S, "link"),
                    Item("ViewBindingsDesigner", S, "link-2"),
                    Item("ViewDataDiagram", S, "network"),
                ],
            ),
        ],
        palette: &["Database: ", "SQL: "],
    },
    Tab {
        id: "tools",
        caption: "&Tools",
        context: Context::Always,
        groups: &[
            Group(
                "Settings",
                &[
                    Item("Options", L, "settings"),
                    Item("Files.OpenSettingsFile", S, "file-text"),
                    Item("A11y.UiLarger", S, "zoom-in"),
                    Item("A11y.UiSmaller", S, "zoom-out"),
                ],
            ),
            Group(
                "Assistant",
                &[
                    Item("ShowAssistant", L, "bot"),
                    Item("AI.OpenChat", S, "message-square"),
                    Item("AI.NewChat", S, "message-square-plus"),
                    Item("AI.Explain", S, "lightbulb"),
                    Item("AI.Fix", S, "wrench"),
                    Item("AI.GenerateTests", S, "flask-conical"),
                    Item("AI.Settings", S, "settings-2"),
                ],
            ),
            Group(
                "Git",
                &[
                    Item("Git.ShowChanges", L, "git-branch"),
                    Item("Git.Commit", S, "git-commit-horizontal"),
                    Item("Git.Pull", S, "arrow-down-to-line"),
                    Item("Git.Push", S, "arrow-up-from-line"),
                    Item("Git.SwitchBranch", S, "git-fork"),
                    Item("Git.Log", S, "history"),
                    Item("Git.ToggleBlame", S, "user-cog"),
                ],
            ),
            Group(
                "Terminal",
                &[
                    Item("Terminal.New", S, "square-terminal"),
                    Item("Terminal.Split", S, "columns-2"),
                    Item("Terminal.RunSelection", S, "file-terminal"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "view",
        caption: "&View",
        context: Context::Always,
        groups: &[
            Group(
                "Window",
                &[
                    Item("ToggleRibbon", S, "panel-top"),
                    Item("View.Toolbar", S, "toolbox"),
                    Item("ToggleMessages", S, "panel-bottom"),
                    Item("View.MaximizeEditor", S, "maximize"),
                    Item("ResetLayout", S, "layout-dashboard"),
                    Item("View.StartPage", S, "house"),
                ],
            ),
            Group(
                "Panes",
                &[
                    Item("ToggleInspector", S, "sliders-horizontal"),
                    Item("ToggleView", S, "panel-left-open"),
                    Item("OpenCode", S, "code"),
                ],
            ),
            Group(
                "Problems",
                &[
                    Item("Problems.Show", L, "triangle-alert"),
                    Item("Problems.Next", S, "chevron-down"),
                    Item("Problems.Previous", S, "chevron-up"),
                    Item("Problems.AnalyzeProject", S, "microscope"),
                ],
            ),
            Group(
                "Tool windows",
                &[
                    Item("Nav.ShowOutline", S, "list-tree"),
                    Item("Nav.ShowReferences", S, "list"),
                    Item("Terminal.Toggle", S, "square-terminal"),
                    Item("Tasks.Show", S, "list-checks"),
                    Item("Todo.Show", S, "list-todo"),
                    Item("BackgroundTasks.Show", S, "loader"),
                ],
            ),
            Group(
                "Editor aids",
                &[
                    Item("ToggleBorrowExplainer", S, "borrow_explainer"),
                    Item("ToggleOwnershipView", S, "ownership_view"),
                    Item("ToggleInlayHints", S, "inlay_hints"),
                ],
            ),
            Group(
                "Appearance",
                &[
                    Item("View.Theme.Choose", S, "palette"),
                    Item("View.Density.Compact", S, "fold-vertical"),
                    Item("View.Density.Comfortable", S, "unfold-vertical"),
                ],
            ),
            Group(
                "Zoom",
                &[
                    Item("Editor.ZoomIn", S, "zoom-in"),
                    Item("Editor.ZoomOut", S, "zoom-out"),
                    Item("Editor.ZoomReset", S, "scan"),
                ],
            ),
        ],
        palette: &[],
    },
    Tab {
        id: "help",
        caption: "He&lp",
        context: Context::Always,
        groups: &[
            Group(
                "Help",
                &[
                    Item("Help.Contents", L, "circle-help"),
                    Item("Help.Search", S, "search"),
                    Item("Help.Context", S, "message-circle-question"),
                    Item("Help.ComponentReference", S, "book-marked"),
                    Item("Docs.Std", S, "book"),
                    Item("Help.BuildManuals", S, "printer"),
                    Item("Help.WhatsNew", S, "sparkles"),
                ],
            ),
            Group(
                "Learn",
                &[
                    Item("Help.GettingStarted", S, "rocket"),
                    Item("Onboarding.ProductTour", S, "presentation"),
                    Item("Onboarding.Checklist", S, "list-checks"),
                ],
            ),
            Group(
                "Language Tours",
                &[
                    Item("Tour.Open", S, "graduation-cap"),
                    Item("Tour.Lessons", S, "book-open"),
                    Item("Tour.RunLesson", S, "play"),
                    Item("Tour.NextLesson", S, "chevron-right"),
                    Item("Tour.PreviousLesson", S, "chevron-left"),
                    Item("Tour.CheckLesson", S, "clipboard-check"),
                ],
            ),
            Group(
                "Keyboard",
                &[
                    Item("Help.KeyboardShortcuts", S, "keyboard"),
                    Item("Help.KeyAssist", S, "command"),
                    Item("Onboarding.PrintShortcuts", S, "printer"),
                ],
            ),
            Group(
                "About",
                &[
                    Item("Onboarding.CheckEnvironment", S, "stethoscope"),
                    Item("Sysdeps.CheckHelp", S, "activity"),
                    Item("About", S, "info"),
                ],
            ),
        ],
        palette: &["Help: ", "Tour: "],
    },
];

/// The tab a menu command lands on when the table does not place it: by its top menu, or Data
/// for a Database submenu (`File > Database > ...`).
fn tab_of_menu(menu_path: &str) -> &'static str {
    let parts: Vec<&str> = menu_path.split(" > ").collect();
    if parts.len() > 2 && parts[1] == "Database" {
        return "data";
    }
    match parts[0] {
        "File" => "file",
        "Edit" | "Search" => "home",
        "Project" | "Component" | "Run" => "project",
        "Debug" | "Test" => "debug",
        "View" | "Window" => "view",
        "Help" => "help",
        _ => "tools",
    }
}

/// The icon of a table entry: the toolbar's icon for a glyph name, else the Lucide name itself.
fn icon_of(spec: &str) -> String {
    iconbar::command_icon(spec).unwrap_or(spec).to_string()
}

/// A palette-only command is captioned `File: Reopen Closed Editor`; the ribbon shows the leaf.
fn short_caption(caption: &str) -> &str {
    caption.rsplit(": ").next().unwrap_or(caption)
}

/// The captions of the buttons of one group, from `(caption, menu path)`: the leaf of each name;
/// where two would read the same, or the leaf is one word that says little alone (`Show`), the
/// name before it (`Notifications: Show`); where they still read the same, the menu they are in
/// (`Go: Organize Imports`).
fn group_captions(entries: &[(&str, &str)]) -> Vec<String> {
    let plain = |s: &str| ccl::menus::strip_accel(s).to_lowercase();
    let clash =
        |names: &[String], n: &str| names.iter().filter(|o| plain(o) == plain(n)).count() > 1;
    let leaf: Vec<String> = entries
        .iter()
        .map(|(c, _)| short_caption(c).to_string())
        .collect();
    let named: Vec<String> = entries
        .iter()
        .zip(&leaf)
        .map(
            |((c, _), l)| match c.rsplitn(3, ": ").collect::<Vec<_>>()[..] {
                [last, before, ..] if clash(&leaf, l) || !l.trim().contains(' ') => {
                    format!("{before}: {last}")
                }
                _ => l.clone(),
            },
        )
        .collect();
    entries
        .iter()
        .zip(&named)
        .zip(&leaf)
        .map(|(((_, menu), n), l)| match menu.rsplit(" > ").nth(1) {
            Some(parent) if clash(&named, n) => format!("{parent}: {l}"),
            _ => n.clone(),
        })
        .collect()
}

/// An All commands button whose caption is one word names its submenu too (`Theme: Dark`,
/// `Auto Save: Off`): out of its menu, the word alone says little.
fn with_submenu(caption: &str, menu_path: &str) -> String {
    let parts: Vec<&str> = menu_path.split(" > ").collect();
    match parts[..] {
        [_, .., parent, _]
            if parts.len() >= 3 && !ccl::menus::strip_accel(caption).trim().contains(' ') =>
        {
            format!("{parent}: {caption}")
        }
        _ => caption.to_string(),
    }
}

/// The buttons of a group of registry entries, captioned apart.
fn buttons<'a>(
    items: impl Iterator<Item = (&'a CatalogEntry, RibbonItemSize, &'a str)>,
) -> Vec<RibbonItem> {
    let items: Vec<_> = items.collect();
    let captions = group_captions(
        &items
            .iter()
            .map(|(e, _, _)| (e.caption.as_str(), e.menu_path.as_str()))
            .collect::<Vec<_>>(),
    );
    items
        .into_iter()
        .zip(captions)
        .map(|((e, size, icon), c)| button(e, &c, size, icon))
        .collect()
}

/// A button from a registry entry: its caption, key and state.
fn button(entry: &CatalogEntry, caption: &str, size: RibbonItemSize, icon: &str) -> RibbonItem {
    let key = entry.shortcut.to_string();
    let hint = match key.as_str() {
        "" | "(none)" => entry.name.clone(),
        k => format!("{} ({k})", entry.name),
    };
    let item = RibbonItem::new(&entry.id, caption)
        .size(size)
        .icon(icon_of(icon))
        .hint(hint);
    let item = if entry.checked.is_some() {
        item.toggle()
    } else {
        item
    };
    RibbonItem {
        enabled: entry.enabled,
        checked: entry.checked == Some(true),
        ..item
    }
}

/// The ribbon's tabs from the registry: the curated places first, then, per tab, an "All
/// commands" group with every menu command the table does not place (and the palette-only
/// commands of the tab's prefixes).  A command the table names
/// that the registry lacks is skipped, as is a group or tab left empty.
pub fn ribbon_tabs(catalog: &[CatalogEntry]) -> Vec<RibbonTab> {
    let by_id: std::collections::HashMap<&str, &CatalogEntry> =
        catalog.iter().map(|e| (e.id.as_str(), e)).collect();
    let placed: HashSet<&str> = TABS
        .iter()
        .flat_map(|t| t.groups)
        .flat_map(|g| g.1)
        .map(|i| i.0)
        .collect();
    TABS.iter()
        .filter_map(|tab| {
            let mut groups: Vec<RibbonGroup> = tab
                .groups
                .iter()
                .map(|g| {
                    let items = buttons(
                        g.1.iter()
                            .filter_map(|i| by_id.get(i.0).map(|e| (*e, i.1, i.2))),
                    );
                    RibbonGroup::new(g.0, items)
                })
                .filter(|g| !g.items.is_empty())
                .collect();
            let unplaced: Vec<&CatalogEntry> = catalog
                .iter()
                .filter(|e| !placed.contains(e.id.as_str()))
                .filter(|e| {
                    if e.in_menu {
                        tab_of_menu(&e.menu_path) == tab.id
                    } else {
                        tab.palette.iter().any(|p| e.name.starts_with(p))
                    }
                })
                .collect();
            let rest: Vec<RibbonItem> = buttons(unplaced.iter().map(|e| (*e, S, "")))
                .into_iter()
                .zip(&unplaced)
                .map(|(b, e)| RibbonItem {
                    caption: with_submenu(&b.caption, &e.menu_path),
                    ..b
                })
                .collect();
            if !rest.is_empty() {
                groups.push(RibbonGroup::new(ALL_COMMANDS, rest).overflow());
            }
            let t = RibbonTab::new(tab.id, tab.caption, groups);
            (!t.groups.is_empty()).then(|| {
                if tab.context == Context::Always {
                    t
                } else {
                    t.contextual()
                }
            })
        })
        .collect()
}

/// The tabs with every caption in the current language.
fn translated(tabs: Vec<RibbonTab>) -> Vec<RibbonTab> {
    use crate::l10n::tr;
    tabs.into_iter()
        .map(|t| RibbonTab {
            caption: tr(&t.caption),
            groups: t
                .groups
                .into_iter()
                .map(|g| RibbonGroup {
                    caption: tr(&g.caption),
                    items: g
                        .items
                        .into_iter()
                        .map(|i| RibbonItem {
                            caption: tr(&i.caption),
                            hint: tr(&i.hint),
                            ..i
                        })
                        .collect(),
                    ..g
                })
                .collect(),
            ..t
        })
        .collect()
}

/// What the ribbon shows now, so a refresh pushes only what changed.
#[derive(Default, PartialEq)]
pub struct Shown {
    states: Vec<(String, bool, bool)>,
    form: bool,
    source: bool,
    language: String,
}

/// The ribbon's button ids with their commands, and what it shows now.
#[derive(Default)]
pub struct RibbonCache {
    commands: Vec<(String, IdeCommand)>,
    shown: Shown,
}

impl Ide {
    /// Whether the ribbon is what the window shows (the menu bar is hidden then).  Off on the
    /// terminal front ends, which have none.
    pub fn ribbon_on(&self) -> bool {
        self.ribbon.is_some() && self.settings.ribbon
    }

    /// Makes the ribbon (graphical front ends only), above the tool bar.
    pub fn build_ribbon(&mut self, app: &mut App) {
        if matches!(app.widgetset_name(), "tui" | "text") {
            return;
        }
        let me = self.me();
        let ribbon = app.create_control::<Ribbon>(Some(me), me);
        app[ribbon].ctl.set_align(Align::Top);
        // Posted: the command runs once the IDE is back in the registry, whoever sent the key.
        app[ribbon].on_command.set(move |app, _, a| {
            let id = a.id.clone();
            app.defer_until_back(me, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.run_ribbon_command(app, &id));
            });
        });
        app[ribbon].on_collapsed_changed.set(move |app, _, _| {
            app.defer_until_back(ribbon.id(), move |app| {
                let collapsed = app[ribbon].collapsed();
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.ribbon_collapsed_changed(app, collapsed)
                });
            });
        });
        app[ribbon].on_context.set(move |app, _, a| {
            let at = a.pos;
            app.defer_until_back(ribbon.id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.ribbon_context_menu(app, at));
            });
        });
        self.form.on_menu_bar_context.set(move |app, _, a| {
            let at = a.pos;
            app.defer_until_back(me, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.menu_bar_context_menu(app, at));
            });
        });
        self.ribbon = Some(ribbon);
        let armed = Rc::new(Cell::new(false));
        let (down, up, pointer) = (armed.clone(), armed.clone(), armed);
        app.events
            .on_short_cut
            .add(move |app, a| ribbon_key(app, me, &down, a));
        app.events
            .on_key_up
            .add(move |app, a| ribbon_key_up(app, me, &up, a.0));
        app.events
            .on_pointer_down
            .add(move |app, hit| ribbon_pointer_down(app, me, &pointer, *hit));
        app.on_idle.add(move |app, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.refresh_ribbon(app));
        });
    }

    /// The tabs from the registry as it is now, in the current language.
    pub fn fill_ribbon(&mut self, app: &mut App) {
        let Some(r) = self.ribbon else { return };
        let tabs = translated(ribbon_tabs(&self.command_catalog(app)));
        app[r].set_tabs(tabs);
        let ids: HashSet<String> = app[r]
            .tabs()
            .iter()
            .flat_map(|t| &t.groups)
            .flat_map(|g| &g.items)
            .map(|i| i.id.clone())
            .collect();
        self.ribbon_cache = RibbonCache {
            commands: self
                .commands
                .iter()
                .map(|c| (command_key(c.cmd), c.cmd))
                .filter(|(id, _)| ids.contains(id))
                .collect(),
            shown: Shown {
                language: crate::l10n::current(),
                ..Shown::default()
            },
        };
        self.refresh_ribbon(app);
    }

    /// Shows the ribbon and hides the menu bar, or the reverse (the menu stays, so its keys work).
    pub fn apply_ribbon(&mut self, app: &mut App) {
        let on = self.ribbon_on();
        if let Some(r) = self.ribbon {
            // The ribbon is taken out while its own button (View > Appearance > Ribbon) runs.
            if let Some(x) = app.get_mut::<Ribbon>(r) {
                x.ctl.set_visible(on);
                if x.collapsed() != self.settings.ribbon_collapsed {
                    x.set_collapsed(self.settings.ribbon_collapsed);
                }
            } else {
                app.defer_until_back(r.id(), move |app| app[r].ctl.set_visible(on));
            }
        }
        self.form.set_menu_bar_visible(!on);
        self.set_toggle(app, IdeCommand::ToggleRibbon, on);
        self.relayout_after_zen(app);
        self.refresh_ribbon(app);
    }

    /// View > Appearance > Ribbon: switches live and saves the choice.
    pub fn toggle_ribbon(&mut self, app: &mut App) {
        if self.ribbon.is_none() {
            self.set_status(
                app,
                "The terminal IDE has no ribbon: it keeps the menu bar.",
            );
            return;
        }
        self.settings.ribbon = !self.settings.ribbon;
        self.save_settings(app);
        self.apply_ribbon(app);
        let text = if self.ribbon_on() {
            "Ribbon on (View > Appearance > Ribbon brings the menu bar back)."
        } else {
            "Ribbon off: the menu bar is back."
        };
        self.set_status(app, text);
    }

    /// Right click on the ribbon: the way to the menu bar, and collapse or expand.
    fn ribbon_context_menu(&mut self, app: &mut App, at: Point) {
        let Some(r) = self.ribbon else { return };
        let collapse = if app[r].collapsed() {
            "&Expand the Ribbon"
        } else {
            "&Collapse the Ribbon"
        };
        let me = self.me();
        let entries: [SwitchEntry; 2] = [
            ("Use Classic &Menu Bar", |ide, app| {
                if ide.ribbon_on() {
                    ide.toggle_ribbon(app);
                }
            }),
            (collapse, |ide, app| {
                if let Some(r) = ide.ribbon {
                    app.with_taken_as::<Ribbon, _>(r, |app, x| x.toggle_collapsed(app));
                    // The ribbon's own event finds the IDE taken (this runs on it): save here.
                    let collapsed = app[r].collapsed();
                    ide.ribbon_collapsed_changed(app, collapsed);
                }
            }),
        ];
        self.show_switch_menu(app, at, &entries, me);
    }

    /// Right click on the classic menu bar: the way back to the ribbon.
    fn menu_bar_context_menu(&mut self, app: &mut App, at: Point) {
        if self.ribbon.is_none() {
            return;
        }
        let me = self.me();
        let entries: [SwitchEntry; 1] = [("&Use the Ribbon", |ide, app| {
            if !ide.ribbon_on() {
                ide.toggle_ribbon(app);
            }
        })];
        self.show_switch_menu(app, at, &entries, me);
    }

    fn show_switch_menu(&self, app: &mut App, at: Point, entries: &[SwitchEntry], me: ComponentId) {
        let menu = self.switch_menu(app, entries, me);
        app.popup(menu, me, at, None);
        app.destroy(menu);
    }

    /// A popup of `entries` (caption, action): each runs on the IDE once it is back in the registry.
    fn switch_menu(&self, app: &mut App, entries: &[SwitchEntry], me: ComponentId) -> ComponentId {
        use crate::l10n::tr;
        let menu = app.create::<PopupMenu>(Some(me)).id();
        for (caption, action) in entries {
            let item = app.create_menu_item(Some(me), menu, &tr(caption));
            let action = *action;
            app[item].on_click.set(move |app, _, _| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| action(ide, app));
                });
            });
        }
        menu
    }

    /// A ribbon button: the command of the registry with that id.
    fn run_ribbon_command(&mut self, app: &mut App, id: &str) {
        if let Some(cmd) = self
            .commands
            .iter()
            .map(|c| c.cmd)
            .find(|c| command_key(*c) == id)
        {
            self.execute(app, cmd);
        }
    }

    /// The ribbon follows the registry: enabled and checked state, the context tabs, the language.
    /// The same state the menu items hold (one rule), pushed only when it changed.
    pub fn refresh_ribbon(&mut self, app: &mut App) {
        // Not while the ribbon runs one of its own buttons: the idle pass catches up.
        let Some(r) = self
            .ribbon
            .filter(|r| app.get::<Ribbon>(*r).is_some_and(|x| x.ctl.visible()))
        else {
            return;
        };
        let now = Shown {
            states: self.ribbon_states(app),
            form: self.form_tab_active(app),
            source: self.active_doc(app).is_some(),
            language: crate::l10n::current(),
        };
        if now == self.ribbon_cache.shown {
            return;
        }
        if now.language != self.ribbon_cache.shown.language {
            return self.fill_ribbon(app);
        }
        for (id, enabled, checked) in &now.states {
            app[r].set_item_state(id, *enabled, *checked);
        }
        for tab in TABS.iter().filter(|t| t.context != Context::Always) {
            let shown = match tab.context {
                Context::Form => now.form,
                _ => now.source,
            };
            app[r].set_tab_visible(tab.id, shown);
        }
        self.ribbon_cache.shown = now;
    }

    /// `(id, enabled, checked)` of the ribbon's commands, from the registry's state rule.
    fn ribbon_states(&self, app: &App) -> Vec<(String, bool, bool)> {
        let actions = self.feature_key_actions();
        self.ribbon_cache
            .commands
            .iter()
            .filter_map(|(id, cmd)| {
                let info = self.commands.iter().find(|c| c.cmd == *cmd)?;
                let (enabled, checked) = self.command_state(app, info, &actions);
                Some((id.clone(), enabled, checked == Some(true)))
            })
            .collect()
    }

    /// The designer's Design or form-text page is the one in front.
    fn form_tab_active(&self, app: &App) -> bool {
        !self.form_closed
            && self
                .design_group(app)
                .and_then(|g| app.get::<PageControl>(g))
                .and_then(|g| g.active_page())
                .is_some_and(|p| self.is_designer_page(p))
    }

    /// The ribbon was collapsed or expanded (Ctrl+F1, a click): kept for the next start.
    fn ribbon_collapsed_changed(&mut self, app: &mut App, collapsed: bool) {
        if self.settings.ribbon_collapsed != collapsed {
            self.settings.ribbon_collapsed = collapsed;
            self.save_settings(app);
        }
    }
}

/// Alt, either side (`VK_MENU`, `VK_LMENU`, `VK_RMENU`).
fn is_alt(key: VirtualKey) -> bool {
    matches!(key.0, 0x12 | 0xA4 | 0xA5)
}

/// Shift, Ctrl, Alt and the Windows keys.
fn is_modifier(key: VirtualKey) -> bool {
    matches!(key.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// Whether Alt is down with nothing else so far: a release now shows the key tips.  Any other key
/// (Shift or Ctrl too: AltGr is Ctrl+Alt) makes the Alt a modifier.
fn armed_after(key: VirtualKey, shift: ShiftState) -> bool {
    is_alt(key) && (shift.is_empty() || shift == ShiftState::of(&[ShiftKey::Alt]))
}

/// The ribbon, when it is what the active IDE window shows.
fn live_ribbon(app: &App, me: ComponentId) -> Option<Handle<Ribbon>> {
    let r = app.get::<Ide>(me).filter(|ide| ide.ribbon_on())?.ribbon?;
    (app.screen.active_form() == Some(me) && app.get::<Ribbon>(r).is_some()).then_some(r)
}

/// Moves the keyboard into the ribbon once a tab's tip was used (the arrows then work there); the
/// ribbon puts it back when the tips or the command end.
fn focus_ribbon_buttons(app: &mut App, r: Handle<Ribbon>) {
    if app[r].key_tips_on_buttons() && app.focused() != Some(r.id()) {
        let back = app.focused();
        app[r].set_return_focus(back);
        app.set_focus(r.id());
    }
}

/// Every key first: the ribbon's own keys only (Alt+tab letter, the tips, Esc over the open
/// groups, Ctrl+F1 unless the user bound it); every other chord, Alt alone included, goes on to
/// the shortcuts and the focused control as if the ribbon were not there.
fn ribbon_key(
    app: &mut App,
    me: ComponentId,
    armed: &Cell<bool>,
    a: &mut ccl::appevents::ShortCutArgs,
) {
    armed.set(armed_after(a.key, a.shift));
    let Some(r) = live_ribbon(app, me).filter(|_| !is_modifier(a.key)) else {
        return;
    };
    let (tips, overlay) = (app[r].key_tips_visible(), app[r].overlay_open());
    let plain = a.shift.is_empty();
    let tip_key = (0x30..=0x39).contains(&a.key.0) || (0x41..=0x5A).contains(&a.key.0);
    let ctrl_f1 = a.key == VirtualKey::F1
        && a.shift == ShiftState::of(&[ShiftKey::Ctrl])
        && app.shortcut_owner(a.key, a.shift).is_none();
    let alt_tab_letter = a.shift == ShiftState::of(&[ShiftKey::Alt])
        && tip_key
        && app[r].has_tab_key(char::from(a.key.0 as u8));
    let esc = plain && a.key == VirtualKey::ESCAPE;
    if ctrl_f1 || alt_tab_letter || (plain && tips && (tip_key || esc)) || (overlay && esc) {
        a.handled = app
            .with_taken_as::<Ribbon, _>(r, |app, rb| rb.press_key(app, a.key, a.shift))
            .unwrap_or(false);
        focus_ribbon_buttons(app, r);
    } else if tips {
        let moves = plain
            && matches!(
                a.key,
                VirtualKey::LEFT
                    | VirtualKey::RIGHT
                    | VirtualKey::UP
                    | VirtualKey::DOWN
                    | VirtualKey::TAB
                    | VirtualKey::RETURN
                    | VirtualKey::SPACE
            );
        if moves {
            let back = app.focused();
            app[r].set_return_focus(back);
            app.set_focus(r.id());
        } else {
            app.with_taken_as::<Ribbon, _>(r, |app, rb| rb.dismiss(app));
        }
    }
}

/// Alt released with no other key since it went down: the key tips show (the keyboard stays put).
fn ribbon_key_up(app: &mut App, me: ComponentId, armed: &Cell<bool>, key: VirtualKey) {
    if is_alt(key)
        && armed.take()
        && let Some(r) = live_ribbon(app, me)
        && !app[r].key_tips_visible()
    {
        app[r].show_key_tips();
    }
}

/// A press anywhere but on the ribbon puts its tips and its popped-up groups away.
fn ribbon_pointer_down(
    app: &mut App,
    me: ComponentId,
    armed: &Cell<bool>,
    hit: Option<ComponentId>,
) {
    armed.set(false);
    if let Some(r) = live_ribbon(app, me).filter(|r| hit != Some(r.id()))
        && (app[r].overlay_open() || app[r].key_tips_visible())
    {
        app.with_taken_as::<Ribbon, _>(r, |app, rb| rb.dismiss(app));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curated() -> impl Iterator<Item = &'static Item> {
        TABS.iter().flat_map(|t| t.groups).flat_map(|g| g.1)
    }

    #[test]
    fn the_curated_table_places_each_command_once() {
        let mut seen = HashSet::new();
        let twice: Vec<&str> = curated()
            .map(|i| i.0)
            .filter(|id| !seen.insert(*id))
            .collect();
        assert!(twice.is_empty(), "placed twice: {twice:?}");
    }

    #[test]
    fn every_curated_icon_is_in_the_icon_set() {
        ccl::icons::register_all();
        let missing: Vec<&str> = curated()
            .map(|i| i.2)
            .filter(|s| ccl::icons::find(&icon_of(s)).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "no icon (empty or not in the set): {missing:?}"
        );
    }

    #[test]
    fn every_curated_button_has_an_icon_that_resolves() {
        ccl::icons::register_all();
        let entries: Vec<CatalogEntry> = curated().map(|i| entry(i.0, i.0)).collect();
        let bare: Vec<String> = ribbon_tabs(&entries)
            .iter()
            .flat_map(|t| &t.groups)
            .flat_map(|g| &g.items)
            .filter(|i| ccl::icons::find(&i.icon).is_none())
            .map(|i| i.id.clone())
            .collect();
        assert!(
            bare.is_empty(),
            "buttons without a resolving icon: {bare:?}"
        );
    }

    fn entry(id: &str, caption: &str) -> CatalogEntry {
        CatalogEntry {
            id: id.to_string(),
            name: format!("File: {caption}"),
            caption: caption.to_string(),
            menu_path: String::new(),
            shortcut: ShortCut::none(),
            enabled: true,
            reason: "",
            checked: None,
            in_menu: false,
            action: super::super::catalog::CatalogAction::Command(IdeCommand::Open),
        }
    }

    #[test]
    fn a_button_is_captioned_with_the_leaf_of_a_palette_name() {
        assert_eq!(
            short_caption("File: Reopen Closed Editor"),
            "Reopen Closed Editor"
        );
        assert_eq!(short_caption("View: Theme: Dark"), "Dark");
        assert_eq!(short_caption("&Save All"), "&Save All");
        let b = buttons(
            [(
                &entry("Files.ReopenClosed", "File: Reopen Closed Editor"),
                S,
                "history",
            )]
            .into_iter(),
        );
        assert_eq!(b[0].caption, "Reopen Closed Editor");
    }

    #[test]
    fn buttons_that_would_read_the_same_are_told_apart_by_the_name_before() {
        let caps = group_captions(&[
            ("View: Notifications: Show", ""),
            ("View: Tasks: Show", ""),
            ("View: Zoom In", ""),
        ]);
        assert_eq!(caps, ["Notifications: Show", "Tasks: Show", "Zoom In"]);
        assert_eq!(
            group_captions(&[("View: Background Tasks: Show", ""), ("Zoom In", "")]),
            ["Background Tasks: Show", "Zoom In"],
            "a one-word leaf keeps the name before it even without a clash"
        );
        assert_eq!(
            group_captions(&[("&Save", ""), ("Save All", "")]),
            ["&Save", "Save All"]
        );
        let same = group_captions(&[
            ("Organize Imports", "Go > Organize Imports"),
            ("&Organize Imports", "Refactor > Organize Imports"),
        ]);
        assert_eq!(
            same,
            ["Go: Organize Imports", "Refactor: &Organize Imports"]
        );
    }

    #[test]
    fn a_one_word_all_commands_button_names_its_submenu() {
        assert_eq!(with_submenu("Dark", "View > Theme > Dark"), "Theme: Dark");
        assert_eq!(
            with_submenu("&Off", "File > Save Behavior > Auto Save > Off"),
            "Auto Save: &Off"
        );
        assert_eq!(
            with_submenu("Breadcrumbs", "View > Breadcrumbs"),
            "Breadcrumbs",
            "the top menu is the tab already"
        );
        assert_eq!(
            with_submenu("Fold All", "Edit > Folding > Fold All"),
            "Fold All"
        );
    }

    #[test]
    fn no_curated_group_is_a_tall_column_of_one_or_two_buttons() {
        let thin: Vec<&str> = TABS
            .iter()
            .flat_map(|t| t.groups)
            .filter(|g| g.1.len() < 3)
            .map(|g| g.0)
            .collect();
        assert!(
            thin.is_empty(),
            "groups with fewer than three buttons: {thin:?}"
        );
    }

    #[test]
    fn a_tab_with_a_context_is_contextual() {
        let ctx: Vec<&str> = TABS
            .iter()
            .filter(|t| t.context != Context::Always)
            .map(|t| t.id)
            .collect();
        assert_eq!(ctx, ["design", "code"]);
    }
}
