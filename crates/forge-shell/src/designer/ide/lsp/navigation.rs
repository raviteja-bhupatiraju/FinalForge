//! Hover, signatures, definitions, references, rename, formatting, code actions and symbols.

use super::*;

#[cfg(test)]
#[path = "code_action_tests.rs"]
mod code_action_tests;

#[cfg(test)]
#[path = "format_save_tests.rs"]
mod format_save_tests;

impl Ide {
    /// Text was pasted into `editor` (`range` is where it is now): with Format on Paste on, the
    /// language server formats just that range.
    pub fn format_pasted(&mut self, app: &mut App, editor: ComponentId, range: TextRange) {
        if self.settings.features.get("editor.format_on_paste") != Some("true") {
            return;
        }
        let Some(i) = self.doc_of_editor(editor) else {
            return;
        };
        let (e, path) = (self.docs[i].editor, self.docs[i].path.clone());
        if !self.lsp_offers(&path, |k| k.document_range_formatting_provider.is_some()) {
            return;
        }
        self.flush_lsp_doc(app, &path);
        let (version, tab) = (app[e].version(), app[e].tab_width() as u32);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.range_formatting(
            &path,
            CharRange::new(cp(range.start), cp(range.end)),
            tab,
            true,
        );
        self.lsp
            .pending
            .insert(id, Pending::Format { path, version });
    }

    pub fn lsp_hover(&mut self, app: &mut App, editor: ComponentId, pos: TextPos) {
        if self.pkg_hover(app, editor, pos) {
            return;
        }
        let Some(origin) = self.request_origin(app, editor, pos) else {
            return;
        };
        let path = origin.path.clone();
        self.flush_lsp_doc(app, &path);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.hover(&path, cp(pos));
        self.lsp
            .pending
            .retain(|_, p| !matches!(p, Pending::Hover { origin: old } if old.editor == editor));
        self.lsp.pending.insert(id, Pending::Hover { origin });
    }

    pub fn lsp_signature(&mut self, app: &mut App, editor: ComponentId, pos: TextPos) {
        let Some(origin) = self.request_origin(app, editor, pos) else {
            return;
        };
        let path = origin.path.clone();
        self.flush_lsp_doc(app, &path);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.signature_help(&path, cp(pos));
        self.lsp.pending.retain(
            |_, p| !matches!(p, Pending::Signature { origin: old } if old.editor == editor),
        );
        self.lsp.pending.insert(id, Pending::Signature { origin });
    }

    pub fn lsp_definition(
        &mut self,
        app: &mut App,
        editor: ComponentId,
        pos: TextPos,
        toggle: bool,
    ) -> bool {
        let Some(origin) = self.request_origin(app, editor, pos) else {
            return false;
        };
        let path = origin.path.clone();
        self.flush_lsp_doc(app, &path);
        let markup = matches!(self.lsp.lang, "html" | "css");
        let Some(c) = self.client_for(&path) else {
            return false;
        };
        // A page's `href` and `src`, a style sheet's `url()` and `@import`:
        // the file linked (VS Code's document links).
        if markup
            && c.capabilities()
                .is_some_and(|k| k.document_link_provider.is_some())
        {
            let id = c.document_links(&path);
            self.supersede_navigation();
            self.lsp
                .pending
                .insert(id, Pending::Links { origin, toggle });
            return true;
        }
        let id = c.goto_definition(&path, cp(pos));
        self.supersede_navigation();
        self.lsp
            .pending
            .insert(id, Pending::Definition { origin, toggle });
        true
    }

    /// F12 in a code tab: go to the definition under the caret.  False when
    /// there is no server or no word there (F12 then toggles to the form).
    pub fn lsp_definition_at_caret(&mut self, app: &mut App) -> bool {
        let Some(i) = self.active_doc(app) else {
            return false;
        };
        let editor = self.docs[i].editor;
        let pos = app[editor].caret();
        if app[editor].word_range_at(pos).is_none() {
            return false;
        }
        self.lsp_definition(app, editor.id(), pos, true)
    }

    /// The active editor, its file and caret, for the commands below; a
    /// status message when there is no code tab or no server.
    pub fn code_target(
        &mut self,
        app: &mut App,
        what: &str,
    ) -> Option<(Handle<CodeEdit>, PathBuf, TextPos)> {
        let Some(i) = self.active_doc(app) else {
            self.set_status(app, format!("{what} works in a code tab."));
            return None;
        };
        let (editor, path) = (self.docs[i].editor, self.docs[i].path.clone());
        if self.client_for(&path).is_none() {
            let msg = match langs::for_path(&path) {
                Some(l) => match l.server() {
                    Some(s) => format!(
                        "{what} needs {} for this {} file (in a project; Tools > Options > Languages sets where it is).",
                        s.name(),
                        l.name()
                    ),
                    None => format!("{what} needs a language server, and {} has none.", l.name()),
                },
                None => format!("{what} needs a language server for this file."),
            };
            self.set_status(app, msg);
            return None;
        }
        self.flush_lsp_doc(app, &path);
        let pos = app[editor].caret();
        Some((editor, path, pos))
    }

    /// Shift+F12: every reference to the symbol under the caret, in the
    /// Search Results pane.
    pub fn find_references(&mut self, app: &mut App) {
        let Some((editor, path, pos)) = self.code_target(app, "Find All References") else {
            return;
        };
        let word = app[editor]
            .word_range_at(pos)
            .map(|r| app[editor].text_in(r))
            .unwrap_or_default();
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.references(&path, cp(pos), true);
        self.lsp.pending.insert(id, Pending::References { word });
        self.set_status(app, "Finding references...");
    }

    /// Ctrl+F12: the implementations of the trait or type under the caret.
    pub fn goto_implementation(&mut self, app: &mut App) {
        let Some((_, path, pos)) = self.code_target(app, "Go to Implementation") else {
            return;
        };
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.goto_implementation(&path, cp(pos));
        self.lsp.pending.insert(id, Pending::Implementation);
    }

    /// F2: renames the symbol under the caret everywhere.
    pub fn rename_symbol(&mut self, app: &mut App) {
        let Some((editor, path, pos)) = self.code_target(app, "Rename Symbol") else {
            return;
        };
        let word = app[editor]
            .word_range_at(pos)
            .map(|r| app[editor].text_in(r))
            .unwrap_or_default();
        let Some(c) = self.client_for(&path) else {
            return;
        };
        // A server without `prepareRename` (the HTML and CSS servers')
        // renames whatever is under the caret.
        let prepares = c.capabilities().is_none_or(|k| matches!(&k.rename_provider, Some(lt::OneOf::Right(o)) if o.prepare_provider == Some(true)));
        if !prepares {
            self.lsp_response(
                app,
                Pending::PrepareRename { path, pos, word },
                serde_json::json!({ "defaultBehavior": true }),
            );
            return;
        }
        let id = c.prepare_rename(&path, cp(pos));
        self.lsp
            .pending
            .insert(id, Pending::PrepareRename { path, pos, word });
    }

    /// Shift+Alt+F: rustfmt through rust-analyzer.
    pub fn format_document(&mut self, app: &mut App) {
        let Some((editor, path, _)) = self.code_target(app, "Format Document") else {
            return;
        };
        let (version, tab) = (app[editor].version(), app[editor].tab_width() as u32);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.formatting(&path, tab, true);
        self.lsp
            .pending
            .insert(id, Pending::Format { path, version });
    }

    /// Ctrl+K Ctrl+F: formats the selected lines (the whole document
    /// without a selection).
    pub fn format_selection(&mut self, app: &mut App) {
        let Some((editor, path, _)) = self.code_target(app, "Format Selection") else {
            return;
        };
        let sel = app[editor].selection();
        if sel.start == sel.end {
            self.format_document(app);
            return;
        }
        if !self.lsp_offers(&path, |k| k.document_range_formatting_provider.is_some()) {
            self.set_status(
                app,
                "The language server of this file does not format selections.",
            );
            return;
        }
        let (version, tab) = (app[editor].version(), app[editor].tab_width() as u32);
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.range_formatting(&path, CharRange::new(cp(sel.start), cp(sel.end)), tab, true);
        self.lsp
            .pending
            .insert(id, Pending::Format { path, version });
    }

    /// Shift+Alt+Right (`shrink`: Shift+Alt+Left): the selection grows to
    /// the next enclosing syntax node (an attribute, the element, its
    /// parent, ...) through the server's selection ranges, or back.
    pub fn expand_selection(&mut self, app: &mut App, shrink: bool) {
        let what = if shrink {
            "Shrink Selection"
        } else {
            "Expand Selection"
        };
        // No language server for the file: the syntax tree grows the selection.
        let local = self.active_doc(app).and_then(|i| {
            let path = self.docs[i].path.clone();
            self.client_for(&path)
                .is_none()
                .then_some(self.docs[i].editor)
        });
        if let Some(editor) = local {
            if !app[editor].expand_selection_syntax(shrink) {
                self.set_status(app, format!("{what}: no larger syntax node."));
            }
            return;
        }
        let Some((editor, path, pos)) = self.code_target(app, what) else {
            return;
        };
        let sel = app[editor].selection();
        // The selection is no longer the one expanded: start again.
        if self
            .lsp
            .expanded
            .as_ref()
            .is_none_or(|(p, r)| *p != path || *r != sel)
        {
            self.lsp.expand_stack.clear();
            self.lsp.expanded = None;
        }
        if shrink {
            if let Some(r) = self.lsp.expand_stack.pop() {
                app[editor].select(r.start, r.end);
                self.lsp.expanded = Some((path, r));
            } else {
                app[editor].expand_selection_syntax(true);
            }
            return;
        }
        let version = app[editor].version();
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.selection_range(
            &path,
            cp(if sel.start == sel.end { pos } else { sel.start }),
        );
        self.lsp.pending.insert(
            id,
            Pending::SelectionRange {
                path,
                version,
                from: sel,
            },
        );
    }

    /// Opens the target of a document link: a file in a tab (another
    /// program's file with that program), a web address in the browser.
    pub fn open_link(&mut self, app: &mut App, target: &lt::Uri) {
        let allowed =
            self.settings_file.is_some() && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none();
        match crate::lsp::uri_to_path(target).filter(|_| target.as_str().starts_with("file:")) {
            Some(p) if p.is_file() => {
                let text = langs::for_path(&p).is_some()
                    || ccl::extra::CodeLanguage::from_path(&p) != ccl::extra::CodeLanguage::None
                    || code::read_text(&p).is_ok();
                if text {
                    self.open_file(app, &p, None);
                } else if allowed {
                    ccl::utils::open_url(target.as_str());
                }
            }
            Some(p) => self.set_status(app, format!("{} does not exist.", p.display())),
            None if allowed && ccl::utils::open_url(target.as_str()) => {}
            None => self.set_status(app, format!("Link: {}", target.as_str())),
        }
    }

    /// Ctrl+.: the quick fixes and refactorings at the caret.
    pub fn quick_fix(&mut self, app: &mut App) {
        if self.manifest_quick_fix(app) || self.crate_dep_quick_fix(app) || self.pkg_quick_fix(app)
        {
            return;
        }
        // Local providers (features.rs quickfix) work without a language server.
        let no_server = self
            .active_path(app)
            .is_some_and(|p| self.client_for(&p).is_none());
        if no_server && self.has_local_actions(app) {
            return self.show_quick_fixes(app, Vec::new());
        }
        let Some((editor, path, pos)) = self.code_target(app, "Quick Fix") else {
            return;
        };
        let sel = app[editor].selection();
        let range = if sel.start == sel.end {
            CharRange::new(cp(pos), cp(pos))
        } else {
            CharRange::new(cp(sel.start), cp(sel.end))
        };
        // The diagnostics touching the range go along, for their fixes.
        let diags: Vec<lt::Diagnostic> = self
            .lsp
            .diagnostics
            .iter()
            .filter(|(p, _)| workspace::same_path(p, &path))
            .flat_map(|(_, d)| d.iter().cloned())
            .filter(|d| {
                (d.range.start.line as usize) <= sel.end.line
                    && (d.range.end.line as usize) >= sel.start.line
            })
            .collect();
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.code_actions(&path, range, diags);
        self.lsp.pending.insert(id, Pending::CodeActions);
    }

    /// Shift+Ctrl+O: a symbol of the active file.
    pub fn goto_symbol(&mut self, app: &mut App) {
        let Some((_, path, _)) = self.code_target(app, "Go to Symbol") else {
            return;
        };
        let Some(c) = self.client_for(&path) else {
            return;
        };
        let id = c.document_symbols(&path);
        self.lsp
            .pending
            .insert(id, Pending::DocumentSymbols { path });
    }

    /// Ctrl+T: a symbol anywhere in the workspace.
    pub fn workspace_symbol(&mut self, app: &mut App) {
        if !self.lsp.is_running() {
            self.set_status(
                app,
                "Go to Symbol in Workspace needs rust-analyzer (a Cargo project).",
            );
            return;
        }
        let initial = self
            .active_editor(app)
            .and_then(|e| {
                app[e]
                    .word_range_at(app[e].caret())
                    .map(|r| app[e].text_in(r))
            })
            .unwrap_or_default();
        let Some(query) = input_dialog(
            app,
            "Go to Symbol in Workspace",
            "Symbol name (fuzzy):",
            &initial,
        ) else {
            return;
        };
        let Some(c) = self.lsp.client.as_mut() else {
            return;
        };
        let id = c.workspace_symbols(query.trim());
        self.lsp.pending.insert(id, Pending::WorkspaceSymbols);
    }

    pub fn run_code_action(&mut self, app: &mut App, action: lt::CodeActionOrCommand) {
        match action {
            lt::CodeActionOrCommand::Command(cmd) => self.execute_server_command(cmd),
            lt::CodeActionOrCommand::CodeAction(a) => {
                if let Some(disabled) = &a.disabled {
                    self.set_status(app, format!("{}: {}", a.title, disabled.reason));
                    return;
                }
                if let Some(edit) = &a.edit {
                    if !self.apply_workspace_edit(app, edit) {
                        return;
                    }
                    if let Some(cmd) = a.command {
                        self.execute_server_command(cmd);
                    }
                } else if a.data.is_some() {
                    // rust-analyzer computes the edit on demand.
                    let versions = self.doc_versions(app);
                    if let Some(c) = self.lsp.client.as_mut() {
                        let id = c.request::<req::CodeActionResolveRequest>(a);
                        self.lsp
                            .pending
                            .insert(id, Pending::ResolveAction { versions });
                    }
                } else if let Some(cmd) = a.command {
                    self.execute_server_command(cmd);
                }
            }
        }
    }

    pub fn execute_server_command(&mut self, cmd: lt::Command) {
        if let Some(c) = self.lsp.client.as_mut() {
            let params = lt::ExecuteCommandParams {
                command: cmd.command,
                arguments: cmd.arguments.unwrap_or_default(),
                work_done_progress_params: Default::default(),
            };
            let id = c.request::<req::ExecuteCommand>(params);
            self.lsp.pending.insert(id, Pending::Other);
        }
    }

    /// Applies a server edit: files are opened in tabs (left unsaved, as
    /// VS Code does) and edited as one undo step each.  Returns whether all
    /// of it applied.
    pub fn apply_workspace_edit(&mut self, app: &mut App, edit: &lt::WorkspaceEdit) -> bool {
        // The client's version of an open file must be its editor's before the
        // versions of the edit are checked (an edit typed a moment ago is not
        // synced yet).
        for (path, _) in edit_counts(edit) {
            self.sync_lsp_doc_now(app, &path);
        }
        let plan = crate::refactor::plan::Plan::from_workspace_edit("Language server edit", edit);
        let encoding = self
            .lsp
            .client
            .as_ref()
            .map_or(crate::lsp::Encoding::Utf16, LspClient::position_encoding);
        match crate::refactor::txn::apply(&plan, &mut IdeBuffers { ide: self, app }, encoding) {
            Ok(_) => true,
            Err(error) => {
                self.set_status(app, error.to_string());
                false
            }
        }
    }

    /// The versions of the open documents: what an answer that edits them
    /// must still find (LSPDBG-07).
    pub fn doc_versions(&self, app: &App) -> Vec<(PathBuf, u64)> {
        self.docs
            .iter()
            .map(|d| (d.path.clone(), app[d.editor].version()))
            .collect()
    }

    /// Whether `edit` touches a document that changed since `versions` was
    /// taken.
    pub fn edit_is_stale(
        &self,
        app: &App,
        versions: &[(PathBuf, u64)],
        edit: &lt::WorkspaceEdit,
    ) -> bool {
        edit_counts(edit).iter().any(|(path, _)| {
            let Some(i) = self.doc_index(path) else {
                return false;
            };
            versions
                .iter()
                .find(|(p, _)| workspace::same_path(p, path))
                .is_some_and(|(_, v)| *v != app[self.docs[i].editor].version())
        })
    }

    /// A file created, renamed or deleted by a refactoring.
    pub fn resource_op(&mut self, app: &mut App, op: &lt::ResourceOp) -> bool {
        match op {
            lt::ResourceOp::Create(c) => {
                let Some(p) = crate::lsp::uri_to_path(&c.uri) else {
                    return false;
                };
                let overwrite = c.options.as_ref().and_then(|o| o.overwrite) == Some(true);
                if p.exists() && !overwrite {
                    return c.options.as_ref().and_then(|o| o.ignore_if_exists) == Some(true);
                }
                if let Some(dir) = p.parent()
                    && std::fs::create_dir_all(dir).is_err()
                {
                    return false;
                }
                if ccl::fsutil::write_atomic(&p, "").is_err() {
                    return false;
                }
                if self.doc_index(&p).is_some() {
                    self.reload_doc(app, &p);
                }
                true
            }
            lt::ResourceOp::Rename(r) => {
                let (Some(from), Some(to)) = (
                    crate::lsp::uri_to_path(&r.old_uri),
                    crate::lsp::uri_to_path(&r.new_uri),
                ) else {
                    return false;
                };
                if from == to {
                    return true;
                }
                let same_path = workspace::same_path(&from, &to);
                let overwrite = r.options.as_ref().and_then(|o| o.overwrite) == Some(true);
                if to.exists() && !same_path && !overwrite {
                    if r.options.as_ref().and_then(|o| o.ignore_if_exists) == Some(true) {
                        return true;
                    }
                    self.set_status(
                        app,
                        format!("{} exists already: not renamed.", to.display()),
                    );
                    return false;
                }
                let source_open = self.doc_index(&from).is_some();
                if let Some(i) = self.doc_index(&from)
                    && !self.save_doc(app, i)
                {
                    return false;
                }
                if let Some(dir) = to.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let moved = match std::fs::rename(&from, &to) {
                    Ok(()) => true,
                    Err(e) => {
                        let msg = io_message("rename", &from, &e);
                        self.set_status(app, msg);
                        false
                    }
                };
                if moved {
                    if source_open && !same_path {
                        for i in self.doc_tabs_of(&to).into_iter().rev() {
                            self.close_doc(app, i, false);
                        }
                    } else if !same_path && self.doc_index(&to).is_some() {
                        self.reload_doc(app, &to);
                    }
                    self.files_moved(app, &[(from.clone(), to.clone())]);
                    self.refresh_explorer_soon(app);
                }
                moved
            }
            lt::ResourceOp::Delete(d) => {
                let Some(p) = crate::lsp::uri_to_path(&d.uri) else {
                    return false;
                };
                // Into the project trash (undoable), never a hard delete on a server's say-so.
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let rel = self.relative_to_project(&p);
                let slot = project_tree::trash_dir()
                    .join(format!("lsp-{}", std::process::id()))
                    .join(format!("{}-{name}", self.project_undo.len()));
                // `project_op` reports a failed move in the status line.
                let moved = self.project_op(
                    app,
                    project_tree::FileOp {
                        label: format!("Delete {rel}"),
                        moves: vec![(p, slot)],
                    },
                    false,
                );
                self.refresh_explorer_soon(app);
                moved
            }
        }
    }

    /// LSP locations as files and editor positions.
    pub fn locations(&self, locs: Vec<lt::Location>) -> Vec<(PathBuf, TextPos)> {
        let Some(c) = self.lsp.client.as_ref() else {
            return Vec::new();
        };
        locs.into_iter()
            .filter_map(|l| {
                let p = crate::lsp::uri_to_path(&l.uri)?;
                let pos = tp(c.from_lsp(&p, l.range.start));
                Some((p, pos))
            })
            .collect()
    }

    /// Several locations (references, implementations) in the Search
    /// Results pane.
    pub fn show_locations(
        &mut self,
        app: &mut App,
        title: &str,
        locations: Vec<(PathBuf, TextPos)>,
    ) {
        let root = self.project_root.clone().unwrap_or_default();
        // A file that is not open is read once, however many hits it has.
        let mut files: HashMap<PathBuf, Vec<String>> = HashMap::new();
        let hits: Vec<SearchHit> = locations
            .into_iter()
            .map(|(path, pos)| {
                let line_text = match self.doc_index(&path) {
                    Some(i) => app[self.docs[i].editor].line_text(pos.line),
                    None => files
                        .entry(path.clone())
                        .or_insert_with(|| {
                            code::read_text(&path)
                                .map(|(t, _)| t.lines().map(str::to_string).collect())
                                .unwrap_or_default()
                        })
                        .get(pos.line)
                        .cloned()
                        .unwrap_or_default(),
                };
                SearchHit {
                    path,
                    line: pos.line + 1,
                    column: pos.col + 1,
                    len: 0,
                    line_text,
                }
            })
            .collect();
        self.show_search_results(app, title, &root, hits);
    }
}
