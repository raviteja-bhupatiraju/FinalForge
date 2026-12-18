//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- selection and actions ---------------------------------------------------

    pub(super) fn selected(&self, app: &App) -> Vec<NodeRef> {
        let Some(ui) = self.ui else { return Vec::new() };
        let t = &app[ui.tree];
        let mut sel = t.selections();
        if sel.is_empty()
            && let Some(s) = t.selected()
        {
            sel.push(s);
        }
        sel.iter()
            .filter_map(|n| t.items().get(*n))
            .filter_map(|n| self.nodes.get((n.data as usize).wrapping_sub(1)).cloned())
            .collect()
    }

    pub(super) fn file_of(&self, path: &str) -> Option<&FileStatus> {
        self.file_index
            .get(path)
            .and_then(|i| self.status.files.get(*i))
    }

    /// The files selected: `(group, file)`; a group or a folder stands for its files.
    pub(super) fn selected_files(&self, app: &App) -> Vec<(Group, FileStatus)> {
        let mut out: Vec<(Group, FileStatus)> = Vec::new();
        let mut seen: HashSet<(Group, String)> = HashSet::new();
        for n in self.selected(app) {
            match n {
                NodeRef::File(g, p) => {
                    if let Some(f) = self.file_of(&p)
                        && seen.insert((g, p.clone()))
                    {
                        out.push((g, f.clone()));
                    }
                }
                NodeRef::Group(g) => {
                    for f in self
                        .group_files(g)
                        .into_iter()
                        .filter(|f| self.passes(&f.path))
                    {
                        if seen.insert((g, f.path.clone())) {
                            out.push((g, f));
                        }
                    }
                }
                NodeRef::Dir(g, d) => {
                    let prefix = format!("{d}/");
                    for f in self
                        .group_files(g)
                        .into_iter()
                        .filter(|f| f.path.starts_with(&prefix) && self.passes(&f.path))
                    {
                        if seen.insert((g, f.path.clone())) {
                            out.push((g, f));
                        }
                    }
                }
            }
        }
        out
    }

    pub(super) fn group_files(&self, g: Group) -> Vec<FileStatus> {
        let v = match g {
            Group::Conflicts => self.status.conflicts(),
            Group::Staged => self.status.staged(),
            Group::Changes => self.status.unstaged(),
            Group::Untracked => self.status.untracked(),
        };
        v.into_iter().cloned().collect()
    }

    /// A hover action of a row was clicked.
    pub(super) fn row_action(&mut self, ide: &mut Ide, app: &mut App, node: usize, act: Action) {
        let Some(ui) = self.ui else { return };
        // The row acted on is the selection, unless it was already part of it.
        let selected: Vec<usize> = app[ui.tree].selections();
        if !selected.contains(&node)
            || matches!(
                act,
                Action::StageGroup | Action::UnstageGroup | Action::DiscardGroup
            )
        {
            app.with_taken_as::<TreeView, _>(ui.tree.id(), |app, t| t.select(app, Some(node)));
        }
        match act {
            Action::Open => self.tree_action(ide, app, 1),
            Action::Diff => self.tree_action(ide, app, 0),
            Action::Stage | Action::StageGroup => self.tree_action(ide, app, 2),
            Action::Unstage | Action::UnstageGroup => self.tree_action(ide, app, 3),
            Action::Discard => self.discard_selected(ide, app, true),
            Action::DiscardGroup => {
                let g = self.selected(app).into_iter().find_map(|n| match n {
                    NodeRef::Group(g) => Some(g),
                    _ => None,
                });
                match g {
                    Some(Group::Changes) => self.discard_all(ide, app),
                    _ => self.discard_selected(ide, app, true),
                }
            }
        }
    }

    pub(super) fn tree_action(&mut self, ide: &mut Ide, app: &mut App, what: u8) {
        match what {
            0 => self.open_selected_diff(ide, app),
            1 => {
                if let (Some((_, f)), Some(repo)) =
                    (self.selected_files(app).first().cloned(), self.repo.clone())
                {
                    ide.open_file(app, &repo.join(&f.path), None);
                }
            }
            2 => {
                let paths: Vec<String> = self
                    .selected_files(app)
                    .into_iter()
                    .filter(|(g, _)| *g != Group::Staged)
                    .map(|(_, f)| f.path)
                    .collect();
                self.stage(ide, app, paths);
            }
            3 => {
                let paths: Vec<String> = self
                    .selected_files(app)
                    .into_iter()
                    .filter(|(g, _)| *g == Group::Staged)
                    .map(|(_, f)| f.path)
                    .collect();
                self.unstage(ide, app, paths);
            }
            4 => self.discard_selected(ide, app, true),
            5 => {
                if let Some((_, f)) = self.selected_files(app).first().cloned() {
                    self.file_history(ide, app, Some(f.path));
                }
            }
            6 => self.stage_all(ide, app),
            7 => self.unstage_all(ide, app),
            8 => {
                let rel = self
                    .selected_files(app)
                    .first()
                    .map(|(_, f)| f.path.clone());
                self.compare_with_branch(ide, app, rel);
            }
            9 => {
                let rel = self
                    .selected_files(app)
                    .first()
                    .map(|(_, f)| f.path.clone());
                self.open_at_revision(ide, app, rel);
            }
            10 => {
                let paths: Vec<String> = self
                    .selected_files(app)
                    .into_iter()
                    .filter(|(g, _)| *g == Group::Untracked)
                    .map(|(_, f)| f.path)
                    .collect();
                self.ignore(ide, app, paths);
            }
            11 => {
                let text: Vec<String> = self
                    .selected_files(app)
                    .into_iter()
                    .map(|(_, f)| f.path)
                    .collect();
                if !text.is_empty() {
                    app.set_clipboard_text(&text.join("\n"));
                    ide.set_status(app, format!("Copied {} path(s).", text.len()));
                }
            }
            12 => self.discard_all(ide, app),
            _ => {}
        }
    }

    pub(super) fn toggle_selected_stage(&mut self, ide: &mut Ide, app: &mut App) {
        let files = self.selected_files(app);
        if !files.is_empty() && files.iter().all(|(g, _)| *g == Group::Staged) {
            self.unstage(ide, app, files.into_iter().map(|(_, f)| f.path).collect());
        } else {
            self.stage(
                ide,
                app,
                files
                    .into_iter()
                    .filter(|(g, _)| *g != Group::Staged)
                    .map(|(_, f)| f.path)
                    .collect(),
            );
        }
    }

    /// Stages `paths` (relative to the repository).
    pub fn stage(&mut self, ide: &mut Ide, app: &mut App, paths: Vec<String>) {
        if paths.is_empty() {
            ide.set_status(app, "Select changed files to stage.");
            return;
        }
        self.save_for(ide, app, SaveScope::Paths(paths.clone()));
        self.op(ide, app, "add", true, move |git, repo| {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            git.stage(repo, &refs)
        });
    }

    pub fn unstage(&mut self, ide: &mut Ide, app: &mut App, paths: Vec<String>) {
        if paths.is_empty() {
            ide.set_status(app, "Select staged files to unstage.");
            return;
        }
        self.op(ide, app, "restore --staged", true, move |git, repo| {
            let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
            git.unstage(repo, &refs)
        });
    }

    pub(super) fn stage_all(&mut self, ide: &mut Ide, app: &mut App) {
        let paths: Vec<String> = self
            .status
            .files
            .iter()
            .filter(|f| f.unstaged() || f.untracked() || f.conflicted())
            .map(|f| f.path.clone())
            .collect();
        if paths.is_empty() {
            ide.set_status(app, "Nothing to stage.");
            return;
        }
        // One `git add -A` is far faster than 20,000 paths.
        if paths.len() > 500 {
            self.save_for(ide, app, SaveScope::Repo);
            self.op(ide, app, "add", true, |git, repo| {
                git.run(repo, &["add", "-A"]).into_result()
            });
            return;
        }
        self.stage(ide, app, paths);
    }

    pub(super) fn unstage_all(&mut self, ide: &mut Ide, app: &mut App) {
        if self.status.staged().len() > 500 {
            self.op(ide, app, "restore --staged", true, |git, repo| {
                git.unstage(repo, &["."])
            });
            return;
        }
        let paths: Vec<String> = self
            .status
            .staged()
            .iter()
            .map(|f| f.path.clone())
            .collect();
        self.unstage(ide, app, paths);
    }

    /// Throws the selected files' changes away (after asking when `ask`).
    pub(super) fn discard_selected(&mut self, ide: &mut Ide, app: &mut App, ask: bool) {
        let files: Vec<FileStatus> = self
            .selected_files(app)
            .into_iter()
            .filter(|(g, _)| *g != Group::Staged)
            .map(|(_, f)| f)
            .collect();
        if files.is_empty() {
            ide.set_status(
                app,
                "Select changed or untracked files to discard (staged files: unstage them first).",
            );
            return;
        }
        self.discard_asking(ide, app, files, ask);
    }

    /// Discards every unstaged change of tracked files, after asking; a copy is kept as a stash.
    pub(super) fn discard_all(&mut self, ide: &mut Ide, app: &mut App) {
        let files: Vec<FileStatus> = self.status.unstaged().into_iter().cloned().collect();
        if files.is_empty() {
            ide.set_status(app, "No unstaged changes to discard.");
            return;
        }
        self.discard_asking(ide, app, files, true);
    }

    pub(super) fn discard_asking(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        files: Vec<FileStatus>,
        ask: bool,
    ) {
        if ask {
            let untracked = files.iter().filter(|f| f.untracked()).count();
            let tracked = files.len() - untracked;
            let what = if files.len() == 1 {
                files[0].path.clone()
            } else {
                format!("{} files", files.len())
            };
            let mut text = format!("Discard the changes to {what}?");
            if tracked > 0 {
                text.push_str("\n\nA copy of the changes is kept as a stash named \"Discarded changes\": Git > Stash and Tags > Pop Stash brings it back.");
            }
            if untracked > 0 {
                text.push_str(&format!("\n\n{untracked} untracked file(s) will be deleted for good (git keeps no copy of them)."));
            }
            let r = app.message_dlg(
                "Discard Changes",
                &text,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
            );
            if r != ModalResult::Yes {
                return;
            }
        }
        self.discard(ide, app, files);
    }

    /// Discards `files` without asking (tracked changes are saved as a stash first).
    pub fn discard(&mut self, ide: &mut Ide, app: &mut App, files: Vec<FileStatus>) {
        self.op(ide, app, "restore", true, move |git, r| {
            let mut kept = false;
            if files.iter().any(|f| !f.untracked()) {
                // A safety copy: not fatal when it cannot be made (an empty repository has no HEAD).
                kept = matches!(git.snapshot(r, "Discarded changes (Source Control)"), Ok(Some(_)));
            }
            let refs: Vec<&FileStatus> = files.iter().collect();
            git.discard(r, &refs)?;
            // FEATA-18: say what really happened.
            Ok(if kept {
                "Discarded. A copy of the tracked changes is in the stash list (Git > Stash and Tags > Pop Stash)."
                    .to_string()
            } else {
                let n = files.iter().filter(|f| f.untracked()).count();
                format!("Deleted {n} untracked file(s).")
            })
        });
    }

    pub(super) fn ignore(&mut self, ide: &mut Ide, app: &mut App, paths: Vec<String>) {
        if paths.is_empty() {
            ide.set_status(app, "Select untracked files to add to .gitignore.");
            return;
        }
        self.op(ide, app, "ignore", true, move |git, repo| {
            for p in &paths {
                git.ignore(repo, p)?;
            }
            Ok(format!("Added {} pattern(s) to .gitignore.", paths.len()))
        });
    }

    /// Puts `text` in the commit box (and sets Amend).
    pub fn set_message(&mut self, app: &mut App, text: &str, amend: bool) {
        self.amend = amend;
        if let Some(ui) = self.ui {
            app[ui.message].set_text(text);
        }
        self.show_counter(app);
    }

    /// The commit message box (for tests).
    pub fn message_box(&self) -> Option<ComponentId> {
        self.ui.map(|u| u.message.id())
    }

    /// The Commit button (for tests).
    pub fn commit_button(&self) -> Option<ComponentId> {
        self.ui.map(|u| u.commit.id())
    }

    /// Whether the pane shows an empty state (not the changes), and its
    /// text.
    pub fn notice(&self, app: &App) -> Option<String> {
        let ui = self.ui?;
        app[ui.notice]
            .ctl
            .visible()
            .then(|| app[ui.notice_text].text().to_string())
    }

    /// Commits with the message box's text (staging everything first when
    /// nothing is staged, after asking when `ask`).
    pub fn commit(&mut self, ide: &mut Ide, app: &mut App, ask: bool) {
        let Some(ui) = self.ui else { return };
        if self.repo.is_none() {
            ide.set_status(
                app,
                "The project is not in a Git repository (Git > Initialize Repository).",
            );
            return;
        }
        let message = app[ui.message].text().trim().to_string();
        let amend = self.amend;
        let signoff = self.signoff;
        if message.is_empty() {
            ide.show_page(app, PAGE);
            app.set_focus(ui.message.id());
            ide.set_status(app, "Type a commit message first (then Ctrl+Enter).");
            self.push_after = false;
            return;
        }
        if self.in_conflict() {
            ide.set_status(
                app,
                "Resolve the merge conflicts and stage those files before committing.",
            );
            self.reveal_group(app, Group::Conflicts);
            self.push_after = false;
            return;
        }
        self.save_for(ide, app, SaveScope::Repo);
        let staged = self.status.staged().len();
        let all: Vec<String> = self
            .status
            .files
            .iter()
            .filter(|f| f.unstaged() || f.untracked())
            .map(|f| f.path.clone())
            .collect();
        let mut stage_first = Vec::new();
        // A merge, cherry-pick or revert in progress is committed as it is, without staging all.
        let merging = self.in_progress() != InProgress::None;
        if staged == 0 && !amend && !merging {
            if all.is_empty() {
                ide.set_status(app, "Nothing to commit: there are no changes.");
                self.push_after = false;
                return;
            }
            if ask {
                let r = app.message_dlg(
                    "Commit",
                    &format!(
                        "No changes are staged. Stage all {} changed files and commit them?",
                        all.len()
                    ),
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
                );
                if r != ModalResult::Yes {
                    self.push_after = false;
                    return;
                }
            }
            stage_first = all;
        }
        if self.msg_history.last() != Some(&message) {
            self.msg_history.push(message.clone());
            if self.msg_history.len() > 50 {
                self.msg_history.remove(0);
            }
        }
        self.hist_pos = None;
        self.pending_commit = Some((message.clone(), amend));
        app[ui.message].set_text("");
        self.amend = false;
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(AMEND)), false);
        self.show_counter(app);
        let what = if amend { "commit --amend" } else { "commit" };
        self.op(ide, app, what, true, move |git, repo| {
            if !stage_first.is_empty() {
                let refs: Vec<&str> = stage_first.iter().map(String::as_str).collect();
                git.stage(repo, &refs)?;
            }
            git.commit_with(repo, &message, amend, signoff)
        });
    }

    pub(super) fn commit_and_push(&mut self, ide: &mut Ide, app: &mut App) {
        self.push_after = true;
        self.commit(ide, app, true);
    }

    pub(super) fn undo_last_commit(&mut self, ide: &mut Ide, app: &mut App) {
        if self.status.head.is_none() {
            ide.set_status(app, "There is no commit to undo.");
            return;
        }
        let r = app.message_dlg("Undo Last Commit", "Undo the last commit? Its changes stay staged and its message goes back in the box, so nothing is lost.", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]));
        if r != ModalResult::Yes {
            return;
        }
        // Everything git is asked happens on the worker; the box is only touched when it worked.
        self.op = Some(("reset --soft HEAD~1".to_string(), Instant::now()));
        self.spawn(ide, app, |git, repo| {
            if !git.run(repo, &["rev-parse", "--verify", "-q", "HEAD~1"]).ok {
                return Msg::Undone {
                    message: None,
                    result: Err(
                        "This is the repository's first commit; it cannot be undone here."
                            .to_string(),
                    ),
                    first: true,
                };
            }
            let message = git.last_message(repo);
            Msg::Undone {
                message,
                result: git.reset(repo, "HEAD~1", Reset::Soft),
                first: false,
            }
        });
    }

    // ---- remotes ------------------------------------------------------------------------

    /// Fetch, pull, push, publish or sync, off the UI thread, with Cancel while it runs.
    pub(super) fn network(&mut self, ide: &mut Ide, app: &mut App, what: &'static str) {
        if self.repo.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        if self.op.as_ref().is_some_and(|(w, _)| is_network(w)) {
            ide.set_status(app, "Another git operation is still running: wait for it, or cancel it (Git > Remote > Cancel Git Operation).");
            return;
        }
        // Fetch and push read no file of the working tree: nothing is saved for them (FEATA-15).
        let scope = match what {
            "fetch" | "push" | "publish" => SaveScope::None,
            _ => SaveScope::Repo,
        };
        self.save_for(ide, app, scope);
        let st = self.status.clone();
        self.op(ide, app, what, true, move |git, repo| match what {
            "pull" => git.pull(repo),
            "push" => git.push(repo, &st),
            "publish" => git.publish(repo, st.branch.as_deref().unwrap_or("HEAD")),
            "pull --rebase" => git.pull_with(repo, true),
            "pull --no-rebase" => git.pull_with(repo, false),
            "sync" => {
                let mut out = String::new();
                if st.upstream.is_some() {
                    out = git.pull(repo)?;
                }
                // A pull that brought commits keeps our commits ahead: push them.
                let pushed = git.push(repo, &st)?;
                out.push('\n');
                out.push_str(&pushed);
                Ok(out.trim().to_string())
            }
            _ => git.fetch(repo),
        });
    }

    pub(super) fn cancel_operation(&mut self, ide: &mut Ide, app: &mut App) {
        if git::cancel_network() {
            ide.set_status(app, "Canceling the git operation...");
        } else {
            ide.set_status(app, "No fetch, pull or push is running.");
        }
    }
}
