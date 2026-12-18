//! Final Forge as an MCP server: the IDE's tools (see `ide::tools` and
//! `ide::mcp_tools`) for any coding agent.  The running IDE answers
//! JSON-RPC on `http://127.0.0.1:<port>/mcp` (MCP's Streamable HTTP
//! transport: plain JSON answers, or an event stream when the client asked
//! for progress); `final-forge --mcp-stdio` bridges an agent that talks over
//! standard input and output to it, starting the IDE if need be.
//!
//! Beside tools it serves resources (`ide://state`, `ide://commands`...)
//! and prompts (common workflows).
//!
//! Only this machine can connect, requests from web pages (those with an
//! `Origin`) are refused unless the user listed the origin, and a bearer token can be
//! required.  The [`McpGate`] holds what the user controls from the IDE:
//! pause, read-only mode, tool allow and deny lists, rate limit, size limit,
//! the audit log.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The protocol version answered when the client asks for none we know.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// A tool's answer starting with this is a PNG (`data:image/png;base64,...`):
/// served as an image content block.
pub const IMAGE_PREFIX: &str = "data:image/png;base64,";

/// The pseudo tool that reads a resource (`{ "uri": ... }`).
pub const RESOURCE_TOOL: &str = "_resource_read";
/// The pseudo tool that describes an open modal dialog (`{}`).
pub const DIALOG_TOOL: &str = "get_dialog";

/// Runs a tool on the IDE's thread: `(name, arguments, answer)`.
pub type ToolRunner =
    Arc<dyn Fn(String, Value, std::sync::mpsc::Sender<Result<String, String>>) + Send + Sync>;

/// What the server tells the client about itself.
pub const INSTRUCTIONS: &str = "Final Forge is a Delphi/Lazarus-style IDE for Rust GUI programs (CCL) and other languages. These tools act in the running IDE the user sees: \
files change through its editor (undoable there), projects are made from its New Items templates (list_templates, new_project), forms are designed as .rfm text (get_form, designer_command) , and builds run with cargo or the language's tool.\n\
Start with get_ide_state. Paths are relative to the open project. Use US English spellings (color, behavior, center, canceled, license) in everything the user will read.\n\
EVERY menu command is reachable: list_commands shows them (id, caption, menu path, key, checked, enabled) and run_command runs one exactly as the menu does. \
Anything else a user can click is reachable through the accessibility tree: get_ui_tree lists the controls with stable ids, screenshot shows the window, ui_click / ui_type / ui_key act on them. \
Commands and clicks may open a modal dialog: the call then answers 'IDE is waiting on dialog ...'; read it with get_dialog and answer it with answer_dialog (button and/or text), or ui_click on its buttons. Never leave a dialog open.\n\
Tools are classed read-only, reversible (undoable in the IDE), destructive and external (annotations on every tool); destructive and external ones ask the user in the IDE unless the user allowed them. \
The user can pause the agent, or make it read-only, from the status bar and Tools > Options > AI Assistant. Resources (ide://state, ide://commands, ide://form/current, ide://problems, ide://output, ide://templates, ide://docs/mcp) and prompts are available too.";

/// What the user controls from the IDE, shared with the server threads.
pub struct McpGate {
    /// Web origins whose pages may connect (empty: none).
    pub origins: RwLock<Vec<String>>,
    /// The user paused the agent: every call is refused.
    pub paused: AtomicBool,
    /// Only read-only tools run.
    pub read_only: AtomicBool,
    /// The bearer token every request needs (`None`: no token).
    pub token: RwLock<Option<String>>,
    /// Tools allowed (empty: all), and tools refused.
    pub allow: RwLock<Vec<String>>,
    pub deny: RwLock<Vec<String>>,
    /// Calls per minute (0: unlimited).
    pub per_minute: AtomicU32,
    /// The most characters of one answer.
    pub max_result: AtomicUsize,
    /// Where every call is logged (besides the Messages pane).
    pub audit_file: RwLock<Option<PathBuf>>,
    /// Whether the audit lines also go to the Messages pane (the audit setting).
    pub audit_in_messages: AtomicBool,
    /// YOLO mode: nothing asks.
    pub yolo: AtomicBool,
    /// "Agent may do this without asking": UI input and commands.
    pub auto_ui: AtomicBool,
    /// The open modal dialog was caused by an agent call the user approved (or YOLO / a grant
    /// allowed): only then may `answer_dialog` answer it without a question (MCP-05).
    pub agent_dialog: AtomicBool,
    /// How many agent inputs (clicks, keys, commands) are being processed now.
    pub agent_input: AtomicUsize,
    /// The window's count of user inputs when the last agent input ended: while it is the same,
    /// what runs now was set off by the agent.
    pub agent_input_serial: AtomicU64,
    /// An agent's input tried to change the trusted folders and was refused.
    pub trust_refused: AtomicBool,
    /// Tests: the answer to the question about UI input (`Some(true)`: allowed) instead of a dialog.
    pub ui_test_answer: Mutex<Option<bool>>,
    /// Tools granted for this session (the question's "Allow for This Session").
    pub session: Mutex<std::collections::BTreeSet<String>>,
    /// The calls made, and when the last request came.
    pub calls: AtomicU64,
    last_seen: Mutex<Option<Instant>>,
    /// The client's name from `initialize`.
    pub client: Mutex<String>,
    recent: Mutex<VecDeque<Instant>>,
    /// The calls running now, by request id: a cancel only reaches one of these (MCP-16).
    in_flight: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Audit lines the IDE has yet to show in its Messages pane.
    pub pending_log: Mutex<Vec<String>>,
}

impl Default for McpGate {
    fn default() -> Self {
        McpGate {
            origins: RwLock::new(Vec::new()),
            agent_input: AtomicUsize::new(0),
            agent_input_serial: AtomicU64::new(u64::MAX),
            trust_refused: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            read_only: AtomicBool::new(false),
            token: RwLock::new(None),
            allow: RwLock::new(Vec::new()),
            deny: RwLock::new(Vec::new()),
            per_minute: AtomicU32::new(0),
            max_result: AtomicUsize::new(200_000),
            audit_file: RwLock::new(None),
            audit_in_messages: AtomicBool::new(true),
            yolo: AtomicBool::new(false),
            auto_ui: AtomicBool::new(false),
            agent_dialog: AtomicBool::new(false),
            ui_test_answer: Mutex::new(None),
            session: Mutex::new(Default::default()),
            calls: AtomicU64::new(0),
            last_seen: Mutex::new(None),
            client: Mutex::new(String::new()),
            recent: Mutex::new(VecDeque::new()),
            in_flight: Mutex::new(HashMap::new()),
            pending_log: Mutex::new(Vec::new()),
        }
    }
}

impl McpGate {
    pub fn new() -> Arc<McpGate> {
        Arc::new(McpGate::default())
    }

    /// An agent talked to the server in the last `secs` seconds.
    pub fn seen_within(&self, secs: u64) -> bool {
        self.last_seen
            .lock()
            .ok()
            .and_then(|l| *l)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(secs))
    }

    fn touch(&self) {
        if let Ok(mut l) = self.last_seen.lock() {
            *l = Some(Instant::now());
        }
    }

    /// Writes an audit line to the file and queues it for the Messages pane.
    pub fn audit(&self, line: &str) {
        let stamp = {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let (y, m, d) = civil_from_days((secs / 86_400) as i64);
            format!(
                "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
                secs / 3600 % 24,
                secs / 60 % 60,
                secs % 60
            )
        };
        // One line only: a name or argument with a line break cannot forge entries.
        let line = format!("[MCP] {stamp} {}", line.replace(['\r', '\n'], " "));
        if let Some(f) = self.audit_file.read().ok().and_then(|f| f.clone())
            && f.parent()
                .is_none_or(|d| std::fs::create_dir_all(d).is_ok())
        {
            // MCP-24: rotate at 5 MB (the old file is replaced).
            if std::fs::metadata(&f).is_ok_and(|m| m.len() > 5_000_000) {
                let mut old = f.clone().into_os_string();
                old.push(".1");
                let _ = std::fs::rename(&f, old);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(f)
            {
                let _ = writeln!(file, "{line}");
            }
        }
        if !self.audit_in_messages.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut p) = self.pending_log.lock() {
            if p.len() > 500 {
                p.drain(..250);
            }
            p.push(line);
        }
    }

    /// Whether the user's switches let `tool` run (`read_only_hint`: from
    /// the tool's annotations); the reason when not.
    pub fn check(&self, tool: &str, read_only_hint: bool) -> Result<(), String> {
        if self.paused.load(Ordering::Relaxed) {
            return Err("The user paused agent access in Final Forge (status bar: Agent). Ask the user to resume it (click the Agent panel on the status bar).".into());
        }
        let listed = |l: &RwLock<Vec<String>>| l.read().is_ok_and(|l| l.iter().any(|t| t == tool));
        if listed(&self.deny) {
            return Err(format!(
                "{tool} is on the user's deny list (Tools > Options > AI Assistant > MCP). Use another tool, or ask the user."
            ));
        }
        if self
            .allow
            .read()
            .is_ok_and(|a| !a.is_empty() && !a.iter().any(|t| t == tool))
        {
            return Err(format!(
                "{tool} is not on the user's allow list (Tools > Options > AI Assistant > MCP). Allowed: {}.",
                self.allow.read().map(|a| a.join(", ")).unwrap_or_default()
            ));
        }
        if !read_only_hint && self.read_only.load(Ordering::Relaxed) {
            return Err(format!(
                "{tool} changes things and MCP read-only mode is on (Tools > Options > AI Assistant > MCP). Only read-only tools run; ask the user to turn it off."
            ));
        }
        let limit = self.per_minute.load(Ordering::Relaxed);
        if limit > 0
            && let Ok(mut r) = self.recent.lock()
        {
            let now = Instant::now();
            while r
                .front()
                .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60))
            {
                r.pop_front();
            }
            if r.len() as u32 >= limit {
                let wait = r.front().map_or(1, |t| {
                    61u64.saturating_sub(now.duration_since(*t).as_secs())
                });
                return Err(format!(
                    "Rate limit: {limit} calls per minute. Wait {wait} s, then continue (fewer, larger calls help)."
                ));
            }
            r.push_back(now);
        }
        Ok(())
    }
}

/// The checks and pieces of one server.
pub struct Server {
    pub tools: Vec<Value>,
    pub run: ToolRunner,
    pub gate: Arc<McpGate>,
    /// Set by [`McpServerHandle::shutdown`]: no more requests are served.
    pub stop: Arc<AtomicBool>,
}

/// Starts the server on `port` (0: any free one) with a thread per
/// connection: the port it listens on.  `tools` is the tool list; `run`
/// runs one.
pub fn serve(port: u16, tools: Vec<Value>, run: ToolRunner) -> std::io::Result<u16> {
    serve_gated(port, tools, run, McpGate::new())
}

/// [`serve`] with the user's switches.
pub fn serve_gated(
    port: u16,
    tools: Vec<Value>,
    run: ToolRunner,
    gate: Arc<McpGate>,
) -> std::io::Result<u16> {
    serve_handle(port, tools, run, gate).map(|h| h.port)
}

/// A running server: its port, and the way to stop it (MCP-17).
#[derive(Clone)]
pub struct McpServerHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl McpServerHandle {
    /// Stops accepting connections and frees the port; connections open now end after their
    /// request in progress.
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // One connection wakes the accept loop, which sees the flag and ends.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_secs(1),
        );
    }
}

/// How many connections are served at once; more are answered `503`.
const MAX_CONNECTIONS: usize = 64;

/// Counts a connection while its thread runs.
struct ConnectionSlot(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// [`serve_gated`] that returns the handle to stop the server again.
pub fn serve_handle(
    port: u16,
    tools: Vec<Value>,
    run: ToolRunner,
    gate: Arc<McpGate>,
) -> std::io::Result<McpServerHandle> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let server = Arc::new(Server {
        tools,
        run,
        gate,
        stop: stop.clone(),
    });
    let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if server.stop.load(Ordering::SeqCst) {
                break;
            }
            // A client that stops sending or reading does not hold a thread forever.
            let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
            if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                let mut s = stream;
                let _ = write!(
                    s,
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain\r\nContent-Length: 28\r\nConnection: close\r\n\r\nToo many connections: retry."
                );
                continue;
            }
            active.fetch_add(1, Ordering::SeqCst);
            let slot = ConnectionSlot(active.clone());
            let server = server.clone();
            std::thread::spawn(move || {
                let _slot = slot;
                let _ = handle_connection(stream, &server);
            });
        }
    });
    Ok(McpServerHandle { port, stop })
}

/// How long a connection may wait on its client while reading or writing.
const IO_TIMEOUT: Duration = Duration::from_secs(30);
/// The largest request body read (and only once the request is authorized): the largest
/// legitimate message is a `write_file`.
const MAX_BODY: usize = 16 << 20;
/// A refused request's body up to this size is skipped, so the connection
/// stays usable; a larger one ends it unread.
const MAX_SKIPPED: usize = 64 << 10;
/// One request line or header line, the number of headers, and all of them together.
const MAX_LINE: usize = 8 << 10;
const MAX_HEADERS: usize = 100;
const MAX_HEADER_BYTES: usize = 64 << 10;
/// All headers of a request must arrive within this time (a client that sends them a byte at a
/// time does not hold a thread for ever).
const HEADER_DEADLINE: Duration = Duration::from_secs(10);

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn content_length(&self) -> usize {
        self.header("content-length")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
    }
}

/// The error [`read_request`] gives for a request it refuses: the status it is answered with.
fn refused(status: &'static str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, status)
}

/// One line of at most `max` bytes (without limit a client could grow memory for ever):
/// `None` at the end of the stream, a `431` error for a longer line, `400` for non-UTF-8.
fn read_limited_line(r: &mut BufReader<TcpStream>, max: usize) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = r
        .by_ref()
        .take(max as u64 + 1)
        .read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > max {
        return Err(refused("431 Request Header Fields Too Large"));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| refused("400 Bad Request"))
}

/// Reads a request's line and headers; the body is left to [`read_body`].
fn read_request(r: &mut BufReader<TcpStream>) -> std::io::Result<Option<Request>> {
    let _ = r.get_ref().set_read_timeout(Some(IO_TIMEOUT));
    let Some(line) = read_limited_line(r, MAX_LINE)? else {
        return Ok(None);
    };
    // The rest of the head must come soon.
    let deadline = Instant::now() + HEADER_DEADLINE;
    let mut parts = line.split_whitespace();
    let (method, path) = (
        parts.next().unwrap_or_default().to_string(),
        parts.next().unwrap_or_default().to_string(),
    );
    let mut headers = Vec::new();
    let mut bytes = line.len();
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
        let _ = r.get_ref().set_read_timeout(Some(left.min(IO_TIMEOUT)));
        let Some(h) = read_limited_line(r, MAX_LINE)? else {
            break;
        };
        bytes += h.len();
        if bytes > MAX_HEADER_BYTES || headers.len() >= MAX_HEADERS {
            return Err(refused("431 Request Header Fields Too Large"));
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let _ = r.get_ref().set_read_timeout(Some(IO_TIMEOUT));
    Ok(Some(Request {
        method,
        path,
        headers,
        body: Vec::new(),
    }))
}

/// Reads the body of `req` (its length was checked against [`MAX_BODY`]): the buffer grows as
/// bytes arrive, so a client that announces a large body and sends none reserves nothing.
fn read_body(r: &mut BufReader<TcpStream>, req: &mut Request) -> std::io::Result<()> {
    let len = req.content_length();
    let mut body = Vec::new();
    r.by_ref().take(len as u64).read_to_end(&mut body)?;
    if body.len() != len {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    req.body = body;
    Ok(())
}

/// Ends a connection after an answer it will not read on: the unread rest of the request is
/// taken (so the close is no reset that could swallow the answer).
fn close_politely(out: &mut TcpStream, r: &mut BufReader<TcpStream>) {
    let _ = out.shutdown(Shutdown::Write);
    let _ = r
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(500)));
    let _ = std::io::copy(&mut r.by_ref().take(256 << 10), &mut std::io::sink());
}

/// Answers a request that is not served, before its body is read: a small
/// body is skipped and the connection goes on; with a large one the
/// connection ends (`Ok(false)`).
fn refuse(
    r: &mut BufReader<TcpStream>,
    out: &mut TcpStream,
    req: &Request,
    status: &str,
    extra: &str,
    body: &str,
) -> std::io::Result<bool> {
    let len = req.content_length();
    if len <= MAX_SKIPPED {
        std::io::copy(&mut r.by_ref().take(len as u64), &mut std::io::sink())?;
        respond_with(out, status, "text/plain", extra, body)?;
        return Ok(true);
    }
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    out.flush()?;
    Ok(false)
}

fn respond(s: &mut TcpStream, status: &str, content_type: &str, body: &str) -> std::io::Result<()> {
    respond_with(s, status, content_type, "", body)
}

fn respond_with(
    s: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra: &str,
    body: &str,
) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n{extra}Content-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
        body.len()
    )?;
    s.flush()
}

/// Civil date (year, month, day) of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The text of an argument object as the audit log may show it (MCP-24): typed text,
/// secrets and file contents are masked, the rest is cut at 160 characters.
fn audit_args(name: &str, args: &Value) -> String {
    if matches!(name, "ui_type" | "answer_dialog") {
        let keys: Vec<&str> = args
            .as_object()
            .map(|o| o.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let len = ["text", "value", "answer"]
            .iter()
            .filter_map(|k| args.get(*k).and_then(Value::as_str))
            .map(|t| t.chars().count())
            .sum::<usize>();
        return format!("{{keys: {}, text length: {len}}}", keys.join(","));
    }
    fn mask(v: &Value) -> Value {
        match v {
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, v)| {
                        let k_l = k.to_ascii_lowercase();
                        let secret = [
                            "password", "token", "secret", "key", "content", "text", "new_text",
                            "old_text", "rfm",
                        ]
                        .iter()
                        .any(|s| k_l == *s || k_l.contains("password") || k_l.contains("token"));
                        (k.clone(), if secret { json!("***") } else { mask(v) })
                    })
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(mask).collect()),
            other => other.clone(),
        }
    }
    mask(args).to_string().chars().take(160).collect()
}

/// A client name made safe for logs and the status bar: printable, at most 40 characters.
fn clean_client_name(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(40).collect()
}

/// The hosts this server is reached as (MCP-34); a missing header is allowed.
fn host_allowed(host: Option<&str>) -> bool {
    match host {
        None => true,
        Some(h) => {
            let h = h.trim();
            let name = match h.strip_prefix('[') {
                Some(rest) => rest.split(']').next().unwrap_or_default(),
                None => h.split(':').next().unwrap_or_default(),
            };
            matches!(
                name.to_ascii_lowercase().as_str(),
                "localhost" | "127.0.0.1" | "::1"
            )
        }
    }
}

/// The tool a resource URI shows the data of, so the deny list and read-only
/// switches that close the tool close the resource too (MCP-25).
fn resource_tool(uri: &str) -> Option<&'static str> {
    Some(match uri {
        "ide://state" => "get_ide_state",
        "ide://project/files" => "list_files",
        "ide://form/current" => "get_form",
        "ide://problems" => "get_diagnostics",
        "ide://output" => "get_output",
        "ide://commands" => "list_commands",
        "ide://templates" => "list_templates",
        u if u.starts_with("ide://docs/") => "ccl_reference",
        u if u.starts_with("ide://document/") => "read_file",
        _ => return None,
    })
}

/// Whether a request with this `Origin` is served: agents send none, a browser always names
/// the page's, and a page on this computer is still a page.  `listed`: the user's exceptions.
fn origin_allowed(origin: Option<&str>, listed: &[String]) -> bool {
    origin.is_none_or(|o| {
        listed
            .iter()
            .any(|l| l.trim_end_matches('/').eq_ignore_ascii_case(o))
    })
}

/// Whether the body is declared as JSON.  A web page cannot send that type to another origin
/// without asking first, which this server does not answer.
fn is_json(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|t| {
        let kind = t.split(';').next().unwrap_or_default();
        kind.trim().eq_ignore_ascii_case("application/json")
    })
}

/// Whether the request carries the token (always, when none is required).
fn authorized(gate: &McpGate, req: &Request) -> bool {
    let Some(token) = gate.token.read().ok().and_then(|t| t.clone()) else {
        return true;
    };
    let given = req
        .header("authorization")
        .and_then(|h| {
            h.strip_prefix("Bearer ")
                .or_else(|| h.strip_prefix("bearer "))
        })
        .unwrap_or_default()
        .trim();
    // Compared without stopping at the first difference.
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
}

fn handle_connection(stream: TcpStream, server: &Server) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut r = BufReader::new(stream);
    loop {
        if server.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let mut req = match read_request(&mut r) {
            Ok(Some(req)) => req,
            Ok(None) => break,
            // A head that is too large or not text: answered, and the connection ends.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                let status = e.to_string();
                write!(
                    out,
                    "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{status}",
                    status.len()
                )?;
                out.flush()?;
                close_politely(&mut out, &mut r);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        // Everything is checked on the headers, before the body is read.
        let chunked = req
            .header("transfer-encoding")
            .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
        let unsized_post = req.method == "POST" && req.header("content-length").is_none();
        let refusal = if !host_allowed(req.header("host")) {
            Some((
                "403 Forbidden",
                "",
                "This server is reached as 127.0.0.1 only.",
            ))
        } else if !server
            .gate
            .origins
            .read()
            .is_ok_and(|listed| origin_allowed(req.header("origin"), &listed))
        {
            Some((
                "403 Forbidden",
                "",
                "Requests from web pages are not served (Tools > Options > AI Assistant > MCP lists the web origins that may connect).",
            ))
        } else if req.path.split('?').next() != Some("/mcp") {
            Some(("404 Not Found", "", "Final Forge serves MCP at /mcp."))
        } else if !authorized(&server.gate, &req) {
            server
                .gate
                .audit("refused a request without the right bearer token");
            Some((
                "401 Unauthorized",
                "WWW-Authenticate: Bearer\r\n",
                "This Final Forge requires a bearer token: Tools > Options > AI Assistant > MCP shows it (and the file mcp-token.txt in the settings folder).",
            ))
        } else if chunked || unsized_post {
            // Chunked bodies are not decoded: the connection ends (its chunks would be
            // taken for the next request).
            Some((
                "411 Length Required",
                "Connection: close\r\n",
                "Send a Content-Length (chunked bodies are not served).",
            ))
        } else if req.method == "POST" && !is_json(req.header("content-type")) {
            Some((
                "415 Unsupported Media Type",
                "",
                "Send JSON-RPC with Content-Type: application/json.",
            ))
        } else if req.content_length() > MAX_BODY {
            Some((
                "413 Content Too Large",
                "",
                "The request is larger than 16 MB.",
            ))
        } else {
            None
        };
        if let Some((status, extra, text)) = refusal {
            if !(chunked || unsized_post) && refuse(&mut r, &mut out, &req, status, extra, text)? {
                continue;
            }
            if chunked || unsized_post {
                write!(
                    out,
                    "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\n{extra}Content-Length: {}\r\n\r\n{text}",
                    text.len()
                )?;
                out.flush()?;
                close_politely(&mut out, &mut r);
            }
            return Ok(());
        }
        read_body(&mut r, &mut req)?;
        server.gate.touch();
        match req.method.as_str() {
            "POST" => {
                let Ok(msg) = serde_json::from_slice::<Value>(&req.body) else {
                    respond(&mut out, "400 Bad Request", "application/json", &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}).to_string())?;
                    continue;
                };
                // A client that asked for progress gets an event stream.
                let mut streaming = false;
                let answer = {
                    let mut emit = |note: &Value| {
                        if !streaming {
                            streaming = true;
                            let _ = write!(
                                out,
                                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
                            );
                        }
                        let _ = write!(out, "event: message\ndata: {note}\n\n");
                        let _ = out.flush();
                    };
                    handle_message_with(&msg, server, &mut emit)
                };
                match (answer, streaming) {
                    (Some(a), true) => {
                        write!(out, "event: message\ndata: {a}\n\n")?;
                        out.flush()?;
                        return Ok(());
                    }
                    (Some(a), false) => {
                        respond(&mut out, "200 OK", "application/json", &a.to_string())?
                    }
                    (None, true) => return Ok(()),
                    (None, false) => respond(&mut out, "202 Accepted", "text/plain", "")?,
                }
            }
            "DELETE" => respond(&mut out, "200 OK", "text/plain", "")?,
            _ => respond(
                &mut out,
                "405 Method Not Allowed",
                "text/plain",
                "POST JSON-RPC messages to /mcp.",
            )?,
        }
    }
    Ok(())
}

/// The answer to one JSON-RPC message (or batch); `None` for
/// notifications.
pub fn handle_message(msg: &Value, server: &Server) -> Option<Value> {
    handle_message_with(msg, server, &mut |_| {})
}

fn handle_message_with(
    msg: &Value,
    server: &Server,
    emit: &mut dyn FnMut(&Value),
) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        let answers: Vec<Value> = batch
            .iter()
            .filter_map(|m| handle_message_with(m, server, emit))
            .collect();
        return (!answers.is_empty()).then_some(Value::Array(answers));
    }
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let Some(id) = msg.get("id").cloned() else {
        // A cancel for a call that is not running (it ended, or never started) is ignored: it
        // must not hit a later call with the same id (MCP-16).  Two clients that use the same id at
        // the same time still collide, until sessions (`Mcp-Session-Id`) exist.
        if method == "notifications/cancelled"
            && let Some(rid) = params.get("requestId")
            && let Ok(c) = server.gate.in_flight.lock()
            && let Some(flag) = c.get(&rid.to_string())
        {
            flag.store(true, Ordering::SeqCst);
        }
        return None;
    };
    let result = match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            let version = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&asked) {
                asked
            } else {
                PROTOCOL_VERSION
            };
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str)
                && let Ok(mut c) = server.gate.client.lock()
            {
                *c = clean_client_name(name);
            }
            server.gate.audit(&format!(
                "client connected: {}",
                server
                    .gate
                    .client
                    .lock()
                    .map(|c| c.clone())
                    .unwrap_or_default()
            ));
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false }, "resources": { "subscribe": false, "listChanged": false }, "prompts": { "listChanged": false } },
                "serverInfo": { "name": "final-forge", "title": "Final Forge", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": server.tools })),
        "tools/call" => Ok(call_tool(server, &id, &params, emit)),
        "resources/list" => Ok(json!({ "resources": resource_list() })),
        "resources/templates/list" => Ok(json!({ "resourceTemplates": [
            { "uriTemplate": "ide://document/{path}", "name": "document", "title": "A project file", "description": "A file of the open project (the editor's text, unsaved changes included).", "mimeType": "text/plain" },
            { "uriTemplate": "ide://docs/{topic}", "name": "docs", "title": "Documentation", "description": "mcp (this server's guide), ccl (the GUI library's guide), or a component class (StringGrid, Edit...).", "mimeType": "text/markdown" },
        ] })),
        "resources/read" => read_resource(server, &params),
        "prompts/list" => Ok(json!({ "prompts": prompt_list() })),
        "prompts/get" => get_prompt(&params),
        "logging/setLevel" => Ok(json!({})),
        _ => Err(json!({ "code": -32601, "message": format!("Method not found: {method}") })),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}

fn tool_entry<'a>(server: &'a Server, name: &str) -> Option<&'a Value> {
    server.tools.iter().find(|t| t["name"] == name)
}

/// How long to wait for a tool: the long ones build, test, search or run
/// programs.
fn wait_limit(name: &str) -> Duration {
    match name {
        "build" | "build_installer" | "run_tests" | "run_clippy" | "terminal_run"
        | "run_command" => Duration::from_secs(30 * 60),
        _ => Duration::from_secs(120),
    }
}

/// Removes a running call from [`McpGate::in_flight`] when it ends, however it ends.
struct InFlight<'a>(&'a McpGate, String);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        if let Ok(mut f) = self.0.in_flight.lock() {
            f.remove(&self.1);
        }
    }
}

/// Runs one tool and shapes the answer as MCP's `CallToolResult`.
fn call_tool(server: &Server, id: &Value, params: &Value, emit: &mut dyn FnMut(&Value)) -> Value {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    let fail =
        |text: String| json!({ "content": [{ "type": "text", "text": text }], "isError": true });
    let gate = &server.gate;
    let Some(entry) = tool_entry(server, &name) else {
        let names: Vec<&str> = server
            .tools
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        return fail(format!(
            "no tool {name}; the tools are: {}",
            names.join(", ")
        ));
    };
    let read_only = entry["annotations"]["readOnlyHint"]
        .as_bool()
        .unwrap_or(false);
    gate.calls.fetch_add(1, Ordering::Relaxed);
    let shown = audit_args(&name, &args);
    if let Err(e) = gate.check(&name, read_only) {
        gate.audit(&format!(
            "REFUSED {name} {shown}: {}",
            e.chars().take(80).collect::<String>()
        ));
        return fail(e);
    }
    gate.audit(&format!("call {name} {shown}"));
    let (tx, rx) = std::sync::mpsc::channel();
    let key = id.to_string();
    let canceled = Arc::new(AtomicBool::new(false));
    if let Ok(mut f) = gate.in_flight.lock() {
        f.insert(key.clone(), canceled.clone());
    }
    let _in_flight = InFlight(gate, key.clone());
    (server.run)(name.clone(), args, tx);
    let progress = params.pointer("/_meta/progressToken").cloned();
    let (start, limit) = (Instant::now(), wait_limit(&name));
    let mut last_probe = Duration::ZERO;
    let mut last_progress = Duration::ZERO;
    let answer = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(a) => break a,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                break Err("the IDE dropped the call".into());
            }
            Err(_) => {}
        }
        if canceled.load(Ordering::SeqCst) {
            break Err("canceled by the client (the IDE may still finish what it started: check get_ide_state)".into());
        }
        let t = start.elapsed();
        if t > Duration::from_secs(2) && t - last_probe > Duration::from_secs(2) {
            last_probe = t;
            if let Some(d) = probe_dialog(server) {
                break Err(d);
            }
        }
        if let Some(token) = &progress
            && t - last_progress >= Duration::from_secs(5)
        {
            last_progress = t;
            emit(
                &json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progressToken": token, "progress": t.as_secs(), "message": format!("{name} is still running ({} s)", t.as_secs()) } }),
            );
        }
        if t > limit {
            break Err(format!(
                "{name} did not answer within {} s; the IDE may be busy: get_dialog tells whether a dialog waits, get_ide_state what runs",
                limit.as_secs()
            ));
        }
    };
    let (mut text, is_error) = match answer {
        Ok(t) => (t, false),
        Err(e) => (e, true),
    };
    let max = gate.max_result.load(Ordering::Relaxed).max(1000);
    if text.len() > max && !text.starts_with(IMAGE_PREFIX) {
        let mut cut = max;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let more = text.len() - cut;
        text.truncate(cut);
        text.push_str(&format!(
            "\n[truncated: {more} more characters; ask for less: a smaller range, a filter, a path]"
        ));
    }
    gate.audit(&format!(
        "-> {name} {} {}",
        if is_error { "ERROR" } else { "ok" },
        text.chars()
            .take(100)
            .collect::<String>()
            .replace('\n', " ")
    ));
    if let Some(b64) = text.strip_prefix(IMAGE_PREFIX) {
        return json!({ "content": [{ "type": "image", "data": b64, "mimeType": "image/png" }], "isError": false });
    }
    let mut result = json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
    if !is_error
        && entry.get("outputSchema").is_some()
        && let Ok(v) = serde_json::from_str::<Value>(&text)
        && v.is_object()
    {
        result["structuredContent"] = v;
    }
    result
}

/// What an open modal dialog is, when one is (the IDE answers `get_dialog`).
fn probe_dialog(server: &Server) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    (server.run)(DIALOG_TOOL.into(), json!({}), tx);
    let text = rx.recv_timeout(Duration::from_millis(1500)).ok()?.ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    if v["open"] != true {
        return None;
    }
    let buttons: Vec<String> = v["buttons"]
        .as_array()
        .map(|b| {
            b.iter()
                .filter_map(|x| x["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if v["awaiting_user"] == true {
        return Some(format!(
            "The IDE is waiting for the USER to confirm {} in its own dialog (agents cannot answer it). Ask the user to answer it in Final Forge, then retry.",
            v["title"].as_str().unwrap_or("a tool")
        ));
    }
    Some(format!(
        "IDE is waiting on dialog \"{}\": {} Buttons: {}. Answer it with answer_dialog {{button: \"...\"}} (and text: \"...\" for an input field); get_dialog shows its fields.",
        v["title"].as_str().unwrap_or(""),
        v["message"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect::<String>(),
        buttons.join(" | ")
    ))
}

// ---- resources -----------------------------------------------------------

/// The fixed resources.
pub const RESOURCES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "ide://state",
        "state",
        "IDE state",
        "The project, open files, caret and selection, form, panes, tasks and status texts.",
        "application/json",
    ),
    (
        "ide://project/files",
        "project-files",
        "Project files",
        "The project's files (relative paths).",
        "text/plain",
    ),
    (
        "ide://form/current",
        "form",
        "Current form",
        "The form being designed as .rfm text.",
        "text/plain",
    ),
    (
        "ide://problems",
        "problems",
        "Problems",
        "The language server's and the build's errors and warnings.",
        "text/plain",
    ),
    (
        "ide://output",
        "output",
        "Output",
        "What the running (or last) program printed.",
        "text/plain",
    ),
    (
        "ide://commands",
        "commands",
        "Commands",
        "Every IDE command: id, caption, menu path, key, checked, enabled.",
        "application/json",
    ),
    (
        "ide://templates",
        "templates",
        "Project templates",
        "The New Items templates by language (key, caption, language).",
        "application/json",
    ),
    (
        "ide://docs/mcp",
        "docs-mcp",
        "MCP guide",
        "How agents use Final Forge over MCP.",
        "text/markdown",
    ),
    (
        "ide://docs/ccl",
        "docs-ccl",
        "CCL guide",
        "How to write a GUI program with CCL.",
        "text/markdown",
    ),
];

fn resource_list() -> Vec<Value> {
    RESOURCES.iter().map(|(uri, name, title, description, mime)| json!({ "uri": uri, "name": name, "title": title, "description": description, "mimeType": mime })).collect()
}

fn read_resource(server: &Server, params: &Value) -> Result<Value, Value> {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let bad = |m: String| json!({ "code": -32002, "message": m });
    server.gate.check("resources/read", true).map_err(bad)?;
    if let Some(tool) = resource_tool(&uri) {
        server.gate.check(tool, true).map_err(bad)?;
    }
    let mime = RESOURCES
        .iter()
        .find(|r| r.0 == uri)
        .map_or("text/plain", |r| r.4);
    let text = if uri == "ide://docs/mcp" {
        include_str!("../../../../docs/src/guides/mcp.markdown").to_string()
    } else {
        let (tx, rx) = std::sync::mpsc::channel();
        (server.run)(RESOURCE_TOOL.into(), json!({ "uri": uri }), tx);
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(t)) => t,
            Ok(Err(e)) => return Err(bad(format!("{uri}: {e}"))),
            Err(_) => {
                return Err(bad(format!(
                    "{uri}: the IDE did not answer (a dialog may be open: get_dialog)"
                )));
            }
        }
    };
    server.gate.audit(&format!("resource {uri}"));
    Ok(json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] }))
}

// ---- prompts -------------------------------------------------------------

const PROMPTS: &[(&str, &str, &str, &str)] = &[
    (
        "new_form_app",
        "New form app",
        "Make a GUI application with a form, controls and event handlers.",
        "Make a new Final Forge GUI application: call list_templates, then new_project (template \"application\") in the folder {folder}. Open its form with get_form, add the controls the program needs with designer_command (new Button, set Caption, handler OnClick...), edit the handlers in the unit with edit_file, build, read get_diagnostics until it is clean, run it, and show the result with screenshot. The program should: {what}",
    ),
    (
        "debug_failing_test",
        "Debug a failing test",
        "Find why a test fails and fix it.",
        "Run run_tests, read test_results, find the cause (read_file, lsp_references), set a breakpoint with debug_set_breakpoint if reading is not enough, start the test under the debugger with run_command (id Test.DebugTest or the Test menu command found with list_commands), read debug_stack and debug_evaluate, fix the code with edit_file, run_tests again. The failing test: {test}",
    ),
    (
        "add_database_connection",
        "Add a database connection",
        "Connect a database and look at its schema.",
        "Use list_commands (filter \"database\") and run_command to open the Database Explorer's New Connection dialog; fill it with get_dialog / answer_dialog (text and button), or get_ui_tree / ui_type / ui_click. Test the connection, then open the schema. Connection: {connection}",
    ),
    (
        "review_my_changes",
        "Review uncommitted changes",
        "Read the diff and report problems.",
        "Call git_status and git_diff, read the changed files, run run_clippy and run_tests, and report bugs and risks per file. Do not change anything unless asked.",
    ),
];

fn prompt_list() -> Vec<Value> {
    let args = |name: &str| -> Vec<Value> {
        let text = PROMPTS.iter().find(|p| p.0 == name).map_or("", |p| p.3);
        let mut out = Vec::new();
        for a in ["folder", "what", "test", "connection"] {
            if text.contains(&format!("{{{a}}}")) {
                out.push(
                    json!({ "name": a, "description": format!("The {a}."), "required": false }),
                );
            }
        }
        out
    };
    PROMPTS.iter().map(|(name, title, description, _)| json!({ "name": name, "title": title, "description": description, "arguments": args(name) })).collect()
}

fn get_prompt(params: &Value) -> Result<Value, Value> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Some((_, _, description, text)) = PROMPTS.iter().find(|p| p.0 == name) else {
        return Err(
            json!({ "code": -32602, "message": format!("no prompt {name}; the prompts are: {}", PROMPTS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")) }),
        );
    };
    let mut text = text.to_string();
    for a in ["folder", "what", "test", "connection"] {
        let v = params
            .pointer(&format!("/arguments/{a}"))
            .and_then(Value::as_str)
            .unwrap_or("(ask the user)");
        text = text.replace(&format!("{{{a}}}"), v);
    }
    Ok(
        json!({ "description": description, "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] }),
    )
}

// ---- the client side (the stdio bridge, tests) ---------------------------

/// POSTs `body` to the IDE's server: its answer (`None`: 202, a
/// notification).
pub fn post(port: u16, body: &str) -> std::io::Result<Option<String>> {
    post_with(port, body, None)
}

/// [`post`] with a bearer token.  Answers that are event streams are read to
/// their end; the last event's data is the answer.
pub fn post_with(port: u16, body: &str, token: Option<&str>) -> std::io::Result<Option<String>> {
    post_stream(port, body, token, &mut |_| {})
}

/// [`post_with`] that hands every progress notification of an event stream to `on_event` as it
/// arrives (MCP-15).  The read waits a little longer than the server's longest call.
pub fn post_stream(
    port: u16,
    body: &str,
    token: Option<&str>,
    on_event: &mut dyn FnMut(&str),
) -> std::io::Result<Option<String>> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(32 * 60)))?;
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    write!(
        s,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let mut r = BufReader::new(s);
    let mut status = String::new();
    r.read_line(&mut status)?;
    let mut len = None;
    let mut stream = false;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse::<usize>().ok();
            }
            if k.trim().eq_ignore_ascii_case("content-type") && v.contains("event-stream") {
                stream = true;
            }
        }
    }
    if stream && status.contains(" 200 ") {
        // Events are read as they come: progress goes on at once, the last other one is the answer.
        let mut last = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                break;
            }
            if let Some(d) = line.trim_end().strip_prefix("data: ") {
                if d.contains("\"notifications/progress\"") {
                    on_event(d);
                } else {
                    last = d.to_string();
                }
            }
        }
        return Ok((!last.is_empty()).then_some(last));
    }
    let mut data = Vec::new();
    match len {
        Some(n) => {
            data.resize(n, 0);
            r.read_exact(&mut data)?;
        }
        None => {
            r.read_to_end(&mut data)?;
        }
    }
    let text = String::from_utf8_lossy(&data).to_string();
    if status.contains(" 401 ") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("401: {text}"),
        ));
    }
    if status.contains(" 202 ") || text.is_empty() {
        return Ok(None);
    }
    Ok(Some(text))
}

/// The token the IDE requires, read from the settings folder (`None`: none
/// is required).
pub fn token_from_settings() -> Option<String> {
    let cfg = crate::designer::assistant::AssistantConfig::default_file()?;
    // A settings file without the line means "required" (MCP-02).
    let on = crate::designer::assistant::AssistantConfig::load(&cfg)
        .mcp
        .require_token;
    on.then(|| {
        std::fs::read_to_string(cfg.with_file_name("mcp-token.txt"))
            .ok()
            .map(|t| t.trim().to_string())
    })
    .flatten()
    .filter(|t| !t.is_empty())
}

/// `final-forge --mcp-stdio`: newline-delimited JSON-RPC on stdin and
/// stdout, passed to the running IDE (started first when none answers).
pub fn stdio_bridge(port: u16) {
    if TcpStream::connect(("127.0.0.1", port)).is_err() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
        for _ in 0..120 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    bridge(
        port,
        token_from_settings(),
        std::io::stdin().lock(),
        std::io::stdout(),
    );
}

/// The loop of the stdio bridge: each line of `input` is a JSON-RPC message for the IDE's
/// server, its answers go to `out`, one per line.  Requests (messages with an `id`) run on
/// their own threads, so a `notifications/cancelled` or a `ping` is read while a long call
/// runs (MCP-15); notifications are passed on in order.  At the end of `input` it waits a few
/// seconds for the calls still running.
pub fn bridge(
    port: u16,
    token: Option<String>,
    input: impl BufRead,
    out: impl Write + Send + 'static,
) {
    /// Requests in flight at most; beyond it a request is handled in line.
    const MAX_IN_FLIGHT: usize = 16;
    let out = Arc::new(Mutex::new(out));
    let in_flight = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for line in input.lines() {
        let Ok(line) = line else { break };
        let line = ccl::widgetsets::text::input_line(&line).to_string();
        if line.is_empty() {
            continue;
        }
        let is_request = serde_json::from_str::<Value>(&line)
            .ok()
            .is_some_and(|v| v.get("id").is_some());
        if is_request && in_flight.load(Ordering::SeqCst) < MAX_IN_FLIGHT {
            in_flight.fetch_add(1, Ordering::SeqCst);
            let (out, token, counter) = (out.clone(), token.clone(), in_flight.clone());
            std::thread::spawn(move || {
                bridge_message(port, token.as_deref(), &line, &out);
                counter.fetch_sub(1, Ordering::SeqCst);
            });
        } else {
            bridge_message(port, token.as_deref(), &line, &out);
        }
    }
    let until = Instant::now() + Duration::from_secs(5);
    while in_flight.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Sends one message to the server and writes what comes back (progress too, as it comes).
fn bridge_message(port: u16, token: Option<&str>, line: &str, out: &Mutex<impl Write>) {
    let write_line = |text: &str| {
        if let Ok(mut o) = out.lock() {
            let _ = writeln!(o, "{text}");
            let _ = o.flush();
        }
    };
    let answer = match post_stream(port, line, token, &mut |ev| write_line(ev)) {
        Ok(a) => a,
        Err(e) => {
            let id = serde_json::from_str::<Value>(line)
                .ok()
                .and_then(|v| v.get("id").cloned());
            id.map(|id| json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":format!("Final Forge is not running on port {port} (or refused the token): {e}")}}).to_string())
        }
    };
    if let Some(a) = answer {
        write_line(&a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_name_cannot_forge_audit_lines() {
        let gate = McpGate::new();
        gate.audit(&format!(
            "client connected: {}",
            clean_client_name("x\n[MCP] 12:00:00 call evil")
        ));
        gate.audit("a\r\nb");
        let p = gate.pending_log.lock().unwrap();
        assert!(p.iter().all(|l| !l.contains('\n') && !l.contains('\r')));
        assert_eq!(clean_client_name(&"n".repeat(100)).len(), 40);
    }

    #[test]
    fn typed_text_is_not_logged() {
        let typed = audit_args("ui_type", &json!({"text": "hunter2"}));
        assert!(!typed.contains("hunter2"), "{typed}");
        let w = audit_args("write_file", &json!({"path": "a", "content": "SECRET"}));
        assert!(w.contains("\"a\"") && !w.contains("SECRET"), "{w}");
    }

    #[test]
    fn hosts_and_resources_map_to_their_checks() {
        assert!(!host_allowed(Some("evil.example:7457")));
        assert!(host_allowed(Some("127.0.0.1:7457")) && host_allowed(Some("localhost")));
        assert!(host_allowed(Some("[::1]:7457")) && host_allowed(None));
        assert_eq!(resource_tool("ide://output"), Some("get_output"));
        assert_eq!(resource_tool("ide://document/a.rs"), Some("read_file"));
    }

    #[test]
    fn civil_from_days_converts_epoch_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
    }

    fn echo_server(gate: Arc<McpGate>) -> u16 {
        echo_server_with(gate, Arc::default())
    }

    /// As `echo_server`; `slow_started` is set once a `slow` call is in flight.
    fn echo_server_with(gate: Arc<McpGate>, slow_started: Arc<AtomicBool>) -> u16 {
        let run: ToolRunner = Arc::new(move |name, args, tx| {
            if name == "slow" {
                slow_started.store(true, Ordering::SeqCst);
                // Answers late, as a build does: the runner itself returns at once.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(30));
                    let _ = tx.send(Ok("late".into()));
                });
                return;
            }
            let _ = tx.send(match name.as_str() {
                "echo" => Ok(args["text"].as_str().unwrap_or_default().to_string()),
                "change" => Ok("changed".into()),
                "state" => Ok(r#"{"a":1}"#.into()),
                "shot" => Ok(format!("{IMAGE_PREFIX}AAAA")),
                n if n == DIALOG_TOOL => Ok(r#"{"open":true,"title":"Delete?","message":"Really?","buttons":[{"name":"&Yes"},{"name":"&No"}]}"#.into()),
                n if n == RESOURCE_TOOL => Ok(format!("resource {}", args["uri"].as_str().unwrap_or_default())),
                _ => Err("no such tool".into()),
            });
        });
        let tools = vec![
            json!({"name":"echo","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}),
            json!({"name":"change","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":false}}),
            json!({"name":"state","inputSchema":{"type":"object"},"outputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}),
            json!({"name":"shot","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}),
            json!({"name":"slow","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}),
        ];
        serve_gated(0, tools, run, gate).unwrap()
    }

    fn wait_until(flag: &AtomicBool) {
        let t0 = Instant::now();
        while !flag.load(Ordering::SeqCst) {
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "the slow call never started"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn call(port: u16, token: Option<&str>, body: &str) -> Value {
        serde_json::from_str(&post_with(port, body, token).unwrap().unwrap()).unwrap()
    }

    fn tool(port: u16, name: &str, args: Value) -> Value {
        call(port, None, &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string())["result"].clone()
    }

    #[test]
    fn the_server_answers_initialize_list_and_calls() {
        let gate = McpGate::new();
        let port = echo_server(gate.clone());
        let init = post(port, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"t"}}}"#).unwrap().unwrap();
        assert!(
            init.contains("\"protocolVersion\":\"2025-03-26\"")
                && init.contains("final-forge")
                && init.contains("resources"),
            "{init}"
        );
        assert_eq!(*gate.client.lock().unwrap(), "t");
        assert_eq!(
            post(
                port,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .unwrap(),
            None
        );
        let list = post(port, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .unwrap()
            .unwrap();
        assert!(list.contains("\"echo\""), "{list}");
        let r = tool(port, "echo", json!({"text":"hi"}));
        assert_eq!(r["content"][0]["text"], "hi");
        assert_eq!(r["isError"], false);
        // Unknown tools say which exist; images and structured results are shaped.
        assert!(
            tool(port, "nope", json!({}))["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("echo")
        );
        assert_eq!(tool(port, "shot", json!({}))["content"][0]["type"], "image");
        assert_eq!(tool(port, "state", json!({}))["structuredContent"]["a"], 1);
    }

    #[test]
    fn only_json_from_no_web_page_is_served() {
        let gate = McpGate::new();
        let port = echo_server(gate.clone());
        let status = |headers: &str| {
            let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(
                s,
                "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut line = String::new();
            BufReader::new(s).read_line(&mut line).unwrap();
            line.split(' ').nth(1).unwrap().to_string()
        };
        let json = "Content-Type: application/json\r\n";
        assert_eq!(status(json), "200");
        assert_eq!(
            status("content-type: Application/JSON; charset=utf-8\r\n"),
            "200"
        );
        // What a page can send without asking the server first.
        for t in [
            "text/plain",
            "application/x-www-form-urlencoded",
            "application/jsonx",
        ] {
            assert_eq!(status(&format!("Content-Type: {t}\r\n")), "415", "{t}");
        }
        assert_eq!(status(""), "415");
        for o in [
            "https://evil.example",
            "http://localhost:3000",
            "http://[::1]:3000",
            "null",
        ] {
            assert_eq!(status(&format!("{json}Origin: {o}\r\n")), "403", "{o}");
        }
        *gate.origins.write().unwrap() = vec!["http://localhost:3000/".into()];
        assert_eq!(
            status(&format!("{json}Origin: http://localhost:3000\r\n")),
            "200"
        );
        assert_eq!(
            status(&format!("{json}Origin: http://localhost:3001\r\n")),
            "403"
        );
    }

    #[test]
    fn the_token_pause_read_only_and_lists_gate_calls() {
        let gate = McpGate::new();
        *gate.token.write().unwrap() = Some("s3cret".into());
        let port = echo_server(gate.clone());
        let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        assert!(post_with(port, list, None).is_err(), "no token: refused");
        assert!(post_with(port, list, Some("wrong!")).is_err());
        assert!(
            post_with(port, list, Some("s3cret"))
                .unwrap()
                .unwrap()
                .contains("echo")
        );
        *gate.token.write().unwrap() = None;
        gate.read_only.store(true, Ordering::Relaxed);
        assert_eq!(tool(port, "echo", json!({"text":"x"}))["isError"], false);
        let r = tool(port, "change", json!({}));
        assert!(
            r["isError"] == true
                && r["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("read-only"),
            "{r}"
        );
        gate.read_only.store(false, Ordering::Relaxed);
        assert_eq!(tool(port, "change", json!({}))["isError"], false);
        gate.deny.write().unwrap().push("change".into());
        assert!(
            tool(port, "change", json!({}))["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("deny list")
        );
        gate.deny.write().unwrap().clear();
        gate.allow.write().unwrap().push("echo".into());
        assert!(
            tool(port, "change", json!({}))["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("allow list")
        );
        gate.allow.write().unwrap().clear();
        gate.paused.store(true, Ordering::Relaxed);
        assert!(
            tool(port, "echo", json!({"text":"x"}))["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("paused")
        );
        gate.paused.store(false, Ordering::Relaxed);
        gate.per_minute.store(2, Ordering::Relaxed);
        tool(port, "echo", json!({"text":"1"}));
        tool(port, "echo", json!({"text":"2"}));
        assert!(
            tool(port, "echo", json!({"text":"3"}))["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Rate limit")
        );
        let log = gate.pending_log.lock().unwrap().join("\n");
        assert!(
            log.contains("REFUSED change") && log.contains("call echo"),
            "{log}"
        );
    }

    #[test]
    fn a_missing_token_file_does_not_open_the_server() {
        // MCP-09: what the IDE sets when `mcp-token.txt` cannot be made: a token
        // no header can carry, so every request is refused (no token is not "open").
        let gate = McpGate::new();
        *gate.token.write().unwrap() = Some("\0no token".into());
        let port = echo_server(gate);
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        assert!(
            post_with(port, body, None)
                .unwrap_err()
                .to_string()
                .contains("401")
        );
        assert!(post_with(port, body, Some("")).is_err());
        assert!(post_with(port, body, Some("no token")).is_err());
    }

    #[test]
    fn a_late_cancel_does_not_hit_the_next_call() {
        // MCP-16: a cancel for a call that is not running is ignored.
        let port = echo_server(McpGate::new());
        post(
            port,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
        )
        .unwrap();
        let r = tool(port, "echo", json!({"text": "hi"}));
        assert_eq!(r["content"][0]["text"], "hi", "{r}");
    }

    #[test]
    fn a_stopped_server_refuses_connections() {
        // MCP-17
        let run: ToolRunner = Arc::new(|_, _, tx| {
            let _ = tx.send(Ok("ok".into()));
        });
        let h = serve_handle(0, vec![], run, McpGate::new()).unwrap();
        let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
        assert!(post(h.port, list).unwrap().is_some());
        h.shutdown();
        let t0 = Instant::now();
        while TcpStream::connect(("127.0.0.1", h.port)).is_ok() {
            assert!(t0.elapsed() < Duration::from_secs(2), "still listening");
            std::thread::sleep(Duration::from_millis(20));
        }
        // And the port can be bound again.
        assert!(TcpListener::bind(("127.0.0.1", h.port)).is_ok());
    }

    fn raw(port: u16, bytes: &[u8]) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = s.write_all(bytes);
        let mut answer = Vec::new();
        let _ = s.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).to_string()
    }

    #[test]
    fn an_endless_header_line_is_refused() {
        // MCP-18: no newline in 64 KiB: answered 431, the connection closed.
        let port = echo_server(McpGate::new());
        let mut junk = b"POST /mcp HTTP/1.1\r\nX-Junk: ".to_vec();
        junk.extend(std::iter::repeat_n(b'a', 64 << 10));
        let answer = raw(port, &junk);
        assert!(answer.starts_with("HTTP/1.1 431 "), "{answer}");
        // Too many headers too.
        let mut many = b"POST /mcp HTTP/1.1\r\n".to_vec();
        for i in 0..200 {
            many.extend(format!("X-{i}: v\r\n").bytes());
        }
        many.extend(b"\r\n");
        assert!(raw(port, &many).starts_with("HTTP/1.1 431 "));
    }

    #[test]
    fn a_chunked_body_is_served_or_refused_cleanly() {
        // MCP-18: refused with 411 and the connection closed (its chunks are not a next request).
        let port = echo_server(McpGate::new());
        let answer = raw(
            port,
            b"POST /mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
        );
        assert!(answer.starts_with("HTTP/1.1 411 "), "{answer}");
        assert_eq!(answer.matches("HTTP/1.1").count(), 1, "{answer}");
    }

    #[test]
    fn too_many_connections_get_503() {
        // MCP-18
        let port = echo_server(McpGate::new());
        let held: Vec<TcpStream> = (0..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
            .collect();
        let answer = raw(port, b"");
        assert!(answer.starts_with("HTTP/1.1 503 "), "{answer}");
        drop(held);
    }

    #[test]
    fn the_bridge_answers_a_cancel_during_a_long_call() {
        // MCP-15: the cancel is read while the slow call runs.
        struct Sink(Arc<Mutex<Vec<u8>>>);
        impl Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let started = Arc::new(AtomicBool::new(false));
        let port = echo_server_with(McpGate::new(), started.clone());
        let (reader, mut writer) = std::io::pipe().unwrap();
        let out = Arc::new(Mutex::new(Vec::new()));
        let sink = Sink(out.clone());
        let h = std::thread::spawn(move || bridge(port, None, BufReader::new(reader), sink));
        let t0 = Instant::now();
        writeln!(
            writer,
            r#"{{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{{"name":"slow","arguments":{{}}}}}}"#
        )
        .unwrap();
        wait_until(&started);
        writeln!(
            writer,
            r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":7}}}}"#
        )
        .unwrap();
        while !String::from_utf8_lossy(&out.lock().unwrap()).contains("canceled") {
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "no answer to the cancel"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(writer);
        h.join().unwrap();
    }

    #[test]
    fn an_unauthorized_body_is_not_read() {
        let gate = McpGate::new();
        *gate.token.write().unwrap() = Some("s3cret".into());
        let port = echo_server(gate);
        // A huge body that never comes: refused at once from the headers.
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nContent-Length: 1000000000\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        assert!(
            answer.starts_with("HTTP/1.1 401 ") && answer.contains("Connection: close"),
            "{answer}"
        );
    }

    #[test]
    fn resources_prompts_and_a_waiting_dialog_are_served() {
        let port = echo_server(McpGate::new());
        let res = call(
            port,
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
        );
        assert!(
            res["result"]["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["uri"] == "ide://state")
        );
        let read = call(
            port,
            None,
            r#"{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"ide://document/src/main.rs"}}"#,
        );
        assert_eq!(
            read["result"]["contents"][0]["text"],
            "resource ide://document/src/main.rs"
        );
        let p = call(
            port,
            None,
            r#"{"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"new_form_app","arguments":{"what":"adds two numbers"}}}"#,
        );
        assert!(
            p["result"]["messages"][0]["content"]["text"]
                .as_str()
                .unwrap()
                .contains("adds two numbers")
        );
        assert!(
            call(
                port,
                None,
                r#"{"jsonrpc":"2.0","id":4,"method":"prompts/list"}"#
            )["result"]["prompts"]
                .as_array()
                .unwrap()
                .len()
                >= 3
        );
        // A call that never answers while a dialog is open says so after a few seconds.
        let t = Instant::now();
        let r = tool(port, "slow", json!({}));
        assert!(
            r["isError"] == true
                && r["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("waiting on dialog \"Delete?\""),
            "{r}"
        );
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_cancelled_call_returns() {
        let started = Arc::new(AtomicBool::new(false));
        let port = echo_server_with(McpGate::new(), started.clone());
        // The dialog probe would answer first, so cancel at once.
        let h = std::thread::spawn(move || tool(port, "slow", json!({})));
        wait_until(&started);
        post(
            port,
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
        )
        .unwrap();
        let r = h.join().unwrap();
        assert!(
            r["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("canceled"),
            "{r}"
        );
    }
}
