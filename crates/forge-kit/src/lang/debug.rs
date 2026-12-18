//! What a language needs from the debugger ([`DebugSupport`]): the
//! adapters that debug its programs, in the order to try them, the
//! `launch` arguments each adapter takes, the breakpoint that stops on a
//! panic, and the build with debug information.
//!
//! [`super::Language::debug`] returns it; by default it is the built-in
//! support of the language's id ([`for_language`]): Rust
//! ([`super::rust::debug`]), Nim ([`super::nim_debug`]), Zig
//! ([`super::zig_debug`]) and Craw ([`super::craw_debug`]).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::debug::AdapterKind;

/// The program to debug.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub stop_on_entry: bool,
}

/// Prepares an interpreted program and the environment-local adapter that launches it.
pub type SourceLaunch =
    fn(&Path, Option<&Path>, &str, &LaunchSpec) -> Result<(crate::debug::Adapter, Value), String>;

/// A language's debugging.
pub trait DebugSupport: Send + Sync {
    /// Prepare a local source launch when this language can run without a compiled binary.
    fn source_launch(&self) -> Option<SourceLaunch> {
        None
    }
    /// Symbols of the program's panic machinery that a breakpoint on panic should stop at (Rust's mangled `rust_panic` and friends).
    fn panic_symbols(&self, _exe: &std::path::Path) -> Vec<String> {
        Vec::new()
    }
    /// Where adapter `kind` is, when this language's tools put it somewhere of their own (Delve in GOPATH/bin).
    fn locate_adapter(&self, _kind: AdapterKind, _configured: &str) -> Option<std::path::PathBuf> {
        None
    }
    /// The adapters that debug its programs on this platform, best first.
    fn adapters(&self) -> Vec<AdapterKind> {
        default_adapters()
    }
    /// The build profile of a debug build (`dev`).
    fn debug_profile(&self) -> &'static str {
        "dev"
    }
    /// Starts a build with debug information when the language's own
    /// build (with [`debug_profile`](Self::debug_profile)) has none.
    /// `Err` gives the callback back: that build is the one.
    fn debug_build(
        &self,
        _dir: &Path,
        _program: &Path,
        on_event: super::BuildCallback,
    ) -> Result<crate::build::Job, super::BuildCallback> {
        Err(on_event)
    }
    /// More arguments for the adapter's program (GDB's auto-load path).
    fn adapter_args(&self, _adapter: AdapterKind) -> Vec<String> {
        Vec::new()
    }
    /// Functions to break on for "Break on Panic" (`rust_begin_unwind`).
    fn panic_functions(&self) -> &'static [&'static str] {
        &[]
    }
    /// A stack frame's function name as the language writes it (the
    /// adapter gives the symbol: Nim's are mangled C names).
    fn frame_name(&self, name: &str) -> String {
        name.to_string()
    }
    /// A local variable's name as the source writes it (Nim's C locals
    /// are `count_1`): inline values match it against the source.
    fn local_name(&self, name: &str) -> String {
        name.to_string()
    }
    /// What the Call Stack calls a frame without source named `name` at
    /// `line` (the adapter's disassembly line) when the name says
    /// nothing (`None`: the name is kept): a bare address, or a symbol
    /// far before the code (the nearest one the adapter knows), is
    /// external code; Nim and Zig name the CCL runtime's frames (a
    /// release library without symbols).
    fn library_frame(&self, name: &str, line: usize) -> Option<&'static str> {
        unknown_function(name, line).then_some(EXTERNAL_CODE)
    }
    /// The adapter's exception filters for "Break on Panic".
    fn panic_filters(&self, _adapter: AdapterKind) -> &'static [&'static str] {
        &[]
    }
    /// The `launch` request's arguments for `adapter`.
    fn launch_arguments(&self, adapter: AdapterKind, spec: &LaunchSpec) -> Value {
        generic_launch(adapter, spec)
    }
    /// The `attach` request's arguments for process `pid`.
    fn attach_arguments(&self, adapter: AdapterKind, pid: u32, program: Option<&Path>) -> Value {
        let mut v = json!({ "pid": pid });
        if let Some(p) = program {
            v["program"] = json!(p.to_string_lossy());
        }
        if adapter == AdapterKind::CodeLldb {
            v["type"] = json!("lldb");
            v["request"] = json!("attach");
        }
        v
    }
}

/// The Call Stack's name of code without symbols.
pub const EXTERNAL_CODE: &str = "[External Code]";
/// The Call Stack's name of the CCL runtime's frames (Nim, Zig).
pub const CCL_RUNTIME_CODE: &str = "[CCL runtime]";

/// Whether a frame's name is only its address (`14002E44E`, `0x7ff6...`).
pub fn is_address(name: &str) -> bool {
    let hex = name
        .strip_prefix("0x")
        .or_else(|| name.strip_prefix("0X"))
        .unwrap_or(name);
    hex.len() >= 8
        && hex.chars().all(|c| c.is_ascii_hexdigit())
        && hex.chars().any(|c| c.is_ascii_digit())
}

/// Whether a frame without source at the disassembly line `line` names
/// no function: only its address, or a symbol thousands of lines before
/// (the nearest export of a library without symbols).
pub fn unknown_function(name: &str, line: usize) -> bool {
    is_address(name) || line > 10_000
}

/// The Nim and Zig runtime's frames without source: its exports
/// (`ccl_click`, or the nearest one to an internal function), bare
/// addresses and symbols far away.
pub fn ccl_runtime_frame(name: &str, line: usize) -> Option<&'static str> {
    (name.starts_with("ccl_") || unknown_function(name, line)).then_some(CCL_RUNTIME_CODE)
}

/// The adapters to try when a language does not say: CodeLLDB and
/// lldb-dap (they read PDB on Windows), then GDB.
pub fn default_adapters() -> Vec<AdapterKind> {
    vec![
        AdapterKind::CodeLldb,
        AdapterKind::LldbDap,
        AdapterKind::Gdb,
    ]
}

/// The arguments every adapter understands, in its own names.
pub fn generic_launch(adapter: AdapterKind, spec: &LaunchSpec) -> Value {
    let program = spec.program.to_string_lossy().to_string();
    let cwd = spec.cwd.to_string_lossy().to_string();
    match adapter {
        AdapterKind::Gdb => {
            let mut v = json!({
                "program": program,
                "args": spec.args,
                "cwd": cwd,
                "stopAtBeginningOfMainSubprogram": spec.stop_on_entry,
            });
            // GDB's `env` is the inferior's whole environment, not an
            // addition: without variables of its own the program inherits
            // the IDE's; with some, they go on top of the IDE's.
            if !spec.env.is_empty() {
                let mut env: serde_json::Map<String, Value> = std::env::vars()
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect();
                for (k, v) in &spec.env {
                    env.insert(k.clone(), Value::String(v.clone()));
                }
                v["env"] = Value::Object(env);
            }
            v
        }
        AdapterKind::LldbDap => json!({
            "program": program,
            "args": spec.args,
            "cwd": cwd,
            "env": spec.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
            "stopOnEntry": spec.stop_on_entry,
        }),
        // craw dap runs the program itself (the interpreter): the source file is the program.
        AdapterKind::CrawDap => json!({
            "program": program,
            "args": spec.args,
            "cwd": cwd,
            "stopOnEntry": spec.stop_on_entry,
        }),
        // Delve runs a program already built (`exec`); Go's debug build is made by the IDE first.
        AdapterKind::DelveDap => json!({
            "request": "launch",
            "mode": "exec",
            "program": program,
            "args": spec.args,
            "cwd": cwd,
            "env": spec.env.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect::<serde_json::Map<String, Value>>(),
            "stopOnEntry": spec.stop_on_entry,
        }),
        AdapterKind::Debugpy => json!({
            "type": "debugpy", "request": "launch", "console": "internalConsole",
            "program": program, "args": spec.args, "cwd": cwd, "stopOnEntry": spec.stop_on_entry,
            "env": spec.env.iter().cloned().collect::<std::collections::BTreeMap<_, _>>(),
        }),
        AdapterKind::CodeLldb => json!({
            "type": "lldb",
            "request": "launch",
            "name": "Final Forge",
            "program": program,
            "args": spec.args,
            "cwd": cwd,
            "env": spec.env.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect::<serde_json::Map<String, Value>>(),
            "stopOnEntry": spec.stop_on_entry,
            // The program's output comes as output events (no terminal).
            "terminal": "console",
        }),
    }
}

/// A language's debugging support by its id (`None`: no debugger yet).
pub fn for_language(_id: &str) -> Option<&'static dyn DebugSupport> {
    None
}
