//! Quick fixes and source actions: one list for what the language server
//! offers and what the IDE's own code offers.
//!
//! # Where actions come from
//!
//! * The language server's `textDocument/codeAction` (quick fixes,
//!   `refactor.*`, `source.*`).  No server, no server action: nothing is
//!   faked.
//! * **Local providers**: code in the IDE that knows a fix without a server
//!   (a stale crate version in `Cargo.toml`, a missing `craw.toml`
//!   dependency).  A provider implements [`ActionProvider`] and registers
//!   itself once, for example from a feature's `setup`:
//!
//!   ```ignore
//!   ide.register_action_provider(app, Box::new(MyProvider));
//!   ```
//!
//!   [`ActionProvider::actions`] runs on every Quick Fix press and, once the
//!   caret rests (about 400 ms), for the light bulb: keep it cheap (read the
//!   buffer, look in a cache, never block on the network).  It returns
//!   [`LocalAction`]s, each a title and a closure that runs with the IDE.
//!   Local actions come first in the list, then the server's.
//!
//! # Keys
//!
//! Quick Fix is Ctrl+1 (Eclipse) or Alt+Enter (IntelliJ); the key the
//! profile gives it also opens the list from the light bulb.  Exactly one
//! suggestion is applied at once, several open the list
//! ([`Ide::show_quick_fixes`]).
//!
//! # Source actions
//!
//! * Refactor > Fix All Problems runs the server's `source.fixAll` on the
//!   file.
//! * The palette's Source: Organize Imports on Save and Source: Fix All on
//!   Save (per language, off by default) run `source.organizeImports` and `source.fixAll` before a
//!   file is written, then format on save runs.  A server that does not
//!   offer the kind, still loads, or does not answer in time is skipped with
//!   a status message; the file is saved as it is.
//! * Refactor > Extract Constant asks the server for `refactor.extract` and
//!   takes the action that extracts a constant.
//!
//! # Statements
//!
//! The palette's Editor: Complete Current Statement (Ctrl+Shift+Enter in the IntelliJ
//! profile) closes the line's brackets, ends it, and moves on
//! ([`complete`]); Edit > Text Selection > Surround with Statement wraps the
//! selected lines in if, while, for, try, region... ([`surround`]).  Both
//! are the IDE's own text work and exist for the languages with a table row.

use std::path::Path;
use std::time::{Duration, Instant};

use ccl::extra::{CodeEdit, TextPos, TextRange};
use lsp_types as lt;
use lt::request as req;

use super::editor::snippet_language;
use super::*;
use crate::lsp::{CharRange, LspClient};

#[path = "quickfix_complete.rs"]
pub mod complete;
#[path = "quickfix_surround.rs"]
pub mod surround;

pub const FIX_ALL: &str = "Source.FixAll";
pub const COMPLETE: &str = "Editor.CompleteStatement";
pub const SURROUND: &str = "Editor.SurroundStatement";
pub const EXTRACT_CONSTANT: &str = "Refactor.ExtractConstant";
pub const ORGANIZE_ON_SAVE: &str = "Source.OrganizeOnSave";
pub const FIX_ALL_ON_SAVE: &str = "Source.FixAllOnSave";

/// `editor.organize_on_save.<language id>` and `editor.fix_all_on_save.<language id>`: `true` or empty.
const SET_ORGANIZE: &str = "editor.organize_on_save";
const SET_FIX_ALL: &str = "editor.fix_all_on_save";

const KIND_FIX_ALL: &str = "source.fixAll";
const KIND_ORGANIZE: &str = "source.organizeImports";

/// How long a save waits for a server that is still loading its project.
const LOAD_WAIT: Duration = Duration::from_millis(300);
/// How long a save waits for the answer of a code action.
const SAVE_WAIT: Duration = Duration::from_millis(1500);
/// How long the command waits for it.
const COMMAND_WAIT: Duration = Duration::from_secs(3);
/// After a wait that failed, saves go on without waiting for this long.
const LOAD_PAUSE: Duration = Duration::from_secs(5);

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(FIX_ALL, "Fi&x All Problems")
        .menu("&Refactor")
        .group(6),
    CommandSpec::new(EXTRACT_CONSTANT, "Extract &Constant")
        .menu("&Refactor")
        .group(3),
    // Palette only: the Edit menu has no access key left for this and the next two.
    CommandSpec::new(COMPLETE, "Editor: Complete Current Statement"),
    CommandSpec::new(SURROUND, "Surround with Stat&ement...")
        .menu("&Edit/Text Selection")
        .group(113),
    CommandSpec::new(ORGANIZE_ON_SAVE, "Source: Organize Imports on Save").check(),
    CommandSpec::new(FIX_ALL_ON_SAVE, "Source: Fix All on Save").check(),
];

// ---- the provider API ----------------------------------------------------------------------

/// Where the caret is when actions are asked for.
pub struct ActionContext<'a> {
    pub path: &'a Path,
    pub caret: TextPos,
    pub selection: TextRange,
}

type ActionFn = Box<dyn FnOnce(&mut Ide, &mut App)>;

/// One suggestion of a local provider: a title and what it does.
pub struct LocalAction {
    pub title: String,
    /// The one to take when several fit (shown with a star).
    pub preferred: bool,
    run: ActionFn,
}

impl LocalAction {
    pub fn new(title: impl Into<String>, run: impl FnOnce(&mut Ide, &mut App) + 'static) -> Self {
        LocalAction {
            title: title.into(),
            preferred: false,
            run: Box::new(run),
        }
    }

    pub fn preferred(mut self) -> Self {
        self.preferred = true;
        self
    }
}

/// Code of the IDE that offers quick fixes without a language server.
pub trait ActionProvider {
    /// The actions at `ctx`; cheap, never blocking (see the module header).
    fn actions(&self, ide: &Ide, app: &App, ctx: &ActionContext) -> Vec<LocalAction>;
}

enum Choice {
    Local(LocalAction),
    Server(Box<lt::CodeActionOrCommand>),
}

fn server_title(a: &lt::CodeActionOrCommand) -> String {
    match a {
        lt::CodeActionOrCommand::Command(c) => c.title.clone(),
        lt::CodeActionOrCommand::CodeAction(a) => starred(&a.title, a.is_preferred == Some(true)),
    }
}

fn starred(title: &str, preferred: bool) -> String {
    if preferred {
        format!("{title} \u{2605}")
    } else {
        title.to_string()
    }
}

impl Ide {
    /// Adds a local provider of quick fixes; `false` when the IDE has no
    /// quick fix feature (a headless build without it).
    pub fn register_action_provider(&mut self, app: &mut App, p: Box<dyn ActionProvider>) -> bool {
        self.with_feature::<QuickFixFeature, _>(app, |f, _, _| f.providers.push(p))
            .is_some()
    }

    /// The local providers' actions at the active editor's caret.
    pub fn local_actions(&mut self, app: &mut App) -> Vec<LocalAction> {
        let (Some(path), Some(e)) = (self.active_path(app), self.active_editor(app)) else {
            return Vec::new();
        };
        let (caret, selection) = (app[e].caret(), app[e].selection());
        self.with_feature::<QuickFixFeature, _>(app, |f, ide, app| {
            let ctx = ActionContext {
                path: &path,
                caret,
                selection,
            };
            f.providers
                .iter()
                .flat_map(|p| p.actions(ide, app, &ctx))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Whether a local provider has something at the caret (for the light bulb).
    pub fn has_local_actions(&mut self, app: &mut App) -> bool {
        !self.local_actions(app).is_empty()
    }

    /// The suggestions at the caret: the local ones, then the server's.  One
    /// is applied at once, several are listed to pick from.
    pub fn show_quick_fixes(&mut self, app: &mut App, server: Vec<lt::CodeActionOrCommand>) {
        let mut choices: Vec<(String, Choice)> = self
            .local_actions(app)
            .into_iter()
            .map(|a| (starred(&a.title, a.preferred), Choice::Local(a)))
            .chain(
                server
                    .into_iter()
                    .map(|a| (server_title(&a), Choice::Server(Box::new(a)))),
            )
            .collect();
        let picked = match choices.len() {
            0 => return self.set_status(app, "No quick fixes here."),
            1 => 0,
            _ => {
                let titles = choices.iter().map(|c| c.0.clone()).collect();
                let Some(k) = crate::designer::ide::quick_pick_dialog(
                    app,
                    "Quick Fix",
                    "Choose a fix or refactoring",
                    titles,
                    false,
                ) else {
                    return;
                };
                k
            }
        };
        match choices.swap_remove(picked).1 {
            Choice::Local(a) => (a.run)(self, app),
            Choice::Server(a) => self.run_code_action(app, *a),
        }
    }
}

// ---- source actions -------------------------------------------------------------------------

/// What a source action did.
#[derive(Debug, PartialEq, Eq)]
pub enum SourceOutcome {
    Applied,
    /// The server had nothing to change.
    Nothing,
    /// The server is still loading its project.
    Loading,
    /// Why it could not run (no server, no such kind, no answer...).
    Unavailable(String),
}

/// Whether the server offers actions of `kind` (a server that does not list its kinds is asked).
fn offers_kind(caps: &lt::ServerCapabilities, kind: &str) -> bool {
    match &caps.code_action_provider {
        None | Some(lt::CodeActionProviderCapability::Simple(false)) => false,
        Some(lt::CodeActionProviderCapability::Simple(true)) => true,
        Some(lt::CodeActionProviderCapability::Options(o)) => {
            o.code_action_kinds.as_ref().is_none_or(|kinds| {
                kinds
                    .iter()
                    .any(|k| kind == k.as_str() || kind.starts_with(&format!("{}.", k.as_str())))
            })
        }
    }
}

/// The edits of `edit` that fall in `path`; `None` when it also changes another file or creates, renames or deletes one.
fn own_edits(edit: &lt::WorkspaceEdit, path: &Path) -> Option<Vec<lt::TextEdit>> {
    let mine = |uri: &lt::Uri| {
        crate::lsp::uri_to_path(uri)
            .is_some_and(|p| crate::designer::workspace::same_path(&p, path))
    };
    let mut out = Vec::new();
    for (uri, edits) in edit.changes.iter().flatten() {
        match (mine(uri), edits.is_empty()) {
            (true, _) => out.extend(edits.iter().cloned()),
            (false, true) => {}
            (false, false) => return None,
        }
    }
    let docs: Vec<&lt::TextDocumentEdit> = match &edit.document_changes {
        None => Vec::new(),
        Some(lt::DocumentChanges::Edits(v)) => v.iter().collect(),
        Some(lt::DocumentChanges::Operations(ops)) => ops
            .iter()
            .map(|op| match op {
                lt::DocumentChangeOperation::Edit(e) => Some(e),
                lt::DocumentChangeOperation::Op(_) => None,
            })
            .collect::<Option<_>>()?,
    };
    for d in docs {
        if !mine(&d.text_document.uri) {
            if d.edits.is_empty() {
                continue;
            }
            return None;
        }
        out.extend(d.edits.iter().map(|e| match e {
            lt::OneOf::Left(t) => t.clone(),
            lt::OneOf::Right(a) => a.text_edit.clone(),
        }));
    }
    Some(out)
}

impl Ide {
    /// Runs the server's code action of `kind` (`source.fixAll`...) over
    /// the whole file `path` and applies it as one undo step.  Waits up to
    /// `wait` for the answer; used by the commands and by save.
    pub fn run_source_action(
        &mut self,
        app: &mut App,
        path: &Path,
        kind: &str,
        wait: Duration,
    ) -> SourceOutcome {
        use SourceOutcome::*;
        let Some(i) = self.doc_index(path) else {
            return Unavailable("the file is not open".into());
        };
        let Some(caps) = self.lsp_capabilities(path) else {
            return Unavailable("no language server runs for this file".into());
        };
        if !offers_kind(&caps, kind) {
            return Unavailable(format!("the language server does not offer {kind}"));
        }
        if !self.lsp_wait_loaded(app, path, LOAD_WAIT) {
            return Loading;
        }
        let editor = self.docs[i].editor;
        let last = app[editor].line_count().saturating_sub(1);
        let end = app[editor].line_text(last).encode_utf16().count();
        let (before, version) = (app[editor].text(), app[editor].version());
        let params = serde_json::json!({
            "textDocument": "$doc",
            "range": {
                "start": {"line": 0, "character": 0},
                "end": {"line": last, "character": end},
            },
            "context": {"diagnostics": [], "only": [kind]},
        });
        let Some(request) = self.lsp_request(app, path, "textDocument/codeAction", params) else {
            return Unavailable("the language server is not running".into());
        };
        let list = match self.lsp_wait_answer(app, path, &request, wait) {
            Some(Ok(v)) => v,
            Some(Err(e)) => return Unavailable(e),
            None => return Unavailable("the language server did not answer in time".into()),
        };
        let mut action = serde_json::from_value::<Option<Vec<lt::CodeActionOrCommand>>>(list)
            .ok()
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .find_map(|a| match a {
                lt::CodeActionOrCommand::CodeAction(a) if a.disabled.is_none() => Some(a),
                _ => None,
            });
        // A server that computes the edit on demand.
        if let Some(a) = action
            .as_ref()
            .filter(|a| a.edit.is_none() && a.data.is_some())
            && let Ok(params) = serde_json::to_value(a)
            && let Some(r) = self.lsp_request(app, path, "codeAction/resolve", params)
        {
            action = match self.lsp_wait_answer(app, path, &r, wait) {
                Some(Ok(v)) => serde_json::from_value(v).ok(),
                _ => None,
            };
        }
        let Some(edit) = action.and_then(|a| a.edit) else {
            return Nothing;
        };
        if app[editor].version() != version || app[editor].text() != before {
            return Unavailable("the text changed while the server worked".into());
        }
        let Some(edits) = own_edits(&edit, path) else {
            return Unavailable("the action changes other files too".into());
        };
        if edits.is_empty() {
            return Nothing;
        }
        if self.apply_lsp_edits(app, path, &edits) {
            Applied
        } else {
            Unavailable("the edits did not apply".into())
        }
    }

    /// Fix all and organize imports before `docs[i]` is written, for the
    /// languages that turned them on (called from `before_save`).
    pub fn source_actions_before_save(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        for (setting, kind, what) in [
            (SET_FIX_ALL, KIND_FIX_ALL, "Fix all"),
            (SET_ORGANIZE, KIND_ORGANIZE, "Organize imports"),
        ] {
            if !on_save_enabled(self, &path, setting)
                || self
                    .format_wait_failed_until
                    .is_some_and(|t| Instant::now() < t)
            {
                continue;
            }
            match self.run_source_action(app, &path, kind, SAVE_WAIT) {
                SourceOutcome::Applied | SourceOutcome::Nothing => {}
                SourceOutcome::Loading => {
                    self.format_wait_failed_until = Some(Instant::now() + LOAD_PAUSE);
                    self.set_status(
                        app,
                        format!(
                            "{what} on save: the language server is still loading; saved as it was."
                        ),
                    );
                }
                SourceOutcome::Unavailable(why) => {
                    self.set_status(app, format!("{what} on save: {why}; saved as it was."))
                }
            }
        }
    }
}

/// Whether `setting` (`editor.fix_all_on_save`...) is on for the language of `path`.
pub fn on_save_enabled(ide: &Ide, path: &Path, setting: &str) -> bool {
    ide.feature_setting(&format!("{setting}.{}", snippet_language(path))) == Some("true")
}

// ---- the feature ----------------------------------------------------------------------------

#[derive(Default)]
pub struct QuickFixFeature {
    providers: Vec<Box<dyn ActionProvider>>,
}

/// One indent level of the file: a tab when its lines start with one, else the editor's tab width.
fn indent_unit(app: &App, editor: Handle<CodeEdit>) -> String {
    let e = &app[editor];
    let tabs = (0..e.line_count().min(300)).any(|l| e.line_text(l).starts_with('\t'));
    if tabs {
        "\t".into()
    } else {
        " ".repeat(e.tab_width().max(1))
    }
}

impl QuickFixFeature {
    fn toggle_on_save(&mut self, ide: &mut Ide, app: &mut App, setting: &str, what: &str) {
        let Some(path) = ide.active_path(app) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let lang = snippet_language(&path);
        let on = !on_save_enabled(ide, &path, setting);
        ide.set_feature_setting(
            app,
            &format!("{setting}.{lang}"),
            if on { "true" } else { "" },
        );
        self.update_checks(ide, app);
        let server = ide.lsp_capabilities(&path).is_some();
        let note = if on && !server {
            " (no running language server serves these files yet)"
        } else {
            ""
        };
        ide.set_status(
            app,
            format!(
                "{what} on save for {lang} files {}{note}.",
                if on { "on" } else { "off" }
            ),
        );
    }

    fn update_checks(&self, ide: &mut Ide, app: &mut App) {
        let path = ide.active_path(app);
        for (id, setting) in [
            (ORGANIZE_ON_SAVE, SET_ORGANIZE),
            (FIX_ALL_ON_SAVE, SET_FIX_ALL),
        ] {
            let on = path
                .as_ref()
                .is_some_and(|p| on_save_enabled(ide, p, setting));
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
    }

    fn fix_all(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let msg = match ide.run_source_action(app, &path, KIND_FIX_ALL, COMMAND_WAIT) {
            SourceOutcome::Applied => {
                "Fixed what the language server can fix (Ctrl+Z undoes it).".into()
            }
            SourceOutcome::Nothing => "Fix all: nothing to fix.".to_string(),
            SourceOutcome::Loading => "Fix all: the language server is still loading.".into(),
            SourceOutcome::Unavailable(why) if why.contains("does not offer") => {
                format!("Fix all: {why}. Quick Fix (Ctrl+1) on a problem fixes one at a time.")
            }
            SourceOutcome::Unavailable(why) => format!("Fix all: {why}."),
        };
        ide.set_status(app, msg);
    }

    fn extract_constant(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(e), Some(path)) = (ide.active_editor(app), ide.active_path(app)) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let sel = app[e].selection();
        if sel.start == sel.end {
            return ide.set_status(app, "Select the expression to extract first.");
        }
        let range = CharRange::new(
            super::super::lsp::cp(sel.start),
            super::super::lsp::cp(sel.end),
        );
        let p = path.clone();
        let reply: super::super::lsp::LspReply = Box::new(move |ide, app, r| {
            let actions = r
                .ok()
                .and_then(|v| LspClient::parse::<req::CodeActionRequest>(v).ok())
                .flatten()
                .unwrap_or_default();
            let found = actions.into_iter().find(|a| {
                let title = match a {
                    lt::CodeActionOrCommand::Command(c) => &c.title,
                    lt::CodeActionOrCommand::CodeAction(a) => &a.title,
                };
                title.to_lowercase().contains("constant")
            });
            match found {
                Some(a) => ide.run_code_action(app, a),
                None => ide.set_status(
                    app,
                    "The language server offers no constant extraction for this selection.",
                ),
            }
        });
        let sent = ide.lsp_request_for(
            app,
            &p,
            |c| c.code_actions_of_kind(&path, range, vec![lt::CodeActionKind::REFACTOR_EXTRACT]),
            reply,
        );
        if !sent {
            ide.set_status(
                app,
                "Extract constant needs a running language server for this file.",
            );
        }
    }

    fn complete_statement(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(e), Some(path)) = (ide.active_editor(app), ide.active_path(app)) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let caret = app[e].caret();
        let line = app[e].line_text(caret.line);
        let unit = indent_unit(app, e);
        let Some(done) = complete::complete(&line, &snippet_language(&path), &unit) else {
            return ide.set_status(app, "Nothing to complete on this line.");
        };
        let whole = TextRange::new(
            TextPos::new(caret.line, 0),
            TextPos::new(caret.line, line.chars().count()),
        );
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
            ed.apply_edits_keeping_view(app, &[(whole, done.lines.join("\n"))]);
            ed.goto(TextPos::new(caret.line + done.caret.0, done.caret.1));
        });
        app.set_focus(e.id());
    }

    fn surround_statement(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(e), Some(path)) = (ide.active_editor(app), ide.active_path(app)) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let lang = snippet_language(&path);
        let templates = surround::templates(&lang);
        // The brackets, quotes and tags of the editor's own Surround With are the last entry.
        let mut labels: Vec<String> = templates.iter().map(|t| t.label.to_string()).collect();
        labels.push("Brackets, quotes or a tag...".into());
        let Some(k) = crate::designer::ide::quick_pick_dialog(
            app,
            "Surround with Statement",
            "Type to filter",
            labels,
            false,
        ) else {
            return;
        };
        let Some(template) = templates.get(k) else {
            return ide.execute(app, IdeCommand::Ext(ExtCommand("Editor.SurroundWith")));
        };
        let sel = app[e].selection();
        // Whole lines: a selection that ends at a line's start leaves that line out.
        let first = sel.start.line;
        let last = if sel.end.col == 0 && sel.end.line > first {
            sel.end.line - 1
        } else {
            sel.end.line
        };
        let lines: Vec<String> = (first..=last).map(|l| app[e].line_text(l)).collect();
        let unit = indent_unit(app, e);
        let done = surround::surround(template, &lines, &unit);
        let whole = TextRange::new(
            TextPos::new(first, 0),
            TextPos::new(last, lines.last().map_or(0, |l| l.chars().count())),
        );
        app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
            ed.apply_edits_keeping_view(app, &[(whole, done.lines.join("\n"))]);
            if let Some((line, from, to)) = done.select {
                ed.set_selections(&[(
                    TextPos::new(first + line, from),
                    TextPos::new(first + line, to),
                )]);
            }
        });
        app.set_focus(e.id());
    }
}

impl IdeFeature for QuickFixFeature {
    fn id(&self) -> &'static str {
        "quickfix"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.update_checks(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            FIX_ALL => self.fix_all(ide, app),
            EXTRACT_CONSTANT => self.extract_constant(ide, app),
            COMPLETE => self.complete_statement(ide, app),
            SURROUND => self.surround_statement(ide, app),
            ORGANIZE_ON_SAVE => self.toggle_on_save(ide, app, SET_ORGANIZE, "Organize imports"),
            FIX_ALL_ON_SAVE => self.toggle_on_save(ide, app, SET_FIX_ALL, "Fix all"),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if matches!(
            ev,
            IdeEvent::ActiveFileChanged(_) | IdeEvent::SettingsChanged
        ) {
            self.update_checks(ide, app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(json: serde_json::Value) -> lt::ServerCapabilities {
        serde_json::from_value(serde_json::json!({ "codeActionProvider": json })).unwrap()
    }

    #[test]
    fn a_server_that_lists_its_kinds_is_asked_only_for_those() {
        let listed = caps(serde_json::json!({"codeActionKinds": ["quickfix", "source"]}));
        assert!(offers_kind(&listed, "source.fixAll"));
        assert!(offers_kind(&listed, "source"));
        assert!(!offers_kind(&listed, "refactor.extract"));
        assert!(offers_kind(&caps(serde_json::json!(true)), "source.fixAll"));
        assert!(!offers_kind(
            &caps(serde_json::json!(false)),
            "source.fixAll"
        ));
        assert!(offers_kind(&caps(serde_json::json!({})), "source.fixAll"));
        assert!(!offers_kind(
            &lt::ServerCapabilities::default(),
            "source.fixAll"
        ));
    }

    #[test]
    fn only_edits_inside_the_file_are_taken() {
        let me = std::env::temp_dir().join("qf-own-edits").join("a.rs");
        let other = std::env::temp_dir().join("qf-own-edits").join("b.rs");
        let edit = |p: &Path, text: &str| {
            let range = lt::Range::new(lt::Position::new(0, 0), lt::Position::new(0, 0));
            (
                crate::lsp::path_to_uri(p),
                vec![lt::TextEdit {
                    range,
                    new_text: text.into(),
                }],
            )
        };
        let one = lt::WorkspaceEdit {
            changes: Some([edit(&me, "x")].into_iter().collect()),
            ..Default::default()
        };
        assert_eq!(own_edits(&one, &me).unwrap().len(), 1);
        let two = lt::WorkspaceEdit {
            changes: Some([edit(&me, "x"), edit(&other, "y")].into_iter().collect()),
            ..Default::default()
        };
        assert!(own_edits(&two, &me).is_none());
    }
}
