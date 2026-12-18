//! `Process` (LCL `TProcess` / `TAsyncProcess`, `TJvCreateProcess`): runs
//! a program, with its output arriving as `OnReadData` on the UI thread
//! and `OnTerminate` when it ends.  Needs the `process` feature.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::strings::Strings;
use crate::types::*;

crate::ccl_enum! {
    /// `Options`.
    pub enum ProcessOption {
        /// Capture the output (`OnReadData`, `Output`) and allow `write_input`.
        UsePipes => "poUsePipes",
        /// The error output arrives as ordinary output.
        StderrToOutPut => "poStderrToOutPut",
        /// No console window (Windows).
        NoConsole => "poNoConsole",
        /// `execute` waits until the program ends.
        WaitOnExit => "poWaitOnExit",
        /// Destroying the component ends the program (CTRLS-24; Lazarus' `TProcess` does not).
        KillOnDestroy => "poKillOnDestroy",
    }
}
pub type ProcessOptions = EnumSet<ProcessOption>;

/// `OnReadData`: a piece of output (`stderr`: from the error output).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessDataArgs {
    pub data: String,
    pub stderr: bool,
}

/// `Process`.
pub struct Process {
    pub(crate) base: ComponentBase,
    /// `Executable`: the program.
    pub executable: String,
    /// `Parameters`: one argument per line.
    pub parameters: Strings,
    /// `CurrentDirectory` (empty: the program's own).
    pub current_directory: String,
    /// `Environment`: `NAME=value` lines added to the inherited ones.
    pub environment: Strings,
    pub options: ProcessOptions,
    /// `Output` / `Stderr`: everything read so far.
    pub output: String,
    pub stderr: String,
    /// `MaxOutput`: how many bytes of `Output` and of `Stderr` are kept (the oldest text goes
    /// first; 0 keeps everything).  `OnReadData` still gets every piece.
    pub max_output: i32,
    child: Option<Arc<Mutex<Child>>>,
    /// Set when the component is destroyed: the watcher then ends without `OnTerminate`.
    abandoned: Arc<AtomicBool>,
    stdin: Option<ChildStdin>,
    exit_code: Option<i32>,
    pid: u32,
    pub on_read_data: Event<ProcessDataArgs>,
    pub on_terminate: Event<()>,
}

impl std::fmt::Debug for Process {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Process({:?}, running={})",
            self.executable,
            self.child.is_some()
        )
    }
}

impl Default for Process {
    fn default() -> Self {
        Process {
            base: ComponentBase::default(),
            executable: String::new(),
            parameters: Strings::new(),
            current_directory: String::new(),
            environment: Strings::new(),
            options: ProcessOptions::of(&[ProcessOption::UsePipes, ProcessOption::KillOnDestroy]),
            output: String::new(),
            stderr: String::new(),
            max_output: 1 << 20,
            child: None,
            abandoned: Arc::new(AtomicBool::new(false)),
            stdin: None,
            exit_code: None,
            pid: 0,
            on_read_data: Event::new(),
            on_terminate: Event::new(),
        }
    }
}

/// Sends what `r` produces to the UI thread as `OnReadData`.
fn pump(
    mut r: impl Read + Send + 'static,
    sender: crate::app::AppSender,
    me: crate::component::ComponentId,
    stderr: bool,
    queued: Arc<AtomicUsize>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let n = match r.read(&mut buf) {
                Ok(0) | Err(_) => 0,
                Ok(n) => n,
            };
            if n == 0 && pending.is_empty() {
                break;
            }
            pending.extend_from_slice(&buf[..n]);
            // Whole UTF-8 characters only (the rest waits for more).
            let cut = match std::str::from_utf8(&pending) {
                Ok(_) => pending.len(),
                Err(e) if n > 0 && e.error_len().is_none() => e.valid_up_to(),
                Err(_) => pending.len(),
            };
            let chunk: Vec<u8> = pending.drain(..cut).collect();
            if !chunk.is_empty() {
                let data = String::from_utf8_lossy(&chunk).into_owned();
                // Back-pressure: a program that writes faster than the UI thread reads waits.
                while queued.load(Ordering::Acquire) > 64 {
                    std::thread::sleep(Duration::from_millis(1));
                }
                queued.fetch_add(1, Ordering::AcqRel);
                let q = queued.clone();
                sender.queue(move |app| {
                    q.fetch_sub(1, Ordering::AcqRel);
                    app.with_taken_as::<Process, _>(me, |app, p| p.data(app, data, stderr));
                });
            }
            if n == 0 {
                break;
            }
        }
    })
}

impl Process {
    /// `Running`.
    pub fn running(&self) -> bool {
        self.child.is_some()
    }
    /// `ExitCode` (`ExitStatus`): after the program ended.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }
    /// `ProcessID`.
    pub fn process_id(&self) -> u32 {
        self.pid
    }

    /// Drops the oldest text beyond `max` bytes (at a character boundary).
    fn cap(text: &mut String, max: i32) {
        let max = max.max(0) as usize;
        if max == 0 || text.len() <= max {
            return;
        }
        let cut = (text.len() - max..)
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(text.len());
        text.drain(..cut);
    }

    fn data(&mut self, app: &mut App, data: String, stderr: bool) {
        if stderr {
            self.stderr.push_str(&data);
            Self::cap(&mut self.stderr, self.max_output);
        } else {
            self.output.push_str(&data);
            Self::cap(&mut self.output, self.max_output);
        }
        let mut a = ProcessDataArgs { data, stderr };
        crate::fire!(self.on_read_data, app, self, &mut a);
    }

    fn ended(&mut self, app: &mut App, code: Option<i32>) {
        self.child = None;
        self.stdin = None;
        self.exit_code = code;
        crate::fire!(self.on_terminate, app, self, &mut ());
    }

    /// `Execute`: starts the program.  With `poWaitOnExit` it returns when
    /// the program has ended (its output and `OnTerminate` delivered).
    pub fn execute(&mut self, app: &mut App) -> std::io::Result<()> {
        if self.child.is_some() {
            return Err(std::io::Error::other("the process is running"));
        }
        let mut cmd = Command::new(&self.executable);
        cmd.args(self.parameters.iter());
        if !self.current_directory.is_empty() {
            cmd.current_dir(&self.current_directory);
        }
        for line in self.environment.iter() {
            if let Some((k, v)) = line.split_once('=') {
                cmd.env(k, v);
            }
        }
        let pipes = self.options.contains(ProcessOption::UsePipes);
        if pipes {
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        }
        #[cfg(windows)]
        if self.options.contains(ProcessOption::NoConsole) {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn()?;
        self.output.clear();
        self.stderr.clear();
        self.exit_code = None;
        self.pid = child.id();
        if self.options.contains(ProcessOption::WaitOnExit) {
            // Read everything here, then report in order.
            let merge = self.options.contains(ProcessOption::StderrToOutPut);
            self.stdin = None;
            drop(child.stdin.take());
            let collect = |r: Option<Box<dyn Read + Send>>| {
                std::thread::spawn(move || {
                    let mut v = Vec::new();
                    if let Some(mut r) = r {
                        let _ = r.read_to_end(&mut v);
                    }
                    String::from_utf8_lossy(&v).into_owned()
                })
            };
            let out = collect(
                child
                    .stdout
                    .take()
                    .map(|r| Box::new(r) as Box<dyn Read + Send>),
            );
            let err = collect(
                child
                    .stderr
                    .take()
                    .map(|r| Box::new(r) as Box<dyn Read + Send>),
            );
            let code = child.wait()?.code();
            let (out, err) = (
                out.join().unwrap_or_default(),
                err.join().unwrap_or_default(),
            );
            if !out.is_empty() {
                self.data(app, out, false);
            }
            if !err.is_empty() {
                self.data(app, err, !merge);
            }
            self.ended(app, code);
            return Ok(());
        }
        let me = self.base.id();
        let sender = app.sender();
        let mut readers = Vec::new();
        let queued = Arc::new(AtomicUsize::new(0));
        self.abandoned = Arc::new(AtomicBool::new(false));
        let abandoned = self.abandoned.clone();
        if pipes {
            self.stdin = child.stdin.take();
            let merge = self.options.contains(ProcessOption::StderrToOutPut);
            if let Some(out) = child.stdout.take() {
                readers.push(pump(out, sender.clone(), me, false, queued.clone()));
            }
            if let Some(err) = child.stderr.take() {
                readers.push(pump(err, sender.clone(), me, !merge, queued.clone()));
            }
        }
        let child = Arc::new(Mutex::new(child));
        self.child = Some(child.clone());
        // The watcher: OnTerminate after the last output.
        std::thread::spawn(move || {
            let code = loop {
                let status = child
                    .lock()
                    .ok()
                    .and_then(|mut c| c.try_wait().ok())
                    .flatten();
                if let Some(s) = status {
                    break s.code();
                }
                // The component is gone: nobody is told (and nobody polls on).
                if abandoned.load(Ordering::Acquire) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            for r in readers {
                let _ = r.join();
            }
            sender.queue(move |app| {
                app.with_taken_as::<Process, _>(me, |app, p| p.ended(app, code));
            });
        });
        Ok(())
    }

    /// `Input.Write`: sends `text` to the program (`poUsePipes`).
    pub fn write_input(&mut self, text: &str) -> std::io::Result<()> {
        match self.stdin.as_mut() {
            Some(i) => i.write_all(text.as_bytes()),
            None => Err(std::io::Error::other("no input pipe")),
        }
    }
    /// `CloseInput`: the program sees the end of its input.
    pub fn close_input(&mut self) {
        self.stdin = None;
    }
    /// `Terminate`: ends the program.
    pub fn terminate(&mut self) -> bool {
        self.child
            .as_ref()
            .and_then(|c| c.lock().ok().map(|mut c| c.kill().is_ok()))
            .unwrap_or(false)
    }
}

crate::impl_component!(Process, class = "Process", base = base);

impl Component for Process {
    fn before_destruction(&mut self, _app: &mut App) {
        self.stdin = None;
        if self.options.contains(ProcessOption::KillOnDestroy) && self.child.is_some() {
            self.terminate();
        }
        self.abandoned.store(true, Ordering::Release);
    }
}

crate::published! {
    impl Process {
        @base base;
        #[meta(editor = "exe")] Executable: Str { get(s) s.executable.clone(); set(s, v) s.executable = v; }
        Parameters: Strings { get(s) s.parameters.to_vec(); set(s, v) s.parameters.set_from_vec(v); }
        #[meta(editor = "folder")] CurrentDirectory: Str { get(s) s.current_directory.clone(); set(s, v) s.current_directory = v; }
        Environment: Strings { get(s) s.environment.to_vec(); set(s, v) s.environment.set_from_vec(v); }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        MaxOutput: Int { get(s) s.max_output; set(s, v) s.max_output = v; }
        OnReadData: Event (on_read_data);
        OnTerminate: Event (on_terminate);
    }
}
