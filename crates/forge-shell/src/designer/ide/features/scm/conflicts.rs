//! Part of the Source Control feature (see the parent module).

use super::*;

impl ScmFeature {
    // ---- conflicts ----------------------------------------------------------------------

    /// The conflict markers of an open file get their backgrounds and the Accept Current /
    /// Incoming / Both buttons above them.
    pub(super) fn update_conflicts(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        let Some(ed) = ide.editor_of(path) else {
            return;
        };
        self.conflict_version
            .insert(path.to_path_buf(), app[ed].version());
        if crate::designer::ide::features::largefile::is_large(path) {
            return;
        }
        let text = app[ed].text();
        let found = if text.contains("<<<<<<<") {
            conflict::find(&text)
        } else {
            Vec::new()
        };
        if found.is_empty() {
            if self.conflict_files.remove(path) {
                ide.set_decorations(app, path, CONFLICT_LAYER, Decorations::default());
                ide.set_status(
                    app,
                    format!(
                        "No conflict markers are left in {}: stage it to mark it resolved.",
                        path.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ),
                );
            }
            return;
        }
        self.conflict_files.insert(path.to_path_buf());
        let mut d = Decorations::default();
        for (n, c) in found.iter().enumerate() {
            let base = ((n as u64) + 1) << 3;
            let parts = vec![
                ("Accept Current Change".to_string(), base | LENS_CURRENT),
                ("Accept Incoming Change".to_string(), base | LENS_INCOMING),
                ("Accept Both Changes".to_string(), base | LENS_BOTH),
                (format!("{} of {}", n + 1, found.len()), base | LENS_INFO),
            ];
            let mut v = VirtualLine::from_parts(c.start, &parts);
            v.color = Some(ccl::styles::tokens::current().accent_text);
            d.virtual_lines.push(v);
            let ours_end = c.base.unwrap_or(c.mid);
            for l in c.start..=c.end {
                let color = if l == c.start || l == c.end || l == c.mid || Some(l) == c.base {
                    MARKER_BG
                } else if l < ours_end {
                    CURRENT_BG
                } else if l > c.mid {
                    INCOMING_BG
                } else {
                    MARKER_BG
                };
                d.backgrounds.push(LineBackground {
                    line: l,
                    color: ccl::styles::adapt(color),
                });
            }
            d.overview.push(OverviewMark {
                line: c.start,
                color: ccl::styles::adapt(TREE_CONFLICT),
                lane: OverviewLane::Left,
            });
            let mut g = GhostText::new(
                c.start,
                format!(
                    "  Current: {}",
                    if c.current.is_empty() {
                        "HEAD"
                    } else {
                        &c.current
                    }
                ),
            );
            g.color = Some(BLAME_FG);
            d.ghost.push(g);
            let mut g = GhostText::new(c.end, format!("  Incoming: {}", c.incoming));
            g.color = Some(BLAME_FG);
            d.ghost.push(g);
        }
        ide.set_decorations(app, path, CONFLICT_LAYER, d);
    }

    /// Takes a side of conflict `n` of the file (undoable in the editor).
    pub(super) fn accept(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        n: usize,
        take: Take,
    ) {
        let Some(ed) = ide.editor_of(path) else {
            return;
        };
        let text = app[ed].text();
        let Some((from, to, with)) = conflict::replacement(&text, n, take) else {
            return;
        };
        let range = ccl::extra::TextRange::new(
            TextPos { line: from, col: 0 },
            TextPos { line: to, col: 0 },
        );
        let total = diff::lines(&text).len();
        // A conflict at the end of a file without a final newline: the range ends at the line's end.
        let range = if to >= total && !text.ends_with('\n') {
            ccl::extra::TextRange::new(
                TextPos { line: from, col: 0 },
                TextPos {
                    line: total.saturating_sub(1),
                    col: app[ed].line_text(total.saturating_sub(1)).chars().count(),
                },
            )
        } else {
            range
        };
        app.with_taken_as::<CodeEdit, _>(ed.id(), |app, e| {
            e.apply_edits(app, &[(range, with)]);
        });
        self.update_conflicts(ide, app, path);
    }

    /// Jumps to the next conflict marker of the active file (or the next conflicted file).
    pub(super) fn next_conflict(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(p) = ide.active_path(app)
            && let Some(ed) = ide.editor_of(&p)
        {
            let text = app[ed].text();
            let found = conflict::find(&text);
            if !found.is_empty() {
                let line = app[ed].caret().line;
                let target = found
                    .iter()
                    .map(|c| c.start)
                    .find(|s| *s > line)
                    .unwrap_or(found[0].start);
                app[ed].goto(TextPos {
                    line: target,
                    col: 0,
                });
                app[ed].reveal(
                    TextPos {
                        line: target,
                        col: 0,
                    },
                    true,
                );
                return;
            }
        }
        // Not in a conflicted file: open the next one.
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let files: Vec<String> = self
            .status
            .conflicts()
            .iter()
            .map(|f| f.path.clone())
            .collect();
        let Some(first) = files.first() else {
            ide.set_status(app, "There are no merge conflicts.");
            return;
        };
        let cur = ide.active_path(app).and_then(|p| git::relative(&repo, &p));
        let next = cur
            .and_then(|c| files.iter().position(|f| *f == c))
            .map(|i| files[(i + 1) % files.len()].clone())
            .unwrap_or_else(|| first.clone());
        ide.open_file(app, &repo.join(next), None);
    }

    /// Accept Current / Incoming / Both for the conflict at the caret (the commands).
    pub(super) fn accept_at_caret(&mut self, ide: &mut Ide, app: &mut App, take: Take) {
        let Some(p) = ide.active_path(app) else {
            return;
        };
        let Some(ed) = ide.editor_of(&p) else { return };
        let text = app[ed].text();
        let line = app[ed].caret().line;
        let found = conflict::find(&text);
        match found.iter().position(|c| line >= c.start && line <= c.end) {
            Some(n) => self.accept(ide, app, &p, n, take),
            None => ide.set_status(
                app,
                "Put the caret inside a conflict (between the <<<<<<< and >>>>>>> lines).",
            ),
        }
    }
}
