//! The project's file list, kept between uses.
//!
//! Quick Open (Ctrl+P) used to walk the whole project on the UI thread each
//! time it opened.  The list is now built once, on a worker thread when the
//! project opens ([`prewarm`]), and reused until the folder watch reports
//! files coming or going ([`invalidate`]) or two minutes pass (a safety net
//! for a watch that is not running).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a list is trusted without a report that it changed.
const MAX_AGE: Duration = Duration::from_secs(120);

struct Entry {
    root: PathBuf,
    files: Arc<Vec<PathBuf>>,
    built: Instant,
    /// Files came or went since: still shown by [`peek`] (the command bar), rebuilt by the next [`files`].
    stale: bool,
}

/// Lists kept at once (a few projects open in turn, or a test run's windows).
const KEPT: usize = 24;

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    /// The roots workers are walking now.
    building: Vec<PathBuf>,
    /// Bumped by [`invalidate`]: a walk that began before it is not kept.
    epoch: u64,
}

impl State {
    fn entry(&self, root: &Path) -> Option<&Entry> {
        self.entries.iter().find(|e| e.root == root)
    }
    fn keep(&mut self, e: Entry) {
        self.entries.retain(|x| x.root != e.root);
        self.entries.push(e);
        if self.entries.len() > KEPT {
            self.entries.remove(0);
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    entries: Vec::new(),
    building: Vec::new(),
    epoch: 0,
});
static DONE: Condvar = Condvar::new();

fn fresh(e: &Entry, root: &Path) -> bool {
    e.root == root && !e.stale && e.built.elapsed() < MAX_AGE
}

fn walk_and_keep(root: &Path, epoch: u64) -> Arc<Vec<PathBuf>> {
    let files = {
        let _s = super::span("index.walk");
        Arc::new(crate::workspace::project_files(root))
    };
    if let Ok(mut st) = STATE.lock()
        && st.epoch == epoch
    {
        st.keep(Entry {
            root: root.to_path_buf(),
            files: files.clone(),
            built: Instant::now(),
            stale: false,
        });
    }
    files
}

/// The files of the project under `root` (sorted as
/// [`project_files`](crate::workspace::project_files) gives them):
/// the kept list when it is current, else a walk now (or the end of the walk
/// a worker already began).
pub fn files(root: &Path) -> Arc<Vec<PathBuf>> {
    let epoch;
    {
        let Ok(mut st) = STATE.lock() else {
            return Arc::new(crate::workspace::project_files(root));
        };
        loop {
            if let Some(e) = st.entry(root).filter(|e| fresh(e, root)) {
                return e.files.clone();
            }
            if st.building.iter().any(|b| b == root) {
                st = match DONE.wait_timeout(st, Duration::from_secs(60)) {
                    Ok((g, _)) => g,
                    Err(_) => return Arc::new(crate::workspace::project_files(root)),
                };
                continue;
            }
            break;
        }
        epoch = st.epoch;
    }
    walk_and_keep(root, epoch)
}

/// The kept list for `root` as it is, without waiting for a walk (`None`
/// while there is none, a walk not finished or the folder watch dropped it).
/// A list older than the safety net is returned too: the caller shows it and
/// [`prewarm`] replaces it.
pub fn peek(root: &Path) -> Option<Arc<Vec<PathBuf>>> {
    let st = STATE.lock().ok()?;
    st.entry(root).map(|e| e.files.clone())
}

/// Whether the kept list for `root` is current (not dropped by a change, not too old).
pub fn is_fresh(root: &Path) -> bool {
    STATE
        .lock()
        .ok()
        .is_some_and(|st| st.entry(root).is_some_and(|e| fresh(e, root)))
}

/// Builds the list on a worker thread, so that the first use finds it ready.
pub fn prewarm(root: &Path) {
    let epoch;
    {
        let Ok(mut st) = STATE.lock() else { return };
        if st.building.iter().any(|b| b == root) || st.entry(root).is_some_and(|e| fresh(e, root)) {
            return;
        }
        st.building.push(root.to_path_buf());
        epoch = st.epoch;
    }
    let root = root.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("final-forge-file-index".into())
        .spawn({
            let root = root.clone();
            move || {
                walk_and_keep(&root, epoch);
                if let Ok(mut st) = STATE.lock() {
                    st.building.retain(|b| *b != root);
                }
                DONE.notify_all();
            }
        });
    if spawned.is_err()
        && let Ok(mut st) = STATE.lock()
    {
        st.building.retain(|b| *b != root);
    }
}

/// Keeps a list that was just walked (the Projects tree's refresh walks the project anyway).
pub fn seed(root: &Path, files: &[PathBuf]) {
    if let Ok(mut st) = STATE.lock() {
        st.keep(Entry {
            root: root.to_path_buf(),
            files: Arc::new(files.to_vec()),
            built: Instant::now(),
            stale: false,
        });
    }
}

/// Files came or went: the kept list is out of date.
pub fn invalidate() {
    if let Ok(mut st) = STATE.lock() {
        for e in &mut st.entries {
            e.stale = true;
        }
        st.epoch += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_kept_until_invalidated() {
        let dir = std::env::temp_dir().join(format!("rs_perf_index_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "").unwrap();
        let first = files(&dir);
        assert_eq!(first.len(), 1);
        std::fs::write(dir.join("src/b.rs"), "").unwrap();
        assert_eq!(files(&dir).len(), 1, "kept");
        invalidate();
        assert_eq!(files(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
