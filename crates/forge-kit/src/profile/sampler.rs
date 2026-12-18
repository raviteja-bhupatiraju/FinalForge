//! The built-in sampling profiler (Windows, x86-64): runs a program and,
//! every [`INTERVAL_MS`], suspends each of its threads that used the CPU
//! since the last look (`QueryThreadCycleTime`), reads its registers
//! (`GetThreadContext`), walks its stack with DbgHelp (`StackWalk64`,
//! which unwinds with the module's own unwind tables, so release builds
//! without frame pointers walk too) and resumes it.  At the end the
//! addresses become functions, files and lines from the program's PDB
//! (`SymFromAddrW`, `SymGetLineFromAddrW64`).
//!
//! Nothing is installed or bundled: DbgHelp is part of Windows.  Elsewhere
//! [`record`] says to use `perf` ([`super::perf`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::Profile;

/// Milliseconds between samples.
pub const INTERVAL_MS: u64 = 10;

/// What a recording run reports while it runs.
#[derive(Clone, Debug)]
pub enum Progress {
    /// The program started (its process id).
    Started(u32),
    /// A line the program printed.
    Output(String),
    /// Samples so far.
    Samples(u64),
    /// What is being done now (reading the samples).
    Phase(&'static str),
}

/// How a recording is told to stop (the program is ended).
#[derive(Clone, Default)]
pub struct StopFlag(pub Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Runs `program args` in `cwd` with `env` added and samples it until it
/// ends (or `stop` is set, which ends it).  On the calling thread: call
/// it from a worker.  `Err`: why it could not.
pub fn record(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(String, String)],
    stop: &StopFlag,
    progress: &dyn Fn(Progress),
) -> Result<Profile, String> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        win::record(program, args, cwd, env, stop, progress)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (program, args, cwd, env, stop, progress);
        Err(
            "The built-in sampler works on Windows x64; here, profile with perf (Linux) or samply."
                .into(),
        )
    }
}

/// Whether [`record`] works here.
pub fn available() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

#[allow(dead_code)]
fn short_module(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

#[allow(dead_code)]
fn duration_ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[allow(dead_code)]
fn file_of(name: &str) -> Option<PathBuf> {
    (!name.is_empty()).then(|| PathBuf::from(name))
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::io::{BufRead, BufReader};
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use super::super::{Frame, Profile};
    use super::{INTERVAL_MS, Progress, StopFlag, file_of, short_module};

    /// Distinct stacks kept while sampling (FEATB-26); new ones are not recorded beyond that.
    const MAX_DISTINCT_STACKS: usize = 2_000_000;

    type Handle = *mut c_void;
    type Bool = i32;

    const THREAD_SUSPEND_RESUME: u32 = 0x0002;
    const THREAD_GET_CONTEXT: u32 = 0x0008;
    const THREAD_QUERY_INFORMATION: u32 = 0x0040;
    const TH32CS_SNAPTHREAD: u32 = 0x4;
    const TH32CS_SNAPMODULE: u32 = 0x8;
    const TH32CS_SNAPMODULE32: u32 = 0x10;
    const CONTEXT_FULL: u32 = 0x0010_000B;
    const IMAGE_FILE_MACHINE_AMD64: u32 = 0x8664;
    const ADDR_MODE_FLAT: u32 = 3;
    const SYMOPT_UNDNAME: u32 = 0x2;
    const SYMOPT_DEFERRED_LOADS: u32 = 0x4;
    const SYMOPT_LOAD_LINES: u32 = 0x10;
    const SYMOPT_FAIL_CRITICAL_ERRORS: u32 = 0x200;
    const SYMOPT_NO_PROMPTS: u32 = 0x80000;
    const MAX_FRAMES: usize = 128;
    /// Cycles a thread must have used since the last look to be sampled
    /// (about 0.1 ms).
    const MIN_CYCLES: u64 = 300_000;
    const INVALID_HANDLE: isize = -1;

    /// x64 `CONTEXT` (1232 bytes, 16-aligned), read by offset.
    #[repr(C, align(16))]
    struct Context([u8; 1232]);

    impl Context {
        fn new() -> Box<Context> {
            let mut c = Box::new(Context([0; 1232]));
            c.0[0x30..0x34].copy_from_slice(&CONTEXT_FULL.to_le_bytes());
            c
        }
        fn u64_at(&self, off: usize) -> u64 {
            u64::from_le_bytes(self.0[off..off + 8].try_into().unwrap())
        }
        fn rip(&self) -> u64 {
            self.u64_at(0xF8)
        }
        fn rsp(&self) -> u64 {
            self.u64_at(0x98)
        }
        fn rbp(&self) -> u64 {
            self.u64_at(0xA0)
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Address64 {
        offset: u64,
        segment: u16,
        mode: u32,
    }

    /// `STACKFRAME64`, with room to spare for `KDHELP64`.
    #[repr(C)]
    struct StackFrame64 {
        addr_pc: Address64,
        addr_return: Address64,
        addr_frame: Address64,
        addr_stack: Address64,
        addr_bstore: Address64,
        func_table_entry: *mut c_void,
        params: [u64; 4],
        far: Bool,
        virtual_: Bool,
        reserved: [u64; 3],
        kd_help: [u64; 40],
    }

    #[repr(C)]
    struct ThreadEntry32 {
        size: u32,
        usage: u32,
        thread_id: u32,
        owner_pid: u32,
        base_pri: i32,
        delta_pri: i32,
        flags: u32,
    }

    #[repr(C)]
    struct ModuleEntry32W {
        size: u32,
        module_id: u32,
        pid: u32,
        glbl_cnt: u32,
        proc_cnt: u32,
        base_addr: *mut u8,
        base_size: u32,
        h_module: *mut c_void,
        module: [u16; 256],
        exe_path: [u16; 260],
    }

    /// `SYMBOL_INFOW` with a name buffer.
    #[repr(C)]
    struct SymbolInfoW {
        size_of_struct: u32,
        type_index: u32,
        reserved: [u64; 2],
        index: u32,
        size: u32,
        mod_base: u64,
        flags: u32,
        value: u64,
        address: u64,
        register: u32,
        scope: u32,
        tag: u32,
        name_len: u32,
        max_name_len: u32,
        name: [u16; 1024],
    }

    #[repr(C)]
    struct LineW64 {
        size_of_struct: u32,
        key: *mut c_void,
        line_number: u32,
        file_name: *mut u16,
        address: u64,
    }

    type ReadMem =
        Option<unsafe extern "system" fn(Handle, u64, *mut c_void, u32, *mut u32) -> Bool>;
    type FnTable = Option<unsafe extern "system" fn(Handle, u64) -> *mut c_void>;
    type ModBase = Option<unsafe extern "system" fn(Handle, u64) -> u64>;
    type Translate = Option<unsafe extern "system" fn(Handle, Handle, *mut Address64) -> u64>;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenThread(access: u32, inherit: Bool, id: u32) -> Handle;
        #[cfg(test)]
        fn OpenProcess(access: u32, inherit: Bool, id: u32) -> Handle;
        fn SuspendThread(h: Handle) -> u32;
        fn ResumeThread(h: Handle) -> u32;
        fn GetThreadContext(h: Handle, ctx: *mut Context) -> Bool;
        fn CloseHandle(h: Handle) -> Bool;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Thread32First(snap: Handle, e: *mut ThreadEntry32) -> Bool;
        fn Thread32Next(snap: Handle, e: *mut ThreadEntry32) -> Bool;
        fn Module32FirstW(snap: Handle, e: *mut ModuleEntry32W) -> Bool;
        fn Module32NextW(snap: Handle, e: *mut ModuleEntry32W) -> Bool;
        fn QueryThreadCycleTime(h: Handle, cycles: *mut u64) -> Bool;
    }

    #[link(name = "dbghelp", kind = "raw-dylib")]
    unsafe extern "system" {
        fn SymSetOptions(opts: u32) -> u32;
        fn SymInitializeW(h: Handle, search: *const u16, invade: Bool) -> Bool;
        fn SymCleanup(h: Handle) -> Bool;
        fn SymRefreshModuleList(h: Handle) -> Bool;
        fn SymLoadModuleExW(
            h: Handle,
            file: Handle,
            image: *const u16,
            module: *const u16,
            base: u64,
            size: u32,
            data: *mut c_void,
            flags: u32,
        ) -> u64;
        fn StackWalk64(
            machine: u32,
            process: Handle,
            thread: Handle,
            frame: *mut StackFrame64,
            ctx: *mut c_void,
            read: ReadMem,
            table: FnTable,
            base: ModBase,
            translate: Translate,
        ) -> Bool;
        fn SymFunctionTableAccess64(h: Handle, addr: u64) -> *mut c_void;
        fn SymGetModuleBase64(h: Handle, addr: u64) -> u64;
        fn SymFromAddrW(
            h: Handle,
            addr: u64,
            displacement: *mut u64,
            sym: *mut SymbolInfoW,
        ) -> Bool;
        fn SymGetLineFromAddrW64(
            h: Handle,
            addr: u64,
            displacement: *mut u32,
            line: *mut LineW64,
        ) -> Bool;
    }

    #[link(name = "winmm", kind = "raw-dylib")]
    unsafe extern "system" {
        fn timeBeginPeriod(ms: u32) -> u32;
        fn timeEndPeriod(ms: u32) -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(w: &[u16]) -> String {
        let n = w.iter().position(|c| *c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..n])
    }

    /// The kernel waits a thread sits in while it does not run.
    fn is_wait(function: &str) -> bool {
        [
            "NtWaitFor",
            "ZwWaitFor",
            "NtDelayExecution",
            "NtRemoveIoCompletion",
            "NtUserMsgWaitForMultipleObjects",
            "NtWaitForAlertByThreadId",
            "NtWaitForWorkViaWorkerFactory",
            "NtReadFile",
            "NtUserGetMessage",
        ]
        .iter()
        .any(|w| function.starts_with(w))
    }

    struct Thread {
        handle: Handle,
        cycles: u64,
    }

    /// A module of the program: path, base, size.
    type Module = (String, u64, u32);

    fn modules(pid: u32) -> Vec<Module> {
        let mut out = Vec::new();
        // SAFETY: plain Toolhelp calls on a snapshot handle we close.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if snap as isize == INVALID_HANDLE {
                return out;
            }
            let mut e: ModuleEntry32W = std::mem::zeroed();
            e.size = std::mem::size_of::<ModuleEntry32W>() as u32;
            let mut ok = Module32FirstW(snap, &mut e);
            while ok != 0 {
                out.push((from_wide(&e.exe_path), e.base_addr as u64, e.base_size));
                ok = Module32NextW(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }

    fn thread_ids(pid: u32) -> Vec<u32> {
        let mut out = Vec::new();
        // SAFETY: as above.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap as isize == INVALID_HANDLE {
                return out;
            }
            let mut e: ThreadEntry32 = std::mem::zeroed();
            e.size = std::mem::size_of::<ThreadEntry32>() as u32;
            let mut ok = Thread32First(snap, &mut e);
            while ok != 0 {
                if e.owner_pid == pid {
                    out.push(e.thread_id);
                }
                ok = Thread32Next(snap, &mut e);
            }
            CloseHandle(snap);
        }
        out
    }

    /// The stack of a suspended thread (return addresses, innermost first).
    unsafe fn walk(process: Handle, thread: Handle) -> Vec<u64> {
        let mut ctx = Context::new();
        // SAFETY: the thread is suspended; the buffers outlive the calls.
        unsafe {
            if GetThreadContext(thread, &mut *ctx) == 0 {
                return Vec::new();
            }
            let mut f: StackFrame64 = std::mem::zeroed();
            f.addr_pc = Address64 {
                offset: ctx.rip(),
                segment: 0,
                mode: ADDR_MODE_FLAT,
            };
            f.addr_frame = Address64 {
                offset: ctx.rbp(),
                segment: 0,
                mode: ADDR_MODE_FLAT,
            };
            f.addr_stack = Address64 {
                offset: ctx.rsp(),
                segment: 0,
                mode: ADDR_MODE_FLAT,
            };
            let mut out = Vec::new();
            while out.len() < MAX_FRAMES {
                let ok = StackWalk64(
                    IMAGE_FILE_MACHINE_AMD64,
                    process,
                    thread,
                    &mut f,
                    (&mut *ctx as *mut Context).cast(),
                    None,
                    Some(SymFunctionTableAccess64),
                    Some(SymGetModuleBase64),
                    None,
                );
                if ok == 0 || f.addr_pc.offset == 0 {
                    break;
                }
                // Return addresses point after the call: one back is the call.
                let pc = if out.is_empty() {
                    f.addr_pc.offset
                } else {
                    f.addr_pc.offset - 1
                };
                if out.last() == Some(&pc) {
                    break;
                }
                out.push(pc);
            }
            out
        }
    }

    /// The function, file and line of `addr`.
    unsafe fn symbolize(process: Handle, addr: u64, modules: &[Module]) -> Frame {
        let module = modules
            .iter()
            .find(|(_, b, s)| addr >= *b && addr < *b + *s as u64)
            .map(|(p, _, _)| short_module(p))
            .unwrap_or_default();
        // SAFETY: the structures are sized as DbgHelp expects.
        unsafe {
            let mut sym: Box<SymbolInfoW> = Box::new(std::mem::zeroed());
            sym.size_of_struct = 88; // sizeof(SYMBOL_INFOW): the fixed part and one WCHAR
            sym.max_name_len = 1024;
            let mut disp = 0u64;
            let function = if SymFromAddrW(process, addr, &mut disp, &mut *sym) != 0 {
                from_wide(&sym.name[..(sym.name_len as usize).min(1024)])
            } else if module.is_empty() {
                format!("0x{addr:x}")
            } else {
                format!("{module}!0x{addr:x}")
            };
            let mut line: LineW64 = std::mem::zeroed();
            line.size_of_struct = std::mem::size_of::<LineW64>() as u32;
            let mut d32 = 0u32;
            let (file, line_no) = if SymGetLineFromAddrW64(process, addr, &mut d32, &mut line) != 0
                && !line.file_name.is_null()
            {
                let mut n = 0;
                while *line.file_name.add(n) != 0 && n < 4096 {
                    n += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(line.file_name, n));
                (file_of(&name), line.line_number)
            } else {
                (None, 0)
            };
            Frame {
                function,
                module,
                file,
                line: line_no,
            }
        }
    }

    /// The stacks of every thread of process `pid` now (a hang's picture).
    #[cfg(test)]
    pub fn thread_stacks(pid: u32) -> Result<Vec<(u32, Vec<Frame>)>, String> {
        // SAFETY: our own handles; each thread is resumed right after its walk.
        unsafe {
            let process = OpenProcess(0x1F0FFF, 0, pid);
            if process.is_null() {
                return Err(format!("Could not open process {pid}."));
            }
            SymSetOptions(
                SYMOPT_UNDNAME
                    | SYMOPT_DEFERRED_LOADS
                    | SYMOPT_LOAD_LINES
                    | SYMOPT_FAIL_CRITICAL_ERRORS
                    | SYMOPT_NO_PROMPTS,
            );
            if SymInitializeW(process, std::ptr::null(), 1) == 0 {
                CloseHandle(process);
                return Err("SymInitialize failed.".into());
            }
            let mods = modules(pid);
            let mut out = Vec::new();
            for id in thread_ids(pid) {
                let h = OpenThread(
                    THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                    0,
                    id,
                );
                if h.is_null() {
                    continue;
                }
                SuspendThread(h);
                let stack = walk(process, h);
                ResumeThread(h);
                CloseHandle(h);
                out.push((id, stack));
            }
            SymCleanup(process);
            CloseHandle(process);
            let session = 0x5253_5053usize as Handle;
            SymInitializeW(session, std::ptr::null(), 0);
            for (path, base, size) in &mods {
                let w = wide(path);
                SymLoadModuleExW(
                    session,
                    std::ptr::null_mut(),
                    w.as_ptr(),
                    std::ptr::null(),
                    *base,
                    *size,
                    std::ptr::null_mut(),
                    0,
                );
            }
            let r = out
                .into_iter()
                .map(|(id, st)| {
                    (
                        id,
                        st.iter().map(|a| symbolize(session, *a, &mods)).collect(),
                    )
                })
                .collect();
            SymCleanup(session);
            Ok(r)
        }
    }

    pub fn record(
        program: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(String, String)],
        stop: &StopFlag,
        progress: &dyn Fn(Progress),
    ) -> Result<Profile, String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("RUST_BACKTRACE", "1");
        for (k, v) in env {
            cmd.env(k, v);
        }
        crate::workflow::hide_console(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", program.display()))?;
        let pid = child.id();
        progress(Progress::Started(pid));
        let output = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let mut readers = Vec::new();
        for r in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let out = output.clone();
            readers.push(std::thread::spawn(move || {
                let mut r = BufReader::new(r);
                let mut buf = Vec::new();
                loop {
                    buf.clear();
                    match r.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let mut o = out.lock().unwrap();
                            if o.len() < 64 * 1024 {
                                o.push_str(&String::from_utf8_lossy(&buf));
                            }
                        }
                    }
                }
            }));
        }
        let process = child.as_raw_handle() as Handle;
        let started = Instant::now();
        // SAFETY: DbgHelp is used from this thread only, on our child's handle.
        unsafe {
            timeBeginPeriod(1);
            SymSetOptions(
                SYMOPT_UNDNAME
                    | SYMOPT_DEFERRED_LOADS
                    | SYMOPT_LOAD_LINES
                    | SYMOPT_FAIL_CRITICAL_ERRORS
                    | SYMOPT_NO_PROMPTS,
            );
        }
        let mut sym_ready = false;
        let mut threads: HashMap<u32, Thread> = HashMap::new();
        // Each distinct stack once, with how often it was seen (a busy loop repeats a few).
        let mut raw: HashMap<Vec<u64>, u64> = HashMap::new();
        let mut taken: u64 = 0;
        let mut capped = false;
        let mut mods: Vec<Module> = Vec::new();
        let mut tick: u64 = 0;
        let mut exited = false;
        while !exited {
            if stop.stopped() {
                let _ = child.kill();
            }
            if let Ok(Some(_)) = child.try_wait() {
                exited = true;
                break;
            }
            // The program's modules and DbgHelp's view of them (the loader
            // runs at first; DLLs come later).
            if tick.is_multiple_of(50) || !sym_ready {
                let m = modules(pid);
                if !m.is_empty() {
                    mods = m;
                    // SAFETY: as above.
                    unsafe {
                        if !sym_ready {
                            sym_ready = SymInitializeW(process, std::ptr::null(), 1) != 0;
                        } else {
                            SymRefreshModuleList(process);
                        }
                    }
                }
            }
            if tick.is_multiple_of(10) || threads.is_empty() {
                let ids = thread_ids(pid);
                threads.retain(|id, t| {
                    let keep = ids.contains(id);
                    if !keep {
                        // SAFETY: our own handle.
                        unsafe { CloseHandle(t.handle) };
                    }
                    keep
                });
                for id in ids {
                    if let std::collections::hash_map::Entry::Vacant(e) = threads.entry(id) {
                        // SAFETY: plain OpenThread.
                        let h = unsafe {
                            OpenThread(
                                THREAD_SUSPEND_RESUME
                                    | THREAD_GET_CONTEXT
                                    | THREAD_QUERY_INFORMATION,
                                0,
                                id,
                            )
                        };
                        if !h.is_null() {
                            e.insert(Thread {
                                handle: h,
                                cycles: 0,
                            });
                        }
                    }
                }
            }
            if sym_ready {
                for t in threads.values_mut() {
                    let mut c = 0u64;
                    // SAFETY: our handle; the thread is resumed right after.
                    unsafe {
                        // Suspending a thread charges it a few cycles: a
                        // waiting thread stays under the threshold.
                        if QueryThreadCycleTime(t.handle, &mut c) == 0
                            || c.saturating_sub(t.cycles) < MIN_CYCLES
                        {
                            continue; // It waited: not CPU time.
                        }
                        if SuspendThread(t.handle) == u32::MAX {
                            continue;
                        }
                        let stack = walk(process, t.handle);
                        ResumeThread(t.handle);
                        if QueryThreadCycleTime(t.handle, &mut c) != 0 {
                            t.cycles = c;
                        }
                        if !stack.is_empty() {
                            if let Some(n) = raw.get_mut(&stack) {
                                *n += 1;
                                taken += 1;
                            } else if raw.len() < MAX_DISTINCT_STACKS {
                                raw.insert(stack, 1);
                                taken += 1;
                            } else {
                                capped = true;
                            }
                        }
                    }
                }
            }
            tick += 1;
            if tick.is_multiple_of(25) {
                progress(Progress::Samples(taken));
            }
            std::thread::sleep(std::time::Duration::from_millis(INTERVAL_MS));
        }
        let duration = started.elapsed();
        for r in readers {
            let _ = r.join();
        }
        let _ = child.wait();
        // Symbols: the modules DbgHelp saw; any it missed are loaded from
        // their files at the bases they had.
        let mut profile = Profile {
            tool: "built-in sampler".into(),
            program: program.display().to_string(),
            duration,
            interval_ms: INTERVAL_MS as f64,
            ..Default::default()
        };
        // SAFETY: as above.
        unsafe {
            if sym_ready {
                SymCleanup(process);
                // The program has ended: a session of its own reads each
                // module's file (and its PDB) at the base it had.
                let session = 0x5253_5052usize as Handle;
                if SymInitializeW(session, std::ptr::null(), 0) != 0 {
                    for (path, base, size) in &mods {
                        let w = wide(path);
                        SymLoadModuleExW(
                            session,
                            std::ptr::null_mut(),
                            w.as_ptr(),
                            std::ptr::null(),
                            *base,
                            *size,
                            std::ptr::null_mut(),
                            0,
                        );
                    }
                    let mut cache: HashMap<u64, Frame> = HashMap::new();
                    let mut index: HashMap<Frame, u32> = HashMap::new();
                    for (stack, count) in &raw {
                        let frames: Vec<Frame> = stack
                            .iter()
                            .map(|a| {
                                cache
                                    .entry(*a)
                                    .or_insert_with(|| symbolize(session, *a, &mods))
                                    .clone()
                            })
                            .collect();
                        // A thread caught waiting (its wait woke for a moment)
                        // is not CPU time.
                        if frames.first().is_some_and(|f| is_wait(&f.function)) {
                            continue;
                        }
                        profile.add_sample_n(&frames, &mut index, *count);
                    }
                    SymCleanup(session);
                }
            }
            for t in threads.values() {
                CloseHandle(t.handle);
            }
            timeEndPeriod(1);
        }
        profile.output = output.lock().unwrap().clone();
        let _ = exited;
        if capped {
            profile.output.push_str(&format!(
                "\nSampling kept the first {MAX_DISTINCT_STACKS} distinct stacks; new ones were not recorded.\n"
            ));
        }
        if raw.is_empty() {
            return Err(format!(
                "No samples: {} ended before it used the CPU (or its threads could not be read).",
                program.display()
            ));
        }
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A busy loop for [`the_sampler_finds_a_busy_loop`] to profile (run
    /// as a child test process).
    #[test]
    #[ignore = "tool: child program of the Windows sampler test"]
    fn rs_profile_busy_helper() {
        let t0 = std::time::Instant::now();
        let mut x: u64 = 1;
        while t0.elapsed() < Duration::from_millis(1500) {
            x = busy_spin(x);
        }
        println!("busy {x}");
    }

    #[inline(never)]
    fn busy_spin(mut x: u64) -> u64 {
        for i in 0..20_000u64 {
            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(i));
        }
        x
    }

    /// Prints the stacks of process `RS_DUMP_PID` (a diagnostic).
    #[test]
    #[ignore = "tool: prints the stacks of process RS_DUMP_PID (Windows)"]
    fn rs_dump_stacks() {
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(pid) = std::env::var("RS_DUMP_PID")
            .ok()
            .and_then(|p| p.parse().ok())
        {
            for (id, frames) in win::thread_stacks(pid).unwrap() {
                println!("thread {id}");
                for f in frames {
                    println!(
                        "    {} {}:{}",
                        f.function,
                        f.file.map(|p| p.display().to_string()).unwrap_or_default(),
                        f.line
                    );
                }
            }
        }
    }

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    #[test]
    fn recording_is_refused_where_the_sampler_is_not_available() {
        assert!(!available());
        let e = record(
            Path::new("x"),
            &[],
            Path::new("."),
            &[],
            &StopFlag::default(),
            &|_| {},
        )
        .unwrap_err();
        assert!(e.contains("perf"));
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn the_sampler_finds_a_busy_loop() {
        let exe = std::env::current_exe().unwrap();
        let args = vec![
            "--exact".to_string(),
            "profile::sampler::tests::rs_profile_busy_helper".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ];
        let p = record(
            &exe,
            &args,
            Path::new("."),
            &[],
            &StopFlag::default(),
            &|_| {},
        )
        .expect("a profile");
        assert!(p.total() > 20, "only {} samples", p.total());
        let hot = p.hot_functions();
        let busy = hot
            .iter()
            .find(|h| h.function.contains("busy_spin"))
            .unwrap_or_else(|| {
                panic!(
                    "busy_spin not among {:?}",
                    hot.iter()
                        .take(10)
                        .map(|h| (&h.function, h.self_samples))
                        .collect::<Vec<_>>()
                )
            });
        assert!(
            p.percent(busy.total_samples) > 50.0,
            "busy_spin has {}%",
            p.percent(busy.total_samples)
        );
        assert!(
            busy.file
                .as_deref()
                .is_some_and(|f| f.ends_with("sampler.rs")),
            "{:?}",
            busy.file
        );
        assert!(p.output.contains("busy"), "{}", p.output);
    }
}
