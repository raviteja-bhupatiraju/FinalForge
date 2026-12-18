//! WSL (Windows Subsystem for Linux) as a target: the distributions
//! installed, path mapping (`C:\code\x` is `/mnt/c/code/x` inside),
//! the command lines that run a program inside a distribution (always
//! through `wsl.exe -d <distro> --exec bash -lc`, so the user's login
//! shell, fish or zsh, never parses them), the toolchains found inside,
//! and the build steps whose compiler messages come back with Windows
//! paths (so Problems opens the Windows file).
//!
//! The distribution builds Rust into its own target folder
//! (`~/.cache/final-forge/target/<project>`): Linux and Windows artifacts
//! never collide, and the Linux file system is much faster than `/mnt/c`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cargo_metadata::Message;

use crate::build::{BuildStep, LineKind, build_message};
use crate::lang::BuildMessage;

/// `PATH` additions every command gets: the user installs toolchains in
/// their home (rustup, nimble, zig tarballs) and a non-interactive shell
/// may not have them.
pub const PATH_PREFIX: &str = r#"export PATH="$HOME/.cargo/bin:$HOME/.nimble/bin:$HOME/.local/bin:$HOME/.zig:$HOME/zig:/usr/local/bin:$PATH""#;

/// `wsl.exe` (`None`: not Windows, or WSL is not installed).
pub fn wsl_exe() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let sysroot = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let p = sysroot.join("System32").join("wsl.exe");
    p.is_file().then_some(p)
}

/// The distributions found (`None`: not asked yet this session).  The
/// lock is held while `wsl -l` runs, so callers at the same time wait for
/// the one answer instead of each starting `wsl.exe` (which queues behind
/// a distribution that is starting: seconds).
static DISTROS: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// The distributions installed (`wsl -l -q`), Docker's own left out:
/// asked once a session (until [`forget_tools`]); can wait for WSL, so
/// call it from a worker.
///
/// The lock is not held while `wsl.exe` runs (TRUST-29: [`distros_known`] must never wait), and
/// the command is given [`LIST_TIMEOUT`]; an answer that did not come in time is not
/// remembered, so the next call asks again.
pub fn distros() -> Vec<String> {
    if let Some(d) = distros_known() {
        return d;
    }
    let Some(wsl) = wsl_exe() else {
        return Vec::new();
    };
    let mut cmd = std::process::Command::new(wsl);
    cmd.args(["-l", "-q"]).stdin(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let found = match output_within(cmd, LIST_TIMEOUT) {
        Listing::Done(Some(bytes)) => crate::terminal::parse_wsl_list(&bytes),
        Listing::Done(None) => Vec::new(),
        Listing::TimedOut => return Vec::new(),
    };
    let mut known = DISTROS.lock().unwrap_or_else(|e| e.into_inner());
    *known = Some(found.clone());
    found
}

/// How long `wsl -l -q` may take (a cold or hung WSL service).
const LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

enum Listing {
    /// The command ended: its output when it succeeded.
    Done(Option<Vec<u8>>),
    TimedOut,
}

/// Runs `cmd` and collects its output, killing it after `limit`.
fn output_within(mut cmd: std::process::Command, limit: std::time::Duration) -> Listing {
    use std::io::Read;
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return Listing::Done(None);
    };
    let Some(mut out) = child.stdout.take() else {
        let _ = child.kill();
        return Listing::Done(None);
    };
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let deadline = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().unwrap_or_default();
                return Listing::Done(status.success().then_some(bytes));
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Listing::TimedOut;
            }
            Err(_) => return Listing::Done(None),
        }
    }
}

/// The distributions when they were asked for already (no waiting).
pub fn distros_known() -> Option<Vec<String>> {
    match DISTROS.try_lock() {
        Ok(d) => d.clone(),
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().clone(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// A Windows path as the distribution sees it: `C:\a\b` is `/mnt/c/a/b`,
/// `\\wsl$\Arch\home\me` and `\\wsl.localhost\Arch\home\me` are
/// `/home/me`.  `None` for a relative path or another UNC share.
pub fn to_linux(path: &Path) -> Option<String> {
    let s = path.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
    for share in [r"\\wsl$\", r"\\wsl.localhost\"] {
        if let Some(head) = s.get(..share.len())
            && head.eq_ignore_ascii_case(share)
        {
            let rest = &s[share.len()..];
            let tail = rest.split_once('\\').map_or("", |(_, t)| t);
            return Some(format!("/{}", tail.replace('\\', "/")));
        }
    }
    let b = s.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        let drive = (b[0] as char).to_ascii_lowercase();
        let tail = s[2..].trim_start_matches('\\').replace('\\', "/");
        return Some(if tail.is_empty() {
            format!("/mnt/{drive}")
        } else {
            format!("/mnt/{drive}/{tail}")
        });
    }
    // Already a Linux path (`/home/me`, written so by the user).
    if s.starts_with('\\') && !s.starts_with(r"\\") {
        return Some(s.replace('\\', "/"));
    }
    None
}

/// A path the distribution printed, as Windows sees it: `/mnt/c/a/b` is
/// `C:\a\b`; another absolute path is under `\\wsl.localhost\<distro>`;
/// a relative one stays relative.
pub fn to_windows(path: &str, distro: &str) -> PathBuf {
    let p = path.trim();
    if let Some(rest) = p.strip_prefix("/mnt/") {
        let (drive, tail) = rest.split_once('/').unwrap_or((rest, ""));
        if drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic()) {
            return PathBuf::from(format!(
                "{}:\\{}",
                drive.to_ascii_uppercase(),
                tail.replace('/', "\\")
            ));
        }
    }
    if p.starts_with('/') {
        return PathBuf::from(format!(r"\\wsl.localhost\{distro}{}", p.replace('/', "\\")));
    }
    PathBuf::from(p)
}

/// `line` with each `/mnt/<drive>/...` path written the Windows way (up
/// to a `:`, a space, a quote or a bracket): a compiler message's
/// location then reads as a Windows file.
pub fn map_text_paths(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("/mnt/") {
        let (head, tail) = rest.split_at(i);
        // Only at a word start (`x/mnt/c` is not a path of ours).
        let at_start = head
            .chars()
            .last()
            .is_none_or(|c| c.is_whitespace() || "\"'(<[=:".contains(c));
        let t = &tail[5..];
        let mut chars = t.chars();
        let (drive, slash) = (chars.next(), chars.next());
        match (drive, slash) {
            (Some(d), Some('/')) if at_start && d.is_ascii_alphabetic() => {
                out.push_str(head);
                let body = &t[2..];
                let end = body
                    .find(|c: char| c == ':' || c.is_whitespace() || "\"'()<>[],".contains(c))
                    .unwrap_or(body.len());
                out.push(d.to_ascii_uppercase());
                out.push_str(":\\");
                out.push_str(&body[..end].replace('/', "\\"));
                rest = &body[end..];
            }
            _ => {
                out.push_str(head);
                out.push_str("/mnt/");
                rest = t;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `s` quoted for a POSIX shell.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:+,@%".contains(c))
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `program args` quoted for a POSIX shell.
pub fn sh_line(program: &str, args: &[String]) -> String {
    std::iter::once(sh_quote(program))
        .chain(args.iter().map(|a| sh_quote(a)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `export K=V; ` for each of `env` (a name that is not a shell variable
/// name is left out: it would be shell code, not a name).
pub fn export_env(script: &mut String, env: &[(String, String)]) {
    for (k, v) in env {
        let valid = k
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if valid {
            script.push_str(&format!("export {k}={}; ", sh_quote(v)));
        }
    }
}

/// The arguments of `wsl.exe` that run `script` with bash in `distro`,
/// in `cwd` (a Linux path) when given.  The script starts with
/// [`PATH_PREFIX`].
pub fn script_args(distro: &str, cwd: Option<&str>, script: &str) -> Vec<String> {
    let mut a = vec!["-d".to_string(), distro.to_string()];
    if let Some(c) = cwd {
        a.push("--cd".into());
        a.push(c.to_string());
    }
    a.extend([
        "--exec".to_string(),
        "bash".into(),
        "-lc".into(),
        format!("{PATH_PREFIX}; {script}"),
    ]);
    a
}

/// `wsl.exe` and its arguments that run `program args` in `distro`, in
/// the Linux folder `cwd`, with `env` set.
pub fn exec_command(
    distro: &str,
    cwd: Option<&str>,
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> (PathBuf, Vec<String>) {
    let mut script = String::new();
    export_env(&mut script, env);
    script.push_str("exec ");
    script.push_str(&sh_line(program, args));
    (
        wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe")),
        script_args(distro, cwd, &script),
    )
}

/// [`exec_command`] whose program records its process id in a file first, and the
/// `wsl.exe` arguments of the script that ends it (TRUST-36): stopping the Windows side
/// alone leaves a silent Linux program running.
pub fn exec_command_tracked(
    distro: &str,
    cwd: Option<&str>,
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> (PathBuf, Vec<String>, Vec<String>) {
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let file = format!(
        "\"$HOME/.cache/final-forge/run-{}-{}.pid\"",
        std::process::id(),
        RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let mut script = String::new();
    export_env(&mut script, env);
    script.push_str(&format!(
        "mkdir -p \"$HOME/.cache/final-forge\"; echo $$ > {file}; exec "
    ));
    script.push_str(&sh_line(program, args));
    let stop = format!("kill -TERM $(cat {file}) 2>/dev/null; rm -f {file}");
    (
        wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe")),
        script_args(distro, cwd, &script),
        script_args(distro, None, &stop),
    )
}

/// Where the distribution builds project `name` with cargo.
pub fn target_dir_expr(name: &str) -> String {
    format!(
        "\"$HOME/.cache/final-forge/target/{}\"",
        name.replace(
            |c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "_"
        )
    )
}

/// A toolchain found inside a distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WslTool {
    /// `cargo`, `nim`, `zig`, `gdb`, `perf`, `kcov`...
    pub name: String,
    pub path: String,
    /// The first line of its version (`cargo 1.96.0 (...)`).
    pub version: String,
}

/// The programs [`detect_tools`] looks for.
pub const TOOLS: &[&str] = &[
    "cargo",
    "rustc",
    "nim",
    "nimble",
    "zig",
    "gdb",
    "perf",
    "kcov",
    "cargo-llvm-cov",
    "samply",
];

/// The script that prints `name|path|version` for each of [`TOOLS`] found.
pub fn detect_script() -> String {
    let names = TOOLS.join(" ");
    format!(
        r#"for t in {names}; do p=$(command -v $t 2>/dev/null) || continue; case $t in zig) v=$(zig version 2>&1 | head -n1);; cargo-llvm-cov) v=$(cargo llvm-cov --version 2>&1 | head -n1);; *) v=$($t --version 2>&1 | head -n1);; esac; echo "$t|$p|$v"; done"#
    )
}

/// The tools in [`detect_script`]'s output.
pub fn parse_tools(output: &str) -> Vec<WslTool> {
    output
        .lines()
        .filter_map(|l| {
            let mut it = l.trim().splitn(3, '|');
            let (name, path, version) = (it.next()?, it.next()?, it.next().unwrap_or(""));
            (TOOLS.contains(&name) && path.starts_with('/')).then(|| WslTool {
                name: name.into(),
                path: path.into(),
                version: version.trim().into(),
            })
        })
        .collect()
}

/// Runs `script` in `distro` and returns its output and whether it
/// succeeded (on the calling thread: call it from a worker).
pub fn run_script(distro: &str, cwd: Option<&str>, script: &str) -> Option<(String, bool)> {
    let wsl = wsl_exe()?;
    let mut cmd = std::process::Command::new(wsl);
    cmd.args(script_args(distro, cwd, script))
        .stdin(std::process::Stdio::null())
        .env("MSYS_NO_PATHCONV", "1");
    crate::workflow::hide_console(&mut cmd);
    let out = cmd.output().ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some((text, out.status.success()))
}

/// The toolchains inside `distro` (it starts the distribution: seconds
/// the first time).
pub fn detect_tools(distro: &str) -> Vec<WslTool> {
    run_script(distro, None, &detect_script())
        .map(|(o, _)| parse_tools(&o))
        .unwrap_or_default()
}

static CACHE: Mutex<Vec<(String, Vec<WslTool>)>> = Mutex::new(Vec::new());

/// One lock per distribution being probed: a second caller waits for the
/// probe running instead of starting the distribution again.
static PROBING: Mutex<Vec<(String, Arc<Mutex<()>>)>> = Mutex::new(Vec::new());

/// [`detect_tools`], remembered for the session.
pub fn tools_cached(distro: &str) -> Vec<WslTool> {
    if let Some(t) = tools_known(distro) {
        return t;
    }
    let lock = {
        let mut p = PROBING.lock().unwrap_or_else(|e| e.into_inner());
        match p.iter().find(|(d, _)| d == distro) {
            Some((_, l)) => l.clone(),
            None => {
                let l = Arc::new(Mutex::new(()));
                p.push((distro.to_string(), l.clone()));
                l
            }
        }
    };
    let _probe = lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = tools_known(distro) {
        return t;
    }
    let t = detect_tools(distro);
    let mut c = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    c.retain(|(d, _)| d != distro);
    c.push((distro.to_string(), t.clone()));
    t
}

/// Forgets the remembered toolchains and distributions (Refresh).
pub fn forget_tools() {
    CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    if let Ok(mut d) = DISTROS.try_lock() {
        *d = None;
    }
}

/// The tools found for `distro`, when they were detected already (no
/// waiting).
pub fn tools_known(distro: &str) -> Option<Vec<WslTool>> {
    CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(d, _)| d == distro)
        .map(|(_, t)| t.clone())
}

/// The tools of language `language` looked for in WSL (Tools > Options >
/// Languages lists them).
pub fn language_tools(language: &str) -> &'static [&'static str] {
    match language {
        "rust" => &["cargo", "rustc"],
        "nim" => &["nim", "nimble"],
        "zig" => &["zig"],
        _ => &[],
    }
}

/// The number in a version line (`cargo 1.96.0 (abc 2026-01-01)` is
/// `1.96.0`); empty when it has none.
pub fn version_number(v: &str) -> &str {
    let number = |w: &&str| {
        w.trim_start_matches('v')
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    };
    // `nimble v0.20.1 compiled at 2026-01-01`: the first number, not the date.
    v.split_whitespace()
        .find(number)
        .map_or("", |w| w.trim_start_matches('v').trim_end_matches(','))
}

/// Tools > Options > Languages' line for `language` in WSL: per
/// distribution (`None`: still being detected) its tools with their
/// versions, or what is missing.
pub fn language_line(language: &str, found: &[(String, Option<Vec<WslTool>>)]) -> String {
    let wanted = language_tools(language);
    if found.is_empty() {
        return "In WSL: no distribution installed.".into();
    }
    let parts: Vec<String> = found
        .iter()
        .map(|(distro, tools)| match tools {
            None => format!("{distro}: checking..."),
            Some(tools) => {
                let have: Vec<String> = wanted
                    .iter()
                    .filter_map(|w| tools.iter().find(|t| t.name == *w))
                    .map(|t| {
                        format!("{} {}", t.name, version_number(&t.version))
                            .trim_end()
                            .to_string()
                    })
                    .collect();
                if have.is_empty() {
                    format!("{distro}: not installed")
                } else {
                    format!("{distro}: {}", have.join(", "))
                }
            }
        })
        .collect();
    format!("In WSL:  {}", parts.join(";  "))
}

/// The program a language builds with (`cargo`, `nimble`, `zig`).
pub fn build_tool(language: &str) -> &'static str {
    match language {
        "nim" => "nimble",
        "zig" => "zig",
        _ => "cargo",
    }
}

/// How to install `tool` in an Arch, Debian/Ubuntu or Fedora distribution.
pub fn install_hint(tool: &str) -> String {
    match tool {
        "cargo" | "rustc" => "Rust: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh  (or: sudo pacman -S rustup && rustup default stable)".into(),
        "zig" => "Zig: sudo pacman -S zig  (Debian/Ubuntu: snap install zig --classic, or a tarball from ziglang.org in ~/.local/bin)".into(),
        "nim" | "nimble" => "Nim: sudo pacman -S nim nimble  (or: curl https://nim-lang.org/choosenim/init.sh -sSf | sh)".into(),
        "gdb" => "GDB 14+: sudo pacman -S gdb  (Debian/Ubuntu: sudo apt install gdb)".into(),
        "perf" => "perf: sudo pacman -S perf  (Debian/Ubuntu: sudo apt install linux-tools-generic; WSL's kernel may need the perf from linux-tools-<version>)".into(),
        "kcov" => "kcov: yay -S kcov (AUR)  (Debian/Ubuntu: sudo apt install kcov)".into(),
        "cargo-llvm-cov" => "cargo-llvm-cov: cargo install cargo-llvm-cov && rustup component add llvm-tools".into(),
        other => format!("Install {other} with your distribution's package manager."),
    }
}

// ---- building ------------------------------------------------------------------------------

/// What a WSL build caught: the program it made (a Linux path).
#[derive(Clone, Default)]
pub struct Caught {
    pub executable: Arc<Mutex<Option<String>>>,
}

impl Caught {
    pub fn executable(&self) -> Option<String> {
        self.executable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// A rustc diagnostic with its Linux paths made Windows paths.
pub fn map_diagnostic(d: &mut cargo_metadata::diagnostic::Diagnostic, map: &super::PathMap) {
    for s in &mut d.spans {
        if s.file_name.starts_with('/') {
            s.file_name = map.local(&s.file_name).to_string_lossy().into_owned();
        } else if cfg!(windows) {
            // `src/main.rs`, relative to the project: Windows separators.
            s.file_name = s.file_name.replace('/', "\\");
        }
    }
    for c in &mut d.children {
        map_diagnostic(c, map);
    }
    if let Some(r) = &mut d.rendered {
        *r = map.local_text(r);
    }
}

/// One line of `cargo build --message-format=json` run inside WSL: a
/// compiler message with Windows paths, a status line, or nothing (the
/// program built is caught: `wanted` as in [`crate::workflow::cargo::Wanted`]).
pub fn read_cargo_line(
    root: &Path,
    map: &super::PathMap,
    line: &str,
    manifest_linux: &str,
    wanted: &crate::workflow::cargo::Wanted,
    caught: &Caught,
) -> LineKind {
    use crate::workflow::cargo::Wanted;
    let t = line.trim_start();
    if !t.starts_with('{') {
        return LineKind::Status(map.local_text(t));
    }
    match serde_json::from_str::<Message>(t) {
        Ok(Message::CompilerMessage(m)) => {
            let mut d = m.message;
            map_diagnostic(&mut d, map);
            match build_message(root, &d) {
                Some(b) => LineKind::Message(b),
                None => LineKind::Skip,
            }
        }
        Ok(Message::CompilerArtifact(a)) => {
            if let Some(e) = a.executable {
                let kinds: Vec<String> = a.target.kind.iter().map(|k| k.to_string()).collect();
                let ours = a.manifest_path.as_str() == manifest_linux;
                let take = match wanted {
                    Wanted::Main => ours && kinds.iter().any(|k| k == "bin"),
                    Wanted::Bin(n) => kinds.iter().any(|k| k == "bin") && a.target.name == *n,
                    Wanted::Example(n) => {
                        kinds.iter().any(|k| k == "example") && a.target.name == *n
                    }
                };
                let mut slot = caught
                    .executable
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if take && (slot.is_none() || *wanted != Wanted::Main) {
                    *slot = Some(e.to_string());
                }
            }
            LineKind::Skip
        }
        Ok(_) => LineKind::Skip,
        Err(_) => LineKind::Status(t.to_string()),
    }
}

/// A line of a Nim or Zig build inside WSL as a message (its `/mnt/...`
/// paths made Windows paths first).
pub fn read_tool_line(root: &Path, line: &str) -> LineKind {
    let mapped = map_text_paths(line);
    match crate::lang::parse_build_line(root, &mapped) {
        Some(m) => LineKind::Message(m),
        None => LineKind::Status(mapped.trim_start().to_string()),
    }
}

/// What a build step runs: for `language` "rust" cargo with `cargo_args` (its JSON read for the
/// `wanted` artifacts, what it built kept in `caught`), else the language's `tool_line`; with
/// `extra_env` exported first.
pub struct BuildCommand<'a> {
    pub language: &'a str,
    pub cargo_args: Vec<String>,
    pub tool_line: &'a str,
    pub wanted: crate::workflow::cargo::Wanted,
    pub caught: &'a Caught,
    pub extra_env: &'a [(String, String)],
}

/// The build of the project in `root` inside `distro`, as one build step:
/// cargo's JSON, or the language's build command line ([`BuildCommand`]).
pub fn build_step(distro: &str, root: &Path, cmd: BuildCommand) -> BuildStep {
    let BuildCommand {
        language,
        cargo_args,
        tool_line,
        wanted,
        caught,
        extra_env,
    } = cmd;
    let map = super::PathMap::new(distro);
    let root_linux = map.remote(root);
    let name = crate::codegen::package_name(root);
    let mut script = String::new();
    export_env(&mut script, extra_env);
    let read: crate::build::LineReader = if language == "rust" {
        script.push_str(&format!(
            "export CARGO_TARGET_DIR={}; exec cargo {}",
            target_dir_expr(&name),
            cargo_args
                .iter()
                .map(|a| sh_quote(a))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        let manifest = format!("{root_linux}/Cargo.toml");
        let caught = caught.clone();
        Box::new(move |root, line| read_cargo_line(root, &map, line, &manifest, &wanted, &caught))
    } else {
        script.push_str("exec ");
        script.push_str(tool_line);
        Box::new(read_tool_line)
    };
    BuildStep::Run {
        program: wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe")),
        args: script_args(distro, Some(&root_linux), &script),
        dir: root.to_path_buf(),
        env: vec![("MSYS_NO_PATHCONV".into(), "1".into())],
        read,
        on_line: None,
    }
}

/// The program a Nim or Zig build makes in `root` (a Linux path inside
/// the distribution): Zig's `zig-out/bin/<name>`, Nim's `<bin>` beside
/// the `.nimble` file.
pub fn guess_executable(root: &Path, language: &str) -> Option<String> {
    let root_linux = to_linux(root)?;
    match language {
        "zig" => {
            let text = std::fs::read_to_string(root.join("build.zig")).unwrap_or_default();
            // `.name = "app"` in addExecutable.
            let name = text
                .split(".name")
                .skip(1)
                .find_map(|t| t.split('"').nth(1).map(str::to_string))
                .unwrap_or_else(|| crate::codegen::package_name(root));
            Some(format!("{root_linux}/zig-out/bin/{name}"))
        }
        "nim" => {
            let nimble = std::fs::read_dir(root)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "nimble"))?;
            let text = std::fs::read_to_string(&nimble).unwrap_or_default();
            let bin = text
                .lines()
                .find(|l| l.trim_start().starts_with("bin"))
                .and_then(|l| l.split('"').nth(1).map(str::to_string));
            let name = bin.unwrap_or_else(|| {
                nimble
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            Some(format!("{root_linux}/{name}"))
        }
        _ => None,
    }
}

/// A test command made to run inside `distro`: the program by its name
/// (the Windows `cargo.exe` is `cargo` there), in the mapped folder, with
/// cargo's own target folder for the distribution.
pub fn wrap_test_command(
    distro: &str,
    c: &crate::lang::testing::TestCommand,
) -> crate::lang::testing::TestCommand {
    // A Windows path, whatever the host's own separator.
    let program = c.program.to_string_lossy();
    let file = program.rsplit(['\\', '/']).next().unwrap_or_default();
    let program = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    let program = if program.is_empty() {
        "cargo".to_string()
    } else {
        program.to_string()
    };
    let dir_linux = to_linux(&c.dir).unwrap_or_else(|| ".".into());
    let mut script = String::new();
    if program == "cargo" {
        let name = crate::codegen::package_name(&c.dir);
        script.push_str(&format!(
            "export CARGO_TARGET_DIR={}; ",
            target_dir_expr(&name)
        ));
    }
    script.push_str("exec ");
    script.push_str(&sh_line(&program, &c.args));
    crate::lang::testing::TestCommand {
        program: wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe")),
        args: script_args(distro, Some(&dir_linux), &script),
        dir: c.dir.clone(),
    }
}

/// A message about the WSL target (no file).
pub fn note(text: impl Into<String>) -> BuildMessage {
    BuildMessage {
        level: "note".into(),
        text: text.into(),
        file: None,
        line: 0,
        column: 0,
        detail: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{PathMap, Target};

    #[test]
    fn options_list_each_language_s_wsl_toolchain() {
        let t = |name: &str, version: &str| WslTool {
            name: name.into(),
            path: format!("/usr/bin/{name}"),
            version: version.into(),
        };
        let arch = vec![
            t("cargo", "cargo 1.96.0 (abc 2026-01-01)"),
            t("rustc", "rustc 1.96.0"),
            t("zig", "0.15.1"),
            t("gdb", "GNU gdb 16.2"),
        ];
        let found = vec![
            ("Arch".to_string(), Some(arch)),
            ("Ubuntu".to_string(), None),
        ];
        assert_eq!(
            language_line("rust", &found),
            "In WSL:  Arch: cargo 1.96.0, rustc 1.96.0;  Ubuntu: checking..."
        );
        assert_eq!(
            language_line("zig", &found[..1]),
            "In WSL:  Arch: zig 0.15.1"
        );
        assert_eq!(
            language_line("nim", &found[..1]),
            "In WSL:  Arch: not installed"
        );
        assert_eq!(
            language_line("rust", &[]),
            "In WSL: no distribution installed."
        );
        assert_eq!(version_number("GNU gdb (GDB) 16.2"), "16.2");
        assert_eq!(
            version_number("nimble v0.20.1 compiled at 2026-09-07 12:00:00"),
            "0.20.1"
        );
    }

    #[test]
    fn paths_map_both_ways() {
        assert_eq!(
            to_linux(Path::new(r"C:\code\RustStudio\src\main.rs")).as_deref(),
            Some("/mnt/c/code/RustStudio/src/main.rs")
        );
        assert_eq!(to_linux(Path::new(r"d:\")).as_deref(), Some("/mnt/d"));
        assert_eq!(to_linux(Path::new("C:/a/b")).as_deref(), Some("/mnt/c/a/b"));
        assert_eq!(
            to_linux(Path::new(r"\\?\C:\a\b")).as_deref(),
            Some("/mnt/c/a/b")
        );
        assert_eq!(
            to_linux(Path::new(r"\\wsl$\Arch\home\me\p")).as_deref(),
            Some("/home/me/p")
        );
        assert_eq!(
            to_linux(Path::new(r"\\wsl.localhost\Arch\home\me")).as_deref(),
            Some("/home/me")
        );
        assert_eq!(to_linux(Path::new(r"\\server\share\x")), None);
        assert_eq!(to_linux(Path::new("relative/x")), None);
        assert_eq!(
            to_windows("/mnt/c/code/x.rs", "Arch"),
            PathBuf::from(r"C:\code\x.rs")
        );
        assert_eq!(
            to_windows("/home/me/x", "Arch"),
            PathBuf::from(r"\\wsl.localhost\Arch\home\me\x")
        );
        assert_eq!(
            to_windows("src/main.rs", "Arch"),
            PathBuf::from("src/main.rs")
        );
        let m = PathMap::new("Arch");
        let p = Path::new(r"C:\Users\me\proj\src\lib.rs");
        assert_eq!(m.local(&m.remote(p)), p);
    }

    #[test]
    fn output_lines_get_windows_paths() {
        assert_eq!(
            map_text_paths("/mnt/c/p/src/main.zig:3:5: error: x"),
            r"C:\p\src\main.zig:3:5: error: x"
        );
        assert_eq!(map_text_paths("  --> /mnt/d/a b"), r"  --> D:\a b");
        assert_eq!(
            map_text_paths("see (/mnt/c/x.nim) and /usr/lib"),
            r"see (C:\x.nim) and /usr/lib"
        );
        assert_eq!(map_text_paths("a/mnt/c/x"), "a/mnt/c/x");
        assert_eq!(map_text_paths("/mnt/wsl/x"), "/mnt/wsl/x");
        if !cfg!(windows) {
            return; // `C:\p` is a Windows path only there.
        }
        let m = read_tool_line(
            Path::new(r"C:\p"),
            "/mnt/c/p/src/main.zig:3:5: error: expected ';'",
        );
        match m {
            LineKind::Message(b) => {
                assert_eq!(b.file.as_deref(), Some(Path::new(r"C:\p\src\main.zig")));
                assert_eq!((b.line, b.column), (3, 5));
            }
            _ => panic!("not a message"),
        }
    }

    #[test]
    fn commands_never_go_through_the_login_shell() {
        let (prog, args) = exec_command(
            "Arch",
            Some("/mnt/c/p"),
            "/home/me/.cache/final-forge/target/p/debug/p",
            &["a b".into(), "it's".into()],
            &[("RUST_LOG".into(), "debug".into())],
        );
        assert!(prog.to_string_lossy().to_lowercase().ends_with("wsl.exe"));
        assert_eq!(
            &args[..6],
            ["-d", "Arch", "--cd", "/mnt/c/p", "--exec", "bash"]
        );
        assert_eq!(args[6], "-lc");
        assert!(args[7].starts_with(PATH_PREFIX), "{}", args[7]);
        assert!(args[7].ends_with(r#"export RUST_LOG=debug; exec /home/me/.cache/final-forge/target/p/debug/p 'a b' 'it'\''s'"#), "{}", args[7]);
        assert_eq!(sh_quote("plain-1.0"), "plain-1.0");
        let mut s = String::new();
        export_env(
            &mut s,
            &[
                ("A_1".into(), "x y".into()),
                ("X;rm -rf ~".into(), "1".into()),
                ("1A".into(), "1".into()),
            ],
        );
        assert_eq!(s, "export A_1='x y'; ");
        // A multi-byte character where the share prefix ends: no panic.
        assert_eq!(to_linux(Path::new("\\\\wslx\u{e9}y\\z")), None);
        assert_eq!(Target::parse("wsl:Arch"), Target::Wsl("Arch".into()));
        assert_eq!(Target::parse(""), Target::Local);
        assert_eq!(Target::parse("wsl:"), Target::Local);
        assert_eq!(Target::Wsl("Arch".into()).id(), "wsl:Arch");
        assert_eq!(Target::Wsl("Arch".into()).label(), "WSL: Arch");
    }

    #[test]
    fn tools_are_read_from_the_detection_script() {
        let out = "cargo|/usr/sbin/cargo|cargo 1.96.0-nightly (90ed291a5 2026-03-05)\nzig|/usr/sbin/zig|0.17.0\nnoise\nperf|relative|x\ngdb|/usr/sbin/gdb|GNU gdb (GDB) 18.1\n";
        let t = parse_tools(out);
        assert_eq!(
            t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["cargo", "zig", "gdb"]
        );
        assert_eq!(t[1].version, "0.17.0");
        assert!(detect_script().contains("command -v"));
        assert!(install_hint("perf").contains("pacman"));
    }

    #[test]
    fn cargo_messages_from_wsl_point_at_windows_files() {
        let root = Path::new(r"C:\p");
        let map = PathMap::new("Arch");
        let caught = Caught::default();
        let msg = r#"{"reason":"compiler-message","package_id":"p 0.1.0 (path+file:///mnt/c/p)","manifest_path":"/mnt/c/p/Cargo.toml","target":{"kind":["bin"],"crate_types":["bin"],"name":"p","src_path":"/mnt/c/p/src/main.rs","edition":"2021","doc":true,"doctest":false,"test":true},"message":{"rendered":"error: x\n --> /mnt/c/p/src/main.rs:2:5\n","$message_type":"diagnostic","children":[],"code":null,"level":"error","message":"x","spans":[{"byte_end":1,"byte_start":0,"column_end":6,"column_start":5,"expansion":null,"file_name":"/mnt/c/p/src/main.rs","is_primary":true,"label":null,"line_end":2,"line_start":2,"suggested_replacement":null,"suggestion_applicability":null,"text":[]}]}}"#;
        match read_cargo_line(
            root,
            &map,
            msg,
            "/mnt/c/p/Cargo.toml",
            &crate::workflow::cargo::Wanted::Main,
            &caught,
        ) {
            LineKind::Message(b) => {
                if cfg!(windows) {
                    assert_eq!(b.file.as_deref(), Some(Path::new(r"C:\p\src\main.rs")));
                }
                assert!(b.detail.contains(r"C:\p\src\main.rs"), "{}", b.detail);
            }
            _ => panic!("not a message"),
        }
        let art = r#"{"reason":"compiler-artifact","package_id":"p 0.1.0 (path+file:///mnt/c/p)","manifest_path":"/mnt/c/p/Cargo.toml","target":{"kind":["bin"],"crate_types":["bin"],"name":"p","src_path":"/mnt/c/p/src/main.rs","edition":"2021","doc":true,"doctest":false,"test":true},"profile":{"opt_level":"0","debuginfo":2,"debug_assertions":true,"overflow_checks":true,"test":false},"features":[],"filenames":["/home/me/.cache/final-forge/target/p/debug/p"],"executable":"/home/me/.cache/final-forge/target/p/debug/p","fresh":false}"#;
        assert!(matches!(
            read_cargo_line(
                root,
                &map,
                art,
                "/mnt/c/p/Cargo.toml",
                &crate::workflow::cargo::Wanted::Main,
                &caught
            ),
            LineKind::Skip
        ));
        assert_eq!(
            caught.executable().as_deref(),
            Some("/home/me/.cache/final-forge/target/p/debug/p")
        );
        assert!(
            matches!(read_cargo_line(root, &map, "   Compiling p v0.1.0 (/mnt/c/p)", "", &crate::workflow::cargo::Wanted::Main, &caught), LineKind::Status(s) if s.contains(r"C:\p"))
        );
    }

    #[test]
    fn test_commands_run_inside_the_distribution() {
        let c = crate::lang::testing::TestCommand::new(
            r"C:\Users\me\.cargo\bin\cargo.exe",
            &["test", "--", "--exact", "a b"],
            Path::new(r"C:\p"),
        );
        let w = wrap_test_command("Arch", &c);
        assert!(
            w.program
                .to_string_lossy()
                .to_lowercase()
                .ends_with("wsl.exe")
        );
        assert_eq!(&w.args[..4], ["-d", "Arch", "--cd", "/mnt/c/p"]);
        assert!(
            w.args
                .last()
                .unwrap()
                .ends_with("exec cargo test -- --exact 'a b'"),
            "{:?}",
            w.args
        );
        assert!(w.args.last().unwrap().contains("CARGO_TARGET_DIR="));
    }

    /// Runs only where WSL has a distribution.
    #[test]
    #[ignore = "external: a WSL distribution"]
    fn a_script_runs_in_the_first_distribution() {
        let d = distros().into_iter().next().expect("a WSL distribution");
        let (out, ok) =
            run_script(&d, Some("/mnt/c"), "pwd; echo \"$0 ok\"").expect("wsl.exe runs");
        assert!(ok, "{out}");
        assert!(out.contains("/mnt/c") && out.contains("ok"), "{out}");
    }
}
