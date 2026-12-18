//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- the pane -----------------------------------------------------------------

    /// A row of controls of the pane's top: a panel of `height` aligned to the top of `parent`.
    pub(super) fn strip(
        app: &mut App,
        me: ComponentId,
        parent: ComponentId,
        height: i32,
    ) -> Handle<Panel> {
        let p = app.create_control::<Panel>(Some(me), parent);
        let c = &mut app[p];
        c.ctl.set_align(Align::Top);
        c.ctl.set_height(height);
        c.bevel_outer = BevelKind::None;
        p
    }

    pub(super) fn side(
        app: &mut App,
        me: ComponentId,
        parent: ComponentId,
        width: i32,
        align: Align,
    ) -> Handle<Panel> {
        let p = app.create_control::<Panel>(Some(me), parent);
        let c = &mut app[p];
        c.ctl.set_align(align);
        c.ctl.set_width(width);
        c.bevel_outer = BevelKind::None;
        p
    }

    pub(super) fn link(
        app: &mut App,
        me: ComponentId,
        parent: ComponentId,
        caption: &str,
        width: i32,
        align: Align,
        hint: &str,
    ) -> Handle<Label> {
        let l = app.create_control::<Label>(Some(me), parent);
        let c = &mut app[l];
        c.ctl.set_align(align);
        if width > 0 {
            c.ctl.set_width(width);
        }
        c.ctl.set_caption(caption);
        c.ctl.set_cursor(ccl::types::Cursor::HandPoint);
        c.ctl.font_mut().color = ccl::styles::tokens::current().accent_text;
        c.ctl.set_hint(hint);
        c.ctl.set_show_hint(true);
        l
    }

    pub(super) fn build_page(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sheet) = ide.page(PAGE) else { return };
        let me = Self::me(ide);
        let compact =
            ccl::styles::tokens::current().density == ccl::styles::tokens::Density::Compact;
        let row = if compact { 24 } else { 28 };
        let memo_h = if compact { 40 } else { 52 };
        // The empty states (no project, no git, not a repository).
        let notice = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[notice];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let clone_btn = app.create_control::<Button>(Some(me), notice.id());
        {
            let b = &mut app[clone_btn];
            b.ctl.set_align(Align::Bottom);
            b.ctl.set_height(row + 4);
            b.ctl.set_caption("Clone Repository...");
            b.ctl.set_hint("Clone a repository from a URL into a new folder and open it (Git > Remote > Clone Repository)");
            b.ctl.set_show_hint(true);
        }
        app[clone_btn].ctl.on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(CLONE)))
            });
        });
        let notice_text = empty_state::empty_state(
            app,
            me,
            notice.id(),
            "git-branch",
            "",
            Some(("Initialize Repository", IdeCommand::Ext(ExtCommand(INIT)))),
        );
        self.clone_button = Some(clone_btn);

        let main = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[main];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let top = app.create_control::<Panel>(Some(me), main.id());
        {
            let p = &mut app[top];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(row * 3 + if compact { 40 } else { 52 });
            p.bevel_outer = BevelKind::None;
        }
        // Row 1: the branch, then Sync, Pull, Push, Fetch, Refresh.
        use crate::designer::ide::iconbar::{self, tool};
        let r1 = Self::strip(app, me, top.id(), row);
        app[r1].ctl.set_position(0, 0);
        let gbar = iconbar::icon_bar(
            app,
            me,
            r1.id(),
            "Git",
            vec![
                tool(
                    "sync",
                    "arrow-down-up",
                    "Sync Changes",
                    "",
                    "pull, then push (the pull only fast-forwards)",
                )
                .cmd(SYNC),
                tool(
                    "pull",
                    "arrow-down-to-line",
                    "Pull",
                    "",
                    "pull from the upstream branch (fast-forward only)",
                )
                .cmd(PULL),
                tool(
                    "push",
                    "arrow-up-from-line",
                    "Push",
                    "",
                    "push the branch to its upstream (a new branch is published)",
                )
                .cmd(PUSH),
                tool(
                    "fetch",
                    "cloud-download",
                    "Fetch",
                    "",
                    "fetch from every remote",
                )
                .cmd(FETCH),
                tool(
                    "refresh",
                    "refresh-cw",
                    "Refresh",
                    "",
                    "read the repository's status again",
                )
                .cmd(REFRESH),
            ],
        );
        let bar_panel = Self::side(app, me, r1.id(), gbar.width, Align::Right);
        app.set_parent(gbar.bar, Some(bar_panel.id()));
        if let Some(c) = app.control_mut(gbar.bar) {
            c.ctl_mut().set_align(Align::Client);
        }
        let branch = app.create_control::<Label>(Some(me), r1.id());
        {
            let l = &mut app[branch];
            l.ctl.set_align(Align::Client);
            l.ctl.set_hint(
                "The current branch: click to switch, create or check out (Git > Switch Branch)",
            );
            l.ctl.set_show_hint(true);
            l.ctl.set_cursor(ccl::types::Cursor::HandPoint);
            l.ctl.font_mut().style.include(FontStyle::Bold);
        }
        app[branch].ctl.on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.execute(app, IdeCommand::Ext(ExtCommand(SWITCH)))
            });
        });
        // The message box.
        let message = app.create_control::<Memo>(Some(me), top.id());
        {
            let m = &mut app[message];
            m.ctl.set_align(Align::Top);
            m.ctl.set_height(memo_h);
            m.ctl.set_position(0, row);
            m.ctl.set_hint("The commit message (Ctrl+Enter commits; Alt+Up and Alt+Down bring back earlier messages)");
            m.ctl.set_show_hint(true);
            m.text_hint = "Message (Ctrl+Enter to commit)".into();
        }
        app[message].ctl.on_key_down.set(move |app, sender, a| {
            let alt = a.shift.contains(ShiftKey::Alt);
            let key = a.key;
            // Ctrl+Enter arrives as Return with Ctrl, or (some backends) as a line feed.
            if (key == Some(VirtualKey::RETURN) && a.shift.contains(ShiftKey::Ctrl))
                || key == Some(VirtualKey(0x0A))
            {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        ide.execute(app, IdeCommand::Ext(ExtCommand(COMMIT)))
                    });
                });
            } else if alt && (key == Some(VirtualKey::UP) || key == Some(VirtualKey::DOWN)) {
                a.key = None;
                let up = key == Some(VirtualKey::UP);
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<ScmFeature, _>(app, me, |s, _ide, app| {
                        s.history_step(app, up)
                    });
                });
            }
        });
        app[message].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, _ide, app| {
                    s.show_counter(app)
                });
            });
        });
        // Row 3: Commit with its menu, the counter, Generate Message.
        let r3 = Self::strip(app, me, top.id(), row);
        app[r3].ctl.set_position(0, row + memo_h);
        let gen_bar = iconbar::icon_bar(
            app,
            me,
            r3.id(),
            "GitGen",
            vec![
                tool(
                    "generate",
                    "sparkles",
                    "Generate Message",
                    "",
                    "write the commit message with the AI assistant (AI > Generate Commit Message)",
                )
                .cmd("AI.GenerateCommitMessage"),
            ],
        );
        // A character canvas shows the caption beside the icon, wider than the pane has room for next to Commit.
        let gen_width = match gen_bar.button(app, "generate") {
            Some(b) if app.metrics().character_cell().is_some() => {
                if let Some(t) = app.get_mut::<ccl::comctrls::ToolButton>(b) {
                    t.set_caption("");
                }
                4 + app
                    .get::<ccl::comctrls::ToolBar>(gen_bar.bar)
                    .map_or(0, |t| t.width_for_buttons(app))
            }
            _ => gen_bar.width,
        };
        let gen_panel = Self::side(app, me, r3.id(), gen_width, Align::Right);
        app.set_parent(gen_bar.bar, Some(gen_panel.id()));
        if let Some(c) = app.control_mut(gen_bar.bar) {
            c.ctl_mut().set_align(Align::Client);
        }
        let commit = app.create_control::<Button>(Some(me), r3.id());
        {
            let b = &mut app[commit];
            b.ctl.set_align(Align::Left);
            b.ctl.set_width(72);
            b.ctl.set_caption("Commit");
            b.ctl.set_hint("Commit the staged changes (Ctrl+Enter); with nothing staged, everything is staged first");
            b.ctl.set_show_hint(true);
        }
        // The button itself is taken out while its click runs, and a commit updates its caption.
        app[commit].ctl.on_click.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.execute(app, IdeCommand::Ext(ExtCommand(COMMIT)))
                });
            });
        });
        let commit_more = app.create_control::<Button>(Some(me), r3.id());
        {
            let b = &mut app[commit_more];
            b.ctl.set_align(Align::Left);
            b.ctl.set_width(22);
            b.ctl.set_caption("\u{25be}");
            b.ctl
                .set_hint("More ways to commit: Commit & Push, Amend, Sign Off, Undo Last Commit");
            b.ctl.set_show_hint(true);
        }
        let commit_menu = app.create::<PopupMenu>(Some(me)).id();
        let mut amend_item = None;
        let mut signoff_item = None;
        for (caption, cmd) in [
            ("Commit and &Push", COMMIT_PUSH),
            ("-", ""),
            ("&Amend Last Commit", AMEND),
            ("&Sign Off", SIGNOFF),
            ("-", ""),
            ("&Undo Last Commit", UNDO_COMMIT),
        ] {
            let item = app.create_menu_item(Some(me), commit_menu, caption);
            if cmd.is_empty() {
                continue;
            }
            if cmd == AMEND {
                amend_item = Some(item);
            }
            if cmd == SIGNOFF {
                signoff_item = Some(item);
            }
            app[item].on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
                });
            });
        }
        app[commit_more].ctl.on_click.set(move |app, sender, _| {
            let id = sender.base().id();
            let h = app.control(id).map_or(24, |c| c.ctl().height());
            let pos = app.client_to_screen(id, Point::new(0, h));
            features::with_feature::<ScmFeature, _>(app, me, |s, _ide, app| {
                s.refresh_commit_menu(app)
            });
            if let Some(m) = features::with_feature::<ScmFeature, _>(app, me, |s, _, _| {
                s.ui.map(|u| u.commit_menu)
            })
            .flatten()
            {
                app.popup_at_screen(m, pos);
            }
        });
        let counter = app.create_control::<Label>(Some(me), r3.id());
        {
            let l = &mut app[counter];
            l.ctl.set_align(Align::Client);
            l.set_alignment(Alignment::RightJustify);
            l.ctl.font_mut().color = ccl::styles::tokens::current().text_muted;
            l.ctl
                .set_hint("The first line of the message: its length (72 is the usual limit)");
            l.ctl.set_show_hint(true);
        }
        // Row 4: the filter and the list / tree toggle.
        let r4 = Self::strip(app, me, top.id(), row - 2);
        app[r4].ctl.set_position(0, row * 2 + memo_h);
        let vbar = iconbar::icon_bar(
            app,
            me,
            r4.id(),
            "GitView",
            vec![
                tool(
                    "view",
                    "list-tree",
                    "View as Tree",
                    "",
                    "show the changes by folder instead of as a list",
                )
                .cmd(TREE_VIEW),
            ],
        );
        let view_panel = Self::side(app, me, r4.id(), vbar.width, Align::Right);
        app.set_parent(vbar.bar, Some(view_panel.id()));
        if let Some(c) = app.control_mut(vbar.bar) {
            c.ctl_mut().set_align(Align::Client);
        }
        let filter = crate::designer::filterbox::filter_box(
            app,
            me,
            r4.id(),
            "Filter changes (name or folder)",
        );
        {
            let e = &mut app[filter];
            e.ctl.set_align(Align::Client);
            e.ctl
                .set_hint("Show only the changed files whose path contains this text");
            e.ctl.set_show_hint(true);
        }
        app[filter].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.filter_changed(ide, app)
                });
            });
        });

        // The status line at the bottom, its details above it.
        let line_panel = app.create_control::<Panel>(Some(me), main.id());
        {
            let p = &mut app[line_panel];
            p.ctl.set_align(Align::Bottom);
            p.ctl.set_height(row - 2);
            p.ctl.set_position(0, 10_000);
            p.bevel_outer = BevelKind::None;
        }
        let line_details = Self::link(
            app,
            me,
            line_panel.id(),
            "Details",
            52,
            Align::Right,
            "Show git's own words, and what to do",
        );
        let line_fix = Self::link(app, me, line_panel.id(), "", 110, Align::Right, "");
        let line_text = app.create_control::<Label>(Some(me), line_panel.id());
        {
            let l = &mut app[line_text];
            l.ctl.set_align(Align::Client);
            l.ctl.font_mut().color = ccl::styles::tokens::current().text_muted;
        }
        app[line_fix].ctl.set_visible(false);
        app[line_details].ctl.set_visible(false);
        app[line_details].ctl.on_click.set(move |app, _, _| {
            features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                s.toggle_details(ide, app)
            });
        });
        app[line_fix].ctl.on_click.set(move |app, _, _| {
            features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                s.line_fix_clicked(ide, app)
            });
        });
        let details_memo = app.create_control::<Memo>(Some(me), main.id());
        {
            let m = &mut app[details_memo];
            m.ctl.set_align(Align::Bottom);
            m.ctl.set_height(96);
            m.ctl.set_position(0, 9_000);
            m.set_read_only(true);
            m.ctl.set_visible(false);
        }

        // The changes.
        let body = app.create_control::<Panel>(Some(me), main.id());
        {
            let p = &mut app[body];
            p.ctl.set_align(Align::Client);
            p.bevel_outer = BevelKind::None;
        }
        let tree = app.create_control::<TreeView>(Some(me), body.id());
        {
            let t = &mut app[tree];
            t.ctl.set_align(Align::Client);
            t.set_multi_select(true);
            // The whole row is selected (and hot): the rows are painted by hand and the actions sit at the right.
            t.set_row_select(true);
            // Names are not edited (a slow second click and F2 would start it).
            t.set_read_only(true);
            t.ctl.set_hint("");
        }
        let clean = empty_state::empty_state(
            app,
            me,
            body.id(),
            "git-commit-horizontal",
            "No changes: the working tree matches the last commit.",
            None,
        );
        app[clean].ctl.set_visible(false);
        let actions = self.actions.clone();
        let hit_actions = self.actions.clone();
        let rows = self.rows.clone();
        app[tree]
            .on_custom_draw_item
            .set(move |_app, sender, c, a| {
                let Some(t) = sender.downcast_ref::<TreeView>() else {
                    return;
                };
                draw_row(t, c, a, t.ctl.focused(), &rows, &actions);
            });
        app[tree]
            .ctl
            .on_mouse_down
            .set(move |app, sender, a: &mut MouseArgs| {
                if a.button != MouseButton::Left {
                    return;
                }
                let (x, y) = (a.x, a.y);
                let sid = sender.base().id();
                // The tree is the sender (taken out of the app while it handles its mouse): hit-test it directly.
                let Some(t) = sender.downcast_ref::<TreeView>() else {
                    return;
                };
                let hit = t.get_node_at(app, x, y).and_then(|node| {
                    hit_actions
                        .borrow()
                        .iter()
                        .find(|(n, r, _)| {
                            *n == node && x >= r.left && x < r.right && y >= r.top && y < r.bottom
                        })
                        .map(|(n, _, a)| (*n, *a))
                });
                if let Some((node, act)) = hit {
                    app.defer_until_back(sid, move |app| {
                        features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                            s.row_action(ide, app, node, act)
                        });
                    });
                }
            });
        app[tree].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                    s.open_selected_diff(ide, app)
                });
            });
        });
        app[tree].ctl.on_key_down.set(move |app, sender, a| {
            let k = a.key;
            if k == Some(VirtualKey::RETURN)
                || k == Some(VirtualKey::SPACE)
                || k == Some(VirtualKey::DELETE)
            {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| match k {
                        Some(VirtualKey::RETURN) => s.open_selected_diff(ide, app),
                        Some(VirtualKey::SPACE) => s.toggle_selected_stage(ide, app),
                        _ => s.discard_selected(ide, app, true),
                    });
                });
            }
        });
        // The tree's context menu.
        let popup = app.create::<PopupMenu>(Some(me)).id();
        for (caption, what) in [
            ("Open &Diff\tEnter", 0u8),
            ("&Open File", 1),
            ("-", 99),
            ("&Stage\tSpace", 2),
            ("&Unstage", 3),
            ("Dis&card Changes...\tDel", 4),
            ("-", 99),
            ("File &History", 5),
            ("Compare with &Branch...", 8),
            ("Open File at &Revision...", 9),
            ("Add to .&gitignore", 10),
            ("Copy &Path", 11),
            ("-", 99),
            ("Stage &All", 6),
            ("U&nstage All", 7),
            ("Discard A&ll Changes...", 12),
        ] {
            let item = app.create_menu_item(Some(me), popup, caption);
            if what != 99 {
                app[item].on_click.set(move |app, _, _| {
                    features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                        s.tree_action(ide, app, what)
                    });
                });
            }
        }
        app[tree].ctl.popup_menu = Some(popup);

        let (log_list, log_text, log_title, log_filter, log_files, log_menu) =
            self.build_log_page(ide, app);
        self.bar = Some(gbar);
        self.view_bar = Some(vbar);
        self.top = Some(top);
        self.filter_row = Some(r4);
        self.details_memo = Some(details_memo);
        self.ui = Some(Ui {
            branch,
            message,
            counter,
            commit,
            commit_more,
            commit_menu,
            amend_item: amend_item.expect("amend item"),
            signoff_item: signoff_item.expect("sign-off item"),
            filter,
            tree,
            clean,
            notice,
            notice_text,
            main,
            line_text,
            line_fix,
            line_details,
            line_panel,
            log_list,
            log_text,
            log_title,
            log_filter,
            log_files,
            log_menu,
        });
        self.layout = Some([r1.id(), message.id(), r3.id(), r4.id(), line_panel.id()]);
        ccl::styles::tokens::on_tokens_changed(move |app, _| {
            features::with_feature::<ScmFeature, _>(app, me, |s, _ide, app| s.refit(app));
        });
        self.tree_mode = ide.feature_setting(SET_TREE) == Some("true");
        self.show_state(ide, app);
        self.show_counter(app);
        self.fit_top(app);
    }

    /// The strips follow the density (Compact or Comfortable), also when it changes while the IDE runs.
    pub(super) fn refit(&mut self, app: &mut App) {
        let Some(ids) = self.layout else { return };
        let compact =
            ccl::styles::tokens::current().density == ccl::styles::tokens::Density::Compact;
        let row = if compact { 24 } else { 28 };
        let memo_h = if compact { 40 } else { 52 };
        let spec = [
            (0, row),
            (row, memo_h),
            (row + memo_h, row),
            (row * 2 + memo_h, row - 2),
            (10_000, row - 2),
        ];
        for (id, (y, h)) in ids.iter().zip(spec) {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_height(h);
                c.ctl_mut().set_position(0, y);
            }
        }
        self.fit_top(app);
    }

    /// The pane's top: the filter shows only when there are enough files to need it.
    pub(super) fn fit_top(&mut self, app: &mut App) {
        let (Some(top), Some(row)) = (self.top, self.filter_row) else {
            return;
        };
        let compact =
            ccl::styles::tokens::current().density == ccl::styles::tokens::Density::Compact;
        let h = if compact { 24 } else { 28 };
        let show_filter = self.status.files.len() >= FILTER_FROM || !self.filter.is_empty();
        app[row].ctl.set_visible(show_filter);
        app[top].ctl.set_height(
            h * 2 + if compact { 40 } else { 52 } + if show_filter { h - 2 } else { 0 },
        );
    }

    /// The branch for the pane and the status bar: `main* ↑2 ↓1` (`*`: changes are waiting).
    pub fn branch_label(&self) -> String {
        let mut s = self.status.branch_text();
        if !self.status.files.is_empty() {
            // The marker goes after the name, before the counts.
            let name_len = s
                .find(" \u{2191}")
                .or_else(|| s.find(" \u{2193}"))
                .unwrap_or(s.len());
            s.insert(name_len, '*');
        }
        s
    }

    /// Shows the pane's part for the state: no project, no git, not a
    /// repository, or the changes.
    pub(super) fn show_state(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let (text, init) = if self.project.is_none() {
            (
                Some(
                    "Open a project or folder (File > Open Project) to see its changes here."
                        .to_string(),
                ),
                false,
            )
        } else if self.restricted {
            (
                Some(
                    "Source control is off in Restricted Mode: git runs programs that a repository's own configuration names.\n\nTrust the folder (File > Workspace Trust...) to see changes, commit and push."
                        .to_string(),
                ),
                false,
            )
        } else if self.git.is_none() {
            (Some("Git was not found. Install it from https://git-scm.com (or put git on PATH), then reopen the project.".to_string()), false)
        } else if self.repo.is_none() && self.finding_repo {
            (Some("Looking for the Git repository...".to_string()), false)
        } else if self.repo.is_none() && self.repo_error.is_some() {
            // Git refused (dubious ownership, a broken git): not "no repository", and no Initialize.
            let e = self.repo_error.clone().unwrap_or_default();
            let ex = errors::explain("rev-parse", &e);
            (Some(format!("{}\n\n{}", ex.summary, ex.hint)), false)
        } else if let Some(t) = self
            .op
            .as_ref()
            .filter(|t| self.repo.is_none() && t.0.starts_with("clone"))
        {
            let dest = t.0.trim_start_matches("clone").trim().to_string();
            (
                Some(format!(
                    "Cloning into {dest}...  (Git > Remote > Cancel Git Operation stops it)"
                )),
                false,
            )
        } else if self.repo.is_none() {
            (
                Some(format!(
                    "{} is not in a Git repository.\n\nInitialize one to track changes, commit and push, or clone an existing one.",
                    self.project
                        .as_deref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                )),
                true,
            )
        } else {
            (None, false)
        };
        // The Git menu follows: only Initialize Repository works with no repository (and only for a
        // project), and everything else waits for one instead of failing after the click.
        let in_repo = self.repo.is_some();
        for id in NEEDS_REPO.iter().copied() {
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(id)), in_repo);
        }
        ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(INIT)), init);
        ide.set_command_enabled(
            app,
            IdeCommand::Ext(ExtCommand(CLONE)),
            self.git.is_some() && !self.restricted,
        );
        if let Some(b) = self.clone_button {
            app[b].ctl.set_visible(init);
        }
        match text {
            Some(t) => {
                empty_state::set_empty_state(
                    app,
                    ui.notice_text,
                    &t,
                    init.then_some("Initialize Repository"),
                );
                app[ui.notice].ctl.set_visible(true);
                app[ui.main].ctl.set_visible(false);
                ide.set_status_item(app, STATUS, "");
            }
            None => {
                app[ui.notice].ctl.set_visible(false);
                app[ui.main].ctl.set_visible(true);
            }
        }
    }

    /// Whether `path` passes the filter.
    pub(super) fn passes(&self, path: &str) -> bool {
        self.filter.is_empty() || path.to_lowercase().contains(&self.filter.to_lowercase())
    }

    /// The status has changed: the tree, the branch, the badge, the bars.
    pub(super) fn show_status(&mut self, ide: &mut Ide, app: &mut App) {
        self.decorate_tree(ide, app);
        let Some(ui) = self.ui else { return };
        let st = &self.status;
        let branch = self.branch_label();
        app[ui.branch].ctl.set_caption(format!("\u{2387} {branch}"));
        let tip = match (&st.upstream, st.ahead, st.behind) {
            (Some(u), 0, 0) => format!(
                "{}: up to date with {u}. Click to switch branches.",
                st.branch.as_deref().unwrap_or("HEAD")
            ),
            (Some(u), a, b) => format!(
                "{}: {a} to push, {b} to pull ({u}). Click to switch branches.",
                st.branch.as_deref().unwrap_or("HEAD")
            ),
            (None, ..) => format!(
                "{}: not published yet (no upstream). Click to switch branches.",
                st.branch.as_deref().unwrap_or("HEAD")
            ),
        };
        app[ui.branch].ctl.set_hint(tip.clone());
        ide.set_status_item(app, STATUS, format!("\u{2387} {branch}"));
        if let Some(bar) = &self.bar {
            let sync_tip = match (&st.upstream, st.ahead, st.behind) {
                (None, ..) => "publish this branch to origin and track it".to_string(),
                (_, a, b) => {
                    format!("pull {b} then push {a} commit(s) (the pull only fast-forwards)")
                }
            };
            bar.retarget(
                app,
                "sync",
                "arrow-down-up",
                &format!("Sync Changes ({}\u{2193} {}\u{2191})", st.behind, st.ahead),
                "",
                &sync_tip,
            );
            bar.set_enabled(app, "pull", st.upstream.is_some() && !self.in_conflict());
            bar.set_enabled(app, "push", st.branch.is_some());
        }
        let n = st.files.len();
        ide.set_page_badge(app, PAGE, (n > 0).then_some(n));
        // The tree, keeping what was selected and collapsed.
        let sel: Vec<NodeRef> = {
            let t = &app[ui.tree];
            t.selections()
                .iter()
                .filter_map(|id| t.items().get(*id))
                .filter_map(|n| self.nodes.get((n.data as usize).wrapping_sub(1)).cloned())
                .collect()
        };
        if !self.nodes.is_empty() {
            let t = &app[ui.tree];
            let collapsed: HashSet<Group> = t
                .items()
                .roots()
                .iter()
                .filter_map(|id| t.items().get(*id))
                .filter(|n| !n.expanded)
                .filter_map(
                    |n| match self.nodes.get((n.data as usize).wrapping_sub(1)) {
                        Some(NodeRef::Group(g)) => Some(*g),
                        _ => None,
                    },
                )
                .collect();
            let present: HashSet<Group> = t
                .items()
                .roots()
                .iter()
                .filter_map(|id| t.items().get(*id))
                .filter_map(
                    |n| match self.nodes.get((n.data as usize).wrapping_sub(1)) {
                        Some(NodeRef::Group(g)) => Some(*g),
                        _ => None,
                    },
                )
                .collect();
            self.folded.retain(|g| !present.contains(g));
            self.folded.extend(collapsed);
        }
        self.nodes.clear();
        let mut rows: Vec<RowInfo> = Vec::new();
        let groups: Vec<(Group, Vec<FileStatus>, usize)> = [
            Group::Conflicts,
            Group::Staged,
            Group::Changes,
            Group::Untracked,
        ]
        .into_iter()
        .map(|g| {
            let all = self.group_files(g);
            let total = all.len();
            (
                g,
                all.into_iter().filter(|f| self.passes(&f.path)).collect(),
                total,
            )
        })
        .collect();
        let mut reselect = Vec::new();
        {
            let t = &mut app[ui.tree];
            t.begin_update();
            t.items_mut().clear();
        }
        for (g, files, total) in groups {
            if files.is_empty() {
                continue;
            }
            let count = if files.len() == total {
                total.to_string()
            } else {
                format!("{} of {total}", files.len())
            };
            let gid = app[ui.tree]
                .items_mut()
                .add(None, format!("{}, {count}", g.caption()));
            self.nodes.push(NodeRef::Group(g));
            rows.push(RowInfo {
                kind: RowKind::Group,
                group: g,
                letter: ' ',
                name: g.caption().to_string(),
                dir: String::new(),
                orig: None,
                count,
                file_kind: None,
            });
            let data = self.nodes.len() as u64;
            if let Some(n) = app[ui.tree].items_mut().get_mut(gid) {
                n.data = data;
                n.bold = true;
            }
            if sel.contains(&NodeRef::Group(g)) {
                reselect.push(gid);
            }
            let mut dirs: HashMap<String, usize> = HashMap::new();
            for f in files {
                let letter = match g {
                    Group::Staged => f.index,
                    Group::Changes => f.worktree,
                    Group::Untracked => 'U',
                    Group::Conflicts => '!',
                };
                let (dir, name) = match f.path.rsplit_once('/') {
                    Some((d, n)) => (d.to_string(), n.to_string()),
                    None => (String::new(), f.path.clone()),
                };
                // By folder: the file goes under its folder's node (made on the way).
                let mut parent = gid;
                let mut shown_dir = dir.clone();
                if self.tree_mode && !dir.is_empty() {
                    let mut acc = String::new();
                    for part in dir.split('/') {
                        if !acc.is_empty() {
                            acc.push('/');
                        }
                        acc.push_str(part);
                        let key = format!("{}:{acc}", g.code());
                        parent = match dirs.get(&key) {
                            Some(id) => *id,
                            None => {
                                let id =
                                    app[ui.tree].items_mut().add(Some(parent), part.to_string());
                                self.nodes.push(NodeRef::Dir(g, acc.clone()));
                                rows.push(RowInfo {
                                    kind: RowKind::Dir,
                                    group: g,
                                    letter: ' ',
                                    name: part.to_string(),
                                    dir: String::new(),
                                    orig: None,
                                    count: String::new(),
                                    file_kind: Some(ccl::filekind::folder_kind(part, false)),
                                });
                                let data = self.nodes.len() as u64;
                                if let Some(n) = app[ui.tree].items_mut().get_mut(id) {
                                    n.data = data;
                                    n.expanded = true;
                                }
                                if sel.contains(&NodeRef::Dir(g, acc.clone())) {
                                    reselect.push(id);
                                }
                                dirs.insert(key, id);
                                id
                            }
                        };
                    }
                    shown_dir.clear();
                }
                let words = letter_word(letter);
                let text = if shown_dir.is_empty() {
                    format!("{name}, {words}")
                } else {
                    format!("{name}, {shown_dir}, {words}")
                };
                let id = app[ui.tree].items_mut().add(Some(parent), text);
                let r = NodeRef::File(g, f.path.clone());
                if sel.contains(&r) {
                    reselect.push(id);
                }
                self.nodes.push(r);
                rows.push(RowInfo {
                    kind: RowKind::File,
                    group: g,
                    letter,
                    file_kind: Some(ccl::filekind::file_kind(&name)),
                    name,
                    dir: shown_dir,
                    orig: f.orig.clone(),
                    count: String::new(),
                });
                let data = self.nodes.len() as u64;
                if let Some(n) = app[ui.tree].items_mut().get_mut(id) {
                    n.data = data;
                }
            }
            let expanded = !self.folded.contains(&g);
            if let Some(n) = app[ui.tree].items_mut().get_mut(gid) {
                n.expanded = expanded;
            }
        }
        *self.rows.borrow_mut() = rows;
        {
            let t = &mut app[ui.tree];
            t.end_update();
            if !reselect.is_empty() {
                t.select_nodes(&reselect);
            }
        }
        // Nothing to list: say so (no files, or none passes the filter).
        let empty = self.nodes.is_empty();
        app[ui.tree].ctl.set_visible(!empty);
        app[ui.clean].ctl.set_visible(empty);
        let msg = if self.status.files.is_empty() {
            "No changes: the working tree matches the last commit.".to_string()
        } else {
            format!("No changed file matches \"{}\".", self.filter)
        };
        empty_state::set_empty_state(app, ui.clean, &msg, None);
        self.fit_top(app);
        self.merge_banner(app);
        self.show_state(ide, app);
        self.update_all_bars(ide, app);
    }

    /// A merge is waiting: the status line says what is left, and the box starts with the merge's message.
    pub(super) fn merge_banner(&mut self, app: &mut App) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let _ = &repo;
        let state = self.in_progress();
        let merging = state != InProgress::None;
        let conflicts = self.status.conflicts().len();
        if merging {
            let word = match state {
                InProgress::CherryPick => "Cherry-picking",
                InProgress::Revert => "Reverting",
                InProgress::Rebase => "Rebasing",
                _ => "Merging",
            };
            let text = if conflicts > 0 {
                format!("{word}: {conflicts} conflict(s) left to resolve.")
            } else {
                format!("{word}: every conflict is resolved: commit to finish.")
            };
            if !self.line.error && (self.line.text.is_empty() || is_banner(&self.line.text)) {
                self.set_line(
                    app,
                    StatusLine {
                        text,
                        ..Default::default()
                    },
                );
            }
            if conflicts == 0
                && let Some(ui) = self.ui
                && app[ui.message].text().trim().is_empty()
                && let Some(gd) = self.git_dir.clone()
                && let Ok(m) = std::fs::read_to_string(gd.join("MERGE_MSG"))
            {
                let m: String = m
                    .lines()
                    .filter(|l| !l.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join("\n");
                app[ui.message].set_text(m.trim());
            }
        } else if is_banner(&self.line.text) {
            self.set_line(app, StatusLine::default());
        }
    }

    /// What is in progress in the repository: read from its own git folder, which is not `.git`
    /// in a linked worktree or a submodule (FEATA-12).
    pub(super) fn in_progress(&self) -> InProgress {
        let Some(gd) = &self.git_dir else {
            return InProgress::None;
        };
        if gd.join("rebase-merge").exists() || gd.join("rebase-apply").exists() {
            InProgress::Rebase
        } else if gd.join("MERGE_HEAD").exists() {
            InProgress::Merge
        } else if gd.join("CHERRY_PICK_HEAD").exists() {
            InProgress::CherryPick
        } else if gd.join("REVERT_HEAD").exists() {
            InProgress::Revert
        } else {
            InProgress::None
        }
    }

    /// A merge or rebase has conflicts to resolve.
    pub(super) fn in_conflict(&self) -> bool {
        !self.status.conflicts().is_empty()
    }

    pub(super) fn filter_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let f = app[ui.filter].text().to_string();
        if f != self.filter {
            self.filter = f;
            self.show_status(ide, app);
        }
    }

    pub(super) fn toggle_tree_view(&mut self, ide: &mut Ide, app: &mut App) {
        self.tree_mode = !self.tree_mode;
        ide.set_feature_setting(app, SET_TREE, if self.tree_mode { "true" } else { "" });
        self.toggle_view_icon(app);
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TREE_VIEW)), self.tree_mode);
        self.show_status(ide, app);
    }

    pub(super) fn toggle_details(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(m) = self.details_memo else { return };
        let show = !app[m].ctl.visible();
        if show {
            let mut text = self.line.text.clone();
            if !self.line.hint.is_empty() {
                text.push_str(&format!("\n\n{}", self.line.hint));
            }
            if !self.line.details.is_empty() {
                text.push_str(&format!("\n\ngit said:\n{}", self.line.details));
            }
            app[m].set_text(&text);
        }
        app[m].ctl.set_visible(show);
    }

    /// The status line's fix button (or Cancel while a network command runs).
    pub(super) fn line_fix_clicked(&mut self, ide: &mut Ide, app: &mut App) {
        if self.op.as_ref().is_some_and(|(w, _)| is_network(w)) {
            if git::cancel_network() {
                ide.set_status(app, "Canceling the git operation...");
            }
            return;
        }
        let Some(fix) = self.line.fix else { return };
        match fix {
            Fix::PublishBranch => self.network(ide, app, "publish"),
            Fix::Pull => self.network(ide, app, "pull"),
            Fix::Stash => self.stash(ide, app),
            Fix::Conflicts => self.reveal_group(app, Group::Conflicts),
            Fix::Credentials => {
                app.message_dlg(
                    "Git Needs Credentials",
                    "Git asked for a user name or password, and the IDE cannot type them for it.\n\nSet up a credential helper once:\n  git config --global credential.helper manager   (Windows, macOS)\n  git config --global credential.helper store     (Linux, plain file)\nthen run one git push or git pull in a terminal and sign in. Or use an SSH key (ssh-add) and an ssh remote.",
                    MsgDlgType::Information,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
            }
            Fix::Output | Fix::None => self.show_output(ide, app),
        }
    }

    /// Selects a group's header (and expands it).
    pub(super) fn reveal_group(&mut self, app: &mut App, g: Group) {
        let Some(ui) = self.ui else { return };
        app.set_focus(ui.tree.id());
        let id = {
            let t = &app[ui.tree];
            t.items().roots().iter().copied().find(|id| t.items().get(*id).is_some_and(|n| matches!(self.nodes.get((n.data as usize).wrapping_sub(1)), Some(NodeRef::Group(x)) if *x == g)))
        };
        if let Some(id) = id {
            if let Some(n) = app[ui.tree].items_mut().get_mut(id) {
                n.expanded = true;
            }
            app.with_taken_as::<TreeView, _>(ui.tree.id(), |app, t| t.select(app, Some(id)));
        }
    }

    // ---- the message box ----------------------------------------------------------------

    /// The first line's length, and the Commit button for Amend.
    pub(super) fn show_counter(&mut self, app: &mut App) {
        let Some(ui) = self.ui else { return };
        let msg = app[ui.message].text().to_string();
        let first = msg.lines().next().unwrap_or("").chars().count();
        let tone = ccl::styles::tokens::current();
        {
            let l = &mut app[ui.counter];
            l.ctl.set_caption(if msg.is_empty() {
                "Ctrl+Enter to commit".to_string()
            } else {
                format!("{first}/{FIRST_LINE}")
            });
            l.ctl.font_mut().color = if first > FIRST_LINE {
                ccl::styles::adapt(TREE_CONFLICT)
            } else {
                tone.text_muted
            };
        }
        let caption = if self.amend { "Amend" } else { "Commit" };
        if app[ui.commit].ctl.caption() != caption {
            app[ui.commit].ctl.set_caption(caption);
        }
        let hint = format!(
            "{} the {}{} (Ctrl+Enter){}",
            if self.amend {
                "Replace the last commit with"
            } else {
                "Commit"
            },
            if self.amend {
                "staged changes and this message"
            } else {
                "staged changes"
            },
            if self.signoff { ", signed off" } else { "" },
            if self.amend {
                ""
            } else {
                "; with nothing staged, everything is staged first"
            }
        );
        app[ui.commit].ctl.set_hint(hint);
    }

    pub(super) fn refresh_commit_menu(&mut self, app: &mut App) {
        let Some(ui) = self.ui else { return };
        app[ui.amend_item].set_checked(self.amend);
        app[ui.signoff_item].set_checked(self.signoff);
    }

    /// Alt+Up / Alt+Down: earlier messages.
    pub(super) fn history_step(&mut self, app: &mut App, older: bool) {
        let Some(ui) = self.ui else { return };
        if self.msg_history.is_empty() {
            return;
        }
        let n = self.msg_history.len();
        let next = match (self.hist_pos, older) {
            (None, true) => {
                self.draft = app[ui.message].text().to_string();
                Some(n - 1)
            }
            (None, false) => return,
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < n => Some(i + 1),
            (Some(_), false) => None,
        };
        self.hist_pos = next;
        let text = match next {
            Some(i) => self.msg_history[i].clone(),
            None => std::mem::take(&mut self.draft),
        };
        app[ui.message].set_text(&text);
        self.show_counter(app);
    }

    pub(super) fn toggle_amend(&mut self, ide: &mut Ide, app: &mut App) {
        self.amend = !self.amend;
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(AMEND)), self.amend);
        self.amend_changed(ide, app);
    }

    pub(super) fn amend_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let (Some(ui), Some(git), Some(repo)) = (self.ui, self.git.clone(), self.repo.clone())
        else {
            return;
        };
        if self.amend && app[ui.message].text().trim().is_empty() {
            if let Some(m) = git.last_message(&repo) {
                app[ui.message].set_text(&m);
            }
            ide.set_status(
                app,
                "Amend: Commit replaces the last commit with the staged changes and this message.",
            );
        }
        self.show_counter(app);
    }

    pub(super) fn toggle_signoff(&mut self, ide: &mut Ide, app: &mut App) {
        self.signoff = !self.signoff;
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(SIGNOFF)), self.signoff);
        ide.set_status(
            app,
            if self.signoff {
                "Sign Off: commits get a Signed-off-by line."
            } else {
                "Sign Off is off."
            },
        );
        self.show_counter(app);
    }

    /// The view button shows what a click switches to.
    pub(super) fn toggle_view_icon(&mut self, app: &mut App) {
        if let Some(bar) = &self.view_bar {
            if self.tree_mode {
                bar.retarget(
                    app,
                    "view",
                    "list",
                    "View as List",
                    "",
                    "show the changes as a flat list with the folder after each name",
                );
            } else {
                bar.retarget(
                    app,
                    "view",
                    "list-tree",
                    "View as Tree",
                    "",
                    "show the changes by folder instead of as a list",
                );
            }
        }
    }
    /// Reads the status again (on a worker).
    pub fn refresh(&mut self, ide: &mut Ide, app: &mut App) {
        self.last_status = Some(Instant::now());
        // A project in a subfolder of a bigger repository (a home folder
        // under git, a monorepo) lists only its own files.
        let only = self.project.clone().filter(|p| {
            self.repo
                .as_ref()
                .is_some_and(|r| !crate::lang::diagnostics::same_file(p, r))
        });
        self.spawn(ide, app, move |git, repo| {
            let t = Instant::now();
            let st = git.status_in(repo, only.as_deref());
            Msg::Status(st, t.elapsed().as_millis())
        });
    }

    /// The project changed: find git and the repository.
    pub(super) fn project_changed(&mut self, ide: &mut Ide, app: &mut App) {
        self.generation += 1;
        self.busy = 0;
        self.project = ide.project_root.clone();
        self.repo = None;
        self.git_dir = None;
        self.repo_error = None;
        self.status = Status::default();
        self.file_index.clear();
        self.op = None;
        self.line = StatusLine::default();
        self.conflict_files.clear();
        self.conflict_version.clear();
        self.blame_lines.clear();
        self.log_commits.clear();
        self.log_selected = None;
        self.stashes.clear();
        self.status_shown = false;
        self.head_text.clear();
        self.head_pending.clear();
        self.bars_version.clear();
        ide.clear_decoration_layer(app, LAYER);
        ide.clear_decoration_layer(app, BLAME_LAYER);
        // Nothing is run in a folder that is not trusted: not even `git rev-parse` (FEATA-01).
        self.restricted = self
            .project
            .as_deref()
            .is_some_and(|p| !ide.path_trusted(p));
        let git = if self.project.is_some() && !self.restricted {
            self.git()
        } else {
            None
        };
        // `git rev-parse` on a worker: opening a project does not wait for
        // it ([`Msg::Repo`] goes on).
        self.finding_repo = false;
        if let (Some(git), Some(p)) = (git, self.project.clone()) {
            self.finding_repo = true;
            self.spawn_in(ide, app, git, p, |git, dir| {
                Msg::Repo(git.repo_root_checked(dir).map(|r| {
                    r.map(|root| {
                        let gd = git.git_dir(&root);
                        (root, gd)
                    })
                }))
            });
        }
        self.show_state(ide, app);
        if !self.finding_repo {
            self.nodes.clear();
            if let Some(ui) = self.ui {
                app[ui.tree].items_mut().clear();
            }
            ide.set_page_badge(app, PAGE, None);
        }
    }
}

/// Whether `text` is the status line's banner for a merge, rebase, cherry-pick or revert.
fn is_banner(text: &str) -> bool {
    ["Merging:", "Rebasing:", "Cherry-picking:", "Reverting:"]
        .iter()
        .any(|p| text.starts_with(p))
}
