//! Pseudo terminals: ConPTY (`CreatePseudoConsole`, Windows 10 1809 and
//! later) on Windows, a Unix 98 pty (`posix_openpt`) elsewhere.  A
//! [`Pty`] runs one program; its output is read on a thread of its own and
//! handed to a callback, with the exit code at the end; when the owner does
//! not keep up, the thread waits, and so does the program.  What is typed goes
//! through a queue to a writer thread, so a big paste into a program that
//! reads slowly never holds the caller (the UI) up.  On Windows the program
//! runs in a job object: ending the terminal ends all it started.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// What to run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PtyCommand {
    pub program: String,
    pub args: Vec<String>,
    /// The working directory (`None`: the current one).
    pub cwd: Option<PathBuf>,
    /// Variables set (over the inherited environment).
    pub env: Vec<(String, String)>,
}

impl PtyCommand {
    pub fn new(program: impl Into<String>) -> Self {
        PtyCommand {
            program: program.into(),
            ..Default::default()
        }
    }
    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }
    pub fn args<I: IntoIterator<Item = S>, S: Into<String>>(mut self, a: I) -> Self {
        self.args.extend(a.into_iter().map(Into::into));
        self
    }
    pub fn cwd(mut self, d: impl Into<PathBuf>) -> Self {
        self.cwd = Some(d.into());
        self
    }
    pub fn env(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        let k = k.into();
        self.env.retain(|(x, _)| !x.eq_ignore_ascii_case(&k));
        self.env.push((k, v.into()));
        self
    }

    /// The environment the program gets: the inherited one, `TERM` and
    /// `COLORTERM` set for a 256-color/truecolour xterm, then `env`.
    pub fn environment(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        let mut set = |k: &str, v: &str| {
            out.retain(|(x, _)| !x.eq_ignore_ascii_case(k));
            out.push((k.to_string(), v.to_string()));
        };
        set("TERM", "xterm-256color");
        set("COLORTERM", "truecolor");
        for (k, v) in &self.env {
            set(k, v);
        }
        out
    }
}

/// Output not taken yet at which the reader thread waits.
const HIGH_WATER: usize = 1 << 20;
/// The most the reader thread reads at once.
const CHUNK: usize = 16 * 1024;

/// What the reader thread reports.
#[derive(Debug, Default)]
struct PtyOutput {
    /// Output not taken yet, in pieces of up to [`CHUNK`] bytes.
    data: VecDeque<Vec<u8>>,
    /// The bytes in `data`.
    len: usize,
    /// The bytes read so far.
    read: u64,
    /// The reader waits for room.
    waiting: bool,
    /// The owner ended the program: the reader waits no more.
    closed: bool,
    /// The program ended (its exit code; -1 when unknown).
    exited: Option<i32>,
}

/// Shared between the reader thread and the owner.
#[derive(Debug, Default)]
struct Output {
    state: Mutex<PtyOutput>,
    /// Output was taken, or the owner closed.
    room: Condvar,
}

type SharedOutput = Arc<Output>;

impl Output {
    fn lock(&self) -> MutexGuard<'_, PtyOutput> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds what the reader read, waiting while there is too much.
    fn push(&self, data: &[u8]) {
        let mut o = self.lock();
        while o.len >= HIGH_WATER && !o.closed {
            o.waiting = true;
            o = self.room.wait(o).unwrap_or_else(|e| e.into_inner());
        }
        o.waiting = false;
        o.read += data.len() as u64;
        // Closed and full: nobody reads what a program left behind writes.
        if o.len >= HIGH_WATER {
            return;
        }
        o.len += data.len();
        match o.data.back_mut() {
            Some(last) if last.len() + data.len() <= CHUNK => last.extend_from_slice(data),
            _ => o.data.push_back(data.to_vec()),
        }
    }

    fn take(&self) -> (Vec<u8>, Option<i32>) {
        let mut o = self.lock();
        let data = o.data.pop_front().unwrap_or_default();
        o.len -= data.len();
        self.room.notify_one();
        let exited = o.exited.filter(|_| o.data.is_empty());
        (data, exited)
    }

    fn close(&self) {
        self.lock().closed = true;
        self.room.notify_one();
    }

    fn exited(&self) -> bool {
        self.lock().exited.is_some()
    }

    fn set_exited(&self, code: i32) {
        self.lock().exited.get_or_insert(code);
    }

    /// Returns once the reader passed on what the ended program had written:
    /// it read nothing for `quiet`, or (something else still writes to the
    /// terminal) more than the system buffers, or went on for ten times that
    /// long without having to wait.
    fn settle(&self, quiet: Duration) {
        const BUFFERED: u64 = 256 * 1024;
        let start = self.lock().read;
        let mut before = start;
        let mut rounds = 0;
        loop {
            std::thread::sleep(quiet);
            let o = self.lock();
            rounds += usize::from(!o.waiting);
            let quiet = !o.waiting && o.read == before;
            if o.closed || quiet || rounds == 10 || o.read - start > BUFFERED {
                return;
            }
            before = o.read;
        }
    }
}

/// A running program on a pseudo terminal.
pub struct Pty {
    imp: imp::PtyImpl,
    output: SharedOutput,
    /// To the writer thread (dropped last: the thread then ends).
    input: Sender<Vec<u8>>,
}

impl std::fmt::Debug for Pty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pty").field("pid", &self.pid()).finish()
    }
}

impl Pty {
    /// Starts `cmd` on a `cols` x `rows` terminal.  `notify` is called (on
    /// the reader thread) whenever output or the exit arrives; take it
    /// with [`Pty::take_output`].
    pub fn spawn(
        cmd: &PtyCommand,
        cols: u16,
        rows: u16,
        notify: Box<dyn Fn() + Send + Sync>,
    ) -> io::Result<Pty> {
        let output: SharedOutput = Arc::default();
        let mut imp = imp::PtyImpl::spawn(
            cmd,
            cols.max(2),
            rows.max(1),
            output.clone(),
            Arc::from(notify),
        )?;
        let input = match imp.take_writer().map(spawn_writer) {
            Some(Ok(tx)) => tx,
            Some(Err(e)) => {
                imp.kill();
                return Err(e);
            }
            None => {
                imp.kill();
                return Err(io::Error::other("the terminal's input could not be opened"));
            }
        };
        Ok(Pty { imp, output, input })
    }

    /// The next piece of the output (empty: none now; at most 16 KB, so the
    /// caller can stop between two), and the exit code once the program
    /// ended and all its output was taken.
    pub fn take_output(&self) -> (Vec<u8>, Option<i32>) {
        self.output.take()
    }

    /// The bytes of output read and not taken yet.
    pub fn pending(&self) -> usize {
        self.output.lock().len
    }

    /// Types `data` (keys, pasted text): queued for the writer thread, in
    /// order, without waiting for the program to read it.
    pub fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        self.input.send(data.to_vec()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the terminal's program no longer reads input",
            )
        })
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.imp.resize(cols.max(2), rows.max(1));
    }

    /// Ends the program.
    pub fn kill(&mut self) {
        // First: ending a ConPTY waits for its output to be read.
        self.output.close();
        self.imp.kill();
    }

    pub fn pid(&self) -> u32 {
        self.imp.pid()
    }

    /// Whether the program still runs.
    pub fn is_running(&self) -> bool {
        !self.output.exited()
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The writer thread: writes what arrives on the queue to `pipe` until the
/// queue closes (the [`Pty`] went) or the pipe does (the program ended).
fn spawn_writer(mut pipe: std::fs::File) -> io::Result<Sender<Vec<u8>>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::Builder::new()
        .name("pty-write".into())
        .spawn(move || {
            for chunk in rx {
                if pipe.write_all(&chunk).and_then(|()| pipe.flush()).is_err() {
                    break;
                }
            }
        })?;
    Ok(tx)
}

// ---- Windows: ConPTY ---------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use std::sync::{Arc, Mutex};

    use super::{CHUNK, PtyCommand, SharedOutput};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Coord {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_count_chars: u32,
        y_count_chars: u32,
        fill_attribute: u32,
        flags: u32,
        show_window: u16,
        reserved2_len: u16,
        reserved2: *mut u8,
        std_input: Handle,
        std_output: Handle,
        std_error: Handle,
    }

    #[repr(C)]
    struct StartupInfoExW {
        info: StartupInfoW,
        attributes: *mut c_void,
    }

    #[repr(C)]
    struct ProcessInformation {
        process: Handle,
        thread: Handle,
        pid: u32,
        tid: u32,
    }

    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` (only the flags are set).
    #[repr(C)]
    #[derive(Default)]
    struct JobLimits {
        per_process_user_time: i64,
        per_job_user_time: i64,
        flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
    const INFINITE: u32 = 0xFFFF_FFFF;
    const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreatePseudoConsole(
            size: Coord,
            input: Handle,
            output: Handle,
            flags: u32,
            pc: *mut Handle,
        ) -> i32;
        fn ResizePseudoConsole(pc: Handle, size: Coord) -> i32;
        fn ClosePseudoConsole(pc: Handle);
        fn CreatePipe(
            read: *mut Handle,
            write: *mut Handle,
            attrs: *const c_void,
            size: u32,
        ) -> i32;
        fn InitializeProcThreadAttributeList(
            list: *mut c_void,
            count: u32,
            flags: u32,
            size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            list: *mut c_void,
            flags: u32,
            attr: usize,
            value: *const c_void,
            size: usize,
            prev: *mut c_void,
            ret: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(list: *mut c_void);
        fn CreateProcessW(
            app: *const u16,
            cmd: *mut u16,
            pattrs: *const c_void,
            tattrs: *const c_void,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            cwd: *const u16,
            si: *const StartupInfoExW,
            pi: *mut ProcessInformation,
        ) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
        fn ResumeThread(h: Handle) -> u32;
        fn CreateJobObjectW(attrs: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
    }

    /// A job object that ends its processes when it closes: the program
    /// and all it starts, so closing the terminal ends them.  `None` when
    /// the system refuses one.
    fn new_job() -> Option<SendHandle> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut limits = JobLimits::default();
            limits.flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &limits as *const JobLimits as *const c_void,
                std::mem::size_of::<JobLimits>() as u32,
            ) == 0
            {
                CloseHandle(job);
                return None;
            }
            Some(SendHandle(job))
        }
    }

    /// A handle that may cross threads (the kernel objects are).
    #[derive(Clone, Copy)]
    struct SendHandle(Handle);
    unsafe impl Send for SendHandle {}
    unsafe impl Sync for SendHandle {}

    /// The pseudo console, closed once (by the waiter or the owner).
    struct Console(Mutex<Option<SendHandle>>);

    impl Console {
        fn close(&self) {
            let h = self.0.lock().ok().and_then(|mut g| g.take());
            if let Some(h) = h {
                // Closing ends the output pipe (the reader sees its end).
                unsafe { ClosePseudoConsole(h.0) };
            }
        }
    }

    impl Drop for Console {
        fn drop(&mut self) {
            self.close();
        }
    }

    /// Ends a started program whose reader or waiter thread could not be
    /// started (nothing else would ever close its handle or console).
    fn abandon(process: &Mutex<Option<SendHandle>>, console: &Console) {
        if let Some(h) = process.lock().ok().and_then(|mut g| g.take()) {
            unsafe {
                TerminateProcess(h.0, 1);
                CloseHandle(h.0);
            }
        }
        console.close();
    }

    pub struct PtyImpl {
        console: Arc<Console>,
        input: Option<File>,
        /// The process handle; the waiter closes it when the program ends.
        process: Arc<Mutex<Option<SendHandle>>>,
        /// The job of the program and what it starts (closed on drop).
        job: Option<SendHandle>,
        pid: u32,
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// An argument quoted the way `CommandLineToArgvW` and the C runtime
    /// read it.
    pub(crate) fn quote_arg(a: &str) -> String {
        if !a.is_empty() && !a.contains([' ', '\t', '"', '\n']) {
            return a.to_string();
        }
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in a.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.push_str(&"\\".repeat(slashes * 2 + 1));
                    out.push('"');
                    slashes = 0;
                }
                c => {
                    out.push_str(&"\\".repeat(slashes));
                    slashes = 0;
                    out.push(c);
                }
            }
        }
        out.push_str(&"\\".repeat(slashes * 2));
        out.push('"');
        out
    }

    fn env_block(vars: &[(String, String)]) -> Vec<u16> {
        let mut v: Vec<&(String, String)> = vars.iter().collect();
        // The block is sorted case-insensitively.
        v.sort_by_key(|(k, _)| k.to_uppercase());
        let mut out = Vec::new();
        for (k, val) in v {
            out.extend(format!("{k}={val}").encode_utf16());
            out.push(0);
        }
        out.push(0);
        out
    }

    fn last_error(what: &str) -> io::Error {
        let e = io::Error::last_os_error();
        io::Error::new(e.kind(), format!("{what}: {e}"))
    }

    impl PtyImpl {
        pub fn spawn(
            cmd: &PtyCommand,
            cols: u16,
            rows: u16,
            output: SharedOutput,
            notify: Arc<dyn Fn() + Send + Sync>,
        ) -> io::Result<PtyImpl> {
            unsafe {
                let (mut in_read, mut in_write, mut out_read, mut out_write): (
                    Handle,
                    Handle,
                    Handle,
                    Handle,
                ) = (
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                if CreatePipe(&mut in_read, &mut in_write, std::ptr::null(), 0) == 0 {
                    return Err(last_error("CreatePipe"));
                }
                if CreatePipe(&mut out_read, &mut out_write, std::ptr::null(), 0) == 0 {
                    CloseHandle(in_read);
                    CloseHandle(in_write);
                    return Err(last_error("CreatePipe"));
                }
                let mut pc: Handle = std::ptr::null_mut();
                let hr = CreatePseudoConsole(
                    Coord {
                        x: cols as i16,
                        y: rows as i16,
                    },
                    in_read,
                    out_write,
                    0,
                    &mut pc,
                );
                // The console has its own copies now.
                CloseHandle(in_read);
                CloseHandle(out_write);
                if hr < 0 {
                    CloseHandle(in_write);
                    CloseHandle(out_read);
                    return Err(io::Error::other(format!(
                        "CreatePseudoConsole failed (0x{hr:08X}); the terminal needs Windows 10 1809 or later"
                    )));
                }
                let console = Arc::new(Console(Mutex::new(Some(SendHandle(pc)))));
                let input = File::from_raw_handle(in_write);
                let reader = File::from_raw_handle(out_read);

                let mut size = 0usize;
                InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
                let mut list = vec![0u8; size.max(64)];
                let lp = list.as_mut_ptr() as *mut c_void;
                if InitializeProcThreadAttributeList(lp, 1, 0, &mut size) == 0 {
                    console.close();
                    return Err(last_error("InitializeProcThreadAttributeList"));
                }
                if UpdateProcThreadAttribute(
                    lp,
                    0,
                    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                    pc,
                    std::mem::size_of::<Handle>(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) == 0
                {
                    DeleteProcThreadAttributeList(lp);
                    console.close();
                    return Err(last_error("UpdateProcThreadAttribute"));
                }
                let mut si: StartupInfoExW = std::mem::zeroed();
                si.info.cb = std::mem::size_of::<StartupInfoExW>() as u32;
                // Without this a parent with redirected standard handles
                // (a test runner) passes them on instead of the console.
                si.info.flags = STARTF_USESTDHANDLES;
                si.info.std_input = INVALID_HANDLE_VALUE;
                si.info.std_output = INVALID_HANDLE_VALUE;
                si.info.std_error = INVALID_HANDLE_VALUE;
                si.attributes = lp;
                let mut line = quote_arg(&cmd.program);
                for a in &cmd.args {
                    line.push(' ');
                    line.push_str(&quote_arg(a));
                }
                let mut line_w: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
                let env = env_block(&cmd.environment());
                let cwd = cmd
                    .cwd
                    .as_ref()
                    .filter(|d| d.is_dir())
                    .map(|d| wide(d.as_os_str()));
                let mut pi: ProcessInformation = std::mem::zeroed();
                // Started suspended, so it is in the job before it can start
                // anything.
                let ok = CreateProcessW(
                    std::ptr::null(),
                    line_w.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
                    env.as_ptr() as *const c_void,
                    cwd.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                    &si,
                    &mut pi,
                );
                DeleteProcThreadAttributeList(lp);
                drop(list);
                if ok == 0 {
                    let e = last_error(&format!("Could not start {}", cmd.program));
                    console.close();
                    return Err(e);
                }
                let job = new_job().filter(|j| {
                    let assigned = AssignProcessToJobObject(j.0, pi.process) != 0;
                    if !assigned {
                        CloseHandle(j.0);
                    }
                    assigned
                });
                ResumeThread(pi.thread);
                CloseHandle(pi.thread);
                let process = Arc::new(Mutex::new(Some(SendHandle(pi.process))));
                // Closing the job ends the program should a thread below
                // not start.
                let job_guard = JobGuard(job);

                // The reader: output until the console closes.
                {
                    let (output, notify) = (output.clone(), notify.clone());
                    let mut reader = reader;
                    std::thread::Builder::new()
                        .name("pty-read".into())
                        .spawn(move || {
                            let mut buf = vec![0u8; CHUNK];
                            loop {
                                match reader.read(&mut buf) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => {
                                        output.push(&buf[..n]);
                                        notify();
                                    }
                                }
                            }
                            // Newer Windows ends the output pipe as soon as the
                            // program exits, before the waiter below has read
                            // the exit code: give it a moment, so a clean exit
                            // is not reported as unknown (-1).
                            for _ in 0..40 {
                                if output.exited() {
                                    break;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(50));
                            }
                            output.set_exited(-1);
                            notify();
                        })
                        .inspect_err(|_| abandon(&process, &console))?;
                }
                // The waiter: the exit code, then the console closes.
                {
                    let (console_w, process_w) = (console.clone(), process.clone());
                    let p = SendHandle(pi.process);
                    std::thread::Builder::new()
                        .name("pty-wait".into())
                        .spawn(move || {
                            let (console, process) = (console_w, process_w);
                            let p = p;
                            let mut code = 0u32;
                            WaitForSingleObject(p.0, INFINITE);
                            let code = if GetExitCodeProcess(p.0, &mut code) != 0 {
                                code as i32
                            } else {
                                -1
                            };
                            if let Ok(mut g) = process.lock()
                                && let Some(h) = g.take()
                            {
                                CloseHandle(h.0);
                            }
                            // Let the console pass the last output on.
                            output.settle(std::time::Duration::from_millis(50));
                            output.set_exited(code);
                            console.close();
                            notify();
                        })
                        .inspect_err(|_| abandon(&process, &console))?;
                }
                Ok(PtyImpl {
                    console,
                    input: Some(input),
                    process,
                    job: job_guard.take(),
                    pid: pi.pid,
                })
            }
        }

        /// The input pipe, for the writer thread (once).
        pub fn take_writer(&mut self) -> Option<File> {
            self.input.take()
        }

        pub fn resize(&mut self, cols: u16, rows: u16) {
            if let Ok(g) = self.console.0.lock()
                && let Some(h) = *g
            {
                unsafe {
                    ResizePseudoConsole(
                        h.0,
                        Coord {
                            x: cols as i16,
                            y: rows as i16,
                        },
                    )
                };
            }
        }

        pub fn kill(&mut self) {
            if let Ok(g) = self.process.lock()
                && let Some(h) = *g
            {
                unsafe {
                    if WaitForSingleObject(h.0, 0) != 0 {
                        TerminateProcess(h.0, 1);
                    }
                }
            }
            // What the program started, still running or not.
            if let Some(j) = self.job {
                unsafe { TerminateJobObject(j.0, 1) };
            }
            self.console.close();
        }

        pub fn pid(&self) -> u32 {
            self.pid
        }
    }

    impl Drop for PtyImpl {
        fn drop(&mut self) {
            self.console.close();
            if let Some(j) = self.job.take() {
                unsafe { CloseHandle(j.0) };
            }
        }
    }

    /// Closes a job unless taken (a failed start).
    struct JobGuard(Option<SendHandle>);

    impl JobGuard {
        fn take(mut self) -> Option<SendHandle> {
            self.0.take()
        }
    }

    impl Drop for JobGuard {
        fn drop(&mut self) {
            if let Some(j) = self.0.take() {
                unsafe { CloseHandle(j.0) };
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn arguments_are_quoted() {
        assert_eq!(quote_arg("plain"), "plain");
        assert_eq!(quote_arg("two words"), "\"two words\"");
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(
            quote_arg("C:\\dir with space\\"),
            "\"C:\\dir with space\\\\\""
        );
        assert_eq!(quote_arg(""), "\"\"");
    }
}

// ---- Unix: posix_openpt ------------------------------------------------------------

#[cfg(unix)]
mod imp {
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::fd::{FromRawFd, RawFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};

    use super::{CHUNK, PtyCommand, SharedOutput};

    pub struct PtyImpl {
        master: File,
        master_fd: RawFd,
        child: Arc<Mutex<std::process::Child>>,
        pid: u32,
    }

    /// The exit code, or 128 + the signal that ended the program (the
    /// shells' convention; 129 is a hangup).
    fn status_code(s: std::process::ExitStatus) -> i32 {
        use std::os::unix::process::ExitStatusExt;
        s.code()
            .or_else(|| s.signal().map(|n| 128 + n))
            .unwrap_or(-1)
    }

    fn winsize(cols: u16, rows: u16) -> libc::winsize {
        libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        }
    }

    impl PtyImpl {
        pub fn spawn(
            cmd: &PtyCommand,
            cols: u16,
            rows: u16,
            output: SharedOutput,
            notify: Arc<dyn Fn() + Send + Sync>,
        ) -> io::Result<PtyImpl> {
            unsafe {
                let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
                if master < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::grantpt(master) != 0 || libc::unlockpt(master) != 0 {
                    let e = io::Error::last_os_error();
                    libc::close(master);
                    return Err(e);
                }
                let mut name = [0 as libc::c_char; 128];
                #[cfg(target_os = "linux")]
                let r = libc::ptsname_r(master, name.as_mut_ptr(), name.len());
                #[cfg(not(target_os = "linux"))]
                let r = {
                    let p = libc::ptsname(master);
                    if p.is_null() {
                        -1
                    } else {
                        libc::strncpy(name.as_mut_ptr(), p, name.len() - 1);
                        0
                    }
                };
                if r != 0 {
                    let e = io::Error::last_os_error();
                    libc::close(master);
                    return Err(e);
                }
                let slave = libc::open(
                    name.as_ptr(),
                    libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
                );
                if slave < 0 {
                    let e = io::Error::last_os_error();
                    libc::close(master);
                    return Err(e);
                }
                let master_file = File::from_raw_fd(master);
                let ws = winsize(cols, rows);
                libc::ioctl(master, libc::TIOCSWINSZ, &ws);
                let slave_file = File::from_raw_fd(slave);
                let mut c = Command::new(&cmd.program);
                c.args(&cmd.args);
                c.env_clear();
                c.envs(cmd.environment());
                if let Some(d) = cmd.cwd.as_ref().filter(|d| d.is_dir()) {
                    c.current_dir(d);
                }
                c.stdin(Stdio::from(slave_file.try_clone()?));
                c.stdout(Stdio::from(slave_file.try_clone()?));
                c.stderr(Stdio::from(slave_file));
                c.pre_exec(|| {
                    // A session of its own with the pty as its terminal.
                    if libc::setsid() < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
                let mut child = c.spawn().map_err(|e| {
                    io::Error::new(e.kind(), format!("Could not start {}: {e}", cmd.program))
                })?;
                drop(c);
                let pid = child.id();
                let mut reader = match master_file.try_clone() {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(e);
                    }
                };
                let child = Arc::new(Mutex::new(child));
                {
                    let child = child.clone();
                    let abandon = child.clone();
                    let poll = (child.clone(), output.clone(), notify.clone());
                    // The shell can end while something it started still
                    // holds the terminal open (the reader below then waits
                    // for output): watch the process itself too.
                    let _ = std::thread::Builder::new()
                        .name("pty-poll".into())
                        .spawn(move || {
                            let (child, output, notify) = poll;
                            loop {
                                std::thread::sleep(std::time::Duration::from_millis(100));
                                if output.exited() {
                                    break;
                                }
                                let status = match child.try_lock() {
                                    Ok(mut c) => c.try_wait(),
                                    Err(_) => continue,
                                };
                                match status {
                                    Ok(Some(st)) => {
                                        // Let the reader pass on the last output.
                                        output.settle(std::time::Duration::from_millis(150));
                                        output.set_exited(status_code(st));
                                        notify();
                                        break;
                                    }
                                    Ok(None) => {}
                                    Err(_) => break,
                                }
                            }
                        });
                    std::thread::Builder::new()
                        .name("pty-read".into())
                        .spawn(move || {
                            let mut buf = vec![0u8; CHUNK];
                            loop {
                                match reader.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        output.push(&buf[..n]);
                                        notify();
                                    }
                                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                                    // EIO: every slave descriptor closed.
                                    Err(_) => break,
                                }
                            }
                            let code = child
                                .lock()
                                .ok()
                                .and_then(|mut c| c.wait().ok())
                                .map(status_code)
                                .unwrap_or(-1);
                            output.set_exited(code);
                            notify();
                        })
                        .inspect_err(|_| {
                            if let Ok(mut c) = abandon.lock() {
                                let _ = c.kill();
                                let _ = c.wait();
                            }
                        })?;
                }
                Ok(PtyImpl {
                    master: master_file,
                    master_fd: master,
                    child,
                    pid,
                })
            }
        }

        /// The master side, for the writer thread.
        pub fn take_writer(&mut self) -> Option<File> {
            self.master.try_clone().ok()
        }

        pub fn resize(&mut self, cols: u16, rows: u16) {
            let ws = winsize(cols, rows);
            unsafe { libc::ioctl(self.master_fd, libc::TIOCSWINSZ, &ws) };
        }

        pub fn kill(&mut self) {
            if let Ok(mut c) = self.child.try_lock() {
                if matches!(c.try_wait(), Ok(None)) {
                    // The whole session (the shell's jobs too).
                    unsafe { libc::kill(-(self.pid as i32), libc::SIGHUP) };
                    let _ = c.kill();
                }
            } else {
                unsafe { libc::kill(-(self.pid as i32), libc::SIGHUP) };
            }
        }

        pub fn pid(&self) -> u32 {
            self.pid
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::*;

    fn sh(script: &str) -> Pty {
        let cmd = PtyCommand::new("/bin/sh").args(["-c", script]);
        Pty::spawn(&cmd, 80, 24, Box::new(|| {})).expect("sh on a pty")
    }

    /// Waits until `done`, at most 30 seconds.
    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_flood_waits_for_its_reader_and_loses_nothing() {
        // 20 MB that nobody takes at first.
        let pty = sh("yes 0123456789abcde | head -c 20971520; echo the end; exit 3");
        wait_until("a full buffer", || pty.pending() >= HIGH_WATER);
        std::thread::sleep(Duration::from_millis(1500));
        assert!(pty.pending() < HIGH_WATER + CHUNK, "{}", pty.pending());
        assert!(pty.is_running(), "the program waits");
        let mut bytes = 0;
        let mut last = Vec::new();
        let mut code = None;
        wait_until("the exit code", || {
            loop {
                let (data, exited) = pty.take_output();
                bytes += data.len();
                code = exited;
                if data.is_empty() {
                    return code.is_some();
                }
                last.extend(data);
                last.drain(..last.len().saturating_sub(9));
                if code.is_some() {
                    return true;
                }
            }
        });
        // The terminal ends its lines with `\r\n`.
        assert_eq!(bytes, 20_971_520 / 16 * 17 + 9);
        assert_eq!(last, b"the end\r\n");
        assert_eq!(code, Some(3));
    }

    #[test]
    fn closing_while_the_reader_waits_does_not_hang() {
        let mut pty = sh("yes");
        wait_until("a full buffer", || pty.pending() >= HIGH_WATER);
        let output = Arc::downgrade(&pty.output);
        let start = Instant::now();
        pty.kill();
        drop(pty);
        let took = start.elapsed();
        assert!(took < Duration::from_secs(2), "{took:?}");
        wait_until("the end of the threads", || output.upgrade().is_none());
    }

    #[test]
    fn the_exit_is_told_while_something_else_holds_the_terminal() {
        let pty = sh("(trap '' HUP; while :; do echo x; sleep 0.05; done) & exit 4");
        wait_until("the exit code", || pty.take_output().1 == Some(4));
        let pid = pty.pid();
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    }
}
