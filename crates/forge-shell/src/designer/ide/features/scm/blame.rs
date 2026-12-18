//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- change bars ------------------------------------------------------------------

    /// HEAD's text of `path` when it was read already; otherwise it is
    /// read on a worker ([`Msg::Head`] makes the bars then) and `None`.
    pub(super) fn cached_head(
        &mut self,
        ide: &Ide,
        app: &App,
        path: &Path,
        rel: &str,
    ) -> Option<Option<String>> {
        if let Some(t) = self.head_text.get(path) {
            return Some(t.clone());
        }
        // No commit yet: nothing is committed.
        let Some(head) = self.status.head.clone() else {
            return Some(None);
        };
        if self.head_pending.insert(path.to_path_buf()) {
            let (path, rel) = (path.to_path_buf(), rel.to_string());
            self.spawn(ide, app, move |git, repo| Msg::Head {
                text: git.show(repo, &head, &rel),
                path,
                head,
            });
        }
        None
    }

    /// HEAD's text of `path` (cached; read now when it is not: for
    /// commands, not for what runs while typing).
    /// `Some` with the text when it is known; otherwise it is read on a worker, `then` runs when it
    /// arrives ([`Msg::HeadFor`]) and this returns `None`.
    pub(super) fn head_of(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        then: HeadThen,
    ) -> Option<Option<String>> {
        if let Some(t) = self.head_text.get(path) {
            return Some(t.clone());
        }
        let (Some(_), Some(repo)) = (self.git.clone(), self.repo.clone()) else {
            return Some(None);
        };
        let Some(rel) = git::relative(&repo, path) else {
            return Some(None);
        };
        let Some(head) = self.status.head.clone() else {
            self.head_text.insert(path.to_path_buf(), None);
            return Some(None);
        };
        let path = path.to_path_buf();
        ide.set_status(app, "Reading the last commit...");
        self.spawn(ide, app, move |git, repo| Msg::HeadFor {
            text: git.show(repo, &head, &rel),
            path,
            head,
            then,
        });
        None
    }

    /// The change bars of an open file, against HEAD.
    pub fn update_bars(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        // Before the first status, HEAD is not known yet.
        if !self.status_shown {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let Some(rel) = git::relative(&repo, path) else {
            return;
        };
        let Some(ed) = ide.editor_of(path) else {
            return;
        };
        let version = app[ed].version();
        // Large File Mode has no per-edit work: no bars, no copy of the text, no diff (FEATA-16).
        if crate::designer::ide::features::largefile::is_large(path) {
            if self
                .bars_version
                .insert(path.to_path_buf(), version)
                .is_none()
            {
                ide.set_decorations(app, path, LAYER, Decorations::default());
            }
            return;
        }
        self.bars_version.insert(path.to_path_buf(), version);
        let untracked = self
            .status
            .files
            .iter()
            .any(|f| f.path == rel && f.untracked());
        let old = if untracked {
            Some(String::new())
        } else {
            match self.cached_head(ide, app, path, &rel) {
                Some(t) => t,
                None => return,
            }
        };
        let text = app[ed].text();
        let Some(old) = old else {
            // Not committed and not untracked: ignored, or no commit yet.
            if self.status.head.is_none() && !text.is_empty() {
                let n = diff::lines(&text).len();
                let d = bars(&diff::line_changes(
                    &[Hunk {
                        old_start: 0,
                        old_len: 0,
                        new_start: 0,
                        new_len: n,
                    }],
                    n,
                ));
                ide.set_decorations(app, path, LAYER, d);
            } else {
                ide.set_decorations(app, path, LAYER, Decorations::default());
            }
            return;
        };
        // Beyond the diff tab's limit a Myers diff on the UI thread takes seconds per pause.
        if old.len().max(text.len()) > 4_000_000 {
            ide.set_decorations(app, path, LAYER, Decorations::default());
            return;
        }
        // A big text, or a file whose last diff was slow, is compared on a worker (FEATA-16); the bars
        // are applied when it is done, if the editor still holds that version.
        if text.len() > 2_000_000 || self.bars_slow.contains(path) {
            if !self.bars_pending.insert(path.to_path_buf()) {
                return;
            }
            let sender = app.sender();
            let me = ide.component_id();
            let p = path.to_path_buf();
            std::thread::spawn(move || {
                let hunks = diff::diff_texts(&old, &text);
                let n = diff::lines(&text).len();
                let changes = diff::line_changes(&hunks, n);
                sender.queue(move |app| {
                    features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                        s.bars_ready(ide, app, p, version, changes)
                    });
                });
            });
            return;
        }
        let started = Instant::now();
        let hunks = diff::diff_texts(&old, &text);
        let n = diff::lines(&text).len();
        let changes = diff::line_changes(&hunks, n);
        if started.elapsed() > Duration::from_millis(30) {
            self.bars_slow.insert(path.to_path_buf());
        }
        ide.set_decorations(app, path, LAYER, bars(&changes));
    }

    /// A worker's change bars for `path` at editor `version` are ready.
    fn bars_ready(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: PathBuf,
        version: u64,
        changes: Vec<(usize, ChangeKind)>,
    ) {
        self.bars_pending.remove(&path);
        let Some(ed) = ide.editor_of(&path) else {
            return;
        };
        if app[ed].version() == version {
            ide.set_decorations(app, &path, LAYER, bars(&changes));
        } else {
            // Edited since: diff the newer text.
            self.update_bars(ide, app, &path);
        }
    }

    pub(super) fn update_all_bars(&mut self, ide: &mut Ide, app: &mut App) {
        let paths: Vec<PathBuf> = ide.docs.iter().map(|d| d.path.clone()).collect();
        for p in paths {
            self.update_bars(ide, app, &p);
        }
    }

    /// The change hunks of the active editor (against HEAD).
    /// `None` also while HEAD's text is read on a worker (the change navigation then runs again).
    pub(super) fn active_hunks(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        forward: bool,
    ) -> Option<(Handle<CodeEdit>, Vec<Hunk>)> {
        let path = ide.active_path(app)?;
        let ed = ide.editor_of(&path)?;
        let old = self
            .head_of(ide, app, &path, HeadThen::Change(forward))?
            .unwrap_or_default();
        Some((ed, diff::diff_texts(&old, &app[ed].text())))
    }

    // ---- blame ----------------------------------------------------------------------

    pub(super) fn toggle_blame(&mut self, ide: &mut Ide, app: &mut App) {
        self.blame_on = !self.blame_on;
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(BLAME)), self.blame_on);
        if self.blame_on {
            match ide.active_path(app) {
                Some(p) => self.request_blame(ide, app, &p),
                None => ide.set_status(
                    app,
                    "Blame shows who changed each line of the file you open.",
                ),
            }
        } else {
            ide.clear_decoration_layer(app, BLAME_LAYER);
            ide.set_status(app, "Blame is off.");
        }
    }

    pub(super) fn request_blame(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let Some(repo) = self.repo.clone() else {
            ide.set_status(app, "Blame needs a Git repository.");
            return;
        };
        let Some(rel) = git::relative(&repo, path) else {
            return;
        };
        if self
            .status
            .files
            .iter()
            .any(|f| f.path == rel && f.untracked())
        {
            ide.set_status(app, "This file is not committed yet: no blame.");
            return;
        }
        let contents = ide.editor_of(path).map(|e| app[e].text());
        let path = path.to_path_buf();
        self.spawn(ide, app, move |git, repo| Msg::Blame {
            lines: git.blame(repo, &rel, contents.as_deref()),
            path,
        });
    }

    pub(super) fn show_blame(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        lines: &[BlameLine],
    ) {
        let now = git::now();
        let mut d = Decorations::default();
        let mut prev = "";
        for (n, b) in lines.iter().enumerate() {
            if b.hash == prev {
                continue;
            }
            prev = &b.hash;
            let text = if b.uncommitted() {
                "    You, not committed yet".to_string()
            } else {
                format!(
                    "    {}, {} \u{00b7} {}",
                    b.author,
                    git::ago(b.time, now),
                    b.summary
                )
            };
            let mut g = GhostText::new(n, text);
            g.color = Some(BLAME_FG);
            d.ghost.push(g);
        }
        ide.set_decorations(app, path, BLAME_LAYER, d);
        ide.set_status(app, "Blame: each change's author, age and commit are shown at the end of its first line (Git > Toggle Blame hides them).");
    }

    // ---- blame ---------------------------------------------------------------------------

    /// The commit of the line at the caret: shown in the Git page.
    pub(super) fn show_line_commit(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(p) = ide.active_path(app) else {
            return;
        };
        let Some(ed) = ide.editor_of(&p) else { return };
        let line = app[ed].caret().line;
        let Some(b) = self.blame_lines.get(&p).and_then(|l| l.get(line)).cloned() else {
            ide.set_status(
                app,
                "Turn Blame on (Git > Toggle Blame), then put the caret on a line.",
            );
            return;
        };
        if b.uncommitted() {
            ide.set_status(app, "This line is not committed yet.");
            return;
        }
        ide.show_page(app, LOG_PAGE);
        let hash = b.hash.clone();
        self.log_selected = None;
        // Select it in the log when it is there; otherwise show it alone.
        if let Some(k) = self.log_commits.iter().position(|c| c.hash == hash) {
            self.log_selected = Some(k);
        } else {
            // FEATA-35: the log model stays as it is; the details show alone.
            self.detail_only = Some(hash.clone());
            if let Some(list) = self.ui.and_then(|u| u.log_list) {
                app[list].set_item_index(-1);
            }
            if let Some(t) = self.ui.and_then(|u| u.log_text) {
                app[t].set_text("...");
            }
            let short: String = hash.chars().take(8).collect();
            ide.set_status(
                app,
                format!("Commit {short} is not in the loaded part of the log."),
            );
            self.spawn(ide, app, move |git, repo| {
                let details = git.commit_details(repo, &hash);
                let files = git.commit_changes(repo, &hash);
                Msg::Details {
                    hash,
                    details,
                    files,
                    diff: None,
                }
            });
            return;
        }
        if let (Some(k), Some(list)) = (self.log_selected, self.ui.and_then(|u| u.log_list))
            && let Some(row) = self.log_shown.iter().position(|i| *i == k)
        {
            app[list].set_item_index(row as i32);
        }
        self.log_selected(ide, app, false);
    }
}
