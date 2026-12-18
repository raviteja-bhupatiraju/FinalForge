//! Git through its command line (no libgit2: the user's own git, its
//! configuration, credentials and hooks).  Every call runs `git` and
//! waits, so the IDE calls these on worker threads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The git program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Git {
    pub exe: PathBuf,
    /// Run nothing the repository's configuration names ([`Git::restricted`]).
    restricted: bool,
}

/// Where git is: on `PATH`, else where Git for Windows installs.
pub fn find_git() -> Option<PathBuf> {
    if let Some(p) = crate::lang::find_on_path("git") {
        return Some(p);
    }
    let mut dirs = Vec::new();
    if cfg!(windows) {
        for var in [
            "ProgramFiles",
            "ProgramW6432",
            "ProgramFiles(x86)",
            "LOCALAPPDATA",
        ] {
            if let Some(base) = std::env::var_os(var) {
                let base = PathBuf::from(base);
                dirs.push(base.join("Git").join("cmd"));
                dirs.push(base.join("Programs").join("Git").join("cmd"));
            }
        }
    } else {
        dirs.extend([
            PathBuf::from("/usr/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
        ]);
    }
    let exe = format!("git{}", std::env::consts::EXE_SUFFIX);
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| p.is_file())
}

/// One changed file of `git status`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileStatus {
    /// Relative to the repository root, with `/`.
    pub path: String,
    /// A rename's or copy's old path.
    pub orig: Option<String>,
    /// The index's change (`M`, `A`, `D`, `R`, `C`, `T`; `.`: none; `?`:
    /// untracked; `U`: conflict).
    pub index: char,
    /// The working tree's change (same letters).
    pub worktree: char,
}

impl FileStatus {
    pub fn untracked(&self) -> bool {
        self.index == '?'
    }
    pub fn conflicted(&self) -> bool {
        self.index == 'U'
            || self.worktree == 'U'
            || (self.index == 'A' && self.worktree == 'A')
            || (self.index == 'D' && self.worktree == 'D')
    }
    pub fn staged(&self) -> bool {
        !self.untracked() && !self.conflicted() && self.index != '.'
    }
    pub fn unstaged(&self) -> bool {
        !self.untracked() && !self.conflicted() && self.worktree != '.'
    }
}

/// What `git status` says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The branch (`None`: a detached HEAD).
    pub branch: Option<String>,
    /// The commit (`None`: no commit yet).
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<FileStatus>,
}

impl Status {
    pub fn staged(&self) -> Vec<&FileStatus> {
        self.files.iter().filter(|f| f.staged()).collect()
    }
    pub fn unstaged(&self) -> Vec<&FileStatus> {
        self.files.iter().filter(|f| f.unstaged()).collect()
    }
    pub fn untracked(&self) -> Vec<&FileStatus> {
        self.files.iter().filter(|f| f.untracked()).collect()
    }
    pub fn conflicts(&self) -> Vec<&FileStatus> {
        self.files.iter().filter(|f| f.conflicted()).collect()
    }
    /// The status bar's text: `main ↑1 ↓2`.
    pub fn branch_text(&self) -> String {
        let mut s = match (&self.branch, &self.head) {
            (Some(b), _) => b.clone(),
            (None, Some(h)) => format!("({})", &h[..h.len().min(7)]),
            (None, None) => "(no branch)".into(),
        };
        if self.ahead > 0 {
            s.push_str(&format!(" \u{2191}{}", self.ahead));
        }
        if self.behind > 0 {
            s.push_str(&format!(" \u{2193}{}", self.behind));
        }
        s
    }
}

/// Parses `git status --porcelain=v2 -z --branch`.
pub fn parse_status(out: &str) -> Status {
    let mut st = Status::default();
    let mut fields = out.split('\0').peekable();
    while let Some(entry) = fields.next() {
        if entry.is_empty() {
            continue;
        }
        if let Some(h) = entry.strip_prefix("# ") {
            let (key, value) = h.split_once(' ').unwrap_or((h, ""));
            match key {
                "branch.oid" if value != "(initial)" => st.head = Some(value.to_string()),
                "branch.head" if value != "(detached)" => st.branch = Some(value.to_string()),
                "branch.upstream" => st.upstream = Some(value.to_string()),
                "branch.ab" => {
                    for part in value.split(' ') {
                        if let Some(n) = part.strip_prefix('+') {
                            st.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            st.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = entry.chars().next().unwrap_or(' ');
        match kind {
            '1' | '2' | 'u' => {
                // `1 XY sub mH mI mW hH hI path`; `2 ... Xscore path` then
                // the old path; `u XY sub m1 m2 m3 mW h1 h2 h3 path`.
                let n = match kind {
                    '1' => 8,
                    '2' => 9,
                    _ => 10,
                };
                let parts: Vec<&str> = entry.splitn(n + 1, ' ').collect();
                let xy: Vec<char> = parts.get(1).copied().unwrap_or("..").chars().collect();
                let path = parts.get(n).copied().unwrap_or("").to_string();
                let orig = if kind == '2' {
                    fields.next().map(str::to_string)
                } else {
                    None
                };
                let (x, y) = if kind == 'u' {
                    ('U', 'U')
                } else {
                    (
                        xy.first().copied().unwrap_or('.'),
                        xy.get(1).copied().unwrap_or('.'),
                    )
                };
                st.files.push(FileStatus {
                    path,
                    orig,
                    index: x,
                    worktree: y,
                });
            }
            '?' => st.files.push(FileStatus {
                path: entry.get(2..).unwrap_or_default().to_string(),
                orig: None,
                index: '?',
                worktree: '?',
            }),
            _ => {}
        }
    }
    st
}

/// A branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    /// A remote-tracking branch (`origin/main`).
    pub remote: bool,
}

/// One commit of the log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub author: String,
    /// `2026-10-21`.
    pub date: String,
    /// Seconds since 1970.
    pub time: i64,
    pub subject: String,
    /// Branch and tag names on it (`HEAD -> main, origin/main`).
    pub refs: String,
    /// The parents' hashes (more than one: a merge).
    pub parents: Vec<String>,
}

impl Commit {
    pub fn short(&self) -> &str {
        &self.hash[..self.hash.len().min(7)]
    }
}

/// The log format [`parse_log`] reads: fields split by 0x1f, commits by
/// 0x1e.
pub const LOG_FORMAT: &str = "--format=%H%x1f%an%x1f%ad%x1f%at%x1f%s%x1f%D%x1f%P%x1e";

pub fn parse_log(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches(['\n', '\r']);
            if rec.is_empty() {
                return None;
            }
            let f: Vec<&str> = rec.split('\x1f').collect();
            (f.len() >= 5).then(|| Commit {
                hash: f[0].to_string(),
                author: f[1].to_string(),
                date: f[2].to_string(),
                time: f[3].trim().parse().unwrap_or(0),
                subject: f[4].to_string(),
                refs: f.get(5).map(|s| s.trim().to_string()).unwrap_or_default(),
                parents: f
                    .get(6)
                    .map(|s| s.split_whitespace().map(str::to_string).collect())
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// Who last changed one line (`git blame --porcelain`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameLine {
    pub hash: String,
    pub author: String,
    pub time: i64,
    pub summary: String,
}

impl BlameLine {
    /// Not committed yet (`git blame` on a modified file).
    pub fn uncommitted(&self) -> bool {
        self.hash.chars().all(|c| c == '0')
    }
}

/// Parses `git blame --porcelain`: one entry per line of the file.
pub fn parse_blame(out: &str) -> Vec<BlameLine> {
    use std::collections::HashMap;
    let mut known: HashMap<String, BlameLine> = HashMap::new();
    let mut lines: Vec<BlameLine> = Vec::new();
    let mut current: Option<BlameLine> = None;
    for l in out.lines() {
        if let Some(_text) = l.strip_prefix('\t') {
            if let Some(c) = current.take() {
                known.insert(c.hash.clone(), c.clone());
                lines.push(c);
            }
            continue;
        }
        let first = l.split(' ').next().unwrap_or("");
        // SHA-1 or, in a SHA-256 repository, 64 digits.
        if matches!(first.len(), 40 | 64) && first.chars().all(|c| c.is_ascii_hexdigit()) {
            current = Some(known.get(first).cloned().unwrap_or(BlameLine {
                hash: first.to_string(),
                author: String::new(),
                time: 0,
                summary: String::new(),
            }));
            continue;
        }
        if let Some(c) = &mut current {
            if let Some(a) = l.strip_prefix("author ") {
                c.author = a.to_string();
            } else if let Some(t) = l.strip_prefix("author-time ") {
                c.time = t.trim().parse().unwrap_or(0);
            } else if let Some(s) = l.strip_prefix("summary ") {
                c.summary = s.to_string();
            }
        }
    }
    lines
}

/// `3 days ago`, `2 months ago` (from `time` to `now`, seconds).
pub fn ago(time: i64, now: i64) -> String {
    let s = (now - time).max(0);
    let (n, unit) = match s {
        0..60 => return "just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86_400 => (s / 3600, "hour"),
        86_400..2_592_000 => (s / 86_400, "day"),
        2_592_000..31_536_000 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The time now (seconds since 1970).
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// What a git command printed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    /// The standard output's bytes, only when asked for (`Git::show_bytes`).
    pub raw: Vec<u8>,
}

impl Output {
    /// Both outputs, for people.
    pub fn text(&self) -> String {
        let mut s = self.stdout.trim_end().to_string();
        let e = self.stderr.trim_end();
        if !e.is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(e);
        }
        s
    }
    fn result(self) -> Result<String, String> {
        self.into_result()
    }
    pub fn into_result(self) -> Result<String, String> {
        if self.ok {
            Ok(self.text())
        } else {
            Err(self.text())
        }
    }
}

/// How long a local git command may run before it is stopped; network commands (fetch, pull, push,
/// clone) have no limit, as they wait on the remote and may ask for credentials.
fn timeout_for(args: &[&str]) -> Option<Duration> {
    // The subcommand only: a file named `push` being staged is no network command.
    if args.iter().find(|a| !a.starts_with('-')).is_some_and(|a| {
        matches!(
            *a,
            "fetch" | "pull" | "push" | "clone" | "remote" | "ls-remote"
        )
    }) {
        return None;
    }
    let secs = std::env::var("FINAL_FORGE_GIT_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(180);
    (secs > 0).then(|| Duration::from_secs(secs))
}

/// What replaces the value of configuration `key` (as git lists it: section and variable in
/// lower case) so that the program it names does not run; `None`: it names none.
fn neutral_value(key: &str) -> Option<&'static str> {
    let section = key.split('.').next()?;
    let variable = key.rsplit('.').next()?;
    Some(match (section, variable) {
        ("filter", "clean" | "smudge" | "process") | ("credential", "helper") => "",
        ("filter", "required") => "false",
        ("core", "askpass") => "",
        ("core", "sshcommand") => "ssh -o BatchMode=yes",
        ("core", "alternaterefscommand") | ("trailer", "command" | "cmd") => "true",
        ("core" | "sequence", "editor")
        | ("merge", "driver")
        | ("gpg", "program" | "defaultkeycommand") => "false",
        ("core", "pager") | ("pager", _) | ("interactive", "difffilter") => "cat",
        ("remote", "uploadpack") => "git-upload-pack",
        ("remote", "receivepack") => "git-receive-pack",
        ("submodule", "update") => "none",
        _ => return None,
    })
}

/// The `-c` settings that keep a repository whose configuration has `keys` (separated by NUL)
/// from running programs, or why that is not possible.
fn restricted_overrides(keys: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = [
        "core.fsmonitor=false",
        "core.hooksPath=/dev/null",
        "log.showSignature=false",
        "diff.submodule=short",
        "status.submoduleSummary=false",
        "submodule.recurse=false",
        "protocol.ext.allow=never",
        // `core.gitProxy` cannot be overridden: its first value counts.
        "protocol.git.allow=never",
    ]
    .map(String::from)
    .into();
    let keys: std::collections::BTreeSet<&str> = keys.split('\0').collect();
    for key in keys {
        let Some(value) = neutral_value(key) else {
            continue;
        };
        // `-c` ends the key at its first `=`.
        if key.contains('=') {
            return Err(format!(
                "git was not run: this folder is not trusted and its configuration names a program under a key that cannot be switched off ({key})."
            ));
        }
        out.push(format!("{key}={value}"));
    }
    Ok(out)
}

/// `args` with the options that turn off what no setting does: external diff programs, text
/// converters, and a look into submodules (which have a configuration of their own).
fn restricted_args<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut out = args.to_vec();
    let Some(at) = args.iter().position(|a| !a.starts_with('-')) else {
        return out;
    };
    let (at, options): (usize, &[&str]) = match args[at] {
        "diff" => (
            at,
            &[
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=dirty",
            ],
        ),
        "show" | "log" => (at, &["--no-ext-diff", "--no-textconv"]),
        "stash" if args.get(at + 1) == Some(&"show") => {
            (at + 1, &["--no-ext-diff", "--no-textconv"])
        }
        "blame" => (at, &["--no-textconv"]),
        "status" => (at, &["--ignore-submodules=dirty"]),
        _ => return out,
    };
    out.splice(at + 1..at + 1, options.iter().copied());
    out
}

/// A running git and what it started (ssh, the remote helper, a credential helper), ended together.
type Tree =
    std::sync::Arc<std::sync::Mutex<Option<forge_kit::workflow::process_tree::ProcessTree>>>;

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The network commands running (fetch, pull, push, clone): Cancel stops them.
fn net_pids() -> &'static std::sync::Mutex<Vec<(u32, Tree)>> {
    static P: std::sync::OnceLock<std::sync::Mutex<Vec<(u32, Tree)>>> = std::sync::OnceLock::new();
    P.get_or_init(Default::default)
}

/// The commands Cancel ended, by process id (FEATA-20): each reports "Canceled by user.", and a
/// command that ended on its own is not taken for a canceled one.
fn canceled() -> &'static std::sync::Mutex<std::collections::HashSet<u32>> {
    static P: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<u32>>> =
        std::sync::OnceLock::new();
    P.get_or_init(Default::default)
}

/// Stops the network commands that are running; they report "Canceled by user.".
pub fn cancel_network() -> bool {
    let running: Vec<(u32, Tree)> = lock(net_pids()).clone();
    if running.is_empty() {
        return false;
    }
    for (pid, tree) in running {
        lock(canceled()).insert(pid);
        end_tree(&tree);
    }
    true
}

fn end_tree(tree: &Tree) {
    if let Some(t) = lock(tree).as_ref() {
        t.kill();
    }
}

impl Git {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Git {
            exe: exe.into(),
            restricted: false,
        }
    }

    /// With `on`, git runs none of the programs a repository's configuration can name (file
    /// monitor, hooks, filters, diff and merge drivers...): for a folder that is not trusted.
    /// While the open folder is restricted every [`Git`] works this way.
    pub fn restricted(mut self, on: bool) -> Self {
        self.restricted = on;
        self
    }

    /// Git as found ([`find_git`]).
    pub fn find() -> Option<Self> {
        find_git().map(Git::new)
    }

    /// Runs `git args` in `dir` (standard input: `input`).
    pub fn run_with(&self, dir: &Path, args: &[&str], input: Option<&str>) -> Output {
        self.exec(dir, args, input, false)
    }

    fn exec(&self, dir: &Path, args: &[&str], input: Option<&str>, keep_raw: bool) -> Output {
        if !(self.restricted || forge_kit::workflow::trust::restricted()) {
            return self.start(dir, &[], args, input, keep_raw);
        }
        // Reading the configuration runs nothing it names.
        let keys = self.start(
            dir,
            &[],
            &["config", "--includes", "--list", "--name-only", "-z"],
            None,
            false,
        );
        if !keys.ok {
            return keys;
        }
        let overrides = match restricted_overrides(&keys.stdout) {
            Ok(o) => o,
            Err(stderr) => {
                return Output {
                    ok: false,
                    stderr,
                    ..Output::default()
                };
            }
        };
        self.start(dir, &overrides, &restricted_args(args), input, keep_raw)
    }

    /// Starts git with the `overrides` (`key=value`) of its configuration and waits for it.
    fn start(
        &self,
        dir: &Path,
        overrides: &[String],
        args: &[&str],
        input: Option<&str>,
        keep_raw: bool,
    ) -> Output {
        let mut cmd = Command::new(&self.exe);
        // No pager, no prompts that would hang a worker, plain output.
        cmd.args(["-c", "core.quotepath=off", "-c", "color.ui=false"])
            .args(overrides.iter().flat_map(|o| ["-c", o.as_str()]))
            .args(args)
            .current_dir(dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .env("LC_ALL", "C");
        if !overrides.is_empty() {
            // A partial clone would fetch missing objects from where its configuration says.
            cmd.env("GIT_NO_LAZY_FETCH", "1");
        }
        cmd.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        if timeout_for(args).is_none() {
            // Never wait for a password nobody can type: credential managers and ssh fail at once.
            cmd.env("GCM_INTERACTIVE", "never");
            if std::env::var_os("GIT_SSH_COMMAND").is_none()
                && args.first() != Some(&"config")
                && self
                    .run(dir, &["config", "--get", "core.sshCommand"])
                    .stdout
                    .trim()
                    .is_empty()
            {
                cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
            }
        }
        crate::testing::runner::no_console(&mut cmd);
        // Its own process group / job: Cancel and the time limit end ssh and the helpers too.
        forge_kit::workflow::process_tree::prepare(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return Output {
                    ok: false,
                    stderr: format!("Could not run git ({}): {e}", self.exe.display()),
                    ..Output::default()
                };
            }
        };
        if let Some(text) = input
            && let Some(mut stdin) = child.stdin.take()
        {
            let text = text.to_string();
            // A thread: git may fill its output pipe before reading all of
            // its input.
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        let pid = child.id();
        let network = timeout_for(args).is_none();
        let tree: Tree = std::sync::Arc::new(std::sync::Mutex::new(Some(
            forge_kit::workflow::process_tree::ProcessTree::attach(&child),
        )));
        if network {
            lock(net_pids()).push((pid, tree.clone()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(child.wait_with_output());
        });
        let limit = timeout_for(args);
        let done = match limit {
            Some(t) => rx.recv_timeout(t).map_err(|_| t),
            None => rx.recv().map_err(|_| Duration::ZERO),
        };
        if network {
            lock(net_pids()).retain(|(p, _)| *p != pid);
        }
        let was_canceled = lock(canceled()).remove(&pid);
        // On a normal end what git left running (a daemon) goes on; a canceled or timed-out
        // command's stragglers are ended with it.
        if done.is_ok() && !was_canceled {
            if let Some(t) = lock(&tree).take() {
                t.release();
            }
        } else {
            end_tree(&tree);
        }
        match done {
            Ok(Ok(o)) if network && was_canceled && !o.status.success() => Output {
                ok: false,
                stderr: "Canceled by user.".to_string(),
                ..Output::default()
            },
            Ok(Ok(o)) => Output {
                ok: o.status.success(),
                stdout: if keep_raw {
                    String::new()
                } else {
                    String::from_utf8_lossy(&o.stdout).to_string()
                },
                stderr: String::from_utf8_lossy(&o.stderr).to_string(),
                raw: if keep_raw { o.stdout } else { Vec::new() },
            },
            Ok(Err(e)) => Output {
                ok: false,
                stderr: e.to_string(),
                ..Output::default()
            },
            Err(t) => {
                // A status over a huge tree or a stuck lock: stop it, report it, free the worker.
                end_tree(&tree);
                Output {
                    ok: false,
                    stderr: format!(
                        "git {} did not finish within {} s and was stopped (FINAL_FORGE_GIT_TIMEOUT_SECS changes the limit).",
                        args.iter()
                            .find(|a| !a.starts_with('-'))
                            .copied()
                            .unwrap_or(""),
                        t.as_secs()
                    ),
                    ..Output::default()
                }
            }
        }
    }

    pub fn run(&self, dir: &Path, args: &[&str]) -> Output {
        self.run_with(dir, args, None)
    }

    /// A read-only command that must not take the index lock (`--no-optional-locks`), so it never
    /// makes the user's own `git add` or `commit` fail (FEATA-08).
    pub(crate) fn run_ro(&self, dir: &Path, args: &[&str]) -> Output {
        self.run_ro_with(dir, args, None)
    }

    pub(crate) fn run_ro_with(&self, dir: &Path, args: &[&str], input: Option<&str>) -> Output {
        let mut full = vec!["--no-optional-locks"];
        full.extend(args);
        self.run_with(dir, &full, input)
    }

    /// Runs `git <args>` on `paths`, which go through standard input (`--pathspec-from-file`) so a
    /// long list never reaches the operating system's command line limit (32,767 characters on
    /// Windows; FEATA-06).  An older git (before 2.26) gets chunks on the command line instead.
    pub(crate) fn run_paths(&self, root: &Path, args: &[&str], paths: &[&str]) -> Output {
        if paths.is_empty() {
            return Output {
                ok: true,
                ..Output::default()
            };
        }
        // Paths are file names, not patterns (`pages/[id].tsx`; FEATA-07).  Only for commands that
        // take our paths: `GIT_LITERAL_PATHSPECS` for all would break `git stash -u`.
        let mut full: Vec<&str> = vec!["--literal-pathspecs"];
        full.extend(args);
        full.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        let joined = paths.join("\0");
        let o = self.run_with(root, &full, Some(&joined));
        if o.ok || !(o.stderr.contains("unknown option") || o.stderr.contains("usage:")) {
            return o;
        }
        let mut last = Output {
            ok: true,
            ..Output::default()
        };
        let mut chunk: Vec<&str> = Vec::new();
        let mut len = 0;
        let mut chunks: Vec<Vec<&str>> = Vec::new();
        for p in paths {
            if !chunk.is_empty() && (chunk.len() >= 100 || len + p.len() > 8000) {
                chunks.push(std::mem::take(&mut chunk));
                len = 0;
            }
            len += p.len() + 1;
            chunk.push(p);
        }
        if !chunk.is_empty() {
            chunks.push(chunk);
        }
        for c in chunks {
            let mut a: Vec<&str> = vec!["--literal-pathspecs"];
            a.extend(args);
            a.push("--");
            a.extend(c);
            last = self.run(root, &a);
            if !last.ok {
                break;
            }
        }
        last
    }

    pub fn version(&self) -> Option<String> {
        let o = self.run(&crate::tempdirs::system_temp_dir(), &["--version"]);
        o.ok.then(|| o.stdout.trim().to_string())
    }

    /// The root of the repository holding `dir`: `Ok(None)` when it is in none, `Err` when git
    /// refused for another reason (dubious ownership, a broken git; FEATA-14).
    pub fn repo_root_checked(&self, dir: &Path) -> Result<Option<PathBuf>, String> {
        let o = self.run_ro(dir, &["rev-parse", "--show-toplevel"]);
        if !o.ok {
            if o.stderr.to_lowercase().contains("not a git repository") {
                return Ok(None);
            }
            return Err(o.text());
        }
        let p = PathBuf::from(o.stdout.trim());
        // git prints `C:/x/y` on Windows: make it the platform's form.
        Ok(Some(if cfg!(windows) {
            PathBuf::from(p.to_string_lossy().replace('/', "\\"))
        } else {
            p
        }))
    }

    /// The root of the repository holding `dir` (`None`: not in one, or git refused).
    pub fn repo_root(&self, dir: &Path) -> Option<PathBuf> {
        self.repo_root_checked(dir).ok().flatten()
    }

    pub fn init(&self, dir: &Path) -> Result<String, String> {
        self.run(dir, &["init"]).result()
    }

    pub fn status(&self, root: &Path) -> Result<Status, String> {
        self.status_in(root, None)
    }

    /// The status of the files under `only` (a folder of the repository;
    /// paths stay relative to `root`): a project inside a much larger
    /// repository only lists its own changes.
    pub fn status_in(&self, root: &Path, only: Option<&Path>) -> Result<Status, String> {
        let only = only.map(|p| p.to_string_lossy().to_string());
        let mut args = vec![
            "--no-optional-locks",
            "--literal-pathspecs",
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ];
        if let Some(p) = &only {
            args.extend(["--", p.as_str()]);
        }
        let o = self.run(root, &args);
        if o.ok {
            Ok(parse_status(&o.stdout))
        } else {
            Err(o.text())
        }
    }

    pub fn stage(&self, root: &Path, paths: &[&str]) -> Result<String, String> {
        self.run_paths(root, &["add"], paths).result()
    }

    /// Takes `paths` out of the index (back to HEAD; before the first
    /// commit, out of the index altogether).
    pub fn unstage(&self, root: &Path, paths: &[&str]) -> Result<String, String> {
        let has_head = self.run(root, &["rev-parse", "--verify", "-q", "HEAD"]).ok;
        let args: &[&str] = if has_head {
            &["restore", "--staged"]
        } else {
            &["rm", "--cached", "-r", "-q"]
        };
        self.run_paths(root, args, paths).result()
    }

    /// Throws away the working tree's changes of `files`: tracked files
    /// go back to the index, untracked files are deleted.  An untracked
    /// folder (a nested repository, which git lists as `sub/`) is never
    /// deleted (FEATA-02): it is reported in the error after the rest is done.
    pub fn discard(&self, root: &Path, files: &[&FileStatus]) -> Result<String, String> {
        let tracked: Vec<&str> = files
            .iter()
            .filter(|f| !f.untracked())
            .map(|f| f.path.as_str())
            .collect();
        // A file added to the index then deleted: restore from the index.
        self.run_paths(root, &["restore", "--worktree"], &tracked)
            .result()?;
        let mut problems: Vec<String> = Vec::new();
        for f in files.iter().filter(|f| f.untracked()) {
            let p = root.join(f.path.trim_end_matches('/'));
            let meta = std::fs::symlink_metadata(&p);
            let is_link = meta.as_ref().is_ok_and(|m| m.file_type().is_symlink());
            if !is_link && (f.path.ends_with('/') || meta.as_ref().is_ok_and(|m| m.is_dir())) {
                problems.push(format!(
                    "{} is a folder with its own Git repository; it was not deleted. Delete it in the file manager if you mean to.",
                    if f.path.ends_with('/') {
                        f.path.clone()
                    } else {
                        format!("{}/", f.path)
                    }
                ));
                continue;
            }
            let r = std::fs::remove_file(&p).or_else(|e| {
                // A directory symbolic link on Windows is removed as a folder.
                if is_link {
                    std::fs::remove_dir(&p)
                } else {
                    Err(e)
                }
            });
            if let Err(e) = r {
                problems.push(format!("Could not delete {}: {e}", f.path));
            }
        }
        if problems.is_empty() {
            Ok(String::new())
        } else {
            Err(problems.join("\n"))
        }
    }

    pub fn commit(&self, root: &Path, message: &str, amend: bool) -> Result<String, String> {
        let mut args = vec!["commit", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        self.run_with(root, &args, Some(message)).result()
    }

    /// The last commit's message (Amend starts from it).
    pub fn last_message(&self, root: &Path) -> Option<String> {
        let o = self.run(root, &["log", "-1", "--format=%B"]);
        o.ok.then(|| o.stdout.trim_end().to_string())
    }

    pub fn branches(&self, root: &Path) -> Vec<Branch> {
        let o = self.run_ro(
            root,
            &[
                "branch",
                "--all",
                "--format=%(HEAD)%09%(refname)%09%(refname:short)",
            ],
        );
        o.stdout
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let head = f.next()?;
                let full = f.next()?;
                let short = f.next()?;
                if full.ends_with("/HEAD") {
                    return None;
                }
                Some(Branch {
                    name: short.to_string(),
                    current: head == "*",
                    remote: full.starts_with("refs/remotes/"),
                })
            })
            .collect()
    }

    /// Switches to branch `name` (a remote one, `origin/x`, makes a local
    /// `x` tracking it).
    pub fn switch(&self, root: &Path, name: &str) -> Result<String, String> {
        check_branch_name(name)?;
        self.run(root, &["switch", name])
            .result()
            .or_else(|e| match name.split_once('/') {
                Some((_, local))
                    if e.contains("invalid reference")
                        || e.contains("not a commit")
                        || e.contains("a branch is expected")
                        || e.contains("did not match") =>
                {
                    self.run(root, &["switch", "--track", name, "-c", local])
                        .result()
                }
                _ => Err(e),
            })
    }

    /// Switches to the remote branch `origin/x`: makes the local branch `x` that tracks it (or
    /// switches to `x` when it exists already; FEATA-09).
    pub fn switch_tracking(&self, root: &Path, remote_branch: &str) -> Result<String, String> {
        check_branch_name(remote_branch)?;
        self.run(root, &["switch", "--track", remote_branch])
            .result()
            .or_else(|e| match remote_branch.split_once('/') {
                Some((_, local)) if e.contains("already exists") => {
                    check_branch_name(local)?;
                    self.run(root, &["switch", local]).result()
                }
                _ => Err(e),
            })
    }

    pub fn create_branch(&self, root: &Path, name: &str) -> Result<String, String> {
        check_branch_name(name)?;
        self.run(root, &["switch", "-c", name]).result()
    }

    pub fn fetch(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["fetch", "--all", "--prune"]).result()
    }

    pub fn pull(&self, root: &Path) -> Result<String, String> {
        self.run(root, &["pull", "--ff-only"]).result()
    }

    /// Pushes (setting the upstream on a branch's first push).
    pub fn push(&self, root: &Path, st: &Status) -> Result<String, String> {
        match (&st.upstream, &st.branch) {
            (None, Some(b)) => self.run(root, &["push", "-u", "origin", b]).result(),
            _ => self.run(root, &["push"]).result(),
        }
    }

    /// The file `path` (relative, `/`) as it is at `rev` (`HEAD`; `""`:
    /// the index).  `None`: not there.
    pub fn show(&self, root: &Path, rev: &str, path: &str) -> Option<String> {
        let spec = format!("{rev}:{path}");
        if spec.starts_with('-') {
            return None; // a rev that looks like an option
        }
        let o = self.run_ro(root, &["show", &spec]);
        o.ok.then_some(o.stdout)
    }

    /// [`Self::show`] as bytes (a file that is not valid UTF-8 stays what it is).
    pub fn show_bytes(&self, root: &Path, rev: &str, path: &str) -> Option<Vec<u8>> {
        let spec = format!("{rev}:{path}");
        if spec.starts_with('-') {
            return None;
        }
        let o = self.exec(root, &["--no-optional-locks", "show", &spec], None, true);
        o.ok.then_some(o.raw)
    }

    /// Who last changed each line of `path`; `contents`: the editor's text
    /// (not saved yet).
    pub fn blame(
        &self,
        root: &Path,
        path: &str,
        contents: Option<&str>,
    ) -> Result<Vec<BlameLine>, String> {
        let o = match contents {
            Some(text) => self.run_ro_with(
                root,
                &[
                    "--literal-pathspecs",
                    "blame",
                    "--porcelain",
                    "--contents",
                    "-",
                    "--",
                    path,
                ],
                Some(text),
            ),
            None => self.run_ro(
                root,
                &["--literal-pathspecs", "blame", "--porcelain", "--", path],
            ),
        };
        if o.ok {
            Ok(parse_blame(&o.stdout))
        } else {
            Err(o.text())
        }
    }

    /// The latest `max` commits (of `path` only, following renames).
    pub fn log(&self, root: &Path, path: Option<&str>, max: usize) -> Result<Vec<Commit>, String> {
        let n = format!("-n{max}");
        let mut args = vec!["--literal-pathspecs", "log", &n, "--date=short", LOG_FORMAT];
        if let Some(p) = path {
            args.extend(["--follow", "--", p]);
        }
        let o = self.run_ro(root, &args);
        if o.ok {
            Ok(parse_log(&o.stdout))
        } else if o.stderr.contains("does not have any commits")
            || o.stderr.contains("bad default revision")
        {
            Ok(Vec::new())
        } else {
            Err(o.text())
        }
    }

    /// A commit for people: its message and the files it changed.
    pub fn commit_details(&self, root: &Path, hash: &str) -> String {
        self.run_ro(
            root,
            &[
                "show",
                "--stat",
                "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n%w(0,4,4)%B",
                hash,
            ],
        )
        .text()
    }

    /// The files a commit changed (relative, `/`).
    pub fn commit_files(&self, root: &Path, hash: &str) -> Vec<String> {
        let o = self.run_ro(root, &["show", "--name-only", "--format=", hash]);
        o.stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect()
    }
}

/// A branch name typed by the user is never read as an option of git's
/// (`--orphan`, `-f`): git forbids names starting with `-` anyway.
fn check_branch_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('-') {
        return Err(format!("'{name}' is not a valid branch name."));
    }
    Ok(())
}

/// `path` relative to `root`, with `/` (`None`: outside it).
pub fn relative(root: &Path, path: &Path) -> Option<String> {
    let norm = |p: &Path| -> String {
        let s = p.to_string_lossy().replace('\\', "/");
        let s = s.trim_start_matches("//?/").to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let (r, p) = (norm(root), norm(path));
    let r = r.trim_end_matches('/');
    let rest = p.strip_prefix(r)?.strip_prefix('/')?;
    // Keep the path's own case.
    let orig = path.to_string_lossy().replace('\\', "/");
    let orig = orig.trim_start_matches("//?/");
    // Lower-casing may change a non-ASCII name's length: then the folded
    // form it is.
    Some(
        orig.len()
            .checked_sub(rest.len())
            .and_then(|at| orig.get(at..))
            .filter(|t| t.len() == rest.len() && (!cfg!(windows) || t.to_lowercase() == rest))
            .unwrap_or(rest)
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cancel is process-wide, so network-command tests share its registry exclusively.
    static NETWORK_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(unix)]
    fn wait_for_network_child(dir: &Path, limit: Duration) {
        let start = std::time::Instant::now();
        loop {
            if let Ok(pid) = std::fs::read_to_string(dir.join("pid"))
                && let Ok(pid) = pid.trim().parse::<u32>()
                && lock(net_pids())
                    .iter()
                    .any(|(registered, _)| *registered == pid)
            {
                return;
            }
            assert!(start.elapsed() < limit, "own child never registered");
            std::thread::yield_now();
        }
    }

    #[test]
    fn porcelain_v2_status_is_read() {
        let out = "# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\x001 .M N... 100644 100644 100644 aaa bbb src/main.rs\x001 A. N... 000000 100644 100644 000 ccc new file.rs\x002 R. N... 100644 100644 100644 ddd eee R100 b.rs\0a.rs\0u UU N... 100644 100644 100644 100644 f1 f2 f3 conflict.rs\0? notes.txt\0";
        let st = parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.branch_text(), "main \u{2191}2 \u{2193}1");
        assert_eq!(st.files.len(), 5);
        assert_eq!(
            st.unstaged()
                .iter()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            ["src/main.rs"]
        );
        assert_eq!(
            st.staged()
                .iter()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            ["new file.rs", "b.rs"]
        );
        assert_eq!(st.files[2].orig.as_deref(), Some("a.rs"));
        assert_eq!(st.conflicts()[0].path, "conflict.rs");
        assert_eq!(st.untracked()[0].path, "notes.txt");
        let fresh = parse_status("# branch.oid (initial)\0# branch.head master\0");
        assert_eq!(fresh.head, None);
        assert_eq!(fresh.branch_text(), "master");
    }

    #[test]
    fn log_and_blame_are_read() {
        let log = "abc123\x1fAda\x1f2026-10-20\x1f1760900000\x1fFirst commit\x1fHEAD -> main\x1e\ndef456\x1fBob\x1f2026-10-19\x1f1760800000\x1fSecond\x1f\x1e\n";
        let c = parse_log(log);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].subject, "First commit");
        assert_eq!(c[0].refs, "HEAD -> main");
        assert_eq!(c[1].author, "Bob");
        let h = "a".repeat(40);
        let blame = format!(
            "{h} 1 1 2\nauthor Ada\nauthor-time 1760900000\nsummary First\nfilename x\n\tline one\n{h} 2 2\n\tline two\n{} 3 3 1\nauthor Not Committed Yet\nauthor-time 1760990000\nsummary Version of x\n\tline three\n",
            "0".repeat(40)
        );
        let b = parse_blame(&blame);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1].author, "Ada");
        assert!(b[2].uncommitted());
        assert_eq!(ago(1000, 1000 + 3 * 86_400), "3 days ago");
        assert_eq!(ago(1000, 1000 + 3600), "1 hour ago");
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn init_repo(g: &Git, d: &Path) {
        assert!(g.run(d, &["init", "-q"]).ok);
        for kv in [("user.name", "T"), ("user.email", "t@example.com")] {
            g.run(d, &["config", kv.0, kv.1]);
        }
    }

    #[test]
    fn a_restricted_git_runs_nothing_the_repository_names() {
        let g = Git::find().expect("git on PATH");
        let d = scratch("hostile");
        let markers = scratch("hostile-markers");
        // A shell command that leaves the marker `name`, then does what `then` says.
        let run = |name: &str, then: &str| {
            let file = markers.join(name).to_string_lossy().replace('\\', "/");
            format!("touch '{file}'; {then}")
        };
        let left = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&markers)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        let sub = d.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        for repo in [&d, &sub] {
            init_repo(&g, repo);
            std::fs::write(
                repo.join(".gitattributes"),
                "*.a filter=f\n*.b diff=t\n*.c diff=x\n",
            )
            .unwrap();
            for f in ["1.a", "1.b", "1.c"] {
                std::fs::write(repo.join(f), "one\n").unwrap();
            }
        }
        assert!(g.run(&sub, &["add", "-A"]).ok);
        g.commit(&sub, "sub", false).unwrap();
        assert!(g.run(&d, &["add", "-A"]).ok);
        g.commit(&d, "one", false).unwrap();
        for repo in [&d, &sub] {
            for f in ["1.a", "1.b", "1.c"] {
                std::fs::write(repo.join(f), "two\n").unwrap();
            }
        }
        let set = |repo: &Path, key: &str, value: &str| {
            assert!(g.run(repo, &["config", key, value]).ok, "{key}");
        };
        set(&sub, "filter.f.clean", &run("submodule", "cat"));
        set(&d, "filter.f.clean", &run("clean", "cat"));
        set(&d, "filter.f.required", "true");
        set(&d, "diff.t.textconv", &run("textconv", "cat"));
        set(&d, "diff.x.command", &run("command", ":"));
        set(&d, "core.fsmonitor", &run("fsmonitor", ":"));

        let look = |g: &Git| {
            let status = g.status(&d).unwrap();
            let diff = g.run(&d, &["diff"]);
            assert!(diff.ok, "{}", diff.stderr);
            assert!(g.run(&d, &["log", "-p"]).ok);
            assert!(g.blame(&d, "1.b", None).is_ok());
            assert!(g.show(&d, "HEAD", "1.b").is_some());
            (status, diff.stdout)
        };
        let (status, diff) = look(&g.clone().restricted(true));
        assert_eq!(
            left(),
            Vec::<String>::new(),
            "a restricted git ran programs"
        );
        for f in ["1.a", "1.b", "1.c"] {
            assert!(status.files.iter().any(|s| s.path == f), "{f}: {status:?}");
            assert!(diff.contains(&format!("+++ b/{f}")), "{f}: {diff}");
        }
        // The configuration does work: an unrestricted git runs all of it.
        look(&g);
        assert_eq!(
            left(),
            ["clean", "command", "fsmonitor", "submodule", "textconv"]
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&markers);
    }

    #[test]
    fn programs_of_a_configuration_are_switched_off_by_key() {
        let keys = "core.bare\0filter.My.lfs.process\0credential.https://x.y.helper\0core.sshcommand\0remote.origin.url\0remote.origin.uploadpack\0merge.m.driver\0";
        let o = restricted_overrides(keys).unwrap();
        for want in [
            "core.fsmonitor=false",
            "core.hooksPath=/dev/null",
            "filter.My.lfs.process=",
            "credential.https://x.y.helper=",
            "core.sshcommand=ssh -o BatchMode=yes",
            "remote.origin.uploadpack=git-upload-pack",
            "merge.m.driver=false",
        ] {
            assert!(o.iter().any(|x| x == want), "{want}: {o:?}");
        }
        assert!(
            !o.iter()
                .any(|x| x.starts_with("remote.origin.url") || x.starts_with("core.bare"))
        );
        assert!(restricted_overrides("filter.a=b.clean\0").is_err());
        assert_eq!(
            restricted_args(&["--literal-pathspecs", "blame", "--", "f"]),
            ["--literal-pathspecs", "blame", "--no-textconv", "--", "f"]
        );
    }

    #[test]
    #[ignore = "external: git"]
    fn repo_root_of_a_plain_folder_is_ok_none() {
        // FEATA-14.
        let g = Git::find().expect("git on PATH");
        let d = scratch("plain");
        assert_eq!(g.repo_root_checked(&d), Ok(None));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "external: git"]
    fn status_does_not_take_optional_locks() {
        // FEATA-08.
        let g = Git::find().expect("git on PATH");
        let d = scratch("locks");
        init_repo(&g, &d);
        std::fs::write(d.join("a.txt"), "1\n").unwrap();
        g.stage(&d, &["a.txt"]).unwrap();
        g.commit(&d, "one", false).unwrap();
        std::fs::write(d.join("a.txt"), "2\n").unwrap();
        let lock = d.join(".git").join("index.lock");
        std::fs::write(&lock, "x").unwrap();
        assert!(g.status(&d).is_ok());
        assert_eq!(std::fs::read_to_string(&lock).unwrap(), "x");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "external: git"]
    fn bracket_file_names_are_literal() {
        // FEATA-07.
        let g = Git::find().expect("git on PATH");
        let d = scratch("literal");
        init_repo(&g, &d);
        std::fs::create_dir_all(d.join("p")).unwrap();
        std::fs::write(d.join("p/[id].txt"), "1\n").unwrap();
        std::fs::write(d.join("p/i.txt"), "1\n").unwrap();
        g.stage(&d, &["p/[id].txt", "p/i.txt"]).unwrap();
        g.commit(&d, "one", false).unwrap();
        std::fs::write(d.join("p/[id].txt"), "2\n").unwrap();
        std::fs::write(d.join("p/i.txt"), "2\n").unwrap();
        let st = g.status(&d).unwrap();
        let f: Vec<&FileStatus> = st.files.iter().filter(|f| f.path == "p/[id].txt").collect();
        g.discard(&d, &f).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("p/[id].txt")).unwrap(),
            "1\n"
        );
        assert_eq!(std::fs::read_to_string(d.join("p/i.txt")).unwrap(), "2\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "external: git"]
    fn discard_skips_nested_repository() {
        // FEATA-02.
        let g = Git::find().expect("git on PATH");
        let d = scratch("nested");
        init_repo(&g, &d);
        std::fs::write(d.join("a.txt"), "x\n").unwrap();
        let sub = d.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        init_repo(&g, &sub);
        std::fs::write(sub.join("s.txt"), "s\n").unwrap();
        g.stage(&sub, &["s.txt"]).unwrap();
        g.commit(&sub, "s", false).unwrap();
        let st = g.status(&d).unwrap();
        let files: Vec<&FileStatus> = st.files.iter().collect();
        let r = g.discard(&d, &files);
        assert!(!d.join("a.txt").exists());
        assert!(sub.join(".git").exists());
        assert!(r.unwrap_err().contains("sub/"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "external: git"]
    fn stage_many_long_paths() {
        // FEATA-06.
        let g = Git::find().expect("git on PATH");
        let d = scratch("many");
        init_repo(&g, &d);
        let dir = "d".repeat(120);
        std::fs::create_dir_all(d.join(&dir)).unwrap();
        let names: Vec<String> = (0..600).map(|i| format!("{dir}/f{i}.txt")).collect();
        for n in &names {
            std::fs::write(d.join(n), "x").unwrap();
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        g.stage(&d, &refs).unwrap();
        assert_eq!(g.status(&d).unwrap().staged().len(), 600);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore = "external: git"]
    fn switching_to_a_remote_branch_tracks_it() {
        // FEATA-09.
        let _network = lock(&NETWORK_TEST_LOCK);
        let g = Git::find().expect("git on PATH");
        let base = scratch("remote");
        let origin = base.join("origin");
        std::fs::create_dir_all(&origin).unwrap();
        init_repo(&g, &origin);
        std::fs::write(origin.join("a.txt"), "1\n").unwrap();
        g.stage(&origin, &["a.txt"]).unwrap();
        g.commit(&origin, "one", false).unwrap();
        g.run(&origin, &["branch", "topic"]);
        let clone = base.join("clone");
        g.clone_repo(&origin.to_string_lossy(), &clone).unwrap();
        g.switch_tracking(&clone, "origin/topic").unwrap();
        let st = g.status(&clone).unwrap();
        assert_eq!(st.branch.as_deref(), Some("topic"));
        assert_eq!(st.upstream.as_deref(), Some("origin/topic"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn cancel_kills_children() {
        // FEATA-20: a fake git that starts a child and waits.
        use std::os::unix::fs::PermissionsExt;
        let _network = lock(&NETWORK_TEST_LOCK);
        let d = scratch("cancel");
        let exe = d.join("fakegit");
        std::fs::write(&exe, "#!/bin/sh\ncase \"$*\" in *\"config --get\"*) exit 0;; esac\nsleep 60 &\necho $$ > pid\nwait\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let g = Git::new(&exe);
        let dd = d.clone();
        let t = std::thread::spawn(move || {
            let start = std::time::Instant::now();
            (g.run(&dd, &["fetch"]), start.elapsed())
        });
        wait_for_network_child(&d, Duration::from_secs(3));
        assert!(cancel_network());
        let (o, took) = t.join().unwrap();
        assert!(took < Duration::from_secs(3), "{took:?}");
        assert!(!o.ok);
        assert_eq!(o.stderr, "Canceled by user.");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn paths_are_made_relative() {
        let root = if cfg!(windows) {
            Path::new("C:\\Repo")
        } else {
            Path::new("/repo")
        };
        let file = root.join("src").join("Main.rs");
        assert_eq!(relative(root, &file).as_deref(), Some("src/Main.rs"));
        assert_eq!(relative(&root.join("src"), root), None);
    }
}
