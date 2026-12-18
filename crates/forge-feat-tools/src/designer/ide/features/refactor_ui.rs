//! Refactoring in the IDE: one Refactor menu for everything the language
//! servers offer, a preview of every change before it is made, and the
//! built-in fallbacks (`crate::refactor::fallback`) where a server has
//! none.
//!
//! * Refactor > Refactor This... (Shift+Ctrl+Alt+Z, also in the editor's context
//!   menu) lists the code actions at the caret or selection, sorted into
//!   Extract / Inline / Convert / Move / Generate / Source, then the
//!   built-in refactorings, then what this language does not have (choosing
//!   one says why);
//! * every change, whoever computed it (the server, a built-in fallback),
//!   shows first on the Refactor Preview page: files and hunks with check
//!   boxes, the selected hunk as a small diff.  Apply makes the accepted
//!   hunks one step: the files open (or already open) as editor tabs, edited
//!   unsaved, and Refactor > Undo Last Refactoring takes all of it back
//!   together; a step that fails rolls the earlier ones back;
//! * F2 renames with a live preview: change the new name on the page and
//!   the server is asked again;
//! * Refactor > Rename or Move File... asks the server for
//!   `workspace/willRenameFiles` (import fix-up) when it offers it;
//! * Safe Delete removes a declaration only when the server's references
//!   show nothing else uses it.
//!
//! The logic is `crate::refactor`; this file is the windows.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ccl::extra::{TextPos, TextRange};
use ccl::stdctrls::{CheckBoxState, Label};
use lsp_types as lt;
use lt::request as req;

use super::*;
use crate::designer::ide::lsp::IdeBuffers;
use crate::lsp::{CharPos, Encoding, LspClient};
use crate::refactor::actions;
use crate::refactor::fallback::{self, SafeDelete};
use crate::refactor::matrix::{self, Lang, Op, Support};
use crate::refactor::plan::Plan;
use crate::refactor::preview::{Preview, Row, RowKind};
use crate::refactor::textpos::LineIndex;
use crate::refactor::txn::{self, Applied};

#[path = "refactor_checked_preview.rs"]
mod checked_preview;
pub use checked_preview::CheckedPlan;

pub const PAGE: &str = "refactor";
pub const MENU: &str = "Refactor.Menu";
pub const RENAME: &str = "Refactor.Rename";
pub const RENAME_FILE: &str = "Refactor.RenameFile";
pub const EXTRACT_FUNCTION: &str = "Refactor.ExtractFunction";
pub const EXTRACT_VARIABLE: &str = "Refactor.ExtractVariable";
pub const INLINE_VARIABLE: &str = "Refactor.InlineVariable";
pub const INLINE_FUNCTION: &str = "Refactor.InlineFunction";
pub const CHANGE_SIGNATURE: &str = "Refactor.ChangeSignature";
pub const INTRODUCE_PARAMETER: &str = "Refactor.IntroduceParameter";
pub const MOVE: &str = "Refactor.Move";
pub const CONVERT: &str = "Refactor.Convert";
pub const ORGANIZE: &str = "Refactor.OrganizeImports";
pub const SAFE_DELETE: &str = "Refactor.SafeDelete";
pub const GENERATE: &str = "Refactor.Generate";
pub const SURROUND: &str = "Refactor.SurroundWith";
pub const SUPPORT: &str = "Refactor.Support";
pub const APPLY: &str = "Refactor.Apply";
pub const ACCEPT_ALL: &str = "Refactor.AcceptAll";
pub const REJECT_ALL: &str = "Refactor.RejectAll";
pub const DISCARD: &str = "Refactor.Discard";
pub const UNDO_LAST: &str = "Refactor.UndoLast";
pub const SHOW: &str = "Refactor.Show";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(MENU, "&Refactor This...")
        .menu("&Refactor")
        .group(1)
        .key("Shift+Ctrl+Alt+Z")
        .context("Refactor This..."),
    CommandSpec::new(RENAME, "Re&name Symbol with Preview...")
        .menu("&Refactor")
        .group(2)
        .key("Shift+Ctrl+Alt+R"),
    CommandSpec::new(RENAME_FILE, "Rename or &Move File...")
        .menu("&Refactor")
        .group(2),
    CommandSpec::new(EXTRACT_FUNCTION, "Extract &Function or Method")
        .menu("&Refactor")
        .group(3),
    CommandSpec::new(EXTRACT_VARIABLE, "Extract &Variable")
        .menu("&Refactor")
        .group(3),
    CommandSpec::new(INTRODUCE_PARAMETER, "Introduce &Parameter")
        .menu("&Refactor")
        .group(3),
    CommandSpec::new(INLINE_VARIABLE, "&Inline Variable")
        .menu("&Refactor")
        .group(4),
    CommandSpec::new(INLINE_FUNCTION, "Inline Func&tion")
        .menu("&Refactor")
        .group(4),
    CommandSpec::new(CHANGE_SIGNATURE, "Change &Signature")
        .menu("&Refactor")
        .group(5),
    CommandSpec::new(MOVE, "Move to Module or &File")
        .menu("&Refactor")
        .group(5),
    CommandSpec::new(CONVERT, "&Convert Between Forms")
        .menu("&Refactor")
        .group(5),
    CommandSpec::new(ORGANIZE, "&Organize Imports")
        .menu("&Refactor")
        .group(6)
        .key("Shift+Ctrl+Alt+O"),
    CommandSpec::new(GENERATE, "&Generate...")
        .menu("&Refactor")
        .group(7),
    CommandSpec::new(SURROUND, "S&urround With...")
        .menu("&Refactor")
        .group(7),
    CommandSpec::new(SAFE_DELETE, "Safe &Delete...")
        .menu("&Refactor")
        .group(8),
    CommandSpec::new(UNDO_LAST, "&Undo Last Refactoring")
        .menu("&Refactor")
        .group(9),
    CommandSpec::new(SUPPORT, "Refactoring S&upport...")
        .menu("&Refactor")
        .group(10),
    CommandSpec::new(SHOW, "Refactor Pre&view").menu("&View/Tool &Windows/Anal&ysis Windows"),
    CommandSpec::new(APPLY, "Refactor Preview: Apply"),
    CommandSpec::new(ACCEPT_ALL, "Refactor Preview: Accept All"),
    CommandSpec::new(REJECT_ALL, "Refactor Preview: Reject All"),
    CommandSpec::new(DISCARD, "Refactor Preview: Discard"),
];

/// What the preview is of.
enum Kind {
    /// Edits to apply.
    Edits,
    /// A rename: the new name can change on the page.
    Rename {
        path: PathBuf,
        pos: TextPos,
        old: String,
        requested: String,
    },
    /// A file moved (the edits fix its imports).
    Move,
    /// A safe delete that found uses: nothing to apply.
    Usages(Vec<(PathBuf, usize, usize)>),
}

/// Done after the edits applied.
enum After {
    Command(lt::Command),
    DidRename(PathBuf, PathBuf),
}

struct Session {
    title: String,
    preview: Option<Preview>,
    kind: Kind,
    after: Vec<After>,
    notes: Vec<String>,
}

/// The editor and caret the command works at.
struct Target {
    path: PathBuf,
    caret: TextPos,
    sel: TextRange,
    text: String,
}

#[derive(Default)]
pub struct RefactorFeature {
    tree: Option<Handle<TreeView>>,
    detail: Option<Handle<Memo>>,
    note: Option<Handle<Label>>,
    name_label: Option<Handle<Label>>,
    name_edit: Option<Handle<Edit>>,
    bar: Option<iconbar::IconBar>,
    session: Option<Session>,
    /// The tree's nodes, as `rows` lists them.
    nodes: Vec<NodeId>,
    rows: Vec<Row>,
    last: Option<Applied>,
    checked_preview: Option<checked_preview::Guard>,
    /// Counts rename requests: older answers are dropped.
    generation: u64,
    rename_due: Option<Instant>,
    /// The name edit is being set by us.
    syncing: bool,
    /// The position encoding the preview's plan was made with (the session of
    /// its files: not always the project's), LSPDBG-08.
    preview_encoding: Option<Encoding>,
}

use crate::designer::ide::iconbar::{self, SEP, tool};

// ---- helpers -----------------------------------------------------------------------------------------------

fn enc(ide: &Ide) -> Encoding {
    ide.lsp
        .client
        .as_ref()
        .map(|c| c.position_encoding())
        .unwrap_or(Encoding::Utf16)
}

fn byte_at(text: &str, p: TextPos) -> usize {
    LineIndex::new(text)
        .offset(
            text,
            lt::Position {
                line: p.line as u32,
                character: p.col as u32,
            },
            Encoding::Utf32,
        )
        .unwrap_or(text.len())
}

fn cpos(p: TextPos) -> CharPos {
    CharPos::new(p.line as u32, p.col as u32)
}

fn short(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn op_of_command(cmd: &str) -> Option<Op> {
    Some(match cmd {
        EXTRACT_FUNCTION => Op::ExtractFunction,
        EXTRACT_VARIABLE => Op::ExtractVariable,
        INLINE_VARIABLE => Op::InlineVariable,
        INLINE_FUNCTION => Op::InlineFunction,
        CHANGE_SIGNATURE => Op::ChangeSignature,
        INTRODUCE_PARAMETER => Op::IntroduceParameter,
        MOVE => Op::MoveToModule,
        CONVERT => Op::ConvertForm,
        ORGANIZE => Op::OrganizeImports,
        GENERATE => Op::Generate,
        SAFE_DELETE => Op::SafeDelete,
        RENAME => Op::RenameSymbol,
        RENAME_FILE => Op::RenameFile,
        SURROUND => Op::SurroundWith,
        _ => return None,
    })
}

/// A request's answer for this feature.
fn reply(
    f: impl FnOnce(&mut RefactorFeature, &mut Ide, &mut App, Result<serde_json::Value, String>)
    + 'static,
) -> super::super::lsp::LspReply {
    Box::new(move |ide, app, r| {
        ide.with_feature::<RefactorFeature, _>(app, |feat, ide, app| f(feat, ide, app, r));
    })
}

impl IdeFeature for RefactorFeature {
    fn id(&self) -> &'static str {
        "refactor"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Refactor Preview",
            place: PagePlace::Bottom,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let top = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[top];
            p.ctl.set_bounds(0, 0, 800, 30);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
        }
        let bar = iconbar::icon_bar(
            app,
            me,
            top.id(),
            "Refactor",
            vec![
                tool(
                    "apply",
                    "check",
                    "Apply",
                    "",
                    "apply the accepted changes as one step; the files stay unsaved",
                )
                .cmd(APPLY),
                tool(
                    "all",
                    "check-check",
                    "Accept All",
                    "",
                    "accept every change",
                )
                .cmd(ACCEPT_ALL),
                tool("none", "circle-x", "Reject All", "", "reject every change").cmd(REJECT_ALL),
                SEP,
                tool(
                    "discard",
                    "x",
                    "Discard",
                    "",
                    "close the preview without changing anything",
                )
                .cmd(DISCARD),
                SEP,
                tool(
                    "undo",
                    "undo-2",
                    "Undo Last Refactoring",
                    "",
                    "take the last applied refactoring back in every file",
                )
                .cmd(UNDO_LAST),
                tool(
                    "support",
                    "list-tree",
                    "Refactoring Support",
                    "",
                    "which refactorings each language has",
                )
                .cmd(SUPPORT),
            ],
        );
        bar.place(app, Rect::bounds(2, 0, bar.width, 28));
        let x = bar.width + 14;
        let name_label = app.create_control::<Label>(Some(me), top.id());
        app[name_label].set_caption("New name:");
        app[name_label].ctl.set_position(x, 7);
        let name_edit = app.create_control::<Edit>(Some(me), top.id());
        {
            let e = &mut app[name_edit];
            e.ctl.set_bounds(x + 70, 3, 220, 22);
            e.ctl
                .set_hint("Change the name and the preview follows (Enter applies)");
            e.ctl.set_show_hint(true);
        }
        app[name_edit].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<RefactorFeature, _>(app, me, |f, _, _| {
                    if !f.syncing {
                        f.rename_due = Some(Instant::now() + Duration::from_millis(450));
                    }
                });
            });
        });
        app[name_edit].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<RefactorFeature, _>(app, me, |f, ide, app| {
                        f.enter_in_name(ide, app)
                    });
                });
            }
        });
        let note = app.create_control::<Label>(Some(me), sheet.id());
        app[note].set_align(Align::Bottom);
        app[note].set_caption("");
        let detail = app.create_control::<Memo>(Some(me), sheet.id());
        {
            let m = &mut app[detail];
            // Short: the bottom pane is about 170 px tall, and the change list needs the rest.
            m.ctl.set_bounds(0, 0, 800, 48);
            m.ctl.set_align(Align::Bottom);
            m.set_read_only(true);
        }
        let tree = app.create_control::<TreeView>(Some(me), sheet.id());
        {
            let t = &mut app[tree];
            t.set_align(Align::Client);
            t.set_read_only(true);
            t.set_border_style(BorderStyle::None);
            t.set_checkboxes(true);
            t.set_cascade_checks(false);
        }
        app[tree].on_check_state_changed.set(move |app, sender, a| {
            let (node, on) = (a.node, a.state == CheckBoxState::Checked);
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<RefactorFeature, _>(app, me, |f, ide, app| {
                    f.node_checked(ide, app, node, on)
                });
            });
        });
        app[tree].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<RefactorFeature, _>(app, me, |f, _, app| f.show_detail(app));
            });
        });
        app[tree].on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<RefactorFeature, _>(app, me, |f, ide, app| {
                    f.open_selected(ide, app)
                });
            });
        });
        self.tree = Some(tree);
        self.detail = Some(detail);
        self.note = Some(note);
        self.name_label = Some(name_label);
        self.name_edit = Some(name_edit);
        self.bar = Some(bar);
        self.update_ui(app);
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if matches!(cmd, IdeCommand::RenameSymbol) {
            self.run_op(ide, app, Op::RenameSymbol);
            return true;
        }
        false
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            MENU => self.menu(ide, app),
            SUPPORT => self.show_support(ide, app),
            SHOW => {
                ide.show_page(app, PAGE);
            }
            APPLY => self.apply(ide, app),
            ACCEPT_ALL | REJECT_ALL => {
                if let Some(p) = self.session.as_mut().and_then(|s| s.preview.as_mut()) {
                    p.set_all(cmd == ACCEPT_ALL);
                }
                self.refresh_checks(app);
                self.update_ui(app);
            }
            DISCARD => {
                self.session = None;
                self.checked_preview = None;
                self.fill_tree(ide, app);
                ide.set_status(app, "Refactoring discarded: nothing was changed.");
            }
            UNDO_LAST => self.undo_last(ide, app),
            other => {
                if let Some(op) = op_of_command(other) {
                    self.run_op(ide, app, op);
                }
            }
        }
    }

    /// The preview holds edits planned against the old project's files, and Undo Last
    /// Refactoring restores its files: both go (the same folder again re-reads its files, so
    /// the plan is stale there too).
    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, _change: ProjectChange) {
        if self.session.is_none() && self.last.is_none() {
            return;
        }
        self.session = None;
        self.last = None;
        self.checked_preview = None;
        self.rename_due = None;
        self.generation += 1;
        self.fill_tree(ide, app);
        self.update_ui(app);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.rename_due.is_some_and(|d| Instant::now() >= d) {
            self.rename_due = None;
            self.refresh_rename(ide, app);
        }
    }
}

impl RefactorFeature {
    // ---- the target ---------------------------------------------------------------------------------

    fn target(&self, ide: &mut Ide, app: &mut App) -> Option<Target> {
        let Some(i) = ide.active_doc(app) else {
            ide.set_status(app, "Refactoring works in a code tab.");
            return None;
        };
        let (editor, path) = (ide.docs[i].editor, ide.docs[i].path.clone());
        Some(Target {
            path,
            caret: app[editor].caret(),
            sel: app[editor].selection(),
            text: app[editor].text(),
        })
    }

    fn unavailable(&self, ide: &mut Ide, app: &mut App, op: Op, lang: Option<Lang>) {
        let msg = match lang {
            Some(l) => matrix::not_available(op, l),
            None => format!("{} is not available for this kind of file.", op.name()),
        };
        ide.set_status(app, msg);
    }

    /// Runs one refactoring at the caret: the server's, else the built-in one, else says it is not there.
    fn run_op(&mut self, ide: &mut Ide, app: &mut App, op: Op) {
        let Some(t) = self.target(ide, app) else {
            return;
        };
        let lang = Lang::of_path(&t.path);
        let Some(l) = lang else {
            return self.unavailable(ide, app, op, None);
        };
        match op {
            Op::RenameSymbol => self.rename(ide, app, t, l),
            Op::RenameFile => self.rename_file(ide, app, t, l),
            Op::FindUsages => ide.execute(app, IdeCommand::FindReferences),
            Op::SurroundWith => {
                ide.execute(app, IdeCommand::Ext(ExtCommand("Editor.SurroundWith")))
            }
            Op::SafeDelete => self.safe_delete(ide, app, t, l),
            _ => self.via_actions(ide, app, t, l, Some(op)),
        }
    }

    /// Whether a language server for the file offers code actions.
    fn has_actions(ide: &mut Ide, path: &Path) -> bool {
        ide.lsp_offers(path, |k| k.code_action_provider.is_some())
    }

    // ---- the Refactor menu ----------------------------------------------------------------------------

    fn menu(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.target(ide, app) else {
            return;
        };
        let Some(l) = Lang::of_path(&t.path) else {
            return self.unavailable(ide, app, Op::RenameSymbol, None);
        };
        self.via_actions(ide, app, t, l, None);
    }

    /// Asks the server for the code actions at the selection, then runs `op` (or shows the menu when `None`).
    fn via_actions(&mut self, ide: &mut Ide, app: &mut App, t: Target, lang: Lang, op: Option<Op>) {
        if !Self::has_actions(ide, &t.path) {
            // No server (or one without code actions): the built-in way, or the reason.
            return self.after_actions(ide, app, t, lang, op, Vec::new());
        }
        let range = CharRangeOf::of(&t);
        let path = t.path.clone();
        let sent = ide.lsp_request_for(
            app,
            &path,
            |c| c.code_actions(&path, range.0, Vec::new()),
            reply(move |f, ide, app, r| {
                let actions = r
                    .ok()
                    .and_then(|v| {
                        serde_json::from_value::<Option<Vec<lt::CodeActionOrCommand>>>(v).ok()
                    })
                    .flatten()
                    .unwrap_or_default();
                f.after_actions(ide, app, t, lang, op, actions);
            }),
        );
        if !sent {
            ide.set_status(
                app,
                format!("{} is not running for this file.", lang.server()),
            );
        }
    }

    fn after_actions(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        t: Target,
        lang: Lang,
        op: Option<Op>,
        actions: Vec<lt::CodeActionOrCommand>,
    ) {
        if let Some(op) = op {
            if let Some(i) = actions::find_op(&actions, op) {
                return self.run_server_action(ide, app, actions[i].clone());
            }
            // A disabled one says why.
            if let Some(e) = actions::menu_entries(&actions, false)
                .into_iter()
                .find(|e| e.op == Some(op) && e.disabled.is_some())
            {
                return ide.set_status(
                    app,
                    format!("{}: {}", e.title, e.disabled.unwrap_or_default()),
                );
            }
            if self.fallback(ide, app, &t, lang, op) {
                return;
            }
            let msg = match matrix::support(op, lang) {
                Support::No(_) => matrix::not_available(op, lang),
                _ => format!(
                    "{} found nothing to do here ({}). Put the caret or selection on what to change.",
                    op.name(),
                    lang.server()
                ),
            };
            return ide.set_status(app, msg);
        }
        // The menu.
        enum Item {
            Server(Box<lt::CodeActionOrCommand>),
            Op(Op),
            Note(String),
        }
        let mut items: Vec<(String, Item)> = Vec::new();
        let entries = actions::menu_entries(&actions, false);
        let mut offered: Vec<Op> = Vec::new();
        for e in &entries {
            if let Some(o) = e.op {
                offered.push(o);
            }
            match &e.disabled {
                Some(why) => items.push((e.label(), Item::Note(format!("{}: {why}", e.title)))),
                None => items.push((e.label(), Item::Server(Box::new(actions[e.index].clone())))),
            }
        }
        for (label, o) in [
            ("Rename Symbol...", Op::RenameSymbol),
            ("Rename or Move File...", Op::RenameFile),
            ("Safe Delete...", Op::SafeDelete),
            ("Find Usages", Op::FindUsages),
            ("Surround With...", Op::SurroundWith),
        ] {
            if matrix::support(o, lang).available() {
                items.push((label.to_string(), Item::Op(o)));
            }
        }
        for (label, o) in [
            ("Organize Imports (built-in)", Op::OrganizeImports),
            ("Extract Variable (built-in)", Op::ExtractVariable),
            ("Inline Variable (built-in)", Op::InlineVariable),
        ] {
            if !offered.contains(&o)
                && matches!(
                    matrix::support(o, lang),
                    Support::Fallback(_) | Support::Both(..)
                )
            {
                items.push((label.to_string(), Item::Op(o)));
            }
        }
        for o in matrix::OPS {
            if matches!(matrix::support(o, lang), Support::No(_)) && o != Op::SurroundWith {
                items.push((
                    format!("{} (not available for {})", o.name(), lang.name()),
                    Item::Note(matrix::not_available(o, lang)),
                ));
            }
        }
        let labels: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        let Some(k) = quick_pick_dialog(app, "Refactor This", "Type to filter", labels, false)
        else {
            return;
        };
        match items.swap_remove(k).1 {
            Item::Server(a) => self.run_server_action(ide, app, *a),
            Item::Op(o) => self.run_op(ide, app, o),
            Item::Note(n) => ide.set_status(app, n),
        }
    }

    /// A code action: its edit goes to the preview (resolved first when the server computes it on demand).
    fn run_server_action(&mut self, ide: &mut Ide, app: &mut App, action: lt::CodeActionOrCommand) {
        let a = match action {
            lt::CodeActionOrCommand::Command(_) => return ide.run_code_action(app, action),
            lt::CodeActionOrCommand::CodeAction(a) => a,
        };
        if let Some(why) = &a.disabled {
            return ide.set_status(app, format!("{}: {}", a.title, why.reason));
        }
        let (edit, on_demand) = (a.edit.clone(), a.data.is_some());
        match (edit, on_demand) {
            (Some(edit), _) => {
                let plan = Plan::from_workspace_edit(a.title.clone(), &edit);
                let after = a.command.clone().map(After::Command).into_iter().collect();
                self.open_preview(ide, app, plan, Kind::Edits, after, Vec::new());
            }
            (None, true) => {
                let Some(path) = ide.active_path(app) else {
                    return;
                };
                let sent = ide.lsp_request_for(
                    app,
                    &path,
                    |c| c.request::<req::CodeActionResolveRequest>(a),
                    reply(|f, ide, app, r| {
                        match r
                            .ok()
                            .and_then(|v| LspClient::parse::<req::CodeActionResolveRequest>(v).ok())
                        {
                            Some(done) if done.edit.is_some() => f.run_server_action(
                                ide,
                                app,
                                lt::CodeActionOrCommand::CodeAction(lt::CodeAction {
                                    data: None,
                                    ..done
                                }),
                            ),
                            Some(done) if done.command.is_some() => {
                                ide.run_code_action(app, lt::CodeActionOrCommand::CodeAction(done))
                            }
                            _ => ide.set_status(
                                app,
                                "The server returned no changes for this refactoring.",
                            ),
                        }
                    }),
                );
                if !sent {
                    ide.set_status(app, "The language server is not running.");
                }
            }
            (None, false) => ide.run_code_action(app, lt::CodeActionOrCommand::CodeAction(a)),
        }
    }

    // ---- built-in fallbacks -------------------------------------------------------------------------------

    /// The built-in way of `op`; false when this language has none (nothing was shown then).
    fn fallback(&mut self, ide: &mut Ide, app: &mut App, t: &Target, lang: Lang, op: Op) -> bool {
        if !matches!(
            matrix::support(op, lang),
            Support::Fallback(_) | Support::Both(..)
        ) {
            return false;
        }
        let e = ide.lsp_encoding_for(&t.path);
        let made: Result<Vec<crate::refactor::textpos::ByteEdit>, String> = match (op, lang) {
            (Op::OrganizeImports, Lang::Rust) => fallback::organize_rust_imports(&t.text),
            (Op::OrganizeImports, Lang::Python) => fallback::organize_python_imports(&t.text),
            (Op::ExtractVariable, Lang::Rust) => {
                let (s, en) = (byte_at(&t.text, t.sel.start), byte_at(&t.text, t.sel.end));
                if s == en {
                    Err("select the expression to extract".to_string())
                } else {
                    match input_dialog(
                        app,
                        "Extract Variable",
                        "Name of the new variable:",
                        "value",
                    ) {
                        Some(name) => fallback::extract_variable_rust(&t.text, s, en, name.trim()),
                        None => return true,
                    }
                }
            }
            (Op::InlineVariable, Lang::Rust) => {
                fallback::inline_variable_rust(&t.text, byte_at(&t.text, t.caret))
            }
            _ => return false,
        };
        match made {
            Err(why) => {
                ide.set_status(app, format!("{} (built-in) did nothing: {why}.", op.name()))
            }
            Ok(edits) if edits.is_empty() => ide.set_status(
                app,
                format!("{}: already done, nothing to change.", op.name()),
            ),
            Ok(edits) => {
                let plan = Plan::edit(
                    format!("{} (built-in)", op.name()),
                    &t.path,
                    fallback::to_lsp(&t.text, &edits, e),
                );
                self.open_preview(
                    ide,
                    app,
                    plan,
                    Kind::Edits,
                    Vec::new(),
                    vec![format!(
                        "Done by Final Forge's own analysis ({}): {}",
                        lang.name(),
                        matrix::support(op, lang).detail()
                    )],
                );
            }
        }
        true
    }

    // ---- rename ------------------------------------------------------------------------------------------------

    fn rename(&mut self, ide: &mut Ide, app: &mut App, t: Target, lang: Lang) {
        if !ide.lsp_offers(&t.path, |k| k.rename_provider.is_some()) {
            return ide.set_status(app, format!("Rename Symbol needs {} for this {} file (none is running, or it cannot rename).", lang.server(), lang.name()));
        }
        let word = word_at(&t.text, t.caret);
        let prepares = ide.lsp_offers(&t.path, |k| matches!(&k.rename_provider, Some(lt::OneOf::Right(o)) if o.prepare_provider == Some(true)));
        if !prepares {
            return self.ask_name(ide, app, t.path, t.caret, word);
        }
        let path = t.path.clone();
        let (pp, pos) = (path.clone(), t.caret);
        ide.lsp_request_for(
            app,
            &path,
            |c| c.prepare_rename(&pp, cpos(pos)),
            reply(move |f, ide, app, r| {
                let resp = r
                    .ok()
                    .and_then(|v| LspClient::parse::<req::PrepareRenameRequest>(v).ok())
                    .flatten();
                match resp {
                    None => ide.set_status(app, "This symbol cannot be renamed."),
                    Some(lt::PrepareRenameResponse::RangeWithPlaceholder {
                        placeholder, ..
                    }) => f.ask_name(ide, app, t.path, t.caret, placeholder),
                    Some(_) => f.ask_name(ide, app, t.path, t.caret, word),
                }
            }),
        );
    }

    fn ask_name(&mut self, ide: &mut Ide, app: &mut App, path: PathBuf, pos: TextPos, old: String) {
        let Some(new) = input_dialog(
            app,
            "Rename Symbol",
            &format!("Rename {old} to (a preview follows):"),
            &old,
        ) else {
            return;
        };
        let new = new.trim().to_string();
        if new.is_empty() || new == old {
            return;
        }
        self.request_rename(ide, app, path, pos, old, new);
    }

    fn request_rename(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: PathBuf,
        pos: TextPos,
        old: String,
        new: String,
    ) {
        self.generation += 1;
        let g = self.generation;
        let (p2, n2) = (path.clone(), new.clone());
        let pa = path.clone();
        let sent = ide.lsp_request_for(
            app,
            &pa,
            |c| c.rename(&p2, cpos(pos), &n2),
            reply(move |f, ide, app, r| f.got_rename(ide, app, g, path, pos, old, new, r)),
        );
        if sent {
            ide.set_status(app, "Computing the rename...");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn got_rename(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        g: u64,
        path: PathBuf,
        pos: TextPos,
        old: String,
        new: String,
        r: Result<serde_json::Value, String>,
    ) {
        if g != self.generation {
            return;
        }
        let edit = match r {
            Err(e) => return ide.set_status(app, format!("Rename: {e}")),
            Ok(v) => match LspClient::parse::<req::Rename>(v) {
                Ok(Some(edit)) => edit,
                _ => return ide.set_status(app, "The server found nothing to rename."),
            },
        };
        let plan = Plan::from_workspace_edit(format!("Rename {old} to {new}"), &edit);
        self.open_preview(
            ide,
            app,
            plan,
            Kind::Rename {
                path,
                pos,
                old,
                requested: new,
            },
            Vec::new(),
            Vec::new(),
        );
    }

    fn refresh_rename(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(Kind::Rename {
            path,
            pos,
            old,
            requested,
        }) = self.session.as_ref().map(|s| &s.kind)
        else {
            return;
        };
        let (path, pos, old, requested) = (path.clone(), *pos, old.clone(), requested.clone());
        let Some(name) = self.name_edit.map(|e| app[e].text().trim().to_string()) else {
            return;
        };
        if name.is_empty() || name == requested || name == old {
            return;
        }
        self.request_rename(ide, app, path, pos, old, name);
    }

    fn enter_in_name(&mut self, ide: &mut Ide, app: &mut App) {
        let pending = match (&self.session, self.name_edit) {
            (
                Some(Session {
                    kind: Kind::Rename { requested, .. },
                    ..
                }),
                Some(e),
            ) => app[e].text().trim() != requested,
            _ => false,
        };
        if pending {
            self.rename_due = None;
            self.refresh_rename(ide, app);
        } else {
            self.apply(ide, app);
        }
    }

    // ---- rename or move a file ------------------------------------------------------------------------------

    fn rename_file(&mut self, ide: &mut Ide, app: &mut App, t: Target, lang: Lang) {
        let from = t.path.clone();
        let current = short(&from);
        let Some(name) = input_dialog(
            app,
            "Rename or Move File",
            "New name, or a path relative to the file's folder:",
            &current,
        ) else {
            return;
        };
        let name = name.trim().to_string();
        if name.is_empty() || name == current {
            return;
        }
        let to = {
            let p = PathBuf::from(&name);
            if p.is_absolute() {
                p
            } else {
                from.parent().map(|d| d.join(&p)).unwrap_or(p)
            }
        };
        if to.exists() {
            return ide.set_status(app, format!("{} exists already.", to.display()));
        }
        let supported = ide.lsp_offers(&from, |k| {
            k.workspace
                .as_ref()
                .and_then(|w| w.file_operations.as_ref())
                .and_then(|f| f.will_rename.as_ref())
                .is_some()
        });
        let moved = |plan_edit: Option<lt::WorkspaceEdit>, from: &Path, to: &Path| {
            let mut plan = plan_edit
                .map(|e| Plan::from_workspace_edit(format!("Move {}", short(from)), &e))
                .unwrap_or_else(|| Plan::new(format!("Move {}", short(from))));
            plan.changes.push(crate::refactor::plan::Change::Rename {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
                overwrite: false,
                ignore_if_exists: false,
            });
            plan
        };
        if !supported || ide.client_for(&from).is_none() {
            let plan = moved(None, &from, &to);
            let note = format!(
                "Imports and module declarations are NOT updated: {} offers no workspace/willRenameFiles (or is not running).",
                lang.server()
            );
            return self.open_preview(
                ide,
                app,
                plan,
                Kind::Move,
                vec![After::DidRename(from, to)],
                vec![note],
            );
        }
        let params = serde_json::json!({ "files": [{ "oldUri": crate::lsp::path_to_uri(&from).as_str(), "newUri": crate::lsp::path_to_uri(&to).as_str() }] });
        let (f2, t2) = (from.clone(), to.clone());
        ide.lsp_request_for(app, &from, |c| c.request_raw("workspace/willRenameFiles", params), reply(move |f, ide, app, r| {
            let (edit, note) = match r {
                Ok(v) => (serde_json::from_value::<Option<lt::WorkspaceEdit>>(v).ok().flatten(), None),
                Err(e) => (None, Some(format!("The server could not compute the import changes ({e}); only the file moves."))),
            };
            let notes = note.into_iter().chain(edit.is_none().then(|| "The server reported no imports to change.".to_string())).collect();
            let plan = moved(edit, &f2, &t2);
            f.open_preview(ide, app, plan, Kind::Move, vec![After::DidRename(f2, t2)], notes);
        }));
    }

    // ---- safe delete -----------------------------------------------------------------------------------------------

    fn safe_delete(&mut self, ide: &mut Ide, app: &mut App, t: Target, lang: Lang) {
        let ok = ide.lsp_offers(&t.path, |k| {
            k.references_provider.is_some() && k.document_symbol_provider.is_some()
        });
        if !ok {
            return ide.set_status(app, format!("Safe Delete needs {}'s references and symbols (it is not running, or does not offer them).", lang.server()));
        }
        let path = t.path.clone();
        let p2 = path.clone();
        let Some(caret) = ide
            .lsp_position(&path, t.caret)
            .and_then(|v| serde_json::from_value::<lt::Position>(v).ok())
        else {
            return ide.set_status(app, "Safe Delete: the language server is not running.");
        };
        ide.lsp_request_for(
            app,
            &path,
            |c| c.document_symbols(&p2),
            reply(move |f, ide, app, r| {
                let resp = r
                    .ok()
                    .and_then(|v| {
                        serde_json::from_value::<Option<lt::DocumentSymbolResponse>>(v).ok()
                    })
                    .flatten();
                let Some((name, decl, at)) = resp.and_then(|r| symbol_at(r, caret)) else {
                    return ide.set_status(
                        app,
                        "Put the caret on the name of the function, type or item to delete.",
                    );
                };
                f.safe_delete_refs(ide, app, t, name, decl, at);
            }),
        );
    }

    fn safe_delete_refs(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        t: Target,
        name: String,
        decl: lt::Range,
        at: lt::Position,
    ) {
        let path = t.path.clone();
        let p2 = path.clone();
        let cp = CharPos::new(at.line, at.character);
        let e = ide.lsp_encoding_for(&t.path);
        ide.lsp_request_for(app, &path, |c| c.references(&p2, cp, true), reply(move |f, ide, app, r| {
            let refs = r.ok().and_then(|v| LspClient::parse::<req::References>(v).ok()).flatten().unwrap_or_default();
            let uri = crate::lsp::path_to_uri(&t.path);
            match fallback::safe_delete(&t.text, &uri, decl, &refs, e) {
                Err(why) => ide.set_status(app, format!("Safe Delete of {name} refused: {why}.")),
                Ok(SafeDelete::Delete(edit)) => {
                    let plan = Plan::edit(format!("Safe delete {name}"), &t.path, vec![edit]);
                    f.open_preview(ide, app, plan, Kind::Edits, Vec::new(), vec![format!("No other use of {name} was found by the language server (public items may be used outside this project).")]);
                }
                Ok(SafeDelete::Blocked(uses)) => {
                    let places: Vec<(PathBuf, usize, usize)> = uses.iter().filter_map(|l| crate::lsp::uri_to_path(&l.uri).map(|p| (p, l.range.start.line as usize, l.range.start.character as usize))).collect();
                    f.session = Some(Session { title: format!("{name} is still used"), preview: None, kind: Kind::Usages(places), after: Vec::new(), notes: Vec::new() });
                    f.fill_tree(ide, app);
                    ide.show_page(app, PAGE);
                    ide.set_status(app, format!("Safe Delete: {name} is used in {} place(s); not deleted.", uses.len()));
                }
            }
        }));
    }

    // ---- the preview page ------------------------------------------------------------------------------------------

    /// Shows a one-file text replacement in the preview page, as a refactoring would (tests and
    /// scripts): lines and columns are 0-based, `(line, from, to)` is replaced by `text`.
    pub fn preview_replace(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        label: &str,
        path: &Path,
        at: (u32, u32, u32),
        text: &str,
    ) {
        let r = lt::Range::new(lt::Position::new(at.0, at.1), lt::Position::new(at.0, at.2));
        let plan = Plan::edit(
            label,
            path,
            vec![lt::TextEdit {
                range: r,
                new_text: text.to_string(),
            }],
        );
        self.open_preview(ide, app, plan, Kind::Edits, Vec::new(), Vec::new());
    }

    /// Whether the preview page holds a refactoring (its changes not applied or discarded yet).
    pub fn has_preview(&self) -> bool {
        self.session.is_some()
    }

    fn open_preview(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        plan: Plan,
        kind: Kind,
        after: Vec<After>,
        notes: Vec<String>,
    ) {
        self.checked_preview = None;
        let e = enc(ide);
        self.preview_encoding = Some(e);
        let preview = {
            let b = IdeBuffers { ide, app };
            Preview::new(&plan, &b, e)
        };
        let preview = match preview {
            Ok(p) => p,
            Err(err) => {
                return ide.set_status(app, format!("{} cannot be applied: {err}.", plan.label));
            }
        };
        if preview.counts().1 == 0 && preview.ops.is_empty() {
            return ide.set_status(app, format!("{}: nothing to change.", plan.label));
        }
        let title = plan.label.clone();
        // A rename refresh keeps the user's checks where it can: starting over is simpler and predictable.
        self.session = Some(Session {
            title,
            preview: Some(preview),
            kind,
            after,
            notes,
        });
        self.fill_tree(ide, app);
        ide.show_page(app, PAGE);
        let (yes, all) = self
            .session
            .as_ref()
            .and_then(|s| s.preview.as_ref())
            .map(|p| p.counts())
            .unwrap_or((0, 0));
        ide.set_status(app, format!("{}: {yes} of {all} change(s) to review on the Refactor Preview page; Apply when ready.", self.session.as_ref().map(|s| s.title.as_str()).unwrap_or("")));
    }

    fn update_ui(&mut self, app: &mut App) {
        let live = self
            .session
            .as_ref()
            .is_some_and(|s| s.preview.as_ref().is_some_and(|p| p.any_accepted()));
        let has = self.session.is_some();
        let rename = matches!(
            self.session.as_ref().map(|s| &s.kind),
            Some(Kind::Rename { .. })
        );
        if let Some(b) = &self.bar {
            b.set_enabled(app, "apply", live);
            b.set_enabled(app, "all", has);
            b.set_enabled(app, "none", has);
            b.set_enabled(app, "discard", has);
            b.set_enabled(app, "undo", self.last.is_some());
        }
        if let Some(l) = self.name_label {
            app[l].ctl.set_visible(rename);
        }
        if let Some(e) = self.name_edit {
            app[e].ctl.set_visible(rename);
        }
        if let Some(n) = self.note {
            let text = match &self.session {
                None => "  Refactorings show their changes here before anything is edited: Refactor > Refactor This... (Shift+Ctrl+Alt+Z), Shift+Ctrl+Alt+R renames a symbol.".to_string(),
                Some(s) => format!("  {}.  Check or uncheck changes; Apply makes the checked ones one undoable step (Refactor > Undo Last Refactoring).", s.title),
            };
            app[n].set_caption(text);
        }
    }

    fn fill_tree(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(tree) = self.tree else { return };
        let root = ide.project_root.clone();
        self.rows.clear();
        self.nodes.clear();
        let mut nodes = Vec::new();
        let mut rows = Vec::new();
        let mut usages_text: Vec<String> = Vec::new();
        {
            let t = &mut app[tree];
            t.items_mut().clear();
            match self.session.as_ref() {
                None => {}
                Some(Session {
                    kind: Kind::Usages(places),
                    title,
                    ..
                }) => {
                    let head = t.items_mut().add(
                        None,
                        format!(
                            "{title}: {} use(s) found, nothing was deleted",
                            places.len()
                        ),
                    );
                    if let Some(n) = t.items_mut().get_mut(head) {
                        n.expanded = true;
                        n.bold = true;
                        n.data = u64::MAX;
                    }
                    for (i, (p, line, col)) in places.iter().enumerate() {
                        let rel = root
                            .as_deref()
                            .and_then(|r| p.strip_prefix(r).ok())
                            .unwrap_or(p);
                        usages_text.push(format!("{}:{}:{}", rel.display(), line + 1, col + 1));
                        let id = t
                            .items_mut()
                            .add(Some(head), usages_text.last().cloned().unwrap_or_default());
                        if let Some(n) = t.items_mut().get_mut(id) {
                            n.data = i as u64;
                        }
                    }
                }
                Some(s) => {
                    if let Some(p) = &s.preview {
                        rows = p.rows(root.as_deref());
                        let mut last_file: Option<NodeId> = None;
                        for (i, r) in rows.iter().enumerate() {
                            let parent = if r.depth == 1 { last_file } else { None };
                            let id = t.items_mut().add(parent, r.text.clone());
                            if let Some(n) = t.items_mut().get_mut(id) {
                                n.data = i as u64;
                                n.expanded = true;
                                n.bold = r.depth == 0;
                            }
                            if matches!(r.kind, RowKind::File(_)) {
                                last_file = Some(id);
                            }
                            nodes.push(id);
                        }
                    }
                }
            }
        }
        self.rows = rows;
        self.nodes = nodes;
        self.refresh_checks(app);
        if let Some(e) = self.name_edit
            && let Some(Session {
                kind: Kind::Rename { requested, .. },
                ..
            }) = &self.session
            && app[e].text() != requested.as_str()
        {
            self.syncing = true;
            app[e].set_text(requested.clone());
            self.syncing = false;
        }
        self.update_ui(app);
        self.show_detail(app);
    }

    /// The check boxes from the model (a file with some hunks is grayed).
    fn refresh_checks(&mut self, app: &mut App) {
        let (Some(tree), Some(p)) = (
            self.tree,
            self.session.as_ref().and_then(|s| s.preview.as_ref()),
        ) else {
            return;
        };
        let rows = p.rows(None);
        let t = &mut app[tree];
        for (r, id) in rows.iter().zip(self.nodes.iter()) {
            let state = match r.checked {
                Some(true) => CheckBoxState::Checked,
                Some(false) => CheckBoxState::Unchecked,
                None => CheckBoxState::Grayed,
            };
            t.items_mut().set_check_state(*id, state, false);
        }
        self.rows = rows;
    }

    fn node_checked(&mut self, _ide: &mut Ide, app: &mut App, node: NodeId, on: bool) {
        let Some(i) = self.nodes.iter().position(|n| *n == node) else {
            return;
        };
        let kind = self.rows.get(i).map(|r| r.kind);
        if let Some(p) = self.session.as_mut().and_then(|s| s.preview.as_mut()) {
            match kind {
                Some(RowKind::File(f)) => p.set_file(f, on),
                Some(RowKind::Hunk(f, h)) => p.set_hunk(f, h, on),
                Some(RowKind::Op(o)) => p.set_op(o, on),
                None => {}
            }
        }
        self.refresh_checks(app);
        self.update_ui(app);
    }

    fn selected_row(&self, app: &App) -> Option<(usize, u64)> {
        let t = self.tree?;
        let n = app[t].selected()?;
        let data = app[t].items().get(n)?.data;
        Some((
            self.nodes
                .iter()
                .position(|x| *x == n)
                .unwrap_or(usize::MAX),
            data,
        ))
    }

    fn show_detail(&mut self, app: &mut App) {
        let Some(m) = self.detail else { return };
        let text = match (self.selected_row(app), self.session.as_ref()) {
            (
                Some((_, data)),
                Some(Session {
                    kind: Kind::Usages(places),
                    ..
                }),
            ) => places
                .get(data as usize)
                .map(|p| format!("{}:{}", p.0.display(), p.1 + 1))
                .unwrap_or_default(),
            (Some((i, _)), Some(s)) => match (self.rows.get(i).map(|r| r.kind), s.preview.as_ref())
            {
                (Some(RowKind::Hunk(f, h)), Some(p)) => p.diff(f, h),
                (Some(RowKind::File(f)), Some(p)) => p
                    .files
                    .get(f)
                    .map(|x| x.path.display().to_string())
                    .unwrap_or_default(),
                _ => String::new(),
            },
            (None, Some(s)) if !s.notes.is_empty() => s.notes.join("\n"),
            _ => String::new(),
        };
        let notes = self
            .session
            .as_ref()
            .map(|s| s.notes.join("\n"))
            .unwrap_or_default();
        let full = if notes.is_empty() || text.is_empty() {
            format!("{text}{notes}")
        } else {
            format!("{text}\n{notes}")
        };
        app[m].set_text(&full);
    }

    fn open_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((i, data)) = self.selected_row(app) else {
            return;
        };
        let root = ide.project_root.clone();
        let _ = root;
        match self.session.as_ref() {
            Some(Session {
                kind: Kind::Usages(places),
                ..
            }) => {
                if let Some((p, l, c)) = places.get(data as usize).cloned() {
                    ide.open_file(app, &p, Some(TextPos::new(l, c)));
                }
            }
            Some(Session {
                preview: Some(p), ..
            }) => match self.rows.get(i).map(|r| r.kind) {
                Some(RowKind::Hunk(f, h)) => {
                    if let Some((path, line)) = p.files.get(f).map(|x| {
                        (
                            x.path.clone(),
                            x.hunks.get(h).map(|h| h.line as usize).unwrap_or(1),
                        )
                    }) {
                        ide.open_file(app, &path, Some(TextPos::new(line.saturating_sub(1), 0)));
                    }
                }
                Some(RowKind::File(f)) => {
                    if let Some(path) = p.files.get(f).map(|x| x.path.clone()) {
                        ide.open_file(app, &path, None);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    // ---- apply and undo -------------------------------------------------------------------------------------------------

    fn apply(&mut self, ide: &mut Ide, app: &mut App) {
        let e = self.preview_encoding.unwrap_or_else(|| enc(ide));
        let Some(s) = self.session.as_mut() else {
            return ide.set_status(
                app,
                "No refactoring is waiting on the Refactor Preview page.",
            );
        };
        let Some(preview) = s.preview.as_mut() else {
            return ide.set_status(app, "Nothing to apply: the symbol is still used.");
        };
        if self
            .checked_preview
            .as_ref()
            .is_some_and(|guard| !guard.valid(ide, app))
        {
            return ide.set_status(app, "The preview's source editor changed, closed, or became read-only. Discard it and search again.");
        }
        let plan = preview.accepted_plan();
        if plan.changes.is_empty() {
            return ide.set_status(app, "Nothing is checked.");
        }
        let result = {
            let mut b = IdeBuffers { ide, app };
            txn::apply(&plan, &mut b, e)
        };
        match result {
            Err(err) => {
                // The page stays, so the user can look and retry.
                let msg = err.to_string();
                ide.set_status(app, msg.clone());
                if let Some(m) = self.detail {
                    app[m].set_text(&msg);
                }
            }
            Ok(done) => {
                let files = done.files().len();
                let steps = done.steps.len();
                let label = done.label.clone();
                let after = self.session.take().map(|s| s.after).unwrap_or_default();
                self.last = Some(done);
                for a in after {
                    match a {
                        After::Command(cmd) => {
                            ide.run_code_action(app, lt::CodeActionOrCommand::Command(cmd))
                        }
                        After::DidRename(from, to) => {
                            let rename_notified = ide.lsp_offers(&to, |k| {
                                k.workspace
                                    .as_ref()
                                    .and_then(|w| w.file_operations.as_ref())
                                    .and_then(|f| f.did_rename.as_ref())
                                    .is_some()
                            });
                            if rename_notified && let Some(c) = ide.client_for(&to) {
                                let params = lt::RenameFilesParams {
                                    files: vec![lt::FileRename {
                                        old_uri: crate::lsp::path_to_uri(&from)
                                            .as_str()
                                            .to_string(),
                                        new_uri: crate::lsp::path_to_uri(&to).as_str().to_string(),
                                    }],
                                };
                                c.notify::<lt::notification::DidRenameFiles>(params);
                            }
                        }
                    }
                }
                self.fill_tree(ide, app);
                ide.set_status(app, format!("{label}: {steps} step(s), {files} file(s) edited and left unsaved (Shift+Ctrl+S saves all); Refactor > Undo Last Refactoring takes it back."));
            }
        }
    }

    fn undo_last(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(done) = self.last.clone() else {
            return ide.set_status(app, "No refactoring to undo.");
        };
        let result = {
            let mut b = IdeBuffers { ide, app };
            txn::undo(&done, &mut b)
        };
        match result {
            Ok(()) => {
                self.last = None;
                ide.set_status(app, format!("Undid {}.", done.label));
            }
            Err(e) => ide.set_status(app, format!("Cannot undo {}: {e}", done.label)),
        }
        self.update_ui(app);
    }

    // ---- what each language has ----------------------------------------------------------------------------------------

    fn show_support(&mut self, ide: &mut Ide, app: &mut App) {
        let here = ide.active_path(app).and_then(|p| Lang::of_path(&p));
        let mut text = String::new();
        if let Some(l) = here {
            text.push_str(&matrix::lang_text(l));
            text.push('\n');
        }
        text.push_str(&matrix::matrix_text());
        app.message_dlg(
            "Refactoring Support",
            &text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }
}

// ---- small pieces ---------------------------------------------------------------------------------------------------------------

struct CharRangeOf(crate::lsp::CharRange);

impl CharRangeOf {
    fn of(t: &Target) -> CharRangeOf {
        let (s, e) = if t.sel.start == t.sel.end {
            (t.caret, t.caret)
        } else {
            (t.sel.start, t.sel.end)
        };
        CharRangeOf(crate::lsp::CharRange::new(cpos(s), cpos(e)))
    }
}

/// The identifier under (or just before) the caret.
fn word_at(text: &str, caret: TextPos) -> String {
    let at = byte_at(text, caret);
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| word(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|(_, c)| !word(*c))
        .map_or(text.len(), |(i, _)| at + i);
    text[start..end].to_string()
}

/// The innermost symbol whose name holds `pos`: its name, whole range and name start.
fn symbol_at(
    resp: lt::DocumentSymbolResponse,
    pos: lt::Position,
) -> Option<(String, lt::Range, lt::Position)> {
    let has = |r: &lt::Range| {
        (r.start.line, r.start.character) <= (pos.line, pos.character)
            && (pos.line, pos.character) <= (r.end.line, r.end.character)
    };
    match resp {
        lt::DocumentSymbolResponse::Nested(list) => {
            fn walk(
                list: &[lt::DocumentSymbol],
                has: &dyn Fn(&lt::Range) -> bool,
            ) -> Option<(String, lt::Range, lt::Position)> {
                for s in list {
                    if let Some(found) = s.children.as_deref().and_then(|c| walk(c, has)) {
                        return Some(found);
                    }
                    if has(&s.selection_range) {
                        return Some((s.name.clone(), s.range, s.selection_range.start));
                    }
                }
                None
            }
            walk(&list, &has)
        }
        lt::DocumentSymbolResponse::Flat(list) => list
            .into_iter()
            .find(|s| has(&s.location.range))
            .map(|s| (s.name, s.location.range, s.location.range.start)),
    }
}
