//! `final-forge-tui`: the terminal IDE's own command name.  It starts the `final-forge` that sits in the same folder with
//! `--widgetset=tui` and the arguments it was given.  Both front ends live in the one `final-forge` program; this launcher
//! is only a name (a console program, so the terminal it is started from is the one the IDE uses).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

const TARGET: &str = if cfg!(windows) {
    "final-forge.exe"
} else {
    "final-forge"
};

/// The IDE program next to `self_exe`.
fn target_exe(self_exe: &Path) -> PathBuf {
    self_exe.with_file_name(TARGET)
}

/// `--widgetset=tui` followed by the arguments the launcher was given.
fn child_args(given: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    std::iter::once(OsString::from("--widgetset=tui"))
        .chain(given)
        .collect()
}

fn main() {
    let Ok(me) = std::env::current_exe() else {
        eprintln!("final-forge-tui: cannot find its own folder");
        std::process::exit(1);
    };
    let target = target_exe(&me);
    if !target.is_file() {
        eprintln!("final-forge-tui: cannot find {}", target.display());
        std::process::exit(1);
    }
    let mut command = std::process::Command::new(&target);
    command.args(child_args(std::env::args_os().skip(1)));
    run(command, &target);
}

#[cfg(unix)]
fn run(mut command: std::process::Command, target: &Path) -> ! {
    use std::os::unix::process::CommandExt;
    let error = command.exec();
    eprintln!(
        "final-forge-tui: cannot start {}: {error}",
        target.display()
    );
    std::process::exit(1);
}

#[cfg(not(unix))]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

/// Ctrl+C and Ctrl+Break reach both processes (they share the console): the IDE decides what they mean, so the launcher
/// stays (the close event still ends it).
#[cfg(not(unix))]
unsafe extern "system" fn ignore_interrupts(event: u32) -> i32 {
    i32::from(event <= 1)
}

// Follow-up: a job object (KILL_ON_JOB_CLOSE) would end the IDE when the launcher is killed.
#[cfg(not(unix))]
fn run(mut command: std::process::Command, target: &Path) -> ! {
    // SAFETY: the handler is a plain function that touches nothing.
    unsafe { SetConsoleCtrlHandler(Some(ignore_interrupts), 1) };
    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!(
                "final-forge-tui: cannot start {}: {error}",
                target.display()
            );
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_the_sibling_program() {
        let exe = Path::new("dir").join("final-forge-tui");
        assert_eq!(target_exe(&exe), Path::new("dir").join(TARGET));
        assert_eq!(
            target_exe(Path::new("final-forge-tui.exe")),
            PathBuf::from(TARGET)
        );
    }

    #[test]
    fn child_args_put_the_widgetset_first() {
        let given = ["a.rfm", "--script"].map(OsString::from);
        assert_eq!(
            child_args(given),
            ["--widgetset=tui", "a.rfm", "--script"].map(OsString::from)
        );
        assert_eq!(child_args([]), [OsString::from("--widgetset=tui")]);
    }
}
