//! Local history and comparing (VS Code's Timeline): every file keeps the
//! versions it was saved as, so a change that went wrong can be seen
//! against an older one and brought back; and the active file compares
//! with its saved text, with the clipboard, with another file.
//!
//! The versions are kept per user beside the settings (`history/<hash of
//! the path>/<time>.txt`), at most [`KEPT`] of them, none older than
//! [`DAYS`] days.  They are written in order on a worker thread, which ends when nothing is left.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::scm::ScmFeature;
use super::*;
use crate::designer::textfile;
use ccl::extra::CodeEdit;

/// Versions kept of a file.
const KEPT: usize = 50;
/// Versions older than this many days go.
const DAYS: u64 = 30;
/// A file larger than this is not kept in the history.
const MAX_BYTES: usize = 4 << 20;
/// The history as a whole is cut to this many megabytes (`history.max_mb`), oldest versions first.
const DEFAULT_MAX_MB: u64 = 200;
/// Files that are not kept (`history.exclude`, comma separated globs): secrets are not copied in
/// plain text into the settings folder.
const DEFAULT_EXCLUDE: &str = ".env,.env.*,*.pem,*.key,*.pfx,*.p12,id_rsa*,id_ed25519*";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(
        "History.Compare",
        "File: Local History: Compare with a Version...",
    ),
    CommandSpec::new(
        "History.Restore",
        "File: Local History: Restore a Version...",
    ),
    CommandSpec::new(
        "History.CompareSaved",
        "File: Compare Active File with Saved",
    ),
    CommandSpec::new(
        "History.CompareClipboard",
        "File: Compare Active File with Clipboard",
    ),
    CommandSpec::new("History.CompareFile", "File: Compare Active File with..."),
    CommandSpec::new(
        "History.SelectForCompare",
        "File: Select Projects Tree File for Compare",
    ),
    CommandSpec::new(
        "History.CompareWithSelected",
        "File: Compare Projects Tree File with the One Selected for Compare",
    ),
];

#[derive(Default)]
pub struct HistoryFeature {
    /// The file picked with Select for Compare (Projects tree).
    marked: Option<PathBuf>,
    /// The user knows that versions are not kept.
    told: bool,
}

impl IdeFeature for HistoryFeature {
    fn id(&self) -> &'static str {
        "history"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            "History.SelectForCompare" => {
                let Some(p) = ide.explorer_selected_file(app) else {
                    return ide.set_status(app, "Select a file in the Projects tree first.");
                };
                ide.set_status(app, format!("{} is selected for compare: pick another file and choose Compare with Selected.", file_name(&p)));
                self.marked = Some(p);
                return;
            }
            "History.CompareWithSelected" => {
                let (Some(a), Some(b)) = (self.marked.clone(), ide.explorer_selected_file(app))
                else {
                    return ide.set_status(
                        app,
                        "Choose Select for Compare on one file, then this on another.",
                    );
                };
                match (textfile::read(&a), textfile::read(&b)) {
                    (Ok(old), Ok(new)) => {
                        let title = format!("{} \u{2194} {}", file_name(&a), file_name(&b));
                        show_diff(ide, app, &b, &title, old.text, new.text);
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        ide.set_status(app, format!("Could not read the files: {e}"))
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(i) = ide.active_doc(app) else {
            // A form's saves are kept too: its versions are picked on the Design or text page.
            if let ("History.Compare" | "History.Restore", Some(form)) = (cmd, shown_form(ide, app))
            {
                return self.form_versions(ide, app, &form, cmd == "History.Restore");
            }
            return ide.set_status(app, "Open a code file first.");
        };
        match cmd {
            "History.Compare" | "History.Restore" => {
                self.versions(ide, app, i, cmd == "History.Restore")
            }
            "History.CompareSaved" => {
                let path = ide.docs[i].path.clone();
                match textfile::read(&path) {
                    Ok(d) => {
                        let now = app[ide.docs[i].editor].text();
                        let title = format!("{} (saved \u{2194} editor)", file_name(&path));
                        show_diff(ide, app, &path, &title, d.text, now);
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not read {}: {e}", path.display()))
                    }
                }
            }
            "History.CompareClipboard" => {
                let path = ide.docs[i].path.clone();
                let editor = ide.docs[i].editor;
                let selected = app[editor].selected_text();
                let now = if selected.is_empty() {
                    app[editor].text()
                } else {
                    selected
                };
                let clip = app.clipboard_text().replace("\r\n", "\n");
                let title = format!(
                    "{} (clipboard \u{2194} {})",
                    file_name(&path),
                    if app[editor].selected_text().is_empty() {
                        "editor"
                    } else {
                        "selection"
                    }
                );
                show_diff(ide, app, &path, &title, clip, now);
            }
            "History.CompareFile" => {
                let path = ide.docs[i].path.clone();
                let Some(root) = ide.project_root.clone() else {
                    return ide.set_status(app, "Open a project folder first.");
                };
                let files: Vec<PathBuf> = crate::designer::workspace::project_files(&root)
                    .into_iter()
                    .filter(|p| *p != path)
                    .collect();
                let names: Vec<String> = files
                    .iter()
                    .map(|f| crate::designer::workspace::relative(&root, f))
                    .collect();
                let Some(k) = super::super::code::quick_pick_dialog(
                    app,
                    "Compare with",
                    "Type a file name",
                    names,
                    true,
                ) else {
                    return;
                };
                match textfile::read(&files[k]) {
                    Ok(other) => {
                        let now = app[ide.docs[i].editor].text();
                        let title =
                            format!("{} \u{2194} {}", file_name(&files[k]), file_name(&path));
                        show_diff(ide, app, &path, &title, other.text, now);
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not read {}: {e}", files[k].display()))
                    }
                }
            }
            _ => {}
        }
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        // Once per start, off the UI thread: old folders of files never saved again go (FEATA-21).
        if let Some(base) = history_base(ide) {
            let max = max_bytes(ide);
            std::thread::spawn(move || prune_all(&base, max));
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            // The first version: the file as it was opened (not for a file outside the project).
            IdeEvent::FileOpened { path, editor } => {
                if !kept_name(ide, path) || !in_a_root(ide, path) {
                    return;
                }
                let Some(dir) = history_dir(ide, path) else {
                    return;
                };
                queue(Version {
                    dir,
                    path: path.to_path_buf(),
                    text: app[*editor].text(),
                    first_only: true,
                    reply: None,
                });
            }
            IdeEvent::FileSaved(path) => {
                if !kept_name(ide, path) {
                    return;
                }
                let Some(dir) = history_dir(ide, path) else {
                    return;
                };
                // (A form has no code tab: the file is what was saved.)
                let text = match ide.doc_index(path) {
                    Some(i) => app[ide.docs[i].editor].text(),
                    None => match std::fs::read_to_string(path) {
                        Ok(t) => t,
                        Err(_) => return,
                    },
                };
                queue(Version {
                    dir,
                    path: path.to_path_buf(),
                    text,
                    first_only: false,
                    reply: None,
                });
            }
            IdeEvent::Shutdown => finish(),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.told
            && let Some(why) = FAILED.get()
        {
            self.told = true;
            ide.set_status_as(
                app,
                crate::designer::ide::notifications::Severity::Warning,
                "Local History",
                None,
                why.clone(),
            );
        }
    }
}

/// Before `path`, which no code tab shows, is first saved over: what it holds is its first
/// version (not for a file outside the project, as with one that is opened).
pub fn keep_first(ide: &Ide, path: &Path) {
    if !kept_name(ide, path) || !in_a_root(ide, path) {
        return;
    }
    if let (Some(dir), Ok(text)) = (history_dir(ide, path), std::fs::read_to_string(path)) {
        queue(Version {
            dir,
            path: path.to_path_buf(),
            text,
            first_only: true,
            reply: None,
        });
    }
}

/// A text to keep as the newest version of `path`.
struct Version {
    /// The folder of the file's versions.
    dir: PathBuf,
    path: PathBuf,
    text: String,
    /// Only when there is no version yet.
    first_only: bool,
    /// Gets the file that holds the version (none: the text is too big).
    reply: Option<mpsc::Sender<Option<PathBuf>>>,
}

/// The versions still to be written, and whether a worker is at it.
static QUEUE: Mutex<(VecDeque<Version>, bool)> = Mutex::new((VecDeque::new(), false));
static FINISHED: Condvar = Condvar::new();
/// The first version that could not be kept, and why.
static FAILED: OnceLock<String> = OnceLock::new();

fn queue(v: Version) {
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    q.0.push_back(v);
    if q.1 {
        return;
    }
    q.1 = true;
    drop(q);
    let worker = std::thread::Builder::new().name("local history".into());
    if worker.spawn(write_queued).is_err() {
        write_queued();
    }
}

fn write_queued() {
    loop {
        let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(v) = q.0.pop_front() else {
            q.1 = false;
            FINISHED.notify_all();
            return;
        };
        drop(q);
        if v.first_only && !read_versions(&v.dir).is_empty() {
            continue;
        }
        let kept = keep(&v.dir, &v.text).unwrap_or_else(|e| {
            let name = v.path.display();
            FAILED.get_or_init(|| {
                format!("The Local History could not keep a version of {name}: {e}. Versions may be missing until this is put right.")
            });
            None
        });
        if let Some(reply) = v.reply {
            let _ = reply.send(kept);
        }
    }
}

/// Keeps the text of files another command is about to overwrite, on any thread.
#[derive(Clone)]
pub struct Keeper {
    base: Option<PathBuf>,
    exclude: String,
}

/// What a file held: its version in the history and how it is written, or (not kept there) its
/// bytes.
pub enum OldText {
    Version(PathBuf, textfile::TextFormat),
    Bytes(Vec<u8>),
}

impl Keeper {
    pub fn new(ide: &Ide) -> Keeper {
        Keeper {
            base: history_base(ide)
                .filter(|_| ide.feature_setting("history.enabled") != Some("false")),
            exclude: exclude(ide).to_string(),
        }
    }

    /// Keeps `bytes`, what `path` holds now, and waits until that is done.
    pub fn keep(&self, path: &Path, bytes: &[u8]) -> OldText {
        self.keep_version(path, bytes)
            .unwrap_or_else(|| OldText::Bytes(bytes.to_vec()))
    }

    fn keep_version(&self, path: &Path, bytes: &[u8]) -> Option<OldText> {
        let base = self
            .base
            .as_ref()
            .filter(|_| name_kept(&self.exclude, path))?;
        let d = textfile::decode(bytes);
        let exact = textfile::encode(&d.text, &d.format) == bytes;
        let (reply, kept) = mpsc::channel();
        queue(Version {
            dir: base.join(folder_name(path)),
            path: path.to_path_buf(),
            text: d.text,
            first_only: false,
            reply: Some(reply),
        });
        let file = kept.recv().ok()??;
        exact.then_some(OldText::Version(file, d.format))
    }
}

impl OldText {
    pub fn read(&self) -> std::io::Result<Vec<u8>> {
        match self {
            OldText::Version(file, format) => {
                std::fs::read_to_string(file).map(|t| textfile::encode(&t, format))
            }
            OldText::Bytes(b) => Ok(b.clone()),
        }
    }
}

/// Waits until every version queued so far is written.
fn finish() {
    let q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    drop(FINISHED.wait_while(q, |q| q.1));
}

impl HistoryFeature {
    /// Pick one of the active file's versions: compare it, or restore it.
    fn versions(&mut self, ide: &mut Ide, app: &mut App, i: usize, restore: bool) {
        let path = ide.docs[i].path.clone();
        let editor = ide.docs[i].editor;
        let now = app[editor].text();
        let Some((time, old)) = pick_version(ide, app, &path, &now, restore) else {
            return;
        };
        if restore {
            app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
                super::super::code::replace_text_undoably(ed, app, &old)
            });
            ide.set_status(
                app,
                format!(
                    "Restored the version of {} (Ctrl+Z undoes it).",
                    time_text(time)
                ),
            );
        } else {
            compare_version(ide, app, &path, time, old, now);
        }
    }

    /// Pick one of the versions of the form in the designer: compare it with the form as it would
    /// be saved now, or put it into the designer (unsaved, one undo step).
    fn form_versions(&mut self, ide: &mut Ide, app: &mut App, path: &Path, restore: bool) {
        let now = super::hotexit::form_file_text(ide, app).unwrap_or_default();
        let Some((time, old)) = pick_version(ide, app, path, &now, restore) else {
            return;
        };
        if !restore {
            return compare_version(ide, app, path, time, old, now);
        }
        let text = match crate::designer::inherit::prepare(app, path, &old) {
            Ok((text, _)) => text,
            Err(e) => return ide.set_status(app, format!("Could not restore that version: {e}")),
        };
        let msg = if ide.put_form_text(app, &text) {
            format!(
                "Restored the version of {} in the designer (Ctrl+Z undoes it; Save writes it).",
                time_text(time)
            )
        } else {
            "That version has an error: it is in the form's text tab.".to_string()
        };
        ide.set_status(app, msg);
    }
}

/// The file of the form in the designer, when its Design or text page is the active page.
fn shown_form(ide: &Ide, app: &App) -> Option<PathBuf> {
    ide.active_group(app)
        .and_then(|p| app.get::<PageControl>(p))
        .and_then(|p| p.active_page())
        .filter(|p| ide.is_designer_page(*p))?;
    let s = app.get::<DesignSurface>(ide.surface?)?;
    s.designer.file_name.clone().map(PathBuf::from)
}

/// Lets the user pick one of `path`'s versions, each described against `now`: its time and text.
fn pick_version(
    ide: &mut Ide,
    app: &mut App,
    path: &Path,
    now: &str,
    restore: bool,
) -> Option<(u64, String)> {
    let Some(dir) = history_dir(ide, path) else {
        ide.set_status(app, "The history needs the settings folder.");
        return None;
    };
    let all = versions_in(&dir);
    if all.is_empty() {
        ide.set_status(app, "No saved versions of this file yet.");
        return None;
    }
    let names: Vec<String> = all.iter().map(|(t, p)| describe(*t, p, now)).collect();
    let title = if restore {
        "Restore a Version"
    } else {
        "Compare with a Version"
    };
    let k = super::super::code::quick_pick_dialog(
        app,
        title,
        "Type to filter the versions",
        names,
        false,
    )?;
    match std::fs::read_to_string(&all[k].1) {
        Ok(old) => Some((all[k].0, old)),
        Err(_) => {
            ide.set_status(app, "Could not read that version.");
            None
        }
    }
}

fn compare_version(ide: &mut Ide, app: &mut App, path: &Path, time: u64, old: String, now: String) {
    let title = format!("{} ({} \u{2194} editor)", file_name(path), time_text(time));
    show_diff(ide, app, path, &title, old, now);
}

pub fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn show_diff(ide: &mut Ide, app: &mut App, path: &Path, title: &str, old: String, new: String) {
    ide.with_feature::<ScmFeature, _>(app, |f, ide, app| {
        f.open_diff(ide, app, path, title, old, new)
    });
}

/// The folder that holds every file's versions.
fn history_base(ide: &Ide) -> Option<PathBuf> {
    Some(
        ide.settings_file
            .clone()
            .or_else(super::super::settings::default_settings_file)?
            .parent()?
            .join("history"),
    )
}

/// The size the whole history may have (`history.max_mb`).
fn max_bytes(ide: &Ide) -> u64 {
    ide.feature_setting("history.max_mb")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_MAX_MB)
        .saturating_mul(1 << 20)
}

/// Whether the history keeps versions of `path`: it is on (`history.enabled`) and the name is not
/// excluded (`history.exclude`).
fn kept_name(ide: &Ide, path: &Path) -> bool {
    if ide.feature_setting("history.enabled") == Some("false") {
        return false;
    }
    name_kept(exclude(ide), path)
}

fn exclude(ide: &Ide) -> &str {
    ide.feature_setting("history.exclude")
        .unwrap_or(DEFAULT_EXCLUDE)
}

fn name_kept(exclude: &str, path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return true;
    };
    crate::designer::workspace::FileFilter::new("", exclude)
        .map(|f| f.allows(Path::new(name)))
        .unwrap_or(true)
}

/// Whether `path` is inside the project or one of the workspace's roots.
fn in_a_root(ide: &Ide, path: &Path) -> bool {
    ide.project_root
        .iter()
        .cloned()
        .chain(ide.roots().iter().map(|r| r.path.clone()))
        .any(|r| path.starts_with(r))
}

/// The text hashed for a path: lower-cased only on Windows (FEATA-22), where
/// paths are case-insensitive.
fn history_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// The folder of `path`'s versions (none without a settings folder).
pub fn history_dir(ide: &Ide, path: &Path) -> Option<PathBuf> {
    Some(history_base(ide)?.join(folder_name(path)))
}

fn folder_name(path: &Path) -> String {
    format!("{:016x}", fnv1a(&history_key(path)))
}

/// A hash that does not change between runs or versions of Rust.
pub fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The versions in `dir`: `(time in seconds, file)`, the newest first; with those still being
/// written.
pub fn versions_in(dir: &Path) -> Vec<(u64, PathBuf)> {
    finish();
    read_versions(dir)
}

fn read_versions(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let (t, n) = name.strip_suffix(".txt")?.split_once('-')?;
            Some((t.parse::<u64>().ok()?, n.parse::<u64>().ok()?, e.path()))
        })
        .collect();
    // Within one second the later one has the bigger number.
    v.sort_by_key(|x| std::cmp::Reverse((x.0, x.1)));
    v.into_iter().map(|(t, _, p)| (t, p)).collect()
}

/// Adds `text` as the newest version of `dir` (unless it is the same as
/// the newest) and drops the old ones.  Returns the file with the text (none: it is too big).
fn keep(dir: &Path, text: &str) -> std::io::Result<Option<PathBuf>> {
    if text.len() > MAX_BYTES {
        return Ok(None);
    }
    create_private_dir(dir)?;
    let all = read_versions(dir);
    if let Some((_, last)) = all.first()
        && std::fs::read_to_string(last).is_ok_and(|t| t == text)
    {
        return Ok(Some(last.clone()));
    }
    // Two saves in one second still make two versions.
    let t = now_secs();
    let n = all.iter().filter(|(x, _)| *x == t).count();
    let file = dir.join(format!("{t}-{n}.txt"));
    write_private(&file, text.as_bytes()).or_else(|_| {
        // (The prune at the start may have just taken the empty folder.)
        create_private_dir(dir)?;
        write_private(&file, text.as_bytes())
    })?;
    let cutoff = now_secs().saturating_sub(Duration::from_secs(DAYS * 86_400).as_secs());
    for (k, (time, p)) in read_versions(dir).into_iter().enumerate() {
        if k >= KEPT || time < cutoff {
            let _ = std::fs::remove_file(p);
        }
    }
    Ok(Some(file))
}

/// The folder, made readable by its owner only on Unix (the versions are plain text copies).
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(bytes)
}

/// Prunes the whole history: versions older than [`DAYS`] go, empty folders go, and when more than
/// `max_bytes` is left the oldest versions go first (FEATA-21).  Meant for a worker thread.
pub fn prune_all(base: &Path, max_bytes: u64) {
    let cutoff = now_secs().saturating_sub(DAYS * 86_400);
    let mut left: Vec<(u64, u64, PathBuf)> = Vec::new();
    let Ok(folders) = std::fs::read_dir(base) else {
        return;
    };
    for f in folders.flatten().filter(|f| f.path().is_dir()) {
        for (time, p) in read_versions(&f.path()) {
            if time < cutoff {
                let _ = std::fs::remove_file(&p);
            } else {
                let size = std::fs::metadata(&p).map_or(0, |m| m.len());
                left.push((time, size, p));
            }
        }
        // Only an empty folder goes (remove_dir fails on one that holds something).
        let _ = std::fs::remove_dir(f.path());
    }
    let mut total: u64 = left.iter().map(|x| x.1).sum();
    left.sort_by_key(|x| x.0);
    for (_, size, p) in left {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(size);
            if let Some(d) = p.parent() {
                let _ = std::fs::remove_dir(d);
            }
        }
    }
}

/// `2026-10-24 09:12:03`, local time.
pub fn time_text(secs: u64) -> String {
    let age = now_secs().saturating_sub(secs) as f64;
    let dt = ccl::datetime::DateTime::from_delphi(
        ccl::datetime::DateTime::now().to_delphi() - age / 86_400.0,
    );
    ccl::datetime::format("yyyy-mm-dd hh:nn:ss", dt)
}

/// A row of the version list: the time, how big, how many lines differ
/// from the editor's text.
pub fn describe(secs: u64, path: &Path, now: &str) -> String {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    // FEATA-23: no line diff (it ran for every version on the UI thread).
    let lines = old.lines().count();
    let same = if old == now {
        "same as the editor".to_string()
    } else {
        format!("{} KB", old.len().div_ceil(1024))
    };
    format!("{}   {lines} lines, {same}", time_text(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ticket id of the original fix: feat a22
    #[cfg(not(windows))]
    #[test]
    fn history_key_is_case_sensitive_off_windows() {
        assert_ne!(
            history_key(Path::new("/x/A.txt")),
            history_key(Path::new("/x/a.txt"))
        );
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs_history_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn versions_are_kept_newest_first_without_repeats() {
        let d = dir("keep");
        let first = keep(&d, "one").unwrap();
        assert_eq!(keep(&d, "one").unwrap(), first);
        keep(&d, "two").unwrap();
        let v = versions_in(&d);
        assert_eq!(v.len(), 2, "the same text is not a new version");
        assert_eq!(std::fs::read_to_string(&v[0].1).unwrap(), "two");
        assert_eq!(std::fs::read_to_string(&v[1].1).unwrap(), "one");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn queued_versions_are_written_in_order_before_the_end() {
        let d = dir("queue");
        for n in 0..20 {
            queue(Version {
                dir: d.clone(),
                path: "x".into(),
                text: format!("text {n}"),
                first_only: n % 5 == 4,
                reply: None,
            });
        }
        finish();
        let v: Vec<String> = read_versions(&d)
            .iter()
            .map(|(_, p)| std::fs::read_to_string(p).unwrap())
            .collect();
        let expected: Vec<String> = (0..20)
            .rev()
            .filter(|n| n % 5 != 4)
            .map(|n| format!("text {n}"))
            .collect();
        assert_eq!(v, expected);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_oldest_versions_go() {
        let d = dir("prune");
        for n in 0..KEPT + 5 {
            keep(&d, &format!("text {n}")).unwrap();
        }
        let v = versions_in(&d);
        assert_eq!(v.len(), KEPT);
        assert_eq!(
            std::fs::read_to_string(&v[0].1).unwrap(),
            format!("text {}", KEPT + 4)
        );
        // Old ones by age.
        std::fs::write(
            d.join(format!("{}-0.txt", now_secs() - (DAYS + 1) * 86_400)),
            "ancient",
        )
        .unwrap();
        keep(&d, "fresh").unwrap();
        assert!(
            !versions_in(&d)
                .iter()
                .any(|(_, p)| std::fs::read_to_string(p).is_ok_and(|t| t == "ancient"))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_folders_are_pruned_without_a_save() {
        // FEATA-21.
        let base = dir("prune_all");
        let (old, fresh) = (base.join("0000000000000001"), base.join("0000000000000002"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::write(
            old.join(format!("{}-0.txt", now_secs() - (DAYS + 1) * 86_400)),
            "ancient",
        )
        .unwrap();
        std::fs::write(fresh.join(format!("{}-0.txt", now_secs())), "new").unwrap();
        prune_all(&base, u64::MAX);
        assert!(!old.exists());
        assert!(fresh.exists());
        // Over the cap: the oldest version goes first.
        std::fs::write(fresh.join(format!("{}-0.txt", now_secs() - 10)), "older").unwrap();
        prune_all(&base, 4);
        assert_eq!(versions_in(&fresh).len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn excluded_names_are_not_kept() {
        assert!(!name_kept(DEFAULT_EXCLUDE, Path::new("/p/.env")));
        assert!(!name_kept(DEFAULT_EXCLUDE, Path::new("/p/.env.local")));
        assert!(!name_kept(DEFAULT_EXCLUDE, Path::new("/p/server.pem")));
        assert!(!name_kept(DEFAULT_EXCLUDE, Path::new("/home/u/id_rsa.pub")));
        assert!(name_kept(DEFAULT_EXCLUDE, Path::new("/p/main.rs")));
    }

    #[test]
    fn the_path_hash_is_stable() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn describing_a_missing_version_still_reports_a_line_count() {
        assert!(describe(now_secs(), Path::new("/no/such/version"), "x").contains("lines"));
    }
}
