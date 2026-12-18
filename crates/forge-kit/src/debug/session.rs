//! A debug session over a [`DapClient`]: the handshake (`initialize`,
//! `launch` or `attach`, the breakpoints when the adapter says
//! `initialized`, `configurationDone`), the program's state, and typed
//! requests and events for the UI.  UI agnostic: the IDE calls
//! [`DebugSession::poll`] when the `notify` callback fires and reacts to
//! the [`SessionEvent`]s.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::adapters::{Adapter, AdapterKind};
use super::breakpoints::SourceBreakpoint;
use super::dap::{DapClient, DapMessage};

/// How a session starts.
#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub adapter: Adapter,
    /// `launch` the program or `attach` to a process.
    pub attach: bool,
    /// The `launch`/`attach` arguments (the language's
    /// [`crate::lang::debug::DebugSupport`] makes them).
    pub arguments: Value,
    /// Where the adapter runs.
    pub cwd: Option<PathBuf>,
    /// Function breakpoints set from the start (`rust_panic`).
    pub function_breakpoints: Vec<String>,
    /// Exception filters to turn on (those the adapter offers).
    pub exception_filters: Vec<String>,
    /// The adapter runs inside WSL: breakpoint paths go to it as
    /// `/mnt/c/...` and the stack's paths come back as Windows paths.
    pub path_map: Option<crate::remote::PathMap>,
    /// More exception filters the user turned on (Exception Settings),
    /// with a condition where the adapter takes one.
    pub exception_options: Vec<(String, Option<String>)>,
    /// The user's function breakpoints (New Breakpoint > Function
    /// Breakpoint), set after the panic ones.
    pub user_function_breakpoints: Vec<FunctionBreakpoint>,
}

/// A breakpoint on a function by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionBreakpoint {
    pub name: String,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

impl FunctionBreakpoint {
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "name": self.name });
        if let Some(c) = &self.condition {
            v["condition"] = json!(c);
        }
        if let Some(c) = &self.hit_condition {
            v["hitCondition"] = json!(c);
        }
        v
    }
}

/// An exception filter the adapter offers (`exceptionBreakpointFilters`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionFilter {
    pub filter: String,
    pub label: String,
    pub description: Option<String>,
    /// On unless the user says otherwise (the adapter's default).
    pub default: bool,
    pub supports_condition: bool,
    pub condition_description: Option<String>,
}

impl ExceptionFilter {
    pub fn from_json(v: &Value) -> Option<ExceptionFilter> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(ExceptionFilter {
            filter: s("filter")?,
            label: s("label").unwrap_or_default(),
            description: s("description"),
            default: v.get("default").and_then(Value::as_bool).unwrap_or(false),
            supports_condition: v
                .get("supportsCondition")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            condition_description: s("conditionDescription"),
        })
    }
}

/// Where Set Next Statement can go (`gotoTargets`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GotoTarget {
    pub id: i64,
    pub label: String,
    /// 1-based.
    pub line: usize,
}

/// A module (an executable or a library) loaded in the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub version: Option<String>,
    /// "Symbols loaded", "No symbols"...
    pub symbol_status: Option<String>,
    pub address_range: Option<String>,
}

impl Module {
    fn from_json(v: &Value) -> Option<Module> {
        let s = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.is_empty())
        };
        let id = match v.get("id")? {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        Some(Module {
            id,
            name: s("name").unwrap_or_default(),
            path: s("path"),
            version: s("version"),
            symbol_status: s("symbolStatus"),
            address_range: s("addressRange"),
        })
    }
}

/// One disassembled instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instruction {
    /// The address as the adapter writes it (`0x00007FF6...`).
    pub address: String,
    /// The instruction's bytes in hex (`48 89 5c 24 08`).
    pub bytes: Option<String>,
    pub text: String,
    pub symbol: Option<String>,
    /// The source line it belongs to (1-based).
    pub path: Option<PathBuf>,
    pub line: Option<usize>,
}

impl Instruction {
    fn from_json(v: &Value) -> Option<Instruction> {
        let s = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.is_empty())
        };
        let path = v
            .get("location")
            .and_then(|l| l.get("path"))
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        Some(Instruction {
            address: s("address")?,
            bytes: s("instructionBytes"),
            text: s("instruction").unwrap_or_default(),
            symbol: s("symbol"),
            path,
            line: v
                .get("line")
                .and_then(Value::as_u64)
                .filter(|l| *l > 0)
                .map(|l| l as usize),
        })
    }

    /// The address as a number.
    pub fn address_value(&self) -> Option<u64> {
        parse_address(&self.address)
    }
}

/// LSPDBG-27: a Windows NTSTATUS exit code as hex plus its common name.
fn ntstatus_text(code: i64) -> Option<String> {
    let c = code as u32;
    if c < 0x8000_0000 {
        return None;
    }
    let name = match c {
        0xC000_0005 => " (access violation)",
        0xC000_00FD => " (stack overflow)",
        0xC000_0409 => " (stack buffer overrun / abort)",
        0xC000_013A => " (Ctrl+C)",
        0x8000_0003 => " (breakpoint)",
        _ => "",
    };
    Some(format!("0x{c:08X}{name}"))
}

/// An exit code as people know it: NTSTATUS codes in hex on Windows, decimal elsewhere.
pub fn exit_code_text(code: i64) -> String {
    if cfg!(windows)
        && let Some(t) = ntstatus_text(code)
    {
        return t;
    }
    code.to_string()
}

/// `0x1f`, `1F`, `0x0000_7ff6` as a number.
pub fn parse_address(s: &str) -> Option<u64> {
    let t = s.trim().replace(['_', '`'], "");
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(&t);
    u64::from_str_radix(t, 16).ok()
}

/// Bytes read from the program's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryBlock {
    pub address: u64,
    pub data: Vec<u8>,
    /// Bytes after `data` that could not be read.
    pub unreadable: u64,
}

/// What `dataBreakpointInfo` said about a variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataBreakpointInfo {
    /// `None`: no data breakpoint can watch it (`description` says why).
    pub data_id: Option<String>,
    pub description: String,
    pub access_types: Vec<String>,
}

/// A data breakpoint to set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataBreakpoint {
    pub data_id: String,
    /// `write` (Break When Value Changes), `read`, `readWrite`.
    pub access_type: String,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

/// A completion of the Debug Console's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    /// What to insert (else the label).
    pub text: Option<String>,
    pub kind: Option<String>,
    /// Where it goes: the 0-based column it replaces from, and how many
    /// characters (else the word before the caret).
    pub start: Option<usize>,
    pub length: Option<usize>,
}

/// Decodes standard base64 (padding optional); `None` on a bad character.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Encodes `data` as standard base64 (`writeMemory`, the fake adapter's
/// `readMemory`).
pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// The handshake runs.
    Starting,
    Running,
    Stopped,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackFrame {
    pub id: i64,
    pub can_restart: Option<bool>,
    pub name: String,
    /// The source file, when the frame has one.
    pub path: Option<PathBuf>,
    /// 1-based (0: unknown).
    pub line: usize,
    pub column: usize,
    /// Where its code is (`instructionPointerReference`): the
    /// Disassembly's start.
    pub instruction_pointer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub reference: i64,
    pub expensive: bool,
    pub named_variables: Option<u64>,
    pub indexed_variables: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub type_name: Option<String>,
    /// Non-zero: it has children (`variables` with this reference).
    pub reference: i64,
    /// The expression that names it (for Add Watch).
    pub evaluate_name: Option<String>,
    /// The memory it points to or lives in (View Memory).
    pub memory_reference: Option<String>,
    pub named_variables: Option<u64>,
    pub indexed_variables: Option<u64>,
}

impl Variable {
    fn from_json(v: &Value, value_key: &str) -> Variable {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Variable {
            name: s("name").unwrap_or_default(),
            value: s(value_key).unwrap_or_default(),
            type_name: s("type").filter(|t| !t.is_empty()),
            reference: v
                .get("variablesReference")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            evaluate_name: s("evaluateName"),
            memory_reference: s("memoryReference").filter(|m| !m.is_empty()),
            named_variables: v.get("namedVariables").and_then(Value::as_u64),
            indexed_variables: v.get("indexedVariables").and_then(Value::as_u64),
        }
    }
}

/// What the adapter said about one requested breakpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakpointResult {
    /// The adapter's id (for `breakpoint` events).
    pub adapter_id: Option<i64>,
    pub verified: bool,
    /// Where it went (1-based), when the adapter moved it.
    pub line: Option<usize>,
    pub message: Option<String>,
}

impl BreakpointResult {
    fn from_json(v: &Value) -> BreakpointResult {
        BreakpointResult {
            adapter_id: v.get("id").and_then(Value::as_i64),
            verified: v.get("verified").and_then(Value::as_bool).unwrap_or(false),
            line: v.get("line").and_then(Value::as_u64).map(|l| l as usize),
            message: v.get("message").and_then(Value::as_str).map(str::to_string),
        }
    }
}

/// What happened in the session.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// The handshake is done: the program runs.
    Started,
    Running,
    Invalidated,
    Stopped {
        thread_id: Option<i64>,
        reason: String,
        text: Option<String>,
        hit_breakpoints: Vec<i64>,
    },
    Threads(Vec<Thread>),
    Stack {
        thread_id: i64,
        frames: Vec<StackFrame>,
    },
    Scopes {
        frame_id: i64,
        scopes: Vec<Scope>,
    },
    /// The children of a `variables` request made with `tag`.
    Variables {
        tag: u64,
        variables: Vec<Variable>,
    },
    /// An `evaluate` made with `tag`: its value, or why not.
    Evaluated {
        tag: u64,
        result: Result<Variable, String>,
    },
    /// The answer to `setBreakpoints` for `path`, in the order sent.
    BreakpointsSet {
        path: PathBuf,
        results: Vec<BreakpointResult>,
    },
    /// A `breakpoint` event (the adapter placed or moved one later).
    BreakpointChanged(BreakpointResult),
    /// Program or debugger output (`stdout`, `stderr`, `console`).
    Output {
        category: String,
        text: String,
    },
    /// The program's exit code.
    Exited(Option<i64>),
    /// The session is over (the program ended, or the adapter went away):
    /// why.
    Ended(String),
    /// A request failed (`launch`, a step): the adapter's message.
    Failed {
        command: String,
        message: String,
    },
    VariablesFailed {
        tag: u64,
        message: String,
    },
    /// The adapter's capabilities arrived or changed.
    Capabilities,
    /// `gotoTargets` with `tag`: where the program can go on.
    GotoTargets {
        tag: u64,
        result: Result<Vec<GotoTarget>, String>,
    },
    /// `setVariable`/`setExpression` with `tag`: the new value.
    VariableSet {
        tag: u64,
        result: Result<Variable, String>,
    },
    /// The answer to `modules`.
    Modules(Vec<Module>),
    /// A `module` event (`new`, `changed`, `removed`).
    ModuleChanged {
        reason: String,
        module: Module,
    },
    Disassembly {
        tag: u64,
        result: Result<Vec<Instruction>, String>,
    },
    Memory {
        tag: u64,
        result: Result<MemoryBlock, String>,
    },
    /// `writeMemory` with `tag`: how many bytes were written, or why not.
    MemoryWritten {
        tag: u64,
        result: Result<u64, String>,
    },
    DataBreakpointInfo {
        tag: u64,
        result: Result<DataBreakpointInfo, String>,
    },
    /// The answer to `setDataBreakpoints`, in the order sent.
    DataBreakpointsSet(Vec<BreakpointResult>),
    /// The answer to `setInstructionBreakpoints`, in the order sent.
    InstructionBreakpointsSet(Vec<BreakpointResult>),
    /// The answer to `setFunctionBreakpoints` for the user's function
    /// breakpoints (the panic ones left out), in the order sent.
    FunctionBreakpointsSet(Vec<BreakpointResult>),
    Completions {
        tag: u64,
        items: Vec<CompletionItem>,
    },
    /// `goto` was done: the program is at its new place (the stack is
    /// asked for again).
    Moved,
}

/// How a `variables` request was paged, so a failure can be retried unpaged.
#[derive(Clone, Debug)]
enum VarWindow {
    /// Not paged.
    None,
    /// Sent with `start`/`count`; some adapters (GDB) fail when the window
    /// reaches past the real child count.
    Paged {
        reference: i64,
        filter: Option<String>,
        start: u64,
        count: u64,
    },
    /// The unpaged retry of a failed window; the reply is cut to it.
    Retried { start: u64, count: u64 },
}

/// What a request in flight was for.
#[derive(Clone, Debug)]
enum Pending {
    Initialize,
    Launch,
    /// With how many were sent, as are the other lists of breakpoints.
    SetBreakpoints(PathBuf, usize),
    FunctionBreakpoints(usize),
    Configuration,
    Threads,
    Stack(i64),
    Scopes(i64),
    Variables(u64, VarWindow),
    Evaluate(u64),
    Control,
    Resume,
    Disconnect,
    GotoTargets(u64),
    SetVariable(u64),
    Modules,
    Disassemble(u64),
    ReadMemory(u64),
    WriteMemory(u64, usize),
    DataInfo(u64),
    DataBreakpoints(usize),
    InstructionBreakpoints(usize),
    Completions(u64),
    Goto,
}

/// A debug session.  See the module docs.
pub struct DebugSession {
    client: DapClient,
    config: SessionConfig,
    state: SessionState,
    caps: Value,
    pending: HashMap<i64, Pending>,
    /// Breakpoints to send at `initialized` (then sent as they change).
    breakpoints: Vec<(PathBuf, Vec<SourceBreakpoint>)>,
    function_breakpoints: Vec<String>,
    configured: bool,
    stopped_thread: Option<i64>,
    /// The program's exit code, once it said.
    exit_code: Option<i64>,
    /// The adapter's ids of the function breakpoints (a stop at one of
    /// them is a panic).
    function_ids: Vec<i64>,
    /// The adapter's ids of the user's function breakpoints.
    user_function_ids: Vec<i64>,
    user_function_breakpoints: Vec<FunctionBreakpoint>,
    exception_options: Vec<(String, Option<String>)>,
    /// The data breakpoints (sent as they change).
    data_breakpoints: Vec<DataBreakpoint>,
    data_ids: Vec<i64>,
    /// The adapter's ids of the instruction breakpoints.
    instruction_ids: Vec<i64>,
    /// Steps and Continue run the stopped thread only (when the adapter
    /// can).
    pub single_thread: bool,
    /// The breakpoint capabilities whose lack was reported.
    warned: Vec<&'static str>,
    /// Events of the session's own, for the next [`DebugSession::poll`].
    notices: Vec<SessionEvent>,
}

impl DebugSession {
    /// Starts the adapter and the handshake.
    pub fn start(
        config: SessionConfig,
        breakpoints: Vec<(PathBuf, Vec<SourceBreakpoint>)>,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<DebugSession> {
        let a = &config.adapter;
        // CodeLLDB's program shares the adapter's stdout: DAP goes over TCP.
        let client = match a.kind {
            AdapterKind::CodeLldb | AdapterKind::DelveDap => {
                let kind = a.kind;
                DapClient::spawn_tcp_with(
                    &a.program,
                    &a.args,
                    config.cwd.as_deref(),
                    notify,
                    &move |port| kind.listen_args(port).unwrap_or_default(),
                )?
            }
            _ => DapClient::spawn(&a.program, &a.args, config.cwd.as_deref(), notify)?,
        };
        Ok(DebugSession::with_client(client, config, breakpoints))
    }

    /// A session over a connected client (tests, sockets).
    pub fn with_client(
        mut client: DapClient,
        config: SessionConfig,
        breakpoints: Vec<(PathBuf, Vec<SourceBreakpoint>)>,
    ) -> DebugSession {
        let seq = client.request(
            "initialize",
            json!({
                "clientID": "final-forge",
                "clientName": "Final Forge",
                "adapterID": config.adapter.kind.adapter_id(),
                "locale": "en",
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "pathFormat": "path",
                "supportsVariableType": true,
                "supportsMemoryReferences": true,
                "supportsVariablePaging": true,
                "supportsRunInTerminalRequest": false,
                "supportsProgressReporting": false,
                "supportsInvalidatedEvent": true,
            }),
        );
        let function_breakpoints = config.function_breakpoints.clone();
        let user_function_breakpoints = config.user_function_breakpoints.clone();
        let exception_options = config.exception_options.clone();
        let mut pending = HashMap::new();
        pending.insert(seq, Pending::Initialize);
        DebugSession {
            client,
            config,
            state: SessionState::Starting,
            caps: Value::Null,
            pending,
            breakpoints,
            function_breakpoints,
            configured: false,
            stopped_thread: None,
            exit_code: None,
            function_ids: Vec::new(),
            user_function_ids: Vec::new(),
            user_function_breakpoints,
            exception_options,
            data_breakpoints: Vec::new(),
            data_ids: Vec::new(),
            instruction_ids: Vec::new(),
            single_thread: false,
            warned: Vec::new(),
            notices: Vec::new(),
        }
    }

    /// The adapter's `initialize` answer (and later `capabilities`).
    pub fn capabilities(&self) -> &Value {
        &self.caps
    }

    /// The exception filters the adapter offers.
    pub fn exception_filters(&self) -> Vec<ExceptionFilter> {
        self.caps
            .get("exceptionBreakpointFilters")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(ExceptionFilter::from_json).collect())
            .unwrap_or_default()
    }

    pub fn state(&self) -> SessionState {
        self.state
    }
    pub fn adapter(&self) -> &Adapter {
        &self.config.adapter
    }
    pub fn kind(&self) -> AdapterKind {
        self.config.adapter.kind
    }
    pub fn is_attach(&self) -> bool {
        self.config.attach
    }
    /// The thread that stopped last.
    pub fn stopped_thread(&self) -> Option<i64> {
        self.stopped_thread
    }
    /// A capability from the adapter's `initialize` answer.
    pub fn supports(&self, cap: &str) -> bool {
        self.caps.get(cap).and_then(Value::as_bool).unwrap_or(false)
    }
    /// Whether a poll is due.
    pub fn poll_pending(&self) -> bool {
        self.client.poll_pending()
    }

    fn request(&mut self, command: &str, args: Value, why: Pending) -> i64 {
        let seq = self.client.request(command, args);
        self.pending.insert(seq, why);
        seq
    }

    /// Advances the session with what the adapter sent.
    pub fn poll(&mut self) -> Vec<SessionEvent> {
        let mut out = Vec::new();
        for m in self.client.poll() {
            self.handle(m, &mut out);
        }
        out.append(&mut self.notices);
        out
    }

    fn handle(&mut self, m: DapMessage, out: &mut Vec<SessionEvent>) {
        match m {
            DapMessage::Response {
                request_seq,
                command,
                success,
                message,
                body,
            } => {
                let why = self.pending.remove(&request_seq);
                let failed = |out: &mut Vec<SessionEvent>| {
                    let text = message
                        .clone()
                        .or_else(|| {
                            body.get("error")
                                .and_then(|e| e.get("format"))
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .unwrap_or_else(|| format!("{command} failed"));
                    out.push(SessionEvent::Failed {
                        command: command.clone(),
                        message: text,
                    });
                };
                // What became of the `sent` breakpoints of a request: a refused one placed none.
                let placed = |sent: usize| -> Vec<BreakpointResult> {
                    if !success {
                        let refused = BreakpointResult {
                            adapter_id: None,
                            verified: false,
                            line: None,
                            message: Some(error_text(&message, &body, "the debugger refused it")),
                        };
                        return vec![refused; sent];
                    }
                    body.get("breakpoints")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(BreakpointResult::from_json).collect())
                        .unwrap_or_default()
                };
                match why {
                    Some(Pending::Initialize) => {
                        if !success {
                            failed(out);
                            self.end("the debug adapter refused to start", out);
                            return;
                        }
                        self.caps = body;
                        out.push(SessionEvent::Capabilities);
                        let (cmd, args) = (
                            if self.config.attach {
                                "attach"
                            } else {
                                "launch"
                            },
                            self.config.arguments.clone(),
                        );
                        self.request(cmd, args, Pending::Launch);
                    }
                    Some(Pending::Launch) => {
                        if !success {
                            failed(out);
                            self.end("the program could not be started", out);
                        }
                    }
                    Some(Pending::SetBreakpoints(path, sent)) => {
                        if !success {
                            failed(out);
                        }
                        let results = placed(sent);
                        out.push(SessionEvent::BreakpointsSet { path, results });
                    }
                    Some(Pending::FunctionBreakpoints(sent)) => {
                        if !success {
                            failed(out);
                        }
                        let all = placed(sent);
                        let n = self.function_breakpoints.len().min(all.len());
                        self.function_ids = all[..n].iter().filter_map(|b| b.adapter_id).collect();
                        let user: Vec<BreakpointResult> = all[n..].to_vec();
                        self.user_function_ids = user.iter().filter_map(|b| b.adapter_id).collect();
                        if !self.user_function_breakpoints.is_empty() || !user.is_empty() {
                            out.push(SessionEvent::FunctionBreakpointsSet(user));
                        }
                    }
                    Some(Pending::GotoTargets(tag)) => {
                        let result = if success {
                            Ok(body
                                .get("targets")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|t| {
                                            Some(GotoTarget {
                                                id: t.get("id")?.as_i64()?,
                                                label: t
                                                    .get("label")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or_default()
                                                    .to_string(),
                                                line: t
                                                    .get("line")
                                                    .and_then(Value::as_u64)
                                                    .unwrap_or(0)
                                                    as usize,
                                            })
                                        })
                                        .collect()
                                })
                                .unwrap_or_default())
                        } else {
                            Err(error_text(&message, &body, "no place to go to"))
                        };
                        out.push(SessionEvent::GotoTargets { tag, result });
                    }
                    Some(Pending::SetVariable(tag)) => {
                        let result = if success {
                            let mut v = Variable::from_json(&body, "value");
                            v.name.clear();
                            Ok(v)
                        } else {
                            Err(error_text(&message, &body, "the value cannot be changed"))
                        };
                        out.push(SessionEvent::VariableSet { tag, result });
                    }
                    Some(Pending::Modules) if success => {
                        let modules = body
                            .get("modules")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Module::from_json).collect())
                            .unwrap_or_default();
                        out.push(SessionEvent::Modules(modules));
                    }
                    Some(Pending::Disassemble(tag)) => {
                        let result = if success {
                            let map = self.config.path_map.clone();
                            Ok(body
                                .get("instructions")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(Instruction::from_json)
                                        .map(|mut i| {
                                            if let (Some(m), Some(p)) = (&map, &i.path) {
                                                i.path = Some(m.local(&p.to_string_lossy()));
                                            }
                                            i
                                        })
                                        .collect()
                                })
                                .unwrap_or_default())
                        } else {
                            Err(error_text(&message, &body, "cannot disassemble here"))
                        };
                        out.push(SessionEvent::Disassembly { tag, result });
                    }
                    Some(Pending::ReadMemory(tag)) => {
                        let result = if success {
                            let address = body
                                .get("address")
                                .and_then(Value::as_str)
                                .and_then(parse_address)
                                .unwrap_or(0);
                            let data = body
                                .get("data")
                                .and_then(Value::as_str)
                                .and_then(base64_decode)
                                .unwrap_or_default();
                            let unreadable = body
                                .get("unreadableBytes")
                                .and_then(Value::as_u64)
                                .unwrap_or(0);
                            Ok(MemoryBlock {
                                address,
                                data,
                                unreadable,
                            })
                        } else {
                            Err(error_text(&message, &body, "the memory cannot be read"))
                        };
                        out.push(SessionEvent::Memory { tag, result });
                    }
                    Some(Pending::WriteMemory(tag, sent)) => {
                        let result = if success {
                            Ok(body
                                .get("bytesWritten")
                                .and_then(Value::as_u64)
                                .unwrap_or(sent as u64))
                        } else {
                            Err(error_text(&message, &body, "the memory cannot be written"))
                        };
                        out.push(SessionEvent::MemoryWritten { tag, result });
                    }
                    Some(Pending::DataInfo(tag)) => {
                        let result = if success {
                            Ok(DataBreakpointInfo {
                                data_id: body
                                    .get("dataId")
                                    .and_then(Value::as_str)
                                    .map(str::to_string),
                                description: body
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                                access_types: body
                                    .get("accessTypes")
                                    .and_then(Value::as_array)
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(Value::as_str)
                                            .map(str::to_string)
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            })
                        } else {
                            Err(error_text(
                                &message,
                                &body,
                                "no data breakpoint can watch it",
                            ))
                        };
                        out.push(SessionEvent::DataBreakpointInfo { tag, result });
                    }
                    Some(Pending::DataBreakpoints(sent)) => {
                        let results = placed(sent);
                        self.data_ids = results.iter().filter_map(|r| r.adapter_id).collect();
                        if !success {
                            failed(out);
                        }
                        out.push(SessionEvent::DataBreakpointsSet(results));
                    }
                    Some(Pending::InstructionBreakpoints(sent)) => {
                        let results = placed(sent);
                        self.instruction_ids =
                            results.iter().filter_map(|r| r.adapter_id).collect();
                        if !success {
                            failed(out);
                        }
                        out.push(SessionEvent::InstructionBreakpointsSet(results));
                    }
                    Some(Pending::Completions(tag)) => {
                        let items = if success {
                            body.get("targets")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|t| {
                                            let s = |k: &str| {
                                                t.get(k).and_then(Value::as_str).map(str::to_string)
                                            };
                                            let n = |k: &str| {
                                                t.get(k).and_then(Value::as_u64).map(|v| v as usize)
                                            };
                                            Some(CompletionItem {
                                                label: s("label")?,
                                                text: s("text"),
                                                kind: s("type"),
                                                start: n("start"),
                                                length: n("length"),
                                            })
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        out.push(SessionEvent::Completions { tag, items });
                    }
                    Some(Pending::Threads) if success => {
                        let threads = body
                            .get("threads")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter_map(|t| {
                                        Some(Thread {
                                            id: t.get("id")?.as_i64()?,
                                            name: t
                                                .get("name")
                                                .and_then(Value::as_str)
                                                .unwrap_or_default()
                                                .to_string(),
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push(SessionEvent::Threads(threads));
                    }
                    Some(Pending::Stack(thread_id)) => {
                        if !success {
                            failed(out);
                        }
                        let map = self.config.path_map.clone();
                        let frames = body
                            .get("stackFrames")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|f| {
                                        let mut fr = frame_from_json(f);
                                        if let (Some(m), Some(p)) = (&map, &fr.path) {
                                            fr.path = Some(m.local(&p.to_string_lossy()));
                                        }
                                        fr
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push(SessionEvent::Stack { thread_id, frames });
                    }
                    Some(Pending::Scopes(frame_id)) => {
                        if !success {
                            failed(out);
                        }
                        let scopes = body
                            .get("scopes")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|s| Scope {
                                        name: s
                                            .get("name")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_string(),
                                        reference: s
                                            .get("variablesReference")
                                            .and_then(Value::as_i64)
                                            .unwrap_or(0),
                                        expensive: s
                                            .get("expensive")
                                            .and_then(Value::as_bool)
                                            .unwrap_or(false),
                                        named_variables: s
                                            .get("namedVariables")
                                            .and_then(Value::as_u64),
                                        indexed_variables: s
                                            .get("indexedVariables")
                                            .and_then(Value::as_u64),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push(SessionEvent::Scopes { frame_id, scopes });
                    }
                    Some(Pending::Variables(tag, window)) => {
                        if !success {
                            let out_of_range = message
                                .as_deref()
                                .is_some_and(|m| m.to_ascii_lowercase().contains("out of range"));
                            if let (
                                true,
                                VarWindow::Paged {
                                    reference,
                                    filter,
                                    start,
                                    count,
                                },
                            ) = (out_of_range, window)
                            {
                                let mut args = json!({ "variablesReference": reference });
                                if let Some(filter) = filter {
                                    args["filter"] = json!(filter);
                                }
                                self.request(
                                    "variables",
                                    args,
                                    Pending::Variables(tag, VarWindow::Retried { start, count }),
                                );
                                return;
                            }
                            out.push(SessionEvent::VariablesFailed {
                                tag,
                                message: message
                                    .unwrap_or_else(|| "Loading variables failed".into()),
                            });
                            return;
                        }
                        let (skip, take) = match window {
                            VarWindow::Retried { start, count } => (
                                usize::try_from(start).unwrap_or(usize::MAX),
                                usize::try_from(count).unwrap_or(usize::MAX),
                            ),
                            _ => (0, usize::MAX),
                        };
                        let variables = body
                            .get("variables")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .skip(skip)
                                    .take(take)
                                    .map(|v| Variable::from_json(v, "value"))
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push(SessionEvent::Variables { tag, variables });
                    }
                    Some(Pending::Evaluate(tag)) => {
                        let result = if success {
                            let mut v = Variable::from_json(&body, "result");
                            v.name.clear();
                            Ok(v)
                        } else {
                            Err(message
                                .clone()
                                .or_else(|| {
                                    body.get("error")
                                        .and_then(|e| e.get("format"))
                                        .and_then(Value::as_str)
                                        .map(str::to_string)
                                })
                                .unwrap_or_else(|| "cannot evaluate".into()))
                        };
                        out.push(SessionEvent::Evaluated { tag, result });
                    }
                    Some(Pending::Resume) if !success => {
                        self.state = SessionState::Stopped;
                        out.push(SessionEvent::Stopped {
                            thread_id: self.stopped_thread,
                            reason: "pause".into(),
                            text: None,
                            hit_breakpoints: Vec::new(),
                        });
                        if let Some(t) = self.stopped_thread {
                            self.stack(t);
                        }
                        failed(out);
                    }
                    Some(
                        Pending::Control
                        | Pending::Configuration
                        | Pending::Threads
                        | Pending::Modules,
                    ) if !success => failed(out),
                    Some(Pending::Goto) => {
                        if success {
                            out.push(SessionEvent::Moved);
                            if let Some(t) = self.stopped_thread {
                                self.stack(t);
                            }
                        } else {
                            failed(out);
                        }
                    }
                    Some(Pending::Disconnect) => {
                        self.client.kill();
                        self.end("debugging stopped", out);
                    }
                    _ => {}
                }
            }
            DapMessage::Event { event, body } => match event.as_str() {
                "initialized" => self.configure(out),
                // Capabilities that come later (CodeLLDB's `rust_panic`
                // filter, once it knows the language).
                "capabilities" => {
                    if let (Some(new), Some(caps)) = (
                        body.get("capabilities").and_then(Value::as_object),
                        self.caps.as_object_mut(),
                    ) {
                        for (k, v) in new {
                            if k == "exceptionBreakpointFilters"
                                && let Some(old) = caps.get_mut(k).and_then(Value::as_array_mut)
                            {
                                old.extend(v.as_array().cloned().unwrap_or_default());
                            } else {
                                caps.insert(k.clone(), v.clone());
                            }
                        }
                        out.push(SessionEvent::Capabilities);
                    }
                }
                "module" => {
                    if let Some(m) = body.get("module").and_then(Module::from_json) {
                        out.push(SessionEvent::ModuleChanged {
                            reason: body
                                .get("reason")
                                .and_then(Value::as_str)
                                .unwrap_or("new")
                                .to_string(),
                            module: m,
                        });
                    }
                }
                "stopped" => {
                    self.discard_frame_requests();
                    self.state = SessionState::Stopped;
                    let thread_id = body
                        .get("threadId")
                        .and_then(Value::as_i64)
                        .or(self.stopped_thread);
                    self.stopped_thread = thread_id;
                    let mut reason = body
                        .get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("pause")
                        .to_string();
                    let text = body
                        .get("description")
                        .or_else(|| body.get("text"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let hit_breakpoints: Vec<i64> = body
                        .get("hitBreakpointIds")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_i64).collect())
                        .unwrap_or_default();
                    // GDB says `breakpoint` for a function breakpoint.
                    if !hit_breakpoints.is_empty()
                        && hit_breakpoints
                            .iter()
                            .all(|h| self.function_ids.contains(h))
                    {
                        reason = "panic".into();
                    } else if !hit_breakpoints.is_empty()
                        && hit_breakpoints
                            .iter()
                            .all(|h| self.user_function_ids.contains(h))
                    {
                        reason = "function breakpoint".into();
                    } else if !hit_breakpoints.is_empty()
                        && hit_breakpoints.iter().all(|h| self.data_ids.contains(h))
                    {
                        reason = "data breakpoint".into();
                    } else if !hit_breakpoints.is_empty()
                        && hit_breakpoints
                            .iter()
                            .all(|h| self.instruction_ids.contains(h))
                    {
                        reason = "instruction breakpoint".into();
                    } else if reason == "function breakpoint"
                        && self.user_function_breakpoints.is_empty()
                    {
                        // Only the panic functions are function breakpoints.
                        reason = "panic".into();
                    }
                    out.push(SessionEvent::Stopped {
                        thread_id,
                        reason,
                        text,
                        hit_breakpoints,
                    });
                    self.request("threads", Value::Null, Pending::Threads);
                    if let Some(t) = thread_id {
                        self.stack(t);
                    }
                }
                "invalidated" => {
                    if self.state == SessionState::Stopped {
                        self.discard_frame_requests();
                        out.push(SessionEvent::Invalidated);
                    }
                }
                "continued" => {
                    if self.state != SessionState::Ended {
                        self.discard_frame_requests();
                        self.state = SessionState::Running;
                        out.push(SessionEvent::Running);
                    }
                }
                "output" => {
                    let category = body
                        .get("category")
                        .and_then(Value::as_str)
                        .unwrap_or("console")
                        .to_string();
                    if category != "telemetry" {
                        let text = body
                            .get("output")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        out.push(SessionEvent::Output { category, text });
                    }
                }
                "breakpoint" => {
                    if let Some(b) = body.get("breakpoint") {
                        out.push(SessionEvent::BreakpointChanged(
                            BreakpointResult::from_json(b),
                        ));
                    }
                }
                "exited" => {
                    self.exit_code = body.get("exitCode").and_then(Value::as_i64);
                    out.push(SessionEvent::Exited(self.exit_code));
                }
                "terminated" => {
                    let why = match self.exit_code {
                        Some(c) => format!("the program exited with code {}", exit_code_text(c)),
                        None => "the program ended".to_string(),
                    };
                    self.end(&why, out);
                }
                _ => {}
            },
            DapMessage::Request { seq, command, .. } => {
                // No terminal of its own and no child sessions: the adapter
                // runs the program itself.
                self.client.respond(
                    seq,
                    &command,
                    false,
                    json!({ "error": { "id": 1, "format": "not supported by Final Forge" } }),
                );
            }
            DapMessage::Closed(why) => self.end(&why, out),
        }
    }

    fn end(&mut self, why: &str, out: &mut Vec<SessionEvent>) {
        if self.state != SessionState::Ended {
            self.state = SessionState::Ended;
            self.stopped_thread = None;
            out.push(SessionEvent::Ended(why.to_string()));
        }
    }

    /// `initialized`: the breakpoints, then `configurationDone`.
    fn configure(&mut self, out: &mut Vec<SessionEvent>) {
        if self.configured {
            return;
        }
        self.configured = true;
        for (path, bps) in std::mem::take(&mut self.breakpoints) {
            self.send_breakpoints(&path, &bps);
        }
        if !self.function_breakpoints.is_empty() || !self.user_function_breakpoints.is_empty() {
            self.send_function_breakpoints();
        }
        self.send_exception_breakpoints();
        if self.supports("supportsConfigurationDoneRequest") {
            self.request("configurationDone", Value::Null, Pending::Configuration);
        }
        self.state = SessionState::Running;
        out.push(SessionEvent::Started);
    }

    /// Says once per session that the adapter lacks `cap`, when `used` says a breakpoint needs it.
    fn warn_unsupported(&mut self, used: bool, cap: &'static str, what: &str, then: &str) {
        if !used || self.supports(cap) || self.warned.contains(&cap) {
            return;
        }
        self.warned.push(cap);
        self.notices.push(SessionEvent::Output {
            category: "console".into(),
            text: format!("This debugger does not support {what}: {then}.\n"),
        });
    }

    fn warn_about_conditions(&mut self, condition: bool, hit_condition: bool) {
        self.warn_unsupported(
            condition,
            "supportsConditionalBreakpoints",
            "a breakpoint's condition",
            "the program may stop there every time",
        );
        self.warn_unsupported(
            hit_condition,
            "supportsHitConditionalBreakpoints",
            "a breakpoint's hit count",
            "the program may stop there every time",
        );
    }

    fn send_breakpoints(&mut self, path: &Path, bps: &[SourceBreakpoint]) {
        self.warn_about_conditions(
            bps.iter().any(|b| b.condition.is_some()),
            bps.iter().any(|b| b.hit_condition.is_some()),
        );
        self.warn_unsupported(
            bps.iter().any(|b| b.log_message.is_some()),
            "supportsLogPoints",
            "breakpoints that log a message",
            "the program may stop there instead",
        );
        let list: Vec<Value> = bps.iter().map(SourceBreakpoint::to_json).collect();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let sent = match &self.config.path_map {
            Some(m) => m.remote(path),
            None => path.to_string_lossy().into_owned(),
        };
        let args = json!({
            "source": { "name": name, "path": sent },
            "breakpoints": list,
            "lines": bps.iter().map(|b| b.line).collect::<Vec<_>>(),
            "sourceModified": false,
        });
        self.request(
            "setBreakpoints",
            args,
            Pending::SetBreakpoints(path.to_path_buf(), bps.len()),
        );
    }

    fn send_function_breakpoints(&mut self) {
        let user = &self.user_function_breakpoints;
        let (condition, hit_condition) = (
            user.iter().any(|b| b.condition.is_some()),
            user.iter().any(|b| b.hit_condition.is_some()),
        );
        self.warn_about_conditions(condition, hit_condition);
        let mut list: Vec<Value> = self
            .function_breakpoints
            .iter()
            .map(|n| json!({ "name": n }))
            .collect();
        list.extend(
            self.user_function_breakpoints
                .iter()
                .map(FunctionBreakpoint::to_json),
        );
        let sent = list.len();
        self.request(
            "setFunctionBreakpoints",
            json!({ "breakpoints": list }),
            Pending::FunctionBreakpoints(sent),
        );
    }

    /// The panic filters and the user's, those the adapter offers; with
    /// conditions as `filterOptions` when it takes them.
    fn send_exception_breakpoints(&mut self) {
        let offered = self.exception_filters();
        if offered.is_empty() {
            return;
        }
        let has = |f: &str| offered.iter().any(|o| o.filter == f);
        let mut wanted: Vec<(String, Option<String>)> = self
            .config
            .exception_filters
            .iter()
            .filter(|f| has(f))
            .map(|f| (f.clone(), None))
            .collect();
        for (f, c) in &self.exception_options {
            if has(f) && !wanted.iter().any(|(w, _)| w == f) {
                wanted.push((f.clone(), c.clone().filter(|c| !c.trim().is_empty())));
            }
        }
        let options = self.supports("supportsExceptionFilterOptions")
            && wanted.iter().any(|(_, c)| c.is_some());
        let args = if options {
            let opts: Vec<Value> = wanted
                .iter()
                .map(|(f, c)| {
                    let mut v = json!({ "filterId": f });
                    if let Some(c) = c {
                        v["condition"] = json!(c);
                    }
                    v
                })
                .collect();
            json!({ "filters": [], "filterOptions": opts })
        } else {
            json!({ "filters": wanted.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>() })
        };
        self.request("setExceptionBreakpoints", args, Pending::Configuration);
    }

    // ---- what the UI asks ---------------------------------------------------------

    /// The breakpoints of `path` now (all of them: the list replaces the
    /// adapter's).
    pub fn set_breakpoints(&mut self, path: &Path, bps: Vec<SourceBreakpoint>) {
        if self.configured {
            if self.state != SessionState::Ended {
                self.send_breakpoints(path, &bps);
            }
        } else {
            self.breakpoints
                .retain(|(p, _)| !crate::lsp::same_path(p, path));
            self.breakpoints.push((path.to_path_buf(), bps));
        }
    }

    /// The function breakpoints now (`rust_panic` on or off).
    pub fn set_function_breakpoints(&mut self, names: Vec<String>) {
        self.function_breakpoints = names;
        if self.configured && self.state != SessionState::Ended {
            self.send_function_breakpoints();
        }
    }

    fn thread(&self, thread: Option<i64>) -> i64 {
        thread.or(self.stopped_thread).unwrap_or(0)
    }

    /// The user's function breakpoints now.
    pub fn set_user_function_breakpoints(&mut self, list: Vec<FunctionBreakpoint>) {
        self.user_function_breakpoints = list;
        if self.configured && self.state != SessionState::Ended {
            self.send_function_breakpoints();
        }
    }

    /// The exception filters the user turned on now (Exception Settings).
    pub fn set_exception_options(&mut self, options: Vec<(String, Option<String>)>) {
        self.exception_options = options;
        if self.configured && self.state != SessionState::Ended {
            self.send_exception_breakpoints();
        }
    }

    fn control(&mut self, command: &str, thread: Option<i64>) {
        self.control_with(command, thread, None);
    }

    fn discard_frame_requests(&mut self) {
        self.pending
            .retain(|_, p| !matches!(p, Pending::Stack(_) | Pending::Scopes(_)));
    }

    fn control_with(&mut self, command: &str, thread: Option<i64>, granularity: Option<&str>) {
        if self.state != SessionState::Stopped {
            return;
        }
        let t = self.thread(thread);
        let mut args = json!({ "threadId": t });
        if self.single_thread && self.supports("supportsSingleThreadExecutionRequests") {
            args["singleThread"] = json!(true);
        }
        if let Some(g) = granularity.filter(|_| self.supports("supportsSteppingGranularity")) {
            args["granularity"] = json!(g);
        }
        self.discard_frame_requests();
        self.request(command, args, Pending::Resume);
        self.state = SessionState::Running;
    }

    /// Steps one machine instruction (`next`/`stepIn`/`stepOut` with the
    /// `instruction` granularity; by line when the adapter cannot).
    pub fn step_instruction(&mut self, command: &str, thread: Option<i64>) {
        self.control_with(command, thread, Some("instruction"));
    }

    /// Where the program can go on at `line` (1-based) of `path`.
    pub fn goto_targets(&mut self, path: &Path, line: usize, tag: u64) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let sent = match &self.config.path_map {
            Some(m) => m.remote(path),
            None => path.to_string_lossy().into_owned(),
        };
        self.request(
            "gotoTargets",
            json!({ "source": { "name": name, "path": sent }, "line": line }),
            Pending::GotoTargets(tag),
        );
    }

    /// Set Next Statement: the stopped thread goes on at `target`.
    pub fn goto(&mut self, thread: Option<i64>, target: i64) {
        if self.state != SessionState::Stopped {
            return;
        }
        let t = self.thread(thread);
        self.request(
            "goto",
            json!({ "threadId": t, "targetId": target }),
            Pending::Goto,
        );
    }

    /// Changes variable `name` of container `reference` to `value`.
    pub fn set_variable(&mut self, reference: i64, name: &str, value: &str, tag: u64) {
        self.request(
            "setVariable",
            json!({ "variablesReference": reference, "name": name, "value": value }),
            Pending::SetVariable(tag),
        );
    }

    /// Assigns `value` to the expression (a watch) in `frame`.
    pub fn set_expression(&mut self, expression: &str, value: &str, frame: Option<i64>, tag: u64) {
        let mut args = json!({ "expression": expression, "value": value });
        if let Some(f) = frame {
            args["frameId"] = json!(f);
        }
        self.request("setExpression", args, Pending::SetVariable(tag));
    }

    pub fn modules(&mut self) {
        self.request(
            "modules",
            json!({ "startModule": 0, "moduleCount": 0 }),
            Pending::Modules,
        );
    }

    /// Disassembles `count` instructions from `instruction_offset`
    /// instructions after `memory_reference` plus `offset` bytes.
    pub fn disassemble(
        &mut self,
        memory_reference: &str,
        offset: i64,
        instruction_offset: i64,
        count: usize,
        tag: u64,
    ) {
        let args = json!({ "memoryReference": memory_reference, "offset": offset, "instructionOffset": instruction_offset, "instructionCount": count, "resolveSymbols": true });
        self.request("disassemble", args, Pending::Disassemble(tag));
    }

    /// Reads `count` bytes at `offset` from `memory_reference`.
    pub fn read_memory(&mut self, memory_reference: &str, offset: i64, count: usize, tag: u64) {
        self.request(
            "readMemory",
            json!({ "memoryReference": memory_reference, "offset": offset, "count": count }),
            Pending::ReadMemory(tag),
        );
    }

    /// Writes `data` at `offset` from `memory_reference` (the adapter's
    /// `supportsWriteMemoryRequest`).
    pub fn write_memory(&mut self, memory_reference: &str, offset: i64, data: &[u8], tag: u64) {
        let args = json!({ "memoryReference": memory_reference, "offset": offset, "allowPartial": false, "data": base64_encode(data) });
        self.request("writeMemory", args, Pending::WriteMemory(tag, data.len()));
    }

    /// Whether a data breakpoint can watch `name` (of container
    /// `reference`; `None`: an expression).
    pub fn data_breakpoint_info(
        &mut self,
        reference: Option<i64>,
        name: &str,
        frame: Option<i64>,
        tag: u64,
    ) {
        let mut args = json!({ "name": name });
        if let Some(r) = reference {
            args["variablesReference"] = json!(r);
        }
        if let Some(f) = frame {
            args["frameId"] = json!(f);
        }
        self.request("dataBreakpointInfo", args, Pending::DataInfo(tag));
    }

    /// The data breakpoints now (the list replaces the adapter's).
    pub fn set_data_breakpoints(&mut self, list: Vec<DataBreakpoint>) {
        self.data_breakpoints = list;
        if self.state == SessionState::Ended {
            return;
        }
        let bps: Vec<Value> = self
            .data_breakpoints
            .iter()
            .map(|d| {
                let mut v = json!({ "dataId": d.data_id, "accessType": d.access_type });
                if let Some(c) = &d.condition {
                    v["condition"] = json!(c);
                }
                if let Some(c) = &d.hit_condition {
                    v["hitCondition"] = json!(c);
                }
                v
            })
            .collect();
        let sent = bps.len();
        self.request(
            "setDataBreakpoints",
            json!({ "breakpoints": bps }),
            Pending::DataBreakpoints(sent),
        );
    }

    /// The instruction breakpoints now: one per address (`0x...`); the
    /// list replaces the adapter's.
    pub fn set_instruction_breakpoints(&mut self, addresses: &[String]) {
        if self.state == SessionState::Ended {
            return;
        }
        let bps: Vec<Value> = addresses
            .iter()
            .map(|a| json!({ "instructionReference": a, "offset": 0 }))
            .collect();
        self.request(
            "setInstructionBreakpoints",
            json!({ "breakpoints": bps }),
            Pending::InstructionBreakpoints(addresses.len()),
        );
    }

    /// Completions of `text` with the caret at `column` (0-based).
    pub fn completions(&mut self, text: &str, column: usize, frame: Option<i64>, tag: u64) {
        let mut args = json!({ "text": text, "column": column + 1 });
        if let Some(f) = frame {
            args["frameId"] = json!(f);
        }
        self.request("completions", args, Pending::Completions(tag));
    }

    pub fn continue_(&mut self, thread: Option<i64>) {
        self.control("continue", thread);
    }
    pub fn step_over(&mut self, thread: Option<i64>) {
        self.control("next", thread);
    }
    pub fn step_into(&mut self, thread: Option<i64>) {
        self.control("stepIn", thread);
    }
    pub fn step_out(&mut self, thread: Option<i64>) {
        self.control("stepOut", thread);
    }
    pub fn step_back(&mut self, thread: Option<i64>, instruction: bool) -> bool {
        if self.state != SessionState::Stopped || !self.supports("supportsStepBack") {
            return false;
        }
        self.control_with("stepBack", thread, instruction.then_some("instruction"));
        true
    }
    pub fn reverse_continue(&mut self, thread: Option<i64>) -> bool {
        if self.state != SessionState::Stopped || !self.supports("supportsStepBack") {
            return false;
        }
        self.control("reverseContinue", thread);
        true
    }
    pub fn restart_frame(&mut self, frame: i64) -> bool {
        if self.state != SessionState::Stopped || !self.supports("supportsRestartFrame") {
            return false;
        }
        self.discard_frame_requests();
        self.request("restartFrame", json!({ "frameId": frame }), Pending::Resume);
        self.state = SessionState::Running;
        true
    }
    pub fn pause(&mut self) {
        if self.state == SessionState::Running {
            let t = self.thread(None);
            self.request("pause", json!({ "threadId": t }), Pending::Control);
        }
    }

    pub fn threads(&mut self) {
        self.request("threads", Value::Null, Pending::Threads);
    }
    pub fn stack(&mut self, thread: i64) {
        self.request(
            "stackTrace",
            json!({ "threadId": thread, "startFrame": 0, "levels": 64 }),
            Pending::Stack(thread),
        );
    }
    pub fn scopes(&mut self, frame: i64) {
        self.request(
            "scopes",
            json!({ "frameId": frame }),
            Pending::Scopes(frame),
        );
    }
    pub fn variables(&mut self, reference: i64, tag: u64) {
        self.request(
            "variables",
            json!({ "variablesReference": reference }),
            Pending::Variables(tag, VarWindow::None),
        );
    }
    /// Requests a bounded window from the adapter. A zero count is normalized
    /// to one because DAP defines zero as an unbounded request.
    pub fn variables_page(
        &mut self,
        reference: i64,
        filter: Option<&str>,
        start: u64,
        count: u64,
        tag: u64,
    ) {
        let count = count.max(1);
        let mut args = json!({ "variablesReference": reference, "start": start, "count": count });
        if let Some(filter) = filter {
            args["filter"] = json!(filter);
        }
        let window = VarWindow::Paged {
            reference,
            filter: filter.map(str::to_string),
            start,
            count,
        };
        self.request("variables", args, Pending::Variables(tag, window));
    }
    /// Evaluates `expression` in `frame` (`context`: `watch`, `hover`,
    /// `repl`).
    pub fn evaluate(&mut self, expression: &str, frame: Option<i64>, context: &str, tag: u64) {
        let mut args = json!({ "expression": expression, "context": context });
        if let Some(f) = frame {
            args["frameId"] = json!(f);
        }
        self.request("evaluate", args, Pending::Evaluate(tag));
    }

    /// Stops debugging: ends the program it launched, detaches from one it
    /// attached to.
    pub fn stop(&mut self) {
        if self.state == SessionState::Ended {
            return;
        }
        if !self.configured && self.state == SessionState::Starting && !self.config.attach {
            self.client.kill();
            self.state = SessionState::Ended;
            return;
        }
        let args = json!({ "terminateDebuggee": !self.config.attach, "restart": false });
        self.request("disconnect", args, Pending::Disconnect);
    }

    /// Ends the session for good (the IDE is closing): sends `disconnect`,
    /// waits up to `timeout` for the adapter to act on it, then kills the
    /// adapter.  An attached program is detached, not terminated
    /// (LSPDBG-03).  Whether the adapter answered.
    pub fn shutdown(&mut self, timeout: std::time::Duration) -> bool {
        if self.state == SessionState::Ended {
            return false;
        }
        let args = json!({ "terminateDebuggee": !self.config.attach, "restart": false });
        let answered = self.client.disconnect_and_wait(args, timeout);
        self.client.kill();
        self.state = SessionState::Ended;
        answered
    }

    /// Ends the session for good: `disconnect` goes first, the adapter and what it started are
    /// killed 200 ms later off this thread (LSPDBG-18).
    pub fn end_gracefully(&mut self) {
        if self.state == SessionState::Ended {
            return;
        }
        let args = json!({ "terminateDebuggee": !self.config.attach, "restart": false });
        self.client
            .kill_after_disconnect(args, std::time::Duration::from_millis(200));
        self.state = SessionState::Ended;
    }

    /// Kills the adapter (when it does not answer `disconnect`).
    pub fn kill(&mut self) {
        self.client.kill();
        self.state = SessionState::Ended;
    }
}

fn frame_from_json(f: &Value) -> StackFrame {
    let source = f.get("source");
    let path = source
        .and_then(|s| s.get("path"))
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    StackFrame {
        id: f.get("id").and_then(Value::as_i64).unwrap_or(0),
        can_restart: f.get("canRestart").and_then(Value::as_bool),
        name: f
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        path,
        line: f.get("line").and_then(Value::as_u64).unwrap_or(0) as usize,
        column: f.get("column").and_then(Value::as_u64).unwrap_or(0) as usize,
        instruction_pointer: f
            .get("instructionPointerReference")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

/// A failed request's message.
fn error_text(message: &Option<String>, body: &Value, default: &str) -> String {
    body.get("error")
        .and_then(|e| e.get("format"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| message.clone())
        .unwrap_or_else(|| default.to_string())
}

#[cfg(test)]
mod exit_code_tests {
    use super::*;

    #[test]
    fn exit_codes_read_as_people_know_them() {
        assert_eq!(
            ntstatus_text(3221225477).as_deref(),
            Some("0xC0000005 (access violation)")
        );
        assert_eq!(
            ntstatus_text(-1073741819).as_deref(),
            Some("0xC0000005 (access violation)")
        );
        assert_eq!(ntstatus_text(1), None);
        assert_eq!(ntstatus_text(0), None);
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;
    use std::io::{BufReader, Write};

    /// LSPDBG-03: closing the IDE waits for the detach of an attach session.
    #[test]
    fn shutdown_waits_for_the_disconnect_response() {
        let (requests, writer) = std::io::pipe().unwrap();
        let (reader, mut responses) = std::io::pipe().unwrap();
        let client = super::super::dap::DapClient::connect(reader, writer, Box::new(|| {}));
        let mut config = crate::debug::tests::config(std::path::Path::new("/p/main.rs"));
        config.attach = true;
        let mut session = DebugSession::with_client(client, config, Vec::new());
        let (tx, rx) = std::sync::mpsc::channel();
        let adapter = std::thread::spawn(move || {
            let mut requests = BufReader::new(requests);
            let _initialize = super::super::dap::read_message(&mut requests);
            let req = super::super::dap::read_message(&mut requests)
                .unwrap()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            let _ = tx.send(req.clone());
            let _ = responses.write_all(&super::super::dap::encode(&json!({
                "type": "response", "request_seq": req["seq"],
                "command": "disconnect", "success": true
            })));
            responses
        });
        assert!(session.shutdown(std::time::Duration::from_secs(5)));
        let req = rx.try_recv().expect("disconnect was sent before the kill");
        assert_eq!(req["command"], "disconnect");
        assert_eq!(req["arguments"]["terminateDebuggee"], false);
        assert_eq!(session.state(), SessionState::Ended);
        drop(adapter.join());
    }
}

#[cfg(test)]
#[path = "session_paging_tests.rs"]
mod paging_tests;

#[cfg(test)]
mod execution_tests {
    use super::*;

    #[test]
    fn unavailable_execution_controls_leave_the_session_stopped() {
        let config = crate::debug::tests::config(std::path::Path::new("/p/main.rs"));
        let mut s = DebugSession::with_client(
            crate::debug::fake::client(Box::new(|| {})),
            config,
            Vec::new(),
        );
        s.state = SessionState::Stopped;
        assert!(!s.step_back(Some(1), false));
        assert!(!s.reverse_continue(Some(1)));
        assert!(!s.restart_frame(10));
        assert_eq!(s.state, SessionState::Stopped);
        assert!(!s.pending.values().any(|p| matches!(p, Pending::Resume)));
        s.caps = json!({ "supportsStepBack": true, "supportsRestartFrame": true });
        s.state = SessionState::Running;
        assert!(!s.step_back(Some(1), false));
        assert!(!s.reverse_continue(Some(1)));
        assert!(!s.restart_frame(10));
    }

    #[test]
    fn frame_restart_permission_preserves_explicit_adapter_restrictions() {
        for permission in [None, Some(false), Some(true)] {
            let mut frame = json!({ "id": 10, "name": "main", "line": 1, "column": 1 });
            if let Some(permission) = permission {
                frame["canRestart"] = json!(permission);
            }
            assert_eq!(frame_from_json(&frame).can_restart, permission);
        }
    }

    #[test]
    fn invalidation_only_refreshes_a_suspended_session() {
        let config = crate::debug::tests::config(std::path::Path::new("/p/main.rs"));
        let mut s = DebugSession::with_client(
            crate::debug::fake::client(Box::new(|| {})),
            config,
            Vec::new(),
        );
        for state in [SessionState::Running, SessionState::Stopped] {
            s.state = state;
            let mut events = Vec::new();
            s.handle(
                DapMessage::Event {
                    event: "invalidated".into(),
                    body: json!({ "areas": ["variables"], "stackFrameId": 1000 }),
                },
                &mut events,
            );
            assert_eq!(
                events.contains(&SessionEvent::Invalidated),
                state == SessionState::Stopped
            );
        }
    }

    #[test]
    fn rejected_reverse_execution_restores_a_pause_and_discards_old_frames() {
        let config = crate::debug::tests::config(std::path::Path::new("/p/main.rs"));
        let mut s = DebugSession::with_client(
            crate::debug::fake::client(Box::new(|| {})),
            config,
            Vec::new(),
        );
        s.state = SessionState::Stopped;
        s.stopped_thread = Some(1);
        s.caps = json!({ "supportsStepBack": true });
        s.pending.insert(900, Pending::Stack(1));
        s.pending.insert(901, Pending::Scopes(1000));
        assert!(s.step_back(Some(1), false));
        assert!(!s.pending.contains_key(&900));
        assert!(!s.pending.contains_key(&901));
        let seq = *s
            .pending
            .iter()
            .find(|(_, p)| matches!(p, Pending::Resume))
            .unwrap()
            .0;
        let mut events = Vec::new();
        s.handle(
            DapMessage::Response {
                request_seq: seq,
                command: "stepBack".into(),
                success: false,
                message: Some("No recorded history".into()),
                body: Value::Null,
            },
            &mut events,
        );
        assert_eq!(s.state, SessionState::Stopped);
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::Stopped {
                thread_id: Some(1),
                ..
            }
        )));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::Failed { message, .. } if message == "No recorded history")));
        events.clear();
        s.handle(
            DapMessage::Response {
                request_seq: 900,
                command: "stackTrace".into(),
                success: true,
                message: None,
                body: json!({ "stackFrames": [{ "id": 1000, "name": "stale", "line": 99 }] }),
            },
            &mut events,
        );
        assert!(events.is_empty());
    }
}
