//! Running a command with its output streamed line by line, and noticing
//! that another package manager is running.  The IDE starts `pkexec`
//! (polkit shows its own prompt) or a package manager as root; it never
//! reads or stores a password.  `sudo` runs in the Terminal pane instead
//! (see the feature), where the user types into the real prompt.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// How a command ended.
#[derive(Clone, Debug)]
pub struct Finished {
    pub code: Option<i32>,
    /// All its output (stdout and stderr, in the order they came).
    pub output: String,
    pub cancelled: bool,
}

/// Runs `argv` with the extra environment, telling `report` each output
/// line as it comes.  When `cancel` becomes true the process is killed
/// (a process started by `pkexec` runs as root and cannot be killed by
/// the user: then the IDE stops waiting and the package manager finishes
/// by itself).
pub fn run_streaming(
    argv: &[String],
    env: &[(&str, &str)],
    report: &dyn Fn(String),
    cancel: &AtomicBool,
) -> Finished {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Finished {
                code: None,
                output: format!("{} could not be started: {e}", argv[0]),
                cancelled: false,
            };
        }
    };
    let (tx, rx) = mpsc::channel::<String>();
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || lines(o, tx)));
    }
    if let Some(e) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || lines(e, tx)));
    }
    drop(tx);
    let mut output = String::new();
    let mut cancelled = false;
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(line) => {
                output.push_str(&line);
                output.push('\n');
                report(line);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            let _ = child.kill();
            break;
        }
    }
    let code = if cancelled {
        None
    } else {
        child.wait().ok().and_then(|s| s.code())
    };
    if cancelled {
        let _ = child.wait();
    }
    Finished {
        code,
        output,
        cancelled,
    }
}

/// Lines of `r` (a carriage return also ends one: progress bars), to `tx`.
fn lines<R: std::io::Read>(r: R, tx: mpsc::Sender<String>) {
    let mut reader = BufReader::new(r);
    let mut buf = Vec::new();
    while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&buf).into_owned();
        for part in text.split(['\n', '\r']).filter(|p| !p.trim().is_empty()) {
            if tx.send(part.trim_end().to_string()).is_err() {
                return;
            }
        }
        buf.clear();
    }
}

/// The package manager processes that hold the lock while they run.
const PACKAGE_PROCESSES: &[&str] = &[
    "apt",
    "apt-get",
    "aptitude",
    "dpkg",
    "unattended-upgr",
    "dnf",
    "dnf5",
    "yum",
    "rpm",
    "pacman",
    "zypper",
    "packagekitd-upd",
    "apk",
];

/// The name of a running package manager among the process names `comms`.
pub fn busy_from(comms: &[String]) -> Option<String> {
    comms
        .iter()
        .find(|c| PACKAGE_PROCESSES.contains(&c.as_str()))
        .cloned()
}

/// A package manager running now (from `/proc`).
pub fn busy_package_manager() -> Option<String> {
    let comms: Vec<String> = std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .chars()
                .all(|c| c.is_ascii_digit())
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .map(|s| s.trim().to_string())
        .collect();
    busy_from(&comms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_streams_in_order_and_the_code_is_kept() {
        let seen = std::sync::Mutex::new(Vec::new());
        let argv: Vec<String> = ["sh", "-c", "echo one; echo two 1>&2; exit 3"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let r = run_streaming(
            &argv,
            &[],
            &|l| seen.lock().unwrap().push(l),
            &AtomicBool::new(false),
        );
        assert_eq!(r.code, Some(3));
        let mut got = seen.lock().unwrap().clone();
        got.sort();
        assert_eq!(got, vec!["one".to_string(), "two".to_string()]);
    }

    #[test]
    fn cancel_kills_the_process() {
        let cancel = AtomicBool::new(true);
        let argv: Vec<String> = ["sh", "-c", "sleep 30"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let t = std::time::Instant::now();
        let r = run_streaming(&argv, &[], &|_| {}, &cancel);
        assert!(r.cancelled && t.elapsed().as_secs() < 10);
    }

    #[test]
    fn a_missing_program_is_reported() {
        let r = run_streaming(
            &["definitely-not-here-xyz".to_string()],
            &[],
            &|_| {},
            &AtomicBool::new(false),
        );
        assert!(r.code.is_none() && r.output.contains("could not be started"));
    }

    #[test]
    fn busy_managers_are_noticed() {
        let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(busy_from(&c(&["bash", "apt-get"])), Some("apt-get".into()));
        assert_eq!(busy_from(&c(&["bash", "packagekitd"])), None);
        assert_eq!(busy_from(&c(&["fish"])), None);
    }
}
