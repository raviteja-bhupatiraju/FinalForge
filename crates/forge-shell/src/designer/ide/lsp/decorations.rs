//! The decorations the server's answers draw (light bulb, colors, highlights) and the caret's follow-up requests.

use super::*;

impl Ide {
    /// Asks for the quick fixes at the caret's line; the answer shows the light bulb.
    pub fn request_light_bulb(&mut self, app: &mut App, path: &Path, line: usize) {
        self.flush_lsp_doc(app, path);
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let editor = self.docs[i].editor;
        let caret = app[editor].caret();
        if caret.line != line {
            return;
        }
        let version = app[editor].version();
        let diags: Vec<lt::Diagnostic> = self
            .lsp
            .diagnostics
            .iter()
            .filter(|(p, _)| workspace::same_path(p, path))
            .flat_map(|(_, d)| d.iter().cloned())
            .filter(|d| d.range.start.line as usize <= line && d.range.end.line as usize >= line)
            .collect();
        let Some(c) = self.client_for(path) else {
            // No server: the local providers may still have a fix.
            if self.has_local_actions(app) {
                self.show_light_bulb(app, path, Some(line));
            }
            return;
        };
        let id = c.code_actions(path, CharRange::new(cp(caret), cp(caret)), diags);
        self.lsp.pending.insert(
            id,
            Pending::LightBulb {
                path: path.to_path_buf(),
                line,
                version,
            },
        );
    }

    /// Takes the light bulb away.
    pub fn hide_light_bulb(&mut self, app: &mut App) {
        if let Some((path, _)) = self.lsp.bulb_shown.clone() {
            self.show_light_bulb(app, &path, None);
        }
        self.lsp.bulb_due = None;
    }

    /// Shows (or removes) the light bulb on `line` of `path`.
    pub fn show_light_bulb(&mut self, app: &mut App, path: &Path, line: Option<usize>) {
        let mut d = Decorations::default();
        if let Some(line) = line {
            d.gutter.push(
                super::super::features::GutterMark::new(
                    line,
                    super::super::features::GutterGlyph::Char('☼'),
                    Color::Rgb(242, 177, 11),
                )
                .with_tooltip("Quick fix available: click or press Ctrl+."),
            );
        }
        if let Some((old, _)) = self.lsp.bulb_shown.take()
            && !workspace::same_path(&old, path)
        {
            self.set_decorations(app, &old, BULB_LAYER, Decorations::default());
        }
        self.set_decorations(app, path, BULB_LAYER, d);
        self.lsp.bulb_shown = line.map(|l| (path.to_path_buf(), l));
    }

    /// `path` was scrolled: the inlay hints of the lines shown now, and the rest only when it is not known for
    /// this text.
    pub(super) fn request_viewport(&mut self, app: &mut App, path: &Path) {
        let version = self
            .doc_index(path)
            .map(|i| app[self.docs[i].editor].version());
        let known = |(p, v): &(PathBuf, u64)| p == path && Some(*v) == version;
        if self.lsp.decorated.iter().any(known) {
            self.request_inlay_hints(app, path);
        } else {
            self.request_decorations(app, path);
        }
    }

    /// The inlay hints of the visible lines of `path`.
    fn request_inlay_hints(&mut self, app: &mut App, path: &Path) {
        self.flush_lsp_doc(app, path);
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let editor = self.docs[i].editor;
        let (version, visible) = (app[editor].version(), app[editor].visible_range());
        // A margin above and below so scrolling a little shows hints at once.
        let range = CharRange::new(
            CharPos::new(visible.start.line.saturating_sub(50) as u32, 0),
            CharPos::new((visible.end.line + 50) as u32, 0),
        );
        if self.client_for(path).is_none() {
            return;
        }
        self.lsp
            .cancel_pending(|p| matches!(p, Pending::Inlay { path: q, .. } if q == path));
        let Some(c) = self.client_for(path) else {
            return;
        };
        let id = c.inlay_hints(path, range);
        self.lsp.pending.insert(
            id,
            Pending::Inlay {
                path: path.to_path_buf(),
                version,
            },
        );
    }

    /// Semantic colors and inlay hints (for the visible lines) of `path`.
    pub fn request_decorations(&mut self, app: &mut App, path: &Path) {
        self.flush_lsp_doc(app, path);
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let editor = self.docs[i].editor;
        let version = app[editor].version();
        let published = self.lsp.publishes(path);
        if self.client_for(path).is_none() {
            return;
        }
        self.request_inlay_hints(app, path);
        self.lsp.cancel_pending(|p| {
            matches!(p,
                Pending::Semantic { path: q, .. }
                | Pending::Colors { path: q, .. }
                | Pending::PulledDiagnostics { path: q, .. } if q == path)
        });
        self.lsp.decorated.retain(|(p, _)| p != path);
        self.lsp.decorated.push((path.to_path_buf(), version));
        let Some(c) = self.client_for(path) else {
            return;
        };
        let id = c.semantic_tokens_full(path);
        // A server that answers diagnostics instead of publishing them
        // (TypeScript 7's) is asked whenever the text rests.
        let id3 = (c.pulls_diagnostics() && !published).then(|| c.document_diagnostics(path));
        // Color swatches (CSS, and the style sheets of a page).
        let id4 = c
            .capabilities()
            .is_some_and(|k| k.color_provider.is_some())
            .then(|| c.document_colors(path));
        if let Some(id4) = id4 {
            self.lsp.pending.insert(
                id4,
                Pending::Colors {
                    path: path.to_path_buf(),
                    version,
                },
            );
        }
        self.lsp.pending.insert(
            id,
            Pending::Semantic {
                path: path.to_path_buf(),
                version,
            },
        );
        if let Some(id3) = id3 {
            let sent = self.sent_version(path);
            self.lsp.pending.insert(
                id3,
                Pending::PulledDiagnostics {
                    path: path.to_path_buf(),
                    version: sent,
                },
            );
        }
    }

    pub fn request_highlights(&mut self, app: &mut App, path: &Path) {
        self.flush_lsp_doc(app, path);
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let editor = self.docs[i].editor;
        let (version, caret) = (app[editor].version(), app[editor].caret());
        let Some(c) = self.client_for(path) else {
            return;
        };
        let id = c.document_highlight(path, cp(caret));
        // HTML: the element's start and end tag names, edited together.
        let linked = c
            .capabilities()
            .is_some_and(|k| k.linked_editing_range_provider.is_some())
            .then(|| c.linked_editing_range(path, cp(caret)));
        self.lsp.pending.insert(
            id,
            Pending::Highlights {
                path: path.to_path_buf(),
                version,
            },
        );
        if let Some(id) = linked {
            self.lsp.pending.insert(
                id,
                Pending::LinkedEditing {
                    path: path.to_path_buf(),
                    version,
                },
            );
        }
    }

    /// The caret moved: the status bar shows where, and the occurrences of
    /// the symbol under it are highlighted after a pause.
    pub fn caret_moved(&mut self, app: &mut App, editor: ComponentId) {
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        self.update_code_status(app);
        let path = self.docs[i].path.clone();
        self.lsp.highlight_due = Some((path.clone(), Instant::now() + Duration::from_millis(250)));
        // The light bulb is for the line the caret rests on.
        let line = app[self.docs[i].editor].caret().line;
        if self
            .lsp
            .bulb_shown
            .as_ref()
            .is_some_and(|(p, l)| *l != line || !workspace::same_path(p, &path))
        {
            self.show_light_bulb(app, &path, None);
        }
        if self.settings.features.get("editor.light_bulb") != Some("false") {
            self.lsp.bulb_due = Some((path, line, Instant::now() + Duration::from_millis(400)));
        }
    }
}
