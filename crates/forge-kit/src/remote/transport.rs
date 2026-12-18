//! How a program is started somewhere else, without anything installed
//! there: `ssh host cmd`, `wsl -d distro -- cmd` and `docker exec -i
//! container cmd` all give a process whose stdin and stdout are the remote
//! program's, which is all a language server (LSP), a debug adapter (DAP),
//! a build, a terminal or a file read needs.  This module builds those
//! command lines (pure, so they are unit tests), runs them with a timeout,
//! and turns their failures into help a person can act on.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::wsl::{PATH_PREFIX, export_env, sh_line, sh_quote};

/// The container engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    Docker,
    Podman,
}

impl Engine {
    pub fn program(self) -> &'static str {
        match self {
            Engine::Docker => "docker",
            Engine::Podman => "podman",
        }
    }

    pub fn parse(s: &str) -> Option<Engine> {
        match s.trim().to_ascii_lowercase().as_str() {
            "docker" => Some(Engine::Docker),
            "podman" => Some(Engine::Podman),
            _ => None,
        }
    }

    /// The engine installed (Docker first).
    pub fn detect() -> Option<Engine> {
        [Engine::Docker, Engine::Podman]
            .into_iter()
            .find(|e| crate::lang::find_on_path(e.program()).is_some())
    }
}

/// An SSH destination.  Only what was set is passed on the command line:
/// everything else comes from `~/.ssh/config` (ssh resolves the alias).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshTarget {
    /// An alias from the ssh config or a name or address.
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity: Option<String>,
    pub jump: Option<String>,
    /// `StrictHostKeyChecking=accept-new`: the person confirmed the key.
    pub accept_new_key: bool,
    /// A folder for the shared connection's socket (OpenSSH on Unix keeps
    /// one connection for all the commands of a session).
    pub control_dir: Option<String>,
    /// More `-o key=value` options (`UserKnownHostsFile=...`).
    pub options: Vec<String>,
}

impl SshTarget {
    pub fn new(host: &str) -> SshTarget {
        SshTarget {
            host: host.to_string(),
            ..SshTarget::default()
        }
    }

    /// `user@host` or `host`.
    pub fn destination(&self) -> String {
        match &self.user {
            Some(u) if !u.is_empty() => format!("{u}@{}", self.host),
            _ => self.host.clone(),
        }
    }

    /// Everything before the remote command: non-interactive (a prompt
    /// would hang a background process), a connect timeout, keep-alives
    /// so a dropped link is noticed, the options set, `--` and the
    /// destination (a host such as `-oProxyCommand=...` from a shared
    /// config must stay a host, not become an option).
    pub fn base_args(&self, tty: bool) -> Vec<String> {
        let mut a = self.option_args(tty);
        a.extend(["--".into(), self.destination()]);
        a
    }

    /// [`SshTarget::base_args`] without `--` and the destination, for a
    /// caller that adds options of its own (`-N -L`, `-O exit`).
    pub fn option_args(&self, tty: bool) -> Vec<String> {
        let mut a: Vec<String> = Vec::new();
        a.push(if tty { "-tt".into() } else { "-T".into() });
        for o in [
            "BatchMode=yes",
            "ConnectTimeout=10",
            "ServerAliveInterval=15",
            "ServerAliveCountMax=3",
        ] {
            a.extend(["-o".into(), o.into()]);
        }
        if self.accept_new_key {
            a.extend(["-o".into(), "StrictHostKeyChecking=accept-new".into()]);
        }
        if let Some(dir) = &self.control_dir {
            a.extend([
                "-o".into(),
                "ControlMaster=auto".into(),
                "-o".into(),
                format!("ControlPath={dir}/cm-%C"),
                "-o".into(),
                "ControlPersist=10m".into(),
            ]);
        }
        for o in &self.options {
            a.extend(["-o".into(), o.clone()]);
        }
        if let Some(p) = self.port {
            a.extend(["-p".into(), p.to_string()]);
        }
        if let Some(i) = self.identity.as_deref().filter(|i| !i.is_empty()) {
            a.extend([
                "-i".into(),
                i.to_string(),
                "-o".into(),
                "IdentitiesOnly=yes".into(),
            ]);
        }
        if let Some(j) = self.jump.as_deref().filter(|j| !j.is_empty()) {
            a.extend(["-J".into(), j.to_string()]);
        }
        a
    }
}

/// Where programs run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transport {
    Ssh(SshTarget),
    /// A WSL distribution (Windows host).
    Wsl(String),
    Container {
        engine: Engine,
        container: String,
        user: Option<String>,
    },
    /// This computer, through `sh`: a stand-in used by the tests (the
    /// whole mirror and bridge machinery runs against it without a server).
    Local,
}

impl Transport {
    /// Stable text (`ssh:dev`, `wsl:Arch`, `docker:3f2a...`).
    pub fn id(&self) -> String {
        match self {
            Transport::Ssh(t) => format!("ssh:{}", t.destination()),
            Transport::Wsl(d) => format!("wsl:{d}"),
            Transport::Container {
                engine, container, ..
            } => format!("{}:{container}", engine.program()),
            Transport::Local => "local".into(),
        }
    }

    /// What people read (`SSH: dev`, `WSL: Arch`, `Container: rust-dev`).
    pub fn label(&self) -> String {
        match self {
            Transport::Ssh(t) => format!("SSH: {}", t.destination()),
            Transport::Wsl(d) => format!("WSL: {d}"),
            Transport::Container { container, .. } => format!("Container: {container}"),
            Transport::Local => "Local shell".into(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Transport::Ssh(_) => "ssh",
            Transport::Wsl(_) => "wsl",
            Transport::Container { .. } => "container",
            Transport::Local => "local",
        }
    }

    /// The program that carries the commands (what must be installed
    /// locally).
    pub fn local_program(&self) -> String {
        match self {
            Transport::Ssh(_) => "ssh".into(),
            Transport::Wsl(_) => "wsl.exe".into(),
            Transport::Container { engine, .. } => engine.program().into(),
            Transport::Local => "sh".into(),
        }
    }

    /// The remote script: the tool folders on `PATH`, `cd cwd`, then `script`.
    fn envelope(&self, cwd: Option<&str>, script: &str) -> String {
        let mut s = String::new();
        // A container keeps the image's own PATH (a login shell would reset it).
        if !matches!(self, Transport::Container { .. }) {
            s.push_str(PATH_PREFIX);
            s.push_str("; ");
        } else {
            s.push_str(r#"export PATH="$PATH:$HOME/.cargo/bin:$HOME/.local/bin:$HOME/.nimble/bin:/usr/local/cargo/bin"; "#);
        }
        if let Some(c) = cwd {
            s.push_str(&format!("cd {} || exit 1; ", sh_quote(c)));
        }
        s.push_str(script);
        s
    }

    /// The local program and arguments that run `script` (POSIX shell
    /// code) on the target, in the folder `cwd`.  With `tty` the remote
    /// side gets a terminal.
    pub fn script_command(
        &self,
        cwd: Option<&str>,
        script: &str,
        tty: bool,
    ) -> (PathBuf, Vec<String>) {
        match self {
            Transport::Ssh(t) => {
                let mut a = t.base_args(tty);
                // The remote login shell (fish, csh, sh) parses this one word, and they quote
                // differently (fish reads `\'` inside quotes as an escape, POSIX does not): the
                // script travels as base64, so no quoting survives into it.
                a.push(format!(
                    "bash -lc 'eval \"$(printf %s {} | base64 -d)\"'",
                    b64(self.envelope(cwd, script).as_bytes())
                ));
                (PathBuf::from("ssh"), a)
            }
            Transport::Wsl(d) => (
                super::wsl::wsl_exe().unwrap_or_else(|| PathBuf::from("wsl.exe")),
                super::wsl::script_args(d, cwd, script),
            ),
            Transport::Container {
                engine,
                container,
                user,
            } => {
                let mut a = vec![
                    "exec".to_string(),
                    if tty { "-it".into() } else { "-i".into() },
                ];
                if let Some(u) = user.as_deref().filter(|u| !u.is_empty()) {
                    a.extend(["-u".into(), u.to_string()]);
                }
                a.push(container.clone());
                // bash when the image has it, sh otherwise; the script is an argument, not shell text.
                a.extend(["sh".into(), "-c".into(), r#"if command -v bash >/dev/null 2>&1; then exec bash -c "$1"; else exec sh -c "$1"; fi"#.into(), "sh".into(), self.envelope(cwd, script)]);
                (PathBuf::from(engine.program()), a)
            }
            Transport::Local => (
                PathBuf::from("sh"),
                vec!["-c".into(), self.envelope(cwd, script)],
            ),
        }
    }

    /// [`Transport::script_command`] (no terminal) that also ends `script` on the
    /// target when the local `ssh` is killed (REMOTE-09): without a terminal sshd
    /// does not signal the remote process, so a stopped build or server would
    /// keep running.  The remote watcher ends it when the session's stdin
    /// reaches end-of-file, so the caller must keep a piped stdin open for the
    /// life of the process ([`keeps_stdin`] tells).  Other transports return
    /// `script_command(cwd, script, false)` unchanged.
    pub fn supervised_command(&self, cwd: Option<&str>, script: &str) -> (PathBuf, Vec<String>) {
        let Transport::Ssh(t) = self else {
            return self.script_command(cwd, script, false);
        };
        // `set -m` gives each background job a process group of its own (no `setsid` needed on the
        // host), so the signals reach what the script started; where the shell has no job control,
        // the script's own process is signaled.  The watcher ignores TERM once it is stopping: the
        // script may end at the first signal while a child of it waits for the second.
        let wrapped = format!(
            "exec 3<&0; set -m 2>/dev/null; ( {}\n) </dev/null & c=$!; end() {{ kill -$1 -- -$c 2>/dev/null || kill -$1 $c 2>/dev/null; }}; ( cat <&3 >/dev/null; trap '' TERM; end TERM; sleep 2; end KILL ) >/dev/null 2>&1 & w=$!; wait $c; rc=$?; kill -- -$w 2>/dev/null || kill $w 2>/dev/null; exit $rc",
            self.envelope(cwd, script)
        );
        let mut a = t.base_args(false);
        a.push(format!(
            "bash -lc '{SUPERVISED_MARK} eval \"$(printf %s {} | base64 -d)\"'",
            b64(wrapped.as_bytes())
        ));
        (PathBuf::from("ssh"), a)
    }

    /// [`Transport::supervised_command`] for `program args` with `env` set.
    pub fn exec_supervised(
        &self,
        cwd: Option<&str>,
        program: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> (PathBuf, Vec<String>) {
        let mut script = String::new();
        export_env(&mut script, env);
        script.push_str("exec ");
        script.push_str(&sh_line(program, args));
        self.supervised_command(cwd, &script)
    }

    /// Runs `program args` with `env` set, in `cwd`.
    pub fn exec_command(
        &self,
        cwd: Option<&str>,
        program: &str,
        args: &[String],
        env: &[(String, String)],
        tty: bool,
    ) -> (PathBuf, Vec<String>) {
        let mut script = String::new();
        export_env(&mut script, env);
        script.push_str("exec ");
        script.push_str(&sh_line(program, args));
        self.script_command(cwd, &script, tty)
    }

    /// An interactive login shell in `cwd` (the integrated terminal).
    pub fn shell_command(&self, cwd: &str) -> (PathBuf, Vec<String>) {
        self.script_command(Some(cwd), r#"exec "${SHELL:-/bin/bash}" -l"#, true)
    }

    /// A local port forwarded to `host:remote` on the target (`ssh -N -L`);
    /// `None` where the transport needs none (WSL forwards localhost
    /// itself; a container publishes ports when it starts).
    pub fn forward_command(
        &self,
        local: u16,
        host: &str,
        remote: u16,
    ) -> Option<(PathBuf, Vec<String>)> {
        match self {
            Transport::Ssh(t) => {
                let mut a = t.option_args(false);
                a.extend([
                    "-N".into(),
                    "-o".into(),
                    "ExitOnForwardFailure=yes".into(),
                    "-L".into(),
                    forward_spec(local, host, remote),
                    "--".into(),
                    t.destination(),
                ]);
                Some((PathBuf::from("ssh"), a))
            }
            _ => None,
        }
    }

    /// `ssh -O cancel` of the forward [`Transport::forward_command`] makes, for when a control
    /// master took it over (REMOTE-12): the same options (so the same master) and the same `-L`.
    pub fn forward_cancel_command(
        &self,
        local: u16,
        host: &str,
        remote: u16,
    ) -> Option<(PathBuf, Vec<String>)> {
        match self {
            Transport::Ssh(t) => {
                let mut a = t.option_args(false);
                a.extend([
                    "-O".into(),
                    "cancel".into(),
                    "-L".into(),
                    forward_spec(local, host, remote),
                    "--".into(),
                    t.destination(),
                ]);
                Some((PathBuf::from("ssh"), a))
            }
            _ => None,
        }
    }

    /// Runs `script` on the target and collects its output (call it from
    /// a worker thread).
    pub fn run(
        &self,
        cwd: Option<&str>,
        script: &str,
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Output, Failure> {
        // Stdin bytes end at end-of-file, which a supervised command takes for a stop.
        let (program, args) = if stdin.is_some() {
            self.script_command(cwd, script, false)
        } else {
            self.supervised_command(cwd, script)
        };
        run_local(&program, &args, stdin, timeout, &self.local_program())
    }

    /// [`Transport::run`] that kills the command and gives `Failure::Other("canceled")`
    /// as soon as `cancel` is set.
    pub fn run_cancellable(
        &self,
        cwd: Option<&str>,
        script: &str,
        stdin: Option<&[u8]>,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Output, Failure> {
        let (program, args) = if stdin.is_some() {
            self.script_command(cwd, script, false)
        } else {
            self.supervised_command(cwd, script)
        };
        run_local_cancellable(
            &program,
            &args,
            stdin,
            timeout,
            &self.local_program(),
            Some(cancel),
        )
    }

    /// The bytes of a file on the target.
    pub fn read_file(&self, path: &str, timeout: Duration) -> Result<Vec<u8>, Failure> {
        let out = self.run(None, &format!("cat -- {}", sh_quote(path)), None, timeout)?;
        if out.ok {
            Ok(out.stdout)
        } else {
            Err(classify_output(self, &out))
        }
    }

    /// At most `max` bytes of a file on the target (a hostile path such as
    /// `/dev/zero` must not fill memory).
    pub fn read_file_limited(
        &self,
        path: &str,
        max: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, Failure> {
        let out = self.run(
            None,
            &format!("head -c {max} -- {}", sh_quote(path)),
            None,
            timeout,
        )?;
        if out.ok {
            Ok(out.stdout)
        } else {
            Err(classify_output(self, &out))
        }
    }

    /// Writes `bytes` to a file on the target (its folder is made).
    pub fn write_file(&self, path: &str, bytes: &[u8], timeout: Duration) -> Result<(), Failure> {
        let dir = path
            .rsplit_once('/')
            .map_or(".", |(d, _)| if d.is_empty() { "/" } else { d });
        let out = self.run(
            None,
            &format!("mkdir -p -- {} && cat > {}", sh_quote(dir), sh_quote(path)),
            Some(bytes),
            timeout,
        )?;
        if out.ok {
            Ok(())
        } else {
            Err(classify_output(self, &out))
        }
    }
}

/// Standard base64 with padding.
pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The `-L` of a local forward: `127.0.0.1:<local>:<host>:<remote>`.
fn forward_spec(local: u16, host: &str, remote: u16) -> String {
    format!("127.0.0.1:{local}:{host}:{remote}")
}

/// The script inside an ssh command made by [`Transport::script_command`] (tests).
#[cfg(test)]
pub fn ssh_script(args: &[String]) -> String {
    fn val(c: u8) -> u32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' => 62,
            _ => 63,
        }
    }
    let word = args.last().expect("a command word");
    let b64 = word
        .split("printf %s ")
        .nth(1)
        .and_then(|r| r.split(" | base64").next())
        .expect("base64 payload");
    let mut out = Vec::new();
    for c in b64.as_bytes().chunks(4) {
        let n = c
            .iter()
            .take_while(|b| **b != b'=')
            .fold(0u32, |a, b| a << 6 | val(*b))
            << (6 * (4 - c.iter().take_while(|b| **b != b'=').count()));
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..c.iter().take_while(|b| **b != b'=').count() * 6 / 8]);
    }
    String::from_utf8(out).expect("utf-8 script")
}

/// What a finished command printed.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn err_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Marks the command word of a supervised ssh command (a shell no-op).
const SUPERVISED_MARK: &str = ": ssh-supervised;";

/// Whether `args` (of the local program) are a [`Transport::supervised_command`]:
/// its stdin must then stay a pipe that is not closed until the process ends.
pub fn keeps_stdin(program: &Path, args: &[String]) -> bool {
    program.file_stem().is_some_and(|n| n == "ssh")
        && args.last().is_some_and(|a| a.contains(SUPERVISED_MARK))
}

/// Runs `program args` here with `stdin` fed to it, killing it after
/// `timeout`.  `tool` names what would be missing if it cannot start.
pub fn run_local(
    program: &PathBuf,
    args: &[String],
    stdin: Option<&[u8]>,
    timeout: Duration,
    tool: &str,
) -> Result<Output, Failure> {
    run_local_cancellable(program, args, stdin, timeout, tool, None)
}

/// [`run_local`] that also stops (killing the program) when `cancel` is set.
pub fn run_local_cancellable(
    program: &PathBuf,
    args: &[String],
    stdin: Option<&[u8]>,
    timeout: Duration,
    tool: &str,
    cancel: Option<&AtomicBool>,
) -> Result<Output, Failure> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(if stdin.is_some() || keeps_stdin(program, args) {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::workflow::hide_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| spawn_failure(&e, tool))?;
    let feed = stdin.map(<[u8]>::to_vec).and_then(|bytes| {
        let mut w = child.stdin.take()?;
        Some(std::thread::spawn(move || {
            let _ = w.write_all(&bytes);
        }))
    });
    // Read in chunks into shared buffers: a background process the program started may hold
    // the pipe after the program itself ended, and the end of the stream then never comes
    // (REMOTE-26).
    let read = |mut r: Box<dyn Read + Send>| -> Piped {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            loop {
                match r.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => b
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend_from_slice(&chunk[..n]),
                }
            }
            let _ = tx.send(());
        });
        (buf, rx)
    };
    let out_t = child.stdout.take().map(|s| read(Box::new(s)));
    let err_t = child.stderr.take().map(|s| read(Box::new(s)));
    let started = Instant::now();
    let mut was_cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if cancel.is_some_and(|c| c.load(Ordering::Acquire)) => {
                was_cancelled = true;
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => break None,
        }
    };
    // After a timeout a grandchild may still hold the pipes open: leave the
    // reader threads to finish on their own rather than wait for them.
    if was_cancelled {
        return Err(Failure::Other("canceled".into()));
    }
    if status.is_none() {
        return Err(Failure::Timeout);
    }
    if let Some(f) = feed {
        let _ = f.join();
    }
    let stdout = out_t.map(collect).unwrap_or_default();
    let stderr = err_t.map(collect).unwrap_or_default();
    match status {
        Some(s) => Ok(Output {
            ok: s.success(),
            code: s.code(),
            stdout,
            stderr,
        }),
        None => Err(Failure::Timeout),
    }
}

/// A pipe being read on a thread: what came so far, and a signal when the stream ended.
type Piped = (Arc<Mutex<Vec<u8>>>, std::sync::mpsc::Receiver<()>);

/// What the reader of a finished program's pipe has, waiting for the end of the stream only while
/// bytes keep coming (a background process holding the pipe must not hold us: REMOTE-26).
fn collect((buf, done): Piped) -> Vec<u8> {
    let len = || buf.lock().unwrap_or_else(|e| e.into_inner()).len();
    let mut seen = usize::MAX;
    loop {
        match done.recv_timeout(Duration::from_millis(500)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if len() != seen => seen = len(),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            _ => break,
        }
    }
    buf.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Why something on a target did not work, in terms a person can fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The local ssh, docker, podman or wsl program is not installed.
    ToolMissing(String),
    HostKeyUnknown,
    HostKeyChanged,
    AuthFailed,
    Refused,
    Timeout,
    HostNotFound,
    Unreachable,
    EngineDown,
    ContainerGone,
    Other(String),
}

/// A spawn error as a [`Failure`].
pub fn spawn_failure(e: &std::io::Error, tool: &str) -> Failure {
    if e.kind() == std::io::ErrorKind::NotFound {
        Failure::ToolMissing(tool.to_string())
    } else {
        Failure::Other(format!("could not start {tool}: {e}"))
    }
}

/// The failure a finished *remote command* describes.  Only ssh's own exit
/// code (255) means the connection or the login failed: any other code is
/// the command's (`cat: x: Permission denied` is not a refused login).
/// The other transports keep the engine messages but never report a login.
pub fn classify_output(t: &Transport, out: &Output) -> Failure {
    let text = out.err_text();
    let last = || {
        Failure::Other(
            text.lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| match out.code {
                    Some(c) => format!("the command failed (exit {c})"),
                    None => "the command failed".to_string(),
                }),
        )
    };
    match t {
        Transport::Ssh(_) if out.code == Some(255) => classify(&text),
        Transport::Ssh(_) => last(),
        _ => match classify(&text) {
            Failure::AuthFailed => last(),
            f => f,
        },
    }
}

/// The failure a command's stderr describes.
pub fn classify(stderr: &str) -> Failure {
    let s = stderr.to_ascii_lowercase();
    let has = |t: &str| s.contains(t);
    if has("remote host identification has changed") || has("host key for") && has("has changed") {
        Failure::HostKeyChanged
    } else if has("host key verification failed") {
        Failure::HostKeyUnknown
    } else if has("permission denied")
        || has("too many authentication failures")
        || has("no more authentication methods")
    {
        Failure::AuthFailed
    } else if has("connection refused") {
        Failure::Refused
    } else if has("timed out") || has("timeout") {
        Failure::Timeout
    } else if has("could not resolve hostname")
        || has("name or service not known")
        || has("nodename nor servname")
        || has("no such host")
    {
        Failure::HostNotFound
    } else if has("no route to host")
        || has("network is unreachable")
        || has("connection closed by")
        || has("connection reset")
        || has("broken pipe")
    {
        Failure::Unreachable
    } else if has("cannot connect to the docker daemon")
        || has("is the docker daemon running")
        || has("cannot connect to podman")
        || has("error during connect")
    {
        Failure::EngineDown
    } else if has("no such container") || has("is not running") && has("container") {
        Failure::ContainerGone
    } else {
        Failure::Other(
            stderr
                .trim()
                .lines()
                .last()
                .unwrap_or("the command failed")
                .to_string(),
        )
    }
}

impl Failure {
    /// A short headline.
    pub fn title(&self) -> String {
        match self {
            Failure::ToolMissing(t) => format!("{t} is not installed"),
            Failure::HostKeyUnknown => "Unknown host key".into(),
            Failure::HostKeyChanged => "The host key changed".into(),
            Failure::AuthFailed => "Authentication failed".into(),
            Failure::Refused => "Connection refused".into(),
            Failure::Timeout => "Connection timed out".into(),
            Failure::HostNotFound => "Host not found".into(),
            Failure::Unreachable => "Host unreachable or connection lost".into(),
            Failure::EngineDown => "The container engine is not running".into(),
            Failure::ContainerGone => "The container is gone".into(),
            Failure::Other(m) => m.clone(),
        }
    }

    /// Whether trying again later can help (the link dropped) or not (the
    /// settings are wrong).
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Failure::Timeout | Failure::Unreachable | Failure::Refused | Failure::EngineDown
        )
    }

    /// What to do about it.
    pub fn help(&self, host: &str) -> String {
        match self {
            Failure::ToolMissing(t) => missing_tool_help(t),
            Failure::HostKeyUnknown => format!("{host} is not in known_hosts yet. Check its fingerprint, then confirm it to connect."),
            Failure::HostKeyChanged => format!("The key of {host} is not the one saved in known_hosts. Someone may be impersonating it, or it was reinstalled.\nIf you know it was reinstalled, remove the old key with:\n    ssh-keygen -R {host}\nand connect again."),
            Failure::AuthFailed => format!(
                "{host} refused the login. Final Forge never types passwords: use a key.\n  1. Make one if you have none:   ssh-keygen -t ed25519\n  2. Install it on the host:       ssh-copy-id {host}\n  3. If the key has a passphrase, load it into the agent:   ssh-add\nThe key can also be chosen in the host's settings (Identity file)."
            ),
            Failure::Refused => format!("{host} answered but nothing accepts connections on that port. Is sshd running there, and is the port right?"),
            Failure::Timeout => format!("{host} did not answer in time. Check the address, the VPN and the firewall."),
            Failure::HostNotFound => format!("The name {host} does not resolve. Check the spelling, or the HostName in ~/.ssh/config."),
            Failure::Unreachable => format!("The connection to {host} is down. Final Forge keeps trying to reconnect."),
            Failure::EngineDown => "Start Docker Desktop (or `systemctl start docker` / `podman machine start`) and try again.".into(),
            Failure::ContainerGone => "The container was removed or stopped. Use Reopen in Container to make it again.".into(),
            Failure::Other(m) => m.clone(),
        }
    }
}

/// How to get a missing local tool.
pub fn missing_tool_help(tool: &str) -> String {
    let t = tool.trim_end_matches(".exe");
    match t {
        "ssh" | "ssh-keygen" | "ssh-keyscan" | "ssh-add" => {
            if cfg!(windows) {
                "The OpenSSH client is not installed. Open Settings > Apps > Optional features > Add a feature > OpenSSH Client, or run (administrator PowerShell):\n    Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0".into()
            } else if cfg!(target_os = "macos") {
                "ssh is part of macOS; check that /usr/bin is on your PATH.".into()
            } else {
                "Install the OpenSSH client:\n    sudo apt install openssh-client      (Debian, Ubuntu)\n    sudo dnf install openssh-clients     (Fedora)\n    sudo pacman -S openssh               (Arch)".into()
            }
        }
        "docker" | "podman" => {
            if cfg!(windows) {
                "Install Docker Desktop (https://docs.docker.com/desktop/) or Podman (winget install RedHat.Podman), start it, and try Reopen in Container again.".into()
            } else {
                "Install an engine:\n    sudo apt install docker.io      (then: sudo usermod -aG docker $USER and log in again)\n    sudo apt install podman         (rootless, no daemon)".into()
            }
        }
        "wsl" | "wsl.exe" => "WSL is not installed. From an administrator PowerShell run:  wsl --install -d Ubuntu".into(),
        "tar" => "tar is needed to copy files. Windows 10 and later include it (C:\\Windows\\System32\\tar.exe); on Linux install your distribution's tar package.".into(),
        other => format!("{other} was not found on this computer's PATH."),
    }
}

// ---- what the target has ----------------------------------------------------------------

/// The programs the probe looks for.
pub const PROBE_TOOLS: &[&str] = &[
    "cargo",
    "rustc",
    "rust-analyzer",
    "nim",
    "nimble",
    "nimlangserver",
    "zig",
    "zls",
    "craw",
    "craw-lsp",
    "gdb",
    "lldb-dap",
    "git",
    "tar",
];

/// The language server program for a language id on a target with `probe`'s tools (`None`: no server of
/// its own to start remotely).
pub fn server_binary(language: &str, probe: Option<&Probe>) -> Option<&'static str> {
    match language {
        "rust" => Some("rust-analyzer"),
        "nim" => Some("nimlangserver"),
        "zig" => Some("zls"),
        "craw" => Some(craw_server(probe)),
        _ => None,
    }
}

/// Craw's server on the target: `craw` (run as `craw lsp`), or an older Craw's `craw-lsp`
/// ([`crate::lang::craw_tools::choose`]); `craw` while the target is not probed yet.
fn craw_server(probe: Option<&Probe>) -> &'static str {
    let path = |name: &str| {
        probe
            .and_then(|p| p.tools.iter().find(|t| t.name == name))
            .map(|t| PathBuf::from(&t.path))
    };
    let exists =
        |p: &Path| probe.is_some_and(|probe| probe.tools.iter().any(|t| Path::new(&t.path) == p));
    // Nothing runs on the target to ask a `craw` beside a `craw-lsp` for its modes: the older tool.
    let knows_modes = |_: &Path| false;
    match crate::lang::craw_tools::choose(path("craw"), path("craw-lsp"), exists, knows_modes) {
        Some(p)
            if p.file_stem()
                .is_some_and(|s| s.eq_ignore_ascii_case("craw-lsp")) =>
        {
            "craw-lsp"
        }
        _ => "craw",
    }
}

/// The leading arguments of server `bin` of `language`: `lsp` for `craw`.
pub fn server_args(language: &str, bin: &str) -> Vec<String> {
    match language {
        "craw" => {
            crate::lang::craw_tools::mode_args(Path::new(bin), crate::lang::craw_tools::Mode::Lsp)
        }
        _ => Vec::new(),
    }
}

/// The build program of a language.
pub fn build_program(language: &str) -> &'static str {
    match language {
        "nim" => "nimble",
        "zig" => "zig",
        _ => "cargo",
    }
}

/// A program found on the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteTool {
    pub name: String,
    pub path: String,
    pub version: String,
}

/// What a target is and has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub os: String,
    pub arch: String,
    pub home: String,
    pub tools: Vec<RemoteTool>,
}

impl Probe {
    pub fn has(&self, tool: &str) -> bool {
        self.tools.iter().any(|t| t.name == tool)
    }

    /// One line for the status (`Linux x86_64: cargo, rust-analyzer, gdb`).
    pub fn summary(&self) -> String {
        let names: Vec<&str> = self.tools.iter().map(|t| t.name.as_str()).collect();
        format!(
            "{} {}: {}",
            self.os,
            self.arch,
            if names.is_empty() {
                "no toolchain found".to_string()
            } else {
                names.join(", ")
            }
        )
    }
}

/// The script that prints what [`parse_probe`] reads.
pub fn probe_script() -> String {
    let names = PROBE_TOOLS.join(" ");
    format!(
        r#"echo "@os|$(uname -s)|$(uname -m)"; echo "@home|$HOME"; for t in {names}; do p=$(command -v $t 2>/dev/null) || continue; case $t in zig) v=$(zig version 2>&1 | head -n1);; nimlangserver|zls|craw-lsp|lldb-dap|tar) v=;; *) v=$($t --version 2>&1 | head -n1);; esac; echo "$t|$p|$v"; done"#
    )
}

pub fn parse_probe(output: &str) -> Probe {
    let mut p = Probe::default();
    for line in output.lines() {
        let mut it = line.trim().splitn(3, '|');
        let (a, b, c) = (
            it.next().unwrap_or(""),
            it.next().unwrap_or(""),
            it.next().unwrap_or(""),
        );
        match a {
            "@os" => {
                p.os = b.to_string();
                p.arch = c.to_string();
            }
            "@home" => p.home = b.to_string(),
            name if PROBE_TOOLS.contains(&name) && b.starts_with('/') => p.tools.push(RemoteTool {
                name: name.into(),
                path: b.into(),
                version: c.trim().into(),
            }),
            _ => {}
        }
    }
    p
}

/// How to install a tool a language needs on the target.
pub fn install_hint(tool: &str) -> String {
    match tool {
        "cargo" | "rustc" => {
            "Install Rust there: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
                .into()
        }
        "rust-analyzer" => "rustup component add rust-analyzer".into(),
        "nim" | "nimble" => {
            "Install Nim there: curl https://nim-lang.org/choosenim/init.sh -sSf | sh".into()
        }
        "nimlangserver" => "nimble install nimlangserver".into(),
        "zig" => "Download Zig from https://ziglang.org/download/ and put it on PATH.".into(),
        "zls" => "Download ZLS from https://zigtools.org/zls/ and put it on PATH.".into(),
        "craw" | "craw-lsp" => {
            "Install the Craw tools on that host and put craw on PATH (its language server is craw lsp).".into()
        }
        "gdb" => "Install gdb 14 or later (it speaks DAP): sudo apt install gdb".into(),
        "tar" => "sudo apt install tar".into(),
        other => format!("Install {other} there."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssh() -> Transport {
        Transport::Ssh(SshTarget {
            host: "dev".into(),
            user: Some("alice".into()),
            port: Some(2222),
            ..SshTarget::default()
        })
    }

    #[test]
    fn ssh_commands_are_non_interactive_and_quote_the_script_once() {
        let (prog, args) = ssh().exec_command(
            Some("/home/alice/my proj"),
            "rust-analyzer",
            &[],
            &[],
            false,
        );
        assert_eq!(prog, PathBuf::from("ssh"));
        assert_eq!(&args[..2], ["-T", "-o"]);
        assert!(args.contains(&"BatchMode=yes".to_string()));
        let at = args
            .iter()
            .position(|a| a == "alice@dev")
            .expect("destination");
        assert_eq!(args[at - 3], "-p");
        assert_eq!(args[at - 2], "2222");
        assert_eq!(
            args[at - 1],
            "--",
            "the destination is never read as an option"
        );
        // The remote command is one word for the login shell; the script rides inside as base64.
        assert_eq!(args.len(), at + 2);
        let word = &args[at + 1];
        assert!(
            word.starts_with("bash -lc 'eval \"$(printf %s ") && word.ends_with("| base64 -d)\"'"),
            "{word}"
        );
        assert!(
            !word.contains("my proj"),
            "the script is not visible to the remote login shell"
        );
        let script = ssh_script(&args);
        assert!(
            script.contains("cd '/home/alice/my proj' || exit 1;"),
            "{script}"
        );
        assert!(script.ends_with("exec rust-analyzer"), "{script}");
    }

    #[test]
    fn base64_matches_the_standard_vectors() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        let text = "it's \"quoted\" \\ ü $HOME";
        assert_eq!(
            ssh_script(&[format!("x printf %s {} | base64 -d", b64(text.as_bytes()))]),
            text
        );
    }

    #[test]
    fn quotes_and_backslashes_in_a_script_reach_bash_unchanged() {
        let (_, args) = ssh().exec_command(None, "echo", &["it's \\'x".to_string()], &[], false);
        let script = ssh_script(&args);
        assert!(script.ends_with(r"exec echo 'it'\''s \'\''x'"), "{script}");
        // Nothing but base64 characters is left for fish, csh or sh to interpret.
        let word = args.last().unwrap();
        let payload = word
            .split("printf %s ")
            .nth(1)
            .unwrap()
            .split(" |")
            .next()
            .unwrap();
        assert!(
            payload
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)),
            "{payload}"
        );
    }

    #[test]
    fn identity_jump_and_host_key_policy_become_options() {
        let t = SshTarget {
            host: "box".into(),
            identity: Some("~/.ssh/id_box".into()),
            jump: Some("bastion".into()),
            accept_new_key: true,
            control_dir: Some("/tmp/c".into()),
            ..SshTarget::default()
        };
        let a = t.base_args(true);
        assert_eq!(a[0], "-tt");
        assert!(
            a.windows(2)
                .any(|w| w == ["-o", "StrictHostKeyChecking=accept-new"])
        );
        assert!(a.windows(2).any(|w| w == ["-i", "~/.ssh/id_box"]));
        assert!(a.windows(2).any(|w| w == ["-J", "bastion"]));
        assert!(a.contains(&"ControlPath=/tmp/c/cm-%C".to_string()));
        assert_eq!(a.last().unwrap(), "box");
    }

    #[test]
    fn container_commands_pass_the_script_as_an_argument() {
        let t = Transport::Container {
            engine: Engine::Podman,
            container: "abc".into(),
            user: Some("vscode".into()),
        };
        let (prog, args) = t.exec_command(
            Some("/workspaces/x"),
            "zls",
            &[],
            &[("A".into(), "1".into())],
            false,
        );
        assert_eq!(prog, PathBuf::from("podman"));
        assert_eq!(&args[..5], ["exec", "-i", "-u", "vscode", "abc"]);
        assert_eq!(args[5], "sh");
        let script = args.last().unwrap();
        assert!(script.contains("cd /workspaces/x || exit 1;"));
        assert!(script.ends_with("export A=1; exec zls"));
        // The image's PATH is not reset by a login shell.
        assert!(!args.iter().any(|a| a == "-lc"));
    }

    #[test]
    fn terminals_get_a_tty_and_a_login_shell() {
        let (_, a) = ssh().shell_command("/srv");
        assert_eq!(a[0], "-tt");
        assert!(a.last().unwrap().contains("-l"));
        let c = Transport::Container {
            engine: Engine::Docker,
            container: "c".into(),
            user: None,
        };
        let (p, a) = c.shell_command("/w");
        assert_eq!(p, PathBuf::from("docker"));
        assert_eq!(a[1], "-it");
    }

    #[test]
    fn only_ssh_needs_a_forwarding_process() {
        let (_, a) = ssh().forward_command(8080, "localhost", 3000).unwrap();
        assert!(
            a.windows(2)
                .any(|w| w == ["-L", "127.0.0.1:8080:localhost:3000"])
        );
        assert!(a.contains(&"-N".to_string()));
        assert_eq!(a.last().unwrap(), "alice@dev");
        assert!(
            Transport::Wsl("Arch".into())
                .forward_command(1, "localhost", 1)
                .is_none()
        );
    }

    /// REMOTE-12: the cancel of a forward a control master holds names the same master (the same
    /// options) and the same `-L`.
    #[test]
    fn a_forward_is_canceled_in_the_same_master() {
        let mut t = ssh();
        if let Transport::Ssh(s) = &mut t {
            s.control_dir = Some("/tmp/c".into());
        }
        let (p, fwd) = t.forward_command(8080, "localhost", 3000).unwrap();
        let (q, cancel) = t.forward_cancel_command(8080, "localhost", 3000).unwrap();
        assert_eq!(p, q);
        let options = |a: &[String]| {
            a.iter()
                .position(|x| x == "-N" || x == "-O")
                .map(|i| a[..i].to_vec())
                .unwrap()
        };
        assert_eq!(options(&fwd), options(&cancel));
        assert!(cancel.contains(&"ControlPath=/tmp/c/cm-%C".to_string()));
        assert!(
            cancel
                .windows(4)
                .any(|w| w == ["-O", "cancel", "-L", "127.0.0.1:8080:localhost:3000"])
        );
        assert_eq!(cancel[cancel.len() - 2..], ["--", "alice@dev"]);
        assert!(
            Transport::Wsl("Arch".into())
                .forward_cancel_command(1, "localhost", 1)
                .is_none()
        );
    }

    #[test]
    fn transport_ids_and_labels_name_the_target() {
        assert_eq!(ssh().id(), "ssh:alice@dev");
        assert_eq!(Transport::Wsl("Arch".into()).label(), "WSL: Arch");
        assert_eq!(
            Transport::Container {
                engine: Engine::Docker,
                container: "c1".into(),
                user: None
            }
            .id(),
            "docker:c1"
        );
    }

    #[test]
    fn a_remote_commands_permission_error_is_not_an_authentication_failure() {
        let out = |code, err: &str| Output {
            ok: false,
            code: Some(code),
            stdout: Vec::new(),
            stderr: err.as_bytes().to_vec(),
        };
        let t = ssh();
        assert!(matches!(
            classify_output(&t, &out(1, "cat: /etc/shadow: Permission denied\n")),
            Failure::Other(m) if m.contains("/etc/shadow")
        ));
        assert_eq!(
            classify_output(&t, &out(255, "alice@dev: Permission denied (publickey).")),
            Failure::AuthFailed
        );
        assert!(matches!(
            classify_output(&Transport::Local, &out(1, "tar: x: Permission denied")),
            Failure::Other(_)
        ));
        assert!(matches!(
            classify_output(&t, &out(2, "")),
            Failure::Other(m) if m.contains("exit 2")
        ));
    }

    #[test]
    fn ssh_errors_become_help() {
        assert_eq!(
            classify("Host key verification failed."),
            Failure::HostKeyUnknown
        );
        assert_eq!(
            classify(
                "@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@\nHost key verification failed."
            ),
            Failure::HostKeyChanged
        );
        assert_eq!(
            classify("alice@dev: Permission denied (publickey)."),
            Failure::AuthFailed
        );
        assert_eq!(
            classify("ssh: connect to host dev port 22: Connection refused"),
            Failure::Refused
        );
        assert_eq!(
            classify("ssh: connect to host dev port 22: Connection timed out"),
            Failure::Timeout
        );
        assert_eq!(
            classify("ssh: Could not resolve hostname nope: Name or service not known"),
            Failure::HostNotFound
        );
        assert_eq!(
            classify(
                "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?"
            ),
            Failure::EngineDown
        );
        assert_eq!(
            classify("Error: No such container: x"),
            Failure::ContainerGone
        );
        assert!(matches!(classify("weird"), Failure::Other(_)));
        assert!(Failure::AuthFailed.help("dev").contains("ssh-copy-id dev"));
        assert!(
            Failure::HostKeyChanged
                .help("dev")
                .contains("ssh-keygen -R dev")
        );
    }

    #[test]
    fn a_missing_program_says_how_to_get_it() {
        let e = std::io::Error::from(std::io::ErrorKind::NotFound);
        let f = spawn_failure(&e, "ssh");
        assert_eq!(f, Failure::ToolMissing("ssh".into()));
        assert!(f.help("x").contains("OpenSSH") || f.help("x").contains("openssh"));
        assert!(
            missing_tool_help("docker")
                .to_lowercase()
                .contains("docker")
        );
        assert!(!Failure::AuthFailed.retryable() && Failure::Timeout.retryable());
    }

    #[test]
    fn the_probe_output_is_read() {
        let out = "@os|Linux|x86_64\n@home|/home/alice\ncargo|/home/alice/.cargo/bin/cargo|cargo 1.96.0\nzls|/usr/bin/zls|\nbogus|/x|y\nrustc|rustc|nope\n";
        let p = parse_probe(out);
        assert_eq!(
            (p.os.as_str(), p.arch.as_str(), p.home.as_str()),
            ("Linux", "x86_64", "/home/alice")
        );
        assert!(p.has("cargo") && p.has("zls") && !p.has("bogus") && !p.has("rustc"));
        assert_eq!(p.summary(), "Linux x86_64: cargo, zls");
        assert!(probe_script().contains("rust-analyzer"));
        assert_eq!(server_binary("rust", Some(&p)), Some("rust-analyzer"));
        assert_eq!(server_binary("python", Some(&p)), None);
    }

    #[test]
    fn crawls_server_on_the_target_is_craw_lsp_or_an_older_craw_lsp() {
        let probe = |tools: &[(&str, &str)]| Probe {
            tools: tools
                .iter()
                .map(|(n, p)| RemoteTool {
                    name: n.to_string(),
                    path: p.to_string(),
                    version: String::new(),
                })
                .collect(),
            ..Probe::default()
        };
        let lsp = vec!["lsp".to_string()];
        type Tools<'a> = &'a [(&'a str, &'a str)];
        let cases: &[(Tools, &str, &[String])] = &[
            (&[("craw", "/u/bin/craw")], "craw", &lsp),
            (
                &[("craw", "/u/bin/craw"), ("craw-lsp", "/u/bin/craw-lsp")],
                "craw-lsp",
                &[],
            ),
            (
                &[("craw", "/opt/craw/craw"), ("craw-lsp", "/u/bin/craw-lsp")],
                "craw",
                &lsp,
            ),
            (&[("craw-lsp", "/u/bin/craw-lsp")], "craw-lsp", &[]),
            (
                &[
                    ("craw", "C:/u/bin/craw.exe"),
                    ("craw-lsp", "C:/u/bin/craw-lsp.exe"),
                ],
                "craw-lsp",
                &[],
            ),
            (&[], "craw", &lsp),
        ];
        for (tools, bin, args) in cases {
            let p = probe(tools);
            assert_eq!(server_binary("craw", Some(&p)), Some(*bin), "{tools:?}");
            assert_eq!(server_args("craw", bin), *args, "{tools:?}");
        }
        assert_eq!(
            server_binary("craw", None),
            Some("craw"),
            "not probed yet: the current layout"
        );
        assert!(server_args("rust", "rust-analyzer").is_empty());
    }
}

#[cfg(test)]
mod supervised_tests {
    use super::*;

    #[test]
    // Ticket: remote09.
    fn a_supervised_ssh_command_keeps_stdin_open_and_is_recognised_by_its_mark() {
        let t = Transport::Ssh(SshTarget::new("dev"));
        let (p, a) = t.supervised_command(Some("/srv"), "exec sleep 300");
        assert!(keeps_stdin(&p, &a));
        let (p, a) = t.script_command(Some("/srv"), "exec sleep 300", false);
        assert!(!keeps_stdin(&p, &a));
        let (p, a) = Transport::Local.supervised_command(None, "true");
        assert!(!keeps_stdin(&p, &a));
        let script = ssh_script(&t.supervised_command(None, "exec sleep 300").1);
        assert!(
            script.contains("cat <&3") && script.contains("exec sleep 300"),
            "{script}"
        );
    }

    /// Runs `script` as the host's shell would run the supervised command, until it has printed a line.
    #[cfg(unix)]
    fn on_the_host(script: &str) -> (std::process::Child, String) {
        use std::io::BufRead;
        let wrapped = ssh_script(
            &Transport::Ssh(SshTarget::new("dev"))
                .supervised_command(None, script)
                .1,
        );
        let mut child = Command::new("bash")
            .args(["-c", &wrapped])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        (child, line.trim().to_string())
    }

    /// Whether process `pid` ends within `secs` (a zombie counts as ended).
    #[cfg(unix)]
    fn gone_within(pid: &str, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let alive = std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
                !s.rsplit(')')
                    .next()
                    .unwrap_or("")
                    .trim_start()
                    .starts_with('Z')
            });
            if !alive || Instant::now() > end {
                return !alive;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    #[cfg(unix)]
    fn stopping_a_supervised_command_ends_its_grandchildren() {
        for script in [
            "sh -c 'sleep 60 & echo $!; wait'; true",
            // One that ignores the polite signal is ended by the second.
            "sh -c '(trap \"\" TERM; exec sleep 60) & echo $!; wait'; true",
        ] {
            let (mut child, pid) = on_the_host(script);
            assert!(!pid.is_empty() && !gone_within(&pid, 0), "it runs: {pid:?}");
            drop(child.stdin.take());
            assert!(
                gone_within(&pid, 10),
                "the grandchild {pid} of {script} still runs"
            );
            let _ = child.wait();
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_supervised_command_that_ends_by_itself_keeps_its_code_and_its_helpers() {
        let (mut child, pid) = on_the_host("sleep 20 >/dev/null 2>&1 & echo $!; cat; exit 7");
        let stdin = child.stdin.take();
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(7));
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        drop(stdin);
        assert!(
            !gone_within(&pid, 1),
            "a helper it left is its own business"
        );
        let _ = Command::new("kill").arg(&pid).status();
    }
}
