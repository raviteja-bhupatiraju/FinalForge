//! The remote workspace the IDE has open: where it is (a transport and a
//! folder), where its files are locally (a mirror that [`sync`](super::sync)
//! keeps in step, or the folder itself when the local and remote sides
//! share it: a WSL share, a bind-mounted dev container), and the monitor
//! that keeps the link healthy: it syncs, notices a dropped connection and
//! reconnects with a growing delay.
//!
//! One workspace is active at a time ([`active`]); the language-server
//! start, the build, the terminal and the debugger ask it how to run
//! things.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use super::bridge::{External, Mapper};
use super::sync::{self, Base, Report};
use super::transport::{self, Failure, Probe, Transport};

/// How the files are local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A copy kept in step by polling (SSH).
    Mirror,
    /// The same files, reached through a share or a mount (WSL, containers).
    Direct,
}

#[derive(Clone, Debug)]
pub struct Workspace {
    /// What the status bar shows (`dev`, `Arch`, `rust-dev`).
    pub name: String,
    pub transport: Transport,
    /// The project folder on the target.
    pub remote_root: String,
    /// The same folder here.
    pub local_root: PathBuf,
    pub mode: Mode,
}

static ACTIVE: RwLock<Option<Arc<Workspace>>> = RwLock::new(None);

/// The open remote workspace.
pub fn active() -> Option<Arc<Workspace>> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_active(ws: Option<Workspace>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = ws.map(Arc::new);
    *PROBE.write().unwrap_or_else(|e| e.into_inner()) = None;
}

static PROBE: RwLock<Option<Probe>> = RwLock::new(None);

/// What the active workspace's target has (known after the first connection).
pub fn probe() -> Option<Probe> {
    PROBE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The workspace `path` belongs to (it is under the local root).
pub fn for_path(path: &Path) -> Option<Arc<Workspace>> {
    active().filter(|w| w.contains(path))
}

/// Where the IDE keeps what it can make again.
pub fn cache_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| super::ssh_config::home_dir().map(|h| h.join(".cache")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("final-forge")
}

fn slug(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    t.trim_matches('-').to_string()
}

fn hash8(s: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("{h:08x}")
}

/// The mirror folder of `remote_root` on `transport`.
pub fn mirror_dir(transport: &Transport, remote_root: &str) -> PathBuf {
    let last = remote_root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("root");
    cache_dir()
        .join("remote")
        .join(slug(&transport.id()))
        .join(format!("{}-{}", slug(last), hash8(remote_root)))
}

impl Workspace {
    /// A mirrored workspace (SSH).
    pub fn mirrored(name: &str, transport: Transport, remote_root: &str) -> Workspace {
        let local_root = mirror_dir(&transport, remote_root);
        Workspace {
            name: name.into(),
            transport,
            remote_root: remote_root.trim_end_matches('/').to_string(),
            local_root,
            mode: Mode::Mirror,
        }
    }

    /// A workspace whose files are shared: `local_root` here is `remote_root` there.
    pub fn shared(
        name: &str,
        transport: Transport,
        remote_root: &str,
        local_root: &Path,
    ) -> Workspace {
        Workspace {
            name: name.into(),
            transport,
            remote_root: remote_root.to_string(),
            local_root: local_root.to_path_buf(),
            mode: Mode::Direct,
        }
    }

    pub fn label(&self) -> String {
        self.transport.label()
    }

    /// A folder for the files that exist only on the target (the standard library's sources).
    pub fn external_dir(&self) -> PathBuf {
        cache_dir()
            .join("remote-external")
            .join(slug(&self.transport.id()))
    }

    /// The translation of paths and URIs for a server on the target.
    pub fn mapper(&self) -> Mapper {
        let t = self.transport.clone();
        let ext_dir = self.external_dir();
        let fetch: super::bridge::Fetch = Arc::new(move |remote, local| {
            // At most 8 MB: a path such as /dev/zero must not fill memory.
            let Ok(bytes) = t.read_file_limited(remote, 8 << 20, Duration::from_secs(20)) else {
                return false;
            };
            let local = Path::new(local);
            let Some(dir) = local.parent() else {
                return false;
            };
            // Defense in depth: whatever the path said, write only inside the external folder.
            if std::fs::create_dir_all(dir).is_err() || std::fs::create_dir_all(&ext_dir).is_err() {
                return false;
            }
            let (Ok(real_dir), Ok(real_ext)) = (dir.canonicalize(), ext_dir.canonicalize()) else {
                return false;
            };
            real_dir.starts_with(real_ext) && std::fs::write(local, bytes).is_ok()
        });
        Mapper::new(&self.local_root, &self.remote_root).with_external(External {
            dir: self.external_dir().to_string_lossy().into_owned(),
            fetch,
        })
    }

    /// A mapper without the external files (no fetching).
    pub fn plain_mapper(&self) -> Mapper {
        Mapper::new(&self.local_root, &self.remote_root)
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.plain_mapper()
            .to_remote(&path.to_string_lossy())
            .is_some()
    }

    pub fn remote_path(&self, local: &Path) -> Option<String> {
        self.plain_mapper().to_remote(&local.to_string_lossy())
    }

    pub fn local_path(&self, remote: &str) -> PathBuf {
        PathBuf::from(
            self.mapper()
                .to_local(remote)
                .unwrap_or_else(|| remote.to_string()),
        )
    }

    /// The path mapping the debugger and the build output use.
    pub fn path_map(&self) -> super::PathMap {
        super::PathMap::for_workspace(self)
    }

    /// The program and arguments that start language `language`'s server
    /// on the target (with `probe`'s tools) in the project folder (`None`: the language has no
    /// server of its own).
    pub fn server_command(
        &self,
        language: &str,
        probe: Option<&transport::Probe>,
    ) -> Option<(PathBuf, Vec<String>)> {
        let bin = transport::server_binary(language, probe)?;
        let args = transport::server_args(language, bin);
        Some(
            self.transport
                .exec_command(Some(&self.remote_root), bin, &args, &[], false),
        )
    }

    /// The `CARGO_TARGET_DIR` expression for builds on the target: its own
    /// cache folder when the project folder is shared with this computer
    /// (Linux and Windows artifacts must not meet), else none.
    pub fn cargo_target_dir(&self, project: &str) -> Option<String> {
        (self.mode == Mode::Direct).then(|| super::wsl::target_dir_expr(project))
    }
}

// ---- health -------------------------------------------------------------------------------

/// The state of the link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
        reason: String,
    },
    /// Not retried: the settings are wrong.
    Failed {
        reason: String,
        help: String,
    },
}

impl Health {
    pub fn is_connected(&self) -> bool {
        matches!(self, Health::Connected)
    }

    /// The status bar text.
    pub fn text(&self, label: &str) -> String {
        match self {
            Health::Connecting => format!("{label}: connecting..."),
            Health::Connected => format!("{label} \u{25CF}"),
            Health::Reconnecting { attempt, .. } => format!("{label}: reconnecting ({attempt})"),
            Health::Failed { reason, .. } => format!("{label}: {reason}"),
        }
    }
}

/// The delay before reconnect attempt `attempt` (1-based): 2, 4, 8, 16, then 30 seconds.
pub fn backoff(attempt: u32) -> Duration {
    Duration::from_secs((2u64 << attempt.saturating_sub(1).min(4)).min(30))
}

/// The health after a round that gave `result`.
pub fn next_health(prev: &Health, result: &Result<(), Failure>, host: &str) -> Health {
    match result {
        Ok(()) => Health::Connected,
        Err(f) if f.retryable() => Health::Reconnecting {
            attempt: if let Health::Reconnecting { attempt, .. } = prev {
                attempt + 1
            } else {
                1
            },
            reason: f.title(),
        },
        Err(f) => Health::Failed {
            reason: f.title(),
            help: f.help(host),
        },
    }
}

/// What the monitor tells the UI.
#[derive(Debug, Default)]
pub struct Shared {
    pub health: Health,
    pub last: Option<Report>,
    pub conflicts: Vec<String>,
    /// Counts reconnections: the UI restarts the language server when it grows.
    pub reconnects: u32,
    pub synced: Option<Instant>,
    pub rounds: u64,
    pub probe: Option<Probe>,
    /// The last sync round failed for a reason that does not end the
    /// session (one unreadable file); cleared by the next good round.
    pub sync_error: Option<String>,
    /// What the last round wants the user to know (see [`Report::warnings`]).
    pub warnings: Vec<String>,
}

/// A sync round that fails with an ordinary error after an earlier round
/// worked is a problem to show, not the end of the session: one file that
/// cannot be read must not close the workspace.  Failures that mean the
/// settings are wrong (login, host key, missing tool) still end it.
pub fn absorb_sync_problem(
    had_success: bool,
    result: Result<(), Failure>,
) -> (Result<(), Failure>, Option<String>) {
    match result {
        Err(Failure::Other(m)) if had_success => (Ok(()), Some(m)),
        r => (r, None),
    }
}

/// The mirror folders that have a monitor working on them: two monitors on
/// one mirror would write the same list file and base file.
static ACTIVE_MIRRORS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

struct MirrorGuard(PathBuf);

impl MirrorGuard {
    /// Waits (up to 15 s) until nobody else works on `mirror`, then claims it.
    /// `Ok(None)` when `stop` was set meanwhile; `Err(())` when the wait timed out.
    fn acquire(mirror: &Path, stop: &AtomicBool) -> Result<Option<MirrorGuard>, ()> {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }
            {
                let mut a = ACTIVE_MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
                if !a.iter().any(|p| p == mirror) {
                    a.push(mirror.to_path_buf());
                    return Ok(Some(MirrorGuard(mirror.to_path_buf())));
                }
            }
            if Instant::now() >= until {
                return Err(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for MirrorGuard {
    fn drop(&mut self) {
        let mut a = ACTIVE_MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = a.iter().position(|p| *p == self.0) {
            a.remove(i);
        }
    }
}

/// Syncs a workspace's mirror on request (before a build, the monitor
/// does it every few seconds).  Both go through one lock, so two syncs
/// never run at once.
#[derive(Clone)]
pub struct SyncHandle {
    ws: Arc<Workspace>,
    base: Arc<Mutex<Base>>,
    /// Why the saved base could not be read (reported once, with the next round).
    load_warning: Arc<Mutex<Option<String>>>,
}

impl SyncHandle {
    pub fn new(ws: Arc<Workspace>) -> SyncHandle {
        let h = SyncHandle {
            ws,
            base: Arc::default(),
            load_warning: Arc::default(),
        };
        h.reload();
        h
    }

    /// Reads the saved base again (after another monitor released the mirror).
    /// An unreadable one gives an empty base and a warning for the next report.
    fn reload(&self) {
        if self.ws.mode != Mode::Mirror {
            return;
        }
        let (base, warning) = match Base::load(&self.ws.local_root) {
            Ok(b) => (b, None),
            Err(e) => (
                Base::default(),
                Some(format!(
                    "The sync state was unreadable ({e}); files that differ are shown as conflicts."
                )),
            ),
        };
        *self.base.lock().unwrap_or_else(|e| e.into_inner()) = base;
        *self.load_warning.lock().unwrap_or_else(|e| e.into_inner()) = warning;
    }

    /// One round (a shared folder has nothing to copy).
    pub fn sync_now(&self) -> Result<Report, Failure> {
        self.sync_with(&sync::NEVER)
    }

    /// Settles a sync conflict on `path`: the local file is sent over the remote one
    /// (`keep_local`), or the remote one replaces the local file.
    pub fn resolve(&self, path: &str, keep_local: bool) -> Result<(), Failure> {
        if self.ws.mode != Mode::Mirror {
            return Ok(());
        }
        let mut base = self.base.lock().unwrap_or_else(|e| e.into_inner());
        sync::resolve_conflict(
            &self.ws.transport,
            &self.ws.remote_root,
            &self.ws.local_root,
            &mut base,
            path,
            keep_local,
        )
    }

    /// One round that stops when `cancel` is set.
    fn sync_with(&self, cancel: &AtomicBool) -> Result<Report, Failure> {
        match self.ws.mode {
            Mode::Mirror => {
                let mut base = self.base.lock().unwrap_or_else(|e| e.into_inner());
                let mut report = sync::sync_once_cancellable(
                    &self.ws.transport,
                    &self.ws.remote_root,
                    &self.ws.local_root,
                    &mut base,
                    cancel,
                )?;
                if let Some(w) = self
                    .load_warning
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    report.warnings.insert(0, w);
                }
                Ok(report)
            }
            Mode::Direct => Ok(Report::default()),
        }
    }
}

/// The thread that syncs (a mirror) or pings (a shared folder) and
/// reconnects.  Dropping it stops the thread.
pub struct Monitor {
    pub shared: Arc<Mutex<Shared>>,
    pub handle: SyncHandle,
    stop: Arc<AtomicBool>,
    kick: Arc<AtomicBool>,
}

impl Monitor {
    pub fn start(ws: Arc<Workspace>, interval: Duration) -> Monitor {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let handle = SyncHandle::new(ws);
        let (stop, kick) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(true)),
        );
        let (h, s, st, k) = (handle.clone(), shared.clone(), stop.clone(), kick.clone());
        let _ = std::thread::Builder::new()
            .name("remote-monitor".into())
            .spawn(move || run(h, interval, s, st, k));
        Monitor {
            shared,
            handle,
            stop,
            kick,
        }
    }

    /// Sync now rather than at the next tick.
    pub fn kick(&self) {
        self.kick.store(true, Ordering::Release);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn health(&self) -> Health {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .health
            .clone()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(
    handle: SyncHandle,
    interval: Duration,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    kick: Arc<AtomicBool>,
) {
    let ws = handle.ws.clone();
    let host = ws.name.clone();
    let mut probed = false;
    // One monitor per mirror: a previous one may still be finishing a transfer.
    let _guard = if ws.mode == Mode::Mirror {
        match MirrorGuard::acquire(&ws.local_root, &stop) {
            Ok(Some(g)) => {
                handle.reload();
                Some(g)
            }
            Ok(None) => return,
            Err(()) => {
                shared.lock().unwrap_or_else(|e| e.into_inner()).health = Health::Failed {
                    reason: "The previous connection to this folder is still closing".into(),
                    help: "Wait a moment and connect again.".into(),
                };
                return;
            }
        }
    } else {
        None
    };
    let mut again_in_a_row = 0;
    while !stop.load(Ordering::Acquire) {
        kick.store(false, Ordering::Release);
        let (result, report) = match ws.mode {
            Mode::Mirror => match handle.sync_with(&stop) {
                Ok(r) => (Ok(()), Some(r)),
                Err(f) => (Err(f), None),
            },
            Mode::Direct => (
                ws.transport
                    .run(None, "true", None, Duration::from_secs(8))
                    .and_then(|o| {
                        if o.ok {
                            Ok(())
                        } else {
                            Err(transport::classify_output(&ws.transport, &o))
                        }
                    }),
                None,
            ),
        };
        // A round that was cut short because the monitor is being stopped says nothing.
        if stop.load(Ordering::Acquire) {
            return;
        }
        let had_success = shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .synced
            .is_some();
        let (result, sync_problem) = if ws.mode == Mode::Mirror {
            absorb_sync_problem(had_success, result)
        } else {
            (result, None)
        };
        // A file saved while the round ran: go again at once (a few times in a row at most).
        if report.as_ref().is_some_and(|r| r.again) && again_in_a_row < 3 {
            again_in_a_row += 1;
            kick.store(true, Ordering::Release);
        } else {
            again_in_a_row = 0;
        }
        if result.is_ok() && !probed {
            probed = true;
            if let Ok(out) = ws.transport.run(
                Some(&ws.remote_root),
                &transport::probe_script(),
                None,
                Duration::from_secs(20),
            ) && out.ok
            {
                let probe = transport::parse_probe(&out.text());
                *PROBE.write().unwrap_or_else(|e| e.into_inner()) = Some(probe.clone());
                shared.lock().unwrap_or_else(|e| e.into_inner()).probe = Some(probe);
            }
        }
        let failed = {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            let prev = s.health.clone();
            let next = next_health(&prev, &result, &host);
            if matches!(prev, Health::Reconnecting { .. }) && next.is_connected() {
                s.reconnects += 1;
                // The remote may have changed while the link was down.
                probed = false;
            }
            if let Some(r) = report {
                s.conflicts = r.conflicts.clone();
                s.warnings = r.warnings.clone();
                s.last = Some(r);
            }
            if result.is_ok() && sync_problem.is_none() {
                s.sync_error = None;
            }
            if sync_problem.is_some() {
                s.sync_error = sync_problem;
            }
            if result.is_ok() && s.sync_error.is_none() {
                s.synced = Some(Instant::now());
            }
            s.rounds += 1;
            let failed = matches!(next, Health::Failed { .. });
            s.health = next;
            failed
        };
        if failed {
            return;
        }
        let wait = match &result {
            Ok(()) => interval,
            Err(_) => {
                let attempt = match shared.lock().unwrap_or_else(|e| e.into_inner()).health {
                    Health::Reconnecting { attempt, .. } => attempt,
                    _ => 1,
                };
                backoff(attempt)
            }
        };
        let until = Instant::now() + wait;
        while Instant::now() < until
            && !stop.load(Ordering::Acquire)
            && !kick.load(Ordering::Acquire)
        {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_delays_grow_to_a_cap() {
        let d: Vec<u64> = (1..=7).map(|a| backoff(a).as_secs()).collect();
        assert_eq!(d, [2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn health_follows_the_results() {
        let ok = Ok(());
        let h = next_health(&Health::Connecting, &ok, "dev");
        assert!(h.is_connected());
        let h = next_health(&h, &Err(Failure::Unreachable), "dev");
        assert!(
            matches!(&h, Health::Reconnecting { attempt: 1, .. }),
            "{h:?}"
        );
        let h = next_health(&h, &Err(Failure::Timeout), "dev");
        assert!(matches!(&h, Health::Reconnecting { attempt: 2, .. }));
        assert!(next_health(&h, &ok, "dev").is_connected());
        let failed = next_health(&h, &Err(Failure::AuthFailed), "dev");
        match failed {
            Health::Failed { help, .. } => assert!(help.contains("ssh-copy-id dev")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn status_text_shows_the_state() {
        assert_eq!(Health::Connected.text("SSH: dev"), "SSH: dev \u{25CF}");
        assert!(
            Health::Reconnecting {
                attempt: 3,
                reason: String::new()
            }
            .text("SSH: dev")
            .contains("reconnecting (3)")
        );
    }

    #[test]
    fn mirrors_have_stable_distinct_folders() {
        let t = Transport::Ssh(super::super::transport::SshTarget::new("dev"));
        let a = mirror_dir(&t, "/srv/proj");
        assert_eq!(a, mirror_dir(&t, "/srv/proj"));
        assert_ne!(a, mirror_dir(&t, "/srv/other/proj"));
        assert!(a.to_string_lossy().contains("ssh-dev"));
    }

    #[test]
    fn a_workspace_knows_its_files_and_starts_servers_in_its_folder() {
        let ws = Workspace::shared(
            "c",
            Transport::Wsl("Arch".into()),
            "/home/me/proj",
            Path::new("/mnt/x/proj"),
        );
        assert!(ws.contains(Path::new("/mnt/x/proj/src/lib.rs")));
        assert!(!ws.contains(Path::new("/mnt/x/other/src/lib.rs")));
        assert_eq!(
            ws.remote_path(Path::new("/mnt/x/proj/src/lib.rs"))
                .as_deref(),
            Some("/home/me/proj/src/lib.rs")
        );
        let (_, args) = ws.server_command("rust", None).unwrap();
        assert!(args.last().unwrap().contains("rust-analyzer"));
        assert!(ws.server_command("python", None).is_none());
        assert!(ws.cargo_target_dir("proj").is_some());
    }

    #[test]
    fn two_monitors_never_share_a_mirror() {
        // REMOTE-15
        let mirror = std::env::temp_dir().join(format!("rs-guard-{}", std::process::id()));
        let stop = AtomicBool::new(false);
        let first = MirrorGuard::acquire(&mirror, &stop).unwrap().unwrap();
        let m2 = mirror.clone();
        let waiter = std::thread::spawn(move || {
            let stop = AtomicBool::new(false);
            let started = Instant::now();
            let g = MirrorGuard::acquire(&m2, &stop).unwrap().unwrap();
            drop(g);
            started.elapsed()
        });
        std::thread::sleep(Duration::from_millis(300));
        drop(first);
        let waited = waiter.join().unwrap();
        assert!(waited >= Duration::from_millis(250), "{waited:?}");
        // A stopped monitor gives up without waiting.
        let held = MirrorGuard::acquire(&mirror, &stop).unwrap().unwrap();
        stop.store(true, Ordering::Release);
        assert!(MirrorGuard::acquire(&mirror, &stop).unwrap().is_none());
        drop(held);
    }

    #[test]
    fn a_sync_problem_does_not_end_the_session() {
        // REMOTE-02: after a good round an ordinary failure is a warning ...
        let (r, p) = absorb_sync_problem(true, Err(Failure::Other("tar: x: Cannot open".into())));
        assert!(r.is_ok());
        assert_eq!(p.as_deref(), Some("tar: x: Cannot open"));
        // ... but not in the very first round, and not a failure of the login.
        let (r, p) = absorb_sync_problem(false, Err(Failure::Other("x".into())));
        assert!(r.is_err() && p.is_none());
        let (r, _) = absorb_sync_problem(true, Err(Failure::AuthFailed));
        assert_eq!(r, Err(Failure::AuthFailed));
    }

    #[cfg(unix)]
    #[test]
    fn resolving_a_conflict_keeps_the_chosen_side() {
        // REMOTE-08
        for keep_local in [true, false] {
            let dir = std::env::temp_dir()
                .join(format!("rs-resolve-{}-{keep_local}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let remote = dir.join("remote");
            std::fs::create_dir_all(&remote).unwrap();
            std::fs::write(remote.join("a.txt"), "base\n").unwrap();
            let ws = Arc::new(Workspace {
                name: "t".into(),
                transport: Transport::Local,
                remote_root: remote.to_string_lossy().into_owned(),
                local_root: dir.join("mirror"),
                mode: Mode::Mirror,
            });
            let h = SyncHandle::new(ws.clone());
            assert!(h.sync_now().unwrap().conflicts.is_empty());
            std::fs::write(ws.local_root.join("a.txt"), "mine, longer\n").unwrap();
            std::fs::write(remote.join("a.txt"), "theirs\n").unwrap();
            assert_eq!(h.sync_now().unwrap().conflicts, ["a.txt"]);
            h.resolve("a.txt", keep_local).unwrap();
            let (mine, theirs) = (
                std::fs::read_to_string(ws.local_root.join("a.txt")).unwrap(),
                std::fs::read_to_string(remote.join("a.txt")).unwrap(),
            );
            let want = if keep_local {
                "mine, longer\n"
            } else {
                "theirs\n"
            };
            assert_eq!((mine.as_str(), theirs.as_str()), (want, want));
            assert!(h.sync_now().unwrap().conflicts.is_empty());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The monitor against a real shell: a remote file shows up in the
    /// mirror, and the health says connected.
    #[cfg(unix)]
    #[test]
    fn the_monitor_mirrors_and_reports() {
        let dir = std::env::temp_dir().join(format!("rs-monitor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let remote = dir.join("remote");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::write(remote.join("hello.txt"), "hi").unwrap();
        let ws = Arc::new(Workspace {
            name: "t".into(),
            transport: Transport::Local,
            remote_root: remote.to_string_lossy().into_owned(),
            local_root: dir.join("mirror"),
            mode: Mode::Mirror,
        });
        let m = Monitor::start(ws.clone(), Duration::from_millis(50));
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline
            && !(ws.local_root.join("hello.txt").is_file() && m.health().is_connected())
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            std::fs::read_to_string(ws.local_root.join("hello.txt")).unwrap(),
            "hi"
        );
        assert!(m.health().is_connected());
        // A local edit goes back without anyone asking.
        std::fs::write(ws.local_root.join("hello.txt"), "edited locally").unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline
            && std::fs::read_to_string(remote.join("hello.txt")).unwrap() != "edited locally"
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            std::fs::read_to_string(remote.join("hello.txt")).unwrap(),
            "edited locally"
        );
        let probe = m.shared.lock().unwrap().probe.clone();
        assert!(
            probe.is_some_and(|p| !p.os.is_empty()),
            "the probe names the remote os"
        );
        drop(m);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
