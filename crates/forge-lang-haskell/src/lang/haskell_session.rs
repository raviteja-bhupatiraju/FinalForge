//! The GHCi session behind fast runs of CCL form programs (Bytecode and Interpreted modes, the Auto default in Debug):
//! one `cabal repl` per project, kept alive between runs and driven over its stdin.
//!
//! * F9 is a build step ([`steps`]) that starts the session when there is none (GHCi loads the program; GHC's
//!   errors go to Problems), else sends `:r` (only what changed is compiled again, about 0.1 s), and fails when
//!   GHCi says the load failed, so the old code never runs.  Then the IDE runs `main` in the session
//!   ([`start_run`]) in a bound thread (`Control.Concurrent.runInBoundThread`: CCL's message loop needs one).
//! * Every request ends with a marker printed on stdout and stderr ([`marker_line`]), so the IDE knows when GHCi
//!   is done with it; the run's marker carries `main`'s exit code.
//! * A new session is started when something `:r` does not cover changed ([`session_key`]): the cabal files,
//!   `cabal.project` (which names the CCL snapshot, so a new runtime too), or a library's sources (the repl
//!   compiles the other components of the package as dependencies).
//! * `:set +r`: the top level is fresh for every run, as in a native run (a `NOINLINE` global `IORef` does not keep
//!   its value from the run before).
//! * Stop, or F9 while the form is open, closes the program's windows through the window manager (`WM_CLOSE` on
//!   Windows; GHCi must never see its window destroyed under it) and keeps the session.  Where windows cannot be
//!   asked to close (Linux), and when a program does not go within a few seconds, the session ends (the next F9
//!   starts another).
//! * The session ends when the project closes ([`end_all`]) and with the IDE: it is a [`ProcessTree`], which the
//!   system ends with the IDE on Windows and the IDE's last act ends on Unix.  No `cabal`/`ghc` is left behind.
//!
//! The CCL library needs nothing special: on Windows GHCi loads `ccl.dll` from the snapshot's folder (the one the
//! native build links), on Linux the `ccl-ffi` package's shared library already holds the static `libccl.a`
//! (a second, dynamic copy would load CCL twice).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::designer::build::{BuildStep, Job, RunEvent};
use crate::workflow::process_tree::{self, ProcessTree};

/// What starts every marker.
const TAG: &str = "<<forge-ghci ";

/// How long a program gets to close its windows before its session is ended.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// How long a new request waits for the run before it (a program closing) to finish.
const BUSY_WAIT: Duration = Duration::from_secs(15);

// ---- the protocol --------------------------------------------------------------------------------------------

/// `cabal repl` of the executable `exe`, in bytecode, at the optimization level of a Debug build (so the package's
/// other components are the ones the native Debug build compiled), with GHCi's load reports (`Ok, ...`, `Failed, ...`).
pub fn repl_args(exe: &str) -> Vec<String> {
    [
        "repl",
        "-v1",
        &format!("exe:{exe}"),
        "-O0",
        "--repl-options=-ignore-dot-ghci",
        "--repl-options=-fbyte-code",
        "--repl-options=-v1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The lines that set a new session up: no prompt in the output, a fresh top level for every run, UTF-8 on the
/// standard handles (the program's output and the arguments are not in the system's code page), line buffering.
pub fn setup_lines() -> Vec<String> {
    [
        r#":set prompt """#,
        r#":set prompt-cont """#,
        ":set +r",
        "System.IO.hSetEncoding System.IO.stdout System.IO.utf8 >> System.IO.hSetEncoding System.IO.stderr System.IO.utf8 >> System.IO.hSetEncoding System.IO.stdin System.IO.utf8 >> System.IO.hSetBuffering System.IO.stdout System.IO.LineBuffering",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// `s` as a Haskell string literal (ASCII only: what is not printable is a numeric escape).
pub fn haskell_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            ' '..='~' => out.push(c),
            _ => out.push_str(&format!("\\{}\\&", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// The line that ends request `n`: its marker on stdout and on stderr.
pub fn marker_line(n: u64) -> String {
    let m = format!("\"\\n{TAG}{n}>>\"");
    format!("System.IO.putStrLn {m} >> System.IO.hPutStrLn System.IO.stderr {m}")
}

/// The line that runs `main` with `args` as request `n`: in a bound thread, its end (an exit code, an exception
/// shown) in the marker.
pub fn run_line(n: u64, args: &[String]) -> String {
    let list = args
        .iter()
        .map(|a| haskell_string(a))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "Control.Exception.try (System.Environment.withArgs [{list}] (Control.Concurrent.runInBoundThread Main.main)) >>= \\r -> \
         System.IO.hFlush System.IO.stdout >> \
         (let {{ (t, k) = either (\\e -> case Control.Exception.fromException e of \
         {{ Just System.Exit.ExitSuccess -> (\"\", \"0\"); Just (System.Exit.ExitFailure c) -> (\"\", show c); \
         Nothing -> (show (e :: Control.Exception.SomeException), \"1\") }}) (const (\"\", \"0\")) r; \
         m = \"\\n{TAG}{n} exit \" ++ k ++ \">>\" }} in \
         System.IO.hPutStr System.IO.stderr (if null t then \"\" else \"\\n\" ++ t) >> \
         System.IO.putStrLn m >> System.IO.hPutStrLn System.IO.stderr m)"
    )
}

/// The marker in `line`: its request number and, for a run, the exit code.
pub fn parse_marker(line: &str) -> Option<(u64, Option<i32>)> {
    let rest = &line[line.find(TAG)? + TAG.len()..];
    let body = &rest[..rest.find(">>")?];
    match body.split_once(" exit ") {
        Some((n, code)) => Some((n.parse().ok()?, Some(code.parse().ok()?))),
        None => Some((body.parse().ok()?, None)),
    }
}

/// Whether GHCi's answer to a load or `:r` says it failed (it then has unloaded what failed: nothing stale is left
/// to run, but the build fails).
pub fn load_failed(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let l = l.trim();
        l.starts_with("Failed,") || l.contains(": error:") || l.ends_with(": error")
    })
}

/// What a `:r` does not cover in the project `dir`: the cabal files, `cabal.project*` (it names the CCL snapshot) and
/// the Haskell sources outside the executable's own folders.  A session made under another key is ended.
pub fn session_key(dir: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let (mut exe_dirs, mut other_dirs) = (Vec::new(), Vec::new());
    for (pkg, p) in super::haskell::packages(dir) {
        for c in &p.components {
            let dirs: Vec<PathBuf> = if c.source_dirs.is_empty() {
                vec![pkg.clone()]
            } else {
                c.source_dirs.iter().map(|s| pkg.join(s)).collect()
            };
            if c.kind == super::haskell::ComponentKind::Executable {
                exe_dirs.extend(dirs);
            } else {
                other_dirs.extend(dirs);
            }
        }
    }
    let counts = |f: &Path| {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.ends_with(".cabal") || name.starts_with("cabal.project") {
            return true;
        }
        let haskell = matches!(
            f.extension().and_then(|e| e.to_str()),
            Some("hs" | "lhs" | "hsc" | "hs-boot")
        );
        haskell
            && (other_dirs.iter().any(|d| f.starts_with(d))
                || !exe_dirs.iter().any(|d| f.starts_with(d)))
    };
    let mut files = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (path, name) = (e.path(), e.file_name().to_string_lossy().to_string());
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !name.starts_with('.')
                        && !matches!(
                            name.as_str(),
                            "dist-newstyle" | "dist" | "bin" | "node_modules"
                        )
                    {
                        todo.push(path);
                    }
                }
                Ok(_) if counts(&path) => {
                    let m = e.metadata().ok();
                    let len = m.as_ref().map_or(0, |m| m.len());
                    let time = m
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |t| t.as_nanos());
                    files.push((path, len, time));
                }
                _ => {}
            }
        }
    }
    files.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    files.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The file a session build leaves as its program (F9 runs it in the session, see [`is_marker`]).
pub fn marker_path(dir: &Path, exe: &str) -> PathBuf {
    dir.join("bin").join(format!("{exe}.ghci-session"))
}

/// Whether `exe` is a session program ([`marker_path`]).
pub fn is_marker(exe: &Path) -> bool {
    exe.extension().is_some_and(|e| e == "ghci-session")
}

/// `root` and the processes it started, from `(pid, parent)` pairs.
pub fn descendants(root: u32, all: &[(u32, u32)]) -> Vec<u32> {
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for &(pid, ppid) in all {
            if ppid == parent && pid != parent && !tree.contains(&pid) {
                tree.push(pid);
            }
        }
        i += 1;
    }
    tree
}

// ---- the sessions ----------------------------------------------------------------------------------------------

/// A running `cabal repl`.
struct Session {
    key: String,
    stdin: ChildStdin,
    /// Its lines: (from stderr, the line), `None` when the stream ended.
    lines: Receiver<(bool, Option<String>)>,
    next: u64,
    _child: Child,
}

/// The session of one project: who may use it (`inner`), and how to end it from any thread.
#[derive(Default)]
struct Slot {
    inner: Mutex<Option<Session>>,
    tree: Mutex<Option<ProcessTree>>,
    pid: AtomicU32,
    /// `main` runs in it.
    running: AtomicBool,
}

static SESSIONS: LazyLock<Mutex<HashMap<PathBuf, Arc<Slot>>>> = LazyLock::new(Default::default);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn slot_key(dir: &Path) -> PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

fn slot(dir: &Path) -> Arc<Slot> {
    lock(&SESSIONS).entry(slot_key(dir)).or_default().clone()
}

/// Ends the session's processes (its readers then see the streams end).
fn kill(slot: &Slot) {
    if let Some(tree) = lock(&slot.tree).take() {
        #[cfg(windows)]
        if !tree.is_tree() {
            // The system refused a job object: the tree by its root's pid (still ours: its `Child` is not reaped).
            let mut c = std::process::Command::new("taskkill");
            c.args([
                "/T",
                "/F",
                "/PID",
                &slot.pid.load(Ordering::SeqCst).to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
            crate::workflow::hide_console(&mut c);
            let _ = c.status();
        }
        tree.kill();
    }
    slot.pid.store(0, Ordering::SeqCst);
}

/// Ends the session of the project in `dir`, if it has one.
pub fn end(dir: &Path) {
    let found = lock(&SESSIONS).remove(&slot_key(dir));
    if let Some(s) = found {
        kill(&s);
        // Waits for a run to notice (it holds the session), then drops the pipes.
        drop(lock(&s.inner).take());
    }
}

/// Ends every session (the project closed).
pub fn end_all() {
    let all: Vec<PathBuf> = lock(&SESSIONS).keys().cloned().collect();
    for d in all {
        end(&d);
    }
}

/// Whether the project in `dir` has a session running.
pub fn is_alive(dir: &Path) -> bool {
    lock(&SESSIONS)
        .get(&slot_key(dir))
        .is_some_and(|s| s.pid.load(Ordering::SeqCst) != 0)
}

impl Session {
    /// Starts `cabal repl` of `exe` in `dir` (with `env` added) and sends the set-up lines.
    fn start(
        dir: &Path,
        cabal: &Path,
        exe: &str,
        env: &[(String, String)],
        key: String,
        slot: &Slot,
    ) -> Result<Session, String> {
        let mut cmd = std::process::Command::new(cabal);
        // cabal finds the package only from its folder; set explicitly (not inherited from the IDE).
        cmd.args(repl_args(exe))
            .current_dir(dir)
            .envs(super::haskell::tool_env())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !cfg!(windows) {
            cmd.env("LC_MESSAGES", "C").env("LANGUAGE", "en");
        }
        cmd.envs(env.iter().map(|(k, v)| (k, v)));
        crate::workflow::hide_console(&mut cmd);
        process_tree::prepare(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", cabal.display()))?;
        *lock(&slot.tree) = Some(ProcessTree::attach(&child));
        slot.pid.store(child.id(), Ordering::SeqCst);
        let (tx, lines) = std::sync::mpsc::channel();
        let (out, err) = (child.stdout.take(), child.stderr.take());
        for (stream, is_err) in [
            (
                out.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
                false,
            ),
            (
                err.map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
                true,
            ),
        ] {
            let (Some(stream), tx) = (stream, tx.clone()) else {
                continue;
            };
            std::thread::spawn(move || {
                use std::io::BufRead;
                let mut r = std::io::BufReader::new(stream);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match r.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                            if tx.send((is_err, Some(line))).is_err() {
                                return;
                            }
                        }
                    }
                }
                let _ = tx.send((is_err, None));
            });
        }
        let stdin = child.stdin.take().ok_or("cabal repl has no stdin")?;
        let mut s = Session {
            key,
            stdin,
            lines,
            next: 0,
            _child: child,
        };
        for l in setup_lines() {
            s.send(&l)?;
        }
        Ok(s)
    }

    /// One line to GHCi: plain UTF-8, no byte-order mark.
    fn send(&mut self, line: &str) -> Result<(), String> {
        self.stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("The GHCi session ended ({e})"))
    }

    /// Ends the request in flight with a marker; its number.
    fn mark(&mut self) -> Result<u64, String> {
        self.next += 1;
        let n = self.next;
        self.send(&marker_line(n))?;
        Ok(n)
    }

    /// The lines of request `n` (to `each`) until its marker came on both streams: the run's exit code, if any.
    /// `Err` when the session ended or `stopped` turned true.
    fn collect(
        &self,
        n: u64,
        each: &mut dyn FnMut(bool, &str),
        stopped: &dyn Fn() -> bool,
    ) -> Result<Option<i32>, String> {
        // A marker starts with a line break (the program's last line may have none): the blank line it makes is held
        // back, and given on only when something other than the marker follows it.
        let (mut seen, mut code, mut blank) = ([false; 2], None, [false; 2]);
        while !(seen[0] && seen[1]) {
            match self.lines.recv_timeout(Duration::from_millis(100)) {
                Ok((is_err, Some(line))) => {
                    let s = usize::from(is_err);
                    match parse_marker(&line) {
                        Some((m, c)) if m == n => {
                            seen[s] = true;
                            code = c.or(code);
                            blank[s] = false;
                        }
                        Some(_) => blank[s] = false,
                        None if line.trim().is_empty() => {
                            if std::mem::replace(&mut blank[s], true) {
                                each(is_err, "");
                            }
                        }
                        None => {
                            if std::mem::take(&mut blank[s]) {
                                each(is_err, "");
                            }
                            each(is_err, &line);
                        }
                    }
                }
                Ok((_, None)) | Err(RecvTimeoutError::Disconnected) => {
                    return Err("The GHCi session ended (cabal repl stopped).".into());
                }
                Err(RecvTimeoutError::Timeout) => {
                    if stopped() {
                        return Err("Stopped.".into());
                    }
                }
            }
        }
        Ok(code)
    }
}

/// The session's lock, waiting for a run that is closing; a session that does not let go in time is ended.
fn acquire<'a>(slot: &'a Slot, stopped: &dyn Fn() -> bool) -> MutexGuard<'a, Option<Session>> {
    let deadline = Instant::now() + BUSY_WAIT;
    loop {
        if let Ok(g) = slot.inner.try_lock() {
            return g;
        }
        if Instant::now() >= deadline || stopped() {
            kill(slot);
            return lock(&slot.inner);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Brings the session of the project in `dir` (executable `exe`) up to date: started (and the program loaded) when
/// there is none or its key changed, else `:r`.  GHCi's lines go to `sink`; `Err` when the load failed or the session
/// could not be had.
pub fn reload(
    dir: &Path,
    cabal: &Path,
    exe: &str,
    env: &[(String, String)],
    sink: &mut dyn FnMut(&str),
    stopped: &dyn Fn() -> bool,
) -> Result<(), String> {
    let slot = slot(dir);
    let mut guard = acquire(&slot, stopped);
    if stopped() {
        return Err("Stopped.".into());
    }
    let key = session_key(dir);
    if guard.as_ref().is_some_and(|s| s.key != key) || slot.pid.load(Ordering::SeqCst) == 0 {
        kill(&slot);
        *guard = None;
    }
    let fresh = guard.is_none();
    if fresh {
        sink("Starting GHCi for the program (cabal repl); later runs reload only what changed");
        match Session::start(dir, cabal, exe, env, key, &slot) {
            Ok(session) => *guard = Some(session),
            Err(e) => {
                kill(&slot);
                return Err(e);
            }
        }
    }
    let session = guard.as_mut().ok_or("no session")?;
    // Outer `Err`: the session is lost (it ended, or the build was stopped while GHCi worked); inner: the load failed.
    let result = (|| -> Result<Result<(), String>, String> {
        if !fresh {
            session.send(":r")?;
        }
        let n = session.mark()?;
        let mut lines = Vec::new();
        session.collect(
            n,
            &mut |_, l| {
                sink(l);
                lines.push(l.to_string());
            },
            stopped,
        )?;
        Ok(if load_failed(&lines) {
            Err("GHCi could not load the program: nothing runs until it compiles.".to_string())
        } else {
            Ok(())
        })
    })();
    match result {
        Ok(loaded) => loaded,
        Err(e) => {
            kill(&slot);
            *guard = None;
            Err(e)
        }
    }
}

/// Runs `main` of the project in `dir` in its session with `args`: its output and its end go to `on_event`.  The job
/// stops it by closing its windows ([`close_program`]).
pub fn start_run(
    dir: &Path,
    args: &[String],
    on_event: impl Fn(RunEvent) + Send + Sync + 'static,
) -> Job {
    let job = Job::external();
    let slot = slot(dir);
    // Running from now on (before the thread has the session), so a Stop that comes first still finds it.
    slot.running.store(true, Ordering::SeqCst);
    let s = slot.clone();
    job.on_kill(move || close_program(&s));
    let (args, j) = (args.to_vec(), job.clone());
    std::thread::spawn(move || {
        let mut guard = lock(&slot.inner);
        let code = match guard.as_mut() {
            None => {
                on_event(RunEvent::Stderr(
                    "The GHCi session has ended: F9 starts it again.".into(),
                ));
                None
            }
            Some(session) => {
                session.next += 1;
                let n = session.next;
                let result = session.send(&run_line(n, &args)).and_then(|_| {
                    session.collect(
                        n,
                        &mut |is_err, l| {
                            on_event(if is_err {
                                RunEvent::Stderr(l.to_string())
                            } else {
                                RunEvent::Stdout(l.to_string())
                            })
                        },
                        &|| false,
                    )
                });
                match result {
                    Ok(code) => code,
                    Err(_) => {
                        // The session ended under the program (stopped, or it crashed): the next F9 starts another.
                        kill(&slot);
                        *guard = None;
                        None
                    }
                }
            }
        };
        slot.running.store(false, Ordering::SeqCst);
        drop(guard);
        j.end();
        on_event(RunEvent::Exited(code));
    });
    job
}

/// Stops the program running in `slot`'s session: its windows are asked to close (the session stays); when they
/// cannot be, or the program is still there after [`CLOSE_GRACE`], the session ends.
fn close_program(slot: &Slot) {
    let pid = slot.pid.load(Ordering::SeqCst);
    if pid == 0 || !slot.running.load(Ordering::SeqCst) {
        return;
    }
    if !close_windows(pid) {
        kill(slot);
        return;
    }
    let deadline = Instant::now() + CLOSE_GRACE;
    while slot.running.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if slot.running.load(Ordering::SeqCst) {
        kill(slot);
    }
}

/// Asks the top-level windows of the process `root` and those it started to close (`WM_CLOSE`, what the window's
/// close box does); whether it could.
#[cfg(windows)]
fn close_windows(root: u32) -> bool {
    let tree = descendants(root, &win::processes());
    win::close_windows_of(&tree);
    true
}

/// Not on this system: the caller ends the session.
#[cfg(not(windows))]
fn close_windows(_root: u32) -> bool {
    false
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snap: Handle, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(snap: Handle, entry: *mut ProcessEntry) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(each: unsafe extern "system" fn(Handle, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(h: Handle, pid: *mut u32) -> u32;
        fn IsWindowVisible(h: Handle) -> i32;
        fn GetWindow(h: Handle, cmd: u32) -> Handle;
        fn PostMessageW(h: Handle, msg: u32, w: usize, l: isize) -> i32;
    }

    const SNAP_PROCESS: u32 = 2;
    const GW_OWNER: u32 = 4;
    const WM_CLOSE: u32 = 0x0010;

    /// Every process as (pid, parent).
    pub fn processes() -> Vec<(u32, u32)> {
        let mut all = Vec::new();
        // SAFETY: a snapshot handle checked before use and closed after; the entry's size is set as the API asks.
        unsafe {
            let snap = CreateToolhelp32Snapshot(SNAP_PROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return all;
            }
            let mut e: ProcessEntry = std::mem::zeroed();
            e.size = std::mem::size_of::<ProcessEntry>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                all.push((e.pid, e.parent));
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        all
    }

    struct Search<'a> {
        pids: &'a [u32],
    }

    unsafe extern "system" fn each(h: Handle, param: isize) -> i32 {
        // SAFETY: `param` is the `Search` `close_windows_of` passes, alive for the whole enumeration.
        let s = unsafe { &*(param as *const Search) };
        let mut pid = 0u32;
        // SAFETY: `h` is a window the system is enumerating.
        unsafe {
            GetWindowThreadProcessId(h, &mut pid);
            if s.pids.contains(&pid) && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null()
            {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
        }
        1
    }

    /// Posts `WM_CLOSE` to the visible, unowned top-level windows of `pids`.
    pub fn close_windows_of(pids: &[u32]) {
        let s = Search { pids };
        // SAFETY: the callback only reads `s`, which outlives the call.
        unsafe {
            EnumWindows(each, &s as *const Search as isize);
        }
    }
}

// ---- the build -------------------------------------------------------------------------------------------------

/// The steps of F9 for the CCL form program in `dir` in a session mode, and the program they leave (a marker the IDE
/// runs in the session): the reload, then the marker.  `None` when the project has no executable.
pub fn steps(
    dir: &Path,
    cabal: &Path,
    env: Vec<(String, String)>,
) -> Option<(Vec<BuildStep>, PathBuf)> {
    let (_, exe) = super::haskell::main_executable(dir)?;
    let marker = marker_path(dir, &exe);
    let (project, cabal, name) = (dir.to_path_buf(), cabal.to_path_buf(), exe.clone());
    let reload_step = BuildStep::Feed {
        status: format!("Loading {exe} into GHCi (bytecode; a session kept between runs)"),
        dir: dir.to_path_buf(),
        read: super::haskell::ghc_reader(dir),
        work: Box::new(move |sink, stopped| reload(&project, &cabal, &name, &env, sink, stopped)),
    };
    let path = marker.clone();
    let write = BuildStep::Work {
        status: String::new(),
        work: Box::new(move || {
            super::launcher::write(
                &path,
                "Final Forge runs this program in its GHCi session (the Bytecode run mode): F9 starts it there.\n",
            )
        }),
    };
    Some((vec![reload_step, write], marker))
}

#[cfg(test)]
#[path = "haskell_session_tests.rs"]
mod tests;
