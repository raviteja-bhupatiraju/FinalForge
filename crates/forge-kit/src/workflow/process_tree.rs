//! Ending a program together with everything it started: a Windows job
//! object that kills its processes when it closes, a Unix process group.
//!
//! [`prepare`] the command, spawn it, then [`ProcessTree::attach`] the
//! child.  Dropping the tree (or [`ProcessTree::kill`]) ends every process
//! in it; on Windows the job also ends them when the IDE exits, crashes
//! included, as the system closes its handle.  [`ProcessTree::release`]
//! lets what is still running go on.  On Unix the groups still running
//! when the IDE exits end in [`end_all`], which `main` calls last.
//!
//! The child joins the job right after it starts, so a grandchild it starts
//! in its first instant may escape the job (Windows); the tools run here
//! (cargo, a shell) take far longer than that before starting others.

use std::process::{Child, Command, Output, Stdio};

/// Makes `cmd`'s child the leader of a process group of its own (Unix),
/// so [`ProcessTree`] can signal the group.  Nothing on Windows.
pub fn prepare(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// A child and what it starts, ended together.
#[derive(Debug)]
pub struct ProcessTree {
    #[cfg(windows)]
    job: Option<win::Job>,
    #[cfg(unix)]
    group: Option<i32>,
}

impl ProcessTree {
    /// The tree of `child` (spawned from a [`prepare`]d command).  When the
    /// system refuses a job (Windows), only `child` itself is known: the
    /// tree is then empty and killing it does nothing.
    pub fn attach(child: &Child) -> ProcessTree {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            ProcessTree {
                job: win::Job::new().filter(|j| j.assign(child.as_raw_handle())),
            }
        }
        #[cfg(unix)]
        {
            let group = i32::try_from(child.id()).ok().filter(|&p| p > 1);
            if let Some(g) = group {
                unix::running().push(g);
            }
            ProcessTree { group }
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = child;
            ProcessTree {}
        }
    }

    /// Whether the tree can be ended as a whole.
    pub fn is_tree(&self) -> bool {
        #[cfg(windows)]
        return self.job.is_some();
        #[cfg(unix)]
        return self.group.is_some();
        #[cfg(not(any(windows, unix)))]
        false
    }

    /// The CPU time (ms) the processes of the tree used so far, those that ended included; `None` where
    /// the system keeps no such count (all but Windows).
    pub fn cpu_ms(&self) -> Option<u64> {
        #[cfg(windows)]
        return self.job.as_ref().and_then(win::Job::cpu_ms);
        #[cfg(not(windows))]
        None
    }

    /// Ends every process of the tree now.
    pub fn kill(&self) {
        #[cfg(windows)]
        if let Some(j) = &self.job {
            j.terminate();
        }
        #[cfg(unix)]
        if let Some(g) = self.group {
            unix::kill_group(g);
        }
    }

    /// Asks the processes of the tree to end (SIGINT to the group, Unix); a
    /// program that must write its results first (`perf record`) gets the chance.
    /// Nothing on Windows (the caller falls back to [`ProcessTree::kill`]).
    pub fn interrupt(&self) {
        #[cfg(unix)]
        if let Some(g) = self.group {
            unix::interrupt_group(g);
        }
    }

    /// Leaves what still runs running (the tree is forgotten).
    pub fn release(mut self) {
        #[cfg(windows)]
        if let Some(j) = self.job.take() {
            j.release();
        }
        #[cfg(unix)]
        if let Some(g) = self.group.take() {
            unix::running().retain(|&x| x != g);
        }
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        // Windows: closing the job (its own drop) ends its processes.
        #[cfg(unix)]
        if let Some(g) = self.group.take() {
            unix::kill_group(g);
            unix::running().retain(|&x| x != g);
        }
    }
}

/// Ends the trees still running (the IDE is exiting).  Windows ends them
/// itself as it closes the jobs' handles.
pub fn end_all() {
    #[cfg(unix)]
    for g in std::mem::take(&mut *unix::running()) {
        unix::kill_group(g);
    }
}

/// `cmd.output()`, with whatever the program started ended with it (and,
/// on Windows, when the IDE exits first).
pub fn output(cmd: &mut Command) -> std::io::Result<Output> {
    prepare(cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn()?;
    let tree = ProcessTree::attach(&child);
    // `wait_with_output` returns once every pipe reached EOF, so what is
    // still running is detached on purpose (a daemon): let it go on.
    let out = child.wait_with_output();
    tree.release();
    out
}

/// The most output [`output_while`] keeps per stream; the rest is read and dropped.
const OUTPUT_CAP: usize = 64 * 1024 * 1024;

/// How long the pipes get to reach EOF after the child exited normally
/// before the tree is ended (something inherited them).
pub(crate) const PIPE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Reads `stream` to its end, keeping the first [`OUTPUT_CAP`] bytes and a marker when more came.
fn read_capped(stream: &mut dyn std::io::Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    let mut truncated = false;
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let room = OUTPUT_CAP.saturating_sub(bytes.len());
        if room >= n {
            bytes.extend_from_slice(&buf[..n]);
        } else {
            bytes.extend_from_slice(&buf[..room]);
            truncated = true;
        }
    }
    if truncated {
        bytes.extend_from_slice(b"\n[output truncated]\n");
    }
    Ok(bytes)
}

/// Captures output while the caller still needs the process, ending its tree on cancellation.
pub fn output_while(cmd: &mut Command, keep_running: impl Fn() -> bool) -> std::io::Result<Output> {
    use std::io::{Error, ErrorKind, Read};
    use std::time::Duration;

    if !keep_running() {
        return Err(Error::new(ErrorKind::Interrupted, "process canceled"));
    }
    prepare(cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let tree = ProcessTree::attach(&child);
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut end_tree = true;
    let result: std::io::Result<Output> = std::thread::scope(|scope| {
        let out = scope.spawn(move || read_capped(&mut stdout as &mut dyn Read));
        let err = scope.spawn(move || read_capped(&mut stderr as &mut dyn Read));
        let status = loop {
            if !keep_running() {
                break Err(Error::new(ErrorKind::Interrupted, "process canceled"));
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(error) => break Err(error),
            }
        };
        if status.is_ok() {
            // Normal exit: a detached daemon may go on, unless it still holds
            // the pipes after a short grace (then they would never close).
            let deadline = std::time::Instant::now() + PIPE_GRACE;
            while !(out.is_finished() && err.is_finished()) && std::time::Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            end_tree = !(out.is_finished() && err.is_finished());
        }
        if end_tree {
            // Canceled, failed, or pipes held open: close them by ending the tree.
            tree.kill();
            let _ = child.kill();
        }
        let _ = child.wait();
        let stdout = out
            .join()
            .map_err(|_| Error::other("stdout reader panicked"))?;
        let stderr = err
            .join()
            .map_err(|_| Error::other("stderr reader panicked"))?;
        Ok(Output {
            status: status?,
            stdout: stdout?,
            stderr: stderr?,
        })
    });
    if end_tree {
        drop(tree);
    } else {
        tree.release();
    }
    result
}

#[cfg(unix)]
mod unix {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    const SIGKILL: i32 = 9;
    const SIGINT: i32 = 2;

    /// SIGINT to process group `g`.
    pub fn interrupt_group(g: i32) {
        if g > 1 {
            unsafe { kill(-g, SIGINT) };
        }
    }

    /// The groups of the trees not dropped yet.
    pub fn running() -> std::sync::MutexGuard<'static, Vec<i32>> {
        static RUNNING: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
        RUNNING.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// SIGKILL to process group `g` (an ended group: nothing happens).
    pub fn kill_group(g: i32) {
        if g > 1 {
            unsafe { kill(-g, SIGKILL) };
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        per_process_user_time: i64,
        per_job_user_time: i64,
        flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    /// `JOBOBJECT_BASIC_ACCOUNTING_INFORMATION` (times in 100 ns units).
    #[repr(C)]
    #[derive(Default)]
    struct BasicAccounting {
        total_user_time: i64,
        total_kernel_time: i64,
        period_user_time: i64,
        period_kernel_time: i64,
        page_faults: u32,
        processes: u32,
        active_processes: u32,
        terminated_processes: u32,
    }

    const BASIC_ACCOUNTING_INFORMATION: i32 = 1;
    const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attrs: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        fn QueryInformationJobObject(
            job: Handle,
            class: i32,
            info: *mut c_void,
            len: u32,
            returned: *mut u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    /// A job object that kills its processes when its last handle closes.
    #[derive(Debug)]
    pub struct Job(Handle);

    // The handle is a kernel object's: usable from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    fn set_kill_on_close(job: Handle, on: bool) -> bool {
        let mut info = ExtendedLimits::default();
        info.basic.flags = if on { KILL_ON_JOB_CLOSE } else { 0 };
        unsafe {
            SetInformationJobObject(
                job,
                EXTENDED_LIMIT_INFORMATION,
                &info as *const ExtendedLimits as *const c_void,
                std::mem::size_of::<ExtendedLimits>() as u32,
            ) != 0
        }
    }

    impl Job {
        pub fn new() -> Option<Job> {
            let h = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if h.is_null() {
                return None;
            }
            let job = Job(h);
            set_kill_on_close(job.0, true).then_some(job)
        }

        pub fn assign(&self, process: std::os::windows::io::RawHandle) -> bool {
            unsafe { AssignProcessToJobObject(self.0, process as Handle) != 0 }
        }

        /// The CPU time of every process that was ever in the job, in ms.
        pub fn cpu_ms(&self) -> Option<u64> {
            let mut info = BasicAccounting::default();
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0,
                    BASIC_ACCOUNTING_INFORMATION,
                    &mut info as *mut BasicAccounting as *mut c_void,
                    std::mem::size_of::<BasicAccounting>() as u32,
                    std::ptr::null_mut(),
                ) != 0
            };
            ok.then(|| ((info.total_user_time + info.total_kernel_time) / 10_000) as u64)
        }

        pub fn terminate(&self) {
            unsafe { TerminateJobObject(self.0, 1) };
        }

        /// Closes the job without ending its processes.
        pub fn release(self) {
            set_kill_on_close(self.0, false);
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A shell that starts a long-running grandchild, prints its process id
    /// and waits.
    fn parent_of_sleeper() -> Command {
        if cfg!(windows) {
            let mut c = Command::new("powershell");
            c.args(["-NoProfile", "-NonInteractive", "-Command", "$p = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; Write-Output \"PID=$($p.Id)\"; Start-Sleep 60"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 60 & echo PID=$!; wait"]);
            c
        }
    }

    fn alive(pid: u32) -> bool {
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
                fn WaitForSingleObject(h: *mut std::ffi::c_void, ms: u32) -> u32;
                fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
            }
            // SYNCHRONIZE
            let h = unsafe { OpenProcess(0x0010_0000, 0, pid) };
            if h.is_null() {
                return false;
            }
            let running = unsafe { WaitForSingleObject(h, 0) } != 0;
            unsafe { CloseHandle(h) };
            running
        }
        #[cfg(unix)]
        {
            // A zombie (exited, not reaped by its parent) counts as ended.
            std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
                !s.rsplit(')')
                    .next()
                    .unwrap_or("")
                    .trim_start()
                    .starts_with('Z')
            })
        }
    }

    fn wait_gone(pid: u32) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if !alive(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn killing_the_tree_ends_the_grandchild() {
        use std::io::{BufRead, BufReader};
        let mut cmd = parent_of_sleeper();
        prepare(&mut cmd);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let tree = ProcessTree::attach(&child);
        assert!(tree.is_tree());
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let pid: u32 = lines
            .by_ref()
            .map_while(Result::ok)
            .find_map(|l| {
                l.trim()
                    .strip_prefix("PID=")
                    .and_then(|p| p.trim().parse().ok())
            })
            .expect("the grandchild's id");
        assert!(alive(pid));
        tree.kill();
        let _ = child.wait();
        assert!(wait_gone(pid), "the grandchild {pid} still runs");
    }

    #[cfg(windows)]
    #[test]
    fn a_busy_grandchild_counts_in_the_trees_cpu_time() {
        let mut cmd = Command::new("cmd");
        cmd.args([
            "/c",
            "powershell -NoProfile -NonInteractive -Command \"while ($true) {}\"",
        ]);
        prepare(&mut cmd);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().unwrap();
        let tree = ProcessTree::attach(&child);
        let end = Instant::now() + Duration::from_secs(20);
        while tree.cpu_ms().expect("the job's accounting") < 1000 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        let used = tree.cpu_ms().unwrap();
        tree.kill();
        let _ = child.wait();
        assert!(used >= 1000, "{used} ms");
    }

    #[test]
    fn output_answers_like_commands_do() {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/c", "echo tree"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "echo tree"]);
            c
        };
        let out = output(&mut cmd).unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("tree"));
        let out = output_while(&mut cmd, || true).unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("tree"));
    }

    #[test]
    fn cancelled_output_does_not_start_a_command() {
        let mut cmd = Command::new("final-forge-command-that-does-not-exist");
        let error = output_while(&mut cmd, || false).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_output_ends_a_running_process() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let running = AtomicBool::new(true);
        let start = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                running.store(false, Ordering::Relaxed);
            });
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "printf started; sleep 30"]);
            let error = output_while(&mut cmd, || running.load(Ordering::Relaxed)).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        });
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
