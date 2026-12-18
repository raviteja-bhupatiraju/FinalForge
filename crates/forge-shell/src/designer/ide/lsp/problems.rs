//! The Problems list and the quick fixes of one problem.

use super::*;

/// The editor position of diagnostic `n` of `path`: the one converted when it arrived.
fn start_of(state: &LspState, path: &Path, n: usize, d: &lt::Diagnostic) -> TextPos {
    if let Some(p) = state.diag_starts.get(path).and_then(|v| v.get(n)) {
        return *p;
    }
    state
        .client
        .as_ref()
        .map(|c| tp(c.from_lsp(path, d.range.start)))
        .unwrap_or_default()
}

impl Ide {
    /// Counts the Problems updates of every session (it only grows).
    pub fn problems_generation(&self) -> u64 {
        std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .map(|s| s.problems_gen)
            .sum()
    }

    /// Every diagnostic of every session (hints included).
    pub fn problem_list(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        for state in std::iter::once(&self.lsp).chain(self.lsp_parked.iter()) {
            for (path, diags) in &state.diagnostics {
                for (n, d) in diags.iter().enumerate() {
                    let rank = match d.severity {
                        Some(lt::DiagnosticSeverity::WARNING) => 1,
                        Some(lt::DiagnosticSeverity::INFORMATION) => 2,
                        Some(lt::DiagnosticSeverity::HINT) => 3,
                        _ => 0,
                    };
                    let pos = start_of(state, path, n, d);
                    out.push(Problem {
                        path: path.clone(),
                        pos,
                        rank,
                        message: d.message.clone(),
                        code: code_text(&d.code),
                        source: d
                            .source
                            .clone()
                            .unwrap_or_else(|| state.server_name().into()),
                        lsp: Some(d.clone()),
                        detail: None,
                    });
                }
            }
        }
        out
    }

    /// The quick fixes of one problem (the Quick Fix pick, as Ctrl+.).
    pub fn quick_fix_problem(&mut self, app: &mut App, p: &Problem) {
        if self.manifest_quick_fix_problem(app, p) || self.crate_dep_quick_fix_problem(app, p) {
            return;
        }
        let Some(d) = p.lsp.clone() else {
            self.set_status(
                app,
                "Quick fixes come from the language server; this is a build message.",
            );
            return;
        };
        let path = p.path.clone();
        self.flush_lsp_doc(app, &path);
        let Some(c) = self.client_for(&path) else {
            self.set_status(app, "Quick fixes need the language server of this file.");
            return;
        };
        let range = c.from_lsp_range(&path, d.range);
        let id = c.code_actions(&path, range, vec![d]);
        self.lsp.pending.insert(id, Pending::CodeActions);
        self.set_status(app, "Asking for quick fixes...");
    }

    /// The Problems pane: every diagnostic of the project, errors first.
    pub fn show_problems(&mut self, app: &mut App) {
        // Every session's: the project language's and the others'.
        let root = self.project_root.clone().unwrap_or_default();
        let mut all: Vec<(u8, PathBuf, TextPos, String)> = Vec::new();
        for (state, (path, diags)) in std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .flat_map(|s| s.diagnostics.iter().map(move |d| (s, d)))
        {
            for (n, d) in diags.iter().enumerate() {
                let rank = match d.severity {
                    Some(lt::DiagnosticSeverity::WARNING) => 1,
                    Some(lt::DiagnosticSeverity::INFORMATION) => 2,
                    Some(lt::DiagnosticSeverity::HINT) => 3,
                    _ => 0,
                };
                // Hints (unused code fading and the like) stay in the editor.
                if rank == 3 {
                    continue;
                }
                let pos = start_of(state, path, n, d);
                let code = code_text(&d.code)
                    .map(|c| format!("{c} "))
                    .unwrap_or_default();
                let source = d
                    .source
                    .clone()
                    .unwrap_or_else(|| state.server_name().into());
                let first = d.message.lines().next().unwrap_or_default();
                let text = format!(
                    "[{source} {}] {}({},{}): {code}{first}",
                    severity_name(d.severity),
                    workspace::relative(&root, path),
                    pos.line + 1,
                    pos.col + 1
                );
                all.push((rank, path.clone(), pos, text));
            }
        }
        self.lsp.problems_gen += 1;
        all.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        let (errors, warnings) = (
            all.iter().filter(|a| a.0 == 0).count(),
            all.iter().filter(|a| a.0 == 1).count(),
        );
        self.problem_targets = all.iter().map(|a| Some((a.1.clone(), a.2))).collect();
        let images: Vec<i32> = all.iter().map(|a| self.name_image(&a.1)).collect();
        let rows: Vec<String> = all.into_iter().map(|a| a.3).collect();
        if let Some(lb) = self.problems {
            app[lb].items_mut().set_from_vec(rows);
            app[lb].images = self.file_icons;
            app[lb].set_item_images(images);
        }
        if let (Some(pc), Some(page)) = (self.bottom_pages, self.problems_page) {
            let _ = pc;
            let caption = if errors + warnings == 0 {
                "Problems".to_string()
            } else {
                format!("Problems ({errors} \u{2716} {warnings} \u{26A0})")
            };
            if let Some(t) = app.get_mut::<TabSheet>(page) {
                t.set_caption(caption);
            }
        }
    }

    /// Double click in Problems: the code at the problem.
    pub fn open_problem(&mut self, app: &mut App, index: i32) {
        let Some(Some((path, pos))) = usize::try_from(index)
            .ok()
            .and_then(|i| self.problem_targets.get(i).cloned())
        else {
            return;
        };
        self.open_file(app, &path, Some(pos));
    }
}
