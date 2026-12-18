use super::*;
use std::io::Read;

pub(super) fn open(ide: &mut Ide, app: &mut App, b: &Bookmark) -> bool {
    if ide.open_file(app, &b.path, Some(TextPos::new(b.line, 0))) {
        true
    } else {
        ide.set_status(app, format!("Cannot open bookmark: {}", b.path.display()));
        false
    }
}

/// Upper bound on bytes read from an unopened file to build a picker excerpt.
const EXCERPT_WINDOW: u64 = 64 * 1024;

/// Reads the first `EXCERPT_WINDOW` bytes of `path` as lines (cut at a valid UTF-8 boundary).
fn read_excerpt_lines(path: &std::path::Path) -> Vec<String> {
    let mut bytes = Vec::new();
    if std::fs::File::open(path)
        .and_then(|f| f.take(EXCERPT_WINDOW + 1).read_to_end(&mut bytes))
        .is_err()
    {
        return Vec::new();
    }
    let truncated = bytes.len() as u64 > EXCERPT_WINDOW;
    bytes.truncate(EXCERPT_WINDOW as usize);
    if truncated
        && let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    let mut lines: Vec<String> = crate::designer::textfile::decode(&bytes)
        .text
        .lines()
        .map(str::to_owned)
        .collect();
    if truncated {
        // The last line may be cut short by the window; do not show it as complete.
        lines.pop();
    }
    lines
}

impl BookmarksFeature {
    /// Removes the bookmark when its file no longer exists. Returns true if pruned.
    fn prune_missing(&mut self, ide: &mut Ide, app: &mut App, b: &Bookmark) -> bool {
        if b.path.exists() {
            return false;
        }
        let mut d = ide.decorations_of(app, &b.path, LAYER).unwrap_or_default();
        d.gutter.retain(|m| m.line != b.line);
        ide.set_decorations(app, &b.path, LAYER, d);
        ide.set_status(
            app,
            format!("Removed bookmark for missing file: {}", b.path.display()),
        );
        self.save(ide, app);
        true
    }

    pub(super) fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        let mut entries = self.entries(ide, app);
        if entries.is_empty() {
            ide.set_status(
                app,
                "No bookmarks in this project. Use Ctrl+Alt+F2 to add one.",
            );
            return;
        }
        if !forward {
            entries.reverse();
        }
        let current = ide.current_location(app);
        let at = current.as_ref().map(|(path, pos)| (path, pos.line));
        let start = entries
            .iter()
            .position(|b| {
                at.is_none_or(|p| {
                    if forward {
                        (&b.path, b.line) > p
                    } else {
                        (&b.path, b.line) < p
                    }
                })
            })
            .unwrap_or(0);
        entries.rotate_left(start);
        for b in entries {
            if open(ide, app, &b) {
                return;
            }
            self.prune_missing(ide, app, &b);
        }
    }

    pub(super) fn entries(&self, ide: &Ide, app: &App) -> Vec<Bookmark> {
        let mut entries = Vec::new();
        for path in ide.decorated_files(app, LAYER) {
            if self
                .root
                .as_ref()
                .is_some_and(|root| !crate::debug::adapters::is_inside(&path, root))
            {
                continue;
            }
            if let Some(d) = ide.decorations_of(app, &path, LAYER) {
                entries.extend(d.gutter.into_iter().map(|m| Bookmark {
                    path: path.clone(),
                    line: m.line,
                }));
            }
        }
        entries.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        entries.dedup();
        entries
    }

    pub(super) fn pick(&mut self, ide: &mut Ide, app: &mut App, remove: bool) {
        let mut entries = self.entries(ide, app);
        if entries.is_empty() {
            ide.set_status(
                app,
                "No bookmarks in this project. Use Ctrl+Alt+F2 to add one.",
            );
            return;
        }
        let focus = app.focused();
        // Excerpts of unopened files are read once per dialog, bounded to a small window.
        let mut cache: std::collections::HashMap<PathBuf, Vec<String>> =
            std::collections::HashMap::new();
        while !entries.is_empty() {
            let labels = entries
                .iter()
                .map(|b| {
                    let excerpt = match ide.editor_of(&b.path) {
                        Some(e) => app[e].line_text(b.line),
                        None => cache
                            .entry(b.path.clone())
                            .or_insert_with(|| read_excerpt_lines(&b.path))
                            .get(b.line)
                            .cloned()
                            .unwrap_or_default(),
                    };
                    let name = self
                        .root
                        .as_ref()
                        .and_then(|root| b.path.strip_prefix(root).ok())
                        .unwrap_or(&b.path);
                    let excerpt: String = excerpt.trim().chars().take(120).collect();
                    format!("{}:{}  {excerpt}", name.display(), b.line.saturating_add(1))
                })
                .collect();
            let choice = super::super::code::quick_pick_dialog(
                app,
                if remove {
                    "Remove Bookmark"
                } else {
                    "Bookmarks"
                },
                "Filter by path, line or code; Enter selects; Esc cancels",
                labels,
                false,
            );
            if let Some(focus) = focus.filter(|id| app.exists(*id)) {
                app.set_focus(focus);
            }
            let Some(index) = choice else {
                return;
            };
            let b = entries.remove(index);
            if remove {
                let mut d = ide.decorations_of(app, &b.path, LAYER).unwrap_or_default();
                d.gutter.retain(|m| m.line != b.line);
                ide.set_decorations(app, &b.path, LAYER, d);
                ide.set_status(app, "Bookmark removed.");
                self.save(ide, app);
                return;
            }
            if open(ide, app, &b) {
                return;
            }
            self.prune_missing(ide, app, &b);
        }
    }
}
