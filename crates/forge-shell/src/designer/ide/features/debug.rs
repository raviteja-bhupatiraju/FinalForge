//! The debugger in the IDE: the Debug menu and tool bar buttons, the
//! breakpoints in the editors' gutter, the execution point, the Debug
//! Console, Call Stack, Locals, Watches and Breakpoints panes, hover
//! evaluation, Tools > Options > Debugger, and the keyboard schemes.
//!
//! The protocol and sessions are `crate::debug`; what each language needs
//! is its `crate::lang::debug::DebugSupport`.
//!
//! # Keys
//!
//! The IDE keeps Delphi's keys: F9 runs, F5 toggles a breakpoint, F7
//! steps into, F8 steps over, Shift+F8 runs until return (Step Out), F4
//! runs to the cursor, Ctrl+F5 adds a watch, Ctrl+F7 evaluates, Ctrl+F2
//! stops.  Start Debugging is Shift+F9; F9 itself continues a paused
//! program and, when breakpoints are set, starts under the debugger (as
//! Delphi's Run does).  Visual Studio's keys that clash with nothing are
//! extra keys (F10, Shift+F11, Ctrl+F10, Shift+F5, Shift+Ctrl+F5);
//! Tools > Options > Debugger switches to the whole Visual Studio scheme
//! (F5, F9, F10, F11...) or to Delphi's own (F9 starts debugging).

mod console;
mod dialogs;
mod edit;
#[cfg(test)]
mod freshness_tests;
mod install_ui;
mod lifecycle;
mod options_page;
mod paging;
mod paging_requests;
mod panes;
mod remote_launch;
mod variable_update;
mod views;
pub mod visual;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::debug::session::{BreakpointResult, Scope, Thread};
use crate::debug::{
    Adapter, AdapterKind, DebugSession, DebugState, SessionConfig, SessionEvent, SessionState,
    StackFrame, Variable, adapters,
};
use crate::lang::Language;
use crate::lang::debug::{DebugSupport, LaunchSpec};
use crate::workflow::report_problem;
use ccl::extra::TextPos;

pub use panes::{Pane, Panes};

/// What the debugger's notifications are headed.
const PROBLEM_SOURCE: &str = "Debugger";

/// The decorations layer.
pub const LAYER: &str = "debug";
/// The inline values' layer (ghost text at the end of lines).
pub const INLINE_LAYER: &str = "debug-inline";

// ---- pages --------------------------------------------------------------------------
pub const PAGE_CONSOLE: &str = "debug.console";
pub const PAGE_STACK: &str = "debug.stack";
pub const PAGE_LOCALS: &str = "debug.locals";
pub const PAGE_WATCHES: &str = "debug.watches";
pub const PAGE_BREAKPOINTS: &str = "debug.breakpoints";
pub const PAGE_THREADS: &str = "debug.threads";
pub const PAGE_MODULES: &str = "debug.modules";
pub const PAGE_MEMORY: &str = "debug.memory";
pub const PAGE_VISUAL: &str = "debug.visual";

// ---- commands -------------------------------------------------------------------------
pub const START: &str = "Debug.Start";
pub const CONTINUE: &str = "Debug.Continue";
pub const RUN_NO_DEBUG: &str = "Debug.RunWithoutDebugging";
pub const ATTACH: &str = "Debug.Attach";
pub const PAUSE: &str = "Debug.Pause";
pub const STOP: &str = "Debug.Stop";
pub const RESTART: &str = "Debug.Restart";
pub const STEP_OVER: &str = "Debug.StepOver";
pub const STEP_INTO: &str = "Debug.StepInto";
pub const STEP_OUT: &str = "Debug.StepOut";
pub const STEP_BACK: &str = "Debug.StepBack";
pub const REVERSE_CONTINUE: &str = "Debug.ReverseContinue";
pub const RESTART_FRAME: &str = "Debug.RestartFrame";
pub const RUN_TO_CURSOR: &str = "Debug.RunToCursor";
pub const TOGGLE_BP: &str = "Debug.ToggleBreakpoint";
pub const BP_PROPERTIES: &str = "Debug.BreakpointProperties";
pub const BP_ENABLE: &str = "Debug.EnableBreakpoint";
pub const BP_DELETE_ALL: &str = "Debug.DeleteAllBreakpoints";
pub const BREAK_ON_PANIC: &str = "Debug.BreakOnPanic";
pub const ADD_WATCH: &str = "Debug.AddWatch";
pub const EVALUATE: &str = "Debug.Evaluate";
pub const SETUP: &str = "Debug.Setup";
pub const SHOW_CONSOLE: &str = "Debug.ShowConsole";
pub const SHOW_STACK: &str = "Debug.ShowCallStack";
pub const SHOW_LOCALS: &str = "Debug.ShowLocals";
pub const SHOW_WATCHES: &str = "Debug.ShowWatches";
pub const SHOW_BREAKPOINTS: &str = "Debug.ShowBreakpoints";
pub const SHOW_THREADS: &str = "Debug.ShowThreads";
pub const SHOW_MODULES: &str = "Debug.ShowModules";
pub const SHOW_MEMORY: &str = "Debug.ShowMemory";
pub const SHOW_DISASSEMBLY: &str = "Debug.ShowDisassembly";
pub const SET_NEXT: &str = "Debug.SetNextStatement";
pub const STEP_INSTRUCTION: &str = "Debug.StepOverInstruction";
pub const STEP_INTO_INSTRUCTION: &str = "Debug.StepIntoInstruction";
pub const EXCEPTIONS: &str = "Debug.ExceptionSettings";
pub const NEW_FUNCTION_BP: &str = "Debug.NewFunctionBreakpoint";
pub const DATA_BP: &str = "Debug.BreakWhenValueChanges";
pub const VIEW_MEMORY: &str = "Debug.ViewMemory";
pub const EDIT_VALUE: &str = "Debug.EditValue";
pub const INLINE_VALUES: &str = "Debug.InlineValues";
pub const DOWNLOAD_ADAPTER: &str = "Debug.DownloadAdapter";
pub const VISUALIZE: &str = "Debug.VisualizeData";
pub const SHOW_VISUAL: &str = "Debug.ShowDataVisualizer";

const M: &str = "&Debug";
const W: &str = "&Debug/&Windows";
// Breakpoints other than F5's have a submenu: Debug has more items than
// letters for their access keys.
const NB: &str = "&Debug/Brea&kpoints";
// Stepping by instruction, the data and disassembly views, and the adapter
// setup have submenus for the same reason.
const SI: &str = DV;
const DV: &str = "&Debug/Code and Data Views";
const DA: &str = "&Debug/Debug Adapters";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(START, "&Start Debugging")
        .menu(M)
        .group(10)
        .key("Shift+F9")
        .extra_keys(&["F9"])
        .tool(
            "debug",
            "Start debugging: build with debug information and run under the debugger",
        ),
    // (F9 is Start's extra key, and Start continues a paused program: one command has the key, not two.)
    CommandSpec::new(CONTINUE, "&Continue").menu(M).group(10),
    CommandSpec::new(RUN_NO_DEBUG, "Run &Without Debugging")
        .menu(M)
        .group(10),
    CommandSpec::new(ATTACH, "&Attach to Process...")
        .menu(M)
        .group(10),
    CommandSpec::new(PAUSE, "&Pause")
        .menu(M)
        .group(15)
        .tool("pause", "Pause the program"),
    CommandSpec::new(STOP, "S&top Debugging")
        .menu(M)
        .group(15)
        .key("Shift+F5")
        .tool("stop", "Stop debugging (Run > Program Reset, Ctrl+F2, too)"),
    CommandSpec::new(RESTART, "&Restart")
        .menu(M)
        .group(15)
        .key("Shift+Ctrl+F5")
        .tool("restart", "Restart: stop, build and debug again"),
    CommandSpec::new(STEP_OVER, "Step &Over")
        .menu(M)
        .group(20)
        .key("F8")
        .extra_keys(&["F10"])
        .tool("step_over", "Step over: run the current line"),
    CommandSpec::new(STEP_INTO, "Step &Into")
        .menu(M)
        .group(20)
        .key("F7")
        .tool("step_into", "Step into the call on this line"),
    CommandSpec::new(STEP_OUT, "Step O&ut")
        .menu(M)
        .group(20)
        .key("Shift+F8")
        .extra_keys(&["Shift+F11"])
        .tool("step_out", "Step out: run until this function returns"),
    CommandSpec::new(VISUALIZE, "Visualize Data...")
        .menu(DV)
        .group(30),
    CommandSpec::new(SHOW_VISUAL, "Data Visualizer").menu(W),
    CommandSpec::new(STEP_BACK, "Step Back").menu(M).group(20),
    CommandSpec::new(REVERSE_CONTINUE, "Reverse Continue")
        .menu(M)
        .group(20),
    CommandSpec::new(RESTART_FRAME, "Restart Frame")
        .menu(M)
        .group(20),
    CommandSpec::new(RUN_TO_CURSOR, "Run to C&ursor")
        .menu(M)
        .group(20)
        .key("F4")
        .extra_keys(&["Ctrl+F10"])
        .context("Run to C&ursor"),
    // Visual Studio's key, taken while paused (Peek Definition and Run
    // Test at Cursor have it otherwise).
    CommandSpec::new(SET_NEXT, "Set &Next Statement\tShift+Ctrl+F10")
        .menu(DV)
        .group(20)
        .extra_keys(&["Shift+Ctrl+F10"])
        .context("Set &Next Statement\tShift+Ctrl+F10"),
    CommandSpec::new(STEP_INSTRUCTION, "Step &Over Instruction")
        .menu(SI)
        .group(20),
    CommandSpec::new(STEP_INTO_INSTRUCTION, "Step &Into Instruction")
        .menu(SI)
        .group(20),
    CommandSpec::new(TOGGLE_BP, "Toggle &Breakpoint")
        .menu(M)
        .group(30)
        .key("F5")
        .context("Toggle &Breakpoint")
        .tool("breakpoint", "Toggle a breakpoint on the caret's line"),
    CommandSpec::new(NEW_FUNCTION_BP, "New &Function Breakpoint...")
        .menu(NB)
        .group(30),
    CommandSpec::new(DATA_BP, "New D&ata Breakpoint (Break When Value Changes)")
        .menu(NB)
        .group(30),
    CommandSpec::new(BP_PROPERTIES, "Breakpoint &Properties...")
        .menu(NB)
        .group(30)
        .context("Breakpoint &Properties..."),
    CommandSpec::new(BP_ENABLE, "&Enable/Disable Breakpoint")
        .menu(NB)
        .group(30),
    CommandSpec::new(BP_DELETE_ALL, "&Delete All Breakpoints")
        .menu(NB)
        .group(30),
    CommandSpec::new(BREAK_ON_PANIC, "Break on Pa&nic")
        .menu(NB)
        .group(30)
        .check(),
    CommandSpec::new(EXCEPTIONS, "E&xception Settings...")
        .menu(NB)
        .group(30)
        .key("Ctrl+Alt+E"),
    CommandSpec::new(ADD_WATCH, "Add &Watch...")
        .menu(M)
        .group(40)
        .key("Ctrl+F5")
        .context("Add &Watch"),
    CommandSpec::new(EVALUATE, "E&valuate...")
        .menu(DV)
        .group(40)
        .key("Ctrl+F7")
        .context("E&valuate"),
    CommandSpec::new(SHOW_DISASSEMBLY, "Go To &Disassembly")
        .menu(DV)
        .group(40)
        .key("Ctrl+Alt+D")
        .context("Go To &Disassembly"),
    CommandSpec::new(INLINE_VALUES, "Show &Inline Values")
        .menu(DV)
        .group(40)
        .check(),
    CommandSpec::new(SHOW_CONSOLE, "Debug &Console")
        .menu(W)
        .group(50),
    CommandSpec::new(SHOW_STACK, "Call &Stack")
        .menu(W)
        .group(50),
    CommandSpec::new(SHOW_LOCALS, "&Locals").menu(W).group(50),
    CommandSpec::new(SHOW_WATCHES, "&Watches").menu(W).group(50),
    CommandSpec::new(SHOW_BREAKPOINTS, "&Breakpoints")
        .menu(W)
        .group(50),
    CommandSpec::new(SHOW_THREADS, "&Threads").menu(W).group(55),
    CommandSpec::new(SHOW_MODULES, "&Modules").menu(W).group(55),
    CommandSpec::new(SHOW_MEMORY, "Me&mory")
        .menu(W)
        .group(55)
        .key("Ctrl+Alt+M"),
    CommandSpec::new(SHOW_DISASSEMBLY, "&Disassembly")
        .menu(W)
        .group(55),
    // The Locals pane's context menu (and the palette).
    CommandSpec::new(VIEW_MEMORY, "Debug: View Memory of the Selected Variable"),
    CommandSpec::new(EDIT_VALUE, "Debug: Edit the Selected Variable's Value"),
    CommandSpec::new(SETUP, "Debugger Se&tup...")
        .menu(DA)
        .group(60),
    CommandSpec::new(DOWNLOAD_ADAPTER, "Download Debug &Adapter (CodeLLDB)...")
        .menu(DA)
        .group(60),
    // The Test Explorer's Debug Test (palette and its own buttons).
    CommandSpec::new(
        crate::lang::testing::DEBUG_LAUNCH_COMMAND,
        "Debug: Debug the Test Explorer's Test",
    ),
];

/// A command by id.
pub fn cmd(id: &'static str) -> IdeCommand {
    IdeCommand::Ext(ExtCommand(id))
}

// ---- settings ----------------------------------------------------------------------
pub const SET_ADAPTER: &str = "debug.adapter";
pub const SET_PANIC: &str = "debug.break_on_panic";
pub const SET_KEYS: &str = "debug.keys";
pub const SET_KEYS_APPLIED: &str = "debug.keys.applied";
pub const SET_SMART_F9: &str = "debug.f9";
pub const SET_INLINE: &str = "debug.inline_values";

/// The setting of adapter `kind`'s path.
pub fn path_setting(kind: AdapterKind) -> String {
    format!("debug.path.{}", kind.id())
}

/// The keys of a keyboard scheme (the commands it changes).
pub fn scheme_keys(scheme: &str) -> &'static [(IdeCommand, &'static str)] {
    const DELPHI: &[(IdeCommand, &str)] = &[
        (IdeCommand::Ext(ExtCommand(START)), "F9"),
        (IdeCommand::RunApp, "Shift+Ctrl+F9"),
        // Delphi has no form preview key.
        (IdeCommand::Run, ""),
    ];
    const VS: &[(IdeCommand, &str)] = &[
        (IdeCommand::Ext(ExtCommand(START)), "F5"),
        (IdeCommand::RunApp, "Ctrl+F5"),
        (IdeCommand::Ext(ExtCommand(TOGGLE_BP)), "F9"),
        (IdeCommand::Ext(ExtCommand(STEP_OVER)), "F10"),
        (IdeCommand::Ext(ExtCommand(STEP_INTO)), "F11"),
        (IdeCommand::Ext(ExtCommand(STEP_OUT)), "Shift+F11"),
        (IdeCommand::Ext(ExtCommand(RUN_TO_CURSOR)), "Ctrl+F10"),
        (IdeCommand::Ext(ExtCommand(ADD_WATCH)), ""),
        (IdeCommand::Ext(ExtCommand(EVALUATE)), "Shift+F9"),
        // F11 steps in; the Object Inspector takes VS's Properties key.
        (IdeCommand::ToggleInspector, "F4"),
    ];
    match scheme {
        "delphi" => DELPHI,
        "vs" => VS,
        _ => &[],
    }
}

/// Where the program is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// Building for debugging.
    Building,
    /// The adapter starts the program.
    Starting,
    Running,
    Paused,
}

/// What a request's answer is for.
#[derive(Clone, Debug)]
enum Tag {
    Visual {
        request: u64,
        row: Option<usize>,
    },
    VisualEvaluate {
        request: u64,
    },
    Page {
        pane: panes::Pane,
        epoch: u64,
        node: NodeId,
        page: paging::Page,
    },
    /// The variables of scope `scope` (the Locals pane's roots).
    Scope {
        epoch: u64,
        node: Option<NodeId>,
    },
    /// Watch `index`.
    Watch {
        epoch: u64,
        index: usize,
    },
    /// Hover in `editor` at `pos`.
    Hover {
        path: PathBuf,
        pos: TextPos,
        expr: String,
    },
    /// A Debug Console line or Evaluate.
    Console {
        expr: String,
    },
    /// The AI assistant's debug_evaluate tool.
    Tool,
    /// Set Next Statement to `line` (1-based).
    Goto {
        line: usize,
    },
    /// A value edited in place: the node, its text before.
    SetValue {
        pane: panes::Pane,
        node: NodeId,
        name: String,
        type_name: Option<String>,
        old: String,
    },
    /// The Disassembly's instructions; `retry`: a first answer without the
    /// program counter is asked again from the program counter itself.
    Disassembly {
        retry: bool,
    },
    Memory,
    /// View Memory looks for a variable's heap buffer among its children:
    /// the fields still to look into, how many requests were made.
    MemoryProbe {
        var: Variable,
        queue: Vec<i64>,
        asked: u8,
    },
    /// Then (GDB's printers show elements without addresses) the standard
    /// library's pointer field, by the paths still to try.
    MemoryPointer {
        var: Variable,
        left: Vec<String>,
    },
    /// Write Memory at `address`.
    MemoryWrite {
        address: u64,
        count: usize,
    },
    /// The Memory view's address box held an expression: its address.
    MemoryAddress {
        expr: String,
    },
    /// A Locals row's value evaluated again (GDB, after a memory write).
    Revalued {
        node: NodeId,
        name: String,
    },
    /// Break When Value Changes on `name`; `saved`: arming the project's
    /// data breakpoint with that id (quietly: it waits when it cannot).
    DataInfo {
        name: String,
        saved: Option<u64>,
    },
    /// Completions of the console's text.
    Completions {
        text: String,
        column: usize,
    },
}

/// The program to launch once the build is done.
#[derive(Clone)]
struct PendingLaunch {
    dir: PathBuf,
    language: &'static dyn Language,
    /// Run to this line (Run to Cursor before the program started).
    run_to: Option<(PathBuf, usize)>,
}

/// The debugger feature.
#[derive(Default)]
pub struct DebugFeature {
    /// Step Into's filter of library frames (`stepfilter.rs`).
    pub step_filter: super::stepfilter::StepState,
    /// The project whose breakpoints and watches are loaded.
    root: Option<PathBuf>,
    /// Projects whose unreadable breakpoints file was reported.
    unreadable: Vec<PathBuf>,
    /// The last save failed (and was reported).
    save_failed: bool,
    pub state: DebugState,
    pub session: Option<DebugSession>,
    pub phase: Phase,
    poll_queued: Arc<AtomicBool>,
    launch: Option<PendingLaunch>,
    /// The executable the debug build reported.
    built_exe: Arc<Mutex<Option<PathBuf>>>,
    /// The build running now is the debugger's.
    awaiting_build: bool,
    /// Bumped per program lookup after a build (an older answer is stale).
    exe_lookup: u64,
    /// The language and folder of the session (for Restart).
    last_launch: Option<PendingLaunch>,
    /// The debugging support of the running session's language (its
    /// frames' names).
    session_support: Option<&'static dyn DebugSupport>,
    restart_pending: bool,
    /// The session has not stopped yet (the first stop shows Locals).
    first_stop: bool,
    /// The program's arguments for the next launch instead of Run >
    /// Parameters (a test's filter).
    args_override: Option<Vec<String>>,
    // The paused program.
    pub threads: Vec<Thread>,
    pub thread_id: Option<i64>,
    pub frames: Vec<StackFrame>,
    pub frame_index: usize,
    pub stop_reason: String,
    /// The execution point and the selected frame's line (0-based).
    exec: Option<(PathBuf, usize, bool)>,
    /// Files with an execution mark (to clear them).
    exec_files: Vec<PathBuf>,
    /// The adapter's breakpoint ids → ours.
    adapter_ids: HashMap<i64, u64>,
    /// What the last `setBreakpoints` of a file sent: the path the
    /// adapter got, ours, and our ids in order.
    sent: Vec<(PathBuf, PathBuf, Vec<u64>)>,
    /// The spelling of a file the debug information has, when it is not
    /// the IDE's (a short `A12345~1` name for a long one): CodeLLDB said
    /// so when it could not place a breakpoint.
    path_alias: HashMap<PathBuf, PathBuf>,
    /// Run to Cursor's breakpoint: removed when the program stops.
    temp_breakpoint: Option<(PathBuf, usize, u64)>,
    next_tag: u64,
    tags: HashMap<u64, Tag>,
    /// Bumped when the panes are refilled (stale answers are dropped).
    epoch: u64,
    /// Program output not ended by a newline yet.
    partial: String,
    /// What `local_path` found for frame paths this session (LSPDBG-13).
    frame_paths: HashMap<PathBuf, PathBuf>,
    /// When `partial` last grew: a prompt is shown after a moment (LSPDBG-12).
    partial_at: Option<Instant>,
    stop_requested: Option<Instant>,
    /// Hover result shown: kept on top of the language server's hover.
    hover_shown: Option<(PathBuf, TextPos, String, Instant)>,
    pub ui: Panes,
    me: Option<ComponentId>,
    /// Answers to [`DebugFeature::evaluate_for_tool`]: `(tag, value)`.
    pub tool_answers: Vec<(u64, Result<String, String>)>,
    /// The selected frame's locals (name, value): the inline values.
    pub inline_vars: Vec<(String, String)>,
    /// Locals the language names differently in source than the adapter
    /// does (Nim's `count_1` is `count`): `(source name, adapter name)`,
    /// for expressions typed or hovered in the source's names.
    local_aliases: Vec<(String, String)>,
    /// The file showing inline values.
    inline_file: Option<PathBuf>,
    /// The modules loaded (Modules pane).
    pub modules: Vec<crate::debug::session::Module>,
    /// The data breakpoints (the project keeps them; each session arms
    /// them again).
    pub data_bps: Vec<DataBp>,
    /// The instruction breakpoints of the session (the Disassembly's).
    pub instr_bps: Vec<InstrBp>,
    /// The function breakpoints sent last (ours, in order).
    sent_functions: Vec<u64>,
    /// Set Next Statement was asked for: the stop that follows is its own
    /// (CodeLLDB gives it no reason).
    goto_requested: bool,
    /// More names of the panic functions for this session's adapter (the
    /// program's mangled one, for LLDB).
    extra_panic: Vec<String>,
    /// The adapter's ids of the hidden function breakpoints that stop where
    /// the project's data breakpoints can be set again.
    arming_ids: Vec<i64>,
    /// Stopped at one of them: continue once the data breakpoints are set.
    arm_continue: bool,
    /// The data breakpoints being set again (their answers still to come).
    arm_pending: usize,
    /// The data breakpoints whose function was stopped in this session
    /// (no hidden breakpoint for them any more).
    arm_tried: Vec<u64>,
    /// The Disassembly tab.
    pub disasm: Option<views::DisasmTab>,
    /// The Memory view's address and bytes.
    pub memory: views::MemoryView,
    /// The Debug Console's history and completions.
    pub console: console::ConsoleState,
    pub visual: visual::Visualizer,
    /// Fetching CodeLLDB (Debug > Download Debug Adapter).
    fetch: Option<Arc<Mutex<install_ui::Fetch>>>,
    /// Start debugging once the adapter is installed.
    start_after_fetch: bool,
}

/// A data breakpoint (Break When Value Changes).  The project keeps its
/// expression and function; the adapter's `data_id` is the session's (empty
/// until the program stops where the variable can be watched).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataBp {
    /// [`DATA_IDS`] and up.
    pub id: u64,
    /// The variable's expression.
    pub name: String,
    /// The function it was set in (where the next session arms it).
    pub function: Option<String>,
    pub description: String,
    pub data_id: String,
    pub enabled: bool,
    pub verified: Option<bool>,
    pub message: Option<String>,
}

impl DataBp {
    /// Set in the adapter this session.
    pub fn armed(&self) -> bool {
        !self.data_id.is_empty()
    }
}

/// Where data breakpoints' ids start.
pub const DATA_IDS: u64 = 1 << 41;

/// An instruction breakpoint (set in the Disassembly): for the session, as
/// addresses change from run to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrBp {
    /// [`INSTR_IDS`] and up.
    pub id: u64,
    pub address: u64,
    /// The function and source line it is in (`main.rs:13  orders::main`).
    pub label: String,
    pub enabled: bool,
    pub verified: Option<bool>,
    pub message: Option<String>,
}

/// Where instruction breakpoints' ids start.
pub const INSTR_IDS: u64 = 1 << 42;

impl DebugFeature {
    fn tag(&mut self, t: Tag) -> u64 {
        self.next_tag += 1;
        self.tags.insert(self.next_tag, t);
        self.next_tag
    }

    pub fn is_active(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.state() != SessionState::Ended)
            || self.phase == Phase::Building
    }
    pub fn is_paused(&self) -> bool {
        self.phase == Phase::Paused
    }
    fn selected_frame(&self) -> Option<&StackFrame> {
        self.frames.get(self.frame_index)
    }
    fn frame_id(&self) -> Option<i64> {
        self.selected_frame().map(|f| f.id)
    }

    fn setting_bool(ide: &Ide, key: &str, default: bool) -> bool {
        ide.feature_setting(key).map_or(default, |v| v == "true")
    }
    fn break_on_panic(ide: &Ide) -> bool {
        Self::setting_bool(ide, SET_PANIC, true)
    }
    /// Inline values on (Debug > Show Inline Values).
    pub fn inline_on(ide: &Ide) -> bool {
        Self::setting_bool(ide, SET_INLINE, true)
    }
    /// The exception filters the user turned on (Exception Settings).
    fn exception_options(&self) -> Vec<(String, Option<String>)> {
        self.state.exception_options()
    }
    /// The enabled function breakpoints (New Breakpoint > Function), then
    /// a hidden one on each function where a data breakpoint the project
    /// keeps waits to be set again.
    fn user_function_breakpoints(&mut self) -> Vec<crate::debug::FunctionBreakpoint> {
        let (mut list, ids) = self.state.requested_functions();
        self.sent_functions = ids;
        // Only where data breakpoints can be set (before the adapter said
        // what it can, they are sent; its capabilities take them back).
        let can = self
            .session
            .as_ref()
            .is_none_or(|s| s.capabilities().is_null() || s.supports("supportsDataBreakpoints"));
        for d in self
            .data_bps
            .iter()
            .filter(|d| can && d.enabled && !d.armed() && !self.arm_tried.contains(&d.id))
        {
            if let Some(f) = &d.function
                && !list.iter().any(|b| b.name == *f)
            {
                list.push(crate::debug::FunctionBreakpoint {
                    name: f.clone(),
                    condition: None,
                    hit_condition: None,
                });
            }
        }
        list
    }
    fn scheme(ide: &Ide) -> String {
        ide.feature_setting(SET_KEYS)
            .unwrap_or_default()
            .to_string()
    }

    /// F9 runs the program (Final Forge's scheme with a Delphi-like key
    /// profile): it debugs too when breakpoints are set, and continues a
    /// paused program.  Other profiles give F9 to other commands.
    fn f9_runs(ide: &Ide) -> bool {
        Self::scheme(ide).is_empty()
            && ide.shortcut_of(IdeCommand::RunApp) == ShortCut::parse("F9").unwrap_or_default()
    }

    // ---- project state --------------------------------------------------------------

    fn load_project(&mut self, ide: &mut Ide, app: &mut App, root: Option<&Path>) {
        self.reset_visual_snapshot(app);
        self.clear_visual(app, "Project changed. Pause a program and load a variable.");
        if let Some(old) = self.root.take() {
            self.clear_all_decorations(ide, app, &old);
        }
        let (state, problem) = root.map(DebugState::load_checked).unwrap_or_default();
        self.state = state;
        if let (Some(root), Some(text)) = (root, problem) {
            self.report_unreadable(root, text);
        }
        self.root = root.map(Path::to_path_buf);
        self.data_bps = self
            .state
            .data
            .iter()
            .enumerate()
            .map(|(i, d)| DataBp {
                id: DATA_IDS + i as u64,
                name: d.name.clone(),
                function: d.function.clone(),
                description: String::new(),
                data_id: String::new(),
                enabled: d.enabled,
                verified: None,
                message: None,
            })
            .collect();
        self.instr_bps.clear();
        for f in self.state.breakpoints.files() {
            self.decorate(ide, app, &f);
        }
        self.refresh_breakpoints_pane(ide, app);
        self.refresh_watches(ide, app);
    }

    /// Loads the breakpoints and watches of the active root when another root's are loaded; a session (or
    /// its build) keeps its own until it ends.
    fn follow_root(&mut self, ide: &mut Ide, app: &mut App) {
        if self.root == ide.project_root || self.is_active() {
            return;
        }
        let Some(root) = ide.project_root.clone() else {
            return;
        };
        if self.sync_lines(ide, app) {
            self.save_state(ide, app);
        }
        self.load_project(ide, app, Some(&root));
    }

    fn clear_all_decorations(&mut self, ide: &mut Ide, app: &mut App, _root: &Path) {
        ide.clear_decoration_layer(app, LAYER);
    }

    /// Writes `.forge/debug.json`.
    fn save_state(&mut self, ide: &mut Ide, app: &App) {
        self.sync_lines(ide, app);
        if let Some(root) = self.root.clone().or_else(|| ide.project_root.clone()) {
            match self.state.save(&root) {
                Ok(problem) => {
                    self.save_failed = false;
                    if let Some(text) = problem {
                        self.report_unreadable(&root, text);
                    }
                }
                Err(e) => {
                    if !std::mem::replace(&mut self.save_failed, true) {
                        report_problem(
                            PROBLEM_SOURCE,
                            format!("Could not save the breakpoints of {}: {e}", root.display()),
                        );
                    }
                }
            }
        }
    }

    /// Tells once that the breakpoints file of `root` cannot be read.
    fn report_unreadable(&mut self, root: &Path, text: String) {
        if !self.unreadable.iter().any(|r| r == root) {
            self.unreadable.push(root.to_path_buf());
            report_problem(PROBLEM_SOURCE, text);
        }
    }

    /// Moves breakpoints to where their gutter marks went (edits above
    /// them); whether one moved.
    fn sync_lines(&mut self, ide: &Ide, app: &App) -> bool {
        let mut moved = false;
        for f in self.state.breakpoints.files() {
            let Some(d) = ide.decorations_of(app, &f, LAYER) else {
                continue;
            };
            let lines: Vec<(u64, usize)> = d
                .gutter
                .iter()
                .filter(|m| m.tag != 0)
                .map(|m| (m.tag, m.line))
                .collect();
            moved |= self.state.breakpoints.follow_lines(&lines);
        }
        moved
    }

    // ---- decorations ----------------------------------------------------------------

    /// Repaints the breakpoints and the execution point of `path`.
    fn decorate(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let dark = ide.dark_editors();
        let active = self.session.is_some();
        let mut d = Decorations::default();
        let red = Color::Rgb(0xE0, 0x30, 0x30);
        let gray = Color::Rgb(0x90, 0x90, 0x90);
        let exec_line = self
            .exec
            .as_ref()
            .filter(|(p, _, _)| crate::lsp::same_path(p, path))
            .map(|(_, l, top)| (*l, *top));
        for b in self.state.breakpoints.in_file(path) {
            let unplaced = active && b.verified == Some(false);
            let (glyph, color) = match () {
                _ if !b.enabled => (GutterGlyph::Ring, red),
                _ if unplaced => (GutterGlyph::Ring, gray),
                _ if b.is_logpoint() => (GutterGlyph::Diamond, Color::Rgb(0xD0, 0x80, 0x10)),
                _ if b.is_conditional() => (GutterGlyph::Diamond, red),
                _ => (GutterGlyph::Dot, red),
            };
            let tip = if b.is_logpoint() {
                format!("Logpoint: {}", b.describe())
            } else {
                format!("Breakpoint: {}", b.describe())
            };
            d.gutter.push(
                GutterMark::new(b.line, glyph, color)
                    .with_tooltip(tip)
                    .with_tag(b.id),
            );
            if b.enabled && !unplaced && !b.is_logpoint() && exec_line.map(|e| e.0) != Some(b.line)
            {
                d.backgrounds.push(LineBackground {
                    line: b.line,
                    color: if dark {
                        Color::Rgb(0x5A, 0x22, 0x22)
                    } else {
                        Color::Rgb(0xFF, 0xD8, 0xD8)
                    },
                });
            }
            d.overview.push(OverviewMark {
                line: b.line,
                color: red,
                lane: OverviewLane::Left,
            });
        }
        if let Some((line, top)) = exec_line {
            let (arrow, bg) = if top {
                (
                    Color::Rgb(0xF0, 0xC0, 0x00),
                    if dark {
                        Color::Rgb(0x5A, 0x50, 0x10)
                    } else {
                        Color::Rgb(0xFF, 0xF2, 0x9E)
                    },
                )
            } else {
                (
                    Color::Rgb(0x30, 0xA0, 0x50),
                    if dark {
                        Color::Rgb(0x1E, 0x46, 0x28)
                    } else {
                        Color::Rgb(0xD6, 0xF2, 0xDC)
                    },
                )
            };
            // The top frame's arrow is dragged to Set Next Statement.
            let movable = top
                && self.frame_index == 0
                && self.phase == Phase::Paused
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.supports("supportsGotoTargetsRequest"));
            let tip = match (top, movable) {
                (true, true) => format!(
                    "Execution point ({}): drag it to another line to run that line next",
                    self.stop_reason
                ),
                (true, false) => format!("Execution point ({})", self.stop_reason),
                _ => "The selected call stack frame".to_string(),
            };
            let mark = GutterMark::new(line, GutterGlyph::Arrow, arrow).with_tooltip(tip);
            d.gutter.push(if movable { mark.draggable() } else { mark });
            d.backgrounds.push(LineBackground { line, color: bg });
            d.overview.push(OverviewMark {
                line,
                color: arrow,
                lane: OverviewLane::Full,
            });
        }
        ide.set_decorations(app, path, LAYER, d);
    }

    /// Moves the execution mark to `path:line` (0-based); `None` clears it.
    fn set_exec(&mut self, ide: &mut Ide, app: &mut App, exec: Option<(PathBuf, usize, bool)>) {
        let old = std::mem::replace(&mut self.exec, exec.clone());
        if let Some((p, _, _)) = old {
            self.decorate(ide, app, &p);
        }
        for p in std::mem::take(&mut self.exec_files) {
            self.decorate(ide, app, &p);
        }
        if let Some((p, line, _)) = exec {
            self.decorate(ide, app, &p);
            self.exec_files.push(p.clone());
            ide.open_file(app, &p, Some(TextPos::new(line, 0)));
            if let Some(e) = ide.editor_of(&p) {
                app[e].reveal(TextPos::new(line, 0), true);
            }
        }
    }

    // ---- breakpoints ----------------------------------------------------------------

    /// The breakpoints of `path` changed: repaint, save, tell the adapter.
    fn breakpoints_changed(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        self.decorate(ide, app, path);
        self.save_state(ide, app);
        self.send_breakpoints(path);
        self.refresh_breakpoints_pane(ide, app);
        self.update_commands(ide, app);
    }

    fn send_breakpoints(&mut self, path: &Path) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (mut req, mut ids) = self.state.breakpoints.requested(path);
        if let Some((p, line, id)) = &self.temp_breakpoint
            && crate::lsp::same_path(p, path)
            && !req.iter().any(|r| r.line == line + 1)
        {
            req.push(crate::debug::SourceBreakpoint {
                line: line + 1,
                condition: None,
                hit_condition: None,
                log_message: None,
            });
            ids.push(*id);
        }
        // As the IDE spells it: that is how the build saw it, so how the
        // debug information names it (CodeLLDB matches paths exactly).
        let ap = self
            .path_alias
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.to_path_buf());
        s.set_breakpoints(&ap, req);
        self.sent
            .retain(|(_, p, _)| !crate::lsp::same_path(p, path));
        self.sent.push((ap, path.to_path_buf(), ids));
    }

    /// F5 (or a gutter click): a breakpoint on `line` of `path`, or none.
    /// A line without code (blank, a comment, an attribute) gets none: the
    /// breakpoint goes on the next line with code a few lines down, else
    /// nowhere.
    pub fn toggle_breakpoint(&mut self, ide: &mut Ide, app: &mut App, path: &Path, line: usize) {
        self.sync_lines(ide, app);
        if let Some(id) = self.state.breakpoints.at(path, line).map(|b| b.id) {
            self.state.breakpoints.remove(id);
            ide.set_status(app, format!("Breakpoint on line {} removed.", line + 1));
            self.breakpoints_changed(ide, app, path);
            return;
        }
        let Some(at) = Self::code_line(ide, app, path, line) else {
            ide.set_status(app, format!("Line {} has no code (a blank line, a comment or an attribute): no breakpoint set.", line + 1));
            return;
        };
        if at != line && self.state.breakpoints.at(path, at).is_some() {
            ide.set_status(
                app,
                format!(
                    "Line {} has no code; the next line with code, {}, has a breakpoint already.",
                    line + 1,
                    at + 1
                ),
            );
            return;
        }
        self.state.breakpoints.add(path, at);
        let moved = if at != line {
            format!(" (line {} has no code)", line + 1)
        } else {
            String::new()
        };
        ide.set_status(app, format!("Breakpoint set on line {}{moved}. Right-click it in the gutter (or Debug > Breakpoint Properties) for a condition, hit count or log message.", at + 1));
        self.breakpoints_changed(ide, app, path);
    }

    /// The line a breakpoint asked for on `line` of `path` goes on (see
    /// [`crate::debug::breakpoints::breakpoint_line`]): the open editor's
    /// text, else the file's; `line` itself when neither can be read.
    fn code_line(ide: &Ide, app: &App, path: &Path, line: usize) -> Option<usize> {
        use crate::debug::breakpoints::{CodeRule, breakpoint_line};
        let lines: Vec<String> = match ide.editor_of(path) {
            Some(e) => (0..app[e].line_count())
                .map(|l| app[e].line_text(l))
                .collect(),
            None => match std::fs::read_to_string(path) {
                Ok(t) => t.lines().map(str::to_string).collect(),
                Err(_) => return Some(line),
            },
        };
        breakpoint_line(&lines, line, CodeRule::for_path(path).as_ref())
    }

    /// The faint dot under the mouse in the glyph margin: a click there
    /// sets a breakpoint.
    fn gutter_hint(ide: &Ide) -> GutterMark {
        let color = if ide.dark_editors() {
            Color::Rgb(0x6A, 0x34, 0x34)
        } else {
            Color::Rgb(0xF0, 0xB0, 0xB0)
        };
        GutterMark::new(0, GutterGlyph::Dot, color).with_tooltip("Click to set a breakpoint")
    }

    /// Sets breakpoint `id`'s state and its condition, hit count and log message.
    pub fn set_breakpoint_properties(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        id: u64,
        enabled: bool,
        (condition, hit, log): (&str, &str, &str),
    ) {
        let Some(b) = self.state.breakpoints.get_mut(id) else {
            return;
        };
        b.enabled = enabled;
        b.condition = condition.trim().to_string();
        b.hit_condition = hit.trim().to_string();
        b.log_message = log.trim().to_string();
        let path = b.path.clone();
        self.breakpoints_changed(ide, app, &path);
    }

    pub fn set_breakpoint_enabled(&mut self, ide: &mut Ide, app: &mut App, id: u64, enabled: bool) {
        let Some(b) = self.state.breakpoints.get_mut(id) else {
            return;
        };
        if b.enabled == enabled {
            return;
        }
        b.enabled = enabled;
        let path = b.path.clone();
        self.breakpoints_changed(ide, app, &path);
    }

    pub fn delete_breakpoint(&mut self, ide: &mut Ide, app: &mut App, id: u64) {
        if let Some(b) = self.state.breakpoints.remove(id) {
            self.breakpoints_changed(ide, app, &b.path);
        }
    }

    /// Deletes every breakpoint: source, function, data and instruction
    /// breakpoints.
    pub fn delete_all_breakpoints(&mut self, ide: &mut Ide, app: &mut App) {
        let files = self.state.breakpoints.files();
        self.state.breakpoints.clear();
        if !self.state.functions.is_empty() {
            self.state.functions.clear();
            self.functions_changed(ide, app);
        }
        if !self.data_bps.is_empty() {
            self.data_bps.clear();
            self.send_data_breakpoints();
            self.data_bps_changed(ide, app);
        }
        if !self.instr_bps.is_empty() {
            self.instr_bps.clear();
            self.instruction_breakpoints_changed(ide, app);
        }
        // Each file repainted and sent; the state saved and the pane
        // refreshed once.
        for f in files {
            self.decorate(ide, app, &f);
            self.send_breakpoints(&f);
        }
        self.save_state(ide, app);
        self.refresh_breakpoints_pane(ide, app);
        self.update_commands(ide, app);
    }

    /// The caret's file and line in the active editor.
    fn caret_line(ide: &Ide, app: &App) -> Option<(PathBuf, usize)> {
        let path = ide.active_path(app)?;
        let e = ide.editor_of(&path)?;
        Some((path, app[e].caret().line))
    }

    fn breakpoint_at_caret(&mut self, ide: &Ide, app: &App) -> Option<u64> {
        self.sync_lines(ide, app);
        let (path, line) = Self::caret_line(ide, app)?;
        self.state.breakpoints.at(&path, line).map(|b| b.id)
    }

    fn adapter_results(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        results: Vec<BreakpointResult>,
    ) {
        let Some((local, ids)) = self
            .sent
            .iter()
            .find(|(p, _, _)| crate::lsp::same_path(p, path))
            .map(|(_, l, i)| (l.clone(), i.clone()))
        else {
            return;
        };
        // "could not be resolved, but a valid location was found at <the
        // debug information's spelling>": sent again with that spelling.
        if let Some(found) = results
            .iter()
            .filter(|r| !r.verified)
            .find_map(|r| r.message.as_deref().and_then(found_location))
            && !self.path_alias.contains_key(&local)
            && !crate::lsp::same_path(&found, path)
            && crate::lsp::same_path(&canonical(&found), &canonical(&local))
        {
            self.path_alias.insert(local.clone(), found);
            self.send_breakpoints(&local);
            return;
        }
        let path = local.as_path();
        for (id, r) in ids.iter().zip(results) {
            if let Some(a) = r.adapter_id {
                self.adapter_ids.insert(a, *id);
            }
            self.apply_result(*id, &r);
        }
        self.decorate(ide, app, path);
        self.refresh_breakpoints_pane(ide, app);
    }

    fn apply_result(&mut self, id: u64, r: &BreakpointResult) {
        let Some(b) = self.state.breakpoints.get_mut(id) else {
            return;
        };
        b.verified = Some(r.verified);
        b.message = r.message.clone();
        // The adapter moved it to a line with code.
        if r.verified
            && let Some(l) = r.line.filter(|l| *l > 0)
        {
            b.line = l - 1;
        }
    }

    // ---- starting -----------------------------------------------------------------------

    /// Debug > Start Debugging: continue a paused program, else build with
    /// debug information and run under the debugger.
    pub fn start(&mut self, ide: &mut Ide, app: &mut App, run_to: Option<(PathBuf, usize)>) {
        if !ide.require_workspace_trust(app, "Debugging") {
            return;
        }
        match self.phase {
            Phase::Paused => {
                self.continue_(ide, app);
                return;
            }
            Phase::Running | Phase::Starting => {
                ide.set_status(app, "The program is running under the debugger (Debug > Pause stops it where it is).");
                return;
            }
            Phase::Building => {
                ide.set_status(app, "Building for debugging...");
                return;
            }
            Phase::Idle => {}
        }
        if ide.building {
            ide.set_status(
                app,
                "A build is running; start debugging when it is done (Ctrl+F2 stops it).",
            );
            return;
        }
        // A configuration that runs in WSL builds and debugs there.
        if ide
            .active_run_config()
            .is_some_and(|c| c.wsl_distro().is_some())
        {
            ide.execute(app, IdeCommand::Ext(ExtCommand(super::wsl::DEBUG)));
            return;
        }
        let active = ide.active_path(app);
        let source_language = |lang: &'static dyn Language| {
            let support = lang.debug()?;
            Some((lang, support, support.source_launch()?))
        };
        let source = active
            .as_deref()
            .and_then(|file| {
                let (lang, support, launch) = source_language(crate::lang::for_path(file)?)?;
                let parent = file.parent()?;
                let root = parent
                    .ancestors()
                    .find(|dir| lang.is_project(dir))
                    .unwrap_or(parent);
                Some((root.to_owned(), lang, support, launch))
            })
            .or_else(|| {
                let root = ide.project_root.as_ref()?;
                let (lang, support, launch) = source_language(crate::lang::of_project(root)?)?;
                Some((root.clone(), lang, support, launch))
            });
        if let Some((dir, language, support, launch)) = source {
            if !ide.require_trust_for(app, &dir, "Debugging") || !ide.save_modified_docs(app) {
                return;
            }
            let configured = ide.tool_paths_for(language.id(), &dir).toolchain;
            let mut spec = LaunchSpec {
                program: active.clone().unwrap_or_default(),
                args: crate::designer::ide::split_args(&ide.settings.run_parameters),
                cwd: dir.clone(),
                env: language.run_env(&configured, &dir),
                stop_on_entry: false,
            };
            if let Some(run) = ide.active_launch(&dir) {
                spec.args = run.args;
                spec.cwd = run.cwd;
                spec.env.extend(run.env);
            }
            match launch(&dir, active.as_deref(), &configured, &spec) {
                Ok((adapter, arguments)) => {
                    self.clear_console(ide, app);
                    self.session_support = Some(support);
                    self.extra_panic.clear();
                    self.temp_breakpoint = run_to.map(|(p, line)| (p, line, u64::MAX));
                    let what =
                        format!("Debugging with {} in {}", adapter.describe(), dir.display());
                    let config = self.session_config(ide, support, adapter, false, arguments, &dir);
                    self.last_launch = Some(PendingLaunch {
                        dir,
                        language,
                        run_to: None,
                    });
                    self.begin(ide, app, config, &what);
                }
                Err(reason) => ide.set_status(app, reason),
            }
            return;
        }
        // The project: a folder project builds directly; a form goes
        // through Run's preparation (saving, handler stubs) first.
        let file = ide
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .filter(|_| !ide.form_closed);
        let form_project = file
            .as_deref()
            .and_then(|p| crate::lang::form_project(Path::new(p)));
        let folder_project = ide
            .project_root
            .clone()
            .and_then(|r| crate::lang::of_project(&r).map(|l| (r, l)));
        let language = form_project
            .as_ref()
            .or(folder_project.as_ref())
            .map_or_else(crate::lang::rust, |(_, l)| *l);
        let Some(support) = language.debug() else {
            ide.set_status(
                app,
                format!("Final Forge cannot debug {} programs yet.", language.name()),
            );
            return;
        };
        if self.find_adapter(ide, support).is_none() {
            self.no_adapter(ide, app, language, support);
            return;
        }
        if form_project.is_none() && folder_project.is_some() && !ide.save_modified_docs(app) {
            return;
        }
        self.clear_console(ide, app);
        self.awaiting_build = true;
        *self.built_exe.lock().unwrap() = None;
        match (form_project, folder_project) {
            (None, Some((dir, l))) => {
                self.launch = Some(PendingLaunch {
                    dir: dir.clone(),
                    language: l,
                    run_to,
                });
                self.debug_build(ide, app, &dir, l, support);
            }
            _ => {
                // Run's own preparation and build, in the debug profile.
                let saved = std::mem::replace(
                    &mut ide.settings.config,
                    support.debug_profile().to_string(),
                );
                ide.start_build(app, false);
                ide.settings.config = saved;
                let dir = ide.build_dir.clone();
                match dir.filter(|_| ide.building) {
                    Some(dir) => {
                        self.launch = Some(PendingLaunch {
                            dir,
                            language,
                            run_to,
                        })
                    }
                    None => {
                        self.awaiting_build = false;
                        return;
                    }
                }
            }
        }
        if ide.building {
            self.phase = Phase::Building;
            ide.set_status_item(app, "debug", "Debug: building");
        } else {
            self.awaiting_build = false;
            self.launch = None;
        }
        self.update_commands(ide, app);
    }

    /// Builds the project in `dir` with debug information, reporting in
    /// Messages like Compile does.
    fn debug_build(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        dir: &Path,
        language: &'static dyn Language,
        support: &dyn DebugSupport,
    ) {
        let Some(program) = ide.toolchain_of(language) else {
            self.awaiting_build = false;
            ide.toolchain_missing(app, language, false);
            return;
        };
        if let Some(job) = ide.run_job.take() {
            job.kill();
        }
        let name = crate::designer::codegen::package_name(dir);
        ide.clear_messages(app);
        let profile = support.debug_profile();
        ide.add_message(
            app,
            format!(
                "Building {name} for debugging ({}) in {}",
                language.build_command_line(profile),
                dir.display()
            ),
            None,
        );
        ide.show_bottom_page(app, ide.messages_page);
        ide.building = true;
        ide.toolchain_missing = false;
        ide.run_after_build = false;
        ide.build_dir = Some(dir.to_path_buf());
        ide.build_tool = language.toolchain().map_or("the build", |t| t.program());
        ide.set_status(app, format!("Building {name} for debugging..."));
        let sender = app.sender();
        let me = ide.me();
        let exe = self.built_exe.clone();
        app.sync();
        let on_event: crate::lang::BuildCallback = Box::new(move |ev| {
            if let crate::designer::build::BuildEvent::Finished { executable, .. } = &ev {
                *exe.lock().unwrap() = executable.clone();
            }
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
            });
        });
        // The active run configuration's binary, example, features and
        // profile (its profile when it names one, else the debug profile).
        let config = ide.active_run_config().filter(|_| language.id() == "rust");
        let job = match config {
            Some(cfg) => {
                let caught = crate::workflow::cargo::Caught::default();
                let step = crate::workflow::cargo::json_step(
                    &program,
                    cfg.cargo_build_args(profile),
                    dir,
                    Vec::new(),
                    cfg.wanted(),
                    &caught,
                    false,
                );
                let (found, exe) = (caught.executable.clone(), self.built_exe.clone());
                Some(crate::designer::build::start_steps(
                    vec![step],
                    None,
                    move |ev| {
                        let done =
                            matches!(ev, crate::designer::build::BuildEvent::Finished { .. });
                        on_event(ev);
                        // The program the configuration wanted (cargo's JSON names it).
                        if done && let Some(p) = found.lock().unwrap().clone() {
                            *exe.lock().unwrap() = Some(p);
                        }
                    },
                ))
            }
            None => match support.debug_build(dir, &program, on_event) {
                Ok(j) => Some(j),
                Err(cb) => language.build(dir, profile, &program, cb),
            },
        };
        ide.build_job = job;
        if ide.build_job.is_none() {
            ide.building = false;
            self.awaiting_build = false;
            ide.set_status(
                app,
                format!("{} projects are not built by Final Forge.", language.name()),
            );
        } else {
            ide.feature_event(app, &IdeEvent::BuildStarted(dir));
        }
    }

    /// The build ended: launch the program it made.
    fn build_finished(&mut self, ide: &mut Ide, app: &mut App, success: bool) {
        if !std::mem::take(&mut self.awaiting_build) {
            return;
        }
        self.phase = Phase::Idle;
        let Some(launch) = self.launch.take() else {
            return;
        };
        if !success {
            ide.set_status_item(app, "debug", "");
            self.update_commands(ide, app);
            return;
        }
        let built = self.built_exe.lock().unwrap().take();
        if built.is_some() {
            self.launch_built(ide, app, launch, built);
            return;
        }
        // The build did not name it: guessed off the UI thread (`cargo
        // metadata` can take seconds), still in the Building phase so Stop
        // cancels it.
        self.phase = Phase::Building;
        self.exe_lookup += 1;
        let (lookup, root, me, dir, language) = (
            self.exe_lookup,
            self.root.clone(),
            ide.me(),
            launch.dir.clone(),
            launch.language,
        );
        self.launch = Some(launch);
        ide.set_status_item(app, "debug", "Debug: finding the program");
        ccl::par::spawn_ui(
            app,
            "debug-exe",
            move || guess_executable(&dir, language),
            move |app, exe| {
                features::with_feature::<DebugFeature, _>(app, me, |f, ide, app| {
                    f.exe_guessed(ide, app, lookup, root, exe)
                });
            },
        );
    }

    /// The program lookup of [`Self::build_finished`] answered: launch it,
    /// unless debugging was stopped or the project changed meanwhile.
    fn exe_guessed(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        lookup: u64,
        root: Option<PathBuf>,
        exe: Option<PathBuf>,
    ) {
        if lookup != self.exe_lookup || self.phase != Phase::Building || self.awaiting_build {
            return;
        }
        let Some(launch) = self.launch.take() else {
            return;
        };
        self.phase = Phase::Idle;
        if self.root != root {
            ide.set_status_item(app, "debug", "");
            self.update_commands(ide, app);
            return;
        }
        self.launch_built(ide, app, launch, exe);
    }

    /// Launches the program the debug build made (`exe`, when found).
    fn launch_built(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        launch: PendingLaunch,
        exe: Option<PathBuf>,
    ) {
        let Some(exe) = exe.filter(|e| e.is_file()) else {
            ide.set_status(app, format!("Built, but the program to debug was not found (a library has no program to run). {}", launch.dir.display()));
            self.update_commands(ide, app);
            return;
        };
        self.launch_program(
            ide,
            app,
            &exe,
            &launch.dir,
            launch.language,
            launch.run_to.clone(),
        );
        self.last_launch = Some(launch);
    }

    /// The adapter to use for `support`'s language: the preferred one when
    /// it is found, else the first found.
    fn find_adapter(&self, ide: &Ide, support: &dyn DebugSupport) -> Option<Adapter> {
        let kinds = support.adapters();
        let preferred = ide
            .feature_setting(SET_ADAPTER)
            .and_then(AdapterKind::by_id)
            .filter(|k| kinds.contains(k));
        let paths: Vec<(AdapterKind, String)> = AdapterKind::ALL
            .iter()
            .map(|k| {
                (
                    *k,
                    ide.feature_setting(&path_setting(*k))
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        adapters::find_first(&kinds, preferred, &|k| {
            paths
                .iter()
                .find(|(x, _)| *x == k)
                .map(|(_, p)| p.clone())
                .unwrap_or_default()
        })
    }

    fn no_adapter(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        language: &dyn Language,
        support: &dyn DebugSupport,
    ) {
        let text = adapters::install_guidance(language.name(), &support.adapters());
        self.console_line(ide, app, &text);
        ide.show_page(app, PAGE_CONSOLE);
        ide.set_status(
            app,
            format!(
                "No debug adapter for {} was found: see the Debug Console for what to install.",
                language.name()
            ),
        );
        // Final Forge can fetch CodeLLDB itself (it asks first).
        if support.adapters().contains(&AdapterKind::CodeLldb)
            && !crate::debug::install::platform_assets().is_empty()
            && crate::debug::client_factory().is_none()
        {
            let r = app.message_dlg(
                "Start Debugging",
                &format!("{text}\n\nFinal Forge can download CodeLLDB for you from its GitHub releases (you see the address and size first; nothing is installed system-wide).\n\nLook up the latest CodeLLDB release now?"),
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r == ModalResult::Yes {
                self.offer_download(ide, app, true);
            }
            return;
        }
        let r = app.message_dlg(
            "Start Debugging",
            &format!("{text}\n\nOpen Tools > Options > Debugger to set an adapter's path?"),
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r == ModalResult::Yes {
            ide.options(app);
        }
    }

    /// Starts `exe` under the debugger (after the build; tests call it
    /// directly).
    pub fn launch_program(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        exe: &Path,
        dir: &Path,
        language: &'static dyn Language,
        run_to: Option<(PathBuf, usize)>,
    ) {
        let Some(support) = language.debug() else {
            return;
        };
        self.session_support = Some(support);
        let Some(mut adapter) = self.find_adapter(ide, support).or_else(|| {
            crate::debug::client_factory().map(|_| Adapter {
                kind: AdapterKind::LldbDap,
                program: PathBuf::from("fake"),
                args: Vec::new(),
            })
        }) else {
            self.no_adapter(ide, app, language, support);
            return;
        };
        adapter.args.extend(support.adapter_args(adapter.kind));
        // LLDB before 22 finds Rust's panic function by its mangled name.
        self.extra_panic = if adapter.kind != AdapterKind::Gdb {
            language
                .debug()
                .map_or_else(Vec::new, |d| d.panic_symbols(exe))
        } else {
            Vec::new()
        };
        // The active run configuration's arguments, folder and environment
        // (a test's own arguments win); else Run > Parameters.
        let run = if self.args_override.is_none() {
            ide.active_launch(dir)
        } else {
            None
        };
        let (args, cwd, env) = match run {
            Some(l) => (l.args, l.cwd, l.env),
            None => {
                // A Craw program finds CCL's C library (with the packages its forms use) by these.
                let env = language.run_env(&ide.settings.tool_paths(language.id()).toolchain, dir);
                (
                    self.args_override.take().unwrap_or_else(|| {
                        crate::designer::ide::split_args(&ide.settings.run_parameters)
                    }),
                    dir.to_path_buf(),
                    env,
                )
            }
        };
        let spec = LaunchSpec {
            program: exe.to_path_buf(),
            args,
            cwd,
            env,
            stop_on_entry: false,
        };
        let mut arguments = support.launch_arguments(adapter.kind, &spec);
        // The fake adapter of the tests reads its source from here.
        if crate::debug::client_factory().is_some() {
            arguments["source"] = serde_json::json!(
                run_to
                    .as_ref()
                    .map(|(p, _)| p.clone())
                    .or_else(|| self.state.breakpoints.files().into_iter().next())
                    .unwrap_or_default()
                    .to_string_lossy()
            );
        }
        self.temp_breakpoint = run_to.map(|(p, l)| (p, l, u64::MAX));
        let config = self.session_config(ide, support, adapter.clone(), false, arguments, dir);
        self.begin(
            ide,
            app,
            config,
            &format!("Debugging {} with {}", exe.display(), adapter.describe()),
        );
        self.last_launch.get_or_insert(PendingLaunch {
            dir: dir.to_path_buf(),
            language,
            run_to: None,
        });
    }

    /// The panic functions' names for `support`'s language, with this
    /// session's extra ones.
    fn panic_functions(&self, support: &dyn DebugSupport) -> Vec<String> {
        let mut v: Vec<String> = support
            .panic_functions()
            .iter()
            .map(|s| s.to_string())
            .collect();
        v.extend(
            self.extra_panic
                .iter()
                .filter(|n| !v.contains(n))
                .cloned()
                .collect::<Vec<_>>(),
        );
        v
    }

    fn session_config(
        &mut self,
        ide: &Ide,
        support: &dyn DebugSupport,
        adapter: Adapter,
        attach: bool,
        arguments: serde_json::Value,
        dir: &Path,
    ) -> SessionConfig {
        let panic = Self::break_on_panic(ide);
        SessionConfig {
            function_breakpoints: if panic {
                self.panic_functions(support)
            } else {
                Vec::new()
            },
            exception_filters: if panic {
                support
                    .panic_filters(adapter.kind)
                    .iter()
                    .map(|s| s.to_string())
                    .collect()
            } else {
                Vec::new()
            },
            adapter,
            attach,
            arguments,
            cwd: Some(dir.to_path_buf()),
            path_map: None,
            exception_options: self.exception_options(),
            user_function_breakpoints: self.user_function_breakpoints(),
        }
    }

    /// Debugs `exe` (a Linux path, built inside WSL distribution `distro`)
    /// with GDB's DAP interpreter running in the distribution: breakpoint
    /// paths go there as `/mnt/c/...`, the stack's paths come back as
    /// Windows paths (Run > Select Target makes a configuration a WSL one;
    /// `features/wsl.rs` builds it first).
    pub fn launch_in_wsl(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        distro: &str,
        exe: &str,
        dir: &Path,
        language: &'static dyn Language,
    ) {
        if self.is_active() {
            ide.set_status(app, "Stop debugging first (Shift+F5).");
            return;
        }
        let Some(support) = language.debug() else {
            ide.set_status(
                app,
                format!("Final Forge cannot debug {} programs yet.", language.name()),
            );
            return;
        };
        if support.source_launch().is_some() {
            ide.set_status(
                app,
                format!("{} debugging supports local launches.", language.name()),
            );
            return;
        }
        let map = crate::remote::PathMap::new(distro);
        let dir_linux = map.remote(dir);
        // rustc's pretty printers from the distribution's toolchain (see
        // `lang::rust::debug::gdb_args`).
        let script = "etc=\"$(rustc --print sysroot 2>/dev/null)/lib/rustlib/etc\"; exec gdb --interpreter=dap --quiet -iex 'set auto-load safe-path /' -iex \"directory $etc\"";
        let wsl = crate::remote::wsl::wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe"));
        let adapter = Adapter {
            kind: AdapterKind::Gdb,
            program: wsl,
            args: crate::remote::wsl::script_args(distro, Some(&dir_linux), script),
        };
        let (args, cwd, env) = match ide.active_launch(dir) {
            Some(l) => (l.args, map.remote(&l.cwd), l.env),
            None => (
                crate::designer::ide::split_args(&ide.settings.run_parameters),
                dir_linux.clone(),
                Vec::new(),
            ),
        };
        let spec = LaunchSpec {
            program: PathBuf::from(exe),
            args,
            cwd: PathBuf::from(cwd),
            env,
            stop_on_entry: false,
        };
        let arguments = support.launch_arguments(AdapterKind::Gdb, &spec);
        let mut config = self.session_config(ide, support, adapter, false, arguments, dir);
        config.path_map = Some(map);
        self.clear_console(ide, app);
        self.begin(
            ide,
            app,
            config,
            &format!("Debugging {exe} in WSL {distro} with GDB"),
        );
    }

    /// Starts a session with `config`.
    fn begin(&mut self, ide: &mut Ide, app: &mut App, config: SessionConfig, what: &str) {
        self.sync_lines(ide, app);
        self.state.breakpoints.reset_verified();
        self.adapter_ids.clear();
        self.sent.clear();
        self.frame_paths.clear();
        self.path_alias.clear();
        let mut bps = Vec::new();
        let mut files = self.state.breakpoints.files();
        if let Some((p, _, _)) = &self.temp_breakpoint
            && !files.iter().any(|f| crate::lsp::same_path(f, p))
        {
            files.push(p.clone());
        }
        for f in files {
            let (mut req, mut ids) = self.state.breakpoints.requested(&f);
            if let Some((p, line, id)) = &self.temp_breakpoint
                && crate::lsp::same_path(p, &f)
                && !req.iter().any(|r| r.line == line + 1)
            {
                req.push(crate::debug::SourceBreakpoint {
                    line: line + 1,
                    condition: None,
                    hit_condition: None,
                    log_message: None,
                });
                ids.push(*id);
            }
            let ap = f.clone();
            self.sent.push((ap.clone(), f, ids));
            bps.push((ap, req));
        }
        let sender = app.sender();
        let me = ide.me();
        self.me = Some(me);
        let queued = self.poll_queued.clone();
        let notify: Box<dyn Fn() + Send + Sync> = Box::new(move || {
            if !queued.swap(true, Ordering::AcqRel) {
                let queued = queued.clone();
                sender.queue(move |app| {
                    if features::with_feature::<DebugFeature, _>(app, me, |f, ide, app| {
                        f.poll(ide, app)
                    })
                    .is_none()
                    {
                        // The IDE is busy: the idle tick polls.
                        queued.store(false, Ordering::Release);
                    }
                });
            }
        });
        self.console_line(ide, app, what);
        match crate::debug::start_session(config, bps, notify) {
            Ok(s) => {
                self.reset_visual_snapshot(app);
                self.clear_visual(app, "Starting a new debug session.");
                self.session = Some(s);
                self.phase = Phase::Starting;
                ide.set_layout_mode(app, crate::designer::ide::layout::LayoutMode::Debug);
                self.stop_requested = None;
                self.first_stop = true;
                ide.set_status_item(app, "debug", "Debug: starting");
                ide.set_status(app, format!("{what}..."));
                ide.show_page(app, PAGE_CONSOLE);
            }
            Err(e) => {
                self.console_line(
                    ide,
                    app,
                    &format!("The debug adapter could not be started: {e}"),
                );
                ide.set_status(app, format!("The debug adapter could not be started: {e}"));
                self.phase = Phase::Idle;
            }
        }
        self.refresh_breakpoints_pane(ide, app);
        self.update_commands(ide, app);
    }

    /// Debug > Attach to Process.
    fn attach(&mut self, ide: &mut Ide, app: &mut App) {
        if self.is_active() {
            ide.set_status(app, "Stop debugging first (Shift+F5).");
            return;
        }
        let language = ide
            .project_root
            .as_deref()
            .and_then(crate::lang::of_project)
            .unwrap_or_else(crate::lang::rust);
        let Some(support) = language.debug().or_else(|| crate::lang::rust().debug()) else {
            return;
        };
        if support.source_launch().is_some() {
            ide.set_status(
                app,
                format!("{} debugging supports local launches.", language.name()),
            );
            return;
        }
        if self.find_adapter(ide, support).is_none() {
            self.no_adapter(ide, app, language, support);
            return;
        }
        let procs = crate::debug::processes::list();
        let items: Vec<String> = procs
            .iter()
            .map(|p| {
                if p.command.is_empty() || p.command == p.name {
                    format!("{}  (pid {})", p.name, p.pid)
                } else {
                    format!("{}  (pid {})  {}", p.name, p.pid, p.command)
                }
            })
            .collect();
        let Some(i) = quick_pick_dialog(
            app,
            "Attach to Process",
            "Type a process name or id; Enter attaches the debugger to it.",
            items,
            false,
        ) else {
            return;
        };
        let Some(p) = procs.get(i) else { return };
        self.attach_to(ide, app, p.pid, language);
    }

    /// Attaches to process `pid`.
    pub fn attach_to(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        pid: u32,
        language: &'static dyn Language,
    ) {
        let Some(support) = language.debug() else {
            return;
        };
        if support.source_launch().is_some() {
            ide.set_status(
                app,
                format!("{} debugging supports local launches.", language.name()),
            );
            return;
        }
        let Some(mut adapter) = self.find_adapter(ide, support).or_else(|| {
            crate::debug::client_factory().map(|_| Adapter {
                kind: AdapterKind::LldbDap,
                program: PathBuf::from("fake"),
                args: Vec::new(),
            })
        }) else {
            self.no_adapter(ide, app, language, support);
            return;
        };
        adapter.args.extend(support.adapter_args(adapter.kind));
        // The program's mangled panic function (Linux names its file).
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
        self.extra_panic = match exe {
            Some(exe) if adapter.kind != AdapterKind::Gdb => language
                .debug()
                .map_or_else(Vec::new, |d| d.panic_symbols(&exe)),
            _ => Vec::new(),
        };
        let arguments = support.attach_arguments(adapter.kind, pid, None);
        let dir = ide.project_root.clone().unwrap_or_else(std::env::temp_dir);
        let config = self.session_config(ide, support, adapter.clone(), true, arguments, &dir);
        self.clear_console(ide, app);
        self.begin(
            ide,
            app,
            config,
            &format!("Attaching to process {pid} with {}", adapter.describe()),
        );
    }

    // ---- running ------------------------------------------------------------------------

    fn continue_(&mut self, ide: &mut Ide, app: &mut App) {
        let t = self.thread_id;
        if let Some(s) = self
            .session
            .as_mut()
            .filter(|_| self.phase == Phase::Paused)
        {
            s.continue_(t);
            self.resumed(ide, app);
        }
    }

    fn step(&mut self, ide: &mut Ide, app: &mut App, which: &str) {
        let t = self.thread_id;
        // The Disassembly tab in front: a step is one instruction (as in
        // Visual Studio).
        let by_instruction = matches!(which, STEP_INSTRUCTION | STEP_INTO_INSTRUCTION)
            || (which != STEP_OUT && self.disasm_active(ide, app));
        let Some(s) = self
            .session
            .as_mut()
            .filter(|_| self.phase == Phase::Paused)
        else {
            ide.set_status(app, "Stepping needs a paused program: set a breakpoint (F5) and start debugging (Shift+F9).");
            return;
        };
        if by_instruction && !s.supports("supportsSteppingGranularity") {
            ide.set_status(
                app,
                format!(
                    "{} cannot step by instruction: this step goes by line.",
                    s.kind().name()
                ),
            );
        }
        match (which, by_instruction) {
            (STEP_OVER | STEP_INSTRUCTION, true) => s.step_instruction("next", t),
            (STEP_INTO | STEP_INTO_INSTRUCTION, true) => s.step_instruction("stepIn", t),
            (STEP_OVER, false) => s.step_over(t),
            (STEP_INTO, false) => s.step_into(t),
            _ => s.step_out(t),
        }
        // Only a line-by-line Step Into is filtered (library frames are stepped out of).
        self.step_filter.into = which == STEP_INTO && !by_instruction;
        self.step_filter.skipped = 0;
        self.step_filter.limit_hit = false;
        self.resumed(ide, app);
    }

    /// A step stopped and the stack arrived: when Step Into landed in a skipped (library) frame,
    /// steps out of it (at most [`stepfilter::LIMIT`] times in a row) and returns true.
    fn skip_library_frame(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        if !self.step_filter.into || self.stop_reason != "step" {
            return false;
        }
        let filter = stepfilter::Filter::current(ide, self.root.as_deref());
        let top = self.frames.first().and_then(|f| f.path.clone());
        if !filter.active() || !stepfilter::is_filtered(&filter, top.as_deref()) {
            self.step_filter.into = false;
            self.step_filter.last_skipped = std::mem::take(&mut self.step_filter.skipped);
            return false;
        }
        if self.step_filter.skipped >= stepfilter::LIMIT {
            self.step_filter.into = false;
            self.step_filter.limit_hit = true;
            self.step_filter.last_skipped = std::mem::take(&mut self.step_filter.skipped);
            ide.set_status(
                app,
                format!(
                    "Skipped {} library frames and stopped: this one is still library code.",
                    self.step_filter.last_skipped
                ),
            );
            return false;
        }
        let t = self.thread_id;
        let Some(s) = self.session.as_mut() else {
            return false;
        };
        s.step_out(t);
        self.step_filter.skipped += 1;
        self.resumed(ide, app);
        true
    }

    fn run_to_cursor(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((path, line)) = Self::caret_line(ide, app) else {
            ide.set_status(
                app,
                "Run to Cursor runs to the caret's line of a code file.",
            );
            return;
        };
        match self.phase {
            Phase::Idle => self.start(ide, app, Some((path, line))),
            Phase::Paused => {
                self.temp_breakpoint = Some((path.clone(), line, u64::MAX));
                self.send_breakpoints(&path);
                self.continue_(ide, app);
            }
            _ => ide.set_status(
                app,
                "Run to Cursor: pause the program first, or wait for the build.",
            ),
        }
    }

    fn pause(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(s) = self
            .session
            .as_mut()
            .filter(|_| self.phase == Phase::Running)
        {
            s.pause();
            ide.set_status(app, "Pausing...");
        }
    }

    pub fn stop(&mut self, ide: &mut Ide, app: &mut App) {
        if self.phase == Phase::Building {
            if let Some(j) = ide.build_job.as_ref() {
                j.kill();
            }
            self.awaiting_build = false;
            self.launch = None;
            self.phase = Phase::Idle;
            self.update_commands(ide, app);
            return;
        }
        if let Some(s) = self.session.as_mut() {
            s.stop();
            self.stop_requested = Some(Instant::now());
            ide.set_status(app, "Stopping the debugger...");
        }
        // The fake and quick adapters answer at once.
        self.poll(ide, app);
    }

    fn restart(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.state() != SessionState::Ended)
        {
            self.restart_pending = true;
            self.stop(ide, app);
        } else {
            self.start(ide, app, None);
        }
    }

    // ---- the session's events -------------------------------------------------------------

    /// Polls the session (the notify callback, the idle tick).
    pub fn poll(&mut self, ide: &mut Ide, app: &mut App) {
        self.poll_queued.store(false, Ordering::Release);
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let events = s.poll();
        for ev in events {
            self.handle(ide, app, ev);
        }
    }

    fn handle(&mut self, ide: &mut Ide, app: &mut App, ev: SessionEvent) {
        match ev {
            SessionEvent::Started => {
                self.phase = Phase::Running;
                ide.set_status_item(app, "debug", "Debug: running");
                let keys = ide.shortcut_of(cmd(PAUSE));
                let pause = if keys.key.is_some() {
                    format!(" ({keys})")
                } else {
                    String::new()
                };
                ide.set_status(app, format!("Running under the debugger. Debug > Pause{pause} stops it; Stop Debugging ends it."));
                if let Some(s) = self
                    .session
                    .as_mut()
                    .filter(|s| s.supports("supportsModulesRequest"))
                {
                    s.modules();
                }
                if self.data_bps.iter().any(DataBp::armed) {
                    self.send_data_breakpoints();
                }
                self.update_commands(ide, app);
            }
            SessionEvent::Running => {
                if self.phase == Phase::Paused {
                    self.resumed(ide, app);
                }
            }
            SessionEvent::Stopped {
                thread_id,
                reason,
                text,
                hit_breakpoints,
            } => self.stopped(ide, app, thread_id, reason, text, hit_breakpoints),
            SessionEvent::Threads(t) => {
                self.threads = t;
                self.refresh_stack_pane(ide, app);
                self.refresh_threads(ide, app);
            }
            SessionEvent::Stack { thread_id, frames } => {
                if self.phase != Phase::Paused {
                    return;
                }
                if Some(thread_id) == self.thread_id {
                    // The known paths are made canonical once per stop, not once per frame.
                    let known: Vec<(PathBuf, PathBuf)> = ide
                        .docs
                        .iter()
                        .map(|d| d.path.clone())
                        .chain(self.state.breakpoints.files())
                        .map(|k| {
                            let c = canonical(&k);
                            (k, c)
                        })
                        .collect();
                    let mut cache = std::mem::take(&mut self.frame_paths);
                    self.frames = frames
                        .into_iter()
                        .map(|mut f| {
                            f.path = f.path.map(|p| {
                                cache
                                    .entry(p.clone())
                                    .or_insert_with(|| local_path_in(&known, &p))
                                    .clone()
                            });
                            self.language_frame(&mut f);
                            f
                        })
                        .collect();
                    self.frame_paths = cache;
                    let skipped_before = self.step_filter.skipped;
                    if self.skip_library_frame(ide, app) {
                        return;
                    }
                    let i = self.best_frame();
                    self.select_frame(ide, app, i);
                    if skipped_before > 0 {
                        let text = if self.step_filter.limit_hit {
                            format!(
                                "Skipped {skipped_before} library frames and stopped: the top frame is still library code."
                            )
                        } else {
                            format!("Skipped {skipped_before} library frames.")
                        };
                        ide.set_status(app, text);
                    }
                } else {
                    self.other_thread_stack(ide, app, thread_id, frames);
                }
            }
            SessionEvent::Scopes { frame_id, scopes } => {
                if self.phase != Phase::Paused {
                    return;
                }
                if Some(frame_id) == self.frame_id() {
                    self.fill_scopes(ide, app, scopes);
                }
            }
            SessionEvent::Variables { tag, variables } => {
                self.variables_arrived(ide, app, tag, variables)
            }
            SessionEvent::VariablesFailed { tag, message } => {
                if matches!(self.tags.get(&tag), Some(Tag::Visual { .. })) {
                    self.visual_failed(ide, app, tag, &message);
                } else {
                    self.paging_variables_failed(ide, app, tag, &message);
                }
            }
            SessionEvent::Evaluated { tag, result } => self.evaluated(ide, app, tag, result),
            SessionEvent::BreakpointsSet { path, results } => {
                self.adapter_results(ide, app, &path, results)
            }
            SessionEvent::BreakpointChanged(r) => {
                if let Some(id) = r.adapter_id.and_then(|a| self.adapter_ids.get(&a).copied()) {
                    self.apply_result(id, &r);
                    if let Some(p) = self.state.breakpoints.get(id).map(|b| b.path.clone()) {
                        self.decorate(ide, app, &p);
                    }
                    self.refresh_breakpoints_pane(ide, app);
                }
            }
            SessionEvent::Output { category, text } => {
                if !text.starts_with("Console is in ") {
                    self.output(ide, app, &category, &text);
                }
            }
            SessionEvent::Exited(code) => {
                self.flush_output(ide, app);
                let line = match code {
                    Some(c) => format!(
                        "The program exited with code {}.",
                        crate::debug::session::exit_code_text(c)
                    ),
                    None => "The program exited.".to_string(),
                };
                self.console_line(ide, app, &line);
            }
            SessionEvent::Ended(why) => self.ended(ide, app, &why),
            SessionEvent::Failed { command, message } => {
                let line = format!("{command}: {message}");
                self.console_line(ide, app, &line);
                if matches!(command.as_str(), "launch" | "attach" | "initialize") {
                    ide.set_status(
                        app,
                        format!("The debugger could not start the program: {message}"),
                    );
                    ide.show_page(app, PAGE_CONSOLE);
                } else {
                    ide.set_status(app, line);
                }
            }
            SessionEvent::Capabilities => self.capabilities_changed(ide, app),
            SessionEvent::Invalidated => self.refresh_invalidated(ide, app),
            SessionEvent::GotoTargets { tag, result } => {
                self.goto_targets_arrived(ide, app, tag, result)
            }
            SessionEvent::Moved => {
                ide.set_status(
                    app,
                    "The next statement moved: Continue or step from there.",
                );
            }
            SessionEvent::VariableSet { tag, result } => self.value_set(ide, app, tag, result),
            SessionEvent::Modules(list) => {
                self.modules = list;
                self.refresh_modules(ide, app);
            }
            SessionEvent::ModuleChanged { reason, module } => {
                self.modules.retain(|m| m.id != module.id);
                if reason != "removed" {
                    self.modules.push(module);
                }
                self.refresh_modules(ide, app);
            }
            SessionEvent::Disassembly { tag, result } => {
                if let Some(Tag::Disassembly { retry }) = self.tags.remove(&tag) {
                    self.disassembly_arrived(ide, app, result, retry);
                }
            }
            SessionEvent::Memory { tag, result } => {
                if matches!(self.tags.remove(&tag), Some(Tag::Memory)) {
                    self.memory_arrived(ide, app, result);
                }
            }
            SessionEvent::MemoryWritten { tag, result } => {
                if let Some(Tag::MemoryWrite { address, count }) = self.tags.remove(&tag) {
                    self.memory_written(ide, app, address, count, result);
                }
            }
            SessionEvent::DataBreakpointInfo { tag, result } => {
                if let Some(Tag::DataInfo { name, saved }) = self.tags.remove(&tag) {
                    self.data_info_arrived(ide, app, &name, saved, result);
                }
            }
            SessionEvent::DataBreakpointsSet(results) => {
                let ids: Vec<u64> = self
                    .data_bps
                    .iter()
                    .filter(|d| d.enabled && d.armed())
                    .map(|d| d.id)
                    .collect();
                for (id, r) in ids.iter().zip(results) {
                    if let Some(d) = self.data_bps.iter_mut().find(|d| d.id == *id) {
                        d.verified = Some(r.verified);
                        d.message = r.message.clone();
                    }
                }
                self.refresh_breakpoints_pane(ide, app);
            }
            SessionEvent::InstructionBreakpointsSet(results) => {
                let ids: Vec<u64> = self
                    .instr_bps
                    .iter()
                    .filter(|b| b.enabled)
                    .map(|b| b.id)
                    .collect();
                for (id, r) in ids.iter().zip(results) {
                    if let Some(b) = self.instr_bps.iter_mut().find(|b| b.id == *id) {
                        b.verified = Some(r.verified);
                        b.message = r.message.clone();
                    }
                }
                self.mark_disasm_ip(ide, app);
                self.refresh_breakpoints_pane(ide, app);
            }
            SessionEvent::FunctionBreakpointsSet(results) => {
                self.arming_ids = results
                    .iter()
                    .skip(self.sent_functions.len())
                    .filter_map(|r| r.adapter_id)
                    .collect();
                for (id, r) in self.sent_functions.clone().iter().zip(results) {
                    if let Some(f) = self.state.function_mut(*id) {
                        f.verified = Some(r.verified);
                        f.message = r.message.clone();
                    }
                }
                self.refresh_breakpoints_pane(ide, app);
            }
            SessionEvent::Completions { tag, items } => {
                if let Some(Tag::Completions { text, column }) = self.tags.remove(&tag) {
                    self.completions_arrived(ide, app, &text, column, items);
                }
            }
        }
    }

    fn stopped(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        thread_id: Option<i64>,
        reason: String,
        text: Option<String>,
        hit: Vec<i64>,
    ) {
        self.flush_output(ide, app);
        self.phase = Phase::Paused;
        self.thread_id = thread_id;
        self.frames.clear();
        self.frame_index = 0;
        // A hidden breakpoint where data breakpoints are set again: set them,
        // then go on (Run to Cursor's breakpoint stays for after).
        self.arm_continue = !hit.is_empty() && hit.iter().all(|h| self.arming_ids.contains(h));
        if self.arm_continue {
            self.console_line(
                ide,
                app,
                "Stopped to set the project's data breakpoints again; continuing.",
            );
        }
        let temp_hit = if self.arm_continue {
            None
        } else {
            self.temp_breakpoint.take()
        };
        if let Some((p, _, _)) = &temp_hit {
            // Run to Cursor's breakpoint goes.
            self.send_breakpoints(&p.clone());
        }
        // A hit no source breakpoint claims, while data breakpoints are set,
        // is a data breakpoint's (CodeLLDB's hit ids are not the ids
        // setDataBreakpoints gave).
        let ours = hit.iter().any(|h| self.adapter_ids.contains_key(h));
        // lldb-dap 19 says `breakpoint` with no ids for a watchpoint, and
        // "watchpoint 1" as the stop's description.
        let watch_text = text
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains("watchpoint"));
        let data_hit = self.data_bps.iter().any(|d| d.enabled && d.armed())
            && (reason == "data breakpoint"
                || reason == "watchpoint"
                || (reason == "breakpoint"
                    && ((!hit.is_empty() && !ours && temp_hit.is_none()) || watch_text)));
        let user_exceptions = !self.state.exception_options().is_empty();
        let panic_text = text
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains("panic"));
        let goto_requested = std::mem::take(&mut self.goto_requested);
        self.stop_reason = match reason.as_str() {
            _ if data_hit => "data breakpoint".into(),
            "breakpoint" => "breakpoint".into(),
            "step" => "step".into(),
            "pause" => "paused".into(),
            "entry" => "entry".into(),
            "panic" => "panic".into(),
            "exception" if panic_text || !user_exceptions => "panic".into(),
            other => plain_stop_reason(other, goto_requested),
        };
        if self.stop_reason == "panic" {
            self.console_line(
                ide,
                app,
                &format!(
                    "Stopped on a panic{}. The call stack shows where it came from.",
                    text.clone().map(|t| format!(" ({t})")).unwrap_or_default()
                ),
            );
        } else if self.stop_reason == "data breakpoint" {
            let names: Vec<String> = self
                .data_bps
                .iter()
                .filter(|d| d.enabled)
                .map(|d| d.name.clone())
                .collect();
            self.console_line(
                ide,
                app,
                &format!("Stopped: a watched value changed ({}).", names.join(", ")),
            );
        } else if self.stop_reason == "exception" {
            self.console_line(
                ide,
                app,
                &format!(
                    "Stopped on an exception{}.",
                    text.map(|t| format!(" ({t})")).unwrap_or_default()
                ),
            );
        }
        ide.set_status_item(
            app,
            "debug",
            format!("Debug: paused ({})", self.stop_reason),
        );
        self.epoch += 1;
        self.update_commands(ide, app);
        self.refresh_stack_pane(ide, app);
    }

    /// A frame as the language names it: its function as the language
    /// writes it; code without source and without a telling name (a bare
    /// address, the CCL runtime's library) named for what it is, its line
    /// (the adapter's disassembly line) unknown.
    pub(super) fn language_frame(&self, f: &mut StackFrame) {
        let Some(support) = self.session_support else {
            return;
        };
        if f.path.is_none()
            && let Some(label) = support.library_frame(&f.name, f.line)
        {
            f.name = label.to_string();
            f.line = 0;
            return;
        }
        f.name = support.frame_name(&f.name);
    }

    /// The frame to show first: the top frame with source, preferring the
    /// project's own code (a panic stops in the standard library).
    fn best_frame(&self) -> usize {
        let has_source = |f: &StackFrame| f.path.as_ref().is_some_and(|p| p.is_file());
        if self.stop_reason == "panic"
            && let Some(root) = &self.root
            && let Some(i) = self.frames.iter().position(|f| {
                f.path
                    .as_ref()
                    .is_some_and(|p| adapters::is_inside(p, root) && p.is_file())
            })
        {
            return i;
        }
        self.frames.iter().position(has_source).unwrap_or(0)
    }

    /// Shows frame `i`: its line, its locals, the watches in it.
    pub fn select_frame(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        if self.frames.is_empty() {
            self.clear_visual(
                app,
                "No stack frame is selected. Refresh after the program pauses.",
            );
            self.refresh_stack_pane(ide, app);
            return;
        }
        self.frame_index = i.min(self.frames.len() - 1);
        let f = self.frames[self.frame_index].clone();
        self.clear_visual(
            app,
            "Frame changed. Refresh to load data from the selected paused frame.",
        );
        self.epoch += 1;
        let top = self.frame_index == 0
            || self.frames[..self.frame_index]
                .iter()
                .all(|f| f.path.as_ref().is_none_or(|p| !p.is_file()));
        // Stepping in the Disassembly keeps it in front (the source line
        // is marked behind it).
        let disasm_front = self.disasm_active(ide, app);
        match f.path.clone().filter(|p| p.is_file()) {
            Some(p) => self.set_exec(ide, app, Some((p.clone(), f.line.saturating_sub(1), top))),
            None => self.set_exec(ide, app, None),
        }
        if disasm_front {
            self.front_disassembly(ide, app);
        }
        let at = match &f.path {
            Some(p) => format!(
                "{}:{}",
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                f.line
            ),
            None => "code without source".into(),
        };
        let keys = |id| ide.shortcut_of(cmd(id)).to_string();
        let cont = if Self::f9_runs(ide) {
            "F9".to_string()
        } else {
            keys(START)
        };
        ide.set_status(
            app,
            format!(
                "Paused ({}) in {} at {at}. {cont} continues, {} steps over, {} steps into.",
                self.stop_reason,
                panes::display_name(&f.name),
                keys(STEP_OVER),
                keys(STEP_INTO)
            ),
        );
        if std::mem::take(&mut self.first_stop) {
            ide.show_page(app, PAGE_LOCALS);
        }
        if let Some(s) = self.session.as_mut() {
            s.scopes(f.id);
        }
        self.inline_vars.clear();
        self.local_aliases.clear();
        self.clear_inline(ide, app);
        self.refresh_stack_pane(ide, app);
        self.refresh_threads(ide, app);
        self.panes_paused(ide, app);
        self.evaluate_watches(ide, app);
        self.refresh_disassembly(ide, app);
        self.update_commands(ide, app);
    }

    fn fill_scopes(&mut self, ide: &mut Ide, app: &mut App, scopes: Vec<Scope>) {
        let epoch = self.epoch;
        let nodes = self.locals_scopes(ide, app, &scopes);
        let eager_locals = scopes
            .first()
            .zip(nodes.first())
            .is_some_and(|(scope, node)| scope.reference != 0 && node.is_none());
        if !eager_locals {
            self.arm_saved_data_breakpoints(ide, app, &[]);
        }
        for (scope, node) in scopes.iter().zip(nodes) {
            // Other scopes are fetched when their node is expanded.
            if scope.reference == 0 || node.is_some() {
                continue;
            }
            let tag = self.tag(Tag::Scope { epoch, node });
            if let Some(s) = self.session.as_mut() {
                s.variables_page(scope.reference, None, 0, paging::PAGE_SIZE, tag);
            }
        }
    }

    fn variables_arrived(&mut self, ide: &mut Ide, app: &mut App, tag: u64, vars: Vec<Variable>) {
        if matches!(self.tags.get(&tag), Some(Tag::Visual { .. })) {
            self.visual_variables(ide, app, tag, vars);
            return;
        }
        match self.tags.remove(&tag) {
            Some(Tag::Page {
                pane,
                epoch,
                node,
                page,
            }) => {
                if epoch == self.epoch {
                    self.page_arrived(ide, app, pane, node, page, &vars)
                } else {
                    self.retry_page(app, pane, node, page)
                }
            }
            Some(Tag::Scope { epoch, node }) if epoch == self.epoch => {
                if vars.len() > usize::try_from(paging::PAGE_SIZE).unwrap_or(100) {
                    self.add_page_node(
                        app,
                        Pane::Locals,
                        node,
                        paging::Page {
                            reference: self.ui.locals_scope_ref,
                            filter: None,
                            start: 0,
                            total: None,
                            range_node: true,
                        },
                    );
                    ide.set_status(app, "The adapter ignored the variable page limit.");
                    return;
                }
                if node.is_none() {
                    let support = self.session_support;
                    self.inline_vars = vars
                        .iter()
                        .filter(|v| !v.value.is_empty() && !panes::not_available(&v.value))
                        .map(|v| {
                            (
                                support.map_or_else(|| v.name.clone(), |s| s.local_name(&v.name)),
                                v.value.clone(),
                            )
                        })
                        .collect();
                    self.local_aliases = support.map_or_else(Vec::new, |s| {
                        edit::local_aliases(vars.iter().map(|v| v.name.as_str()), |n| {
                            s.local_name(n)
                        })
                    });
                    self.show_inline(ide, app);
                    self.arm_saved_data_breakpoints(ide, app, &vars);
                }
                self.locals_variables(ide, app, node, &vars);
                if vars.len() == usize::try_from(paging::PAGE_SIZE).unwrap_or(100) {
                    self.add_page_node(
                        app,
                        Pane::Locals,
                        node,
                        paging::Page {
                            reference: self.ui.locals_scope_ref,
                            filter: None,
                            start: paging::PAGE_SIZE,
                            total: None,
                            range_node: true,
                        },
                    );
                }
            }
            Some(Tag::MemoryProbe { var, queue, asked }) => {
                self.memory_probe_arrived(ide, app, var, queue, asked, &vars)
            }
            _ => {}
        }
    }

    fn evaluated(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        result: Result<Variable, String>,
    ) {
        if matches!(self.tags.get(&tag), Some(Tag::VisualEvaluate { .. })) {
            self.visual_evaluated(ide, app, tag, result);
            return;
        }
        match self.tags.remove(&tag) {
            Some(Tag::Watch { epoch, index }) if epoch == self.epoch => {
                self.watch_value(ide, app, index, result)
            }
            Some(Tag::Hover { path, pos, expr }) => {
                if let (Ok(v), Some(e)) = (&result, ide.editor_of(&path)) {
                    let ty = v
                        .type_name
                        .as_deref()
                        .map(|t| format!("  `{t}`"))
                        .unwrap_or_default();
                    let md = format!("**{expr}** = `{}`{ty}", v.value.replace('`', "'"));
                    app[e].show_hover(pos, &md);
                    self.hover_shown = Some((path, pos, md, Instant::now()));
                }
            }
            Some(Tag::MemoryAddress { expr }) => {
                self.memory_expression_arrived(ide, app, &expr, result)
            }
            Some(Tag::Revalued { node, name }) => self.revalued(ide, app, node, &name, result),
            Some(Tag::MemoryPointer { var, left }) => {
                self.memory_pointer_arrived(ide, app, var, left, result)
            }
            Some(Tag::Tool) => {
                let v = result.map(|v| {
                    format!(
                        "{}{}",
                        v.value,
                        v.type_name.map(|t| format!("  ({t})")).unwrap_or_default()
                    )
                });
                self.tool_answers.push((tag, v));
            }
            Some(Tag::Console { expr }) => {
                let line = match result {
                    Ok(v) => format!(
                        "{expr} = {}{}",
                        v.value,
                        v.type_name.map(|t| format!("  ({t})")).unwrap_or_default()
                    ),
                    Err(e) => format!("{expr}: {e}"),
                };
                ide.set_status(app, line.clone());
                self.console_line(ide, app, &line);
            }
            _ => {}
        }
    }

    /// Evaluates `expr` for the Debug Console (and Evaluate).
    pub fn console_evaluate(&mut self, ide: &mut Ide, app: &mut App, expr: &str) {
        let expr = expr.trim();
        if expr.is_empty() {
            return;
        }
        self.console_line(ide, app, &format!("> {expr}"));
        let Some(kind) = self
            .session
            .as_ref()
            .filter(|s| s.state() != SessionState::Ended)
            .map(|s| s.kind())
        else {
            self.console_line(ide, app, "Nothing is being debugged: start debugging (Shift+F9) and stop at a breakpoint to evaluate expressions.");
            return;
        };
        // A line starting with ` is a command for the debugger itself.
        let (text, context) = match expr.strip_prefix('`') {
            Some(_) if kind == AdapterKind::LldbDap => (expr.to_string(), "repl"),
            Some(rest) => (rest.to_string(), "repl"),
            None => (expr.to_string(), "watch"),
        };
        let frame = self.frame_id();
        let tag = self.tag(Tag::Console {
            expr: expr.to_string(),
        });
        let text = if context == "watch" {
            self.adapter_expression(&text)
        } else {
            text
        };
        if let Some(s) = self.session.as_mut() {
            s.evaluate(&text, frame, context, tag);
        }
    }

    /// `expr` with the source's names for locals put back to the adapter's
    /// (Nim's `count` is `count_1` to the debugger).
    pub(super) fn adapter_expression(&self, expr: &str) -> String {
        edit::translate_names(expr, &self.local_aliases)
    }

    /// How top-level local `name` is shown in Locals: as the language
    /// writes it (the stored variable keeps the adapter's name, which
    /// editing a value needs).
    pub(super) fn displayed_local(&self, name: &str) -> String {
        self.session_support
            .map_or_else(|| name.to_string(), |s| s.local_name(name))
    }

    /// Evaluates `expr` in the selected frame for a tool (the AI
    /// assistant's debug_evaluate): the tag its answer comes under in
    /// [`DebugFeature::tool_answers`].
    pub fn evaluate_for_tool(&mut self, expr: &str) -> Result<u64, String> {
        if self
            .session
            .as_ref()
            .is_none_or(|s| s.state() == SessionState::Ended)
        {
            return Err("nothing is being debugged: start debugging (debug_set_breakpoint, then Run > Start Debugging) first".into());
        }
        if self.phase != Phase::Paused {
            return Err(
                "the program is running: it must be paused (at a breakpoint) to evaluate".into(),
            );
        }
        let frame = self.frame_id();
        let tag = self.tag(Tag::Tool);
        let text = self.adapter_expression(expr.trim());
        if let Some(s) = self.session.as_mut() {
            s.evaluate(&text, frame, "watch", tag);
        }
        Ok(tag)
    }

    fn evaluate_watches(&mut self, _ide: &mut Ide, _app: &mut App) {
        let frame = self.frame_id();
        let epoch = self.epoch;
        for (index, w) in self.state.watches.clone().iter().enumerate() {
            let tag = self.tag(Tag::Watch { epoch, index });
            let text = self.adapter_expression(w);
            if let Some(s) = self.session.as_mut() {
                s.evaluate(&text, frame, "watch", tag);
            }
        }
    }

    /// The mouse rests on `pos` of `path` while paused: its value.
    pub fn hover(&mut self, ide: &mut Ide, app: &mut App, path: PathBuf, pos: TextPos) {
        if self.phase != Phase::Paused {
            return;
        }
        let Some(e) = ide.editor_of(&path) else {
            return;
        };
        let line = app[e].line_text(pos.line);
        let Some(expr) = crate::debug::expression_at(&line, pos.col) else {
            return;
        };
        let frame = self.frame_id();
        let tag = self.tag(Tag::Hover {
            path,
            pos,
            expr: expr.clone(),
        });
        let text = self.adapter_expression(&expr);
        if let Some(s) = self.session.as_mut() {
            s.evaluate(&text, frame, "hover", tag);
        }
    }

    fn ended(&mut self, ide: &mut Ide, app: &mut App, why: &str) {
        self.frame_paths.clear();
        self.flush_output(ide, app);
        self.console_line(ide, app, &format!("Debugging ended: {why}."));
        if let Some(mut s) = self.session.take() {
            // `disconnect` first, the kill 200 ms later (LSPDBG-18).
            s.end_gracefully();
        }
        self.phase = Phase::Idle;
        self.reset_visual_snapshot(app);
        self.clear_visual(
            app,
            "Debugging ended. Pause a program and load a variable to visualize its data.",
        );
        self.threads.clear();
        self.frames.clear();
        self.thread_id = None;
        self.temp_breakpoint = None;
        self.modules.clear();
        // The project keeps the data breakpoints: the next session arms
        // them again.  Instruction breakpoints were this run's addresses.
        for d in &mut self.data_bps {
            d.data_id.clear();
            d.description.clear();
            d.verified = None;
            d.message = None;
        }
        self.instr_bps.clear();
        (self.arming_ids, self.arm_continue, self.arm_pending) = (Vec::new(), false, 0);
        self.goto_requested = false;
        self.arm_tried.clear();
        self.inline_vars.clear();
        self.local_aliases.clear();
        self.clear_inline(ide, app);
        self.disasm_running(ide, app);
        self.refresh_threads(ide, app);
        self.refresh_modules(ide, app);
        for f in &mut self.state.functions {
            f.verified = None;
            f.message = None;
        }
        self.stop_requested = None;
        self.tags.clear();
        self.epoch += 1;
        self.set_exec(ide, app, None);
        self.state.breakpoints.reset_verified();
        for f in self.state.breakpoints.files() {
            self.decorate(ide, app, &f);
        }
        ide.set_status_item(app, "debug", "");
        ide.set_status(app, format!("Debugging ended: {why}."));
        self.panes_idle(ide, app);
        self.refresh_breakpoints_pane(ide, app);
        self.update_commands(ide, app);
        // Back to the editing layout (not for a restart's moment).
        if !self.restart_pending {
            ide.set_layout_mode(app, crate::designer::ide::layout::LayoutMode::Edit);
        }
        if std::mem::take(&mut self.restart_pending) {
            self.start(ide, app, None);
        }
    }

    // ---- the console ------------------------------------------------------------------

    fn output(&mut self, ide: &mut Ide, app: &mut App, category: &str, text: &str) {
        let text = self.partial.clone() + text;
        self.partial.clear();
        let mut lines: Vec<&str> = text.split('\n').collect();
        if let Some(last) = lines.pop()
            && !last.is_empty()
        {
            self.partial = last.to_string();
            self.partial_at = Some(Instant::now());
        }
        let _ = category;
        for l in lines {
            self.console_line(ide, app, l.trim_end_matches('\r'));
        }
    }

    fn flush_output(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.partial.is_empty() {
            let p = std::mem::take(&mut self.partial);
            self.console_line(ide, app, &p);
        }
    }

    // ---- commands' state --------------------------------------------------------------

    /// Enables the commands that make sense now, and the F9 keys.
    pub fn update_commands(&mut self, ide: &mut Ide, app: &mut App) {
        let active = self.session.is_some() || self.phase == Phase::Building;
        let paused = self.phase == Phase::Paused;
        let running = self.phase == Phase::Running;
        let caps = |c: &str| self.session.as_ref().is_some_and(|s| s.supports(c));
        for (id, on) in [
            (CONTINUE, paused),
            (PAUSE, running),
            (STOP, active),
            (RESTART, active),
            (STEP_OVER, paused),
            (STEP_INTO, paused),
            (STEP_OUT, paused),
            (STEP_BACK, paused && caps("supportsStepBack")),
            (REVERSE_CONTINUE, paused && caps("supportsStepBack")),
            (
                RESTART_FRAME,
                paused
                    && self
                        .selected_frame()
                        .is_some_and(|f| f.can_restart != Some(false))
                    && caps("supportsRestartFrame"),
            ),
            (ATTACH, !active),
            // Disabled where the adapter cannot; running them then says why.
            (SET_NEXT, paused && caps("supportsGotoTargetsRequest")),
            (STEP_INSTRUCTION, paused),
            (STEP_INTO_INSTRUCTION, paused),
            (DATA_BP, paused && caps("supportsDataBreakpoints")),
            (VIEW_MEMORY, paused),
            (VISUALIZE, paused),
            (EDIT_VALUE, paused),
        ] {
            ide.set_command_enabled(app, cmd(id), on);
        }
        ide.set_command_checked(app, cmd(INLINE_VALUES), Self::inline_on(ide));
        // F9: Delphi's Run under the debugger (default scheme only).
        let default_scheme = Self::f9_runs(ide);
        let smart = default_scheme && Self::setting_bool(ide, SET_SMART_F9, true);
        let has_bps = self.state.breakpoints.all().iter().any(|b| b.enabled);
        set_key_action(ide, app, CONTINUE, default_scheme && paused);
        set_key_action(ide, app, SET_NEXT, paused);
        set_key_action(
            ide,
            app,
            START,
            smart && !active && has_bps && !ide.building,
        );
        ide.set_command_checked(app, cmd(BREAK_ON_PANIC), Self::break_on_panic(ide));
    }

    // ---- keyboard schemes -------------------------------------------------------------

    /// Applies the keyboard scheme chosen in Tools > Options > Debugger
    /// (when it changed): its keys go into the key mappings.
    fn apply_scheme(&mut self, ide: &mut Ide, app: &mut App) {
        let scheme = Self::scheme(ide);
        let applied = ide
            .feature_setting(SET_KEYS_APPLIED)
            .unwrap_or_default()
            .to_string();
        if scheme == applied {
            return;
        }
        let touched: Vec<IdeCommand> = scheme_keys("delphi")
            .iter()
            .chain(scheme_keys("vs"))
            .map(|(c, _)| *c)
            .collect();
        let keys: Vec<(IdeCommand, ShortCut)> = ide
            .command_list()
            .iter()
            .map(|c| {
                let sc = if touched.contains(&c.cmd) {
                    scheme_keys(&scheme)
                        .iter()
                        .find(|(x, _)| *x == c.cmd)
                        .map(|(_, k)| ShortCut::parse(k).unwrap_or_default())
                        .unwrap_or(c.default)
                } else {
                    ide.shortcut_of(c.cmd)
                };
                (c.cmd, sc)
            })
            .collect();
        ide.set_shortcuts(app, &keys);
        ide.set_feature_setting(app, SET_KEYS_APPLIED, scheme.clone());
        let name = match scheme.as_str() {
            "vs" => "Visual Studio (F5 debugs, F9 toggles breakpoints, F10/F11 step)",
            "delphi" => "Delphi (F9 runs under the debugger, F5 toggles breakpoints, F7/F8 step)",
            _ => "Final Forge's (F9 runs, Shift+F9 debugs, F5 toggles breakpoints, F7/F8 step)",
        };
        ide.set_status(app, format!("Keyboard scheme: {name}."));
        self.update_commands(ide, app);
    }

    // ---- the Debugger Setup report ---------------------------------------------------------

    /// Which adapters are installed, per language.
    pub fn setup_report(&self, ide: &Ide) -> String {
        let mut s = String::from("Debug adapters (Tools > Options > Debugger sets their paths):\n");
        for k in AdapterKind::configurable() {
            let configured = ide
                .feature_setting(&path_setting(k))
                .unwrap_or_default()
                .to_string();
            match adapters::find(k, &configured) {
                Some(a) => s.push_str(&format!("\n  {}: {}", k.name(), a.program.display())),
                None => s.push_str(&format!(
                    "\n  {}: not found. {}",
                    k.name(),
                    k.install_hint()
                )),
            }
        }
        s.push_str("\n\nLanguages:");
        for l in crate::lang::all() {
            let Some(d) = l.debug() else { continue };
            if d.source_launch().is_some() {
                s.push_str(&format!(
                    "\n  {}: {} in the selected environment",
                    l.name(),
                    d.adapters()
                        .iter()
                        .map(|k| k.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                continue;
            }
            let found = self.find_adapter(ide, d);
            s.push_str(&format!(
                "\n  {}: {}",
                l.name(),
                found
                    .map(|a| format!("debugged with {}", a.kind.name()))
                    .unwrap_or_else(|| format!(
                        "no adapter (install {})",
                        d.adapters()
                            .iter()
                            .map(|k| k.name())
                            .collect::<Vec<_>>()
                            .join(" or ")
                    ))
            ));
        }
        s
    }
}

/// Enables or disables the action that carries command `id`'s extra keys
/// (not its menu item).
pub fn set_key_action(ide: &mut Ide, app: &mut App, id: &'static str, on: bool) {
    if let Some((_, a)) = ide.features.key_actions.iter().find(|(c, _)| *c == cmd(id))
        && let Some(a) = app.get_mut::<ccl::actnlist::Action>(*a)
    {
        a.set_enabled(on);
    }
}

/// The program a build made, when the build did not say: Cargo's target
/// folder, nimble's `bin`, `zig-out/bin`.
pub fn guess_executable(dir: &Path, language: &dyn Language) -> Option<PathBuf> {
    let suffix = std::env::consts::EXE_SUFFIX;
    match language.id() {
        "rust" => {
            // XCUT-09: the crate's own `exec()` spawns cargo with a console window on Windows and
            // looks `cargo` up on PATH; use the configured toolchain and hide the console.
            let mut mc = cargo_metadata::MetadataCommand::new();
            mc.manifest_path(dir.join("Cargo.toml"))
                .no_deps()
                .cargo_path(crate::lang::cargo_program());
            let mut cmd = mc.cargo_command();
            crate::workflow::hide_console(&mut cmd);
            let out = cmd.output().ok()?;
            let meta =
                cargo_metadata::MetadataCommand::parse(std::str::from_utf8(&out.stdout).ok()?)
                    .ok()?;
            let pkg = meta
                .packages
                .iter()
                .find(|p| {
                    p.manifest_path
                        .parent()
                        .is_some_and(|m| crate::lsp::same_path(m.as_std_path(), dir))
                })
                .or(meta.packages.first())?;
            let bins: Vec<&str> = pkg
                .targets
                .iter()
                .filter(|t| t.kind.iter().any(|k| k.to_string() == "bin"))
                .map(|t| t.name.as_str())
                .collect();
            let name = pkg
                .default_run
                .as_deref()
                .or_else(|| bins.iter().copied().find(|b| *b == pkg.name.as_str()))
                .or(bins.first().copied())?;
            Some(
                meta.target_directory
                    .as_std_path()
                    .join("debug")
                    .join(format!("{name}{suffix}")),
            )
        }
        _ => language.debug_program(dir),
    }
}

impl IdeFeature for DebugFeature {
    fn id(&self) -> &'static str {
        "debug"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![
            PageSpec {
                id: PAGE_CONSOLE,
                caption: "Debug Console",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_LOCALS,
                caption: "Locals",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_WATCHES,
                caption: "Watches",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_STACK,
                caption: "Call Stack",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_BREAKPOINTS,
                caption: "Breakpoints",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_THREADS,
                caption: "Threads",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_MODULES,
                caption: "Modules",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_MEMORY,
                caption: "Memory",
                place: PagePlace::Bottom,
            },
            PageSpec {
                id: PAGE_VISUAL,
                caption: "Data Visualizer",
                place: PagePlace::Bottom,
            },
        ]
    }

    /// The Disassembly tab closes.
    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        self.close_disassembly(ide, app, page)
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: "debug",
            width: 150,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(options_page::DebuggerOptions::default())]
    }

    /// The debugger's panes are the debug layout's (Threads, Modules and
    /// Memory when asked for, as in Visual Studio).
    fn page_mode(&self, page: &PageSpec) -> PaneMode {
        match page.id {
            PAGE_THREADS | PAGE_MODULES | PAGE_MEMORY | PAGE_VISUAL => PaneMode::OnDemand,
            _ => PaneMode::Debug,
        }
    }

    /// Run > Program Reset (Ctrl+F2) stops a debug session (or its build).
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if cmd != IdeCommand::ProgramReset || !self.is_active() {
            return false;
        }
        self.stop(ide, app);
        true
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.me = Some(ide.me());
        self.build_panes(ide, app);
        self.build_views(ide, app);
        self.build_visual(ide, app);
        self.panes_idle(ide, app);
        let root = ide.project_root.clone();
        self.load_project(ide, app, root.as_deref());
        self.apply_scheme(ide, app);
        self.update_commands(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            START => self.start(ide, app, None),
            VISUALIZE => self.visualize_selected(ide, app),
            SHOW_VISUAL => self.show_visual(ide, app),
            CONTINUE => self.continue_(ide, app),
            RUN_NO_DEBUG => ide.execute(app, IdeCommand::RunApp),
            ATTACH => self.attach(ide, app),
            PAUSE => self.pause(ide, app),
            STOP => self.stop(ide, app),
            RESTART => self.restart(ide, app),
            STEP_BACK | REVERSE_CONTINUE | RESTART_FRAME => self.reverse_or_restart(ide, app, id),
            STEP_OVER | STEP_INTO | STEP_OUT => {
                let which = COMMANDS.iter().find(|c| c.id == id).map(|c| c.id).unwrap_or(STEP_OVER);
                self.step(ide, app, which);
            }
            RUN_TO_CURSOR => self.run_to_cursor(ide, app),
            TOGGLE_BP if self.disasm_active(ide, app) => self.toggle_instruction_breakpoint_at_caret(ide, app),
            TOGGLE_BP => match Self::caret_line(ide, app) {
                Some((p, l)) => self.toggle_breakpoint(ide, app, &p, l),
                None => ide.set_status(app, "Breakpoints go on a line of a code file: open one, put the caret on the line, then F5 (or click left of the line number)."),
            },
            BP_PROPERTIES => match self.breakpoint_at_caret(ide, app) {
                Some(bp) => self.properties_dialog(ide, app, bp),
                None => match Self::caret_line(ide, app) {
                    // Properties of a new breakpoint: one is set first.
                    Some((p, l)) => {
                        let id = self.state.breakpoints.add(&p, l);
                        self.breakpoints_changed(ide, app, &p);
                        self.properties_dialog(ide, app, id);
                    }
                    None => ide.set_status(app, "Put the caret on a line of a code file first."),
                },
            },
            BP_ENABLE => match self.breakpoint_at_caret(ide, app) {
                Some(bp) => {
                    let on = !self.state.breakpoints.get(bp).is_some_and(|b| b.enabled);
                    self.set_breakpoint_enabled(ide, app, bp, on);
                }
                None => ide.set_status(app, "No breakpoint on the caret's line."),
            },
            BP_DELETE_ALL => self.delete_all_breakpoints(ide, app),
            BREAK_ON_PANIC => {
                let on = !Self::break_on_panic(ide);
                ide.set_feature_setting(app, SET_PANIC, if on { "true" } else { "false" });
                ide.set_command_checked(app, cmd(BREAK_ON_PANIC), on);
                let lang = self.last_launch.as_ref().map(|l| l.language).unwrap_or_else(crate::lang::rust);
                if let Some(d) = lang.debug().filter(|_| self.session.is_some()) {
                    let names = self.panic_functions(d);
                    if let Some(s) = self.session.as_mut() {
                        s.set_function_breakpoints(if on { names } else { Vec::new() });
                    }
                }
                ide.set_status(app, if on { "The debugger stops when the program panics." } else { "The debugger lets panics run (the program ends)." });
            }
            ADD_WATCH => {
                let initial = selection_or_word(ide, app);
                if let Some(w) = input_dialog(app, "Add Watch", "Expression to watch (a variable, a field, an expression the debugger understands):", &initial) {
                    self.add_watch(ide, app, &w);
                }
            }
            EVALUATE => {
                let initial = selection_or_word(ide, app);
                if let Some(e) = input_dialog(app, "Evaluate", "Expression to evaluate in the selected stack frame:", &initial) {
                    ide.show_page(app, PAGE_CONSOLE);
                    self.console_evaluate(ide, app, &e);
                }
            }
            crate::lang::testing::DEBUG_LAUNCH_COMMAND => match crate::lang::testing::take_debug_launch() {
                Some(l) if !self.is_active() => {
                    let language = crate::lang::by_id(&l.language).unwrap_or_else(crate::lang::rust);
                    self.clear_console(ide, app);
                    self.console_line(ide, app, &l.name);
                    self.args_override = Some(l.args);
                    self.launch_program(ide, app, &l.program, &l.cwd, language, None);
                    self.args_override = None;
                }
                Some(_) => ide.set_status(app, "Stop debugging first (Shift+F5), then debug the test."),
                None => ide.set_status(app, "Debug a test from the Test Explorer (its Debug button, or right-click a test)."),
            },
            SHOW_CONSOLE => ide.show_page(app, PAGE_CONSOLE),
            SHOW_STACK => ide.show_page(app, PAGE_STACK),
            SHOW_LOCALS => ide.show_page(app, PAGE_LOCALS),
            SHOW_WATCHES => ide.show_page(app, PAGE_WATCHES),
            SHOW_BREAKPOINTS => ide.show_page(app, PAGE_BREAKPOINTS),
            SHOW_THREADS => {
                ide.show_page(app, PAGE_THREADS);
                self.refresh_threads(ide, app);
            }
            SHOW_MODULES => {
                ide.show_page(app, PAGE_MODULES);
                self.refresh_modules(ide, app);
            }
            SHOW_MEMORY => ide.show_page(app, PAGE_MEMORY),
            SHOW_DISASSEMBLY => self.show_disassembly(ide, app),
            SET_NEXT => self.set_next_statement(ide, app),
            STEP_INSTRUCTION | STEP_INTO_INSTRUCTION => {
                let which = if id == STEP_INSTRUCTION { STEP_INSTRUCTION } else { STEP_INTO_INSTRUCTION };
                self.step(ide, app, which);
            }
            EXCEPTIONS => self.exception_dialog(ide, app),
            NEW_FUNCTION_BP => self.new_function_breakpoint(ide, app),
            DATA_BP => self.break_when_value_changes(ide, app),
            VIEW_MEMORY => self.view_memory_of_selected(ide, app),
            EDIT_VALUE => self.edit_selected_value(ide, app),
            INLINE_VALUES => {
                let on = !Self::inline_on(ide);
                ide.set_feature_setting(app, SET_INLINE, if on { "true" } else { "false" });
                ide.set_command_checked(app, cmd(INLINE_VALUES), on);
                if on {
                    self.show_inline(ide, app);
                } else {
                    self.clear_inline(ide, app);
                }
                ide.set_status(app, if on { "Inline values: while paused, the variables' values show at the end of the lines that use them." } else { "Inline values are off (Debug > Show Inline Values turns them on)." });
            }
            DOWNLOAD_ADAPTER => self.offer_download(ide, app, false),
            SETUP => {
                let report = self.setup_report(ide);
                for l in report.lines() {
                    self.console_line(ide, app, l);
                }
                ide.show_page(app, PAGE_CONSOLE);
                let r = app.message_dlg("Debugger Setup", &format!("{report}\n\nOpen Tools > Options > Debugger?"), MsgDlgType::Information, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
                if r == ModalResult::Yes {
                    ide.options(app);
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        // The active root changed during a session that is over now.
        self.follow_root(ide, app);
        if self.session.as_ref().is_some_and(|s| s.poll_pending()) {
            self.poll(ide, app);
        }
        if self.fetch.is_some() {
            self.poll_fetch(ide, app);
        }
        // A prompt without a newline is shown once the program rested a moment.
        if !self.partial.is_empty()
            && self
                .partial_at
                .is_some_and(|t| t.elapsed() > Duration::from_millis(300))
        {
            self.partial_at = None;
            self.flush_output(ide, app);
        }
        // An adapter that does not answer `disconnect` is stopped.
        if self
            .stop_requested
            .is_some_and(|t| t.elapsed() > Duration::from_secs(3))
        {
            self.stop_requested = None;
            let attached = self.session.as_ref().is_some_and(|s| s.is_attach());
            if let Some(s) = self.session.as_mut() {
                s.kill();
            }
            if attached {
                self.ended(
                    ide,
                    app,
                    "the debug adapter did not answer; it was stopped without detaching (the attached program may have ended with it)",
                );
            } else {
                self.ended(ide, app, "the debug adapter was stopped");
            }
        }
        // The language server's hover replaced the value: shown again.
        if let Some((path, pos, md, at)) = self.hover_shown.clone() {
            if at.elapsed() > Duration::from_millis(1500) || self.phase != Phase::Paused {
                self.hover_shown = None;
            } else if let Some(e) = ide.editor_of(&path)
                && app[e].hover_visible()
                && !app[e]
                    .hover_lines()
                    .first()
                    .is_some_and(|l| l.contains(md.split("**").nth(1).unwrap_or_default()))
            {
                app[e].show_hover(pos, &md);
            }
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(p) => {
                let p = p.to_path_buf();
                if self
                    .root
                    .as_deref()
                    .is_none_or(|r| !crate::lsp::same_path(r, &p))
                {
                    self.load_project(ide, app, Some(&p));
                }
            }
            IdeEvent::ActiveRootChanged(_) => self.follow_root(ide, app),
            IdeEvent::ProjectClosed(_) => {
                self.save_state(ide, app);
                if self.is_active() {
                    self.stop(ide, app);
                }
                self.load_project(ide, app, None);
            }
            IdeEvent::FileOpened { path, editor } => {
                let (me, path) = (ide.me(), path.to_path_buf());
                let p = path.clone();
                app[*editor].set_gutter_hint(Some(Self::gutter_hint(ide)));
                app[*editor]
                    .on_hover_request
                    .add(move |app, sender, pos: &mut TextPos| {
                        let (sid, pos, p) = (sender.base().id(), *pos, p.clone());
                        app.defer_until_back(sid, move |app| {
                            features::with_feature::<DebugFeature, _>(app, me, |f, ide, app| {
                                f.hover(ide, app, p, pos)
                            });
                        });
                    });
                if self
                    .exec
                    .as_ref()
                    .is_some_and(|(p, _, _)| crate::lsp::same_path(p, &path))
                    || !self.state.breakpoints.in_file(&path).is_empty()
                {
                    self.decorate(ide, app, &path);
                }
            }
            IdeEvent::FileSaved(_) | IdeEvent::FileClosed(_) => {
                if !self.state.breakpoints.is_empty() {
                    self.save_state(ide, app);
                    self.refresh_breakpoints_pane(ide, app);
                }
            }
            IdeEvent::GutterClicked {
                path,
                line,
                button,
                area,
                marks,
            } => {
                if *area != GutterArea::Glyph {
                    return;
                }
                let path = path.to_path_buf();
                // A test's run glyph (the Test Explorer's) is clicked to run
                // the test, not to set a breakpoint.
                let test_mark = marks.iter().any(|(l, _)| l.as_str() == "tests");
                // The quick-fix light bulb has the glyph for itself: its click opens the fixes.
                let test_mark = test_mark
                    || marks
                        .iter()
                        .any(|(l, _)| l.as_str() == super::super::lsp::BULB_LAYER)
                    // The borrow explainer's marker opens its story.
                    || marks
                        .iter()
                        .any(|(l, _)| l.as_str() == crate::designer::ide::borrowviz::BORROW_MARKERS_LAYER);
                match button {
                    MouseButton::Left if test_mark => {}
                    MouseButton::Left => self.toggle_breakpoint(ide, app, &path, *line),
                    MouseButton::Right => {
                        let id = marks
                            .iter()
                            .find(|(l, t)| l.as_str() == LAYER && *t != 0)
                            .map(|(_, t)| *t);
                        let id = match id {
                            Some(id) => id,
                            None => {
                                let Some(at) = Self::code_line(ide, app, &path, *line) else {
                                    ide.set_status(app, format!("Line {} has no code (a blank line, a comment or an attribute): no breakpoint set.", line + 1));
                                    return;
                                };
                                let id = self.state.breakpoints.add(&path, at);
                                self.breakpoints_changed(ide, app, &path);
                                id
                            }
                        };
                        self.properties_dialog(ide, app, id);
                    }
                    _ => {}
                }
            }
            IdeEvent::GutterDragged {
                path,
                layer,
                from,
                to,
                ..
            } if *layer == LAYER
                && self
                    .exec
                    .as_ref()
                    .is_some_and(|(p, l, _)| crate::lsp::same_path(p, path) && l == from) =>
            {
                let path = path.to_path_buf();
                self.move_next_statement(ide, app, &path, *to);
            }
            IdeEvent::BuildFinished { success } => self.build_finished(ide, app, *success),
            IdeEvent::SettingsChanged => {
                let hint = Self::gutter_hint(ide);
                for d in &ide.docs {
                    app[d.editor].set_gutter_hint(Some(hint.clone()));
                }
                let paths: Vec<_> = ide.docs.iter().map(|d| d.path.clone()).collect();
                for path in paths {
                    self.decorate(ide, app, &path);
                }
                self.apply_scheme(ide, app);
                self.update_commands(ide, app);
            }
            IdeEvent::Shutdown => {
                self.save_state(ide, app);
                if let Some(mut s) = self.session.take() {
                    // Wait for the detach of an attached program (LSPDBG-03).
                    let wait = if s.is_attach() { 2000 } else { 500 };
                    s.shutdown(Duration::from_millis(wait));
                }
            }
            _ => {}
        }
    }
}

/// A stop's reason for people, for the reasons the adapters give no good
/// word for: `goto` (and no reason at all after a Set Next Statement we
/// asked for) is "set next statement"; an empty reason is "paused", so the
/// status never reads "paused ()"; anything else is the adapter's own word.
pub fn plain_stop_reason(reason: &str, goto_requested: bool) -> String {
    let r = reason.trim();
    match r {
        "goto" => "set next statement".into(),
        "" if goto_requested => "set next statement".into(),
        "" => "paused".into(),
        other => other.to_string(),
    }
}

/// The selected text of the active editor, else the expression at the
/// caret.
pub fn selection_or_word(ide: &Ide, app: &App) -> String {
    let Some(e) = ide.active_editor(app) else {
        return String::new();
    };
    let sel = app[e].selected_text();
    if !sel.trim().is_empty() && !sel.contains('\n') {
        return sel.trim().to_string();
    }
    let c = app[e].caret();
    let line = app[e].line_text(c.line);
    crate::debug::expression_at(&line, c.col)
        .or_else(|| crate::debug::expression_at(&line, c.col.saturating_sub(1)))
        .unwrap_or_default()
}

/// The file of CodeLLDB's "...could not be resolved, but a valid location
/// was found at <path>:<line>".
pub fn found_location(message: &str) -> Option<PathBuf> {
    let rest = message
        .split("a valid location was found at ")
        .nth(1)?
        .trim();
    let (path, line) = rest.rsplit_once(':')?;
    line.trim().parse::<usize>().ok()?;
    Some(PathBuf::from(path))
}

/// The long, canonical spelling of `p` (Windows' short `A12345~1` names
/// and the adapter's long ones name the same file).  Adapters get paths as
/// the IDE spells them: that is how the build saw them, so how the debug
/// information names them.
pub fn canonical(p: &Path) -> PathBuf {
    crate::designer::workspace::plain_canonical(p).unwrap_or_else(|_| p.to_path_buf())
}

impl DebugFeature {
    /// The path the IDE knows for a file the adapter names (an open
    /// document's or a breakpoint's spelling of it).
    #[allow(dead_code)]
    fn local_path(&self, ide: &Ide, p: &Path) -> PathBuf {
        let known: Vec<(PathBuf, PathBuf)> = ide
            .docs
            .iter()
            .map(|d| d.path.clone())
            .chain(self.state.breakpoints.files())
            .map(|k| {
                let c = canonical(&k);
                (k, c)
            })
            .collect();
        local_path_in(&known, p)
    }
}

/// The spelling the IDE knows for `p` among `known` (path, its canonical
/// spelling): an open document's or a breakpoint's wins.  Only `p` is
/// canonicalized (LSPDBG-13).
fn local_path_in(known: &[(PathBuf, PathBuf)], p: &Path) -> PathBuf {
    let canon = canonical(p);
    for (k, kc) in known {
        if crate::lsp::same_path(k, p) || crate::lsp::same_path(kc, &canon) {
            return k.clone();
        }
    }
    p.to_path_buf()
}
