//! `AppLifecycle`: restart, restart registration, a panic dialog with a
//! crash report, and the end of the session on Linux.
//!
//! - [`restart`]: starts the program again (with new arguments) and ends
//!   this copy; an `AppInstances` lock is released first so that the new
//!   copy is not turned away.
//! - [`register_restart`]: Windows `RegisterApplicationRestart` (the
//!   system restarts the program after an update reboot, a hang or a
//!   crash reported to Windows Error Reporting); elsewhere `false`.
//! - [`install_panic_dialog`]: a panic on the UI thread (or any thread, if
//!   asked) writes a crash report to `CrashReportFolder` (default: the
//!   `crashes` folder of the program's config folder) and shows a native
//!   message box (Windows `MessageBoxW`; Linux `zenity`/`kdialog` when
//!   installed, else stderr) that offers to restart the program.
//! - `HandleTermSignal` (Unix): `SIGTERM`/`SIGHUP` (the session ending,
//!   `systemctl stop`, `kill`) become `OnQueryEndSession` /
//!   `OnEndSession` of `ApplicationEvents` and end the program, as
//!   `WM_QUERYENDSESSION`/`WM_ENDSESSION` already do on Windows.
//!
//! Single instance with command line forwarding is `AppInstances`
//! (feature `app-services`).

use std::path::PathBuf;
use std::sync::Mutex;

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase};
use crate::event::Event;

/// `OnRestarting`: `args` is what the new copy gets (change it), clear
/// `can_restart` to stay.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestartingArgs {
    pub args: Vec<String>,
    pub can_restart: bool,
}

/// How [`install_panic_dialog`] behaves.
#[derive(Clone, Debug, PartialEq)]
pub struct PanicDialogOptions {
    /// The message box's title (empty: the program's name).
    pub title: String,
    /// Where crash reports go (empty: `<config folder>/crashes`).
    pub report_folder: String,
    /// Offer to start the program again.
    pub offer_restart: bool,
    /// Also for panics of other threads (default: the installing thread,
    /// the UI thread, only).
    pub all_threads: bool,
    /// Show the dialog (off: write the report only).
    pub show_dialog: bool,
}

impl Default for PanicDialogOptions {
    fn default() -> Self {
        PanicDialogOptions {
            title: String::new(),
            report_folder: String::new(),
            offer_restart: true,
            all_threads: false,
            show_dialog: true,
        }
    }
}

struct PanicConfig {
    options: PanicDialogOptions,
    ui_thread: std::thread::ThreadId,
}

static PANIC: Mutex<Option<PanicConfig>> = Mutex::new(None);
static HOOK_INSTALLED: std::sync::Once = std::sync::Once::new();
static LAST_REPORT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The default crash report folder: `crashes` in the program's config
/// folder.
pub fn default_crash_folder() -> PathBuf {
    crate::extra::appstorage::get_app_config_dir(false).join("crashes")
}

/// The crash report written by the last panic of this process, if any.
pub fn last_crash_report() -> Option<PathBuf> {
    LAST_REPORT.lock().ok().and_then(|l| l.clone())
}

/// Installs (or reconfigures) the panic dialog. The previous panic hook
/// still runs first (the message on stderr). Call it on the UI thread.
pub fn install_panic_dialog(options: PanicDialogOptions) {
    if let Ok(mut p) = PANIC.lock() {
        *p = Some(PanicConfig {
            options,
            ui_thread: std::thread::current().id(),
        });
    }
    HOOK_INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            panic_hook(info);
        }));
    });
}

/// Turns the panic dialog off (the hook stays, doing nothing).
pub fn remove_panic_dialog() {
    if let Ok(mut p) = PANIC.lock() {
        *p = None;
    }
}

/// The text of a crash report for `message` at `location`.
pub fn crash_report_text(message: &str, location: &str, thread: &str, backtrace: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!(
        "Program: {}\nVersion: {}\nTime (Unix seconds): {secs}\nThread: {thread}\nLocation: {location}\nMessage: {message}\n\nBacktrace:\n{backtrace}\n",
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        option_env!("CARGO_PKG_VERSION").unwrap_or(""),
    )
}

fn panic_hook(info: &std::panic::PanicHookInfo<'_>) {
    let (options, ui) = match PANIC.lock() {
        Ok(p) => match p.as_ref() {
            Some(c) => (c.options.clone(), c.ui_thread),
            None => return,
        },
        Err(_) => return,
    };
    let current = std::thread::current();
    // Caught by the message loop or a window procedure (`ccl::fault`): the
    // program goes on, so a report without a dialog, and not the same one
    // over and over (a handler that panics at every paint).
    let recovered = crate::fault::catching();
    if !recovered && !options.all_threads && current.id() != ui {
        return;
    }
    let message = crate::fault::panic_message(info.payload());
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_default();
    if recovered && !first_recovered_at(&location) {
        return;
    }
    let backtrace = std::backtrace::Backtrace::force_capture().to_string();
    let mut text = crash_report_text(
        &message,
        &location,
        current.name().unwrap_or("?"),
        &backtrace,
    );
    if recovered {
        text.insert_str(0, "Recovered: the program caught this panic and went on.\n");
    }
    let folder = if options.report_folder.is_empty() {
        default_crash_folder()
    } else {
        PathBuf::from(&options.report_folder)
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let kind = if recovered { "recovered" } else { "crash" };
    let mut file = folder.join(format!("{kind}-{secs}-{}.txt", std::process::id()));
    for n in 2..100 {
        if !file.exists() {
            break;
        }
        file = folder.join(format!("{kind}-{secs}-{}-{n}.txt", std::process::id()));
    }
    let saved = std::fs::create_dir_all(&folder)
        .and_then(|_| std::fs::write(&file, &text))
        .is_ok();
    if saved && let Ok(mut l) = LAST_REPORT.lock() {
        *l = Some(file.clone());
    }
    if !options.show_dialog || recovered {
        return;
    }
    let title = if options.title.is_empty() {
        crate::extra::appstorage::application_name()
    } else {
        options.title.clone()
    };
    let (body, ask) = panic_dialog_text(
        current.id() == ui,
        &message,
        &location,
        saved.then_some(file.as_path()),
        options.offer_restart,
    );
    if native_error_box(&title, &body, ask) && ask {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let Ok(exe) = std::env::current_exe()
            && std::process::Command::new(exe).args(args).spawn().is_ok()
        {
            // The program is going down anyway: leave at once, which frees the single-instance lock
            // for the new copy and stops this one from running on (CCLCORE-13).
            std::process::exit(1);
        }
    }
}

/// The text of the panic dialog, and whether it asks to start the program again.  A panic of a worker
/// thread does not end the program: it says so and asks nothing (a "yes" would start a second copy beside
/// the one still running).
fn panic_dialog_text(
    on_ui: bool,
    message: &str,
    location: &str,
    saved: Option<&std::path::Path>,
    offer_restart: bool,
) -> (String, bool) {
    let ask = on_ui && offer_restart;
    let mut body = if on_ui {
        format!("The program stopped because of an internal error.\n\n{message}\n{location}")
    } else {
        format!(
            "A background task failed because of an internal error. The program keeps running, but may not work correctly.\n\n{message}\n{location}"
        )
    };
    if let Some(file) = saved {
        body.push_str(&format!("\n\nA report was saved to:\n{}", file.display()));
    }
    if ask {
        body.push_str("\n\nStart the program again?");
    }
    (body, ask)
}

/// Whether a recovered panic at `location` gets a report: the first at
/// each place, and at most 20 in all per run.
fn first_recovered_at(location: &str) -> bool {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else {
        return false;
    };
    if seen.len() >= 20 || seen.iter().any(|l| l == location) {
        return false;
    }
    seen.push(location.to_string());
    true
}

/// Shows an error message box; with `ask`, returns whether the user said
/// yes.
fn native_error_box(title: &str, body: &str, ask: bool) -> bool {
    #[cfg(windows)]
    {
        #[link(name = "user32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn MessageBoxW(
                hwnd: *mut std::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                kind: u32,
            ) -> i32;
        }
        let w = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (t, b) = (w(title), w(body));
        // MB_ICONERROR | MB_SYSTEMMODAL | MB_SETFOREGROUND, MB_YESNO when asking.
        let kind = 0x10 | 0x1000 | 0x10000 | if ask { 0x4 } else { 0 };
        let r = unsafe { MessageBoxW(std::ptr::null_mut(), b.as_ptr(), t.as_ptr(), kind) };
        r == 6
    }
    #[cfg(not(windows))]
    {
        let tools: [(&str, Vec<String>); 2] = if ask {
            [
                (
                    "zenity",
                    vec![
                        "--question".into(),
                        "--icon-name=dialog-error".into(),
                        "--no-markup".into(),
                        format!("--title={title}"),
                        format!("--text={body}"),
                    ],
                ),
                (
                    "kdialog",
                    vec![
                        "--title".into(),
                        title.into(),
                        "--yesno".into(),
                        body.into(),
                    ],
                ),
            ]
        } else {
            [
                (
                    "zenity",
                    vec![
                        "--error".into(),
                        "--no-markup".into(),
                        format!("--title={title}"),
                        format!("--text={body}"),
                    ],
                ),
                (
                    "kdialog",
                    vec![
                        "--title".into(),
                        title.into(),
                        "--error".into(),
                        body.into(),
                    ],
                ),
            ]
        };
        if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
            for (tool, args) in tools {
                if let Ok(s) = std::process::Command::new(tool).args(&args).status() {
                    return s.success();
                }
            }
        }
        eprintln!("{title}: {body}");
        false
    }
}

/// `RegisterApplicationRestart`: Windows starts the program again with
/// `args` after an update reboot, a hang or a crash (after it ran for 60
/// s). `false` where there is no such service or it failed.
pub fn register_restart(args: &[String]) -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn RegisterApplicationRestart(cmd: *const u16, flags: u32) -> i32;
        }
        let cmd = quote_args(args);
        let w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterApplicationRestart(w.as_ptr(), 0) >= 0 }
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        false
    }
}

/// `args` as one Windows command line (quoted where needed).
/// The rules `CommandLineToArgvW` reads back: backslashes are literal
/// except before a quote, where they are doubled (and the quote escaped),
/// as are the ones before the closing quote.
pub fn quote_args(args: &[String]) -> String {
    let mut out = String::new();
    for a in args {
        if !out.is_empty() {
            out.push(' ');
        }
        if !a.is_empty() && !a.contains([' ', '\t', '\n', '\u{b}', '"']) {
            out.push_str(a);
            continue;
        }
        out.push('"');
        let mut slashes = 0;
        for c in a.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                    out.push('"');
                    slashes = 0;
                }
                _ => {
                    out.extend(std::iter::repeat_n('\\', slashes));
                    out.push(c);
                    slashes = 0;
                }
            }
        }
        out.extend(std::iter::repeat_n('\\', slashes * 2));
        out.push('"');
    }
    out
}

/// Starts the program again with `args` and ends this copy (the forms
/// close as for `Terminate`). Single-instance locks (`AppInstances`) are
/// released first. Returns the error when the new copy could not start
/// (this copy then keeps running).
pub fn restart(app: &mut App, args: &[String]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    #[cfg(feature = "app-services")]
    {
        let ids: Vec<_> = app
            .registry
            .iter()
            .filter(|(_, c)| c.downcast_ref::<crate::extra::AppInstances>().is_some())
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            if let Some(i) = app.get_mut::<crate::extra::AppInstances>(id) {
                i.release();
            }
        }
    }
    std::process::Command::new(exe).args(args).spawn()?;
    app.terminate();
    Ok(())
}

// ---- fatal exceptions -------------------------------------------------------

/// Installs a handler for what a panic hook never sees: a stack overflow,
/// an access violation, an exception escaping a window procedure
/// (`STATUS_FATAL_USER_CALLBACK_EXCEPTION`).  On Windows it writes a
/// minidump (`crash-<time>-<pid>.dmp`, through `dbghelp.dll`, loaded now)
/// and a short text report (`crash-<time>-<pid>.txt`) into `folder`;
/// Windows Error Reporting runs after it as before.  A thread started now
/// writes them, so a thread whose stack overflowed needs almost no stack of
/// its own.  Call it on the UI thread (which also keeps 64 KB of stack for
/// the handler).  `false` where there is no such handler or it could not be
/// set up.
pub fn install_crash_handler(folder: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        seh::install(folder)
    }
    #[cfg(not(windows))]
    {
        let _ = folder;
        false
    }
}

/// Crash reports (`crash-*.txt`) in `folder` written since the last call
/// (by an earlier run that crashed), newest first.  The call marks them
/// seen (`folder/.seen`); the first call ever only marks.
pub fn unseen_crash_reports(folder: &std::path::Path) -> Vec<PathBuf> {
    let marker = folder.join(".seen");
    let seen = std::fs::metadata(&marker).and_then(|m| m.modified()).ok();
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("crash-") && name.ends_with(".txt")) {
                return None;
            }
            let t = e.metadata().and_then(|m| m.modified()).ok()?;
            seen.is_some_and(|s| t > s).then(|| (t, e.path()))
        })
        .collect();
    found.sort_by_key(|e| std::cmp::Reverse(e.0));
    if !found.is_empty() || seen.is_none() {
        let _ = std::fs::create_dir_all(folder);
        if let Err(e) = std::fs::write(&marker, b"") {
            eprintln!("ccl: could not write {}: {e}", marker.display());
        }
    }
    found.into_iter().map(|(_, p)| p).collect()
}

/// REL-31: deletes all but the newest `keep` crash reports (`crash-<secs>-<pid>.txt` and its `.dmp`) in `folder`,
/// and every report older than `max_age`.  Errors are ignored.  Call it at start-up, never from the fault handler.
pub fn prune_crash_reports(folder: &std::path::Path, keep: usize, max_age: std::time::Duration) {
    use std::collections::HashMap;
    // stem -> (newest modification time, files)
    let mut groups: HashMap<String, (std::time::SystemTime, Vec<PathBuf>)> = HashMap::new();
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = e.path();
        let (Some(stem), Some(ext)) = (
            path.file_stem().and_then(|s| s.to_str()),
            path.extension().and_then(|s| s.to_str()),
        ) else {
            continue;
        };
        if !stem.starts_with("crash-") || !(ext == "txt" || ext == "dmp") {
            continue;
        }
        let Ok(t) = e.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        let g = groups
            .entry(stem.to_string())
            .or_insert((std::time::UNIX_EPOCH, Vec::new()));
        g.0 = g.0.max(t);
        g.1.push(path);
    }
    let mut ordered: Vec<(std::time::SystemTime, Vec<PathBuf>)> = groups.into_values().collect();
    ordered.sort_by_key(|g| std::cmp::Reverse(g.0));
    let now = std::time::SystemTime::now();
    for (i, (t, files)) in ordered.into_iter().enumerate() {
        let old = now.duration_since(t).is_ok_and(|age| age > max_age);
        if i >= keep || old {
            for f in files {
                let _ = std::fs::remove_file(f);
            }
        }
    }
}

#[cfg(windows)]
mod seh {
    use std::ffi::c_void;
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

    #[repr(C)]
    struct ExceptionRecord {
        code: u32,
        flags: u32,
        record: *mut ExceptionRecord,
        address: *mut c_void,
        parameters: u32,
        information: [usize; 15],
    }

    #[repr(C)]
    struct ExceptionPointers {
        record: *mut ExceptionRecord,
        context: *mut c_void,
    }

    /// `MINIDUMP_EXCEPTION_INFORMATION` (4-byte packing, as dbghelp.h).
    #[repr(C, packed(4))]
    struct MinidumpExceptionInformation {
        thread_id: u32,
        pointers: *mut ExceptionPointers,
        client_pointers: i32,
    }

    type Filter = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;
    type MiniDumpWriteDumpFn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *mut c_void,
        u32,
        *const MinidumpExceptionInformation,
        *const c_void,
        *const c_void,
    ) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AddVectoredExceptionHandler(first: u32, handler: Filter) -> *mut c_void;
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn SetThreadStackGuarantee(size: *mut u32) -> i32;
        fn CreateEventW(
            attrs: *const c_void,
            manual: i32,
            initial: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn SetEvent(event: *mut c_void) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentProcess() -> *mut c_void;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attrs: *const c_void,
            disposition: u32,
            flags: u32,
            template: *mut c_void,
        ) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            buf: *const u8,
            len: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, len: u32) -> u32;
        fn GetSystemTimeAsFileTime(time: *mut u64);
    }

    const STATUS_STACK_OVERFLOW: u32 = 0xC000_00FD;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
    const INVALID_HANDLE: *mut c_void = usize::MAX as *mut c_void;

    /// The folder as UTF-16 with a trailing backslash (no NUL).
    static FOLDER: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    static DUMP: AtomicUsize = AtomicUsize::new(0);
    static REQUEST: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static DONE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static POINTERS: AtomicPtr<ExceptionPointers> = AtomicPtr::new(std::ptr::null_mut());
    static THREAD: AtomicU32 = AtomicU32::new(0);
    static WRITER: AtomicU32 = AtomicU32::new(0);
    static FIRED: AtomicBool = AtomicBool::new(false);
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static PREVIOUS: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn install(folder: &std::path::Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let mut guarantee: u32 = 64 * 1024;
        // SAFETY: an in/out size.
        unsafe { SetThreadStackGuarantee(&mut guarantee) };
        if INSTALLED.swap(true, Ordering::AcqRel) {
            return true;
        }
        if std::fs::create_dir_all(folder).is_err() {
            INSTALLED.store(false, Ordering::Release);
            return false;
        }
        let mut path: Vec<u16> = folder.as_os_str().encode_wide().collect();
        if path.last() != Some(&(b'\\' as u16)) {
            path.push(b'\\' as u16);
        }
        let _ = FOLDER.set(path);
        unsafe {
            let name: Vec<u16> = "dbghelp.dll\0".encode_utf16().collect();
            // LOAD_LIBRARY_SEARCH_SYSTEM32: the system's dbghelp, loaded now
            // (not under a crash, when the loader lock may be held).
            let dbghelp = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), 0x800);
            if !dbghelp.is_null() {
                DUMP.store(
                    GetProcAddress(dbghelp, c"MiniDumpWriteDump".as_ptr().cast()) as usize,
                    Ordering::Release,
                );
            }
            REQUEST.store(
                CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()),
                Ordering::Release,
            );
            DONE.store(
                CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()),
                Ordering::Release,
            );
        }
        if REQUEST.load(Ordering::Acquire).is_null() || DONE.load(Ordering::Acquire).is_null() {
            INSTALLED.store(false, Ordering::Release);
            return false;
        }
        if std::thread::Builder::new()
            .name("crash-report".into())
            .stack_size(512 * 1024)
            .spawn(writer)
            .is_err()
        {
            INSTALLED.store(false, Ordering::Release);
            return false;
        }
        unsafe {
            // First: before the default handlers (std's stack overflow
            // message runs after it).
            AddVectoredExceptionHandler(1, vectored);
            if let Some(p) = SetUnhandledExceptionFilter(Some(unhandled)) {
                PREVIOUS.store(p as usize, Ordering::Release);
            }
        }
        true
    }

    /// First chance: only a stack overflow (never recovered from, and in a
    /// window procedure it reaches no filter as itself).
    unsafe extern "system" fn vectored(info: *mut ExceptionPointers) -> i32 {
        unsafe {
            if !info.is_null()
                && !(*info).record.is_null()
                && (*(*info).record).code == STATUS_STACK_OVERFLOW
            {
                report(info);
            }
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    /// Last chance: whatever nothing handled.
    unsafe extern "system" fn unhandled(info: *mut ExceptionPointers) -> i32 {
        unsafe {
            report(info);
            let p = PREVIOUS.load(Ordering::Acquire);
            if p != 0 {
                let previous: Filter = std::mem::transmute::<usize, Filter>(p);
                return previous(info);
            }
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    /// Hands the exception to the writer thread and waits for it (with
    /// almost no stack: no allocation, no formatting here).
    unsafe fn report(info: *mut ExceptionPointers) {
        unsafe {
            let me = GetCurrentThreadId();
            if me == WRITER.load(Ordering::Acquire) || FIRED.swap(true, Ordering::AcqRel) {
                return;
            }
            let (request, done) = (
                REQUEST.load(Ordering::Acquire),
                DONE.load(Ordering::Acquire),
            );
            POINTERS.store(info, Ordering::Release);
            THREAD.store(me, Ordering::Release);
            SetEvent(request);
            WaitForSingleObject(done, 30_000);
        }
    }

    fn writer() {
        unsafe {
            WRITER.store(GetCurrentThreadId(), Ordering::Release);
            if WaitForSingleObject(REQUEST.load(Ordering::Acquire), u32::MAX) != 0 {
                return;
            }
            write_files();
            SetEvent(DONE.load(Ordering::Acquire));
        }
    }

    /// A fixed buffer to format into (the heap may be what broke).
    struct Buf<const N: usize> {
        bytes: [u8; N],
        len: usize,
    }
    impl<const N: usize> std::fmt::Write for Buf<N> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            let n = s.len().min(N - self.len);
            self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            Ok(())
        }
    }

    /// `folder\crash-<secs>-<pid>.<ext>` as a NUL-terminated UTF-16 path.
    fn file_name(secs: u64, pid: u32, ext: &str, out: &mut [u16; 1024]) -> bool {
        let Some(folder) = FOLDER.get() else {
            return false;
        };
        let mut name: Buf<64> = Buf {
            bytes: [0; 64],
            len: 0,
        };
        let _ = write!(name, "crash-{secs}-{pid}.{ext}");
        if folder.len() + name.len + 1 > out.len() {
            return false;
        }
        out[..folder.len()].copy_from_slice(folder);
        for (i, b) in name.bytes[..name.len].iter().enumerate() {
            out[folder.len() + i] = *b as u16;
        }
        out[folder.len() + name.len] = 0;
        true
    }

    fn describe(code: u32) -> &'static str {
        match code {
            0xC000_00FD => "stack overflow",
            0xC000_0005 => "access violation",
            0xC000_041D => {
                "an exception escaped a window procedure (fatal user callback exception)"
            }
            0xC000_0374 => "heap corruption",
            0xC000_0409 => "stack buffer overrun / fast fail",
            0xC000_001D => "illegal instruction",
            0xC000_0094 => "integer division by zero",
            0x8000_0003 => "breakpoint",
            _ => "unhandled exception",
        }
    }

    unsafe fn write_files() {
        unsafe {
            let info = POINTERS.load(Ordering::Acquire);
            let thread = THREAD.load(Ordering::Acquire);
            let pid = GetCurrentProcessId();
            let mut ft = 0u64;
            GetSystemTimeAsFileTime(&mut ft);
            let secs = ft.saturating_sub(116_444_736_000_000_000) / 10_000_000;
            let (code, address) = if !info.is_null() && !(*info).record.is_null() {
                ((*(*info).record).code, (*(*info).record).address)
            } else {
                (0, std::ptr::null_mut())
            };
            let mut path = [0u16; 1024];
            // The minidump: threads, their stacks and the memory they point at.
            let mut dumped = false;
            let dump = DUMP.load(Ordering::Acquire);
            if dump != 0 && file_name(secs, pid, "dmp", &mut path) {
                let f = CreateFileW(
                    path.as_ptr(),
                    0x4000_0000,
                    0,
                    std::ptr::null(),
                    2,
                    0x80,
                    std::ptr::null_mut(),
                );
                if f != INVALID_HANDLE {
                    let write: MiniDumpWriteDumpFn =
                        std::mem::transmute::<usize, MiniDumpWriteDumpFn>(dump);
                    let exception = MinidumpExceptionInformation {
                        thread_id: thread,
                        pointers: info,
                        client_pointers: 0,
                    };
                    // MiniDumpWithIndirectlyReferencedMemory | WithUnloadedModules | WithThreadInfo
                    dumped = write(
                        GetCurrentProcess(),
                        pid,
                        f,
                        0x40 | 0x20 | 0x1000,
                        if info.is_null() {
                            std::ptr::null()
                        } else {
                            &exception
                        },
                        std::ptr::null(),
                        std::ptr::null(),
                    ) != 0;
                    CloseHandle(f);
                }
            }
            let mut text: Buf<4096> = Buf {
                bytes: [0; 4096],
                len: 0,
            };
            let _ = writeln!(
                text,
                "The program crashed: exception 0x{code:08X} ({}) at {address:p}",
                describe(code)
            );
            let mut module = std::ptr::null_mut();
            // GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | UNCHANGED_REFCOUNT
            if !address.is_null()
                && GetModuleHandleExW(0x4 | 0x2, address as *const u16, &mut module) != 0
            {
                let mut name = [0u16; 520];
                let n = GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) as usize;
                let _ = text.write_str("In: ");
                for c in char::decode_utf16(name[..n.min(name.len())].iter().copied()) {
                    let _ = text.write_char(c.unwrap_or('?'));
                }
                let _ = writeln!(text, "+0x{:x}", address as usize - module as usize);
            }
            let _ = writeln!(
                text,
                "Thread: {thread}\nProcess: {pid}\nTime (Unix seconds): {secs}"
            );
            if code == STATUS_STACK_OVERFLOW || code == 0xC000_041D {
                let _ = writeln!(
                    text,
                    "A stack overflow (or an exception in a window procedure) is most often a message recursion: a handler that sends a message that comes back to it."
                );
            }
            if dumped {
                let _ = writeln!(
                    text,
                    "Minidump: crash-{secs}-{pid}.dmp (next to this file; open it in Visual Studio or WinDbg).\nThe .dmp file contains a copy of parts of this program's memory and may include passwords or keys you typed. Review it before sharing."
                );
            } else {
                let _ = writeln!(text, "No minidump could be written.");
            }
            if file_name(secs, pid, "txt", &mut path) {
                let f = CreateFileW(
                    path.as_ptr(),
                    0x4000_0000,
                    0,
                    std::ptr::null(),
                    2,
                    0x80,
                    std::ptr::null_mut(),
                );
                if f != INVALID_HANDLE {
                    let mut written = 0u32;
                    WriteFile(
                        f,
                        text.bytes.as_ptr(),
                        text.len as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    CloseHandle(f);
                }
            }
        }
    }
}

// ---- SIGTERM / SIGHUP (Unix) ----------------------------------------------

#[cfg(unix)]
mod term {
    use std::io::{Read, Write};
    use std::os::fd::FromRawFd;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

    unsafe extern "C" {
        fn pipe(fds: *mut i32) -> i32;
        fn fcntl(fd: i32, cmd: i32, arg: i32) -> i32;
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
        fn _exit(code: i32) -> !;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        fn __errno_location() -> *mut i32;
        #[cfg(target_os = "macos")]
        fn __error() -> *mut i32;
    }

    /// The thread's `errno` (CCLCORE-25: the handler must not change it).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe fn errno_ptr() -> Option<*mut i32> {
        Some(unsafe { __errno_location() })
    }
    #[cfg(target_os = "macos")]
    unsafe fn errno_ptr() -> Option<*mut i32> {
        Some(unsafe { __error() })
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
    unsafe fn errno_ptr() -> Option<*mut i32> {
        None
    }

    static WRITE_FD: AtomicI32 = AtomicI32::new(-1);
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    /// Whether a signal already asked the program to end.
    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(sig: i32) {
        // A program that did not end on the first signal (its UI thread busy or hung) ends on
        // the second at once, as without the handler (`_exit` is async-signal-safe).
        if ASKED.swap(true, Ordering::Relaxed) {
            unsafe { _exit(128 + sig) };
        }
        let fd = WRITE_FD.load(Ordering::Relaxed);
        let errno = unsafe { errno_ptr() };
        let saved = errno.map(|p| unsafe { *p });
        if fd >= 0 {
            // write is async-signal-safe (and File::write allocates nothing); the descriptor stays open.
            let mut pipe = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
            let _ = pipe.write(b"t");
        }
        if let (Some(p), Some(v)) = (errno, saved) {
            unsafe { *p = v };
        }
    }

    /// Routes SIGTERM and SIGHUP to the UI thread as the end of the
    /// session.
    pub(super) fn install(sender: crate::app::AppSender) {
        INSTALLED.call_once(|| unsafe {
            let mut fds = [0i32; 2];
            if pipe(fds.as_mut_ptr()) != 0 {
                return;
            }
            // CCLCORE-25: children the program starts do not inherit the pipe (F_SETFD, FD_CLOEXEC).
            fcntl(fds[0], 2, 1);
            fcntl(fds[1], 2, 1);
            WRITE_FD.store(fds[1], Ordering::Relaxed);
            let rd = fds[0];
            let mut reader = std::fs::File::from_raw_fd(rd);
            std::thread::spawn(move || {
                let mut b = [0u8; 1];
                while matches!(reader.read(&mut b), Ok(1)) {
                    sender.queue(|app| {
                        app.handle_input(crate::widgetset::InputEvent::QueryEndSession);
                        app.handle_input(crate::widgetset::InputEvent::EndSession);
                    });
                }
            });
            signal(15, on_signal); // SIGTERM
            signal(1, on_signal); // SIGHUP
        });
    }
}

/// Unix: `SIGTERM`/`SIGHUP` end the session (`OnQueryEndSession`, then
/// `OnEndSession`, then the program ends); a second signal ends the program at once.
/// Nothing elsewhere.
pub fn handle_term_signals(app: &App) {
    #[cfg(unix)]
    term::install(app.sender());
    #[cfg(not(unix))]
    let _ = app;
}

// ---- the component -----------------------------------------------------------

/// `AppLifecycle`: drop it on the main form to get the panic dialog,
/// restart registration and, on Unix, the end of the session by signal.
pub struct AppLifecycle {
    pub(crate) base: ComponentBase,
    pub(crate) panic_dialog: bool,
    pub(crate) panic_all_threads: bool,
    pub(crate) offer_restart: bool,
    pub(crate) restart_on_crash: bool,
    pub(crate) restart_args: Vec<String>,
    pub(crate) crash_report_folder: String,
    pub(crate) handle_term_signal: bool,
    registered: bool,
    pub on_restarting: Event<RestartingArgs>,
}

impl std::fmt::Debug for AppLifecycle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AppLifecycle(panic_dialog={}, restart_on_crash={})",
            self.panic_dialog, self.restart_on_crash
        )
    }
}

impl Default for AppLifecycle {
    fn default() -> Self {
        AppLifecycle {
            base: ComponentBase::default(),
            panic_dialog: true,
            panic_all_threads: false,
            offer_restart: true,
            restart_on_crash: false,
            restart_args: Vec::new(),
            crash_report_folder: String::new(),
            handle_term_signal: true,
            registered: false,
            on_restarting: Event::new(),
        }
    }
}

crate::impl_component!(AppLifecycle, class = "AppLifecycle", base = base);

impl AppLifecycle {
    crate::property! {
        /// `PanicDialog`: a panic shows a message box and saves a report.
        panic_dialog, set_panic_dialog: bool;
        /// `PanicAllThreads`: worker thread panics too.
        panic_all_threads, set_panic_all_threads: bool;
        /// `OfferRestart`: the panic dialog asks whether to start again.
        offer_restart, set_offer_restart: bool;
        /// `RestartOnCrash`: register with the system for a restart
        /// (Windows `RegisterApplicationRestart`).
        restart_on_crash, set_restart_on_crash: bool;
        /// `CrashReportFolder`: where reports go (empty: the default).
        crash_report_folder, set_crash_report_folder: String;
        /// `HandleTermSignal`: Unix SIGTERM/SIGHUP end the session.
        handle_term_signal, set_handle_term_signal: bool;
    }
    /// `RestartArgs`: the command line the system restarts with.
    pub fn restart_args(&self) -> &[String] {
        &self.restart_args
    }
    pub fn set_restart_args(&mut self, v: Vec<String>) {
        self.restart_args = v;
    }
    /// Whether `RestartOnCrash` registered successfully.
    pub fn registered(&self) -> bool {
        self.registered
    }

    /// The options [`install_panic_dialog`] gets from the properties.
    pub fn panic_options(&self, app: &App) -> PanicDialogOptions {
        PanicDialogOptions {
            title: app.title.clone(),
            report_folder: self.crash_report_folder.clone(),
            offer_restart: self.offer_restart,
            all_threads: self.panic_all_threads,
            show_dialog: true,
        }
    }

    /// Applies the properties: what `Loaded` does at run time.
    pub fn apply(&mut self, app: &mut App) {
        if self.panic_dialog {
            install_panic_dialog(self.panic_options(app));
        }
        if self.restart_on_crash {
            self.registered = register_restart(&self.restart_args);
        }
        if self.handle_term_signal {
            handle_term_signals(app);
        }
    }

    /// `Restart`: fires `OnRestarting`, then [`restart`] with `args`
    /// (empty: this copy's own arguments). `Ok(false)`: a handler said no.
    pub fn restart(&mut self, app: &mut App, args: Option<Vec<String>>) -> std::io::Result<bool> {
        let args = args.unwrap_or_else(|| std::env::args().skip(1).collect());
        let mut a = RestartingArgs {
            args,
            can_restart: true,
        };
        crate::fire!(self.on_restarting, app, self, &mut a);
        if !a.can_restart {
            return Ok(false);
        }
        restart(app, &a.args).map(|_| true)
    }
}

impl Component for AppLifecycle {
    fn loaded(&mut self, app: &mut App) {
        if !self.base.is_designing() {
            self.apply(app);
        }
    }
}

crate::published! {
    impl AppLifecycle {
        @base base;
        PanicDialog: Bool (panic_dialog, set_panic_dialog);
        PanicAllThreads: Bool (panic_all_threads, set_panic_all_threads);
        OfferRestart: Bool (offer_restart, set_offer_restart);
        RestartOnCrash: Bool (restart_on_crash, set_restart_on_crash);
        RestartArgs: Strings { get(s) s.restart_args.clone(); set(s, v) s.set_restart_args(v); }
        #[meta(editor = "folder")] CrashReportFolder: Str { get(s) s.crash_report_folder.clone(); set(s, v) s.set_crash_report_folder(v); }
        HandleTermSignal: Bool (handle_term_signal, set_handle_term_signal);
        OnRestarting: Event (on_restarting);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<AppLifecycle>();
    crate::event::register_args_type::<RestartingArgs>("ccl::lifecycle::RestartingArgs");
}

#[cfg(test)]
mod tests {
    #[test]
    fn prune_keeps_the_newest_pairs() {
        use std::time::{Duration, SystemTime};
        let dir = std::env::temp_dir().join(format!("ccl-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for (n, age_days) in [(1u32, 1u64), (2, 2), (3, 3), (4, 200)] {
            for ext in ["txt", "dmp"] {
                let f = std::fs::File::create(dir.join(format!("crash-{n}-9.{ext}"))).unwrap();
                f.set_modified(now - Duration::from_secs(age_days * 86_400))
                    .unwrap();
            }
        }
        std::fs::write(dir.join("other.txt"), b"x").unwrap();
        super::prune_crash_reports(&dir, 2, Duration::from_secs(90 * 86_400));
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            left,
            [
                "crash-1-9.dmp",
                "crash-1-9.txt",
                "crash-2-9.dmp",
                "crash-2-9.txt",
                "other.txt"
            ]
        );
    }

    // Ticket CCLCORE-13.
    #[test]
    fn a_worker_panic_asks_no_restart() {
        use super::panic_dialog_text;
        let (body, ask) = panic_dialog_text(false, "m", "f.rs:1:1", None, true);
        assert!(!ask && !body.contains("Start the program again?"), "{body}");
        assert!(body.contains("keeps running"));
        let (body, ask) = panic_dialog_text(true, "m", "f.rs:1:1", None, true);
        assert!(ask && body.contains("Start the program again?"));
        let (_, ask) = panic_dialog_text(true, "m", "", None, false);
        assert!(!ask);
    }

    use super::quote_args;

    #[test]
    fn quoting_doubles_backslashes_before_quotes() {
        let q = |a: &[&str]| quote_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(q(&[r"C:\My Dir\", "x"]), r#""C:\My Dir\\" x"#);
        assert_eq!(q(&[r#"a\"b c"#]), r#""a\\\"b c""#);
        assert_eq!(q(&[r"C:\plain\path"]), r"C:\plain\path");
        assert_eq!(q(&[r"a\b c"]), r#""a\b c""#);
    }
}
