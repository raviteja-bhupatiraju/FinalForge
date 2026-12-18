use super::*;
use std::collections::HashMap;
use std::io::Read;

struct RecentLocation {
    path: PathBuf,
    pos: TextPos,
    label: String,
}

impl Ide {
    fn recent_location_entries(&self, app: &App) -> Vec<RecentLocation> {
        let current = self.current_location(app);
        let roots = self.explorer_roots();
        let mut previews = HashMap::new();
        let mut entries: Vec<RecentLocation> = Vec::new();
        for (path, pos) in self
            .nav_back
            .iter()
            .rev()
            .chain(self.nav_forward.iter().rev())
        {
            let matches =
                |other: &Path, at: TextPos| workspace::same_path(path, other) && *pos == at;
            if current.as_ref().is_some_and(|(p, at)| matches(p, *at))
                || entries.iter().any(|e| matches(&e.path, e.pos))
                || (!roots.is_empty()
                    && !roots.iter().any(|root| {
                        path.ancestors()
                            .any(|parent| workspace::same_path(parent, root))
                    }))
            {
                continue;
            }
            let excerpt = match self.doc_index(path) {
                Some(i) => app[self.docs[i].editor].line_text(pos.line),
                None => {
                    // Read once per file (not per entry), only the first 16 KiB.
                    let (text, truncated) = previews.entry(path.clone()).or_insert_with(|| {
                        let mut bytes = Vec::new();
                        std::fs::File::open(path)
                            .and_then(|f| f.take(16_385).read_to_end(&mut bytes))
                            .ok()
                            .map(|_| {
                                let truncated = bytes.len() > 16_384;
                                bytes.truncate(16_384);
                                if truncated
                                    && let Err(error) = std::str::from_utf8(&bytes)
                                    && error.error_len().is_none()
                                {
                                    bytes.truncate(error.valid_up_to());
                                }
                                (textfile::decode(&bytes).text, truncated)
                            })
                            .unwrap_or_default()
                    });
                    match text.lines().nth(pos.line) {
                        // The last line of a cut window may be partial.
                        Some(line) if !(*truncated && text.lines().count() == pos.line + 1) => {
                            line.to_string()
                        }
                        _ if *truncated => "(beyond preview)".to_string(),
                        _ => String::new(),
                    }
                }
            };
            let excerpt: String = excerpt.trim().chars().take(100).collect();
            let excerpt = excerpt.split_whitespace().collect::<Vec<_>>().join(" ");
            let name = self.project_root().map_or_else(
                || path.display().to_string(),
                |root| workspace::relative(root, path),
            );
            entries.push(RecentLocation {
                path: path.clone(),
                pos: *pos,
                label: format!(
                    "{name}:{}:{}  {excerpt}",
                    pos.line.saturating_add(1),
                    pos.col.saturating_add(1)
                ),
            });
            if entries.len() == 100 {
                break;
            }
        }
        entries
    }

    pub(crate) fn show_recent_locations(&mut self, app: &mut App) {
        let mut entries = self.recent_location_entries(app);
        if entries.is_empty() {
            self.set_status(
                app,
                "No recent locations in this workspace. Navigate to a line or definition first.",
            );
            return;
        }
        let focus = app.focused();
        let mut hint = "Filter by path, line or code; Enter opens; Esc cancels".to_string();
        while !entries.is_empty() {
            let choice = quick_pick_dialog(
                app,
                "Recent Locations",
                &hint,
                entries.iter().map(|e| e.label.clone()).collect(),
                false,
            );
            if let Some(focus) = focus.filter(|id| app.exists(*id)) {
                app.set_focus(focus);
            }
            let Some(index) = choice else { return };
            let target = entries.remove(index);
            if self.open_file(app, &target.path, Some(target.pos)) {
                return;
            }
            hint = format!(
                "Could not open {}. Choose another location or Esc.",
                target
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );
        }
    }
}

#[cfg(test)]
mod tests;
