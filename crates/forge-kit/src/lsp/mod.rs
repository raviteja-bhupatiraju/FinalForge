//! A language-server client for the IDE's code editors (rust-analyzer,
//! the Python servers, and whichever server a [`crate::lang::Language`]
//! names, configured by its [`ServerSettings`]).
//!
//! The client is UI-agnostic and thread based: a reader thread decodes
//! server messages, a writer thread drains an outgoing channel (so the UI
//! never blocks on the pipe), and a third thread keeps a tail of the
//! server's stderr. All protocol state lives in [`LspClient`] and is advanced
//! by [`LspClient::poll`] on the caller's thread; the `notify` callback
//! tells the UI when there is something to poll.
//!
//! Protocol types come straight from `lsp-types`; message types from
//! `lsp-server`, read with size limits by `framing`. This module adds
//! process management, request/response pairing, answers to server
//! requests, document-sync bookkeeping and conversion between the editor's
//! char columns and the negotiated position encoding.

mod framing;
mod status;
mod text;
mod uri;

#[cfg(test)]
mod tests;

pub use status::{NO_ANSWER_AFTER, StatusView, Stopped};
pub use text::{CharPos, CharRange, DecodedToken, DecodedTokens, Encoding};
pub(crate) use uri::path_key;
pub use uri::{path_to_uri, same_path, uri_to_path};

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use framing::read_message;
use lsp_server::{Message, Notification, Request, Response, ResponseError};
use lsp_types::notification::Notification as _;
use lsp_types::request::Request as _;
use lsp_types::{
    Diagnostic, MessageType, PartialResultParams, Position, Range, SemanticTokens,
    SemanticTokensServerCapabilities, ServerCapabilities, TextDocumentIdentifier,
    TextDocumentPositionParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextDocumentSyncSaveOptions, Uri, WorkDoneProgressParams, notification as notif,
    request as req,
};
use serde_json::{Value, json};
use text::{DocText, SentChange};

/// Identifies a request this client sent; echoed in [`LspEvent::Response`].
pub type RequestId = i32;

/// JSON-RPC error code rust-analyzer uses when a request was computed
/// against state that changed meanwhile; re-issue the request.
pub const CONTENT_MODIFIED: i32 = -32801;
/// JSON-RPC error code for a request canceled by the client or server.
pub const REQUEST_CANCELLED: i32 = -32800;

/// Lines of server stderr kept for [`LspEvent::Exited`] reports.
const STDERR_TAIL_LINES: usize = 40;

/// Something that happened on the server side, returned by [`LspClient::poll`].
#[derive(Debug)]
pub enum LspEvent {
    /// `initialize` succeeded and `initialized` was sent; capabilities are
    /// available and queued document syncs/requests have been flushed.
    Ready,
    /// The answer to a request sent with [`LspClient::request`] or one of
    /// the wrappers; decode `result` with [`LspClient::parse`].
    Response {
        /// The id returned when the request was sent.
        id: RequestId,
        /// The LSP method, e.g. `textDocument/hover`.
        method: String,
        /// The raw result, or the server's error (see [`CONTENT_MODIFIED`]).
        result: Result<Value, ResponseError>,
    },
    /// `textDocument/publishDiagnostics`; ranges are still in the LSP
    /// encoding, convert them with [`LspClient::from_lsp_range`].
    Diagnostics {
        /// The file the diagnostics belong to.
        path: PathBuf,
        /// The document version they were computed for, if the server says.
        version: Option<i32>,
        /// The full replacement set of diagnostics for `path`.
        diagnostics: Vec<Diagnostic>,
    },
    /// `$/progress` work-done progress (indexing, cargo check, ...).
    Progress {
        /// The progress token, stringified.
        token: String,
        /// The title given when the progress began.
        title: Option<String>,
        /// The latest message.
        message: Option<String>,
        /// Percentage, when the server reports one.
        percentage: Option<u32>,
        /// True on the `end` notification.
        done: bool,
    },
    /// rust-analyzer's `experimental/serverStatus`. `quiescent` means it
    /// finished loading the workspace and has no pending background work.
    Status {
        /// `"ok"`, `"warning"` or `"error"`.
        health: String,
        /// No pending loading/indexing work.
        quiescent: bool,
        /// Human-readable explanation of a non-ok health.
        message: Option<String>,
    },
    /// `window/showMessage`, `window/showMessageRequest` (answered with
    /// null), or an error/warning `window/logMessage`.
    Message {
        /// Severity.
        typ: MessageType,
        /// The message text.
        text: String,
    },
    /// `workspace/applyEdit`: the UI applies the edit and answers with
    /// [`LspClient::reply`] (`ApplyWorkspaceEditResponse`).
    ApplyEdit {
        /// The server's request id to reply to.
        id: lsp_server::RequestId,
        /// The edit to apply.
        params: lsp_types::ApplyWorkspaceEditParams,
    },
    /// A server `*/refresh` request (already answered), e.g.
    /// `workspace/semanticTokens/refresh` or `workspace/inlayHint/refresh`:
    /// re-request that data for the visible documents.
    Refresh {
        /// The refresh method the server sent.
        method: String,
    },
    /// The server exited or closed the connection; the text has the reason
    /// and the tail of its stderr.
    Exited(String),
}

/// A document the server knows about.
struct OpenDoc {
    uri: Uri,
    /// The path as the client was given it: events about the document name it that way (a server may spell it otherwise).
    path: PathBuf,
    version: i32,
    language_id: String,
    text: DocText,
    /// The changes that led to `version`, the last one at the end: diagnostics of an older text move through them.
    changes: VecDeque<SentChange>,
    /// The version of the diagnostics published last.
    diagnosed: i32,
}

/// How many changes of a document are kept.
const KEPT_CHANGES: usize = 64;

/// What the reader thread hands to [`LspClient::poll`].
enum Incoming {
    Msg(Message),
    Closed(String),
}

/// Texts of unopened files read for position conversion, keyed by path
/// key and validated by modification time.
/// The text is `None` for a file that could not be read (not read again
/// until it changes); the last number says how old the entry is.
type DiskCache = HashMap<String, (Option<SystemTime>, Option<Arc<DocText>>, u64)>;

/// How many unopened files the position cache keeps.
const DISK_CACHE_FILES: usize = 512;

/// A connection to a language server. See the module docs.
pub struct LspClient {
    out: Option<mpsc::Sender<Message>>,
    incoming: mpsc::Receiver<Incoming>,
    poll_pending: Arc<AtomicBool>,
    child: Option<Child>,
    /// The server's process tree (LSPDBG-17): ending it ends what the server started too.
    tree: Option<crate::workflow::process_tree::ProcessTree>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    /// The first panic message the server printed (`thread '...' panicked
    /// at ...` and the message after it), which says why it stopped.
    panic: Arc<Mutex<Option<String>>>,
    /// Where the server's whole stderr is written.
    log_path: Option<PathBuf>,
    root: PathBuf,
    settings: ServerSettings,
    next_id: RequestId,
    init_id: RequestId,
    shutdown_id: Option<RequestId>,
    /// Requests in flight: id -> method.
    pending: HashMap<RequestId, String>,
    /// Canceled requests whose responses are dropped.
    cancelled: HashSet<RequestId>,
    /// Requests and notifications sent before initialization.
    queued: Vec<Message>,
    /// Events produced locally (e.g. failures of requests to a dead server).
    local_events: Vec<LspEvent>,
    ready: bool,
    running: bool,
    exited_reported: bool,
    caps: Option<ServerCapabilities>,
    /// The names of the server's semantic tokens.
    legend: Arc<lsp_types::SemanticTokensLegend>,
    encoding: Encoding,
    docs: HashMap<String, OpenDoc>,
    disk_cache: Mutex<DiskCache>,
    /// Files read for the cache (tests count them).
    #[cfg(test)]
    disk_reads: std::sync::atomic::AtomicUsize,
    progress_titles: HashMap<String, String>,
}

impl LspClient {
    /// Spawns the server process (without a console window on Windows),
    /// connects to its stdio and sends `initialize` for the workspace at
    /// `root`. `notify` is called from a background thread whenever new
    /// events are waiting, so the UI can schedule [`poll`](Self::poll).
    pub fn start(
        command: &Path,
        args: &[&str],
        root: &Path,
        settings: ServerSettings,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<LspClient> {
        LspClient::start_bridged(command, args, root, settings, notify, None)
    }

    /// [`start`](Self::start) for a server on another machine (`command`
    /// is `ssh`, `wsl.exe` or `docker` with the server's command line):
    /// `bridge` rewrites the paths and URIs of every message between the
    /// IDE's folder `root` and the server's.
    pub fn start_bridged(
        command: &Path,
        args: &[&str],
        root: &Path,
        settings: ServerSettings,
        notify: Box<dyn Fn() + Send + Sync>,
        bridge: Option<Arc<crate::remote::bridge::Mapper>>,
    ) -> std::io::Result<LspClient> {
        use crate::remote::bridge::{Dir, RewriteReader, RewriteWriter};
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if bridge.is_none() {
            cmd.current_dir(root);
        }
        for (key, value) in program_env(command) {
            cmd.env(key, value);
        }
        crate::workflow::hide_console(&mut cmd);
        crate::workflow::process_tree::prepare(&mut cmd);
        let mut child = cmd.spawn()?;
        let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (reader, writer): (Box<dyn BufRead + Send>, Box<dyn Write + Send>) = match bridge {
            Some(m) => (
                Box::new(RewriteReader::new(
                    BufReader::new(stdout),
                    m.clone(),
                    Dir::ToLocal,
                )),
                Box::new(RewriteWriter::new(
                    std::io::BufWriter::new(stdin),
                    m,
                    Dir::ToRemote,
                )),
            ),
            None => (
                Box::new(BufReader::new(stdout)),
                Box::new(std::io::BufWriter::new(stdin)),
            ),
        };
        let mut client = LspClient::with_streams(reader, writer, root, settings, notify);
        // Owned by the client at once: if anything below fails, dropping
        // the client still stops the server.
        client.child = Some(child);
        client.tree = Some(tree);
        let tail = client.stderr_tail.clone();
        let panic = client.panic.clone();
        // The whole stderr goes to a log file, so a crash can be read in
        // full (and sent along with a bug report).
        let log_path = log_file_path(command, args);
        // `create_new`: never an existing file, never through a planted link.
        let mut log = log_path.as_ref().and_then(|p| {
            let _ = std::fs::create_dir_all(p.parent()?);
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(p)
                .ok()
        });
        client.log_path = log_path;
        let mut logged = 0usize;
        std::thread::Builder::new()
            .name("lsp-stderr".into())
            .spawn(move || {
                // Lines of the panic message still to collect.
                let mut panic_lines = 0;
                for line in crate::workflow::lossy_lines(stderr) {
                    if let Some(f) = log.as_mut() {
                        use std::io::Write as _;
                        // A server that floods stderr must not fill the disk; the pipe is
                        // still drained and the tail kept.
                        logged += line.len() + 1;
                        if logged > MAX_LOG_BYTES {
                            let _ = writeln!(f, "log truncated at 16 MiB");
                            log = None;
                        } else {
                            let _ = writeln!(f, "{line}");
                        }
                    }
                    {
                        let mut p = panic
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if p.is_none() && line.contains("panicked at") {
                            *p = Some(line.clone());
                            panic_lines = 3;
                        } else if panic_lines > 0 {
                            // The message follows the location; a backtrace or
                            // `note:` ends it.
                            if line.starts_with("stack backtrace")
                                || line.starts_with("note:")
                                || line.trim_start().starts_with("0:")
                            {
                                panic_lines = 0;
                            } else if let Some(text) = p.as_mut() {
                                text.push('\n');
                                text.push_str(&line);
                                panic_lines -= 1;
                            }
                        }
                    }
                    let mut t = tail
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if t.len() == STDERR_TAIL_LINES {
                        t.pop_front();
                    }
                    t.push_back(line);
                }
            })?;
        Ok(client)
    }

    /// Like [`start`](Self::start) but over arbitrary streams: `reader`
    /// yields the server's output, `writer` is its input. Used by tests with
    /// an in-process fake server.
    pub fn with_streams(
        reader: Box<dyn BufRead + Send>,
        writer: Box<dyn Write + Send>,
        root: &Path,
        settings: ServerSettings,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> LspClient {
        let (out_tx, out_rx) = mpsc::channel::<Message>();
        let (in_tx, in_rx) = mpsc::channel::<Incoming>();
        let poll_pending = Arc::new(AtomicBool::new(false));

        std::thread::Builder::new()
            .name("lsp-writer".into())
            .spawn(move || {
                let mut writer = writer;
                for msg in out_rx {
                    if msg.write(&mut writer).and_then(|_| writer.flush()).is_err() {
                        break;
                    }
                }
                // Dropping `writer` closes the server's stdin.
            })
            .expect("spawn lsp writer");

        let flag = poll_pending.clone();
        std::thread::Builder::new()
            .name("lsp-reader".into())
            .spawn(move || {
                let mut reader = reader;
                let signal = |item: Incoming| {
                    let ok = in_tx.send(item).is_ok();
                    // Coalesce wake-ups: only notify when the UI has drained.
                    if ok && !flag.swap(true, Ordering::AcqRel) {
                        notify();
                    }
                    ok
                };
                loop {
                    match read_message(&mut reader) {
                        Ok(Some(msg)) => {
                            if !signal(Incoming::Msg(msg)) {
                                return;
                            }
                        }
                        Ok(None) => {
                            signal(Incoming::Closed("the server closed its output".into()));
                            return;
                        }
                        // A body that is not valid JSON-RPC was fully consumed; skip it.
                        Err(e)
                            if e.kind() == std::io::ErrorKind::InvalidData
                                && e.to_string().contains("payload") => {}
                        Err(e) => {
                            signal(Incoming::Closed(format!(
                                "reading from the server failed: {e}"
                            )));
                            return;
                        }
                    }
                }
            })
            .expect("spawn lsp reader");

        let mut client = LspClient {
            out: Some(out_tx),
            incoming: in_rx,
            poll_pending,
            child: None,
            tree: None,
            stderr_tail: Arc::new(Mutex::new(VecDeque::new())),
            panic: Arc::new(Mutex::new(None)),
            log_path: None,
            root: uri::normalize_path(root),
            settings,
            next_id: 1,
            init_id: 0,
            shutdown_id: None,
            pending: HashMap::new(),
            cancelled: HashSet::new(),
            queued: Vec::new(),
            local_events: Vec::new(),
            ready: false,
            running: true,
            exited_reported: false,
            caps: None,
            legend: Arc::default(),
            encoding: Encoding::Utf16,
            docs: HashMap::new(),
            disk_cache: Mutex::new(HashMap::new()),
            #[cfg(test)]
            disk_reads: std::sync::atomic::AtomicUsize::new(0),
            progress_titles: HashMap::new(),
        };
        let params = client.initialize_params();
        client.init_id = client.alloc_id();
        client.send_now(
            Request::new(
                client.init_id.into(),
                req::Initialize::METHOD.into(),
                params,
            )
            .into(),
        );
        client
    }

    fn alloc_id(&mut self) -> RequestId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// The `initialize` parameters: rich client capabilities plus
    /// rust-analyzer settings that work out of the box.
    fn initialize_params(&self) -> lsp_types::InitializeParams {
        serde_json::from_value(self.initialize_json()).expect("initialize params match lsp-types")
    }

    fn initialize_json(&self) -> Value {
        let root_uri = path_to_uri(&self.root);
        let name = self
            .root
            .file_name()
            .map_or_else(|| "root".into(), |n| n.to_string_lossy().into_owned());
        let symbol_kinds: Vec<u32> = (1..=26).collect();
        let completion_kinds: Vec<u32> = (1..=25).collect();
        json!({
            "processId": std::process::id(),
            "clientInfo": { "name": "Final Forge", "version": env!("CARGO_PKG_VERSION") },
            "rootPath": uri::normalize_path(&self.root).to_string_lossy(),
            "rootUri": root_uri.as_str(),
            "workspaceFolders": [{ "uri": root_uri.as_str(), "name": name }],
            "initializationOptions": self.settings.initialization_options,
            "capabilities": {
                // UTF-32 first: then positions are char columns and need no conversion.
                "general": { "positionEncodings": ["utf-32", "utf-16"] },
                "window": {
                    "workDoneProgress": true,
                    "showMessage": { "messageActionItem": { "additionalPropertiesSupport": false } },
                },
                "workspace": {
                    "applyEdit": true,
                    "workspaceEdit": {
                        "documentChanges": true,
                        "resourceOperations": ["create", "rename", "delete"],
                        "failureHandling": "abort",
                        "normalizesLineEndings": true,
                    },
                    "configuration": true,
                    "workspaceFolders": true,
                    "fileOperations": { "willRename": true, "didRename": true },
                    "didChangeConfiguration": { "dynamicRegistration": false },
                    "symbol": { "symbolKind": { "valueSet": symbol_kinds } },
                    "semanticTokens": { "refreshSupport": true },
                    "inlayHint": { "refreshSupport": true },
                },
                "textDocument": {
                    "synchronization": { "didSave": true, "willSave": false, "willSaveWaitUntil": false },
                    "completion": {
                        "completionItem": {
                            "snippetSupport": true,
                            "commitCharactersSupport": true,
                            "documentationFormat": ["markdown", "plaintext"],
                            "deprecatedSupport": true,
                            "preselectSupport": true,
                            "tagSupport": { "valueSet": [1] },
                            "insertReplaceSupport": true,
                            "resolveSupport": { "properties": ["documentation", "detail", "additionalTextEdits"] },
                            "insertTextModeSupport": { "valueSet": [1, 2] },
                            "labelDetailsSupport": true,
                        },
                        "completionItemKind": { "valueSet": completion_kinds },
                        "contextSupport": true,
                    },
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "signatureHelp": {
                        "signatureInformation": {
                            "documentationFormat": ["markdown", "plaintext"],
                            "parameterInformation": { "labelOffsetSupport": true },
                            "activeParameterSupport": true,
                        },
                        "contextSupport": true,
                    },
                    "declaration": { "linkSupport": true },
                    "definition": { "linkSupport": true },
                    "typeDefinition": { "linkSupport": true },
                    "implementation": { "linkSupport": true },
                    "references": {},
                    "documentHighlight": {},
                    "documentSymbol": {
                        "symbolKind": { "valueSet": symbol_kinds },
                        "hierarchicalDocumentSymbolSupport": true,
                        "tagSupport": { "valueSet": [1] },
                    },
                    "formatting": {},
                    "rangeFormatting": {},
                    "rename": { "prepareSupport": true },
                    "codeAction": {
                        "codeActionLiteralSupport": {
                            "codeActionKind": {
                                "valueSet": [
                                    "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
                                    "refactor.rewrite", "source", "source.organizeImports",
                                ],
                            },
                        },
                        "isPreferredSupport": true,
                        "disabledSupport": true,
                        "dataSupport": true,
                        "resolveSupport": { "properties": ["edit"] },
                    },
                    // No resolveSupport: hints arrive complete, no second round trip.
                    "inlayHint": {},
                    "semanticTokens": {
                        "requests": { "range": true, "full": { "delta": false } },
                        "tokenTypes": [
                            "namespace", "type", "class", "enum", "interface", "struct", "typeParameter",
                            "parameter", "variable", "property", "enumMember", "event", "function", "method",
                            "macro", "keyword", "modifier", "comment", "string", "number", "regexp", "operator",
                            "decorator",
                        ],
                        "tokenModifiers": [
                            "declaration", "definition", "readonly", "static", "deprecated", "abstract", "async",
                            "modification", "documentation", "defaultLibrary",
                        ],
                        "formats": ["relative"],
                        "overlappingTokenSupport": false,
                        "multilineTokenSupport": false,
                    },
                    // The editor folds whole lines.
                    "foldingRange": { "lineFoldingOnly": true, "foldingRangeKind": { "valueSet": ["comment", "imports", "region"] } },
                    "selectionRange": {},
                    // HTML: tag names edited together, Ctrl+Click on links,
                    // color swatches (CSS too).
                    "linkedEditingRange": {},
                    "documentLink": { "tooltipSupport": true },
                    "colorProvider": {},
                    "publishDiagnostics": {
                        "relatedInformation": true,
                        "tagSupport": { "valueSet": [1, 2] },
                        "versionSupport": true,
                        "codeDescriptionSupport": true,
                        "dataSupport": true,
                    },
                },
                // The commands code lens may carry (rust-analyzer offers Run
                // and the reference counts only to clients that take them).
                "experimental": {
                    "serverStatusNotification": true,
                    "commands": { "commands": ["rust-analyzer.runSingle", "rust-analyzer.showReferences", "rust-analyzer.gotoLocation"] },
                },
            },
        })
    }

    // ----- state ---------------------------------------------------------

    /// True once `initialize` succeeded and `initialized` was sent.
    /// The settings `workspace/configuration` is answered from ([`ServerSettings::configuration`]).
    pub fn configuration(&self) -> &Value {
        &self.settings.configuration
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// True until the server exits, the connection drops or
    /// [`shutdown`](Self::shutdown) is called.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// The server's capabilities, once ready.
    pub fn capabilities(&self) -> Option<&ServerCapabilities> {
        self.caps.as_ref()
    }

    /// The negotiated position encoding (UTF-16 until ready).
    pub fn position_encoding(&self) -> Encoding {
        self.encoding
    }

    /// The last lines the server wrote to stderr.
    pub fn stderr_tail(&self) -> String {
        self.stderr_tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The workspace root given to [`start`](Self::start).
    pub fn root(&self) -> &Path {
        &self.root
    }

    // ----- sending ---------------------------------------------------------

    fn send_now(&mut self, msg: Message) {
        if let Some(out) = &self.out {
            let _ = out.send(msg);
        }
    }

    /// Sends now when initialized, otherwise queues until `initialized`.
    fn send(&mut self, msg: Message) {
        if self.ready {
            self.send_now(msg);
        } else {
            self.queued.push(msg);
        }
    }

    fn send_notification(&mut self, method: &str, params: impl serde::Serialize) {
        self.send(Notification::new(method.into(), params).into());
    }

    /// Sends a typed request, e.g.
    /// `client.request::<lsp_types::request::HoverRequest>(params)`.
    /// The answer arrives as [`LspEvent::Response`] with the returned id.
    pub fn request<R: req::Request>(&mut self, params: R::Params) -> RequestId {
        self.request_raw(
            R::METHOD,
            serde_json::to_value(params).unwrap_or(Value::Null),
        )
    }

    /// Sends an untyped request (for server extensions like
    /// `rust-analyzer/expandMacro`).
    pub fn request_raw(&mut self, method: &str, params: Value) -> RequestId {
        let id = self.alloc_id();
        if !self.running {
            self.local_events.push(LspEvent::Response {
                id,
                method: method.into(),
                result: Err(ResponseError {
                    code: -32803,
                    message: "the language server is not running".into(),
                    data: None,
                }),
            });
            return id;
        }
        self.pending.insert(id, method.into());
        self.send(Request::new(id.into(), method.into(), params).into());
        id
    }

    /// Sends a typed notification.
    pub fn notify<N: notif::Notification>(&mut self, params: N::Params) {
        self.send_notification(N::METHOD, params);
    }

    /// Cancels a request (`$/cancelRequest`); its response will be dropped.
    pub fn cancel(&mut self, id: RequestId) {
        if self.pending.remove(&id).is_none() {
            return;
        }
        let lsp_id: lsp_server::RequestId = id.into();
        let before = self.queued.len();
        self.queued
            .retain(|m| !matches!(m, Message::Request(r) if r.id == lsp_id));
        if self.queued.len() == before {
            self.cancelled.insert(id);
            self.send_notification(
                notif::Cancel::METHOD,
                lsp_types::CancelParams {
                    id: lsp_types::NumberOrString::Number(id),
                },
            );
        }
    }

    /// Answers a server request surfaced as an event (e.g.
    /// [`LspEvent::ApplyEdit`], with an `ApplyWorkspaceEditResponse`).
    pub fn reply(&mut self, id: lsp_server::RequestId, result: Value) {
        self.send_now(
            Response {
                id,
                response_result: Ok(result),
            }
            .into(),
        );
    }

    /// Decodes a [`LspEvent::Response`] result into the request's result type:
    /// `LspClient::parse::<HoverRequest>(value)`.
    pub fn parse<R: req::Request>(value: Value) -> Result<R::Result, serde_json::Error> {
        serde_json::from_value(value)
    }

    // ----- receiving -------------------------------------------------------

    /// Processes everything the server sent since the last call, answering
    /// protocol-level server requests internally, and returns the events
    /// for the UI. Never blocks.
    pub fn poll(&mut self) -> Vec<LspEvent> {
        self.poll_pending.store(false, Ordering::Release);
        let mut events = std::mem::take(&mut self.local_events);
        while let Ok(item) = self.incoming.try_recv() {
            self.handle(item, &mut events);
        }
        events
    }

    fn handle(&mut self, item: Incoming, events: &mut Vec<LspEvent>) {
        match item {
            Incoming::Msg(Message::Response(r)) => self.handle_response(r, events),
            Incoming::Msg(Message::Request(r)) => self.handle_server_request(r, events),
            Incoming::Msg(Message::Notification(n)) => self.handle_notification(n, events),
            Incoming::Closed(reason) => self.handle_closed(reason, events),
        }
    }

    fn handle_response(&mut self, r: Response, events: &mut Vec<LspEvent>) {
        let Some(id) = serde_json::to_value(&r.id)
            .ok()
            .and_then(|v| v.as_i64())
            .and_then(|v| i32::try_from(v).ok())
        else {
            return;
        };
        if id == self.init_id && !self.ready {
            match r.response_result {
                Ok(v) => match serde_json::from_value::<lsp_types::InitializeResult>(v) {
                    Ok(init) => self.on_initialized(init, events),
                    Err(e) => self.fail(format!("invalid initialize response: {e}"), events),
                },
                Err(e) => self.fail(format!("initialize failed: {}", e.message), events),
            }
            return;
        }
        if Some(id) == self.shutdown_id || self.cancelled.remove(&id) {
            return;
        }
        if let Some(method) = self.pending.remove(&id) {
            events.push(LspEvent::Response {
                id,
                method,
                result: r.response_result,
            });
        }
    }

    fn on_initialized(&mut self, init: lsp_types::InitializeResult, events: &mut Vec<LspEvent>) {
        self.encoding = Encoding::from_kind(init.capabilities.position_encoding.as_ref());
        self.legend = match &init.capabilities.semantic_tokens_provider {
            Some(SemanticTokensServerCapabilities::SemanticTokensOptions(o)) => {
                Arc::new(o.legend.clone())
            }
            Some(SemanticTokensServerCapabilities::SemanticTokensRegistrationOptions(o)) => {
                Arc::new(o.semantic_tokens_options.legend.clone())
            }
            None => Arc::default(),
        };
        self.caps = Some(init.capabilities);
        self.send_now(
            Notification::new(
                notif::Initialized::METHOD.into(),
                lsp_types::InitializedParams {},
            )
            .into(),
        );
        self.ready = true;
        // Documents opened before initialization: open them with their current text.
        let opens: Vec<_> = self
            .docs
            .values()
            .map(|d| lsp_types::DidOpenTextDocumentParams {
                text_document: lsp_types::TextDocumentItem::new(
                    d.uri.clone(),
                    d.language_id.clone(),
                    d.version,
                    d.text.text.clone(),
                ),
            })
            .collect();
        for p in opens {
            self.send_notification(notif::DidOpenTextDocument::METHOD, p);
        }
        for msg in std::mem::take(&mut self.queued) {
            self.send_now(msg);
        }
        events.push(LspEvent::Ready);
    }

    /// Initialization failed: report and stop the server.
    fn fail(&mut self, reason: String, events: &mut Vec<LspEvent>) {
        self.kill();
        self.report_exit(reason, events);
    }

    fn handle_server_request(&mut self, r: Request, events: &mut Vec<LspEvent>) {
        let result = match r.method.as_str() {
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability" => Value::Null,
            "workspace/configuration" => {
                let items = serde_json::from_value::<lsp_types::ConfigurationParams>(r.params)
                    .map(|p| p.items)
                    .unwrap_or_default();
                Value::Array(
                    items
                        .iter()
                        .map(|i| self.config_section(i.section.as_deref()))
                        .collect(),
                )
            }
            "workspace/workspaceFolders" => {
                let name = self
                    .root
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                json!([{ "uri": path_to_uri(&self.root).as_str(), "name": name }])
            }
            "window/showMessageRequest" => {
                if let Ok(p) =
                    serde_json::from_value::<lsp_types::ShowMessageRequestParams>(r.params)
                {
                    events.push(LspEvent::Message {
                        typ: p.typ,
                        text: p.message,
                    });
                }
                Value::Null
            }
            "workspace/applyEdit" => {
                match serde_json::from_value(r.params) {
                    Ok(params) => events.push(LspEvent::ApplyEdit { id: r.id, params }),
                    Err(e) => self.send_now(Response::new_err(r.id, -32602, e.to_string()).into()),
                }
                return;
            }
            m if m.starts_with("workspace/") && m.ends_with("/refresh") => {
                events.push(LspEvent::Refresh { method: m.into() });
                Value::Null
            }
            _ => {
                self.send_now(
                    Response::new_err(r.id, -32601, format!("unhandled method {}", r.method))
                        .into(),
                );
                return;
            }
        };
        self.send_now(
            Response {
                id: r.id,
                response_result: Ok(result),
            }
            .into(),
        );
    }

    /// The value of a `workspace/configuration` section: the server's
    /// settings live under its section (`rust-analyzer.cargo`).
    fn config_section(&self, section: Option<&str>) -> Value {
        let Some(section) = section else {
            return Value::Null;
        };
        // `rust-analyzer` or `rust-analyzer.cargo`, not `rust-analyzer-x`;
        // with no section of its own, the whole name in `configuration`.
        let rest = if self.settings.section.is_empty() {
            Some(section)
        } else {
            section
                .strip_prefix(self.settings.section.as_str())
                .filter(|r| r.is_empty() || r.starts_with('.'))
        };
        let Some(rest) = rest else { return Value::Null };
        let mut v = &self.settings.configuration;
        for part in rest.split('.').filter(|p| !p.is_empty()) {
            match v.get(part) {
                Some(x) => v = x,
                None => return Value::Null,
            }
        }
        v.clone()
    }

    fn handle_notification(&mut self, n: Notification, events: &mut Vec<LspEvent>) {
        match n.method.as_str() {
            notif::PublishDiagnostics::METHOD => {
                if let Ok(p) =
                    serde_json::from_value::<lsp_types::PublishDiagnosticsParams>(n.params)
                    && let Some(path) = uri_to_path(&p.uri)
                {
                    // The document's own spelling, when it is open (the server sends the one on disk).
                    let path = self
                        .docs
                        .get(&uri::path_key(&path))
                        .map_or(path, |d| d.path.clone());
                    events.push(LspEvent::Diagnostics {
                        path,
                        version: p.version,
                        diagnostics: p.diagnostics,
                    });
                }
            }
            notif::Progress::METHOD => {
                let Ok(p) = serde_json::from_value::<lsp_types::ProgressParams>(n.params) else {
                    return;
                };
                let token = match p.token {
                    lsp_types::NumberOrString::Number(n) => n.to_string(),
                    lsp_types::NumberOrString::String(s) => s,
                };
                let lsp_types::ProgressParamsValue::WorkDone(w) = p.value;
                let (message, percentage, done) = match w {
                    lsp_types::WorkDoneProgress::Begin(b) => {
                        self.progress_titles.insert(token.clone(), b.title);
                        (b.message, b.percentage, false)
                    }
                    lsp_types::WorkDoneProgress::Report(r) => (r.message, r.percentage, false),
                    lsp_types::WorkDoneProgress::End(e) => (e.message, None, true),
                };
                let title = if done {
                    self.progress_titles.remove(&token)
                } else {
                    self.progress_titles.get(&token).cloned()
                };
                events.push(LspEvent::Progress {
                    token,
                    title,
                    message,
                    percentage,
                    done,
                });
            }
            "experimental/serverStatus" => {
                let p = n.params;
                events.push(LspEvent::Status {
                    health: p
                        .get("health")
                        .and_then(Value::as_str)
                        .unwrap_or("ok")
                        .into(),
                    quiescent: p.get("quiescent").and_then(Value::as_bool).unwrap_or(false),
                    message: p.get("message").and_then(Value::as_str).map(Into::into),
                });
            }
            notif::ShowMessage::METHOD => {
                if let Ok(p) = serde_json::from_value::<lsp_types::ShowMessageParams>(n.params) {
                    events.push(LspEvent::Message {
                        typ: p.typ,
                        text: p.message,
                    });
                }
            }
            notif::LogMessage::METHOD => {
                if let Ok(p) = serde_json::from_value::<lsp_types::LogMessageParams>(n.params)
                    && (p.typ == MessageType::ERROR || p.typ == MessageType::WARNING)
                {
                    events.push(LspEvent::Message {
                        typ: p.typ,
                        text: p.message,
                    });
                }
            }
            _ => {}
        }
    }

    fn handle_closed(&mut self, reason: String, events: &mut Vec<LspEvent>) {
        let mut reason = reason;
        // The exit status, if the process has already finished (no waiting
        // on the UI thread; the process is reaped by `shutdown` or drop).
        if let Some(child) = &mut self.child
            && let Ok(Some(status)) = child.try_wait()
        {
            reason = format!("{reason} ({status})");
        }
        self.report_exit(reason, events);
    }

    fn report_exit(&mut self, reason: String, events: &mut Vec<LspEvent>) {
        self.running = false;
        self.ready = false;
        self.out = None;
        if self.exited_reported {
            return;
        }
        self.exited_reported = true;
        self.cancelled.clear();
        // Requests still in flight will never be answered.
        let mut pending: Vec<_> = self.pending.drain().collect();
        pending.sort();
        for (id, method) in pending {
            events.push(LspEvent::Response {
                id,
                method,
                result: Err(ResponseError {
                    code: -32803,
                    message: "the language server exited".into(),
                    data: None,
                }),
            });
        }
        // The panic message says why; the log has everything else.
        let mut text = reason;
        match self
            .panic
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            Some(p) => text.push_str(&format!("\n{p}")),
            None => {
                let tail = self.stderr_tail();
                let last: Vec<&str> = tail
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if !last.is_empty() {
                    text.push_str(&format!("\n{}", last.join("\n")));
                }
            }
        }
        if let Some(p) = &self.log_path {
            text.push_str(&format!("\nFull server log: {}", p.display()));
        }
        events.push(LspEvent::Exited(text));
    }

    // ----- shutdown ---------------------------------------------------------

    /// Sends `shutdown` and `exit` and returns at once: a background thread
    /// waits for the answer and the process, and kills it if it is still
    /// alive after a few seconds. Also done on drop. At app exit call
    /// [`reap_servers`] so no server outlives the IDE.
    pub fn shutdown(&mut self) {
        if !self.running {
            self.kill();
            return;
        }
        let id = if self.ready {
            Some(self.alloc_id())
        } else {
            None
        };
        if let Some(id) = id {
            self.shutdown_id = Some(id);
            self.send_now(Request::new(id.into(), req::Shutdown::METHOD.into(), ()).into());
        }
        let out = self.out.take(); // the thread's copy closes stdin once dropped
        let (_, empty) = mpsc::channel();
        let incoming = std::mem::replace(&mut self.incoming, empty);
        self.running = false;
        self.ready = false;
        self.exited_reported = true;
        let child = Arc::new(Mutex::new(self.child.take().map(|c| (c, self.tree.take()))));
        EXITING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(child.clone());
        let _ = std::thread::Builder::new()
            .name("lsp-shutdown".into())
            .spawn(move || {
                if let Some(id) = id {
                    // Wait for the shutdown answer (other messages are no longer of interest).
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                        match incoming.recv_timeout(left) {
                            Ok(Incoming::Msg(Message::Response(r))) if r.id == id.into() => break,
                            Ok(Incoming::Closed(_)) | Err(_) => break,
                            Ok(_) => {}
                        }
                    }
                }
                if let Some(out) = out {
                    let _ = out.send(Notification::new(notif::Exit::METHOD.into(), ()).into());
                }
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    let running = child
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .as_mut()
                        .is_some_and(|(c, _)| matches!(c.try_wait(), Ok(None)));
                    if !running {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                kill_child(
                    child
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take(),
                );
                EXITING
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retain(|c| !Arc::ptr_eq(c, &child));
            });
    }

    /// Stops the server now, without the shutdown handshake, and its child processes with it.
    pub fn abort(&mut self) {
        self.kill();
    }

    fn kill(&mut self) {
        self.out = None;
        // Off the UI thread (LSPDBG-17): ending a tree can take hundreds of milliseconds.
        let server = self.child.take().map(|c| (c, self.tree.take()));
        if server.is_none() {
            // Already shut down: the tree of an exited server may still hold children.
            if let Some(tree) = self.tree.take() {
                tree.kill();
            }
            return;
        }
        let server = Arc::new(Mutex::new(server));
        EXITING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(server.clone());
        let _ = std::thread::Builder::new()
            .name("lsp-kill".into())
            .spawn(move || {
                let taken = server
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                kill_child(taken);
                EXITING
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retain(|c| !Arc::ptr_eq(c, &server));
            });
    }

    // ----- document sync ------------------------------------------------------

    fn sync_kind(&self) -> TextDocumentSyncKind {
        match self
            .caps
            .as_ref()
            .and_then(|c| c.text_document_sync.as_ref())
        {
            Some(TextDocumentSyncCapability::Kind(k)) => *k,
            Some(TextDocumentSyncCapability::Options(o)) => {
                o.change.unwrap_or(TextDocumentSyncKind::NONE)
            }
            None => TextDocumentSyncKind::FULL,
        }
    }

    /// `textDocument/didOpen`. Opening an already open document acts as
    /// [`did_change`](Self::did_change). Before initialization the document
    /// is recorded and opened right after `initialized`.
    pub fn did_open(&mut self, path: &Path, language_id: &str, text: &str) {
        let key = uri::path_key(path);
        if self.docs.contains_key(&key) {
            self.did_change(path, text);
            return;
        }
        let doc = OpenDoc {
            uri: path_to_uri(path),
            path: path.to_path_buf(),
            version: 1,
            language_id: language_id.into(),
            text: DocText::new(text),
            changes: VecDeque::new(),
            diagnosed: 0,
        };
        if self.ready {
            let item = lsp_types::TextDocumentItem::new(
                doc.uri.clone(),
                doc.language_id.clone(),
                doc.version,
                text.into(),
            );
            self.send_notification(
                notif::DidOpenTextDocument::METHOD,
                lsp_types::DidOpenTextDocumentParams {
                    text_document: item,
                },
            );
        }
        self.docs.insert(key, doc);
    }

    /// `textDocument/didChange` with the document's full new text. The
    /// client bumps the version and, when the server accepts incremental
    /// sync, sends only the changed region.
    pub fn did_change(&mut self, path: &Path, text: &str) {
        let key = uri::path_key(path);
        let incremental = self.sync_kind() == TextDocumentSyncKind::INCREMENTAL;
        let (ready, enc) = (self.ready, self.encoding);
        let Some(doc) = self.docs.get_mut(&key) else {
            return;
        };
        let Some(region) = text::diff(&doc.text.text, text) else {
            return;
        };
        let (start, old_end, new_end) = region;
        doc.version += 1;
        let change = if incremental {
            let range = Range::new(
                doc.text.to_lsp(doc.text.pos_of_byte(start), enc),
                doc.text.to_lsp(doc.text.pos_of_byte(old_end), enc),
            );
            lsp_types::TextDocumentContentChangeEvent {
                range: Some(range),
                range_length: None,
                text: text[start..new_end].into(),
            }
        } else {
            lsp_types::TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.into(),
            }
        };
        let new = DocText::new(text);
        if incremental {
            if doc.changes.len() == KEPT_CHANGES {
                doc.changes.pop_front();
            }
            doc.changes
                .push_back(SentChange::new(&doc.text, &new, region, enc));
        } else {
            doc.changes.clear();
        }
        doc.text = new;
        let params = lsp_types::DidChangeTextDocumentParams {
            text_document: lsp_types::VersionedTextDocumentIdentifier::new(
                doc.uri.clone(),
                doc.version,
            ),
            content_changes: vec![change],
        };
        // Before initialization only the bookkeeping changes; didOpen sends the latest text.
        if ready {
            self.send_notification(notif::DidChangeTextDocument::METHOD, params);
        }
    }

    /// `textDocument/didSave` (syncing `text` first if it differs). Saving
    /// triggers rust-analyzer's `cargo check` diagnostics.
    pub fn did_save(&mut self, path: &Path, text: &str) {
        self.did_change(path, text);
        let include = match self
            .caps
            .as_ref()
            .and_then(|c| c.text_document_sync.as_ref())
        {
            Some(TextDocumentSyncCapability::Options(o)) => {
                matches!(&o.save, Some(TextDocumentSyncSaveOptions::SaveOptions(s)) if s.include_text == Some(true))
            }
            _ => false,
        };
        if !self.ready {
            return;
        }
        let params = lsp_types::DidSaveTextDocumentParams {
            text_document: self.text_document(path),
            text: include.then(|| text.to_string()),
        };
        self.send_notification(notif::DidSaveTextDocument::METHOD, params);
    }

    /// `workspace/didChangeWatchedFiles`: files another program created,
    /// changed or deleted (VS Code saving beside the IDE).  Files open
    /// here are synced with `didChange` instead and are left out.
    pub fn did_change_watched_files(&mut self, changes: &[(PathBuf, lsp_types::FileChangeType)]) {
        let changes: Vec<lsp_types::FileEvent> = changes
            .iter()
            .filter(|(p, _)| !self.docs.contains_key(&uri::path_key(p)))
            .map(|(p, t)| lsp_types::FileEvent::new(path_to_uri(p), *t))
            .collect();
        if !self.ready || changes.is_empty() {
            return;
        }
        self.send_notification(
            notif::DidChangeWatchedFiles::METHOD,
            lsp_types::DidChangeWatchedFilesParams { changes },
        );
    }

    /// `textDocument/didClose`.
    pub fn did_close(&mut self, path: &Path) {
        if let Some(doc) = self.docs.remove(&uri::path_key(path))
            && self.ready
        {
            let params = lsp_types::DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier::new(doc.uri),
            };
            self.send_notification(notif::DidCloseTextDocument::METHOD, params);
        }
    }

    /// True if `path` was opened with [`did_open`](Self::did_open).
    pub fn is_open(&self, path: &Path) -> bool {
        self.docs.contains_key(&uri::path_key(path))
    }

    /// The version of an open document (1 after `did_open`, +1 per change).
    pub fn version(&self, path: &Path) -> Option<i32> {
        self.docs.get(&uri::path_key(path)).map(|d| d.version)
    }

    /// Diagnostics of `path` a server published for `version` of its text, moved to the text it was sent last.
    /// `false`: newer ones were published already.
    pub fn accept_published(
        &mut self,
        path: &Path,
        version: i32,
        diagnostics: &mut [Diagnostic],
    ) -> bool {
        if let Some(doc) = self.docs.get_mut(&uri::path_key(path)) {
            if version < doc.diagnosed {
                return false;
            }
            doc.diagnosed = version;
        }
        self.move_to_current(path, version, diagnostics);
        true
    }

    /// Moves `diagnostics` of `path`, computed for `version` of its text, through the changes sent since, with
    /// their related places in it.  They stay as they are when those changes are not known any more.
    pub fn move_to_current(&self, path: &Path, version: i32, diagnostics: &mut [Diagnostic]) {
        let key = uri::path_key(path);
        let Some(doc) = self.docs.get(&key) else {
            return;
        };
        let first = usize::try_from(doc.version.saturating_sub(version))
            .ok()
            .and_then(|behind| doc.changes.len().checked_sub(behind));
        let Some(first) = first.filter(|&n| n < doc.changes.len()) else {
            return;
        };
        let moved = |r: Range| {
            doc.changes
                .range(first..)
                .fold(r, |r, c| Range::new(c.map(r.start), c.map(r.end)))
        };
        for d in diagnostics {
            d.range = moved(d.range);
            for r in d.related_information.iter_mut().flatten() {
                if uri_to_path(&r.location.uri).is_some_and(|p| uri::path_key(&p) == key) {
                    r.location.range = moved(r.location.range);
                }
            }
        }
    }

    // ----- position conversion -----------------------------------------------

    /// Runs `f` with the client's text of `path`: the open document, or the
    /// file on disk (cached until it changes). `None` if unreadable.
    fn with_text<T>(&self, path: &Path, f: impl FnOnce(Option<&DocText>) -> T) -> T {
        let key = uri::path_key(path);
        if let Some(doc) = self.docs.get(&key) {
            return f(Some(&doc.text));
        }
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let cached = {
            let mut cache = self
                .disk_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match cache.get(&key) {
                Some((t, doc, _)) if *t == mtime && mtime.is_some() => doc.clone(),
                _ => {
                    #[cfg(test)]
                    self.disk_reads
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // Text that is not UTF-8 is read lossily: its positions
                    // are as good as any.
                    let doc = std::fs::read(path)
                        .ok()
                        .map(|b| Arc::new(DocText::new(&String::from_utf8_lossy(&b))));
                    if cache.len() >= DISK_CACHE_FILES
                        && let Some(oldest) = cache
                            .iter()
                            .min_by_key(|(_, v)| v.2)
                            .map(|(k, _)| k.clone())
                    {
                        cache.remove(&oldest);
                    }
                    let age = cache.values().map(|v| v.2).max().map_or(0, |m| m + 1);
                    cache.insert(key, (mtime, doc.clone(), age));
                    doc
                }
            }
        };
        f(cached.as_deref())
    }

    /// Converts an editor position in `path` to an LSP position in the
    /// negotiated encoding. Positions in open documents are clamped into the text.
    pub fn to_lsp(&self, path: &Path, pos: CharPos) -> Position {
        if let Some(doc) = self.docs.get(&uri::path_key(path)) {
            return doc.text.to_lsp(pos, self.encoding);
        }
        if self.encoding == Encoding::Utf32 {
            return Position::new(pos.line, pos.col);
        }
        self.with_text(path, |t| {
            t.map_or_else(
                || Position::new(pos.line, pos.col),
                |t| t.to_lsp(pos, self.encoding),
            )
        })
    }

    /// Converts an LSP position in `path` to an editor position.
    pub fn from_lsp(&self, path: &Path, pos: Position) -> CharPos {
        if self.encoding == Encoding::Utf32 {
            return CharPos::new(pos.line, pos.character);
        }
        self.with_text(path, |t| {
            t.map_or_else(
                || CharPos::new(pos.line, pos.character),
                |t| t.pos_from_lsp(pos, self.encoding),
            )
        })
    }

    /// Range version of [`to_lsp`](Self::to_lsp).
    pub fn to_lsp_range(&self, path: &Path, range: CharRange) -> Range {
        Range::new(self.to_lsp(path, range.start), self.to_lsp(path, range.end))
    }

    /// Range version of [`from_lsp`](Self::from_lsp).
    pub fn from_lsp_range(&self, path: &Path, range: Range) -> CharRange {
        CharRange::new(
            self.from_lsp(path, range.start),
            self.from_lsp(path, range.end),
        )
    }

    /// Decodes a `textDocument/semanticTokens/full` result for `path` into
    /// editor coordinates, with the server's legend for the names.
    pub fn decode_semantic_tokens(&self, path: &Path, tokens: &SemanticTokens) -> DecodedTokens {
        let decoded = if self.encoding == Encoding::Utf32 {
            text::decode_tokens(tokens, None, self.encoding)
        } else {
            self.with_text(path, |t| text::decode_tokens(tokens, t, self.encoding))
        };
        DecodedTokens {
            tokens: decoded,
            legend: self.legend.clone(),
        }
    }

    // ----- request wrappers -----------------------------------------------------

    fn text_document(&self, path: &Path) -> TextDocumentIdentifier {
        let uri = self
            .docs
            .get(&uri::path_key(path))
            .map_or_else(|| path_to_uri(path), |d| d.uri.clone());
        TextDocumentIdentifier::new(uri)
    }

    /// Position-based requests need the negotiated encoding, so before
    /// initialization they fail immediately (`ServerNotInitialized`)
    /// instead of being queued with possibly wrong columns.
    fn reject_unready(&mut self, method: &str) -> Option<RequestId> {
        if self.ready || !self.running {
            return None;
        }
        let id = self.alloc_id();
        let message = "the language server is still initializing".into();
        self.local_events.push(LspEvent::Response {
            id,
            method: method.into(),
            result: Err(ResponseError {
                code: -32002,
                message,
                data: None,
            }),
        });
        Some(id)
    }

    fn position_params(&self, path: &Path, pos: CharPos) -> TextDocumentPositionParams {
        TextDocumentPositionParams::new(self.text_document(path), self.to_lsp(path, pos))
    }

    /// `textDocument/completion`; `trigger` is the typed trigger character, if any.
    pub fn completion(&mut self, path: &Path, pos: CharPos, trigger: Option<char>) -> RequestId {
        if let Some(id) = self.reject_unready(req::Completion::METHOD) {
            return id;
        }
        let context = lsp_types::CompletionContext {
            trigger_kind: if trigger.is_some() {
                lsp_types::CompletionTriggerKind::TRIGGER_CHARACTER
            } else {
                lsp_types::CompletionTriggerKind::INVOKED
            },
            trigger_character: trigger.map(String::from),
        };
        let params = lsp_types::CompletionParams {
            text_document_position: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: Some(context),
        };
        self.request::<req::Completion>(params)
    }

    /// `textDocument/hover`.
    pub fn hover(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::HoverRequest::METHOD) {
            return id;
        }
        let params = lsp_types::HoverParams {
            text_document_position_params: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::HoverRequest>(params)
    }

    /// `textDocument/signatureHelp`.
    pub fn signature_help(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::SignatureHelpRequest::METHOD) {
            return id;
        }
        let params = lsp_types::SignatureHelpParams {
            context: None,
            text_document_position_params: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::SignatureHelpRequest>(params)
    }

    fn goto_params(&self, path: &Path, pos: CharPos) -> lsp_types::GotoDefinitionParams {
        lsp_types::GotoDefinitionParams {
            text_document_position_params: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        }
    }

    /// `textDocument/definition`.
    pub fn goto_definition(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::GotoDefinition::METHOD) {
            return id;
        }
        let params = self.goto_params(path, pos);
        self.request::<req::GotoDefinition>(params)
    }

    /// `textDocument/declaration`.
    pub fn goto_declaration(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::GotoDeclaration::METHOD) {
            return id;
        }
        let params = self.goto_params(path, pos);
        self.request::<req::GotoDeclaration>(params)
    }

    /// `textDocument/typeDefinition`.
    pub fn goto_type_definition(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::GotoTypeDefinition::METHOD) {
            return id;
        }
        let params = self.goto_params(path, pos);
        self.request::<req::GotoTypeDefinition>(params)
    }

    /// `textDocument/implementation`.
    pub fn goto_implementation(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::GotoImplementation::METHOD) {
            return id;
        }
        let params = self.goto_params(path, pos);
        self.request::<req::GotoImplementation>(params)
    }

    /// `textDocument/references`.
    pub fn references(
        &mut self,
        path: &Path,
        pos: CharPos,
        include_declaration: bool,
    ) -> RequestId {
        if let Some(id) = self.reject_unready(req::References::METHOD) {
            return id;
        }
        let params = lsp_types::ReferenceParams {
            text_document_position: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: lsp_types::ReferenceContext {
                include_declaration,
            },
        };
        self.request::<req::References>(params)
    }

    /// `textDocument/documentHighlight`.
    pub fn document_highlight(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::DocumentHighlightRequest::METHOD) {
            return id;
        }
        let params = lsp_types::DocumentHighlightParams {
            text_document_position_params: self.position_params(path, pos),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::DocumentHighlightRequest>(params)
    }

    /// `textDocument/prepareRename`.
    pub fn prepare_rename(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::PrepareRenameRequest::METHOD) {
            return id;
        }
        let params = self.position_params(path, pos);
        self.request::<req::PrepareRenameRequest>(params)
    }

    /// `textDocument/rename`; the result is a `WorkspaceEdit`.
    pub fn rename(&mut self, path: &Path, pos: CharPos, new_name: &str) -> RequestId {
        if let Some(id) = self.reject_unready(req::Rename::METHOD) {
            return id;
        }
        let params = lsp_types::RenameParams {
            text_document_position: self.position_params(path, pos),
            new_name: new_name.into(),
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::Rename>(params)
    }

    /// `textDocument/documentSymbol` (hierarchical).
    pub fn document_symbols(&mut self, path: &Path) -> RequestId {
        let params = lsp_types::DocumentSymbolParams {
            text_document: self.text_document(path),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::DocumentSymbolRequest>(params)
    }

    /// `textDocument/formatting` (rustfmt).
    pub fn formatting(&mut self, path: &Path, tab_size: u32, insert_spaces: bool) -> RequestId {
        let params = lsp_types::DocumentFormattingParams {
            text_document: self.text_document(path),
            options: lsp_types::FormattingOptions {
                tab_size,
                insert_spaces,
                ..Default::default()
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::Formatting>(params)
    }

    /// `textDocument/rangeFormatting` of `range`.
    pub fn range_formatting(
        &mut self,
        path: &Path,
        range: CharRange,
        tab_size: u32,
        insert_spaces: bool,
    ) -> RequestId {
        if let Some(id) = self.reject_unready(req::RangeFormatting::METHOD) {
            return id;
        }
        let params = lsp_types::DocumentRangeFormattingParams {
            text_document: self.text_document(path),
            range: self.to_lsp_range(path, range),
            options: lsp_types::FormattingOptions {
                tab_size,
                insert_spaces,
                ..Default::default()
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::RangeFormatting>(params)
    }

    /// `textDocument/onTypeFormatting` after `ch` was typed before `pos`.
    pub fn on_type_formatting(
        &mut self,
        path: &Path,
        pos: CharPos,
        ch: char,
        tab_size: u32,
        insert_spaces: bool,
    ) -> RequestId {
        if let Some(id) = self.reject_unready(req::OnTypeFormatting::METHOD) {
            return id;
        }
        let params = lsp_types::DocumentOnTypeFormattingParams {
            text_document_position: self.position_params(path, pos),
            ch: ch.to_string(),
            options: lsp_types::FormattingOptions {
                tab_size,
                insert_spaces,
                ..Default::default()
            },
        };
        self.request::<req::OnTypeFormatting>(params)
    }

    /// `textDocument/linkedEditingRange` at `pos` (HTML: the element's
    /// start and end tag names).
    pub fn linked_editing_range(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::LinkedEditingRange::METHOD) {
            return id;
        }
        let params = self.position_params(path, pos);
        self.request_raw(
            req::LinkedEditingRange::METHOD,
            serde_json::to_value(params).unwrap_or(Value::Null),
        )
    }

    /// The HTML server's `html/autoInsert` after `>` or `/` (`kind`
    /// `autoClose`: the end tag) or `=` (`autoQuote`: the quotes) typed
    /// before `pos`; the answer is a snippet or `null`.
    pub fn html_auto_insert(&mut self, path: &Path, pos: CharPos, kind: &str) -> RequestId {
        if let Some(id) = self.reject_unready("html/autoInsert") {
            return id;
        }
        let params = json!({ "kind": kind, "textDocument": self.text_document(path), "position": self.to_lsp(path, pos) });
        self.request_raw("html/autoInsert", params)
    }

    /// `textDocument/selectionRange` at `pos` (expand selection).
    pub fn selection_range(&mut self, path: &Path, pos: CharPos) -> RequestId {
        if let Some(id) = self.reject_unready(req::SelectionRangeRequest::METHOD) {
            return id;
        }
        let params = json!({ "textDocument": self.text_document(path), "positions": [self.to_lsp(path, pos)] });
        self.request_raw(req::SelectionRangeRequest::METHOD, params)
    }

    /// `textDocument/documentLink`.
    pub fn document_links(&mut self, path: &Path) -> RequestId {
        let params = json!({ "textDocument": self.text_document(path) });
        self.request_raw(req::DocumentLinkRequest::METHOD, params)
    }

    /// `textDocument/documentColor`.
    pub fn document_colors(&mut self, path: &Path) -> RequestId {
        let params = json!({ "textDocument": self.text_document(path) });
        self.request_raw(req::DocumentColor::METHOD, params)
    }

    /// `textDocument/semanticTokens/full`; decode the result with
    /// [`decode_semantic_tokens`](Self::decode_semantic_tokens).
    pub fn semantic_tokens_full(&mut self, path: &Path) -> RequestId {
        let params = lsp_types::SemanticTokensParams {
            text_document: self.text_document(path),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::SemanticTokensFullRequest>(params)
    }

    /// Whether the server offers pull diagnostics (`textDocument/diagnostic`).
    /// The client does not ask for them in its capabilities, but servers offer them anyway: TypeScript 7's publishes
    /// nothing, while rust-analyzer also publishes, and only what it publishes has `cargo check`'s findings.
    pub fn pulls_diagnostics(&self) -> bool {
        self.caps
            .as_ref()
            .is_some_and(|c| c.diagnostic_provider.is_some())
    }

    /// `textDocument/diagnostic`: the document's diagnostics, answered
    /// rather than published.  [`parse_pulled_diagnostics`] reads the
    /// answer.
    pub fn document_diagnostics(&mut self, path: &Path) -> RequestId {
        // Written by hand: lsp-types writes the absent `identifier` as
        // `null`, which typescript-go refuses.
        let params = json!({ "textDocument": self.text_document(path) });
        self.request_raw("textDocument/diagnostic", params)
    }

    /// `textDocument/foldingRange` (line folding only).
    pub fn folding_ranges(&mut self, path: &Path) -> RequestId {
        let params = lsp_types::FoldingRangeParams {
            text_document: self.text_document(path),
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::FoldingRangeRequest>(params)
    }

    /// `textDocument/inlayHint` for the visible `range`.
    pub fn inlay_hints(&mut self, path: &Path, range: CharRange) -> RequestId {
        if let Some(id) = self.reject_unready(req::InlayHintRequest::METHOD) {
            return id;
        }
        let params = lsp_types::InlayHintParams {
            text_document: self.text_document(path),
            range: self.to_lsp_range(path, range),
            work_done_progress_params: WorkDoneProgressParams::default(),
        };
        self.request::<req::InlayHintRequest>(params)
    }

    /// `textDocument/codeAction` for `range`; `diagnostics` are the ones
    /// overlapping it, as received (LSP encoding).
    pub fn code_actions(
        &mut self,
        path: &Path,
        range: CharRange,
        diagnostics: Vec<Diagnostic>,
    ) -> RequestId {
        if let Some(id) = self.reject_unready(req::CodeActionRequest::METHOD) {
            return id;
        }
        let params = lsp_types::CodeActionParams {
            text_document: self.text_document(path),
            range: self.to_lsp_range(path, range),
            context: lsp_types::CodeActionContext {
                diagnostics,
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::CodeActionRequest>(params)
    }

    /// `textDocument/codeAction` for `range` restricted to the kinds in
    /// `only` (`refactor.extract`, `source.fixAll`...); the server also
    /// matches their sub-kinds.
    pub fn code_actions_of_kind(
        &mut self,
        path: &Path,
        range: CharRange,
        only: Vec<lsp_types::CodeActionKind>,
    ) -> RequestId {
        if let Some(id) = self.reject_unready(req::CodeActionRequest::METHOD) {
            return id;
        }
        let params = lsp_types::CodeActionParams {
            text_document: self.text_document(path),
            range: self.to_lsp_range(path, range),
            context: lsp_types::CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(only),
                trigger_kind: None,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        self.request::<req::CodeActionRequest>(params)
    }

    /// `workspace/symbol`.
    pub fn workspace_symbols(&mut self, query: &str) -> RequestId {
        let params = lsp_types::WorkspaceSymbolParams {
            partial_result_params: PartialResultParams::default(),
            work_done_progress_params: WorkDoneProgressParams::default(),
            query: query.into(),
        };
        self.request::<req::WorkspaceSymbolRequest>(params)
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Servers whose shutdown threads are still running; emptied by those
/// threads, or by [`reap_servers`] at app exit.
static EXITING: Mutex<Vec<Arc<Mutex<Option<Server>>>>> = Mutex::new(Vec::new());

/// A server process and, when one could be made, its tree.
type Server = (Child, Option<crate::workflow::process_tree::ProcessTree>);

/// Kills the processes `pid` started (rust-analyzer's cargo metadata, proc-macro-srv, rustc...),
/// so none outlives the server.
fn kill_children(pid: u32) {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        crate::workflow::hide_console(&mut cmd);
        let _ = cmd.status();
    }
    #[cfg(unix)]
    {
        // Walk the whole tree (grandchildren such as proc-macro-srv under cargo), deepest first.
        fn descendants(pid: u32, out: &mut Vec<u32>, depth: usize) {
            if depth > 8 {
                return;
            }
            let Ok(o) = std::process::Command::new("pgrep")
                .args(["-P", &pid.to_string()])
                .output()
            else {
                return;
            };
            for c in String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .filter_map(|t| t.parse::<u32>().ok())
            {
                descendants(c, out, depth + 1);
                out.push(c);
            }
        }
        let mut all = Vec::new();
        descendants(pid, &mut all, 0);
        for p in all {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &p.to_string()])
                .status();
        }
    }
}

fn kill_child(server: Option<Server>) {
    if let Some((mut child, tree)) = server {
        // The whole tree, also the children of a server that has already exited.
        if let Some(tree) = tree.as_ref().filter(|t| t.is_tree()) {
            tree.kill();
        } else if matches!(child.try_wait(), Ok(None)) {
            kill_children(child.id());
        }
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

/// Call once at app exit: gives servers still shutting down up to `grace`
/// to finish, then kills the rest. The shutdown threads die with the
/// process, so without this a server could outlive the IDE.
pub fn reap_servers(grace: Duration) {
    let deadline = Instant::now() + grace;
    while !EXITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    let children = std::mem::take(
        &mut *EXITING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    for child in children {
        kill_child(
            child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take(),
        );
    }
}

/// A place a diagnostic points to besides its own range (its `relatedInformation`), in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedLocation {
    pub path: PathBuf,
    pub range: Range,
    pub message: String,
}

/// The diagnostic's `relatedInformation` with `file:` URIs (others dropped), in the server's order.
pub fn related_locations(d: &Diagnostic) -> Vec<RelatedLocation> {
    d.related_information
        .iter()
        .flatten()
        .filter(|r| r.location.uri.as_str().starts_with("file:"))
        .filter_map(|r| {
            Some(RelatedLocation {
                path: uri_to_path(&r.location.uri)?,
                range: r.location.range,
                message: r.message.clone(),
            })
        })
        .collect()
}

/// The diagnostics of a `textDocument/diagnostic` answer (`None`: the
/// server says they are unchanged).
pub fn parse_pulled_diagnostics(v: &Value) -> Option<Vec<Diagnostic>> {
    if v.get("kind").and_then(Value::as_str) == Some("unchanged") {
        return None;
    }
    serde_json::from_value(v.get("items")?.clone()).ok()
}

/// `<private folder>/logs/<server>-<pid>-<n>.log`: where a server's stderr is kept.
fn log_file_path(command: &Path, args: &[&str]) -> Option<PathBuf> {
    let mut name = command.file_stem()?.to_string_lossy().to_string();
    // `env K=V server ...` and `opam exec -- server`: the log is the server's.
    let real: Option<&str> = match name.as_str() {
        "env" => args
            .iter()
            .find(|a| !a.contains('=') && !a.starts_with('-'))
            .copied(),
        "opam" => args
            .iter()
            .position(|a| *a == "--")
            .and_then(|i| args.get(i + 1))
            .copied(),
        _ => None,
    };
    if let Some(r) = real.and_then(|r| Path::new(r).file_stem()) {
        name = r.to_string_lossy().to_string();
    }
    let dir = log_dir();
    // Logs older than a week go (best effort).
    crate::tempdirs::remove_older_than(&dir, 7, |n| n.ends_with(".log"));
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Some(dir.join(format!("{name}-{}-{n}.log", std::process::id())))
}

/// The most a server's log file takes.
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;

/// Where the language servers' logs are written: a private folder of this user.
pub fn log_dir() -> PathBuf {
    crate::tempdirs::private_subdir("logs")
}

/// The newest log of the server `name` (`rust-analyzer`, `ocamllsp`...), if any was written.
pub fn newest_log(name: &str) -> Option<PathBuf> {
    let prefix = format!("{name}-");
    std::fs::read_dir(log_dir())
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(&prefix) && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()
        .map(|(_, p)| p)
}

impl LspClient {
    /// The file the server's stderr is written to, if any.
    pub fn log_path(&self) -> Option<&Path> {
        self.log_path.as_deref()
    }
}

/// How a server is configured: what `initialize` sends as its
type ProgramEnv = Vec<(PathBuf, Vec<(String, String)>)>;

fn program_envs() -> std::sync::MutexGuard<'static, ProgramEnv> {
    static ENVS: Mutex<ProgramEnv> = Mutex::new(Vec::new());
    ENVS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Makes [`LspClient::start`] set `env` on the process it spawns for `program` (a language server that
/// needs extra folders on its `PATH`), instead of the IDE changing its own environment.
pub fn register_program_env(program: &Path, env: Vec<(String, String)>) {
    let mut all = program_envs();
    all.retain(|(p, _)| p != program);
    all.push((program.to_path_buf(), env));
}

fn program_env(program: &Path) -> Vec<(String, String)> {
    program_envs()
        .iter()
        .find(|(p, _)| p == program)
        .map(|(_, env)| env.clone())
        .unwrap_or_default()
}

/// `initializationOptions`, and the settings `workspace/configuration`
/// requests are answered from.
#[derive(Clone, Debug, Default)]
pub struct ServerSettings {
    /// `initializationOptions` (`Null`: none).
    pub initialization_options: Value,
    /// The settings' section (`rust-analyzer`; empty: `configuration`
    /// holds whole sections by name, `css`, `scss`, ..., and what it
    /// lacks is `null`).
    pub section: String,
    /// The settings under `section` (`rust-analyzer.cargo` is
    /// `configuration["cargo"]`).
    pub configuration: Value,
}

/// Where rust-analyzer is (the default language's server), if it is installed.
pub fn rust_analyzer_path() -> Option<std::path::PathBuf> {
    crate::lang::default_language().server_path()
}
