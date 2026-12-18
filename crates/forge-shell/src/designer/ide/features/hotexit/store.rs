//! The recovery store of hot exit: the pure, UI-free part.
//!
//! A backup is one file per dirty buffer, `<state>/recovery/<project>/<instance>.<buffer>.bak`:
//!
//! ```text
//! FFRECOVERY 1
//! owner=<instance id>
//! path=<escaped path>            (or untitled=<name>)
//! caret=<line>:<col>
//! anchor=<line>:<col>
//! encoding=<label>
//! bom=0|1
//! eol=LF|CRLF|CR
//! disk_mtime=<unix millis>       (absent: the file did not exist)
//! disk_hash=<fnv64 hex>
//! saved_at=<unix seconds>
//! len=<bytes of text>
//! hash=<fnv64 hex of the text>
//!
//! <text>
//! ```
//!
//! Files are written through a temporary file and renamed, so a crash never leaves half a
//! backup; a file whose length or hash does not match is reported as corrupted (never
//! restored, never logged with content).  Each running IDE owns a lock file
//! (`<state>/recovery/instances/<instance>.lock`); backups of an owner that is gone are the
//! ones offered for restoring.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A buffer bigger than this is not backed up.
pub const MAX_BYTES: usize = 5 << 20;
/// Backups kept per project.
pub const MAX_FILES: usize = 200;

const MAGIC: &str = "FFRECOVERY 1";
/// The error of [`decode`] for a file written by a newer version.
pub const NEWER_FORMAT: &str = "newer format";
/// Damaged files kept in `<base>/damaged/`.
const MAX_DAMAGED: usize = 20;

/// What the recovery file keeps of one dirty buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub owner: String,
    /// The file's path; `None` for an untitled buffer.
    pub path: Option<PathBuf>,
    /// The name of an untitled buffer.
    pub untitled: Option<String>,
    pub caret: (usize, usize),
    pub anchor: (usize, usize),
    pub encoding: String,
    pub bom: bool,
    pub eol: String,
    /// The file on disk when the text was last in sync with it (unix millis).
    pub disk_mtime: Option<u64>,
    pub disk_hash: Option<u64>,
    pub saved_at: u64,
    /// The buffer's text (line ends as `\n`).
    pub text: String,
}

impl Backup {
    /// The buffer's identity (stable across saves of this buffer).
    pub fn id(&self) -> String {
        match (&self.path, &self.untitled) {
            (Some(p), _) => buffer_id(p),
            (None, Some(u)) => untitled_id(u),
            _ => "x".into(),
        }
    }

    /// What the user sees in the list.
    pub fn title(&self) -> String {
        match (&self.path, &self.untitled) {
            (Some(p), _) => p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().to_string(),
            ),
            (None, Some(u)) => u.clone(),
            _ => "(unknown)".into(),
        }
    }
}

pub fn buffer_id(path: &Path) -> String {
    format!("{:016x}", fnv64(path.to_string_lossy().as_bytes()))
}

pub fn untitled_id(name: &str) -> String {
    format!("u{:016x}", fnv64(name.as_bytes()))
}

pub fn fnv64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn unix_millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn now_secs() -> u64 {
    unix_millis(SystemTime::now()) / 1000
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

pub fn encode(b: &Backup) -> Vec<u8> {
    let mut h = String::new();
    h.push_str(MAGIC);
    h.push('\n');
    h.push_str(&format!("owner={}\n", escape(&b.owner)));
    if let Some(p) = &b.path {
        h.push_str(&format!("path={}\n", escape(&p.to_string_lossy())));
    }
    if let Some(u) = &b.untitled {
        h.push_str(&format!("untitled={}\n", escape(u)));
    }
    h.push_str(&format!("caret={}:{}\n", b.caret.0, b.caret.1));
    h.push_str(&format!("anchor={}:{}\n", b.anchor.0, b.anchor.1));
    h.push_str(&format!("encoding={}\n", escape(&b.encoding)));
    h.push_str(&format!("bom={}\n", u8::from(b.bom)));
    h.push_str(&format!("eol={}\n", b.eol));
    if let Some(m) = b.disk_mtime {
        h.push_str(&format!("disk_mtime={m}\n"));
    }
    if let Some(m) = b.disk_hash {
        h.push_str(&format!("disk_hash={m:016x}\n"));
    }
    h.push_str(&format!("saved_at={}\n", b.saved_at));
    h.push_str(&format!("len={}\n", b.text.len()));
    h.push_str(&format!("hash={:016x}\n\n", fnv64(b.text.as_bytes())));
    let mut out = h.into_bytes();
    out.extend_from_slice(b.text.as_bytes());
    out
}

fn pair(v: &str) -> Option<(usize, usize)> {
    let (a, b) = v.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// Reads a backup; the error says what is wrong (never the text).
pub fn decode(bytes: &[u8]) -> Result<Backup, String> {
    let split = bytes
        .windows(2)
        .position(|w| w == b"\n\n")
        .ok_or("no header")?;
    let head = std::str::from_utf8(&bytes[..split]).map_err(|_| "header is not text")?;
    let body = &bytes[split + 2..];
    let mut lines = head.lines();
    match lines.next() {
        Some(MAGIC) => {}
        // TRUST-16: a file of a newer Final Forge is not damaged; it is left alone.
        Some(first) if first.starts_with("FFRECOVERY ") => return Err(NEWER_FORMAT.into()),
        _ => return Err("not a recovery file".into()),
    }
    let mut b = Backup {
        owner: String::new(),
        path: None,
        untitled: None,
        caret: (0, 0),
        anchor: (0, 0),
        encoding: "UTF-8".into(),
        bom: false,
        eol: "LF".into(),
        disk_mtime: None,
        disk_hash: None,
        saved_at: 0,
        text: String::new(),
    };
    let (mut len, mut hash) = (None, None);
    for l in lines {
        let Some((k, v)) = l.split_once('=') else {
            return Err("bad header line".into());
        };
        match k {
            "owner" => b.owner = unescape(v),
            "path" => b.path = Some(PathBuf::from(unescape(v))),
            "untitled" => b.untitled = Some(unescape(v)),
            "caret" => b.caret = pair(v).ok_or("bad caret")?,
            "anchor" => b.anchor = pair(v).ok_or("bad anchor")?,
            "encoding" => b.encoding = unescape(v),
            "bom" => b.bom = v == "1",
            "eol" => b.eol = v.to_string(),
            "disk_mtime" => b.disk_mtime = v.parse().ok(),
            "disk_hash" => b.disk_hash = u64::from_str_radix(v, 16).ok(),
            "saved_at" => b.saved_at = v.parse().unwrap_or(0),
            "len" => len = v.parse::<usize>().ok(),
            "hash" => hash = u64::from_str_radix(v, 16).ok(),
            _ => {}
        }
    }
    if b.path.is_none() && b.untitled.is_none() {
        return Err("names no buffer".into());
    }
    if len != Some(body.len()) {
        return Err("truncated".into());
    }
    if hash != Some(fnv64(body)) {
        return Err("checksum does not match".into());
    }
    b.text = String::from_utf8(body.to_vec()).map_err(|_| "text is not UTF-8")?;
    Ok(b)
}

/// The hash of a file's bytes on disk (to tell a changed file from a touched one).
pub fn disk_hash(path: &Path) -> Option<u64> {
    std::fs::read(path).ok().map(|b| fnv64(&b))
}

/// The state of `path` on disk now: modification time (unix millis) and hash.
pub fn disk_state(path: &Path) -> (Option<u64>, Option<u64>) {
    let m = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .map(unix_millis);
    (m, m.and_then(|_| disk_hash(path)))
}

/// Whether the file on disk differs from what the backup saw.
pub fn changed_on_disk(b: &Backup) -> bool {
    let Some(p) = &b.path else { return false };
    match (b.disk_hash, disk_state(p).1) {
        (Some(was), Some(now)) => was != now,
        (None, None) => false,
        // The file appeared, or went.
        _ => true,
    }
}

/// Writes `data` to `path` through a temporary file and a rename (XCUT-04).
pub use ccl::fsutil::write_atomic as atomic_write;

/// A project's folder in the recovery store.
#[derive(Clone, Debug)]
pub struct Store {
    /// `<state>/recovery`.
    pub base: PathBuf,
    /// `<base>/<project>`.
    pub dir: PathBuf,
}

/// One entry found while listing.
#[derive(Debug)]
pub enum Found {
    Backup(PathBuf, Backup),
    /// A file that could not be read (the reason has no text of the buffer in it).
    Corrupt(PathBuf, String),
}

impl Store {
    /// The store of the project in `root` (`None`: no project open).
    pub fn new(state: &Path, root: Option<&Path>) -> Store {
        let base = state.join("recovery");
        let key = match root {
            Some(r) => {
                let norm = r
                    .to_string_lossy()
                    .replace('\\', "/")
                    .trim_end_matches('/')
                    .to_lowercase();
                let name: String = r
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .take(24)
                    .collect();
                format!("{name}-{:08x}", fnv64(norm.as_bytes()) as u32)
            }
            None => "no-project".to_string(),
        };
        Store {
            dir: base.join(key),
            base,
        }
    }

    pub fn file_of(&self, owner: &str, id: &str) -> PathBuf {
        self.dir.join(format!("{owner}.{id}.bak"))
    }

    pub fn write(&self, b: &Backup) -> std::io::Result<()> {
        atomic_write(self.file_of(&b.owner, &b.id()), encode(b))
    }

    pub fn remove(&self, owner: &str, id: &str) {
        let _ = std::fs::remove_file(self.file_of(owner, id));
    }

    /// Everything in the project's folder: the backups and the files that could not be read.
    pub fn list(&self) -> Vec<Found> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "bak") {
                continue;
            }
            match std::fs::read(&p) {
                Ok(bytes) => match decode(&bytes) {
                    Ok(b) => out.push(Found::Backup(p, b)),
                    Err(why) => out.push(Found::Corrupt(p, why)),
                },
                Err(e) => out.push(Found::Corrupt(p, format!("unreadable ({})", e.kind()))),
            }
        }
        out.sort_by(|a, b| {
            let key = |f: &Found| match f {
                Found::Backup(p, b) => (b.saved_at, p.clone()),
                Found::Corrupt(p, _) => (0, p.clone()),
            };
            key(a).cmp(&key(b))
        });
        out
    }

    /// Removes the files of this folder written by `owner`.
    pub fn remove_owner(&self, owner: &str) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let prefix = format!("{owner}.");
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    // ---- instances ---------------------------------------------------------------------

    fn lock_of(&self, owner: &str) -> PathBuf {
        self.base.join("instances").join(format!("{owner}.lock"))
    }

    /// Makes (or refreshes) the lock file of a running IDE.
    pub fn touch_lock(&self, owner: &str) -> std::io::Result<()> {
        let mut text = format!("pid={}\nat={}\n", std::process::id(), now_secs());
        // TRUST-14/15: what tells this process from a later one with the same id.
        if let Some(boot) = boot_id() {
            text.push_str(&format!("boot={boot}\n"));
        }
        if let Some(start) = process_start(std::process::id()) {
            text.push_str(&format!("start={start}\n"));
        }
        atomic_write(self.lock_of(owner), text.as_bytes())
    }

    pub fn remove_lock(&self, owner: &str) {
        let _ = std::fs::remove_file(self.lock_of(owner));
    }

    /// Whether the IDE `owner` is still running: in this process, the registry says; in
    /// another, that process exists and is the one that wrote the lock (same boot, same
    /// start time) where the system can tell, else its lock was refreshed lately.
    pub fn owner_alive(&self, owner: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(self.lock_of(owner)) else {
            return false;
        };
        lock_alive(&text, owner)
    }

    /// TRUST-16: moves a recovery file that cannot be decoded into `<base>/damaged/` (keeps
    /// the newest 20 there); the folder is returned.
    pub fn quarantine(&self, file: &Path) -> std::io::Result<PathBuf> {
        let dir = self.base.join("damaged");
        std::fs::create_dir_all(&dir)?;
        let name = file.file_name().map_or_else(
            || "damaged.bak".to_string(),
            |n| n.to_string_lossy().to_string(),
        );
        let stem = self
            .dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        std::fs::rename(file, dir.join(format!("{stem}.{name}"))).or_else(|_| {
            std::fs::copy(file, dir.join(format!("{stem}.{name}")))
                .and_then(|_| std::fs::remove_file(file))
        })?;
        let mut files: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(&dir)?
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        files.sort();
        let extra = files.len().saturating_sub(MAX_DAMAGED);
        for (_, p) in files.into_iter().take(extra) {
            let _ = std::fs::remove_file(p);
        }
        Ok(dir)
    }

    /// TRUST-13: removes the files of `owner` in every project folder (and, with `lock`, its
    /// lock file).
    pub fn remove_owner_everywhere(&self, owner: &str, lock: bool) {
        let prefix = format!("{owner}.");
        if let Ok(rd) = std::fs::read_dir(&self.base) {
            for d in rd.flatten() {
                if !d.path().is_dir() || d.file_name() == "instances" || d.file_name() == "damaged"
                {
                    continue;
                }
                if let Ok(files) = std::fs::read_dir(d.path()) {
                    for e in files.flatten() {
                        if e.file_name().to_string_lossy().starts_with(&prefix) {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
            }
        }
        if lock {
            self.remove_lock(owner);
        }
    }

    /// Removes the lock files of owners that are gone and have no backups left anywhere.
    pub fn sweep_locks(&self) {
        let Ok(rd) = std::fs::read_dir(self.base.join("instances")) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(owner) = name.strip_suffix(".lock") else {
                continue;
            };
            if self.owner_alive(owner) || self.owns_any_backup(owner) {
                continue;
            }
            let _ = std::fs::remove_file(e.path());
        }
    }

    fn owns_any_backup(&self, owner: &str) -> bool {
        let prefix = format!("{owner}.");
        std::fs::read_dir(&self.base).is_ok_and(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir() && e.file_name() != "instances")
                .any(|d| {
                    std::fs::read_dir(d.path()).is_ok_and(|f| {
                        f.flatten()
                            .any(|e| e.file_name().to_string_lossy().starts_with(&prefix))
                    })
                })
        })
    }
}

/// The decision of [`Store::owner_alive`] for the text of a lock file.
fn lock_alive(text: &str, owner: &str) -> bool {
    let line = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k).and_then(|v| v.strip_prefix('=')))
            .map(str::trim)
    };
    let num = |k: &str| line(k).and_then(|v| v.parse::<u64>().ok());
    let (Some(pid), at) = (num("pid"), num("at").unwrap_or(0)) else {
        return false;
    };
    if pid == u64::from(std::process::id()) {
        return live_here().lock().is_ok_and(|s| s.contains(owner));
    }
    let Ok(pid32) = u32::try_from(pid) else {
        return false;
    };
    if Path::new("/proc/self").exists() {
        // Another boot (a crash, a power cut) or another process with the same id: gone.
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return false;
        }
        if let (Some(was), Some(now)) = (line("boot"), boot_id())
            && was != now
        {
            return false;
        }
        if let (Some(was), Some(now)) = (line("start"), process_start(pid32))
            && was != now
        {
            return false;
        }
        return true;
    }
    #[cfg(windows)]
    {
        if let Some(running) = win::running(pid32, line("start")) {
            return running;
        }
    }
    now_secs().saturating_sub(at) < 30
}

/// The boot id of this machine (Linux); `None` elsewhere.
fn boot_id() -> Option<String> {
    let s = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// When process `pid` started, as text that is equal only for the same process: field 22 of
/// `/proc/<pid>/stat` (parsed after the last `)`; the name may hold spaces and parentheses),
/// or the creation time on Windows.
fn process_start(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        return win::start_time(pid).map(|t| t.to_string());
    }
    #[cfg(not(windows))]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        start_field(&stat).map(str::to_string)
    }
}

/// Field 22 (`starttime`) of the text of a `/proc/<pid>/stat`.
#[cfg(not(windows))]
fn start_field(stat: &str) -> Option<&str> {
    let after = &stat[stat.rfind(')')? + 1..];
    // After the name: field 3 is the state, so field 22 is the 20th word.
    after.split_whitespace().nth(19)
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(h: *mut c_void, code: *mut u32) -> i32;
        fn GetProcessTimes(
            h: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(h: *mut c_void) -> i32;
    }

    const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;

    /// The creation time of the process (100 ns steps since 1601); `None` when it cannot be
    /// asked.
    pub fn start_time(pid: u32) -> Option<u64> {
        // SAFETY: plain system calls on a handle opened and closed here.
        unsafe {
            let h = OpenProcess(QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut c = FileTime::default();
            let (mut e, mut k, mut u) = (c, c, c);
            let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0;
            CloseHandle(h);
            ok.then(|| (u64::from(c.high) << 32) | u64::from(c.low))
        }
    }

    /// Whether the process is running (and is the one that started at `start`, when given);
    /// `None` when the system cannot say (access denied and the like).
    pub fn running(pid: u32, start: Option<&str>) -> Option<bool> {
        // SAFETY: plain system calls on a handle opened and closed here.
        unsafe {
            let h = OpenProcess(QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                // No such process: gone. Any other failure: unknown.
                return if std::io::Error::last_os_error().raw_os_error() == Some(87) {
                    Some(false)
                } else {
                    None
                };
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            if !ok {
                return None;
            }
            if code != STILL_ACTIVE {
                return Some(false);
            }
        }
        match (start, start_time(pid)) {
            (Some(was), Some(now)) => Some(was == now.to_string()),
            _ => Some(true),
        }
    }
}

/// The IDE instances alive in this process (a crash simulated by dropping one removes it).
pub fn live_here() -> &'static Mutex<HashSet<String>> {
    static SET: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    SET.get_or_init(Default::default)
}

/// A new instance id: process id, a counter and the time.
pub fn new_instance_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .subsec_nanos();
    format!(
        "{}-{}-{:x}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        t
    )
}

/// `5 minutes ago`, `2 hours ago`: how old a backup is.
pub fn age_text(saved_at: u64, now: u64) -> String {
    let s = now.saturating_sub(saved_at);
    let (n, unit) = match s {
        0..=59 => return "just now".into(),
        60..=3599 => (s / 60, "minute"),
        3600..=86399 => (s / 3600, "hour"),
        _ => (s / 86400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(owner: &str, path: &str, text: &str) -> Backup {
        Backup {
            owner: owner.into(),
            path: Some(PathBuf::from(path)),
            untitled: None,
            caret: (3, 4),
            anchor: (1, 2),
            encoding: "Windows 1252".into(),
            bom: true,
            eol: "CRLF".into(),
            disk_mtime: Some(1234),
            disk_hash: Some(99),
            saved_at: 77,
            text: text.into(),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff_hotexit_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_backup_round_trips_with_awkward_text_and_paths() {
        let b = sample(
            "1-0-a",
            "C:\\work\\a b\nc.rs",
            "fn main() {}\n\n\n\u{e9}\u{1f600}\r\nend",
        );
        assert_eq!(decode(&encode(&b)).unwrap(), b);
        let u = Backup {
            path: None,
            untitled: Some("Untitled-1".into()),
            ..sample("o", "x", "")
        };
        assert_eq!(decode(&encode(&u)).unwrap(), u);
        assert_eq!(u.title(), "Untitled-1");
    }

    #[test]
    fn corrupted_backups_are_refused_without_showing_the_text() {
        let b = sample("o", "/p/a.rs", "secret = hunter2\n");
        let mut bytes = encode(&b);
        let n = bytes.len();
        bytes[n - 3] ^= 0x20;
        let e = decode(&bytes).unwrap_err();
        assert!(!e.contains("hunter2"), "{e}");
        assert_eq!(decode(&encode(&b)[..n - 4]).unwrap_err(), "truncated");
        assert!(decode(b"garbage").is_err());
        assert!(decode(b"FFRECOVERY 1\nowner=x\n\nbody").is_err());
    }

    #[test]
    fn writes_are_atomic_and_listing_reports_good_and_corrupt_files() {
        let state = temp("list");
        let st = Store::new(&state, Some(Path::new("/p/proj")));
        st.write(&sample("o1", "/p/proj/a.rs", "one")).unwrap();
        st.write(&sample("o1", "/p/proj/b.rs", "two")).unwrap();
        std::fs::write(st.dir.join("o9.zz.bak"), b"not a backup").unwrap();
        // The temporary file is gone after a write.
        assert!(
            std::fs::read_dir(&st.dir).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
        let found = st.list();
        assert_eq!(
            found
                .iter()
                .filter(|f| matches!(f, Found::Backup(..)))
                .count(),
            2
        );
        assert_eq!(
            found
                .iter()
                .filter(|f| matches!(f, Found::Corrupt(..)))
                .count(),
            1
        );
        // The same buffer written again replaces its file.
        st.write(&sample("o1", "/p/proj/a.rs", "three")).unwrap();
        assert_eq!(st.list().len(), 3);
        st.remove("o1", &buffer_id(Path::new("/p/proj/a.rs")));
        assert_eq!(st.list().len(), 2);
        st.remove_owner("o1");
        assert_eq!(st.list().len(), 1);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn projects_have_their_own_folders() {
        let s = Path::new("/state");
        let a = Store::new(s, Some(Path::new("/w/App")));
        let b = Store::new(s, Some(Path::new("/w/Other")));
        assert_ne!(a.dir, b.dir);
        assert_eq!(a.dir, Store::new(s, Some(Path::new("/w/App/"))).dir);
        assert!(Store::new(s, None).dir.ends_with("no-project"));
    }

    #[test]
    fn a_file_changed_on_disk_is_noticed_by_content_not_only_by_time() {
        let d = temp("disk");
        let f = d.join("a.txt");
        std::fs::write(&f, "one").unwrap();
        let (m, h) = disk_state(&f);
        let mut b = sample("o", &f.to_string_lossy(), "x");
        b.disk_mtime = m;
        b.disk_hash = h;
        assert!(!changed_on_disk(&b));
        // Touched with the same text: not changed.
        std::fs::write(&f, "one").unwrap();
        assert!(!changed_on_disk(&b));
        std::fs::write(&f, "two").unwrap();
        assert!(changed_on_disk(&b));
        std::fs::remove_file(&f).unwrap();
        assert!(changed_on_disk(&b));
        // A file that did not exist and still does not.
        b.disk_mtime = None;
        b.disk_hash = None;
        assert!(!changed_on_disk(&b));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn instance_liveness_follows_the_registry_in_this_process_and_the_lock_file() {
        let state = temp("live");
        let st = Store::new(&state, None);
        let id = new_instance_id();
        assert!(!st.owner_alive(&id), "no lock: gone");
        st.touch_lock(&id).unwrap();
        assert!(
            !st.owner_alive(&id),
            "a lock of this process not registered: gone"
        );
        live_here().lock().unwrap().insert(id.clone());
        assert!(st.owner_alive(&id));
        live_here().lock().unwrap().remove(&id);
        assert!(!st.owner_alive(&id));
        // Another process that does not exist.
        std::fs::write(
            st.base.join("instances").join("zz.lock"),
            "pid=999999999\nat=1\n",
        )
        .unwrap();
        assert!(!st.owner_alive("zz"));
        st.sweep_locks();
        assert!(!st.base.join("instances").join("zz.lock").exists());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn a_newer_format_is_not_called_damaged() {
        assert_eq!(
            decode(b"FFRECOVERY 2\nowner=x\n\nbody").unwrap_err(),
            NEWER_FORMAT
        );
        assert_ne!(decode(b"garbage\n\nx").unwrap_err(), NEWER_FORMAT);
    }

    #[test]
    fn a_damaged_file_is_moved_not_deleted_and_the_folder_stays_small() {
        let state = temp("quarantine");
        let st = Store::new(&state, Some(Path::new("/p/proj")));
        std::fs::create_dir_all(&st.dir).unwrap();
        for i in 0..25 {
            let f = st.dir.join(format!("o.{i}.bak"));
            std::fs::write(&f, b"junk").unwrap();
            let moved_to = st.quarantine(&f).unwrap();
            assert!(!f.exists());
            assert!(moved_to.is_dir());
        }
        assert_eq!(
            std::fs::read_dir(st.base.join("damaged")).unwrap().count(),
            MAX_DAMAGED
        );
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn exit_removes_the_backups_of_every_project_folder() {
        let state = temp("everywhere");
        let a = Store::new(&state, Some(Path::new("/p/a")));
        let b = Store::new(&state, Some(Path::new("/p/b")));
        a.write(&sample("me", "/p/a/x.rs", "1")).unwrap();
        b.write(&sample("me", "/p/b/y.rs", "2")).unwrap();
        b.write(&sample("other", "/p/b/z.rs", "3")).unwrap();
        a.touch_lock("me").unwrap();
        a.remove_owner_everywhere("me", true);
        assert!(a.list().is_empty());
        assert_eq!(b.list().len(), 1);
        assert!(!a.base.join("instances").join("me.lock").exists());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_lock_of_another_boot_is_dead() {
        let state = temp("boot");
        let st = Store::new(&state, None);
        std::fs::create_dir_all(st.base.join("instances")).unwrap();
        std::fs::write(
            st.base.join("instances").join("old.lock"),
            "pid=1\nat=1\nboot=not-this-boot\n",
        )
        .unwrap();
        assert!(!st.owner_alive("old"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_reused_pid_is_dead_and_the_real_one_is_alive() {
        let state = temp("reuse");
        let st = Store::new(&state, None);
        std::fs::create_dir_all(st.base.join("instances")).unwrap();
        let boot = boot_id().map(|b| format!("boot={b}\n")).unwrap_or_default();
        let lock = st.base.join("instances").join("p.lock");
        std::fs::write(&lock, format!("pid=1\nat=1\n{boot}start=0\n")).unwrap();
        assert!(!st.owner_alive("p"));
        let real = process_start(1).unwrap_or_else(|| "0".into());
        std::fs::write(&lock, format!("pid=1\nat=1\n{boot}start={real}\n")).unwrap();
        assert!(st.owner_alive("p"));
        // Older locks (no boot, no start) still read as before.
        std::fs::write(&lock, "pid=1\nat=1\n").unwrap();
        assert!(st.owner_alive("p"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_start_field_is_read_after_the_last_parenthesis() {
        let stat = "42 (a) b (c) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 12345 23";
        assert_eq!(start_field(stat), Some("12345"));
    }

    #[test]
    fn ages_read_naturally() {
        assert_eq!(age_text(100, 130), "just now");
        assert_eq!(age_text(0, 60), "1 minute ago");
        assert_eq!(age_text(0, 7300), "2 hours ago");
        assert_eq!(age_text(0, 86400 * 3), "3 days ago");
    }
}
