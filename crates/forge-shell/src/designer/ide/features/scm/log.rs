//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- the Git page: the commit graph, history, output ---------------------------------

    #[allow(clippy::type_complexity)]
    pub(super) fn build_log_page(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
    ) -> (
        Option<Handle<ListBox>>,
        Option<Handle<CodeEdit>>,
        Option<Handle<Label>>,
        Option<Handle<ccl::searchbox::SearchBox>>,
        Option<Handle<ListBox>>,
        ComponentId,
    ) {
        let me = Self::me(ide);
        let menu = app.create::<PopupMenu>(Some(me)).id();
        let Some(sheet) = ide.page(LOG_PAGE) else {
            return (None, None, None, None, None, menu);
        };
        let head = Self::strip(app, me, sheet.id(), 26);
        use crate::designer::ide::iconbar::{self, tool};
        let hbar = iconbar::icon_bar(
            app,
            me,
            head.id(),
            "GitHead",
            vec![
                tool(
                    "log",
                    "history",
                    "Log",
                    "",
                    "show the commit log of the current branch",
                ),
                tool(
                    "all",
                    "git-branch",
                    "All Branches",
                    "",
                    "show the commits of every branch in the graph",
                )
                .toggle(),
                tool(
                    "file",
                    "file-clock",
                    "File History",
                    "",
                    "show the history of the file in front",
                ),
                tool(
                    "output",
                    "terminal",
                    "Git Output",
                    "",
                    "show the output of the git commands",
                ),
            ],
        );
        let bar_panel = Self::side(app, me, head.id(), hbar.width, Align::Right);
        app.set_parent(hbar.bar, Some(bar_panel.id()));
        if let Some(c) = app.control_mut(hbar.bar) {
            c.ctl_mut().set_align(Align::Client);
        }
        hbar.on(app, "log", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(LOG)))
            });
        });
        hbar.on(app, "all", move |app| {
            features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                s.toggle_all_branches(ide, app)
            });
        });
        hbar.on(app, "file", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(HISTORY)))
            });
        });
        hbar.on(app, "output", move |app| {
            features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| s.show_output(ide, app));
        });
        let filter = crate::designer::filterbox::filter_box(
            app,
            me,
            head.id(),
            "Filter by message, author, hash or ref",
        );
        {
            let e = &mut app[filter];
            e.ctl.set_align(Align::Right);
            e.ctl.set_width(210);
            e.ctl.set_hint(
                "Show only the commits whose message, author, hash or refs contain this text",
            );
            e.ctl.set_show_hint(true);
        }
        app[filter].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.log_filter_changed(ide, app)
                });
            });
        });
        let title = app.create_control::<Label>(Some(me), head.id());
        {
            let l = &mut app[title];
            l.ctl.set_align(Align::Client);
            l.ctl.font_mut().color = ccl::styles::tokens::current().text_muted;
        }
        let list = app.create_control::<ListBox>(Some(me), sheet.id());
        {
            let l = &mut app[list];
            l.ctl.set_align(Align::Left);
            l.ctl.set_width(660);
            l.set_style(ListBoxStyle::OwnerDrawFixed);
        }
        let view = self.logview.clone();
        app[list].on_draw_item.set(move |_app, sender, c, a| {
            let focused = sender
                .downcast_ref::<ListBox>()
                .is_some_and(|l| l.ctl.focused());
            draw_commit(c, a, focused, &view.borrow());
        });
        app[list].on_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.log_selected(ide, app, false)
                });
            });
        });
        app[list].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.log_selected(ide, app, true)
                });
            });
        });
        for (caption, what) in [
            ("Copy Commit &Hash", 0u8),
            ("-", 99),
            ("&Cherry-pick", 1),
            ("Re&vert", 2),
            ("-", 99),
            ("Reset to Here (&Soft)...", 3),
            ("Reset to Here (&Mixed)...", 4),
            ("Reset to Here (Har&d)...", 5),
            ("-", 99),
            ("Create &Branch Here...", 6),
            ("Create &Tag Here...", 7),
            ("Check &Out (Detached)", 8),
            ("Compare with &HEAD", 9),
        ] {
            let item = app.create_menu_item(Some(me), menu, caption);
            if what != 99 {
                app[item].on_click.set(move |app, _, _| {
                    features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                        s.log_menu_action(ide, app, what)
                    });
                });
            }
        }
        app[list].ctl.popup_menu = Some(menu);
        let split = app.create_control::<Splitter>(Some(me), sheet.id());
        app.control_mut(split)
            .unwrap()
            .ctl_mut()
            .set_align(Align::Left);
        let right = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[right];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let files = app.create_control::<ListBox>(Some(me), right.id());
        {
            let l = &mut app[files];
            l.ctl.set_align(Align::Top);
            l.ctl.set_height(110);
            l.ctl
                .set_hint("The files this commit changed: double-click one to see its diff");
            l.ctl.set_show_hint(true);
        }
        app[files].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.open_commit_file(ide, app)
                });
            });
        });
        let text = app.create_control::<CodeEdit>(Some(me), right.id());
        {
            let t = &mut app[text];
            t.ctl.set_align(Align::Client);
            t.set_read_only(true);
            t.set_show_line_numbers(false);
            t.set_show_folding(false);
        }
        self.head_bar = Some(hbar);
        (
            Some(list),
            Some(text),
            Some(title),
            Some(filter),
            Some(files),
            menu,
        )
    }

    pub(super) fn toggle_all_branches(&mut self, ide: &mut Ide, app: &mut App) {
        self.log_all = !self.log_all;
        self.log(ide, app);
    }

    pub(super) fn file_history(&mut self, ide: &mut Ide, app: &mut App, rel: Option<String>) {
        let rel = match rel {
            Some(r) => r,
            None => {
                let (Some(repo), Some(p)) = (self.repo.clone(), ide.active_path(app)) else {
                    ide.set_status(app, "Open a file of the repository to see its history.");
                    return;
                };
                match git::relative(&repo, &p) {
                    Some(r) => r,
                    None => return,
                }
            }
        };
        ide.show_page(app, LOG_PAGE);
        self.spawn(ide, app, move |git, repo| Msg::Log {
            commits: git.log(repo, Some(&rel), 300),
            path: Some(rel),
            more: false,
        });
    }

    pub(super) fn log(&mut self, ide: &mut Ide, app: &mut App) {
        if self.repo.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        ide.show_page(app, LOG_PAGE);
        let all = self.log_all;
        self.spawn(ide, app, move |git, repo| Msg::Log {
            commits: git.log_graph(repo, LOG_PAGE_SIZE, 0, all),
            path: None,
            more: false,
        });
    }

    pub(super) fn load_more_log(&mut self, ide: &mut Ide, app: &mut App) {
        let (all, skip) = (self.log_all, self.log_commits.len());
        self.spawn(ide, app, move |git, repo| Msg::Log {
            commits: git.log_graph(repo, LOG_PAGE_SIZE, skip, all),
            path: None,
            more: true,
        });
    }

    pub(super) fn log_filter_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(f) = self.ui.and_then(|ui| ui.log_filter) else {
            return;
        };
        let text = app[f].text().to_string();
        if text != self.log_filter {
            self.log_filter = text;
            self.show_log(ide, app);
        }
    }

    /// The log in the list: the graph, refs as chips, author and age.
    pub(super) fn show_log(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let (Some(list), Some(title)) = (ui.log_list, ui.log_title) else {
            return;
        };
        let now = git::now();
        let filter = self.log_filter.to_lowercase();
        let by_path = self.log_path.is_some();
        // Branches and merges are only drawn for the plain log (a filter or one file's history skips commits).
        let graph_ok = !by_path && filter.is_empty();
        if graph_ok {
            let input: Vec<(String, Vec<String>)> = self
                .log_commits
                .iter()
                .map(|c| (c.hash.clone(), c.parents.clone()))
                .collect();
            self.log_graph = graph::layout(&input);
        } else {
            self.log_graph.clear();
        }
        self.log_shown = (0..self.log_commits.len())
            .filter(|i| {
                let c = &self.log_commits[*i];
                filter.is_empty()
                    || c.subject.to_lowercase().contains(&filter)
                    || c.author.to_lowercase().contains(&filter)
                    || c.hash.starts_with(&filter)
                    || c.refs.to_lowercase().contains(&filter)
            })
            .collect();
        let mut rows = Vec::with_capacity(self.log_shown.len());
        let mut width = 0usize;
        for i in &self.log_shown {
            let c = &self.log_commits[*i];
            let g = if graph_ok {
                self.log_graph.get(*i).cloned()
            } else {
                None
            };
            width = width.max(g.as_ref().map_or(0, |g| g.width));
            rows.push(LogRow {
                graph: g,
                short: c.short().to_string(),
                subject: c.subject.clone(),
                author: c.author.clone(),
                ago: git::ago(c.time, now),
                refs: parse_refs(&c.refs),
                merge: c.parents.len() > 1,
            });
        }
        {
            let mut v = self.logview.borrow_mut();
            v.rows = rows;
            v.lanes = width.min(MAX_LANES);
            v.more = !self.log_complete && !by_path;
        }
        let caption = match &self.log_path {
            Some(p) => format!("History of {p}: {}", commits(self.log_commits.len())),
            None if !filter.is_empty() => format!(
                "{} of {} on {}",
                self.log_shown.len(),
                commits(self.log_commits.len()),
                if self.log_all {
                    "all branches".to_string()
                } else {
                    self.status.branch_text()
                }
            ),
            None => format!(
                "Log: {}{} on {}",
                commits(self.log_commits.len()),
                if self.log_complete { "" } else { "+" },
                if self.log_all {
                    "all branches".to_string()
                } else {
                    self.status.branch_text()
                }
            ),
        };
        app[title].ctl.set_caption(caption);
        app[title].ctl.set_hint("Click a commit for its details; double-click for its first file's diff; right-click for cherry-pick, revert, reset, branch and tag");
        let lb = &mut app[list];
        lb.items_mut().clear();
        if self.log_commits.is_empty() {
            lb.items_mut().add("No commits yet.");
        }
        for i in &self.log_shown {
            let c = &self.log_commits[*i];
            lb.items_mut().add(format!(
                "{} {} {} {}",
                c.short(),
                c.subject,
                c.author,
                c.refs
            ));
        }
        if !self.log_complete && !by_path {
            lb.items_mut().add("Load more commits...");
        }
        ide.show_page(app, LOG_PAGE);
    }

    /// The selected commit's index in `log_commits` (`None`: the "load more" row or nothing).
    pub(super) fn selected_commit(&self, app: &App) -> Option<usize> {
        let list = self.ui?.log_list?;
        let i = app[list].item_index();
        (i >= 0)
            .then(|| self.log_shown.get(i as usize).copied())
            .flatten()
    }

    pub(super) fn log_selected(&mut self, ide: &mut Ide, app: &mut App, open: bool) {
        let Some(ui) = self.ui else { return };
        let (Some(list), Some(text)) = (ui.log_list, ui.log_text) else {
            return;
        };
        let i = app[list].item_index();
        if i >= 0 && i as usize == self.log_shown.len() && !self.log_complete {
            self.load_more_log(ide, app);
            return;
        }
        let Some(k) = self.selected_commit(app) else {
            return;
        };
        let Some(c) = self.log_commits.get(k).cloned() else {
            return;
        };
        self.log_selected = Some(k);
        app[text].set_text("...");
        // `git show` of a big commit takes a while: on a worker.
        let log_path = self.log_path.clone();
        self.spawn(ide, app, move |git, repo| {
            let details = git.commit_details(repo, &c.hash);
            let files = git.commit_changes(repo, &c.hash);
            let diff = if open {
                let file = log_path.or_else(|| files.first().map(|f| f.path.clone()));
                file.map(|rel| {
                    let old = git
                        .show(repo, &format!("{}^", c.hash), &rel)
                        .unwrap_or_default();
                    let new = git.show(repo, &c.hash, &rel).unwrap_or_default();
                    (repo.join(&rel), format!("{rel} @ {}", c.short()), old, new)
                })
            } else {
                None
            };
            Msg::Details {
                hash: c.hash.clone(),
                details,
                files,
                diff,
            }
        });
    }

    /// The files of the selected commit in their list, with their line counts.
    pub(super) fn show_commit_files(&mut self, app: &mut App) {
        let Some(list) = self.ui.and_then(|ui| ui.log_files) else {
            return;
        };
        let lb = &mut app[list];
        lb.items_mut().clear();
        for f in &self.log_files {
            let counts = match (f.added, f.removed) {
                (Some(a), Some(r)) => format!("+{a} \u{2212}{r}"),
                _ => "binary".to_string(),
            };
            let name = match &f.orig {
                Some(o) => format!("{o} \u{2192} {}", f.path),
                None => f.path.clone(),
            };
            lb.items_mut()
                .add(format!("{}   {name}   {counts}", f.status));
        }
    }

    /// Double-click in the commit's file list: that file's diff in the commit.
    pub(super) fn open_commit_file(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let Some(list) = ui.log_files else { return };
        let i = app[list].item_index();
        let (Some(f), Some(c)) = (
            (i >= 0)
                .then(|| self.log_files.get(i as usize).cloned())
                .flatten(),
            self.log_selected
                .and_then(|k| self.log_commits.get(k))
                .cloned(),
        ) else {
            return;
        };
        self.spawn(ide, app, move |git, repo| {
            let old = f.orig.clone().unwrap_or_else(|| f.path.clone());
            let o = git
                .show(repo, &format!("{}^", c.hash), &old)
                .unwrap_or_default();
            let n = git.show(repo, &c.hash, &f.path).unwrap_or_default();
            Msg::Details {
                hash: c.hash.clone(),
                details: git.commit_details(repo, &c.hash),
                files: git.commit_changes(repo, &c.hash),
                diff: Some((
                    repo.join(&f.path),
                    format!("{} @ {}", f.path, c.short()),
                    o,
                    n,
                )),
            }
        });
    }

    /// An item of the log's context menu.
    pub(super) fn log_menu_action(&mut self, ide: &mut Ide, app: &mut App, what: u8) {
        let Some(k) = self.selected_commit(app) else {
            ide.set_status(app, "Select a commit first.");
            return;
        };
        let Some(c) = self.log_commits.get(k).cloned() else {
            return;
        };
        self.log_selected = Some(k);
        let short = c.short().to_string();
        match what {
            0 => {
                app.set_clipboard_text(&c.hash);
                ide.set_status(app, format!("Copied {}.", c.hash));
            }
            1 | 2 => self.pick_or_revert(ide, app, what == 2),
            3..=5 => {
                let (mode, word) = match what {
                    3 => (Reset::Soft, "soft: the changes stay staged"),
                    4 => (Reset::Mixed, "mixed: the changes stay in the working tree"),
                    _ => (Reset::Hard, "HARD: every change since then is thrown away"),
                };
                let extra = if what == 5 {
                    "\n\nUncommitted changes to tracked files are saved as a stash named \"Before hard reset\" first; untracked files are not touched."
                } else {
                    ""
                };
                let r = app.message_dlg(
                    "Reset",
                    &format!(
                        "Move {} to {short} ({word})?{extra}",
                        self.status.branch.as_deref().unwrap_or("HEAD")
                    ),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]),
                );
                if r != ModalResult::Yes {
                    return;
                }
                self.save_for(ide, app, SaveScope::Repo);
                let hash = c.hash.clone();
                self.op(
                    ide,
                    app,
                    &format!("reset {short}"),
                    true,
                    move |git, repo| {
                        if mode == Reset::Hard {
                            let _ = git.snapshot(repo, "Before hard reset (Source Control)");
                        }
                        git.reset(repo, &hash, mode)
                    },
                );
            }
            6 => {
                let Some(name) = input_dialog(
                    app,
                    "Create Branch",
                    &format!("Branch name (at {short}, switched to):"),
                    "",
                ) else {
                    return;
                };
                let name = name.trim().replace(' ', "-");
                if name.is_empty() {
                    return;
                }
                let hash = c.hash.clone();
                self.save_for(ide, app, SaveScope::Repo);
                self.op(
                    ide,
                    app,
                    &format!("switch -c {name}"),
                    true,
                    move |git, repo| git.create_branch_at(repo, &name, &hash),
                );
            }
            7 => self.create_tag(ide, app, Some(c.hash.clone())),
            8 => {
                let hash = c.hash.clone();
                self.save_for(ide, app, SaveScope::Repo);
                self.op(
                    ide,
                    app,
                    &format!("switch --detach {short}"),
                    true,
                    move |git, repo| git.checkout_detached(repo, &hash),
                );
            }
            _ => {
                let hash = c.hash.clone();
                if let Some(t) = ui_text(self.ui) {
                    app[t].set_text("...");
                }
                let h2 = hash.clone();
                self.spawn(ide, app, move |git, repo| {
                    let d = git
                        .run(repo, &["diff", "--stat", "--summary", &h2, "HEAD"])
                        .text();
                    Msg::Details {
                        hash: hash.clone(),
                        details: format!(
                            "Changes from {} to HEAD:\n\n{d}",
                            &hash[..hash.len().min(7)]
                        ),
                        files: Vec::new(),
                        diff: None,
                    }
                });
            }
        }
    }

    pub(super) fn show_output(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        if let (Some(t), Some(title)) = (ui.log_text, ui.log_title) {
            app[title].ctl.set_caption("Git output");
            let text = if self.output.is_empty() {
                "No git commands have run yet."
            } else {
                self.output.as_str()
            };
            app[t].set_text(text);
            let n = app[t].line_count();
            app[t].scroll_to_line(n.saturating_sub(1));
        }
        ide.show_page(app, LOG_PAGE);
    }
}
