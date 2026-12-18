//! What a program does first, before it has an [`App`](crate::app::App):
//! attach to the console it was started from, ask for per-monitor DPI
//! awareness, and keep a second copy from starting.
//!
//! ```no_run
//! use ccl::startup;
//!
//! fn main() {
//!     if std::env::args().any(|a| a == "--script") {
//!         startup::attach_console();
//!     }
//!     startup::set_dpi_awareness();
//!     let Some(_one) = startup::single_instance("MyProgram") else { return };
//!     // ... App::new, forms, app.run() ...
//! }
//! ```
//!
//! Everything here is a no-op off Windows (a console program already has
//! its terminal; DPI is the widgetset's business there) and never fails
//! the start: the functions say whether they did something.

/// For a windowed program (`windows_subsystem = "windows"`) started from a
/// console with output options (`program --script ...` in cmd or
/// PowerShell): attaches to that console so that standard output and
/// error show there, as a console program's would.  Does nothing when the
/// output already goes somewhere (a pipe, a file).  Returns whether it
/// attached.
pub fn attach_console() -> bool {
    #[cfg(windows)]
    {
        win::attach_console()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// What a windowed program does to get a console for a terminal front end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachPlan {
    /// The process already has a console (or the platform needs none).
    Keep,
    /// Attach to the parent process's console.
    AttachParent,
}

/// The decision of [`attach_parent_console`]: attach only when there is no console yet.
pub fn attach_plan(has_console: bool) -> AttachPlan {
    if has_console {
        AttachPlan::Keep
    } else {
        AttachPlan::AttachParent
    }
}

/// For a windowed program that runs a terminal front end (`--widgetset=tui`): makes sure the process has a console,
/// attaching to the parent's when it has none.  Unlike [`attach_console`] it also works when the standard handles were
/// inherited (from a launcher): the handles are not enough, crossterm opens the console itself.  Returns whether the
/// process now has a console (always true off Windows).
pub fn attach_parent_console() -> bool {
    #[cfg(windows)]
    {
        win::attach_parent_console()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Asks for the DPI awareness [`crate::dpi::dpi_awareness`] names (per
/// monitor by default), so that windows are drawn at the screen's own
/// resolution and not stretched.  The Win32 widgetset does the same when
/// it is made; a program that shows something earlier (a
/// [`SplashScreen`](crate::splash::SplashScreen)) calls this first.  A
/// manifest that sets the awareness wins, and the call is then refused.
/// Returns whether the process is now aware.
pub fn set_dpi_awareness() -> bool {
    #[cfg(windows)]
    {
        win::set_dpi_awareness()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Held for as long as this is the program's only copy; dropping it lets
/// the next one start.
#[derive(Debug)]
pub struct SingleInstance {
    #[cfg(windows)]
    handle: usize,
}

#[cfg(windows)]
impl Drop for SingleInstance {
    fn drop(&mut self) {
        win::close_handle(self.handle);
    }
}

/// Claims `name` for this process (a named mutex of the session on
/// Windows).  `None` when another copy of the program has it already;
/// keep the guard alive for the whole run.  Off Windows there is no
/// claim: it is always `Some`.
pub fn single_instance(name: &str) -> Option<SingleInstance> {
    #[cfg(windows)]
    {
        win::claim(name).map(|handle| SingleInstance { handle })
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Some(SingleInstance {})
    }
}

/// Holds a named mutex for the life of the process (REL-20): an installer's `AppMutex` check then sees that the
/// program runs.  Unlike [`single_instance`] it never refuses to start and never closes the handle.  Nothing
/// off Windows.
pub fn hold_app_mutex(name: &str) {
    #[cfg(windows)]
    win::hold(name);
    #[cfg(not(windows))]
    let _ = name;
}

/// Whether a command line (without the program name) asks for one of the
/// `modes` (`--script`, `--mcp-stdio`): the text modes that want a
/// console.
pub fn wants_any(args: &[String], modes: &[&str]) -> bool {
    args.iter().any(|a| modes.contains(&a.as_str()))
}

#[cfg(windows)]
mod win {
    use core::ffi::c_void;

    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn GetConsoleWindow() -> *mut c_void;
        fn AttachConsole(process: u32) -> i32;
        fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
    }

    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const UNAWARE: isize = -1;
    const SYSTEM_AWARE: isize = -2;
    const PER_MONITOR_AWARE: isize = -3;
    const PER_MONITOR_AWARE_V2: isize = -4;

    pub fn attach_console() -> bool {
        unsafe {
            GetStdHandle(STD_OUTPUT_HANDLE).is_null() && AttachConsole(ATTACH_PARENT_PROCESS) != 0
        }
    }

    pub fn attach_parent_console() -> bool {
        use super::{AttachPlan, attach_plan};
        unsafe {
            match attach_plan(!GetConsoleWindow().is_null()) {
                AttachPlan::Keep => true,
                AttachPlan::AttachParent => {
                    AttachConsole(ATTACH_PARENT_PROCESS) != 0
                        || GetLastError() == ERROR_ACCESS_DENIED
                }
            }
        }
    }

    pub fn set_dpi_awareness() -> bool {
        use crate::dpi::DpiAwareness;
        unsafe {
            match crate::dpi::dpi_awareness() {
                DpiAwareness::Unaware => SetProcessDpiAwarenessContext(UNAWARE) != 0,
                a => {
                    let per_monitor = a == DpiAwareness::PerMonitor
                        && (SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2) != 0
                            || SetProcessDpiAwarenessContext(PER_MONITOR_AWARE) != 0);
                    per_monitor
                        || SetProcessDpiAwarenessContext(SYSTEM_AWARE) != 0
                        || SetProcessDPIAware() != 0
                }
            }
        }
    }

    pub fn claim(name: &str) -> Option<usize> {
        let wide: Vec<u16> = format!("Local\\{name}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
            if h.is_null() {
                // Could not ask: do not keep the program from starting.
                return Some(0);
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(h as usize)
        }
    }

    /// The mutex `name` (the handle is kept open until the process ends).
    pub fn hold(name: &str) {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // The handle is deliberately never closed.
        unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    }

    pub fn close_handle(h: usize) {
        if h != 0 {
            unsafe { CloseHandle(h as *mut c_void) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_are_found_in_the_arguments() {
        let args: Vec<String> = ["a", "--script", "quit"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(wants_any(&args, &["--mcp-stdio", "--script"]));
        assert!(!wants_any(&args, &["--l10n"]));
    }

    #[test]
    fn attach_plan_attaches_only_without_a_console() {
        assert_eq!(attach_plan(true), AttachPlan::Keep);
        assert_eq!(attach_plan(false), AttachPlan::AttachParent);
    }

    #[test]
    fn a_second_claim_is_refused_until_the_first_is_dropped() {
        let name = format!("CclStartupTest{}", std::process::id());
        let first = single_instance(&name);
        assert!(first.is_some());
        #[cfg(windows)]
        {
            assert!(single_instance(&name).is_none());
            drop(first);
            assert!(single_instance(&name).is_some());
        }
    }
}
