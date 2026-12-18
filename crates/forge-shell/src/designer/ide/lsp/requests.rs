//! Requests of features and the request plumbing (replies, answers, capabilities).

use super::*;

/// How long a wait on the language server goes on before the wait cursor shows.
const WAIT_CURSOR_AFTER: Duration = Duration::from_millis(250);

impl Ide {
    /// Sends a feature's request to the server for `path` (`send` makes
    /// it); `reply` gets the answer.  False when no server serves `path`.
    pub fn lsp_request_for(
        &mut self,
        app: &mut App,
        path: &Path,
        send: impl FnOnce(&mut LspClient) -> RequestId,
        reply: LspReply,
    ) -> bool {
        // Another language's file: its own session.
        if let Some(l) = self.other_session(path) {
            let mut sent = false;
            let p = path.to_path_buf();
            self.with_session(app, l, path, |ide, app| {
                sent = ide.lsp_request_for(app, &p, send, reply)
            });
            return sent;
        }
        self.flush_lsp_doc(app, path);
        let Some(c) = self.client_for(path) else {
            return false;
        };
        let id = send(c);
        self.lsp.pending.insert(id, Pending::Reply(reply));
        true
    }

    /// Sends a feature's request to the project's server (workspace
    /// requests); false when none runs.
    pub fn lsp_request_project(
        &mut self,
        send: impl FnOnce(&mut LspClient) -> RequestId,
        reply: LspReply,
    ) -> bool {
        let Some(c) = self.lsp.client.as_mut().filter(|c| c.is_running()) else {
            return false;
        };
        let id = send(c);
        self.lsp.pending.insert(id, Pending::Reply(reply));
        true
    }

    /// Sends a workspace request to EVERY running session (a window with several roots has one per language and
    /// root); `mk` makes the reply of each.  How many were asked.
    pub fn lsp_request_every_session(
        &mut self,
        send: impl Fn(&mut LspClient) -> RequestId,
        mut mk: impl FnMut() -> LspReply,
    ) -> usize {
        let mut asked = 0;
        for s in std::iter::once(&mut self.lsp).chain(self.lsp_parked.iter_mut()) {
            if let Some(c) = s.client.as_mut().filter(|c| c.is_running()) {
                let id = send(c);
                s.pending.insert(id, Pending::Reply(mk()));
                asked += 1;
            }
        }
        asked
    }

    /// A server position in `path` as an editor position.
    pub fn lsp_text_pos(&self, path: &Path, p: lt::Position) -> TextPos {
        match self.lsp.client.as_ref() {
            Some(c) => tp(c.from_lsp(path, p)),
            None => TextPos::new(p.line as usize, p.character as usize),
        }
    }

    /// Whether a server for `path` runs and offers what `what` checks in
    /// its capabilities (not known yet: offered).
    pub fn lsp_offers(
        &mut self,
        path: &Path,
        what: impl FnOnce(&lt::ServerCapabilities) -> bool,
    ) -> bool {
        if self.other_session(path).is_some() {
            return self.lsp_capabilities(path).is_some_and(|c| what(&c));
        }
        match self.client_for(path) {
            Some(c) => c.capabilities().is_none_or(what),
            None => false,
        }
    }

    /// Sends a request of the UML views to the server for `path` (`send`
    /// makes it); its answer goes to `uml_lsp_response`.  False when no
    /// server serves `path`.
    pub fn uml_lsp_request(
        &mut self,
        path: &Path,
        send: impl FnOnce(&mut LspClient) -> RequestId,
        what: super::super::uml_ui::UmlRequest,
    ) -> bool {
        let Some(c) = self.client_for(path) else {
            return false;
        };
        let id = send(c);
        self.lsp.pending.insert(id, Pending::Uml(what));
        true
    }
}

// ---- requests of features (code lens, format on save) ------------------------------------

impl Ide {
    /// Sends `method` with `params` to the language server of `path`
    /// (started when needed) for a feature; `None` when no running server
    /// serves the file.  `params` may hold `"$doc"` (replaced by the
    /// file's `TextDocumentIdentifier`).  Take the answer with
    /// [`Ide::take_lsp_answer`] (from `idle`).
    pub fn lsp_request(
        &mut self,
        app: &mut App,
        path: &Path,
        method: &str,
        mut params: serde_json::Value,
    ) -> Option<FeatureRequest> {
        if let Some(l) = self.other_session(path) {
            let mut out = None;
            let p = path.to_path_buf();
            self.with_session(app, l, path, |ide, app| {
                out = ide.lsp_request_here(app, &p, method, params.take())
            });
            return out;
        }
        self.lsp_request_here(app, path, method, params)
    }

    pub fn lsp_request_here(
        &mut self,
        app: &mut App,
        path: &Path,
        method: &str,
        mut params: serde_json::Value,
    ) -> Option<FeatureRequest> {
        // The server must hold the buffer's current text, also when its edit was never marked
        // due: a feature's answer (format on save) is applied to the buffer afterwards.
        self.sync_lsp_doc_now(app, path);
        let c = self.client_for(path)?;
        if !c.is_ready() {
            return None;
        }
        if let Some(o) = params.as_object_mut()
            && o.get("textDocument").is_some_and(|v| v == "$doc")
        {
            o.insert(
                "textDocument".into(),
                serde_json::json!({ "uri": crate::lsp::path_to_uri(path).as_str() }),
            );
        }
        let id = c.request_raw(method, params);
        let reply: LspReply = Box::new(move |ide, _app, result| {
            let answers = &mut ide.lsp.feature_answers;
            answers.push((id, result));
            if answers.len() > MAX_FEATURE_ANSWERS {
                drop(answers.remove(0));
            }
        });
        self.lsp.pending.insert(id, Pending::Reply(reply));
        Some(FeatureRequest {
            panel: self.lsp.panel,
            id,
        })
    }

    /// Waits up to `timeout` until the server of `path` has loaded its project (rust-analyzer
    /// says so with `experimental/serverStatus`; another server counts as loaded once it is
    /// initialized), handling its news meanwhile.  False when it did not within `timeout`.
    pub fn lsp_wait_loaded(&mut self, app: &mut App, path: &Path, timeout: Duration) -> bool {
        let Some(lang) = langs::for_path(path).map(|l| l.id()) else {
            return true;
        };
        let started = Instant::now();
        let deadline = started + timeout;
        let mut busy = false;
        let loaded = loop {
            let session = match self.other_session(path) {
                Some(l) => self.parked_index(path, l.id()).map(|i| &self.lsp_parked[i]),
                None => Some(&self.lsp),
            };
            match session {
                // No server for the file: nothing to wait for.
                None => break true,
                Some(s) if s.view.quiescent || s.client.is_none() => break true,
                Some(_) => {}
            }
            if Instant::now() >= deadline {
                break false;
            }
            // The window cannot repaint while this waits: at least the wait cursor says so (XCUT-10).
            if !busy && started.elapsed() > WAIT_CURSOR_AFTER {
                app.begin_wait_cursor();
                busy = true;
            }
            self.poll_session(app, lang);
            std::thread::sleep(Duration::from_millis(5));
        };
        if busy {
            app.end_wait_cursor();
        }
        loaded
    }

    /// The session a feature request was sent to.
    fn request_session(&mut self, r: &FeatureRequest) -> Option<&mut LspState> {
        std::iter::once(&mut self.lsp)
            .chain(self.lsp_parked.iter_mut())
            .find(|s| s.panel == r.panel)
    }

    /// The answer to a feature's request once it came (`Err`: the server's
    /// error message).
    pub fn take_lsp_answer(
        &mut self,
        r: &FeatureRequest,
    ) -> Option<Result<serde_json::Value, String>> {
        let s = self.request_session(r)?;
        let i = s.feature_answers.iter().position(|(id, _)| *id == r.id)?;
        Some(s.feature_answers.remove(i).1)
    }

    /// Gives up on a request: its answer is dropped and the server is told
    /// to stop working on it.
    pub fn lsp_abandon_request(&mut self, r: &FeatureRequest) {
        let Some(s) = self.request_session(r) else {
            return;
        };
        s.pending.remove(&r.id);
        s.feature_answers.retain(|(id, _)| *id != r.id);
        if let Some(c) = s.client.as_mut() {
            c.cancel(r.id);
        }
    }

    /// Waits up to `timeout` for the answer to `r` (sent for `path`),
    /// handling the server's other news meanwhile (format on save waits
    /// like this before the file is written).  A request that timed out is
    /// abandoned.
    pub fn lsp_wait_answer(
        &mut self,
        app: &mut App,
        path: &Path,
        r: &FeatureRequest,
        timeout: Duration,
    ) -> Option<Result<serde_json::Value, String>> {
        let lang = langs::for_path(path).map(|l| l.id())?;
        let started = Instant::now();
        let deadline = started + timeout;
        let mut busy = false;
        let answer = loop {
            self.poll_session(app, lang);
            if let Some(a) = self.take_lsp_answer(r) {
                break Some(a);
            }
            if !self.lsp_request_pending(r) {
                break None;
            }
            if Instant::now() >= deadline {
                self.lsp_abandon_request(r);
                break None;
            }
            // The window cannot repaint while this waits: at least the wait cursor says so (XCUT-10).
            if !busy && started.elapsed() > WAIT_CURSOR_AFTER {
                app.begin_wait_cursor();
                busy = true;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if busy {
            app.end_wait_cursor();
        }
        answer
    }

    /// Whether the request is still waiting for its answer (`false` also
    /// when the server stopped).
    pub fn lsp_request_pending(&self, r: &FeatureRequest) -> bool {
        std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .filter(|s| s.panel == r.panel)
            .any(|s| {
                s.pending.contains_key(&r.id) || s.feature_answers.iter().any(|(id, _)| *id == r.id)
            })
    }

    /// The server capabilities for `path` (`None`: no server running).
    pub fn lsp_capabilities(&mut self, path: &Path) -> Option<lt::ServerCapabilities> {
        let l = self.other_session(path);
        let s = match l {
            Some(l) => {
                let i = self.parked_index(path, l.id())?;
                &mut self.lsp_parked[i]
            }
            None => &mut self.lsp,
        };
        s.client
            .as_ref()
            .filter(|c| c.is_running())
            .and_then(|c| c.capabilities().cloned())
    }

    /// `pos` in the position encoding of `path`'s server, as JSON.
    pub fn lsp_position(&mut self, path: &Path, pos: TextPos) -> Option<serde_json::Value> {
        let l = self.other_session(path);
        let s = match l {
            Some(l) => {
                let i = self.parked_index(path, l.id())?;
                &mut self.lsp_parked[i]
            }
            None => &mut self.lsp,
        };
        let c = s.client.as_ref()?;
        serde_json::to_value(c.to_lsp(path, cp(pos))).ok()
    }

    /// The position encoding of `path`'s server (UTF-16 when none runs).
    pub fn lsp_encoding_for(&mut self, path: &Path) -> crate::lsp::Encoding {
        let l = self.other_session(path);
        let s = match l {
            Some(l) => match self.parked_index(path, l.id()) {
                Some(i) => &self.lsp_parked[i],
                None => return crate::lsp::Encoding::Utf16,
            },
            None => &self.lsp,
        };
        s.client
            .as_ref()
            .map_or(crate::lsp::Encoding::Utf16, |c| c.position_encoding())
    }

    /// An LSP range of `path` as editor positions.
    pub fn lsp_text_range(&mut self, path: &Path, range: &lt::Range) -> Option<TextRange> {
        let l = self.other_session(path);
        let s = match l {
            Some(l) => {
                let i = self.parked_index(path, l.id())?;
                &mut self.lsp_parked[i]
            }
            None => &mut self.lsp,
        };
        let c = s.client.as_ref()?;
        Some(tr(c.from_lsp_range(path, *range)))
    }

    /// Applies LSP text edits to `path`'s open editor as one undo step;
    /// `false` when the file is not open or the edits do not apply.
    pub fn apply_lsp_edits(&mut self, app: &mut App, path: &Path, edits: &[lt::TextEdit]) -> bool {
        let Some(i) = self.doc_index(path) else {
            return false;
        };
        let editor = self.docs[i].editor;
        let mut out = Vec::with_capacity(edits.len());
        for e in edits {
            let Some(r) = self.lsp_text_range(path, &e.range) else {
                return false;
            };
            out.push((r, e.new_text.clone()));
        }
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.apply_edits_keeping_view(app, &out))
            .unwrap_or(false)
    }
}
