//! Building and running a project for the IDE, Delphi style: `cargo build`
//! streams its progress and compiler messages line by line (the Messages
//! pane), then the built program runs with its output captured (the Output
//! pane).  Both run on worker threads and report through a callback, which
//! the IDE turns into jobs on the UI thread.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cargo_metadata::Message;
use cargo_metadata::diagnostic::DiagnosticLevel;

use crate::lang::BuildMessage;
use crate::workflow::process_tree::ProcessTree;
use crate::workflow::{DATA_LINE_CAP, LINE_CAP};

/// What a build reports, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildEvent {
    /// A status line of cargo (`Compiling app v0.1.0 (C:\app)`, `Finished
    /// ...`) or any other text it printed.
    Status(String),
    /// A compiler error, warning or note.
    Message(BuildMessage),
    /// The build ended.  `executable` is the project's own program when it
    /// built.
    Finished {
        success: bool,
        executable: Option<PathBuf>,
        elapsed: Duration,
    },
}

/// What a running program reports.
#[derive(Clone, Debug, PartialEq)]
pub enum RunEvent {
    Stdout(String),
    Stderr(String),
    /// The program ended (`None`: killed, or no exit code).
    Exited(Option<i32>),
}

/// A build or a running program, which can be stopped.
#[derive(Clone, Default)]
pub struct Job {
    child: Arc<Mutex<Option<Child>>>,
    /// `kill` was called (perhaps before the process even started).
    stopped: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    /// The process id (also its process group on Unix), 0 before it started and after [`Job::finish`].
    pid: Arc<AtomicU32>,
    /// The process and everything it started (job object / process group), ended together
    /// (KIT-06): no `taskkill` by a pid the system may have reused.
    tree: Arc<Mutex<Option<ProcessTree>>>,
    /// When the process last printed anything (milliseconds on [`now_ms`]'s clock).
    last_output: Arc<AtomicU64>,
    /// What else ends the program when it is stopped (TRUST-36: the Linux side of a WSL run).
    on_kill: Arc<Mutex<Option<KillHook>>>,
}

/// What runs when a stopped program must take something else down with it.
type KillHook = Arc<dyn Fn() + Send + Sync>;

/// How long a tool may print nothing before it counts as hung.  `FINAL_FORGE_BUILD_STALL_SECS`
/// (or the older `RS_BUILD_STALL_SECS`) changes it (0 turns the watch off).  Cargo gets longer because a fat-LTO link is silent for many minutes;
/// zig, nim and the rest print as they go, so five minutes of silence is a hang.
fn stall_limit_for(program: &Path) -> Duration {
    if let Some(secs) = std::env::var("FINAL_FORGE_BUILD_STALL_SECS")
        .or_else(|_| std::env::var("RS_BUILD_STALL_SECS"))
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Duration::from_secs(secs);
    }
    let stem = program
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    Duration::from_secs(if matches!(stem.as_str(), "cargo" | "rustc" | "rustup") {
        900
    } else {
        300
    })
}

/// The CPU time (ms) used so far by `pid` and everything it started.
#[cfg(target_os = "linux")]
fn tree_cpu_ms(pid: u32) -> Option<u64> {
    // (pid, parent, utime + stime in clock ticks) of every process.
    let mut all: Vec<(u32, u32, u64)> = Vec::new();
    for e in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else {
            continue;
        };
        // After the last ')' (the command name may hold anything): state ppid ... utime stime.
        let Some(rest) = stat.rsplit_once(')').map(|(_, r)| r) else {
            continue;
        };
        let f: Vec<&str> = rest.split_whitespace().collect();
        let num = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
        if let (Some(ppid), Some(u), Some(k)) = (num(1), num(11), num(12)) {
            all.push((id, ppid as u32, u + k));
        }
    }
    let mut tree = vec![pid];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for (id, ppid, _) in &all {
            if *ppid == parent && !tree.contains(id) {
                tree.push(*id);
            }
        }
        i += 1;
    }
    let ticks: u64 = all
        .iter()
        .filter(|(id, _, _)| tree.contains(id))
        .map(|(_, _, t)| *t)
        .sum();
    // Clock ticks are 100 per second on Linux.
    Some(ticks * 10)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Ends the process `pid` and its children with `taskkill`: the fallback for when the system
/// refused a job object (Windows), and only while the process is still ours (not yet reaped,
/// so its pid cannot belong to anyone else).  Runs on a thread of its own: `taskkill` takes a while.
#[cfg(windows)]
fn kill_tree_fallback(pid: u32) {
    if pid == 0 {
        return;
    }
    std::thread::spawn(move || {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        no_console(&mut c);
        let _ = c.status();
    });
}

impl Job {
    /// Stops the process (Delphi's Program Reset).  A build stops with its
    /// compilers; a finished job is left alone (its pid may belong to anyone now).
    pub fn kill(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if self.finished.load(Ordering::SeqCst) {
            return;
        }
        // Off the calling (UI) thread: it may start another program.
        let extra = self
            .on_kill
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(f) = extra {
            let _ = std::thread::Builder::new()
                .name("job-on-kill".into())
                .spawn(move || f());
        }
        let have_tree = {
            let tree = self
                .tree
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match tree.as_ref() {
                Some(t) => {
                    t.kill();
                    t.is_tree()
                }
                None => false,
            }
        };
        let mut child = self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = child.as_mut() {
            #[cfg(windows)]
            if !have_tree {
                kill_tree_fallback(c.id());
            }
            let _ = have_tree;
            let _ = c.kill();
        }
    }

    /// A job for a program that is no process of its own (a `main` run inside an interpreter session the IDE keeps):
    /// [`Job::kill`] only runs its [`Job::on_kill`] hook, and its owner calls [`Job::end`] when the program is over.
    pub fn external() -> Job {
        Job::default()
    }

    /// An [`external`](Job::external) job is over (its owner says so before it reports the exit).
    pub fn end(&self) {
        self.finished.store(true, Ordering::SeqCst);
    }

    /// Runs `f` (on a worker thread) when the job is stopped by [`Job::kill`], besides ending
    /// the local process.
    pub fn on_kill(&self, f: impl Fn() + Send + Sync + 'static) {
        *self
            .on_kill
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(f));
    }

    /// The process printed something: it is not hung.
    fn touch(&self) {
        self.last_output.store(now_ms(), Ordering::SeqCst);
    }

    /// Stops what the process left behind (children of a finished build still holding its pipes).
    fn kill_leftovers(&self) {
        if let Some(t) = self
            .tree
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            t.kill();
        }
    }

    /// The job is over: forgets the process and its tree.  `kill_rest` ends what the tree still
    /// holds; without it a program's detached helper goes on running.
    fn finish(&self, kill_rest: bool) {
        let tree = self
            .tree
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(t) = tree {
            if kill_rest {
                drop(t);
            } else {
                t.release();
            }
        }
        *self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.pid.store(0, Ordering::SeqCst);
    }

    /// The CPU time (ms) used so far by the process and everything it started, or `None` where that
    /// cannot be read (Linux and Windows can).
    fn cpu_ms(&self) -> Option<u64> {
        #[cfg(target_os = "linux")]
        return tree_cpu_ms(self.pid.load(Ordering::SeqCst));
        #[cfg(not(target_os = "linux"))]
        self.tree
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(ProcessTree::cpu_ms)
    }

    /// Watches the process while `done` is false: one that prints nothing for the stall limit is
    /// stopped, with an error message saying why (a hung compiler would otherwise wait forever).
    fn watch_for_stall(
        &self,
        limit: Duration,
        done: Arc<AtomicBool>,
        on_event: Arc<dyn Fn(BuildEvent) + Send + Sync>,
    ) {
        if limit.is_zero() {
            return;
        }
        let j = self.clone();
        j.touch();
        std::thread::spawn(move || {
            let mut warned = false;
            while !done.load(Ordering::SeqCst) && !j.stopped.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                let idle = now_ms().saturating_sub(j.last_output.load(Ordering::SeqCst));
                if idle < limit.as_millis() as u64 {
                    warned = false;
                }
                if idle >= limit.as_millis() as u64 && !done.load(Ordering::SeqCst) {
                    // A step that prints nothing but works (a fat-LTO link) is not hung.
                    match j.cpu_ms() {
                        Some(before) => {
                            std::thread::sleep(Duration::from_secs(2));
                            if j.cpu_ms().is_some_and(|after| after > before) {
                                j.touch();
                                continue;
                            }
                        }
                        None => {
                            // No way to tell: warn once and let Stop end it.
                            if !warned {
                                warned = true;
                                on_event(BuildEvent::Message(BuildMessage {
                                    level: "warning".into(),
                                    text: format!(
                                        "The build has printed nothing for {}. It may be hung: Run > Stop ends it. (FINAL_FORGE_BUILD_STALL_SECS changes the limit.)",
                                        if limit.as_secs() >= 120 {
                                            format!("{} minutes", limit.as_secs() / 60)
                                        } else {
                                            format!("{} s", limit.as_secs())
                                        }
                                    ),
                                    file: None,
                                    line: 0,
                                    column: 0,
                                    detail: String::new(),
                                }));
                            }
                            continue;
                        }
                    }
                    let text = format!(
                        "The build printed nothing for {} and looks hung: it was stopped. (FINAL_FORGE_BUILD_STALL_SECS changes the limit.)",
                        if limit.as_secs() >= 120 {
                            format!("{} minutes", limit.as_secs() / 60)
                        } else {
                            format!("{} s", limit.as_secs())
                        }
                    );
                    on_event(BuildEvent::Message(BuildMessage {
                        level: "error".into(),
                        text,
                        file: None,
                        line: 0,
                        column: 0,
                        detail: String::new(),
                    }));
                    j.kill();
                    return;
                }
            }
        });
    }

    pub fn is_running(&self) -> bool {
        !self.finished.load(Ordering::SeqCst)
    }

    /// The process started (on the worker thread): it is killed at once if
    /// `kill` came first.
    fn attach(&self, child: Child) {
        self.pid.store(child.id(), Ordering::SeqCst);
        *self
            .tree
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ProcessTree::attach(&child));
        *self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(child);
        if self.stopped.load(Ordering::SeqCst) {
            self.kill();
        }
    }

    /// Waits (on the worker thread) for the process, polling so that `kill`
    /// can take the lock meanwhile.
    fn wait(&self) -> Option<i32> {
        loop {
            {
                let mut guard = self
                    .child
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let c = guard.as_mut()?;
                match c.try_wait() {
                    Ok(Some(status)) => {
                        *guard = None;
                        return status.code();
                    }
                    Ok(None) => {}
                    Err(_) => {
                        *guard = None;
                        return None;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn no_console(cmd: &mut Command) {
    crate::workflow::hide_console(cmd);
    // A group of its own, so that stopping the process stops its children too.
    crate::workflow::process_tree::prepare(cmd);
}

/// Reads `r` line by line on a thread of its own, at most `cap` bytes of each
/// ([`crate::workflow::capped_lines`]).
fn read_lines(
    r: impl Read + Send + 'static,
    cap: usize,
    mut each: impl FnMut(String) + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for mut line in crate::workflow::capped_lines(r, cap) {
            line.truncate(line.trim_end().len());
            each(line);
        }
    })
}

/// The messages cargo prints on `r` (`--message-format=json`), to its end or a read error.  A line
/// that is no message, or no UTF-8 (a build script's output), is a [`Message::TextLine`].
fn cargo_messages(r: impl Read) -> impl Iterator<Item = Message> {
    crate::workflow::capped_lines(r, DATA_LINE_CAP)
        .filter_map(|line| Message::parse_stream(line.as_bytes()).next()?.ok())
}

/// The one-line form of a rustc diagnostic, located at its primary span
/// (paths made absolute against `dir`).  `None` for the summaries rustc
/// adds at the end (`aborting due to ...`, `2 warnings emitted`): cargo's
/// own status lines say that.
pub fn build_message(
    dir: &Path,
    d: &cargo_metadata::diagnostic::Diagnostic,
) -> Option<BuildMessage> {
    let level = match d.level {
        DiagnosticLevel::Error | DiagnosticLevel::Ice => "error",
        DiagnosticLevel::Warning => "warning",
        DiagnosticLevel::Note | DiagnosticLevel::FailureNote => "note",
        DiagnosticLevel::Help => "help",
        _ => "note",
    };
    let span = d
        .spans
        .iter()
        .find(|s| s.is_primary)
        .or_else(|| d.spans.first());
    if span.is_none()
        && (d.message.starts_with("aborting due to") || d.message.ends_with("emitted"))
    {
        return None;
    }
    let level = match &d.code {
        Some(c) => format!("{level}[{}]", c.code),
        None => level.to_string(),
    };
    let file = span.map(|s| {
        let p = Path::new(&s.file_name);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            dir.join(p)
        }
    });
    Some(BuildMessage {
        level,
        text: d.message.clone(),
        file,
        line: span.map_or(0, |s| s.line_start),
        column: span.map_or(0, |s| s.column_start),
        detail: d.rendered.clone().unwrap_or_default(),
    })
}

/// Starts `cargo build` in `dir`.  Everything, starting the process
/// included, happens on worker threads, so the UI never waits for cargo.
/// `on_event` is called on those threads: status lines and messages as
/// they come, then `Finished` last.
pub fn start_build(
    dir: &Path,
    profile: &str,
    on_event: impl Fn(BuildEvent) + Send + Sync + 'static,
) -> Job {
    start_cargo_build(&super::toolchain::cargo_command(), dir, profile, on_event)
}

/// A project without a `Cargo.lock` that builds the Skia widgetset resolves bindgen's `prettyplease` (any 0.2.7 to 0.3)
/// to 0.3, which is built on syn 3 while bindgen (skia-bindings' build script) uses syn 2, and bindgen does not compile
/// ("ParseQuote is not satisfied").  CCL carries prettyplease 0.2.37's source as version 0.3.99 (`packages/skia-fix`);
/// the build is told, with `--config`, to use it for that crate, so no project file changes.
fn skia_prettyplease_patch(cmd: &mut Command) {
    let fix = std::path::PathBuf::from(super::codegen::ccl_path())
        .join("packages")
        .join("skia-fix")
        .join("prettyplease");
    if fix.join("Cargo.toml").is_file() {
        cmd.arg("--config").arg(format!(
            "patch.crates-io.prettyplease.path=\"{}\"",
            // XPLAT-30: a TOML basic string, so a `'` in the path is harmless.
            fix.to_string_lossy()
                .replace('\\', "/")
                .replace('"', "\\\"")
        ));
    }
}

/// [`start_build`] with `cargo` (the one Tools > Options > Languages
/// names, else the one found).
pub fn start_cargo_build(
    cargo: &Path,
    dir: &Path,
    profile: &str,
    on_event: impl Fn(BuildEvent) + Send + Sync + 'static,
) -> Job {
    let job = Job::default();
    let (j, dir, profile_args, cargo) = (
        job.clone(),
        dir.to_path_buf(),
        super::configs::cargo_profile_args(profile),
        cargo.to_path_buf(),
    );
    std::thread::spawn(move || {
        let started = Instant::now();
        // CCL where CCL_PATH says (a project made on another machine, or before CCL moved).
        match super::codegen::sync_ccl_path(&dir, false) {
            Ok(Some((old, new))) => on_event(BuildEvent::Status(format!(
                "Cargo.toml: the CCL path was changed from {old} to {new} (CCL_PATH)."
            ))),
            Ok(None) => {}
            Err(e) => on_event(BuildEvent::Status(format!(
                "Could not update the CCL path in Cargo.toml: {e}"
            ))),
        }
        let mut cmd = Command::new(&cargo);
        cmd.args(["build", "--message-format=json", "--color=never"]);
        cmd.args(&profile_args);
        let mut skia = false;
        // The run target's widgetset (Run > Run Target): its CCL feature is added to this build.
        if let Some(f) = crate::workflow::child_env_var("FINAL_FORGE_CCL_FEATURES")
            .filter(|f| !f.trim().is_empty())
            && crate::workflow::android::has_ccl_dependency(&dir)
        {
            cmd.args(["--features", &format!("ccl/{}", f.trim())]);
            if f.trim() == "skia" {
                skia = true;
                skia_prettyplease_patch(&mut cmd);
            }
        }
        // The compiler's parallel frontend, where the toolchain, the machine and the project's own flags allow it.
        super::frontend::apply(&mut cmd, &dir);
        // A toolchain installed since the IDE started is not on its PATH.
        // Skia's build script runs `curl`: only this build gets the shim on its PATH (KIT-08).
        if let Some(path) = super::httpcompat::build_path(skia) {
            cmd.env("PATH", path);
        }
        cmd.current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        no_console(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                on_event(BuildEvent::Status(format!(
                    "Could not start cargo: {e}. Is the Rust toolchain installed?"
                )));
                j.finished.store(true, Ordering::SeqCst);
                on_event(BuildEvent::Finished {
                    success: false,
                    executable: None,
                    elapsed: started.elapsed(),
                });
                return;
            }
        };
        let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        j.attach(child);
        let on_event = Arc::new(on_event);
        let done = Arc::new(AtomicBool::new(false));
        j.watch_for_stall(stall_limit_for(&cargo), done.clone(), on_event.clone());
        let manifest = dir.join("Cargo.toml");
        let executable = Arc::new(Mutex::new(None::<PathBuf>));
        let (ev, exe, root) = (on_event.clone(), executable.clone(), dir.clone());
        let jt = j.clone();
        let out = std::thread::spawn(move || {
            for msg in cargo_messages(stdout) {
                jt.touch();
                match msg {
                    Message::CompilerMessage(m) => {
                        if let Some(b) = build_message(&root, &m.message) {
                            ev(BuildEvent::Message(b));
                        }
                    }
                    Message::CompilerArtifact(a) => {
                        // The project's own binary, not a dependency's build script.
                        if let Some(e) = a.executable.filter(|_| {
                            crate::lang::same_file(a.manifest_path.as_std_path(), &manifest)
                        }) {
                            *exe.lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                                Some(e.into_std_path_buf());
                        }
                    }
                    Message::TextLine(t) if !t.trim().is_empty() => ev(BuildEvent::Status(t)),
                    _ => {}
                }
            }
        });
        let ev = on_event.clone();
        let jt = j.clone();
        let err = read_lines(stderr, LINE_CAP, move |line| {
            jt.touch();
            if !line.trim().is_empty() {
                ev(BuildEvent::Status(line.trim_start().to_string()));
            }
        });
        // The process first, then what it left holding the pipes, then the readers: a child that
        // outlives cargo must not keep the build "running".
        let code = j.wait();
        j.kill_leftovers();
        done.store(true, Ordering::SeqCst);
        let _ = out.join();
        let _ = err.join();
        j.finish(true);
        let success = code == Some(0);
        let executable = if success {
            executable
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
        } else {
            None
        };
        j.finished.store(true, Ordering::SeqCst);
        on_event(BuildEvent::Finished {
            success,
            executable,
            elapsed: started.elapsed(),
        });
    });
    job
}

/// Starts a build that is a command line, `program args` in `dir` (`zig
/// build`, `nimble build`): each line it prints is a compiler message
/// when `parse` reads one ([`crate::lang::parse_build_line`]), else a
/// status line.  A successful build's program is `executable` when that
/// file exists.
pub fn start_tool_build(
    program: &Path,
    args: &[String],
    dir: &Path,
    executable: Option<PathBuf>,
    parse: fn(&Path, &str) -> Option<BuildMessage>,
    on_event: impl Fn(BuildEvent) + Send + Sync + 'static,
) -> Job {
    start_steps(
        vec![BuildStep::run(program, args, dir, parse)],
        executable,
        on_event,
    )
}

/// What a line of a build step's output is.
pub enum LineKind {
    /// A compiler message.
    Message(BuildMessage),
    /// A status line (shown as it is).
    Status(String),
    /// Nothing to show.
    Skip,
}

/// How a build step reads each line its program prints (from the step's directory). It is called once
/// with `""` after the program's output has ended (blank lines are otherwise never given to it); only a
/// `Message` answer to that call is used.
pub type LineReader = Box<dyn Fn(&Path, &str) -> LineKind + Send + Sync>;
/// What a build step does with each line besides reading it.
pub type LineSink = Box<dyn Fn(&str) + Send + Sync>;
/// The work of a [`BuildStep::Feed`]: it is given the sink for its lines and the build's stop flag.
pub type FeedWork =
    Box<dyn FnOnce(&mut dyn FnMut(&str), &dyn Fn() -> bool) -> Result<(), String> + Send>;

/// One step of a build ([`start_steps`]).
pub enum BuildStep {
    /// A program, `program args` in `dir` with `env` added: each line it
    /// prints goes through `read` (a compiler message, a status line, or
    /// nothing), then to `on_line` when given.
    Run {
        program: PathBuf,
        args: Vec<String>,
        dir: PathBuf,
        env: Vec<(String, String)>,
        read: LineReader,
        on_line: Option<LineSink>,
    },
    /// Work in the build's thread (writing files): its status line first,
    /// and an error ends the build.
    Work {
        status: String,
        work: Box<dyn FnOnce() -> Result<(), String> + Send>,
    },
    /// A step made when its turn comes (from what the steps before it
    /// wrote).
    Later(Box<dyn FnOnce() -> BuildStep + Send>),
    /// Work in the build's thread that prints lines of its own (a request to an interpreter session the IDE keeps
    /// running): `work` gets a sink for them, read by `read` (from `dir`) like a program's, and the build's stop
    /// flag, which it watches while it waits.  Its status line first; an error ends the build.
    Feed {
        status: String,
        dir: PathBuf,
        read: LineReader,
        work: FeedWork,
    },
    /// `first`; when it fails, the step `otherwise` makes (`None`: the failure stands) runs in its place.
    Fallback {
        first: Box<BuildStep>,
        otherwise: Box<dyn FnOnce() -> Option<BuildStep> + Send>,
    },
}

impl BuildStep {
    /// A program whose lines are messages when `parse` reads one, else
    /// status lines.
    pub fn run(
        program: &Path,
        args: &[String],
        dir: &Path,
        parse: fn(&Path, &str) -> Option<BuildMessage>,
    ) -> BuildStep {
        BuildStep::Run {
            program: program.to_path_buf(),
            args: args.to_vec(),
            dir: dir.to_path_buf(),
            env: Vec::new(),
            read: Box::new(move |root, line| match parse(root, line) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(line.trim_start().to_string()),
            }),
            on_line: None,
        }
    }
}

/// Starts a build made of `steps`, run in order on a worker thread until
/// one fails: their status lines and messages as they come, then
/// `Finished` (with `executable` when the last step succeeded and it
/// exists).  [`Job::kill`] stops the running step and the rest.
pub fn start_steps(
    steps: Vec<BuildStep>,
    executable: Option<PathBuf>,
    on_event: impl Fn(BuildEvent) + Send + Sync + 'static,
) -> Job {
    start_steps_with_stall(steps, executable, None, on_event)
}

/// [`start_steps`] with the time a step may print nothing before it counts as hung (`None`: by tool,
/// see [`stall_limit_for`]; zero: no limit).
pub fn start_steps_with_stall(
    steps: Vec<BuildStep>,
    executable: Option<PathBuf>,
    stall: Option<Duration>,
    on_event: impl Fn(BuildEvent) + Send + Sync + 'static,
) -> Job {
    let job = Job::default();
    let j = job.clone();
    std::thread::spawn(move || {
        let started = Instant::now();
        let on_event: Arc<dyn Fn(BuildEvent) + Send + Sync> = Arc::new(on_event);
        let mut success = true;
        for step in steps {
            if j.stopped.load(Ordering::SeqCst) {
                success = false;
                break;
            }
            success = run_step(step, &j, &on_event, stall);
            if !success {
                break;
            }
        }
        let executable = executable.filter(|e| success && e.is_file());
        j.finished.store(true, Ordering::SeqCst);
        on_event(BuildEvent::Finished {
            success,
            executable,
            elapsed: started.elapsed(),
        });
    });
    job
}

/// Runs one step of [`start_steps`]: whether it succeeded.
fn run_step(
    step: BuildStep,
    j: &Job,
    on_event: &Arc<dyn Fn(BuildEvent) + Send + Sync>,
    stall: Option<Duration>,
) -> bool {
    match step {
        BuildStep::Later(make) => run_step(make(), j, on_event, stall),
        BuildStep::Fallback { first, otherwise } => {
            run_step(*first, j, on_event, stall)
                || (!j.stopped.load(Ordering::SeqCst)
                    && otherwise().is_some_and(|s| run_step(s, j, on_event, stall)))
        }
        BuildStep::Work { status, work } => {
            if !status.is_empty() {
                on_event(BuildEvent::Status(status));
            }
            if let Err(e) = work() {
                on_event(BuildEvent::Message(BuildMessage {
                    level: "error".into(),
                    text: e,
                    file: None,
                    line: 0,
                    column: 0,
                    detail: String::new(),
                }));
                return false;
            }
            true
        }
        BuildStep::Feed {
            status,
            dir,
            read,
            work,
        } => {
            if !status.is_empty() {
                on_event(BuildEvent::Status(status));
            }
            let mut sink = |line: &str| {
                if line.trim().is_empty() {
                    return;
                }
                match read(&dir, line) {
                    LineKind::Message(m) => on_event(BuildEvent::Message(m)),
                    LineKind::Status(s) => on_event(BuildEvent::Status(s)),
                    LineKind::Skip => {}
                }
            };
            let stopped = || j.stopped.load(Ordering::SeqCst);
            let result = work(&mut sink, &stopped);
            if let LineKind::Message(m) = read(&dir, "") {
                on_event(BuildEvent::Message(m));
            }
            if let Err(e) = result {
                on_event(BuildEvent::Message(BuildMessage {
                    level: "error".into(),
                    text: e,
                    file: None,
                    line: 0,
                    column: 0,
                    detail: String::new(),
                }));
                return false;
            }
            true
        }
        BuildStep::Run {
            program,
            args,
            dir,
            env,
            read,
            on_line,
        } => {
            // `cmd /C <line>` passes the line verbatim (TRUST-21).
            let mut cmd = crate::workflow::wincmd::command_of(&program, &args);
            // A supervised ssh command ends on the host when its stdin closes (REMOTE-09).
            let stdin = if crate::remote::transport::keeps_stdin(&program, &args) {
                Stdio::piped()
            } else {
                Stdio::null()
            };
            cmd.current_dir(&dir)
                .stdin(stdin)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            // Compiler messages are parsed by their English words (LANG-05); not `LC_ALL`, which
            // would also change the character set. The step's own `env` still wins.
            if cfg!(windows) {
                cmd.env("VSLANG", "1033");
            } else {
                cmd.env("LC_MESSAGES", "C");
                cmd.env("LANGUAGE", "en");
            }
            for (k, v) in &env {
                cmd.env(k, v);
            }
            no_console(&mut cmd);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    on_event(BuildEvent::Status(format!(
                        "Could not start {}: {e}",
                        program.display()
                    )));
                    return false;
                }
            };
            let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
            j.attach(child);
            let done = Arc::new(AtomicBool::new(false));
            j.watch_for_stall(
                stall.unwrap_or_else(|| stall_limit_for(&program)),
                done.clone(),
                on_event.clone(),
            );
            let (read, on_line) = (Arc::new(read), Arc::new(on_line));
            let readers: Vec<_> = [Box::new(stdout) as Box<dyn Read + Send>, Box::new(stderr)]
                .into_iter()
                .map(|r| {
                    let (ev, root, read, on_line, jt) = (
                        on_event.clone(),
                        dir.clone(),
                        read.clone(),
                        on_line.clone(),
                        j.clone(),
                    );
                    read_lines(r, DATA_LINE_CAP, move |line| {
                        jt.touch();
                        if let Some(f) = on_line.as_ref() {
                            f(&line);
                        }
                        if line.trim().is_empty() {
                            return;
                        }
                        match read(&root, &line) {
                            LineKind::Message(m) => ev(BuildEvent::Message(m)),
                            LineKind::Status(s) => ev(BuildEvent::Status(s)),
                            LineKind::Skip => {}
                        }
                    })
                })
                .collect();
            // The process first, then what it left holding the pipes, then the readers.
            let code = j.wait();
            j.kill_leftovers();
            done.store(true, Ordering::SeqCst);
            for r in readers {
                let _ = r.join();
            }
            j.finish(true);
            // End of the program's output (LANG-07): stateful readers give up what they still hold.
            if let LineKind::Message(m) = read(&dir, "") {
                on_event(BuildEvent::Message(m));
            }
            code == Some(0)
        }
    }
}

/// Runs `exe` in `dir` with its output captured (started on a worker
/// thread, like the build): `on_event` gets each line of its standard
/// output and error, then `Exited`.
pub fn start_run(
    exe: &Path,
    dir: &Path,
    args: &[String],
    on_event: impl Fn(RunEvent) + Send + Sync + 'static,
) -> Job {
    start_run_with_env(exe, dir, args, &[], on_event)
}

/// [`start_run`] with `env` added to the program's environment (a run
/// configuration's variables).
pub fn start_run_with_env(
    exe: &Path,
    dir: &Path,
    args: &[String],
    env: &[(String, String)],
    on_event: impl Fn(RunEvent) + Send + Sync + 'static,
) -> Job {
    let job = Job::default();
    let (j, exe, dir, args, env) = (
        job.clone(),
        exe.to_path_buf(),
        dir.to_path_buf(),
        args.to_vec(),
        env.to_vec(),
    );
    std::thread::spawn(move || {
        let mut cmd = Command::new(&exe);
        cmd.args(&args)
            .current_dir(&dir)
            .env("RUST_BACKTRACE", "1")
            .stdin(if crate::remote::transport::keeps_stdin(&exe, &args) {
                Stdio::piped() // ends the program on the host when it closes (REMOTE-09)
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in &env {
            cmd.env(k, v);
        }
        no_console(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                on_event(RunEvent::Stderr(format!(
                    "Could not start {}: {e}",
                    exe.display()
                )));
                j.finished.store(true, Ordering::SeqCst);
                on_event(RunEvent::Exited(None));
                return;
            }
        };
        let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        j.attach(child);
        let on_event = Arc::new(on_event);
        let ev = on_event.clone();
        let out = read_lines(stdout, LINE_CAP, move |l| ev(RunEvent::Stdout(l)));
        let ev = on_event.clone();
        let err = read_lines(stderr, LINE_CAP, move |l| ev(RunEvent::Stderr(l)));
        let code = j.wait();
        // A helper the program started may hold the pipes: after a short grace it is ended, else
        // the readers would never finish (KIT-06). One that let go of them is left running.
        let deadline = Instant::now() + crate::workflow::process_tree::PIPE_GRACE;
        while !(out.is_finished() && err.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let held = !(out.is_finished() && err.is_finished());
        if held {
            j.kill_leftovers();
        }
        let _ = out.join();
        let _ = err.join();
        j.finish(held);
        j.finished.store(true, Ordering::SeqCst);
        on_event(RunEvent::Exited(code));
    });
    job
}

/// `Elapsed time: 00:00:01.2`, as Delphi words it.
pub fn elapsed_text(d: Duration) -> String {
    let s = d.as_secs();
    format!(
        "{:02}:{:02}:{:02}.{}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        d.subsec_millis() / 100
    )
}

/// A build time for the status bar: `0.8 s`, `12.3 s`, `1 min 37 s`.
pub fn short_elapsed_text(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        format!("{:.1} s", d.as_secs_f64())
    } else {
        format!("{} min {} s", s / 60, s % 60)
    }
}

/// `1.5 MB` and the like.
pub fn size_text(n: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} bytes")
    } else {
        format!("{v:.1} {}", units[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh project (no `Cargo.lock`) built for the Skia run target resolves bindgen's `prettyplease` to 0.3 (syn 3) and
    /// bindgen then does not compile.  The build patches that crate with CCL's `packages/skia-fix` copy of 0.2.37; the real
    /// build of a fresh project is `fresh_rust_project_builds_with_the_skia_run_target` (ignored, needs cargo and the network).
    #[test]
    fn the_skia_target_patches_prettyplease_for_a_fresh_project() {
        let fix = Path::new(&crate::codegen::ccl_path())
            .join("packages")
            .join("skia-fix")
            .join("prettyplease")
            .join("Cargo.toml");
        let manifest =
            std::fs::read_to_string(&fix).unwrap_or_else(|e| panic!("{}: {e}", fix.display()));
        assert!(
            manifest.contains("version = \"0.3.99\""),
            "the patch must outrank prettyplease 0.3"
        );
        let mut cmd = Command::new("cargo");
        skia_prettyplease_patch(&mut cmd);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(
            args.iter().any(|a| a == "--config")
                && args
                    .iter()
                    .any(|a| a.starts_with("patch.crates-io.prettyplease.path=\"")),
            "{args:?}"
        );
    }

    #[test]
    fn rustc_diagnostics_become_one_line_messages() {
        let json = r#"{"$message_type":"diagnostic","message":"cannot find value `x` in this scope","code":{"code":"E0425","explanation":null},"level":"error","spans":[{"file_name":"src\\unit1.rs","byte_start":10,"byte_end":11,"line_start":12,"line_end":12,"column_start":5,"column_end":6,"is_primary":true,"text":[],"label":"not found","suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":"error[E0425]: cannot find value `x`\n --> src\\unit1.rs:12:5\n"}"#;
        let d: cargo_metadata::diagnostic::Diagnostic = serde_json::from_str(json).unwrap();
        let m = build_message(Path::new("proj"), &d).unwrap();
        assert_eq!(
            (m.level.as_str(), m.line, m.column),
            ("error[E0425]", 12, 5)
        );
        assert_eq!(m.file, Some(Path::new("proj").join("src\\unit1.rs")));
        assert!(m.is_error() && m.detail.contains("-->"));
        let summary = r#"{"message":"aborting due to 1 previous error","code":null,"level":"error","spans":[],"children":[],"rendered":"error: aborting due to 1 previous error\n"}"#;
        let d: cargo_metadata::diagnostic::Diagnostic = serde_json::from_str(summary).unwrap();
        assert_eq!(build_message(Path::new("proj"), &d), None);
    }

    #[test]
    fn a_program_runs_with_its_output_captured() {
        let (shell, flag) = if cfg!(windows) {
            ("cmd", "/C")
        } else {
            ("sh", "-c")
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let _job = start_run(
            Path::new(shell),
            &crate::tempdirs::system_temp_dir(),
            &[flag.into(), "echo out-line && echo err-line 1>&2".into()],
            move |e| tx.lock().unwrap().send(e).unwrap(),
        );
        let events: Vec<RunEvent> = rx
            .iter()
            .take_while(|e| !matches!(e, RunEvent::Exited(_)))
            .collect();
        let has = |stdout: bool, text: &str| {
            events.iter().any(|e| match e {
                RunEvent::Stdout(l) => stdout && l.trim() == text,
                RunEvent::Stderr(l) => !stdout && l.trim() == text,
                _ => false,
            })
        };
        assert!(
            has(true, "out-line") && has(false, "err-line"),
            "{events:?}"
        );
    }

    /// Another language's build: its output lines are compiler messages
    /// when they read as one, else status lines.
    #[test]
    fn a_tool_build_reads_its_messages_from_its_output() {
        let (shell, flag) = if cfg!(windows) {
            ("cmd", "/C")
        } else {
            ("sh", "-c")
        };
        let script = "echo Building && echo src/main.zig:3:5: error: expected expression && exit 1";
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let dir = crate::tempdirs::system_temp_dir();
        let _job = start_tool_build(
            Path::new(shell),
            &[flag.to_string(), script.to_string()],
            &dir,
            None,
            crate::lang::parse_build_line,
            move |e| tx.lock().unwrap().send(e).unwrap(),
        );
        let events: Vec<BuildEvent> = rx
            .iter()
            .take_while(|e| !matches!(e, BuildEvent::Finished { .. }))
            .collect();
        assert!(
            events.contains(&BuildEvent::Status("Building".into())),
            "{events:?}"
        );
        let m = events
            .iter()
            .find_map(|e| {
                if let BuildEvent::Message(m) = e {
                    Some(m)
                } else {
                    None
                }
            })
            .expect("a message");
        assert_eq!(
            (m.level.as_str(), m.line, m.column, m.file.clone()),
            ("error", 3, 5, Some(dir.join("src/main.zig")))
        );
    }

    /// A real `cargo build` of a tiny project, then a run of what it built.
    #[test]
    fn a_project_builds_with_streamed_messages_then_runs() {
        let dir = std::env::temp_dir().join(format!("ccl_build_test_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"tiny\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/main.rs"), "#![windows_subsystem = \"windows\"]\nfn main() {\n    let unused = 1;\n    println!(\"hello\");\n    eprintln!(\"oops\");\n}\n").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let _job = start_build(&dir, "dev", move |e| tx.lock().unwrap().send(e).unwrap());
        let mut events = Vec::new();
        for e in &rx {
            let last = matches!(e, BuildEvent::Finished { .. });
            events.push(e);
            if last {
                break;
            }
        }
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Status(s) if s.starts_with("Compiling tiny"))),
            "{events:?}"
        );
        let warning = events.iter().find_map(|e| match e {
            BuildEvent::Message(m) => Some(m.clone()),
            _ => None,
        });
        let warning = warning.expect("the unused variable is reported");
        assert_eq!(
            (warning.level.as_str(), warning.line, warning.column),
            ("warning[unused_variables]", 3, 9)
        );
        assert!(
            warning
                .file
                .as_ref()
                .is_some_and(|f| f.ends_with("src\\main.rs") || f.ends_with("src/main.rs"))
        );
        let Some(BuildEvent::Finished {
            success: true,
            executable: Some(exe),
            ..
        }) = events.last().cloned()
        else {
            panic!("{events:?}")
        };
        // A windowed program (PE subsystem 2, GUI): no console window opens,
        // yet its output still reaches the pipes below.
        #[cfg(windows)]
        {
            let pe = std::fs::read(&exe).unwrap();
            let at = u32::from_le_bytes(pe[0x3C..0x40].try_into().unwrap()) as usize;
            assert_eq!(
                u16::from_le_bytes(pe[at + 24 + 68..at + 24 + 70].try_into().unwrap()),
                2,
                "IMAGE_SUBSYSTEM_WINDOWS_GUI"
            );
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let _run = start_run(&exe, &dir, &[], move |e| {
            tx.lock().unwrap().send(e).unwrap()
        });
        let mut out = Vec::new();
        for e in &rx {
            let last = matches!(e, RunEvent::Exited(_));
            out.push(e);
            if last {
                break;
            }
        }
        assert!(
            out.contains(&RunEvent::Stdout("hello".into()))
                && out.contains(&RunEvent::Stderr("oops".into())),
            "{out:?}"
        );
        assert_eq!(out.last(), Some(&RunEvent::Exited(Some(0))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn elapsed_and_size_texts_use_the_status_bar_formats() {
        assert_eq!(elapsed_text(Duration::from_millis(61_250)), "00:01:01.2");
        assert_eq!(short_elapsed_text(Duration::from_millis(12_340)), "12.3 s");
        assert_eq!(
            short_elapsed_text(Duration::from_millis(97_000)),
            "1 min 37 s"
        );
        assert_eq!(size_text(4_089_446), "3.9 MB");
        assert_eq!(size_text(900), "900 bytes");
    }

    #[cfg(unix)]
    fn shell_step(script: &str) -> BuildStep {
        BuildStep::Run {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            dir: crate::tempdirs::system_temp_dir(),
            env: Vec::new(),
            read: crate::workflow::tasks::line_reader(crate::workflow::tasks::Matcher::None),
            on_line: None,
        }
    }

    #[cfg(unix)]
    fn finished_within(job: &Job, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while job.is_running() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        !job.is_running()
    }

    /// A step that feeds its own lines (a request to an interpreter session): they are read like a program's (a
    /// message, a status line), the reader's last word comes at the end, and an error ends the build.
    #[test]
    fn a_feed_step_reads_its_lines_like_a_programs() {
        let feed = |lines: &'static [&'static str], result: Result<(), String>| BuildStep::Feed {
            status: "Reloading".into(),
            dir: PathBuf::from("/p"),
            read: Box::new(|root, line| match line {
                "" => LineKind::Message(BuildMessage {
                    level: "note".into(),
                    text: format!("end in {}", root.display()),
                    file: None,
                    line: 0,
                    column: 0,
                    detail: String::new(),
                }),
                l if l.starts_with("E ") => LineKind::Message(BuildMessage {
                    level: "error".into(),
                    text: l[2..].into(),
                    file: None,
                    line: 0,
                    column: 0,
                    detail: String::new(),
                }),
                l => LineKind::Status(l.into()),
            }),
            work: Box::new(move |sink, stopped| {
                assert!(!stopped());
                for l in lines {
                    sink(l);
                }
                result
            }),
        };
        let run = |step: BuildStep| {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            let _job = start_steps(vec![step], None, move |e| {
                tx.lock().unwrap().send(e).unwrap()
            });
            let mut seen = Vec::new();
            loop {
                match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                    BuildEvent::Status(s) => seen.push(format!("S {s}")),
                    BuildEvent::Message(m) => seen.push(format!("{} {}", m.level, m.text)),
                    BuildEvent::Finished { success, .. } => return (success, seen),
                }
            }
        };
        let (ok, seen) = run(feed(&["Ok, loaded", "  ", "E bad"], Ok(())));
        assert!(ok);
        assert_eq!(
            seen,
            ["S Reloading", "S Ok, loaded", "error bad", "note end in /p"]
        );
        let (ok, seen) = run(feed(&["x"], Err("the session ended".into())));
        assert!(!ok);
        assert_eq!(seen.last().unwrap(), "error the session ended");
    }

    /// A program that is no process of its own (a `main` run in an interpreter session): Stop runs its hook, and it is
    /// over when its owner says so.
    #[test]
    fn an_external_job_stops_through_its_hook_and_ends_when_told() {
        let job = Job::external();
        assert!(job.is_running());
        let hits = Arc::new(AtomicU32::new(0));
        let h = hits.clone();
        job.on_kill(move || {
            h.fetch_add(1, Ordering::SeqCst);
        });
        job.kill();
        let end = Instant::now() + Duration::from_secs(10);
        while hits.load(Ordering::SeqCst) == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(job.is_running(), "running until its owner ends it");
        job.end();
        assert!(!job.is_running());
    }

    #[test]
    fn a_failed_step_with_a_fallback_is_done_again_another_way() {
        let work = |status: &str, ok: bool| BuildStep::Work {
            status: status.into(),
            work: Box::new(move || if ok { Ok(()) } else { Err("no".into()) }),
        };
        let run = |steps: Vec<BuildStep>| {
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            let _job = start_steps(steps, None, move |e| tx.lock().unwrap().send(e).unwrap());
            let mut statuses = Vec::new();
            loop {
                match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                    BuildEvent::Status(s) => statuses.push(s),
                    BuildEvent::Finished { success, .. } => return (success, statuses.join(",")),
                    BuildEvent::Message(_) => {}
                }
            }
        };
        let fallback = |first: BuildStep, otherwise: Option<BuildStep>| BuildStep::Fallback {
            first: Box::new(first),
            otherwise: Box::new(move || otherwise),
        };
        assert_eq!(
            run(vec![
                fallback(work("a", false), Some(work("b", true))),
                work("c", true)
            ]),
            (true, "a,b,c".into())
        );
        assert_eq!(
            run(vec![fallback(work("a", false), None), work("c", true)]),
            (false, "a".into())
        );
        assert_eq!(
            run(vec![fallback(work("a", true), Some(work("b", true)))]),
            (true, "a".into())
        );
        assert_eq!(
            run(vec![
                fallback(work("a", false), Some(work("b", false))),
                work("c", true)
            ]),
            (false, "a,b".into())
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_fallback_is_not_run_after_a_success_or_a_stop() {
        let fallback = |first: BuildStep, used: Arc<AtomicBool>| BuildStep::Fallback {
            first: Box::new(first),
            otherwise: Box::new(move || {
                used.store(true, Ordering::SeqCst);
                Some(shell_step("true"))
            }),
        };
        let run = |first: BuildStep, stop: bool| {
            let used = Arc::new(AtomicBool::new(false));
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            let job = start_steps(vec![fallback(first, used.clone())], None, move |e| {
                if let BuildEvent::Finished { success, .. } = e {
                    tx.lock().unwrap().send(success).unwrap();
                }
            });
            if stop {
                std::thread::sleep(Duration::from_millis(300));
                job.kill();
            }
            let success = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            (success, used.load(Ordering::SeqCst))
        };
        assert_eq!(run(shell_step("true"), false), (true, false), "a success");
        assert_eq!(run(shell_step("sleep 30"), true), (false, false), "a stop");
        assert_eq!(run(shell_step("exit 3"), false), (true, true), "a failure");
    }

    #[test]
    #[cfg(unix)]
    fn a_build_that_prints_nothing_for_too_long_is_stopped_with_its_children() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        // A driver whose child hangs, as zig's compiler did: the driver waits for it.
        let job = start_steps_with_stall(
            vec![shell_step("sleep 300 & wait")],
            None,
            Some(Duration::from_secs(1)),
            move |e| ev.lock().unwrap().push(e),
        );
        assert!(finished_within(&job, 20), "a hung build must be stopped");
        let events = events.lock().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Message(m) if m.text.contains("looks hung"))),
            "{events:?}"
        );
        assert!(matches!(
            events.last(),
            Some(BuildEvent::Finished { success: false, .. })
        ));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_silent_but_busy_step_is_not_killed() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let job = start_steps_with_stall(
            vec![shell_step(
                "i=0; while [ $i -lt 3000000 ]; do i=$((i+1)); done",
            )],
            None,
            Some(Duration::from_secs(1)),
            move |e| ev.lock().unwrap().push(e),
        );
        assert!(finished_within(&job, 60));
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(BuildEvent::Finished { success: true, .. })
        ));
    }

    #[test]
    #[cfg(unix)]
    fn a_child_that_outlives_the_build_does_not_keep_it_running() {
        // The build ends at once (with or without output), but a background child keeps its output pipe open.
        for script in ["sleep 300 & echo built", "sleep 300 &"] {
            let job = start_steps_with_stall(
                vec![shell_step(script)],
                None,
                Some(Duration::ZERO),
                |_| {},
            );
            assert!(
                finished_within(&job, 20),
                "the build waited for the child holding its pipes: {script}"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn build_steps_run_with_an_english_message_locale() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let job = start_steps(
            vec![shell_step("echo $LC_MESSAGES/$LANGUAGE")],
            None,
            move |e| ev.lock().unwrap().push(e),
        );
        assert!(finished_within(&job, 20));
        let events = events.lock().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Status(s) if s == "C/en")),
            "{:?}",
            events.len()
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_line_reader_gets_exactly_one_empty_line_at_end_of_output() {
        let calls = Arc::new(Mutex::new(0usize));
        let c = calls.clone();
        let step = BuildStep::Run {
            program: "sh".into(),
            args: vec!["-c".into(), "echo a; echo; echo b".into()],
            dir: crate::tempdirs::system_temp_dir(),
            env: Vec::new(),
            read: Box::new(move |_, line| {
                if line.is_empty() {
                    *c.lock().unwrap() += 1;
                }
                LineKind::Skip
            }),
            on_line: None,
        };
        let job = start_steps(vec![step], None, |_| {});
        assert!(finished_within(&job, 20));
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[test]
    #[cfg(unix)]
    fn a_build_that_keeps_printing_is_not_stopped() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let job = start_steps_with_stall(
            vec![shell_step("for i in 1 2 3 4; do echo $i; sleep 1; done")],
            None,
            Some(Duration::from_secs(2)),
            move |e| ev.lock().unwrap().push(e),
        );
        assert!(finished_within(&job, 30));
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(BuildEvent::Finished { success: true, .. })
        ));
    }

    #[test]
    #[cfg(unix)]
    fn stop_ends_a_build_whose_child_is_still_running() {
        let job = start_steps_with_stall(
            vec![shell_step("sleep 300 & wait")],
            None,
            Some(Duration::ZERO),
            |_| {},
        );
        std::thread::sleep(Duration::from_millis(300));
        job.kill();
        assert!(finished_within(&job, 5), "Stop must end the build");
    }

    #[test]
    #[cfg(unix)]
    fn a_kill_after_the_build_finished_is_ignored() {
        let job =
            start_steps_with_stall(vec![shell_step("true")], None, Some(Duration::ZERO), |_| {});
        assert!(finished_within(&job, 5));
        assert_eq!(job.pid.load(Ordering::SeqCst), 0);
        assert!(job.tree.lock().unwrap().is_none());
        job.kill();
    }

    #[test]
    #[cfg(unix)]
    fn a_run_ends_even_when_its_child_holds_the_pipes_open() {
        let sh = Path::new("sh");
        let job = start_run_with_env(
            sh,
            &crate::tempdirs::system_temp_dir(),
            &["-c".into(), "sleep 300 &".into()],
            &[],
            |_| {},
        );
        assert!(finished_within(&job, 10));
    }

    /// A program that answers like cargo: it prints the file `out` beside it.
    #[cfg(unix)]
    fn fake_cargo(name: &str, out: &[u8]) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("kit_fake_cargo_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("out"), out).unwrap();
        let cargo = dir.join("cargo");
        std::fs::write(&cargo, "#!/bin/sh\ncat \"${0%/*}/out\"\n").unwrap();
        std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, cargo)
    }

    #[test]
    #[cfg(unix)]
    fn cargo_messages_after_an_undecodable_line_are_still_read() {
        let message = r#"{"reason":"compiler-message","package_id":"a 0.1.0 (path+file:///a)","manifest_path":"/a/Cargo.toml","target":{"kind":["bin"],"crate_types":["bin"],"name":"a","src_path":"/a/src/main.rs","edition":"2024","doctest":false,"test":true},"message":{"message":"cannot find value `x`","code":null,"level":"error","spans":[],"children":[],"rendered":"error"}}"#;
        let out = [
            b"\xff\xfe from a build script\n{\"reason\": broken\n",
            message.as_bytes(),
            b"\n",
        ]
        .concat();
        let (dir, cargo) = fake_cargo("undecodable", &out);
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let job = start_cargo_build(&cargo, &dir, "dev", move |e| ev.lock().unwrap().push(e));
        assert!(finished_within(&job, 20));
        let events = events.lock().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Message(m) if m.text == "cannot find value `x`")),
            "{events:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, BuildEvent::Status(s) if s.ends_with("from a build script"))),
            "{events:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_read_error_ends_the_messages() {
        struct Broken(Option<&'static [u8]>);
        impl Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let text = self.0.take().ok_or(std::io::ErrorKind::ConnectionReset)?;
                buf[..text.len()].copy_from_slice(text);
                Ok(text.len())
            }
        }
        let messages: Vec<Message> = cargo_messages(Broken(Some(b"one\n\xff\ntwo"))).collect();
        assert_eq!(
            messages,
            [
                Message::TextLine("one".into()),
                Message::TextLine("\u{FFFD}".into())
            ]
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_program_that_prints_no_newline_is_read_in_bounded_lines() {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let (l, total) = (lines.clone(), 8 << 20);
        let job = start_run(
            Path::new("sh"),
            &crate::tempdirs::system_temp_dir(),
            &[
                "-c".into(),
                format!("head -c {total} /dev/zero | tr '\\0' x; echo; echo after"),
            ],
            move |e| {
                if let RunEvent::Stdout(s) = e {
                    l.lock().unwrap().push(s);
                }
            },
        );
        assert!(finished_within(&job, 30));
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].len() < 2 << 20, "{} bytes kept", lines[0].len());
        assert!(lines[0].ends_with("bytes left out]"), "the cut is marked");
        assert_eq!(lines[1], "after");
    }
}
