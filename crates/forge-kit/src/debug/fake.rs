//! A scripted debug adapter for tests: it "runs" a program whose source
//! is `arguments.source` (any file), stopping at the breakpoints set on
//! it.  It speaks DAP over in-process pipes.
//!
//! * `launch` → `initialized`; `configurationDone` → a `module` event,
//!   output `hello\n`, then a stop at the first user function breakpoint
//!   (line 1, `function breakpoint`), else the first breakpoint (or the
//!   program exits);
//! * two threads (1, `main`; 2, `worker`); the stack is `main` at the
//!   current line above `std::rt::lang_start` (no source); thread 2's is
//!   `fake::worker` (no source);
//! * scopes: `Locals` (reference 100); its variables `x = 42` (`i32`,
//!   changeable with `setVariable`/`setExpression`) and `v = Vec(3)`
//!   (reference 101: `[0] = 1`, `[1] = 2`, `[2] = 3`, its heap buffer, at
//!   `0x2000` on; `v` itself is at `0x7FF0`);
//! * evaluate: `x` → its value, `x + 1` → one more, `v` → `Vec(3)`; else
//!   an error;
//! * `next` → the next line (by instruction: the same line, the program
//!   counter 4 bytes on); `stepIn`/`stepOut` → the same line; `continue`
//!   → a data breakpoint's stop on the next line when one was just set,
//!   else the next breakpoint below, else `bye\n`, exit code 0 and
//!   `terminated`; a logpoint prints its message instead of stopping;
//!   `pause` → stopped (`pause`); `disconnect` → closes;
//! * `gotoTargets` → one target per line (id = line), `goto` → stopped
//!   (`goto`) there; `modules` → `fake.exe`; `disassemble` → `nop`s, 4
//!   bytes each, 16 bytes per source line from `0x140001000`;
//!   `readMemory` → `Hello, memory!` at `0x2000`, else bytes counting up
//!   (with what `writeMemory` wrote over them);
//!   `setInstructionBreakpoints` → verified, ids 300 and up; `continue`
//!   stops at the first one ahead in the code (`instruction breakpoint`);
//!   `dataBreakpointInfo` → `x` can be watched (by name in Locals, or as
//!   the expression `x`); `completions` → the
//!   locals' names that start with the word before the caret.

use std::io::{BufReader, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use super::dap::{DapClient, encode, read_message};
use super::session::base64_encode;

/// Where line 1's code starts.
pub const CODE_BASE: u64 = 0x1_4000_1000;
/// Where `v`'s elements are.
pub const V_MEMORY: u64 = 0x2000;
/// Where `v` itself is (its pointer, capacity and length).
pub const V_SELF: u64 = 0x7FF0;

/// A client connected to a new fake adapter.
pub fn client(notify: Box<dyn Fn() + Send + Sync>) -> DapClient {
    client_with(Limits::default(), notify)
}

/// What a fake adapter cannot do.
#[derive(Clone, Debug, Default)]
pub struct Limits {
    /// Capabilities left out of its `initialize` answer.
    pub lacks: Vec<&'static str>,
    /// Requests it answers with a failure (`<command> refused`).
    pub refuses: Vec<&'static str>,
}

/// [`client`] with the `limits` of a lesser adapter.
pub fn client_with(limits: Limits, notify: Box<dyn Fn() + Send + Sync>) -> DapClient {
    let (to_adapter_r, to_adapter_w) = std::io::pipe().expect("pipe");
    let (from_adapter_r, from_adapter_w) = std::io::pipe().expect("pipe");
    std::thread::spawn(move || run(to_adapter_r, from_adapter_w, &limits));
    DapClient::connect(from_adapter_r, to_adapter_w, notify)
}

struct Fake<W: Write> {
    out: W,
    seq: i64,
    source: PathBuf,
    /// (line 1-based, log message).
    bps: Vec<(usize, Option<String>)>,
    line: usize,
    /// Bytes past the line's first instruction (instruction steps).
    pc_offset: u64,
    x: i64,
    /// A data breakpoint was set since the last stop.
    data_armed: bool,
    /// The user's function breakpoints (index in the request).
    user_functions: Vec<usize>,
    /// The instruction breakpoints' addresses.
    instructions: Vec<u64>,
    /// Bytes `writeMemory` wrote.
    written: std::collections::HashMap<u64, u8>,
    /// Library frames on top of `fake::main` (a Step Into on a line marked `fake:lib=N` enters N
    /// of them; each Step Out leaves one).
    lib_depth: usize,
}

/// A path in a crate of the registry (outside any workspace).
pub const REGISTRY_FILE: &str =
    "/home/fake/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/serde-1.0.200/src/de/mod.rs";

impl<W: Write> Fake<W> {
    /// How many library frames a Step Into at the current line enters: the `N` of a
    /// `fake:lib=N` comment on that line of the source.
    fn lib_marker(&self) -> usize {
        std::fs::read_to_string(&self.source)
            .ok()
            .and_then(|t| {
                t.lines()
                    .nth(self.line.saturating_sub(1))
                    .map(str::to_string)
            })
            .and_then(|l| {
                let (_, n) = l.split_once("fake:lib=")?;
                n.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse()
                    .ok()
            })
            .unwrap_or(0)
    }

    fn send(&mut self, mut v: Value) {
        self.seq += 1;
        v["seq"] = json!(self.seq);
        let _ = self.out.write_all(&encode(&v));
        let _ = self.out.flush();
    }
    fn reply(&mut self, req: &Value, success: bool, body: Value) {
        let mut v = json!({ "type": "response", "request_seq": req["seq"], "command": req["command"], "success": success, "body": body });
        if !success {
            v["message"] = body.get("error").cloned().unwrap_or(json!("failed"));
        }
        self.send(v);
    }
    fn event(&mut self, event: &str, body: Value) {
        self.send(json!({ "type": "event", "event": event, "body": body }));
    }
    fn stopped(&mut self, reason: &str) {
        self.event(
            "stopped",
            json!({ "reason": reason, "threadId": 1, "allThreadsStopped": true }),
        );
    }
    fn stopped_at(&mut self, reason: &str, hit: i64) {
        self.event("stopped", json!({ "reason": reason, "threadId": 1, "allThreadsStopped": true, "hitBreakpointIds": [hit] }));
    }
    /// Runs from below `from` to the next breakpoint (or the end).
    fn run_from(&mut self, from: usize) {
        self.pc_offset = 0;
        let mut bps = self.bps.clone();
        bps.sort_by_key(|b| b.0);
        for (line, log) in bps.into_iter().filter(|b| b.0 > from) {
            match log {
                Some(msg) => self.event(
                    "output",
                    json!({ "category": "console", "output": format!("{msg}\n") }),
                ),
                None => {
                    self.line = line;
                    self.stopped("breakpoint");
                    return;
                }
            }
        }
        self.event("output", json!({ "category": "stdout", "output": "bye\n" }));
        self.event("exited", json!({ "exitCode": 0 }));
        self.event("terminated", json!({}));
    }
    fn pc(&self) -> u64 {
        CODE_BASE + self.line.saturating_sub(1) as u64 * 16 + self.pc_offset
    }
}

fn run(input: std::io::PipeReader, output: std::io::PipeWriter, limits: &Limits) {
    let mut r = BufReader::new(input);
    let mut f = Fake {
        out: output,
        seq: 0,
        source: PathBuf::new(),
        bps: Vec::new(),
        line: 0,
        pc_offset: 0,
        x: 42,
        data_armed: false,
        user_functions: Vec::new(),
        instructions: Vec::new(),
        written: Default::default(),
        lib_depth: 0,
    };
    while let Ok(Some(req)) = read_message(&mut r) {
        let args = req.get("arguments").cloned().unwrap_or(Value::Null);
        let command = req["command"].as_str().unwrap_or_default();
        if limits.refuses.contains(&command) {
            f.reply(
                &req,
                false,
                json!({ "error": format!("{command} refused") }),
            );
            continue;
        }
        match command {
            "initialize" => {
                let mut caps = json!({
                    "supportsConfigurationDoneRequest": true,
                    "supportsConditionalBreakpoints": true,
                    "supportsHitConditionalBreakpoints": true,
                    "supportsLogPoints": true,
                    "supportsFunctionBreakpoints": true,
                    "supportsGotoTargetsRequest": true,
                    "supportsSetVariable": true,
                    "supportsSetExpression": true,
                    "supportsDataBreakpoints": true,
                    "supportsDisassembleRequest": true,
                    "supportsReadMemoryRequest": true,
                    "supportsWriteMemoryRequest": true,
                    "supportsModulesRequest": true,
                    "supportsSteppingGranularity": true,
                    "supportsStepBack": true,
                    "supportsRestartFrame": true,
                    "supportsInstructionBreakpoints": true,
                    "supportsCompletionsRequest": true,
                    "supportsExceptionFilterOptions": true,
                    "exceptionBreakpointFilters": [
                        { "filter": "rust_panic", "label": "Rust: on panic", "default": true },
                        { "filter": "cpp_throw", "label": "C++: on throw", "default": false, "supportsCondition": true, "conditionDescription": "an exception type" },
                    ],
                });
                if let Some(c) = caps.as_object_mut() {
                    c.retain(|k, _| !limits.lacks.contains(&k.as_str()));
                }
                f.reply(&req, true, caps);
            }
            "launch" | "attach" => {
                f.source = PathBuf::from(args["source"].as_str().unwrap_or_default());
                f.reply(&req, true, json!({}));
                f.event("initialized", json!({}));
            }
            "setBreakpoints" => {
                let list = args["breakpoints"].as_array().cloned().unwrap_or_default();
                f.bps = list.iter().map(|b| (b["line"].as_u64().unwrap_or(0) as usize, b.get("logMessage").and_then(Value::as_str).map(str::to_string))).collect();
                let res: Vec<Value> = list.iter().enumerate().map(|(i, b)| json!({ "id": i + 1, "verified": true, "line": b["line"] })).collect();
                f.reply(&req, true, json!({ "breakpoints": res }));
            }
            "setFunctionBreakpoints" => {
                let list = args["breakpoints"].as_array().cloned().unwrap_or_default();
                let panic = |n: &str| n.contains("rust_begin_unwind") || n.contains("rust_panic");
                f.user_functions = list.iter().enumerate().filter(|(_, b)| !panic(b["name"].as_str().unwrap_or_default())).map(|(i, _)| i).collect();
                let res: Vec<Value> = list.iter().enumerate().map(|(i, b)| json!({ "id": 100 + i, "verified": !b["name"].as_str().unwrap_or_default().contains("nosuch") })).collect();
                f.reply(&req, true, json!({ "breakpoints": res }));
            }
            "setExceptionBreakpoints" => f.reply(&req, true, json!({})),
            "configurationDone" => {
                f.reply(&req, true, json!({}));
                f.event("module", json!({ "reason": "new", "module": { "id": 1, "name": "fake.exe", "path": "C:/fake/fake.exe", "symbolStatus": "Symbols loaded.", "addressRange": "0x140000000-0x140010000" } }));
                f.event("output", json!({ "category": "stdout", "output": "hello\n" }));
                if let Some(i) = f.user_functions.first().copied() {
                    f.line = 1;
                    f.stopped_at("function breakpoint", 100 + i as i64);
                } else {
                    f.run_from(0);
                }
            }
            "threads" => f.reply(&req, true, json!({ "threads": [{ "id": 1, "name": "main" }, { "id": 2, "name": "worker" }] })),
            "stackTrace" => {
                if args["threadId"].as_i64() == Some(2) {
                    f.reply(&req, true, json!({ "stackFrames": [{ "id": 2000, "name": "fake::worker", "line": 0, "column": 0, "instructionPointerReference": "0x140009000" }], "totalFrames": 1 }));
                    continue;
                }
                let src = f.source.to_string_lossy().to_string();
                let (line, pc) = (f.line, format!("0x{:X}", f.pc()));
                let mut frames: Vec<Value> = (0..f.lib_depth)
                    .rev()
                    .map(|i| json!({ "id": 3000 + i, "name": format!("serde::de::visit_{i}"), "line": 10 + i, "column": 1, "source": { "name": "mod.rs", "path": REGISTRY_FILE }, "instructionPointerReference": "0x140007000" }))
                    .collect();
                frames.push(json!({ "id": 1000, "name": "fake::main", "line": line, "column": 1, "source": { "name": "main.rs", "path": src }, "instructionPointerReference": pc }));
                frames.push(json!({ "id": 1001, "name": "std::rt::lang_start", "line": 0, "column": 0, "instructionPointerReference": "0x140008000" }));
                let total = frames.len();
                f.reply(&req, true, json!({ "stackFrames": frames, "totalFrames": total }));
            }
            "scopes" => f.reply(&req, true, json!({ "scopes": [{ "name": "Locals", "variablesReference": 100, "expensive": false, "namedVariables": 2, "indexedVariables": 0 }] })),
            "variables" => {
                if let Some(result) = super::fake_variables::variables(&args) {
                    match result {
                        Ok(body) => f.reply(&req, true, body),
                        Err(error) => f.reply(&req, false, json!({ "error": error })),
                    }
                    continue;
                }
                let vars = match args["variablesReference"].as_i64() {
                    Some(100) => json!([
                        { "name": "x", "value": f.x.to_string(), "type": "i32", "variablesReference": 0, "evaluateName": "x" },
                        { "name": "v", "value": "Vec(3)", "type": "alloc::vec::Vec<i32>", "variablesReference": 101, "evaluateName": "v", "memoryReference": format!("0x{V_SELF:X}"), "namedVariables": 0, "indexedVariables": 3 },
                    ]),
                    Some(101) => json!([
                        { "name": "[0]", "value": "1", "type": "i32", "variablesReference": 0, "memoryReference": format!("0x{V_MEMORY:X}") },
                        { "name": "[1]", "value": "2", "type": "i32", "variablesReference": 0, "memoryReference": format!("0x{:X}", V_MEMORY + 4) },
                        { "name": "[2]", "value": "3", "type": "i32", "variablesReference": 0, "memoryReference": format!("0x{:X}", V_MEMORY + 8) },
                    ]),
                    _ => json!([]),
                };
                f.reply(&req, true, json!({ "variables": vars }));
            }
            "evaluate" => match args["expression"].as_str().unwrap_or_default().trim() {
                "x" => f.reply(&req, true, json!({ "result": f.x.to_string(), "type": "i32", "variablesReference": 0 })),
                "x + 1" => f.reply(&req, true, json!({ "result": (f.x + 1).to_string(), "type": "i32", "variablesReference": 0 })),
                "v" => f.reply(&req, true, json!({ "result": "Vec(3)", "type": "alloc::vec::Vec<i32>", "variablesReference": 101, "memoryReference": format!("0x{V_SELF:X}") })),
                "&v" => f.reply(&req, true, json!({ "result": format!("0x{V_SELF:X}"), "type": "&alloc::vec::Vec<i32>", "variablesReference": 101 })),
                e => match super::fake_variables::evaluate(e) {
                    Some(value) => f.reply(&req, true, value),
                    None => f.reply(&req, false, json!({ "error": format!("no variable {e}") })),
                },
            },
            "setVariable" | "setExpression" => {
                let name = args.get("name").or_else(|| args.get("expression")).and_then(Value::as_str).unwrap_or_default().to_string();
                let value = args["value"].as_str().unwrap_or_default().trim().to_string();
                match (name.as_str(), value.parse::<i64>()) {
                    ("x", Ok(n)) => {
                        f.x = n;
                        f.reply(&req, true, json!({ "value": n.to_string(), "type": "i32", "variablesReference": 0 }));
                        f.event("invalidated", json!({ "areas": ["variables"], "stackFrameId": 1000 }));
                    }
                    ("x", Err(_)) => f.reply(&req, false, json!({ "error": format!("cannot assign '{value}' to an i32") })),
                    _ => f.reply(&req, false, json!({ "error": format!("{name} cannot be changed") })),
                }
            }
            "gotoTargets" => {
                let line = args["line"].as_u64().unwrap_or(0);
                f.reply(&req, true, json!({ "targets": [{ "id": line, "label": format!("line {line}"), "line": line }] }));
            }
            "goto" => {
                f.reply(&req, true, json!({}));
                f.line = args["targetId"].as_u64().unwrap_or(0) as usize;
                f.pc_offset = 0;
                f.stopped("goto");
            }
            "modules" => f.reply(&req, true, json!({ "modules": [{ "id": 1, "name": "fake.exe", "path": "C:/fake/fake.exe", "symbolStatus": "Symbols loaded.", "addressRange": "0x140000000-0x140010000" }], "totalModules": 1 })),
            "disassemble" => {
                let base = super::session::parse_address(args["memoryReference"].as_str().unwrap_or_default()).unwrap_or(CODE_BASE) as i64 + args["offset"].as_i64().unwrap_or(0);
                let (from, count) = (args["instructionOffset"].as_i64().unwrap_or(0), args["instructionCount"].as_u64().unwrap_or(0) as i64);
                let src = f.source.to_string_lossy().to_string();
                let list: Vec<Value> = (from..from + count)
                    .map(|i| {
                        let a = (base + i * 4) as u64;
                        let line = a.checked_sub(CODE_BASE).map(|d| d / 16 + 1);
                        let mut v = json!({ "address": format!("0x{a:016X}"), "instructionBytes": "90 90 90 90", "instruction": "nop" });
                        if let Some(l) = line {
                            v["line"] = json!(l);
                            v["location"] = json!({ "name": "main.rs", "path": src });
                            if (a - CODE_BASE).is_multiple_of(16) {
                                v["symbol"] = json!("fake::main");
                            }
                        }
                        v
                    })
                    .collect();
                f.reply(&req, true, json!({ "instructions": list }));
            }
            "readMemory" => {
                let a = (super::session::parse_address(args["memoryReference"].as_str().unwrap_or_default()).unwrap_or(0) as i64 + args["offset"].as_i64().unwrap_or(0)) as u64;
                let n = args["count"].as_u64().unwrap_or(0) as usize;
                let text = b"Hello, memory!";
                let data: Vec<u8> = (0..n).map(|i| f.written.get(&(a + i as u64)).copied().unwrap_or(if a == V_MEMORY && i < text.len() { text[i] } else { (a as usize + i) as u8 })).collect();
                f.reply(&req, true, json!({ "address": format!("0x{a:X}"), "data": base64_encode(&data) }));
            }
            "writeMemory" => {
                let a = (super::session::parse_address(args["memoryReference"].as_str().unwrap_or_default()).unwrap_or(0) as i64 + args["offset"].as_i64().unwrap_or(0)) as u64;
                let data = args["data"].as_str().and_then(super::session::base64_decode).unwrap_or_default();
                if a == 0 {
                    f.reply(&req, false, json!({ "error": "cannot write at address 0" }));
                    continue;
                }
                for (i, b) in data.iter().enumerate() {
                    f.written.insert(a + i as u64, *b);
                }
                f.reply(&req, true, json!({ "bytesWritten": data.len() }));
            }
            "dataBreakpointInfo" => {
                if args["name"].as_str() == Some("x") {
                    f.reply(&req, true, json!({ "dataId": "x@100", "description": "x (4 bytes)", "accessTypes": ["write", "read", "readWrite"], "canPersist": false }));
                } else {
                    f.reply(&req, true, json!({ "dataId": null, "description": "only x can be watched" }));
                }
            }
            "setInstructionBreakpoints" => {
                let list = args["breakpoints"].as_array().cloned().unwrap_or_default();
                f.instructions = list.iter().filter_map(|b| super::session::parse_address(b["instructionReference"].as_str().unwrap_or_default())).collect();
                let res: Vec<Value> = (0..list.len()).map(|i| json!({ "id": 300 + i, "verified": true })).collect();
                f.reply(&req, true, json!({ "breakpoints": res }));
            }
            "setDataBreakpoints" => {
                let n = args["breakpoints"].as_array().map_or(0, Vec::len);
                f.data_armed = n > 0;
                let res: Vec<Value> = (0..n).map(|i| json!({ "id": 200 + i, "verified": true })).collect();
                f.reply(&req, true, json!({ "breakpoints": res }));
            }
            "completions" => {
                let text = args["text"].as_str().unwrap_or_default();
                let col = (args["column"].as_u64().unwrap_or(1) as usize).saturating_sub(1).min(text.len());
                let before = &text[..col];
                let word = before.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
                let list: Vec<Value> = ["x", "v", "vec_len"].iter().filter(|n| n.starts_with(word)).map(|n| json!({ "label": n, "type": "variable" })).collect();
                f.reply(&req, true, json!({ "targets": list }));
            }
            "next" => {
                f.reply(&req, true, json!({}));
                f.lib_depth = 0;
                if args["granularity"].as_str() == Some("instruction") {
                    f.pc_offset += 4;
                    if f.pc_offset >= 16 {
                        f.pc_offset = 0;
                        f.line += 1;
                    }
                } else {
                    f.pc_offset = 0;
                    f.line += 1;
                }
                f.stopped("step");
            }
            "stepBack" => {
                f.reply(&req, true, json!({}));
                if args["granularity"].as_str() == Some("instruction") && f.pc_offset >= 4 {
                    f.pc_offset -= 4;
                } else {
                    f.line = f.line.saturating_sub(1).max(1);
                    f.pc_offset = if args["granularity"].as_str() == Some("instruction") { 12 } else { 0 };
                }
                f.stopped("step");
            }
            "reverseContinue" => {
                f.reply(&req, true, json!({}));
                f.line = f.bps.iter().filter(|(line, log)| *line < f.line && log.is_none()).map(|(line, _)| *line).max().unwrap_or(1);
                f.pc_offset = 0;
                f.stopped("breakpoint");
            }
            "restartFrame" => {
                f.reply(&req, true, json!({}));
                f.line = 1;
                f.pc_offset = 0;
                f.stopped("restart");
            }
            "stepIn" | "stepOut" => {
                f.reply(&req, true, json!({}));
                if req["command"] == "stepIn" {
                    if f.lib_depth == 0 {
                        f.lib_depth = f.lib_marker();
                    }
                } else {
                    f.lib_depth = f.lib_depth.saturating_sub(1);
                }
                f.stopped("step");
            }
            "continue" => {
                f.reply(&req, true, json!({ "allThreadsContinued": true }));
                if std::mem::take(&mut f.data_armed) {
                    f.line += 1;
                    f.pc_offset = 0;
                    f.stopped_at("data breakpoint", 200);
                    continue;
                }
                // An instruction breakpoint ahead, before the next line's.
                let pc = f.pc();
                let next_line_bp = f.bps.iter().filter(|b| b.0 > f.line && b.1.is_none()).map(|b| CODE_BASE + (b.0 as u64 - 1) * 16).min().unwrap_or(u64::MAX);
                if let Some((i, a)) = f.instructions.iter().enumerate().filter(|(_, a)| **a > pc && **a < next_line_bp).min_by_key(|(_, a)| **a).map(|(i, a)| (i, *a)) {
                    f.line = ((a - CODE_BASE) / 16 + 1) as usize;
                    f.pc_offset = (a - CODE_BASE) % 16;
                    f.stopped_at("instruction breakpoint", 300 + i as i64);
                    continue;
                }
                let from = f.line;
                f.run_from(from);
            }
            "pause" => {
                f.reply(&req, true, json!({}));
                f.stopped("pause");
            }
            "disconnect" | "terminate" => {
                f.reply(&req, true, json!({}));
                f.event("terminated", json!({}));
                return;
            }
            _ => f.reply(&req, false, json!({ "error": "unknown request" })),
        }
    }
}
