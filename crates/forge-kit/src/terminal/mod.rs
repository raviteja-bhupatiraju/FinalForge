//! The integrated terminal's logic (its pane is
//! `designer/ide/features/terminal.rs`): the shells installed (PowerShell,
//! Command Prompt, Git Bash and the WSL distributions on Windows; `$SHELL`
//! and the usual shells elsewhere), the environment a terminal gets (the
//! toolchains the IDE builds with on its `PATH`), the command line that
//! runs a project in a terminal, and where a clicked `file:line` link
//! points.

use std::path::{Path, PathBuf};

use ccl::extra::PtyCommand;

/// A shell the terminal can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// Stable (`pwsh`, `cmd`, `gitbash`, `wsl:Ubuntu`, `/bin/bash`).
    pub id: String,
    /// What the menu shows (`PowerShell 7`, `WSL: Ubuntu`).
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl Shell {
    fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        program: impl Into<PathBuf>,
        args: &[&str],
    ) -> Shell {
        Shell {
            id: id.into(),
            name: name.into(),
            program: program.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    /// The command that starts it in `dir` with `path` as its `PATH`.
    pub fn command(&self, dir: Option<&Path>, path: Option<&str>) -> PtyCommand {
        let mut c = PtyCommand::new(self.program.to_string_lossy().to_string())
            .args(self.args.iter().cloned());
        if let Some(d) = dir {
            c = c.cwd(d);
            if self.id.starts_with("wsl") {
                // wsl.exe starts in the Windows folder; `--cd` maps it.
                c.args.insert(0, d.to_string_lossy().to_string());
                c.args.insert(0, "--cd".into());
            }
        }
        // XCUT-08: what the IDE keeps for its children (Run target variables) instead of in its own environment.
        for (k, v) in crate::workflow::child_env() {
            if let Some(v) = v {
                c = c.env(k, v);
            }
        }
        if let Some(p) = path
            && !self.id.starts_with("wsl")
        {
            c = c.env("PATH", p);
        }
        c.env("TERM_PROGRAM", "FinalForge")
    }
}

/// `name` in the directories of `PATH`.
pub fn on_path(name: &str) -> Option<PathBuf> {
    crate::lang::find_on_path(name)
}

/// The shells installed, the default first (the WSL distributions asked
/// for: can wait for WSL, so call it from a worker).
pub fn detect_shells() -> Vec<Shell> {
    shells_with(crate::remote::wsl::distros)
}

/// [`detect_shells`] without waiting: the WSL distributions only when
/// they were asked for already.
pub fn quick_shells() -> Vec<Shell> {
    shells_with(|| crate::remote::wsl::distros_known().unwrap_or_default())
}

#[cfg_attr(not(windows), allow(unused_variables))]
fn shells_with(wsl_distros: impl FnOnce() -> Vec<String>) -> Vec<Shell> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        if let Some(p) = on_path("pwsh.exe") {
            out.push(Shell::new("pwsh", "PowerShell 7", p, &["-NoLogo"]));
        }
        let sysroot = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let ps = sysroot.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if ps.is_file() {
            out.push(Shell::new(
                "powershell",
                "Windows PowerShell",
                ps,
                &["-NoLogo"],
            ));
        }
        let cmd = std::env::var_os("ComSpec")
            .map(PathBuf::from)
            .unwrap_or_else(|| sysroot.join(r"System32\cmd.exe"));
        out.push(Shell::new("cmd", "Command Prompt", cmd, &[]));
        if let Some(bash) = git_bash() {
            out.push(Shell::new("gitbash", "Git Bash", bash, &["--login", "-i"]));
        }
        if let Some(wsl) = crate::remote::wsl::wsl_exe() {
            for d in wsl_distros() {
                out.push(Shell::new(
                    format!("wsl:{d}"),
                    format!("WSL: {d}"),
                    wsl.clone(),
                    &["-d", &d],
                ));
            }
        }
    }
    #[cfg(not(windows))]
    {
        let mut seen: Vec<PathBuf> = Vec::new();
        if let Some(s) = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        {
            seen.push(s.clone());
            out.push(unix_shell(&s));
        }
        for p in [
            "/bin/bash",
            "/usr/bin/zsh",
            "/bin/zsh",
            "/usr/bin/fish",
            "/bin/sh",
        ] {
            let p = PathBuf::from(p);
            if p.is_file() && !seen.iter().any(|s| s.file_name() == p.file_name()) {
                seen.push(p.clone());
                out.push(unix_shell(&p));
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn unix_shell(p: &Path) -> Shell {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    Shell::new(p.to_string_lossy().to_string(), name, p, &["-i"])
}

/// Git for Windows' bash.
#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in [
        "ProgramFiles",
        "ProgramW6432",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
    ] {
        if let Some(d) = std::env::var_os(var) {
            let d = PathBuf::from(d);
            candidates.push(d.join(r"Git\bin\bash.exe"));
            candidates.push(d.join(r"Programs\Git\bin\bash.exe"));
        }
    }
    // Next to git.exe (`...\Git\cmd\git.exe`).
    if let Some(git) = on_path("git.exe")
        && let Some(root) = git.parent().and_then(|p| p.parent())
    {
        candidates.push(root.join(r"bin\bash.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// The distribution names of `wsl -l -q` output (UTF-16LE, or UTF-8 on
/// some builds).
pub fn parse_wsl_list(bytes: &[u8]) -> Vec<String> {
    let text = if bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).take(8).all(|b| *b == 0) {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).to_string()
    };
    text.lines()
        .map(|l| {
            l.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}' || c == '\0')
                .to_string()
        })
        .filter(|l| !l.is_empty() && !l.starts_with("docker-desktop"))
        .collect()
}

/// `PATH` with `dirs` in front (those not on it already); `None` when
/// nothing is added.
pub fn path_with(dirs: &[PathBuf]) -> Option<String> {
    let mut all: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let mut added = false;
    for d in dirs.iter().rev() {
        if !all.iter().any(|x| crate::workspace::same_path(x, d)) {
            all.insert(0, d.clone());
            added = true;
        }
    }
    if !added {
        return None;
    }
    std::env::join_paths(all)
        .ok()
        .map(|p| p.to_string_lossy().to_string())
}

/// The command line that builds and runs a project of language `lang` in
/// a terminal, from the language's build command line (`cargo build
/// --release` becomes `cargo run --release`), with the run parameters.
pub fn run_command_line(lang: &str, build_line: &str, params: &str) -> String {
    let mut line = match lang {
        "zig" => build_line.replacen("zig build", "zig build run", 1),
        _ if build_line.contains(" build") => build_line.replacen(" build", " run", 1),
        _ => build_line.to_string(),
    };
    if !params.trim().is_empty() {
        line.push_str(" -- ");
        line.push_str(params.trim());
    }
    line
}

/// The file a link names: absolute, or relative to the shell's directory,
/// the terminal's start directory or the project.
pub fn resolve_link(
    target: &str,
    cwd: Option<&str>,
    start_dir: Option<&Path>,
    project: Option<&Path>,
) -> Option<PathBuf> {
    let p = PathBuf::from(target);
    if p.is_absolute() {
        return p.is_file().then_some(p);
    }
    // `/c/...` and `/mnt/c/...` (Git Bash, WSL) on Windows.
    #[cfg(windows)]
    if let Some(w) = msys_to_windows(target)
        && w.is_file()
    {
        return Some(w);
    }
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Some(c) = cwd {
        #[cfg(windows)]
        if let Some(w) = msys_to_windows(c) {
            bases.push(w);
        }
        bases.push(PathBuf::from(c));
    }
    bases.extend(start_dir.map(Path::to_path_buf));
    bases.extend(project.map(Path::to_path_buf));
    bases.into_iter().map(|b| b.join(&p)).find(|f| f.is_file())
}

/// `/c/dir/f` or `/mnt/c/dir/f` as `C:\dir\f`.
pub fn msys_to_windows(p: &str) -> Option<PathBuf> {
    let rest = p.strip_prefix("/mnt/").or_else(|| p.strip_prefix('/'))?;
    let mut it = rest.splitn(2, '/');
    let drive = it.next()?;
    if drive.len() != 1 || !drive.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let tail = it.next().unwrap_or("");
    Some(PathBuf::from(format!(
        "{}:\\{}",
        drive.to_ascii_uppercase(),
        tail.replace('/', "\\")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_lines_follow_the_build_lines() {
        assert_eq!(
            run_command_line("rust", "cargo build --release", ""),
            "cargo run --release"
        );
        assert_eq!(
            run_command_line("rust", "cargo build", "a b"),
            "cargo run -- a b"
        );
        assert_eq!(
            run_command_line("zig", "zig build -Doptimize=Debug", ""),
            "zig build run -Doptimize=Debug"
        );
        assert_eq!(
            run_command_line("nim", "nimble build -d:release", ""),
            "nimble run -d:release"
        );
    }

    #[test]
    fn wsl_lists_are_read_as_utf16() {
        let s: Vec<u8> = "Ubuntu\r\nArch\r\n"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(parse_wsl_list(&s), ["Ubuntu", "Arch"]);
        assert_eq!(parse_wsl_list(b"Debian\n"), ["Debian"]);
    }

    #[test]
    fn msys_paths_map_to_drives() {
        assert_eq!(
            msys_to_windows("/c/code/x.rs"),
            Some(PathBuf::from("C:\\code\\x.rs"))
        );
        assert_eq!(
            msys_to_windows("/mnt/d/a/b.zig"),
            Some(PathBuf::from("D:\\a\\b.zig"))
        );
        assert_eq!(msys_to_windows("/usr/lib"), None);
    }

    #[test]
    fn links_resolve_against_the_project() {
        let dir = std::env::temp_dir().join(format!("rs_term_link_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        assert_eq!(
            resolve_link("src/main.rs", None, None, Some(&dir)),
            Some(dir.join("src/main.rs"))
        );
        assert_eq!(resolve_link("src/none.rs", None, None, Some(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shells_are_found() {
        let shells = detect_shells();
        assert!(!shells.is_empty());
        #[cfg(windows)]
        assert!(shells.iter().any(|s| s.id == "cmd"));
    }
}

/// Whether a shell that ended with `code` ended cleanly: exit code 0, or a
/// hangup (the terminal went away, Ctrl+D at some shells): signal 1 on Unix
/// (reported as 129), `STATUS_CONTROL_C_EXIT` (the console was closed) on
/// Windows.
pub fn is_clean_exit(code: i32) -> bool {
    code == 0 || (cfg!(unix) && code == 128 + 1) || (cfg!(windows) && code == 0xC000_013Au32 as i32)
}

/// The signal that ended a program on Unix (the code is 128 plus it).
pub fn signal_of(code: i32) -> Option<i32> {
    (cfg!(unix) && (129..=192).contains(&code)).then(|| code - 128)
}

#[cfg(test)]
mod exit_tests {
    use super::*;

    #[test]
    fn clean_exits() {
        assert!(is_clean_exit(0));
        assert!(!is_clean_exit(3));
        assert!(!is_clean_exit(-1));
        assert_eq!(is_clean_exit(129), cfg!(unix));
        assert_eq!(signal_of(137), if cfg!(unix) { Some(9) } else { None });
        assert_eq!(signal_of(3), None);
    }
}
