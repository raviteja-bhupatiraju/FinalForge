//! Navigation tools of Eclipse and IntelliJ IDEA that the other navigation features lack: Recent
//! Files (Ctrl+E), Last Edit Location, Next / Previous Member, Next / Previous Usage in the file,
//! Quick Documentation (the hover popup on demand), Select in Projects with Link with Editor, and
//! Type Hierarchy (LSP `typeHierarchy`).
//!
//! Members come from the Outline's `documentSymbol` list and usages from the language server's
//! `documentHighlight` the editor already shows, so with no server there is nothing to step
//! through and the status bar says so (nothing is faked).  The pure parts are in `pure.rs`.

use lsp_types as lt;
use lt::request as req;

use super::*;
use crate::designer::workspace;
use crate::lsp::{CharPos, LspClient};
use ccl::comctrls::TreeView;
use ccl::extra::TextPos;

mod pure;
#[cfg(test)]
mod tests;

pub const RECENT_FILES: &str = "Nav.RecentFiles";
pub const LAST_EDIT: &str = "Nav.LastEditLocation";
pub const NEXT_MEMBER: &str = "Nav.NextMember";
pub const PREVIOUS_MEMBER: &str = "Nav.PreviousMember";
pub const NEXT_USAGE: &str = "Nav.NextUsage";
pub const PREVIOUS_USAGE: &str = "Nav.PreviousUsage";
pub const QUICK_DOC: &str = "Nav.QuickDocumentation";
pub const SELECT_IN_TREE: &str = "Nav.SelectInProjects";
pub const LINK_WITH_EDITOR: &str = "Nav.LinkWithEditor";
pub const TYPE_HIERARCHY: &str = "Nav.TypeHierarchy";

const LINK_SETTING: &str = "nav.link_editor";
const MENU: &str = "&Search/Na&vigate";

#[derive(Default)]
pub struct NavToolsFeature {
    recent: pure::RecentFiles,
    /// Where the last edit left the caret.
    last_edit: Option<(PathBuf, TextPos)>,
    /// The Projects tree follows the active file.
    link: bool,
}

impl IdeFeature for NavToolsFeature {
    fn id(&self) -> &'static str {
        "navtools"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        let nav = |id, caption| CommandSpec::new(id, caption).menu(MENU).group(2);
        vec![
            nav(RECENT_FILES, "&Recent Files...").key("Ctrl+E"),
            nav(LAST_EDIT, "&Last Edit Location").key("Ctrl+Shift+Backspace"),
            nav(NEXT_MEMBER, "&Next Member"),
            nav(PREVIOUS_MEMBER, "&Previous Member"),
            nav(NEXT_USAGE, "Next &Usage in File"),
            nav(PREVIOUS_USAGE, "Previous U&sage in File"),
            nav(QUICK_DOC, "&Quick Documentation"),
            nav(TYPE_HIERARCHY, "&Type Hierarchy..."),
            nav(SELECT_IN_TREE, "Select in Pro&jects"),
            nav(LINK_WITH_EDITOR, "Link with &Editor").check(),
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.link = ide.feature_setting(LINK_SETTING) == Some("true");
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(LINK_WITH_EDITOR)),
            self.link,
        );
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RECENT_FILES => self.show_recent_files(ide, app),
            LAST_EDIT => match self.last_edit.clone() {
                Some((path, pos)) => {
                    if !ide.open_file(app, &path, Some(pos)) {
                        ide.set_status(app, "The last edited file could not be opened.");
                    }
                }
                None => ide.set_status(app, "Nothing was edited yet in this session."),
            },
            NEXT_MEMBER | PREVIOUS_MEMBER => step_members(ide, app, cmd == NEXT_MEMBER),
            NEXT_USAGE | PREVIOUS_USAGE => step_usages(ide, app, cmd == NEXT_USAGE),
            QUICK_DOC => match ide.active_editor(app) {
                Some(e) => {
                    let caret = app[e].caret();
                    ide.lsp_hover(app, e.id(), caret);
                }
                None => ide.set_status(app, "Quick Documentation works in a code tab."),
            },
            TYPE_HIERARCHY => type_hierarchy(ide, app),
            SELECT_IN_TREE => match ide.active_path(app) {
                Some(path) => {
                    ide.focus_pane(app, IdeCommand::FocusProjects);
                    if !select_in_tree(ide, app, &path) {
                        ide.set_status(app, "The file is not in the Projects tree.");
                    }
                }
                None => ide.set_status(app, "Open a file to find it in the Projects tree."),
            },
            LINK_WITH_EDITOR => {
                self.link = !self.link;
                ide.set_feature_setting(app, LINK_SETTING, if self.link { "true" } else { "" });
                ide.set_command_checked(
                    app,
                    IdeCommand::Ext(ExtCommand(LINK_WITH_EDITOR)),
                    self.link,
                );
                if let Some(path) = self.link.then(|| ide.active_path(app)).flatten() {
                    select_in_tree(ide, app, &path);
                }
            }
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ActiveFileChanged(Some(path)) => {
                self.recent.touch(path);
                if self.link {
                    select_in_tree(ide, app, path);
                }
            }
            IdeEvent::FileEdited(path) => {
                if let Some(i) = ide.doc_index(path) {
                    self.last_edit = Some((path.to_path_buf(), app[ide.docs[i].editor].caret()));
                }
            }
            IdeEvent::ProjectClosed(_) => {
                self.recent.clear();
                self.last_edit = None;
            }
            IdeEvent::SettingsChanged => {
                self.link = ide.feature_setting(LINK_SETTING) == Some("true");
            }
            _ => {}
        }
    }
}

impl NavToolsFeature {
    fn show_recent_files(&self, ide: &mut Ide, app: &mut App) {
        let current = ide.active_path(app);
        let open: Vec<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
        let files = self.recent.list(current.as_deref(), &open, |p| p.is_file());
        if files.is_empty() {
            ide.set_status(app, "No other recent files.");
            return;
        }
        let names = files
            .iter()
            .map(|f| ide.relative_to_project(f))
            .collect::<Vec<_>>();
        let focus = app.focused();
        let choice = quick_pick_dialog(
            app,
            "Recent Files",
            "Filter by name; Enter opens; Esc cancels",
            names,
            true,
        );
        if let Some(focus) = focus.filter(|id| app.exists(*id)) {
            app.set_focus(focus);
        }
        if let Some(i) = choice {
            ide.open_file(app, &files[i], None);
        }
    }
}

/// Next Member / Previous Member: the caret to the next (previous) symbol of the file's Outline.
fn step_members(ide: &mut Ide, app: &mut App, forward: bool) {
    let Some((path, caret)) = ide.current_location(app) else {
        return ide.set_status(app, "Next Member works in a code tab.");
    };
    let starts = pure::member_starts(&ide.outline_symbols(&path));
    if starts.is_empty() {
        return ide.set_status(
            app,
            "No members known for this file: it needs a language server's symbols (see the Outline).",
        );
    }
    match pure::step(&starts, caret, forward, false) {
        Some(pos) => {
            ide.open_file(app, &path, Some(pos));
        }
        None => ide.set_status(
            app,
            if forward {
                "No next member."
            } else {
                "No previous member."
            },
        ),
    }
}

/// Next Usage / Previous Usage: the caret to the next (previous) occurrence of the symbol under it
/// that the language server highlights, around the file's end.
fn step_usages(ide: &mut Ide, app: &mut App, forward: bool) {
    let Some(editor) = ide.active_editor(app) else {
        return ide.set_status(app, "Next Usage works in a code tab.");
    };
    let starts = pure::range_starts(app[editor].highlights().iter().map(|(r, _)| *r));
    let caret = app[editor].caret();
    match pure::step(&starts, caret, forward, true) {
        Some(pos) => {
            if let Some(path) = ide.active_path(app) {
                ide.open_file(app, &path, Some(pos));
            }
        }
        None => {
            if let Some(path) = ide.active_path(app) {
                ide.request_highlights(app, &path);
            }
            ide.set_status(
                app,
                "No other usages highlighted: put the caret on a name (needs a language server); asked again, repeat in a moment.",
            );
        }
    }
}

/// Selects `path` in the Projects tree (its folders opened); whether it is there.
fn select_in_tree(ide: &mut Ide, app: &mut App, path: &Path) -> bool {
    let Some(tv) = ide.explorer else { return false };
    let Some(entry) = ide
        .explorer_entries
        .iter()
        .position(|e| workspace::same_path(&e.path, path))
    else {
        return false;
    };
    let tree = &app[tv];
    let Some(node) = tree
        .items()
        .iter_depth_first()
        .map(|(n, _)| n)
        .find(|n| tree.items().get(*n).is_some_and(|x| x.data == entry as u64))
    else {
        return false;
    };
    let mut parents = Vec::new();
    let mut up = tree.items().get(node).and_then(|n| n.parent());
    while let Some(p) = up {
        parents.push(p);
        up = tree.items().get(p).and_then(|n| n.parent());
    }
    app.with_taken_as::<TreeView, _>(tv, |app, t| {
        for p in parents.into_iter().rev() {
            t.set_expanded(app, p, true);
        }
        t.select(app, Some(node));
    });
    true
}

/// Type Hierarchy: the supertypes and subtypes of the type at the caret, to pick one to open.
fn type_hierarchy(ide: &mut Ide, app: &mut App) {
    let Some((path, caret)) = ide.current_location(app) else {
        return ide.set_status(app, "Type Hierarchy works in a code tab.");
    };
    let p = path.clone();
    let reply: lsp::LspReply = Box::new(move |ide, app, answer| {
        let item = answer
            .map_err(|e| format!("Type Hierarchy: the language server says: {e}"))
            .and_then(|v| {
                LspClient::parse::<req::TypeHierarchyPrepare>(v).map_err(|_| {
                    "Type Hierarchy: the language server's answer was not understood.".to_string()
                })
            })
            .and_then(|items| {
                items
                    .and_then(|i| i.into_iter().next())
                    .ok_or_else(|| "Type Hierarchy: no type at the caret.".to_string())
            });
        match item {
            Ok(item) => hierarchy_supertypes(ide, app, p, item),
            Err(message) => ide.set_status(app, message),
        }
    });
    let sent = ide.lsp_request_for(
        app,
        &path,
        |c| {
            let at = c.to_lsp(&path, CharPos::new(caret.line as u32, caret.col as u32));
            c.request::<req::TypeHierarchyPrepare>(lt::TypeHierarchyPrepareParams {
                text_document_position_params: lt::TextDocumentPositionParams {
                    text_document: lt::TextDocumentIdentifier {
                        uri: crate::lsp::path_to_uri(&path),
                    },
                    position: at,
                },
                work_done_progress_params: Default::default(),
            })
        },
        reply,
    );
    if !sent {
        ide.set_status(app, "Type Hierarchy needs a language server for this file.");
    }
}

/// The second step: the item's supertypes, then its subtypes, then the list.
fn hierarchy_supertypes(ide: &mut Ide, app: &mut App, path: PathBuf, item: lt::TypeHierarchyItem) {
    let (p, it) = (path.clone(), item.clone());
    let reply: lsp::LspReply = Box::new(move |ide, app, answer| {
        let supers = answer
            .ok()
            .and_then(|v| {
                LspClient::parse::<req::TypeHierarchySupertypes>(v)
                    .ok()
                    .flatten()
            })
            .unwrap_or_default();
        hierarchy_subtypes(ide, app, p, it, supers);
    });
    ide.lsp_request_for(
        app,
        &path,
        |c| {
            c.request::<req::TypeHierarchySupertypes>(lt::TypeHierarchySupertypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
        },
        reply,
    );
}

fn hierarchy_subtypes(
    ide: &mut Ide,
    app: &mut App,
    path: PathBuf,
    item: lt::TypeHierarchyItem,
    supers: Vec<lt::TypeHierarchyItem>,
) {
    let it = item.clone();
    let reply: lsp::LspReply = Box::new(move |ide, app, answer| {
        let subs = answer
            .ok()
            .and_then(|v| {
                LspClient::parse::<req::TypeHierarchySubtypes>(v)
                    .ok()
                    .flatten()
            })
            .unwrap_or_default();
        pick_hierarchy(ide, app, &it, supers, subs);
    });
    ide.lsp_request_for(
        app,
        &path,
        |c| {
            c.request::<req::TypeHierarchySubtypes>(lt::TypeHierarchySubtypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
        },
        reply,
    );
}

fn pick_hierarchy(
    ide: &mut Ide,
    app: &mut App,
    item: &lt::TypeHierarchyItem,
    supers: Vec<lt::TypeHierarchyItem>,
    subs: Vec<lt::TypeHierarchyItem>,
) {
    let rows: Vec<(String, PathBuf, TextPos)> = supers
        .iter()
        .map(|i| ("Supertype", i))
        .chain(subs.iter().map(|i| ("Subtype", i)))
        .filter_map(|(relation, i)| {
            let at = ide.locations(vec![lt::Location::new(i.uri.clone(), i.selection_range)]);
            let (path, pos) = at.into_iter().next()?;
            Some((pure::hierarchy_label(relation, i), path, pos))
        })
        .collect();
    if rows.is_empty() {
        return ide.set_status(
            app,
            format!(
                "{} has no supertypes or subtypes the server knows of.",
                item.name
            ),
        );
    }
    let focus = app.focused();
    let choice = quick_pick_dialog(
        app,
        &format!("Type Hierarchy: {}", item.name),
        "Filter; Enter opens; Esc cancels",
        rows.iter().map(|r| r.0.clone()).collect(),
        false,
    );
    if let Some(focus) = focus.filter(|id| app.exists(*id)) {
        app.set_focus(focus);
    }
    if let Some(i) = choice {
        ide.open_file(app, &rows[i].1, Some(rows[i].2));
    }
}
