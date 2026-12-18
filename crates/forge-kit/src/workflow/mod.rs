//! The project workflow beyond Compile and Run, language-neutral where it
//! can be: named run configurations ([`runconfig`]), project tasks
//! ([`tasks`]: cargo aliases, xtask, nimble tasks, `zig build` steps and
//! the user's own), dependencies ([`deps`]: `Cargo.toml`, `.nimble`,
//! `build.zig.zon` and crates.io), lints ([`lint`]: Clippy's diagnostics
//! and their machine-applicable fixes), documentation ([`docs`]), VS Code
//! beside the IDE ([`vscode`]) and the project folder watched for changes
//! made outside it ([`watch`]).
//!
//! Everything here is pure logic or a worker-thread helper; the IDE's
//! side is in `designer/ide/features/{runcfg,deps,lint}.rs`.

pub mod android;
pub mod android_setup;
pub mod cargo;
pub mod deps;
pub mod docs;
pub mod lint;
pub mod process_tree;
pub mod runconfig;
pub mod tasks;
pub mod trust;
pub mod vscode;
pub mod watch;
pub mod wincmd;

use std::path::{Path, PathBuf};

/// The folder of a project's IDE files (`.rust-studio`, beside
/// `Cargo.toml`, the `.nimble` file or `build.zig`).
pub fn project_dir(root: &Path) -> PathBuf {
    root.join(".rust-studio")
}

/// `path` made absolute against `root` (empty: `root`).
pub fn resolve(root: &Path, path: &str) -> PathBuf {
    let p = path.trim();
    if p.is_empty() {
        return root.to_path_buf();
    }
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { root.join(pb) }
}

/// `KEY=VALUE` lines (blank lines and `#` comments skipped).
pub fn parse_env(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            l.split_once('=')
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        })
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// The `KEY=VALUE` lines of `env`.
pub fn env_text(env: &[(String, String)]) -> String {
    env.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fetches `url` with the IDE's own HTTP client.  `None` when offline or on any failure.
pub fn http_get(url: &str) -> Option<String> {
    if crate::network::offline() {
        return None;
    }
    let ua = concat!(
        "final-forge/",
        env!("CARGO_PKG_VERSION"),
        " (Final Forge IDE)"
    );
    let body =
        crate::httpcompat::get_bytes(url, &[("User-Agent", ua)], 4 * 1024 * 1024, 15).ok()?;
    Some(String::from_utf8_lossy(&body).into_owned())
}

static PROBLEMS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
/// How many reports wait for the IDE before the oldest is dropped.
const PROBLEMS_MAX: usize = 100;

/// Reports a failure from code that has no IDE at hand (a file that could not be saved, a setting
/// that was not kept), instead of printing it to a stderr nobody sees (XCUT-11).  The text also goes
/// to stderr.  The IDE shows what is waiting as a notification on its next idle tick
/// ([`take_problems`]).  `source` names the part of the IDE ("Assistant permissions").
pub fn report_problem(source: &str, text: impl Into<String>) {
    let text = text.into();
    eprintln!("{source}: {text}");
    let mut q = PROBLEMS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() >= PROBLEMS_MAX {
        q.remove(0);
    }
    q.push((source.to_string(), text));
}

/// The `(source, text)` reports made since the last call.
pub fn take_problems() -> Vec<(String, String)> {
    std::mem::take(&mut *PROBLEMS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Variables the IDE wants its child processes to see, kept here instead of in the process environment
/// (XCUT-08): changing the environment with `setenv` while other threads read it is a data race on Unix.
/// `None` removes the variable for the children.
static CHILD_ENV: std::sync::Mutex<Vec<(String, Option<String>)>> =
    std::sync::Mutex::new(Vec::new());

/// Sets (`Some`) or removes (`None`) `key` for the child processes started from now on.
pub fn set_child_env(key: &str, value: Option<String>) {
    let mut g = CHILD_ENV.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(k, _)| k != key);
    g.push((key.to_string(), value));
}

/// The variables set with [`set_child_env`], in the order they were set.
pub fn child_env() -> Vec<(String, Option<String>)> {
    CHILD_ENV.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `key` as a child process sees it: the [`set_child_env`] store first, the real environment second.
pub fn child_env_var(key: &str) -> Option<String> {
    match child_env().into_iter().find(|(k, _)| k == key) {
        Some((_, v)) => v,
        None => std::env::var(key).ok(),
    }
}

/// Applies the [`set_child_env`] store to `cmd`, except for variables `cmd` sets itself.
pub fn apply_child_env(cmd: &mut std::process::Command) {
    let own: Vec<std::ffi::OsString> = cmd.get_envs().map(|(k, _)| k.to_os_string()).collect();
    for (k, v) in child_env() {
        if own
            .iter()
            .any(|o| o.as_os_str() == std::ffi::OsStr::new(&k))
        {
            continue;
        }
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
}

/// The prelude of every child process the IDE starts: no console window (Windows) and the
/// [`set_child_env`] variables.
pub fn hide_console(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    apply_child_env(cmd);
}

/// The most of one line that is kept (bytes).
pub const LINE_CAP: usize = 1 << 20;
/// The same for lines that carry data (cargo's JSON messages, each with a whole rendered diagnostic).
pub const DATA_LINE_CAP: usize = 16 << 20;

/// The next line of `r` without its line end, `None` at the end of the stream.  It is decoded lossily:
/// `BufRead::read_line` fails on a line that is not UTF-8 (a console program's code page), and a loop that then
/// stops reading leaves the pipe undrained and the program blocked on a full pipe.  Of a line longer than `cap`
/// bytes the rest is read and dropped, and its text says so.  `buf` is room to work in, kept between calls.
pub fn read_capped_line(
    r: &mut impl std::io::BufRead,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<Option<String>> {
    buf.clear();
    let (mut any, mut dropped) = (false, 0usize);
    loop {
        let chunk = match r.fill_buf() {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            chunk => chunk?,
        };
        if chunk.is_empty() {
            break;
        }
        any = true;
        let end = chunk.iter().position(|b| *b == b'\n');
        let line = &chunk[..end.unwrap_or(chunk.len())];
        let kept = line.len().min(cap.saturating_sub(buf.len()));
        buf.extend_from_slice(&line[..kept]);
        dropped += line.len() - kept;
        let used = end.map_or(chunk.len(), |i| i + 1);
        r.consume(used);
        if end.is_some() {
            break;
        }
    }
    if !any {
        return Ok(None);
    }
    if dropped == 0 {
        return Ok(Some(
            String::from_utf8_lossy(buf)
                .trim_end_matches('\r')
                .to_string(),
        ));
    }
    // Not in the middle of a character.
    let broken = buf.utf8_chunks().last().map_or(0, |c| c.invalid().len());
    let text = String::from_utf8_lossy(&buf[..buf.len() - broken]);
    Ok(Some(format!(
        "{text} [line cut: {} bytes left out]",
        dropped + broken
    )))
}

/// The lines of `r` (up to a read error), each [read](read_capped_line) with at most `cap` bytes.
pub fn capped_lines(r: impl std::io::Read, cap: usize) -> impl Iterator<Item = String> {
    let (mut r, mut buf) = (std::io::BufReader::new(r), Vec::new());
    std::iter::from_fn(move || read_capped_line(&mut r, &mut buf, cap).ok().flatten())
}

/// [`capped_lines`] of text for people.
pub fn lossy_lines(r: impl std::io::Read) -> impl Iterator<Item = String> {
    capped_lines(r, LINE_CAP)
}

/// The command line of `program args` as a person would type it.
pub fn command_line(program: &str, args: &[String]) -> String {
    std::iter::once(program.to_string())
        .chain(args.iter().map(|a| {
            if a.is_empty() || a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        }))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_env_reaches_commands() {
        // XCUT-08: a variable kept for children shows up on a command built through `hide_console`,
        // is removed again with `None`, and never reaches this process's own environment.
        set_child_env("FF_XCUT08_TEST_VAR", Some("1".into()));
        set_child_env("FF_XCUT08_TEST_GONE", None);
        let mut cmd = std::process::Command::new("whatever");
        hide_console(&mut cmd);
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(
            envs.iter()
                .any(|(k, v)| *k == "FF_XCUT08_TEST_VAR" && v.is_some_and(|v| v == "1"))
        );
        assert!(
            envs.iter()
                .any(|(k, v)| *k == "FF_XCUT08_TEST_GONE" && v.is_none())
        );
        assert_eq!(child_env_var("FF_XCUT08_TEST_VAR").as_deref(), Some("1"));
        assert!(std::env::var("FF_XCUT08_TEST_VAR").is_err());
        // A variable the command sets itself wins.
        let mut own = std::process::Command::new("whatever");
        own.env("FF_XCUT08_TEST_VAR", "own");
        hide_console(&mut own);
        assert!(
            own.get_envs()
                .any(|(k, v)| k == "FF_XCUT08_TEST_VAR" && v.is_some_and(|v| v == "own"))
        );
        set_child_env("FF_XCUT08_TEST_VAR", None);
        set_child_env("FF_XCUT08_TEST_GONE", None);
    }

    #[test]
    fn long_lines_are_cut_and_marked_and_the_rest_is_still_read() {
        let lines = |bytes: &[u8], cap: usize| capped_lines(bytes, cap).collect::<Vec<_>>();
        assert_eq!(lines(b"one\r\n\ntwo\nlast", 10), ["one", "", "two", "last"]);
        assert_eq!(lines(b"", 10), Vec::<String>::new());
        assert_eq!(lines(b"\xff bad\nnext\n", 10), ["\u{FFFD} bad", "next"]);
        assert_eq!(lines(b"12345\nnext\n", 5), ["12345", "next"]);
        assert_eq!(
            lines(b"1234567\nnext\n", 5),
            ["12345 [line cut: 2 bytes left out]", "next"]
        );
        // Not in the middle of a character; longer than the reader's own buffer.
        let long = format!("ab\u{1F600}{}\nnext", "x".repeat(100_000));
        assert_eq!(
            lines(long.as_bytes(), 4),
            ["ab [line cut: 100004 bytes left out]", "next"]
        );
    }

    #[test]
    fn env_lines_round_trip() {
        let env = parse_env("RUST_LOG=debug\n\n# a comment\n PORT = 8080 \nbad line\n=x");
        assert_eq!(
            env,
            [
                ("RUST_LOG".to_string(), "debug".to_string()),
                ("PORT".into(), "8080".into())
            ]
        );
        assert_eq!(parse_env(&env_text(&env)), env);
    }

    #[test]
    fn paths_resolve_against_the_project() {
        let root = Path::new("/p");
        assert_eq!(resolve(root, ""), root);
        assert_eq!(resolve(root, "data"), root.join("data"));
        assert_eq!(
            command_line("cargo", &["run".into(), "a b".into()]),
            "cargo run \"a b\""
        );
    }
}
