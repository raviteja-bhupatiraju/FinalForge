//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- branches, tags, stashes ---------------------------------------------------------

    /// The branch switcher: search by typing; recent branches first, then local, remote and tags.
    pub(super) fn switch_branch(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(git), Some(repo)) = (self.git.clone(), self.repo.clone()) else {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        };
        ide.set_status(app, "Reading branches and tags...");
        self.spawn_in(ide, app, git, repo, |git, repo| Msg::Branches {
            branches: git.branches(repo),
            recent: git.recent_branches(repo),
            tags: git.tags(repo),
        });
    }

    /// The branches have been read: opens the switcher.
    pub(super) fn show_branch_switcher(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        branches: Vec<git::Branch>,
        recent: Vec<String>,
        tags: Vec<String>,
    ) {
        enum Target {
            Create,
            Rev,
            Branch(String),
            Remote(String),
            Tag(String),
        }
        let mut names = vec![
            "+ Create New Branch...".to_string(),
            "+ Check Out a Tag or Commit...".to_string(),
        ];
        let mut targets = vec![Target::Create, Target::Rev];
        let current = branches.iter().find(|b| b.current).map(|b| b.name.clone());
        let locals: Vec<&git::Branch> = branches
            .iter()
            .filter(|b| !b.remote && !b.current)
            .collect();
        let mut used: HashSet<String> = HashSet::new();
        for r in recent
            .iter()
            .filter(|r| locals.iter().any(|b| &b.name == *r))
        {
            if used.insert(r.clone()) {
                names.push(format!("{r}   (recent)"));
                targets.push(Target::Branch(r.clone()));
            }
        }
        for b in &locals {
            if used.insert(b.name.clone()) {
                names.push(b.name.clone());
                targets.push(Target::Branch(b.name.clone()));
            }
        }
        for b in branches.iter().filter(|b| b.remote) {
            // `origin/x` with a local `x` is the same branch: not listed twice.
            let short = b.name.split_once('/').map_or(b.name.as_str(), |(_, s)| s);
            if branches.iter().any(|l| !l.remote && l.name == short) {
                continue;
            }
            names.push(format!("{}   (remote)", b.name));
            targets.push(Target::Remote(b.name.clone()));
        }
        for t in tags.iter().take(200) {
            names.push(format!("{t}   (tag)"));
            targets.push(Target::Tag(t.clone()));
        }
        let title = match &current {
            Some(c) => format!("Switch Branch (on {c})"),
            None => "Switch Branch (HEAD is detached)".to_string(),
        };
        let Some(i) = quick_pick_dialog(
            app,
            &title,
            "Type to search branches, remotes and tags",
            names,
            false,
        ) else {
            return;
        };
        match &targets[i] {
            Target::Create => self.new_branch(ide, app),
            Target::Rev => self.checkout_revision(ide, app),
            Target::Branch(name) => self.switch_to(ide, app, name.clone(), false),
            Target::Remote(name) => {
                let name = name.clone();
                self.save_for(ide, app, SaveScope::Repo);
                self.op(
                    ide,
                    app,
                    &format!("switch --track {name}"),
                    true,
                    move |git, repo| git.switch_tracking(repo, &name),
                );
            }
            Target::Tag(t) => {
                let t = t.clone();
                self.save_for(ide, app, SaveScope::Repo);
                self.op(
                    ide,
                    app,
                    &format!("switch --detach {t}"),
                    true,
                    move |git, repo| git.checkout_detached(repo, &t),
                );
            }
        }
    }

    pub(super) fn checkout_revision(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(rev) = input_dialog(
            app,
            "Check Out",
            "Tag, commit or branch (HEAD is detached when it is not a branch):",
            "",
        ) else {
            return;
        };
        let rev = rev.trim().to_string();
        if rev.is_empty() {
            return;
        }
        self.save_for(ide, app, SaveScope::Repo);
        self.op(
            ide,
            app,
            &format!("switch --detach {rev}"),
            true,
            move |git, repo| git.checkout_detached(repo, &rev),
        );
    }

    /// Switches to branch `name` (`create`: a new one from HEAD).
    pub fn switch_to(&mut self, ide: &mut Ide, app: &mut App, name: String, create: bool) {
        self.save_for(ide, app, SaveScope::Repo);
        if create {
            self.op(
                ide,
                app,
                &format!("switch -c {name}"),
                true,
                move |git, repo| git.create_branch(repo, &name),
            );
        } else {
            self.op(
                ide,
                app,
                &format!("switch {name}"),
                true,
                move |git, repo| git.switch(repo, &name),
            );
        }
    }

    pub(super) fn new_branch(&mut self, ide: &mut Ide, app: &mut App) {
        if self.repo.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        let Some(name) = input_dialog(
            app,
            "New Branch",
            "Branch name (made from the current commit and switched to):",
            "",
        ) else {
            return;
        };
        let name = name.trim().replace(' ', "-");
        if name.is_empty() {
            return;
        }
        self.switch_to(ide, app, name, true);
    }

    /// Picks a local branch other than the current one (`None`: canceled or none).
    /// The names are read on a worker; [`Self::branch_names`] opens the picker when they arrive.
    pub(super) fn pick_branch(&mut self, ide: &mut Ide, app: &mut App, usage: BranchUse) {
        let (Some(git), Some(repo)) = (self.git.clone(), self.repo.clone()) else {
            return;
        };
        let remote_too = !matches!(usage, BranchUse::Delete);
        self.spawn_in(ide, app, git, repo, move |git, repo| {
            let names: Vec<String> = git
                .branches(repo)
                .into_iter()
                .filter(|b| !b.current && (remote_too || !b.remote))
                .map(|b| b.name)
                .collect();
            Msg::BranchNames { usage, names }
        });
    }

    pub(super) fn branch_names(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        usage: BranchUse,
        names: Vec<String>,
    ) {
        if names.is_empty() {
            ide.set_status(app, "There is no other branch.");
            return;
        }
        let title = match &usage {
            BranchUse::Delete => "Delete Branch".to_string(),
            BranchUse::Merge => format!("Merge into {}", self.status.branch_text()),
            BranchUse::Rebase => format!("Rebase {} onto", self.status.branch_text()),
            BranchUse::Compare(rel) => format!("Compare {rel} with"),
        };
        let Some(i) =
            quick_pick_dialog(app, &title, "Type to search branches", names.clone(), false)
        else {
            return;
        };
        let Some(name) = names.get(i).cloned() else {
            return;
        };
        match usage {
            BranchUse::Delete => self.delete_branch_named(ide, app, name),
            BranchUse::Merge => self.merge_branch_named(ide, app, name),
            BranchUse::Rebase => self.rebase_branch_named(ide, app, name),
            BranchUse::Compare(rel) => self.revision_diff(ide, app, rel, name),
        }
    }

    pub(super) fn delete_branch(&mut self, ide: &mut Ide, app: &mut App) {
        self.pick_branch(ide, app, BranchUse::Delete);
    }

    pub(super) fn delete_branch_named(&mut self, ide: &mut Ide, app: &mut App, name: String) {
        let r = app.message_dlg("Delete Branch", &format!("Delete the branch {name}? Git refuses when it holds commits that no other branch has."), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]));
        if r != ModalResult::Yes {
            return;
        }
        self.op(
            ide,
            app,
            &format!("branch -d {name}"),
            true,
            move |git, repo| git.delete_branch(repo, &name, false),
        );
    }

    pub(super) fn merge_branch(&mut self, ide: &mut Ide, app: &mut App) {
        self.pick_branch(ide, app, BranchUse::Merge);
    }

    pub(super) fn merge_branch_named(&mut self, ide: &mut Ide, app: &mut App, name: String) {
        self.save_for(ide, app, SaveScope::Repo);
        self.op(
            ide,
            app,
            &format!("merge {name}"),
            true,
            move |git, repo| git.merge(repo, &name),
        );
    }

    pub(super) fn rebase_branch(&mut self, ide: &mut Ide, app: &mut App) {
        self.pick_branch(ide, app, BranchUse::Rebase);
    }

    pub(super) fn rebase_branch_named(&mut self, ide: &mut Ide, app: &mut App, name: String) {
        let r = app.message_dlg("Rebase", &format!("Rebase the current branch onto {name}? Its commits are replayed on top of it (their hashes change)."), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]));
        if r != ModalResult::Yes {
            return;
        }
        self.save_for(ide, app, SaveScope::Repo);
        self.op(
            ide,
            app,
            &format!("rebase {name}"),
            true,
            move |git, repo| git.rebase(repo, &name),
        );
    }

    /// Aborts the merge or rebase that is in progress.
    pub(super) fn abort_in_progress(&mut self, ide: &mut Ide, app: &mut App) {
        if self.repo.is_none() {
            return;
        }
        let state = self.in_progress();
        let what = match state {
            InProgress::Rebase => "rebase",
            InProgress::Merge => "merge",
            InProgress::CherryPick => "cherry-pick",
            InProgress::Revert => "revert",
            InProgress::None => {
                ide.set_status(
                    app,
                    "No merge, rebase, cherry-pick or revert is in progress.",
                );
                return;
            }
        };
        let r = app.message_dlg(
            "Abort",
            &format!("Abort the {what}? The branch goes back to how it was before it started."),
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
        );
        if r != ModalResult::Yes {
            return;
        }
        self.save_for(ide, app, SaveScope::Repo);
        self.op(
            ide,
            app,
            &format!("{what} --abort"),
            true,
            move |git, repo| match state {
                InProgress::Rebase => git.rebase_abort(repo),
                InProgress::CherryPick => git.cherry_pick_abort(repo),
                InProgress::Revert => git.revert_abort(repo),
                _ => git.merge_abort(repo),
            },
        );
    }

    pub(super) fn create_tag(&mut self, ide: &mut Ide, app: &mut App, rev: Option<String>) {
        if self.repo.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        let rev = rev.unwrap_or_else(|| "HEAD".to_string());
        let Some(name) = input_dialog(
            app,
            "Create Tag",
            &format!(
                "Tag name (at {}):",
                if rev == "HEAD" {
                    "the current commit".to_string()
                } else {
                    rev.chars().take(7).collect()
                }
            ),
            "",
        ) else {
            return;
        };
        let name = name.trim().replace(' ', "-");
        if name.is_empty() {
            return;
        }
        let msg = input_dialog(
            app,
            "Create Tag",
            "Message (leave empty for a lightweight tag):",
            "",
        )
        .unwrap_or_default();
        self.op(ide, app, &format!("tag {name}"), true, move |git, repo| {
            git.create_tag(repo, &name, &rev, Some(&msg))
        });
    }

    pub(super) fn stash(&mut self, ide: &mut Ide, app: &mut App) {
        if self.status.files.is_empty() {
            ide.set_status(app, "No changes to stash.");
            return;
        }
        let Some(msg) = input_dialog(
            app,
            "Stash Changes",
            "Message (optional; untracked files are stashed too):",
            "",
        ) else {
            return;
        };
        self.save_for(ide, app, SaveScope::Repo);
        self.op(ide, app, "stash push", true, move |git, repo| {
            git.stash_push(repo, msg.trim(), true)
        });
    }

    /// `pop`, `apply` or `drop` of a stash the user picks.
    pub(super) fn stash_do(&mut self, ide: &mut Ide, app: &mut App, verb: &'static str) {
        if self.git.is_none() || self.repo.is_none() {
            return;
        }
        // The list read after every command: no git call on the UI thread (FEATA-11).  When it is
        // empty it is read again, and the command goes on when the list arrives.
        let stashes = self.stashes.clone();
        if stashes.is_empty() {
            if self.pending_stash_verb.is_none() {
                self.pending_stash_verb = Some(verb);
                self.read_stashes(ide, app);
                return;
            }
            self.pending_stash_verb = None;
            ide.set_status(app, "There are no stashes.");
            return;
        }
        let names: Vec<String> = stashes
            .iter()
            .map(|s| format!("{}   {}", s.name, s.message))
            .collect();
        let Some(i) = quick_pick_dialog(
            app,
            &format!(
                "{} Stash",
                match verb {
                    "pop" => "Pop",
                    "apply" => "Apply",
                    _ => "Drop",
                }
            ),
            "Pick a stash",
            names,
            false,
        ) else {
            return;
        };
        let name = stashes[i].name.clone();
        if verb == "drop" {
            let r = app.message_dlg(
                "Drop Stash",
                &format!("Delete {name} for good?"),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
            );
            if r != ModalResult::Yes {
                return;
            }
        }
        if verb != "drop" {
            self.save_for(ide, app, SaveScope::Repo);
        }
        self.op(
            ide,
            app,
            &format!("stash {verb}"),
            true,
            move |git, repo| git.stash_do(repo, verb, &name),
        );
    }

    /// Cherry-pick or revert the commit selected in the log (or typed).
    pub(super) fn pick_or_revert(&mut self, ide: &mut Ide, app: &mut App, revert: bool) {
        let hash = match self.log_selected.and_then(|i| self.log_commits.get(i)) {
            Some(c) => c.hash.clone(),
            None => match input_dialog(
                app,
                if revert {
                    "Revert Commit"
                } else {
                    "Cherry-pick Commit"
                },
                "Commit hash (select a commit in the log to skip this):",
                "",
            ) {
                Some(h) if !h.trim().is_empty() => h.trim().to_string(),
                _ => return,
            },
        };
        self.save_for(ide, app, SaveScope::Repo);
        let verb = if revert { "revert" } else { "cherry-pick" };
        self.op(
            ide,
            app,
            &format!("{verb} {}", hash.chars().take(7).collect::<String>()),
            true,
            move |git, repo| {
                if revert {
                    git.revert(repo, &hash)
                } else {
                    git.cherry_pick(repo, &hash)
                }
            },
        );
    }

    pub(super) fn clone_repo(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(git) = self.git() else {
            ide.set_status(app, "Git was not found (https://git-scm.com).");
            return;
        };
        let Some(url) = input_dialog(app, "Clone Repository", "Repository URL:", "") else {
            return;
        };
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let name = url
            .trim_end_matches('/')
            .rsplit(['/', ':'])
            .next()
            .unwrap_or("repo")
            .trim_end_matches(".git")
            .to_string();
        let base = self
            .project
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let Some(dest) = input_dialog(
            app,
            "Clone Repository",
            "Clone into this folder (it is opened afterwards):",
            &base.join(&name).display().to_string(),
        ) else {
            return;
        };
        let dest = PathBuf::from(dest.trim());
        if dest.is_dir() && std::fs::read_dir(&dest).is_ok_and(|mut d| d.next().is_some()) {
            ide.set_status(app, format!("{} exists and is not empty.", dest.display()));
            return;
        }
        self.clone_dest = Some(dest.clone());
        let (d2, parent) = (
            dest.clone(),
            dest.parent().map(Path::to_path_buf).unwrap_or_default(),
        );
        self.op_in(
            ide,
            app,
            git,
            parent,
            &format!("clone {}", dest.display()),
            move |git, _| git.clone_repo(&url, &d2),
        );
        // The pane has nothing else to show: it says where the clone goes.
        self.show_state(ide, app);
    }

    /// [`Self::op`] in a folder that is not the repository (clone).
    pub(super) fn op_in(
        &mut self,
        ide: &Ide,
        app: &App,
        git: Git,
        dir: PathBuf,
        what: &str,
        f: impl FnOnce(&Git, &Path) -> Result<String, String> + Send + 'static,
    ) {
        self.op = Some((what.to_string(), Instant::now()));
        let what = what.to_string();
        let _ = std::fs::create_dir_all(&dir);
        self.spawn_in(ide, app, git, dir, move |git, dir| Msg::Done {
            result: f(git, dir),
            what,
            refresh: false,
        });
    }

    /// Compare a file with its text on a branch.
    pub(super) fn compare_with_branch(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        rel: Option<String>,
    ) {
        let Some(rel) = rel.or_else(|| self.active_rel(ide, app)) else {
            ide.set_status(
                app,
                "Select a changed file, or open one, to compare it with a branch.",
            );
            return;
        };
        self.pick_branch(ide, app, BranchUse::Compare(rel));
    }

    pub(super) fn open_at_revision(&mut self, ide: &mut Ide, app: &mut App, rel: Option<String>) {
        let Some(rel) = rel.or_else(|| self.active_rel(ide, app)) else {
            ide.set_status(app, "Open a file of the repository first.");
            return;
        };
        let Some(rev) = input_dialog(
            app,
            "Open File at Revision",
            &format!("Revision of {rel} (a commit, tag, branch or HEAD~2):"),
            "HEAD~1",
        ) else {
            return;
        };
        let rev = rev.trim().to_string();
        if !rev.is_empty() {
            self.revision_diff(ide, app, rel, rev);
        }
    }

    pub(super) fn revision_diff(&mut self, ide: &mut Ide, app: &mut App, rel: String, rev: String) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let path = repo.join(&rel);
        self.spawn(ide, app, move |git, repo| Msg::Revision {
            title: format!("{rel} @ {rev}"),
            text: git.show(repo, &rev, &rel),
            path,
        });
    }

    pub(super) fn active_rel(&self, ide: &Ide, app: &App) -> Option<String> {
        let repo = self.repo.clone()?;
        git::relative(&repo, &ide.active_path(app)?)
    }

    pub(super) fn init_repo(&mut self, ide: &mut Ide, app: &mut App) {
        if self.restricted {
            ide.set_status(app, "Source control is off in Restricted Mode.");
            return;
        }
        let (Some(git), Some(dir)) = (self.git(), self.project.clone()) else {
            ide.set_status(
                app,
                if self.project.is_none() {
                    "Open a project or folder first."
                } else {
                    "Git was not found (https://git-scm.com)."
                },
            );
            return;
        };
        if self.repo.is_some() {
            ide.set_status(app, "The project is in a Git repository already.");
            return;
        }
        // On a worker; `done` looks for the repository again when it worked.
        self.op_in(ide, app, git, dir, "init", move |git, d| git.init(d));
    }
}
