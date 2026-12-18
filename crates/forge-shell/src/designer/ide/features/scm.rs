//! Source control (git): the Source Control pane (a header with the
//! branch, ahead/behind and Sync/Pull/Push/Fetch; the commit box with a
//! counter, Amend, Sign Off and Commit & Push; changes grouped as
//! conflicts, staged, changed and untracked, as a list or by folder, with
//! a filter and per-file actions on hover), the status line (results,
//! progress, explained errors), the branch in the status bar and its
//! switcher, diff tabs (side by side or inline, read-only, with change
//! navigation and hunk stage/revert), change bars in the editor's gutter
//! and overview ruler, conflict markers with Accept Current / Incoming /
//! Both above them, blame as ghost text, file history and the commit graph
//! (the Git page), and "Initialize Repository" when the project is not in
//! one.
//!
//! Git runs through its command line ([`crate::vcs::git`]) on worker
//! threads; the pane hears back through [`features::with_feature`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::*;
use crate::vcs::conflict::{self, Take};
use crate::vcs::diff::{self, ChangeKind, Hunk};
use crate::vcs::errors::{self, Fix};
use crate::vcs::git::{self, BlameLine, Commit, FileStatus, Git, Status};
use crate::vcs::graph::{self, GraphRow};
use crate::vcs::ops::{CommitFile, Reset, Stash};
use crate::vcs::patch;
use ccl::extra::TextPos;
use ccl::graphics::{Canvas, PenStyle};
use ccl::messages::MouseArgs;
use ccl::ownerdraw::DrawItemArgs;
use ccl::stdctrls::{Label, ListBoxStyle};
mod actions;
mod blame;
mod branches;
mod conflicts;
mod diff_tabs;
mod line_ops;
pub use line_ops::LineOp;
mod log;
mod pane;
#[cfg(test)]
mod tests;

/// The Source Control pane (docked right, beside Projects).
pub const PAGE: &str = "scm";
/// The Git page in the bottom pane (log, history, command output).
pub const LOG_PAGE: &str = "git";
/// Decoration layers: change bars, blame, conflict actions.
pub const LAYER: &str = "git";
pub const BLAME_LAYER: &str = "git.blame";
pub const CONFLICT_LAYER: &str = "git.conflicts";
/// The status bar item (the branch).
pub const STATUS: &str = "git";

const SHOW: &str = "Git.ShowChanges";
const COMMIT: &str = "Git.Commit";
const COMMIT_PUSH: &str = "Git.CommitAndPush";
const STAGE_ALL: &str = "Git.StageAll";
const UNSTAGE_ALL: &str = "Git.UnstageAll";
const DISCARD_ALL: &str = "Git.DiscardAll";
const REFRESH: &str = "Git.Refresh";
const SYNC: &str = "Git.Sync";
const PULL: &str = "Git.Pull";
const PUSH: &str = "Git.Push";
const FETCH: &str = "Git.Fetch";
const PUBLISH: &str = "Git.PublishBranch";
const PULL_REBASE: &str = "Git.PullRebase";
const PULL_MERGE: &str = "Git.PullMerge";
const CANCEL: &str = "Git.CancelOperation";
const CLONE: &str = "Git.Clone";
const SWITCH: &str = "Git.SwitchBranch";
const NEW_BRANCH: &str = "Git.NewBranch";
const DELETE_BRANCH: &str = "Git.DeleteBranch";
const MERGE_BRANCH: &str = "Git.MergeBranch";
const REBASE_BRANCH: &str = "Git.RebaseBranch";
const ABORT: &str = "Git.AbortMergeOrRebase";
const TAG: &str = "Git.CreateTag";
const CHECKOUT_REV: &str = "Git.CheckoutRevision";
const CHERRY_PICK: &str = "Git.CherryPick";
const REVERT: &str = "Git.Revert";
const UNDO_COMMIT: &str = "Git.UndoLastCommit";
const STASH: &str = "Git.Stash";
const STASH_POP: &str = "Git.StashPop";
const STASH_APPLY: &str = "Git.StashApply";
const STASH_DROP: &str = "Git.StashDrop";
const DIFF: &str = "Git.DiffFile";
const COMPARE_BRANCH: &str = "Git.CompareWithBranch";
const OPEN_AT_REV: &str = "Git.OpenFileAtRevision";
const NEXT_CHANGE: &str = "Git.NextChange";
const PREV_CHANGE: &str = "Git.PreviousChange";
const BLAME: &str = "Git.ToggleBlame";
const LINE_COMMIT: &str = "Git.ShowCommitOfLine";
const HISTORY: &str = "Git.FileHistory";
const LOG: &str = "Git.Log";
const INIT: &str = "Git.Init";
const IGNORE: &str = "Git.AddToGitignore";
const AMEND: &str = "Git.ToggleAmend";
const SIGNOFF: &str = "Git.ToggleSignOff";
const TREE_VIEW: &str = "Git.ToggleTreeView";
const ACCEPT_CURRENT: &str = "Git.AcceptCurrentChange";
const ACCEPT_INCOMING: &str = "Git.AcceptIncomingChange";
const ACCEPT_BOTH: &str = "Git.AcceptBothChanges";
const NEXT_CONFLICT: &str = "Git.NextConflict";
const DIFF_MODE: &str = "Git.ToggleInlineDiff";
const SET_INLINE: &str = "git.inline_diff";
const SET_TREE: &str = "git.tree_view";

const ADDED: Color = Color::Rgb(0x2e, 0x9e, 0x44);
const MODIFIED: Color = Color::Rgb(0x2b, 0x6c, 0xc4);
const DELETED: Color = Color::Rgb(0xd0, 0x3a, 0x2f);
const ADDED_BG: Color = Color::Rgb(0xdd, 0xf4, 0xe0);
const DELETED_BG: Color = Color::Rgb(0xfb, 0xe1, 0xdf);
const MODIFIED_BG: Color = Color::Rgb(0xe2, 0xec, 0xfa);
const BLAME_FG: Color = Color::Rgb(0x90, 0x90, 0x90);
/// Conflict regions: the current side green, the incoming one blue.
const CURRENT_BG: Color = Color::Rgb(0xd6, 0xf0, 0xdb);
const INCOMING_BG: Color = Color::Rgb(0xd9, 0xe6, 0xfa);
const MARKER_BG: Color = Color::Rgb(0xee, 0xe4, 0xc8);

/// The groups of the changes tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Conflicts,
    Staged,
    Changes,
    Untracked,
}

impl Group {
    fn caption(self) -> &'static str {
        match self {
            Group::Conflicts => "Merge Conflicts",
            Group::Staged => "Staged Changes",
            Group::Changes => "Changes",
            Group::Untracked => "Untracked Files",
        }
    }
    fn code(self) -> char {
        match self {
            Group::Conflicts => 'C',
            Group::Staged => 'S',
            Group::Changes => 'M',
            Group::Untracked => 'U',
        }
    }
}

/// The color of a status letter (a light-theme color: callers adapt it).
pub fn letter_color(letter: char) -> Color {
    match letter {
        'A' | 'U' | '?' => TREE_ADDED,
        'D' | '!' => TREE_CONFLICT,
        'R' | 'C' => MODIFIED,
        _ => TREE_MODIFIED,
    }
}

/// What a status letter means (tooltips, accessibility).
pub fn letter_word(letter: char) -> &'static str {
    match letter {
        'M' => "modified",
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        'T' => "type changed",
        'U' | '?' => "untracked",
        '!' => "conflicted",
        _ => "changed",
    }
}

/// A node of the changes tree: a group, a folder of it, or a file of it.
#[derive(Clone, Debug, PartialEq)]
enum NodeRef {
    Group(Group),
    Dir(Group, String),
    File(Group, String),
}

/// What a worker reports.
pub enum Msg {
    /// The status, and how long `git status` took (milliseconds).
    Status(Result<Status, String>, u128),
    /// A command ended: what it was, its result, whether the status
    /// changed.
    Done {
        what: String,
        result: Result<String, String>,
        refresh: bool,
    },
    Blame {
        path: PathBuf,
        lines: Result<Vec<BlameLine>, String>,
    },
    /// The log (`more`: appended to the one shown).
    Log {
        path: Option<String>,
        commits: Result<Vec<Commit>, String>,
        more: bool,
    },
    /// The repository holding the project and its git folder (`Ok(None)`: not in one; `Err`: git
    /// refused, for example for dubious ownership).
    Repo(Result<Option<(PathBuf, Option<PathBuf>)>, String>),
    /// A file's text at commit `head` (`None`: not in it), for its bars.
    Head {
        path: PathBuf,
        head: String,
        text: Option<String>,
    },
    /// A commit's details for the Git page, its files, and the diff to open (file,
    /// title, old and new text).
    Details {
        hash: String,
        details: String,
        files: Vec<CommitFile>,
        diff: Option<(PathBuf, String, String, String)>,
    },
    /// A diff tab to (re)open: after a hunk was staged, unstaged or reverted.
    Diff {
        path: PathBuf,
        title: String,
        old: String,
        new: String,
        source: Option<(String, bool)>,
        /// A renamed file's old path (staged diffs).
        orig: Option<String>,
        /// Why the file cannot be compared (not valid in its encoding, unreadable).
        unreadable: Option<String>,
        /// Said in the status line when the tab opens.
        note: Option<String>,
    },
    /// The stashes.
    Stashes(Vec<Stash>),
    /// Undo Last Commit ended: the commit's message (to put back in the box when it worked).
    Undone {
        message: Option<String>,
        result: Result<String, String>,
        first: bool,
    },
    /// A text to show and open as an untitled file (a file at a revision).
    Revision {
        path: PathBuf,
        title: String,
        text: Option<String>,
    },
    /// The branches, the recently used ones and the tags, for the branch switcher.
    Branches {
        branches: Vec<git::Branch>,
        recent: Vec<String>,
        tags: Vec<String>,
    },
    /// The branch names to pick from for a command.
    BranchNames {
        usage: BranchUse,
        names: Vec<String>,
    },
    /// A file's text at commit `head`, wanted by a command (`then`) that runs when it arrives.
    HeadFor {
        path: PathBuf,
        head: String,
        text: Option<String>,
        then: HeadThen,
    },
    /// The two sides of a changed file's diff, read on the worker.
    DiffSides {
        path: PathBuf,
        title: String,
        old: String,
        new: String,
        source: Option<(String, bool)>,
        orig: Option<String>,
        unreadable: Option<String>,
    },
}

/// What a branch is picked for.
pub enum BranchUse {
    Delete,
    Merge,
    Rebase,
    /// Compare the file (relative path) with its text on the branch.
    Compare(String),
}

/// What runs when HEAD's text of a file has been read.
pub enum HeadThen {
    /// Open the diff of the file against HEAD.
    Diff,
    /// Go to the next change (`true`) or the previous one of the file.
    Change(bool),
}

/// A diff tab.
struct DiffTab {
    sheet: Handle<TabSheet>,
    /// The file (absolute) and what it is compared with.
    path: PathBuf,
    title: String,
    old: String,
    new: String,
    hunks: Vec<Hunk>,
    inline: bool,
    left: Option<Handle<CodeEdit>>,
    right: Handle<CodeEdit>,
    info: Handle<Label>,
    current: Option<usize>,
    body: Vec<ComponentId>,
    /// Inline view: where each hunk starts.
    inline_starts: Vec<usize>,
    /// The file (relative) and the side when the diff is of the working
    /// tree or the index: the hunks can be staged or reverted.
    source: Option<(String, bool)>,
    /// A renamed file's old path (the staged diff compares with HEAD's file of that name).
    orig: Option<String>,
    /// Why the two sides cannot be compared: shown instead of a diff (FEATA-05).
    unreadable: Option<String>,
}

/// The line under the changes: the last result, or the error with a way out.
#[derive(Clone, Debug, Default)]
struct StatusLine {
    text: String,
    error: bool,
    /// git's own words, for the Details link.
    details: String,
    /// What to do, in words.
    hint: String,
    fix: Option<Fix>,
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Ui {
    branch: Handle<Label>,
    message: Handle<Memo>,
    counter: Handle<Label>,
    commit: Handle<Button>,
    commit_more: Handle<Button>,
    commit_menu: ComponentId,
    amend_item: Handle<MenuItem>,
    signoff_item: Handle<MenuItem>,
    filter: Handle<ccl::searchbox::SearchBox>,
    tree: Handle<TreeView>,
    clean: Handle<ccl::emptystate::EmptyState>,
    notice: Handle<Panel>,
    notice_text: Handle<ccl::emptystate::EmptyState>,
    main: Handle<Panel>,
    line_text: Handle<Label>,
    line_fix: Handle<Label>,
    line_details: Handle<Label>,
    line_panel: Handle<Panel>,
    log_list: Option<Handle<ListBox>>,
    log_text: Option<Handle<CodeEdit>>,
    log_title: Option<Handle<Label>>,
    log_filter: Option<Handle<ccl::searchbox::SearchBox>>,
    log_files: Option<Handle<ListBox>>,
    log_menu: ComponentId,
}

/// The source control feature.
#[derive(Default)]
pub struct ScmFeature {
    ui: Option<Ui>,
    pub git: Option<Git>,
    git_searched: bool,
    /// The project folder and the repository holding it.
    project: Option<PathBuf>,
    pub repo: Option<PathBuf>,
    pub status: Status,
    nodes: Vec<NodeRef>,
    /// A command is running.
    pub busy: usize,
    generation: u64,
    /// The committed text of files (absolute path → HEAD text; `None`:
    /// not in HEAD).
    head_text: HashMap<PathBuf, Option<String>>,
    /// Files whose committed text is being read.
    head_pending: HashSet<PathBuf>,
    /// The repository is being looked for.
    finding_repo: bool,
    /// The project is in Restricted Mode: git runs programs a repository's own configuration
    /// names (`core.fsmonitor`, filters, hooks), so Source Control is off (FEATA-01, D4).
    restricted: bool,
    /// The pane shows `status` (an unchanged status is not shown again).
    status_shown: bool,
    /// The editor versions the change bars were made for.
    bars_version: HashMap<PathBuf, u64>,
    /// Files whose bars are being diffed on a worker, and files whose last diff on the UI thread was slow.
    bars_pending: HashSet<PathBuf>,
    bars_slow: HashSet<PathBuf>,
    last_bars_check: Option<Instant>,
    last_status: Option<Instant>,
    /// How long the last `git status` took: big repositories are asked less often.
    status_ms: u128,
    pub blame_on: bool,
    blame_lines: HashMap<PathBuf, Vec<BlameLine>>,
    diffs: Vec<DiffTab>,
    syncing: bool,
    /// The Git page shows the log of this file (`None`: the whole log).
    log_path: Option<String>,
    pub log_commits: Vec<Commit>,
    log_graph: Vec<GraphRow>,
    /// Which log rows match the filter (indexes into `log_commits`).
    log_shown: Vec<usize>,
    log_filter: String,
    log_selected: Option<usize>,
    /// FEATA-35: the commit of a blamed line that is not in the loaded log (shown alone).
    detail_only: Option<String>,
    log_files: Vec<CommitFile>,
    /// All the commits were read (nothing more to load).
    log_complete: bool,
    /// The output of the last commands.
    pub output: String,
    pub amend: bool,
    pub signoff: bool,
    tree_mode: bool,
    filter: String,
    /// Messages committed, newest last (Alt+Up / Alt+Down in the box).
    msg_history: Vec<String>,
    hist_pos: Option<usize>,
    draft: String,
    line: StatusLine,
    /// The user-started command that is running and since when.
    op: Option<(String, Instant)>,
    /// Path (relative) → index in `status.files`.
    file_index: HashMap<String, usize>,
    /// The hover actions drawn in the changes tree: node, area, action.
    actions: HoverActions,
    /// Which groups the user folded.
    folded: HashSet<Group>,
    stashes: Vec<Stash>,
    /// Push after the commit that is running.
    push_after: bool,
    bar: Option<crate::designer::ide::iconbar::IconBar>,
    view_bar: Option<crate::designer::ide::iconbar::IconBar>,
    head_bar: Option<crate::designer::ide::iconbar::IconBar>,
    top: Option<Handle<Panel>>,
    filter_row: Option<Handle<Panel>>,
    details_memo: Option<Handle<Memo>>,
    clone_button: Option<Handle<Button>>,
    /// The rows of the changes tree, for painting it.
    rows: Rc<RefCell<Vec<RowInfo>>>,
    /// The rows of the commit list, for painting it.
    logview: Rc<RefCell<LogView>>,
    /// The log shows every branch.
    log_all: bool,
    conflict_version: HashMap<PathBuf, u64>,
    conflict_files: HashSet<PathBuf>,
    last_spin: Option<Instant>,
    /// The strips of the pane's top, the message box and the status line (for a density change).
    layout: Option<[ComponentId; 5]>,
    /// The repository's own git folder (`.git`, or where a worktree's `.git` file points).
    git_dir: Option<PathBuf>,
    /// Why git refused to name the repository (dubious ownership, a broken git).
    repo_error: Option<String>,
    /// The message and Amend of the commit that is running: put back when it fails.
    pending_commit: Option<(String, bool)>,
    /// Where the clone that is running goes: opened when it succeeds.
    clone_dest: Option<PathBuf>,
    /// A stash command waiting for the stash list to be read.
    pending_stash_verb: Option<&'static str>,
}

/// What a merge, rebase, cherry-pick or revert in progress is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InProgress {
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// Which modified editors are saved before a git command (FEATA-15).
#[derive(Clone, Debug)]
pub enum SaveScope {
    /// None: the command does not read the working tree.
    None,
    /// Only the editors of these files (relative to the repository).
    Paths(Vec<String>),
    /// The editors of files inside the repository.
    Repo,
}

/// A hover action of a row of the changes tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Diff,
    Stage,
    Unstage,
    Discard,
    StageGroup,
    UnstageGroup,
    DiscardGroup,
}

impl Action {
    fn icon(self) -> &'static str {
        match self {
            Action::Open => "file-text",
            Action::Diff => "git-compare",
            Action::Stage | Action::StageGroup => "plus",
            Action::Unstage | Action::UnstageGroup => "minus",
            Action::Discard | Action::DiscardGroup => "undo-2",
        }
    }
}

impl ScmFeature {
    fn me(ide: &Ide) -> ComponentId {
        ide.component_id()
    }

    fn git(&mut self) -> Option<Git> {
        if self.git.is_none() && !self.git_searched {
            self.git_searched = true;
            self.git = Git::find();
        }
        self.git.clone()
    }

    /// Saves the modified editors `scope` names before a git command that reads the working tree
    /// (FEATA-15): never a file outside the repository, and a document with invalid bytes is left
    /// alone (saving it would ask, or lose bytes).
    fn save_for(&mut self, ide: &mut Ide, app: &mut App, scope: SaveScope) {
        if matches!(scope, SaveScope::None) {
            return;
        }
        let repo = self.repo.clone();
        let mut skipped: Vec<String> = Vec::new();
        let mut i = 0;
        while i < ide.docs.len() {
            let d = &ide.docs[i];
            let rel = repo.as_deref().and_then(|r| git::relative(r, &d.path));
            let wanted = match (&scope, &rel) {
                (SaveScope::Paths(ps), Some(r)) => ps.contains(r),
                (SaveScope::Repo, Some(_)) => true,
                _ => false,
            };
            if wanted && app[d.editor].modified() {
                if d.lossy {
                    skipped.push(d.name());
                } else {
                    ide.save_doc(app, i);
                }
            }
            i += 1;
        }
        if !skipped.is_empty() {
            ide.set_status(
                app,
                format!("Not saved (invalid bytes): {}", skipped.join(", ")),
            );
        }
    }

    /// Runs `f` on a worker thread with git and the repository; its
    /// message comes back to [`Self::message`].
    fn spawn(&mut self, ide: &Ide, app: &App, f: impl FnOnce(&Git, &Path) -> Msg + Send + 'static) {
        let (Some(git), Some(repo)) = (self.git.clone(), self.repo.clone()) else {
            return;
        };
        self.spawn_in(ide, app, git, repo, f);
    }

    fn spawn_in(
        &mut self,
        ide: &Ide,
        app: &App,
        git: Git,
        dir: PathBuf,
        f: impl FnOnce(&Git, &Path) -> Msg + Send + 'static,
    ) {
        // The one choke point of the feature's git calls: nothing runs in an untrusted
        // project (a clone into another folder is not the project's).
        if self.restricted
            && self
                .project
                .as_deref()
                .is_some_and(|p| dir.starts_with(p) || p.starts_with(&dir))
        {
            return;
        }
        self.busy += 1;
        let generation = self.generation;
        let sender = app.sender();
        let me = Self::me(ide);
        std::thread::spawn(move || {
            let msg = f(&git, &dir);
            sender.queue(move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.message(ide, app, generation, msg)
                });
            });
        });
    }

    /// Runs a user-started command on a worker; its result is shown in the status line.
    /// `what` names it (`push`, `commit`, ...); the pane's status is read again after it when `refresh`.
    fn op(
        &mut self,
        ide: &Ide,
        app: &App,
        what: &str,
        refresh: bool,
        f: impl FnOnce(&Git, &Path) -> Result<String, String> + Send + 'static,
    ) {
        self.op = Some((what.to_string(), Instant::now()));
        let what = what.to_string();
        self.spawn(ide, app, move |git, repo| Msg::Done {
            result: f(git, repo),
            what,
            refresh,
        });
    }

    fn message(&mut self, ide: &mut Ide, app: &mut App, generation: u64, msg: Msg) {
        self.busy = self.busy.saturating_sub(1);
        if generation != self.generation {
            return;
        }
        match msg {
            Msg::Status(Ok(st), ms) => {
                self.status_ms = ms;
                if st.head != self.status.head {
                    self.head_text.clear();
                    self.head_pending.clear();
                }
                // The periodic refresh mostly finds nothing new: the tree,
                // the Projects colors and every open file's bars stay.
                if self.status_shown && st == self.status {
                    return;
                }
                self.status = st;
                self.file_index = self
                    .status
                    .files
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (f.path.clone(), i))
                    .collect();
                self.status_shown = true;
                self.show_status(ide, app);
            }
            Msg::Status(Err(e), _) => {
                let ex = errors::explain("status", &e);
                self.set_line(
                    app,
                    StatusLine {
                        text: ex.summary.clone(),
                        error: true,
                        details: ex.details,
                        hint: ex.hint,
                        fix: Some(ex.fix).filter(|f| *f != Fix::None),
                    },
                );
                ide.set_status(app, ex.summary);
            }
            Msg::Done {
                what,
                result,
                refresh,
            } => self.done(ide, app, what, result, refresh),
            Msg::Repo(found) => {
                self.finding_repo = false;
                let (repo, git_dir, error) = match found {
                    Ok(Some((r, g))) => (Some(r), g, None),
                    Ok(None) => (None, None, None),
                    Err(e) => (None, None, Some(e)),
                };
                self.repo = repo;
                self.git_dir = git_dir;
                self.repo_error = error;
                self.show_state(ide, app);
                if self.repo.is_some() {
                    self.refresh(ide, app);
                    self.read_stashes(ide, app);
                } else {
                    self.nodes.clear();
                    if let Some(ui) = self.ui {
                        app[ui.tree].items_mut().clear();
                    }
                    ide.set_page_badge(app, PAGE, None);
                }
            }
            Msg::Head { path, head, text } => {
                self.head_pending.remove(&path);
                // Read at the commit that is still HEAD: kept.
                if self.status.head.as_deref() == Some(head.as_str()) {
                    // Too large to compare: kept as "not there", so no bars (and no 200 MB copy kept).
                    self.head_text
                        .insert(path.clone(), text.filter(|t| t.len() <= 4_000_000));
                    self.update_bars(ide, app, &path);
                }
            }
            Msg::Details {
                hash,
                details,
                files,
                diff,
            } => {
                // Only the commit still selected: a slow `git show` of an earlier one is dropped.
                let current = self
                    .log_selected
                    .and_then(|i| self.log_commits.get(i))
                    .map(|c| c.hash.clone());
                let alone = current.is_none() && self.detail_only.as_deref() == Some(hash.as_str());
                if current.as_deref() == Some(hash.as_str()) || alone || diff.is_some() {
                    if let Some(t) = self.ui.and_then(|ui| ui.log_text) {
                        app[t].set_text(&details);
                    }
                    self.log_files = files;
                    self.show_commit_files(app);
                }
                if let Some((path, title, old, new)) = diff {
                    self.open_diff(ide, app, &path, &title, old, new);
                }
            }
            Msg::Blame { path, lines } => match lines {
                Ok(lines) if self.blame_on => {
                    self.show_blame(ide, app, &path, &lines);
                    self.blame_lines.insert(path, lines);
                }
                Ok(_) => {}
                Err(e) => ide.set_status(
                    app,
                    format!(
                        "No blame for {}: {}",
                        path.display(),
                        e.lines().next().unwrap_or("")
                    ),
                ),
            },
            Msg::Log {
                path,
                commits,
                more,
            } => match commits {
                Ok(c) => {
                    if more {
                        self.log_complete = c.len() < LOG_PAGE_SIZE;
                        self.log_commits.extend(c);
                    } else {
                        self.log_path = path;
                        self.log_complete = c.len() < LOG_PAGE_SIZE;
                        self.log_commits = c;
                        self.log_selected = None;
                        self.detail_only = None;
                    }
                    self.show_log(ide, app);
                }
                Err(e) => {
                    let ex = errors::explain("log", &e);
                    ide.set_status(app, ex.summary);
                }
            },
            Msg::Diff {
                path,
                title,
                old,
                new,
                source,
                orig,
                unreadable,
                note,
            } => {
                self.op = None;
                self.open_diff_full(ide, app, &path, &title, old, new, source, orig, unreadable);
                if let Some(n) = note {
                    ide.set_status(app, n);
                }
                self.head_text.clear();
                self.status_shown = false;
                self.refresh(ide, app);
            }
            Msg::Stashes(s) => {
                self.stashes = s;
                if let Some(verb) = self.pending_stash_verb.take() {
                    self.stash_do(ide, app, verb);
                }
            }
            Msg::Undone {
                message,
                result,
                first,
            } => {
                if first {
                    self.op = None;
                    if let Err(e) = result {
                        ide.set_status(app, e);
                    }
                    return;
                }
                let worked = result.is_ok();
                self.done(ide, app, "reset --soft HEAD~1".to_string(), result, true);
                if worked && let (Some(m), Some(ui)) = (message, self.ui) {
                    let have = app[ui.message].text().trim().to_string();
                    let text = if have.is_empty() {
                        m
                    } else {
                        format!("{have}\n\n{m}")
                    };
                    app[ui.message].set_text(&text);
                    self.show_counter(app);
                }
            }
            Msg::Branches {
                branches,
                recent,
                tags,
            } => self.show_branch_switcher(ide, app, branches, recent, tags),
            Msg::BranchNames { usage, names } => self.branch_names(ide, app, usage, names),
            Msg::HeadFor {
                path,
                head,
                text,
                then,
            } => {
                // Read at the commit that is still HEAD: kept.
                if self.status.head.as_deref() == Some(head.as_str()) {
                    self.head_text.insert(path.clone(), text.clone());
                }
                match then {
                    HeadThen::Diff => {
                        let new = ide
                            .editor_of(&path)
                            .map(|e| app[e].text())
                            .unwrap_or_default();
                        let rel = self
                            .repo
                            .as_deref()
                            .and_then(|r| git::relative(r, &path))
                            .unwrap_or_else(|| path.display().to_string());
                        self.open_diff(
                            ide,
                            app,
                            &path,
                            &format!("{rel} (HEAD \u{2194} editor)"),
                            text.unwrap_or_default(),
                            new,
                        );
                    }
                    HeadThen::Change(forward) => self.goto_change(ide, app, forward),
                }
            }
            Msg::DiffSides {
                path,
                title,
                old,
                new,
                source,
                orig,
                unreadable,
            } => self.open_diff_full(ide, app, &path, &title, old, new, source, orig, unreadable),
            Msg::Revision { path, title, text } => match text {
                Some(t) => {
                    // Shown as a read-only diff against nothing would be odd: a plain diff tab against the
                    // file as it is now is the useful view of a file at a revision.
                    match ide
                        .editor_of(&path)
                        .map(|e| Ok(app[e].text()))
                        .unwrap_or_else(|| read_working(&path))
                    {
                        Ok(now) => self.open_diff(ide, app, &path, &title, t, now),
                        Err(reason) => self.open_diff_full(
                            ide,
                            app,
                            &path,
                            &title,
                            t,
                            String::new(),
                            None,
                            None,
                            Some(reason),
                        ),
                    }
                }
                None => ide.set_status(
                    app,
                    format!("{title}: the file does not exist at that revision."),
                ),
            },
        }
    }

    /// A command ended: its result goes in the status line, an error is explained.
    fn done(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        what: String,
        result: Result<String, String>,
        refresh: bool,
    ) {
        self.op = None;
        let push_after = std::mem::take(&mut self.push_after);
        let (ok, text) = match result {
            Ok(t) => (true, t),
            Err(t) => (false, t),
        };
        // A commit that git refused (no identity, a hook, signing) gives the message back (FEATA-10).
        if what.starts_with("commit")
            && let Some((msg, amend)) = self.pending_commit.take()
            && !ok
            && let Some(ui) = self.ui
            && app[ui.message].text().trim().is_empty()
        {
            self.set_message(app, &msg, amend);
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(AMEND)), amend);
        }
        let clone_dest = if what.starts_with("clone") {
            self.clone_dest.take()
        } else {
            None
        };
        if clone_dest.is_some() || what.starts_with("clone") {
            self.show_state(ide, app);
        }
        self.output.push_str(&format!(
            "$ git {what}\n{}\n\n",
            if text.trim().is_empty() {
                "(done)".to_string()
            } else {
                text.trim_end().to_string()
            }
        ));
        if ok {
            let line = summarize(&what, &text);
            ide.set_status(app, line.clone());
            self.set_line(
                app,
                StatusLine {
                    text: line,
                    ..Default::default()
                },
            );
            if push_after && what.starts_with("commit") {
                self.network(ide, app, "push");
            }
            if what == "init" {
                self.project_changed(ide, app);
                ide.show_page(app, PAGE);
                return;
            }
            // The clone was asked to open: its folder becomes the project (FEATA-13).
            if let Some(dest) = clone_dest
                && dest.is_dir()
                && ide.open_folder_dir(app, &dest)
            {
                if ide.project_root != self.project {
                    self.project_changed(ide, app);
                }
                return;
            }
        } else {
            let ex = errors::explain(what.split_whitespace().next().unwrap_or(""), &text);
            ide.set_status(app, format!("git {what} failed: {}", ex.summary));
            self.set_line(
                app,
                StatusLine {
                    text: ex.summary.clone(),
                    error: true,
                    details: ex.details.clone(),
                    hint: ex.hint.clone(),
                    fix: Some(ex.fix).filter(|f| *f != Fix::None),
                },
            );
        }
        if refresh {
            self.head_text.clear();
            self.status_shown = false;
            self.refresh(ide, app);
            self.read_stashes(ide, app);
        }
    }

    fn read_stashes(&mut self, ide: &Ide, app: &App) {
        self.spawn(ide, app, |git, repo| Msg::Stashes(git.stash_list(repo)));
    }

    /// Puts `line` under the changes.
    fn set_line(&mut self, app: &mut App, line: StatusLine) {
        self.line = line;
        self.show_line(app);
    }

    /// The status line shows the running command, or the last result or error.
    fn show_line(&mut self, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let tone = ccl::styles::tokens::current();
        let (text, color) = match &self.op {
            Some((what, since)) if since.elapsed() > Duration::from_millis(250) => {
                let frames = [
                    '\u{280b}', '\u{2819}', '\u{2839}', '\u{2838}', '\u{283c}', '\u{2834}',
                    '\u{2826}', '\u{2827}', '\u{2807}', '\u{280f}',
                ];
                let f = frames[(since.elapsed().as_millis() / 90) as usize % frames.len()];
                (format!("{f} {}...", op_title(what)), tone.text_muted)
            }
            _ if self.line.error => (
                format!("\u{26a0} {}", self.line.text),
                ccl::styles::adapt(TREE_CONFLICT),
            ),
            _ => (self.line.text.clone(), tone.text_muted),
        };
        let running = self
            .op
            .as_ref()
            .is_some_and(|(w, s)| s.elapsed() > Duration::from_millis(250) && is_network(w));
        let hint = if self.line.error && !self.line.hint.is_empty() {
            format!("{}\n{}", self.line.text, self.line.hint)
        } else {
            text.clone()
        };
        let (fix, details) = (
            self.line.fix.and_then(Fix::label),
            !self.line.details.is_empty(),
        );
        {
            let l = &mut app[ui.line_text];
            l.ctl.set_caption(text);
            l.ctl.font_mut().color = color;
            l.ctl.set_hint(hint);
            l.ctl.set_show_hint(true);
        }
        let show_fix = fix.is_some() && !running;
        app[ui.line_fix].ctl.set_visible(show_fix || running);
        app[ui.line_fix]
            .ctl
            .set_caption(if running { "Cancel" } else { fix.unwrap_or("") });
        app[ui.line_details].ctl.set_visible(details && !running);
    }
}

/// The line of the other side that matches `line` (old → new when
/// `from_old`).
pub fn map_line(hunks: &[Hunk], line: usize, from_old: bool) -> usize {
    let mut delta: isize = 0;
    for h in hunks {
        let (start, len, other_start, other_len) = if from_old {
            (h.old_start, h.old_len, h.new_start, h.new_len)
        } else {
            (h.new_start, h.new_len, h.old_start, h.old_len)
        };
        if line < start {
            break;
        }
        if line < start + len {
            return other_start + (line - start).min(other_len.saturating_sub(1));
        }
        delta = (other_start + other_len) as isize - (start + len) as isize;
    }
    (line as isize + delta).max(0) as usize
}

/// The gutter bars and overview marks of changed lines.
pub fn bars(changes: &[(usize, ChangeKind)]) -> Decorations {
    let mut d = Decorations::default();
    for (line, kind) in changes {
        let (glyph, color, tip) = match kind {
            ChangeKind::Added => (
                GutterGlyph::Bar,
                ccl::styles::adapt(ADDED),
                "Added since the last commit",
            ),
            ChangeKind::Modified => (
                GutterGlyph::Bar,
                ccl::styles::adapt(MODIFIED),
                "Changed since the last commit",
            ),
            ChangeKind::Deleted => (
                GutterGlyph::Wedge,
                ccl::styles::adapt(DELETED),
                "Lines deleted here since the last commit",
            ),
        };
        d.gutter
            .push(GutterMark::new(*line, glyph, color).with_tooltip(tip));
        d.overview.push(OverviewMark {
            line: *line,
            color,
            lane: OverviewLane::Left,
        });
    }
    d
}

pub fn commits(n: usize) -> String {
    if n == 1 {
        "1 commit".into()
    } else {
        format!("{n} commits")
    }
}

#[cfg(test)]
pub fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n - 1).collect::<String>() + "\u{2026}"
    }
}

/// The Projects tree's layer and colors (VS Code's light theme's).
const TREE_LAYER: &str = "git";
const TREE_MODIFIED: Color = Color::Rgb(0x89, 0x55, 0x03);
const TREE_ADDED: Color = Color::Rgb(0x00, 0x71, 0x00);
const TREE_CONFLICT: Color = Color::Rgb(0xad, 0x07, 0x07);

/// How many files make the filter row worth its height.
const FILTER_FROM: usize = 8;
/// The first line of a commit message: its usual limit.
const FIRST_LINE: usize = 72;
/// Commits read at a time for the graph.
const LOG_PAGE_SIZE: usize = 400;
/// Lanes drawn in the graph (more are cut).
const MAX_LANES: usize = 8;
const HUNK_STAGE: u64 = 1;
const HUNK_REVERT: u64 = 2;
const HUNK_UNSTAGE: u64 = 3;
const LENS_CURRENT: u64 = 1;
const LENS_INCOMING: u64 = 2;
const LENS_BOTH: u64 = 3;
const LENS_INFO: u64 = 4;

/// The commands that need a repository.
const NEEDS_REPO: &[&str] = &[
    COMMIT,
    COMMIT_PUSH,
    STAGE_ALL,
    UNSTAGE_ALL,
    DISCARD_ALL,
    REFRESH,
    SYNC,
    PULL,
    PUSH,
    FETCH,
    PUBLISH,
    PULL_REBASE,
    PULL_MERGE,
    CANCEL,
    SWITCH,
    NEW_BRANCH,
    DELETE_BRANCH,
    MERGE_BRANCH,
    REBASE_BRANCH,
    ABORT,
    TAG,
    CHECKOUT_REV,
    CHERRY_PICK,
    REVERT,
    UNDO_COMMIT,
    STASH,
    STASH_POP,
    STASH_APPLY,
    STASH_DROP,
    DIFF,
    COMPARE_BRANCH,
    OPEN_AT_REV,
    NEXT_CHANGE,
    PREV_CHANGE,
    BLAME,
    LINE_COMMIT,
    HISTORY,
    LOG,
    IGNORE,
];

/// A row of the changes tree, for painting it.
#[derive(Clone, Debug)]
pub struct RowInfo {
    kind: RowKind,
    group: Group,
    letter: char,
    name: String,
    dir: String,
    orig: Option<String>,
    /// A group's count (`3`, or `2 of 9` when filtered).
    count: String,
    /// What the file or folder is, for its icon.
    file_kind: Option<ccl::filekind::FileKind>,
}

/// Paints the icon of `kind` in `r` (its symbol on a character grid): `muted` in the selection's text color.
fn draw_kind_icon(
    c: &mut dyn Canvas,
    r: Rect,
    kind: ccl::filekind::FileKind,
    selected_text: Option<Color>,
) {
    let tint = selected_text.or_else(|| ccl::icons::parse_color(kind.tint()));
    let color = tint.unwrap_or(Color::WINDOW_TEXT);
    if c.character_cell().is_some() {
        c.text_rect(
            r,
            &kind.glyph().to_string(),
            &Font::default(),
            color,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    } else {
        ccl::icons::draw_named(
            c,
            Rect::new(
                r.left,
                r.top + (r.height() - 16) / 2,
                r.left + 16,
                r.top + (r.height() - 16) / 2 + 16,
            ),
            kind.icon(),
            color,
            true,
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Group,
    Dir,
    File,
}

/// A row of the commit list, for painting it.
#[derive(Clone, Debug, Default)]
struct LogRow {
    graph: Option<GraphRow>,
    short: String,
    subject: String,
    author: String,
    ago: String,
    refs: Vec<(String, RefKind)>,
    merge: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Head,
    Local,
    Remote,
    Tag,
}

#[derive(Default)]
pub struct LogView {
    rows: Vec<LogRow>,
    lanes: usize,
    /// A "load more" row follows.
    more: bool,
}

/// `HEAD -> main, origin/main, tag: v1` as chips.
pub fn parse_refs(refs: &str) -> Vec<(String, RefKind)> {
    let mut out = Vec::new();
    for r in refs.split(", ").map(str::trim).filter(|r| !r.is_empty()) {
        if let Some(b) = r.strip_prefix("HEAD -> ") {
            out.push((b.to_string(), RefKind::Head));
        } else if r == "HEAD" {
            out.push(("HEAD".to_string(), RefKind::Head));
        } else if let Some(t) = r.strip_prefix("tag: ") {
            out.push((t.to_string(), RefKind::Tag));
        } else if r.starts_with("origin/") || r.starts_with("upstream/") || r.ends_with("/HEAD") {
            out.push((r.to_string(), RefKind::Remote));
        } else {
            out.push((r.to_string(), RefKind::Local));
        }
    }
    out
}

/// The lane colors (light-theme values; adapted when painted).
const LANES: [Color; graph::COLORS] = [
    Color::Rgb(0x2b, 0x6c, 0xc4),
    Color::Rgb(0xd0, 0x7a, 0x1a),
    Color::Rgb(0x2e, 0x9e, 0x44),
    Color::Rgb(0xa8, 0x3a, 0xc4),
    Color::Rgb(0xc4, 0x3a, 0x6c),
    Color::Rgb(0x1a, 0x9e, 0x9e),
    Color::Rgb(0x8a, 0x8a, 0x1a),
    Color::Rgb(0x6c, 0x4a, 0xc4),
];

/// The hover actions drawn in the changes tree: node, area, action.
pub type HoverActions = Rc<RefCell<Vec<(usize, Rect, Action)>>>;

/// The hover actions of a row.
pub fn row_actions(info: &RowInfo) -> Vec<Action> {
    match (info.kind, info.group) {
        (RowKind::Group, Group::Staged) => vec![Action::UnstageGroup],
        (RowKind::Group, Group::Changes) => vec![Action::DiscardGroup, Action::StageGroup],
        (RowKind::Group, Group::Untracked) => vec![Action::DiscardGroup, Action::StageGroup],
        (RowKind::Group, Group::Conflicts) => vec![Action::StageGroup],
        (RowKind::Dir, Group::Staged) => vec![Action::Unstage],
        (RowKind::Dir, Group::Conflicts) => vec![Action::Stage],
        (RowKind::Dir, _) => vec![Action::Discard, Action::Stage],
        (RowKind::File, Group::Staged) => vec![Action::Open, Action::Diff, Action::Unstage],
        (RowKind::File, Group::Conflicts) => vec![Action::Open, Action::Stage],
        (RowKind::File, _) => vec![Action::Open, Action::Diff, Action::Discard, Action::Stage],
    }
}

/// The width an icon takes before a name: two cells on a character grid, else icon and gap.
fn icon_slot(c: &dyn Canvas) -> i32 {
    c.character_cell().map_or(20, |cell| cell.cx * 2)
}

/// Paints a row of the changes tree: the status letter, the name, the folder dimmed, and (under the mouse or
/// selected) the row's actions.
pub fn draw_row(
    t: &TreeView,
    c: &mut dyn Canvas,
    a: &mut DrawItemArgs,
    focused: bool,
    rows: &Rc<RefCell<Vec<RowInfo>>>,
    actions: &HoverActions,
) {
    let node_id = a.index as usize;
    let Some(node) = t.items().get(node_id) else {
        return;
    };
    let rows = rows.borrow();
    let Some(info) = rows.get((node.data as usize).wrapping_sub(1)) else {
        return;
    };
    let tokens = ccl::styles::tokens::current();
    let on_selection = a.state.selected && on_dark_fill(c, a.rect, focused);
    let fg = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        Color::WINDOW_TEXT
    };
    let dim = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        tokens.text_muted
    };
    let r = a.rect;
    let font = Font::default();
    let bold = Font::default().with_style(FontStyle::Bold);
    // The actions, right to left.
    let size = 16;
    let mut right = r.right - 2;
    let mut zones = Vec::new();
    if a.state.hot || a.state.selected {
        for act in row_actions(info).into_iter().rev() {
            if right - size < r.left + 60 {
                break;
            }
            let ar = Rect::bounds(
                right - size,
                r.top + ((r.bottom - r.top) - size) / 2,
                size,
                size,
            );
            let col = if on_selection {
                Color::HIGHLIGHT_TEXT
            } else {
                tokens.text
            };
            ccl::icons::draw_named(
                c,
                Rect::new(ar.left + 1, ar.top + 1, ar.right - 1, ar.bottom - 1),
                act.icon(),
                col,
                true,
            );
            zones.push((node_id, ar, act));
            right -= size + 2;
        }
    }
    {
        let mut acts = actions.borrow_mut();
        acts.retain(|(n, _, _)| *n != node_id);
        acts.extend(zones);
    }
    let limit = right - 2;
    let x = std::cell::Cell::new(r.left + 2);
    let put = |c: &mut dyn Canvas, text: &str, f: &Font, color: Color| {
        if text.is_empty() || x.get() >= limit {
            return;
        }
        let shown = fit_text(c, text, f, limit - x.get());
        let w = c.text_width(&shown, f);
        c.text_rect(
            Rect::new(x.get(), r.top, (x.get() + w).min(limit), r.bottom),
            &shown,
            f,
            color,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        x.set(x.get() + w);
    };
    // A file row keeps its status letter first (below) and the icon follows it; a folder row starts with it.
    if let (RowKind::Dir, Some(kind)) = (info.kind, info.file_kind) {
        let w = icon_slot(c);
        draw_kind_icon(
            c,
            Rect::new(x.get(), r.top, x.get() + w, r.bottom),
            kind,
            on_selection.then_some(fg),
        );
        x.set(x.get() + w);
    }
    match info.kind {
        RowKind::Group => {
            put(c, &info.name, &bold, fg);
            put(c, &format!("  {}", info.count), &font, dim);
        }
        RowKind::Dir => put(c, &info.name, &font, dim),
        RowKind::File => {
            let color = if on_selection {
                Color::HIGHLIGHT_TEXT
            } else {
                ccl::styles::adapt(letter_color(info.letter))
            };
            // The letter first, in a fixed cell, so the names line up.
            let cell = 14;
            c.text_rect(
                Rect::new(x.get(), r.top, (x.get() + cell).min(limit), r.bottom),
                &info.letter.to_string(),
                &bold,
                color,
                Alignment::Center,
                TextLayout::Center,
            );
            x.set(x.get() + cell + 4);
            if let Some(kind) = info.file_kind {
                let w = icon_slot(c);
                draw_kind_icon(
                    c,
                    Rect::new(x.get(), r.top, x.get() + w, r.bottom),
                    kind,
                    on_selection.then_some(fg),
                );
                x.set(x.get() + w);
            }
            put(c, &info.name, &font, fg);
            if let Some(o) = &info.orig {
                put(c, &format!("  \u{2190} {o}"), &font, dim);
            }
            if !info.dir.is_empty() {
                put(c, &format!("  {}", info.dir), &font, dim);
            }
        }
    }
    a.handled = true;
}

/// Paints a row of the commit list: the graph, the ref chips, the subject, the author and the age.
pub fn draw_commit(c: &mut dyn Canvas, a: &mut DrawItemArgs, focused: bool, view: &LogView) {
    let r = a.rect;
    let tokens = ccl::styles::tokens::current();
    let on_selection = a.state.selected && on_dark_fill(c, r, focused);
    let fg = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        Color::WINDOW_TEXT
    };
    let dim = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        tokens.text_muted
    };
    let font = Font::default();
    let small = font.clone();
    let Some(row) = view.rows.get(a.index as usize) else {
        // The "load more" row.
        if view.more {
            c.text_rect(
                Rect::new(r.left + 6, r.top, r.right, r.bottom),
                "Load more commits...",
                &font,
                if on_selection {
                    Color::HIGHLIGHT_TEXT
                } else {
                    tokens.accent_text
                },
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            a.handled = true;
        }
        return;
    };
    let lane_w = 11;
    let gx = r.left + 4;
    let mid = (r.top + r.bottom) / 2;
    let mut x = gx;
    if let Some(g) = &row.graph {
        let lx = |l: usize| gx + l.min(MAX_LANES - 1) as i32 * lane_w + lane_w / 2;
        let col = |i: usize| ccl::styles::adapt(LANES[i % LANES.len()]);
        for (l, k) in &g.through {
            c.line(
                Point::new(lx(*l), r.top),
                Point::new(lx(*l), r.bottom),
                col(*k),
                PenStyle::Solid,
            );
        }
        if g.from_above {
            c.line(
                Point::new(lx(g.node), r.top),
                Point::new(lx(g.node), mid),
                col(g.color),
                PenStyle::Solid,
            );
        }
        if g.to_below {
            c.line(
                Point::new(lx(g.node), mid),
                Point::new(lx(g.node), r.bottom),
                col(g.color),
                PenStyle::Solid,
            );
        }
        for (l, k) in &g.joins {
            c.line(
                Point::new(lx(*l), r.top),
                Point::new(lx(g.node), mid),
                col(*k),
                PenStyle::Solid,
            );
        }
        for (l, k) in &g.forks {
            c.line(
                Point::new(lx(g.node), mid),
                Point::new(lx(*l), r.bottom),
                col(*k),
                PenStyle::Solid,
            );
        }
        let dot = Rect::bounds(lx(g.node) - 3, mid - 3, 7, 7);
        c.fill_ellipse(dot, col(g.color));
        if g.merge {
            let ring = Rect::bounds(lx(g.node) - 4, mid - 4, 9, 9);
            c.ellipse(ring, col(g.color));
        }
        x = gx + (view.lanes.max(1) as i32) * lane_w + 6;
    }
    // The right columns.
    let date_w = 86;
    let author_w = if r.right - r.left > 420 { 110 } else { 0 };
    let right_edge = r.right - 4;
    c.text_rect(
        Rect::new(right_edge - date_w, r.top, right_edge, r.bottom),
        &row.ago,
        &font,
        dim,
        Alignment::RightJustify,
        TextLayout::Center,
    );
    if author_w > 0 {
        let who = fit_text(c, &row.author, &font, author_w);
        c.text_rect(
            Rect::new(
                right_edge - date_w - author_w - 8,
                r.top,
                right_edge - date_w - 8,
                r.bottom,
            ),
            &who,
            &font,
            dim,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
    let limit = right_edge - date_w - if author_w > 0 { author_w + 16 } else { 8 };
    // Ref chips, then the subject.
    for (name, kind) in &row.refs {
        if x >= limit - 20 {
            break;
        }
        let (bg, ink) = match kind {
            RefKind::Head => (tokens.accent, tokens.on_accent),
            RefKind::Local => (
                ccl::styles::adapt(Color::Rgb(0xd6, 0xf0, 0xdb)),
                ccl::styles::adapt(Color::Rgb(0x1d, 0x5e, 0x2a)),
            ),
            RefKind::Remote => (
                ccl::styles::adapt(Color::Rgb(0xd9, 0xe6, 0xfa)),
                ccl::styles::adapt(Color::Rgb(0x1f, 0x4a, 0x8a)),
            ),
            RefKind::Tag => (
                ccl::styles::adapt(Color::Rgb(0xf6, 0xe8, 0xb8)),
                ccl::styles::adapt(Color::Rgb(0x6b, 0x4e, 0x00)),
            ),
        };
        let name = fit_text(c, name, &small, 170);
        let w = (c.text_width(&name, &small) + 10).min(limit - x);
        let chip = Rect::new(x, r.top + 2, x + w, r.bottom - 2);
        c.fill_rect(chip, bg);
        c.text_rect(
            chip,
            &name,
            &small,
            ink,
            Alignment::Center,
            TextLayout::Center,
        );
        x += w + 4;
    }
    let subject = if row.merge {
        format!("{}  (merge)", row.subject)
    } else {
        row.subject.clone()
    };
    if x < limit {
        let shown = fit_text(c, &subject, &font, limit - x);
        c.text_rect(
            Rect::new(x, r.top, limit, r.bottom),
            &shown,
            &font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
    let _ = &row.short;
    a.handled = true;
}

/// Whether the row `r` was painted dark (a selection fill): its text then has to be light.  The canvas is asked, as
/// the control's own focus state and the fill it chose are not always the same; `fallback` when it cannot say.
pub fn on_dark_fill(c: &mut dyn Canvas, r: Rect, fallback: bool) -> bool {
    let at = Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    match c.pixel(at) {
        Some(Color::Rgb(red, green, blue)) => {
            (u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114) / 1000 < 150
        }
        _ => fallback,
    }
}

/// `text` cut with an ellipsis to fit `width` pixels (the canvas does not clip text to its rectangle).
pub fn fit_text(c: &mut dyn Canvas, text: &str, font: &Font, width: i32) -> String {
    if width <= 0 {
        return String::new();
    }
    if c.text_width(text, font) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if c.text_width(&cand, font) <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        "\u{2026}".to_string()
    } else {
        chars[..lo].iter().collect::<String>() + "\u{2026}"
    }
}

/// The lens above a hunk of a diff tab: Stage and Revert, or Unstage (`staged`).
pub fn hunk_lens(line: usize, index: usize, staged: bool) -> VirtualLine {
    let base = ((index as u64) + 1) << 3;
    let parts = if staged {
        vec![("\u{2212} Unstage Hunk".to_string(), base | HUNK_UNSTAGE)]
    } else {
        vec![
            ("+ Stage Hunk".to_string(), base | HUNK_STAGE),
            ("\u{21b6} Revert Hunk".to_string(), base | HUNK_REVERT),
        ]
    };
    let mut v = VirtualLine::from_parts(line, &parts);
    v.color = Some(ccl::styles::tokens::current().accent_text);
    v
}

/// What a diff tab shows instead of a diff for a binary or huge file.
pub fn diff_placeholder(old: &str, new: &str) -> Option<String> {
    if old.contains('\0') || new.contains('\0') {
        return Some("Binary file: the changes are not shown here.".to_string());
    }
    let n = old.len().max(new.len());
    if n > 4_000_000 {
        return Some(format!(
            "This file is too large to compare here ({:.1} MB). Open it, or use git diff in a terminal.",
            n as f64 / 1_000_000.0
        ));
    }
    None
}

/// The text a status-line message says for a command that worked.
pub fn summarize(what: &str, out: &str) -> String {
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let first = lines.first().copied().unwrap_or("");
    let word = what.split_whitespace().next().unwrap_or("");
    match word {
        "commit" => {
            // `[main 1a2b3c4] subject`
            let subject = first.split_once("] ").map_or(first, |(_, s)| s);
            format!(
                "{}: {subject}",
                if what.contains("--amend") {
                    "Amended"
                } else {
                    "Committed"
                }
            )
        }
        "add" => "Staged.".to_string(),
        "restore" if what.contains("--staged") => "Unstaged.".to_string(),
        "restore" if !first.is_empty() => first.to_string(),
        "restore" => {
            "Discarded. A copy is in the stash list (Git > Stash and Tags > Pop Stash).".to_string()
        }
        "push" | "publish" | "sync" => {
            let moved = lines
                .iter()
                .rev()
                .find(|l| l.contains("->"))
                .map(|l| l.to_string());
            match moved {
                Some(m) => format!("Pushed: {m}"),
                None if lines.iter().any(|l| l.contains("Already up to date")) => {
                    "Up to date.".to_string()
                }
                None => "Pushed.".to_string(),
            }
        }
        "fetch" => {
            if lines.is_empty() {
                "Fetched: nothing new.".to_string()
            } else {
                "Fetched.".to_string()
            }
        }
        "pull" => {
            if first.is_empty() {
                "Pulled.".to_string()
            } else {
                first.to_string()
            }
        }
        "clone" => "Cloned.".to_string(),
        _ => {
            if first.is_empty() {
                format!("git {what}: done.")
            } else {
                format!("git {what}: {first}")
            }
        }
    }
}

/// The running command in words.
pub fn op_title(what: &str) -> String {
    let word = what.split_whitespace().next().unwrap_or("");
    match word {
        "add" => "Staging".into(),
        "restore" if what.contains("--staged") => "Unstaging".into(),
        "restore" => "Discarding".into(),
        "commit" => "Committing".into(),
        "push" => "Pushing".into(),
        "publish" => "Publishing".into(),
        "pull" => "Pulling".into(),
        "fetch" => "Fetching".into(),
        "sync" => "Syncing".into(),
        "clone" => "Cloning".into(),
        "switch" => "Switching".into(),
        "merge" => "Merging".into(),
        "rebase" => "Rebasing".into(),
        _ => format!("Running git {what}"),
    }
}

/// Whether the command waits on a remote (and can be canceled).
pub fn is_network(what: &str) -> bool {
    let word = what.split_whitespace().next().unwrap_or("");
    matches!(
        word,
        "push" | "pull" | "fetch" | "sync" | "publish" | "clone"
    )
}

/// A file's two sides for a diff: HEAD and the index (`staged`), or the index and the working tree.
pub fn diff_sides(
    git: &Git,
    repo: &Path,
    rel: &str,
    orig: Option<&str>,
    staged: bool,
) -> (String, String) {
    let (old, new, _) = diff_sides_checked(git, repo, rel, orig, staged);
    (old, new)
}

/// What a file's text cannot be compared for (FEATA-05).
const UNREADABLE: &str = "binary or not valid in its encoding";

/// The working file's text, decoded as the editor would (`Err`: why it cannot be compared).
pub fn read_working(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err(UNREADABLE.to_string());
    }
    let d = crate::designer::textfile::decode(&bytes);
    if d.lossy {
        return Err(UNREADABLE.to_string());
    }
    Ok(d.text)
}

/// A blob of git with its own line endings (`Ok(None)`: not there; `Err`: binary or not UTF-8).
fn show_checked(git: &Git, repo: &Path, rev: &str, rel: &str) -> Result<Option<String>, String> {
    match git.show_bytes(repo, rev, rel) {
        None => Ok(None),
        Some(b) if b.contains(&0) => Err(UNREADABLE.to_string()),
        Some(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| UNREADABLE.to_string()),
    }
}

/// The index's text of a file (HEAD's when it is not in the index) for a working tree diff.
pub fn index_side(git: &Git, repo: &Path, rel: &str) -> (String, Option<String>) {
    let r = match show_checked(git, repo, "", rel) {
        Ok(Some(t)) => Ok(Some(t)),
        Ok(None) => show_checked(git, repo, "HEAD", rel),
        Err(e) => Err(e),
    };
    match r {
        Ok(t) => (t.unwrap_or_default(), None),
        Err(e) => (String::new(), Some(e)),
    }
}

/// [`diff_sides`] with the reason when a side cannot be read as text.
pub fn diff_sides_checked(
    git: &Git,
    repo: &Path,
    rel: &str,
    orig: Option<&str>,
    staged: bool,
) -> (String, String, Option<String>) {
    let mut bad: Option<String> = None;
    let mut take = |r: Result<Option<String>, String>| match r {
        Ok(t) => t.unwrap_or_default(),
        Err(e) => {
            bad.get_or_insert(e);
            String::new()
        }
    };
    if staged {
        let old = take(show_checked(git, repo, "HEAD", orig.unwrap_or(rel)));
        let new = take(show_checked(git, repo, "", rel));
        (old, new, bad)
    } else {
        let (old, bad_index) = index_side(git, repo, rel);
        if let Some(e) = bad_index {
            bad = Some(e);
        }
        let new = match read_working(&repo.join(rel)) {
            Ok(t) => t,
            Err(e) => {
                bad.get_or_insert(e);
                String::new()
            }
        };
        (old, new, bad)
    }
}

/// Whether two texts are the same lines (line endings do not count).
pub fn same_lines(a: &str, b: &str) -> bool {
    diff::lines(a) == diff::lines(b)
}

/// The text of the new side for a patch, and whether the patch's `+` lines drop their `\r`
/// (FEATA-03).  The index (`old`) keeps its own endings; the working side comes decoded with `\n`
/// only, so when the index has CRLF the added lines get it too, and when git stores LF for a CRLF
/// working file (`core.autocrlf`) the added lines are LF.
pub fn patch_sides(old: &str, new: &str, staged: bool) -> (String, bool) {
    if old.contains("\r\n") && !new.contains("\r\n") && !new.is_empty() {
        return (new.replace("\r\n", "\n").replace('\n', "\r\n"), false);
    }
    let normalize = !staged && !old.is_empty() && !old.contains("\r\n") && new.contains("\r\n");
    (new.to_string(), normalize)
}

pub fn ui_text(ui: Option<Ui>) -> Option<Handle<CodeEdit>> {
    ui.and_then(|u| u.log_text)
}

impl IdeFeature for ScmFeature {
    fn id(&self) -> &'static str {
        "scm"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        const M: &str = "&Git";
        const REMOTE: &str = "&Git/Rem&ote";
        const MERGE: &str = "&Git/&Merge and Rebase";
        const STASHES: &str = "&Git/S&tash and Tags";
        vec![
            CommandSpec::new(SHOW, "Source &Control")
                .menu(M)
                .group(10)
                .key("Shift+Ctrl+G"),
            CommandSpec::new(COMMIT, "&Commit").menu(M).group(20),
            CommandSpec::new(STAGE_ALL, "Stage &All Changes")
                .menu(M)
                .group(20),
            CommandSpec::new(UNSTAGE_ALL, "&Unstage All")
                .menu(M)
                .group(20),
            CommandSpec::new(REFRESH, "&Refresh").menu(M).group(20),
            CommandSpec::new(SYNC, "S&ync Changes").menu(M).group(30),
            CommandSpec::new(PULL, "&Pull").menu(M).group(30),
            CommandSpec::new(PUSH, "Pu&sh").menu(M).group(30),
            CommandSpec::new(FETCH, "&Fetch").menu(M).group(30),
            CommandSpec::new(PUBLISH, "Publish &Branch")
                .menu(REMOTE)
                .group(10),
            CommandSpec::new(PULL_REBASE, "Pull (&Rebase)")
                .menu(REMOTE)
                .group(10),
            CommandSpec::new(PULL_MERGE, "Pull (&Merge)")
                .menu(REMOTE)
                .group(10),
            CommandSpec::new(CANCEL, "&Cancel Git Operation")
                .menu(REMOTE)
                .group(20),
            CommandSpec::new(CLONE, "C&lone Repository...")
                .menu(REMOTE)
                .group(30),
            CommandSpec::new(SWITCH, "S&witch Branch...")
                .menu(M)
                .group(40),
            CommandSpec::new(NEW_BRANCH, "&New Branch...")
                .menu(M)
                .group(40),
            CommandSpec::new(DELETE_BRANCH, "&Delete Branch...")
                .menu(M)
                .group(40),
            CommandSpec::new(MERGE_BRANCH, "&Merge Branch...")
                .menu(MERGE)
                .group(10),
            CommandSpec::new(REBASE_BRANCH, "&Rebase onto Branch...")
                .menu(MERGE)
                .group(10),
            CommandSpec::new(ABORT, "&Abort Merge or Rebase")
                .menu(MERGE)
                .group(10),
            CommandSpec::new(CHERRY_PICK, "Cherry-&pick Commit...")
                .menu(MERGE)
                .group(20),
            CommandSpec::new(REVERT, "Re&vert Commit...")
                .menu(MERGE)
                .group(20),
            CommandSpec::new(UNDO_COMMIT, "&Undo Last Commit")
                .menu(MERGE)
                .group(20),
            CommandSpec::new(NEXT_CONFLICT, "&Next Conflict")
                .menu(MERGE)
                .group(30),
            CommandSpec::new(ACCEPT_CURRENT, "Accept &Current Change")
                .menu(MERGE)
                .group(30),
            CommandSpec::new(ACCEPT_INCOMING, "Accept &Incoming Change")
                .menu(MERGE)
                .group(30),
            CommandSpec::new(ACCEPT_BOTH, "Accept &Both Changes")
                .menu(MERGE)
                .group(30),
            CommandSpec::new(STASH, "&Stash Changes...")
                .menu(STASHES)
                .group(10),
            CommandSpec::new(STASH_POP, "&Pop Stash...")
                .menu(STASHES)
                .group(10),
            CommandSpec::new(STASH_APPLY, "&Apply Stash...")
                .menu(STASHES)
                .group(10),
            CommandSpec::new(STASH_DROP, "&Drop Stash...")
                .menu(STASHES)
                .group(10),
            CommandSpec::new(TAG, "Create &Tag...")
                .menu(STASHES)
                .group(20),
            CommandSpec::new(DIFF, "Compare with &Last Commit")
                .menu(M)
                .group(50)
                .context("Git: Compare with Last Commit"),
            CommandSpec::new(NEXT_CHANGE, "Ne&xt Change")
                .menu(M)
                .group(50)
                .key("Alt+F5"),
            CommandSpec::new(PREV_CHANGE, "Pre&vious Change")
                .menu(M)
                .group(50)
                .key("Shift+Alt+F5"),
            CommandSpec::new(DIFF_MODE, "Git: Toggle Inline Diff"),
            CommandSpec::new(COMPARE_BRANCH, "Git: Compare File with Branch..."),
            CommandSpec::new(OPEN_AT_REV, "Git: Open File at Revision..."),
            CommandSpec::new(BLAME, "Toggle &Blame")
                .menu(M)
                .group(60)
                .check()
                .context("Git: Toggle Blame"),
            CommandSpec::new(LINE_COMMIT, "Git: Show Commit of Current Line"),
            CommandSpec::new(HISTORY, "File &History")
                .menu(M)
                .group(60)
                .context("Git: File History"),
            CommandSpec::new(LOG, "Show &Log").menu(M).group(60),
            CommandSpec::new(INIT, "&Initialize Repository")
                .menu(M)
                .group(70),
            CommandSpec::new(COMMIT_PUSH, "Git: Commit and Push"),
            CommandSpec::new(DISCARD_ALL, "Git: Discard All Changes..."),
            CommandSpec::new(AMEND, "Git: Toggle Amend").check(),
            CommandSpec::new(SIGNOFF, "Git: Toggle Sign Off").check(),
            CommandSpec::new(TREE_VIEW, "Git: Toggle Changes as Tree").check(),
            CommandSpec::new(CHECKOUT_REV, "Git: Checkout to..."),
            CommandSpec::new(IGNORE, "Git: Add Selected Files to .gitignore"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![
            PageSpec {
                id: PAGE,
                caption: "Source Control",
                place: PagePlace::Right,
            },
            PageSpec {
                id: LOG_PAGE,
                caption: "Git",
                place: PagePlace::Bottom,
            },
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 170,
        }]
    }

    /// The branch in the status bar: click for the switcher.
    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        if id == STATUS && self.repo.is_some() {
            self.switch_branch(ide, app);
        }
    }

    /// A diff tab closes (its close box, Ctrl+F4, Close All).
    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        self.close_diff_page(ide, app, page)
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.build_page(ide, app);
        if self.tree_mode {
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TREE_VIEW)), true);
            self.toggle_view_icon(app);
        }
        if ide.project_root.is_some() {
            self.project_changed(ide, app);
        } else {
            self.show_state(ide, app);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                if self.repo.is_some() {
                    self.refresh(ide, app);
                }
            }
            COMMIT => self.commit(ide, app, true),
            COMMIT_PUSH => self.commit_and_push(ide, app),
            STAGE_ALL => self.stage_all(ide, app),
            UNSTAGE_ALL => self.unstage_all(ide, app),
            DISCARD_ALL => self.discard_all(ide, app),
            REFRESH => {
                if self.repo.is_none() {
                    self.project_changed(ide, app);
                } else {
                    self.head_text.clear();
                    self.status_shown = false;
                    self.refresh(ide, app);
                }
            }
            SYNC => self.network(ide, app, "sync"),
            PULL => self.network(ide, app, "pull"),
            PUSH => self.network(ide, app, "push"),
            FETCH => self.network(ide, app, "fetch"),
            PUBLISH => self.network(ide, app, "publish"),
            PULL_REBASE => self.network(ide, app, "pull --rebase"),
            PULL_MERGE => self.network(ide, app, "pull --no-rebase"),
            CANCEL => self.cancel_operation(ide, app),
            CLONE => self.clone_repo(ide, app),
            SWITCH | CHECKOUT_REV => self.switch_branch(ide, app),
            NEW_BRANCH => self.new_branch(ide, app),
            DELETE_BRANCH => self.delete_branch(ide, app),
            MERGE_BRANCH => self.merge_branch(ide, app),
            REBASE_BRANCH => self.rebase_branch(ide, app),
            ABORT => self.abort_in_progress(ide, app),
            CHERRY_PICK => self.pick_or_revert(ide, app, false),
            REVERT => self.pick_or_revert(ide, app, true),
            UNDO_COMMIT => self.undo_last_commit(ide, app),
            STASH => self.stash(ide, app),
            STASH_POP => self.stash_do(ide, app, "pop"),
            STASH_APPLY => self.stash_do(ide, app, "apply"),
            STASH_DROP => self.stash_do(ide, app, "drop"),
            TAG => self.create_tag(ide, app, None),
            DIFF => self.diff_active(ide, app),
            COMPARE_BRANCH => self.compare_with_branch(ide, app, None),
            OPEN_AT_REV => self.open_at_revision(ide, app, None),
            NEXT_CHANGE => self.goto_change(ide, app, true),
            PREV_CHANGE => self.goto_change(ide, app, false),
            DIFF_MODE => self.toggle_diff_mode(ide, app),
            BLAME => self.toggle_blame(ide, app),
            LINE_COMMIT => self.show_line_commit(ide, app),
            HISTORY => self.file_history(ide, app, None),
            LOG => self.log(ide, app),
            INIT => self.init_repo(ide, app),
            IGNORE => self.tree_action(ide, app, 10),
            AMEND => self.toggle_amend(ide, app),
            SIGNOFF => self.toggle_signoff(ide, app),
            TREE_VIEW => self.toggle_tree_view(ide, app),
            NEXT_CONFLICT => self.next_conflict(ide, app),
            ACCEPT_CURRENT => self.accept_at_caret(ide, app, Take::Current),
            ACCEPT_INCOMING => self.accept_at_caret(ide, app, Take::Incoming),
            ACCEPT_BOTH => self.accept_at_caret(ide, app, Take::Both),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        // The spinner in the status line turns while a command runs.
        if self
            .op
            .as_ref()
            .is_some_and(|(_, s)| s.elapsed() > Duration::from_millis(250))
            && self
                .last_spin
                .is_none_or(|t| t.elapsed() > Duration::from_millis(90))
        {
            self.last_spin = Some(Instant::now());
            self.show_line(app);
        }
        if self.repo.is_none() {
            return;
        }
        // The active editor's bars follow its edits.
        if self
            .last_bars_check
            .is_none_or(|t| t.elapsed() > Duration::from_millis(400))
        {
            self.last_bars_check = Some(Instant::now());
            if let Some(p) = ide.active_path(app)
                && let Some(ed) = ide.editor_of(&p)
            {
                let v = app[ed].version();
                if self.bars_version.get(&p) != Some(&v) {
                    self.update_bars(ide, app, &p);
                }
                if self.conflict_version.get(&p) != Some(&v) {
                    self.update_conflicts(ide, app, &p);
                }
            }
        }
        // Changes made outside (a terminal, another tool): read again every few seconds, less often
        // when `git status` is slow (a very large tree), so the IDE never spends its time in git.
        let wait = Duration::from_millis((self.status_ms as u64 * 10).clamp(5_000, 60_000));
        if self.busy == 0 && self.last_status.is_some_and(|t| t.elapsed() > wait) {
            self.refresh(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => {
                if ide.project_root != self.project {
                    self.project_changed(ide, app);
                }
            }
            // Trusted (or no longer trusted): the pane comes alive, or goes quiet (FEATA-01).
            IdeEvent::TrustChanged => self.project_changed(ide, app),
            IdeEvent::FileOpened { path, .. } => {
                let p = path.to_path_buf();
                self.update_bars(ide, app, &p);
                self.update_conflicts(ide, app, &p);
                if self.blame_on {
                    self.request_blame(ide, app, &p);
                }
            }
            IdeEvent::FileSaved(p) => {
                let p = p.to_path_buf();
                self.update_bars(ide, app, &p);
                self.update_conflicts(ide, app, &p);
                if self.repo.is_some() {
                    self.refresh(ide, app);
                }
                if self.blame_on {
                    self.request_blame(ide, app, &p);
                }
            }
            IdeEvent::VirtualLineClicked {
                path,
                layer,
                tag,
                part,
                ..
            } if *layer == CONFLICT_LAYER && part.is_some() => {
                let n = (*tag >> 3) as usize;
                let take = match *tag & 7 {
                    LENS_CURRENT => Some(Take::Current),
                    LENS_INCOMING => Some(Take::Incoming),
                    LENS_BOTH => Some(Take::Both),
                    LENS_INFO => None,
                    _ => None,
                };
                if let (Some(take), Some(n)) = (take, n.checked_sub(1)) {
                    let p = path.to_path_buf();
                    self.accept(ide, app, &p, n, take);
                }
            }
            IdeEvent::ActiveFileChanged(Some(p)) if self.blame_on => {
                let p = p.to_path_buf();
                self.request_blame(ide, app, &p);
            }
            _ => {}
        }
    }
}
