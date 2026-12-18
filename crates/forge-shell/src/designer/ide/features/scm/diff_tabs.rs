//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- hunks of a diff tab: stage, unstage, revert -----------------------------------

    /// A click on a hunk's Stage / Revert / Unstage in a diff tab.
    pub(super) fn hunk_clicked(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        right: ComponentId,
        tag: u64,
    ) {
        let Some(t) = self.diffs.iter().find(|d| d.right.id() == right) else {
            return;
        };
        let Some((rel, staged)) = t.source.clone() else {
            return;
        };
        let n = (tag >> 3) as usize;
        let Some(h) = n.checked_sub(1).and_then(|i| t.hunks.get(i)).cloned() else {
            return;
        };
        let action = tag & 7;
        if action == HUNK_REVERT {
            let r = app.message_dlg("Revert Hunk", "Throw away this change in the working tree? A copy of the file's changes is kept as a stash.", MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]));
            if r != ModalResult::Yes {
                return;
            }
        }
        // Saving first: what is read from the tab and from the disk is then the same file (FEATA-04).
        self.save_for(ide, app, SaveScope::Paths(vec![rel.clone()]));
        let Some(t) = self.diffs.iter().find(|d| d.right.id() == right) else {
            return;
        };
        let (old, new, title, path, orig) = (
            t.old.clone(),
            t.new.clone(),
            t.title.clone(),
            t.path.clone(),
            t.orig.clone(),
        );
        let (new_for_patch, normalize) = patch_sides(&old, &new, staged);
        let patch = patch::zero_context_patch(
            &rel,
            &patch::raw_lines(&old),
            &patch::raw_lines(&new_for_patch),
            &h,
            normalize,
        );
        let what = match action {
            HUNK_STAGE => "apply --cached",
            HUNK_UNSTAGE => "apply --cached --reverse",
            _ => "apply --reverse",
        };
        self.op = Some((what.to_string(), Instant::now()));
        self.spawn(ide, app, move |git, repo| {
            // The patch has no context to anchor it: only apply it to the texts it was made from.
            let (fresh_old, fresh_new, unreadable) =
                diff_sides_checked(git, repo, &rel, orig.as_deref(), staged);
            if unreadable.is_some() || !same_lines(&fresh_old, &old) || !same_lines(&fresh_new, &new)
            {
                return Msg::Diff {
                    path,
                    title,
                    old: fresh_old,
                    new: fresh_new,
                    source: unreadable.is_none().then_some((rel, staged)),
                    orig,
                    unreadable,
                    note: Some("The file changed since this diff was opened; the diff was reloaded. Choose the change again.".to_string()),
                };
            }
            if action == HUNK_REVERT {
                let _ = git.snapshot(repo, "Discarded a hunk (Source Control)");
            }
            let res = git.apply_patch(repo, &patch, action != HUNK_REVERT, action != HUNK_STAGE);
            match res {
                Err(e) => Msg::Done {
                    what: what.to_string(),
                    result: Err(e),
                    refresh: true,
                },
                Ok(_) => {
                    let (old, new, unreadable) =
                        diff_sides_checked(git, repo, &rel, orig.as_deref(), staged);
                    Msg::Diff {
                        path,
                        title,
                        old,
                        new,
                        source: unreadable.is_none().then_some((rel, staged)),
                        orig,
                        unreadable,
                        note: None,
                    }
                }
            }
        });
    }

    // ---- diff tabs ----------------------------------------------------------------------

    pub(super) fn open_selected_diff(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((g, f)) = self.selected_files(app).first().cloned() else {
            return;
        };
        // A conflicted file has no diff to read: it opens, with Accept Current / Incoming / Both above each conflict.
        if g == Group::Conflicts {
            if let Some(repo) = self.repo.clone() {
                let p = repo.join(&f.path);
                ide.open_file(app, &p, None);
                self.update_conflicts(ide, app, &p);
                self.next_conflict(ide, app);
            }
            return;
        }
        self.diff_async(ide, app, &f, g == Group::Staged);
    }

    /// [`Self::diff_of`] with the `git show` calls on a worker; the tab opens when they are done.
    pub(super) fn diff_async(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        f: &FileStatus,
        staged: bool,
    ) {
        if self.git.is_none() || self.repo.is_none() {
            return;
        }
        let f = f.clone();
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let path = repo.join(&f.path);
        let editor_text = ide.editor_of(&path).map(|e| app[e].text());
        self.spawn(ide, app, move |git, repo| {
            let path = repo.join(&f.path);
            let working = || match &editor_text {
                Some(t) => (t.clone(), None),
                None => match read_working(&path) {
                    Ok(t) => (t, None),
                    Err(e) => (String::new(), Some(e)),
                },
            };
            let source = (!f.untracked()).then(|| (f.path.clone(), staged));
            let (old, new, title, unreadable) = if f.untracked() {
                let (w, bad) = working();
                (String::new(), w, format!("{} (untracked)", f.path), bad)
            } else if staged {
                let (old, new, bad) =
                    diff_sides_checked(git, repo, &f.path, f.orig.as_deref(), true);
                (old, new, format!("{} (staged)", f.path), bad)
            } else {
                let (index, bad_index) = index_side(git, repo, &f.path);
                let (w, bad) = working();
                (
                    index,
                    w,
                    format!("{} (working tree)", f.path),
                    bad.or(bad_index),
                )
            };
            Msg::DiffSides {
                path,
                title,
                old,
                new,
                source: source.filter(|_| unreadable.is_none()),
                orig: f.orig.clone(),
                unreadable,
            }
        });
    }

    /// The diff of a changed file: staged (HEAD → index) or not (index →
    /// working tree).
    pub fn diff_of(&mut self, ide: &mut Ide, app: &mut App, f: &FileStatus, staged: bool) {
        let (Some(git), Some(repo)) = (self.git.clone(), self.repo.clone()) else {
            return;
        };
        let path = repo.join(&f.path);
        let working = || match ide.editor_of(&path) {
            Some(e) => (app[e].text(), None),
            None => match read_working(&path) {
                Ok(t) => (t, None),
                Err(e) => (String::new(), Some(e)),
            },
        };
        let source = (!f.untracked()).then(|| (f.path.clone(), staged));
        let (old, new, title, unreadable) = if f.untracked() {
            let (w, bad) = working();
            (String::new(), w, format!("{} (untracked)", f.path), bad)
        } else if staged {
            let (old, new, bad) = diff_sides_checked(&git, &repo, &f.path, f.orig.as_deref(), true);
            (old, new, format!("{} (staged)", f.path), bad)
        } else {
            let (index, bad_index) = index_side(&git, &repo, &f.path);
            let (w, bad) = working();
            (
                index,
                w,
                format!("{} (working tree)", f.path),
                bad.or(bad_index),
            )
        };
        self.open_diff_full(
            ide,
            app,
            &path,
            &title,
            old,
            new,
            source.filter(|_| unreadable.is_none()),
            f.orig.clone(),
            unreadable,
        );
    }

    /// The active file against HEAD.
    pub(super) fn diff_active(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app) else {
            ide.set_status(app, "Open a file to compare it with its last commit.");
            return;
        };
        if self.repo.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        let Some(old) = self.head_of(ide, app, &path, HeadThen::Diff) else {
            return;
        };
        let old = old.unwrap_or_default();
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
            old,
            new,
        );
    }

    /// Opens (or replaces) a diff tab of `path` comparing `old` with `new`.
    pub fn open_diff(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        title: &str,
        old: String,
        new: String,
    ) {
        self.open_diff_with(ide, app, path, title, old, new, None);
    }

    /// [`Self::open_diff`] for a file's changes in the working tree or the index (`source`: its path and
    /// whether the index is what is shown): each hunk gets Stage / Revert (or Unstage) buttons.
    #[allow(clippy::too_many_arguments)]
    pub fn open_diff_with(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        title: &str,
        old: String,
        new: String,
        source: Option<(String, bool)>,
    ) {
        self.open_diff_full(ide, app, path, title, old, new, source, None, None);
    }

    /// [`Self::open_diff_with`] with a renamed file's old path and, when the file cannot be read as
    /// text, the reason (the tab then shows that instead of a diff).
    #[allow(clippy::too_many_arguments)]
    pub fn open_diff_full(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        title: &str,
        old: String,
        new: String,
        source: Option<(String, bool)>,
        orig: Option<String>,
        unreadable: Option<String>,
    ) {
        let Some(pages) = ide.editor_pages else {
            return;
        };
        let me = Self::me(ide);
        if let Some(k) = self.diffs.iter().position(|d| d.title == title) {
            let t = self.diffs.remove(k);
            app.destroy(t.sheet.id());
        }
        let sheet = app.create_control::<TabSheet>(Some(me), pages.id());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        app[sheet].set_caption(format!("{name} \u{2194} diff"));
        let head = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[head];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(28);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let dbar = iconbar::icon_bar(
            app,
            me,
            head.id(),
            "Diff",
            vec![
                tool(
                    "prev",
                    "arrow-up",
                    "Previous Change",
                    "Shift+Alt+F5",
                    "jump to the previous changed block",
                )
                .cmd(PREV_CHANGE),
                tool(
                    "next",
                    "arrow-down",
                    "Next Change",
                    "Alt+F5",
                    "jump to the next changed block",
                )
                .cmd(NEXT_CHANGE),
                SEP,
                tool(
                    "mode",
                    "columns-2",
                    "Inline / Side by Side",
                    "",
                    "show the changes inline or side by side",
                )
                .cmd(DIFF_MODE),
                tool(
                    "open",
                    "file-input",
                    "Open File",
                    "",
                    "open the file in an editor",
                ),
            ],
        );
        dbar.place(app, Rect::bounds(2, 0, dbar.width, 28));
        let p2 = path.to_path_buf();
        dbar.on(app, "open", move |app| {
            let p = p2.clone();
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_file(app, &p, None));
        });
        let x = 4 + dbar.width + 6;
        let info = app.create_control::<Label>(Some(me), head.id());
        app[info].ctl.set_position(x, 7);
        let hunks = if unreadable.is_some() || diff_placeholder(&old, &new).is_some() {
            Vec::new()
        } else {
            diff::diff_texts(&old, &new)
        };
        let inline = ide.feature_setting(SET_INLINE) == Some("true");
        let right = app.create_control::<CodeEdit>(Some(me), sheet.id());
        let mut tab = DiffTab {
            sheet,
            path: path.to_path_buf(),
            title: title.to_string(),
            old,
            new,
            hunks,
            inline,
            left: None,
            right,
            info,
            current: None,
            body: Vec::new(),
            inline_starts: Vec::new(),
            source: source.filter(|_| unreadable.is_none()),
            orig,
            unreadable,
        };
        self.fill_diff(ide, app, &mut tab);
        self.diffs.push(tab);
        app.with_taken_as::<PageControl, _>(pages.id(), |app, pc| {
            pc.select_page(app, Some(sheet.id()))
        });
        ide.editor_page_changed(app);
    }

    /// Makes the editors of a diff tab for its mode.
    pub(super) fn fill_diff(&mut self, _ide: &mut Ide, app: &mut App, t: &mut DiffTab) {
        let me = _ide.component_id();
        for c in t.body.drain(..) {
            app.destroy(c);
        }
        if app.exists(t.right.id()) {
            app.destroy(t.right.id());
        }
        let lang = crate::lang::code_language(&t.path);
        let make = |app: &mut App, align: Align| {
            let e = app.create_control::<CodeEdit>(Some(me), t.sheet.id());
            let ed = &mut app[e];
            ed.ctl.set_align(align);
            ed.set_language(lang);
            ed.set_read_only(true);
            e
        };
        if let Some(msg) = t
            .unreadable
            .as_ref()
            .map(|r| format!("This file cannot be compared here: {r}."))
            .or_else(|| diff_placeholder(&t.old, &t.new))
        {
            let right = make(app, Align::Client);
            app[right].set_text(&msg);
            app[t.info].ctl.set_caption(format!("{}   {msg}", t.title));
            t.right = right;
            t.left = None;
            t.current = None;
            return;
        }
        let (old_lines, new_lines) = (diff::lines(&t.old), diff::lines(&t.new));
        let n_changes = t.hunks.len();
        let (adds, dels): (usize, usize) = t
            .hunks
            .iter()
            .fold((0, 0), |(a, d), h| (a + h.new_len, d + h.old_len));
        app[t.info].ctl.set_caption(format!(
            "{}   {n_changes} change{}: +{adds} \u{2212}{dels}{}",
            t.title,
            if n_changes == 1 { "" } else { "s" },
            if n_changes == 0 {
                "  (no differences)"
            } else {
                ""
            }
        ));
        t.inline_starts.clear();
        if t.inline {
            let right = make(app, Align::Client);
            let rows = diff::unified(&old_lines, &new_lines, &t.hunks, usize::MAX / 4);
            let mut text = String::new();
            let mut d = Decorations::default();
            let mut row = 0;
            let mut in_hunk = false;
            for (line, kind, _, _) in &rows {
                if *kind == '@' {
                    continue;
                }
                text.push_str(line);
                text.push('\n');
                match kind {
                    '-' => {
                        d.backgrounds.push(LineBackground {
                            line: row,
                            color: ccl::styles::adapt(DELETED_BG),
                        });
                        d.gutter.push(GutterMark::new(
                            row,
                            GutterGlyph::Char('\u{2212}'),
                            ccl::styles::adapt(DELETED),
                        ));
                        d.overview.push(OverviewMark {
                            line: row,
                            color: ccl::styles::adapt(DELETED),
                            lane: OverviewLane::Full,
                        });
                    }
                    '+' => {
                        d.backgrounds.push(LineBackground {
                            line: row,
                            color: ccl::styles::adapt(ADDED_BG),
                        });
                        d.gutter.push(GutterMark::new(
                            row,
                            GutterGlyph::Char('+'),
                            ccl::styles::adapt(ADDED),
                        ));
                        d.overview.push(OverviewMark {
                            line: row,
                            color: ccl::styles::adapt(ADDED),
                            lane: OverviewLane::Full,
                        });
                    }
                    _ => {}
                }
                let changed = *kind == '-' || *kind == '+';
                if changed && !in_hunk {
                    t.inline_starts.push(row);
                }
                in_hunk = changed;
                row += 1;
            }
            if let Some((_, staged)) = &t.source {
                for (i, row_start) in t.inline_starts.iter().enumerate() {
                    d.virtual_lines.push(hunk_lens(*row_start, i, *staged));
                }
            }
            app[right].set_text(&text);
            app[right].set_decorations("diff", d);
            t.right = right;
            t.left = None;
        } else {
            let left = make(app, Align::Left);
            {
                // Half the editor area (the new sheet has no size yet).
                let w = _ide
                    .editor_pages
                    .and_then(|p| app.control(p.id()))
                    .map_or(800, |c| c.ctl().width());
                app[left].ctl.set_width((w / 2).max(200));
            }
            let split = app.create_control::<Splitter>(Some(me), t.sheet.id());
            app.control_mut(split)
                .unwrap()
                .ctl_mut()
                .set_align(Align::Left);
            let right = make(app, Align::Client);
            app[left].set_text(&t.old);
            app[right].set_text(&t.new);
            let (mut dl, mut dr) = (Decorations::default(), Decorations::default());
            for h in &t.hunks {
                let modified = h.old_len > 0 && h.new_len > 0;
                for l in h.old_start..h.old_start + h.old_len {
                    dl.backgrounds.push(LineBackground {
                        line: l,
                        color: if modified {
                            ccl::styles::adapt(MODIFIED_BG)
                        } else {
                            ccl::styles::adapt(DELETED_BG)
                        },
                    });
                    dl.gutter.push(GutterMark::new(
                        l,
                        GutterGlyph::Char('\u{2212}'),
                        ccl::styles::adapt(DELETED),
                    ));
                    dl.overview.push(OverviewMark {
                        line: l,
                        color: ccl::styles::adapt(DELETED),
                        lane: OverviewLane::Full,
                    });
                }
                for l in h.new_start..h.new_start + h.new_len {
                    dr.backgrounds.push(LineBackground {
                        line: l,
                        color: if modified {
                            ccl::styles::adapt(MODIFIED_BG)
                        } else {
                            ccl::styles::adapt(ADDED_BG)
                        },
                    });
                    dr.gutter.push(GutterMark::new(
                        l,
                        GutterGlyph::Char('+'),
                        ccl::styles::adapt(ADDED),
                    ));
                    dr.overview.push(OverviewMark {
                        line: l,
                        color: ccl::styles::adapt(ADDED),
                        lane: OverviewLane::Full,
                    });
                }
                // Filler rows keep the sides level: above the line after
                // the shorter side's part.
                let (short_len, long_len) = (h.old_len.min(h.new_len), h.old_len.max(h.new_len));
                let pad = long_len - short_len;
                if pad > 0 {
                    let (d, at, count) = if h.old_len < h.new_len {
                        (&mut dl, h.old_start + h.old_len, old_lines.len())
                    } else {
                        (&mut dr, h.new_start + h.new_len, new_lines.len())
                    };
                    if at < count {
                        for _ in 0..pad {
                            let mut v = VirtualLine::new(at, "");
                            v.color = Some(BLAME_FG);
                            d.virtual_lines.push(v);
                        }
                    }
                }
            }
            if let Some((_, staged)) = &t.source {
                for (i, h) in t.hunks.iter().enumerate() {
                    dr.virtual_lines.push(hunk_lens(
                        h.new_start.min(new_lines.len().saturating_sub(1)),
                        i,
                        *staged,
                    ));
                }
            }
            app[left].set_decorations("diff", dl);
            app[right].set_decorations("diff", dr);
            // Scroll together.
            let (lid, rid) = (left, right);
            let sync = move |app: &mut App, from_left: bool| {
                features::with_feature::<ScmFeature, _>(app, me, |s, _ide, app| {
                    if s.syncing {
                        return;
                    }
                    s.syncing = true;
                    let (src, dst) = if from_left { (lid, rid) } else { (rid, lid) };
                    if app.exists(src.id()) && app.exists(dst.id()) {
                        let top = app[src].top_line();
                        let mapped = s
                            .diffs
                            .iter()
                            .find(|d| d.right == rid)
                            .map_or(top, |d| map_line(&d.hunks, top, from_left));
                        if app[dst].top_line() != mapped {
                            app[dst].scroll_to_line(mapped);
                        }
                    }
                    s.syncing = false;
                });
            };
            app[left].on_viewport_changed.add(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| sync(app, true));
            });
            app[right].on_viewport_changed.add(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| sync(app, false));
            });
            t.body = vec![left.id(), split.id()];
            t.left = Some(left);
            t.right = right;
        }
        t.current = None;
        // The hunk buttons.
        if t.source.is_some() {
            let rid = t.right.id();
            app[t.right].on_virtual_line_click.set(
                move |app, sender, a: &mut VirtualLineClickArgs| {
                    if a.part.is_none() {
                        return;
                    }
                    let tag = a.tag;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        features::with_feature::<ScmFeature, _>(app, me, |s, ide, app| {
                            s.hunk_clicked(ide, app, rid, tag)
                        });
                    });
                },
            );
        }
    }

    pub(super) fn active_diff(&self, ide: &Ide, app: &App) -> Option<usize> {
        let pc = ide.editor_pages?;
        let page = app[pc].active_page()?;
        self.diffs.iter().position(|d| d.sheet.id() == page)
    }

    /// The Projects tree in the status's colors (VS Code's): modified
    /// files and the folders holding changes, added and untracked ones,
    /// conflicts.
    pub(super) fn decorate_tree(&self, ide: &mut Ide, app: &mut App) {
        let Some(repo) = self.repo.clone() else {
            ide.set_tree_decorations(app, TREE_LAYER, Vec::new());
            return;
        };
        let mut items: Vec<(PathBuf, TreeDecoration)> = Vec::with_capacity(self.status.files.len());
        let mut files: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        let mut folders: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
        for f in &self.status.files {
            let conflict = f.index == 'U' || f.worktree == 'U';
            // The light colors: the tree adapts them to the theme as it paints them (a
            // theme chosen later still gets legible ones).
            let color = if conflict {
                TREE_CONFLICT
            } else if f.untracked() || f.index == 'A' {
                TREE_ADDED
            } else if f.index == 'D' || f.worktree == 'D' {
                TREE_CONFLICT
            } else {
                TREE_MODIFIED
            };
            let path = repo.join(f.path.trim_end_matches('/'));
            for dir in path.ancestors().skip(1) {
                // Once a folder is in, its ancestors are too.
                if dir == repo || !dir.starts_with(&repo) || !folders.insert(dir.to_path_buf()) {
                    break;
                }
            }
            files.insert(path.clone());
            // Color is not the only signal: conflicts and deletions are bold as well.
            let bold = color == TREE_CONFLICT;
            items.push((
                path,
                TreeDecoration {
                    color: Some(color),
                    bold,
                },
            ));
        }
        items.extend(folders.into_iter().filter(|d| !files.contains(d)).map(|d| {
            (
                d,
                TreeDecoration {
                    color: Some(TREE_MODIFIED),
                    bold: false,
                },
            )
        }));
        ide.set_tree_decorations(app, TREE_LAYER, items);
    }

    pub(super) fn close_diff_page(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        page: ComponentId,
    ) -> bool {
        let Some(k) = self.diffs.iter().position(|d| d.sheet.id() == page) else {
            return false;
        };
        let t = self.diffs.remove(k);
        let pages = ide.editor_pages;
        let next = pages.and_then(|p| {
            let all = app[p].pages(app);
            let at = all.iter().position(|id| *id == page)?;
            all.get(at.saturating_sub(1))
                .copied()
                .filter(|id| *id != page)
                .or_else(|| all.get(at + 1).copied())
        });
        app.destroy(t.sheet.id());
        if let Some(pc) = pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
        }
        ide.editor_page_changed(app);
        true
    }

    /// The diff tabs open (their titles), for tests.
    pub fn diff_titles(&self) -> Vec<String> {
        self.diffs.iter().map(|d| d.title.clone()).collect()
    }

    /// A diff tab's editors: `(left, right)` (inline: no left).
    pub fn diff_editors(
        &self,
        title: &str,
    ) -> Option<(Option<Handle<CodeEdit>>, Handle<CodeEdit>)> {
        self.diffs
            .iter()
            .find(|d| d.title == title)
            .map(|d| (d.left, d.right))
    }

    /// Stages (or reverts) hunk `n` (1-based) of the diff tab titled `title`, as a click on its
    /// lens does (tests; a revert asks first).
    #[doc(hidden)]
    pub fn click_hunk(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        title: &str,
        n: usize,
        revert: bool,
    ) {
        let Some(right) = self
            .diffs
            .iter()
            .find(|d| d.title == title)
            .map(|d| d.right.id())
        else {
            return;
        };
        let action = if revert { HUNK_REVERT } else { HUNK_STAGE };
        self.hunk_clicked(ide, app, right, ((n as u64) << 3) | action);
    }

    /// Next or previous change: in a diff tab, its hunks; in an editor,
    /// its change bars.
    pub(super) fn goto_change(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        if let Some(k) = self.active_diff(ide, app) {
            let t = &mut self.diffs[k];
            let starts: Vec<(usize, usize)> = if t.inline {
                t.inline_starts.iter().map(|s| (*s, *s)).collect()
            } else {
                t.hunks.iter().map(|h| (h.old_start, h.new_start)).collect()
            };
            if starts.is_empty() {
                ide.set_status(app, "No changes.");
                return;
            }
            let n = starts.len();
            let next = match (t.current, forward) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(c), true) => (c + 1) % n,
                (Some(c), false) => (c + n - 1) % n,
            };
            t.current = Some(next);
            let (o, nw) = starts[next];
            let right = t.right;
            let left = t.left;
            app[right].goto(TextPos { line: nw, col: 0 });
            app[right].reveal(TextPos { line: nw, col: 0 }, true);
            if let Some(l) = left {
                app[l].reveal(TextPos { line: o, col: 0 }, true);
            }
            ide.set_status(app, format!("Change {} of {n}", next + 1));
            return;
        }
        if let Some(path) = ide.active_path(app)
            && ide.editor_of(&path).is_some()
            && !self.head_text.contains_key(&path)
            && self.status.head.is_some()
            && self.git.is_some()
            && self
                .repo
                .as_deref()
                .and_then(|r| git::relative(r, &path))
                .is_some()
        {
            // HEAD's text is read on a worker; this runs again when it arrives.
            let _ = self.active_hunks(ide, app, forward);
            return;
        }
        let Some((ed, hunks)) = self.active_hunks(ide, app, forward) else {
            ide.set_status(app, "Open a file or a diff to move between its changes.");
            return;
        };
        if hunks.is_empty() {
            ide.set_status(app, "This file has no changes since the last commit.");
            return;
        }
        let line = app[ed].caret().line;
        let starts: Vec<usize> = hunks.iter().map(|h| h.new_start).collect();
        let target = if forward {
            starts.iter().find(|s| **s > line).or(starts.first())
        } else {
            starts.iter().rev().find(|s| **s < line).or(starts.last())
        };
        if let Some(t) = target {
            app[ed].goto(TextPos { line: *t, col: 0 });
            app[ed].reveal(TextPos { line: *t, col: 0 }, true);
        }
    }

    pub(super) fn toggle_diff_mode(&mut self, ide: &mut Ide, app: &mut App) {
        let inline = ide.feature_setting(SET_INLINE) != Some("true");
        ide.set_feature_setting(app, SET_INLINE, if inline { "true" } else { "" });
        if let Some(k) = self.active_diff(ide, app) {
            let mut t = self.diffs.remove(k);
            t.inline = inline;
            self.fill_diff(ide, app, &mut t);
            self.diffs.insert(k, t);
        }
    }
}
