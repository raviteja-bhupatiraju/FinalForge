//! The Rust toolchain the IDE builds with: where `cargo` is, and, when
//! there is none, the latest stable Rust installed with rustup (the
//! official installer, `-y`: no questions).  rustup puts the toolchain in
//! `~/.cargo/bin`, which the IDE's own `PATH` does not have until it is
//! restarted, so the IDE runs cargo from there by its full path.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// `~/.cargo/bin` (or `$CARGO_HOME/bin`): where rustup installs.
pub fn cargo_bin_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("CARGO_HOME").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(h).join("bin"));
    }
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|h| PathBuf::from(h).join(".cargo").join("bin"))
}

/// `name` on the `PATH`, else in `~/.cargo/bin`.
fn find_tool(name: &str) -> Option<PathBuf> {
    let file = exe(name);
    if let Some(paths) = std::env::var_os("PATH")
        && let Some(p) = std::env::split_paths(&paths)
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
    {
        return Some(p);
    }
    cargo_bin_dir()
        .map(|d| d.join(&file))
        .filter(|p| p.is_file())
}

/// The `rustup` to run (`None`: Rust was not installed with rustup).
pub fn rustup() -> Option<PathBuf> {
    find_tool("rustup")
}

/// The `cargo` to run (`None`: Rust is not installed).
pub fn cargo() -> Option<PathBuf> {
    find_tool("cargo")
}

/// What to start for `cargo`: the found one, else plain `cargo` (whose
/// failure to start then says what is wrong).
pub fn cargo_command() -> PathBuf {
    cargo().unwrap_or_else(|| PathBuf::from(exe("cargo")))
}

/// A `PATH` for the programs cargo starts, with `~/.cargo/bin` in it.
pub fn path_with_cargo_bin() -> Option<std::ffi::OsString> {
    let bin = cargo_bin_dir()?;
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if dirs.iter().any(|d| d == &bin) {
        return None;
    }
    dirs.insert(0, bin);
    std::env::join_paths(dirs).ok()
}

/// A line cargo's rustup proxy prints when it has no toolchain to run.
pub fn means_no_toolchain(line: &str) -> bool {
    line.contains("rustup could not choose a version")
        || line.contains("no default toolchain")
        || line.contains("no override and no default toolchain")
}

fn no_console(cmd: &mut Command) {
    crate::workflow::hide_console(cmd);
}

/// Runs `cmd`, giving `report` each line it prints; Ok when it succeeds.
pub fn run(cmd: Command, what: &str, report: &dyn Fn(String)) -> Result<(), String> {
    run_while(cmd, what, report, &|| true)
}

/// [`run`] that stops when `keep_running` turns false (PKG-12: the user's Cancel): the
/// program and everything it started are ended and the error is `canceled`.  There is no
/// time limit on purpose: ghcup and opam builds legitimately run for half an hour.
pub fn run_while(
    mut cmd: Command,
    what: &str,
    report: &dyn Fn(String),
    keep_running: &dyn Fn() -> bool,
) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_console(&mut cmd);
    crate::workflow::process_tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not run {what}: {e}"))?;
    let tree = crate::workflow::process_tree::ProcessTree::attach(&child);
    // Both streams as they come (rustup reports its progress on standard
    // error).
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|r| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in crate::workflow::lossy_lines(r) {
                // ghcup, cabal and others color their output even when piped.
                let line =
                    String::from_utf8_lossy(&crate::lang::strip_ansi(line.as_bytes())).into_owned();
                let _ = tx.send(line);
            }
        })
    })
    .collect();
    drop(tx);
    let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut canceled = false;
    loop {
        let line = match rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if !keep_running() {
                    canceled = true;
                    tree.kill();
                    let _ = child.kill();
                    break;
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if !keep_running() {
            canceled = true;
            tree.kill();
            let _ = child.kill();
            break;
        }
        if !line.trim().is_empty() {
            report(line.trim_end().to_string());
            if tail.len() == 6 {
                tail.pop_front();
            }
            tail.push_back(line.trim().to_string());
        }
    }
    if canceled {
        // The readers end with the pipes once the tree is gone.
        drop(rx);
        for r in readers {
            let _ = r.join();
        }
        let _ = child.wait();
        return Err("canceled".to_string());
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait().map_err(|e| format!("{what}: {e}"))?;
    // Finished by itself: what it left running (a daemon) is not ours to end.
    tree.release();
    if status.success() {
        Ok(())
    } else if tail.is_empty() {
        Err(format!("{what} failed ({status})"))
    } else {
        Err(format!(
            "{what} failed ({status}); it printed: {}",
            tail.into_iter().collect::<Vec<_>>().join(" | ")
        ))
    }
}

/// The rustup installer's address for this machine.
#[cfg(windows)]
fn rustup_init_url() -> String {
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86") {
        "i686"
    } else {
        "x86_64"
    };
    format!("https://static.rust-lang.org/rustup/dist/{arch}-pc-windows-msvc/rustup-init.exe")
}

/// What [`install_latest`] will run, for the user to agree to.
pub fn install_latest_description() -> String {
    const ARGS: &str = "--profile default --component rust-analyzer";
    if find_tool("rustup").is_some() {
        return format!("rustup toolchain install stable {ARGS}, then rustup default stable");
    }
    #[cfg(windows)]
    {
        format!(
            "download {} and run: rustup-init.exe -y --default-toolchain stable {ARGS}",
            rustup_init_url()
        )
    }
    #[cfg(not(windows))]
    {
        format!(
            "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable {ARGS}"
        )
    }
}

/// Installs the latest stable Rust (cargo, rustc, rust-analyzer) and
/// returns the `cargo` to run.  With rustup there already, it installs the
/// stable toolchain and makes it the default; otherwise it fetches the
/// rustup installer and runs it unattended.  Runs minutes: call it on a
/// worker thread; `report` hears what happens.
pub fn install_latest(report: &dyn Fn(String)) -> Result<PathBuf, String> {
    if let Some(rustup) = find_tool("rustup") {
        report("rustup is installed: installing the latest stable Rust with it...".into());
        let mut cmd = Command::new(&rustup);
        cmd.args([
            "toolchain",
            "install",
            "stable",
            "--profile",
            "default",
            "--component",
            "rust-analyzer",
        ]);
        run(cmd, "rustup toolchain install", report)?;
        let mut cmd = Command::new(&rustup);
        cmd.args(["default", "stable"]);
        run(cmd, "rustup default stable", report)?;
    } else {
        install_rustup(report)?;
    }
    let cargo = cargo().ok_or("the installation finished, but cargo is not in ~/.cargo/bin")?;
    let mut cmd = Command::new(&cargo);
    cmd.arg("--version");
    run(cmd, "cargo --version", report)?;
    Ok(cargo)
}

/// A fresh private directory in the temp folder (created, never reused:
/// `create_dir` fails when the name exists; mode 0700 on unix).
fn private_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for n in 0..1000u32 {
        let dir = crate::tempdirs::system_temp_dir()
            .join(format!("{prefix}-{}-{nanos}-{n}", std::process::id()));
        #[allow(unused_mut)]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err("no private temporary folder could be made".into())
}

#[cfg(windows)]
fn install_rustup(report: &dyn Fn(String)) -> Result<(), String> {
    let url = rustup_init_url();
    let dir = private_temp_dir("final-forge-rustup")?;
    let r = install_rustup_in(&dir, &url, report);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

#[cfg(windows)]
fn install_rustup_in(dir: &Path, url: &str, report: &dyn Fn(String)) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let init = dir.join("rustup-init.exe");
    report(format!("Downloading the Rust installer ({url})..."));
    crate::httpcompat::download(url, &init, 100 * 1024 * 1024, 600)
        .map_err(|e| format!("the download of the Rust installer failed: {e}"))?;
    let sum =
        crate::httpcompat::get_bytes(&format!("{url}.sha256"), &[], 4096, 60).map_err(|_| {
            "the checksum of the Rust installer could not be fetched: it was not run".to_string()
        })?;
    let want = String::from_utf8_lossy(&sum)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if want.len() != 64 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(
            "the published checksum of the Rust installer is malformed: it was not run".into(),
        );
    }
    let bytes = std::fs::read(&init).map_err(|e| format!("{}: {e}", init.display()))?;
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    drop(bytes);
    if got != want {
        let _ = std::fs::remove_file(&init);
        return Err(format!(
            "the Rust installer's SHA-256 is {got}, not the published {want}: it was not run"
        ));
    }
    report("Installing the latest stable Rust (rustup-init -y): a few minutes...".into());
    // rustup also adds ~/.cargo/bin to the user's PATH, for other programs
    // (and the IDE's next start).
    let mut cmd = Command::new(&init);
    cmd.args([
        "-y",
        "--default-toolchain",
        "stable",
        "--profile",
        "default",
        "--component",
        "rust-analyzer",
    ]);
    run(cmd, "rustup-init", report)
}

#[cfg(not(windows))]
fn install_rustup(report: &dyn Fn(String)) -> Result<(), String> {
    let dir = private_temp_dir("final-forge-rustup")?;
    let r = install_rustup_in(&dir, report);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

#[cfg(not(windows))]
fn install_rustup_in(dir: &Path, report: &dyn Fn(String)) -> Result<(), String> {
    // The script goes to a file first: a truncated download is not run
    // (curl fails on it), as it would be piped into `sh`.
    let script = dir.join("rustup-init.sh");
    report("Downloading the Rust installer (sh.rustup.rs)...".into());
    crate::httpcompat::download("https://sh.rustup.rs", &script, 4 * 1024 * 1024, 120)
        .map_err(|e| format!("the download of the Rust installer failed: {e}"))?;
    report("Installing the latest stable Rust (rustup -y): a few minutes...".into());
    let mut cmd = Command::new("sh");
    cmd.arg(&script).args([
        "-y",
        "--default-toolchain",
        "stable",
        "--profile",
        "default",
        "--component",
        "rust-analyzer",
    ]);
    run(cmd, "the rustup installer", report)
}

// ---- what is wrong with the installed Rust, and how to fix it -------------------

/// A Rust release, `1.98.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The first version number in `text`: `rustc 1.96.0 (abc 2026-01-01)`, `1.98`, `"1.85.1"`.
    pub fn parse(text: &str) -> Option<Version> {
        text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .find_map(|word| {
                let mut parts = word.trim_matches('.').split('.');
                let major = parts.next()?.parse().ok()?;
                let minor = parts.next()?.parse().ok()?;
                let patch = parts.next().map_or(Some(0), |p| p.parse().ok())?;
                // `2026.01.01` is a date, not a Rust release.
                (major < 100).then_some(Version(major, minor, patch))
            })
    }

    /// `1.98` for a release without a patch number, else `1.96.2`.
    pub fn short(&self) -> String {
        if self.2 == 0 {
            format!("{}.{}", self.0, self.1)
        } else {
            self.full()
        }
    }

    pub fn full(&self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The oldest Rust that knows the edition.
pub fn edition_minimum(edition: &str) -> Option<Version> {
    Some(match edition.trim() {
        "2015" => Version(1, 0, 0),
        "2018" => Version(1, 31, 0),
        "2021" => Version(1, 56, 0),
        "2024" => Version(1, 85, 0),
        _ => return None,
    })
}

/// The value of `key = "value"` in the `[package]` table of a manifest.
pub fn package_field(manifest: &str, key: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package
            && let Some(rest) = line.strip_prefix(key)
            && let Some(value) = rest.trim_start().strip_prefix('=')
        {
            return Some(
                value
                    .split('#')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches('"')
                    .to_string(),
            );
        }
    }
    None
}

/// The Rust a project needs and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub version: Version,
    pub why: String,
}

/// The oldest Rust that builds the project with `manifest`: the newest of its `rust-version`, its
/// edition's minimum and, for a project that uses CCL, CCL's own `rust-version` (`ccl_manifest`).
pub fn project_need(manifest: &str, ccl_manifest: Option<&str>) -> Option<Need> {
    let mut best: Option<Need> = None;
    let mut consider = |version: Option<Version>, why: String| {
        if let Some(version) = version
            && best.as_ref().is_none_or(|b| version > b.version)
        {
            best = Some(Need { version, why });
        }
    };
    consider(
        package_field(manifest, "rust-version").and_then(|v| Version::parse(&v)),
        "the project's rust-version".into(),
    );
    if let Some(e) = package_field(manifest, "edition") {
        consider(edition_minimum(&e), format!("edition {e}"));
    }
    if manifest.contains("ccl")
        && let Some(ccl) = ccl_manifest
    {
        consider(
            package_field(ccl, "rust-version").and_then(|v| Version::parse(&v)),
            "CCL, which the project uses,".into(),
        );
    }
    best
}

/// What is wrong with the Rust installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A rustup component is not installed for the toolchain (`rust-analyzer`, `rustfmt`, `clippy`).
    ComponentMissing {
        component: String,
        toolchain: Option<String>,
    },
    /// The compiler or cargo is older than the project needs.
    TooOld {
        needed: Option<Version>,
        installed: Option<Version>,
    },
}

/// The rustup component a proxy binary comes from (`rust-analyzer.exe` is rust-analyzer's).
pub fn component_of(binary: &str) -> &'static str {
    let name = binary.trim().trim_end_matches(".exe");
    match name {
        "rust-analyzer" => "rust-analyzer",
        "rustfmt" | "cargo-fmt" => "rustfmt",
        "cargo-clippy" | "clippy-driver" | "clippy" => "clippy",
        _ => "",
    }
}

/// What a line cargo, rustc or the rustup proxy printed says is wrong, if it says so.
pub fn diagnose(line: &str) -> Option<Problem> {
    let lower = line.to_ascii_lowercase();
    // `error: Unknown binary 'rust-analyzer.exe' in official toolchain 'stable-x86_64-pc-windows-msvc'.`
    // and newer rustup's `'cargo-clippy.exe' is not installed for the toolchain '...'`.
    if lower.contains("unknown binary '") || lower.contains("is not installed for the toolchain") {
        let binary = line.split('\'').nth(1).unwrap_or("");
        let component = component_of(binary);
        let toolchain = line
            .rsplit_once("toolchain '")
            .and_then(|(_, rest)| rest.split('\'').next())
            .map(str::to_string);
        return Some(Problem::ComponentMissing {
            component: if component.is_empty() {
                binary.trim_end_matches(".exe").to_string()
            } else {
                component.to_string()
            },
            toolchain,
        });
    }
    // `package `x` cannot be built because it requires rustc 1.85 or newer, while the currently
    // active rustc version is 1.80.0`
    if let Some((_, after)) = lower.split_once("requires rustc ") {
        let installed = lower
            .split_once("rustc version is ")
            .and_then(|(_, v)| Version::parse(v));
        return Some(Problem::TooOld {
            needed: Version::parse(after),
            installed,
        });
    }
    // Cargo and rustc before 1.85 do not know the 2024 edition.
    if lower.contains("edition2024")
        || (lower.contains("edition")
            && lower.contains("2024")
            && (lower.contains("unstable")
                || lower.contains("not stable")
                || lower.contains("unknown edition")))
    {
        return Some(Problem::TooOld {
            needed: Some(Version(1, 85, 0)),
            installed: None,
        });
    }
    if lower.contains("lock file version") && lower.contains("requires") {
        return Some(Problem::TooOld {
            needed: None,
            installed: None,
        });
    }
    None
}

/// Runs `cmd` and returns whether it succeeded with what it printed (both streams).
fn output_of(mut cmd: Command) -> Option<(bool, String)> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_console(&mut cmd);
    let out = cmd.output().ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), text))
}

/// Whether the rust-analyzer at `program` (usually rustup's proxy in `~/.cargo/bin`) can run: the
/// proxy exists even when the component is not installed, and then says so when it is started.
pub fn analyzer_problem(program: &Path) -> Option<Problem> {
    let (ok, text) = output_of({
        let mut c = Command::new(program);
        c.arg("--version");
        c
    })?;
    if ok {
        None
    } else {
        text.lines().find_map(diagnose)
    }
}

/// The components among `rust-analyzer`, `rustfmt` and `clippy` that are not installed (checks
/// by running them: a few hundred milliseconds, so call it on a worker thread).
/// `analyzer`: the rust-analyzer found, if any.
pub fn missing_components(analyzer: Option<&Path>, cargo: &Path) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if analyzer.is_none_or(|a| analyzer_problem(a).is_some()) {
        missing.push("rust-analyzer");
    }
    for (sub, component) in [("fmt", "rustfmt"), ("clippy", "clippy")] {
        let mut c = Command::new(cargo);
        c.args([sub, "--version"]);
        if let Some(path) = path_with_cargo_bin() {
            c.env("PATH", path);
        }
        // Only a "not installed" answer counts: a cargo that cannot run at all is another problem.
        if let Some((false, text)) = output_of(c)
            && (text
                .lines()
                .any(|l| matches!(diagnose(l), Some(Problem::ComponentMissing { .. })))
                || text.contains("no such command"))
        {
            missing.push(component);
        }
    }
    missing
}

/// The Rust the project in `dir` needs, from its manifest and CCL's (`ccl_dir`).
pub fn need_of_project(dir: &Path, ccl_dir: Option<&Path>) -> Option<Need> {
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let ccl = ccl_dir.and_then(|d| {
        std::fs::read_to_string(d.join("crates").join("ccl").join("Cargo.toml")).ok()
    });
    project_need(&manifest, ccl.as_deref())
}

/// The lines that explain `problem` for the Messages and Output panes: what happened in plain
/// words, the one action to take and the command to run by hand if the menu is out of reach.
/// `installed` is the Rust found now, `need` what the project needs.
pub fn explain(problem: &Problem, installed: Option<Version>, need: Option<&Need>) -> Vec<String> {
    match problem {
        Problem::ComponentMissing {
            component,
            toolchain,
        } => {
            let of = toolchain
                .as_deref()
                .map(|t| format!(" for the Rust toolchain '{t}'"))
                .unwrap_or_default();
            let (what, menu) = match component.as_str() {
                "rust-analyzer" => (
                    "It gives completion, go to definition and error marks while you type; until it is installed Rust files are only colored.",
                    "Tools > Install rust-analyzer",
                ),
                "rustfmt" => (
                    "It formats the code (Format Source).",
                    "Tools > Install rust-analyzer (it installs rustfmt and clippy too)",
                ),
                _ => (
                    "It gives the lint warnings.",
                    "Tools > Install rust-analyzer (it installs rustfmt and clippy too)",
                ),
            };
            vec![
                format!("{component} is not installed{of}."),
                what.to_string(),
                format!("To fix it: {menu}, or click the rust-analyzer message in the status bar."),
                format!("Or run this in a terminal: rustup component add {component}"),
            ]
        }
        Problem::TooOld {
            needed,
            installed: from_cargo,
        } => {
            let installed = from_cargo.or(installed);
            let needed = needed.or(need.map(|n| n.version));
            let now = installed.map_or("an older Rust".to_string(), |v| {
                format!("Rust {}", v.full())
            });
            let wants = match (needed, need) {
                (Some(v), Some(n)) if n.version == v => {
                    format!("Rust {} or newer ({} needs it)", v.short(), n.why)
                }
                (Some(v), _) => format!("Rust {} or newer", v.short()),
                _ => "a newer Rust".to_string(),
            };
            vec![
                format!("This project needs {wants}, but {now} is installed."),
                "To fix it: Tools > Update Rust Toolchain... (it runs rustup update stable), then build again.".to_string(),
                "Or run this in a terminal: rustup update stable".to_string(),
            ]
        }
    }
}

/// The one line for the status bar.
pub fn status_line(problem: &Problem) -> String {
    match problem {
        Problem::ComponentMissing { component, .. } => format!("{component} is not installed: Tools > Install rust-analyzer, or run: rustup component add {component}"),
        Problem::TooOld { .. } => "The installed Rust is too old for this project: Tools > Update Rust Toolchain, or run: rustup update stable".to_string(),
    }
}

/// What the fix runs: `(program, arguments)`, in order.  `update`: the toolchain too; `components`:
/// the rustup components to add.
pub fn fix_commands(update: bool, components: &[&str]) -> Vec<(&'static str, Vec<String>)> {
    let mut steps: Vec<(&'static str, Vec<String>)> = Vec::new();
    if update {
        steps.push(("rustup", vec!["update".into(), "stable".into()]));
    }
    if !components.is_empty() {
        let mut args = vec!["component".to_string(), "add".to_string()];
        args.extend(components.iter().map(|c| c.to_string()));
        steps.push(("rustup", args));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PKG-12: Cancel ends the program and what it started.
    #[cfg(unix)]
    #[test]
    // Ticket: pkg12.
    fn run_while_ends_a_canceled_program_and_its_children() {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let f = flag.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            f.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo hi; sleep 30 & sleep 30"]);
        let start = std::time::Instant::now();
        let r = run_while(cmd, "sleeper", &|_| {}, &|| {
            flag.load(std::sync::atomic::Ordering::SeqCst)
        });
        assert_eq!(r, Err("canceled".to_string()));
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_missing_toolchain_is_recognised_in_cargos_words() {
        assert!(means_no_toolchain(
            "error: rustup could not choose a version of cargo to run, because one wasn't specified explicitly, and no default is configured."
        ));
        assert!(!means_no_toolchain("   Compiling app v0.1.0 (C:\\app)"));
    }

    #[test]
    fn versions_are_read_from_the_tools_own_words() {
        assert_eq!(
            Version::parse("rustc 1.96.0 (abc123 2026-01-01)"),
            Some(Version(1, 96, 0))
        );
        assert_eq!(
            Version::parse("cargo 1.98.1 (def 2026-05-01)"),
            Some(Version(1, 98, 1))
        );
        assert_eq!(Version::parse("\"1.98\""), Some(Version(1, 98, 0)));
        assert_eq!(Version::parse("nothing here"), None);
        assert!(Version(1, 80, 0) < Version(1, 85, 0) && Version(1, 98, 0) > Version(1, 85, 2));
        assert_eq!(Version(1, 98, 0).short(), "1.98");
        assert_eq!(Version(1, 96, 2).short(), "1.96.2");
    }

    #[test]
    fn a_project_needs_the_newest_of_its_rust_version_edition_and_ccl() {
        let app = "[package]\nname = \"app\"\nedition = \"2024\"\n\n[dependencies]\nccl = { path = \"../ccl\" }\n";
        let ccl = "[package]\nname = \"ccl\"\nrust-version = \"1.98\"\n";
        let n = project_need(app, Some(ccl)).unwrap();
        assert_eq!(n.version, Version(1, 98, 0));
        assert!(n.why.contains("CCL"));
        // Without CCL, the edition decides; the project's own rust-version can beat it.
        assert_eq!(project_need(app, None).unwrap().version, Version(1, 85, 0));
        let pinned = "[package]\nrust-version = \"1.90\" # newer\nedition = \"2021\"\n";
        let n = project_need(pinned, None).unwrap();
        assert_eq!(
            (n.version, n.why.as_str()),
            (Version(1, 90, 0), "the project's rust-version")
        );
        // A key of another table is not the package's.
        assert_eq!(
            package_field("[workspace.package]\nedition = \"2024\"\n", "edition"),
            None
        );
        assert_eq!(project_need("[package]\nname = \"x\"\n", None), None);
    }

    #[test]
    fn the_rustup_proxys_complaint_about_a_missing_component_is_recognised() {
        // Exactly what the user saw.
        let p = diagnose("error: Unknown binary 'rust-analyzer.exe' in official toolchain 'stable-x86_64-pc-windows-msvc'.").unwrap();
        assert_eq!(
            p,
            Problem::ComponentMissing {
                component: "rust-analyzer".into(),
                toolchain: Some("stable-x86_64-pc-windows-msvc".into())
            }
        );
        let p = diagnose("error: 'cargo-clippy.exe' is not installed for the toolchain 'stable-x86_64-unknown-linux-gnu'.").unwrap();
        assert_eq!(
            p,
            Problem::ComponentMissing {
                component: "clippy".into(),
                toolchain: Some("stable-x86_64-unknown-linux-gnu".into())
            }
        );
        assert_eq!(diagnose("   Compiling app v0.1.0"), None);
    }

    #[test]
    fn an_old_compiler_is_recognised_in_cargos_and_rustcs_words() {
        let p = diagnose("error: package `ccl v0.1.0` cannot be built because it requires rustc 1.98 or newer, while the currently active rustc version is 1.80.0").unwrap();
        assert_eq!(
            p,
            Problem::TooOld {
                needed: Some(Version(1, 98, 0)),
                installed: Some(Version(1, 80, 0))
            }
        );
        let p =
            diagnose("error: failed to parse manifest: feature `edition2024` is required").unwrap();
        assert_eq!(
            p,
            Problem::TooOld {
                needed: Some(Version(1, 85, 0)),
                installed: None
            }
        );
        assert!(matches!(
            diagnose("error: lock file version 4 requires `-Znext-lockfile-bump`"),
            Some(Problem::TooOld { .. })
        ));
        assert_eq!(diagnose("warning: unused variable: `x`"), None);
    }

    #[test]
    fn the_explanations_say_what_happened_what_to_do_and_the_command_to_run_by_hand() {
        let missing = Problem::ComponentMissing {
            component: "rust-analyzer".into(),
            toolchain: Some("stable-x86_64-pc-windows-msvc".into()),
        };
        let text = explain(&missing, None, None).join("\n");
        assert!(text.contains("rust-analyzer is not installed for the Rust toolchain 'stable-x86_64-pc-windows-msvc'"), "{text}");
        assert!(
            text.contains("Tools > Install rust-analyzer") && text.contains("status bar"),
            "{text}"
        );
        assert!(
            text.contains("rustup component add rust-analyzer"),
            "{text}"
        );
        assert!(
            status_line(&missing).contains("Tools > Install rust-analyzer")
                && status_line(&missing).contains("rustup component add rust-analyzer")
        );
        let need = Need {
            version: Version(1, 98, 0),
            why: "CCL, which the project uses,".into(),
        };
        let old = Problem::TooOld {
            needed: Some(Version(1, 98, 0)),
            installed: None,
        };
        let text = explain(&old, Some(Version(1, 80, 0)), Some(&need)).join("\n");
        assert!(text.contains("needs Rust 1.98 or newer (CCL, which the project uses, needs it), but Rust 1.80.0 is installed"), "{text}");
        assert!(
            text.contains("Tools > Update Rust Toolchain") && text.contains("rustup update stable"),
            "{text}"
        );
        assert!(status_line(&old).contains("Update Rust Toolchain"));
    }

    #[test]
    fn the_fix_runs_rustup_update_and_adds_the_missing_components() {
        assert_eq!(
            fix_commands(true, &["rust-analyzer", "clippy"]),
            vec![
                ("rustup", vec!["update".to_string(), "stable".into()]),
                (
                    "rustup",
                    vec![
                        "component".to_string(),
                        "add".into(),
                        "rust-analyzer".into(),
                        "clippy".into()
                    ]
                )
            ]
        );
        assert_eq!(fix_commands(false, &["rustfmt"]).len(), 1);
        assert!(fix_commands(false, &[]).is_empty());
    }

    /// A script that stands in for a rustup proxy: prints `text` to standard error and fails.
    #[cfg(unix)]
    fn fake_proxy(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    #[cfg(unix)]
    fn a_proxy_without_its_component_is_found_out_by_running_it() {
        let dir = std::env::temp_dir().join(format!("rs_toolchain_proxy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let broken = fake_proxy(
            &dir,
            "rust-analyzer",
            "echo \"error: Unknown binary 'rust-analyzer' in official toolchain 'stable-x86_64-unknown-linux-gnu'.\" >&2; exit 1",
        );
        assert_eq!(
            analyzer_problem(&broken),
            Some(Problem::ComponentMissing {
                component: "rust-analyzer".into(),
                toolchain: Some("stable-x86_64-unknown-linux-gnu".into())
            })
        );
        let working = fake_proxy(&dir, "ra-ok", "echo 'rust-analyzer 1.98.0'");
        assert_eq!(analyzer_problem(&working), None);
        // cargo without rustfmt, with clippy: only rustfmt (and the broken analyzer) are missing.
        let cargo = fake_proxy(
            &dir,
            "cargo",
            "case \"$1\" in fmt) echo \"error: 'cargo-fmt' is not installed for the toolchain 'stable-x86_64-unknown-linux-gnu'.\" >&2; exit 1;; *) echo \"cargo $1 1.98.0\";; esac",
        );
        assert_eq!(
            missing_components(Some(&broken), &cargo),
            vec!["rust-analyzer", "rustfmt"]
        );
        assert_eq!(missing_components(Some(&working), &cargo), vec!["rustfmt"]);
        assert_eq!(
            missing_components(None, &cargo),
            vec!["rust-analyzer", "rustfmt"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
