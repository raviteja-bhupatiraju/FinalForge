//! Hot exit: unsaved changes survive a crash, a power cut or a killed process.
//!
//! Every modified code tab is mirrored to a recovery file (see [`store`]) after the text has
//! been still for a moment (and at the latest every 15 seconds while typing goes on).  The
//! files are written by a worker thread (the UI only copies the text), through a temporary
//! file and a rename, under the settings folder (`recovery/<project>/`).  A backup goes when
//! its tab saves, closes (the user chose not to save) or the IDE exits normally.  At start
//! and when a project opens, backups of IDEs that are gone are offered in a dialog:
//! *Restore Selected*, *Restore All*, *Discard All* or *Decide Later* (Esc).  A restored tab
//! is modified; when the file changed on disk since the backup the bar over the editor offers
//! *Reload*, *Keep Mine* or *Compare* before anything is saved, so the file is never
//! overwritten silently.  The form in the designer is guarded like a tab.
//!
//! Limits and rules: buffers over 5 MB are not backed up (the status bar says so once);
//! damaged recovery files are ignored with a message; a running IDE's backups are never
//! offered to another one (each IDE has a lock file); the text of a buffer is never logged;
//! `editor.hot_exit` = `false` turns it off (File > Save Behavior > Tidy on Save > Back Up Unsaved Changes).

pub mod store;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::super::code::replace_text_undoably;
use super::*;
use crate::designer::textfile::{self, Eol};
use crate::designer::workspace::same_path;
use ccl::extra::TextPos;
use ccl::stdctrls::Button;
use store::{Backup, Found, Store};

pub const SET_HOT_EXIT: &str = "editor.hot_exit";
/// Milliseconds of stillness before a backup is written (tests make it short).
pub const SET_DELAY: &str = "editor.hot_exit_delay_ms";
const DEFAULT_DELAY_MS: u64 = 2000;
/// While typing goes on, a backup is written at least this often.
const MAX_WAIT: Duration = Duration::from_secs(15);
const BEAT: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(200);

const RESTORE: &str = "HotExit.Restore";
const TOGGLE: &str = "HotExit.Toggle";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(TOGGLE, "&Back Up Unsaved Changes")
        .menu("&File/Tid&y on Save")
        .group(20)
        .check(),
    CommandSpec::new(RESTORE, "File: Restore Unsaved Changes..."),
];

enum Job {
    Write(Store, Backup),
    Remove(Store, String, String),
    /// Every project folder's backups of the owner (and, with `true`, its lock).
    RemoveOwner(Store, String, bool),
    /// From now on the worker keeps this window's lock fresh (TRUST-14).
    Start(Store, String),
    Barrier(Sender<()>),
}

/// The thread that does the file work.
struct Worker {
    tx: Sender<Job>,
    error: Arc<Mutex<Option<String>>>,
}

impl Worker {
    fn start() -> Worker {
        let (tx, rx) = mpsc::channel::<Job>();
        let error: Arc<Mutex<Option<String>>> = Default::default();
        let e = error.clone();
        let spawned = std::thread::Builder::new()
            .name("hot-exit".into())
            .spawn(move || {
                let fail = |what: &str, err: std::io::Error| {
                    // Only the kind of failure: never a path's text or a buffer.
                    if let Ok(mut g) = e.lock() {
                        g.get_or_insert(format!("{what} ({})", err.kind()));
                    }
                };
                // TRUST-14: the heartbeat is the worker's, so a busy UI thread does not make
                // this window look dead.
                let mut beating: Option<(Store, String)> = None;
                loop {
                    let job = match rx.recv_timeout(BEAT) {
                        Ok(job) => job,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some((store, owner)) = &beating
                                && let Err(err) = store.touch_lock(owner)
                            {
                                fail("Could not mark this window as running", err);
                            }
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    match job {
                        Job::Write(store, b) => {
                            if let Err(err) = store.write(&b) {
                                fail("Could not back up unsaved changes", err);
                            }
                        }
                        Job::Remove(store, owner, id) => store.remove(&owner, &id),
                        Job::RemoveOwner(store, owner, lock) => {
                            if lock {
                                beating = None;
                            }
                            store.remove_owner_everywhere(&owner, lock);
                        }
                        Job::Start(store, owner) => {
                            if let Err(err) = store.touch_lock(&owner) {
                                fail("Could not mark this window as running", err);
                            }
                            beating = Some((store, owner));
                        }
                        Job::Barrier(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        let _ = spawned;
        Worker { tx, error }
    }
}

/// What one modified buffer has done since it was first seen modified.
struct Track {
    version: u64,
    first: Instant,
    changed: Instant,
    /// The version last handed to the worker.
    written: Option<u64>,
    /// The file on disk when the buffer was last in step with it.
    disk: (Option<u64>, Option<u64>),
}

pub struct HotExitFeature {
    instance: String,
    worker: Option<Worker>,
    track: HashMap<PathBuf, Track>,
    /// Buffers with a backup of this IDE's, and the project store each was written to
    /// (TRUST-13: the project open now is not necessarily the one it was written for).
    backed_up: HashMap<PathBuf, Store>,
    pending_offer: bool,
    last_tick: Instant,
    last_beat: Option<Instant>,
    was_enabled: bool,
    told_big: HashSet<PathBuf>,
    told_limit: bool,
    told_error: bool,
    /// Backups handed to the worker so far (tests).
    pub written_count: usize,
}

impl Default for HotExitFeature {
    fn default() -> Self {
        let instance = store::new_instance_id();
        if let Ok(mut live) = store::live_here().lock() {
            live.insert(instance.clone());
        }
        HotExitFeature {
            instance,
            worker: None,
            track: HashMap::new(),
            backed_up: HashMap::new(),
            pending_offer: true,
            last_tick: Instant::now(),
            last_beat: None,
            was_enabled: false,
            told_big: HashSet::new(),
            told_limit: false,
            told_error: false,
            written_count: 0,
        }
    }
}

impl Drop for HotExitFeature {
    /// The IDE is gone (a crash simulated in tests drops it too): its backups stay, it is no
    /// longer running.
    fn drop(&mut self) {
        if let Ok(mut live) = store::live_here().lock() {
            live.remove(&self.instance);
        }
    }
}

/// The store of the open project, when the IDE has a settings folder to keep it in.
fn store_of(ide: &Ide) -> Option<Store> {
    let state = ide.settings_file.as_ref()?.parent()?.to_path_buf();
    Some(Store::new(&state, ide.session_root().as_deref()))
}

pub fn enabled(ide: &Ide) -> bool {
    ide.feature_setting(SET_HOT_EXIT) != Some("false")
}

impl IdeFeature for HotExitFeature {
    fn id(&self) -> &'static str {
        "hotexit"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.update_check(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            TOGGLE => {
                let on = enabled(ide);
                ide.set_feature_setting(app, SET_HOT_EXIT, if on { "false" } else { "" });
                self.update_check(ide, app);
                ide.set_status(
                    app,
                    if on {
                        "Unsaved changes are no longer backed up (hot exit is off)."
                    } else {
                        "Unsaved changes are backed up while you work (hot exit is on)."
                    },
                );
            }
            RESTORE => {
                if store_of(ide).is_none() {
                    return ide.set_status(app, "There is no settings folder to keep backups in.");
                }
                if !self.offer(ide, app) {
                    ide.set_status(app, "There are no unsaved changes to restore.");
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.last_tick.elapsed() < TICK {
            return;
        }
        self.last_tick = Instant::now();
        let on = enabled(ide);
        let Some(store) = store_of(ide) else { return };
        if !on {
            if self.was_enabled {
                self.was_enabled = false;
                self.clear_own(&store, false);
            }
            return;
        }
        self.was_enabled = true;
        if self.pending_offer && !ide.restoring_session && app.modal_forms().is_empty() {
            self.pending_offer = false;
            self.offer(ide, app);
        }
        self.beat(&store);
        self.backup_dirty_buffers(ide, app, &store);
        self.report_errors(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) => {
                self.pending_offer = true;
                self.drop_stale_backups(ide, app);
            }
            IdeEvent::ProjectClosed(_) => self.drop_stale_backups(ide, app),
            IdeEvent::SettingsChanged => self.update_check(ide, app),
            IdeEvent::Shutdown => {
                // A clean exit (the user was asked about unsaved changes): nothing to recover.
                if let Some(store) = store_of(ide) {
                    self.clear_own(&store, true);
                    self.wait_idle();
                }
            }
            _ => {}
        }
    }
}

impl HotExitFeature {
    fn update_check(&self, ide: &mut Ide, app: &mut App) {
        let on = enabled(ide);
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TOGGLE)), on);
    }

    fn worker(&mut self) -> &Worker {
        self.worker.get_or_insert_with(Worker::start)
    }

    fn send(&mut self, job: Job) {
        let _ = self.worker().tx.send(job);
    }

    /// Blocks until the worker has done everything handed to it (a clean exit, tests).
    pub fn wait_idle(&mut self) {
        if self.worker.is_none() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.send(Job::Barrier(tx));
        let _ = rx.recv_timeout(Duration::from_secs(10));
    }

    /// Removes this IDE's backups of the project (and, on exit, its lock).
    fn clear_own(&mut self, store: &Store, exit: bool) {
        self.track.clear();
        self.backed_up.clear();
        self.send(Job::RemoveOwner(store.clone(), self.instance.clone(), exit));
    }

    /// The worker keeps the lock fresh from the first call on.
    fn beat(&mut self, store: &Store) {
        if self.last_beat.is_none() {
            self.last_beat = Some(Instant::now());
            self.send(Job::Start(store.clone(), self.instance.clone()));
        }
    }

    /// TRUST-13: removes, at once and from the store they were written to, the backups of
    /// buffers that are no longer open or no longer modified.
    fn drop_stale_backups(&mut self, ide: &Ide, app: &App) {
        let mut live: HashSet<PathBuf> = ide
            .docs
            .iter()
            .filter(|d| !d.view && !d.lossy && app[d.editor].modified())
            .map(|d| d.path.clone())
            .collect();
        live.extend(UnsavedForm::of(ide, app).map(|f| f.key));
        self.remove_backups_not_in(&live);
    }

    fn remove_backups_not_in(&mut self, live: &HashSet<PathBuf>) {
        let gone: Vec<PathBuf> = self
            .backed_up
            .keys()
            .filter(|p| !live.contains(*p))
            .cloned()
            .collect();
        for p in gone {
            if let Some(store) = self.backed_up.remove(&p) {
                self.track.remove(&p);
                let id = if p.is_absolute() {
                    store::buffer_id(&p)
                } else {
                    store::untitled_id(&p.to_string_lossy())
                };
                self.send(Job::Remove(store, self.instance.clone(), id));
            }
        }
    }

    fn report_errors(&mut self, ide: &mut Ide, app: &mut App) {
        let err = self
            .worker
            .as_ref()
            .and_then(|w| w.error.lock().ok().and_then(|mut g| g.take()));
        if let Some(e) = err
            && !self.told_error
        {
            self.told_error = true;
            ide.set_status(
                app,
                format!("{e}. Typing is not affected; save your work to be safe."),
            );
        }
    }

    /// Hands the modified tabs that were still for the delay to the worker, and drops the
    /// backups of the ones that are saved, undone or closed.
    fn backup_dirty_buffers(&mut self, ide: &mut Ide, app: &mut App, store: &Store) {
        let delay = Duration::from_millis(
            ide.feature_setting(SET_DELAY)
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_DELAY_MS)
                .max(20),
        );
        let now = Instant::now();
        let mut live: HashSet<PathBuf> = HashSet::new();
        let mut jobs: Vec<Backup> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        for d in &ide.docs {
            if d.view || d.lossy {
                continue;
            }
            let e = &app[d.editor];
            if !e.modified() {
                continue;
            }
            live.insert(d.path.clone());
            let Some(disk) = self.due(&d.path, e.version(), now, delay, d.stamp) else {
                continue;
            };
            let text = e.text();
            if text.len() > store::MAX_BYTES {
                notes.extend(self.too_big(&d.path));
                continue;
            }
            let (anchor, caret) = {
                let s = e.selection();
                let c = e.caret();
                let a = if s.start == c { s.end } else { s.start };
                (a, c)
            };
            jobs.push(Backup {
                owner: self.instance.clone(),
                path: Some(d.path.clone()),
                untitled: None,
                caret: (caret.line, caret.col),
                anchor: (anchor.line, anchor.col),
                encoding: textfile::label_of(d.format.encoding, d.format.bom),
                bom: d.format.bom,
                eol: d.format.eol.label().to_string(),
                disk_mtime: disk.0,
                disk_hash: disk.1,
                saved_at: store::now_secs(),
                text,
            });
        }
        if let Some(f) = UnsavedForm::of(ide, app)
            && live.insert(f.key.clone())
            && !f.dragging
            && let Some(disk) = self.due(&f.key, f.version, now, delay, ide.file_stamp)
            && let Some(text) = form_file_text(ide, app)
        {
            if text.len() > store::MAX_BYTES {
                notes.extend(self.too_big(&f.key));
            } else {
                let (path, untitled) = if f.key.is_absolute() {
                    (Some(f.key), None)
                } else {
                    (None, Some(f.key.to_string_lossy().to_string()))
                };
                jobs.push(Backup {
                    owner: self.instance.clone(),
                    path,
                    untitled,
                    caret: (0, 0),
                    anchor: (0, 0),
                    encoding: textfile::label_of(encoding_rs::UTF_8, false),
                    bom: false,
                    eol: Eol::Lf.label().to_string(),
                    disk_mtime: disk.0,
                    disk_hash: disk.1,
                    saved_at: store::now_secs(),
                    text,
                });
            }
        }
        if let Some(n) = notes.pop() {
            ide.set_status(app, n);
        }
        // Saved, undone or closed: the backup goes.
        self.track.retain(|p, _| live.contains(p));
        self.remove_backups_not_in(&live);
        let limit = store::MAX_FILES.saturating_sub(self.backed_up.len());
        let mut dropped = false;
        for (i, b) in jobs.into_iter().enumerate() {
            if i >= limit {
                // Not written: the buffer is tried again, and the user is told once (TRUST-17).
                if let Some(t) = key_of(&b).and_then(|p| self.track.get_mut(&p)) {
                    t.written = None;
                }
                dropped = true;
                continue;
            }
            if let Some(p) = key_of(&b) {
                self.backed_up.insert(p, store.clone());
            }
            self.written_count += 1;
            self.send(Job::Write(store.clone(), b));
        }
        if dropped && !std::mem::replace(&mut self.told_limit, true) {
            ide.set_status(
                app,
                format!(
                    "More than {} files have unsaved changes: the rest are not backed up.",
                    store::MAX_FILES
                ),
            );
        }
    }

    /// Whether the modified buffer `key`, at `version` now, was still for the delay and is not
    /// backed up like that: the file on disk as it was before the edits.  It counts as backed up
    /// from here on.
    fn due(
        &mut self,
        key: &Path,
        version: u64,
        now: Instant,
        delay: Duration,
        stamp: Option<SystemTime>,
    ) -> Option<(Option<u64>, Option<u64>)> {
        let t = self
            .track
            .entry(key.to_path_buf())
            .or_insert_with(|| Track {
                version,
                first: now,
                changed: now,
                written: None,
                disk: disk_before_edit(key, stamp),
            });
        if t.version != version {
            t.version = version;
            t.changed = now;
        }
        if t.written == Some(version) {
            return None;
        }
        let still = now.duration_since(t.changed) >= delay;
        let waited = now.duration_since(t.first) >= MAX_WAIT
            && t.written
                .is_none_or(|_| now.duration_since(t.changed) >= delay / 2);
        (still || waited).then(|| {
            t.written = Some(version);
            t.disk
        })
    }

    /// What to say, once, about a buffer that is too big to back up.
    fn too_big(&mut self, key: &Path) -> Option<String> {
        let name = key.file_name().unwrap_or_default().to_string_lossy();
        self.told_big
            .insert(key.to_path_buf())
            .then(|| format!("{name} is over 5 MB: its unsaved changes are not backed up."))
    }

    // ---- restoring ---------------------------------------------------------------------

    /// Offers the backups of IDEs that are gone; whether there was anything to say.
    fn offer(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let Some(store) = store_of(ide) else {
            return false;
        };
        self.pending_offer = false;
        self.wait_idle();
        let (mut damaged, mut unreadable) = (0, 0);
        let mut found: Vec<(PathBuf, Backup)> = Vec::new();
        let mut moved_to = None;
        for f in store.list() {
            match f {
                Found::Corrupt(p, why) => {
                    // TRUST-16: never delete a file that may be somebody's only copy. A
                    // file of a window that is running, of a newer version or that cannot be
                    // read right now stays where it is; a damaged one of a dead window is
                    // moved aside.
                    let owner = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .and_then(|n| n.split('.').next().map(str::to_string))
                        .unwrap_or_default();
                    if owner == self.instance || store.owner_alive(&owner) {
                        continue;
                    }
                    if why.starts_with("unreadable") {
                        unreadable += 1;
                    } else if why != store::NEWER_FORMAT
                        && let Ok(dir) = store.quarantine(&p)
                    {
                        moved_to = Some(dir);
                        damaged += 1;
                    }
                }
                Found::Backup(p, b) => {
                    if b.owner == self.instance || store.owner_alive(&b.owner) {
                        continue;
                    }
                    found.push((p, b));
                }
            }
        }
        if let Some(dir) = moved_to {
            ide.set_status(
                app,
                format!(
                    "Moved {damaged} damaged recovery file{} to {}.",
                    if damaged == 1 { "" } else { "s" },
                    dir.display()
                ),
            );
        } else if unreadable > 0 {
            ide.set_status(
                app,
                format!(
                    "{unreadable} recovery file{} could not be read now and was left in place.",
                    if unreadable == 1 { "" } else { "s" }
                ),
            );
        }
        // One entry per buffer: the newest.
        found.sort_by_key(|(_, b)| std::cmp::Reverse(b.saved_at));
        let mut seen = HashSet::new();
        let mut entries: Vec<(PathBuf, Backup)> = Vec::new();
        for (p, b) in found {
            if seen.insert(b.id()) {
                entries.push((p, b));
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
        entries.sort_by_key(|(_, b)| b.saved_at);
        entries.truncate(store::MAX_FILES);
        store.sweep_locks();
        if entries.is_empty() {
            // The message about damaged files stays on the status bar.
            return damaged > 0 || unreadable > 0;
        }
        let rows: Vec<String> = entries.iter().map(|(_, b)| row_text(b)).collect();
        let chosen = restore_dialog(app, &rows);
        let (restore, discard): (Vec<usize>, Vec<usize>) = match chosen {
            Choice::Later => return true,
            Choice::All => ((0..entries.len()).collect(), Vec::new()),
            Choice::DiscardAll => (Vec::new(), (0..entries.len()).collect()),
            Choice::Selected(ix) => (
                ix.clone(),
                (0..entries.len()).filter(|i| !ix.contains(i)).collect(),
            ),
        };
        for i in discard {
            let _ = std::fs::remove_file(&entries[i].0);
        }
        let (mut done, mut notes) = (0, Vec::new());
        for i in restore {
            match self.restore_one(ide, app, &store, &entries[i]) {
                Ok(note) => {
                    done += 1;
                    notes.extend(note);
                }
                Err(why) => notes.push(why),
            }
        }
        let mut msg = format!(
            "Restored {done} unsaved file{}.",
            if done == 1 { "" } else { "s" }
        );
        for n in notes {
            msg.push(' ');
            msg.push_str(&n);
        }
        ide.set_status(app, msg);
        true
    }

    /// Puts one backup into a modified tab; `Ok` with a note to show, `Err` with why not (the
    /// backup stays then).
    fn restore_one(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        store: &Store,
        (file, b): &(PathBuf, Backup),
    ) -> Result<Option<String>, String> {
        let title = b.title();
        let mut note = None;
        // Where the text goes: the file; a scratch copy when the buffer had no file or the
        // file is gone (nothing is written over a path the user did not ask about).
        let (path, changed) = match &b.path {
            Some(p) if p.is_file() => (p.clone(), store::changed_on_disk(b)),
            other => {
                let dir = super::scratch::scratch_dir(ide);
                let name = format!("recovered-{title}");
                let target = super::scratch::unique_path(&dir, &name);
                std::fs::create_dir_all(&dir).map_err(|e| format!("{title}: {}", e.kind()))?;
                ccl::fsutil::write_atomic(&target, b.text.replace('\n', eol_text(&b.eol)))
                    .map_err(|e| format!("{title}: {}", e.kind()))?;
                note = Some(match other {
                    Some(p) => format!(
                        "{} no longer exists: its text is in {}.",
                        p.display(),
                        target.display()
                    ),
                    None => format!("{title} is in {}.", target.display()),
                });
                let _ = std::fs::remove_file(file);
                ide.open_file(app, &target, None);
                return Ok(note);
            }
        };
        if let Some(i) = ide.doc_index(&path)
            && app[ide.docs[i].editor].modified()
        {
            return Err(format!(
                "{title} already has unsaved changes here: its backup was kept."
            ));
        }
        if UnsavedForm::of(ide, app).is_some_and(|f| same_path(&f.key, &path)) {
            return Err(format!(
                "{title} already has unsaved changes in the designer: its backup was kept."
            ));
        }
        if !ide.open_file(app, &path, None) {
            return Err(format!("{title} could not be opened: its backup was kept."));
        }
        let Some(i) = ide.doc_index(&path) else {
            note = restore_form(ide, app, b, &path, changed)?;
            let version = UnsavedForm::of(ide, app).map_or(0, |f| f.version);
            self.guard(store, file, b, path, version);
            return Ok(note);
        };
        let editor = ide.docs[i].editor;
        let text = b.text.clone();
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| replace_text_undoably(ed, app, &text));
        let at = |p: (usize, usize)| TextPos::new(p.0, p.1);
        app[editor].set_selections(&[(at(b.anchor), at(b.caret))]);
        app[editor].set_modified(true);
        if let Some(enc) = textfile::encoding_named(&b.encoding) {
            ide.docs[i].format.encoding = enc;
            ide.docs[i].format.bom = b.bom;
        }
        if let Some(eol) = Eol::ALL.iter().find(|e| e.label() == b.eol) {
            ide.docs[i].format.eol = *eol;
        }
        ide.share_doc_state(i);
        ide.update_doc_caption(app, i);
        ide.doc_edited(app, i);
        if changed {
            ide.show_disk_bar(app, i, false);
            note = Some(format!(
                "{title} changed on disk after the backup: Reload, Keep Mine or Compare before saving."
            ));
        }
        self.guard(store, file, b, path, app[editor].version());
        Ok(note)
    }

    /// From now on this IDE guards the restored text: its own backup first, then the old one goes.
    fn guard(&mut self, store: &Store, file: &Path, b: &Backup, path: PathBuf, version: u64) {
        let mine = Backup {
            owner: self.instance.clone(),
            saved_at: store::now_secs(),
            ..b.clone()
        };
        if store.write(&mine).is_ok() {
            self.backed_up.insert(path.clone(), store.clone());
            if store.file_of(&mine.owner, &mine.id()) != *file {
                let _ = std::fs::remove_file(file);
            }
        }
        self.track.insert(
            path,
            Track {
                version,
                first: Instant::now(),
                changed: Instant::now(),
                written: Some(version),
                disk: (b.disk_mtime, b.disk_hash),
            },
        );
    }
}

/// The designed form while it has changes that are not in its file.
struct UnsavedForm {
    /// Its file, or the name it would get (relative) when it has none.
    key: PathBuf,
    version: u64,
    dragging: bool,
}

impl UnsavedForm {
    fn of(ide: &Ide, app: &App) -> Option<UnsavedForm> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let s = app.get::<DesignSurface>(ide.surface?)?;
        let edited = ide.rfm_text_edited(app);
        if ide.form_closed || s.designer.broken || !(s.designer.modified || edited) {
            return None;
        }
        let key = match &s.designer.file_name {
            Some(f) => PathBuf::from(f),
            None => PathBuf::from(format!("{}.rfm", app.get_dyn(ide.design_root?)?.name())),
        };
        let tab = ide.rfm_memo.filter(|_| edited);
        let mut h = DefaultHasher::new();
        (s.designer.version(), tab.map(|m| app[m].version())).hash(&mut h);
        Some(UnsavedForm {
            key,
            version: h.finish(),
            dragging: s.designer.is_dragging(),
        })
    }
}

/// What the file of the designed form would hold if it was saved now; the text tab's text while
/// that is edited.
pub(super) fn form_file_text(ide: &Ide, app: &App) -> Option<String> {
    let s = app.get::<DesignSurface>(ide.surface?)?;
    let inherited = crate::designer::inherit::is_inherited_form(ide.design_root?);
    if ide.rfm_text_edited(app) && !inherited {
        return Some(app[ide.rfm_memo?].text());
    }
    if ide.features_form_active() {
        return ide.features_form_text();
    }
    s.file_text(app, &s.snapshot(app))
}

/// Puts a backup of the form `path`, which was just opened, into the designer, with unsaved
/// changes; `Ok` with a note to show.
fn restore_form(
    ide: &mut Ide,
    app: &mut App,
    b: &Backup,
    path: &Path,
    changed: bool,
) -> Result<Option<String>, String> {
    let title = b.title();
    let shown = ide
        .with_surface(app, |_, s| s.designer.file_name.clone())
        .flatten();
    if !shown.is_some_and(|f| same_path(Path::new(&f), path)) {
        // (A form that needs its language server opens later.)
        return Err(format!(
            "{title} is not in the designer yet: its backup was kept. Open the form, then restore its unsaved changes."
        ));
    }
    let (text, _) = crate::designer::inherit::prepare(app, path, &b.text)
        .map_err(|e| format!("{title}: {e}: its backup was kept."))?;
    let loaded = ide.put_form_text(app, &text);
    if changed && let Some(then) = b.disk_mtime {
        // The designer asks about the file as it does when that changes under an open form.
        ide.file_stamp = Some(SystemTime::UNIX_EPOCH + Duration::from_millis(then));
    }
    Ok(if !loaded {
        Some(format!(
            "The text of {title} has an error: it is in the form's text tab."
        ))
    } else if changed {
        Some(format!("{title} changed on disk after the backup."))
    } else {
        None
    })
}

/// What a backup is known by here (see [`UnsavedForm::key`]).
fn key_of(b: &Backup) -> Option<PathBuf> {
    b.path.clone().or(b.untitled.as_ref().map(PathBuf::from))
}

fn eol_text(label: &str) -> &'static str {
    Eol::ALL
        .iter()
        .find(|e| e.label() == label)
        .map_or("\n", |e| e.text())
}

/// The file on disk as the buffer last agreed with it: its time and hash, the hash only when
/// the file's time is `stamp`, the one it was read or written with.
fn disk_before_edit(path: &Path, stamp: Option<SystemTime>) -> (Option<u64>, Option<u64>) {
    let (m, h) = store::disk_state(path);
    let seen = stamp.map(store::unix_millis);
    if m.is_some() && m == seen {
        (m, h)
    } else {
        (seen, None)
    }
}

fn row_text(b: &Backup) -> String {
    let place = b
        .path
        .as_ref()
        .and_then(|p| p.parent())
        .map_or_else(|| "untitled".to_string(), |p| p.display().to_string());
    let mut s = format!(
        "{}  -  {}  -  {}, {}",
        b.title(),
        place,
        store::age_text(b.saved_at, store::now_secs()),
        size_text(b.text.len())
    );
    if store::changed_on_disk(b) {
        s.push_str("  -  FILE CHANGED ON DISK since");
    }
    s
}

fn size_text(n: usize) -> String {
    if n < 1024 {
        format!("{n} bytes")
    } else {
        format!("{} KB", n.div_ceil(1024))
    }
}

/// What the user chose in the dialog.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// The checked rows are restored, the unchecked ones discarded.
    Selected(Vec<usize>),
    All,
    DiscardAll,
    /// Esc: ask again next time.
    Later,
}

/// The names of the dialog's controls (tests and screen readers).
pub const DIALOG_LIST: &str = "recovery_list";
pub const BTN_SELECTED: &str = "recovery_restore_selected";
pub const BTN_ALL: &str = "recovery_restore_all";
pub const BTN_DISCARD: &str = "recovery_discard_all";
pub const BTN_LATER: &str = "recovery_decide_later";

fn restore_dialog(app: &mut App, rows: &[String]) -> Choice {
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption("Restore Unsaved Changes");
        form.set_size(700, 420);
        form.set_position(Position::MainFormCenter);
        form.set_key_preview(true);
        form.ctl.set_accessible_name("Restore unsaved changes");
        form.ctl.base.set_name("recovery_dialog".to_string());
    }
    let label = app.create_control::<ccl::stdctrls::Label>(Some(f.id()), f.id());
    {
        let l = &mut app[label];
        l.set_caption(
            "Final Forge did not close properly and kept the unsaved changes of these files. \
             Checked files are restored; unchecked files are discarded.",
        );
        l.set_word_wrap(true);
        l.set_align(Align::Top);
        l.set_height(48);
        l.ctl.set_accessible_name("Explanation");
    }
    let bottom = app.create_control::<ccl::extctrls::Panel>(Some(f.id()), f.id());
    {
        let p = &mut app[bottom];
        p.ctl.set_height(44);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
    }
    let list = app.create_control::<ccl::checklst::CheckListBox>(Some(f.id()), f.id());
    {
        let l = &mut app[list];
        l.ctl.set_align(Align::Client);
        l.ctl.base.set_name(DIALOG_LIST.to_string());
        l.ctl.set_accessible_name("Files with unsaved changes");
        for r in rows {
            let i = l.add(r.clone());
            l.set_checked(i, true);
        }
        l.set_item_index(0);
    }
    let mut x = 8;
    for (caption, name, hint, result, w) in [
        (
            "Restore Selected",
            BTN_SELECTED,
            "Restore the checked files and discard the others",
            ModalResult::Ok,
            130,
        ),
        (
            "Restore All",
            BTN_ALL,
            "Restore every file",
            ModalResult::All,
            100,
        ),
        (
            "Discard All",
            BTN_DISCARD,
            "Throw the saved copies away",
            ModalResult::No,
            100,
        ),
        (
            "Decide Later",
            BTN_LATER,
            "Keep the saved copies and ask again next time",
            ModalResult::Cancel,
            110,
        ),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), bottom.id());
        let btn = &mut app[b];
        btn.set_caption(caption);
        btn.set_modal_result(result);
        btn.set_default(result == ModalResult::Ok);
        btn.set_cancel(result == ModalResult::Cancel);
        btn.set_bounds(x, 9, w, 26);
        btn.ctl.base.set_name(name.to_string());
        btn.ctl.set_accessible_name(caption.replace('&', ""));
        btn.ctl.set_hint(hint);
        btn.ctl.set_show_hint(true);
        x += w + 8;
    }
    app.sync();
    app.set_focus(list.id());
    let r = app.show_modal(f.id());
    let checked = app
        .get::<ccl::checklst::CheckListBox>(list)
        .map(|l| l.checked_indexes());
    app.destroy(f);
    match r {
        ModalResult::Ok => Choice::Selected(checked.unwrap_or_default()),
        ModalResult::All => Choice::All,
        ModalResult::No => Choice::DiscardAll,
        _ => Choice::Later,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_say_what_where_and_when() {
        let b = Backup {
            owner: "o".into(),
            path: Some(PathBuf::from("/nonexistent_dir/a.rs")),
            untitled: None,
            caret: (0, 0),
            anchor: (0, 0),
            encoding: "UTF-8".into(),
            bom: false,
            eol: "LF".into(),
            disk_mtime: None,
            disk_hash: None,
            saved_at: store::now_secs(),
            text: "x".repeat(3000),
        };
        let r = row_text(&b);
        assert!(r.starts_with("a.rs  -  "), "{r}");
        assert!(r.contains("just now") && r.contains("3 KB"), "{r}");
        assert!(!r.contains("CHANGED"), "{r}");
    }

    #[test]
    fn the_names_of_the_dialog_controls_are_distinct() {
        let names = [DIALOG_LIST, BTN_SELECTED, BTN_ALL, BTN_DISCARD, BTN_LATER];
        let set: HashSet<_> = names.iter().collect();
        assert_eq!(set.len(), names.len());
    }
}
