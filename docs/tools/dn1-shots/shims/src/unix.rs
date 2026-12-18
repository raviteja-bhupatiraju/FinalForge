//! Runs a program of the Linux host from a Windows program under Wine.
//!
//! Wine starts a Linux program fine when a Windows program asks (CreateProcess), but the pipes to it do not
//! work and its process handle cannot be waited for.  So the program runs from a small bash script that writes
//! its output and exit code into files of /tmp (Wine's Z: drive); the caller polls for the exit code file.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `Z:\a\b` (or `Z:/a/b`) as `/a/b`, also behind `@` and `=`; anything else as it is.
pub fn unix_arg(s: &str) -> String {
    if !(s.contains("Z:\\") || s.contains("Z:/")) {
        return s.to_string();
    }
    s.replace("Z:\\", "/").replace("Z:/", "/").replace('\\', "/")
}

fn win(p: &str) -> PathBuf {
    PathBuf::from(format!("Z:{}", p.replace('/', "\\")))
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Runs `prog args` on the host in the current folder (when it is on Z:), `stdin` as its input; its output goes to
/// our own stdout and stderr; the result is its exit code.
pub fn run(prog: &str, args: &[String], stdin: Option<Vec<u8>>, timeout: Duration, windows_paths: bool, host_paths_back: bool) -> i32 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = format!("/tmp/shim-{}-{}", std::process::id(), nanos);
    let wdir = win(&dir);
    std::fs::create_dir_all(&wdir).expect("no /tmp");
    let cwd = std::env::current_dir().map(|c| unix_arg(&c.to_string_lossy())).unwrap_or_else(|_| "/".into());
    let cwd = if cwd.starts_with('/') { cwd } else { "/".into() };
    let input = match stdin {
        Some(bytes) => {
            std::fs::File::create(wdir.join("in")).and_then(|mut f| f.write_all(&bytes)).expect("stdin file");
            format!("{dir}/in")
        }
        None => "/dev/null".to_string(),
    };
    let line: Vec<String> = std::iter::once(prog.to_string()).chain(args.iter().cloned()).map(|a| quote(&a)).collect();
    let script = format!("export PATH=\"$HOME/.cargo/bin:$HOME/.nimble/bin:$HOME/.local/bin:$PATH\"\ncd {} 2>/dev/null\n{} < {} > {dir}/out 2> {dir}/err\necho $? > {dir}/code.tmp; mv {dir}/code.tmp {dir}/code\n", quote(&cwd), line.join(" "), quote(&input));
    std::fs::write(wdir.join("run.sh"), script).expect("script");
    let _ = Command::new(win("/usr/bin/bash")).arg(format!("{dir}/run.sh")).stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).spawn();
    let start = Instant::now();
    let code = loop {
        if let Ok(c) = std::fs::read_to_string(wdir.join("code")) {
            break c.trim().parse::<i32>().unwrap_or(1);
        }
        if start.elapsed() > timeout {
            eprintln!("the host program did not finish in time");
            break 124;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    let read = |name: &str| std::fs::read(wdir.join(name)).map(|b| if windows_paths { backslashes(&String::from_utf8_lossy(&b)).into_bytes() } else { b }).unwrap_or_default();
    let (mut out, err) = (read("out"), read("err"));
    if host_paths_back {
        // `git rev-parse --show-toplevel` and the like answer with host paths: Windows ones again.
        out = String::from_utf8_lossy(&out).split_inclusive('\n').map(|l| if l.starts_with('/') { format!("Z:{}", l.replace('/', "\\")) } else { l.to_string() }).collect::<String>().into_bytes();
    }
    let mut so = std::io::stdout();
    if windows_paths {
        // Cargo's own lines (Compiling, Finished, Running) come before the program's output and its failure notes
        // after it, all on one stream: the IDE shows them in that order.
        let text = String::from_utf8_lossy(&err).to_string();
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let split = lines.iter().rposition(|l| { let t = l.trim_start(); t.starts_with("Running ") || t.starts_with("Doc-tests ") }).map_or(0, |i| i + 1);
        let _ = so.write_all(lines[..split].concat().as_bytes());
        let _ = so.write_all(&out);
        let _ = so.write_all(lines[split..].concat().as_bytes());
    } else {
        let _ = so.write_all(&out);
        let _ = std::io::stderr().write_all(&err);
    }
    let _ = so.flush();
    let _ = std::fs::remove_dir_all(&wdir);
    code
}

/// What cargo prints on Windows: the paths in its `Running` and `Doc-tests` lines and in panic messages with
/// backslashes, the test program with its `.exe` (`Running unittests src\main.rs (target\debug\deps\todo-1a2b.exe)`).
fn backslashes(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("Running ") {
                let l = l.replace('/', "\\");
                match l.trim_end().strip_suffix(')') {
                    Some(head) if !head.ends_with(".exe") => format!("{head}.exe)\n"),
                    _ => l,
                }
            } else if t.starts_with("Doc-tests ") || l.contains("panicked at ") {
                l.replace('/', "\\")
            } else {
                l.to_string()
            }
        })
        .collect()
}
