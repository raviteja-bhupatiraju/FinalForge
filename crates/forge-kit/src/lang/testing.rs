//! A language's tests, for the Test Explorer: how they are found (in the
//! sources, at once; then listed by the test runner, exactly), how a
//! selection of them runs, how the runner's output reads, and how one is
//! built for the debugger.
//!
//! [`Language::tests`](super::Language::tests) gives a language's
//! [`TestSupport`]; Rust, Nim and Zig have theirs in [`crate::testing`].

use std::path::{Path, PathBuf};

use crate::testing::{TestItem, TestResult};

/// A program to run for tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub dir: PathBuf,
}

impl TestCommand {
    pub fn new(program: impl Into<PathBuf>, args: &[&str], dir: &Path) -> Self {
        TestCommand {
            program: program.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            dir: dir.to_path_buf(),
        }
    }

    /// The command line as people write it (`cargo test -- --exact a`).
    pub fn display(&self) -> String {
        let name = self
            .program
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        crate::workflow::command_line(&name, &self.args)
    }
}

/// What a test runner's output says, line by line.
#[derive(Clone, Debug, PartialEq)]
pub enum TestEvent {
    /// The test with this id started.
    Started(String),
    /// The test with this id ended.
    Finished(String, TestResult),
    /// Output of the test with this id (captured output shown at the end,
    /// a failure's details); it is added to its result.
    Output(String, String),
    /// A test the runner reported that the explorer did not know: its
    /// item, then its result.
    Discovered(TestItem, TestResult),
}

/// Reads one test command's output (merged standard output and error).
pub trait TestOutputParser: Send {
    fn line(&mut self, line: &str) -> Vec<TestEvent>;
    /// The command ended with `exit` (`None`: killed).
    fn finish(&mut self, _exit: Option<i32>) -> Vec<TestEvent> {
        Vec::new()
    }
}

/// How the debugger starts one test: the program, its arguments and
/// folder (from [`TestSupport::debug_target`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugLaunch {
    /// What the session is called (`Debug test tests::adds`).
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The language (`rust`): the debugger picks its adapter by it.
    pub language: String,
}

thread_local! {
    static DEBUG_REQUEST: std::cell::RefCell<Option<DebugLaunch>> = const { std::cell::RefCell::new(None) };
}

/// The command the debugger feature registers to start a program it is
/// handed through [`request_debug_launch`] (the Test Explorer's Debug Test
/// uses it; while no feature has it, Debug Test is disabled).
pub const DEBUG_LAUNCH_COMMAND: &str = "Debug.LaunchRequest";

/// Leaves a launch for the debugger, which takes it with
/// [`take_debug_launch`] when [`DEBUG_LAUNCH_COMMAND`] runs.
pub fn request_debug_launch(launch: DebugLaunch) {
    DEBUG_REQUEST.with(|r| *r.borrow_mut() = Some(launch));
}

/// The launch left by [`request_debug_launch`] (once).
pub fn take_debug_launch() -> Option<DebugLaunch> {
    DEBUG_REQUEST.with(|r| r.borrow_mut().take())
}

/// A language's tests.  Its methods that run programs are called on
/// worker threads.
pub trait TestSupport: Send + Sync {
    /// The test runner for people (`cargo test`).
    fn runner_name(&self) -> &'static str;
    /// The tests found in the sources of the project in `root` (fast, no
    /// build: the explorer shows them at once, the gutter marks them).
    fn scan(&self, root: &Path) -> Vec<TestItem>;
    /// The tests in one source file of the project (`text`: the editor's
    /// text, perhaps not saved).
    fn scan_file(&self, root: &Path, file: &Path, text: &str) -> Vec<TestItem>;
    /// The command that lists the tests exactly (`None`: the scan is it).
    fn list_command(&self, _root: &Path, _tool: &Path) -> Option<TestCommand> {
        None
    }
    /// The tests in the list command's output, completed by `scanned`.
    fn parse_list(&self, _root: &Path, _output: &str, scanned: &[TestItem]) -> Vec<TestItem> {
        scanned.to_vec()
    }
    /// The commands that run `items` (`None`: every test), in order.
    fn run_commands(
        &self,
        root: &Path,
        tool: &Path,
        items: Option<&[TestItem]>,
    ) -> Vec<TestCommand>;
    /// A parser for one run command's output (`known`: the explorer's
    /// tests, to map the runner's names to ids).
    fn parser(&self, root: &Path, known: &[TestItem]) -> Box<dyn TestOutputParser>;
    /// Builds the program that holds `item` and says how the debugger
    /// runs only it.  `Err`: why not (the build failed, the language
    /// cannot).
    fn debug_target(
        &self,
        _root: &Path,
        _tool: &Path,
        _item: &TestItem,
    ) -> Result<DebugLaunch, String> {
        Err(format!(
            "Debugging a single test is not supported with {}.",
            self.runner_name()
        ))
    }
    /// What the explorer says when there are no tests: how to add one.
    fn empty_hint(&self) -> &'static str;
}

/// The test support of language `id` (Rust, Nim, Zig).
pub fn builtin(_id: &str) -> Option<&'static dyn TestSupport> {
    None
}
