//! The session state: what a request in flight was for, the session itself, its companion server and the Problems rows.

use super::*;

/// What a request in flight was for.
pub enum Pending {
    /// `generation` tells the answers to the latest request (the main
    /// server's and the companion's join) from older ones.
    Completion {
        path: PathBuf,
        anchor: TextPos,
        generation: u64,
    },
    /// `html/autoInsert` after a character typed at `pos`.
    /// `quote`: the attribute value's quotes (completion follows).
    AutoInsert {
        path: PathBuf,
        version: u64,
        pos: TextPos,
        quote: bool,
    },
    LinkedEditing {
        path: PathBuf,
        version: u64,
    },
    /// Ctrl+Click: the document's links, else the definition at `pos`.
    Links {
        origin: RequestOrigin,
        toggle: bool,
    },
    Colors {
        path: PathBuf,
        version: u64,
    },
    /// Expand selection from `from`.
    SelectionRange {
        path: PathBuf,
        version: u64,
        from: TextRange,
    },
    Resolve {
        path: PathBuf,
        tag: usize,
    },
    Hover {
        origin: RequestOrigin,
    },
    Signature {
        origin: RequestOrigin,
    },
    /// Go to definition; `toggle` (F12) shows the form when there is none.
    Definition {
        origin: RequestOrigin,
        toggle: bool,
    },
    Implementation,
    References {
        word: String,
    },
    Highlights {
        path: PathBuf,
        version: u64,
    },
    /// The quick fixes at the caret, for the light bulb in the gutter.
    LightBulb {
        path: PathBuf,
        line: usize,
        version: u64,
    },
    Semantic {
        path: PathBuf,
        version: u64,
    },
    Inlay {
        path: PathBuf,
        version: u64,
    },
    Folding {
        path: PathBuf,
    },
    /// Pull diagnostics (`textDocument/diagnostic`).
    /// `version`: the text the server had when it was asked.
    PulledDiagnostics {
        path: PathBuf,
        version: Option<i32>,
    },
    Format {
        path: PathBuf,
        version: u64,
    },
    /// `textDocument/onTypeFormatting` after a typed character: applied quietly, and only to the text it was asked about.
    FormatTyped {
        path: PathBuf,
        version: u64,
    },
    PrepareRename {
        path: PathBuf,
        pos: TextPos,
        word: String,
    },
    /// The versions of the open documents when it was asked (LSPDBG-07).
    Rename {
        versions: Vec<(PathBuf, u64)>,
    },
    CodeActions,
    ResolveAction {
        versions: Vec<(PathBuf, u64)>,
    },
    DocumentSymbols {
        path: PathBuf,
    },
    WorkspaceSymbols,
    /// For the UML views (`uml_ui`).
    Uml(super::super::uml_ui::UmlRequest),
    /// A feature's request: its answer (or the server's error) goes to
    /// the closure ([`Ide::lsp_request_for`]).
    Reply(LspReply),
    Other,
}

/// Where a feature's request answer goes: the result, or the server's
/// error message.
pub type LspReply = Box<dyn FnOnce(&mut Ide, &mut App, Result<serde_json::Value, String>)>;

/// One diagnostic of the project (the Problems pane's rows).
#[derive(Clone, Debug)]
pub struct Problem {
    pub path: PathBuf,
    pub pos: TextPos,
    /// 0 error, 1 warning, 2 information, 3 hint.
    pub rank: u8,
    pub message: String,
    pub code: Option<String>,
    pub source: String,
    /// The server's diagnostic (for its quick fixes); `None`: a build message.
    pub(in super::super) lsp: Option<lt::Diagnostic>,
    /// What the editor shows for a checker's finding (its span and rustc's secondary spans), so that
    /// the squiggle and the borrow explainer also work without the language server's report.
    pub detail: Option<ccl::extra::EditorDiagnostic>,
}

/// A language's server for the project folder, when one runs.
/// The files a workspace edit changes, with how many places in each.
pub fn edit_counts(edit: &lt::WorkspaceEdit) -> Vec<(PathBuf, usize)> {
    let mut out: Vec<(PathBuf, usize)> = Vec::new();
    let mut add = |p: PathBuf, n: usize| match out.iter_mut().find(|(q, _)| *q == p) {
        Some(e) => e.1 += n,
        None => out.push((p, n)),
    };
    if let Some(changes) = &edit.changes {
        for (uri, edits) in changes {
            if let Some(p) = crate::lsp::uri_to_path(uri) {
                add(p, edits.len());
            }
        }
    }
    let mut doc = |e: &lt::TextDocumentEdit| {
        if let Some(p) = crate::lsp::uri_to_path(&e.text_document.uri) {
            add(p, e.edits.len());
        }
    };
    match &edit.document_changes {
        Some(lt::DocumentChanges::Edits(edits)) => edits.iter().for_each(&mut doc),
        Some(lt::DocumentChanges::Operations(ops)) => {
            for op in ops {
                if let lt::DocumentChangeOperation::Edit(e) = op {
                    doc(e);
                }
            }
        }
        None => {}
    }
    out
}

/// What to ask before a rename that changes more than one file: the files and the places in each.
/// `None` for a rename inside one file.
pub fn rename_preview_text(edit: &lt::WorkspaceEdit) -> Option<String> {
    let files = edit_counts(edit);
    if files.len() < 2 {
        return None;
    }
    let total: usize = files.iter().map(|f| f.1).sum();
    let mut text = format!(
        "This rename changes {total} place(s) in {} files:\n\n",
        files.len()
    );
    for (p, n) in files.iter().take(12) {
        text.push_str(&format!(
            "    {}: {n}\n",
            p.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
    }
    if files.len() > 12 {
        text.push_str(&format!("    ... and {} more files\n", files.len() - 12));
    }
    text.push_str("\nThe files open unsaved so every change can be undone. Apply the rename?");
    Some(text)
}

/// The decorations layer of the quick-fix light bulb.
pub(in super::super) const BULB_LAYER: &str = "lightbulb";

/// A feature's request: the request number is only unique per server
/// session, so the session's status bar panel goes with it (LSPDBG-06).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureRequest {
    pub panel: usize,
    pub id: RequestId,
}

/// How many unclaimed answers a session keeps (the oldest go first).
pub(super) const MAX_FEATURE_ANSWERS: usize = 256;

pub struct LspState {
    pub client: Option<LspClient>,
    /// The language it serves ([`Language::id`]).
    pub lang: &'static str,
    /// The status bar panel it reports in, counted from the first panel
    /// after the features' ([`Ide::lsp_panel_base`]).
    pub(super) panel: usize,
    /// The folder its server was started for.
    pub(super) root: Option<PathBuf>,
    /// The workspace root the session belongs to (set when it is made for a file of one, or for the project):
    /// sessions are told apart by language AND root in a window with several roots.
    pub(super) home: Option<PathBuf>,
    /// Starting its server was tried (a missing one is reported once).
    pub tried: bool,
    pub(super) root_preparation: Option<Arc<super::session_startup::RootPreparation>>,
    /// A poll is already queued on the UI thread.
    pub(super) poll_queued: Arc<AtomicBool>,
    pub(super) pending: HashMap<RequestId, Pending>,
    /// The diagnostics of every file the server reported, as it sent them.
    pub(super) diagnostics: Vec<(PathBuf, Vec<lt::Diagnostic>)>,
    /// The files whose diagnostics the server publishes: its pulled answers for them are not used.  rust-analyzer
    /// offers both, and its answers leave out `cargo check`'s errors.
    pub(super) published: Vec<PathBuf>,
    /// What the project analysis (`cargo check`) found, by file, as the editor shows it.
    pub(super) checker_findings: Vec<(PathBuf, ccl::extra::EditorDiagnostic)>,
    /// The editor position of each diagnostic's start, converted once when the diagnostics
    /// arrive (the Problems list reads it; LSPDBG-09).  Same file keys and order as `diagnostics`.
    pub(super) diag_starts: std::collections::HashMap<PathBuf, Vec<TextPos>>,
    /// The server's diagnostics are known to be wrong for now and are dropped ([`Ide::hold_lsp_diagnostics`]).
    pub(super) hold_diagnostics: bool,
    /// The completion items last shown (entry tags index them).
    pub(super) completion_items: Vec<lt::CompletionItem>,
    /// Documents whose colors, hints and highlights are due again.
    pub(super) refresh_due: Vec<(PathBuf, Instant)>,
    /// Documents that were scrolled: the hints of the new lines are due.
    pub(super) viewport_due: Vec<(PathBuf, Instant)>,
    /// The documents, and their text versions, whose colors and diagnostics were asked for since anything was
    /// edited or saved: scrolling asks only for hints.
    pub(super) decorated: Vec<(PathBuf, u64)>,
    /// Documents edited but not yet sent to the server, with when they must be.
    pub(super) edit_due: Vec<(PathBuf, Instant)>,
    pub(super) highlight_due: Option<(PathBuf, Instant)>,
    /// The caret rested on `line` of a file: ask for the quick fixes at it (the light bulb).
    pub(super) bulb_due: Option<(PathBuf, usize, Instant)>,
    /// The file and line the light bulb shows on.
    pub(super) bulb_shown: Option<(PathBuf, usize)>,
    /// What the status bar panel says (starting, ready, indexing, no answer...), see [`crate::lsp::StatusView`].
    pub(super) view: crate::lsp::StatusView,
    /// The text the panel shows now (it is set again only when it changes).
    pub(super) shown: String,
    /// When the server crashed lately (it is restarted a few times).
    pub(super) crashes: Vec<Instant>,
    /// Counts the Problems updates (features notice changes by it).
    pub(in super::super) problems_gen: u64,
    /// Answers to features' requests, until taken ([`Ide::take_lsp_answer`]).
    pub(super) feature_answers: Vec<(RequestId, Result<serde_json::Value, String>)>,
    /// The second server of its files (Emmet's), when one runs.
    pub(super) companion: Option<Companion>,
    /// When it crashed lately.
    pub(super) companion_crashes: Vec<Instant>,
    /// The latest completion request and the answers to it so far.
    pub(super) completion_generation: u64,
    pub(super) completion_parts: CompletionParts,
    /// zls answers an empty list while it still reads the standard library and the build
    /// configuration after it starts: the latest request (editor, place, typed character) and the
    /// times it was asked again for that, as `retrying` says it is one of them.
    pub(super) completion_again: Option<(ComponentId, TextPos, Option<char>)>,
    pub(super) completion_attempts: u32,
    pub(super) completion_retrying: bool,
    /// Expand selection: the selections it grew from (Shrink Selection
    /// goes back), and the one it made last.
    pub(super) expand_stack: Vec<TextRange>,
    pub(super) expanded: Option<(PathBuf, TextRange)>,
}

/// A second server of a session's files whose completions join the main
/// server's (Emmet beside the HTML and CSS servers).
pub struct Companion {
    pub(super) client: LspClient,
    pub(super) name: &'static str,
    pub(super) poll_queued: Arc<AtomicBool>,
    /// Completion requests in flight: file, anchor and generation.
    pub(super) pending: HashMap<RequestId, (PathBuf, TextPos, u64)>,
}

/// The answers to one completion request: each server's entries and
/// whether its list is incomplete (`None`: not answered yet).
#[derive(Default)]
pub(super) struct CompletionParts {
    pub(super) main: Option<(Vec<CompletionEntry>, bool)>,
    pub(super) companion: Option<(Vec<CompletionEntry>, bool)>,
}

/// The project's session before a project is open: Rust's.
impl Default for LspState {
    fn default() -> Self {
        LspState::new("rust", 0)
    }
}

/// The client's wake-up, called from its reader thread when messages wait: polls the session of
/// `lang` on the UI thread.  The client sends no further wake-up until it has been polled, so a
/// poll skipped because the IDE is busy (a modal dialog of its own is up: the wizard that made the
/// project, say) is tried again shortly; otherwise the news that the server is ready could wait
/// for the next idle tick, and the panel would say "starting" until something else polled.
pub fn poll_waker(
    sender: ccl::AppSender,
    me: ComponentId,
    panel: usize,
    queued: Arc<AtomicBool>,
) -> Box<dyn Fn() + Send + Sync> {
    Box::new(move || {
        if !queued.swap(true, Ordering::AcqRel) {
            queue_poll(sender.clone(), me, panel, queued.clone(), 0);
        }
    })
}

pub fn queue_poll(
    sender: ccl::AppSender,
    me: ComponentId,
    panel: usize,
    queued: Arc<AtomicBool>,
    tries: u32,
) {
    let again = sender.clone();
    sender.queue(move |app| {
        if app
            .with_taken_as::<Ide, _>(me, |app, ide| ide.poll_session_panel(app, panel))
            .is_none()
        {
            if tries >= 600 {
                queued.store(false, Ordering::Release);
                return;
            }
            // Busy: look again in 50 ms (not at once: a modal loop would spin on it).
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                queue_poll(again, me, panel, queued, tries + 1);
            });
        }
    });
}

/// The workspace root session `s` belongs to (`None` in a window with one root).
pub fn home_of(ws: &crate::designer::roots::Workspace, s: &LspState) -> Option<PathBuf> {
    if !ws.is_multi() {
        return None;
    }
    s.home.clone().or_else(|| {
        s.root
            .as_deref()
            .and_then(|r| ws.root_of(r))
            .map(|i| ws.roots[i].path.clone())
    })
}

/// Whether `s` is the session of language `lang` for root `home` (`None`: any root: one root, or a file in no root).
pub fn session_matches(
    ws: &crate::designer::roots::Workspace,
    s: &LspState,
    lang: &str,
    home: &Option<PathBuf>,
) -> bool {
    s.lang == lang
        && match home {
            None => true,
            Some(h) => home_of(ws, s).is_some_and(|o| workspace::same_path(&o, h)),
        }
}

impl LspState {
    /// Whether the server published diagnostics of `path` (see [`LspState::published`]).
    pub(super) fn publishes(&self, path: &Path) -> bool {
        self.published.iter().any(|p| workspace::same_path(p, path))
    }

    /// Withdraws the requests still waiting that `superseded` picks: newer ones replace them.
    pub(super) fn cancel_pending(&mut self, superseded: impl Fn(&Pending) -> bool) {
        let Some(c) = self.client.as_mut() else {
            return;
        };
        self.pending.retain(|id, p| {
            let drop = superseded(p);
            if drop {
                c.cancel(*id);
            }
            !drop
        });
    }

    pub(super) fn new(lang: &'static str, panel: usize) -> Self {
        LspState {
            client: None,
            lang,
            panel,
            root: None,
            home: None,
            tried: false,
            root_preparation: None,
            poll_queued: Arc::default(),
            pending: HashMap::new(),
            diagnostics: Vec::new(),
            published: Vec::new(),
            checker_findings: Vec::new(),
            diag_starts: Default::default(),
            hold_diagnostics: false,
            completion_items: Vec::new(),
            refresh_due: Vec::new(),
            viewport_due: Vec::new(),
            decorated: Vec::new(),
            edit_due: Vec::new(),
            highlight_due: None,
            bulb_due: None,
            bulb_shown: None,
            view: crate::lsp::StatusView::default(),
            shown: String::new(),
            crashes: Vec::new(),
            feature_answers: Vec::new(),
            problems_gen: 0,
            companion: None,
            companion_crashes: Vec::new(),
            completion_generation: 0,
            completion_parts: CompletionParts::default(),
            completion_again: None,
            completion_attempts: 0,
            completion_retrying: false,
            expand_stack: Vec::new(),
            expanded: None,
        }
    }

    /// Stops the server; the callbacks of the requests it never answered
    /// come back so the caller can tell their requesters (LSPDBG-23, see
    /// `Ide::fail_replies`).
    pub fn shutdown(&mut self) -> Vec<LspReply> {
        self.root_preparation = None;
        if let Some(mut c) = self.client.take() {
            c.shutdown();
        }
        if let Some(mut c) = self.companion.take() {
            c.client.shutdown();
        }
        self.take_replies()
    }

    /// The reply callbacks of the requests still waiting (the rest are dropped).
    fn take_replies(&mut self) -> Vec<LspReply> {
        self.pending
            .drain()
            .filter_map(|(_, p)| match p {
                Pending::Reply(f) => Some(f),
                _ => None,
            })
            .collect()
    }

    /// Stops the server at once, with the cargo and proc-macro processes it started.
    pub fn abort(&mut self) -> Vec<LspReply> {
        self.root_preparation = None;
        if let Some(mut c) = self.client.take() {
            c.abort();
        }
        if let Some(mut c) = self.companion.take() {
            c.client.abort();
        }
        self.take_replies()
    }

    pub fn is_running(&self) -> bool {
        self.client.as_ref().is_some_and(|c| c.is_running())
    }

    /// The language it serves.
    pub(super) fn language(&self) -> &'static dyn Language {
        langs::by_id(self.lang).unwrap_or_else(langs::rust)
    }

    /// Its server's name (`rust-analyzer`).
    pub(super) fn server_name(&self) -> &'static str {
        self.language()
            .server()
            .map_or("the language server", |s| s.name())
    }
}
