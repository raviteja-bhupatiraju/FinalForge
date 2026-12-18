//! Part of the Source Control feature (see the parent module): stage, unstage or revert the
//! selected lines of a diff tab (`features/linestage.rs` has the commands).

use super::*;

/// What to do with the selected changed lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    /// Unstaged diff: add them to the index.
    Stage,
    /// Staged diff: take them out of the index.
    Unstage,
    /// Unstaged diff: throw them away in the working tree (a stash entry keeps a copy).
    Revert,
}

impl LineOp {
    fn what(self) -> &'static str {
        match self {
            LineOp::Stage => "apply --cached",
            LineOp::Unstage => "apply --cached --reverse",
            LineOp::Revert => "apply --reverse",
        }
    }
    fn done(self, n: usize) -> String {
        let lines = if n == 1 { "line" } else { "lines" };
        match self {
            LineOp::Stage => format!("Staged {n} changed {lines}."),
            LineOp::Unstage => format!("Unstaged {n} changed {lines}."),
            LineOp::Revert => format!(
                "Reverted {n} changed {lines}. A copy of the file's changes is kept in the stash list."
            ),
        }
    }
}

/// The lines (0-based) an editor's selections cover; a selection ending at a line's start does
/// not take that line.
fn selected_in(ed: &CodeEdit) -> (Vec<usize>, bool) {
    let mut lines = Vec::new();
    let mut any = false;
    for r in ed.selections() {
        if r.start == r.end {
            continue;
        }
        any = true;
        let last = if r.end.col == 0 && r.end.line > r.start.line {
            r.end.line - 1
        } else {
            r.end.line
        };
        lines.extend(r.start.line..=last);
    }
    (lines, any)
}

impl ScmFeature {
    /// Stages, unstages or reverts the changed lines selected in the active diff tab (the caret's
    /// line when nothing is selected).  A modified line is taken whole (its removed and its added
    /// half); a selection across hunks takes the changes of each; lines of the hunk not selected stay
    /// as they are.
    pub fn line_op(&mut self, ide: &mut Ide, app: &mut App, op: LineOp) {
        if !ide.require_workspace_trust(app, "Staging and reverting lines") {
            return;
        }
        let Some(k) = self.active_diff(ide, app) else {
            ide.set_status(app, "Open a diff tab and select the changed lines first.");
            return;
        };
        if self.repo.is_none() || self.git.is_none() {
            ide.set_status(app, "The project is not in a Git repository.");
            return;
        }
        let t = &self.diffs[k];
        let Some((rel, staged)) = t.source.clone() else {
            ide.set_status(
                app,
                "This diff cannot be staged: it is not of a file's working tree or index.",
            );
            return;
        };
        match (op, staged) {
            (LineOp::Unstage, false) => {
                ide.set_status(
                    app,
                    "These changes are not staged: use Stage or Revert Selected Lines.",
                );
                return;
            }
            (LineOp::Stage | LineOp::Revert, true) => {
                ide.set_status(app, "These changes are staged: use Unstage Selected Lines.");
                return;
            }
            _ => {}
        }
        if t.hunks.is_empty() {
            ide.set_status(app, "No changes.");
            return;
        }
        let (old_sel, new_sel) = self.selected_diff_lines(app, k);
        let t = &self.diffs[k];
        let units = patch::line_units(&t.hunks);
        let chosen = patch::units_touching(&units, &old_sel, &new_sel);
        if chosen.is_empty() {
            ide.set_status(app, "Select changed lines in the diff first.");
            return;
        }
        // Saving first: what is read from the tab and from the disk is then the same file (FEATA-04).
        self.save_for(ide, app, SaveScope::Paths(vec![rel.clone()]));
        let Some(k) = self.active_diff(ide, app) else {
            return;
        };
        let t = &self.diffs[k];
        let (old, new, title, path, orig) = (
            t.old.clone(),
            t.new.clone(),
            t.title.clone(),
            t.path.clone(),
            t.orig.clone(),
        );
        let reverse = op != LineOp::Stage;
        let (new_for_patch, normalize) = patch_sides(&old, &new, staged);
        let Some(text) = patch::units_patch(
            &rel,
            &patch::raw_lines(&old),
            &patch::raw_lines(&new_for_patch),
            &chosen,
            reverse,
            normalize,
        ) else {
            return;
        };
        let n: usize = chosen.iter().map(|u| u.old_len.max(u.new_len)).sum();
        let what = op.what();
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
            if op == LineOp::Revert {
                let _ = git.snapshot(repo, "Discarded lines (Source Control)");
            }
            match git.apply_patch(repo, &text, op != LineOp::Revert, reverse) {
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
                        note: Some(op.done(n)),
                    }
                }
            }
        });
    }

    /// The old-side and new-side lines selected in diff tab `k`.
    fn selected_diff_lines(&self, app: &App, k: usize) -> (HashSet<usize>, HashSet<usize>) {
        let t = &self.diffs[k];
        let (mut old, mut new) = (HashSet::new(), HashSet::new());
        let focused_left = t.left.is_some_and(|l| app.focused() == Some(l.id()));
        let (right_lines, right_any) = selected_in(&app[t.right]);
        let (left_lines, left_any) = t.left.map_or((Vec::new(), false), |l| selected_in(&app[l]));
        let (mut right_lines, mut left_lines) = (right_lines, left_lines);
        if !right_any && !left_any {
            // No selection: the caret's line.
            if focused_left {
                left_lines = vec![app[t.left.unwrap()].caret().line];
            } else {
                right_lines = vec![app[t.right].caret().line];
            }
        }
        if t.inline {
            let (o, n) = (diff::lines(&t.old), diff::lines(&t.new));
            let rows: Vec<_> = diff::unified(&o, &n, &t.hunks, usize::MAX / 4)
                .into_iter()
                .filter(|r| r.1 != '@')
                .collect();
            for l in right_lines {
                if let Some((_, kind, o, n)) = rows.get(l) {
                    match kind {
                        '-' => old.extend(*o),
                        '+' => new.extend(*n),
                        _ => {}
                    }
                }
            }
        } else {
            new.extend(right_lines);
            old.extend(left_lines);
        }
        (old, new)
    }
}
