//! The folder picker every widgetset without a good system dialog shows (the terminal, the Skia window, the text
//! widgetset), and the bookkeeping all widgetsets share: the recent folders of each dialog purpose, the pinned
//! favorites, and the single place where a chosen folder is recorded ([`run`]).
//!
//! [`FolderPickerModel`] holds everything but the pixels: the path entry line (typed or pasted; `~` and
//! environment variables expand), the folders it lists and completes, the favorites (home folders, drives and
//! mounts, the application's places, pins) and the recents.  The widgetsets map their keys and clicks to
//! [`Action`]s and paint the rows.  State persists through a [`FolderStore`]; the default one is a text file in
//! the application's configuration folder.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::app::App;

/// How many recent folders are kept (and shown) per list.
pub const MAX_RECENT: usize = 15;

/// What a folder dialog is asked for.
#[derive(Debug, Clone, Default)]
pub struct FolderDialogParams {
    pub title: String,
    /// The folder shown first (empty: the last one chosen for the purpose, else home).
    pub initial: String,
    /// Several folders may be chosen (where the widgetset can).
    pub multi: bool,
    /// Names what the folder is for ("open-project", "export"): recents and the system dialog's last folder are
    /// kept per purpose.  Empty: the generic one.
    pub purpose: String,
    /// Extra places for the navigation pane: the application's project roots, recent projects.
    pub places: Vec<String>,
}

impl FolderDialogParams {
    pub fn new(title: &str, initial: &str) -> FolderDialogParams {
        FolderDialogParams {
            title: title.to_string(),
            initial: initial.to_string(),
            ..FolderDialogParams::default()
        }
    }
}

// ---- persistent state -----------------------------------------------------------------------------------

/// Pins and recents, as persisted.  Paths are kept as text without a trailing separator.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderState {
    pub pins: Vec<String>,
    /// Every folder chosen, most recent first.
    pub recent: Vec<String>,
    /// The same per dialog purpose.
    pub by_purpose: BTreeMap<String, Vec<String>>,
}

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// `path` without a trailing separator (a root keeps it): the form recents and pins compare in.
pub fn normalize(path: &str) -> String {
    let t = path.trim().trim_end_matches(is_sep);
    if t.is_empty() || (cfg!(windows) && t.len() == 2 && t.ends_with(':')) {
        let sep = std::path::MAIN_SEPARATOR;
        return if t.is_empty() {
            sep.to_string()
        } else {
            format!("{t}{sep}")
        };
    }
    t.to_string()
}

fn push_front(list: &mut Vec<String>, path: &str) {
    list.retain(|p| p != path);
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT);
}

impl FolderState {
    /// `path` was chosen for `purpose`: first in both lists, no duplicates.
    pub fn record(&mut self, purpose: &str, path: &str) {
        let path = normalize(path);
        push_front(&mut self.recent, &path);
        if !purpose.is_empty() {
            push_front(
                self.by_purpose.entry(purpose.to_string()).or_default(),
                &path,
            );
        }
    }

    /// Pins `path`, or unpins it when it is pinned; `true` when it is pinned now.
    pub fn toggle_pin(&mut self, path: &str) -> bool {
        let path = normalize(path);
        let was = self.pins.len();
        self.pins.retain(|p| *p != path);
        if self.pins.len() == was {
            self.pins.push(path);
            return true;
        }
        false
    }

    /// The recents of `purpose` first, then the others, no duplicates.
    pub fn recents_for(&self, purpose: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let own = self.by_purpose.get(purpose).into_iter().flatten();
        for p in own.chain(&self.recent) {
            if !out.contains(p) {
                out.push(p.clone());
            }
        }
        out.truncate(MAX_RECENT);
        out
    }

    /// One line per entry: `pin<TAB>path`, `recent<TAB>path`, `recent:purpose<TAB>path`.
    pub fn to_text(&self) -> String {
        let line = |kind: &str, p: &String| format!("{kind}\t{p}\n");
        let mut s: String = self.pins.iter().map(|p| line("pin", p)).collect();
        s.extend(self.recent.iter().map(|p| line("recent", p)));
        for (purpose, list) in &self.by_purpose {
            s.extend(list.iter().map(|p| line(&format!("recent:{purpose}"), p)));
        }
        s
    }

    pub fn from_text(text: &str) -> FolderState {
        let mut st = FolderState::default();
        for (kind, path) in text.lines().filter_map(|l| l.split_once('\t')) {
            let path = normalize(path);
            match kind {
                "pin" if !st.pins.contains(&path) => st.pins.push(path),
                "recent" if !st.recent.contains(&path) => st.recent.push(path),
                _ => {
                    if let Some(p) = kind.strip_prefix("recent:") {
                        let l = st.by_purpose.entry(p.to_string()).or_default();
                        if !l.contains(&path) {
                            l.push(path);
                        }
                    }
                }
            }
        }
        st.recent.truncate(MAX_RECENT);
        st.by_purpose
            .values_mut()
            .for_each(|l| l.truncate(MAX_RECENT));
        st
    }
}

/// Where [`FolderState`] lives between runs.
pub trait FolderStore {
    fn load(&self) -> FolderState;
    fn save(&self, state: &FolderState);
}

/// State in a text file; unreadable or unwritable files act as empty and ignore the write.
pub struct FileStore(pub PathBuf);

impl FolderStore for FileStore {
    fn load(&self) -> FolderState {
        std::fs::read_to_string(&self.0)
            .map(|t| FolderState::from_text(&t))
            .unwrap_or_default()
    }
    fn save(&self, state: &FolderState) {
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.0, state.to_text());
    }
}

/// State in memory only (tests, the scripted widgetsets).
#[derive(Default)]
pub struct MemoryStore(RefCell<FolderState>);

impl FolderStore for MemoryStore {
    fn load(&self) -> FolderState {
        self.0.borrow().clone()
    }
    fn save(&self, state: &FolderState) {
        *self.0.borrow_mut() = state.clone();
    }
}

thread_local! {
    static STORE: RefCell<Option<Rc<dyn FolderStore>>> = const { RefCell::new(None) };
}

/// The store of this (the UI) thread: `folders.txt` in the application's configuration folder unless
/// [`set_store`] chose another.
pub fn store() -> Rc<dyn FolderStore> {
    STORE.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(|| {
                let path = crate::extra::appstorage::get_app_config_dir(false).join("folders.txt");
                Rc::new(FileStore(path))
            })
            .clone()
    })
}

/// Keeps pins and recents in memory for this thread: the widgetsets that only run scripts and tests use it, so
/// they do not write the user's configuration folder.
pub fn use_memory_store() {
    set_store(Rc::new(MemoryStore::default()));
}

pub fn set_store(store: Rc<dyn FolderStore>) {
    STORE.with(|s| *s.borrow_mut() = Some(store));
}

/// Records `paths` as chosen for `purpose`.
pub fn record_chosen(purpose: &str, paths: &[String]) {
    let store = store();
    let mut state = store.load();
    paths.iter().for_each(|p| state.record(purpose, p));
    store.save(&state);
}

/// Where a system dialog opens for `params`: the start folder, else the newest recent one of the purpose (still
/// there), else home.
pub fn start_folder(params: &FolderDialogParams) -> Option<PathBuf> {
    FolderPickerModel::open(params).current_folder()
}

/// The folders a system dialog gets in its navigation pane besides its own: the application's places, then the
/// recent folders of the purpose that are still there.
pub fn side_places(params: &FolderDialogParams) -> Vec<PathBuf> {
    let recent = FolderPickerModel::open(params).recents();
    let mut out: Vec<PathBuf> = Vec::new();
    let places = params.places.iter().map(PathBuf::from);
    for p in places.chain(
        recent
            .into_iter()
            .filter(|r| r.exists)
            .take(5)
            .map(|r| r.path),
    ) {
        if p.is_dir() && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Shows the widgetset's folder dialog and records what was chosen: the one path every caller (the
/// `SelectDirectoryDialog` component, `SelectDirectory`, the directory edit) goes through.
pub fn run(app: &mut App, params: &FolderDialogParams) -> Option<Vec<String>> {
    let chosen = app
        .with_ws(|app, ws| ws.select_folder(app, params))
        .filter(|d| !d.is_empty())?;
    record_chosen(&params.purpose, &chosen);
    Some(chosen)
}

/// A GUID made of `purpose` (the same text, the same GUID): the client GUID under which Windows remembers the last
/// folder of a dialog purpose.
pub fn purpose_guid(purpose: &str) -> (u32, u16, u16, [u8; 8]) {
    let fnv = |seed: u64| {
        purpose.bytes().fold(seed, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    };
    let (a, b) = (
        fnv(0xcbf2_9ce4_8422_2325),
        fnv(0x8422_2325_cbf2_9ce4).rotate_left(17),
    );
    (
        a as u32,
        (a >> 32) as u16,
        (a >> 48) as u16,
        b.to_le_bytes(),
    )
}

// ---- path text ------------------------------------------------------------------------------------------

/// Looks up an environment variable.
pub type Vars<'a> = &'a dyn Fn(&str) -> Option<String>;

pub fn system_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The user's home folder.
pub fn home_dir(vars: Vars) -> Option<PathBuf> {
    vars("HOME")
        .or_else(|| vars("USERPROFILE"))
        .map(PathBuf::from)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `text` with a leading `~` and `$NAME`, `${NAME}` and `%NAME%` replaced (unknown names stay as typed).
pub fn expand(text: &str, vars: Vars) -> String {
    let text = text.trim();
    let tilde = text
        .strip_prefix('~')
        .filter(|rest| rest.is_empty() || rest.starts_with(is_sep))
        .and_then(|rest| home_dir(vars).map(|h| format!("{}{rest}", h.to_string_lossy())));
    let text = tilde.as_deref().unwrap_or(text);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let end = match c {
            '$' if chars.get(i + 1) == Some(&'{') => chars[i + 2..]
                .iter()
                .position(|&c| c == '}')
                .map(|n| (i + 2, i + 2 + n, i + 3 + n)),
            '$' => {
                let n = chars[i + 1..]
                    .iter()
                    .take_while(|&&c| is_name_char(c))
                    .count();
                (n > 0).then_some((i + 1, i + 1 + n, i + 1 + n))
            }
            '%' => chars[i + 1..]
                .iter()
                .position(|&c| c == '%')
                .filter(|&n| n > 0 && chars[i + 1..i + 1 + n].iter().all(|&c| is_name_char(c)))
                .map(|n| (i + 1, i + 1 + n, i + 2 + n)),
            _ => None,
        };
        let value = end.and_then(|(a, b, _)| vars(&chars[a..b].iter().collect::<String>()));
        match (end, value) {
            (Some((_, _, next)), Some(v)) => {
                out.push_str(&v);
                i = next;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// `text` split after its last separator: the folder part and the name being typed.
fn split_entry(text: &str) -> (&str, &str) {
    match text.rfind(is_sep) {
        Some(i) => text.split_at(i + 1),
        None => ("", text),
    }
}

/// The names of the folders in `dir` that start with `prefix` (any case); hidden ones only when the prefix starts
/// with a dot.  Sorted without regard to case.
pub fn subfolders(dir: &Path, prefix: &str) -> Vec<String> {
    let want = prefix.to_lowercase();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            (!n.starts_with('.') || prefix.starts_with('.')) && n.to_lowercase().starts_with(&want)
        })
        .collect();
    names.sort_by_cached_key(|n| n.to_lowercase());
    names
}

/// The longest start all of `names` share (any case; the first name's spelling).
fn common_prefix(names: &[String]) -> String {
    let first = names.first().map(String::as_str).unwrap_or("");
    let n = names.iter().skip(1).fold(first.chars().count(), |n, name| {
        first
            .chars()
            .zip(name.chars())
            .take(n)
            .take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
            .count()
    });
    first.chars().take(n).collect()
}

/// A string of the picker in the UI culture (CCL's built-in translations).
pub fn t(english: &str) -> String {
    crate::bstr!(english).to_string()
}

/// What the path entry holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validation {
    Empty,
    /// An existing folder.
    Folder(PathBuf),
    Missing,
    /// A file, not a folder.
    NotFolder,
}

impl Validation {
    /// The hint under the path entry.
    pub fn message(&self) -> String {
        t(match self {
            Validation::Empty => "Type or paste a folder path",
            Validation::Folder(_) => "Enter chooses this folder",
            Validation::Missing => "That folder does not exist",
            Validation::NotFolder => "That is a file, not a folder",
        })
    }
}

// ---- the model ------------------------------------------------------------------------------------------

/// One row of the favorites or recents list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub path: PathBuf,
    /// The folder is there (missing ones are dimmed and refuse to open).
    pub exists: bool,
    /// A pin of the user (they can be unpinned).
    pub pinned: bool,
}

/// Which part of the dialog has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Path,
    Favorites,
    Recent,
}

/// What the keys and the mouse do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Typed or pasted text for the path entry.
    Insert(String),
    Backspace,
    /// Ctrl+Backspace: back to the previous separator.
    BackWord,
    /// Empties the entry.
    Clear,
    /// Tab: completes the typed name, or opens the highlighted folder.
    Complete,
    Up,
    Down,
    /// Enter.
    Accept,
    /// Alt+Up: the parent folder.
    Parent,
    /// Ctrl+D: pins or unpins (the highlighted favorite or recent, else the folder shown).
    Pin,
    Focus(Focus),
    /// A click on a folder of the list.
    SelectFolder(usize),
    /// A double click on a folder of the list: open it.
    OpenFolder(usize),
    SelectFavorite(usize),
    /// Goes to the favorite.
    OpenFavorite(usize),
    SelectRecent(usize),
    /// Chooses the recent folder.
    OpenRecent(usize),
}

/// What an [`Action`] led to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Chosen(String),
}

pub struct FolderPickerModel {
    store: Rc<dyn FolderStore>,
    state: FolderState,
    purpose: String,
    places: Vec<PathBuf>,
    home: Option<PathBuf>,
    drives: Vec<PathBuf>,
    vars: fn(&str) -> Option<String>,
    entry: String,
    focus: Focus,
    /// The highlighted folder of the list; `highlighted` once the user moved it (Enter then chooses it).
    pub list_sel: usize,
    highlighted: bool,
    pub favorite_sel: usize,
    pub recent_sel: usize,
    status: String,
}

/// The drives (Windows) or mounts (`/`, `/mnt/*`) shown among the favorites.
pub fn drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        ('C'..='Z')
            .map(|d| PathBuf::from(format!("{d}:\\")))
            .filter(|p| p.exists())
            .collect()
    }
    #[cfg(not(windows))]
    {
        let mounts = if cfg!(target_os = "macos") {
            "/Volumes"
        } else {
            "/mnt"
        };
        let mut v = vec![PathBuf::from("/")];
        v.extend(
            subfolders(Path::new(mounts), "")
                .into_iter()
                .map(|n| Path::new(mounts).join(n)),
        );
        v
    }
}

impl FolderPickerModel {
    /// A picker for `params` on the global store and the process environment.
    pub fn open(params: &FolderDialogParams) -> FolderPickerModel {
        FolderPickerModel::with(params, store(), system_var, drives())
    }

    pub fn with(
        params: &FolderDialogParams,
        store: Rc<dyn FolderStore>,
        vars: fn(&str) -> Option<String>,
        drives: Vec<PathBuf>,
    ) -> FolderPickerModel {
        let state = store.load();
        let home = home_dir(&vars);
        let mut m = FolderPickerModel {
            store,
            purpose: params.purpose.clone(),
            places: params.places.iter().map(PathBuf::from).collect(),
            home,
            drives,
            vars,
            entry: String::new(),
            focus: Focus::Path,
            list_sel: 0,
            highlighted: false,
            favorite_sel: 0,
            recent_sel: 0,
            status: String::new(),
            state,
        };
        let start = Some(PathBuf::from(&params.initial))
            .filter(|p| !params.initial.is_empty() && p.is_dir())
            .or_else(|| m.recents().into_iter().find(|r| r.exists).map(|r| r.path))
            .or_else(|| m.home.clone().filter(|h| h.is_dir()))
            .unwrap_or_else(|| PathBuf::from(normalize("")));
        m.set_entry_folder(&start);
        m
    }

    /// The folder of the list the user moved to (Enter chooses it).
    pub fn list_highlight(&self) -> Option<usize> {
        self.highlighted.then_some(self.list_sel)
    }

    pub fn entry(&self) -> &str {
        &self.entry
    }
    pub fn focus(&self) -> Focus {
        self.focus
    }
    /// The message of the last action (an error, a pin), else the live validation of the entry.
    pub fn status(&self) -> String {
        if self.status.is_empty() {
            self.validation().message()
        } else {
            self.status.clone()
        }
    }

    fn expanded(&self) -> String {
        expand(&self.entry, &self.vars)
    }

    fn set_entry_folder(&mut self, dir: &Path) {
        let mut s = dir.to_string_lossy().into_owned();
        if !s.ends_with(is_sep) {
            s.push(std::path::MAIN_SEPARATOR);
        }
        self.set_entry(s);
    }

    fn set_entry(&mut self, text: String) {
        self.entry = text;
        self.list_sel = 0;
        self.highlighted = false;
        self.status.clear();
    }

    pub fn validation(&self) -> Validation {
        let e = self.expanded();
        if e.is_empty() {
            return Validation::Empty;
        }
        let p = PathBuf::from(&e);
        if p.is_dir() {
            Validation::Folder(p)
        } else if p.exists() {
            Validation::NotFolder
        } else {
            Validation::Missing
        }
    }

    /// The folder the list shows and the name filtering it.
    fn dir_and_prefix(&self) -> (PathBuf, String) {
        let e = self.expanded();
        let (dir, prefix) = split_entry(&e);
        (PathBuf::from(dir), prefix.to_string())
    }

    /// The folder the entry names, else the one it is inside.
    pub fn current_folder(&self) -> Option<PathBuf> {
        match self.validation() {
            Validation::Folder(p) => Some(p),
            _ => Some(self.dir_and_prefix().0).filter(|d| d.is_dir()),
        }
    }

    /// The rows of the folder list: `..` first (unless the entry filters), then the matching folders.
    pub fn folders(&self) -> Vec<String> {
        let (dir, prefix) = self.dir_and_prefix();
        if dir.as_os_str().is_empty() {
            return Vec::new();
        }
        let up = prefix.is_empty() && dir.parent().is_some();
        up.then(|| "..".to_string())
            .into_iter()
            .chain(subfolders(&dir, &prefix))
            .collect()
    }

    fn row(&self, label: String, path: PathBuf, pinned: bool) -> Row {
        let exists = path.is_dir();
        Row {
            label,
            path,
            exists,
            pinned,
        }
    }

    fn label_of(path: &Path) -> String {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned())
    }

    /// Home folders, the application's places, the pins, then the drives or mounts.
    pub fn favorites(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        let add = |rows: &mut Vec<Row>, row: Row| {
            if !rows.iter().any(|r| {
                normalize(&r.path.to_string_lossy()) == normalize(&row.path.to_string_lossy())
            }) {
                rows.push(row);
            }
        };
        if let Some(h) = &self.home {
            add(&mut rows, self.row("Home".into(), h.clone(), false));
            for n in ["Desktop", "Documents", "Downloads"] {
                let p = h.join(n);
                if p.is_dir() {
                    add(&mut rows, self.row(n.into(), p, false));
                }
            }
        }
        for p in &self.places {
            add(&mut rows, self.row(Self::label_of(p), p.clone(), false));
        }
        for p in &self.state.pins {
            let path = PathBuf::from(p);
            add(&mut rows, self.row(Self::label_of(&path), path, true));
        }
        for d in &self.drives {
            add(
                &mut rows,
                self.row(d.to_string_lossy().into_owned(), d.clone(), false),
            );
        }
        rows
    }

    /// The recent folders of the purpose first, then the rest; the missing ones are marked.
    pub fn recents(&self) -> Vec<Row> {
        self.state
            .recents_for(&self.purpose)
            .into_iter()
            .map(|p| self.row(p.clone(), PathBuf::from(p), false))
            .collect()
    }

    fn save(&self) {
        self.store.save(&self.state);
    }

    fn step(&mut self, down: bool) {
        let len = match self.focus {
            Focus::Path => self.folders().len(),
            Focus::Favorites => self.favorites().len(),
            Focus::Recent => self.recents().len(),
        };
        let sel = match self.focus {
            Focus::Path => &mut self.list_sel,
            Focus::Favorites => &mut self.favorite_sel,
            Focus::Recent => &mut self.recent_sel,
        };
        *sel = if down {
            (*sel + 1).min(len.saturating_sub(1))
        } else {
            sel.saturating_sub(1)
        };
        self.highlighted = self.highlighted || self.focus == Focus::Path;
        self.status.clear();
    }

    /// The path of the highlighted row of the folder list (`..` is the parent of the folder shown).
    fn listed(&self, i: usize) -> Option<PathBuf> {
        let (dir, _) = self.dir_and_prefix();
        let name = self.folders().get(i)?.clone();
        Some(if name == ".." {
            dir.parent()?.to_path_buf()
        } else {
            dir.join(name)
        })
    }

    fn go(&mut self, dir: &Path) {
        self.set_entry_folder(dir);
        self.focus = Focus::Path;
    }

    fn complete(&mut self) {
        if self.highlighted
            && let Some(p) = self.listed(self.list_sel)
        {
            return self.go(&p);
        }
        let e = self.expanded();
        // `~` and variables turn into the path once a separator follows.
        if !self.entry.contains(is_sep) && e.contains(is_sep) {
            self.entry = e;
        }
        let (typed_dir, typed) = {
            let (d, t) = split_entry(&self.entry);
            (d.to_string(), t.to_string())
        };
        let (dir, _) = self.dir_and_prefix();
        let names = subfolders(&dir, &typed);
        let sep = std::path::MAIN_SEPARATOR;
        match names.as_slice() {
            [] => {}
            [one] => self.set_entry(format!("{typed_dir}{one}{sep}")),
            many => {
                let common = common_prefix(many);
                if common.chars().count() > typed.chars().count() {
                    self.set_entry(format!("{typed_dir}{common}"));
                }
            }
        }
    }

    fn accept(&mut self) -> Outcome {
        match self.focus {
            Focus::Favorites => {
                match self.favorites().get(self.favorite_sel).cloned() {
                    Some(r) if r.exists => self.go(&r.path),
                    Some(_) => self.status = t("That folder is not there any more"),
                    None => {}
                }
                Outcome::Pending
            }
            Focus::Recent => match self.recents().get(self.recent_sel) {
                Some(r) if r.exists => Outcome::Chosen(r.path.to_string_lossy().into_owned()),
                Some(_) => {
                    self.status = t("That folder is not there any more");
                    Outcome::Pending
                }
                None => Outcome::Pending,
            },
            Focus::Path => {
                if self.highlighted
                    && let Some(p) = self.listed(self.list_sel)
                {
                    if self.folders().get(self.list_sel).is_some_and(|n| n == "..") {
                        self.go(&p);
                        return Outcome::Pending;
                    }
                    return Outcome::Chosen(p.to_string_lossy().into_owned());
                }
                match self.validation() {
                    Validation::Folder(p) => Outcome::Chosen(normalize(&p.to_string_lossy())),
                    other => {
                        self.status = other.message();
                        Outcome::Pending
                    }
                }
            }
        }
    }

    fn pin(&mut self) {
        let target = match self.focus {
            Focus::Favorites => self
                .favorites()
                .get(self.favorite_sel)
                .map(|r| r.path.clone()),
            Focus::Recent => self.recents().get(self.recent_sel).map(|r| r.path.clone()),
            Focus::Path => self.current_folder(),
        };
        let Some(p) = target else { return };
        let text = p.to_string_lossy().into_owned();
        let system = self
            .favorites()
            .iter()
            .any(|r| !r.pinned && normalize(&r.path.to_string_lossy()) == normalize(&text));
        self.status = if system {
            t("Already a favorite")
        } else if self.state.toggle_pin(&text) {
            format!("{} {}", t("Pinned"), Self::label_of(&p))
        } else {
            format!("{} {}", t("Unpinned"), Self::label_of(&p))
        };
        self.save();
        let n = self.favorites().len();
        self.favorite_sel = self.favorite_sel.min(n.saturating_sub(1));
    }

    pub fn apply(&mut self, action: Action) -> Outcome {
        match action {
            Action::Insert(text) => {
                self.focus = Focus::Path;
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                let entry = std::mem::take(&mut self.entry) + &text;
                self.set_entry(entry);
            }
            Action::Backspace => {
                self.focus = Focus::Path;
                let mut e = std::mem::take(&mut self.entry);
                e.pop();
                self.set_entry(e);
            }
            Action::BackWord => {
                let e = self.entry.trim_end_matches(is_sep);
                let cut = e.rfind(is_sep).map_or(0, |i| i + 1);
                let e = e[..cut].to_string();
                self.focus = Focus::Path;
                self.set_entry(e);
            }
            Action::Clear => self.set_entry(String::new()),
            Action::Complete => {
                self.focus = Focus::Path;
                self.complete();
            }
            Action::Up => self.step(false),
            Action::Down => self.step(true),
            Action::Accept => return self.accept(),
            Action::Parent => {
                if let Some(p) = self
                    .current_folder()
                    .and_then(|d| d.parent().map(Path::to_path_buf))
                {
                    self.go(&p);
                }
            }
            Action::Pin => self.pin(),
            Action::Focus(f) => self.focus = f,
            Action::SelectFolder(i) => {
                self.focus = Focus::Path;
                self.list_sel = i.min(self.folders().len().saturating_sub(1));
                self.highlighted = true;
            }
            Action::OpenFolder(i) => {
                if let Some(p) = self.listed(i) {
                    self.go(&p);
                }
            }
            Action::SelectFavorite(i) => {
                self.focus = Focus::Favorites;
                self.favorite_sel = i.min(self.favorites().len().saturating_sub(1));
            }
            Action::OpenFavorite(i) => {
                self.favorite_sel = i;
                self.focus = Focus::Favorites;
                return self.accept();
            }
            Action::SelectRecent(i) => {
                self.focus = Focus::Recent;
                self.recent_sel = i.min(self.recents().len().saturating_sub(1));
            }
            Action::OpenRecent(i) => {
                self.recent_sel = i;
                self.focus = Focus::Recent;
                return self.accept();
            }
        }
        Outcome::Pending
    }

    /// Keeps `list_sel` inside the list after the entry changed under it.
    pub fn clamp(&mut self) {
        self.list_sel = self.list_sel.min(self.folders().len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_vars(name: &str) -> Option<String> {
        (name == "HOME").then(|| "/home/u".to_string())
    }

    /// `proj/{alpha,alpine,beta,.hidden}` and a file `proj/file.txt` in a fresh temp folder.
    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fp_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for n in ["alpha", "alpine", "beta", ".hidden"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        std::fs::write(d.join("file.txt"), "").unwrap();
        d
    }

    fn picker(initial: &Path, store: Rc<dyn FolderStore>) -> FolderPickerModel {
        let params = FolderDialogParams {
            initial: initial.to_string_lossy().into(),
            purpose: "p".into(),
            ..Default::default()
        };
        FolderPickerModel::with(&params, store, no_vars, Vec::new())
    }

    fn type_text(m: &mut FolderPickerModel, s: &str) {
        m.apply(Action::Insert(s.into()));
    }

    #[test]
    fn expands_tilde_and_variables() {
        let vars = |n: &str| match n {
            "HOME" => Some("/home/u".to_string()),
            "WORK" => Some("/w".to_string()),
            _ => None,
        };
        assert_eq!(expand("~", &vars), "/home/u");
        assert_eq!(expand("~/code", &vars), "/home/u/code");
        assert_eq!(expand("~other/x", &vars), "~other/x");
        assert_eq!(expand("$WORK/a", &vars), "/w/a");
        assert_eq!(expand("${WORK}x/a", &vars), "/wx/a");
        assert_eq!(expand("%WORK%/a", &vars), "/w/a");
        assert_eq!(expand("$NOPE/a", &vars), "$NOPE/a");
        assert_eq!(expand("100%", &vars), "100%");
    }

    #[test]
    fn recents_keep_order_without_duplicates_and_a_limit() {
        let mut s = FolderState::default();
        s.record("a", "/x/one");
        s.record("b", "/x/two/");
        s.record("a", "/x/one");
        assert_eq!(s.recent, ["/x/one", "/x/two"]);
        assert_eq!(s.recents_for("b"), ["/x/two", "/x/one"]);
        assert_eq!(s.recents_for("a"), ["/x/one", "/x/two"]);
        (0..40).for_each(|i| s.record("a", &format!("/n/{i}")));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], "/n/39");
    }

    #[test]
    fn state_round_trips_through_text_and_a_file() {
        let mut s = FolderState::default();
        s.record("open", "/a/b");
        s.record("", "/c");
        s.toggle_pin("/pinned/");
        assert_eq!(FolderState::from_text(&s.to_text()), s);
        let dir = std::env::temp_dir().join(format!("ccl-folder-picker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("store.txt");
        let store = FileStore(file.clone());
        store.save(&s);
        assert_eq!(store.load(), s);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            FileStore(PathBuf::from("/no/such/dir/x")).load(),
            FolderState::default()
        );
    }

    #[test]
    fn a_purpose_has_its_own_stable_guid() {
        assert_eq!(purpose_guid("open"), purpose_guid("open"));
        assert_ne!(purpose_guid("open"), purpose_guid("export"));
        assert_ne!(purpose_guid("open"), purpose_guid(""));
    }

    #[test]
    fn pins_toggle() {
        let mut s = FolderState::default();
        assert!(s.toggle_pin("/a/"));
        assert_eq!(s.pins, ["/a"]);
        assert!(!s.toggle_pin("/a"));
        assert!(s.pins.is_empty());
    }

    #[test]
    fn the_entry_lists_and_filters_folders_and_hides_dot_folders() {
        let d = tree("list");
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        assert_eq!(m.folders(), ["..", "alpha", "alpine", "beta"]);
        type_text(&mut m, "al");
        assert_eq!(m.folders(), ["alpha", "alpine"]);
        type_text(&mut m, "x");
        assert!(m.folders().is_empty());
        assert_eq!(m.validation(), Validation::Missing);
    }

    #[test]
    fn tab_completes_the_common_start_then_the_single_match() {
        let d = tree("tab");
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        type_text(&mut m, "a");
        m.apply(Action::Complete);
        assert!(m.entry().ends_with("alp"), "{}", m.entry());
        type_text(&mut m, "h");
        m.apply(Action::Complete);
        assert!(
            m.entry()
                .ends_with(&format!("alpha{}", std::path::MAIN_SEPARATOR)),
            "{}",
            m.entry()
        );
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Chosen(d.join("alpha").to_string_lossy().into())
        );
    }

    #[test]
    fn typed_paths_validate_and_tilde_counts() {
        let d = tree("val");
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        m.apply(Action::Clear);
        assert_eq!(m.validation(), Validation::Empty);
        assert_eq!(m.apply(Action::Accept), Outcome::Pending);
        type_text(&mut m, &d.join("file.txt").to_string_lossy());
        assert_eq!(m.validation(), Validation::NotFolder);
        m.apply(Action::Clear);
        type_text(&mut m, "~/nowhere");
        assert_eq!(m.validation(), Validation::Missing);
        assert_eq!(m.apply(Action::Accept), Outcome::Pending);
        assert_eq!(m.status(), t("That folder does not exist"));
        m.apply(Action::Clear);
        type_text(&mut m, &d.to_string_lossy());
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Chosen(d.to_string_lossy().into())
        );
    }

    #[test]
    fn the_highlighted_folder_is_chosen_and_dot_dot_goes_up() {
        let d = tree("hl");
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        m.apply(Action::Down);
        m.apply(Action::Down);
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Chosen(d.join("alpine").to_string_lossy().into())
        );
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        m.apply(Action::Down);
        m.apply(Action::Up);
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Pending,
            "`..` opens the parent"
        );
        assert!(
            m.folders()
                .iter()
                .any(|n| n == d.file_name().unwrap().to_str().unwrap())
        );
        m.apply(Action::Parent);
        assert_ne!(m.current_folder(), Some(d.parent().unwrap().to_path_buf()));
    }

    #[test]
    fn favorites_hold_places_and_pins_and_recents_dim_missing_folders() {
        let d = tree("fav");
        let gone = d.join("gone");
        let store = Rc::new(MemoryStore::default());
        let mut st = FolderState::default();
        st.record("p", &d.join("beta").to_string_lossy());
        st.record("p", &gone.to_string_lossy());
        st.toggle_pin(&d.join("alpha").to_string_lossy());
        store.save(&st);
        let params = FolderDialogParams {
            purpose: "p".into(),
            places: vec![d.to_string_lossy().into()],
            ..Default::default()
        };
        let mut m =
            FolderPickerModel::with(&params, store.clone(), no_vars, vec![PathBuf::from("/")]);
        let fav = m.favorites();
        let names: Vec<&str> = fav.iter().map(|r| r.label.as_str()).collect();
        assert!(names.ends_with(&["alpha", "/"]), "{names:?}");
        assert!(fav.iter().any(|r| r.pinned && r.label == "alpha"));
        let rec = m.recents();
        assert_eq!((rec[0].exists, rec[1].exists), (false, true), "{rec:?}");
        // The start folder is the newest recent that is still there.
        assert_eq!(m.current_folder(), Some(d.join("beta")));
        m.apply(Action::Focus(Focus::Recent));
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Pending,
            "missing: refused"
        );
        m.apply(Action::Down);
        assert_eq!(
            m.apply(Action::Accept),
            Outcome::Chosen(d.join("beta").to_string_lossy().into())
        );
    }

    #[test]
    fn pin_and_unpin_persist() {
        let d = tree("pin");
        let store: Rc<dyn FolderStore> = Rc::new(MemoryStore::default());
        let mut m = picker(&d.join("beta"), store.clone());
        m.apply(Action::Pin);
        assert_eq!(store.load().pins, [d.join("beta").to_string_lossy()]);
        assert!(m.favorites().iter().any(|r| r.pinned));
        let mut again = picker(&d, store.clone());
        let at = again.favorites().iter().position(|r| r.pinned).unwrap();
        again.apply(Action::SelectFavorite(at));
        again.apply(Action::Pin);
        assert!(store.load().pins.is_empty());
    }

    #[test]
    fn back_word_cuts_a_component() {
        let d = tree("go");
        let mut m = picker(&d, Rc::new(MemoryStore::default()));
        m.apply(Action::Clear);
        type_text(&mut m, &format!("{}/beta/", d.to_string_lossy()));
        m.apply(Action::BackWord);
        assert_eq!(m.entry(), format!("{}/", d.to_string_lossy()));
    }
}
