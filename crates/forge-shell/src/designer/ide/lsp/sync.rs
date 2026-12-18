//! Document sync with the server (open, edit, save, close) and the diagnostics applied to the editors.

use super::*;

fn sync_craw_rust_session(session: &mut LspState, project: &Path, path: &Path, text: Option<&str>) {
    sync_craw_rust_event(session, project, path, text, false);
}

fn sync_craw_rust_event(
    session: &mut LspState,
    project: &Path,
    path: &Path,
    text: Option<&str>,
    saved: bool,
) {
    if session.lang != "craw"
        || !session
            .root
            .as_deref()
            .is_some_and(|root| workspace::same_path(root, project))
    {
        return;
    }
    if let Some(client) = session.client.as_mut().filter(|c| c.is_running()) {
        match text {
            Some(text) => {
                client.did_open(path, "rust", text);
                if saved {
                    client.did_save(path, text);
                }
            }
            None => client.did_close(path),
        }
    }
}

/// `path` is due once it has been left alone for [`REFRESH_DELAY`].
fn schedule(list: &mut Vec<(PathBuf, Instant)>, path: &Path) {
    let due = Instant::now() + REFRESH_DELAY;
    match list.iter_mut().find(|(p, _)| p == path) {
        Some(e) => e.1 = due,
        None => list.push((path.to_path_buf(), due)),
    }
}

/// Takes the paths of `list` that are due at `now`.
fn take_due(list: &mut Vec<(PathBuf, Instant)>, now: Instant) -> Vec<PathBuf> {
    list.extract_if(.., |(_, t)| *t <= now)
        .map(|(p, _)| p)
        .collect()
}

impl Ide {
    /// LSPDBG-14: true when some session is a running Craw server; plain Rust projects skip the helper sync.
    fn has_craw_session(&self) -> bool {
        std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .any(|s| s.lang == "craw" && s.client.as_ref().is_some_and(|c| c.is_running()))
    }

    fn sync_craw_rust_doc(&mut self, path: &Path, text: Option<&str>) {
        self.sync_craw_rust_doc_event(path, text, false);
    }

    fn sync_craw_rust_doc_event(&mut self, path: &Path, text: Option<&str>, saved: bool) {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        {
            return;
        }
        if !self.has_craw_session() {
            return;
        }
        let Some((project, language)) = langs::find_project(path) else {
            return;
        };
        if language.id() != "craw" {
            return;
        }
        for session in std::iter::once(&mut self.lsp).chain(self.lsp_parked.iter_mut()) {
            if saved {
                sync_craw_rust_event(session, &project, path, text, true);
            } else {
                sync_craw_rust_session(session, &project, path, text);
            }
        }
    }

    pub(super) fn sync_craw_rust_documents(&mut self, app: &App) {
        if self.lsp.lang != "craw" {
            return;
        }
        for i in 0..self.docs.len() {
            let path = self.docs[i].path.clone();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
            {
                continue;
            }
            let text = app[self.docs[i].editor].text();
            self.sync_craw_rust_doc(&path, Some(&text));
        }
    }

    // ---- documents --------------------------------------------------------------

    /// A document opened: its editor's requests are wired to the server.
    pub fn doc_opened(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        if let Some(l) = self.other_session(&path) {
            // The hooks are the same; the document goes to its language's
            // server.
            self.with_session(app, l, &path, |ide, app| ide.doc_opened(app, i));
            return;
        }
        let me = self.me();
        let editor = self.docs[i].editor;
        {
            let e = &mut app[editor];
            hook(&mut e.on_completion_request, me, |ide, app, sid, a| {
                ide.lsp_complete(app, sid, a.pos, a.trigger)
            });
            hook(&mut e.on_completion_selected, me, |ide, app, sid, tag| {
                ide.lsp_resolve(app, sid, tag)
            });
            hook(&mut e.on_completion_accepted, me, |ide, app, sid, _| {
                ide.after_completion(app, sid)
            });
            hook(&mut e.on_char_typed, me, |ide, app, sid, a| {
                ide.char_typed(app, sid, a)
            });
            hook(&mut e.on_hover_request, me, |ide, app, sid, pos| {
                ide.lsp_hover(app, sid, pos)
            });
            hook(&mut e.on_signature_request, me, |ide, app, sid, a| {
                ide.lsp_signature(app, sid, a.pos)
            });
            hook(&mut e.on_definition_request, me, |ide, app, sid, pos| {
                ide.lsp_definition(app, sid, pos, false);
            });
            hook(&mut e.on_caret_moved, me, |ide, app, sid, _| {
                ide.caret_moved(app, sid)
            });
            hook(&mut e.on_viewport_changed, me, |ide, _, sid, _| {
                if let Some(i) = ide.doc_of_editor(sid) {
                    let path = ide.docs[i].path.clone();
                    schedule(&mut ide.lsp.viewport_due, &path);
                }
            });
        }
        self.announce_doc(app, i);
        self.apply_diagnostics(app, i);
    }

    pub fn announce_doc(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        // Large File Mode: the language server never gets the file.
        if crate::designer::ide::features::largefile::is_large(&path) {
            return;
        }
        let text = app[self.docs[i].editor].text();
        self.sync_craw_rust_doc(&path, Some(&text));
        let language_id = self.lsp.language().lsp_language_id(&path);
        if let Some(c) = self.client_for(&path) {
            if !c.is_open(&path) {
                c.did_open(&path, language_id, &text);
            }
            let id = c.folding_ranges(&path);
            self.lsp
                .pending
                .insert(id, Pending::Folding { path: path.clone() });
            self.schedule_refresh(&path);
            self.announce_to_companion(&path, &text);
            self.set_completion_triggers(app, i);
        }
    }

    /// Opens `path` at the companion server, when it serves the file.
    pub(super) fn announce_to_companion(&mut self, path: &Path, text: &str) {
        let language_id = self.lsp.language().lsp_language_id(path);
        if let Some(c) = self.companion_for(path)
            && !c.is_open(path)
        {
            c.did_open(path, language_id, text);
        }
    }

    /// Sends the server the current text of every open file of the session's language again.
    pub fn resend_open_texts(&mut self, app: &mut App) {
        let lang = self.lsp.lang;
        for i in 0..self.docs.len() {
            let path = self.docs[i].path.clone();
            if !langs::for_path(&path).is_some_and(|l| l.id() == lang) {
                continue;
            }
            self.lsp.edit_due.retain(|(p, _)| *p != path);
            let text = app[self.docs[i].editor].text();
            if let Some(c) = self.client_for(&path)
                && c.is_open(&path)
            {
                c.did_change(&path, &text);
            }
        }
    }

    pub fn doc_edited(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        if crate::designer::ide::features::largefile::is_large(&path) {
            return;
        }
        if let Some(l) = self.other_session(&path) {
            self.with_session(app, l, &path, |ide, app| ide.doc_edited(app, i));
            return;
        }
        if self.has_craw_session()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
        {
            let text = app[self.docs[i].editor].text();
            self.sync_craw_rust_doc(&path, Some(&text));
        }
        // Other files' colors and diagnostics may follow from this one.
        self.lsp.decorated.clear();
        // Only marked: the text goes to the server at most every SYNC_DELAY, or before the next request.
        if self.client_for(&path).is_some() {
            if !self.lsp.edit_due.iter().any(|(p, _)| *p == path) {
                self.lsp
                    .edit_due
                    .push((path.clone(), Instant::now() + SYNC_DELAY));
            }
            self.schedule_refresh(&path);
        }
    }

    /// Sends the server the edits of `path` still held back, so a request about it is answered
    /// for the text as it is now.
    pub fn flush_lsp_doc(&mut self, app: &mut App, path: &Path) {
        if self.lsp.edit_due.is_empty() && self.lsp_parked.iter().all(|s| s.edit_due.is_empty()) {
            return;
        }
        if let Some(l) = self.other_session(path) {
            let p = path.to_path_buf();
            self.with_session(app, l, path, |ide, app| ide.flush_lsp_doc(app, &p));
            return;
        }
        let Some(k) = self.lsp.edit_due.iter().position(|(p, _)| p == path) else {
            return;
        };
        self.lsp.edit_due.swap_remove(k);
        let Some(i) = self.doc_index(path) else {
            return;
        };
        let text = app[self.docs[i].editor].text();
        if let Some(c) = self.client_for(path) {
            c.did_change(path, &text);
        }
        if let Some(c) = self.companion_for(path) {
            c.did_change(path, &text);
        }
    }

    /// Sends the server the CURRENT text of `path`'s editor, whether or not an edit was marked
    /// due (an edit not yet reported through `doc_edited` is not in `edit_due`, so `flush_lsp_doc`
    /// would miss it).  Requests whose answer is applied to the buffer later (format on save)
    /// need this: the server must answer for exactly the text the editor holds.  Returns that
    /// text, `None` when the file has no open editor.
    pub fn sync_lsp_doc_now(&mut self, app: &mut App, path: &Path) -> Option<String> {
        let i = self.doc_index(path)?;
        let text = app[self.docs[i].editor].text();
        if crate::designer::ide::features::largefile::is_large(path) {
            return Some(text);
        }
        self.lsp.edit_due.retain(|(p, _)| p != path);
        if let Some(c) = self.client_for(path) {
            c.did_change(path, &text);
        }
        if let Some(c) = self.companion_for(path) {
            c.did_change(path, &text);
        }
        Some(text)
    }

    pub fn before_save(&mut self, app: &mut App, i: usize) {
        // Fix all and organize imports on save (options of the quickfix feature), then format.
        self.source_actions_before_save(app, i);
        self.format_before_save(app, i);
        // Then the tidying of Files' save options.
        self.files_before_save(app, i);
    }

    pub fn doc_saved(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        if crate::designer::ide::features::largefile::is_large(&path) {
            return;
        }
        // A saved project file of Haskell (the package, `hie.yaml`): HLS reloads the project when it hears of the change.
        if matches!(
            path.file_name().and_then(|n| n.to_str()),
            Some("hie.yaml" | "cabal.project" | "stack.yaml" | "package.yaml")
        ) || path.extension().is_some_and(|e| e == "cabal")
        {
            self.lsp_files_changed(&[(path.clone(), lt::FileChangeType::CHANGED)]);
        }
        if let Some(l) = self.other_session(&path) {
            self.with_session(app, l, &path, |ide, app| ide.doc_saved(app, i));
            return;
        }
        let editor = self.docs[i].editor;
        self.sync_craw_rust_doc_event(&path, Some(&app[editor].text()), true);
        self.lsp.edit_due.retain(|(p, _)| *p != path);
        self.lsp.decorated.clear();
        if let Some(c) = self.client_for(&path) {
            // rust-analyzer runs `cargo check` on save: fresh diagnostics.
            c.did_save(&path, &app[editor].text());
        }
        if let Some(c) = self.companion_for(&path) {
            c.did_save(&path, &app[editor].text());
        }
    }

    pub fn doc_closing(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        if let Some(l) = self.other_session(&path) {
            self.with_session(app, l, &path, |ide, app| ide.doc_closing(app, i));
            return;
        }
        self.sync_craw_rust_doc(&path, None);
        if let Some(c) = self.client_for(&path) {
            c.did_close(&path);
        }
        if let Some(c) = self.companion_for(&path) {
            c.did_close(&path);
        }
        self.lsp.refresh_due.retain(|(p, _)| *p != path);
        self.lsp.viewport_due.retain(|(p, _)| *p != path);
        self.lsp.decorated.retain(|(p, _)| *p != path);
        self.lsp.edit_due.retain(|(p, _)| *p != path);
    }

    /// Files changed outside the IDE: every running language server hears
    /// of those it does not have open, so its diagnostics follow.
    pub fn lsp_files_changed(&mut self, changes: &[(PathBuf, lt::FileChangeType)]) {
        for s in std::iter::once(&mut self.lsp).chain(self.lsp_parked.iter_mut()) {
            if let Some(c) = s.client.as_mut().filter(|c| c.is_running()) {
                c.did_change_watched_files(changes);
                s.decorated.clear();
            }
        }
    }

    /// Semantic colors and inlay hints are asked for again (a setting about them changed).
    pub fn refresh_all_decorations(&mut self) {
        let paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        for p in paths {
            self.schedule_refresh(&p);
        }
    }

    pub fn schedule_refresh(&mut self, path: &Path) {
        schedule(&mut self.lsp.refresh_due, path);
    }

    /// Called on every idle tick: asks every session for what is due.
    pub fn lsp_idle(&mut self, app: &mut App) {
        self.rfm_lint_idle(app);
        self.explorer_walk_idle(app);
        self.analyzer_idle(app);
        for i in 0..self.lsp_parked.len() {
            if self.lsp_parked[i].client.is_some() {
                std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
                self.session_idle(app);
                std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
            }
        }
        self.session_idle(app);
    }

    pub fn session_idle(&mut self, app: &mut App) {
        // Messages a skipped poll left behind.
        self.lsp_poll(app);
        self.lsp_watchdog(app);
        let now = Instant::now();
        let edits: Vec<PathBuf> = self
            .lsp
            .edit_due
            .iter()
            .filter(|(_, t)| *t <= now)
            .map(|(p, _)| p.clone())
            .collect();
        for path in edits {
            self.flush_lsp_doc(app, &path);
        }
        for path in take_due(&mut self.lsp.refresh_due, now) {
            self.lsp.viewport_due.retain(|(p, _)| *p != path);
            self.request_decorations(app, &path);
        }
        for path in take_due(&mut self.lsp.viewport_due, now) {
            // Everything is asked for soon anyway.
            if !self.lsp.refresh_due.iter().any(|(p, _)| *p == path) {
                self.request_viewport(app, &path);
            }
        }
        if let Some((path, t)) = self.lsp.highlight_due.clone()
            && t <= now
        {
            self.lsp.highlight_due = None;
            self.request_highlights(app, &path);
        }
        if let Some((path, line, t)) = self.lsp.bulb_due.clone()
            && t <= now
        {
            self.lsp.bulb_due = None;
            self.request_light_bulb(app, &path, line);
        }
    }

    // ---- diagnostics --------------------------------------------------------------------

    /// LSPDBG-22: a server that stays down will never clear its squiggles and Problems rows: drop them.
    /// Call with `self.lsp.client` already `None`.
    pub(super) fn drop_stale_diagnostics(&mut self, app: &mut App) {
        self.lsp.published.clear();
        let stale = std::mem::take(&mut self.lsp.diagnostics);
        if stale.is_empty() {
            return;
        }
        for i in 0..self.docs.len() {
            if stale.iter().any(|(p, _)| *p == self.docs[i].path) {
                self.apply_diagnostics(app, i);
            }
        }
        self.show_problems(app);
    }

    /// The server's diagnostics for document `i`, as squiggles.
    pub fn apply_diagnostics(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        let editor = self.docs[i].editor;
        // The manifest linter's squiggles are not the server's: they stay.
        let own: Vec<EditorDiagnostic> = app[editor]
            .diagnostics()
            .iter()
            .filter(|d| super::super::features::manifest_lint::is_manifest_diagnostic(d))
            .cloned()
            .collect();
        let Some(c) = self.lsp.client.as_ref() else {
            let checker = self.checker_diagnostics(&path, &own);
            app[editor].set_diagnostics(own.into_iter().chain(checker).collect());
            self.borrow_diagnostics_applied(app, i);
            return;
        };
        // The target's spelling is normalized once (as `workspace::same_path` does), not per file.
        let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
        let target = cfg!(windows).then(|| norm(&path));
        let diags: Vec<EditorDiagnostic> = self
            .lsp
            .diagnostics
            .iter()
            .filter(|(p, _)| match &target {
                Some(t) => norm(p) == *t,
                None => *p == path,
            })
            .flat_map(|(_, d)| d.iter())
            .map(|d| editor_diagnostic(d, &path, &|p, r| tr(c.from_lsp_range(p, r))))
            .collect();
        let checker = self.checker_diagnostics(&path, &diags);
        app[editor].set_diagnostics(diags.into_iter().chain(own).chain(checker).collect());
        self.borrow_diagnostics_applied(app, i);
    }

    /// The project analysis' findings (replacing the last ones), shown in the open editors.
    pub fn set_checker_findings(
        &mut self,
        app: &mut App,
        findings: Vec<(PathBuf, EditorDiagnostic)>,
    ) {
        self.lsp.checker_findings = findings;
        for i in 0..self.docs.len() {
            self.apply_diagnostics(app, i);
        }
    }

    /// An edit makes the analysis' findings of `path` stale: its editors stop showing them.
    pub fn drop_checker_findings(&mut self, app: &mut App, path: &Path) {
        if !self
            .lsp
            .checker_findings
            .iter()
            .any(|(p, _)| workspace::same_path(p, path))
        {
            return;
        }
        self.lsp
            .checker_findings
            .retain(|(p, _)| !workspace::same_path(p, path));
        for i in self.doc_tabs_of(path) {
            self.apply_diagnostics(app, i);
        }
    }

    /// What the project analysis (`cargo check`) found in `path` and `shown` does not already show: the
    /// squiggles and the borrow explainer come from both sources.
    fn checker_diagnostics(
        &self,
        path: &Path,
        shown: &[EditorDiagnostic],
    ) -> Vec<EditorDiagnostic> {
        self.lsp
            .checker_findings
            .iter()
            .filter(|(p, _)| workspace::same_path(p, path))
            .map(|(_, d)| d.clone())
            .filter(|d| {
                !shown.iter().any(|s| {
                    s.range.start.line == d.range.start.line
                        && (s.code == d.code || s.message == d.message)
                })
            })
            .collect()
    }
}

/// An LSP diagnostic of `path` as the editor shows it, with its related locations (`file: None` for those in `path`
/// itself, whose ranges then follow edits); `conv` turns an LSP range of a file into editor columns.
pub(super) fn editor_diagnostic(
    d: &lt::Diagnostic,
    path: &Path,
    conv: &dyn Fn(&Path, lt::Range) -> TextRange,
) -> EditorDiagnostic {
    EditorDiagnostic {
        range: conv(path, d.range),
        severity: severity(d.severity),
        message: d.message.clone(),
        source: d.source.clone(),
        code: code_text(&d.code),
        related: crate::lsp::related_locations(d)
            .into_iter()
            .map(|l| {
                let range = conv(&l.path, l.range);
                let file = (!workspace::same_path(&l.path, path)).then_some(l.path);
                ccl::extra::RelatedInfo {
                    file,
                    range,
                    message: l.message,
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod craw_rust_sync_tests {
    use super::*;

    fn session(language: &'static str, root: &Path) -> LspState {
        let mut session = LspState::new(language, 0);
        session.root = Some(root.to_path_buf());
        session.client = Some(LspClient::with_streams(
            Box::new(std::io::Cursor::new(Vec::<u8>::new())),
            Box::new(std::io::sink()),
            root,
            crate::lsp::ServerSettings::default(),
            Box::new(|| {}),
        ));
        session
    }

    #[test]
    fn helper_buffers_open_change_and_close_in_the_craw_session() {
        let root = Path::new("/projects/craw");
        let path = root.join("src/rust/helpers.rs");
        let mut session = session("craw", root);
        sync_craw_rust_session(&mut session, root, &path, Some("pub fn f() {}"));
        assert_eq!(session.client.as_ref().unwrap().version(&path), Some(1));
        sync_craw_rust_session(&mut session, root, &path, Some("pub fn f() -> i64 { 1 }"));
        assert_eq!(session.client.as_ref().unwrap().version(&path), Some(2));
        sync_craw_rust_session(&mut session, root, &path, None);
        assert!(!session.client.as_ref().unwrap().is_open(&path));
    }

    #[test]
    fn helper_buffers_do_not_leak_to_other_roots_or_languages() {
        let root = Path::new("/projects/craw");
        let path = root.join("src/rust/helpers.rs");
        for (language, target) in [("craw", Path::new("/projects/other")), ("rust", root)] {
            let mut session = session(language, target);
            sync_craw_rust_session(&mut session, root, &path, Some("pub fn f() {}"));
            assert!(!session.client.as_ref().unwrap().is_open(&path));
        }
    }
}
