//! The Timeline page (View > Tool Windows > Timeline): the active file's
//! history in one list, newest first. Its local history versions (every
//! save keeps one, see [`super::history`]) and, when the project is in a
//! Git repository, the commits that changed it. Double-click (or
//! Compare) shows a version against the editor; Restore puts a version
//! into the editor, undoably.

use std::path::{Path, PathBuf};

use super::history::{describe, file_name, history_dir, show_diff, time_text, versions_in};
use super::*;
use crate::vcs::git::{self, Commit, Git};
use ccl::extra::CodeEdit;
use ccl::stdctrls::{Label, ListBox};

pub const PAGE: &str = "timeline";
const SHOW: &str = "Timeline.Show";
const COMPARE: &str = "Timeline.Compare";
const RESTORE: &str = "Timeline.Restore";
/// Commits of the file listed.
const COMMITS: usize = 50;

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A local history version: when (seconds since 1970), where it is kept, its size in bytes.
    Local { time: u64, file: PathBuf, size: u64 },
    /// A commit that changed the file.
    Commit {
        commit: Commit,
        repo: PathBuf,
        rel: String,
    },
}

impl Entry {
    fn time(&self) -> i64 {
        match self {
            Entry::Local { time, .. } => *time as i64,
            Entry::Commit { commit, .. } => commit.time,
        }
    }
}

/// The two kinds of history merged, the newest first.
pub fn merge(mut local: Vec<Entry>, commits: Vec<Entry>) -> Vec<Entry> {
    local.extend(commits);
    local.sort_by_key(|e| std::cmp::Reverse(e.time()));
    local
}

#[derive(Default)]
pub struct TimelineFeature {
    list: Option<Handle<ListBox>>,
    title: Option<Handle<Label>>,
    /// The rows of the list.
    pub entries: Vec<Entry>,
    /// The file the rows are for.
    pub path: Option<PathBuf>,
    /// Commits arrive from a worker thread: the answer is for this file.
    generation: u64,
    /// FEATB-12: what the last events asked for (`Some(None)`: no file); done in `idle`, and
    /// only while the page is shown.
    pending: Option<Option<PathBuf>>,
}

impl IdeFeature for TimelineFeature {
    fn id(&self) -> &'static str {
        "timeline"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "Time&line").menu("&View/Tool &Windows/Anal&ysis Windows"),
            CommandSpec::new(
                COMPARE,
                "Timeline: Compare the Selected Version with the Editor",
            ),
            CommandSpec::new(RESTORE, "Timeline: Restore the Selected Version"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Timeline",
            place: PagePlace::Bottom,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet) = ide.page(PAGE) else { return };
        let bar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[bar];
            p.ctl.set_bounds(0, 0, 800, 28);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, tool};
        let tbar = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Tl",
            vec![
                tool(
                    "compare",
                    "git-compare",
                    "Compare",
                    "Double-click",
                    "compare the selected version with the file in the editor",
                )
                .cmd(COMPARE),
                tool(
                    "restore",
                    "history",
                    "Restore",
                    "",
                    "replace the file with the selected version",
                )
                .cmd(RESTORE),
            ],
        );
        tbar.place(app, Rect::bounds(2, 0, tbar.width, 28));
        let x = 6 + tbar.width;
        let title = app.create_control::<Label>(Some(me), bar.id());
        app[title].set_caption("Open a file to see its history.");
        app[title].ctl.set_position(x + 10, 7);
        self.title = Some(title);
        let list = app.create_control::<ListBox>(Some(me), sheet.id());
        app[list].ctl.set_align(Align::Client);
        app[list].on_selection_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<TimelineFeature, _>(app, me, |f, ide, app| {
                    f.describe_selected(ide, app)
                });
            });
        });
        app[list].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<TimelineFeature, _>(app, me, |f, ide, app| f.compare(ide, app));
            });
        });
        self.list = Some(list);
        // The page is hidden at first: the history is read when it is shown.
        self.pending = Some(ide.active_path(app));
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.pending.is_some()
            && ide.page_visible(app, PAGE)
            && let Some(path) = self.pending.take()
        {
            self.refresh(ide, app, path);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                let active = ide.active_path(app);
                self.pending = None;
                self.refresh(ide, app, active);
                ide.show_page(app, PAGE);
            }
            COMPARE => self.compare(ide, app),
            RESTORE => self.restore(ide, app),
            _ => {}
        }
    }

    fn on_event(&mut self, _ide: &mut Ide, _app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ActiveFileChanged(p) => self.pending = Some(p.map(Path::to_path_buf)),
            // The history keeps the version in its own handler of this event; `idle` looks
            // after it later.
            IdeEvent::FileSaved(p) => {
                let current = self
                    .pending
                    .as_ref()
                    .map_or(self.path.as_deref(), |p| p.as_deref());
                if current == Some(*p) {
                    self.pending = Some(Some(p.to_path_buf()));
                }
            }
            IdeEvent::FileClosed(p) if self.path.as_deref() == Some(*p) => {
                self.pending = Some(None)
            }
            _ => {}
        }
    }
}

impl TimelineFeature {
    /// The rows for `path` (the local versions at once, the commits when git has answered).
    pub fn refresh(&mut self, ide: &mut Ide, app: &mut App, path: Option<PathBuf>) {
        self.generation += 1;
        self.path = path.clone();
        self.entries = Vec::new();
        self.show(ide, app, "");
        let Some(path) = path else { return };
        // No disk access here: the versions and the commits come from one worker.
        let dir = history_dir(ide, &path);
        let (generation, me, sender) = (self.generation, ide.component_id(), app.sender());
        std::thread::spawn(move || {
            let local = dir.map(|d| local_entries(&d)).unwrap_or_default();
            let commits = commit_entries(&path);
            sender.queue(move |app| {
                with_feature::<TimelineFeature, _>(app, me, |f, ide, app| {
                    f.commits_arrived(ide, app, generation, local, commits)
                });
            });
        });
    }

    fn commits_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        generation: u64,
        local: Vec<Entry>,
        commits: Vec<Entry>,
    ) {
        if generation != self.generation {
            return;
        }
        self.entries = merge(local, commits);
        self.show(ide, app, "");
    }

    /// The list and its title from [`Self::entries`].
    fn show(&mut self, ide: &mut Ide, app: &mut App, _note: &str) {
        let (Some(list), Some(title)) = (self.list, self.title) else {
            return;
        };
        let _ = ide;
        let rows: Vec<String> = self.entries.iter().map(row_text).collect();
        let caption = match &self.path {
            Some(p) => format!(
                "{}: {} (double-click compares with the editor)",
                file_name(p),
                plural(rows.len(), "version")
            ),
            None => "Open a file to see its history.".to_string(),
        };
        app[title].set_caption(caption);
        let lb = &mut app[list];
        lb.items_mut().clear();
        if rows.is_empty() && self.path.is_some() {
            lb.items_mut().add("No versions yet: every save keeps one.");
        }
        for r in rows {
            lb.items_mut().add(r);
        }
    }

    /// The title says how the selected local version differs from the editor (one diff, for
    /// the picked row only).
    fn describe_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(title), Some(path), Some(Entry::Local { time, file, .. })) =
            (self.title, self.path.clone(), self.selected(app))
        else {
            return;
        };
        let Some(i) = ide.doc_index(&path) else {
            return;
        };
        let now_text = app[ide.docs[i].editor].text();
        let text = describe(time, &file, &now_text);
        app[title].set_caption(format!("{}: {}", file_name(&path), text.trim()));
    }

    /// Picks row `index` of the list.
    pub fn select(&mut self, app: &mut App, index: usize) {
        if let Some(list) = self.list {
            app[list].set_item_index(index as i32);
        }
    }

    fn selected(&self, app: &App) -> Option<Entry> {
        let i = app[self.list?].item_index();
        usize::try_from(i)
            .ok()
            .and_then(|i| self.entries.get(i))
            .cloned()
    }

    /// The text of an entry's version (`None`: could not be read).
    fn text_of(entry: &Entry) -> Option<String> {
        match entry {
            Entry::Local { file, .. } => std::fs::read_to_string(file).ok(),
            Entry::Commit { commit, repo, rel } => Git::find()?.show(repo, &commit.hash, rel),
        }
    }

    fn compare(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(entry), Some(path)) = (self.selected(app), self.path.clone()) else {
            return ide.set_status(app, "Pick a version in the Timeline first.");
        };
        let Some(i) = ide.doc_index(&path) else {
            return;
        };
        let Some(old) = Self::text_of(&entry) else {
            return ide.set_status(app, "Could not read that version.");
        };
        let now = app[ide.docs[i].editor].text();
        let title = format!("{} ({} \u{2194} editor)", file_name(&path), label(&entry));
        show_diff(ide, app, &path, &title, old, now);
    }

    fn restore(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(entry), Some(path)) = (self.selected(app), self.path.clone()) else {
            return ide.set_status(app, "Pick a version in the Timeline first.");
        };
        let Some(i) = ide.doc_index(&path) else {
            return;
        };
        let Some(old) = Self::text_of(&entry) else {
            return ide.set_status(app, "Could not read that version.");
        };
        let editor = ide.docs[i].editor;
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            super::super::code::replace_text_undoably(ed, app, &old)
        });
        ide.set_status(
            app,
            format!(
                "Restored the version from {} (Ctrl+Z undoes it).",
                label(&entry)
            ),
        );
    }
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// `local 2026-10-25 12:01:30` or `a1b2c3d`.
fn label(e: &Entry) -> String {
    match e {
        Entry::Local { time, .. } => format!("local {}", time_text(*time)),
        Entry::Commit { commit, .. } => format!("commit {}", commit.short()),
    }
}

fn row_text(e: &Entry) -> String {
    match e {
        Entry::Local { time, size, .. } => format!(
            "Local   {}   {}",
            time_text(*time),
            crate::designer::build::size_text(*size)
        ),
        Entry::Commit { commit, .. } => {
            let refs = if commit.refs.is_empty() {
                String::new()
            } else {
                format!(" [{}]", commit.refs)
            };
            format!(
                "Git     {}   {}  {}  {}{refs}",
                commit.short(),
                commit.date,
                commit.author,
                commit.subject
            )
        }
    }
}

fn local_entries(dir: &Path) -> Vec<Entry> {
    versions_in(dir)
        .into_iter()
        .map(|(time, file)| {
            let size = std::fs::metadata(&file).map_or(0, |m| m.len());
            Entry::Local { time, file, size }
        })
        .collect()
}

/// The commits of `path`, when its folder is in a Git repository (worker thread).
fn commit_entries(path: &Path) -> Vec<Entry> {
    let Some(git) = Git::find() else {
        return Vec::new();
    };
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Some(repo) = git.repo_root(dir) else {
        return Vec::new();
    };
    let Some(rel) = git::relative(&repo, path) else {
        return Vec::new();
    };
    git.log(&repo, Some(&rel), COMMITS)
        .unwrap_or_default()
        .into_iter()
        .map(|commit| Entry::Commit {
            commit,
            repo: repo.clone(),
            rel: rel.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(time: i64) -> Entry {
        Entry::Commit {
            commit: Commit {
                hash: "abcdef0123".into(),
                author: "a".into(),
                date: "2026-10-25".into(),
                time,
                subject: "s".into(),
                refs: String::new(),
                parents: Vec::new(),
            },
            repo: PathBuf::from("r"),
            rel: "f.rs".into(),
        }
    }

    #[test]
    fn local_versions_and_commits_are_merged_newest_first() {
        let local = vec![
            Entry::Local {
                time: 300,
                file: PathBuf::from("a"),
                size: 1,
            },
            Entry::Local {
                time: 100,
                file: PathBuf::from("b"),
                size: 1,
            },
        ];
        let merged = merge(local, vec![commit(200), commit(400)]);
        let times: Vec<i64> = merged.iter().map(Entry::time).collect();
        assert_eq!(times, [400, 300, 200, 100]);
    }

    #[test]
    fn rows_say_what_kind_of_version_they_are() {
        assert!(row_text(&commit(5)).starts_with("Git     abcdef0"));
        assert_eq!(label(&commit(5)), "commit abcdef0");
        assert_eq!(plural(1, "version"), "1 version");
        assert_eq!(plural(0, "version"), "0 versions");
        let local = Entry::Local {
            time: 0,
            file: PathBuf::from("f"),
            size: 2048,
        };
        assert!(
            row_text(&local).starts_with("Local   "),
            "{}",
            row_text(&local)
        );
        assert!(row_text(&local).contains("KB"), "{}", row_text(&local));
    }
}
