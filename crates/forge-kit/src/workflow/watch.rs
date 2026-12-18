//! Watching a project folder for changes other programs make (VS Code
//! saving a file, git switching branches): `ReadDirectoryChangesW` on
//! Windows, inotify on Linux, a modification-time scan elsewhere.
//!
//! Changes come in bursts (an editor may save to a temporary file and
//! rename it over the original), so a [`Debouncer`] gathers them until the
//! folder has been quiet for a moment and hands them over as one
//! [`Batch`].  Build output and tool folders ([`IGNORED_DIRS`]) are not
//! reported.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Folders whose changes are never reported: build output, version
/// control, packages and environments, the IDE's own files.
pub const IGNORED_DIRS: &[&str] = &[
    "target",
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".rust-studio",
    "zig-cache",
    ".zig-cache",
    "zig-out",
    "nimcache",
];

/// How long the folder must be quiet before a batch is handed over.
pub const QUIET: Duration = Duration::from_millis(80);

/// Distinct paths a burst keeps; more become a rescan.
pub const MAX_PENDING: usize = 20_000;

/// A batch is handed over at the latest this long after its first change,
/// even while changes keep coming.
pub const MAX_WAIT: Duration = Duration::from_millis(400);

/// What happened to a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Modified,
    Removed,
}

/// A change the operating system reported, or [`Event::Rescan`] when it
/// lost track (its buffer overflowed) and everything may have changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Path(PathBuf, Change),
    Rescan,
}

/// The changes of one burst, one per path, in the order first seen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub changes: Vec<(PathBuf, Change)>,
    /// Anything may have changed: re-read what is shown.
    pub rescan: bool,
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && !self.rescan
    }

    /// The change of `path`, if any.
    pub fn change_of(&self, path: &Path) -> Option<Change> {
        self.changes
            .iter()
            .find(|(p, _)| crate::workspace::same_path(p, path))
            .map(|(_, c)| *c)
    }

    /// Whether files or folders came or went (the Projects tree is
    /// re-read).
    pub fn adds_or_removes(&self) -> bool {
        self.rescan || self.changes.iter().any(|(_, c)| *c != Change::Modified)
    }
}

/// Whether `path` (under `root`) is in an ignored folder.
pub fn ignored(root: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        IGNORED_DIRS.iter().any(|d| name.eq_ignore_ascii_case(d))
    })
}

/// Gathers changes into batches: a path's changes in one burst merge into
/// one (removed then created again is a save through a temporary file:
/// modified; created then removed is a temporary file: nothing).
#[derive(Debug)]
pub struct Debouncer {
    pending: Vec<(PathBuf, Change, Change)>,
    /// Where each pending path is in `pending` (so a burst of thousands of paths is not a quadratic search).
    index: std::collections::HashMap<PathBuf, usize>,
    rescan: bool,
    first: Option<Instant>,
    last: Option<Instant>,
    quiet: Duration,
    max_wait: Duration,
}

impl Default for Debouncer {
    fn default() -> Self {
        Debouncer::new(QUIET, MAX_WAIT)
    }
}

impl Debouncer {
    pub fn new(quiet: Duration, max_wait: Duration) -> Debouncer {
        Debouncer {
            pending: Vec::new(),
            index: std::collections::HashMap::new(),
            rescan: false,
            first: None,
            last: None,
            quiet,
            max_wait,
        }
    }

    /// Takes in an event seen at `now`.
    pub fn push(&mut self, event: Event, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
        let (path, change) = match event {
            Event::Rescan => {
                self.rescan = true;
                return;
            }
            Event::Path(p, c) => (p, c),
        };
        // `.1` is the first change seen in this burst, `.2` the merged one.
        match self.index.get(&path).copied() {
            Some(at) => {
                let e = &mut self.pending[at];
                let merged = match (e.2, change) {
                    (Change::Created, Change::Removed) => Change::Removed,
                    (Change::Created, _) => Change::Created,
                    (Change::Removed, Change::Created | Change::Modified) => Change::Modified,
                    (_, c) => c,
                };
                // Created, removed and created again: still new.
                e.2 = if e.1 == Change::Created && merged == Change::Modified {
                    Change::Created
                } else {
                    merged
                };
            }
            None => {
                // A branch switch or a clean can touch tens of thousands of files: past
                // this many the burst is one "anything may have changed".
                if self.pending.len() >= MAX_PENDING {
                    self.pending.clear();
                    self.index.clear();
                    self.rescan = true;
                    return;
                }
                self.index.insert(path.clone(), self.pending.len());
                self.pending.push((path, change, change));
            }
        }
    }

    /// When the pending batch is due (`None`: nothing pending).
    pub fn due(&self) -> Option<Instant> {
        let (first, last) = (self.first?, self.last?);
        Some((last + self.quiet).min(first + self.max_wait))
    }

    /// The batch, when it is due at `now`.
    pub fn take(&mut self, now: Instant) -> Option<Batch> {
        if self.due()? > now {
            return None;
        }
        self.first = None;
        self.last = None;
        self.index.clear();
        let changes = std::mem::take(&mut self.pending)
            .into_iter()
            // Created and removed again within the burst: never there.
            .filter(|(_, first, merged)| !(*first == Change::Created && *merged == Change::Removed))
            .map(|(p, _, c)| (p, c))
            .collect();
        Some(Batch {
            changes,
            rescan: std::mem::take(&mut self.rescan),
        })
    }
}

/// The root's own `.gitignore` and `.git/info/exclude`: what the project tree and the search leave
/// out is not watched either (a `build/` or `dist/` folder rewritten by every build).
pub fn gitignore_of(root: &Path) -> ignore::gitignore::Gitignore {
    let mut b = ignore::gitignore::GitignoreBuilder::new(root);
    let _ = b.add(root.join(".gitignore"));
    let _ = b.add(root.join(".git").join("info").join("exclude"));
    b.build()
        .unwrap_or_else(|_| ignore::gitignore::Gitignore::empty())
}

/// Whether the `.gitignore` rules ([`gitignore_of`]) leave `path` out (false for a path outside `root`:
/// the matcher would panic on one).
pub fn gitignored(
    ignores: &ignore::gitignore::Gitignore,
    root: &Path,
    path: &Path,
    is_dir: bool,
) -> bool {
    !ignores.is_empty()
        && path
            .strip_prefix(root)
            .is_ok_and(|rel| !rel.as_os_str().is_empty())
        && ignores
            .matched_path_or_any_parents(path, is_dir)
            .is_ignore()
}

/// A folder being watched; dropping it stops the watching.
pub struct DirWatcher {
    stop: Arc<AtomicBool>,
    root: PathBuf,
    ignores: Arc<ignore::gitignore::Gitignore>,
    /// Some folders are not watched (the system's limit), or the watching ended by itself.
    gaps: Arc<AtomicBool>,
    /// Which mechanism reports the changes (`ReadDirectoryChangesW`,
    /// `inotify`, `polling`).
    pub mechanism: &'static str,
    /// What the mechanism covers.
    pub info: WatchInfo,
}

/// What a watch covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WatchInfo {
    /// Folders watched one by one (inotify; 0 where one watch covers the tree).
    pub dirs: usize,
    /// The system ran out of watches (`fs.inotify.max_user_watches`): folders past this point are
    /// not watched, and changes in them are only noticed through the open files' own checks.
    pub limit_reached: bool,
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl DirWatcher {
    /// Watches `root` and everything under it (but [`IGNORED_DIRS`]);
    /// `on_batch` gets each burst of changes on a worker thread.
    pub fn start(
        root: &Path,
        on_batch: impl Fn(Batch) + Send + 'static,
    ) -> std::io::Result<DirWatcher> {
        Self::start_with(root, Debouncer::default(), on_batch)
    }

    /// [`start`](Self::start) with a debouncer of one's own (tests).
    pub fn start_with(
        root: &Path,
        mut debouncer: Debouncer,
        on_batch: impl Fn(Batch) + Send + 'static,
    ) -> std::io::Result<DirWatcher> {
        let root = root.to_path_buf();
        if !root.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{} is not a folder", root.display()),
            ));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Event>();
        let ignores = Arc::new(gitignore_of(&root));
        let gaps = Arc::new(AtomicBool::new(false));
        let (mechanism, info) = backend::start(&root, &ignores, tx, stop.clone(), gaps.clone())?;
        let (watched, rules) = (root.clone(), ignores.clone());
        // The debouncing thread: ends when the watching thread does.
        let stop2 = stop.clone();
        std::thread::Builder::new()
            .name("final-forge-watch-batches".into())
            .spawn(move || {
                loop {
                    let timeout = debouncer.due().map_or(Duration::from_millis(500), |d| {
                        d.saturating_duration_since(Instant::now())
                    });
                    match rx.recv_timeout(timeout) {
                        Ok(Event::Path(p, c)) => {
                            if reported(&root, &ignores, &p) {
                                debouncer.push(Event::Path(p, c), Instant::now());
                            }
                        }
                        Ok(Event::Rescan) => debouncer.push(Event::Rescan, Instant::now()),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    if stop2.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Some(b) = debouncer.take(Instant::now())
                        && !b.is_empty()
                    {
                        on_batch(b);
                    }
                }
            })?;
        Ok(DirWatcher {
            stop,
            root: watched,
            ignores: rules,
            gaps,
            mechanism,
            info,
        })
    }

    /// Whether a change of the file `path` is sure to be reported: it is under the folder, not left out, and
    /// every folder is watched.
    pub fn covers(&self, path: &Path) -> bool {
        !self.gaps.load(Ordering::Relaxed)
            && path.starts_with(&self.root)
            && reported(&self.root, &self.ignores, path)
    }
}

/// Whether changes of the file `path` of the watched folder `root` are handed on.
fn reported(root: &Path, ignores: &ignore::gitignore::Gitignore, path: &Path) -> bool {
    !ignored(root, path) && !gitignored(ignores, root, path, false)
}

// ---- the mechanisms ----------------------------------------------------------------

#[cfg(windows)]
mod backend {
    //! `ReadDirectoryChangesW` on the folder, overlapped, so the thread can
    //! be told to stop.
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    type Handle = *mut c_void;

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        event: Handle,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *mut c_void,
            disposition: u32,
            flags: u32,
            template: Handle,
        ) -> Handle;
        fn ReadDirectoryChangesW(
            dir: Handle,
            buffer: *mut c_void,
            length: u32,
            subtree: i32,
            filter: u32,
            returned: *mut u32,
            overlapped: *mut Overlapped,
            routine: *mut c_void,
        ) -> i32;
        fn CreateEventW(
            security: *mut c_void,
            manual_reset: i32,
            initial: i32,
            name: *const u16,
        ) -> Handle;
        fn ResetEvent(event: Handle) -> i32;
        fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
        fn GetOverlappedResult(
            file: Handle,
            overlapped: *mut Overlapped,
            transferred: *mut u32,
            wait: i32,
        ) -> i32;
        fn CancelIoEx(file: Handle, overlapped: *mut Overlapped) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    const FILE_LIST_DIRECTORY: u32 = 0x0001;
    const SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    /// File and folder names, size, last write, creation.
    const FILTER: u32 = 0x1 | 0x2 | 0x8 | 0x10 | 0x40;
    const WAIT_OBJECT_0: u32 = 0;

    struct Owned(Handle);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }
    // The handles are used by the watching thread alone.
    unsafe impl Send for Owned {}

    pub fn start(
        root: &Path,
        _ignores: &ignore::gitignore::Gitignore,
        tx: mpsc::Sender<Event>,
        stop: Arc<AtomicBool>,
        gaps: Arc<AtomicBool>,
    ) -> std::io::Result<(&'static str, WatchInfo)> {
        let wide: Vec<u16> = root
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dir = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                SHARE_ALL,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if dir.is_null() || dir as isize == -1 {
            return Err(std::io::Error::last_os_error());
        }
        let dir = Owned(dir);
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let event = Owned(event);
        let root = root.to_path_buf();
        // Changes are recorded from the first call on: `start` returns
        // once it was made.
        let (armed, is_armed) = mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("final-forge-watch".into())
            .spawn(move || {
                let (dir, event) = (dir, event);
                // DWORD-aligned, as the call requires; 64 KB is the most a
                // network share takes.
                let mut buffer = vec![0u32; 16 * 1024];
                loop {
                    let mut ov = Overlapped {
                        internal: 0,
                        internal_high: 0,
                        offset: 0,
                        offset_high: 0,
                        event: event.0,
                    };
                    unsafe { ResetEvent(event.0) };
                    let ok = unsafe {
                        ReadDirectoryChangesW(
                            dir.0,
                            buffer.as_mut_ptr().cast(),
                            (buffer.len() * 4) as u32,
                            1,
                            FILTER,
                            std::ptr::null_mut(),
                            &mut ov,
                            std::ptr::null_mut(),
                        )
                    };
                    if ok == 0 {
                        gaps.store(true, Ordering::Relaxed);
                    }
                    let _ = armed.try_send(());
                    if ok == 0 {
                        return;
                    }
                    // Waits in short steps to notice the stop.
                    loop {
                        if stop.load(Ordering::SeqCst) {
                            let mut n = 0;
                            unsafe {
                                CancelIoEx(dir.0, &mut ov);
                                GetOverlappedResult(dir.0, &mut ov, &mut n, 1);
                            }
                            return;
                        }
                        if unsafe { WaitForSingleObject(event.0, 200) } == WAIT_OBJECT_0 {
                            break;
                        }
                    }
                    let mut n = 0u32;
                    if unsafe { GetOverlappedResult(dir.0, &mut ov, &mut n, 0) } == 0 {
                        // The folder went away (or the call failed): stop.
                        gaps.store(true, Ordering::Relaxed);
                        let _ = tx.send(Event::Rescan);
                        return;
                    }
                    if n == 0 {
                        // Too many changes for the buffer: they are lost.
                        if tx.send(Event::Rescan).is_err() {
                            return;
                        }
                        continue;
                    }
                    let bytes = unsafe {
                        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), n as usize)
                    };
                    for e in parse(&root, bytes) {
                        if tx.send(e).is_err() {
                            return;
                        }
                    }
                }
            })?;
        let _ = is_armed.recv_timeout(Duration::from_secs(2));
        Ok(("ReadDirectoryChangesW", WatchInfo::default()))
    }

    /// The `FILE_NOTIFY_INFORMATION` records of a buffer.
    fn parse(root: &Path, bytes: &[u8]) -> Vec<Event> {
        let u32_at = |at: usize| {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let mut out = Vec::new();
        let mut at = 0usize;
        loop {
            let (Some(next), Some(action), Some(len)) =
                (u32_at(at), u32_at(at + 4), u32_at(at + 8))
            else {
                break;
            };
            let name_at = at + 12;
            let Some(name) = bytes.get(name_at..name_at + len as usize) else {
                break;
            };
            let wide: Vec<u16> = name
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let path = root.join(String::from_utf16_lossy(&wide));
            let change = match action {
                1 | 5 => Some(Change::Created),
                2 | 4 => Some(Change::Removed),
                3 => Some(Change::Modified),
                _ => None,
            };
            if let Some(c) = change {
                out.push(Event::Path(path, c));
            }
            if next == 0 {
                break;
            }
            at += next as usize;
        }
        out
    }
}

#[cfg(target_os = "linux")]
mod backend {
    //! inotify, one watch per folder (it does not recurse); folders made
    //! later are added as they come.
    use super::*;
    use std::collections::HashMap;
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn inotify_init1(flags: c_int) -> c_int;
        fn inotify_add_watch(fd: c_int, path: *const c_char, mask: u32) -> c_int;
        fn inotify_rm_watch(fd: c_int, wd: c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn close(fd: c_int) -> c_int;
        fn poll(fds: *mut PollFd, nfds: std::ffi::c_ulong, timeout: c_int) -> c_int;
    }

    const IN_NONBLOCK: c_int = 0o4000;
    const IN_CLOEXEC: c_int = 0o2000000;
    const IN_MODIFY: u32 = 0x2;
    const IN_CLOSE_WRITE: u32 = 0x8;
    const IN_MOVED_FROM: u32 = 0x40;
    const IN_MOVED_TO: u32 = 0x80;
    const IN_CREATE: u32 = 0x100;
    const IN_DELETE: u32 = 0x200;
    const IN_Q_OVERFLOW: u32 = 0x4000;
    const IN_IGNORED: u32 = 0x8000;
    const IN_ISDIR: u32 = 0x4000_0000;
    const MASK: u32 =
        IN_MODIFY | IN_CLOSE_WRITE | IN_MOVED_FROM | IN_MOVED_TO | IN_CREATE | IN_DELETE;
    const POLLIN: i16 = 1;

    /// The folders watched and whether the system's limit was hit.
    #[derive(Default)]
    struct Counts {
        dirs: usize,
        limit_reached: bool,
    }

    /// `ENOSPC`: no watches left.
    const ENOSPC: i32 = 28;

    fn add_tree(
        fd: c_int,
        root: &Path,
        dir: &Path,
        wds: &mut HashMap<c_int, PathBuf>,
        ignores: &ignore::gitignore::Gitignore,
        counts: &mut Counts,
    ) {
        if counts.limit_reached
            || ignored(root, dir)
            || (dir != root && gitignored(ignores, root, dir, true))
        {
            return;
        }
        let Ok(c) = CString::new(dir.as_os_str().as_bytes()) else {
            return;
        };
        let wd = unsafe { inotify_add_watch(fd, c.as_ptr(), MASK) };
        if wd >= 0 {
            wds.insert(wd, dir.to_path_buf());
            counts.dirs += 1;
        } else if std::io::Error::last_os_error().raw_os_error() == Some(ENOSPC) {
            counts.limit_reached = true;
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    add_tree(fd, root, &e.path(), wds, ignores, counts);
                }
            }
        }
    }

    pub fn start(
        root: &Path,
        ignores: &ignore::gitignore::Gitignore,
        tx: mpsc::Sender<Event>,
        stop: Arc<AtomicBool>,
        gaps: Arc<AtomicBool>,
    ) -> std::io::Result<(&'static str, WatchInfo)> {
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let root = root.to_path_buf();
        let mut wds = HashMap::new();
        let mut counts = Counts::default();
        add_tree(fd, &root, &root, &mut wds, ignores, &mut counts);
        gaps.store(counts.limit_reached, Ordering::Relaxed);
        let info = WatchInfo {
            dirs: counts.dirs,
            limit_reached: counts.limit_reached,
        };
        let ignores = ignores.clone();
        std::thread::Builder::new()
            .name("final-forge-watch".into())
            .spawn(move || {
                let mut counts = counts;
                let mut buf = vec![0u8; 64 * 1024];
                'outer: while !stop.load(Ordering::SeqCst) {
                    let mut p = PollFd {
                        fd,
                        events: POLLIN,
                        revents: 0,
                    };
                    if unsafe { poll(&mut p, 1, 200) } <= 0 {
                        continue;
                    }
                    let n = unsafe { read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                    if n <= 0 {
                        continue;
                    }
                    let mut at = 0usize;
                    let n = n as usize;
                    while at + 16 <= n {
                        let field = |o: usize| {
                            u32::from_ne_bytes([
                                buf[at + o],
                                buf[at + o + 1],
                                buf[at + o + 2],
                                buf[at + o + 3],
                            ])
                        };
                        let (wd, mask, len) = (field(0) as c_int, field(4), field(12) as usize);
                        let name_bytes = &buf[at + 16..(at + 16 + len).min(n)];
                        let name_end = name_bytes
                            .iter()
                            .position(|b| *b == 0)
                            .unwrap_or(name_bytes.len());
                        let name =
                            std::ffi::OsStr::from_bytes(&name_bytes[..name_end]).to_os_string();
                        at += 16 + len;
                        if mask & IN_Q_OVERFLOW != 0 {
                            if tx.send(Event::Rescan).is_err() {
                                break 'outer;
                            }
                            continue;
                        }
                        // KIT-28: the kernel freed this watch (the folder was removed): forget it.
                        if mask & IN_IGNORED != 0 {
                            if wds.remove(&wd).is_some() {
                                counts.dirs = counts.dirs.saturating_sub(1);
                            }
                            continue;
                        }
                        let path = match wds.get(&wd) {
                            Some(dir) if name.is_empty() => dir.clone(),
                            Some(dir) => dir.join(name),
                            None => continue,
                        };
                        // KIT-28: a folder moved away: its watches (and those below it) are dropped;
                        // the folder is watched again under its new name by `IN_MOVED_TO`.
                        if mask & IN_MOVED_FROM != 0 && mask & IN_ISDIR != 0 {
                            let gone: Vec<c_int> = wds
                                .iter()
                                .filter(|(_, p)| p.starts_with(&path))
                                .map(|(w, _)| *w)
                                .collect();
                            for w in gone {
                                unsafe { inotify_rm_watch(fd, w) };
                                if wds.remove(&w).is_some() {
                                    counts.dirs = counts.dirs.saturating_sub(1);
                                }
                            }
                        }
                        let change = if mask & (IN_CREATE | IN_MOVED_TO) != 0 {
                            if mask & IN_ISDIR != 0 {
                                add_tree(fd, &root, &path, &mut wds, &ignores, &mut counts);
                                gaps.store(counts.limit_reached, Ordering::Relaxed);
                            }
                            Change::Created
                        } else if mask & (IN_DELETE | IN_MOVED_FROM) != 0 {
                            Change::Removed
                        } else {
                            Change::Modified
                        };
                        if tx.send(Event::Path(path, change)).is_err() {
                            break 'outer;
                        }
                    }
                }
                unsafe { close(fd) };
            })?;
        Ok(("inotify", info))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod backend {
    //! Elsewhere: the folder's files and modification times, compared
    //! every half second.
    use super::*;
    use std::collections::HashMap;
    use std::time::SystemTime;

    /// Folders are not looked into once this many files are known.
    const MAX_FILES: usize = 50_000;

    fn scan(root: &Path, dir: &Path, out: &mut HashMap<PathBuf, SystemTime>) {
        if ignored(root, dir) || out.len() > MAX_FILES {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => scan(root, &path, out),
                Ok(_) => {
                    if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                        out.insert(path, m);
                    }
                }
                Err(_) => {}
            }
        }
    }

    pub fn start(
        root: &Path,
        _ignores: &ignore::gitignore::Gitignore,
        tx: mpsc::Sender<Event>,
        stop: Arc<AtomicBool>,
        gaps: Arc<AtomicBool>,
    ) -> std::io::Result<(&'static str, WatchInfo)> {
        let root = root.to_path_buf();
        // The first look is taken before `start` returns.
        let mut before = HashMap::new();
        scan(&root, &root, &mut before);
        gaps.store(before.len() > MAX_FILES, Ordering::Relaxed);
        std::thread::Builder::new()
            .name("final-forge-watch".into())
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(500));
                    let mut now = HashMap::new();
                    scan(&root, &root, &mut now);
                    gaps.store(now.len() > MAX_FILES, Ordering::Relaxed);
                    let mut events = Vec::new();
                    for (p, t) in &now {
                        match before.get(p) {
                            None => events.push(Event::Path(p.clone(), Change::Created)),
                            Some(old) if old != t => {
                                events.push(Event::Path(p.clone(), Change::Modified))
                            }
                            _ => {}
                        }
                    }
                    events.extend(
                        before
                            .keys()
                            .filter(|p| !now.contains_key(*p))
                            .map(|p| Event::Path(p.clone(), Change::Removed)),
                    );
                    for e in events {
                        if tx.send(e).is_err() {
                            return;
                        }
                    }
                    before = now;
                }
            })?;
        Ok(("polling", WatchInfo::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_folders_are_skipped() {
        let root = Path::new("/p");
        assert!(ignored(root, Path::new("/p/target/debug/app")));
        assert!(ignored(root, Path::new("/p/.git/index")));
        assert!(ignored(root, Path::new("/p/web/node_modules/x/index.js")));
        assert!(!ignored(root, Path::new("/p/src/main.rs")));
        assert!(!ignored(root, Path::new("/p/src/targets.rs")));
    }

    #[test]
    fn a_burst_of_distinct_paths_is_merged_without_a_quadratic_search() {
        let mut d = Debouncer::new(Duration::from_millis(1), Duration::from_millis(5));
        let t0 = Instant::now();
        for i in 0..5000 {
            d.push(
                Event::Path(PathBuf::from(format!("/p/f{i}.rs")), Change::Created),
                t0,
            );
        }
        d.push(Event::Path(PathBuf::from("/p/f1.rs"), Change::Modified), t0);
        d.push(Event::Path(PathBuf::from("/p/f2.rs"), Change::Removed), t0);
        let b = d.take(t0 + Duration::from_secs(1)).unwrap();
        // f2 was created and removed again within the burst: never there.
        assert_eq!(b.changes.len(), 4999);
        assert_eq!(b.change_of(Path::new("/p/f1.rs")), Some(Change::Created));
        assert!(!b.rescan);
        // Past the limit the burst is a rescan.
        let mut d = Debouncer::default();
        for i in 0..MAX_PENDING + 10 {
            d.push(
                Event::Path(PathBuf::from(format!("/p/g{i}.rs")), Change::Modified),
                t0,
            );
        }
        let b = d.take(t0 + Duration::from_secs(1)).unwrap();
        assert!(b.rescan && b.changes.len() < MAX_PENDING);
    }

    #[test]
    fn gitignored_paths_are_not_watched() {
        let dir = std::env::temp_dir().join(format!("rs_watch_ignore_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("build")).unwrap();
        std::fs::write(dir.join(".gitignore"), "build/\n*.tmp\n").unwrap();
        let g = gitignore_of(&dir);
        assert!(gitignored(&g, &dir, &dir.join("build/out.o"), false));
        assert!(gitignored(&g, &dir, &dir.join("src/a.tmp"), false));
        assert!(!gitignored(&g, &dir, &dir.join("src/a.rs"), false));
        assert!(
            !gitignored(&g, &dir, Path::new("/elsewhere/build/x"), false),
            "outside the root: no opinion"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_watcher_covers_only_what_it_reports() {
        let dir = std::env::temp_dir().join(format!("rs_watch_covers_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("build")).unwrap();
        std::fs::write(dir.join(".gitignore"), "build/\n").unwrap();
        let w = DirWatcher::start(&dir, |_| {}).unwrap();
        assert!(w.covers(&dir.join("src/a.rs")));
        assert!(!w.covers(&dir.join("build/out.txt")), "gitignored");
        assert!(!w.covers(&dir.join("target/out.txt")), "an ignored folder");
        assert!(!w.covers(Path::new("/elsewhere/a.rs")), "outside");
        // Past the system's limit nobody knows which folders are watched.
        w.gaps.store(true, Ordering::Relaxed);
        assert!(!w.covers(&dir.join("src/a.rs")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
