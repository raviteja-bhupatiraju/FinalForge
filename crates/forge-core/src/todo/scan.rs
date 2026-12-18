//! Scanning a project's files for TODO comments on the worker threads.
//!
//! [`run`] walks the roots (the Quick Open file list: `.gitignore` honored, build output and VCS
//! folders left out), reads the files in parallel and hands results to a [`Shared`] the UI thread
//! drains while the scan goes on, so rows appear and a progress count can be shown without the
//! UI waiting for the end.  The cache index ([`super::cache`]) makes a second scan of an
//! unchanged project read nothing but the index and the files' stamps.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::par::CancelToken;

use super::cache::{self, Entry, Index, Stamp};
use super::parse::{self, Matcher};
use super::{Config, Item};

/// The TODOs of one file as found now (empty: it has none, or is gone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileResult {
    pub path: PathBuf,
    pub items: Vec<Item>,
}

/// What a running scan shares with the UI thread.
#[derive(Default)]
pub struct Shared {
    /// Files to look at (known when the walk ends).
    pub total: AtomicUsize,
    /// Files looked at so far (read or taken from the cache).
    pub done: AtomicUsize,
    /// Files actually read.
    pub read: AtomicUsize,
    /// The folders are being walked.
    pub walking: AtomicBool,
    pub finished: AtomicBool,
    /// Results not taken by the UI yet.
    pub results: Mutex<Vec<FileResult>>,
}

impl Shared {
    /// Takes the results gathered since the last call.
    pub fn drain(&self) -> Vec<FileResult> {
        self.results
            .lock()
            .map(|mut r| std::mem::take(&mut *r))
            .unwrap_or_default()
    }

    fn push(&self, r: FileResult) {
        if let Ok(mut q) = self.results.lock() {
            q.push(r);
        }
    }
}

/// How many threads a scan uses: a quarter of the workers, two to six.  The scan is background work for
/// the user's eyes only later; the foreground (typing, Quick Open's index, the language server) keeps the cores.
pub fn scan_threads() -> usize {
    (crate::par::workers() / 4).clamp(2, 6)
}

/// `f` over `items` on `threads` named threads; the `Some` results in no particular order.  Stops early when `cancel` is set.
fn par_collect<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    cancel: &CancelToken,
    f: impl Fn(&T) -> Option<R> + Sync,
) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Mutex<Vec<R>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for n in 0..threads.max(1) {
            let (next, out, f) = (&next, &out, &f);
            let spawned = std::thread::Builder::new()
                .name(format!("todo-scan-{n}"))
                .spawn_scoped(sc, move || {
                    let mut local = Vec::new();
                    while !cancel.is_cancelled() {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        if let Some(r) = f(item) {
                            local.push(r);
                        }
                    }
                    if let Ok(mut o) = out.lock() {
                        o.append(&mut local);
                    }
                });
            let _ = spawned;
        }
    });
    out.into_inner().unwrap_or_default()
}

/// Reads `path` and finds its TODOs.  `None`: unreadable.  A binary or a too big file has none.
pub fn scan_file(path: &Path, m: &Matcher) -> Option<(Stamp, Vec<Item>)> {
    let meta = std::fs::metadata(path).ok()?;
    let stamp = Stamp::from_metadata(&meta);
    if meta.len() > m.config().max_file_bytes {
        return Some((stamp, Vec::new()));
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Some((stamp, Vec::new()));
    }
    let text = String::from_utf8_lossy(&bytes);
    Some((stamp, parse::scan_text(path, &text, m)))
}

/// Scans `paths` (the files a burst of changes touched): a result for each, empty for a missing one.
pub fn scan_paths(paths: &[PathBuf], m: &Matcher) -> Vec<FileResult> {
    paths
        .iter()
        .map(|p| FileResult {
            path: p.clone(),
            items: if parse::is_scannable(p) {
                scan_file(p, m).map(|(_, i)| i).unwrap_or_default()
            } else {
                Vec::new()
            },
        })
        .collect()
}

/// The files of `root` the scanner reads.
pub fn files_of(root: &Path) -> Vec<PathBuf> {
    crate::designer::workspace::project_files(root)
        .into_iter()
        .filter(|p| parse::is_scannable(p))
        .collect()
}

/// Scans every root; results go to `sh`, `sh.finished` is set at the end (also when canceled).
/// `cache_dir`: where the index files live (`None`: no cache).
pub fn run(
    roots: &[PathBuf],
    cfg: &Config,
    cache_dir: Option<&Path>,
    cancel: &CancelToken,
    sh: &Shared,
) {
    let matcher = match Matcher::new(cfg) {
        Ok(m) => m,
        Err(_) => {
            sh.finished.store(true, Ordering::SeqCst);
            return;
        }
    };
    sh.walking.store(true, Ordering::SeqCst);
    for root in roots {
        if cancel.is_cancelled() {
            break;
        }
        let index_file = cache_dir.map(|d| cache::file_for(d, root));
        let old = index_file
            .as_deref()
            .and_then(|f| Index::load(f, cfg))
            .unwrap_or_default();
        // The cached rows show at once (the walk and the stamps correct them).
        for (rel, e) in &old.files {
            if !e.items.is_empty() {
                sh.push(FileResult {
                    path: root.join(rel),
                    items: e.items.clone(),
                });
            }
        }
        let files = files_of(root);
        sh.total.fetch_add(files.len(), Ordering::SeqCst);
        sh.walking.store(false, Ordering::SeqCst);
        let rel_of = |p: &Path| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let results = par_collect(&files, scan_threads(), cancel, |p| {
            let rel = rel_of(p);
            let stamp = Stamp::of(p);
            let entry = match (old.files.get(&rel), stamp) {
                (Some(e), Some(s)) if e.stamp == s => Some(e.clone()),
                _ => {
                    sh.read.fetch_add(1, Ordering::Relaxed);
                    match scan_file(p, &matcher) {
                        Some((stamp, items)) => {
                            sh.push(FileResult {
                                path: p.clone(),
                                items: items.clone(),
                            });
                            Some(Entry { stamp, items })
                        }
                        None => {
                            sh.push(FileResult {
                                path: p.clone(),
                                items: Vec::new(),
                            });
                            None
                        }
                    }
                }
            };
            sh.done.fetch_add(1, Ordering::Relaxed);
            entry.map(|e| (rel, e))
        });
        if cancel.is_cancelled() {
            break;
        }
        let mut fresh = Index::default();
        for (rel, e) in results {
            fresh.files.insert(rel, e);
        }
        // Files that were in the index and are gone (or no longer scanned).
        let now: HashSet<&String> = fresh.files.keys().collect();
        for (rel, e) in &old.files {
            if !now.contains(rel) && !e.items.is_empty() {
                sh.push(FileResult {
                    path: root.join(rel),
                    items: Vec::new(),
                });
            }
        }
        if let Some(f) = &index_file {
            let _ = fresh.save(f, cfg);
        }
    }
    sh.walking.store(false, Ordering::SeqCst);
    sh.finished.store(true, Ordering::SeqCst);
}
