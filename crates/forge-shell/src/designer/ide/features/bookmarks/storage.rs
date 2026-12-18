use super::*;

/// Joins a root-relative path with `/` so the file is portable between Windows and WSL.
pub(super) fn portable(relative: &std::path::Path) -> Option<PathBuf> {
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();
    let parts = parts?;
    (!parts.is_empty()).then(|| PathBuf::from(parts.join("/")))
}

/// Splits a stored path on both `/` and `\`, rejecting absolute, drive, empty and
/// parent/current-dir components. Returns the path relative to the project root.
pub(super) fn safe_relative(stored: &std::path::Path) -> Option<PathBuf> {
    let text = stored.to_str()?;
    let mut out = PathBuf::new();
    for part in text.split(['/', '\\']) {
        if part.is_empty() || part == "." || part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

impl BookmarksFeature {
    pub(super) fn save(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = &self.root else {
            return;
        };
        let entries: Vec<_> = self
            .entries(ide, app)
            .into_iter()
            .filter_map(|b| {
                let relative = b.path.strip_prefix(root).ok()?;
                Some(Bookmark {
                    path: portable(relative)?,
                    line: b.line,
                })
            })
            .collect();
        if entries == self.saved {
            return;
        }
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let dir = root.join(".forge");
            std::fs::create_dir_all(&dir)?;
            let bytes = serde_json::to_vec_pretty(&entries)?;
            ccl::fsutil::write_atomic(dir.join("bookmarks.json"), &bytes)?;
            Ok(())
        })();
        if let Err(error) = result {
            ide.set_status(app, format!("Could not save bookmarks: {error}"));
        } else {
            self.saved = entries;
        }
    }

    pub(super) fn load(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = &self.root else {
            return;
        };
        let bytes = match std::fs::read(root.join(".forge/bookmarks.json")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                ide.set_status(app, format!("Could not read bookmarks: {error}"));
                return;
            }
        };
        let entries: Vec<Bookmark> = match serde_json::from_slice(&bytes) {
            Ok(entries) => entries,
            Err(error) => {
                ide.set_status(app, format!("Could not read bookmarks: {error}"));
                return;
            }
        };
        // Entries with unsafe paths are rejected here and deliberately NOT kept in
        // `self.saved`, so the next real change rewrites the file without them.
        let mut accepted = Vec::new();
        for b in &entries {
            let Some(relative) = safe_relative(&b.path) else {
                continue;
            };
            accepted.push(Bookmark {
                path: portable(&relative).unwrap_or_else(|| relative.clone()),
                line: b.line,
            });
            let path = root.join(&relative);
            let mut d = ide.decorations_of(app, &path, LAYER).unwrap_or_default();
            if !d.gutter.iter().any(|m| m.line == b.line) {
                d.gutter.push(mark(b.line));
            }
            ide.set_decorations(app, &path, LAYER, d);
        }
        self.saved = accepted;
    }
}
